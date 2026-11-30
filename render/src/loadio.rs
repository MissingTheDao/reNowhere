//! The generated level loader's C runtime, host side (module 4 step 2): file descriptors over the user's game folder,
//! a bump heap, printf-style formatting. Drafted by the local model from tools/ai_specs/loadio_rs.md; reviewed by Claude.
use sim::mem::Mem;
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// high frame rate state (step4/HIRES_HFR.md B): step N's snapshots, the cameras of steps N-1 and N, times
pub struct Hfr { pub gl: Option<retro_gl11::state::State>, pub cwh: (u32, u32), pub snap: Mem, pub prev_snap: Option<Mem>, pub needs_prep: bool, pub prev: [i32; 6], pub cur: [i32; 6], pub t: std::time::Instant, pub last: std::time::Instant }
pub struct LoadIo {
    root: PathBuf,
    files: HashMap<u32, File>,
    next_fd: u32,
    heap_base: u32,
    heap_size: u32,
    heap_next: u32,
    heap_blocks: HashMap<u32, u32>,
    heap_free_list: std::collections::BTreeMap<u32, u32>,
    pub log: bool,
    /// sscanf source (bytes, cursor) while str_scanf runs
    scan_src: Option<(Vec<u8>, usize)>,
    /// FILE structs handed to the game (address -> fd); the game reads the flags at +0xc (0x10 = EOF)
    streams: HashMap<u32, u32>,
    /// native boot (hand-written 2026-11-24): the command line, the QPC frequency, the system language id, and the
    /// machine profile: per probe ("input", "machine", "video") the memory ranges it writes
    pub cmdline: String,
    pub qpf: u64,
    pub lang: u32,
    pub probe: Vec<(String, u32, Vec<u8>)>,
    cmdline_at: u32,
    /// GetSystemMetrics screen size
    pub screen: (u32, u32),
    /// a host clock for the boot (ms, advanced 16 per GetTickCount): the logo waits run on it; None = the gate host's
    pub boot_clock: Option<u32>,
    /// run the generated frame pacer 0x406ee0 (QPC via the host) instead of the gate host's (inert) pacer
    pub gen_pacer: bool,
    /// glGetString(GL_VENDOR / GL_RENDERER) as the game sees them: 0x422050 picks its card path (texture size, the UV
    /// clamp tables 0x467f50 / 0x468350) from them. Default = the capture machine's path (vendor containing "ATI",
    /// case 5: what the recordings show), so frames match the reference.
    pub gl_strings: [String; 2],
    /// the host DirectSound objects (module 5, render/src/dsound.rs)
    pub ds: crate::dsound::DSound,
    /// the audio thread's DirectSound mirror feed (render::dsmix), set by the real-time host
    pub ds_out: Option<(crate::dsmix::Sender, std::sync::mpsc::Sender<Vec<crate::dsmix::DsEvent>>)>,
    /// run the generated sound code (module 5) instead of the inert / record-fed host hooks
    pub gen_sound: bool,
    /// also the generated sound effects (0x41edb0 ...): the voice table is then native, not the recording's
    pub gen_sfx: bool,
    /// widescreen: (output width, output height, virtual screen width); None = the original 4:3 view
    pub wide: Option<(u32, u32, u32)>,
    /// the window's client size (BBLIT's Hor+ factor is of its aspect); None = no window (the virtual size is used)
    pub win: Option<(u32, u32)>,
    /// set when the main loop's frame preparation ran (render_text, its last call); the next redraw consumes it
    pub prep_done: bool,
    /// widescreen HUD at the screen edges (the improved-frontend option, PLAN 7b); None = 4:3-anchored (original mode)
    pub hud_edges: Option<()>,
    pub hfr: Option<Box<Hfr>>,
    /// BBLIT bb_hor_build_begin's saved screen-x scale [0x4efb54] while a frame build runs compressed (None = not compressed)
    pub hor_sx: Option<i16>,
    /// BBLIT H1: the actor on-screen test's half-width set at the last build begin (0x100 = the original)
    pub h1_n: i32,
    /// BBLIT G4: the last draw's (pool index, arena bytes, sort entries) and the room-depth state (effective depth, calm builds)
    pub g4_last: (u32, u32, u32),
    pub g4_eff: (i32, i32),
    /// rplay PADREC / PADPLAY (2026-11-24): the 14 input bytes of each real-time poll (pad packet 0x4b31c0..8, keys
    /// 0x4b18d0, key-down 0x7c95f8: the padfile.py format), recorded or replayed in poll order
    pub pad_rec: Option<Vec<u8>>,
    /// PADREC level-sync side file (<pad>.lv, 2026-11-25): (poll index u32, level word u32) at every poll where the
    /// level word game+0x10000 changed; the original-side replay (gltrace RENOWHERE_PADSYNC) re-aligns on these
    pub pad_lv: Option<Vec<u8>>,
    /// object fade-in (rplay FADEIN, 2026-11-24, user: "objects pop in ... fade in would be preferable"): per object the
    /// last time it was drawn and its fade start; the last time any object was drawn; None = off (reference behaviour)
    pub fade: Option<Fade>,
    /// module 7 saves (2026-11-24): files the game writes (Savegame%d.dat, config) go to this folder by file name, and
    /// reads look here first; None = writes dropped, reads from the game folder only (rrun / gates)
    pub save_dir: Option<PathBuf>,
    /// rplay enhancement (QUADFIX, default on): quads culled only when both halves face away (make_0040fdc0.py)
    pub quad_fix: bool,
    /// picture-copy visibility hold: the step counter and the last step each active object was drawn
    pub vis_step: u64,
    pub vis_seen: HashMap<u32, u64>,
    pub vis_raw: HashMap<u32, u64>,
    pub pad_play: Option<(Vec<u8>, usize)>,
    gl_string_at: [u32; 2],
}

impl LoadIo {
    pub fn new(root: PathBuf, heap_base: u32, heap_size: u32) -> LoadIo {
        LoadIo {
            root,
            files: HashMap::new(),
            next_fd: 3,
            heap_base,
            heap_size,
            heap_next: heap_base,
            heap_blocks: HashMap::new(),
            heap_free_list: std::collections::BTreeMap::new(),
            log: false,
            scan_src: None,
            streams: HashMap::new(),
            cmdline: "bugs.exe".into(),
            qpf: 10_000_000,
            lang: 0x409,
            probe: Vec::new(),
            cmdline_at: 0,
            screen: (1920, 1080),
            boot_clock: None,
            gen_pacer: false,
            gl_strings: ["ATI Technologies Inc.".into(), "reNowhere (wgpu)".into()],
            gl_string_at: [0; 2],
            ds: Default::default(),
            ds_out: None,
            gen_sound: false,
            gen_sfx: false,
            wide: None,
            win: None,
            prep_done: false,
            hud_edges: None,
            hor_sx: None,
            h1_n: 0x100,
            g4_last: (0, 0, 0),
            g4_eff: (-1, 0),
            pad_rec: None,
            fade: None,
            save_dir: None,
            quad_fix: false,
            vis_step: 0,
            vis_seen: HashMap::new(),
            vis_raw: HashMap::new(),
            pad_play: None,
            pad_lv: None,
            hfr: None,
        }
    }

    fn cstr(&self, mem: &Mem, p: u32) -> String {
        let mut s = Vec::new();
        let mut addr = p;
        loop {
            let b = mem.u8(addr);
            if b == 0 { break; }
            s.push(b);
            addr += 1;
        }
        s.into_iter().map(|b| b as char).collect()   // Latin-1, byte-exact (review fix)
    }

    pub fn fd_open(&mut self, mem: &mut Mem, path: u32, oflag: u32, _pmode: u32) -> u32 {
        if oflag & 3 != 0 {
            return u32::MAX;
        }

        // review fix (Claude): Windows paths ('\\' separators, a drive), every component resolved case-insensitively
        let raw = self.cstr(mem, path).replace('\\', "/");
        let rel = if raw.len() >= 2 && raw.as_bytes()[1] == b':' { raw[2..].to_string() } else { raw };
        if let Some(f) = self.save_file(&rel).filter(|f| f.exists()).and_then(|f| File::open(f).ok()) {
            let fd = self.next_fd; self.files.insert(fd, f); self.next_fd += 1; return fd;
        }
        let mut path_buf = self.root.clone();
        for component in rel.split('/') {
            if component.is_empty() || component == "." { continue; }
            if component == ".." { path_buf.pop(); continue; }
            let want = component.to_lowercase();
            let hit = std::fs::read_dir(&path_buf).ok().and_then(|es| es.flatten().find(|e| e.file_name().to_string_lossy().to_lowercase() == want));
            match hit { Some(e) => path_buf = e.path(), None => { if self.log { eprintln!("[loadio] not found: {}", self.cstr(mem, path)); } return u32::MAX } }
        }
        match File::open(&path_buf) {
            Ok(file) => {
                if self.log { eprintln!("[loadio] open {} -> fd {} calls {:x?}", path_buf.display(), self.next_fd, sim::gen::CALLS.with(|c| c.borrow().clone())); }
                crate::menuhost::note_level_file(&path_buf.to_string_lossy());   // which level is loaded (the title restyle)
                let fd = self.next_fd;
                self.files.insert(fd, file);
                self.next_fd += 1;
                fd
            }
            Err(_) => u32::MAX,
        }
    }

    pub fn fd_read(&mut self, mem: &mut Mem, fd: u32, buf: u32, n: u32) -> u32 {
        if sim::env_var!("FDLOG").is_ok() { eprintln!("[fd] read fd {fd} n {n:#x} buf {buf:#x}"); }
        let file = match self.files.get_mut(&fd) {
            Some(f) => f,
            None => return u32::MAX,
        };

        let mut buf_vec = vec![0u8; n as usize];
        let mut total = 0;
        while total < n {
            match file.read(&mut buf_vec[total as usize..]) {
                Ok(0) => break,
                Ok(bytes) => {
                    total += bytes as u32;
                }
                Err(_) => break,
            }
        }

        for (i, &byte) in buf_vec.iter().take(total as usize).enumerate() {
            mem.set_u8(buf + i as u32, byte);
        }

        total
    }

    pub fn fd_seek(&mut self, mem: &mut Mem, fd: u32, off: u32, origin: u32) -> u32 {
        if sim::env_var!("FDLOG").is_ok() { eprintln!("[fd] seek fd {fd} off {off:#x} origin {origin}"); }
        let file = match self.files.get_mut(&fd) {
            Some(f) => f,
            None => return u32::MAX,
        };

        let pos = match origin {
            0 => SeekFrom::Start(off as i32 as i64 as u64),   // review fix: signed offsets
            1 => SeekFrom::Current(off as i32 as i64),
            2 => SeekFrom::End(off as i32 as i64),
            _ => return u32::MAX,
        };

        match file.seek(pos) {
            Ok(p) => p as u32,
            Err(_) => u32::MAX,
        }
    }

    pub fn fd_close(&mut self, mem: &mut Mem, fd: u32) -> u32 {
        match self.files.remove(&fd) {
            Some(_) => 0,
            None => u32::MAX,
        }
    }

    /// malloc (0x44fc30): first fit in the freed blocks (zeroed: large Win32 heap blocks are fresh, zero pages), else the
    /// bump area (fix 2026-11-24, drafted by the local model from a spec, reviewed by Claude: free was a no-op, so after
    /// a few level loads (3 MB loader buffer each) the 32 MB heap ran out at the cutscene -> hub change; the loader then
    /// read into a null buffer and the hub never loaded = the stuck Loading screen)
    pub fn heap_alloc(&mut self, mem: &mut Mem, n: u32) -> u32 {
        if mem.find(self.heap_base, 1).is_none() {
            mem.add(self.heap_base, vec![0; self.heap_size as usize]);
        }
        if n > 0xffff_0000 { return 0; }
        let size = ((n + 15) & !15).max(16);
        let hit = self.heap_free_list.iter().find(|(_, &bs)| bs >= size).map(|(&a, &bs)| (a, bs));
        if let Some((addr, bs)) = hit {
            self.heap_free_list.remove(&addr);
            if bs - size >= 16 { self.heap_free_list.insert(addr + size, bs - size); }
            let mut a = addr;
            while a < addr + size { mem.set_u32(a, 0); a += 4; }
            self.heap_blocks.insert(addr, size);
            if size >= 0x10000 && sim::env_var!("HEAPLOG").is_ok() { eprintln!("[heap] alloc {addr:#x} size {size:#x} (reused)"); }
            return addr;
        }
        if self.heap_next + size > self.heap_base + self.heap_size {
            if self.log { eprintln!("[loadio] heap exhausted: malloc({n:#x}) with {:#x} of {:#x} used", self.heap_next - self.heap_base, self.heap_size); }
            return 0;
        }
        let addr = self.heap_next;
        self.heap_next += size;
        self.heap_blocks.insert(addr, size);
        if size >= 0x10000 && sim::env_var!("HEAPLOG").is_ok() { eprintln!("[heap] alloc {addr:#x} size {size:#x}"); }
        addr
    }

    /// the heap bookkeeping, saved around a pass on a discarded memory copy (the draw-only picture pass)
    pub fn heap_state(&self) -> (u32, HashMap<u32, u32>, std::collections::BTreeMap<u32, u32>) { (self.heap_next, self.heap_blocks.clone(), self.heap_free_list.clone()) }
    pub fn heap_restore(&mut self, s: (u32, HashMap<u32, u32>, std::collections::BTreeMap<u32, u32>)) { (self.heap_next, self.heap_blocks, self.heap_free_list) = s; }

    /// free (0x44fd70): unknown or null pointers are ignored; neighbours are merged; a block at the top returns to the bump area
    pub fn heap_free(&mut self, _mem: &mut Mem, p: u32) {
        let Some(size) = (if p == 0 { None } else { self.heap_blocks.remove(&p) }) else { return };
        if size >= 0x10000 && sim::env_var!("HEAPLOG").is_ok() { eprintln!("[heap] free {p:#x} size {size:#x}"); }
        let (mut a, mut s) = (p, size);
        if let Some((&pa, &ps)) = self.heap_free_list.range(..a).next_back() {
            if pa + ps == a { self.heap_free_list.remove(&pa); a = pa; s += ps; }
        }
        if let Some(ns) = self.heap_free_list.remove(&(a + s)) { s += ns; }
        if a + s == self.heap_next { self.heap_next = a; } else { self.heap_free_list.insert(a, s); }
    }

    fn format(&self, mem: &Mem, fmt: u32, va: &[u32]) -> String {
        let fmt_str = self.cstr(mem, fmt);
        let mut result = String::new();
        let mut va_idx = 0;
        let mut chars = fmt_str.chars().peekable();
        while let Some(ch) = chars.next() {
            if ch != '%' {
                result.push(ch);
                continue;
            }

            let mut flags = String::new();
            while let Some(c) = chars.peek() {
                match *c {
                    '-' | '0' | '+' | ' ' | '#' => {
                        flags.push(*c);
                        chars.next();
                    }
                    _ => break,
                }
            }

            let mut width = String::new();
            if let Some('*') = chars.peek() {
                chars.next();
                if va_idx < va.len() {
                    width = va[va_idx].to_string();
                    va_idx += 1;
                }
            } else {
                while let Some(c) = chars.peek() {
                    if c.is_ascii_digit() {
                        width.push(*c);
                        chars.next();
                    } else {
                        break;
                    }
                }
            }

            let mut precision = String::new();
            if let Some('.') = chars.peek() {
                chars.next();
                if let Some('*') = chars.peek() {
                    chars.next();
                    if va_idx < va.len() {
                        precision = va[va_idx].to_string();
                        va_idx += 1;
                    }
                } else {
                    while let Some(c) = chars.peek() {
                        if c.is_ascii_digit() {
                            precision.push(*c);
                            chars.next();
                        } else {
                            break;
                        }
                    }
                }
            }

            let mut length_mod = String::new();
            if let Some(c) = chars.peek() {
                match *c {
                    'h' | 'l' | 'L' => {
                        length_mod.push(*c);
                        chars.next();
                    }
                    _ => {}
                }
            }

            let conv = chars.next();
            // review rewrite (Claude): C semantics for sign, radix, flags, precision and %e / %g
            let w: usize = width.parse().unwrap_or(0);
            let prec: Option<usize> = if precision.is_empty() { None } else { precision.parse().ok() };
            let (left, zero, plus, space, alt) = (flags.contains('-'), flags.contains('0'), flags.contains('+'), flags.contains(' '), flags.contains('#'));
            let mut next = || { let v = va.get(va_idx).copied().unwrap_or(0); va_idx += 1; v };
            let pad = |body: String, sign: &str, numeric: bool| -> String {
                let len = sign.len() + body.len();
                if len >= w { return format!("{sign}{body}"); }
                let fill = w - len;
                if left { format!("{sign}{body}{}", " ".repeat(fill)) }
                else if zero && numeric { format!("{sign}{}{body}", "0".repeat(fill)) }
                else { format!("{}{sign}{body}", " ".repeat(fill)) }
            };
            let digits = |mut s: String, p: Option<usize>| -> String { if let Some(p) = p { while s.len() < p { s.insert(0, '0'); } } s };
            match conv {
                Some(c @ ('d' | 'i')) => { let _ = c; let v = next() as i32;
                    let sign = if v < 0 { "-" } else if plus { "+" } else if space { " " } else { "" };
                    result.push_str(&pad(digits((v as i64).unsigned_abs().to_string(), prec), sign, prec.is_none())); }
                Some('u') => { let v = next(); result.push_str(&pad(digits(v.to_string(), prec), "", prec.is_none())); }
                Some(c @ ('x' | 'X' | 'o')) => { let v = next();
                    let mut b = match c { 'o' => format!("{v:o}"), 'x' => format!("{v:x}"), _ => format!("{v:X}") };
                    b = digits(b, prec);
                    let pre = if alt && v != 0 { match c { 'o' => "0", 'x' => "0x", _ => "0X" } } else { "" };
                    result.push_str(&pad(b, pre, prec.is_none())); }
                Some('c') => { let v = next(); result.push_str(&pad(((v & 0xff) as u8 as char).to_string(), "", false)); }
                Some('s') => { let p = next(); let mut t = if p == 0 { "(null)".to_string() } else { self.cstr(mem, p) };
                    if let Some(n) = prec { t = t.chars().take(n).collect(); } result.push_str(&pad(t, "", false)); }
                Some('p') => { let v = next(); result.push_str(&pad(format!("{v:08X}"), "", false)); }
                Some(c @ ('f' | 'F' | 'e' | 'E' | 'g' | 'G')) => {
                    let lo = next(); let hi = next(); let v = f64::from_bits(lo as u64 | ((hi as u64) << 32));
                    let p = prec.unwrap_or(6);
                    let sign = if v.is_sign_negative() && v != 0.0 { "-" } else if plus { "+" } else if space { " " } else { "" };
                    let a = v.abs();
                    let cexp = |a: f64, p: usize, up: bool| -> String { let t = format!("{a:.p$e}"); let (m, e) = t.split_once('e').unwrap();
                        let e: i32 = e.parse().unwrap(); let s = format!("{m}e{}{:02}", if e < 0 { '-' } else { '+' }, e.abs()); if up { s.to_uppercase() } else { s } };
                    let body = match c {
                        'f' | 'F' => format!("{a:.p$}"),
                        'e' | 'E' => cexp(a, p, c == 'E'),
                        _ => { let p = if p == 0 { 1 } else { p }; let e = if a == 0.0 { 0 } else { a.log10().floor() as i32 };
                               let mut t = if e < -4 || e >= p as i32 { cexp(a, p - 1, c == 'G') } else { format!("{a:.*}", (p as i32 - 1 - e).max(0) as usize) };
                               if !alt && t.contains('.') { let (m, ex) = match t.find(|ch| ch == 'e' || ch == 'E') { Some(k) => (t[..k].to_string(), t[k..].to_string()), None => (t.clone(), String::new()) };
                                   let m = m.trim_end_matches('0').trim_end_matches('.').to_string(); t = m + &ex; }
                               t }
                    };
                    result.push_str(&pad(body, sign, true)); }
                Some('%') => result.push('%'),
                Some(c) => { result.push('%'); result.push(c); }
                None => result.push('%'),
            }
        }
        result
    }

    pub fn fmt_sprintf(&mut self, mem: &mut Mem, buf: u32, fmt: u32, va: &[u32]) -> u32 {
        let formatted = self.format(mem, fmt, va);
        let mut addr = buf;
        for byte in formatted.bytes() {
            mem.set_u8(addr, byte as u8);
            addr += 1;
        }
        mem.set_u8(addr, 0);
        formatted.len() as u32
    }

    pub fn fmt_fprintf(&mut self, mem: &mut Mem, stream: u32, fmt: u32, va: &[u32]) -> u32 {
        let formatted = self.format(mem, fmt, va);
        if self.log {
            eprintln!("[game] {}", formatted.trim_end());
        }
        formatted.len() as u32
    }

    pub fn fmt_log(&mut self, mem: &mut Mem, fmt: u32, va: &[u32]) {
        let formatted = self.format(mem, fmt, va);
        if self.log {
            eprintln!("[game] {}", formatted.trim_end());
        }
    }

    pub fn itoa(&mut self, mem: &mut Mem, v: u32, buf: u32, radix: u32) -> u32 {
        let mut s = if radix == 10 {
            format!("{}", v as i32)
        } else {
            format!("{:x}", v)
        };

        let mut addr = buf;
        for byte in s.bytes() {
            mem.set_u8(addr, byte as u8);
            addr += 1;
        }
        mem.set_u8(addr, 0);
        s.len() as u32
    }

    pub fn strtod(&mut self, mem: &mut Mem, s: u32, end: u32) -> f64 {
        // review rewrite (Claude): the longest decimal-float prefix after leading white space (C strtod)
        let t = self.cstr(mem, s); let b = t.as_bytes();
        let mut i = 0; while i < b.len() && (b[i] == b' ' || (9..=13).contains(&b[i])) { i += 1; }
        let start = i; let mut k = i; let mut best = None;
        if k < b.len() && (b[k] == b'+' || b[k] == b'-') { k += 1; }
        let mut digits = false;
        while k < b.len() && b[k].is_ascii_digit() { k += 1; digits = true; }
        if k < b.len() && b[k] == b'.' { k += 1; while k < b.len() && b[k].is_ascii_digit() { k += 1; digits = true; } }
        if digits { best = Some(k);
            if k < b.len() && (b[k] == b'e' || b[k] == b'E') { let mut m = k + 1;
                if m < b.len() && (b[m] == b'+' || b[m] == b'-') { m += 1; }
                let d0 = m; while m < b.len() && b[m].is_ascii_digit() { m += 1; }
                if m > d0 { best = Some(m); } } }
        let (v, used) = match best { Some(e) => (t[start..e].parse::<f64>().unwrap_or(0.0), e), None => (0.0, 0) };
        if end != 0 { mem.set_u32(end, s.wrapping_add(used as u32)); }
        v
    }
}

#[cfg(test)]
mod tests {
    // review rewrite (Claude): the drafted tests used unmapped buffers and wrong expected values
    use super::*;
    fn io() -> LoadIo { LoadIo::new(PathBuf::from("/"), 0x10000, 0x1000) }
    fn put(mem: &mut Mem, a: u32, b: &[u8]) { mem.add(a, b.to_vec()); }
    #[test]
    fn ini_streams() {
        // the boot's bugs.ini read (0x409e30): fgets lines until "Language", sscanf "Language=%i", rewind, EOF flag
        let d = std::env::temp_dir().join(format!("loadio_ini_{}", std::process::id()));
        std::fs::create_dir_all(d.join("bin")).unwrap();
        std::fs::write(d.join("bin/BUGS.ini"), b"Language=2\r\nFirstTime=-1\r\n").unwrap();
        let mut mem = Mem::default(); let mut l = LoadIo::new(d.clone(), 0x10000, 0x1000);
        put(&mut mem, 0x1000, b"..\\bin\\bugs.ini\0"); put(&mut mem, 0x1100, b"r\0");
        put(&mut mem, 0x1200, b"Language=%i\0"); put(&mut mem, 0x1300, b"FirstTime=%i\0");
        mem.add(0x2000, vec![0; 0x60]); mem.add(0x3000, vec![0; 8]);
        // root is the bin folder's parent here; the game's root is bin itself, so "..\\bin" resolves from root/..: use bin/
        let f = { let mut l2 = LoadIo::new(d.join("bin"), 0x10000, 0x1000); let f = l2.file_open(&mut mem, 0x1000, 0x1100); assert!(f != 0); l = l2; f };
        assert_eq!(l.file_gets(&mut mem, 0x2000, 0x50, f), 0x2000);
        assert_eq!(l.cstr(&mem, 0x2000), "Language=2\r\n");
        assert_eq!(l.str_scanf(&mut mem, 0x2000, 0x1200, &[0x3000]), 1);
        assert_eq!(mem.u32(0x3000), 2);
        assert_eq!(l.file_gets(&mut mem, 0x2000, 0x50, f), 0x2000);
        assert_eq!(l.str_scanf(&mut mem, 0x2000, 0x1300, &[0x3000]), 1);
        assert_eq!(mem.u32(0x3000) as i32, -1);
        assert_eq!(l.file_gets(&mut mem, 0x2000, 0x50, f), 0);
        assert_eq!(mem.u32(f + 0xc) & 0x10, 0x10);
        l.file_rewind(&mut mem, f);
        assert_eq!(mem.u32(f + 0xc) & 0x10, 0);
        assert_eq!(l.file_gets(&mut mem, 0x2000, 0x50, f), 0x2000);
        assert_eq!(l.file_close(&mut mem, f), 0);
        std::fs::remove_dir_all(&d).ok();
    }
    #[test]
    fn format_mix() {
        let mut mem = Mem::default(); let mut l = io();
        put(&mut mem, 0x1000, b"%s %d %5.2f %x %-3c|\0");
        put(&mut mem, 0x3000, b"abc\0");
        mem.add(0x2000, vec![0; 64]);
        let d = 3.14159f64.to_bits();
        let va = [0x3000, (-7i32) as u32, d as u32, (d >> 32) as u32, 255, b'z' as u32];
        let n = l.fmt_sprintf(&mut mem, 0x2000, 0x1000, &va);
        assert_eq!(l.cstr(&mem, 0x2000), "abc -7  3.14 ff z  |");
        assert_eq!(n, 20);
    }
    #[test]
    fn format_flags() {
        let mut mem = Mem::default(); let mut l = io();
        put(&mut mem, 0x1000, b"%05d|%+d|%#x|%.3s|%e|%g\0");
        put(&mut mem, 0x3000, b"abcdef\0"); mem.add(0x2000, vec![0; 96]);
        let e = 1234.5f64.to_bits(); let g = 0.0001f64.to_bits();
        let va = [42, 5, 255, 0x3000, e as u32, (e >> 32) as u32, g as u32, (g >> 32) as u32];
        l.fmt_sprintf(&mut mem, 0x2000, 0x1000, &va);
        assert_eq!(l.cstr(&mem, 0x2000), "00042|+5|0xff|abc|1.234500e+03|0.0001");
    }
    #[test]
    fn itoa_signed() {
        let mut mem = Mem::default(); let mut l = io(); mem.add(0x2000, vec![0; 16]);
        l.itoa(&mut mem, (-12i32) as u32, 0x2000, 10); assert_eq!(l.cstr(&mem, 0x2000), "-12");
        l.itoa(&mut mem, 255, 0x2000, 16); assert_eq!(l.cstr(&mem, 0x2000), "ff");
    }
    #[test]
    fn strtod_prefix() {
        let mut mem = Mem::default(); let mut l = io();
        put(&mut mem, 0x1000, b"  1.5e2xyz\0"); mem.add(0x3000, vec![0; 4]);
        assert_eq!(l.strtod(&mut mem, 0x1000, 0x3000), 150.0);
        assert_eq!(mem.u32(0x3000), 0x1007);
    }
    #[test]
    fn heap_bump() {
        let mut mem = Mem::default(); let mut l = io();
        let a = l.heap_alloc(&mut mem, 5); let b = l.heap_alloc(&mut mem, 1);
        assert_eq!((a, b), (0x10000, 0x10010));
        assert_eq!(l.heap_alloc(&mut mem, 0x2000), 0);
    }
}

// C stdio streams for the native boot (module 4 step 2): drafted by the local model from tools/ai_specs/loadio_streams.md,
// reviewed and fixed by Claude (integer conversions).
impl LoadIo {
    pub fn file_open(&mut self, mem: &mut Mem, path: u32, mode: u32) -> u32 {
        let mode_str = self.cstr(mem, mode);
        let fd = if mode_str.contains(|c| c == 'w' || c == 'a' || c == '+') {
            let fd = self.next_fd;
            self.next_fd += 1;
            // module 7: the written file goes to the save folder (a+ / r+ keep its contents)
            let rel = self.cstr(mem, path).replace('\\', "/");
            if let Some(f) = self.save_file(&rel) {
                if let Some(d) = f.parent() { let _ = std::fs::create_dir_all(d); }
                let keep = mode_str.contains('a') || mode_str.contains('+') && !mode_str.contains('w');
                let r = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(!keep).append(mode_str.contains('a')).open(&f);
                match r { Ok(h) => { if self.log { eprintln!("[loadio] write {}", f.display()); } self.files.insert(fd, h); } Err(e) => eprintln!("[loadio] save {}: {e}", f.display()) }
            }
            fd
        } else {
            let fd = self.fd_open(mem, path, 0, 0);
            if fd == u32::MAX { return 0; }
            fd
        };
        // review fix (Claude): a FILE struct in game memory (MSVC layout: +0xc flags, +0x10 fd)
        let p = self.heap_alloc(mem, 0x20);
        for i in 0..0x20 { mem.set_u8(p + i, 0); }
        mem.set_u32(p + 0xc, if mode_str.contains('r') { 1 } else { 2 });
        mem.set_u32(p + 0x10, fd);
        self.streams.insert(p, fd);
        p
    }

    pub fn file_read(&mut self, mem: &mut Mem, buf: u32, size: u32, n: u32, f: u32) -> u32 {
        let fp = f; let f = self.fd_of(f);
        if !self.files.contains_key(&f) {
            return 0;
        }

        let total = size as u64 * n as u64;
        if total == 0 {
            return 0;
        }

        // HEAPLOG (debug aid, 2026-11-30 freeze): where each read lands
        if sim::env_var!("HEAPLOG").is_ok() { eprintln!("[loadio] read fd {f} {total:#x} bytes -> {buf:#x}"); }
        let mut total_read = 0u64;
        let mut addr = buf;
        while total_read < total {
            let mut byte = [0u8; 1];
            match self.files.get_mut(&f).unwrap().read(&mut byte) {
                Ok(0) => break,
                Ok(_) => {
                    mem.set_u8(addr, byte[0]);
                    addr += 1;
                    total_read += 1;
                }
                Err(_) => break,
            }
        }

        if total_read < total { mem.set_u32(fp + 0xc, mem.u32(fp + 0xc) | 0x10); }
        (total_read / size as u64) as u32
    }

    pub fn file_write(&mut self, mem: &mut Mem, buf: u32, size: u32, n: u32, f: u32) -> u32 {
        // module 7: bytes reach the save folder's file when the stream has one (otherwise dropped, as before)
        let f = self.fd_of(f);
        if let Some(h) = self.files.get_mut(&f) {
            let bytes: Vec<u8> = (0..size.saturating_mul(n)).map(|k| mem.u8(buf.wrapping_add(k))).collect();
            if h.write_all(&bytes).is_err() { return 0; }
        }
        n
    }
    /// 0x409a10 (hand-written 2026-11-25, stub audit after REPORT F8): the settings block 0x9ca820 (0x80 bytes) to
    /// ..\\bin\\config.pc, here the save folder's config.pc (the reads look there first); nothing when saves are off
    pub fn save_config(&self, mem: &Mem) {
        if let Some(p) = self.save_file("config.pc") {
            let bytes: Vec<u8> = (0..0x80).map(|k| mem.u8(0x9ca820 + k)).collect();
            if let Some(d) = p.parent() { let _ = std::fs::create_dir_all(d); }
            let _ = std::fs::write(&p, bytes);
        }
    }
    /// the save-folder file for a game path (its last component), when saves are on
    fn save_file(&self, rel: &str) -> Option<PathBuf> {
        let d = self.save_dir.as_ref()?;
        let name = rel.rsplit('/').find(|c| !c.is_empty())?;
        // case-insensitive match against an existing file, else the name as written
        let hit = std::fs::read_dir(d).ok().and_then(|es| es.flatten().find(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case(name)));
        Some(hit.map(|e| e.path()).unwrap_or_else(|| d.join(name)))
    }

    pub fn file_close(&mut self, _mem: &mut Mem, f: u32) -> u32 {
        let fp = f; let f = self.fd_of(f);
        self.streams.remove(&fp);
        self.files.remove(&f);
        0
    }

    pub fn file_rewind(&mut self, mem: &mut Mem, f: u32) {
        let fp = f; let f = self.fd_of(f);
        if fp != 0 && self.streams.contains_key(&fp) { mem.set_u32(fp + 0xc, mem.u32(fp + 0xc) & !0x30); }
        if self.files.contains_key(&f) {
            let _ = self.files.get_mut(&f).unwrap().seek(SeekFrom::Start(0));
        }
    }

    pub fn file_seek(&mut self, _mem: &mut Mem, f: u32, off: u32, origin: u32) -> u32 {
        let fp = f; let f = self.fd_of(f);
        let file = match self.files.get_mut(&f) {
            Some(f) => f,
            None => return u32::MAX,
        };

        let pos = match origin {
            0 => SeekFrom::Start(off as i64 as u64),
            1 => SeekFrom::Current(off as i64),
            2 => SeekFrom::End(off as i64),
            _ => return u32::MAX,
        };

        match file.seek(pos) {
            Ok(_) => 0,
            Err(_) => u32::MAX,
        }
    }

    pub fn file_tell(&mut self, _mem: &mut Mem, f: u32) -> u32 {
        let fp = f; let f = self.fd_of(f);
        match self.files.get_mut(&f) {
            Some(f) => f.stream_position().map(|p| p as u32).unwrap_or(u32::MAX),
            None => u32::MAX,
        }
    }

    pub fn file_gets(&mut self, mem: &mut Mem, buf: u32, n: u32, f: u32) -> u32 {
        let fp = f; let f = self.fd_of(f);
        if !self.files.contains_key(&f) || n == 0 {
            return 0;
        }

        let mut i = 0u32;
        let mut byte = [0u8; 1];
        while i < n - 1 {
            match self.files.get_mut(&f).unwrap().read(&mut byte) {
                Ok(0) => { mem.set_u32(fp + 0xc, mem.u32(fp + 0xc) | 0x10); break }
                Ok(_) => {
                    if byte[0] == b'\n' {
                        mem.set_u8(buf + i, byte[0]);
                        i += 1;
                        break;
                    }
                    mem.set_u8(buf + i, byte[0]);
                    i += 1;
                }
                Err(_) => break,
            }
        }

        if i == 0 {
            return 0;
        }

        mem.set_u8(buf + i, 0);
        buf
    }

    /// Integer conversion of fscanf (hand-written review fix): None = EOF before any digit, Some(None) = no digits.
    fn scan_int(&mut self, f: u32, conv: char) -> Option<Option<u32>> {
        let mut c = loop { match self.getc(f) { None => return None, Some(c) if c.is_ascii_whitespace() => continue, Some(c) => break c } };
        let neg = c == b'-';
        if c == b'-' || c == b'+' { match self.getc(f) { Some(x) => c = x, None => return Some(None) } }
        let mut radix = if conv == 'x' { 16 } else { 10 };
        if conv == 'i' && c == b'0' {
            match self.getc(f) {
                Some(x) if x == b'x' || x == b'X' => { radix = 16; match self.getc(f) { Some(y) => c = y, None => return Some(Some(0)) } }
                Some(_) => { self.ungetc(f); }
                None => return Some(Some(0)),
            }
        }
        let mut v: i64 = 0; let mut n = 0;
        loop {
            match (c as char).to_digit(radix) {
                Some(d) => { v = v.wrapping_mul(radix as i64).wrapping_add(d as i64); n += 1; }
                None => { self.ungetc(f); break; }
            }
            match self.getc(f) { Some(x) => c = x, None => break }
        }
        if n == 0 { return Some(None); }
        Some(Some((if neg { -v } else { v }) as u32))
    }

    /// GetCommandLineA: the command line copied once into the host heap
    pub fn command_line(&mut self, mem: &mut Mem) -> u32 {
        if self.cmdline_at == 0 {
            let b = self.cmdline.clone().into_bytes();
            let p = self.heap_alloc(mem, b.len() as u32 + 1);
            for (i, c) in b.iter().enumerate() { mem.set_u8(p + i as u32, *c); }
            mem.set_u8(p + b.len() as u32, 0);
            self.cmdline_at = p;
        }
        self.cmdline_at
    }
    /// writes the profile's memory ranges of one probe
    pub fn apply_probe(&mut self, mem: &mut Mem, which: &str) {
        for (w, a, v) in &self.probe { if w == which { for (i, b) in v.iter().enumerate() { mem.set_u8(a + i as u32, *b); } } }
    }

    /// glGetString(name): GL_VENDOR (0x1f00) / GL_RENDERER (0x1f01) from gl_strings, copied once into the host heap;
    /// other names: 0 (hand-written 2026-11-24)
    pub fn gl_string(&mut self, mem: &mut Mem, name: u32) -> u32 {
        let i = match name { 0x1f00 => 0, 0x1f01 => 1, _ => return 0 };
        if self.gl_string_at[i] == 0 {
            let b = self.gl_strings[i].clone().into_bytes();
            let p = self.heap_alloc(mem, b.len() as u32 + 1);
            for (k, c) in b.iter().enumerate() { mem.set_u8(p + k as u32, *c); }
            mem.set_u8(p + b.len() as u32, 0);
            self.gl_string_at[i] = p;
        }
        self.gl_string_at[i]
    }

    fn fd_of(&self, f: u32) -> u32 { self.streams.get(&f).copied().unwrap_or(0) }

    /// sscanf(buf, fmt, ...) (hand-written): file_scanf over the string's bytes
    pub fn str_scanf(&mut self, mem: &mut Mem, buf: u32, fmt: u32, va: &[u32]) -> u32 {
        self.scan_src = Some((self.cstr(mem, buf).bytes().collect(), 0));
        let r = self.file_scanf(mem, 0, fmt, va);
        self.scan_src = None;
        r
    }

    fn getc(&mut self, f: u32) -> Option<u8> {
        if let Some((b, i)) = self.scan_src.as_mut() { let c = b.get(*i).copied(); if c.is_some() { *i += 1; } return c; }
        let mut byte = [0u8; 1];
        match self.files.get_mut(&f).unwrap().read(&mut byte) {
            Ok(0) => None,
            Ok(_) => Some(byte[0]),
            Err(_) => None,
        }
    }

    fn ungetc(&mut self, f: u32) {
        if let Some((_, i)) = self.scan_src.as_mut() { *i = i.saturating_sub(1); return; }
        let _ = self.files.get_mut(&f).unwrap().seek(SeekFrom::Current(-1));
    }

    pub fn file_scanf(&mut self, mem: &mut Mem, f: u32, fmt: u32, va: &[u32]) -> u32 {
        let f = if self.scan_src.is_some() { 0 } else { self.fd_of(f) };
        if self.scan_src.is_none() && !self.files.contains_key(&f) {
            return u32::MAX;
        }

        let fmt_str = self.cstr(mem, fmt);
        let mut va_idx = 0;
        let mut conversions = 0u32;
        let mut chars = fmt_str.chars().peekable();
        while let Some(ch) = chars.next() {
            if ch != '%' {
                if ch.is_whitespace() {
                    loop {
                        let c = self.getc(f);
                        if c.is_none() {
                            return if conversions == 0 { u32::MAX } else { conversions };
                        }
                        if !c.unwrap().is_ascii_whitespace() {
                            self.ungetc(f);
                            break;
                        }
                    }
                } else {
                    let c = self.getc(f);
                    if c.is_none() || c.unwrap() != ch as u8 {
                        return conversions;
                    }
                }
                continue;
            }

            // Skip the % character
            let ch = chars.next();
            if ch == Some('%') {
                let c = self.getc(f);
                if c.is_none() || c.unwrap() != b'%' {
                    return conversions;
                }
                continue;
            }

            // Handle conversions
            let ch = ch.unwrap_or('\0');
            let ptr = va.get(va_idx).copied().unwrap_or(0);
            va_idx += 1;
            match ch {
                'd' | 'i' | 'u' | 'x' => {
                    // review fix (Claude): skip leading whitespace, optional sign, %i 0x prefix, negative values
                    match self.scan_int(f, ch) {
                        None => return if conversions == 0 { u32::MAX } else { conversions },
                        Some(None) => return conversions,
                        Some(Some(v)) => { mem.set_u32(ptr, v); conversions += 1; }
                    }
                }
                's' => {
                    let mut str_buf = Vec::new();
                    loop {
                        let c = self.getc(f);
                        if c.is_none() {
                            break;
                        }
                        let c = c.unwrap();
                        if c.is_ascii_whitespace() {
                            self.ungetc(f);
                            break;
                        }
                        str_buf.push(c);
                    }
                    if str_buf.is_empty() {
                        return conversions;
                    }
                    let str = String::from_utf8(str_buf).unwrap_or_default();
                    let mut addr = ptr;
                    for byte in str.bytes() {
                        mem.set_u8(addr, byte);
                        addr += 1;
                    }
                    mem.set_u8(addr, 0);
                    conversions += 1;
                }
                'c' => {
                    let c = self.getc(f);
                    if c.is_none() {
                        return if conversions == 0 { u32::MAX } else { conversions };
                    }
                    mem.set_u8(ptr, c.unwrap());
                    conversions += 1;
                }
                'f' => {
                    let mut float_str = String::new();
                    loop {
                        let c = self.getc(f);
                        if c.is_none() {
                            return if conversions == 0 { u32::MAX } else { conversions };
                        }
                        let c = c.unwrap();
                        if c.is_ascii_whitespace() {
                            self.ungetc(f);
                            break;
                        }
                        if !c.is_ascii_digit() && c != b'.' && c != b'-' && c != b'+' && c != b'e' && c != b'E' {
                            if float_str.is_empty() {
                                return conversions;
                            }
                            self.ungetc(f);
                            break;
                        }
                        float_str.push(c as char);
                    }
                    if float_str.is_empty() {
                        return conversions;
                    }
                    let num: f32 = float_str.parse().unwrap_or(0.0);
                    mem.set_u32(ptr, num.to_bits());
                    conversions += 1;
                }
                _ => {
                    return conversions;
                }
            }
        }
        conversions
    }
}

/// Object fade-in state (hand-written 2026-11-24): see LoadIo::fade.
#[derive(Default)]
pub struct Fade {
    pub seen: HashMap<u32, (std::time::Instant, std::time::Instant)>,
    pub any: Option<std::time::Instant>,
    pub secs: f32,
}
