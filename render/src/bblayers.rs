//! Floor layers (part of "Glows on surfaces", Feature::TransLayers; off while the PS1 draw order is on): translucent world triangles lying on an
//! earlier opaque surface ("layers", e.g. the hub floor's glow over its base) are found once per face (LayerCache, keyed
//! by the face's vertex identities), and the draws are split so a base / layer run is its own draw; a layer is drawn over
//! a base without the depth test, as the PS1 draws it (in order), where the PC's screen-linear depth made the two
//! z-fight. Known limit: the motion-fill ghost faces (BBGPU list 5, between lists 3 and 1) do not write the stencil.
use crate::bbgpu::{GpuCmd, Upload};

/// coplanar tolerance in view units: TOL_A + TOL_R * |z|
pub const TOL_A: f32 = 8.0;
pub const TOL_R: f32 = 0.005;
const G: usize = 64;
/// at most this many tested triangles: the direct scan instead of the grid
const DIRECT_MAX: usize = 64;

/// on in both renderers (BBGPU and the OpenGL path) with "Glows on surfaces", unless the PS1 draw order is on: there the
/// layers are drawn over their base by the order (render/src/perf/ot.rs). Checked per frame: both can change while playing
pub fn enabled() -> bool { sim::features::on(sim::features::Feature::TransLayers) && !sim::otlog::enabled() }

/// `enabled` for a picture made during the level load `load` (Snapshot::level_gen)
pub fn enabled_in(load: u32) -> bool { sim::features::on(sim::features::Feature::TransLayers) && !sim::otlog::enabled_in(load) }

/// one triangle in draw order: its three (x, y, view z) positions, whether it can take part, whether it is opaque, and
/// its scene (a depth clear starts a new scene: a base must be in the layer's scene)
pub struct Tri { pub p: [[f32; 3]; 3], pub eligible: bool, pub opaque: bool, pub scene: u32 }

/// per triangle: (class 0 none / 1 base / 2 layer, group 1..=max_groups or 0); None when no layer was found. Only the
/// translucent triangles with `test[i]` are tested
fn classify(tris: &[Tri], max_groups: u8, test: &[bool], keys: Option<&[u64]>) -> Option<Vec<(u8, u8)>> {
    // a triangle without an identity (keys given, 0) takes no part, as a layer or as a base
    let part = |i: usize| tris[i].eligible && keys.is_none_or(|k| k[i] != 0);
    // 1. the list's triangles in draw order; the grid holds the eligible opaque ones. Few tests (the cache's steady
    //    state): no grid, each tested triangle scans the opaque ones whose box overlaps its own (DIRECT_MAX)
    let direct = (0..tris.len()).filter(|&i| test[i] && part(i) && !tris[i].opaque).count() <= DIRECT_MAX;
    let mut grid: Vec<Vec<usize>> = if direct { Vec::new() } else { vec![Vec::new(); G * G] };
    let mut par: Vec<usize> = Vec::new();
    let mut is_layer: Vec<bool> = Vec::new();
    let mut is_base: Vec<bool> = Vec::new();

    let bb = |t: &Tri| [t.p[0][0].min(t.p[1][0]).min(t.p[2][0]), t.p[0][0].max(t.p[1][0]).max(t.p[2][0]),
                        t.p[0][1].min(t.p[1][1]).min(t.p[2][1]), t.p[0][1].max(t.p[1][1]).max(t.p[2][1])];
    // the direct scan's list: the eligible opaque triangles with their 2D boxes, in draw order
    let opq: Vec<(usize, [f32; 4])> = if direct { (0..tris.len()).filter(|&j| part(j) && tris[j].opaque).map(|j| (j, bb(&tris[j]))).collect() } else { Vec::new() };
    if direct && opq.is_empty() { return None; }
    // the grid (many tests): each opaque triangle's box, over the area where samples are taken (the translucent
    // candidates' box inside the opaque box; huge off-screen floor triangles would otherwise fill the on-screen cells)
    let bbox: Vec<[f32; 4]> = if direct { Vec::new() } else { tris.iter().map(bb).collect() };
    let (mut min_x, mut max_x, mut min_y, mut max_y) = (f32::INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::NEG_INFINITY);
    if !direct {
        let (mut tx0, mut tx1, mut ty0, mut ty1) = (f32::INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::NEG_INFINITY);
        for i in 0..tris.len() {
            if !part(i) { continue; }
            let b = bbox[i];
            if tris[i].opaque { min_x = min_x.min(b[0]); max_x = max_x.max(b[1]); min_y = min_y.min(b[2]); max_y = max_y.max(b[3]); }
            else { tx0 = tx0.min(b[0]); tx1 = tx1.max(b[1]); ty0 = ty0.min(b[2]); ty1 = ty1.max(b[3]); }
        }
        min_x = min_x.max(tx0); max_x = max_x.min(tx1); min_y = min_y.max(ty0); max_y = max_y.min(ty1);
        if !(min_x <= max_x && min_y <= max_y) { return None; }
        if min_x >= max_x { max_x = min_x + 1e-6; }
        if min_y >= max_y { max_y = min_y + 1e-6; }
    }
    let (dx, dy) = (max_x - min_x, max_y - min_y);
    let cell = |x: f32, y: f32| -> usize {
        let c = |v: f32, lo: f32, d: f32| (((v - lo) / d * G as f32).floor().max(0.0) as usize).min(G - 1);
        c(y, min_y, dy) * G + c(x, min_x, dx)
    };
    for (i, tri) in tris.iter().enumerate() {
        if direct || !part(i) || !tri.opaque { continue; }
        let [x0, x1, y0, y1] = bbox[i];
        if x1 < min_x || x0 > max_x || y1 < min_y || y0 > max_y { continue; }
        let (c0, c1) = (cell(x0, y0), cell(x1, y1));
        for cy in c0 / G..=c1 / G { for cx in c0 % G..=c1 % G { grid[cy * G + cx].push(i); } }
    }

    // 2. a translucent triangle is a layer when a sample lies on an earlier opaque triangle (perspective depth within
    //    the tolerance) and it crosses none of those (coplanar at one sample, behind at another); layers and their
    //    bases are joined into groups
    if tris.is_empty() { return None; }

    par.resize(tris.len(), 0);
    is_layer.resize(tris.len(), false);
    is_base.resize(tris.len(), false);
    for i in 0..tris.len() {
        par[i] = i;
    }

    for i in 0..tris.len() {
        if !part(i) || tris[i].opaque || !test[i] { continue; }

        let mut hit: Vec<usize> = Vec::new();
        let mut behind: Vec<usize> = Vec::new();
        let near: Vec<(usize, [f32; 4])> = if direct {
            let a = bb(&tris[i]);
            opq.iter().take_while(|&&(j, _)| j < i).filter(|(_, b)| b[0] <= a[1] && b[1] >= a[0] && b[2] <= a[3] && b[3] >= a[2]).copied().collect()
        } else { Vec::new() };

        for (si, w) in SAMPLES.iter().enumerate() {
            // the centroid and the three near-vertex samples first: no coplanar base there, no layer (most candidates)
            if si == 4 && hit.is_empty() { break; }
            let x = w[0] * tris[i].p[0][0] + w[1] * tris[i].p[1][0] + w[2] * tris[i].p[2][0];
            let y = w[0] * tris[i].p[0][1] + w[1] * tris[i].p[1][1] + w[2] * tris[i].p[2][1];
            let z = zpersp(&tris[i].p, *w);
            if let Some(z) = z {
                let cands: Box<dyn Iterator<Item = (usize, [f32; 4])>> = if direct { Box::new(near.iter().copied()) }
                    else { Box::new(grid[cell(x, y)].iter().map(|&j| (j, bbox[j]))) };
                for (j, b) in cands {
                    if j >= i || !part(j) { continue; }
                    if tris[j].scene != tris[i].scene { continue; }
                    if x < b[0] || x > b[1] || y < b[2] || y > b[3] { continue; }
                    if let Some(l) = bary(&tris[j].p, x, y) {
                        let mut any_neg = false;
                        for &l_k in &l {
                            if l_k < -1e-4 { any_neg = true; break; }
                        }
                        if any_neg { continue; }
                        if let Some(zb) = zpersp(&tris[j].p, l) {
                            let tol = TOL_A + TOL_R * z.abs();
                            if (zb - z).abs() <= tol {
                                hit.push(j);
                            } else if zb > z {
                                behind.push(j);
                            }
                        }
                    }
                }
            }
        }

        if !hit.is_empty() && hit.iter().all(|&h| !behind.contains(&h)) {
            is_layer[i] = true;
            for &j in &hit {
                is_base[j] = true;
                let root_i = find(&mut par, i);
                let root_j = find(&mut par, j);
                if root_i != root_j {
                    par[root_j] = root_i;
                }
            }
        }
    }

    // 3. no layer: the commands stay as they are
    if !is_layer.iter().any(|&x| x) { return None; }

    // 4. groups numbered 1..=max_groups in the order of their first layer (later ones stay unmarked)
    let mut numbering: std::collections::HashMap<usize, u8> = std::collections::HashMap::new();
    let mut next_group = 1u8;
    for i in 0..tris.len() {
        if is_layer[i] {
            let root = find(&mut par, i);
            if !numbering.contains_key(&root) {
                if next_group > max_groups { break; }
                numbering.insert(root, next_group);
                next_group += 1;
            }
        }
    }

    // 5. return the classes and groups for each triangle
    let mut result = vec![(0u8, 0u8); tris.len()];
    for i in 0..tris.len() {
        if is_layer[i] {
            let root = find(&mut par, i);
            let g = numbering.get(&root).copied().unwrap_or(0);
            if g != 0 { result[i] = (2, g); }
        } else if is_base[i] {
            let root = find(&mut par, i);
            let g = numbering.get(&root).copied().unwrap_or(0);
            if g != 0 { result[i] = (1, g); }
        }
    }
    Some(result)
}

/// a triangle's identity from its three vertex keys, order-independent; 0 = none (a vertex without a key)
pub fn tri_key(k: [u64; 3]) -> u64 {
    if k.contains(&0) { return 0; }
    let mix = |x: u64| { let y = (x ^ (x >> 29)).wrapping_mul(0x9e37_79b9_7f4a_7c15); y ^ (y >> 32) };
    let h = k.iter().fold(0u64, |a, &x| a.wrapping_add(mix(x)));
    if h == 0 { 1 } else { h }
}

/// frames between two checks of a found layer (it stays a layer; the check finds its newly visible bases; spread over
/// RECHECK..2 x RECHECK by key); a base not confirmed by a layer's check for BASE_LAPSE frames lapses (a face key reused
/// by other geometry)
pub const RECHECK: u32 = 30;
/// longer than the longest interval between two checks of a layer (2 x RECHECK), so a base under a layer in view never
/// lapses between them
pub const BASE_LAPSE: u32 = 4 * RECHECK;
/// a face absent for more than this many frames has appeared when it is drawn again (faces at the screen edges drop out
/// and back in from frame to frame)
pub const APPEAR_GAP: u32 = 3;
/// frames between two checks of a candidate found to be no layer (its base may have been hidden; rare: a layer's base
/// lies under it on the screen)
pub const RECHECK_NO: u32 = 120;

/// cache class of an opaque face seen but not (yet) found to be a base
const SEEN: u8 = 3;

/// a triangle's 2D box (x0, x1, y0, y1)
fn tri_box(t: &Tri) -> [f32; 4] {
    [t.p[0][0].min(t.p[1][0]).min(t.p[2][0]), t.p[0][0].max(t.p[1][0]).max(t.p[2][0]), t.p[0][1].min(t.p[1][1]).min(t.p[2][1]), t.p[0][1].max(t.p[1][1]).max(t.p[2][1])]
}

/// the per-face classification cache (one per renderer path), cleared at a level load
pub struct LayerCache { gen: u32, frame: u32, map: std::collections::HashMap<u64, (u8, u32), KeyHash>,
    /** the frame each face was last drawn in (a face not drawn in the previous frame has appeared) */ seen: std::collections::HashMap<u64, u32, KeyHash>, /** triangles tested in the last frame (diagnostics, tests) */ pub tested: usize }
impl LayerCache { pub fn new() -> Self { LayerCache { gen: u32::MAX, frame: 0, map: std::collections::HashMap::default(), seen: std::collections::HashMap::default(), tested: 0 } } }
/// the face keys are already mixed (tri_key): the map uses them as their own hash
#[derive(Default, Clone, Copy)]
pub struct KeyHash;
impl std::hash::BuildHasher for KeyHash { type Hasher = KeyHasher; fn build_hasher(&self) -> KeyHasher { KeyHasher(0) } }
pub struct KeyHasher(u64);
impl std::hash::Hasher for KeyHasher {
    fn finish(&self) -> u64 { self.0 }
    fn write(&mut self, b: &[u8]) { for &x in b { self.0 = self.0.rotate_left(8) ^ x as u64; } }
    fn write_u64(&mut self, x: u64) { self.0 = x; }
}
impl Default for LayerCache { fn default() -> Self { Self::new() } }

/// classes (0 none, 1 base, 2 layer) of `tris` with face identities `keys` (0 = none: never a layer or base); only new
/// candidates and candidates due for their recheck are tested. None when no triangle is a layer
fn classify_cached(cache: &mut LayerCache, tris: &[Tri], keys: &[u64], gen: u32) -> Option<Vec<u8>> {
    if cache.gen != gen { cache.map.clear(); cache.seen.clear(); cache.gen = gen; }
    cache.frame = cache.frame.wrapping_add(1);
    let f = cache.frame;
    // one lookup per triangle: its cached class for this frame, and whether it is tested now. A face that appears (not
    // drawn in the previous frame) is tested at once if translucent; if opaque, it may be the base of a translucent face
    // already classified, so those overlapping it on the screen are tested in this frame too (classification never lags
    // the first frame both faces are drawn)
    let mut out = vec![0u8; tris.len()];
    let mut test = vec![false; tris.len()];
    let mut ntest = 0;
    let mut new_opq: Vec<[f32; 4]> = Vec::new();
    for i in 0..tris.len() {
        if keys[i] == 0 || !tris[i].eligible { continue; }
        let appeared = cache.seen.insert(keys[i], f).is_none_or(|last| f.wrapping_sub(last) > APPEAR_GAP);
        match (cache.map.get(&keys[i]).copied(), tris[i].opaque) {
            (e, true) => {
                if let Some((1, seen)) = e { if f.wrapping_sub(seen) <= BASE_LAPSE { out[i] = 1; } }
                if e.is_none() { cache.map.insert(keys[i], (SEEN, f)); }
                if appeared { new_opq.push(tri_box(&tris[i])); }
            }
            (Some((c, next)), false) => { if c == 2 { out[i] = 2; } if c != 1 && (f >= next || (appeared && c != 2)) { test[i] = true; ntest += 1; } }
            (None, false) => { test[i] = true; ntest += 1; }
        }
    }
    if !new_opq.is_empty() {
        let all = new_opq.iter().fold([f32::INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::NEG_INFINITY], |a, b| [a[0].min(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].max(b[3])]);
        let over = |a: &[f32; 4], b: &[f32; 4]| a[0] <= b[1] && a[1] >= b[0] && a[2] <= b[3] && a[3] >= b[2];
        for i in 0..tris.len() {
            if test[i] || keys[i] == 0 || !tris[i].eligible || tris[i].opaque { continue; }
            let b = tri_box(&tris[i]);
            if over(&b, &all) && new_opq.iter().any(|o| over(&b, o)) { test[i] = true; ntest += 1; }
        }
    }
    cache.tested = ntest;
    if ntest > 0 {
        let r = classify(tris, 127, &test, Some(keys));
        for i in 0..tris.len() {
            let c = r.as_ref().map_or(0, |r| r[i].0);
            if test[i] {
                let keep = c == 2 || out[i] == 2;
                let every = if keep { RECHECK } else { RECHECK_NO };
                let next = f.wrapping_add(every + (keys[i] % every as u64) as u32);
                cache.map.insert(keys[i], (if keep { 2 } else { 0 }, next));
                if keep { out[i] = 2; }
            } else if c == 1 && keys[i] != 0 {
                cache.map.insert(keys[i], (1, f));   // (base, confirmed in frame f)
                out[i] = 1;
            }
        }
    }
    out.contains(&2).then_some(out)
}


thread_local! {
    static BB_CACHE: std::cell::RefCell<LayerCache> = std::cell::RefCell::new(LayerCache::new());
    static GL_CACHE: std::cell::RefCell<LayerCache> = std::cell::RefCell::new(LayerCache::new());
}

fn level_gen() -> u32 { crate::renderhost::LEVEL_GEN.load(std::sync::atomic::Ordering::Relaxed) }

const SAMPLES: [[f32; 3]; 10] = [[1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0], [0.8, 0.1, 0.1], [0.1, 0.8, 0.1], [0.1, 0.1, 0.8], [0.5, 0.4, 0.1],
    [0.4, 0.5, 0.1], [0.1, 0.45, 0.45], [0.45, 0.1, 0.45], [0.6, 0.2, 0.2], [0.2, 0.2, 0.6]];

/// barycentric coordinates of (x, y) in the triangle's 2D positions; None when |doubled area| < 1e-12
fn bary(p: &[[f32; 3]; 3], x: f32, y: f32) -> Option<[f32; 3]> {
    let x0 = p[0][0]; let x1 = p[1][0]; let x2 = p[2][0];
    let y0 = p[0][1]; let y1 = p[1][1]; let y2 = p[2][1];
    let d = (x1-x0)*(y2-y0) - (x2-x0)*(y1-y0);
    if d.abs() < 1e-12 { return None; }
    let l1 = ((x-x0)*(y2-y0) - (x2-x0)*(y-y0)) / d;
    let l2 = ((x1-x0)*(y-y0) - (x-x0)*(y1-y0)) / d;
    let l0 = 1.0 - l1 - l2;
    Some([l0, l1, l2])
}

/// perspective-correct depth at barycentric weights w: 1 / sum(w_k / z_k); None when not finite
fn zpersp(p: &[[f32; 3]; 3], w: [f32; 3]) -> Option<f32> {
    let z0 = p[0][2]; let z1 = p[1][2]; let z2 = p[2][2];
    let d = w[0]/z0 + w[1]/z1 + w[2]/z2;
    if d.is_infinite() || d.is_nan() { None } else { Some(1.0 / d) }
}

fn find(par: &mut [usize], mut x: usize) -> usize {
    while par[x] != x { par[x] = par[par[x]]; x = par[x]; }
    x
}

/// `lists`: the world lists in their draw order (bbdraw draws list 3, then 5 and 4, then 1); bases and layers may sit in
/// any of them
pub fn mark_layers(up: &mut Upload, lists: &[usize]) {
    // the lists' triangles in draw order, with their face identities (Upload::vkeys)
    let mut tris: Vec<Tri> = Vec::new();
    let mut keys: Vec<u64> = Vec::new();
    for c in lists.iter().flat_map(|&l| up.cmds[l].iter()) {
        for t in 0..(c.count / 3) as usize {
            let mut p = [[0.0; 3]; 3];
            let mut k3 = [0u64; 3];
            let mut eligible = true;
            for (k, pk) in p.iter_mut().enumerate() {
                let vi = up.idx[c.first as usize + 3 * t + k] as usize;
                let v = &up.verts[vi];
                if !(v.pb[2] < 0.0) || v.flags[0] != 0 { eligible = false; }
                *pk = v.pb;
                k3[k] = up.vkeys.get(vi).copied().unwrap_or(0);
            }
            tris.push(Tri { p, eligible, opaque: c.trans == 0, scene: 0 });
            keys.push(tri_key(k3));
        }
    }
    let classes = BB_CACHE.with(|c| classify_cached(&mut c.borrow_mut(), &tris, &keys, level_gen()));
    if let Some(classes) = classes {
        // one group for every base / layer (the cache keeps no per-surface groups)
        let classes: Vec<(u8, u8)> = classes.iter().map(|&c| (c, (c != 0) as u8)).collect();
        // 5. the commands split into runs of equal (class, group), order kept
        let mut i = 0usize;
        for &list in lists {
            let mut new_cmds: Vec<GpuCmd> = Vec::new();
            for c in up.cmds[list].iter() {
                let n = (c.count / 3) as usize;
                if n == 0 { new_cmds.push(*c); continue; }
                let mut run: Option<(usize, u8, u8)> = None;   // (start within c, class, group)
                for t in 0..=n {
                    let key = if t < n {
                        let ti = i + t;
                        Some(classes[ti])
                    } else { None };
                    match (run, key) {
                        (Some((s0, cl, g)), k) if k != Some((cl, g)) => {
                            new_cmds.push(GpuCmd { first: c.first + 3 * s0 as u32, count: 3 * (t - s0) as u32, layer: cl, lgroup: g, ..*c });
                            run = k.map(|(cl, g)| (t, cl, g));
                        }
                        (None, Some((cl, g))) => run = Some((t, cl, g)),
                        _ => {}
                    }
                }
                i += n;
            }
            up.cmds[list] = new_cmds;
        }
    }
}

use retro_gl11::state::{DrawCall, Op, Vertex};

/// the recorded GL frame (retro-gl11 State::take_frame): layer draws split off and given stencil groups
/// (retro-gl11 0.1.2 PipelineKey::stencil: 0x40 | g write group g, 0x40 write 0, 0x80 | g inside g without the depth test,
/// 0xC0 | g outside g with the depth test); a frame without layers stays as it is
/// `vkeys`: the frame's vertex identities, indexed by retro-gl11 Vertex::src (u32::MAX or out of range = none)
pub fn mark_layers_gl(v: &[Vertex], ops: &mut Vec<Op>, vkeys: &[u64]) {
    // a draw's part: opaque with depth writes, blended (a layer candidate), or neither; draws that already
    // use the stencil take no part
    let opaque = |d: &DrawCall| d.key.blend.is_none() && d.key.depth_write && d.key.depth_test.is_some() && d.key.stencil == 0;
    // (the PC draws its translucent faces with depth writes on: a blended draw is a candidate either way)
    let layerable = |d: &DrawCall| d.key.blend.is_some() && d.key.depth_test.is_some() && d.key.stencil == 0;
    let mut tris: Vec<Tri> = Vec::new();
    let mut keys: Vec<u64> = Vec::new();
    let vkey = |i: usize| vkeys.get(v[i].src as usize).copied().unwrap_or(0);
    let mut scene = 0u32;
    for op in ops.iter() {
        match op {
            Op::Clear(c) if c.depth.is_some() => scene += 1,
            Op::Draw(d) => {
                let part = opaque(d) || layerable(d);
                for t in 0..(d.count / 3) as usize {
                    let mut p = [[0.0; 3]; 3];
                    let mut k3 = [0u64; 3];
                    for (k, pk) in p.iter_mut().enumerate() { let vi = d.first as usize + 3 * t + k; *pk = v[vi].pos; k3[k] = vkey(vi); }
                    let eligible = part && p.iter().all(|q| q[2] < 0.0);
                    tris.push(Tri { p, eligible, opaque: opaque(d), scene });
                    keys.push(tri_key(k3));
                }
            }
            _ => {}
        }
    }
    let Some(classes) = GL_CACHE.with(|c| classify_cached(&mut c.borrow_mut(), &tris, &keys, level_gen())) else { return };
    let mut out: Vec<Op> = Vec::with_capacity(ops.len() + 16);
    out.push(Op::StencilClear);
    let mut i = 0usize;
    for op in ops.iter() {
        // a depth clear starts a new scene: its bases' stencil marks must not carry over to the next scene's layers (QA
        // 2026-12-02; retro-gl11's depth clear leaves the stencil)
        if let Op::Clear(c) = op { if c.depth.is_some() { out.push(op.clone()); out.push(Op::StencilClear); continue; } }
        let Op::Draw(d) = op else { out.push(op.clone()); continue };
        let n = (d.count / 3) as usize;
        if n == 0 { out.push(op.clone()); continue; }
        let mut s0 = 0usize;
        for t in 1..=n {
            if t < n && classes[i + t] == classes[i + s0] { continue; }
            let cl = classes[i + s0];
            let g = 1u8;
            let part = DrawCall { first: d.first + 3 * s0 as u32, count: 3 * (t - s0) as u32, ..*d };
            let with = |stencil: u8| Op::Draw(DrawCall { key: retro_gl11::state::PipelineKey { stencil, ..part.key }, ..part });
            // a layer writes no depth (the PS1 has none; the PC's depth writes of its blended faces let a second layer on the
            // same surface z-fight with the first)
            let layer = |stencil: u8| Op::Draw(DrawCall { key: retro_gl11::state::PipelineKey { stencil, depth_write: false, ..part.key }, ..part });
            match cl {
                1 => out.push(with(0x40 | g)),
                2 => { out.push(layer(0x80 | g)); out.push(layer(0xC0 | g)); }
                _ if opaque(d) => out.push(with(0x40)),
                _ => out.push(Op::Draw(part)),
            }
            s0 = t;
        }
        i += n;
    }
    *ops = out;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bbgpu::{GpuCmd, GpuVert, Upload};

    /// follows the row alone, so a preset with another row changed keeps the drawing of its own "Glows on surfaces"
    #[test]
    fn on_with_glows_on_surfaces_and_without_the_order() {
        use sim::features::{on, set, Feature};
        let _one = crate::menumode::ONE_TEST.lock().unwrap_or_else(|e| e.into_inner());   // other tests set every switch
        let was = (on(Feature::TransLayers), on(Feature::Ps1Order));
        let got = [(false, false), (true, false), (true, true), (false, true)].map(|(t, o)| { set(Feature::TransLayers, t); set(Feature::Ps1Order, o); super::enabled() });
        set(Feature::TransLayers, was.0); set(Feature::Ps1Order, was.1);
        assert_eq!(got, [false, true, false, false]);
    }

    fn up_with(tris: &[([[f32; 3]; 3], bool /*trans*/)]) -> Upload {
        let mut up = Upload::default();
        let mut verts = Vec::new();
        let mut idx = Vec::new();
        let mut cmds = Vec::new();
        for (i, &(tri, trans)) in tris.iter().enumerate() {
            let first = (i * 3) as u32;
            idx.extend_from_slice(&[first, first + 1, first + 2]);
            for v in &tri {
                verts.push(GpuVert {
                    pb: *v,
                    ..Default::default()
                });
            }
            cmds.push(GpuCmd {
                first,
                count: 3,
                trans: if trans { 1 } else { 0 },
                ..Default::default()
            });
        }
        up.vkeys = (1..=verts.len() as u64).map(|i| i * 7919).collect();
        up.verts = verts;
        up.idx = idx;
        up.cmds[3] = cmds;
        up
    }

    #[test]
    fn test_a() {
        let mut up = up_with(&[
            ([[-0.5, -0.5, -1000.0], [0.5, -0.5, -1000.0], [0.5, 0.5, -1000.0]], false),
            ([[-0.5, -0.5, -1000.0], [0.5, 0.5, -1000.0], [-0.5, 0.5, -1000.0]], false),
            ([[-0.2, -0.2, -1001.0], [0.2, -0.2, -1001.0], [0.0, 0.2, -1001.0]], true),
        ]);
        mark_layers(&mut up, &[3]);
        assert_eq!(up.cmds[3].len(), 3);
        assert_eq!(up.cmds[3][0].layer, 1);
        assert_eq!(up.cmds[3][0].lgroup, 1);
        assert_eq!(up.cmds[3][1].layer, 1);
        assert_eq!(up.cmds[3][1].lgroup, 1);
        assert_eq!(up.cmds[3][2].layer, 2);
        assert_eq!(up.cmds[3][2].lgroup, 1);
    }

    #[test]
    fn test_b() {
        let mut up = up_with(&[
            ([[-0.5, -0.5, -1000.0], [0.5, -0.5, -1000.0], [0.5, 0.5, -1000.0]], false),
            ([[-0.5, -0.5, -1000.0], [0.5, 0.5, -1000.0], [-0.5, 0.5, -1000.0]], false),
            ([[-0.2, -0.2, -900.0], [0.2, -0.2, -900.0], [0.0, 0.2, -900.0]], true),
        ]);
        let before = up.cmds[3].clone();
        mark_layers(&mut up, &[3]);
        assert_eq!(up.cmds[3], before);
    }

    #[test]
    fn test_c() {
        let mut up = up_with(&[
            ([[-0.2, -0.2, -1001.0], [0.2, -0.2, -1001.0], [0.0, 0.2, -1001.0]], true),
            ([[-0.5, -0.5, -1000.0], [0.5, -0.5, -1000.0], [0.5, 0.5, -1000.0]], false),
            ([[-0.5, -0.5, -1000.0], [0.5, 0.5, -1000.0], [-0.5, 0.5, -1000.0]], false),
        ]);
        let before = up.cmds[3].clone();
        mark_layers(&mut up, &[3]);
        assert_eq!(up.cmds[3], before);
    }

    #[test]
    fn test_d() {
        let tr = [([[-0.5, -0.5, -1000.0], [0.5, -0.5, -1000.0], [0.5, 0.5, -1000.0]], false),
                  ([[-0.5, -0.5, -1000.0], [0.5, 0.5, -1000.0], [-0.5, 0.5, -1000.0]], false),
                  ([[-0.2, -0.2, -1001.0], [0.2, -0.2, -1400.0], [0.0, 0.2, -1400.0]], true)];
        let mut up = up_with(&tr);
        mark_layers(&mut up, &[3]);
        assert_eq!(up.cmds[3], up_with(&tr).cmds[3]);
    }

    #[test]
    fn test_split_runs() {
        // base, base in one command, then the layer: the first command stays whole (one run), cmd 1 empty
        let mut up = up_with(&[
            ([[-0.5, -0.5, -1000.0], [0.5, -0.5, -1000.0], [0.5, 0.5, -1000.0]], false),
            ([[-0.5, -0.5, -1000.0], [0.5, 0.5, -1000.0], [-0.5, 0.5, -1000.0]], false),
            ([[-0.2, -0.2, -1001.0], [0.2, -0.2, -1001.0], [0.0, 0.2, -1001.0]], true),
        ]);
        up.cmds[3][1].count = 0;
        up.cmds[3][0].count = 6;
        mark_layers(&mut up, &[3]);
        let c = &up.cmds[3];
        assert_eq!(c.len(), 3);
        assert_eq!((c[0].first, c[0].count, c[0].layer, c[0].lgroup), (0, 6, 1, 1));
        assert_eq!((c[1].count, c[1].layer), (0, 0));
        assert_eq!((c[2].first, c[2].count, c[2].layer, c[2].lgroup), (6, 3, 2, 1));
    }

    fn gl_frame(tris: &[([[f32; 3]; 3], bool /*layer*/)]) -> (Vec<Vertex>, Vec<Op>) {
        use retro_gl11::state::PipelineKey;
        let mut v = Vec::new(); let mut ops = Vec::new();
        for (i, (t, layer)) in tris.iter().enumerate() {
            for p in t { let src = v.len() as u32; v.push(Vertex { pos: *p, uv: [0.0; 2], color: [1.0; 4], src }); }
            let key = PipelineKey { textured: false, blend: if *layer { Some((1, 1)) } else { None }, alpha_test: None,
                depth_test: Some(0x203), depth_write: !*layer, nearest: false, clamp: false, fade: 0, stencil: 0, offset: false,
                fog: None, blend_mode: 0xff };
            ops.push(Op::Draw(DrawCall { key, texture: 0, first: 3 * i as u32, count: 3, tag: 0 }));
        }
        (v, ops)
    }
    const BASE: [([[f32; 3]; 3], bool); 2] = [([[-50.0, -50.0, -1000.0], [50.0, -50.0, -1000.0], [50.0, 50.0, -1000.0]], false),
                                              ([[-50.0, -50.0, -1000.0], [50.0, 50.0, -1000.0], [-50.0, 50.0, -1000.0]], false)];
    /// a key per vertex (Vertex::src = its index)
    fn vk(v: &[Vertex]) -> Vec<u64> { (1..=v.len() as u64).map(|i| i * 104729).collect() }
    fn stencils(ops: &[Op]) -> Vec<Option<u8>> { ops.iter().map(|o| if let Op::Draw(d) = o { Some(d.key.stencil) } else { None }).collect() }

    #[test]
    fn gl_layer() {
        let (v, mut ops) = gl_frame(&[BASE[0], BASE[1], ([[-20.0, -20.0, -1001.0], [20.0, -20.0, -1001.0], [0.0, 20.0, -1001.0]], true)]);
        mark_layers_gl(&v, &mut ops, &vk(&v));
        assert_eq!(ops[0], Op::StencilClear);
        assert_eq!(stencils(&ops), vec![None, Some(0x41), Some(0x41), Some(0x81), Some(0xC1)]);
        if let (Op::Draw(a), Op::Draw(b)) = (&ops[3], &ops[4]) { assert_eq!((a.first, a.count, b.first, b.count), (6, 3, 6, 3)); } else { panic!() }
    }

    #[test]
    fn gl_layer_before_base() {
        // a layer drawn before its base is no layer (the base, drawn later, covers it on the PC as on the PS1)
        let lay = ([[-20.0, -20.0, -1001.0], [20.0, -20.0, -1001.0], [0.0, 20.0, -1001.0]], true);
        let (v, mut ops) = gl_frame(&[lay, BASE[0], BASE[1]]);
        let before = ops.clone();
        mark_layers_gl(&v, &mut ops, &vk(&v));
        assert_eq!(ops, before);
    }

    #[test]
    fn gl_no_layer() {
        let (v, mut ops) = gl_frame(&[BASE[0], BASE[1], ([[-20.0, -20.0, -900.0], [20.0, -20.0, -900.0], [0.0, 20.0, -900.0]], true)]);
        let before = ops.clone();
        mark_layers_gl(&v, &mut ops, &vk(&v));
        assert_eq!(ops, before);
    }

    #[test]
    fn gl_depth_clear() {
        let (v, mut ops) = gl_frame(&[BASE[0], BASE[1], ([[-20.0, -20.0, -1001.0], [20.0, -20.0, -1001.0], [0.0, 20.0, -1001.0]], true)]);
        ops.insert(2, Op::Clear(retro_gl11::state::Clear { color: None, depth: Some(1.0) }));
        let before = ops.clone();
        mark_layers_gl(&v, &mut ops, &vk(&v));
        assert_eq!(ops, before);
    }

    /// QA: a depth clear between two scenes also clears the stencil, so a scene-2 layer at a scene-1 base's place is not
    /// drawn over it without the depth test
    #[test]
    fn gl_stencil_cleared_per_scene() {
        let lay = ([[-20.0, -20.0, -1001.0], [20.0, -20.0, -1001.0], [0.0, 20.0, -1001.0]], true);
        let (mut v, mut ops) = gl_frame(&[BASE[0], BASE[1], lay]);
        // scene 2: the same translucent face again, without a base of its own
        let (v2, ops2) = gl_frame(&[lay]);
        let off = v.len() as u32;
        v.extend(v2.iter().map(|x| Vertex { src: x.src + off, ..*x }));
        ops.push(Op::Clear(retro_gl11::state::Clear { color: None, depth: Some(1.0) }));
        for o in ops2 { if let Op::Draw(mut d) = o { d.first += off; ops.push(Op::Draw(d)); } }
        let mut keys = vk(&v);
        for k in 0..3 { keys[off as usize + k] = keys[6 + k] ^ 0x5555; }   // another face identity
        mark_layers_gl(&v, &mut ops, &keys);
        let at = ops.iter().position(|o| matches!(o, Op::Clear(_))).unwrap();
        assert_eq!(ops[at + 1], Op::StencilClear, "a stencil clear right after the depth clear");
        assert_eq!(stencils(&ops[at + 2..]), vec![Some(0)], "scene 2's face: no layer (its scene has no base)");
    }

    #[test]
    fn gl_split_and_other_kept() {
        // one draw holding both base triangles and an unrelated opaque one far away, plus a draw that already uses the stencil
        let (v, mut ops) = gl_frame(&[BASE[0], BASE[1], ([[200.0, 200.0, -3000.0], [260.0, 200.0, -3000.0], [230.0, 260.0, -3000.0]], false),
                                     ([[-20.0, -20.0, -1001.0], [20.0, -20.0, -1001.0], [0.0, 20.0, -1001.0]], true)]);
        if let Op::Draw(d) = &mut ops[0] { d.count = 9; }
        ops.remove(1); ops.remove(1);
        let mut v2 = v.clone(); v2.extend(v.iter().take(3).copied()); for (i, x) in v2.iter_mut().enumerate() { x.src = i as u32; }
        if let Op::Draw(mut d) = ops[0].clone() { d.first = 12; d.count = 3; d.key.stencil = 1; ops.push(Op::Draw(d)); }
        mark_layers_gl(&v2, &mut ops, &vk(&v2));
        assert_eq!(stencils(&ops), vec![None, Some(0x41), Some(0x40), Some(0x81), Some(0xC1), Some(1)]);
        if let (Op::Draw(a), Op::Draw(b)) = (&ops[1], &ops[2]) { assert_eq!((a.first, a.count, b.first, b.count), (0, 6, 6, 3)); } else { panic!() }
    }

    // ---- the per-face cache ----
    fn frame(layer_z: f32) -> Vec<Tri> {
        let t = |p: [[f32; 3]; 3], opaque: bool| Tri { p, eligible: true, opaque, scene: 0 };
        vec![t([[-50.0, -50.0, -1000.0], [50.0, -50.0, -1000.0], [50.0, 50.0, -1000.0]], true),
             t([[-50.0, -50.0, -1000.0], [50.0, 50.0, -1000.0], [-50.0, 50.0, -1000.0]], true),
             t([[-20.0, -20.0, layer_z], [20.0, -20.0, layer_z], [0.0, 20.0, layer_z]], false)]
    }

    #[test]
    fn cache_hit() {
        let mut c = LayerCache::new();
        let (tris, keys) = (frame(-1001.0), vec![11, 12, 13]);
        assert_eq!(classify_cached(&mut c, &tris, &keys, 5), Some(vec![1, 1, 2]));
        assert_eq!(c.tested, 1);
        // the next frames: answered from the cache, nothing tested
        for _ in 0..5 { assert_eq!(classify_cached(&mut c, &tris, &keys, 5), Some(vec![1, 1, 2])); assert_eq!(c.tested, 0); }
    }

    #[test]
    fn cache_recheck_spread() {
        let mut c = LayerCache::new();
        let (tris, keys) = (frame(-900.0), vec![11, 12, 13]);   // no layer: rechecked after RECHECK + key % RECHECK frames
        let mut when = Vec::new();
        for f in 1..=3 * RECHECK_NO + 2 { assert_eq!(classify_cached(&mut c, &tris, &keys, 5), None); if c.tested > 0 { when.push(f); } }
        let d = RECHECK_NO + 13 % RECHECK_NO;
        assert_eq!(when, vec![1, 1 + d, 1 + 2 * d]);
        // a negative that becomes a layer (its base now drawn) is found at its recheck
        let mut c = LayerCache::new();
        let (base_off, keys) = (frame(-1001.0), vec![11, 12, 13]);
        let only_layer = vec![Tri { p: base_off[2].p, eligible: true, opaque: false, scene: 0 }];
        assert_eq!(classify_cached(&mut c, &only_layer, &[13], 5), None);
        // the base appears in frame 2: the layer is found in that frame (event: a new opaque face under it), not at its recheck
        assert!(classify_cached(&mut c, &base_off, &keys, 5).is_some());
        assert_eq!(c.tested, 1);
    }

    #[test]
    fn cache_level_clear_and_base_lapse() {
        let mut c = LayerCache::new();
        let (tris, keys) = (frame(-1001.0), vec![11, 12, 13]);
        assert!(classify_cached(&mut c, &tris, &keys, 5).is_some());
        // a level load clears the cache: tested again
        assert!(classify_cached(&mut c, &tris, &keys, 6).is_some());
        assert_eq!(c.tested, 1);
        // the same base keys on other geometry without the layer: they stay bases only until they lapse
        let only_bases: Vec<Tri> = frame(-1001.0).into_iter().take(2).collect();
        let mut lapsed_after = None;
        for f in 1..=2 * BASE_LAPSE {
            classify_cached(&mut c, &only_bases, &keys[..2], 6);
            let still = c.map.get(&11).is_some_and(|e| e.0 == 1 && c.frame.wrapping_sub(e.1) <= BASE_LAPSE);
            if !still { lapsed_after = Some(f); break; }
        }
        assert_eq!(lapsed_after, Some(BASE_LAPSE + 1));
    }

    #[test]
    fn cache_unkeyed_never_layer() {
        let mut c = LayerCache::new();
        assert_eq!(classify_cached(&mut c, &frame(-1001.0), &[11, 12, 0], 5), None);
        assert_eq!(classify_cached(&mut c, &frame(-1001.0), &[0, 0, 13], 5), None);
        assert_eq!(tri_key([1, 2, 0]), 0);
        assert_eq!(tri_key([1, 2, 3]), tri_key([3, 1, 2]));
    }
}
