//! Sound banks (AIFF) and string tables. Q08, model-drafted from modelqueue/Q08_bank_text.md; review fixes marked in the commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BankError {
    Truncated,
    NotAiff(usize),
    BadChunk(&'static str),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Aiff {
    pub channels: u16,
    pub frames: u32,
    pub bits: u16,
    pub rate: f64,
    pub samples: Vec<i16>,
}

pub fn bank_entries(blob: &[u8]) -> Result<Vec<(usize, &[u8])>, BankError> {
    if blob.len() < 4 {
        return Err(BankError::Truncated);
    }
    let n_bytes = blob.get(0..4).ok_or(BankError::Truncated)?;
    let n = i32::from_le_bytes(n_bytes.try_into().unwrap());
    if n < 0 {
        return Err(BankError::Truncated);
    }
    let n_usize = n as usize;
    if n_usize > 0 && n_usize > (blob.len() - 4) / 4 {
        return Err(BankError::Truncated);
    }

    let mut res = Vec::with_capacity(n_usize);
    for k in 0..n_usize {
        let off_start = 4 + k * 4;
        let off_bytes = blob.get(off_start..off_start + 4).ok_or(BankError::Truncated)?;
        let offset = i32::from_le_bytes(off_bytes.try_into().unwrap());
        if offset < 0 {
            return Err(BankError::Truncated);
        }
        let off_usize = offset as usize;
        if off_usize + 8 > blob.len() {
            return Err(BankError::Truncated);
        }
        if blob.get(off_usize..off_usize + 4) != Some(b"FORM") {
            return Err(BankError::NotAiff(k));
        }
        let size_bytes = blob.get(off_usize + 4..off_usize + 8).ok_or(BankError::Truncated)?;
        let size = u32::from_be_bytes(size_bytes.try_into().unwrap());
        let entry_len = size as usize + 8;
        if off_usize + entry_len > blob.len() {
            return Err(BankError::Truncated);
        }
        res.push((k, &blob[off_usize..off_usize + entry_len]));
    }
    Ok(res)
}

pub fn parse_aiff(b: &[u8]) -> Result<Aiff, BankError> {
    if b.len() < 12 {
        return Err(BankError::NotAiff(0));
    }
    if b.get(0..4) != Some(b"FORM") || b.get(8..12) != Some(b"AIFF") {
        return Err(BankError::NotAiff(0));
    }

    let mut channels: u16 = 0;
    let mut frames: u32 = 0;
    let mut bits: u16 = 0;
    let mut rate: f64 = 0.0;
    let mut sample_data: Option<&[u8]> = None;
    let mut has_comm = false;
    let mut has_ssnd = false;

    let mut pos = 12;
    while pos + 8 <= b.len() {
        let chunk_id = b.get(pos..pos + 4).ok_or(BankError::Truncated)?;
        let sz_bytes = b.get(pos + 4..pos + 8).ok_or(BankError::Truncated)?;
        let sz = u32::from_be_bytes(sz_bytes.try_into().unwrap());
        let data_start = pos + 8;
        let data_end = data_start.saturating_add(sz as usize);

        if data_end > b.len() {
            if sz % 2 != 0 && data_end == b.len() + 1 {
                break;
            }
            return Err(BankError::Truncated);
        }

        let data = &b[data_start..data_end];
        match chunk_id {
            b"COMM" => {
                if data.len() < 18 {
                    return Err(BankError::BadChunk("COMM"));
                }
                channels = u16::from_be_bytes(data[0..2].try_into().unwrap());
                frames = u32::from_be_bytes(data[2..6].try_into().unwrap());
                bits = u16::from_be_bytes(data[6..8].try_into().unwrap());
                if bits != 16 {
                    return Err(BankError::BadChunk("bits"));
                }

                let exp_u16 = u16::from_be_bytes(data[8..10].try_into().unwrap());
                let mantissa = u64::from_be_bytes(data[10..18].try_into().unwrap());
                let exp = (exp_u16 & 0x7fff) as i32;
                rate = mantissa as f64 * 2f64.powi(exp - 16383 - 63);
                has_comm = true;
            }
            b"SSND" => {
                if data.len() < 8 {
                    return Err(BankError::BadChunk("SSND"));
                }
                let ssnd_offset = u32::from_be_bytes(data[0..4].try_into().unwrap());
                if ssnd_offset as usize > sz as usize - 8 {
                    return Err(BankError::Truncated);
                }
                let available = sz as usize - 8 - ssnd_offset as usize;
                let start = data_start + 8 + ssnd_offset as usize; // review fix: sample data follows the 8-byte SSND header
                sample_data = Some(&b[start..start + available]);
                has_ssnd = true;
            }
            _ => {}
        }
        pos = data_end + (sz % 2) as usize;
    }

    if !has_comm {
        return Err(BankError::BadChunk("COMM"));
    }
    if !has_ssnd {
        return Err(BankError::BadChunk("SSND"));
    }

    let total_samples = (channels as usize) * (frames as usize);
    let available = sample_data.map(|d| d.len() / 2).unwrap_or(0);
    let count = total_samples.min(available);

    let mut samples = Vec::with_capacity(count);
    if let Some(sd) = sample_data {
        for i in 0..count {
            let off = i * 2;
            let val_bytes = sd.get(off..off + 2).ok_or(BankError::Truncated)?;
            samples.push(i16::from_be_bytes(val_bytes.try_into().unwrap()));
        }
    }

    Ok(Aiff {
        channels,
        frames,
        bits,
        rate,
        samples,
    })
}

pub fn strings(blk: &[u8]) -> Result<Vec<Vec<u8>>, BankError> {
    if blk.len() < 2 {
        return Err(BankError::Truncated);
    }
    let n_bytes = blk.get(0..2).ok_or(BankError::Truncated)?;
    let n = u16::from_le_bytes(n_bytes.try_into().unwrap()) / 2;
    if n == 0 {
        return Ok(vec![]);
    }

    let n_usize = n as usize;
    if n_usize > blk.len() / 2 {
        return Err(BankError::Truncated);
    }

    let mut res = Vec::with_capacity(n_usize);
    for i in 0..n_usize {
        let off_start = i * 2;
        let off_bytes = blk.get(off_start..off_start + 2).ok_or(BankError::Truncated)?;
        let off = u16::from_le_bytes(off_bytes.try_into().unwrap()) as usize;
        if off >= blk.len() {
            return Err(BankError::Truncated);
        }

        let zero_pos = blk[off..]
            .iter()
            .position(|&b| b == 0)
            .ok_or(BankError::Truncated)? + off;
        res.push(blk[off..zero_pos].to_vec());
    }
    Ok(res)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_44100_rate() {
        let aiff = build_aiff(1, 2, 16, &[0x40, 0x0E, 0xAC, 0x44, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00], &[1, 2]);
        let res = parse_aiff(&aiff).unwrap();
        assert_eq!(res.rate, 44100.0);
    }

    #[test]
    fn test_hand_built_aiff() {
        let aiff = build_aiff(1, 2, 16, &[0x40, 0x0E, 0xAC, 0x44, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00], &[0x01, 0x02, 0xFF, 0xFE]);
        let res = parse_aiff(&aiff).unwrap();
        assert_eq!(res.channels, 1);
        assert_eq!(res.frames, 2);
        assert_eq!(res.bits, 16);
        assert_eq!(res.samples, vec![258, -2]);
    }

    #[test]
    fn test_bank_entries() {
        let a1 = build_aiff(1, 1, 16, &[0x40, 0x0E, 0xAC, 0x44, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00], &[0x00, 0x00]);
        let a2 = build_aiff(1, 1, 16, &[0x40, 0x0E, 0xAC, 0x44, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00], &[0x00, 0x01]);
        let mut blob = Vec::new();
        blob.extend_from_slice(&2i32.to_le_bytes());
        blob.extend_from_slice(&12i32.to_le_bytes());
        blob.extend_from_slice(&(12 + a1.len() as i32).to_le_bytes());
        blob.extend_from_slice(&a1);
        blob.extend_from_slice(&a2);
        let entries = bank_entries(&blob).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].0, 0);
        assert_eq!(entries[1].0, 1);
        assert_eq!(entries[0].1, &a1[..]);
        assert_eq!(entries[1].1, &a2[..]);
        assert_eq!(parse_aiff(entries[1].1).unwrap().samples, vec![1]);
    }

    #[test]
    fn test_strings_basic() {
        let blk = vec![4, 0, 6, 0, b'h', 0, b'o', b'k', 0];
        let res = strings(&blk).unwrap();
        assert_eq!(res, vec![b"h".to_vec(), b"ok".to_vec()]);
    }

    #[test]
    fn test_short_sample_data() {
        let aiff = build_aiff(1, 4, 16, &[0x40, 0x0E, 0xAC, 0x44, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00], &[0x00, 0x00, 0x00, 0x01, 0x00, 0x02]);
        let res = parse_aiff(&aiff).unwrap();
        assert_eq!(res.frames, 4);
        assert_eq!(res.samples.len(), 3);
    }

    #[test]
    fn test_odd_chunk_no_pad() {
        let mut aiff = Vec::new();
        aiff.extend(b"FORM");
        let total_size: u32 = 4 + 8 + 18 + 8 + 10 + 8 + 3;
        aiff.extend_from_slice(&total_size.to_be_bytes());
        aiff.extend(b"AIFF");
        aiff.extend(b"COMM");
        aiff.extend_from_slice(&18u32.to_be_bytes());
        aiff.extend_from_slice(&[0, 1, 0, 0, 0, 1, 0, 16, 0x40, 0x0E, 0xAC, 0x44, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]);
        aiff.extend(b"SSND");
        aiff.extend_from_slice(&10u32.to_be_bytes());
        aiff.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0, 0x7f, 0xff]);
        aiff.extend(b"APPL");
        aiff.extend_from_slice(&3u32.to_be_bytes());
        aiff.extend(b"abc");
        let res = parse_aiff(&aiff).unwrap();
        assert_eq!(res.rate, 44100.0);
        assert_eq!(res.samples, vec![32767]);
    }

    #[test]
    fn test_bank_not_aiff() {
        let mut blob = Vec::new();
        blob.extend_from_slice(&1i32.to_le_bytes());
        blob.extend_from_slice(&8i32.to_le_bytes());
        blob.extend_from_slice(b"JUNK\0\0\0\0");
        let res = bank_entries(&blob);
        assert_eq!(res, Err(BankError::NotAiff(0)));
    }

    #[test]
    fn test_strings_truncated() {
        let blk = vec![4, 0, 9, 0, b'a', 0];
        let res = strings(&blk);
        assert_eq!(res, Err(BankError::Truncated));
    }

    #[test]
    fn test_15537_rate() {
        let aiff = build_aiff(1, 1, 16, &[0x40, 0x0C, 0xF2, 0xC4, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00], &[0x00]);
        let res = parse_aiff(&aiff).unwrap();
        assert_eq!(res.rate, 15537.0);
    }

    fn build_aiff(ch: u16, fr: u32, bits: u16, rate_bytes: &[u8; 10], samples: &[u8]) -> Vec<u8> {
        let mut aiff = Vec::new();
        aiff.extend(b"FORM");
        let comm_size = 18u32;
        let ssnd_size = 8 + samples.len() as u32;
        let total_size = 4 + 8 + comm_size + 8 + ssnd_size;
        aiff.extend_from_slice(&total_size.to_be_bytes());
        aiff.extend(b"AIFF");
        aiff.extend(b"COMM");
        aiff.extend_from_slice(&comm_size.to_be_bytes());
        aiff.extend_from_slice(&ch.to_be_bytes());
        aiff.extend_from_slice(&fr.to_be_bytes());
        aiff.extend_from_slice(&bits.to_be_bytes());
        aiff.extend(rate_bytes);
        aiff.extend(b"SSND");
        aiff.extend_from_slice(&ssnd_size.to_be_bytes());
        aiff.extend_from_slice(&0u32.to_be_bytes());
        aiff.extend_from_slice(&0u32.to_be_bytes());
        aiff.extend(samples);
        aiff
    }
}
