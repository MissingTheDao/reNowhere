use std::fmt;

pub const SECTOR: usize = 0x800;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChunkEntry {
    pub kind: u32,
    pub size: u32,
    pub alloc: u32,
    pub offset: usize,
}

#[derive(Debug, Clone)]
pub struct Pack {
    pub version: u32,
    pub chunks: Vec<ChunkEntry>,
    pub checksum_ok: bool,
    /// reGranwich packs only (the next port's game): the header word after the version (round numbers such as 200000 / 250000 in all 58 packs;
    /// not the file length; meaning not established yet)
    pub extra: Option<u32>,
}

/// The two games' pack headers: Lost in Time {version, n} then the table from byte 8; reGranwich (the next port's game)
/// {version, extra, n} then the table from byte 12 (checked 2026-11-30 on all 58 of its packs: chunks end at the file end, checksums
/// match). Chunk data, alloc stepping and the checksum are the same.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    LostInTime,
    ReGranwich,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LzError {
    BadDistance {
        dist: usize,
        out_len: usize,
        input_pos: usize,
    },
    Truncated,
}

impl fmt::Display for LzError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LzError::BadDistance {
                dist,
                out_len,
                input_pos,
            } => write!(
                f,
                "BadDistance: dist={}, out_len={}, input_pos={}",
                dist, out_len, input_pos
            ),
            LzError::Truncated => write!(f, "Truncated"),
        }
    }
}

/// Header: u32 version, u32 n, then n x {u32 kind, u32 size, u32 alloc} from byte 8. Chunk data starts at SECTOR,
/// each chunk at the previous offset + alloc. Checksum: the sum of bytes 0..0x7fc read as i8, compared with the
/// i32 at 0x7fc. Returns None if data is shorter than SECTOR or the table does not fit in it.
pub fn read_pack(data: &[u8]) -> Option<Pack> {
    read_pack_as(data, Layout::LostInTime)
}

/// [`read_pack`] for a given game's header layout.
pub fn read_pack_as(data: &[u8], layout: Layout) -> Option<Pack> {
    if data.len() < SECTOR {
        return None;
    }

    let version = u32::from_le_bytes(data[0..4].try_into().ok()?);
    let (extra, table) = match layout {
        Layout::LostInTime => (None, 8usize),
        Layout::ReGranwich => (Some(u32::from_le_bytes(data[4..8].try_into().ok()?)), 12usize),
    };
    let n = u32::from_le_bytes(data[table - 4..table].try_into().ok()?);

    let mut chunks = Vec::with_capacity(n as usize);
    let mut off = SECTOR;

    for i in 0..n {
        let base = table + 12 * i as usize;
        if base + 12 > data.len() {
            return None;
        }
        let kind = u32::from_le_bytes(data[base..base + 4].try_into().ok()?);
        let size = u32::from_le_bytes(data[base + 4..base + 8].try_into().ok()?);
        let alloc = u32::from_le_bytes(data[base + 8..base + 12].try_into().ok()?);

        chunks.push(ChunkEntry {
            kind,
            size,
            alloc,
            offset: off,
        });

        off += alloc as usize;
    }

    // Checksum calculation
    let sum: i32 = data[..0x7fc]
        .iter()
        .map(|&b| b as i8 as i32)
        .sum();
    let stored_checksum = i32::from_le_bytes(data[0x7fc..0x7fc + 4].try_into().ok()?);
    let checksum_ok = sum == stored_checksum;

    Some(Pack {
        version,
        chunks,
        checksum_ok,
        extra,
    })
}

/// The chunk's bytes: data[offset .. offset + size] (None if out of range).
pub fn chunk_bytes<'a>(data: &'a [u8], e: &ChunkEntry) -> Option<&'a [u8]> {
    let start = e.offset;
    let end = start + e.size as usize;
    if start <= data.len() && end <= data.len() {
        Some(&data[start..end])
    } else {
        None
    }
}

/// LZ decoder (exactly as the reference): returns (decoded bytes, input bytes used).
pub fn lz_decode(src: &[u8]) -> Result<(Vec<u8>, usize), LzError> {
    if src.len() < 4 {
        return Err(LzError::Truncated);
    }

    let p = src[0];
    let k = p & 7;
    let mask = 0x7f >> k;
    let split = if mask >= 0x1f { 0x13 } else { mask >> 1 };
    let shift = (p >> 3) & 3;

    let mut table = Vec::with_capacity((mask + 1) as usize);
    for i in 0..=mask {
        let v = if i <= split {
            i
        } else {
            ((i - split) << shift) + split
        };
        table.push(v + 3);
    }

    let mut count = ((src[1] as u32) << 16) | ((src[2] as u32) << 8) | (src[3] as u32);
    let mut i = 4;
    let end = src.len();
    let mut out = Vec::new();

    loop {
        if i >= end {
            return Ok((out, i));
        }

        let mut flags: u16 = (src[i] as u16) | 0x100; // review fix: u16 so the sentinel bit fits
        i += 1;

        loop {
            let bit = flags & 1;
            flags >>= 1;
            if flags == 0 {
                break;
            }

            if i >= end || (bit == 0 && i + 1 >= end) {
                return Ok((out, i));
            }

            if bit == 0 {
                let w = ((src[i] as u16) << 8) | (src[i + 1] as u16);
                i += 2;
                let dist = (w >> (7 - k)) as usize;
                let n = table[(w & mask as u16) as usize];

                if dist == 0 && count == 0 {
                    return Ok((out, i));
                }

                // review fix: the reference's "pos < 0" check without usize underflow
                if dist == 0 || dist > out.len() {
                    return Err(LzError::BadDistance {
                        dist,
                        out_len: out.len(),
                        input_pos: i,
                    });
                }

                let mut pos = out.len() - dist;
                for _ in 0..n {
                    out.push(out[pos]);
                    pos += 1;
                }
            } else {
                out.push(src[i]);
                i += 1;
            }

            if count == 0 {
                return Ok((out, i));
            }
            count -= 1; // review fix: the draft never decremented the token count
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_lz_decode_literals() {
        // k=0, three literals, count 2
        // src[0] = 0x00 => p=0, k=0
        // src[1..4] = 0,0,2 => count = 2
        // flags = 0b0000_0111 = 7 => bits 0,1,2 are 1 (literals), rest 0
        // literals: 'a', 'b', 'c'
        let src = [0x00, 0, 0, 2, 0b0000_0111, b'a', b'b', b'c'];
        let (out, used) = lz_decode(&src).unwrap();
        assert_eq!(out, b"abc");
        assert_eq!(used, 8);
    }

    #[test]
    fn test_lz_decode_back_ref() {
        // A back reference: params 0x00 (k = 0: dist = w >> 7, length index = w & 0x7f, table[0] = 3)
        // tokens: literal 'x' then reference w = (1 << 7) | 0 -> copies 3 bytes from distance 1 -> "xxxx"
        // src[0] = 0x00 => p=0, k=0
        // src[1..4] = 0,0,1 => count = 1
        // flags = 0b0000_0001 => bit 0 is 1 (literal), bit 1 is 0 (ref)
        // literal: 'x'
        // ref: w = 0x80, 0x00 => w = 0x8000? No, w = (src[i] << 8) | src[i+1]
        // src[i] = 0x80, src[i+1] = 0x00 => w = 0x8000
        // dist = w >> (7 - 0) = 0x8000 >> 7 = 0x100? That's wrong.
        // Let's re-read the spec: w = big-endian u16.
        // In the test case description: w = (1 << 7) | 0 = 0x80.
        // So src[i] should be 0x80? No, if w=0x80, then src[i]=0x00, src[i+1]=0x80.
        // Wait, the test says: tokens: literal 'x' then reference w = (1 << 7) | 0.
        // If w = 0x80, then dist = 0x80 >> 7 = 1. length index = 0x80 & 0x7f = 0. table[0] = 3.
        // So the bytes for w=0x80 are 0x00, 0x80.
        // Let's check the test data: [0x00, 0,0,1, 0b0000_0001, b'x', 0x00, 0x80]
        // flags = 0b0000_0001. Bit 0 is 1 (literal). Bit 1 is 0 (ref).
        // Literal: src[i] = b'x'. i increments.
        // Ref: w = (src[i] << 8) | src[i+1]. src[i] = 0x00, src[i+1] = 0x80. w = 0x0080.
        // dist = 0x0080 >> 7 = 1. n = table[0x0080 & 0x7f] = table[0] = 3.
        // Copies 3 bytes from out.len() - 1.
        // out has 'x'. out[0] = 'x'.
        // copy 3 times: out becomes "xxxx".
        let src = [0x00, 0, 0, 1, 0b0000_0001, b'x', 0x00, 0x80];
        let (out, used) = lz_decode(&src).unwrap();
        assert_eq!(out, b"xxxx");
        assert_eq!(used, 8);
    }

    #[test]
    fn test_read_pack_ok() {
        let mut data = vec![0u8; SECTOR + 16];
        // version = 1
        data[0..4].copy_from_slice(&1u32.to_le_bytes());
        // n = 1
        data[4..8].copy_from_slice(&1u32.to_le_bytes());
        // entry {kind 1, size 16, alloc 16}
        let entry = [1u32, 16u32, 16u32];
        for (i, &val) in entry.iter().enumerate() {
            data[8 + i * 4..8 + (i + 1) * 4].copy_from_slice(&val.to_le_bytes());
        }
        // checksum field at 0x7fc
        // sum of bytes 0..0x7fc
        let sum: i32 = data[..0x7fc]
            .iter()
            .map(|&b| b as i8 as i32)
            .sum();
        data[0x7fc..0x800].copy_from_slice(&sum.to_le_bytes());

        let pack = read_pack(&data).expect("should parse");
        assert_eq!(pack.version, 1);
        assert_eq!(pack.chunks.len(), 1);
        assert_eq!(pack.chunks[0].kind, 1);
        assert_eq!(pack.chunks[0].size, 16);
        assert_eq!(pack.chunks[0].alloc, 16);
        assert_eq!(pack.chunks[0].offset, SECTOR);
        assert!(pack.checksum_ok);
    }

    #[test]
    fn test_read_pack_bad_checksum() {
        let mut data = vec![0u8; SECTOR + 16];
        // version = 1
        data[0..4].copy_from_slice(&1u32.to_le_bytes());
        // n = 1
        data[4..8].copy_from_slice(&1u32.to_le_bytes());
        // entry {kind 1, size 16, alloc 16}
        let entry = [1u32, 16u32, 16u32];
        for (i, &val) in entry.iter().enumerate() {
            data[8 + i * 4..8 + (i + 1) * 4].copy_from_slice(&val.to_le_bytes());
        }
        // checksum field at 0x7fc, off by one
        let sum: i32 = data[..0x7fc]
            .iter()
            .map(|&b| b as i8 as i32)
            .sum();
        data[0x7fc..0x800].copy_from_slice(&(sum + 1).to_le_bytes());

        let pack = read_pack(&data).expect("should parse");
        assert_eq!(pack.version, 1);
        assert_eq!(pack.chunks.len(), 1);
        assert!(!pack.checksum_ok);
    }

    #[test]
    fn time_busters_header_has_one_more_word() {
        // version 0, extra 250000, n = 1, entry {kind 7, size 16, alloc 0x800}; one chunk of 0x800 bytes after the header
        let mut data = vec![0u8; SECTOR + 0x800];
        data[4..8].copy_from_slice(&250000u32.to_le_bytes());
        data[8..12].copy_from_slice(&1u32.to_le_bytes());
        data[12..16].copy_from_slice(&7u32.to_le_bytes());
        data[16..20].copy_from_slice(&16u32.to_le_bytes());
        data[20..24].copy_from_slice(&0x800u32.to_le_bytes());
        let sum: i32 = data[..0x7fc].iter().map(|&b| b as i8 as i32).sum();
        data[0x7fc..0x800].copy_from_slice(&sum.to_le_bytes());
        let p = read_pack_as(&data, Layout::ReGranwich).unwrap();
        assert_eq!(p.extra, Some(250000));
        assert_eq!(p.chunks, vec![ChunkEntry { kind: 7, size: 16, alloc: 0x800, offset: SECTOR }]);
        assert!(p.checksum_ok);
        // read with Lost in Time's layout, the extra word is taken as the entry count: that table does not fit
        assert!(read_pack(&data).is_none());
    }
}
