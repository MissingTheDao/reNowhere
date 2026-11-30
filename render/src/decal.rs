//! Flat-actor decals (2026-11-25, research/BBLIT-LESSONS.md rule 1, the Advisor's order item 1): actor objects that
//! lie flat on the ground (the hub's hole, burrows) are drawn like shadows: without depth writes and pulled toward
//! the eye by 0.35 · size + 8 view units, so they no longer lose the depth test against the ground they lie on.
//! The original PC draws them the same way and loses too (the hollow hole); the PS1 has no depth buffer, so its
//! decals always cover the ground. Playable build only (menudraw::ENHANCE); DECALS=0 switches it off for A/B.
//!
//! Classification is by object, not by GL state: every actor part written by 0x411350 is recorded with its pool
//! start (sim::mem::PART_STARTS); as in BBLIT the unit is the part (the hub hole is one 32-vertex part, a pit whose
//! middle lies 20 units below its rim, under a solid ground mesh; grouping by draw object merged it with the swirl
//! above it and failed the test). The part's
//! pool vertices (screen x/y, view z; view x/y = screen · -z / 400) are fitted to a plane y = a·x + b·z + c, and an
//! object counts as flat when it has 3..=64 vertices, its plane faces up in view (normal y > 0.7), it is at most 40
//! units thick (under 2 units: any size up to 400; else under 10 % of its size) and at least 100 units across (our
//! guard: BBLIT tests whole actors in world space, we test objects in view space; small flat parts of a character
//! must not qualify).

use sim::mem::Mem;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;

thread_local! {
    static TABLE: RefCell<(u32, HashMap<u32, f32>)> = RefCell::new((u32::MAX, HashMap::new()));
    static PRIM: Cell<bool> = const { Cell::new(false) };
    /// the z of the last pool vertex as drawn (the recorder stores it for the render thread)
    pub static LAST_Z: Cell<f32> = const { Cell::new(0.0) };
    /// the alpha of the last glColor4f (translucent layers)
    pub static LAST_ALPHA: Cell<f32> = const { Cell::new(1.0) };
}

const POOL: u32 = 0x734de0;
const FOCAL: f64 = 400.0;

pub fn on() -> bool {
    static OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    crate::menudraw::ENHANCE.load(std::sync::atomic::Ordering::Relaxed) && !*OFF.get_or_init(|| std::env::var("DECALS").as_deref() == Ok("0"))
}

/// Translucent layers (2026-11-25, BBLIT-LESSONS rule 2): blended world primitives with a PS1 semi-transparency variant
/// texture (slot mode word 0x52fd72 + 48 * id in 0..=3; 4 = a normal texture) or a vertex alpha under 1 write no depth
/// and are pulled TRANS_PULL view units toward the eye (BBLIT: no depth write, polygon offset -1/-4), so a glow or
/// swirl lying on a surface neither fights it nor cuts out what is drawn after it. Playable build; TRANSLAYER=0 = off.
pub const TRANS_PULL: f32 = 2.0;
pub fn trans_on() -> bool {
    static OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    crate::menudraw::ENHANCE.load(std::sync::atomic::Ordering::Relaxed) && !*OFF.get_or_init(|| std::env::var("TRANSLAYER").as_deref() == Ok("0"))
}

/// true if this part is a flat decal in frame `frame` (BBLIT dc_scan / dc_is_flat, render.c)
pub fn is_decal(mem: &Mem, pool_obj: &[u32], part: u32, frame: u32) -> Option<f32> {
    TABLE.with(|t| {
        let mut t = t.borrow_mut();
        if t.0 != frame { t.0 = frame; t.1 = build(mem, pool_obj); }
        t.1.get(&part).copied()
    })
}

/// BBLIT's decal pull (render.c list 4 and the vertex shader): per primitive, 0.35 x its largest vertex distance in view
/// space + 8; the depth (not the screen position) moves that far toward the eye, at least to 1.01 x the near plane 8
pub fn prim_pull(v: &[(f32, f32, f32)]) -> f32 {
    let q: Vec<[f64; 3]> = v.iter().map(|&(x, y, z)| { let d = divisor(z as f64) / FOCAL; [x as f64 * d, y as f64 * d, z as f64] }).collect();
    let mut diag: f64 = 0.0;
    for i in 0..q.len() { for j in i + 1..q.len() {
        diag = diag.max(((q[i][0] - q[j][0]).powi(2) + (q[i][1] - q[j][1]).powi(2) + (q[i][2] - q[j][2]).powi(2)).sqrt());
    } }
    (0.35 * diag + 8.0) as f32
}
/// view z with its depth pulled `d` toward the eye (BBLIT: wz = max(w - d, ZN * 1.01), ZN = 8)
pub fn depth_pulled(z: f32, d: f32) -> f32 { if z < 0.0 { -((-z - d).max(8.0 * 1.01)) } else { z } }

/// the vertex moved toward the eye along its view ray by `d` (screen x/y stay, view z shrinks); translucent layers
pub fn pulled(x: f32, y: f32, z: f32, d: f32) -> f32 {
    let k = -z as f64 / FOCAL;
    let (vx, vy, vz) = (x as f64 * k, y as f64 * k, z as f64);
    let dist = (vx * vx + vy * vy + vz * vz).sqrt();
    if dist <= 0.0 { return z; }
    (vz * ((dist - d as f64) / dist).max(0.05)) as f32
}

/// marks the open primitive as a decal / translucent layer; true the first time (the caller turns depth writes off)
pub fn mark_prim() -> bool { !PRIM.with(|p| p.replace(true)) }
/// at glEnd: true if the primitive was marked (the caller turns depth writes back on)
pub fn take_prim() -> bool { PRIM.with(|p| p.replace(false)) }
thread_local! { pub static DECAL_PRIM: Cell<bool> = const { Cell::new(false) }; }

fn divisor(z: f64) -> f64 { if z >= 0.0 { z + 1.0 } else { -z } }

/// the camera (0x40ceb0): world -> GTE view is v = M w / 4096 + t, M the 3x3 i16 matrix at 0x52fce0, t the i32 vector at
/// 0x52fcf4; GTE view is x right, y down, z ahead, our pool view x right, y up, z behind. Returns (M^-1, t).
fn camera(mem: &Mem) -> Option<([[f64; 3]; 3], [f64; 3])> {
    camera_from(&std::array::from_fn(|k| mem.u32(0x52fce0 + 4 * k as u32)))
}
fn camera_from(w: &[u32; 8]) -> Option<([[f64; 3]; 3], [f64; 3])> {
    let h = |i: usize| (w[i / 2] >> (16 * (i % 2))) as u16 as i16 as f64;
    let m: [[f64; 3]; 3] = std::array::from_fn(|r| std::array::from_fn(|c| h(3 * r + c) / 4096.0));
    let t: [f64; 3] = std::array::from_fn(|k| w[5 + k] as i32 as f64);
    let det = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0]) + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
    if det.abs() < 1e-9 { return None; }
    let c = |a: usize, b: usize, x: usize, y: usize| m[a][b] * m[x][y] - m[a][y] * m[x][b];
    let inv = [
        [c(1, 1, 2, 2) / det, -c(0, 1, 2, 2) / det, c(0, 1, 1, 2) / det],
        [-c(1, 0, 2, 2) / det, c(0, 0, 2, 2) / det, -c(0, 0, 1, 2) / det],
        [c(1, 0, 2, 1) / det, -c(0, 0, 2, 1) / det, c(0, 0, 1, 1) / det],
    ];
    Some((inv, t))
}

fn build(mem: &Mem, pool_obj: &[u32]) -> HashMap<u32, f32> {
    let starts = sim::mem::PART_STARTS.with(|v| v.borrow().clone());
    let ends = sim::mem::PART_ENDS.with(|v| v.borrow().clone());
    let fill = mem.i32(0x623654).max(0) as u32;
    let mut out = HashMap::new();
    let Some((mi, t)) = camera(mem) else { return out };   // BBLIT: no camera, no decals
    // per part (BBLIT: the actor's part*, 0x411350's argument): world height range and x/z extents
    let mut groups: HashMap<u32, (f64, f64, f64, f64, f64, f64, u32)> = HashMap::new();
    let mut views: HashMap<u32, Vec<[f64; 3]>> = HashMap::new();
    for (k, &(st, part)) in starts.iter().enumerate() {
        if part == 0 { continue; }
        let end = ends.get(k).copied().filter(|&e| e != u32::MAX).unwrap_or(fill).min(starts.get(k + 1).map_or(fill, |n| n.0)).max(st);
        let pk = part & !3 | 1;
        let g = groups.entry(pk).or_insert((f64::MAX, f64::MIN, f64::MAX, f64::MIN, f64::MAX, f64::MIN, 0));
        for i in st..end {
            let Some(&o) = pool_obj.get(i as usize) else { break };
            if o != 0 && o != pk { continue; }
            let q = POOL + 16 * i;
            let (x, y, z) = (mem.f32(q) as f64, mem.f32(q + 4) as f64, mem.f32(q + 8) as f64);
            let d = divisor(z) / FOCAL;
            views.entry(pk).or_default().push([x * d, y * d, z]);
            let g3 = [x * d - t[0], -y * d - t[1], -z - t[2]];
            let w: [f64; 3] = std::array::from_fn(|r| mi[r][0] * g3[0] + mi[r][1] * g3[1] + mi[r][2] * g3[2]);
            g.0 = g.0.min(w[1]); g.1 = g.1.max(w[1]);
            g.2 = g.2.min(w[0]); g.3 = g.3.max(w[0]);
            g.4 = g.4.min(w[2]); g.5 = g.5.max(w[2]);
            g.6 += 1;
        }
    }
    let log = sim::env_var!("DECALHITS").is_ok();
    for (part, (lo, hi, x0, x1, z0, z1, nv)) in groups {
        let (h, wd) = (hi - lo, (x1 - x0).max(z1 - z0));
        let flat = is_flat(nv, h, wd);
        if log && nv >= 3 && nv <= 64 && h < 200.0 {
            thread_local! { static SEEN: std::cell::RefCell<std::collections::HashSet<(u32, i64, i64)>> = Default::default(); }
            if SEEN.with(|s| s.borrow_mut().insert((nv, h as i64, wd as i64))) { eprintln!("DECALHIT part {part:#x} n {nv} h {h:.1} wd {wd:.0} flat {flat}"); }
        }
        if flat {
            // the pull is per part, 0.35 x the part's size in view space + 8, along the view ray (the rule the user approved
            // for the hub hole, 1f02b5e; BBLIT's per-primitive pull left the hole's small rim pieces under the ground and
            // only its big quad on top, user 2026-11-26: "back to old behaviour")
            let v = views.get(&part).map(|v| v.as_slice()).unwrap_or(&[]);
            let mut diag: f64 = 0.0;
            for i in 0..v.len() { for j in i + 1..v.len() {
                diag = diag.max(((v[i][0] - v[j][0]).powi(2) + (v[i][1] - v[j][1]).powi(2) + (v[i][2] - v[j][2]).powi(2)).sqrt());
            } }
            out.insert(part, (0.35 * diag + 8.0) as f32);
        }
    }
    out
}

/// BBLIT's dc_scan on the recorded frame (render.c 2065-2104; Advisor 2026-11-26, frame-end classification): per actor
/// part (the first vertex's key, tag 1) the world height range and x/z extents of all its primitives' vertices and nv = the
/// sum of their vertex counts (vertex references, not unique pool vertices: a many-quad brass ring of the time machine
/// passed the 64 limit with unique vertices). Flat parts' primitives in list 1 go to list 4; each such primitive's depth is
/// pulled by 0.35 x its view-space size + 8 (render.c 3009-3019; the shader's wz = max(w - sz, ZN * 1.01)).
/// `xs`: the frame's 3D x factor (widescreen compresses screen x for the wide view; the renderer expands it back by xs);
/// recorded x times xs is the true screen x the camera matrix maps to (2026-11-26: without it the hub hole measured 65-80
/// units high in world space instead of ~30 and was not taken for a decal)
/// BBLIT's camera (glrec.c bb_rec_publish, render.c hr_cam_of / hr_world): C = the world-build matrix at 0x4efae0 (3x3
/// i16, Q12; already holds the build's x/y screen scales, incl. the widescreen x compression), eye = -[0x4efb20] (3 i32);
/// world = C^-1 v + eye with v = to_view of the recorded vertex. Read when the frame's first actor vertex is drawn.
pub fn camera_words(mem: &Mem) -> [u32; 8] {
    let mut w = [0u32; 8];
    for k in 0..5 { w[k] = mem.u32(0x4efae0 + 4 * k as u32); }
    for k in 0..3 { w[5 + k] = mem.u32(0x4efb20 + 4 * k as u32); }
    w
}
/// BBLIT shadow_act (25 %): the late shadow pass pulls list 4 by this share of its usual pull
pub const SHADOW_ACT: f32 = 0.25;
thread_local! { static LATE: std::cell::RefCell<HashMap<usize, f32>> = Default::default(); }
/// the view z each pulled list-4 vertex (by call index) takes in the late shadow pass (crate::primsort), since the last take
pub fn take_late() -> HashMap<usize, f32> { LATE.with(|l| std::mem::take(&mut *l.borrow_mut())) }

/// the camera words (crate::decal::camera_words): (C, C^-1, eye)
fn cam_decode(w: &[u32; 8]) -> Option<([f64; 9], [f64; 9], [f64; 3])> {
    let h = |i: usize| (w[i / 2] >> (16 * (i % 2))) as u16 as i16 as f64 / 4096.0;
    let c: [f64; 9] = std::array::from_fn(h);
    let det = c[0] * (c[4] * c[8] - c[5] * c[7]) - c[1] * (c[3] * c[8] - c[5] * c[6]) + c[2] * (c[3] * c[7] - c[4] * c[6]);
    if det.abs() < 1e-9 { return None; }
    let ci = [(c[4] * c[8] - c[5] * c[7]) / det, (c[2] * c[7] - c[1] * c[8]) / det, (c[1] * c[5] - c[2] * c[4]) / det,
              (c[5] * c[6] - c[3] * c[8]) / det, (c[0] * c[8] - c[2] * c[6]) / det, (c[2] * c[3] - c[0] * c[5]) / det,
              (c[3] * c[7] - c[4] * c[6]) / det, (c[1] * c[6] - c[0] * c[7]) / det, (c[0] * c[4] - c[1] * c[3]) / det];
    Some((c, ci, std::array::from_fn(|k| -(w[5 + k] as i32 as f64))))
}

/// BBLIT dc_is_flat: 3..=64 vertices, at most 40 units high; under 2 units high: at most 400 wide, else height < 10 % of width
fn is_flat(nv: u32, h: f64, wd: f64) -> bool {
    (3..=64).contains(&nv) && h <= 40.0 && if h < 2.0 { wd <= 400.0 } else { h < 0.1 * wd }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bblit_flat_rule() {
        assert!(is_flat(16, 20.0, 560.0));      // the hub pit: 20 deep, 560 wide
        assert!(!is_flat(9, 120.0, 850.0));     // tall piece
        assert!(!is_flat(16, 1.0, 500.0));      // thin but over 400 wide
        assert!(is_flat(4, 0.5, 300.0));
        assert!(!is_flat(2, 0.0, 300.0));
    }
    #[test]
    fn prim_pull_is_bblit() {
        // two corners 300 apart in view space at z -1000 (screen = view x 400 / 1000)
        let d = prim_pull(&[(0.0, 0.0, -1000.0), (120.0, 0.0, -1000.0)]);
        assert!((d - (0.35 * 300.0 + 8.0)).abs() < 1e-3);
        assert_eq!(depth_pulled(-1000.0, 113.0), -887.0);
        assert!((depth_pulled(-20.0, 113.0) - -8.08).abs() < 1e-4);
    }
}
