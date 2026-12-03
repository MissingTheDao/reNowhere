//! PS1 level sound -> the PC level sound format (formats::bzz2bze, toggle "PS1 sounds").
//! Model-drafted from tools/ai_specs/ps1sound_rs.md (local model); review fixes by Claude: i32 nibble arithmetic, the
//! slot layout (u16 sample), the FORM size of one-shots, the program start set, inexact pitches reported.
//! PS1: a program/tone table (16-byte tones: volume, pan, pitch, sample) and an SPU ADPCM bank. PC: count x 16 slots of
//! 8 bytes (sample + 1, volume, pan, semitone note) and an AIFF bank; the PC plays 44100 * 2^(5 - note/12), which is the
//! PS1 SPU rate for pitch 4096 * 2^((60 - note)/12). Samples are decoded at their native rate, nothing is resampled.

const FILT: [(i32, i32); 5] = [(0, 0), (60, 0), (115, -52), (98, -55), (122, -60)];

fn le16(b: &[u8], o: usize) -> u16 { u16::from_le_bytes([b[o], b[o + 1]]) }
fn le32(b: &[u8], o: usize) -> u32 { u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) }

/// PS-ADPCM 16-byte blocks -> 16-bit samples; stops after the first block with the end flag (flags bit 0)
pub fn adpcm_decode(b: &[u8]) -> Vec<i16> {
    let mut out = Vec::new();
    let (mut s1, mut s2) = (0i32, 0i32);
    for blk in b.chunks_exact(16) {
        let sh = (blk[0] & 15) as i32;
        let fi = ((blk[0] >> 4) & 7) as usize;
        let (f0, f1) = if fi < 5 { FILT[fi] } else { (0, 0) };
        for i in 0..28 {
            let mut n = ((blk[2 + i / 2] >> ((i & 1) * 4)) & 15) as i32;
            if n >= 8 { n -= 16; }
            let mut v = if sh <= 12 { (n << 12) >> sh } else { (n << 12) >> 12 };
            v += (s1 * f0 + s2 * f1 + 32) >> 6;
            v = v.clamp(-32768, 32767);
            out.push(v as i16);
            s2 = s1;
            s1 = v;
        }
        if blk[1] & 1 != 0 { break; }
    }
    out
}

/// Every program whose offset is 0 plays the tones at offset 0 on the PS1, so all of them get those tones (the PC tool
/// kept only the programs its levels request; same sound for every request).
/// PS1 program/tone block -> (PC table, sample start addresses, inexact or missing pitches (program, tone, pitch))
pub fn pc_table(blk: &[u8]) -> (Vec<u8>, Vec<u32>, Vec<(usize, usize, u16)>) {
    let (to, so) = (le32(blk, 0) as usize, le32(blk, 4) as usize);
    let po: Vec<usize> = (0..(to - 8) / 2).map(|i| le16(blk, 8 + 2 * i) as usize).collect();
    let samp: Vec<u32> = (0..(blk.len() - so) / 4).map(|i| le32(blk, so + 4 * i)).collect();
    let mut starts: Vec<usize> = po.iter().skip(1).copied().filter(|&o| o != 0).collect();
    starts.push(po[0]);
    starts.sort_unstable();
    starts.dedup();
    let mut inexact = Vec::new();
    let mut progs: Vec<Option<Vec<[u8; 8]>>> = Vec::new();
    for (p, &o) in po.iter().enumerate() {
        let next = starts.iter().copied().find(|&s| s > o).unwrap_or(so - to);
        let nt = ((next - o) / 16).min(16);
        let mut slots = vec![[0u8; 8]; 16];
        for (t, slot) in slots.iter_mut().enumerate().take(nt) {
            let r = &blk[to + o + 16 * t..to + o + 16 * t + 16];
            let s = le16(r, 14);
            if s == 0xffff || s as usize >= samp.len() { continue; }
            let pitch = le16(r, 8);
            if pitch == 0 { inexact.push((p, t, pitch)); continue; }
            let x = 60.0 - 12.0 * (pitch as f64 / 4096.0).log2();
            let n = x.round();
            if (x - n).abs() > 0.03 { inexact.push((p, t, pitch)); }   // more than 3 cents off a semitone
            let [s0, s1] = (s + 1).to_le_bytes();
            *slot = [s0, s1, r[0], r[1], r[2], r[4], n.clamp(0.0, 255.0) as u8, 0];
        }
        progs.push(Some(slots));
    }
    let count = progs.iter().rposition(|s| s.as_ref().is_some_and(|v| v.iter().any(|x| *x != [0; 8]))).map_or(0, |p| p + 1);
    let mut out = (count as u32).to_le_bytes().to_vec();
    for p in progs.iter().take(count) {
        match p { Some(v) => v.iter().for_each(|s| out.extend_from_slice(s)), None => out.extend_from_slice(&[0; 128]) }
    }
    (out, samp, inexact)
}

/// one PS1 sample (start address to the next one) -> (pcm without the leading silent block, loop (begin, end) or None)
pub fn sample_pcm(v: &[u8]) -> (Vec<i16>, Option<(u32, u32)>) {
    let nb = v.len() / 16;
    // a sample with no data block (two equal start addresses): one silent block, since the PC refuses an empty buffer
    if nb < 2 { return (vec![0; 28], None); }
    let fl: Vec<u8> = (0..nb).map(|i| v[16 * i + 1]).collect();
    let start = (1..nb).find(|&i| fl[i] & 4 != 0).unwrap_or(1);
    let endb = (1..nb).find(|&i| fl[i] & 1 != 0).unwrap_or(nb.saturating_sub(1));
    let pcm = adpcm_decode(&v[..16 * (endb + 1)]);
    let pcm = pcm.get(28..).unwrap_or(&[]).to_vec();
    let lp = (fl.get(endb).is_some_and(|f| f & 2 != 0)).then(|| (((start - 1) * 28) as u32, (endb * 28) as u32));
    (pcm, lp)
}

/// a mono 16-bit AIFF laid out as the PC's own (COMM, MARK for loops, INST, SSND), rate 44100
pub fn aiff(pcm: &[i16], lp: Option<(u32, u32)>) -> Vec<u8> {
    let mut ch = Vec::new();
    ch.extend_from_slice(b"COMM");
    ch.extend_from_slice(&18u32.to_be_bytes());
    ch.extend_from_slice(&1i16.to_be_bytes());
    ch.extend_from_slice(&(pcm.len() as u32).to_be_bytes());
    ch.extend_from_slice(&16i16.to_be_bytes());
    ch.extend_from_slice(&[0x40, 0x0e, 0xac, 0x44, 0, 0, 0, 0, 0, 0]);   // 44100.0, 80-bit extended
    if let Some((b, e)) = lp {
        ch.extend_from_slice(b"MARK");
        ch.extend_from_slice(&26u32.to_be_bytes());
        ch.extend_from_slice(&2u16.to_be_bytes());
        for (id, pos) in [(1u16, b), (2u16, e)] {
            ch.extend_from_slice(&id.to_be_bytes());
            ch.extend_from_slice(&pos.to_be_bytes());
            ch.extend_from_slice(b"\x04Loop\x00");
        }
    }
    ch.extend_from_slice(b"INST");
    ch.extend_from_slice(&20u32.to_be_bytes());
    ch.extend_from_slice(&[0x3c, 0, 0, 0x7f, 0, 0x7f, 0, 0]);
    ch.extend_from_slice(&if lp.is_some() { [0, 1, 0, 1, 0, 2] } else { [0; 6] });
    ch.extend_from_slice(&[0; 6]);
    ch.extend_from_slice(b"SSND");
    ch.extend_from_slice(&(8 + 2 * pcm.len() as u32).to_be_bytes());
    ch.extend_from_slice(&[0; 8]);
    for s in pcm { ch.extend_from_slice(&s.to_be_bytes()); }
    let mut out = b"FORM".to_vec();
    out.extend_from_slice(&(4 + ch.len() as u32).to_be_bytes());
    out.extend_from_slice(b"AIFF");
    out.extend_from_slice(&ch);
    out
}

/// PS1 SPU bank + sample start addresses -> PC AIFF bank (u32 count, u32 offsets, the AIFFs)
pub fn pc_bank(bank: &[u8], samp: &[u32]) -> Vec<u8> {
    let ents: Vec<Vec<u8>> = (0..samp.len()).map(|k| {
        let end = samp.get(k + 1).map_or(bank.len(), |&a| a as usize);
        let (pcm, lp) = sample_pcm(&bank[samp[k] as usize..end]);
        aiff(&pcm, lp)
    }).collect();
    let mut out = (ents.len() as u32).to_le_bytes().to_vec();
    let mut off = 4 + 4 * ents.len() as u32;
    for e in &ents { out.extend_from_slice(&off.to_le_bytes()); off += e.len() as u32; }
    for e in &ents { out.extend_from_slice(e); }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adpcm_plain_block() {
        let mut b = vec![0x00, 0x01];
        b.extend_from_slice(&[0x11; 14]);
        assert_eq!(adpcm_decode(&b), vec![4096i16; 28]);
    }

    #[test]
    fn adpcm_filter_decays() {
        // block 1: shift 0, nibbles 1 -> 4096...; block 2: filter 1, shift 12, nibbles 0 -> s1 * 60 / 64 each step
        let mut b = vec![0x00, 0x00];
        b.extend_from_slice(&[0x11; 14]);
        b.extend_from_slice(&[0x1c, 0x01]);
        b.extend_from_slice(&[0; 14]);
        let d = adpcm_decode(&b);
        assert_eq!(d[28], ((4096 * 60 + 32) >> 6) as i16);
        assert_eq!(d[29], ((d[28] as i32 * 60 + 32) >> 6) as i16);
    }

    #[test]
    fn aiff_one_shot_size() {
        let a = aiff(&[1, -2], None);
        assert_eq!(a.len(), 86);
        assert_eq!(&a[..4], b"FORM");
        assert_eq!(u32::from_be_bytes(a[4..8].try_into().unwrap()) as usize, a.len() - 8);
    }

    #[test]
    fn one_program_one_tone() {
        // tone table at 10 (one program offset), sample table at 26 (one sample)
        let mut blk = vec![0u8; 30];
        blk[0..4].copy_from_slice(&10u32.to_le_bytes());
        blk[4..8].copy_from_slice(&26u32.to_le_bytes());
        let r = &mut blk[10..26];
        r[0] = 7; r[1] = 4; r[2] = 0x46; r[4] = 0x40;
        r[8..10].copy_from_slice(&0x400u16.to_le_bytes());
        r[14..16].copy_from_slice(&0u16.to_le_bytes());
        let (t, samp, inexact) = pc_table(&blk);
        assert_eq!(samp, vec![0]);
        assert!(inexact.is_empty());
        assert_eq!(&t[..4], &1u32.to_le_bytes());
        assert_eq!(&t[4..12], &[1, 0, 7, 4, 0x46, 0x40, 84, 0]);
    }
}
