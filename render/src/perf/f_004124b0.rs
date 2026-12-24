//! The frame's primitive flush (0x4124b0): draws every triangle and quad the part writers queued this frame, per layer
//! and per texture, through the GL slots, then empties the queues for the next frame. Readable replacement of the
//! generated version (0.4.0 performance): the bucket tables live in Rust instead of the scratch stack, each node is
//! read once per draw, and the translucent pass sorts a Rust copy of the record pointers.
//!
//! Queues: 16 bytes per texture id at QUEUE_HEADS (+0 triangles A, +4 quads A, +8 triangles B, +0xc quads B; id 0 =
//! the untextured queues). Each texture's layer: a u16 per id in LAYER_OF_A / LAYER_OF_B.
//! Exactness: same GL calls in the same order with the same words, every game-memory write leaves the same final
//! state (the translucent sort and its depth keys are written once, final values only: nothing reads them in between).

use sim::mem::Mem;
use sim::phase_b::OutsideB;
use sim::Sim;

// GL slots of the original's import table
pub(super) const GL_CLEAR: u32 = 0x7c6318;
pub(super) const GL_MATRIX_MODE: u32 = 0x7c90ac;
pub(super) const GL_LOAD_IDENTITY: u32 = 0x7c9090;
pub(super) const GL_DISABLE: u32 = 0x7c639c;
pub(super) const GL_ENABLE: u32 = 0x7c632c;
pub(super) const GL_BEGIN: u32 = 0x7c64d8;
pub(super) const GL_END: u32 = 0x7c62a8;
pub(super) const GL_COLOR3F: u32 = 0x7c64c0;
pub(super) const GL_COLOR4F: u32 = 0x7c64ac;
pub(super) const GL_TEXCOORD2F: u32 = 0x7c905c;
pub(super) const GL_VERTEX3FV: u32 = 0x7c6538;
pub(super) const GL_BIND_TEXTURE: u32 = 0x7c6368;
pub(super) const GL_BLEND_FUNC: u32 = 0x7c63c8;
pub(super) const GL_FLUSH: u32 = 0x7c63a4;
pub(super) const GL_FINISH: u32 = 0x7c90c4;
// GL enums
pub(super) const TEXTURE_2D: u32 = 0xde1;
pub(super) const BLEND: u32 = 0xbe2;
pub(super) const ALPHA_TEST: u32 = 0xbc0;
pub(super) const TRIANGLES: u32 = 4;
pub(super) const QUADS: u32 = 7;
pub(super) const ONE_F32: u32 = 0x3f80_0000;

// game memory
pub(super) const RENDER_OFF: u32 = 0x4b1d00;
pub(super) const QUEUED: u32 = 0x4e5e40;
pub(super) const QUEUE_HEADS: u32 = 0x4e7dc0;
pub(super) const TEXTURE_COUNT: u32 = 0x4b1c90;
pub(super) const LAYER_OF_A: u32 = 0x622600;
pub(super) const LAYER_OF_B: u32 = 0x621620;
pub(super) const TRANSLUCENT: u32 = 0x52fd69;
pub(super) const BRIGHTEN: u32 = 0x4b3232;
pub(super) const BRIGHTNESS: u32 = 0x467740;
pub(super) const CUR_TRIANGLE: u32 = 0x52fcc0;
pub(super) const CUR_QUAD: u32 = 0x52fba0;
pub(super) const SORT_RECORDS: u32 = 0x5fa480;
pub(super) const SORT_LIST: u32 = 0x5f8540;
pub(super) const SORT_COUNT: u32 = 0x604130;
pub(super) const THIRD: u32 = 0x45c320;
pub(super) const QUARTER: u32 = 0x45c324;
pub(super) const BLEND_SRC: u32 = 0x4ac028;
pub(super) const BLEND_DST: u32 = 0x4ac02c;
pub(super) const ALPHA_IN_SORT: u32 = 0x4ac030;
pub(super) const POOL_FILL: u32 = 0x623654;
pub(super) const POOL_MARK: u32 = 0x623650;

/// layers per bucket set (the original's stack tables hold 8 layers of 2000 ids)
pub(super) const LAYERS: usize = 8;
/// the largest texture count the tables hold without the original's overlapping writes
pub(super) const MAX_TEXTURES: i32 = 0x7cb;
/// the generated version's stack frame (its bucket tables)
const FRAME_BYTES: u32 = 0x232d0;

pub(super) const TRI_WORDS: usize = 23;
pub(super) const QUAD_WORDS: usize = 30;
pub(super) const TRI_NEXT: usize = 3;
pub(super) const QUAD_NEXT: usize = 4;
/// colour words scaled by the brightness factor (rgb of each vertex; alpha untouched)
pub(super) const TRI_LIT: [usize; 9] = [0xb, 0xc, 0xd, 0xf, 0x10, 0x11, 0x13, 0x14, 0x15];
pub(super) const QUAD_LIT: [usize; 12] = [0xe, 0xf, 0x10, 0x12, 0x13, 0x14, 0x16, 0x17, 0x18, 0x1a, 0x1b, 0x1c];

/// One vertex of a draw order: (vertex slot, first colour word, first texcoord word).
pub(super) type Corner = (usize, usize, usize);
pub(super) const TRI_210: [Corner; 3] = [(2, 0x13, 8), (1, 0xf, 6), (0, 0xb, 4)];
pub(super) const TRI_012: [Corner; 3] = [(0, 0xb, 4), (1, 0xf, 6), (2, 0x13, 8)];
pub(super) const QUAD_2310: [Corner; 4] = [(2, 0x16, 9), (3, 0x1a, 0xb), (1, 0x12, 7), (0, 0xe, 5)];


/// The calls this function makes, bundled.
pub(super) struct Gl<'a> { pub(super) mem: &'a mut Mem, pub(super) sim: &'a Sim, pub(super) out: &'a mut dyn OutsideB }

impl Gl<'_> {
    pub(super) fn call(&mut self, slot: u32, args: &[u32]) { let _ = crate::kinds::indirect(self.mem, self.sim, self.out, slot, args); }
    pub(super) fn node_blend(&mut self, node: u32) { self.out.node_blend(self.mem, node as i32); }
    /// a float argument as the original passes it (through a double)
    fn pass(bits: u32) -> u32 { ((f32::from_bits(bits) as f64) as f32).to_bits() }
    pub(super) fn words<const N: usize>(&self, node: u32) -> [u32; N] { std::array::from_fn(|k| self.mem.u32(node.wrapping_add(4 * k as u32))) }
    /// rgb of every vertex times the brightness factor, written back (the factor is read per node, as the original)
    pub(super) fn brighten<const N: usize>(&mut self, node: u32, w: &mut [u32; N], lit: &[usize]) {
        for &k in lit {
            let v = (((self.mem.f32(BRIGHTNESS) as f64) * (f32::from_bits(w[k]) as f64)) as f32).to_bits();
            w[k] = v;
            self.mem.set_u32(node.wrapping_add(4 * k as u32), v);
        }
    }
    /// untextured corners: glColor3f + glVertex3fv
    pub(super) fn corners_rgb(&mut self, w: &[u32], order: &[Corner]) {
        for &(v, c, _) in order {
            self.call(GL_COLOR3F, &[Self::pass(w[c]), Self::pass(w[c + 1]), Self::pass(w[c + 2])]);
            self.call(GL_VERTEX3FV, &[w[v]]);
        }
    }
    /// textured corners: glColor4f + glTexCoord2f + glVertex3fv
    pub(super) fn corners_rgba_uv(&mut self, w: &[u32], order: &[Corner]) {
        for &(v, c, t) in order {
            self.call(GL_COLOR4F, &[Self::pass(w[c]), Self::pass(w[c + 1]), Self::pass(w[c + 2]), Self::pass(w[c + 3])]);
            self.call(GL_TEXCOORD2F, &[Self::pass(w[t]), Self::pass(w[t + 1])]);
            self.call(GL_VERTEX3FV, &[w[v]]);
        }
    }
}


pub fn f_004124b0(mem: &mut Mem, sim: &Sim, out: &mut dyn OutsideB) -> u32 {
    // PERFCHECK compares against the original's calls: use it with the PS1 draw order off (that order is meant to differ)
    sim::perf_entry!(0x4124b0, mem, out, [], |r: u32| r as u64, crate::gen::generated::f_004124b0(mem, sim, out), check new_body(mem, sim, out));
    new_body(mem, sim, out)
}

/// The replacement itself (the equality test calls it directly: with gen-only the selection line is off).
pub(crate) fn new_body(mem: &mut Mem, sim: &Sim, out: &mut dyn OutsideB) -> u32 {
    let n = mem.i32(TEXTURE_COUNT);
    let active = mem.i32(RENDER_OFF) == 0 && 0 < mem.i32(QUEUED);
    // guard: tables the original would overrun -> run the original (it does its own Enter/dump_at)
    if n < -1 || n > MAX_TEXTURES || (active && (1..=n as u32).any(|id| layer_of(mem, LAYER_OF_A, id) >= LAYERS || layer_of(mem, LAYER_OF_B, id) >= LAYERS)) {
        sim::perf_hit!("guard: the original runs");
        return crate::gen::generated::f_004124b0(mem, sim, out);
    }
    let _entered = sim::gen::Enter::new(0x4124b0); sim::mem::dump_at(mem, 0x4124b0, &[]);
    // taint tracking (TAINTCHECK): the generated version's stack frame, entered as it would be (the tables live in Rust
    // here): its bytes lose their stale origins and count as uninitialised, as after the original's entry
    if sim::taint::armed() { let base = { let frame = sim::gen::Frame::new(FRAME_BYTES); frame.0 }; sim::taint::frame_entered(base, FRAME_BYTES); }
    let mut g = Gl { mem, sim, out };
    // PS1 ordered drawing (perf/ot.rs) when on; otherwise the PC's depth-buffered passes, unchanged
    if active { if super::ot::active() { super::ot::draw_ordered(&mut g, n); } else { draw_queues(&mut g, n); } } else { sim::perf_hit!("nothing queued"); }
    g.call(GL_FLUSH, &[]); g.call(GL_FINISH, &[]);
    reset_queues(g.mem, n);
    // the ordered drawing's per-frame part log ends with the frame (also when nothing was drawn)
    if sim::otlog::enabled() { sim::otlog::clear(); }
    1
}

/// Everything drawn when the renderer is on and something was queued (the original's pass order and GL state changes).
fn draw_queues(g: &mut Gl, n: i32) {
    g.call(GL_CLEAR, &[0x4100]);
    g.call(GL_MATRIX_MODE, &[0x1700]);
    g.call(GL_LOAD_IDENTITY, &[]);
    g.call(GL_DISABLE, &[TEXTURE_2D]);
    g.call(GL_DISABLE, &[BLEND]);
    g.call(GL_DISABLE, &[ALPHA_TEST]);

    // the untextured queues first (vertex colour only)
    let mut cur_triangle = head(g.mem, 0, TRIS_A);
    g.mem.set_u32(CUR_TRIANGLE, cur_triangle);
    while cur_triangle != 0 {
        g.node_blend(cur_triangle);
        g.call(GL_BEGIN, &[TRIANGLES]);
        let mut w = g.words::<TRI_WORDS>(cur_triangle);
        sim::perf_hit!("untextured triangles A");
        if brighten_on(g.mem) {
            sim::perf_hit!("brightness");
            g.brighten(cur_triangle, &mut w, &TRI_LIT);
        }
        g.corners_rgb(&w, &TRI_210);
        cur_triangle = w[TRI_NEXT];
        g.mem.set_u32(CUR_TRIANGLE, cur_triangle);
        g.call(GL_END, &[]);
    }
    g.mem.set_u32(CUR_TRIANGLE, 0);

    let mut cur_quad = head(g.mem, 0, QUADS_A);
    g.mem.set_u32(CUR_QUAD, cur_quad);
    while cur_quad != 0 {
        g.node_blend(cur_quad);
        g.call(GL_BEGIN, &[QUADS]);
        let mut w = g.words::<QUAD_WORDS>(cur_quad);
        sim::perf_hit!("untextured quads A");
        if brighten_on(g.mem) {
            g.brighten(cur_quad, &mut w, &QUAD_LIT);
        }
        g.corners_rgb(&w, &QUAD_2310);
        cur_quad = w[QUAD_NEXT];
        g.mem.set_u32(CUR_QUAD, cur_quad);
        g.call(GL_END, &[]);
    }

    g.call(GL_COLOR4F, &[ONE_F32; 4]);

    // each texture into its layer's list (queues A and B have their own layer tables)
    let mut ids_a: [Vec<u32>; LAYERS] = Default::default();
    let mut ids_b: [Vec<u32>; LAYERS] = Default::default();
    for id in 1..=n.max(0) as u32 {
        ids_a[layer_of(g.mem, LAYER_OF_A, id)].push(id);
        ids_b[layer_of(g.mem, LAYER_OF_B, id)].push(id);
    }

    // the brightness option scales the vertex colours in place: layer-1 A textures and layers 1-4 of the B textures
    if brighten_on(g.mem) {
        for &id in &ids_a[1] {
            brighten_queues_a(g, id);
        }
        for layer in 1..=4 {
            for &id in &ids_b[layer] {
                brighten_queues_b(g, id);
            }
        }
    }

    g.call(GL_ENABLE, &[TEXTURE_2D]);
    g.call(GL_DISABLE, &[BLEND]);
    g.call(GL_DISABLE, &[ALPHA_TEST]);

    // layer 1, queues A: opaque textures now, translucent ones go to the depth-sorted pass
    let mut deferred: Vec<u32> = Vec::new();
    for &id in &ids_a[1] {
        if g.mem.u8(TRANSLUCENT.wrapping_add(0x30 * id)) == 0 {
            g.call(GL_BIND_TEXTURE, &[TEXTURE_2D, id]);
            let (tris, quads) = (head(g.mem, id, TRIS_A), head(g.mem, id, QUADS_A));
            draw_textured_tris(g, tris);
            draw_textured_quads(g, quads);
        } else {
            sim::perf_hit!("translucent layer-1 A texture");
            deferred.push(id);
        }
    }

    g.call(GL_ENABLE, &[ALPHA_TEST]);
    g.call(GL_ENABLE, &[BLEND]);
    g.call(GL_BLEND_FUNC, &[g.mem.u32(BLEND_SRC), g.mem.u32(BLEND_DST)]);
    g.call(GL_DISABLE, &[TEXTURE_2D]);

    // blended: the untextured B queues (quads, then triangles in corner order 0, 1, 2)
    let mut cur_quad = head(g.mem, 0, QUADS_B);
    g.mem.set_u32(CUR_QUAD, cur_quad);
    g.call(GL_BEGIN, &[QUADS]);
    while cur_quad != 0 {
        g.node_blend(cur_quad);
        g.call(GL_BEGIN, &[QUADS]);
        let w = g.words::<QUAD_WORDS>(cur_quad);
        g.corners_rgba_uv(&w, &QUAD_2310);
        sim::perf_hit!("untextured quads B");
        cur_quad = w[QUAD_NEXT];
        g.mem.set_u32(CUR_QUAD, cur_quad);
        g.call(GL_END, &[]);
    }
    g.call(GL_END, &[]);

    let mut cur_triangle = head(g.mem, 0, TRIS_B);
    g.mem.set_u32(CUR_TRIANGLE, cur_triangle);
    g.call(GL_BEGIN, &[TRIANGLES]);
    while cur_triangle != 0 {
        g.node_blend(cur_triangle);
        g.call(GL_BEGIN, &[TRIANGLES]);
        let w = g.words::<TRI_WORDS>(cur_triangle);
        g.corners_rgba_uv(&w, &TRI_012);
        sim::perf_hit!("untextured triangles B");
        cur_triangle = w[TRI_NEXT];
        g.mem.set_u32(CUR_TRIANGLE, cur_triangle);
        g.call(GL_END, &[]);
    }
    g.call(GL_END, &[]);

    // translucent primitives: the layer-1 B textures (pass 0) and the deferred layer-1 A textures (pass 1), one depth-keyed
    // record each; no GL calls until the sorted list is written back
    g.mem.set_i32(SORT_COUNT, 0);
    let mut records = SortRecords::default();
    for &id in &ids_b[1] {
        g.mem.set_u32(CUR_TRIANGLE, head(g.mem, id, TRIS_B));
        loop {
            let node = g.mem.u32(CUR_TRIANGLE);
            if node == 0 { break; }
            records.add(g.mem, 0, KIND_TRIANGLE, id, node);
            g.mem.set_u32(CUR_TRIANGLE, g.mem.u32(node.wrapping_add(4 * TRI_NEXT as u32)));
        }
        g.mem.set_u32(CUR_TRIANGLE, 0);
        let mut node = head(g.mem, id, QUADS_B);
        while node != 0 {
            records.add(g.mem, 0, KIND_QUAD, id, node);
            node = g.mem.u32(node.wrapping_add(4 * QUAD_NEXT as u32));
        }
        g.mem.set_u32(CUR_QUAD, 0);
    }
    for &id in &deferred {
        let mut node = head(g.mem, id, TRIS_A);
        while node != 0 {
            records.add(g.mem, 1, KIND_TRIANGLE, id, node);
            node = g.mem.u32(node.wrapping_add(4 * TRI_NEXT as u32));
        }
        g.mem.set_u32(CUR_TRIANGLE, 0);
        let mut node = head(g.mem, id, QUADS_A);
        while node != 0 {
            records.add(g.mem, 1, KIND_QUAD, id, node);
            node = g.mem.u32(node.wrapping_add(4 * QUAD_NEXT as u32));
        }
        g.mem.set_u32(CUR_QUAD, 0);
    }
    records.sort_and_store(g.mem);

    g.call(GL_ENABLE, &[TEXTURE_2D]);
    if g.mem.i32(ALPHA_IN_SORT) == 0 {
        g.call(GL_DISABLE, &[ALPHA_TEST]);
    } else {
        g.call(GL_ENABLE, &[ALPHA_TEST]);
    }

    // the depth-sorted translucent primitives, one begin/end each
    let mut i = 0u32;
    while (i as i32) < g.mem.i32(SORT_COUNT) {
        let rec = g.mem.u32(SORT_LIST + 4 * i);
        let id = g.mem.u32(rec + 0xc);
        let kind = g.mem.u32(rec + 4);
        let node = g.mem.u32(rec + 0x10);
        g.call(GL_BIND_TEXTURE, &[TEXTURE_2D, id]);
        match kind {
            KIND_TRIANGLE => {
                g.call(GL_BEGIN, &[TRIANGLES]);
                g.mem.set_u32(CUR_TRIANGLE, node);
                g.node_blend(node);
                let w = g.words::<TRI_WORDS>(node);
                g.corners_rgba_uv(&w, &TRI_210);
                g.call(GL_END, &[]);
            }
            KIND_QUAD => {
                g.call(GL_BEGIN, &[QUADS]);
                g.mem.set_u32(CUR_QUAD, node);
                g.node_blend(node);
                let w = g.words::<QUAD_WORDS>(node);
                g.corners_rgba_uv(&w, &QUAD_2310);
                g.call(GL_END, &[]);
            }
            _ => sim::perf_hit!("sorted record of another kind"),
        }
        i += 1;
    }

    // layers 2-4, queue B quads, alpha-tested
    g.call(GL_ENABLE, &[ALPHA_TEST]);
    for layer in 2..=4 {
        for &id in &ids_b[layer] {
            g.call(GL_BIND_TEXTURE, &[TEXTURE_2D, id]);
            let quads = head(g.mem, id, QUADS_B);
            if quads != 0 { sim::perf_hit!("layers 2-4 quads"); }
            draw_textured_quads(g, quads);
        }
    }

    g.call(GL_BLEND_FUNC, &[0x302, 0x303]);
}

/// brightness scaling of a texture's A queues (walks with the current-node globals, as the original)
pub(super) fn brighten_queues_a(g: &mut Gl, id: u32) {
    let mut cur_triangle = head(g.mem, id, TRIS_A);
    g.mem.set_u32(CUR_TRIANGLE, cur_triangle);
    while cur_triangle != 0 {
        let mut w = g.words::<TRI_WORDS>(cur_triangle);
        g.brighten(cur_triangle, &mut w, &TRI_LIT);
        cur_triangle = w[TRI_NEXT];
        g.mem.set_u32(CUR_TRIANGLE, cur_triangle);
    }
    g.mem.set_u32(CUR_TRIANGLE, 0);

    let mut cur_quad = head(g.mem, id, QUADS_A);
    g.mem.set_u32(CUR_QUAD, cur_quad);
    while cur_quad != 0 {
        let mut w = g.words::<QUAD_WORDS>(cur_quad);
        g.brighten(cur_quad, &mut w, &QUAD_LIT);
        cur_quad = w[QUAD_NEXT];
        g.mem.set_u32(CUR_QUAD, cur_quad);
    }
    g.mem.set_u32(CUR_QUAD, 0);
}

/// the same for the B queues
pub(super) fn brighten_queues_b(g: &mut Gl, id: u32) {
    let mut cur_triangle = head(g.mem, id, TRIS_B);
    g.mem.set_u32(CUR_TRIANGLE, cur_triangle);
    while cur_triangle != 0 {
        let mut w = g.words::<TRI_WORDS>(cur_triangle);
        g.brighten(cur_triangle, &mut w, &TRI_LIT);
        cur_triangle = w[TRI_NEXT];
        g.mem.set_u32(CUR_TRIANGLE, cur_triangle);
    }
    g.mem.set_u32(CUR_TRIANGLE, 0);

    let mut cur_quad = head(g.mem, id, QUADS_B);
    g.mem.set_u32(CUR_QUAD, cur_quad);
    while cur_quad != 0 {
        let mut w = g.words::<QUAD_WORDS>(cur_quad);
        g.brighten(cur_quad, &mut w, &QUAD_LIT);
        cur_quad = w[QUAD_NEXT];
        g.mem.set_u32(CUR_QUAD, cur_quad);
    }
    g.mem.set_u32(CUR_QUAD, 0);
}

/// a textured triangle queue: an outer begin/end around one begin/end per triangle (the original's nesting)
fn draw_textured_tris(g: &mut Gl, first: u32) {
    g.mem.set_u32(CUR_TRIANGLE, first);
    if first != 0 {
        g.call(GL_BEGIN, &[TRIANGLES]);
        let mut cur_triangle = first;
        while cur_triangle != 0 {
            g.node_blend(cur_triangle);
            g.call(GL_BEGIN, &[TRIANGLES]);
            let w = g.words::<TRI_WORDS>(cur_triangle);
            g.corners_rgba_uv(&w, &TRI_210);
            cur_triangle = w[TRI_NEXT];
            g.mem.set_u32(CUR_TRIANGLE, cur_triangle);
            g.call(GL_END, &[]);
        }
        g.call(GL_END, &[]);
    }
}

fn draw_textured_quads(g: &mut Gl, first: u32) {
    g.mem.set_u32(CUR_QUAD, first);
    if first != 0 {
        g.call(GL_BEGIN, &[QUADS]);
        let mut cur_quad = first;
        while cur_quad != 0 {
            g.node_blend(cur_quad);
            g.call(GL_BEGIN, &[QUADS]);
            let w = g.words::<QUAD_WORDS>(cur_quad);
            g.corners_rgba_uv(&w, &QUAD_2310);
            cur_quad = w[QUAD_NEXT];
            g.mem.set_u32(CUR_QUAD, cur_quad);
            g.call(GL_END, &[]);
        }
        g.call(GL_END, &[]);
    }
}

/// Empties the queues for the next frame: every texture's heads, the queued flag, both layer tables (words, then the
/// remaining bytes) and the vertex pool marks.
fn reset_queues(m: &mut Mem, n: i32) {
    if n > -1 {
        for t in 0..=n as u32 {
            let base = QUEUE_HEADS + 16 * t;
            m.set_u32(base, 0);
            m.set_u32(base + 4, 0);
            m.set_u32(base + 8, 0);
            m.set_u32(base + 12, 0);
        }
    }
    let bytes = (n * 2 + 2) as u32;
    m.set_i32(QUEUED, 0);
    let words = bytes / 4;
    for i in 0..words {
        m.set_u32(LAYER_OF_A + 4 * i, 0);
    }
    m.set_i32(POOL_FILL, 0);
    m.set_i32(POOL_MARK, 0);
    let remaining = bytes % 4;
    for i in 0..remaining {
        m.set_u8(LAYER_OF_A + 4 * words + i, 0);
    }
    for i in 0..words {
        m.set_u32(LAYER_OF_B + 4 * i, 0);
    }
    for i in 0..remaining {
        m.set_u8(LAYER_OF_B + 4 * words + i, 0);
    }
}

/// queue offsets inside a texture's 16-byte head block
pub(super) const TRIS_A: u32 = 0;
pub(super) const QUADS_A: u32 = 4;
pub(super) const TRIS_B: u32 = 8;
pub(super) const QUADS_B: u32 = 0xc;
pub(super) const KIND_TRIANGLE: u32 = 0;
pub(super) const KIND_QUAD: u32 = 2;

pub(super) fn head(m: &Mem, id: u32, queue: u32) -> u32 { m.u32(QUEUE_HEADS + 16 * id + queue) }
pub(super) fn layer_of(m: &Mem, table: u32, id: u32) -> usize { m.u16(table + 2 * id) as usize }
pub(super) fn brighten_on(m: &Mem) -> bool { m.u8(BRIGHTEN) as i8 != 0 }
/// a vertex's depth (z at +8 of the vertex the node points to), widened as the original sums it
fn depth(m: &Mem, node: u32, corner: u32) -> f64 { m.f32(m.u32(node.wrapping_add(4 * corner)).wrapping_add(8)) as f64 }

/// The translucent pass's records: written to game memory as they are made, sorted afterwards on a Rust copy.
#[derive(Default)]
struct SortRecords { list: Vec<(u32, f32)> }
impl SortRecords {
    /// one record: pass, kind, depth key (the corners' mean depth), texture id, node; its pointer appended to the list
    fn add(&mut self, m: &mut Mem, pass: u32, kind: u32, id: u32, node: u32) {
        let key = if kind == KIND_QUAD {
            let s = (depth(m, node, 0) + depth(m, node, 1)) + depth(m, node, 2);
            ((depth(m, node, 3) + s) * (m.f32(QUARTER) as f64)) as f32
        } else {
            let s = depth(m, node, 0) + depth(m, node, 1);
            ((depth(m, node, 2) + s) * (m.f32(THIRD) as f64)) as f32
        };
        if pass == 0 { sim::perf_hit!("sort record pass 0"); } else { sim::perf_hit!("sort record pass 1"); }
        let k = self.list.len() as u32;
        let rec = SORT_RECORDS + 20 * k;
        m.set_u32(rec, pass);
        m.set_u32(rec + 4, kind);
        m.set_f32(rec + 8, key);
        m.set_u32(rec + 0xc, id);
        m.set_u32(rec + 0x10, node);
        m.set_u32(SORT_LIST + 4 * k, rec);
        m.set_u32(SORT_COUNT, k + 1);
        self.list.push((rec, key));
    }
    /// the original's exchange sort (nearest first; an unordered key never moves), then the list written back once
    fn sort_and_store(mut self, m: &mut Mem) {
        let len = self.list.len();
        if len < 2 { return; }
        for i in 0..len - 1 {
            for j in i + 1..len {
                if crate::gen::c_fcmp(self.list[j].1 as f64, self.list[i].1 as f64, 0, false) { sim::perf_hit!("sort swap"); self.list.swap(i, j); }
            }
        }
        for (i, &(rec, _)) in self.list.iter().enumerate() { m.set_u32(SORT_LIST + 4 * i as u32, rec); }
    }
}

#[cfg(test)]
mod tests {
    /// the replacement against the original on the captured cases (run with --features render/gen-only,sim/gen-only)
    #[test]
    fn eq_f_004124b0() {
        let n = sim::perf::harness::check(0x4124b0, |r: u32| r as u64,
            |m, s, o, _a| crate::gen::generated::f_004124b0(m, s, o),
            |m, s, o, _a| super::new_body(m, s, o));
        eprintln!("eq_f_004124b0: {n} cases");
        eprintln!("{}", sim::perf::cov::report("f_004124b0.rs", include_str!("f_004124b0.rs")));
    }
}

/// Variants of the captured cases that reach the branches the replays do not (brightness on, untextured queues, the
/// guard): both versions run on the same changed state with a logging host; return, call log and memory must match.
#[cfg(test)]
mod variant_tests {
    use sim::mem::Mem;
    use sim::perf::harness::{Case, State};

    /// the original's frame size: its dead stack below the exit SP
    const ORIGINAL_FRAME: u32 = 0x232d0;
    type Call = (u8, u32, Vec<u32>);

    struct LogOut { calls: Vec<Call> }
    impl sim::pass::Outside for LogOut {
        fn carried_released(&mut self, _: &mut Mem, _: u32) {}
        fn stop_voices(&mut self, _: &mut Mem, _: u32) {}
        fn after_remove(&mut self, _: &mut Mem, _: u32) {}
    }
    impl sim::phase_b::OutsideB for LogOut {
        fn handler_missing(&mut self, _: &mut Mem, _: u16, _: u32) {}
        fn anim_start(&mut self, _: &mut Mem, _: u32, _: u32, _: u32, _: u32, _: u32) {}
        fn cond_missing(&mut self, _: &mut Mem, _: u8, _: u32, _: u32) -> u32 { 0 }
        fn act_missing(&mut self, _: &mut Mem, _: u8, _: u32, _: u32) {}
        fn player_cam(&mut self, _: &mut Mem, _: i32, _: i32, _: i32) {}
        fn indirect(&mut self, _: &mut Mem, ptr: u32, args: &[u32]) -> u32 { self.calls.push((0, ptr, args.to_vec())); 0 }
        fn node_blend(&mut self, _: &mut Mem, node: i32) { self.calls.push((1, node as u32, vec![])); }
    }

    fn run(case: &Case, change: &dyn Fn(&mut Mem), new: bool) -> (u32, Vec<Call>, State) {
        let mut m = State::put(&case.before);
        change(&mut m);
        let mut o = LogOut { calls: vec![] };
        let s = sim::Sim {};
        let r = if new { super::new_body(&mut m, &s, &mut o) } else { crate::gen::generated::f_004124b0(&mut m, &s, &mut o) };
        (r, o.calls, State::grab(&m))
    }

    fn same(a: &State, b: &State) -> Result<(), String> {
        if a.mem.regions().len() != b.mem.regions().len() { return Err("region count".into()); }
        let (lo, hi) = (a.sp.min(b.sp).wrapping_sub(ORIGINAL_FRAME), a.sp.min(b.sp));
        for ((base_a, pages_a), (base_b, pages_b)) in a.mem.regions().iter().zip(b.mem.regions()) {
            if base_a != base_b { return Err(format!("region base {base_a:08x} vs {base_b:08x}")); }
            let (x, y) = (pages_a.to_vec(), pages_b.to_vec());
            if x.len() != y.len() { return Err(format!("region {base_a:08x} length")); }
            for (j, (p, q)) in x.iter().zip(&y).enumerate() {
                let addr = base_a.wrapping_add(j as u32);
                if p != q && !(lo <= addr && addr < hi) { return Err(format!("{addr:08x}: {p:02x} vs {q:02x}")); }
            }
        }
        if a.sp != b.sp { return Err(format!("sp {:08x} vs {:08x}", a.sp, b.sp)); }
        if a.calls != b.calls { return Err("CALLS".into()); }
        if a.part_kinds != b.part_kinds { return Err("part kinds".into()); }
        Ok(())
    }

    /// each untextured head takes the first texture's non-empty queue of the same kind
    fn untextured(m: &mut Mem) {
        let n = m.i32(0x4b1c90).max(0) as u32;
        for k in 0..4u32 {
            if let Some(t) = (1..=n).find(|&t| m.u32(0x4e7dc0 + 16 * t + 4 * k) != 0) {
                let v = m.u32(0x4e7dc0 + 16 * t + 4 * k);
                m.set_u32(0x4e7dc0 + 4 * k, v);
            }
        }
    }

    #[test]
    fn variants_f_004124b0() {
        if !cfg!(feature = "gen-only") { return; }
        let mut paths: Vec<_> = std::fs::read_dir(sim::perf::harness::case_dir(0x4124b0)).map(|d| d.flatten().map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "case")).collect()).unwrap_or_default();
        paths.sort();
        // spread over the captures: every second case, at most 25
        let paths: Vec<_> = paths.into_iter().step_by(2).take(25).collect();
        let variants: Vec<(&str, Box<dyn Fn(&mut Mem)>)> = vec![
            ("brightness", Box::new(|m: &mut Mem| m.set_u8(0x4b3232, 1))),
            ("untextured", Box::new(untextured)),
            ("both", Box::new(|m: &mut Mem| { m.set_u8(0x4b3232, 1); untextured(m); })),
            ("guard", Box::new(|m: &mut Mem| if m.i32(0x4b1c90) >= 1 { m.set_u16(0x622602, 9) })),
        ];
        let mut count = 0;
        for path in &paths {
            let case = Case::load(path).unwrap();
            for (name, change) in &variants {
                let (ra, ca, sa) = run(&case, change.as_ref(), false);
                let (rb, cb, sb) = run(&case, change.as_ref(), true);
                assert_eq!(ra, rb, "{} {name}: return", path.display());
                if let Some(i) = (0..ca.len().max(cb.len())).find(|&i| ca.get(i) != cb.get(i)) {
                    panic!("{} {name}: call {i} of {}/{}: {:x?} vs {:x?}", path.display(), ca.len(), cb.len(), ca.get(i), cb.get(i));
                }
                if let Err(e) = same(&sa, &sb) { panic!("{} {name}: memory {e}", path.display()); }
                count += 1;
            }
        }
        eprintln!("variants_f_004124b0: {count} (case, variant) runs");
        eprintln!("{} (with eq)", sim::perf::cov::report("f_004124b0.rs", include_str!("f_004124b0.rs")));
        assert!(paths.is_empty() || count > 0);
    }
}
