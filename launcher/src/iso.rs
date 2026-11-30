//! Minimal read-only ISO 9660 reader (primary volume descriptor + directory records). Drafted by the local model from
//! spec/iso.md, review fixes by Claude.
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Result};
use std::path::Path;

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

#[derive(Debug)]
pub struct Iso {
    file: File,
    pub volume_id: String,
    pub entries: Vec<IsoEntry>,
}

impl Iso {
    pub fn open(path: &Path) -> Result<Iso> {
        let mut file = File::open(path)?;
        let mut volume_id = String::new();
        let mut root_lba = 0u32;
        let mut root_size = 0u64;
        
        let mut sector = [0u8; VOLUME_DESCRIPTOR_SIZE];
        let mut found = false;
        
        // review fix (Claude): the Joliet tree (supplementary descriptor, type 2, escape "%/@" "%/C" "%/E" at 88) holds
        // the long names (L_30Bank_0.bze); the primary tree only 8.3 names. Joliet is preferred when present.
        let mut joliet = false;
        for i in 0..32 {
            file.seek(SeekFrom::Start(VOLUME_DESCRIPTOR_SECTOR * SECTOR_SIZE as u64 + i as u64 * SECTOR_SIZE as u64))?;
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
            iso.file.seek(SeekFrom::Start(entry.lba as u64 * SECTOR_SIZE as u64))?;
            iso.file.read_exact(&mut dir_data)?;
            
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
                if record_len < 34 || name_end > offset + record_len || name_len == 0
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
    
    pub fn copy_to(&mut self, e: &IsoEntry, out: &mut dyn std::io::Write, progress: &mut dyn FnMut(u64)) -> Result<()> {
        let mut buffer = vec![0u8; 1024 * 1024];
        let mut remaining = e.size;
        let mut total = 0u64;
        
        self.file.seek(SeekFrom::Start(e.lba as u64 * SECTOR_SIZE as u64))?;
        
        while remaining > 0 {
            let to_read = std::cmp::min(buffer.len() as u64, remaining) as usize;
            let bytes_read = self.file.read(&mut buffer[..to_read])?;
            if bytes_read == 0 {
                return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "image ends inside a file"));
            }
            out.write_all(&buffer[..bytes_read])?;
            total += bytes_read as u64;
            progress(total);
            remaining -= bytes_read as u64;
        }
        
        Ok(())
    }
}
