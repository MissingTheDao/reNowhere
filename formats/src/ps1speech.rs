//! PS1 speech (CD-XA, one interleaved channel per language) as lossless per-language sidecar files, and a streaming
//! XA ADPCM decoder for the port's "PS1 speech" path. Built by the importer from the player's own disc; nothing
//! PS1-derived is shipped. Model-drafted from tools/ai_specs/ps1speech_rs.md (local model); review fixes by Claude:
//! the channel filter, raw subheader byte positions, header layout and data-area offsets, i32 nibble arithmetic,
//! stereo output interleaved per sample.

pub const MAGIC: &[u8; 4] = b"RNXA";
const AREA: usize = 2304;
const HEAD: usize = 12;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpeechError { NoTable, AmbiguousTable(usize), Read(u32), MixedCoding { clip: usize }, BadSidecar }

#[derive(Debug, Clone)]
pub struct Tables { pub len: [u16; 64], pub stop: Vec<u16> }

fn le16(b: &[u8], o: usize) -> u16 { u16::from_le_bytes([b[o], b[o + 1]]) }
fn le32(b: &[u8], o: usize) -> u32 { u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) }

/// the clip table: the only even offset >= 0x800 with 64 non-zero u16 summing to the file's sector count; the stop
/// table (512 u16, [lang + clip*8]) follows 128 bytes later
pub fn find_tables(exe: &[u8], nsec: u32) -> Result<Tables, SpeechError> {
    let need = 128 + 1024;
    let hits: Vec<usize> = (0x800..exe.len().saturating_sub(need)).step_by(2)
        .filter(|&o| (0..64).all(|i| le16(exe, o + 2 * i) != 0) && (0..64).map(|i| le16(exe, o + 2 * i) as u32).sum::<u32>() == nsec)
        .collect();
    match hits.len() {
        0 => Err(SpeechError::NoTable),
        1 => {
            let o = hits[0];
            Ok(Tables { len: core::array::from_fn(|i| le16(exe, o + 2 * i)), stop: (0..512).map(|i| le16(exe, o + 128 + 2 * i)).collect() })
        }
        n => Err(SpeechError::AmbiguousTable(n)),
    }
}

/// the sectors (relative to the file start) the game plays for clip k of language lang
pub fn clip_range(t: &Tables, lang: usize, k: usize) -> (u32, u32) {
    let start: u32 = t.len[..k].iter().map(|&l| l as u32).sum();
    let play = (t.stop[lang + k * 8] as u32 * 8).saturating_sub(0x40).min(t.len[k] as u32);
    (start, start + play)
}

/// one language's sidecar: MAGIC, version 1, lang, coding, 0, u32 64, 64 x {u32 offset, u32 length} into the data
/// area, then the 2304-byte audio areas of that language's channel, per clip in play order
pub fn extract(t: &Tables, lang: u8, read: &mut dyn FnMut(u32) -> Option<[u8; 2352]>) -> Result<Vec<u8>, SpeechError> {
    let mut coding: Option<u8> = None;
    let mut table = Vec::with_capacity(64 * 8);
    let mut data = Vec::new();
    for k in 0..64 {
        let (s, e) = clip_range(t, lang as usize, k);
        let at = data.len() as u32;
        for n in s..e {
            let sec = read(n).ok_or(SpeechError::Read(n))?;
            if sec[17] != lang || sec[18] & 4 == 0 { continue; }
            match coding {
                None => coding = Some(sec[19]),
                Some(c) if c != sec[19] => return Err(SpeechError::MixedCoding { clip: k }),
                _ => {}
            }
            data.extend_from_slice(&sec[24..24 + AREA]);
        }
        table.extend_from_slice(&at.to_le_bytes());
        table.extend_from_slice(&(data.len() as u32 - at).to_le_bytes());
    }
    let mut out = MAGIC.to_vec();
    out.extend_from_slice(&[1, lang, coding.unwrap_or(0), 0]);
    out.extend_from_slice(&64u32.to_le_bytes());
    out.extend_from_slice(&table);
    out.extend_from_slice(&data);
    Ok(out)
}

pub struct Sidecar<'a> { pub lang: u8, pub coding: u8, pub clips: Vec<&'a [u8]> }

pub fn parse(b: &[u8]) -> Result<Sidecar<'_>, SpeechError> {
    if b.len() < HEAD || &b[..4] != MAGIC || b[4] != 1 { return Err(SpeechError::BadSidecar); }
    let n = le32(b, 8) as usize;
    let base = HEAD + 8 * n;
    if base > b.len() { return Err(SpeechError::BadSidecar); }
    let clips = (0..n).map(|k| {
        let (o, l) = (base + le32(b, HEAD + 8 * k) as usize, le32(b, HEAD + 8 * k + 4) as usize);
        b.get(o..o + l).ok_or(SpeechError::BadSidecar)
    }).collect::<Result<Vec<_>, _>>()?;
    Ok(Sidecar { lang: b[5], coding: b[6], clips })
}

/// (sample rate, channels) of a coding byte
pub fn format(coding: u8) -> (u32, u16) {
    (if (coding >> 2) & 3 == 1 { 18900 } else { 37800 }, if coding & 1 != 0 { 2 } else { 1 })
}

const K: [(i32, i32); 4] = [(0, 0), (60, 0), (115, -52), (98, -55)];

/// streaming XA ADPCM (4-bit) decoder; the filter state carries over between groups and sectors
pub struct XaDecoder { pub stereo: bool, prev: [[i32; 2]; 2] }

impl XaDecoder {
    pub fn new(stereo: bool) -> Self { XaDecoder { stereo, prev: [[0; 2]; 2] } }

    fn unit(&mut self, grp: &[u8], u: usize, ch: usize) -> [i16; 28] {
        let h = grp[4 + u];
        let (sh, (k0, k1)) = ((h & 15) as i32, K[((h >> 4) & 3) as usize]);
        let [mut s0, mut s1] = self.prev[ch];
        let mut o = [0i16; 28];
        for (i, x) in o.iter_mut().enumerate() {
            let mut n = ((grp[16 + i * 4 + (u >> 1)] >> ((u & 1) * 4)) & 15) as i32;
            if n >= 8 { n -= 16; }
            let v = (((n << 12) >> sh) + ((s0 * k0 + s1 * k1 + 32) >> 6)).clamp(-32768, 32767);
            s1 = s0;
            s0 = v;
            *x = v as i16;
        }
        self.prev[ch] = [s0, s1];
        o
    }

    /// one 2304-byte audio area -> interleaved i16 (L, R per sample when stereo)
    pub fn sector(&mut self, area: &[u8], out: &mut Vec<i16>) {
        for grp in area.chunks_exact(128).take(18) {
            if self.stereo {
                for u in (0..8).step_by(2) {
                    let (l, r) = (self.unit(grp, u, 0), self.unit(grp, u + 1, 1));
                    for i in 0..28 { out.push(l[i]); out.push(r[i]); }
                }
            } else {
                for u in 0..8 { out.extend_from_slice(&self.unit(grp, u, 0)); }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exe() -> Vec<u8> {
        let mut e = vec![0u8; 0x800];
        for _ in 0..64 { e.extend_from_slice(&1u16.to_le_bytes()); }
        for _ in 0..512 { e.extend_from_slice(&9u16.to_le_bytes()); }
        e.extend_from_slice(&[0; 16]);
        e
    }

    #[test]
    fn tables_and_ranges() {
        let t = find_tables(&exe(), 64).unwrap();
        assert!(t.len.iter().all(|&l| l == 1));
        assert_eq!(clip_range(&t, 0, 3), (3, 4));
        assert_eq!(find_tables(&exe(), 63).unwrap_err(), SpeechError::NoTable);
    }

    #[test]
    fn extract_parse_round_trip() {
        let mut t = find_tables(&exe(), 64).unwrap();
        t.len[0] = 4;
        let sec = |ch: u8, audio: bool, fill: u8| { let mut s = [fill; 2352]; s[17] = ch; s[18] = if audio { 0x64 } else { 0x08 }; s[19] = 1; s };
        let secs = [sec(0, true, 1), sec(1, true, 2), sec(0, false, 3), sec(0, true, 4)];
        let mut read = |n: u32| secs.get(n as usize).copied().or(Some(sec(9, true, 0)));
        let side = extract(&t, 0, &mut read).unwrap();
        let p = parse(&side).unwrap();
        assert_eq!((p.lang, p.coding), (0, 1));
        assert_eq!(p.clips[0].len(), 2 * AREA);
        assert!(p.clips[0][..AREA].iter().all(|&b| b == 1) && p.clips[0][AREA..].iter().all(|&b| b == 4));
        assert_eq!(format(p.coding), (37800, 2));
    }

    #[test]
    fn silent_area() {
        for stereo in [true, false] {
            let mut out = Vec::new();
            XaDecoder::new(stereo).sector(&[0u8; AREA], &mut out);
            assert_eq!(out.len(), 4032);
            assert!(out.iter().all(|&s| s == 0));
        }
    }
}
