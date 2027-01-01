//! PIECELOG=<file> (diagnostic, for the references of 0.4.2): the list of the pieces the game thread draws, as the host is given
//! them (GlHost::call_body, after the letters our menus hide have been left out), in both presets and without a renderer
//! (NORENDER=1). Every buffer swap gets one line of sums; every PIECES_EVERY-th main-loop step (default 60, 0 = none) and the steps
//! in PIECES_AT=<step>,<step>.. also get the pieces themselves; every texture upload gets the sum of its texels. The log only reads.
//! Format (little endian): "RNPL" u32 1, then records:
//!   0  sums:   u32 step, swap, build, pieces, vertices, u64 sum
//!   1  pieces: as 0, then u32 states, states x 16 u32, pieces x (u16 state, u8 corners, u8 0), vertices x 32 bytes
//!   2  upload: u32 step, name, width, height, u64 sum
//!   9  end:    u32 swaps (a file without it was cut off)
use std::cell::RefCell;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::sync::OnceLock;

/// GL state of a piece: caps, texture, blend source and target, alpha function and its value, depth function, depth writes, shading,
/// projection (sum of its six numbers, two words), viewport (two words), then the host's own: blend mode, colour scale, x scale.
type StateWords = [u32; 16];
const CAPS: [u32; 6] = [0x0de1, 0x0be2, 0x0bc0, 0x0b71, 0x0b44, 0x0b60];
const START: u64 = 0xcbf2_9ce4_8422_2325;

fn sum(h: u64, bytes: &[u8]) -> u64 { bytes.iter().fold(h, |h, &x| (h ^ x as u64).wrapping_mul(0x100_0000_01b3)) }

/// what the host adds to a vertex: who wrote it (see glhost: pool_obj, pool_local, pool_tag, pool_kind)
#[derive(Clone, Copy, Default)]
pub struct Owner { pub obj: u32, pub local: u16, pub tag: u8, pub kind: u8 }

struct Log {
    w: BufWriter<File>,
    every: u32,
    at: Vec<u32>,
    now: StateWords,
    matrix_mode: u32,
    colour: u32,
    uv: [u32; 2],
    corners: usize,
    block: u16,
    states: Vec<StateWords>,
    pieces: Vec<(u16, u8)>,
    vertices: Vec<u8>,
    open: usize,
    step: u32,
    swap: u32,
    swaps: u32,
}

thread_local! { static LOG: RefCell<Option<Log>> = const { RefCell::new(None) }; }

pub fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| sim::env_var!("PIECELOG").is_ok())
}

fn colour(c: [f32; 4]) -> u32 { crate::bbsnap::pack_rgba(c[0], c[1], c[2], c[3]) }

impl Log {
    fn start() -> Log {
        let path = sim::env_var!("PIECELOG").unwrap_or("");
        let file = File::create(path).unwrap_or_else(|e| { eprintln!("PIECELOG {path}: {e}"); std::process::exit(2) });
        let mut w = BufWriter::with_capacity(1 << 20, file);
        let _ = w.write_all(b"RNPL\x01\0\0\0");
        let mut now = [0u32; 16];
        now[2] = 1; now[4] = 0x207; now[6] = 0x201; now[7] = 1; now[8] = 0x1d01;
        Log { w, every: sim::env_var!("PIECES_EVERY").ok().and_then(|v| v.parse().ok()).unwrap_or(60),
              at: sim::env_var!("PIECES_AT").ok().map(|v| v.split(',').filter_map(|x| x.trim().parse().ok()).collect()).unwrap_or_default(),
              now, matrix_mode: 0x1700, colour: 0xffff_ffff, uv: [0; 2], corners: 0, block: 0, states: Vec::new(), pieces: Vec::new(),
              vertices: Vec::new(), open: 0, step: u32::MAX, swap: 0, swaps: 0 }
    }
    fn vertex(&mut self, p: [f32; 3], o: Owner) {
        if self.corners == 0 { return; }
        if self.open == 0 { self.pieces.push((self.block, self.corners as u8)); }
        let words = [p[0].to_bits(), p[1].to_bits(), p[2].to_bits(), self.uv[0], self.uv[1], self.colour, o.obj, o.local as u32 | (o.tag as u32) << 16 | (o.kind as u32) << 24];
        for x in words { self.vertices.extend_from_slice(&x.to_le_bytes()); }
        self.open = (self.open + 1) % self.corners;
    }
    /// corners of a piece that was not finished are not drawn
    fn close(&mut self) {
        if self.open > 0 { let n = self.vertices.len() - 32 * self.open; self.vertices.truncate(n); self.pieces.pop(); self.open = 0; }
        self.corners = 0;
    }
    fn put(&mut self, words: &[u32]) { for x in words { let _ = self.w.write_all(&x.to_le_bytes()); } }
}

fn with(f: impl FnOnce(&mut Log)) { LOG.with(|l| f(l.borrow_mut().get_or_insert_with(Log::start))) }

/// one GL call; `host` = the host's own state (blend mode, colour scale, x scale), taken with the piece
pub fn call(name: &str, w: &[u32], host: [u32; 3]) {
    let f = |i: usize| f32::from_bits(w.get(i).copied().unwrap_or(0));
    let byte = |i: usize| (w.get(i).copied().unwrap_or(0) & 0xff) as f32 / 255.0;
    with(|l| match name {
        "glBegin" => {
            l.close();
            l.corners = match w[0] { 4 => 3, 7 => 4, _ => 0 };
            let mut s = l.now;
            s[13..16].copy_from_slice(&host);
            if l.states.last() != Some(&s) { l.states.push(s); }
            l.block = (l.states.len() - 1).min(u16::MAX as usize) as u16;
        }
        "glEnd" => l.close(),
        "glVertex2f" => l.vertex([f(0), f(1), 0.0], Owner::default()),
        "glVertex3f" => l.vertex([f(0), f(1), f(2)], Owner::default()),
        "glColor3f" => l.colour = colour([f(0), f(1), f(2), 1.0]),
        "glColor4f" => l.colour = colour([f(0), f(1), f(2), f(3)]),
        "glColor3ub" => l.colour = colour([byte(0), byte(1), byte(2), 1.0]),
        "glColor4ub" => l.colour = colour([byte(0), byte(1), byte(2), byte(3)]),
        "glTexCoord2f" => l.uv = [w[0], w[1]],
        "glEnable" | "glDisable" => if let Some(k) = CAPS.iter().position(|&c| c == w[0]) { if name == "glEnable" { l.now[0] |= 1 << k } else { l.now[0] &= !(1 << k) } },
        "glBindTexture" => l.now[1] = w[1],
        "glBlendFunc" => { l.now[2] = w[0]; l.now[3] = w[1]; }
        "glAlphaFunc" => { l.now[4] = w[0]; l.now[5] = w[1]; }
        "glDepthFunc" => l.now[6] = w[0],
        "glDepthMask" => l.now[7] = (w[0] & 0xff != 0) as u32,
        "glShadeModel" => l.now[8] = w[0],
        "glMatrixMode" => l.matrix_mode = w[0],
        "glLoadIdentity" => if l.matrix_mode == 0x1701 { l.now[9] = 0; l.now[10] = 0; },
        "glOrtho" => if l.matrix_mode == 0x1701 {
            let h = w.iter().take(12).fold(START, |h, x| sum(h, &x.to_le_bytes()));
            l.now[9] = h as u32; l.now[10] = (h >> 32) as u32;
        },
        "glViewport" => if w.len() >= 4 { l.now[11] = (w[0] & 0xffff) | w[1] << 16; l.now[12] = (w[2] & 0xffff) | w[3] << 16; },
        _ => {}
    });
}

pub fn vertex(p: [f32; 3], owner: Owner) { with(|l| l.vertex(p, owner)); }

pub fn upload(name: u32, width: u32, height: u32, texels: impl Iterator<Item = u8>) {
    let h = texels.fold(START, |h, x| (h ^ x as u64).wrapping_mul(0x100_0000_01b3));
    let step = crate::sdlwin::STEP.load(std::sync::atomic::Ordering::Relaxed);
    with(|l| { let _ = l.w.write_all(&[2]); l.put(&[step, name, width, height, h as u32, (h >> 32) as u32]); });
}

/// a buffer swap: the pieces since the last one
pub fn swap(build: u32) {
    let step = crate::sdlwin::STEP.load(std::sync::atomic::Ordering::Relaxed);
    with(|l| {
        l.close();
        if step != l.step { l.step = step; l.swap = 0; } else { l.swap += 1; }
        let state_sums: Vec<u64> = l.states.iter().map(|s| s.iter().fold(START, |h, x| sum(h, &x.to_le_bytes()))).collect();
        let mut h = START;
        let mut from = 0;
        for &(state, corners) in &l.pieces {
            h = sum(h, &state_sums[state as usize].to_le_bytes());
            h = sum(h, &l.vertices[from..from + 32 * corners as usize]);
            from += 32 * corners as usize;
        }
        let full = l.every > 0 && step % l.every == 0 || l.at.contains(&step);
        let _ = l.w.write_all(&[full as u8]);
        l.put(&[step, l.swap, build, l.pieces.len() as u32, (l.vertices.len() / 32) as u32, h as u32, (h >> 32) as u32]);
        if full {
            l.put(&[l.states.len() as u32]);
            for s in std::mem::take(&mut l.states) { l.put(&s); }
            for (state, corners) in std::mem::take(&mut l.pieces) { let _ = l.w.write_all(&[state as u8, (state >> 8) as u8, corners, 0]); }
            let v = std::mem::take(&mut l.vertices);
            let _ = l.w.write_all(&v);
        }
        l.states.clear(); l.pieces.clear(); l.vertices.clear();
        l.swaps += 1;
    });
}

/// the end of the run: a log without this record was cut off
pub fn finish() {
    if !on() { return; }
    with(|l| { let _ = l.w.write_all(&[9]); let n = l.swaps; l.put(&[n]); let ok = l.w.flush().is_ok(); eprintln!("[piecelog] end: {n} swaps, written {ok}"); });
}
