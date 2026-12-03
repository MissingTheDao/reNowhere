//! BBLIT-Remaster's GPU path in reNowhere (render.c, MIT, InLineR495; GPU blend step 3, tools/ai_specs/bbgpu_rs.md):
//! list classification, decals, title plaques, HUD anchors, fade-in, ghost faces and the paired vertex buffer, built once
//! per pair from crate::bbsnap snapshots; drawn with render/src/bbvs.wgsl. Part a: the decal table (dc_scan) and the list
//! of a primitive (prim_list, is_world, is_translucent). Local-model draft corrected by Claude (dc_is_flat width, the
//! painted-shadow variant test, is_translucent's variant texture).

use crate::bbsnap::{BbPrim, BbVert, Snapshot, CAP_BLEND, CAP_TEXTURE, VF_SKY};
use crate::spin::Cam;

pub const TAG_NONE: u8 = 0;
pub const TAG_BLOCK: u8 = 1;
pub const TAG_PART: u8 = 2;
pub const TAG_ACTOR: u8 = 3;
pub const TAG_SHADOW: u8 = 4;
pub const TAG_HUD3D: u8 = 5;
pub const TAG_BB: u8 = 6;
pub const TAG_TEXT: u8 = 7;
pub const TAG_OVL: u8 = 8;
pub const TAG_BARS: u8 = 9;
pub const TAG_HUDBAR: u8 = 10;
pub const TAG_IMM: u8 = 15;
const Z_NEAR: f32 = 8.0;

/// BBLIT's settings for its GPU path, the defaults of lateinit.c (dist/remaster.ini leaves them as they are)
#[derive(Clone, Copy, Debug)]
pub struct BbCfg {
    pub ps1_light: i32, pub ps1_gain: i32, pub ps1_stp: i32, pub uv_centroid: i32, pub uv_clamp: i32, pub alpha_split: i32,
    pub fog: i32, pub fog_start: i32, pub fog_sharp: i32, pub shadow_act: i32, pub trans_mode: i32, pub title_logo: i32,
    pub hud_aspect: i32, pub hud_edges: i32, pub ghost: i32, pub fade_in: i32, pub push_r: i32, pub decals: i32,
}
impl Default for BbCfg {
    fn default() -> Self {
        // ps1_light: the PS1 brightness setting (renowhere.cfg ps1_light -> PS1LIGHT; 2026-11-27: was always 18, the setting
        // did nothing in gameplay); 0 = off, as BBLIT's remaster.ini ps1_light=0
        BbCfg { ps1_light: if sim::env_var!("PS1LIGHT").as_deref() == Ok("0") { 0 } else { 18 }, ps1_gain: 20, ps1_stp: 1, uv_centroid: 1, uv_clamp: 1, alpha_split: 1, fog: 1, fog_start: 75, fog_sharp: 25,
                // shadow_act: the late shadow pass (BBLIT 25); SHADOWACT=0 = the original shadows (settings: Shadows)
                shadow_act: sim::env_var!("SHADOWACT").ok().and_then(|v| v.parse().ok()).unwrap_or(25), trans_mode: 1, title_logo: 85, hud_aspect: 178, hud_edges: 1, ghost: 1, fade_in: 1, push_r: 50, decals: 1 }
    }
}
const DC_BITS: u32 = 12;

/// BBLIT is_world (render.c 312)
pub fn is_world(v: &BbVert) -> bool {
    match v.tag { TAG_HUD3D | TAG_TEXT | TAG_OVL | TAG_BARS | TAG_HUDBAR | TAG_IMM => false, TAG_BB => v.z < -Z_NEAR, _ => true }
}

/// BBLIT is_translucent (render.c 1667): blend on and (trans_mode 2, a variant texture with the texture cap, or any vertex
/// alpha under 255). `variant_mode(tex)` = the texture's PS1 mode, -1 = not a variant
pub fn is_translucent(s: &Snapshot, p: &BbPrim, trans_mode: i32, variant_mode: &dyn Fn(u32) -> i8) -> bool {
    let st = &s.states[p.state as usize];
    if trans_mode == 0 || st.caps & CAP_BLEND == 0 { return false; }
    if trans_mode == 2 { return true; }
    if st.caps & CAP_TEXTURE != 0 && st.tex < 0x800 && variant_mode(st.tex) >= 0 { return true; }
    (0..p.nverts as usize).any(|k| (s.verts[p.first as usize + k].rgba >> 24) < 255)
}

#[derive(Clone, Copy, Default)]
struct DcObj { obj: u32, lo: f32, hi: f32, x0: f32, x1: f32, z0: f32, z1: f32, nv: u32 }

fn dc_is_flat(e: &DcObj) -> bool {
    let (h, wd) = (e.hi - e.lo, (e.x1 - e.x0).max(e.z1 - e.z0));
    e.nv >= 3 && e.nv <= 64 && h <= 40.0 && if h < 2.0 { wd <= 400.0 } else { h < 0.1 * wd }
}

/// the per-pair state of BBLIT's list building
pub struct Lists { dc_tab: Vec<DcObj>, dc_build: u32, dc_count: u32, pub hud_anchor: Vec<u8>, pub title_objs: Vec<u32> }

impl Default for Lists { fn default() -> Self { Self::new() } }

impl Lists {
    pub fn new() -> Self { Lists { dc_tab: vec![DcObj::default(); 1 << DC_BITS], dc_build: u32::MAX, dc_count: 0, hud_anchor: Vec::new(), title_objs: Vec::new() } }

    fn dc_slot(&self, obj: u32) -> Option<usize> {
        let mut h = obj.wrapping_mul(0x9e37_79b1) >> (32 - DC_BITS);
        for _ in 0..(1u32 << DC_BITS) {
            if self.dc_tab[h as usize].obj == obj || self.dc_tab[h as usize].obj == 0 { return Some(h as usize); }
            h = (h + 1) & ((1 << DC_BITS) - 1);
        }
        None
    }

    /// BBLIT dc_scan (render.c 2066): per actor object its world-space extent (height from -y, width x / z), once per build
    pub fn dc_scan(&mut self, b: &Snapshot, build_id: u32, cam: Option<&Cam>, decals_on: bool) {
        if build_id == self.dc_build { return; }
        self.dc_build = build_id;
        self.dc_tab.iter_mut().for_each(|e| *e = DcObj::default());
        self.dc_count = 0;
        let (true, Some(k)) = (decals_on, cam) else { return };
        for p in &b.prims {
            let v0 = b.verts[p.first as usize];
            if v0.tag != TAG_ACTOR || v0.obj == 0 { continue; }
            let Some(h) = self.dc_slot(v0.obj) else { continue };
            if self.dc_tab[h].obj == 0 {
                self.dc_tab[h] = DcObj { obj: v0.obj, lo: 1e30, hi: -1e30, x0: 1e30, x1: -1e30, z0: 1e30, z1: -1e30, nv: 0 };
            }
            for j in 0..p.nverts as usize {
                let v = b.verts[p.first as usize + j];
                let w = k.world(&crate::bblend::to_view([v.x, v.y, v.z], 1.0 / 400.0));
                let e = &mut self.dc_tab[h];
                e.lo = e.lo.min(-w[1] as f32); e.hi = e.hi.max(-w[1] as f32);
                e.x0 = e.x0.min(w[0] as f32); e.x1 = e.x1.max(w[0] as f32);
                e.z0 = e.z0.min(w[2] as f32); e.z1 = e.z1.max(w[2] as f32);
                e.nv += 1;
            }
        }
        self.dc_count = self.dc_tab.iter().filter(|e| e.obj != 0 && dc_is_flat(e)).count() as u32;
    }

    /// BBLIT dc_flat: a flat actor object (a decal on the ground)
    pub fn dc_flat(&self, obj: u32) -> bool {
        if self.dc_count == 0 { return false; }
        self.dc_slot(obj).is_some_and(|h| self.dc_tab[h].obj == obj && dc_is_flat(&self.dc_tab[h]))
    }

    /// BBLIT prim_list (render.c 2134): 0 screen, 1 actors and translucent world, 2 sky, 3 opaque blocks, 4 shadows and
    /// decals
    pub fn prim_list(&self, b: &Snapshot, i: usize, trans_mode: i32, variant_mode: &dyn Fn(u32) -> i8) -> usize {
        let p = &b.prims[i];
        let v0 = &b.verts[p.first as usize];
        if !is_world(v0) { return 0; }
        if v0.fl & VF_SKY != 0 { return 2; }
        if v0.tag == TAG_SHADOW { return 4; }
        // a flat subtractive spot on an actor (ABR 2 quad): a painted shadow, drawn as a shadow
        let st = &b.states[p.state as usize];
        if v0.tag == TAG_ACTOR && p.nverts == 4 && st.caps & CAP_TEXTURE != 0 && st.caps & CAP_BLEND != 0 && st.tex < 0x800 && variant_mode(st.tex) == 2 { return 4; }
        if v0.tag == TAG_BLOCK && !is_translucent(b, p, trans_mode, variant_mode) { return 3; }
        if v0.tag == TAG_ACTOR && self.dc_flat(v0.obj) { return 4; }
        1
    }
}


// ---- part b: HUD anchors (render.c 2468-2560, hud_policy.h) and title plaques (2560-2636); local draft corrected by
// Claude (gap formulas, in-place union-find with path halving, the title scan's level-0 test, its start at i and limit 8)

/// BBLIT ndc_xy: engine screen x, y -> NDC through the primitive's ortho (f64, stored as f32)
pub fn ndc_xy(x: f64, y: f64, o: &[f64; 6]) -> [f32; 2] {
    [((2.0 * x - (o[1] + o[0])) / (o[1] - o[0])) as f32, ((2.0 * y - (o[3] + o[2])) / (o[3] - o[2])) as f32]
}

/// BBLIT is_wide_overlay: a full-width overlay (fade, pause dim, cinema bars) is stretched to the window
pub fn is_wide_overlay(s: &Snapshot, p: &BbPrim) -> bool {
    let v = &s.verts[p.first as usize..p.first as usize + p.nverts as usize];
    if v[0].tag != TAG_OVL && v[0].tag != TAG_BARS { return false; }
    let o = &s.states[p.state as usize].ortho;
    let (mut mn, mut mx, eps) = (v[0].x as f64, v[0].x as f64, (o[1] - o[0]) * 0.02);
    for w in &v[1..] { let x = w.x as f64; mn = if x < mn { x } else { mn }; mx = if x > mx { x } else { mx }; }
    mn <= o[0] + eps && mx >= o[1] - eps
}

/// hud_policy.h bb_hud_gameplay: not paused, a level (2 < id < 100)
pub fn hud_gameplay(level: u32, paused: bool) -> bool { !paused && level > 2 && level < 100 }

/// hud_policy.h bb_hud_edge: a group with an icon in the top or bottom band, left (1) or right (2) of centre
pub fn hud_edge(x0: f32, x1: f32, y0: f32, y1: f32, has_icon: bool) -> u8 {
    if !has_icon || !(y0 > 0.45 || y1 < -0.45) { return 0; }
    if x1 < -0.25 { 1 } else if x0 > 0.25 { 2 } else { 0 }
}

/// BBLIT hud_frame: half the HUD frame's width in window coordinates (hud_aspect caps it; 1 = the screen edges)
pub fn hud_frame(hud_aspect: i32, hud_k: f64) -> f64 {
    let f = if hud_aspect > 0 { hud_aspect as f64 / 100.0 * hud_k * 0.75 } else { 1.0 };
    if f < 1.0 { f } else { 1.0 }
}

fn hud_root(par: &mut [i32], mut i: i32) -> i32 {
    while par[i as usize] != i { par[i as usize] = par[par[i as usize] as usize]; i = par[i as usize]; }
    i
}

impl Lists {
    /// BBLIT hud_scan: screen primitives grouped by nearness (x gap <= 0.06, y gap <= 0.02); groups with an icon in the
    /// top / bottom band left or right of centre are anchored to that window edge (hud_anchor 1 / 2)
    pub fn hud_scan(&mut self, b: &Snapshot, gameplay: bool, hud_edges: bool, frame: f64, hud_k: f64) {
        self.hud_anchor.clear(); self.hud_anchor.resize(b.prims.len(), 0);
        if !gameplay || !hud_edges || frame - hud_k < 0.001 { return; }
        let (mut idx, mut bx, mut par): (Vec<u32>, Vec<[f32; 4]>, Vec<i32>) = (Vec::new(), Vec::new(), Vec::new());
        for (i, p) in b.prims.iter().enumerate() {
            if idx.len() >= 2048 { break; }
            if is_world(&b.verts[p.first as usize]) || is_wide_overlay(b, p) { continue; }
            let o = &b.states[p.state as usize].ortho;
            let (mut x0, mut x1, mut y0, mut y1) = (9f32, -9f32, 9f32, -9f32);
            for k in 0..p.nverts as usize {
                let v = b.verts[p.first as usize + k];
                let q = ndc_xy(v.x as f64, v.y as f64, o);
                x0 = x0.min(q[0]); x1 = x1.max(q[0]); y0 = y0.min(q[1]); y1 = y1.max(q[1]);
            }
            par.push(idx.len() as i32); idx.push(i as u32); bx.push([x0, x1, y0, y1]);
        }
        let n = idx.len();
        for i in 0..n { for j in i + 1..n {
            let gx = (bx[j][0] - bx[i][1]).max(bx[i][0] - bx[j][1]);
            let gy = (bx[j][2] - bx[i][3]).max(bx[i][2] - bx[j][3]);
            if gx <= 0.06 && gy <= 0.02 {
                let (ri, rj) = (hud_root(&mut par, i as i32), hud_root(&mut par, j as i32));
                if ri != rj { par[ri as usize] = rj; }
            }
        } }
        let mut cb = vec![[9f32, -9.0, 9.0, -9.0]; n];
        let mut icon = vec![false; n];
        for i in 0..n {
            let r = hud_root(&mut par, i as i32) as usize;
            cb[r][0] = cb[r][0].min(bx[i][0]); cb[r][1] = cb[r][1].max(bx[i][1]);
            cb[r][2] = cb[r][2].min(bx[i][2]); cb[r][3] = cb[r][3].max(bx[i][3]);
            let tag = b.verts[b.prims[idx[i] as usize].first as usize].tag;
            icon[r] |= tag == TAG_HUD3D || tag == TAG_BB || tag == TAG_HUDBAR;
        }
        for i in 0..n {
            let r = hud_root(&mut par, i as i32) as usize;
            let e = hud_edge(cb[r][0], cb[r][1], cb[r][2], cb[r][3], icon[r]);
            if e != 0 { self.hud_anchor[idx[i] as usize] = e; }
        }
    }

    /// BBLIT title_scan (level 0 only): actor objects of 4..=64 vertices, all in front, z spread under 3 %, wider than 0.5
    /// NDC; the first 64 objects tried, at most 8 kept. `level` = [[0x52fd00]+0x10000], None when there is no game RAM
    pub fn title_scan(&mut self, b: &Snapshot, level: Option<u32>) {
        self.title_objs.clear();
        if level != Some(0) { return; }
        let mut tried: Vec<u32> = Vec::new();
        for i in 0..b.prims.len() {
            if self.title_objs.len() >= 8 { break; }
            let v0 = b.verts[b.prims[i].first as usize];
            if v0.tag != TAG_ACTOR || v0.obj == 0 || tried.contains(&v0.obj) { continue; }
            if tried.len() == 64 { break; }
            tried.push(v0.obj);
            let (mut nv, mut x0, mut x1, mut z0, mut z1) = (0u32, 1e9f32, -1e9f32, 1e9f32, -1e9f32);
            for p in &b.prims[i..] {
                if b.verts[p.first as usize].obj != v0.obj { continue; }
                for k in 0..p.nverts as usize {
                    let v = b.verts[p.first as usize + k];
                    let q = ndc_xy(v.x as f64, v.y as f64, &b.states[p.state as usize].ortho);
                    x0 = x0.min(q[0]); x1 = x1.max(q[0]); z0 = z0.min(v.z); z1 = z1.max(v.z);
                    nv += 1;
                }
            }
            if (4..=64).contains(&nv) && z1 < 0.0 && z1 - z0 < -z1 * 0.03 && x1 - x0 > 0.5 { self.title_objs.push(v0.obj); }
        }
    }

    pub fn title_has(&self, obj: u32) -> bool { self.title_objs.contains(&obj) }
}


// ---- part c: fade-in of distant new objects (render.c 2376-2465), per vertex as BBLIT (v_fade = fd_fade + t x fadek)

const FADE_TICKS: f32 = 8.0;
const FADE_GRACE: u32 = 45;
const FADE_W: f32 = 2000.0;
const FD_BITS: u32 = 13;

#[derive(Clone, Copy, Default)]
struct FdObj { last: u32, first: u32, distant: bool, inview: bool }

/// BBLIT's fade-in table (fd_tab; its overflow rule: over half full, keep the objects of the last two builds)
#[derive(Default)]
pub struct FadeIn { tab: std::collections::HashMap<u32, FdObj>, level: Option<u32>, level_build: u32 }

impl FadeIn {
    /// BBLIT fd_scan, once per pair. `cams` = the pair's cameras (A, B) when the pair has an A; `cam_cut` = bblend's cut;
    /// `xs_world` = the world's Hor+ x scale
    pub fn scan(&mut self, b: &Snapshot, build: u32, level_gen: u32, has_a: bool, cam_cut: bool, cams: Option<(&Cam, &Cam)>, xs_world: f64) {
        let wo = b.prims.iter().find(|p| is_world(&b.verts[p.first as usize])).map(|p| b.states[p.state as usize].ortho);
        let test = has_a && !cam_cut && wo.is_some() && cams.is_some();
        if self.level != Some(level_gen) { self.level = Some(level_gen); self.level_build = build; }
        let grace = build < self.level_build + FADE_GRACE;
        if self.tab.len() > (1 << FD_BITS) / 2 { self.tab.retain(|_, o| o.last + 2 >= build); }
        // BBLIT fd_in_a: the vertex's B pose under camera A lies in frame A
        let in_a = |v: &BbVert| -> bool {
            let (Some((ka, kb)), Some(o)) = (cams, wo.as_ref()) else { return false };
            let q = ka.view(&kb.world(&crate::bblend::to_view([v.x, v.y, v.z], 1.0 / 400.0)));
            if q[2] > -(Z_NEAR as f64) { return false; }
            let Some(sc) = crate::bblend::hr_screen(&q, 1.0 / 400.0) else { return false };
            let n = ndc_xy(sc[0] as f64, sc[1] as f64, o);
            (n[0] as f64 * xs_world).abs() <= 1.0 && n[1].abs() <= 1.0
        };
        for v in &b.verts {
            if v.obj == 0 || !is_world(v) || v.fl & VF_SKY != 0 { continue; }
            let o = self.tab.entry(v.obj).or_default();
            if o.last != build {
                if o.last.wrapping_add(1) < build {
                    o.first = build;
                    o.distant = !grace && (o.last != 0 || build > 2);
                    o.inview = !test && !(has_a && wo.is_some() && cam_cut);
                }
                o.last = build;
            }
            if o.first == build && -v.z < FADE_W { o.distant = false; }
            if o.first == build && o.distant && !o.inview && test && in_a(v) { o.inview = true; }
        }
        // FADELOG=1 (diagnostics): the objects that start fading this build (key, tag, nearest view depth, vertices)
        if sim::env_var!("FADELOG").is_ok() {
            let mut seen: std::collections::HashMap<u32, (u8, f32, u32)> = std::collections::HashMap::new();
            for v in &b.verts { if let Some(o) = self.tab.get(&v.obj) { if o.first == build && o.distant && o.inview && v.obj != 0 {
                let e = seen.entry(v.obj).or_insert((v.tag, f32::MAX, 0)); e.1 = e.1.min(-v.z); e.2 += 1; } } }
            for (k, (t, z, n)) in seen { eprintln!("[fade] build {build} obj {k:#x} tag {t} near {z:.0} verts {n}"); }
        }
    }

    /// BBLIT fd_fade: the vertex's appearance at alpha 0 (>= 1 = whole); `fade_in` = the option
    pub fn fade(&self, build: u32, v: &BbVert, fade_in: bool) -> f32 {
        if v.obj == 0 || !fade_in { return 1.0; }
        match self.tab.get(&v.obj) { Some(o) if o.distant && o.inview => build.wrapping_sub(o.first) as f32 / FADE_TICKS, _ => 1.0 }
    }
}

// ---- part e: BBLIT M8 push-out (render.c 2795-2896): Bugs' picture moved out of a pushed stone

/// BBLIT pu_compute at the swap (it reads the live actors, as BBLIT does before the next tick's logic): the world shift of
/// the player's parts for this snapshot and those parts. `push_r` = bb_cfg.push_r (50)
pub fn pu_compute(mem: &sim::mem::Mem, b: &Snapshot, cam: Option<&Cam>, push_r: f64) -> ([f64; 3], Vec<u32>) {
    let mut d = [0f64; 3];
    let p = mem.u32(0x4b324c);
    let mut parts = Vec::new();
    let mut part = if p != 0 { mem.u32(p + 0x78) } else { 0 };
    while part != 0 && parts.len() < 128 { parts.push(part); part = mem.u32(part); }
    let (pool, cnt) = (mem.u32(0x4b24a0), mem.u16(0x4b28c0) as i32);
    let (cx, cy, cz, r) = (b.ply[0], b.ply[1], b.ply[2], push_r);
    let Some(k) = cam else { return (d, parts) };
    if !(push_r > 0.0 && p != 0 && pool != 0 && cnt > 0 && cnt < 2048) { return (d, parts); }
    let mut best = 0f64;
    for i in 0..cnt as u32 {
        let a = pool + 500 * i;
        if a == p || mem.i16(a + 0x2c) != 5 { continue; }
        let (ax, az) = (mem.i32(a + 0xe4) as f64, mem.i32(a + 0xec) as f64);
        let part = mem.u32(a + 0x78);
        if part == 0 || (ax - cx).abs() > 800.0 || (az - cz).abs() > 800.0 { continue; }
        let (mut x0, mut x1, mut y0, mut y1, mut z0, mut z1, mut nv) = (1e30f64, -1e30f64, 1e30f64, -1e30f64, 1e30f64, -1e30f64, 0);
        for v in &b.verts {
            if v.obj != part { continue; }
            let w = k.world(&crate::bblend::to_view([v.x, v.y, v.z], 1.0 / 400.0));
            x0 = x0.min(w[0]); x1 = x1.max(w[0]); y0 = y0.min(w[1]); y1 = y1.max(w[1]); z0 = z0.min(w[2]); z1 = z1.max(w[2]);
            nv += 1;
        }
        if nv < 4 || cy < y0 + 50.0 || y1 < cy - 300.0 { continue; }
        if cx <= x0 - r || cx >= x1 + r || cz <= z0 - r || cz >= z1 + r { continue; }
        let m = [cx - (x0 - r), (x1 + r) - cx, cz - (z0 - r), (z1 + r) - cz];
        let mut j = 0;
        for t in 1..4 { if m[t] < m[j] { j = t; } }
        if m[j] > 120.0 || m[j] <= best { continue; }
        best = m[j];
        d[0] = match j { 0 => -m[j], 1 => m[j], _ => 0.0 };
        d[2] = match j { 2 => -m[j], 3 => m[j], _ => 0.0 };
    }
    (d, parts)
}

/// BBLIT pu_shift: a screen vertex (engine X, Y, view Z) shifted by the world offset `d` under the snapshot's camera
pub fn pu_shift(inp: [f32; 3], cam: Option<&Cam>, d: &[f64; 3]) -> [f32; 3] {
    let Some(k) = cam else { return inp };
    let mut q = crate::bblend::to_view(inp, 1.0 / 400.0);
    for r in 0..3 { q[r] += k.c[3 * r] * d[0] + k.c[3 * r + 1] * d[1] + k.c[3 * r + 2] * d[2]; }
    crate::bblend::hr_screen(&q, 1.0 / 400.0).unwrap_or(inp)
}


// ---- part d / f: the paired vertex buffer and its commands (render.c 2001-2026, 2355-2371, 2638-2794, 2917-3087)

/// one vertex of the pair (BBLIT struct gpu_vert)
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct GpuVert { pub pa: [f32; 3], pub pb: [f32; 3], pub uv: [f32; 4], pub ca: u32, pub cb: u32, pub flags: [u8; 4], pub sz: [f32; 2], pub fade: f32, pub hw: [f32; 2] }

/// one draw command (BBLIT struct gpu_cmd): `first` / `count` in indices
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct GpuCmd { pub first: u32, pub count: u32, pub state: u16, pub abr: i8, pub trans: u8, pub wide: u8, pub uvin: u8,
    /// the player's own part (list 1): clears the late-shadow stencil (user-decided deviation 2026-11-27)
    pub player: u8,
    /// floor layers (crate::bblayers): 0 = none, 1 = layer base (opaque), 2 = layer (translucent)
    pub layer: u8,
    /// the layer surface group of a base / layer command (1..=127), 0 otherwise
    pub lgroup: u8 }

pub const NLIST: usize = 6;

/// the pair's buffers: vertices (B's, then the ghost faces'), indices, commands per list (list 5 = ghost faces, A's states)
#[derive(Default)]
pub struct Upload { pub verts: Vec<GpuVert>, pub idx: Vec<u32>, pub cmds: [Vec<GpuCmd>; NLIST],
    /// per vertex its identity (snapshot obj << 16 | local; 0 = none), for crate::bblayers' per-face cache
    pub vkeys: Vec<u64> }

impl Upload {
    /// BBLIT gpu_cmd_add: extends the list's last command when it continues it with the same state
    pub fn cmd_add(&mut self, list: usize, first: u32, n: u32, state: u16, abr: i8, trans: bool, wide: bool, uvin: bool, player: bool) {
        let c = GpuCmd { first, count: n, state, abr, trans: trans as u8, wide: wide as u8, uvin: uvin as u8, player: player as u8, layer: 0, lgroup: 0 };
        if let Some(l) = self.cmds[list].last_mut() {
            if l.first + l.count == first && l.state == state && l.abr == abr && l.trans == c.trans && l.wide == c.wide && l.uvin == c.uvin && l.player == c.player { l.count += n; return; }
        }
        self.cmds[list].push(c);
    }
}

fn pk_mix(obj: u32, local: u16) -> u64 { let x = ((obj as u64) << 16 | local as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15); x ^ x >> 29 }

/// BBLIT prim_key: the face's vertex set, 0 = a vertex without a key
fn prim_key(s: &Snapshot, p: &BbPrim) -> u64 {
    let mut h = 0u64;
    for k in 0..p.nverts as usize { let v = s.verts[p.first as usize + k]; if v.obj == 0 { return 0; } h = h.wrapping_add(pk_mix(v.obj, v.local)); }
    if h != 0 { h } else { 1 }
}

/// BBLIT edge_kind: 0 block, 1 actor, -1 not counted
fn edge_kind(s: &Snapshot, p: &BbPrim) -> i32 {
    let v = &s.verts[p.first as usize];
    if !is_world(v) || v.fl & VF_SKY != 0 { return -1; }
    match v.tag { TAG_BLOCK => 0, TAG_ACTOR => 1, _ => -1 }
}

/// what gpu_upload needs besides the two snapshots
pub struct UploadIn<'a> {
    /// the pair's A / B position of vertex i of b (bblend pair_a_half / pair_b_half): (A if it blends, B)
    pub pair: &'a dyn Fn(usize) -> (Option<[f32; 3]>, [f32; 3]),
    pub ka: Option<&'a Cam>, pub kb: Option<&'a Cam>,
    pub cam_cut: bool, pub ghost_on: bool, pub trans_mode: i32, pub fade_in: bool, pub title_logo: i32,
    pub hud_k: f64, pub frame: f64,
    pub variant_mode: &'a dyn Fn(u32) -> i8,
}

impl Lists {
    /// BBLIT gpu_upload's buffer build (after hud_scan, title_scan, dc_scan, pu_compute and fd_scan of this pair)
    pub fn build(&self, a: Option<&Snapshot>, b: &Snapshot, fade: &FadeIn, inp: &UploadIn, up: &mut Upload) {
        let vm = inp.variant_mode;
        let nb = b.verts.len();
        up.verts.clear(); up.verts.resize(nb, GpuVert::default());
        up.cmds.iter_mut().for_each(|c| c.clear());
        // the title's menu on the pause panel (menudraw::title_panel_on): its plaque goes to the screen list, drawn after the
        // whole scene (depth cleared) and before the game's icons, as the pause panel over a level
        let tpanel = crate::menudraw::title_panel_on();
        let is_tpanel = |p: &BbPrim| tpanel && is_world(&b.verts[p.first as usize]) && { let st = &b.states[p.state as usize]; st.caps & CAP_TEXTURE != 0 && crate::glhost::is_panel_tex(st.tex) };
        let lists: Vec<usize> = (0..b.prims.len()).map(|i| if is_tpanel(&b.prims[i]) { 0 } else { self.prim_list(b, i, inp.trans_mode, vm) }).collect();
        let mut nidx = [0u32; NLIST];
        for (i, p) in b.prims.iter().enumerate() { nidx[lists[i]] += if p.nverts == 4 { 6 } else { 3 }; }
        let mut start = [0u32; NLIST];
        let mut ntotal = 0;
        for l in 0..NLIST { start[l] = ntotal; ntotal += nidx[l]; nidx[l] = 0; }
        up.idx.clear(); up.idx.resize(ntotal as usize, 0);
        let kb = inp.kb;
        let ka = if a.is_some() { inp.ka } else { kb };
        let pu_on = !b.pu_parts.is_empty() && ((b.pu_d[0] != 0.0 || b.pu_d[2] != 0.0) || a.is_some_and(|a| a.pu_d[0] != 0.0 || a.pu_d[2] != 0.0));
        let pda = a.map_or([0.0; 3], |a| a.pu_d);
        let gdepth = sim::features::on(sim::features::Feature::GroundDepth);
        if up.vkeys.len() < up.verts.len() { up.vkeys.resize(up.verts.len(), 0); }
        let hud_ps1 = sim::features::on(sim::features::Feature::Ps1Hud);
        for (i, p) in b.prims.iter().enumerate() {
            let st = &b.states[p.state as usize];
            let o = &st.ortho;
            let world = is_world(&b.verts[p.first as usize]);
            let list = lists[i];
            for k in 0..p.nverts as usize {
                let vi = p.first as usize + k;
                let v = b.verts[vi];
                let own = [v.x, v.y, v.z];
                let (mut u, wb) = (inp.pair)(vi);
                let ub = u.unwrap_or(own);
                let mut w = if u.is_some() { wb } else { own };
                if pu_on && world && v.tag == TAG_ACTOR && b.pu_parts.contains(&v.obj) {
                    w = pu_shift(w, kb, &b.pu_d);
                    if let Some(uu) = u { u = Some(pu_shift(uu, ka, &pda)); }
                }
                up.vkeys[vi] = if v.obj != 0 { (v.obj as u64) << 16 | v.local as u64 } else { 0 };
                let g = &mut up.verts[vi];
                let n = ndc_xy(w[0] as f64, w[1] as f64, o);
                g.pb = [n[0], n[1], w[2]];
                g.pa = match u { Some(uu) => { let n = ndc_xy(uu[0] as f64, uu[1] as f64, o); [n[0], n[1], uu[2]] } None => g.pb };
                let plate = world && !self.title_objs.is_empty() && self.title_has(v.obj);
                if plate && inp.title_logo > 0 && inp.title_logo < 100 {
                    g.pa[2] *= inp.title_logo as f32 / 100.0; g.pb[2] *= inp.title_logo as f32 / 100.0;
                }
                if world {
                    g.flags[0] = (v.tag == TAG_BB) as u8; g.flags[1] = 0; g.sz = [0.0; 2];
                } else {
                    let anchor = self.hud_anchor.get(i).copied().unwrap_or(0);
                    if anchor != 0 {
                        let sh = (if anchor == 1 { inp.hud_k - inp.frame } else { inp.frame - inp.hud_k }) as f32;
                        // PS1 HUD: BBLIT's x * hud_k expects the engine's 4:3 ortho (+-256); ours is the Hor+ one (+-341.5 at
                        // 16:9), so the counters came out at 0.75 of their width and too far in. Measured against the 4:3
                        // half width they keep the PS1's proportions and their distance to the 4:3 edge, moved to the frame's
                        let k = if hud_ps1 { ((o[1] - o[0]) / ((o[3] - o[2]) * 4.0 / 3.0)).max(1.0) } else { 1.0 };
                        g.pa[0] = (g.pa[0] as f64 * k * inp.hud_k) as f32 + sh;
                        g.pb[0] = (g.pb[0] as f64 * k * inp.hud_k) as f32 + sh;
                    }
                    g.flags[0] = 0; g.flags[1] = 1;
                    g.sz[1] = ((-2.0 * w[2] as f64 - (o[5] + o[4])) / (o[5] - o[4])) as f32;
                    g.sz[0] = ((-2.0 * ub[2] as f64 - (o[5] + o[4])) / (o[5] - o[4])) as f32;
                }
                // 2 = the PS1's 2x texture modulation (vertex / 128 against the PC's / 255) on the 3D HUD (bbvs.wgsl fs_bb)
                g.flags[2] = if hud_ps1 && v.tag == TAG_HUD3D { 2 } else { (v.tag == TAG_BB || plate) as u8 };
                g.flags[3] = (world && v.fl & crate::bbsnap::VF_NOFOG != 0) as u8 | ((list == 4) as u8) << 1;
                g.fade = if world { fade.fade(b.build, &v, inp.fade_in) } else { 1.0 };
                if world {
                    if let Some(kb) = kb {
                        let wq = kb.world(&crate::bblend::to_view(w, 1.0 / 400.0));
                        g.hw[1] = -wq[1] as f32;
                        let k0 = if u.is_some() { ka.unwrap_or(kb) } else { kb };
                        let wq = k0.world(&crate::bblend::to_view(ub, 1.0 / 400.0));
                        g.hw[0] = -wq[1] as f32;
                    }
                } else { g.hw = [0.0; 2]; }
                g.uv = [v.u, v.v, v.u, v.v];
                g.ca = v.rgba; g.cb = v.rgba;
            }
            let abr0: i8 = if st.caps & CAP_TEXTURE != 0 && st.caps & CAP_BLEND != 0 && st.tex < 0x800 { vm(st.tex) } else { -1 };
            if list == 4 {
                // a flat shadow quad on bumpy ground: a depth margin by its size (0.35 x diagonal + 8)
                let q: Vec<[f64; 3]> = (0..p.nverts as usize).map(|k| { let v = b.verts[p.first as usize + k]; crate::bblend::to_view([v.x, v.y, v.z], 1.0 / 400.0) }).collect();
                let mut diag = 0f64;
                for k in 0..q.len() { for m in k + 1..q.len() {
                    diag = diag.max(((q[k][0] - q[m][0]).powi(2) + (q[k][1] - q[m][1]).powi(2) + (q[k][2] - q[m][2]).powi(2)).sqrt());
                } }
                for k in 0..p.nverts as usize { up.verts[p.first as usize + k].sz = [(0.35 * diag + 8.0) as f32; 2]; }
            }
            let base = start[list] + nidx[list];
            let f = p.first;
            let n = if p.nverts == 4 { 6 } else { 3 };
            let ix = &mut up.idx[base as usize..(base + n) as usize];
            ix[0] = f; ix[1] = f + 1; ix[2] = f + 2;
            if n == 6 { ix[3] = f; ix[4] = f + 2; ix[5] = f + 3; }
            // "Feet on the ground": a world quad split as the original's GL driver does, (0,1,3)+(1,2,3) (retro-gl11's
            // split, bit-identical to the reference driver); with the depth interpolated linearly across the screen the
            // diagonal decides a large floor quad's depth (B07: (0,2) put the ledge in front of Bugs' feet, GL path too)
            if n == 6 && world && gdepth { ix.copy_from_slice(&[f, f + 1, f + 3, f + 1, f + 2, f + 3]); }
            nidx[list] += n;
            let trans = world && (is_translucent(b, p, inp.trans_mode, vm) || list == 4);
            let uvin = (0..p.nverts as usize).all(|k| { let g = &up.verts[p.first as usize + k]; (0.0..=1.0).contains(&g.uv[0]) && (0.0..=1.0).contains(&g.uv[1]) });
            let wide = (!world && (self.hud_anchor.get(i).copied().unwrap_or(0) != 0 || is_wide_overlay(b, p)))
                || (is_tpanel(p) && b.fcull > 0.0 && b.fcull < 1.0)   // the world's viewport for the moved plaque
                // a screen primitive with a wide ortho (the title's text icons: +-341.5 at 16:9) spans the full width; in the 4:3
                // viewport it was squeezed by 0.75 (user 2026-11-27: "the clock and carrot dont look right at 16:9")
                || (!world && { let o = &st.ortho; o[1] - o[0] > (o[3] - o[2]) * 4.0 / 3.0 * 1.01 });
            // user-decided deviation 2026-11-27 ("bugs shadow ... below him so he is on top of it", advisor option A): the
            // player's parts (list +0x78, as the push-out) clear the late-shadow stencil, so no shadow is drawn over Bugs
            let player = sim::features::on(sim::features::Feature::ShadowOverBugs) && list == 1 && b.verts[p.first as usize].tag == TAG_ACTOR && b.pu_parts.contains(&b.verts[p.first as usize].obj);
            up.cmd_add(list, base, n, p.state, abr0, trans, wide, uvin, player);
        }
        if crate::menudraw::title_panel_on() { title_panel_place(b, inp.hud_k, up); } else { crate::menudraw::set_overlay_light(1.0); }
        if let Some(a) = a { if inp.ghost_on && !inp.cam_cut { self.ghost_build(a, b, inp, up); } }
        // floor layers: the world lists' layers on their bases (bblayers; bbdraw draws them with the stencil)
        if crate::bblayers::enabled() { crate::bblayers::mark_layers(up, &[3, 1]); }
    }

}

/// the title's menu panel moved onto the pause menu's panel rectangle (user 2026-11-27, "Full Settings panel"; playable
/// build only, menudraw::title_panel_on): the plaque's vertices (its two panel textures) are mapped from their own
/// bounding box onto 1.195 x 0.48 of the height around the screen centre, so the game's icons and the port's words sit
/// on the same panel as Settings. Final NDC of a world vertex = (n.x * xs_world, n.y) in the world viewport (bbvs.wgsl):
/// the target there is +-0.89625 across a 4:3 viewport (+-0.89625 * hud_k across the wide one) and +-0.48 down.
fn title_panel_place(b: &Snapshot, hud_k: f64, up: &mut Upload) {
    let panel = |p: &BbPrim| { let st = &b.states[p.state as usize]; st.caps & CAP_TEXTURE != 0 && crate::glhost::is_panel_tex(st.tex) && is_world(&b.verts[p.first as usize]) };
    let vs: Vec<usize> = b.prims.iter().filter(|p| panel(p)).flat_map(|p| p.first as usize..(p.first + p.nverts as u32) as usize).collect();
    crate::menudraw::PLAQUE_DRAWN.store(!vs.is_empty(), std::sync::atomic::Ordering::Relaxed);
    // TITLELOG (diagnostic): the plaque's prims, all and those taken as world, when that changes
    if sim::env_var!("TITLELOG").is_ok() {
        let all = b.prims.iter().filter(|p| { let st = &b.states[p.state as usize]; st.caps & CAP_TEXTURE != 0 && crate::glhost::is_panel_tex(st.tex) }).count();
        let tags: Vec<(u8, i32)> = b.prims.iter().filter(|p| { let st = &b.states[p.state as usize]; st.caps & CAP_TEXTURE != 0 && crate::glhost::is_panel_tex(st.tex) }).map(|p| { let v = &b.verts[p.first as usize]; (v.tag, v.z as i32) }).take(4).collect();
        thread_local! { static LAST: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((usize::MAX, 0)) }; }
        let now = (all, vs.len());
        if LAST.with(|l| l.replace(now)) != now { eprintln!("[titlelog] plaque prims {all}, world verts {} (tag, z) {tags:?}", vs.len()); }
    }
    // the title fades by the plaques' vertex colour (0xff down to 0x10 over 15 steps, measured 2026-11-27): the overlay's
    // frame and words follow it (user: "check fades": they stayed bright over the black)
    let light = vs.iter().map(|&i| (b.verts[i].rgba & 0xff) as f32 / 255.0).fold(0.0f32, f32::max);
    crate::menudraw::set_overlay_light(if vs.is_empty() { 1.0 } else { light });
    if vs.is_empty() { return; }
    let (mut x0, mut x1, mut y0, mut y1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
    for &i in &vs { let q = up.verts[i].pb; x0 = x0.min(q[0]); x1 = x1.max(q[0]); y0 = y0.min(q[1]); y1 = y1.max(q[1]); }
    if x1 - x0 < 1e-4 || y1 - y0 < 1e-4 { return; }
    // the world's x scale and viewport as bbdraw::frame chooses them
    let fcull = if b.fcull > 0.0 { b.fcull } else { 1.0 };
    let k_ortho = b.prims.iter().find(|p| is_world(&b.verts[p.first as usize]))
        .map(|p| { let o = &b.states[p.state as usize].ortho; (o[1] - o[0]) / ((o[3] - o[2]) * 4.0 / 3.0) }).filter(|k| *k > 0.0).unwrap_or(1.0);
    let (xs, half_x) = if fcull < 1.0 { (hud_k * k_ortho / fcull, 0.89625 * hud_k) } else { (1.0, 0.89625) };
    // the plaque's own box in units (143.4 per half_x / xs across, 120 per NDC unit down; NDC y points up): the frame and
    // the words follow it (menudraw::panel_dy / panel_scale, user 2026-11-30 "position like original")
    let ux = 143.4 / (half_x / xs) as f32;
    crate::menudraw::set_title_box(-y1.max(y0) * 120.0, (x1 - x0) / 2.0 * ux);
    let f = crate::menudraw::panel_scale();
    let (tx, ty) = ((half_x / xs) as f32 * f, 0.48f32 * f);
    // menudraw::panel_dy units lower (of 120 per NDC unit); the plaque is in the upper half, which gives the axis' sign
    let oy = crate::menudraw::panel_dy() / 120.0 * if y0 + y1 > 0.0 { -1.0 } else { 1.0 };
    let map = |v: f32, a: f32, b: f32, t: f32| -t + (v - a) / (b - a) * 2.0 * t;
    for &i in &vs {
        let g = &mut up.verts[i];
        g.pb[0] = map(g.pb[0], x0, x1, tx); g.pb[1] = map(g.pb[1], y0, y1, ty) + oy;
        g.pa[0] = map(g.pa[0], x0, x1, tx); g.pa[1] = map(g.pa[1], y0, y1, ty) + oy;
        // just behind the near plane (ZN 8): with bbdraw's depth write the scene drawn later (light beams, the logo) stays
        // behind the panel as behind the pause menu; the game's icons come after the depth clear of the screen pass
        g.pa[2] = -9.0; g.pb[2] = -9.0;
        // neutral colour as a sprite (BBLIT's plaque flag): title_scan does not always catch the Start / Go back plaque, which
        // then got the PS1 brightness (x1.8)
        g.flags[2] = 1;
    }
}

impl Lists {
    /// BBLIT ghost_build: faces of A that B lacks (opaque blocks, or actor faces of objects gone from B), drawn from A's
    /// pose toward its pose under camera B, behind B's faces (list 5, polygon offset): they fill holes while moving
    fn ghost_build(&self, a: &Snapshot, b: &Snapshot, inp: &UploadIn, up: &mut Upload) {
        let (Some(ka), Some(kb)) = (inp.ka, inp.kb) else { return };
        let vm = inp.variant_mode;
        let objs: std::collections::HashSet<u32> = b.verts.iter().map(|v| v.obj).filter(|&o| o != 0).collect();
        let keys: std::collections::HashSet<u64> = b.prims.iter().filter(|p| edge_kind(b, p) >= 0).map(|p| prim_key(b, p)).filter(|&k| k != 0).collect();
        for (i, p) in a.prims.iter().enumerate() {
            let kd = edge_kind(a, p);
            let list = if kd >= 0 { self.prim_list(a, i, inp.trans_mode, vm) as i32 } else { -1 };
            if list != 3 && !(list == 1 && kd == 1) { continue; }
            let st = &a.states[p.state as usize];
            if is_translucent(a, p, inp.trans_mode, vm) || st.caps & CAP_BLEND != 0 { continue; }
            let k = prim_key(a, p);
            if k == 0 || keys.contains(&k) || (kd == 1 && objs.contains(&a.verts[p.first as usize].obj)) { continue; }
            let nv = up.verts.len() as u32;
            if nv as usize + p.nverts as usize > crate::bbsnap::MAX_VERTS || up.idx.len() + 6 > crate::bbsnap::MAX_PRIMS * 6 { break; }
            let mut gv = Vec::with_capacity(4);
            for m in 0..p.nverts as usize {
                let v = a.verts[p.first as usize + m];
                let w = ka.world(&crate::bblend::to_view([v.x, v.y, v.z], 1.0 / 400.0));
                let r = kb.view(&w);
                let Some(sb) = (if v.z > -16.0 { None } else { crate::bblend::hr_screen(&r, 1.0 / 400.0) }) else { gv.clear(); break };
                let na = ndc_xy(v.x as f64, v.y as f64, &st.ortho);
                let nb = ndc_xy(sb[0] as f64, sb[1] as f64, &st.ortho);
                gv.push(GpuVert { pa: [na[0], na[1], v.z], pb: [nb[0], nb[1], sb[2]], uv: [v.u, v.v, v.u, v.v], ca: v.rgba, cb: v.rgba,
                                  flags: [0, 0, 0, v.fl & crate::bbsnap::VF_NOFOG], sz: [0.0; 2], fade: 1.0, hw: [-w[1] as f32; 2] });
            }
            if gv.len() != p.nverts as usize { continue; }
            up.verts.extend(gv);
            let ni = up.idx.len() as u32;
            up.idx.extend_from_slice(&[nv, nv + 1, nv + 2]);
            let mut n = 3;
            if p.nverts == 4 { up.idx.extend_from_slice(&[nv, nv + 2, nv + 3]); n = 6; }
            // the original's quad diagonal with "Feet on the ground" (as the main build above)
            if n == 6 && sim::features::on(sim::features::Feature::GroundDepth) { up.idx[ni as usize..].copy_from_slice(&[nv, nv + 1, nv + 3, nv + 1, nv + 2, nv + 3]); }
            up.cmd_add(5, ni, n, p.state, -1, false, false, false, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bbsnap::BbState;
    fn snap(tag: u8, fl: u8, caps: u32, tex: u32, alpha: u32, n: u8) -> Snapshot {
        let v = BbVert { z: -100.0, tag, fl, obj: 5, rgba: 0x00ff_ffff | alpha << 24, ..Default::default() };
        Snapshot { verts: vec![v; n as usize], prims: vec![BbPrim { first: 0, state: 0, nverts: n }], states: vec![BbState { caps, tex, ..Default::default() }], overflow: false, ..Default::default() }
    }
    #[test]
    fn lists_as_bblit() {
        let l = Lists::new();
        let vm = |t: u32| if t == 9 { 2 } else if t == 3 { 0 } else { -1 };
        assert_eq!(l.prim_list(&snap(TAG_TEXT, 0, 0, 0, 255, 3), 0, 1, &vm), 0);
        assert_eq!(l.prim_list(&snap(TAG_ACTOR, VF_SKY, 0, 0, 255, 3), 0, 1, &vm), 2);
        assert_eq!(l.prim_list(&snap(TAG_SHADOW, 0, 0, 0, 255, 4), 0, 1, &vm), 4);
        assert_eq!(l.prim_list(&snap(TAG_ACTOR, 0, CAP_TEXTURE | CAP_BLEND, 9, 255, 4), 0, 1, &vm), 4);   // painted shadow
        assert_eq!(l.prim_list(&snap(TAG_ACTOR, 0, CAP_TEXTURE | CAP_BLEND, 3, 255, 4), 0, 1, &vm), 1);
        assert_eq!(l.prim_list(&snap(TAG_BLOCK, 0, 0, 0, 255, 3), 0, 1, &vm), 3);
        assert_eq!(l.prim_list(&snap(TAG_BLOCK, 0, CAP_BLEND, 0, 128, 3), 0, 1, &vm), 1);   // vertex alpha: translucent
        assert_eq!(l.prim_list(&snap(TAG_BLOCK, 0, CAP_BLEND | CAP_TEXTURE, 3, 255, 3), 0, 1, &vm), 1);   // variant texture
        assert_eq!(l.prim_list(&snap(TAG_BLOCK, 0, CAP_BLEND | CAP_TEXTURE, 3, 255, 3), 0, 0, &vm), 3);   // trans_mode 0
    }
    #[test]
    fn hud_groups_anchor_to_edges() {
        // ortho -320..320 x -240..240: an icon (HUD3D) and a text quad next to it in the top-left band, a lone text at
        // the bottom centre; frame 1.0 vs hud_k 0.75 (16:9)
        let o = [-320.0, 320.0, -240.0, 240.0, 0.0, 1.0];
        let quad = |x: f32, y: f32, tag: u8| (0..4).map(move |k| BbVert { x: x + (k & 1) as f32 * 20.0, y: y + (k >> 1) as f32 * 20.0, tag, ..Default::default() });
        let mut verts: Vec<BbVert> = quad(-300.0, 200.0, TAG_HUD3D).collect();
        verts.extend(quad(-275.0, 200.0, TAG_TEXT));
        verts.extend(quad(-10.0, -230.0, TAG_TEXT));
        let s = Snapshot { verts, prims: (0..3).map(|k| BbPrim { first: 4 * k, state: 0, nverts: 4 }).collect(), states: vec![BbState { ortho: o, ..Default::default() }], overflow: false, ..Default::default() };
        let mut l = Lists::new();
        l.hud_scan(&s, true, true, 1.0, 0.75);
        assert_eq!(l.hud_anchor, vec![1, 1, 0]);
        l.hud_scan(&s, false, true, 1.0, 0.75);
        assert_eq!(l.hud_anchor, vec![0, 0, 0]);
    }
    #[test]
    fn fade_in_far_new_object() {
        let snap = |z: f32| Snapshot { verts: vec![BbVert { z, obj: 7, tag: TAG_BLOCK, ..Default::default() }; 3], prims: vec![BbPrim { first: 0, state: 0, nverts: 3 }], states: vec![Default::default()], overflow: false, ..Default::default() };
        let mut f = FadeIn::default();
        // level starts at build 1; the object first shows at build 100 (past the 45-build grace), far (z -3000), no pair
        f.scan(&snap(-500.0), 1, 1, false, true, None, 1.0);
        f.scan(&snap(-3000.0), 100, 1, false, true, None, 1.0);   // seen at build 1, gone 2..99: new again at 100
        let v = BbVert { obj: 7, ..Default::default() };
        assert_eq!(f.fade(100, &v, true), 0.0);
        f.scan(&snap(-3000.0), 102, 1, false, true, None, 1.0);   // missed 101: new again at 102
        assert_eq!(f.fade(102, &v, true), 0.0);
        f.scan(&snap(-3000.0), 103, 1, false, true, None, 1.0);
        assert_eq!(f.fade(103, &v, true), 1.0 / 8.0);
        // a near vertex in its first build: whole at once
        f.scan(&snap(-500.0), 200, 1, false, true, None, 1.0);
        assert_eq!(f.fade(200, &v, true), 1.0);
    }
    #[test]
    fn build_lists_indices_and_commands() {
        // two opaque block quads (list 3, one merged command) and a shadow quad (list 4, depth margin), no pair
        let o = [-320.0, 320.0, -240.0, 240.0, 0.0, 65536.0];
        let quad = |x: f32, tag: u8| (0..4).map(move |k| BbVert { x: x + (k & 1) as f32 * 40.0, y: (k >> 1) as f32 * 30.0, z: -1000.0, tag, obj: 3, local: k as u16, rgba: 0xffff_ffff, ..Default::default() });
        let mut verts: Vec<BbVert> = quad(0.0, TAG_BLOCK).collect();
        verts.extend(quad(40.0, TAG_BLOCK));
        verts.extend(quad(-100.0, TAG_SHADOW));
        let b = Snapshot { verts, prims: (0..3).map(|k| BbPrim { first: 4 * k, state: 0, nverts: 4 }).collect(),
                           states: vec![BbState { ortho: o, ..Default::default() }], ..Default::default() };
        let l = Lists::new();
        let f = FadeIn::default();
        let pair = |i: usize| (None, [b.verts[i].x, b.verts[i].y, b.verts[i].z]);
        let vm = |_: u32| -1i8;
        let inp = UploadIn { pair: &pair, ka: None, kb: None, cam_cut: true, ghost_on: true, trans_mode: 1, fade_in: true, title_logo: 85, hud_k: 0.75, frame: 1.0, variant_mode: &vm };
        let mut up = Upload::default();
        l.build(None, &b, &f, &inp, &mut up);
        // list 3 first in the index buffer (lists 0, 1, 2 empty), then list 4
        assert_eq!(up.cmds[3], vec![GpuCmd { first: 0, count: 12, state: 0, abr: -1, trans: 0, wide: 0, uvin: 1, player: 0, layer: 0, lgroup: 0 }]);
        assert_eq!(up.cmds[4], vec![GpuCmd { first: 12, count: 6, state: 0, abr: -1, trans: 1, wide: 0, uvin: 1, player: 0, layer: 0, lgroup: 0 }]);
        assert_eq!(&up.idx[..6], &[0, 1, 2, 0, 2, 3]);
        // the shadow: margin 0.35 x the view-space diagonal + 8 (40 x 30 screen at z -1000 = 100 x 75 view: 125) = 51.75
        assert!((up.verts[8].sz[0] - 51.75).abs() < 1e-3, "{:?}", up.verts[8].sz);
        assert_eq!(up.verts[8].flags[3], 2);
        // NDC of (40, 30) at ortho 640 x 480: (0.125, 0.125)
        assert_eq!(up.verts[3].pb, [0.125, 0.125, -1000.0]);
    }
}
