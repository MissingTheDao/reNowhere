//! PlayStation-style ordered drawing for the frame's primitive flush (PS1ORDER=1; render/src/perf/f_004124b0.rs calls it).
//!
//! The PlayStation has no depth buffer. It sorts every primitive into ordering tables by its screen depth (the mean of
//! its vertices' depths, a quarter of it; the room meshes and some objects: the largest depth) less an offset per object, and draws the tables far to near: three tables per
//! frame, the near one a slot per key, the middle one a slot per 2 keys, the far one a slot per 32 keys; the far table
//! first, inside a table the highest slot first, and inside a slot the primitive inserted last first. The PC version
//! draws the same primitives with a depth buffer instead, so layers that lie on one surface (the hub floor's glow) fight
//! over it. Here the flush's primitives are drawn in the PlayStation's order with the depth test off (depth still
//! written for whatever draws later), each with exactly the GL calls the PC flush gives it. The PC writes its nodes in
//! insertion order from one pool, so "inserted last" is the higher node address. Keys, offsets and the PlayStation's
//! integer vertex depths come from sim::otlog. Writers whose PlayStation key is not known yet ("unkeyed": the screen-wide strip writer, no PlayStation counterpart found yet) use their depth with no offset and are counted.
//! Room depth (sim::otlog::room_depth, on in Modern): the order stays, but opaque room polygons are tested against each
//! other's depth, so a room polygon does not cover a nearer one; everything else is drawn as before and leaves no depth.
//! Room polygons with holes in the texture (ladders, fences) count as opaque where the texture is; see-through ones do not.
//! Local-model draft (spec_ot.md), rewritten by Claude: one collect helper, quads, the brightness step, alpha state.

use super::f_004124b0::*;

const GL_DEPTH_FUNC: u32 = 0x7c90a8;
const GL_DEPTH_MASK: u32 = 0x7c6628;
const ALWAYS: u32 = 0x207;
const LEQUAL: u32 = 0x203;

/// The ordered drawing is on.
pub fn active() -> bool { sim::otlog::enabled() }

/// Coarse PlayStation keys (default) or the exact float depth sort (PS1ORDER_EXACT=1).
pub fn coarse() -> bool {
    static C: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *C.get_or_init(|| sim::env_var!("PS1ORDER_EXACT").is_err())
}

/// The ordering-table key of a primitive from its vertices' screen depths (3 or 4).
pub fn otz(sz: &[u32]) -> u32 {
    let sum: u32 = sz.iter().sum();
    (sum * if sz.len() == 3 { 0x155 } else { 0x100 }) >> 12
}

/// The second mesh path's key: a quarter of the largest vertex depth.
pub fn otz_max(sz: &[u32]) -> u32 { sz.iter().copied().max().unwrap_or(0) >> 2 }

/// Table (2 far, 1 middle, 0 near) and slot for a key less the object's offset.
pub fn bucket(otz: u32, bias: i32) -> (u8, u16) {
    if otz == 0 { return (0, 0); }
    if otz >= 0x3fff { return (2, u16::MAX); }
    let k = (otz as i32 - bias).max(0);
    if k < 512 { (0, k as u16) } else if k < 1024 { (1, ((k - 512) >> 1) as u16) } else { (2, ((k - 1024) >> 5) as u16) }
}

/// Table and slot for a key a writer's caller computed (the sprite emitter: no far cull, nothing below 0).
pub fn slot(k: i32) -> (u8, u16) {
    let k = k.max(0);
    if k < 512 { (0, k as u16) } else if k < 1024 { (1, ((k - 512) >> 1) as u16) } else { (2, (((k - 1024) >> 5).min(u16::MAX as i32)) as u16) }
}

/// A vertex's screen depth from its float camera depth (visible vertices have z < 0).
pub fn sz_of_float(z: f32) -> u32 { (-z).floor().clamp(0.0, 65535.0) as u32 }

/// How a primitive is drawn: the GL state and corner calls the PC flush uses for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Recipe { UntexA, TexOpaque, UntexB, TexSorted, TexLayer }

#[derive(Clone, Copy)]
struct Item { node: u32, id: u32, recipe: Recipe, quad: bool, key: (u8, u16), depth: f32, src: u8, room: bool, cut: bool }

#[derive(Default)]
struct Stats { frames: u64, items: [u64; 3], unkeyed: u64, gte: u64, float: u64, same: u64, off1: u64, other: u64 }
thread_local! { static STATS: std::cell::RefCell<Stats> = Default::default(); }
fn stats_on() -> bool {
    static S: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *S.get_or_init(|| sim::env_var!("PS1ORDER_STATS").is_ok())
}

/// One queue's nodes as items (walk from its head through the next word).
fn collect(g: &Gl, items: &mut Vec<Item>, id: u32, queue: u32, recipe: Recipe) {
    let quad = queue == QUADS_A || queue == QUADS_B;
    let (nv, next) = if quad { (4usize, QUAD_NEXT) } else { (3, TRI_NEXT) };
    let mut node = head(g.mem, id, queue);
    while node != 0 {
        let mut sz = [0u32; 4];
        let mut fz = [0u32; 4];
        let (mut from_gte, mut depth) = (true, 0.0f32);
        for k in 0..nv {
            let v = g.mem.u32(node.wrapping_add(4 * k as u32));
            let z = g.mem.f32(v.wrapping_add(8));
            depth -= z;
            fz[k] = sz_of_float(z);
            sz[k] = match sim::otlog::gte_sz(v) { Some(d) => d as u32, None => { sim::perf_hit!("depth from the float transform"); from_gte = false; fz[k] } };
        }
        let part = sim::otlog::part_of(node);
        let bias = part.and_then(|p| p.bias);
        let key_of = |d: &[u32]| if part.is_some_and(|p| p.max) { otz_max(d) } else { otz(d) };
        let key = match part.and_then(|p| p.key) {
            Some(k) => { sim::perf_hit!("key from the writer's caller"); slot(k) }
            None => {
                if part.is_some_and(|p| p.max) { sim::perf_hit!("second mesh path key"); } else { sim::perf_hit!("mean depth key"); }
                if bias.is_none() { sim::perf_hit!("unkeyed writer"); }
                bucket(key_of(&sz[..nv]), bias.unwrap_or(0))
            }
        };
        if stats_on() {
            STATS.with(|s| {
                let mut s = s.borrow_mut();
                if from_gte {
                    s.gte += 1;
                    let kf = bucket(key_of(&fz[..nv]), bias.unwrap_or(0));
                    if kf == key { s.same += 1 } else if kf.0 == key.0 && kf.1.abs_diff(key.1) == 1 { s.off1 += 1 } else { s.other += 1 }
                } else { s.float += 1; }
            });
        }
        let source = part.map(|p| p.source);
        let cut = is_cutout(source, recipe, nv, || crate::glhost::upload_variant_mode(g.mem, id) >= 0, |k| g.mem.f32(node.wrapping_add(4 * alpha_word(quad, k))));
        let room = cut || is_room(source, recipe);
        items.push(Item { node, id, recipe, quad, key, depth: depth / nv as f32, src: if bias.is_some() { 1 } else { 0 }, room, cut });
        node = g.mem.u32(node.wrapping_add(4 * next as u32));
    }
}

/// Room depth's depth function and mask: an opaque room polygon is tested against the nearest one and leaves its depth.
fn depth_of(room: bool) -> (u32, u32) { if room { (LEQUAL, 1) } else { (ALWAYS, 0) } }

/// An opaque polygon of the room meshes (the only kind room depth tests).
fn is_room(source: Option<sim::otlog::Source>, recipe: Recipe) -> bool {
    source == Some(sim::otlog::Source::OtherMesh) && matches!(recipe, Recipe::UntexA | Recipe::TexOpaque)
}

/// The word of a node's corner that holds its vertex alpha (r, g, b, a per corner).
fn alpha_word(quad: bool, k: usize) -> u32 { (if quad { 0x11 } else { 0xe }) + 4 * k as u32 }

/// A cut-out polygon of the room meshes (ladder, fence, leaves): drawn with the blended ones because its texture has holes,
/// but not see-through: its texture is no variant of a PlayStation semi-transparency mode (beams and glass are) and its
/// corners are opaque. Room depth tests it and lets it leave its depth where the alpha test passes.
fn is_cutout(source: Option<sim::otlog::Source>, recipe: Recipe, corners: usize, variant: impl Fn() -> bool, alpha: impl Fn(usize) -> f32) -> bool {
    source == Some(sim::otlog::Source::OtherMesh) && recipe == Recipe::TexSorted && !variant() && (0..corners).all(|k| alpha(k) >= 1.0)
}

/// The GL state the next primitive needs, changed only where it differs.
struct State { tex: bool, blend: bool, alpha: bool, bound: u32, room: bool }
impl State {
    fn cap(g: &mut Gl, on: &mut bool, want: bool, cap: u32) {
        if *on != want { g.call(if want { GL_ENABLE } else { GL_DISABLE }, &[cap]); *on = want; }
    }
    /// Room depth: an opaque room polygon is tested and leaves its depth; everything else neither.
    fn depth(&mut self, g: &mut Gl, room: bool) {
        if self.room == room { return; }
        let (func, mask) = depth_of(room);
        g.call(GL_DEPTH_FUNC, &[func]);
        g.call(GL_DEPTH_MASK, &[mask]);
        self.room = room;
    }
    fn set(&mut self, g: &mut Gl, tex: bool, blend: bool, alpha: bool, id: u32) {
        Self::cap(g, &mut self.tex, tex, TEXTURE_2D);
        Self::cap(g, &mut self.blend, blend, BLEND);
        Self::cap(g, &mut self.alpha, alpha, ALPHA_TEST);
        if tex && self.bound != id { g.call(GL_BIND_TEXTURE, &[TEXTURE_2D, id]); self.bound = id; }
    }
}

/// The flush's drawing in PlayStation order (in place of its depth-buffered passes). n = the texture count.
pub(super) fn draw_ordered(g: &mut Gl, n: i32) {
    g.call(GL_CLEAR, &[0x4100]);
    g.call(GL_MATRIX_MODE, &[0x1700]);
    g.call(GL_LOAD_IDENTITY, &[]);
    g.call(GL_DISABLE, &[TEXTURE_2D]);
    g.call(GL_DISABLE, &[BLEND]);
    g.call(GL_DISABLE, &[ALPHA_TEST]);
    g.call(GL_DEPTH_FUNC, &[ALWAYS]);
    let ids = 1..=n.max(0) as u32;

    // the brightness option scales the vertex colours in place, on the same primitives as the PC flush
    if brighten_on(g.mem) {
        sim::perf_hit!("brightness");
        for (queue, quad) in [(TRIS_A, false), (QUADS_A, true)] {
            let mut node = head(g.mem, 0, queue);
            while node != 0 {
                if quad { let mut w = g.words::<QUAD_WORDS>(node); g.brighten(node, &mut w, &QUAD_LIT); node = w[QUAD_NEXT]; }
                else { let mut w = g.words::<TRI_WORDS>(node); g.brighten(node, &mut w, &TRI_LIT); node = w[TRI_NEXT]; }
            }
        }
        for id in ids.clone() { if layer_of(g.mem, LAYER_OF_A, id) == 1 { brighten_queues_a(g, id); } }
        for layer in 1..=4 { for id in ids.clone() { if layer_of(g.mem, LAYER_OF_B, id) == layer { brighten_queues_b(g, id); } } }
    }

    // the primitives the PC flush draws, each with its recipe
    let mut items = Vec::new();
    collect(g, &mut items, 0, TRIS_A, Recipe::UntexA);
    collect(g, &mut items, 0, QUADS_A, Recipe::UntexA);
    collect(g, &mut items, 0, QUADS_B, Recipe::UntexB);
    collect(g, &mut items, 0, TRIS_B, Recipe::UntexB);
    for id in ids.clone() {
        if layer_of(g.mem, LAYER_OF_A, id) == 1 {
            let r = if g.mem.u8(TRANSLUCENT.wrapping_add(0x30 * id)) != 0 { Recipe::TexSorted } else { Recipe::TexOpaque };
            collect(g, &mut items, id, TRIS_A, r);
            collect(g, &mut items, id, QUADS_A, r);
        }
        match layer_of(g.mem, LAYER_OF_B, id) {
            1 => { collect(g, &mut items, id, TRIS_B, Recipe::TexSorted); collect(g, &mut items, id, QUADS_B, Recipe::TexSorted); }
            2..=4 => collect(g, &mut items, id, QUADS_B, Recipe::TexLayer),
            _ => {}
        }
    }

    // far to near; inside a slot (or an equal depth) the later node first
    if coarse() { sim::perf_hit!("coarse keys"); items.sort_by(|a, b| b.key.cmp(&a.key).then(b.node.cmp(&a.node))); }
    else { sim::perf_hit!("exact float order"); items.sort_by(|a, b| b.depth.total_cmp(&a.depth).then(b.node.cmp(&a.node))); }

    g.call(GL_BLEND_FUNC, &[g.mem.u32(BLEND_SRC), g.mem.u32(BLEND_DST)]);
    g.call(GL_COLOR4F, &[ONE_F32; 4]);
    let sorted_alpha = g.mem.i32(ALPHA_IN_SORT) != 0;
    let mut st = State { tex: false, blend: false, alpha: false, bound: u32::MAX, room: false };
    let room_depth = sim::otlog::room_depth();
    if room_depth { sim::perf_hit!("room depth"); g.call(GL_DEPTH_MASK, &[0]); }
    for it in &items {
        let (tex, blend, alpha) = match it.recipe {
            Recipe::UntexA => { sim::perf_hit!("untextured A"); (false, false, false) }
            Recipe::TexOpaque => { sim::perf_hit!("textured opaque"); (true, false, false) }
            Recipe::UntexB => { sim::perf_hit!("untextured B"); (false, true, true) }
            Recipe::TexSorted => { sim::perf_hit!("textured sorted"); (true, true, sorted_alpha) }
            Recipe::TexLayer => { sim::perf_hit!("textured layer"); (true, true, true) }
        };
        let cut = room_depth && it.cut;
        if cut { sim::perf_hit!("cut-out room polygon"); }
        st.set(g, tex, blend, alpha || cut, it.id);   // a cut-out's holes leave no depth
        if room_depth { st.depth(g, it.room); }
        g.node_blend(it.node);
        if it.quad {
            g.call(GL_BEGIN, &[QUADS]);
            let w = g.words::<QUAD_WORDS>(it.node);
            if it.recipe == Recipe::UntexA { g.corners_rgb(&w, &QUAD_2310) } else { g.corners_rgba_uv(&w, &QUAD_2310) }
        } else {
            g.call(GL_BEGIN, &[TRIANGLES]);
            let w = g.words::<TRI_WORDS>(it.node);
            match it.recipe {
                Recipe::UntexA => g.corners_rgb(&w, &TRI_210),
                Recipe::UntexB => g.corners_rgba_uv(&w, &TRI_012),
                _ => g.corners_rgba_uv(&w, &TRI_210),
            }
        }
        g.call(GL_END, &[]);
    }

    // leave the state as the PC flush does
    st.set(g, true, true, true, st.bound);
    if room_depth { g.call(GL_DEPTH_MASK, &[1]); }
    g.call(GL_DEPTH_FUNC, &[LEQUAL]);
    g.call(GL_BLEND_FUNC, &[0x302, 0x303]);
    g.mem.set_u32(CUR_TRIANGLE, 0);
    g.mem.set_u32(CUR_QUAD, 0);

    if stats_on() {
        STATS.with(|s| {
            let mut s = s.borrow_mut();
            s.frames += 1;
            for it in &items { s.items[it.key.0 as usize] += 1; if it.src == 0 { s.unkeyed += 1; } }
            if s.frames % 300 == 0 {
                let (parts, with_d, nonint) = sim::otlog::stats();
                eprintln!("[ps1order] frames {} items far/mid/near {:?} unkeyed {} depth gte {} float {} | gte vs float bucket: same {} slot+-1 {} other {} | last frame: runs {} gte vertices {} non-integer {}",
                    s.frames, [s.items[2], s.items[1], s.items[0]], s.unkeyed, s.gte, s.float, s.same, s.off1, s.other, parts, with_d, nonint);
            }
        });
    }
    sim::otlog::clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One pixel drawn in order under room depth: (room polygon, distance) per primitive; the index of the one left on top.
    fn on_top(prims: &[(bool, f32)]) -> Option<usize> {
        let (mut top, mut z) = (None, f32::MAX);
        for (i, &(room, d)) in prims.iter().enumerate() {
            let (func, mask) = depth_of(room);
            if func == LEQUAL && d > z { continue; }
            if mask != 0 { z = d; }
            top = Some(i);
        }
        top
    }

    #[test]
    fn room_depth_keeps_the_nearer_room_polygon_and_the_order_of_everything_else() {
        assert_eq!(on_top(&[]), None);
        assert_eq!(on_top(&[(true, 782.0), (true, 900.0)]), Some(0), "the wall drawn after the nearer banister does not cover it");
        assert_eq!(on_top(&[(true, 900.0), (true, 782.0)]), Some(1));
        assert_eq!(on_top(&[(true, 800.0), (true, 800.0)]), Some(1), "one depth: the PlayStation's order");
        // an actor between two room polygons: a farther one drawn after it is hidden by the nearer one, so the actor stays
        assert_eq!(on_top(&[(true, 800.0), (false, 700.0), (true, 900.0)]), Some(1));
        // a nearer one drawn after it covers it, whatever the actor's own distance: its depth is not kept
        assert_eq!(on_top(&[(true, 800.0), (false, 500.0), (true, 700.0)]), Some(2));
        assert_eq!(on_top(&[(true, 800.0), (false, 900.0)]), Some(1), "an actor is never tested");
    }

    #[test]
    fn room_polygons_are_the_opaque_ones_of_the_room_meshes() {
        use sim::otlog::Source::*;
        for r in [Recipe::UntexA, Recipe::TexOpaque] { assert!(is_room(Some(OtherMesh), r) && !is_room(Some(Mesh), r) && !is_room(Some(Sprite), r) && !is_room(None, r)); }
        for r in [Recipe::UntexB, Recipe::TexSorted, Recipe::TexLayer] { assert!(!is_room(Some(OtherMesh), r), "{r:?} is blended"); }
    }

    #[test]
    fn cut_outs_are_the_room_polygons_with_holes_that_are_not_see_through() {
        use sim::otlog::Source::*;
        let c = |s, r, variant: bool, a: [f32; 4]| is_cutout(s, r, 4, || variant, |k| a[k]);
        let full = [1.0; 4];
        assert!(c(Some(OtherMesh), Recipe::TexSorted, false, full), "a ladder");
        assert!(!c(Some(OtherMesh), Recipe::TexSorted, true, full), "a light beam or glass: a variant texture");
        for k in 0..4 { let mut a = full; a[k] = 0.99; assert!(!c(Some(OtherMesh), Recipe::TexSorted, false, a), "a faded corner {k}"); }
        for s in [Some(Mesh), Some(Sprite), None] { assert!(!c(s, Recipe::TexSorted, false, full), "{s:?} is no room mesh"); }
        for r in [Recipe::UntexA, Recipe::TexOpaque, Recipe::UntexB, Recipe::TexLayer] { assert!(!c(Some(OtherMesh), r, false, full), "{r:?}"); }
        // the alpha of each corner follows its r, g, b (QUAD_2310, TRI_210: the corner's colour word)
        for &(v, col, _) in &QUAD_2310 { assert_eq!(alpha_word(true, v), col as u32 + 3); }
        for &(v, col, _) in &TRI_210 { assert_eq!(alpha_word(false, v), col as u32 + 3); }
    }

    #[test]
    fn cut_outs_hold_back_the_wall_behind_them() {
        // one slot, the wall drawn after the nearer ladder: a rung stays, a hole (alpha test: nothing drawn) shows the wall
        assert_eq!(on_top(&[(true, 1268.0), (true, 1420.0)]), Some(0), "the rung");
        assert_eq!(on_top(&[(true, 1420.0)]), Some(0), "the hole");
        // a beam in front (not tested, leaves no depth) does not hold the wall back: as on the PlayStation
        assert_eq!(on_top(&[(false, 1268.0), (true, 1420.0)]), Some(1));
        // an actor between ladder and wall, drawn between them: the wall is hidden by the ladder, so he stays
        assert_eq!(on_top(&[(true, 1268.0), (false, 1300.0), (true, 1420.0)]), Some(1));
    }

    #[test]
    fn keys() {
        // 3 x 1000: 3000 * 0x155 = 3000 * 341 = 1023000; >> 12 = 249 (1023000 / 4096 = 249.75)
        assert_eq!(otz(&[1000, 1000, 1000]), 249);
        // 4 x 1000: 4000 * 256 = 1024000; >> 12 = 250
        assert_eq!(otz(&[1000, 1000, 1000, 1000]), 250);
    }

    #[test]
    fn tables() {
        assert_eq!(bucket(511, 0), (0, 511));
        assert_eq!(bucket(512, 0), (1, 0));
        assert_eq!(bucket(1023, 0), (1, 255));   // (1023 - 512) >> 1 = 255
        assert_eq!(bucket(1024, 0), (2, 0));
        assert_eq!(bucket(1024 + 64, 0), (2, 2)); // 64 >> 5 = 2
        assert_eq!(bucket(600, 280), (0, 320));   // 600 - 280
        assert_eq!(bucket(100, 280), (0, 0));     // below 0 -> 0
        assert_eq!(bucket(400, -112), (1, 0));    // 400 + 112 = 512
        assert_eq!(bucket(0, -500), (0, 0));      // key 0: nearest
        assert_eq!(bucket(0x3fff, 0), (2, u16::MAX));
    }

    #[test]
    fn second_path_key_is_the_largest_depth() {
        assert_eq!(otz_max(&[100, 400, 200]), 100);       // 400 / 4
        assert_eq!(otz_max(&[131, 7, 9, 130]), 32);       // 131 >> 2
        assert_eq!(bucket(otz_max(&[2100, 2000, 2050]), -128), (1, 70)); // 525 + 128 = 653 -> (653 - 512) >> 1 = 70
    }

    #[test]
    fn caller_keys_fill_the_tables() {
        assert_eq!(slot(-5), (0, 0));                      // below 0: slot 0, never dropped here
        assert_eq!(slot(0), (0, 0));
        assert_eq!(slot(511), (0, 511));
        assert_eq!(slot(512), (1, 0));
        assert_eq!(slot(1023), (1, 255));
        assert_eq!(slot(1024), (2, 0));
        assert_eq!(slot(1024 + 32 * 7 + 31), (2, 7));
        assert_eq!(slot(i32::MAX), (2, u16::MAX));         // no far cull: the last far slot
    }

    #[test]
    fn float_depths() {
        assert_eq!(sz_of_float(-2463.7), 2463);
        assert_eq!(sz_of_float(-2463.0), 2463);
        assert_eq!(sz_of_float(5.0), 0);
        assert_eq!(sz_of_float(-1.0e9), 65535);
    }
}
