//! Minimal read-only ISO 9660 reader (primary volume descriptor + directory records). Drafted by the local model from
//! spec/iso.md, review fixes by Claude. Also reads raw CD images (2352-byte sectors, mode 1 or mode 2 form 1, as .bin or
//! a raw image named .iso) and a .cue sheet's first FILE (local-model draft 2026-11-30, rewritten in review).
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Result};
use std::path::{Path, PathBuf};

const SECTOR_SIZE: usize = 2048;
const VOLUME_DESCRIPTOR_SECTOR: u64 = 16;
const VOLUME_DESCRIPTOR_SIZE: usize = 2048;

#[derive(Debug)]
pub struct IsoEntry {
    pub path: String,
    pub lba: u32,
    pub size: u64,
    pub is_dir: bool,
}

/// where a sector's 2048 user bytes are: sector n at n * stride + data
#[derive(Debug, Clone, Copy)]
struct Layout { stride: u64, data: u64 }

/// the CD sync pattern that starts every raw sector
const SYNC: [u8; 12] = [0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0];

/// a .cue sheet: the image named by its first FILE line, a plain file name in the sheet's folder (QA 2026-12-02: a UTF-8
/// BOM and any text encoding are read; a name with a folder part or an absolute path is refused, so a sheet cannot point
/// outside its folder; the exact name first, then the same name in any letter case in that folder, as rips made on
/// Windows often name "GAME.BIN" for game.bin)
fn cue_target(path: &Path) -> Result<PathBuf> {
    let bytes = std::fs::read(path)?;
    let text = String::from_utf8_lossy(&bytes);
    let bad = |m: &str| std::io::Error::new(std::io::ErrorKind::InvalidData, m.to_string());
    let line = text.lines().map(|l| l.trim_start_matches('\u{feff}').trim_start())
        .find(|l| l.get(..4).is_some_and(|k| k.eq_ignore_ascii_case("FILE"))).ok_or_else(|| bad("no FILE line in the cue sheet"))?;
    let rest = line[4..].trim_start();   // the first four bytes are ASCII (FILE)
    let name = match rest.strip_prefix('"') {
        Some(q) => q.split('"').next().unwrap_or(""),
        None => rest.split_whitespace().next().unwrap_or(""),
    };
    if name.is_empty() { return Err(bad("no FILE line in the cue sheet")); }
    if name.contains(['/', '\\', ':']) || name == "." || name == ".." || Path::new(name).is_absolute() {
        return Err(bad("the cue sheet's FILE must name a file in the sheet's own folder"));
    }
    let dir = path.parent().unwrap_or(Path::new(""));
    let exact = dir.join(name);
    if exact.is_file() { return Ok(exact); }
    let list = if dir.as_os_str().is_empty() { Path::new(".") } else { dir };
    if let Ok(es) = std::fs::read_dir(list) {
        for e in es.flatten() {
            if e.file_name().to_string_lossy().eq_ignore_ascii_case(name) && e.path().is_file() { return Ok(dir.join(e.file_name())); }
        }
    }
    Ok(exact)
}

#[derive(Debug)]
pub struct Iso {
    file: File,
    layout: Layout,
    pub volume_id: String,
    pub entries: Vec<IsoEntry>,
}

impl Iso {
    pub fn open(path: &Path) -> Result<Iso> {
        let target = if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("cue")) { cue_target(path)? } else { path.to_path_buf() };
        let mut file = File::open(&target)?;
        let mut head = [0u8; 16];
        file.read_exact(&mut head)?;
        let layout = if head[..12] == SYNC {
            match head[15] {
                1 => Layout { stride: 2352, data: 16 },
                2 => Layout { stride: 2352, data: 24 },
                _ => return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "unsupported CD sector mode")),
            }
        } else { Layout { stride: SECTOR_SIZE as u64, data: 0 } };
        let mut volume_id = String::new();
        let mut root_lba = 0u32;
        let mut root_size = 0u64;
        
        let mut sector = [0u8; VOLUME_DESCRIPTOR_SIZE];
        let mut found = false;
        
        // review fix (Claude): the Joliet tree (supplementary descriptor, type 2, escape "%/@" "%/C" "%/E" at 88) holds
        // the long names (L_30Bank_0.bze); the primary tree only 8.3 names. Joliet is preferred when present.
        let mut joliet = false;
        for i in 0..32 {
            file.seek(SeekFrom::Start((VOLUME_DESCRIPTOR_SECTOR + i as u64) * layout.stride + layout.data))?;
            file.read_exact(&mut sector)?;
            if &sector[1..6] != b"CD001" || sector[0] == 255 {
                break;
            }
            let is_joliet = sector[0] == 2 && sector[88] == b'%' && sector[89] == b'/' && matches!(sector[90], b'@' | b'C' | b'E');
            if (sector[0] == 1 && !found) || (is_joliet && !joliet) {
                if sector[0] == 1 { volume_id = String::from_utf8_lossy(&sector[40..72]).trim().to_string(); }
                root_lba = u32::from_le_bytes([sector[158], sector[159], sector[160], sector[161]]);   // root record at 156: extent at +2
                root_size = u64::from_le_bytes([sector[166], sector[167], sector[168], sector[169], 0, 0, 0, 0]);   // data length at +10
                found = true;
                joliet |= is_joliet;
            }
        }
        
        if !found {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "No valid primary volume descriptor found"));
        }
        
        let mut iso = Iso {
            file,
            layout,
            volume_id,
            entries: Vec::new(),
        };
        
        let mut visited = std::collections::HashSet::new();
        let mut stack = vec![IsoEntry {
            path: String::new(),
            lba: root_lba,
            size: root_size,
            is_dir: true,
        }];
        
        while let Some(entry) = stack.pop() {
            if visited.contains(&entry.lba) {
                continue;
            }
            visited.insert(entry.lba);
            
            let current_path = entry.path.clone();
            
            if entry.size > 16 << 20 { return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "directory too large")); }
            let mut dir_data = vec![0u8; entry.size as usize];
            iso.read_sectors(entry.lba as u64, &mut dir_data)?;
            
            let mut offset = 0;
            while offset < dir_data.len() {
                let record_len = dir_data[offset] as usize;
                if record_len == 0 {
                    offset = (offset + SECTOR_SIZE) & !(SECTOR_SIZE - 1);
                    continue;
                }
                
                if offset + record_len > dir_data.len() {
                    break;
                }
                // review B8: a record shorter than the fixed part (33 bytes + name) is damaged; reading its fields
                // would go past the record (and past the buffer at the end); skip it (record_len >= 1, so this advances)
                if record_len < 34 {
                    offset += record_len;
                    continue;
                }
                
                let extent = u32::from_le_bytes([
                    dir_data[offset + 2],
                    dir_data[offset + 3],
                    dir_data[offset + 4],
                    dir_data[offset + 5],
                ]);
                let size = u64::from_le_bytes([
                    dir_data[offset + 10],
                    dir_data[offset + 11],
                    dir_data[offset + 12],
                    dir_data[offset + 13],
                    0, 0, 0, 0,
                ]);
                let is_dir = (dir_data[offset + 25] & 0x02) != 0;
                let name_len = dir_data[offset + 32] as usize;
                let name_start = offset + 33;
                let name_end = name_start + name_len;
                // review fix (Claude): "." and ".." are the single bytes 0x00 / 0x01; the name must lie inside the record
                if name_end > offset + record_len || name_len == 0
                    || (name_len == 1 && dir_data[name_start] <= 1) {
                    offset += record_len;
                    continue;
                }
                let nb = &dir_data[name_start..name_end];
                let raw = if joliet {
                    char::decode_utf16(nb.chunks(2).map(|c| u16::from_be_bytes([c[0], *c.get(1).unwrap_or(&0)]))).map(|c| c.unwrap_or('?')).collect::<String>()
                } else { String::from_utf8_lossy(nb).into_owned() };
                let name = raw.split(';').next().unwrap_or("").trim_end_matches('.').to_string();
                
                let mut full_path = current_path.clone();
                if !full_path.is_empty() {
                    full_path.push('/');
                }
                full_path.push_str(&name);
                
                if is_dir {
                    stack.push(IsoEntry {
                        path: full_path.clone(),
                        lba: extent,
                        size,
                        is_dir: true,
                    });
                }
                
                iso.entries.push(IsoEntry {
                    path: full_path,
                    lba: extent,
                    size,
                    is_dir,
                });
                
                offset += record_len;
            }
        }
        
        Ok(iso)
    }
    
    pub fn find(&self, path: &str) -> Option<&IsoEntry> {
        let normalized_path = path.trim_matches('/');
        self.entries.iter().find(|entry| {
            entry.path.eq_ignore_ascii_case(normalized_path)
        })
    }
    
    /// a whole 2352-byte sector of a raw image (CD-XA audio needs the subheader and the form-2 area); None for an
    /// image of 2048-byte sectors, which cannot hold XA audio (hand-written 2026-11-30, PS1 speech import)
    pub fn raw_sector(&mut self, lba: u32) -> Option<[u8; 2352]> {
        if self.layout.stride != 2352 { return None; }
        let mut s = [0u8; 2352];
        self.file.seek(SeekFrom::Start(lba as u64 * 2352)).ok()?;
        self.file.read_exact(&mut s).ok()?;
        Some(s)
    }

    /// the user data of consecutive sectors from `lba` into `out` (any length)
    fn read_sectors(&mut self, lba: u64, out: &mut [u8]) -> Result<()> {
        let Layout { stride, data } = self.layout;
        if stride == SECTOR_SIZE as u64 {
            self.file.seek(SeekFrom::Start(lba * stride))?;
            return self.file.read_exact(out);
        }
        for (n, piece) in out.chunks_mut(SECTOR_SIZE).enumerate() {
            self.file.seek(SeekFrom::Start((lba + n as u64) * stride + data))?;
            self.file.read_exact(piece)?;
        }
        Ok(())
    }

    pub fn copy_to(&mut self, e: &IsoEntry, out: &mut dyn std::io::Write, progress: &mut dyn FnMut(u64)) -> Result<()> {
        // 512 sectors per read (1 MiB of user data)
        let mut buffer = vec![0u8; 512 * SECTOR_SIZE];
        let mut done = 0u64;
        while done < e.size {
            let n = std::cmp::min(buffer.len() as u64, e.size - done) as usize;
            self.read_sectors(e.lba as u64 + done / SECTOR_SIZE as u64, &mut buffer[..n]).map_err(|err| {
                if err.kind() == std::io::ErrorKind::UnexpectedEof {
                    std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "image ends inside a file")
                } else { err }
            })?;
            out.write_all(&buffer[..n])?;
            done += n as u64;
            progress(done);
        }
        Ok(())
    }
}

#[cfg(test)]
mod raw_tests {
    /// a 20-sector image: PVD at 16 (volume TEST, root at 18), terminator at 17, root dir at 18 with ".", ".." and
    /// A.TXT;1 (extent 19, 5 bytes), "hello" at 19; written cooked or as raw mode 1 / mode 2 form 1 sectors
    fn image(mode: u8) -> Vec<u8> {
        let mut sec = vec![[0u8; 2048]; 20];
        sec[16][0] = 1; sec[16][1..6].copy_from_slice(b"CD001"); sec[16][40..72].copy_from_slice(b"TEST                            ");
        sec[16][158] = 18; sec[16][166..168].copy_from_slice(&2048u16.to_le_bytes());
        sec[17][0] = 255; sec[17][1..6].copy_from_slice(b"CD001");
        let mut rec = |off: usize, extent: u8, size: u32, dir: bool, name: &[u8]| {
            let len = 33 + name.len() + (name.len() + 1) % 2;
            let r = &mut sec[18][off..off + len];
            r[0] = len as u8; r[2] = extent; r[10..14].copy_from_slice(&size.to_le_bytes());
            r[25] = if dir { 2 } else { 0 }; r[32] = name.len() as u8; r[33..33 + name.len()].copy_from_slice(name);
            off + len
        };
        let o = rec(0, 18, 2048, true, &[0]);
        let o = rec(o, 18, 2048, true, &[1]);
        rec(o, 19, 5, false, b"A.TXT;1");
        sec[19][..5].copy_from_slice(b"hello");
        let mut out = Vec::new();
        for s in &sec {
            if mode == 0 { out.extend_from_slice(s); continue; }
            let mut raw = vec![0u8; 2352];
            raw[..12].copy_from_slice(&super::SYNC);
            raw[15] = mode;
            let at = if mode == 1 { 16 } else { 24 };
            raw[at..at + 2048].copy_from_slice(s);
            out.extend_from_slice(&raw);
        }
        out
    }

    fn check(path: &std::path::Path) {
        let mut iso = super::Iso::open(path).unwrap();
        assert_eq!(iso.volume_id, "TEST");
        let e = iso.find("A.TXT").expect("A.TXT listed");
        let e = super::IsoEntry { path: e.path.clone(), lba: e.lba, size: e.size, is_dir: e.is_dir };
        let mut v = Vec::new();
        iso.copy_to(&e, &mut v, &mut |_| {}).unwrap();
        assert_eq!(v, b"hello");
    }

    #[test]
    fn cooked_raw_and_cue() {
        let d = std::env::temp_dir().join(format!("rn-isoraw-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        for (mode, name) in [(0u8, "c.iso"), (1, "m1.iso"), (2, "img.bin")] {
            std::fs::write(d.join(name), image(mode)).unwrap();
            check(&d.join(name));
        }
        std::fs::write(d.join("img.cue"), "FILE \"img.bin\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n").unwrap();
        check(&d.join("img.cue"));
        // QA 2026-12-02: a BOM, a multi-byte character across byte 4, an upper-case name, Latin-1 text
        std::fs::write(d.join("bom.cue"), "\u{feff}FILE \"img.bin\" BINARY\n").unwrap();
        check(&d.join("bom.cue"));
        std::fs::write(d.join("u8.cue"), "ab\u{20ac}x\nREM \u{e4}\nFILE img.bin BINARY\n").unwrap();
        check(&d.join("u8.cue"));
        std::fs::write(d.join("up.cue"), "FILE \"IMG.BIN\" BINARY\n").unwrap();
        check(&d.join("up.cue"));
        std::fs::write(d.join("l1.cue"), b"REM COMMENT \"Tr\xe4ume\"\nFILE \"img.bin\" BINARY\n").unwrap();
        check(&d.join("l1.cue"));
        // a sheet cannot point outside its folder
        for bad in ["../img.bin", "/etc/passwd", "sub/img.bin", "..\\img.bin", "C:img.bin"] {
            std::fs::write(d.join("bad.cue"), format!("FILE \"{bad}\" BINARY\n")).unwrap();
            assert!(super::Iso::open(&d.join("bad.cue")).is_err(), "{bad} accepted");
        }
        let _ = std::fs::remove_dir_all(&d);
    }
}
