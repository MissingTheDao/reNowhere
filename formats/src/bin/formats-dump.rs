//! formats-dump (Q09, model-drafted second draft; review fixes: pointer-cast hash loop removed, per-language errors
//! continue with the next language). Prints one line per item; diffed against port4/tools/formats_dump.py.
use std::collections::BTreeMap;
use std::env;
use std::io::{self, Write};
use std::fs;
use formats::{bze, loadscript, tim, tmd, anim, bank};

fn u32s(args: &[u8]) -> Vec<u32> {
    args.chunks_exact(4)
        .map(|c| u32::from_le_bytes(c.try_into().unwrap()))
        .collect()
}

fn clamp(c: &[u8], off: u32, size: u32) -> &[u8] {
    let start = off as usize;
    let end = start.saturating_add(size as usize);
    if start >= c.len() {
        return &[];
    }
    let end = end.min(c.len());
    &c[start..end]
}

fn fnv(b: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &byte in b {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn handle(
    out: &mut impl Write,
    decoded: &BTreeMap<u32, Vec<u8>>,
    ps1: bool,
    code: u8,
    op: u8,
    args: &[u8],
) {
    let v = u32s(args);
    let c3 = decoded.get(&3);
    let c4 = decoded.get(&4);

    match (code, op) {
        (0x29, 0x2a) => {
            let off = if v.is_empty() { 0 } else { v[0] };
            if v.len() != 2 || c3.is_none() {
                writeln!(out, "tim {:x} error", off).unwrap();
                return;
            }
            let idx = v[1];
            let chunk = c3.unwrap();
            match tim::parse(chunk, off as usize) {
                Err(_) => writeln!(out, "tim {:x} error", off).unwrap(),
                Ok(t) => {
                    let (w, h, rgba) = tim::to_rgba(&t, 0);
                    writeln!(out, "tim {} bpp {} {}x{} fnv {:016x}", idx, t.bpp, w, h, fnv(&rgba)).unwrap();
                }
            }
        }
        (0x20 | 0x22, 0x24 | 0x40) => {
            let off = if v.is_empty() { 0 } else { v[0] };
            if v.len() != 2 || c4.is_none() {
                writeln!(out, "tmd {:x} error", off).unwrap();
                return;
            }
            let chunk = c4.unwrap();
            match tmd::parse(chunk, off as usize, !ps1) {
                Err(_) => writeln!(out, "tmd {:x} error", off).unwrap(),
                Ok(objs) => {
                    let verts = objs.iter()
                        .map(|o| match &o.verts {
                            tmd::Verts::Pc(x) => x.len(),
                            tmd::Verts::Ps1(x) => x.len(),
                        })
                        .sum::<usize>();
                    let prims = objs.iter().map(|o| o.prims.len()).sum::<usize>();
                    let faces = if ps1 {
                        Vec::new()
                    } else {
                        tmd::mesh(&objs).1
                    };
                    let mut hb = Vec::new();
                    for f in &faces {
                        for &idx_val in &f.v {
                            hb.extend_from_slice(&(idx_val as u32).to_le_bytes());
                        }
                    }
                    writeln!(out, "tmd {:x} objs {} verts {} prims {} faces {} fnv {:016x}", 
                             off, objs.len(), verts, prims, faces.len(), fnv(&hb)).unwrap();
                }
            }
        }
        (0x22, 0x25) => {
            let off = if v.is_empty() { 0 } else { v[0] };
            if v.len() != 2 || c4.is_none() {
                writeln!(out, "anim {:x} error", off).unwrap();
                return;
            }
            let chunk = c4.unwrap();
            match anim::parse(chunk, v[0] as usize, v[1] as usize) {
                Err(_) => writeln!(out, "anim {:x} error", off).unwrap(),
                Ok(a) => {
                    let commands: usize = a.frames.iter().map(|f| f.commands.len()).sum();
                    writeln!(out, "anim {:x} frames {} commands {}", off, a.frames.len(), commands).unwrap();
                }
            }
        }
        (0x00, 0x02) => {
            let off = if v.is_empty() { 0 } else { v[0] };
            if v.len() != 2 || c3.is_none() {
                writeln!(out, "sfx {:x} error", off).unwrap();
                return;
            }
            let chunk = c3.unwrap();
            let blob = clamp(chunk, v[0], v[1]);
            match bank::bank_entries(blob) {
                Err(_) => writeln!(out, "sfx {:x} error", off).unwrap(),
                Ok(list) => {
                    for (k, bytes) in list {
                        match bank::parse_aiff(bytes) {
                            Ok(aiff) => {
                                writeln!(out, "sfx {} ch {} frames {} bits {} rate {}", 
                                         k, aiff.channels, aiff.frames, aiff.bits, aiff.rate as u64).unwrap();
                            }
                            Err(_) => {
                                writeln!(out, "sfx {:x} error", off).unwrap();
                                return;
                            }
                        }
                    }
                }
            }
        }
        (0x00, 0x4d) => {
            if v.len() != 12 {
                writeln!(out, "voice 0 error").unwrap();
                return;
            }
            let kinds = [6u32, 5, 7, 8, 9, 10];
            for li in 0..6 {
                let kind = kinds[li];
                let c = match decoded.get(&kind) {
                    Some(c) => c,
                    None => continue,
                };
                let blob = clamp(c, v[2 * li], v[2 * li + 1]);
                match bank::bank_entries(blob) {
                    Err(_) => {
                        writeln!(out, "voice {} error", li).unwrap();
                        continue;
                    }
                    Ok(list) => {
                        for (k, bytes) in list {
                            match bank::parse_aiff(bytes) {
                                Ok(aiff) => {
                                    writeln!(out, "voice {} {} frames {} rate {}", 
                                             li, k, aiff.frames, aiff.rate as u64).unwrap();
                                }
                                Err(_) => {
                                    writeln!(out, "voice {} error", li).unwrap();
                                    break;
                                }
                            }
                        }
                    }
                }
            }
        }
        (0x49, 0x4a) => {
            if v.len() != 12 || c3.is_none() {
                writeln!(out, "text 0 error").unwrap();
                return;
            }
            let chunk = c3.unwrap();
            for li in 0..6 {
                let blk = clamp(chunk, v[2 * li], v[2 * li + 1]);
                match bank::strings(blk) {
                    Err(_) => {
                        writeln!(out, "text {} error", li).unwrap();
                        continue;
                    }
                    Ok(ss) => {
                        let joined: Vec<u8> = ss.join(&0u8);
                        writeln!(out, "text {} strings {} fnv {:016x}", li, ss.len(), fnv(&joined)).unwrap();
                    }
                }
            }
        }
        _ => {}
    }
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let mut ps1 = false;
    let mut path = None;
    for arg in &args[1..] {
        if arg == "--ps1" {
            ps1 = true;
        } else if path.is_none() {
            path = Some(arg.clone());
        }
    }
    let path = match path {
        Some(p) => p,
        None => {
            eprintln!("Usage: formats-dump <pack path> [--ps1]");
            std::process::exit(2);
        }
    };

    let data = match fs::read(&path) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("Error reading file: {}", e);
            std::process::exit(2);
        }
    };

    let pack = bze::read_pack(&data);
    let pack = match pack {
        Some(p) => p,
        None => {
            println!("pack error");
            std::process::exit(0);
        }
    };

    let mut stdout = io::BufWriter::new(io::stdout());
    let cksum = if pack.checksum_ok { "ok" } else { "bad" };
    writeln!(stdout, "pack version {} chunks {} checksum {}", pack.version, pack.chunks.len(), cksum).unwrap();

    let mut decoded: BTreeMap<u32, Vec<u8>> = BTreeMap::new();
    for e in &pack.chunks {
        let r = bze::chunk_bytes(&data, e).and_then(|raw| bze::lz_decode(raw).ok());
        match r {
            Some((bytes, _)) => {
                writeln!(stdout, "chunk {} packed {} decoded {} fnv {:016x}", 
                         e.kind, e.size, bytes.len(), fnv(&bytes)).unwrap();
                decoded.insert(e.kind, bytes);
            }
            None => {
                writeln!(stdout, "chunk {} error", e.kind).unwrap();
            }
        }
    }

    let script_data = match decoded.get(&1) {
        Some(d) => d,
        None => {
            writeln!(stdout, "script error").unwrap();
            stdout.flush().unwrap();
            return;
        }
    };

    let (items, used) = match loadscript::parse(script_data) {
        Ok(r) => r,
        Err(_) => {
            writeln!(stdout, "script error").unwrap();
            stdout.flush().unwrap();
            return;
        }
    };

    writeln!(stdout, "script consumed {} items {}", used, items.len()).unwrap();

    let mut section_counts: BTreeMap<u8, usize> = BTreeMap::new();
    for item in &items {
        if let loadscript::Item::Section { code, .. } = item {
            *section_counts.entry(*code).or_insert(0) += 1;
        }
    }
    for (code, count) in &section_counts {
        writeln!(stdout, "section {:02x} {}", code, count).unwrap();
    }

    for item in &items {
        if let loadscript::Item::Section { code, entries } = item {
            for (op, args) in entries {
                handle(&mut stdout, &decoded, ps1, *code, *op, args);
            }
        }
    }

    stdout.flush().unwrap();
}
