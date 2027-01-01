//! BBLIT-Remaster's GL call recorder (glrec.c 99-390 / glrec.h, MIT, InLineR495) over our recorded calls: one snapshot
//! per step for BBLIT's GPU path (GPU blend step 3, chunk 1, tools/ai_specs/bbgpu_rs.md). Fed in glhost at the swap with
//! the raw recording (before the list sort, decal pulls and plaque edits). Local-model draft rewritten by Claude (state
//! order, cap bits, projection matrix mode, prims counted when complete, byte colours not recorded as in BBLIT).

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct BbVert { pub x: f32, pub y: f32, pub z: f32, pub u: f32, pub v: f32, pub rgba: u32, pub obj: u32, pub local: u16, pub tag: u8, pub fl: u8 }

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct BbPrim { pub first: u32, pub state: u16, pub nverts: u8 }

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct BbState { pub caps: u32, pub tex: u32, pub bsrc: u32, pub bdst: u32, pub afunc: u32, pub dfunc: u32, pub shade: u32, pub aref: f32, pub ortho: [f64; 6] }

#[derive(Clone, Default, Debug)]
pub struct Snapshot {
    pub verts: Vec<BbVert>, pub prims: Vec<BbPrim>, pub states: Vec<BbState>, pub overflow: bool,
    /// glrec.h's per-step fields, filled at the swap: the build counter [0x4b18fc], the level-load counter, the camera
    /// words (crate::hfrcam), the player position [[0x4b324c]+0xe4..] (world, up = -y), BBLIT M8's push-out (world shift)
    /// and the player's parts (list +0x78)
    pub build: u32, pub level_gen: u32, pub cam8: Option<[u32; 8]>, pub ply: [f64; 3], pub pu_d: [f64; 3], pub pu_parts: Vec<u32>,
    /// BBLIT's variant table of this build (scan_variants), the fog range D (0 = no fog; already x the draw-distance
    /// multiplier) and F_cull (Hor+ compression, 1 = none)
    pub variants: Vec<i8>, pub fog_d: f64, pub fcull: f64,
    /// the level id [[0x52fd00]+0x10000] (None without game RAM) and the pause byte [0x4b226c] (hud_gameplay)
    pub level: Option<u32>, pub paused: bool,
    /// BBLIT bb_rec_publish's t: the publish time on the game thread, seconds on crate::glhost::t0() (the pacer's tick
    /// grid; 2026-11-26: the render thread's receive time was rounded to its frame)
    pub t: f64,
}

pub const CAP_TEXTURE: u32 = 0x01;
pub const CAP_BLEND: u32 = 0x02;
pub const CAP_ALPHA: u32 = 0x04;
pub const CAP_DEPTH: u32 = 0x08;
pub const CAP_CULL: u32 = 0x10;
pub const CAP_FOG: u32 = 0x20;
pub const MAX_VERTS: usize = 98304;
pub const MAX_PRIMS: usize = 32768;
pub const MAX_STATES: usize = 4096;
/// vertex flags (glrec.h): no fog / backdrop
pub const VF_NOFOG: u8 = 1;
pub const VF_SKY: u8 = 2;

/// the engine's shadow GL state (glrec.c `sh`)
#[derive(Clone, Copy)]
struct Shadow { caps: u32, bsrc: u32, bdst: u32, afunc: u32, dfunc: u32, shade: u32, tex: u32, matrix_mode: u32, aref: f32, ortho: [f64; 6], rgba: u32, u: f32, v: f32 }

#[derive(Clone)]
pub struct Recorder { sh: Shadow, in_begin: bool, cur_mode: u32, block_state: u16, prim_fill: u32, snap: Snapshot }

impl Default for Recorder { fn default() -> Self { Self::new() } }

fn cap_bit(cap: u32) -> u32 {
    match cap { 0x0de1 => CAP_TEXTURE, 0x0be2 => CAP_BLEND, 0x0bc0 => CAP_ALPHA, 0x0b71 => CAP_DEPTH, 0x0b44 => CAP_CULL, 0x0b60 => CAP_FOG, _ => 0 }
}

/// glrec.c pack_rgba: r | g << 8 | b << 16 | a << 24, each clamped and rounded
pub fn pack_rgba(r: f32, g: f32, b: f32, a: f32) -> u32 {
    let mut out = 0u32;
    for (i, c) in [r, g, b, a].into_iter().enumerate() {
        let f = if c < 0.0 { 0.0 } else if c > 1.0 { 1.0 } else { c };
        out |= ((f * 255.0 + 0.5) as u32) << (8 * i);
    }
    out
}

impl Recorder {
    pub fn new() -> Self {
        // the C initializer: caps 0, bsrc 1, bdst 0, afunc 0x207, dfunc 0x201, shade 0x1d01, tex 0, matrix 0x1700, aref 0,
        // ortho identity, white, uv 0
        Recorder { sh: Shadow { caps: 0, bsrc: 1, bdst: 0, afunc: 0x207, dfunc: 0x201, shade: 0x1d01, tex: 0, matrix_mode: 0x1700, aref: 0.0,
                                ortho: [-1.0, 1.0, -1.0, 1.0, 1.0, -1.0], rgba: 0xffff_ffff, u: 0.0, v: 0.0 },
                   in_begin: false, cur_mode: 0, block_state: 0, prim_fill: 0, snap: Snapshot::default() }
    }

    /// the state at glBegin; equal consecutive states are not repeated
    fn capture_state(&mut self) -> u16 {
        let s = BbState { caps: self.sh.caps, tex: self.sh.tex, bsrc: self.sh.bsrc, bdst: self.sh.bdst, afunc: self.sh.afunc, dfunc: self.sh.dfunc,
                          shade: self.sh.shade, aref: self.sh.aref, ortho: self.sh.ortho };
        if let Some(l) = self.snap.states.last() { if *l == s { return (self.snap.states.len() - 1) as u16; } }
        if self.snap.states.len() >= MAX_STATES { self.snap.overflow = true; return (self.snap.states.len() - 1) as u16; }
        self.snap.states.push(s);
        (self.snap.states.len() - 1) as u16
    }

    fn put_vertex(&mut self, x: f32, y: f32, z: f32, tag: u8, obj: u32, local: u16, fl: u8) {
        let per = match self.cur_mode { 4 => 3, 7 => 4, _ => 0 };
        if per == 0 { return; }
        let nprims_done = self.snap.prims.len() - (self.prim_fill > 0) as usize;
        if self.snap.verts.len() >= MAX_VERTS || (self.prim_fill == 0 && nprims_done >= MAX_PRIMS) { self.snap.overflow = true; return; }
        if self.prim_fill == 0 { self.snap.prims.push(BbPrim { first: self.snap.verts.len() as u32, state: self.block_state, nverts: per as u8 }); }
        self.snap.verts.push(BbVert { x, y, z, u: self.sh.u, v: self.sh.v, rgba: self.sh.rgba, obj, local, tag, fl });
        self.prim_fill += 1;
        if self.prim_fill == per { self.prim_fill = 0; }
    }

    /// an incomplete primitive is dropped (its vertices and its entry)
    fn close_block(&mut self) {
        if self.prim_fill > 0 {
            let n = self.snap.verts.len() - self.prim_fill as usize;
            self.snap.verts.truncate(n);
            self.snap.prims.pop();
            self.prim_fill = 0;
        }
    }

    /// one recorded call; `vert` = (x, y, z, tag, obj, local, fl) for a vertex call
    pub fn call(&mut self, name: &str, w: &[u32], vert: Option<(f32, f32, f32, u8, u32, u16, u8)>) {
        let f = |i: usize| f32::from_bits(w.get(i).copied().unwrap_or(0));
        match name {
            "glBegin" => { if !self.in_begin { self.in_begin = true; self.cur_mode = w[0]; self.prim_fill = 0; self.block_state = self.capture_state(); } }
            "glEnd" => { if self.in_begin { self.close_block(); self.in_begin = false; } }
            "glVertex3f" | "glVertex3fv" => { if self.in_begin { if let Some((x, y, z, tag, obj, local, fl)) = vert { self.put_vertex(x, y, z, tag, obj, local, fl); } } }
            "glColor3f" => self.sh.rgba = pack_rgba(f(0), f(1), f(2), 1.0),
            "glColor4f" => self.sh.rgba = pack_rgba(f(0), f(1), f(2), f(3)),
            "glTexCoord2f" => { self.sh.u = f(0); self.sh.v = f(1); }
            "glEnable" => self.sh.caps |= cap_bit(w[0]),
            "glDisable" => self.sh.caps &= !cap_bit(w[0]),
            "glBlendFunc" => { self.sh.bsrc = w[0]; self.sh.bdst = w[1]; }
            "glAlphaFunc" => { self.sh.afunc = w[0]; self.sh.aref = f(1); }
            "glDepthFunc" => self.sh.dfunc = w[0],
            "glShadeModel" => self.sh.shade = w[0],
            "glMatrixMode" => self.sh.matrix_mode = w[0],
            "glLoadIdentity" => { if self.sh.matrix_mode == 0x1701 { self.sh.ortho = [-1.0, 1.0, -1.0, 1.0, 1.0, -1.0]; } }
            "glOrtho" => {
                if self.sh.matrix_mode == 0x1701 && w.len() >= 12 {
                    for k in 0..6 { self.sh.ortho[k] = f64::from_bits(w[2 * k] as u64 | (w[2 * k + 1] as u64) << 32); }
                }
            }
            "glBindTexture" => self.sh.tex = w[1],
            _ => {}
        }
    }

    /// A whole face; `place` None: it has none in a texture. Colours and places stay for what comes after it, as with single calls.
    pub fn face(&mut self, corners: &[(BbVert, Option<[f32; 2]>)]) {
        self.cur_mode = if corners.len() == 4 { 7 } else { 4 };
        self.prim_fill = 0;
        self.block_state = self.capture_state();
        for (c, place) in corners {
            self.sh.rgba = c.rgba;
            if let Some([u, v]) = *place { (self.sh.u, self.sh.v) = (u, v); }
            self.put_vertex(c.x, c.y, c.z, c.tag, c.obj, c.local, c.fl);
        }
        self.close_block();
    }

    /// The first difference between what two recorders have: every primitive with its state and corners.
    pub fn differs(&self, new: &Recorder) -> Option<String> {
        let (a, b) = (&self.snap, &new.snap);
        for (i, (p, q)) in a.prims.iter().zip(&b.prims).enumerate() {
            let (s, t) = (&a.states[p.state as usize], &b.states[q.state as usize]);
            if s != t { return Some(format!("face {i}: {s:?} | {t:?}")); }
            if p.nverts != q.nverts { return Some(format!("face {i}: {} corners | {}", p.nverts, q.nverts)); }
            for k in 0..p.nverts as usize {
                let (v, w) = (&a.verts[p.first as usize + k], &b.verts[q.first as usize + k]);
                let bits = |v: &BbVert| [v.x, v.y, v.z, v.u, v.v].map(f32::to_bits);
                if bits(v) != bits(w) || (v.rgba, v.obj, v.local, v.tag, v.fl) != (w.rgba, w.obj, w.local, w.tag, w.fl) { return Some(format!("face {i} corner {k}: {v:?} | {w:?}")); }
            }
        }
        if (a.prims.len(), a.verts.len(), a.overflow) != (b.prims.len(), b.verts.len(), b.overflow) { return Some(format!("{} faces | {}", a.prims.len(), b.prims.len())); }
        let last = |s: &Shadow| (s.caps, s.bsrc, s.bdst, s.afunc, s.dfunc, s.shade, s.tex, s.rgba, [s.aref, s.u, s.v].map(f32::to_bits), s.ortho);
        (last(&self.sh) != last(&new.sh)).then(|| format!("what is left for the next drawing: {:?} | {:?}", last(&self.sh), last(&new.sh)))
    }
    pub fn faces(&self) -> usize { self.snap.prims.len() }

    /// the step's snapshot (an open block is closed as at glEnd); the shadow state carries over to the next step
    pub fn take(&mut self) -> Snapshot {
        self.close_block();
        self.in_begin = false;
        std::mem::take(&mut self.snap)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fb(x: f32) -> u32 { x.to_bits() }
    #[test]
    fn records_prims_states_and_drops_incomplete() {
        let mut r = Recorder::new();
        r.call("glEnable", &[0x0de1], None);
        r.call("glBindTexture", &[0x0de1, 7], None);
        r.call("glColor4f", &[fb(1.0), fb(0.5), fb(0.0), fb(0.25)], None);
        r.call("glBegin", &[7], None);
        for k in 0..6 { r.call("glTexCoord2f", &[fb(k as f32), fb(0.0)], None); r.call("glVertex3f", &[], Some((k as f32, 0.0, -10.0, 1, 9, k, 0))); }
        r.call("glEnd", &[], None);
        let s = r.take();
        // one quad kept, the 2 extra vertices dropped with their primitive
        assert_eq!((s.verts.len(), s.prims.len(), s.states.len()), (4, 1, 1));
        assert_eq!(s.states[0].caps, CAP_TEXTURE);
        assert_eq!(s.states[0].tex, 7);
        assert_eq!(s.verts[3].u, 3.0);
        // 1 -> 255, 0.5 -> 128 (127.5 + 0.5 = 128), 0 -> 0, 0.25 -> 64 (63.75 + 0.5 = 64.25)
        assert_eq!(s.verts[0].rgba, 255 | 128 << 8 | 64 << 24);
        assert_eq!(s.prims[0].nverts, 4);
    }

    /// A face given as a whole and corner by corner; every single error is found, also in what stays for the next drawing.
    #[test]
    fn a_whole_face_is_recorded_like_its_calls() {
        let corner = |k: u16| BbVert { x: k as f32, y: 2.0, z: -10.0, rgba: pack_rgba(1.0, 0.5, 0.0, 0.25), obj: 9, local: k, tag: 1, fl: VF_SKY, ..Default::default() };
        let start = || { let mut r = Recorder::new(); r.call("glEnable", &[0x0de1], None); r.call("glBindTexture", &[0x0de1, 7], None); r };
        let calls = |n: u16| {
            let mut r = start();
            r.call("glBegin", &[if n == 4 { 7 } else { 4 }], None);
            for k in 0..n {
                r.call("glColor4f", &[fb(1.0), fb(0.5), fb(0.0), fb(0.25)], None);
                r.call("glTexCoord2f", &[fb(k as f32), fb(0.5)], None);
                r.call("glVertex3f", &[], Some((k as f32, 2.0, -10.0, 1, 9, k, VF_SKY)));
            }
            r.call("glEnd", &[], None);
            r
        };
        let face = |n: u16, change: &dyn Fn(&mut Vec<(BbVert, Option<[f32; 2]>)>)| {
            let mut c: Vec<_> = (0..n).map(|k| (corner(k), Some([k as f32, 0.5]))).collect();
            change(&mut c);
            let mut r = start();
            r.face(&c);
            r
        };
        for n in [3, 4] { assert_eq!(calls(n).differs(&face(n, &|_| ())), None); }
        assert!(calls(3).differs(&face(4, &|_| ())).is_some());
        assert!(calls(3).differs(&start()).is_some(), "nothing recorded is no equality");
        let changes: [&dyn Fn(&mut Vec<(BbVert, Option<[f32; 2]>)>); 5] =
            [&|c| c[1].0.z = -10.5, &|c| c[2].0.rgba ^= 1, &|c| c[0].0.obj = 8, &|c| c[2].0.fl = 0, &|c| c[2].1 = None];
        for (i, change) in changes.into_iter().enumerate() { assert!(calls(3).differs(&face(3, change)).is_some(), "change {i}"); }
        let mut r = face(3, &|_| ());
        r.call("glDisable", &[0x0de1], None);
        assert!(calls(3).differs(&r).is_some(), "what is left behind");
    }
}
