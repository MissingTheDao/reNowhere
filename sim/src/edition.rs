//! bugs.exe editions (tools/edition.py): the port's code uses the US v1.6 executable's code addresses. The Europe v1.0
//! executable has the same data layout and file offsets, but its code sits elsewhere, so the code pointers stored in its
//! .rdata/.data are translated to the US addresses when the data is loaded (exact rows of tools/editions/eu10.tsv; a
//! pointer without a row is a build error). The translated data must then equal the US data except the double at
//! 0x45ca00 (US 2/3, EU 10/17), checked by a hash at load.
//! Drafted by the local model from a spec; fixed in review (hash over all regions, reloc RVA to file offset, borrows).
use std::collections::HashMap;

pub const EU10_MAP: &str = include_str!("../../tools/editions/eu10.tsv");

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Edition {
    Us16,
    Eu10,
}

const US16_FNV: u64 = 0xc818a264de69a0b4;
const EU10_FNV: u64 = 0xa0940cad6da7672d;

/// FNV-1a 64 (the launcher's file hash)
pub fn fnv1a64(d: &[u8]) -> u64 {
    fnv_more(0xcbf29ce484222325, d)
}

fn fnv_more(mut h: u64, d: &[u8]) -> u64 {
    for &b in d {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

/// the edition of a bugs.exe by the hash of the whole file; None = not a supported executable
pub fn identify(exe: &[u8]) -> Option<Edition> {
    match fnv1a64(exe) {
        US16_FNV => Some(Edition::Us16),
        EU10_FNV => Some(Edition::Eu10),
        _ => None,
    }
}

/// edition code pointer -> US code pointer (exact values only, no ranges)
pub struct CodeMap {
    ptr: HashMap<u32, u32>,
}

impl CodeMap {
    /// the `ptr` rows of a map: "ptr\t<us hex>\t<edition hex>"; comments and other row kinds are skipped
    pub fn parse(tsv: &str) -> CodeMap {
        let mut ptr = HashMap::new();
        for line in tsv.lines() {
            let f: Vec<&str> = line.split('\t').collect();
            if f.len() >= 3 && f[0] == "ptr" {
                let us = u32::from_str_radix(f[1], 16).expect("edition map: bad US address");
                let ed = u32::from_str_radix(f[2], 16).expect("edition map: bad edition address");
                ptr.insert(ed, us);
            }
        }
        CodeMap { ptr }
    }

    pub fn ed2us(&self, a: u32) -> Option<u32> {
        self.ptr.get(&a).copied()
    }
}

/// fnv1a64 of the US data regions with the 8 bytes at 0x45ca00 zeroed: every edition's translated data hashes to this
pub const US_DATA_MASKED_FNV: u64 = 0xe68639c6dcd3373b;
const MASK: (u32, u32) = (0x45ca00, 0x45ca08);

/// fnv1a64 over the regions in order with [0x45ca00, 0x45ca08) taken as zeros
pub fn data_masked_fnv(regions: &[(u32, Vec<u8>)]) -> u64 {
    let mut h = fnv1a64(&[]);
    for (va, bytes) in regions {
        for (i, &b) in bytes.iter().enumerate() {
            let a = va.wrapping_add(i as u32);
            h = fnv_more(h, &[if a >= MASK.0 && a < MASK.1 { 0 } else { b }]);
        }
    }
    h
}

fn u16_at(d: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([d[o], d[o + 1]])
}

fn u32_at(d: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([d[o], d[o + 1], d[o + 2], d[o + 3]])
}

/// The relocated dword addresses (VAs) of a PE32 image: base relocation directory, HIGHLOW (type 3) entries only.
pub fn relocs(exe: &[u8]) -> Vec<u32> {
    let nt = u32_at(exe, 0x3c) as usize;
    let nsec = u16_at(exe, nt + 6) as usize;
    let opt = nt + 24;
    let size_opt = u16_at(exe, nt + 20) as usize;
    let base = u32_at(exe, opt + 28);
    let (rva, size) = (u32_at(exe, opt + 136), u32_at(exe, opt + 140));
    // the directory's file offset through the section table
    let sec = opt + size_opt;
    let off = (0..nsec)
        .map(|i| sec + 40 * i)
        .find_map(|s| {
            let (vsz, va, raw) = (u32_at(exe, s + 8), u32_at(exe, s + 12), u32_at(exe, s + 20));
            (rva >= va && rva < va + vsz).then(|| (raw + rva - va) as usize)
        })
        .expect("bugs.exe: no section holds the relocation directory");
    let (mut p, end) = (off, off + size as usize);
    let mut out = Vec::new();
    while p + 8 <= end {
        let (page, bsize) = (u32_at(exe, p), u32_at(exe, p + 4) as usize);
        if bsize < 8 {
            break;
        }
        for i in 0..(bsize - 8) / 2 {
            let e = u16_at(exe, p + 8 + 2 * i);
            if e >> 12 == 3 {
                out.push(base + page + (e & 0xfff) as u32);
            }
        }
        p += bsize;
    }
    out
}

/// Code pointers in the loaded data regions -> US addresses (every relocated dword whose value is in .text). Err: a
/// pointer without a row (the map is incomplete) or translated data that differs from the US data (review 2026-12-01:
/// an error the caller reports, not a panic).
pub fn to_us(regions: &mut [(u32, Vec<u8>)], exe: &[u8], map: &CodeMap) -> Result<(), String> {
    for r in relocs(exe) {
        for (va, bytes) in regions.iter_mut() {
            if r >= *va && (r - *va) as usize + 4 <= bytes.len() {
                let o = (r - *va) as usize;
                let v = u32_at(bytes, o);
                if (0x401000..0x45c000).contains(&v) {
                    let u = map.ed2us(v).ok_or_else(|| format!("bugs.exe: code pointer {v:#x} at {r:#x} has no US address"))?;
                    bytes[o..o + 4].copy_from_slice(&u.to_le_bytes());
                }
            }
        }
    }
    let h = data_masked_fnv(regions);
    if h != US_DATA_MASKED_FNV { return Err(format!("bugs.exe data does not match the US data after translation (hash {h:#x})")); }
    Ok(())
}

/// Set-1 scan code of a character on a US QWERTY keyboard, as Win32 OemKeyScan returns it: scan code | shift state << 16
/// (letters a-z, A-Z with Shift, digits, space); 0xffff_ffff when no key types it.
pub fn qwerty_scan(ch: u32) -> u32 {
    const LETTERS: [u8; 26] = [0x1e, 0x30, 0x2e, 0x20, 0x12, 0x21, 0x22, 0x23, 0x17, 0x24, 0x25, 0x26, 0x32, 0x31,
                               0x18, 0x19, 0x10, 0x13, 0x1f, 0x14, 0x16, 0x2f, 0x11, 0x2d, 0x15, 0x2c];
    match char::from_u32(ch) {
        Some(c @ 'a'..='z') => LETTERS[c as usize - 'a' as usize] as u32,
        Some(c @ 'A'..='Z') => LETTERS[c as usize - 'A' as usize] as u32 | 0x1_0000,
        Some(c @ '1'..='9') => 0x02 + (c as u32 - '1' as u32),
        Some('0') => 0x0b,
        Some(' ') => 0x39,
        _ => 0xffff_ffff,
    }
}

/// OemKeyScan through a keyboard layout: `key_pos(c)` = the US key at the place of the key that types the lower-case
/// `c` (None = no such key); the shift bit follows `ch`'s case.
pub fn scan_via(ch: u32, key_pos: impl Fn(char) -> Option<char>) -> u32 {
    let Some(c) = char::from_u32(ch) else { return 0xffff_ffff };
    let shift = if c.is_ascii_uppercase() { 0x1_0000 } else { 0 };
    match key_pos(c.to_ascii_lowercase()).map(|k| qwerty_scan(k as u32)) {
        Some(0xffff_ffff) | None => 0xffff_ffff,
        Some(sc) => sc | shift,
    }
}

static REC_MAP: std::sync::OnceLock<Option<(CodeMap, u32)>> = std::sync::OnceLock::new();

/// A gate recording of another edition's original (its memory as that exe ran) -> the US code addresses the port uses:
/// every aligned dword inside the exe image (its globals) that is exactly one of the edition's code pointers (the map's
/// ptr rows) becomes the US one; other values stay (advisor 2026-12-01: translate EU recordings, do not mask). Heap words
/// are never translated: the game keeps no code pointers there, and fixed-point data can equal a code address (B04 step
/// 74: a part matrix word 0x0042f58d; the US and EU recordings hold the same heap words, 2026-12-01). The edition is the
/// game folder's exe's (GAMEDIR, as gatehost::exe_data); a US exe leaves every recording unchanged.
pub fn recording_to_us(regs: &mut [(u32, Vec<u8>)]) {
    let map = REC_MAP.get_or_init(|| {
        let dir = std::env::var("GAMEDIR").unwrap_or_else(|_| "../run/game/bin".into());
        let d = std::fs::read(std::path::Path::new(&dir).join("bugs.exe")).ok()?;
        let pe = u32_at(&d, 0x3c) as usize;
        let image_end = u32_at(&d, pe + 0x34).wrapping_add(u32_at(&d, pe + 0x50));
        (identify(&d) == Some(Edition::Eu10)).then(|| (CodeMap::parse(EU10_MAP), image_end))
    });
    let Some((m, image_end)) = map else { return };
    for (base, bytes) in regs.iter_mut() {
        let mut i = ((4 - (*base % 4)) % 4) as usize;
        while i + 4 <= bytes.len() && base.wrapping_add(i as u32) < *image_end {
            let v = u32_at(bytes, i);
            if (0x401000..0x45c000).contains(&v) {
                if let Some(u) = m.ed2us(v) { bytes[i..i + 4].copy_from_slice(&u.to_le_bytes()); }
            }
            i += 4;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fnv() {
        assert_eq!(fnv1a64(b""), 0xcbf29ce484222325);
        assert_eq!(fnv1a64(b"a"), 0xaf63dc4c8601ec8c);
    }

    #[test]
    fn parse_ptr_rows_only() {
        let m = CodeMap::parse("# head\nblk\t00401000\t00401000\t10\nptr\t0042aaa0\t0042ab80\niat\t009cc27c\t009cc280\tX\n");
        assert_eq!(m.ed2us(0x42ab80), Some(0x42aaa0));
        assert_eq!(m.ed2us(0x401000), None);
        assert_eq!(m.ed2us(0x9cc280), None);
    }

    /// LOCAL (RENOWHERE_TEST_EU_EXE = the Europe v1.0 bugs.exe; skipped without it): the data translates; a map without
    /// one of the pointers it needs gives an error naming it, not a panic (review 2026-12-01)
    #[test]
    fn eu_exe_translates_or_says_why() {
        let Ok(p) = std::env::var("RENOWHERE_TEST_EU_EXE") else { return };
        let d = std::fs::read(p).unwrap();
        let regions = || vec![(0x45c000u32, d[0x5a800..0x5a800 + 0x12e7].to_vec()), (0x45e000, d[0x5bc00..0x5bc00 + 0x53a00].to_vec())];
        assert_eq!(to_us(&mut regions(), &d, &CodeMap::parse(EU10_MAP)), Ok(()));
        // the row of the first code pointer in the exe's initialized data (0x45cd04 = Europe 0x45219a -> US 0x451ffa)
        let short = EU10_MAP.replacen("ptr\t00451ffa\t0045219a\n", "", 1);
        assert!(short.len() < EU10_MAP.len());
        let e = to_us(&mut regions(), &d, &CodeMap::parse(&short)).unwrap_err();
        assert!(e.contains("0x45219a") && e.contains("has no US address"), "{e}");
    }

    #[test]
    fn eu_map_parses() {
        assert!(CodeMap::parse(EU10_MAP).ptr.len() > 800);
    }

    #[test]
    fn oem_key_scan() {
        assert_eq!(qwerty_scan('a' as u32), 0x1e);
        assert_eq!(qwerty_scan('Q' as u32), 0x1_0010);
        assert_eq!(qwerty_scan('!' as u32), 0xffff_ffff);
        let azerty = |c: char| Some(match c { 'a' => 'q', 'q' => 'a', 'z' => 'w', 'w' => 'z', 'm' => ';', x => x });
        assert_eq!(scan_via('a' as u32, azerty), 0x10);
        assert_eq!(scan_via('q' as u32, azerty), 0x1e);
        assert_eq!(scan_via('m' as u32, azerty), 0xffff_ffff);
        assert_eq!(scan_via('a' as u32, |c| Some(c)), 0x1e);
    }

    #[test]
    fn mask() {
        let a = vec![(0x45c9f8u32, vec![1u8; 24])];
        let mut b = a.clone();
        b[0].1[8] = 9; // 0x45ca00, inside the mask
        assert_eq!(data_masked_fnv(&a), data_masked_fnv(&b));
        b[0].1[16] = 9; // 0x45ca08, outside
        assert_ne!(data_masked_fnv(&a), data_masked_fnv(&b));
    }
}
