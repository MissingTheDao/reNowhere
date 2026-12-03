//! ps1speech-extract <raw .bin> <exe file> <file lba> <file sectors> <lang> <out> [decoded.raw]: one language's
//! speech sidecar (formats::ps1speech) from a raw (2352-byte sector) PS1 image; test tool for the importer step.
use std::io::{Read, Seek, SeekFrom};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.len() < 7 { eprintln!("usage: ps1speech-extract <raw.bin> <exe> <lba> <sectors> <lang> <out> [decoded.raw]"); std::process::exit(2); }
    let num = |s: &str| s.parse::<u32>().unwrap_or_else(|_| { eprintln!("bad number {s}"); std::process::exit(2) });
    let (lba, nsec, lang) = (num(&a[3]), num(&a[4]), num(&a[5]) as u8);
    let exe = std::fs::read(&a[2]).expect("exe");
    let t = formats::ps1speech::find_tables(&exe, nsec).unwrap_or_else(|e| { eprintln!("{e:?}"); std::process::exit(1) });
    let mut f = std::fs::File::open(&a[1]).expect("image");
    let mut read = |n: u32| -> Option<[u8; 2352]> {
        let mut s = [0u8; 2352];
        f.seek(SeekFrom::Start((lba + n) as u64 * 2352)).ok()?;
        f.read_exact(&mut s).ok()?;
        Some(s)
    };
    let side = formats::ps1speech::extract(&t, lang, &mut read).unwrap_or_else(|e| { eprintln!("{e:?}"); std::process::exit(1) });
    std::fs::write(&a[6], &side).expect("write");
    let p = formats::ps1speech::parse(&side).expect("parse");
    println!("lang {} coding {:#x} {:?} clips {} bytes {}", p.lang, p.coding, formats::ps1speech::format(p.coding), p.clips.len(), side.len());
    if let Some(dec) = a.get(7) {
        let mut out = Vec::new();
        for c in &p.clips {
            let mut d = formats::ps1speech::XaDecoder::new(p.coding & 1 != 0);
            for area in c.chunks_exact(2304) { d.sector(area, &mut out); }
        }
        std::fs::write(dec, out.iter().flat_map(|s| s.to_le_bytes()).collect::<Vec<u8>>()).expect("write decoded");
    }
}
