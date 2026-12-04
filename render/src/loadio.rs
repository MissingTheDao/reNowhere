//! The generated level loader's C runtime, host side (module 4 step 2): file descriptors over the user's game folder,
//! a bump heap, printf-style formatting. Drafted by the local model from tools/ai_specs/loadio_rs.md; reviewed by Claude.
use sim::mem::Mem;
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// high frame rate state (step4/HIRES_HFR.md B): step N's snapshots, the cameras of steps N-1 and N, times
pub struct Hfr { pub gl: Option<retro_gl11::state::State>, pub cwh: (u32, u32), pub snap: Mem, pub prev_snap: Option<Mem>, pub needs_prep: bool, pub prev: [i32; 6], pub cur: [i32; 6], pub t: std::time::Instant, pub last: std::time::Instant }
/// the game's malloc heap (0x44fc30 / 0x44fd70 hosted by LoadIo): one constant for every host (players, tools, tests).
/// 128 MB since 2026-12-04: the 32 MB heap ran out after 13 level loads in one 27-minute session (L03A -> L03A2: the
/// loader's 3 MB buffer failed, the level loaded empty and the loading picture stayed); the original's Win32 heap grows
pub const HEAP_BASE: u32 = 0x3000_0000;
pub const HEAP_SIZE: u32 = 0x0800_0000;

/// DirectSound buffer memory (2026-12-04, DM decision A): its own region, outside the game's heap, as in the original,
/// where DirectSound's memory is not the C runtime heap. The game itself leaks the 8 duplicates of every looped sample
/// (0x41e630 makes 10 buffers, the unload in 0x41da00 releases 2), about 1 MB per level load: kept as the original's
/// (Original exact), it now grows only this region; 256 MB = roughly 250 loads
pub const DS_BASE: u32 = 0x3800_0000;
pub const DS_SIZE: u32 = 0x1000_0000;

/// a first-fit heap over one Mem region (the game's malloc heap, the DirectSound region): freed blocks merge with their
/// neighbours; a block at the top returns to the bump area; never a silent null (exhaustion ends the game loudly)
#[derive(Clone)]
pub struct Arena {
    pub name: &'static str,
    pub base: u32,
    pub size: u32,
    pub next: u32,
    pub blocks: HashMap<u32, u32>,
    pub free_list: std::collections::BTreeMap<u32, u32>,
}

impl Arena {
    pub fn new(name: &'static str, base: u32, size: u32) -> Arena {
        Arena { name, base, size, next: base, blocks: HashMap::new(), free_list: std::collections::BTreeMap::new() }
    }
    pub fn live(&self) -> u64 { self.blocks.values().map(|&s| s as u64).sum() }
    /// one line for HEAPSTAT
    pub fn stat(&self) -> String {
        format!("{}: top {:#x} of {:#x}, live {:#x} in {} blocks, free list {:#x} in {} (largest {:#x})", self.name,
            self.next - self.base, self.size, self.live(), self.blocks.len(), self.free_list.values().map(|&s| s as u64).sum::<u64>(),
            self.free_list.len(), self.free_list.values().max().copied().unwrap_or(0))
    }
    pub fn alloc(&mut self, mem: &mut Mem, n: u32) -> u32 {
        if mem.find(self.base, 1).is_none() {
            // shared zero pages (copied on the first write): the region costs only the pages in use
            mem.regions.push((self.base, sim::pages::Pages::zeroed(self.size as usize)));
        }
        if n > 0xffff_0000 { return 0; }
        let size = ((n + 15) & !15).max(16);
        let hit = self.free_list.iter().find(|(_, &bs)| bs >= size).map(|(&a, &bs)| (a, bs));
        if let Some((addr, bs)) = hit {
            self.free_list.remove(&addr);
            if bs - size >= 16 { self.free_list.insert(addr + size, bs - size); }
            let mut a = addr;
            while a < addr + size { mem.set_u32(a, 0); a += 4; }
            self.blocks.insert(addr, size);
            if size >= 0x10000 && sim::env_var!("HEAPLOG").is_ok() { eprintln!("[heap] {} alloc {addr:#x} size {size:#x} (reused)", self.name); }
            return addr;
        }
        if self.next + size > self.base + self.size {
            // never a silent null (2026-12-04): the loader read a level into a null buffer and reported success; the game
            // ends here through the crash path (crash log in ~/renowhere-dumps) with this message
            let msg = format!("reNowhere: the game's {} is exhausted: allocation of {n:#x} with {:#x} of {:#x} used ({:#x} live in {} blocks, largest free block {:#x}). Please report this with the crash log.",
                self.name, self.next - self.base, self.size, self.live(), self.blocks.len(), self.free_list.values().max().copied().unwrap_or(0));
            eprintln!("[loadio] {msg} (level {:#x})", { let g = mem.u32(0x52fd00); if g != 0 { mem.u32(g + 0x10000) } else { 0 } });
            panic!("{msg}");
        }
        let addr = self.next;
        self.next += size;
        self.blocks.insert(addr, size);
        if size >= 0x10000 && sim::env_var!("HEAPLOG").is_ok() { eprintln!("[heap] {} alloc {addr:#x} size {size:#x}", self.name); }
        addr
    }
    /// unknown or null pointers are ignored
    pub fn free(&mut self, p: u32) {
        let Some(size) = (if p == 0 { None } else { self.blocks.remove(&p) }) else { return };
        if size >= 0x10000 && sim::env_var!("HEAPLOG").is_ok() { eprintln!("[heap] {} free {p:#x} size {size:#x}", self.name); }
        let (mut a, mut s) = (p, size);
        if let Some((&pa, &ps)) = self.free_list.range(..a).next_back() {
            if pa + ps == a { self.free_list.remove(&pa); a = pa; s += ps; }
        }
        if let Some(ns) = self.free_list.remove(&(a + s)) { s += ns; }
        if a + s == self.next { self.next = a; } else { self.free_list.insert(a, s); }
    }
}

pub struct LoadIo {
    root: PathBuf,
    files: HashMap<u32, File>,
    next_fd: u32,
    /// the game's malloc heap (0x44fc30 / 0x44fd70)
    pub heap: Arena,
    /// DirectSound buffer memory (render::dsound through renderhost): DS_BASE / DS_SIZE
    pub ds_heap: Arena,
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
    /// "PS1 speech": the sidecar cache and the PS1 clip playing in place of the PC stream (crate::ps1voice)
    pub ps1speech: crate::ps1voice::Ps1Speech,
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
    /// the last level pack opened (lowercase file name): the language screen hands its choice on when the next one opens
    last_pack: String,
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
            heap: Arena::new("memory heap", heap_base, heap_size),
            ds_heap: Arena::new("sound memory", DS_BASE, DS_SIZE),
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
            ps1speech: Default::default(),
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
            last_pack: String::new(),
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
        if let Some((p, f)) = self.save_file(&rel).filter(|f| f.exists()).and_then(|p| File::open(&p).ok().map(|f| (p, f))) {
            if self.log { eprintln!("[loadio] open (save folder) {}", p.display()); }
            let fd = self.next_fd; self.files.insert(fd, f); self.next_fd += 1; return fd;
        }
        // the language screen (hand-written 2026-11-30): level 2's LANGUAGE.BZE is on no PC disc; the launcher converts
        // it from the player's PS1 disc into <game>/ps1lang (the boot asks for level 2 only when the screen is due)
        if crate::settings::PS1_EXTRAS && rel.rsplit('/').next().is_some_and(|n| n.eq_ignore_ascii_case("language.bze")) {
            let p = self.game_root().join("ps1lang").join("language.bze");
            if let Ok(f) = File::open(&p) {
                if self.log { eprintln!("[loadio] open {} (language screen)", p.display()); }
                crate::menuhost::note_level_file(&p.to_string_lossy());
                self.language_handover(mem, &p);
                let fd = self.next_fd; self.files.insert(fd, f); self.next_fd += 1; return fd;
            }
        }
        let mut path_buf = self.root.clone();
        for component in rel.split('/') {
            if component.is_empty() || component == "." { continue; }
            if component == ".." { path_buf.pop(); continue; }
            let want = component.to_lowercase();
            let hit = std::fs::read_dir(&path_buf).ok().and_then(|es| es.flatten().find(|e| e.file_name().to_string_lossy().to_lowercase() == want));
            match hit { Some(e) => path_buf = e.path(), None => { if self.log { eprintln!("[loadio] not found: {}", self.cstr(mem, path)); } return u32::MAX } }
        }
        // "PS1 sounds" (hand-written 2026-11-30): a level pack the launcher converted from the player's PS1 disc
        // (<game>/ps1sound/<pack name in lowercase>: the PC pack with the PS1 sound tables and samples) is read
        // instead of the PC one; toggle off or no converted pack: the PC file, as before
        let ps1 = sim::features::on(sim::features::Feature::Ps1Sounds)
            .then(|| path_buf.file_name().map(|n| n.to_string_lossy().to_lowercase()))
            .flatten()
            .filter(|n| n.ends_with(".bze"))
            .and_then(|n| path_buf.parent()?.parent().map(|g| g.join("ps1sound").join(n)))
            .filter(|p| p.is_file());
        match File::open(ps1.as_ref().unwrap_or(&path_buf)) {
            Ok(file) => {
                if let (Some(p), true) = (&ps1, self.log) { eprintln!("[loadio] PS1 sounds: {}", p.display()); }
                self.language_handover(mem, &path_buf);
                if path_buf.extension().is_some_and(|e| e.eq_ignore_ascii_case("xa")) { load_prof(false); }
                if self.log {
                    // LOADLOG timing: the open's time (glhost::t0), and the upload counters restart here
                    let t = crate::glhost::t0_ms(); LAST_OPEN_MS.store(t.max(1), std::sync::atomic::Ordering::Relaxed);
                    let (n, us) = (LOAD_UPLOADS[0].load(std::sync::atomic::Ordering::Relaxed), LOAD_UPLOADS[1].load(std::sync::atomic::Ordering::Relaxed));
                    eprintln!("[loadio] t {t} ms mono {:.6} (uploads so far {n}, {:.1} ms) open {} -> fd {} calls {:x?}", mono_s(), us as f64 / 1000.0, path_buf.display(), self.next_fd, sim::gen::CALLS.with(|c| c.borrow().clone()));
                }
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
    pub fn heap_alloc(&mut self, mem: &mut Mem, n: u32) -> u32 { self.heap.alloc(mem, n) }

    /// free (0x44fd70)
    pub fn heap_free(&mut self, _mem: &mut Mem, p: u32) { self.heap.free(p) }
    /// DirectSound buffer memory (DS_BASE region)
    pub fn ds_alloc(&mut self, mem: &mut Mem, n: u32) -> u32 { self.ds_heap.alloc(mem, n) }
    pub fn ds_free(&mut self, p: u32) { self.ds_heap.free(p) }

    /// the heaps' bookkeeping, saved around a pass on a discarded memory copy (the draw-only picture pass)
    pub fn heap_state(&self) -> (Arena, Arena) { (self.heap.clone(), self.ds_heap.clone()) }
    pub fn heap_restore(&mut self, s: (Arena, Arena)) { (self.heap, self.ds_heap) = s; }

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
    }
    /// an exhausted heap ends the game loudly, never a null pointer the game reads as a buffer
    #[test]
    #[should_panic(expected = "heap is exhausted")]
    fn heap_exhausted_panics() {
        let mut mem = Mem::default(); let mut l = io();
        let _ = l.heap_alloc(&mut mem, 0x2000);
    }
    /// DirectSound memory lives in its own region: it never takes from the game's heap, frees go back to it, and its
    /// exhaustion is reported as its own
    #[test]
    fn ds_memory_is_its_own_region() {
        let mut mem = Mem::default(); let mut l = io();
        let d = l.ds_alloc(&mut mem, 0x100);
        assert_eq!(d, DS_BASE);
        assert!(l.heap.blocks.is_empty() && l.heap.next == l.heap.base, "the game heap is untouched");
        let e = l.ds_alloc(&mut mem, 0x10);
        l.ds_free(d); l.ds_free(e);
        assert_eq!((l.ds_heap.next, l.ds_heap.blocks.len(), l.ds_heap.free_list.len()), (DS_BASE, 0, 0), "freed back to the bump area");
    }
    #[test]
    #[should_panic(expected = "sound memory is exhausted")]
    fn ds_memory_exhaustion_is_loud() {
        let mut mem = Mem::default();
        let mut a = Arena::new("sound memory", 0x10000, 0x1000);
        let _ = a.alloc(&mut mem, 0x2000);
    }
    /// the game heap, the DirectSound region, the actor pool and the text slots do not overlap (hotfix-0.3.1)
    #[test]
    fn port_regions_do_not_overlap() {
        let r: [(&str, u64, u64); 4] = [("heap", HEAP_BASE as u64, HEAP_SIZE as u64), ("sound", DS_BASE as u64, DS_SIZE as u64),
            ("actor pool", crate::actdist::PP_BASE as u64, crate::actdist::PP_MAX as u64 * 0xb8), ("text slots", crate::menuhost::SCRATCH as u64, 0x10000)];
        for (i, &(n1, b1, l1)) in r.iter().enumerate() {
            for &(n2, b2, l2) in &r[i + 1..] { assert!(b1 + l1 <= b2 || b2 + l2 <= b1, "{n1} and {n2} overlap"); }
        }
    }
    /// every host builds its heap from HEAP_BASE / HEAP_SIZE (2026-12-04: the size was a literal in six places)
    #[test]
    fn every_host_uses_the_heap_constants() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let mut seen = 0;
        for dir in ["render/src", "render/examples", "texdump/src"] {
            for e in std::fs::read_dir(root.join(dir)).unwrap() {
                let p = e.unwrap().path();
                if p.extension().map_or(true, |x| x != "rs") || p.ends_with("loadio.rs") { continue; }
                let t = std::fs::read_to_string(&p).unwrap();
                for l in t.lines().filter(|l| l.contains("LoadIo::new(")) {
                    seen += 1;
                    assert!(l.contains("HEAP_BASE") && l.contains("HEAP_SIZE"), "{}: heap not from the constants: {}", p.display(), l.trim());
                }
                assert!(!t.contains("0x0200_0000"), "{}: the old heap size literal", p.display());
            }
        }
        assert!(seen >= 6, "only {seen} LoadIo::new calls found");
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
    /// the language screen (level 2, LANGUAGE.BZE: the PS1's start-screen choice; hand-written 2026-11-30): the PC exe
    /// never writes the choice back - it keeps the language in 0x9ca828 (config.pc byte 8) and copies it into the game
    /// variable PS1-RAM + 0x10050 at boot and at a new game. So when the next level pack opens after it, the chosen
    /// variable goes to 0x9ca828 and config.pc, and the session keeps it as on the PS1. Inert unless level 2 ran.
    fn language_handover(&mut self, mem: &mut Mem, path: &std::path::Path) {
        let name = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        if !name.ends_with(".bze") || name == "loading.bze" { return; }
        if std::mem::replace(&mut self.last_pack, name.clone()) == "language.bze" && name != "language.bze" {
            let mut lang = mem.u8((mem.i32(0x52fd00) as u32).wrapping_add(0x10050));
            // the PS1 screen lists all six languages (level data); a PC install has speech for some only (US disc: 00, 01,
            // 03). Without its speechNN.xa a language would play silent cutscenes (checked: no crash, the timing holds),
            // so such a choice falls back to English (text and speech)
            let speech = format!("speech{lang:02}.xa");
            let has = std::fs::read_dir(self.game_root().join("speeches")).ok()
                .is_some_and(|d| d.flatten().any(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case(&speech)));
            if lang <= 5 && !has {
                eprintln!("[loadio] language {lang}: no {speech} installed, English instead");
                lang = 0;
                mem.set_u8((mem.i32(0x52fd00) as u32).wrapping_add(0x10050), 0);
            }
            if lang <= 5 {
                mem.set_u8(0x9ca828, lang);
                self.set_config_language(lang);
            }
        }
        // the speech language is taken only when a level pack opens (review 2026-12-01): the level-pack loader 0x42e7a0
        // innermost, not under the title-screen (0x430f30) or loading-picture (0x430e60) loaders, so the XA file, its
        // lengths and offsets and the level's voice banks always come from one value
        let level_pack = sim::gen::CALLS.with(|c| { let c = c.borrow(); c.last() == Some(&0x42e7a0) && !c.iter().any(|&f| f == 0x430f30 || f == 0x430e60) });
        if level_pack { Self::latch_speech(); }
        if self.log { eprintln!("[loadio] {name}: {}", if level_pack { "level pack, speech language taken" } else { "not a level pack, speech language kept" }); }
        if level_pack { load_prof(true); }
    }

    /// "English speech" latch: the option's state taken when a level pack opens (and at the first speech read), so the
    /// XA file, its clip lengths and offsets and the level's voice banks always come from one language, whatever the
    /// menu does mid-level (advisor 2026-12-01); the setting applies from the next level load
    pub fn latch_speech() {
        let on = sim::features::on(sim::features::Feature::EnglishSpeech);
        if SPEECH_EN.swap(if on { 2 } else { 1 }, Relaxed) != if on { 2 } else { 1 } { eprintln!("[loadio] English speech {}", if on { "on" } else { "off" }); }
    }

    /// the language-screen choice into config.pc byte 8 (hand-written 2026-11-30), written where the game writes its
    /// files (the save folder; the installed config.pc is only read): the save copy if there is one, else the game's,
    /// never a made-up file
    pub fn set_config_language(&mut self, lang: u8) {
        let Some(dst) = self.save_file("config.pc") else { return };
        let src = if dst.is_file() { Some(dst.clone()) } else {
            std::fs::read_dir(&self.root).ok().and_then(|es| es.flatten().find(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case("config.pc"))).map(|e| e.path())
        };
        let Some(mut b) = src.and_then(|p| std::fs::read(p).ok()).filter(|b| b.len() > 8) else { return };
        b[8] = lang;
        let part = dst.with_extension("pc.part");
        if std::fs::write(&part, &b).and_then(|_| std::fs::rename(&part, &dst)).is_err() { eprintln!("[loadio] config.pc: cannot write {}", dst.display()); }
        if self.log { eprintln!("[loadio] language {lang} -> {}", dst.display()); }
    }

    /// the game folder (the parent of bin)
    pub fn game_root(&self) -> PathBuf { self.root.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| self.root.clone()) }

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

// "English speech" (eu10-gating step 3, advisor 2026-12-01; hand-written): the language of the speech for the reads the
// generated code routes to the host (HOST_SPEECH_LANG: 0x41e1e0, 0x41e2b0, 0x42e7a0's voice records and language chunk)
// and the PS1 speech sidecar. Off: the game's own variable +0x10050 as it is now (the original, unclamped). On: English
// (0) for a game language 0..5; any other value stays as it is (0x41e1e0 opens Speech00 for it, as the original).
static SPEECH_EN: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
use std::sync::atomic::Ordering::Relaxed;

pub fn speech_lang(mem: &Mem) -> u32 {
    let raw = mem.u8((mem.i32(0x52fd00) as u32).wrapping_add(0x10050)) as u32;
    if SPEECH_EN.load(Relaxed) == 0 { LoadIo::latch_speech(); }
    speech_lang_of(raw, SPEECH_EN.load(Relaxed) == 2)
}

pub fn speech_lang_of(raw: u32, english: bool) -> u32 { if english && raw <= 5 { 0 } else { raw } }

#[cfg(test)]
mod speech_lang_tests {
    #[test]
    fn off_is_the_raw_value_on_is_english() {
        for raw in 0..=255u32 { assert_eq!(super::speech_lang_of(raw, false), raw); }
        for raw in 0..=5u32 { assert_eq!(super::speech_lang_of(raw, true), 0); }
        assert_eq!(super::speech_lang_of(6, true), 6);
    }

    /// the generated code reads the game's language variable raw only where it must stay the game language: the
    /// 0x42e7a0 clamp, its loading-screen name and its level text ('J'), and 0x407190's save/restore; every speech read
    /// goes through the host (8 calls: 0x41e1e0 1, 0x41e2b0 4, 0x42e7a0 3)
    #[test]
    fn speech_reads_go_through_the_host() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/..");
        let read = |f: &str| std::fs::read_to_string(format!("{root}/{f}")).unwrap();
        let raw_reads = |t: &str| t.lines().filter(|l| l.contains("0x10050") && !l.trim_start().starts_with("mem.set_u8(")).count();
        let loader = read("render/src/gen_loader.rs");
        assert_eq!(raw_reads(&loader), 3, "raw reads of +0x10050 in gen_loader.rs");
        assert_eq!(loader.matches("crate::loadio::speech_lang(mem)").count(), 8);
        let sim: usize = std::fs::read_dir(format!("{root}/sim/src/gen/fns")).unwrap().flatten()
            .map(|e| raw_reads(&std::fs::read_to_string(e.path()).unwrap())).sum();
        assert_eq!(sim, 1, "raw reads in the sim (0x407190 save/restore)");
    }
}

/// LOADLOG timing (diagnostics, 2026-12-02): the last file open (glhost::t0 ms, 0 = none) and the texture uploads so far
/// (count, microseconds; a running total, compared between lines)
pub static LAST_OPEN_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub static LOAD_UPLOADS: [std::sync::atomic::AtomicU64; 2] = [const { std::sync::atomic::AtomicU64::new(0) }; 2];
/// CLOCK_MONOTONIC in seconds (LOADLOG: lines a `perf record -k CLOCK_MONOTONIC` profile can be cut at); 0 elsewhere
pub fn mono_s() -> f64 {
    #[cfg(target_os = "linux")]
    { let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 }; unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts); } ts.tv_sec as f64 + ts.tv_nsec as f64 / 1e9 }
    #[cfg(not(target_os = "linux"))]
    { 0.0 }
}

/// LOADPROF=1 (diagnostic, 2026-12-02; perf is refused in this environment): a sampler thread reads the innermost
/// running generated function (sim::gen::NOW_FN) every 100 us from a level pack's open to the next .xa open (the
/// level's music: the load is done) and prints the 25 most frequent; host work inside a function counts to it
pub fn load_prof(start: bool) {
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
    static ON: AtomicBool = AtomicBool::new(false);
    static HIST: std::sync::Mutex<Option<(std::time::Instant, std::collections::HashMap<u32, u32>)>> = std::sync::Mutex::new(None);
    if sim::env_var!("LOADPROF").is_err() { return; }
    static THREAD: std::sync::Once = std::sync::Once::new();
    THREAD.call_once(|| { std::thread::spawn(|| loop {
        std::thread::sleep(std::time::Duration::from_micros(100));
        if ON.load(Relaxed) { if let Ok(mut h) = HIST.lock() { if let Some((_, m)) = h.as_mut() { *m.entry(sim::gen::NOW_FN.load(Relaxed)).or_insert(0) += 1; } } }
    }); });
    if start {
        if !ON.swap(true, Relaxed) { if let Ok(mut h) = HIST.lock() { *h = Some((std::time::Instant::now(), Default::default())); } }
    } else if ON.swap(false, Relaxed) {
        if let Ok(mut h) = HIST.lock() { if let Some((t0, m)) = h.take() {
            let ms = t0.elapsed().as_secs_f64() * 1000.0;
            let n: u32 = m.values().sum();
            let mut v: Vec<(u32, u32)> = m.into_iter().collect(); v.sort_by(|a, b| b.1.cmp(&a.1));
            eprintln!("[loadprof] {ms:.0} ms, {n} samples (innermost generated function; 0 = host outside generated code)");
            for (f, c) in v.iter().take(25) { eprintln!("[loadprof] {f:#08x} {:5.1}% ~{:.0} ms", 100.0 * *c as f64 / n.max(1) as f64, ms * *c as f64 / n.max(1) as f64); }
        } }
    }
}
