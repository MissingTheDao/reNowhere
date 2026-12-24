//! ZIP extraction in process (0.4.0 goal "Launcher without System32 tar/curl": the Python zip was unpacked by
//! System32\tar.exe, which stock Wine and older Windows don't have). Stored and deflate entries (flate2, already in the
//! workspace through png), no ZIP64, no encryption; names are checked so nothing lands outside `dest`.
//! Drafted by the local model (header parsing kept); reworked by Claude: entry sizes, the reader ownership, short files,
//! ZIP64 refusal, the tests' own zip writer.
use flate2::read::DeflateDecoder;
use flate2::Crc;
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom, Write};
use std::path::Path;

const EOCD_SIG: u32 = 0x0605_4b50;
const CDH_SIG: u32 = 0x0201_4b50;
const LFH_SIG: u32 = 0x0403_4b50;

fn u16_at(b: &[u8], o: usize) -> u16 { u16::from_le_bytes([b[o], b[o + 1]]) }
fn u32_at(b: &[u8], o: usize) -> u32 { u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) }

struct Entry { name: String, method: u16, crc: u32, csize: u32, usize_: u32, local: u32 }

/// the entry name as a relative path of plain components ('\' counts as '/'); a trailing '/' marks a folder
fn check_name(raw: &[u8], utf8: bool) -> Result<String, String> {
    let s = if utf8 { std::str::from_utf8(raw).map_err(|_| "a file name in the archive is not UTF-8".to_string())? }
            else if raw.is_ascii() { std::str::from_utf8(raw).unwrap() }
            else { return Err("a file name in the archive is not ASCII".into()) };
    let s = s.replace('\\', "/");
    let body = s.strip_suffix('/').unwrap_or(&s);
    if body.is_empty() || s.starts_with('/') || s.contains(':')
        || body.split('/').any(|c| c.trim().is_empty() || c == "." || c == "..") {
        return Err(format!("unsafe file name in the archive: {s}"));
    }
    Ok(s)
}

/// extracts `zip` into `dest` (which exists); returns the number of files written. On an error the caller removes dest.
pub fn extract(zip: &Path, dest: &Path) -> Result<u64, String> {
    let io = |e: std::io::Error| format!("reading the archive: {e}");
    let mut f = BufReader::new(File::open(zip).map_err(io)?);
    let len = f.seek(SeekFrom::End(0)).map_err(io)?;
    let tail_len = len.min(65557);
    f.seek(SeekFrom::Start(len - tail_len)).map_err(io)?;
    let mut tail = Vec::with_capacity(tail_len as usize);
    f.read_to_end(&mut tail).map_err(io)?;
    let at = (0..tail.len().saturating_sub(21)).rev().find(|&i| u32_at(&tail, i) == EOCD_SIG)
        .ok_or("not a zip archive (no end record)")?;
    let e = &tail[at..];
    let (disk, cd_disk, on_disk, total) = (u16_at(e, 4), u16_at(e, 6), u16_at(e, 8), u16_at(e, 10));
    let (cd_size, cd_off) = (u32_at(e, 12), u32_at(e, 16));
    if on_disk == 0xffff || total == 0xffff || cd_size == u32::MAX || cd_off == u32::MAX {
        return Err("ZIP64 archives are not supported".into());
    }
    if disk != 0 || cd_disk != 0 || on_disk != total { return Err("multi-part zip archives are not supported".into()); }
    if cd_off as u64 + cd_size as u64 > len - tail_len + at as u64 { return Err("broken zip archive (directory)".into()); }

    f.seek(SeekFrom::Start(cd_off as u64)).map_err(io)?;
    let mut entries = Vec::with_capacity(total as usize);
    for _ in 0..total {
        let mut h = [0u8; 46];
        f.read_exact(&mut h).map_err(io)?;
        if u32_at(&h, 0) != CDH_SIG { return Err("broken zip archive (directory entry)".into()); }
        let (flags, method) = (u16_at(&h, 8), u16_at(&h, 10));
        let (nl, xl, cl) = (u16_at(&h, 28) as usize, u16_at(&h, 30) as usize, u16_at(&h, 32) as usize);
        let mut rest = vec![0u8; nl + xl + cl];
        f.read_exact(&mut rest).map_err(io)?;
        if flags & 1 != 0 { return Err("encrypted zip entries are not supported".into()); }
        if method != 0 && method != 8 { return Err(format!("zip compression method {method} is not supported")); }
        let (csize, usize_, local) = (u32_at(&h, 20), u32_at(&h, 24), u32_at(&h, 42));
        if csize == u32::MAX || usize_ == u32::MAX || local == u32::MAX { return Err("ZIP64 archives are not supported".into()); }
        entries.push(Entry { name: check_name(&rest[..nl], flags & 0x800 != 0)?, method, crc: u32_at(&h, 16), csize, usize_, local });
    }

    let mut files = 0u64;
    let mut buf = vec![0u8; 64 * 1024];
    for en in entries {
        let path = dest.join(en.name.trim_end_matches('/'));
        if en.name.ends_with('/') {
            std::fs::create_dir_all(&path).map_err(|e| format!("creating {}: {e}", path.display()))?;
            continue;
        }
        f.seek(SeekFrom::Start(en.local as u64)).map_err(io)?;
        let mut h = [0u8; 30];
        f.read_exact(&mut h).map_err(io)?;
        if u32_at(&h, 0) != LFH_SIG { return Err(format!("broken zip archive (entry {})", en.name)); }
        f.seek(SeekFrom::Current(u16_at(&h, 26) as i64 + u16_at(&h, 28) as i64)).map_err(io)?;
        if let Some(p) = path.parent() { std::fs::create_dir_all(p).map_err(|e| format!("creating {}: {e}", p.display()))?; }
        let mut out = File::create(&path).map_err(|e| format!("creating {}: {e}", path.display()))?;
        let raw = (&mut f).take(en.csize as u64);
        let mut src: Box<dyn Read + '_> = if en.method == 8 { Box::new(DeflateDecoder::new(raw)) } else { Box::new(raw) };
        let (mut crc, mut n_out) = (Crc::new(), 0u64);
        loop {
            let n = src.read(&mut buf).map_err(|e| format!("unpacking {}: {e}", en.name))?;
            if n == 0 { break; }
            crc.update(&buf[..n]);
            n_out += n as u64;
            if n_out > en.usize_ as u64 { break; }
            out.write_all(&buf[..n]).map_err(|e| format!("writing {}: {e}", path.display()))?;
        }
        if n_out != en.usize_ as u64 || crc.sum() != en.crc {
            return Err(format!("{} in the archive is damaged (size or checksum)", en.name));
        }
        files += 1;
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::extract;
    use flate2::write::DeflateEncoder;
    use flate2::{Compression, Crc};
    use std::io::Write;
    use std::path::PathBuf;

    /// (name, data, deflate, crc override) -> a zip archive with a central directory
    fn zip_of(items: &[(&str, &[u8], bool, Option<u32>)]) -> Vec<u8> {
        let (mut z, mut cd) = (Vec::new(), Vec::new());
        for (name, data, deflate, crc_over) in items {
            let mut c = Crc::new();
            c.update(data);
            let crc = crc_over.unwrap_or(c.sum());
            let body = if *deflate {
                let mut e = DeflateEncoder::new(Vec::new(), Compression::default());
                e.write_all(data).unwrap();
                e.finish().unwrap()
            } else { data.to_vec() };
            let method: u16 = if *deflate { 8 } else { 0 };
            let off = z.len() as u32;
            for v in [0x0403_4b50u32.to_le_bytes().to_vec(), 20u16.to_le_bytes().to_vec(), 0u16.to_le_bytes().to_vec(),
                      method.to_le_bytes().to_vec(), 0u32.to_le_bytes().to_vec(), crc.to_le_bytes().to_vec(),
                      (body.len() as u32).to_le_bytes().to_vec(), (data.len() as u32).to_le_bytes().to_vec(),
                      (name.len() as u16).to_le_bytes().to_vec(), 0u16.to_le_bytes().to_vec()] { z.extend(v); }
            z.extend(name.as_bytes());
            z.extend(&body);
            for v in [0x0201_4b50u32.to_le_bytes().to_vec(), 20u16.to_le_bytes().to_vec(), 20u16.to_le_bytes().to_vec(),
                      0u16.to_le_bytes().to_vec(), method.to_le_bytes().to_vec(), 0u32.to_le_bytes().to_vec(),
                      crc.to_le_bytes().to_vec(), (body.len() as u32).to_le_bytes().to_vec(),
                      (data.len() as u32).to_le_bytes().to_vec(), (name.len() as u16).to_le_bytes().to_vec(),
                      [0u8; 12].to_vec(), off.to_le_bytes().to_vec()] { cd.extend(v); }
            cd.extend(name.as_bytes());
        }
        let cd_off = z.len() as u32;
        z.extend(&cd);
        let n = items.len() as u16;
        for v in [0x0605_4b50u32.to_le_bytes().to_vec(), [0u8; 4].to_vec(), n.to_le_bytes().to_vec(), n.to_le_bytes().to_vec(),
                  (cd.len() as u32).to_le_bytes().to_vec(), cd_off.to_le_bytes().to_vec(), 0u16.to_le_bytes().to_vec()] { z.extend(v); }
        z
    }

    fn run(tag: &str, bytes: &[u8]) -> (Result<u64, String>, PathBuf) {
        let base = std::env::temp_dir().join(format!("rn-unzip-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("out")).unwrap();
        std::fs::write(base.join("a.zip"), bytes).unwrap();
        (extract(&base.join("a.zip"), &base.join("out")), base)
    }

    #[test]
    fn stored_and_deflated() {
        let big: Vec<u8> = (0..200_000u32).map(|i| (i * 7 % 251) as u8).collect();
        let (r, base) = run("ok", &zip_of(&[("sub/", b"", false, None), ("a.txt", b"hello", false, None),
                                            ("sub/b.bin", &big, true, None)]));
        assert_eq!(r, Ok(2));
        assert_eq!(std::fs::read(base.join("out/a.txt")).unwrap(), b"hello");
        assert_eq!(std::fs::read(base.join("out/sub/b.bin")).unwrap(), big);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn refusals() {
        // nothing to extract must fail: an empty file and a file that is not a zip
        for (tag, bytes) in [("empty", Vec::new()), ("zeros", vec![0u8; 100])] {
            let (r, base) = run(tag, &bytes);
            assert!(r.is_err(), "{tag}: {r:?}");
            let _ = std::fs::remove_dir_all(&base);
        }
        for (tag, name) in [("dotdot", "../evil"), ("abs", "/evil"), ("drive", "C:/evil"), ("back", "a\\..\\evil")] {
            let (r, base) = run(tag, &zip_of(&[(name, b"x", false, None)]));
            assert!(r.as_ref().is_err_and(|e| e.contains("unsafe")), "{tag}: {r:?}");
            assert!(!base.join("evil").exists());
            let _ = std::fs::remove_dir_all(&base);
        }
        let (r, base) = run("crc", &zip_of(&[("a.txt", b"hello", true, Some(1))]));
        assert!(r.as_ref().is_err_and(|e| e.contains("damaged")), "{r:?}");
        let _ = std::fs::remove_dir_all(&base);
    }
}

/// a real archive against Python's zipfile (RENOWHERE_TEST_ZIP=<zip>, RENOWHERE_TEST_OUT=<empty folder>; then compare
/// the folder with `python3 -m zipfile -e`): cargo test --release unzip::real -- --ignored
#[cfg(test)]
mod real {
    #[test]
    #[ignore]
    fn real_archive() {
        let z = std::env::var("RENOWHERE_TEST_ZIP").expect("RENOWHERE_TEST_ZIP");
        let o = std::path::PathBuf::from(std::env::var("RENOWHERE_TEST_OUT").expect("RENOWHERE_TEST_OUT"));
        std::fs::create_dir_all(&o).unwrap();
        println!("files {}", super::extract(std::path::Path::new(&z), &o).unwrap());
    }
}
