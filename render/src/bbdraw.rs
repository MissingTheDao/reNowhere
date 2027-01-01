//! BBLIT-Remaster's GPU passes (render.c gpu_pass 3090-3191, render_common 3870-3990, sky_copy 3625-3665, haze_setup
//! 3666-3754; MIT, InLineR495) on a retro-wgpu program (render/src/bbvs.wgsl): the pair's buffers (crate::bbgpu::Upload)
//! once per pair, then per frame the lists in BBLIT's order with the uniform t. GPU blend step 3, chunk 3 (BBGPU=1).
//! GL -> wgpu: viewports from GL's bottom-left origin to top-left, polygon offset as retro-gl11 maps it (factor -> slope,
//! units -> constant), the clear before list 0 / after the sky as BBLIT.

use crate::bbgpu::{BbCfg, GpuCmd, Upload, NLIST};
use crate::bbsnap::{Snapshot, CAP_ALPHA, CAP_BLEND, CAP_DEPTH, CAP_TEXTURE};
use retro_wgpu as rw;
use rw::wgpu;

const ALPHA_MAX: f64 = 1.3;
const FADE_TICKS: f32 = 8.0;
const BLOCK: usize = 224;

/// the GL factor / compare enums to retro-wgpu's
fn factor(v: u32) -> rw::BlendFactor {
    use rw::BlendFactor as F;
    match v { 0 => F::Zero, 1 => F::One, 0x300 => F::Src, 0x301 => F::OneMinusSrc, 0x302 => F::SrcAlpha, 0x303 => F::OneMinusSrcAlpha,
              0x304 => F::DstAlpha, 0x305 => F::OneMinusDstAlpha, 0x306 => F::Dst, 0x307 => F::OneMinusDst, _ => F::One }
}
fn compare(f: u32) -> rw::CompareFunction {
    use rw::CompareFunction as C;
    match f { 0x200 => C::Never, 0x201 => C::Less, 0x202 => C::Equal, 0x203 => C::LessEqual, 0x204 => C::Greater, 0x205 => C::NotEqual, 0x206 => C::GreaterEqual, _ => C::Always }
}

/// the 76-byte vertex (bbvs.wgsl's VIn on retro-wgpu's semantic locations)
pub fn layout() -> rw::VertexLayout {
    use rw::{AttrFormat as A, Semantic as S};
    rw::VertexLayout::packed(&[(S::Position, A::F32x3), (S::Normal, A::F32x3), (S::Color, A::Unorm8x4), (S::TexCoord(0), A::F32x4),
                               (S::TexCoord(1), A::Unorm8x4), (S::TexCoord(2), A::F32x4), (S::TexCoord(3), A::F32x2), (S::BlendWeights, A::Unorm8x4)])
}

fn vertex_bytes(up: &Upload) -> Vec<u8> {
    let mut b = Vec::with_capacity(up.verts.len() * 76);
    for g in &up.verts {
        for f in g.pa.iter().chain(g.pb.iter()) { b.extend_from_slice(&f.to_le_bytes()); }
        b.extend_from_slice(&g.ca.to_le_bytes());
        for f in &g.uv { b.extend_from_slice(&f.to_le_bytes()); }
        b.extend_from_slice(&g.cb.to_le_bytes());
        for f in [g.sz[0], g.sz[1], g.fade, 0.0] { b.extend_from_slice(&f.to_le_bytes()); }
        for f in &g.hw { b.extend_from_slice(&f.to_le_bytes()); }
        b.extend_from_slice(&g.flags);
    }
    b
}

/// the per-draw block (bbvs.wgsl BbUniforms), filled per command
#[derive(Clone, Copy, Default)]
struct Block {
    alpha: f32, xs_world: f32, xs_bb: f32, fadek: f32, szk: f32, fogs: i32, bgpass: i32,
    /// depth as the original (Feature::GroundDepth): world depth linear in view distance; 0 = BBLIT's perspective depth
    gdepth: i32,
    tex: i32, flat_: i32, afunc: i32, abr: i32, fadd: i32, stp: i32, centroid: i32, clampuv: i32,
    light: f32, akill: f32, aref: f32, gain: f32, fog_d: f32, fog_s: f32, hz: f32, hz_top: f32,
    hz_thick: f32, hz_near: f32, hz_far: f32, hz_max: f32, hz_a0: f32, hz_a1: f32, fbh: f32,
    ci: [[f32; 4]; 3], vp: [f32; 4], scr: [f32; 4], hz_col: [f32; 4],
}
impl Block {
    fn bytes(&self) -> [u8; BLOCK] {
        let mut b = [0u8; BLOCK];
        let mut o = 0;
        let mut f = |v: f32, b: &mut [u8; BLOCK]| { b[o..o + 4].copy_from_slice(&v.to_le_bytes()); o += 4; };
        for v in [self.alpha, self.xs_world, self.xs_bb, self.fadek, self.szk] { f(v, &mut b); }
        for v in [self.fogs, self.bgpass, self.gdepth] { f(f32::from_bits(v as u32), &mut b); }
        for v in [self.tex, self.flat_, self.afunc, self.abr, self.fadd, self.stp, self.centroid, self.clampuv] { f(f32::from_bits(v as u32), &mut b); }
        for v in [self.light, self.akill, self.aref, self.gain, self.fog_d, self.fog_s, self.hz, self.hz_top,
                  self.hz_thick, self.hz_near, self.hz_far, self.hz_max, self.hz_a0, self.hz_a1, self.fbh, 0.0] { f(v, &mut b); }
        for c in self.ci { for v in c { f(v, &mut b); } }
        for v in self.vp.iter().chain(self.scr.iter()).chain(self.hz_col.iter()) { f(*v, &mut b); }
        b
    }
}

/// the frame's fixed inputs
pub struct FrameIn<'a> {
    pub a: Option<&'a Snapshot>,
    pub b: &'a Snapshot,
    pub up: &'a Upload,
    pub alpha: f64,
    pub cfg: &'a BbCfg,
    /// GL name -> texture (retro-gl11's map; a variant's unconverted copy under crate::glhost::RAW_TEX | name)
    pub tex: &'a dyn Fn(u32) -> Option<rw::TextureId>,
    /// the window (scene target) size
    pub size: (u32, u32),
    /// haze strength of this level (crate::haze::strength), its top (BBLIT's smoothed layer top) and colour
    pub haze: f32,
    pub hz_top: f32,
    pub hz_col: [f32; 3],
}

#[derive(Default)]
pub struct BbDraw {
    program: Option<rw::ProgramId>,
    vbuf: Option<rw::BufferId>,
    ibuf: Option<rw::BufferId>,
    logo: Option<Logo>,
    sky: Option<(rw::TextureId, (u32, u32))>,
    /// the sky copy's levels 1..6 (BBLIT's mips of it)
    mips: Vec<(rw::TextureId, (u32, u32))>,
    /// level_gen of the snapshot whose frame made the copy last; None = the last frame made none
    copy_gen: Option<u32>,
    /// the haze row's asynchronous reads (horizon_mean)
    hz_ring: Vec<HzSlot>,
    hz_seq: u64,
}

/// one mappable buffer of the haze row read: state 0 free, 1 mapping, 2 mapped (ready), 3 failed
struct HzSlot { buf: wgpu::Buffer, state: std::sync::Arc<std::sync::atomic::AtomicU8>, gen: u32, seq: u64, w: u32 }

/// Where the world is drawn in a picture of this size (a GL viewport), and how much wider its x has to be, for faces and for billboards.
fn world_view(b: &Snapshot, size: (u32, u32)) -> ([i32; 4], f64, f64) {
    let (cw, ch) = (size.0 as i32, size.1 as i32);
    let (mut vh, mut vw) = (ch, ch * 4 / 3);
    if vw > cw { vw = cw; vh = cw * 3 / 4; }
    let fcull = if b.fcull > 0.0 { b.fcull } else { 1.0 };
    if fcull >= 1.0 { return ([(cw - vw) / 2, (ch - vh) / 2, vw, vh], 1.0, 1.0); }
    let hud_k = vw as f64 / cw as f64;
    // BBLIT's NDC are those of the engine's 4:3 ortho; ours has a wide ortho (the engine's view widened for Hor+), so the
    // same engine x is k_ortho times smaller in NDC: BBLIT's x scales times k_ortho give the same picture
    let k_ortho = b.prims.iter().find(|p| crate::bbgpu::is_world(&b.verts[p.first as usize]))
        .map(|p| { let o = &b.states[p.state as usize].ortho; (o[1] - o[0]) / ((o[3] - o[2]) * 4.0 / 3.0) }).filter(|k| *k > 0.0).unwrap_or(1.0);
    ([0, (ch - vh) / 2, cw, vh], hud_k * k_ortho / fcull, hud_k * k_ortho)
}

/// The title's logo is put on whole pixels; returned is the size its picture must have (None: no logo of ours in this picture).
/// While it moves it stays where it is.
pub fn logo_on_pixels(b: &Snapshot, up: &mut Upload, size: (u32, u32)) -> Option<(u32, u32)> {
    let (vp, xs, _) = world_view(b, size);
    let all: Vec<usize> = b.prims.iter().filter(|p| { let st = &b.states[p.state as usize]; st.caps & CAP_TEXTURE != 0 && crate::glhost::is_logo_tex(st.tex) && crate::bbgpu::is_world(&b.verts[p.first as usize]) })
        .flat_map(|p| p.first as usize..p.first as usize + p.nverts as usize).collect();
    // the shader's place of a face: both of its factors for the depth cancel each other out
    let pixel = |n: &[f32; 3]| [(n[0] as f64 * xs + 1.0) * 0.5 * vp[2] as f64, (n[1] as f64 + 1.0) * 0.5 * vp[3] as f64];
    let corners: Vec<_> = all.iter().map(|&i| (pixel(&up.verts[i].pb), [up.verts[i].uv[0], up.verts[i].uv[1]])).collect();
    let place = crate::titlelogo::Place::of(&corners)?;
    let moves = all.iter().any(|&i| { let (a, b) = (pixel(&up.verts[i].pa), pixel(&up.verts[i].pb)); (a[0] - b[0]).abs() > 0.05 || (a[1] - b[1]).abs() > 0.05 });
    if !moves {
        for &i in &all {
            let g = &mut up.verts[i];
            let Some(at) = place.on_pixels([g.uv[0], g.uv[1]]) else { break };
            let n = [((at[0] * 2.0 / vp[2] as f64 - 1.0) / xs) as f32, (at[1] * 2.0 / vp[3] as f64 - 1.0) as f32];
            (g.pa[0], g.pa[1], g.pb[0], g.pb[1]) = (n[0], n[1], n[0], n[1]);
        }
    }
    Some(place.size())
}

/// SHRINKLOG=1 (diagnostics): every texture of this picture that is drawn at less than 0.7 of its size, once per size: the card leaves points out then
pub fn shrink_log(b: &Snapshot, up: &Upload, size: (u32, u32), texture_size: &dyn Fn(u32) -> Option<(u32, u32)>) {
    thread_local! { static SEEN: std::cell::RefCell<std::collections::HashSet<(u32, u32, u32)>> = Default::default(); }
    let (vp, xs, _) = world_view(b, size);
    let mut least = std::collections::BTreeMap::<u32, (f64, f64, (u32, u32))>::new();
    for p in &b.prims {
        let st = &b.states[p.state as usize];
        if st.caps & CAP_TEXTURE == 0 { continue; }
        let Some((w, h)) = texture_size(st.tex) else { continue };
        let x = if crate::bbgpu::is_world(&b.verts[p.first as usize]) { xs * vp[2] as f64 } else { (size.1 * 4 / 3).min(size.0) as f64 };
        let at = |k: usize| { let g = &up.verts[p.first as usize + k % p.nverts as usize]; ([g.pb[0] as f64 * 0.5 * x, g.pb[1] as f64 * 0.5 * vp[3] as f64], [g.uv[0] as f64 * w as f64, g.uv[1] as f64 * h as f64]) };
        for k in 0..p.nverts as usize {
            let ((a, ta), (b, tb)) = (at(k), at(k + 1));
            let (pixels, points) = ((a[0] - b[0]).hypot(a[1] - b[1]), (ta[0] - tb[0]).hypot(ta[1] - tb[1]));
            if points < 4.0 || pixels < 4.0 { continue; }
            if pixels / points < least.get(&st.tex).map_or(0.7, |l| l.0) { least.insert(st.tex, (pixels / points, pixels, (w, h))); }
        }
    }
    for (t, (part, pixels, (w, h))) in least {
        if SEEN.with(|s| s.borrow_mut().insert((t, size.1, (part * 20.0) as u32))) { eprintln!("[shrink] {}x{} level {:?} tex {t} {w}x{h} at {part:.2}, {pixels:.0} pixels{}", size.0, size.1, b.level, if crate::glhost::is_logo_tex(t) { " (logo: made for its size)" } else { "" }); }
    }
}

/// The title's logo as it is on the card: for which size, and from which picture.
struct Logo { texture: rw::TextureId, size: (u32, u32), from: std::sync::Arc<crate::titlelogo::Master> }

impl BbDraw {
    /// The picture of the logo in this size. It is made only when the size or the language is another one.
    pub fn logo_for(&mut self, gpu: &rw::Gpu, r: &mut rw::Renderer, size: Option<(u32, u32)>) {
        let (Some(size), Some(from)) = (size, crate::titlelogo::master()) else {
            if let Some(old) = self.logo.take() { r.destroy_texture(old.texture); }
            return;
        };
        if self.logo.as_ref().is_some_and(|l| l.size == size && std::sync::Arc::ptr_eq(&l.from, &from)) { return; }
        let picture = crate::titlelogo::shrunk(&from, size);
        match r.upload_texture(gpu, size.0, size.1, rw::TexFormat::Rgba8, &[&picture], None, false) {
            Ok(texture) => {
                eprintln!("[titlelogo] on the screen {} x {}", size.0, size.1);
                if let Some(old) = self.logo.replace(Logo { texture, size, from }) { r.destroy_texture(old.texture); }
            }
            Err(e) => eprintln!("[titlelogo] {} x {}: {e}", size.0, size.1),
        }
    }

    /// once per pair: the buffers (BBLIT gpu_upload's BufferData)
    pub fn upload(&mut self, gpu: &rw::Gpu, r: &mut rw::Renderer, up: &Upload) {
        if self.program.is_none() {
            let desc = rw::ProgramDesc { label: "bblit", wgsl: include_str!("bbvs.wgsl"), vertex_entry: "vs_bb", fragment_entry: "fs_bb",
                                         layout: layout(), block_size: BLOCK as u32, stages: 2, instance_block_size: 0 };
            match r.create_program(gpu, &desc) { Ok(p) => self.program = Some(p), Err(e) => { eprintln!("[bbgpu] program: {e}"); return; } }
        }
        if let Some(b) = self.vbuf.take() { r.destroy_buffer(b); }
        if let Some(b) = self.ibuf.take() { r.destroy_buffer(b); }
        if up.verts.is_empty() || up.idx.is_empty() { return; }
        self.vbuf = Some(r.create_vertex_buffer(gpu, &vertex_bytes(up)));
        self.ibuf = Some(r.create_index_buffer32(gpu, &up.idx));
    }

    /// BBLIT render_common's GPU part for one presented frame
    pub fn frame(&mut self, gpu: &rw::Gpu, r: &mut rw::Renderer, fi: &FrameIn) {
        self.copy_gen = None;
        let (Some(prog), Some(vb), Some(ib)) = (self.program, self.vbuf, self.ibuf) else { return };
        let (cw, ch) = (fi.size.0 as i32, fi.size.1 as i32);
        r.clear(Some([0.0, 0.0, 0.0, 1.0]), Some(1.0), Some(0));
        // 4:3 at the window's full height; the world with Hor+ over the whole window, the screen in the 4:3 centre
        let (mut vh, mut vw) = (ch, ch * 4 / 3);
        if vw > cw { vw = cw; vh = cw * 3 / 4; }
        let vp43 = [(cw - vw) / 2, (ch - vh) / 2, vw, vh];
        let vpwide = [0, (ch - vh) / 2, cw, vh];
        let fcull = if fi.b.fcull > 0.0 { fi.b.fcull } else { 1.0 };
        // SNAPSUM=<build> (diagnostics): that build's primitives per tag and the world objects with their primitive counts
        // TAGSAT=<build>,... (diagnostics): primitives per BBLIT tag at those builds (BBLIT TAGS comparison)
        if let Ok(v) = sim::env_var!("TAGSAT") { if v.split(',').any(|x| x.parse::<u32>().ok() == Some(fi.b.build)) {
            thread_local! { static SEEN: std::cell::RefCell<std::collections::HashSet<u32>> = Default::default(); }
            if SEEN.with(|q| q.borrow_mut().insert(fi.b.build)) {
                let mut tc = [0u32; 16]; for p in &fi.b.prims { tc[(fi.b.verts[p.first as usize].tag & 15) as usize] += 1; }
                eprintln!("TAGS b{} n{} t1 {} t2 {} t3 {} t4 {} t5 {} t6 {} t7 {} t8 {} t9 {} t10 {} t15 {}", fi.b.build, fi.b.prims.len(), tc[1], tc[2], tc[3], tc[4], tc[5], tc[6], tc[7], tc[8], tc[9], tc[10], tc[15]);
            } } }
        thread_local! { static FIRST: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) }; }
        if fi.b.level.is_some_and(|l| l > 2) && FIRST.with(|f| f.get()).is_none() { FIRST.with(|f| f.set(Some(fi.b.build))); }
        if let Some(bn) = sim::env_var!("SNAPSUM").ok().and_then(|v| v.parse::<u32>().ok()) { if FIRST.with(|f| f.get()).is_some_and(|f0| fi.b.build == f0 + bn) { let bn = fi.b.build;
            thread_local! { static DONE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
            if !DONE.with(|d| d.replace(true)) {
                let mut tags = std::collections::BTreeMap::<u8, u32>::new(); let mut objs = std::collections::BTreeMap::<u32, u32>::new();
                for p in &fi.b.prims { let v = fi.b.verts[p.first as usize]; *tags.entry(v.tag).or_default() += 1; if v.tag == 1 { *objs.entry(v.obj).or_default() += 1; } }
                eprintln!("[snapsum] build {bn} tags {tags:?}");
                eprintln!("[snapsum] block objs {}", objs.iter().map(|(o, n)| format!("{o:x}:{n}")).collect::<Vec<_>>().join(" "));
                use std::hash::{Hash, Hasher};
                let h = |f: &dyn Fn(&mut std::collections::hash_map::DefaultHasher)| { let mut x = std::collections::hash_map::DefaultHasher::new(); f(&mut x); x.finish() };
                let hv = h(&|x| for v in &fi.b.verts { (v.x.to_bits(), v.y.to_bits(), v.z.to_bits(), v.u.to_bits(), v.v.to_bits(), v.rgba, v.obj, v.local, v.tag, v.fl).hash(x); });
                let hp = h(&|x| for p in &fi.b.prims { (p.first, p.state, p.nverts).hash(x); });
                eprintln!("[snapsum] verts {} {hv:x} prims {} {hp:x} states {}", fi.b.verts.len(), fi.b.prims.len(), fi.b.states.len());
                for (k, st) in fi.b.states.iter().enumerate() { eprintln!("[snapsum] state {k} caps {:#x} tex {} blend {:#x}/{:#x} a {:#x} {} d {:#x} shade {:#x} ortho {:?}", st.caps, st.tex, st.bsrc, st.bdst, st.afunc, st.aref, st.dfunc, st.shade, st.ortho); }
            } } }
        // WORLDV=1 (diagnostics): the first 40 world primitives of every new build (BBLIT WORLDV comparison)
        if sim::env_var!("WORLDV").is_ok() {
            thread_local! { static LB: std::cell::Cell<u32> = const { std::cell::Cell::new(u32::MAX) }; }
            if LB.with(|l| l.replace(fi.b.build)) != fi.b.build {
                for p in fi.b.prims.iter().filter(|p| fi.b.verts[p.first as usize].tag == 1).take(40) {
                    eprintln!("WORLDV b{} fc {fcull:.4} n{}{}", fi.b.build, p.nverts, (0..p.nverts as usize).map(|k| { let v = fi.b.verts[p.first as usize + k]; format!(" {:.1},{:.1},{:.0}", v.x, v.y, v.z) }).collect::<String>());
                }
            }
        }
        let (world_vp, world_xscale, bb_xscale) = world_view(fi.b, fi.size);
        if sim::env_var!("BBGPULOG").is_ok() { thread_local! { static N: std::cell::Cell<u32> = const { std::cell::Cell::new(0) }; } if N.with(|n| { n.set(n.get() + 1); n.get() % 300 == 1 }) {
            let o = fi.b.prims.iter().find(|p| crate::bbgpu::is_world(&fi.b.verts[p.first as usize])).map(|p| fi.b.states[p.state as usize].ortho);
            eprintln!("[bbgpu] fog_d {} level {:?} size {:?} fcull {fcull:.3} xs {world_xscale:.3} vp43 {vp43:?} wide {vpwide:?} world ortho {o:?} cmds {:?}", fi.b.fog_d, fi.b.level, fi.size, fi.up.cmds.iter().map(|c| c.len()).collect::<Vec<_>>());
        } }
        let fog_d = if fi.b.fog_d > 0.0 && fi.cfg.fog != 0 { fi.b.fog_d } else { 0.0 };
        let mut blk = Block {
            gdepth: sim::features::on(sim::features::Feature::GroundDepth) as i32,
            alpha: fi.alpha.clamp(0.0, ALPHA_MAX) as f32, xs_world: world_xscale as f32, xs_bb: bb_xscale as f32,
            fogs: if fog_d > 0.0 { 10 } else { fi.cfg.fog_sharp }, gain: fi.cfg.ps1_gain as f32 / 10.0, stp: fi.cfg.ps1_stp,
            light: crate::lettering::scene_light(fi.b.level, fi.cfg.ps1_light as f32 / 10.0), centroid: fi.cfg.uv_centroid, fadek: 1.0 / FADE_TICKS, szk: 1.0,
            fog_d: 0.0, fog_s: fi.cfg.fog_start as f32 / 100.0, fbh: ch as f32, ..Default::default()
        };
        let stencil_ok = true;
        self.pass(gpu, r, prog, vb, ib, fi, 2, &blk, vp43, vpwide, world_vp, false);
        if fog_d > 0.0 || !fi.up.cmds[2].is_empty() { r.clear(None, Some(1.0), None); }
        let mut sky_ok = false;
        if fog_d > 0.0 {
            // sky_copy: the frame so far (the backdrop) into the sky texture; the fog fades toward it
            sky_ok = self.sky_copy(gpu, r, fi.size);
            if sky_ok { self.copy_gen = Some(fi.b.level_gen); }
            if sky_ok { blk.fog_d = fog_d as f32; }
        }
        // haze_setup (on = fog and the sky copy)
        let hz = if fog_d > 0.0 && sky_ok { fi.haze } else { 0.0 };
        blk.hz = hz;
        if hz > 0.0 {
            if let Some((ci, scr)) = haze_cam(fi, world_xscale) {
                blk.ci = ci; blk.scr = scr;
                let v = gl_vp(world_vp, ch);
                blk.vp = [world_vp[0] as f32, world_vp[1] as f32, world_vp[2] as f32, world_vp[3] as f32];
                let _ = v;
                blk.hz_top = fi.hz_top; blk.hz_thick = 1200.0; blk.hz_near = 1800.0; blk.hz_far = 7500.0; blk.hz_max = 1.0;
                blk.hz_a0 = 0f32.to_radians().sin(); blk.hz_a1 = 5f32.to_radians().sin();
                blk.hz_col = [fi.hz_col[0].max(0.0), fi.hz_col[1], fi.hz_col[2], 0.0];
                // the background: the backdrop copy with the haze below the horizon, no depth, no blend
                let mut bg = blk; bg.bgpass = 1;
                let st = rw::RenderState { depth: rw::DepthState::OFF, ..self.stages(fi, None) };
                r.set_viewport(Some(viewport(world_vp, ch)));
                r.draw_program(gpu, &draw(vb, None, (0, 3), &st), prog, &bg.bytes());
            } else { blk.hz = 0.0; }
        }
        if sim::env_var!("BBGPULOG").is_ok() { thread_local! { static N: std::cell::Cell<u32> = const { std::cell::Cell::new(0) }; } if N.with(|n| { n.set(n.get() + 1); n.get() % 300 == 1 }) {
            eprintln!("[bbgpu] haze in {} -> hz {} sky {} fog_d {} top {} col {:?} cam {}", fi.haze, blk.hz, sky_ok, blk.fog_d, blk.hz_top, blk.hz_col, fi.b.cam8.is_some());
            let ni: Vec<u32> = fi.up.cmds.iter().map(|l| l.iter().map(|c| c.count).sum()).collect();
            eprintln!("[bbgpu] lists idx {:?} sky_verts {} nverts {}", ni, fi.b.verts.iter().filter(|v| v.fl & crate::bbsnap::VF_SKY != 0).count(), fi.b.verts.len());
            let mut sky: Vec<(u32, u8, u32)> = Vec::new();
            for v in fi.b.verts.iter().filter(|v| v.fl & crate::bbsnap::VF_SKY != 0) { match sky.last_mut() { Some(l) if l.0 == v.obj => l.2 += 1, _ => sky.push((v.obj, v.tag, 1)) } }
            eprintln!("[bbgpu] sky {}", sky.iter().map(|(o, t, n)| format!("{o:08x}/t{t}:{n}")).collect::<Vec<_>>().join(" "));
            for p in &fi.b.prims { let v0 = fi.b.verts[p.first as usize]; if v0.fl & crate::bbsnap::VF_SKY == 0 || v0.obj & 0xfff != 0x5b9 { continue; }
                eprintln!("[bbgpu] 5b8 n{}{}", p.nverts, (0..p.nverts as usize).map(|k| { let v = fi.b.verts[p.first as usize + k]; format!(" {:.0},{:.0},{:.0}", v.x, v.y, v.z) }).collect::<String>()); }
        } }
        // stream order: the ghost faces (they only fill gaps behind B's faces) first, without the depth test; the stream
        // covers them. After it they would test against the last-drawn depth, not the nearest, and show through.
        let stream = crate::bbgpu::stream_order(fi.b.level_gen);
        if stream { self.pass(gpu, r, prog, vb, ib, fi, 5, &blk, vp43, vpwide, world_vp, false); }
        self.pass(gpu, r, prog, vb, ib, fi, 3, &blk, vp43, vpwide, world_vp, false);
        if !stream { self.pass(gpu, r, prog, vb, ib, fi, 5, &blk, vp43, vpwide, world_vp, false); }
        self.pass(gpu, r, prog, vb, ib, fi, 4, &blk, vp43, vpwide, world_vp, false);
        // shadows on actors: list 1's opaque pixels mark the stencil, list 4 again there with a small pull and depth test
        let late = stencil_ok && !fi.up.cmds[4].is_empty() && fi.cfg.shadow_act > 0;
        self.pass(gpu, r, prog, vb, ib, fi, 1, &blk, vp43, vpwide, world_vp, late);
        if late {
            let mut lb = blk; lb.szk = fi.cfg.shadow_act as f32 / 100.0;
            self.pass_stencil(gpu, r, prog, vb, ib, fi, &lb, world_vp);
        }
        blk.fog_d = 0.0;
        r.clear(None, Some(1.0), None);
        self.pass(gpu, r, prog, vb, ib, fi, 0, &blk, vp43, vpwide, world_vp, false);
    }

    fn stages(&self, fi: &FrameIn, tex: Option<rw::TextureId>) -> rw::RenderState {
        let mut st = rw::RenderState::default();
        st.stages[0] = rw::Stage { texture: tex, sampler: rw::Sampler::BILINEAR_WRAP, ..rw::Stage::OFF };
        st.stages[1] = rw::Stage { texture: self.sky.map(|s| s.0), sampler: rw::Sampler::POINT_CLAMP, ..rw::Stage::OFF };
        let _ = fi;
        st
    }

    /// BBLIT gpu_pass: the list's commands with their GL state; `mark` = list 1 marks the stencil under opaque draws
    #[allow(clippy::too_many_arguments)]
    fn pass(&self, gpu: &rw::Gpu, r: &mut rw::Renderer, prog: rw::ProgramId, vb: rw::BufferId, ib: rw::BufferId, fi: &FrameIn, list: usize,
            blk: &Block, vp43: [i32; 4], vpwide: [i32; 4], world_vp: [i32; 4], mark: bool) {
        let world = list != 0;
        let s = if list == 5 { match fi.a { Some(a) => a, None => return } } else { fi.b };
        let ch = fi.size.1 as i32;
        if world { r.set_viewport(Some(viewport(world_vp, ch))); }
        let mut wide_now = -1;
        let layers = (list == 3 || list == 1) && crate::bblayers::enabled_in(fi.b.level_gen);
        for c in &fi.up.cmds[list] {
            let st = &s.states[c.state as usize];
            let abr = c.abr as i32;   // ps1_blend 1
            if !world && c.wide as i32 != wide_now {
                r.set_viewport(Some(viewport(if c.wide != 0 { vpwide } else { vp43 }, ch)));
                wide_now = c.wide as i32;
            }
            let tex = if st.caps & CAP_TEXTURE != 0 && st.tex != 0 {
                self.logo.as_ref().filter(|_| crate::glhost::is_logo_tex(st.tex)).map(|l| l.texture).or_else(|| (fi.tex)(crate::glhost::RAW_TEX | st.tex)).or_else(|| (fi.tex)(st.tex))
            } else { None };
            // the title's menu panel (2026-11-27): hidden under the port menu (two frames otherwise),
            // and drawn over the scene as glhost's path does since 2026-11-25 (the attic's geometry cut its left side)
            let panel = crate::glhost::is_panel_tex(st.tex);
            if panel && crate::menuhost::OPEN_FLAG.load(std::sync::atomic::Ordering::Relaxed) { continue; }
            let panel_over = panel && sim::features::on(sim::features::Feature::TitleLogoDepth) && sim::env_var!("PLAQUEDEPTH").as_deref() != Ok("0");
            // the title's menu on the pause panel (menudraw::title_panel_on): the panel writes its (near) depth; the logo stays
            // (2026-11-27), the panel sits below it (menudraw::panel_dy)
            let title_panel = crate::menudraw::title_panel_on();
            let mut rs = self.stages(fi, tex);
            // 9.7 part 2: the title menu's art nearest under Modern's title (glhost::title_art_nearest: title-only textures)
            if tex.is_some() && crate::glhost::title_art_nearest(st.tex) { rs.stages[0].sampler = rw::Sampler { min: rw::Filter::Nearest, mag: rw::Filter::Nearest, ..rw::Sampler::BILINEAR_WRAP }; }
            let mut b = *blk;
            b.tex = tex.is_some() as i32;
            // LIST0LOG (DIAG, 9.7 nearest-sampling design): the textures the screen list (0: HUD, icons, screen quads) draws, once each
            if tex.is_some() && sim::env_var!("LIST0LOG").is_ok() && (list == 0 || sim::env_var!("LIST0LOG").as_deref() == Ok("all")) {
                thread_local! { static SEEN: std::cell::RefCell<std::collections::BTreeSet<u32>> = Default::default(); }
                if SEEN.with(|s| s.borrow_mut().insert(st.tex * 8 + list as u32)) { eprintln!("[list0] list {list} tex {} at step {}", st.tex, crate::sdlwin::STEP.load(std::sync::atomic::Ordering::Relaxed)); }
            }
            b.afunc = if st.caps & CAP_ALPHA != 0 { st.afunc as i32 } else { -1 };
            b.aref = st.aref;
            b.flat_ = (st.shade == 0x1d00) as i32;
            // depth: the command's test; writes off for translucent commands (polygon offset -1, -4 toward the viewer),
            // list 5 behind B's faces (offset 2, 16)
            rs.depth = if st.caps & CAP_DEPTH != 0 { rw::DepthState { compare: compare(st.dfunc), write: c.trans == 0 } }
                       else { rw::DepthState { compare: rw::CompareFunction::Always, write: false } };
            if c.trans != 0 { rs.depth_bias = rw::DepthBias { constant: -4, slope: -1.0, clamp: 0.0 }; }
            else if list == 5 { rs.depth_bias = rw::DepthBias { constant: 16, slope: 2.0, clamp: 0.0 }; }
            if panel_over { rs.depth = rw::DepthState { compare: rw::CompareFunction::Always, write: title_panel }; }
            // stream order (bbgpu::stream_order): the world list in its recorded order, no depth test; opaque commands still
            // write the depth for the Modern-only passes after it (the ghost faces)
            if list == 3 && crate::bbgpu::stream_order(fi.b.level_gen) { rs.depth = rw::DepthState { compare: rw::CompareFunction::Always, write: c.trans == 0 }; }
            // room depth (sim::otlog::room_depth): render::perf::ot records the opaque room polygons with the depth function
            // LEQUAL and everything else with ALWAYS; only the room polygons test and leave depth (the sky before them none)
            if (list == 3 || list == 2) && sim::otlog::room_depth_in(fi.b.level_gen) { rs.depth = room_depth_state(list, st.dfunc, c.trans != 0); }
            if list == 5 && crate::bbgpu::stream_order(fi.b.level_gen) { rs.depth = rw::DepthState { compare: rw::CompareFunction::Always, write: false }; }
            // BBNODEPTH=1 (diagnostics, 2026-11-30 "sinking" check): list 1 (actors) drawn without the depth test
            if list == 1 && sim::env_var!("BBNODEPTH").is_ok() { rs.depth.compare = rw::CompareFunction::Always; }
            // blend: PS1 commands premultiplied ONE / ONE_MINUS_SRC_ALPHA (reverse-subtract for mode 2), others the engine's
            let op = if abr == 2 { rw::BlendOperation::ReverseSubtract } else { rw::BlendOperation::Add };
            rs.blend = if abr >= 0 { Some(rw::Blend::same(rw::BlendEq { src: rw::BlendFactor::One, dst: rw::BlendFactor::OneMinusSrcAlpha, op })) }
                       else if st.caps & CAP_BLEND != 0 { Some(rw::Blend::same(rw::BlendEq { src: factor(st.bsrc), dst: factor(st.bdst), op })) }
                       else { None };
            b.fadd = (abr < 0 && st.caps & CAP_BLEND != 0 && st.bdst == 1) as i32;
            b.abr = abr;
            b.clampuv = (fi.cfg.uv_clamp != 0 && c.uvin != 0 && st.caps & CAP_TEXTURE != 0 && st.caps & CAP_BLEND != 0) as i32;
            // list 1's stencil mark: opaque commands write 1 (translucent ones not); the player's opaque parts write 0
            // (decided deviation 2026-11-27: also clears a mark under his feet, e.g. a barrel he stands on)
            if mark { rs.stencil = rw::StencilState::both(rw::StencilFace { compare: rw::CompareFunction::Always, fail: rw::StencilOperation::Keep, depth_fail: rw::StencilOperation::Keep, pass: rw::StencilOperation::Replace }, 0xff, if c.trans != 0 { 0 } else { 0xff }); rs.stencil_reference = if c.player != 0 { 0 } else { 1 }; }
            // floor layers (crate::bblayers): the world lists' opaque commands write the stencil where they pass the depth
            // test (a layer base 0x80 | its group, any other 0, or list 1's mark above); a layer is drawn without the depth
            // test where a base is the front surface, as the PS1 draws it (in order, over its base; the PC's screen-linear
            // depth made the two z-fight: the hub floor's dark shapes), and with the depth test everywhere else
            let sface = |compare, pass| rw::StencilFace { compare, fail: rw::StencilOperation::Keep, depth_fail: rw::StencilOperation::Keep, pass };
            if layers && c.trans == 0 && (c.layer == 1 || !mark) {
                rs.stencil = rw::StencilState::both(sface(rw::CompareFunction::Always, rw::StencilOperation::Replace), 0xff, 0xff);
                rs.stencil_reference = if c.layer == 1 { 0x80 | c.lgroup } else { 0 };
            }
            if layers && c.layer == 2 {
                let g = 0x80 | c.lgroup;
                let mut rs1 = rs;
                rs1.depth.compare = rw::CompareFunction::Always;
                rs1.stencil = rw::StencilState::both(sface(rw::CompareFunction::Equal, rw::StencilOperation::Keep), 0xff, 0);
                rs1.stencil_reference = g;
                r.draw_program(gpu, &draw(vb, Some(ib), (c.first, c.count), &rs1), prog, &b.bytes());
                rs.stencil = rw::StencilState::both(sface(rw::CompareFunction::NotEqual, rw::StencilOperation::Keep), 0xff, 0);
                rs.stencil_reference = g;
            }
            let range = (c.first, c.count);
            // alpha to coverage for alpha-tested, unblended draws (cut-out leaves, fences): their alpha test keeps the
            // edge texels and the coverage softens them (experiment, feature a2c)
            #[cfg(feature = "a2c")]
            if a2c_on() && st.caps & CAP_ALPHA != 0 && st.caps & CAP_BLEND == 0 { rs.alpha_to_coverage = true; a2c_count(0, st.afunc, st.aref); }
            // the alpha split: texture-alpha blended, no PS1 mode, not translucent: alpha >= 0.5 with depth, the fringe without
            if fi.cfg.alpha_split != 0 && abr < 0 && c.trans == 0 && st.caps & CAP_TEXTURE != 0 && st.caps & CAP_BLEND != 0 && st.bsrc == 0x302 && st.bdst == 0x303 {
                // alpha to coverage (anti-aliasing option, 2026-11-30, advisor: replaces the split only when on and
                // multisampled): one pass, blend off, depth as the split's first pass, nearly transparent texels killed,
                // the texel alpha becomes the sample coverage; off = the split exactly as BBLIT
                #[cfg(feature = "a2c")]   // the experiment needs the local retro-wgpu with alpha_to_coverage (not published)
                if a2c_on() {
                    a2c_count(1, st.afunc, st.aref);
                    let mut rs1 = rs; rs1.blend = None; rs1.alpha_to_coverage = true;
                    let mut b1 = b; b1.akill = 1.0 / 255.0;
                    r.draw_program(gpu, &draw(vb, Some(ib), range, &rs1), prog, &b1.bytes());
                    continue;
                }
                let mut b1 = b; b1.akill = 0.5;
                r.draw_program(gpu, &draw(vb, Some(ib), range, &rs), prog, &b1.bytes());
                let mut rs2 = rs; rs2.depth.write = false;
                if mark { rs2.stencil = rw::StencilState::both(rw::StencilFace { compare: rw::CompareFunction::Always, fail: rw::StencilOperation::Keep, depth_fail: rw::StencilOperation::Keep, pass: rw::StencilOperation::Replace }, 0xff, 0); }
                let mut b2 = b; b2.akill = -0.5;
                r.draw_program(gpu, &draw(vb, Some(ib), range, &rs2), prog, &b2.bytes());
                continue;
            }
            r.draw_program(gpu, &draw(vb, Some(ib), range, &rs), prog, &b.bytes());
        }
    }

    /// the late shadow pass: list 4 again where list 1 marked the stencil (stencil equal 1, no stencil writes)
    #[allow(clippy::too_many_arguments)]
    fn pass_stencil(&self, gpu: &rw::Gpu, r: &mut rw::Renderer, prog: rw::ProgramId, vb: rw::BufferId, ib: rw::BufferId, fi: &FrameIn, blk: &Block, world_vp: [i32; 4]) {
        let s = fi.b;
        r.set_viewport(Some(viewport(world_vp, fi.size.1 as i32)));
        for c in &fi.up.cmds[4] {
            let st = &s.states[c.state as usize];
            let tex = if st.caps & CAP_TEXTURE != 0 && st.tex != 0 { (fi.tex)(crate::glhost::RAW_TEX | st.tex).or_else(|| (fi.tex)(st.tex)) } else { None };
            let mut rs = self.stages(fi, tex);
            let abr = c.abr as i32;
            let mut b = *blk;
            b.tex = tex.is_some() as i32; b.afunc = if st.caps & CAP_ALPHA != 0 { st.afunc as i32 } else { -1 }; b.aref = st.aref;
            b.flat_ = (st.shade == 0x1d00) as i32; b.abr = abr;
            b.fadd = (abr < 0 && st.caps & CAP_BLEND != 0 && st.bdst == 1) as i32;
            b.clampuv = (fi.cfg.uv_clamp != 0 && c.uvin != 0 && st.caps & CAP_TEXTURE != 0 && st.caps & CAP_BLEND != 0) as i32;
            rs.depth = if st.caps & CAP_DEPTH != 0 { rw::DepthState { compare: compare(st.dfunc), write: false } } else { rw::DepthState::OFF };
            rs.depth_bias = rw::DepthBias { constant: -4, slope: -1.0, clamp: 0.0 };
            let op = if abr == 2 { rw::BlendOperation::ReverseSubtract } else { rw::BlendOperation::Add };
            rs.blend = if abr >= 0 { Some(rw::Blend::same(rw::BlendEq { src: rw::BlendFactor::One, dst: rw::BlendFactor::OneMinusSrcAlpha, op })) }
                       else if st.caps & CAP_BLEND != 0 { Some(rw::Blend::same(rw::BlendEq { src: factor(st.bsrc), dst: factor(st.bdst), op })) } else { None };
            rs.stencil = rw::StencilState::both(rw::StencilFace { compare: rw::CompareFunction::Equal, fail: rw::StencilOperation::Keep, depth_fail: rw::StencilOperation::Keep, pass: rw::StencilOperation::Keep }, 0xff, 0);
            rs.stencil_reference = 1;
            r.draw_program(gpu, &draw(vb, Some(ib), (c.first, c.count), &rs), prog, &b.bytes());
        }
    }

    /// BBLIT haze_setup's colour sample: the mean of the horizon's row of 64-pixel blocks (= a texel row of the sky copy's
    /// mip 6, as BBLIT reads it, where the height is a multiple of 64) across the world viewport; the horizon at x = 0 from
    /// the up row of C^-1 of the blended camera. None without the sky copy or a camera
    pub fn horizon_mean(&mut self, gpu: &rw::Gpu, r: &mut rw::Renderer, a: Option<&Snapshot>, b: &Snapshot, alpha: f64, size: (u32, u32)) -> Option<[f32; 3]> {
        let (t, (tw, th)) = self.sky?;
        let (cols, scr) = haze_cam(&FrameIn { a, b, up: &Upload::default(), alpha, cfg: &BbCfg::default(), tex: &|_| None, size, haze: 0.0, hz_top: 0.0, hz_col: [0.0; 3] }, 1.0)?;
        // the up row of C^-1 (up = -y): (ci[3], ci[4], ci[5]); horizon y at x = 0: rz x 400 / ry
        let (ry, rz) = (-cols[1][1] as f64, -cols[2][1] as f64);
        let yh = if ry.abs() > 1e-6 { rz * 400.0 / ry } else { 0.0 };
        let oy = scr[1] as f64;
        let (cw, ch) = (size.0 as i32, size.1 as i32);
        let (mut vh, mut vw) = (ch, ch * 4 / 3);
        if vw > cw { vw = cw; vh = cw * 3 / 4; }
        let vp = if b.fcull < 1.0 { [0, (ch - vh) / 2, cw, vh] } else { [(cw - vw) / 2, (ch - vh) / 2, vw, vh] };
        let py = vp[1] as f64 + (yh / oy + 1.0) * 0.5 * vp[3] as f64;
        let row = (py.clamp(vp[1] as f64, (vp[1] + vp[3] - 1) as f64) / 64.0).floor() as i32;
        let (lw, lh) = ((tw >> 6) as i32, (th >> 6) as i32);
        if row < 0 || row >= lh { return None; }
        let (x0, x1) = ((vp[0] / 64).max(0), ((vp[0] + vp[2]) / 64).min(lw));
        if x1 <= x0 { return None; }
        let tex = r.texture(t)?;
        // HAZEMIP=4 (diagnostics): the whole sky copy once, at the 301st call, to $HAZEDIR/ours_sky.raw (BBLIT HAZESKY comparison)
        if sim::env_var!("HAZEMIP").as_deref() == Ok("4") {
            static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            if N.fetch_add(1, std::sync::atomic::Ordering::Relaxed) == 300 {
                if let Ok(full) = rw::readback::read_texture_rect(gpu, tex, [0, 0, tw, th]) {
                    let _ = std::fs::write(std::path::Path::new(&sim::env_var!("HAZEDIR").unwrap_or(".")).join("ours_sky.raw"), &full.rgba);
                    eprintln!("[hazemip] sky dump {tw} x {th}");
                }
            }
        }
        // level 6 of the copy as BBLIT's glGenerateMipmap makes it on the reference machine (Mesa / RADV under Wine): a
        // chain of half-size bilinear copies, sizes floored, each level 8-bit (advisor 2026-11-26: measured on BBLIT's own
        // copy, row 9 error 0.68 against its level 6; 64x64 block means were 19); the mean of the row's texels x0..x1
        // read one frame late (BBLIT reads this frame's copy mid-frame; advisor 2026-11-26: keep the lag, but never across a
        // level change or from a frame without a copy)
        if self.copy_gen != Some(b.level_gen) { return None; }
        let &(lt, (lw6, lh6)) = self.mips.last()?;
        if lw6 as i32 != lw || lh6 as i32 != lh { return None; }
        let ltex = r.texture(lt)?;
        // asynchronous (advisor 2026-11-26, 320 fps: the synchronous read made the CPU wait for the GPU every frame): the
        // row is copied into one of 3 mappable buffers and mapped without waiting; the newest completed read of this
        // level_gen is used (1-3 frames late; NOHZREAD=1 skips the read)
        let _ = gpu.device.poll(wgpu::PollType::Poll);
        let mut got: Option<(u64, Vec<u8>)> = None;
        for sl in self.hz_ring.iter_mut() {
            let st = sl.state.load(std::sync::atomic::Ordering::Acquire);
            if st == 3 { sl.state.store(0, std::sync::atomic::Ordering::Release); continue; }
            if st != 2 { continue; }
            if sl.gen == b.level_gen && got.as_ref().is_none_or(|g| sl.seq > g.0) {
                let Ok(v) = sl.buf.slice(..).get_mapped_range().map(|m| m.to_vec()) else { sl.buf.unmap(); sl.state.store(0, std::sync::atomic::Ordering::Release); continue };
                got = Some((sl.seq, v[..sl.w as usize * 4].to_vec()));
            }
            sl.buf.unmap();
            sl.state.store(0, std::sync::atomic::Ordering::Release);
        }
        if self.hz_ring.is_empty() {
            for _ in 0..3 {
                let buf = gpu.device.create_buffer(&wgpu::BufferDescriptor { label: Some("haze row"), size: 256, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
                self.hz_ring.push(HzSlot { buf, state: std::sync::Arc::new(std::sync::atomic::AtomicU8::new(0)), gen: 0, seq: 0, w: 0 });
            }
        }
        let w = (x1 - x0).clamp(1, 64) as u32;
        if let Some(sl) = self.hz_ring.iter_mut().find(|sl| sl.state.load(std::sync::atomic::Ordering::Acquire) == 0) {
            let mut enc = gpu.device.create_command_encoder(&Default::default());
            // GL rows count from the bottom; the copy's rows from the top
            enc.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo { texture: ltex, mip_level: 0, origin: wgpu::Origin3d { x: x0 as u32, y: (lh - 1 - row) as u32, z: 0 }, aspect: wgpu::TextureAspect::All },
                wgpu::TexelCopyBufferInfo { buffer: &sl.buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(256), rows_per_image: Some(1) } },
                wgpu::Extent3d { width: w, height: 1, depth_or_array_layers: 1 });
            gpu.queue.submit([enc.finish()]);
            self.hz_seq += 1;
            sl.gen = b.level_gen; sl.seq = self.hz_seq; sl.w = w;
            sl.state.store(1, std::sync::atomic::Ordering::Release);
            let st = sl.state.clone();
            sl.buf.slice(..).map_async(wgpu::MapMode::Read, move |res| st.store(if res.is_ok() { 2 } else { 3 }, std::sync::atomic::Ordering::Release));
        }
        let (_, px) = got?;
        let img = rw::readback::Image { width: w, height: 1, rgba: px };
        if sim::env_var!("HAZEMIP").as_deref() == Ok("3") {
            if let Ok(full) = rw::readback::read_texture_rect(gpu, ltex, [0, (lh - 1 - row) as u32, lw as u32, 1]) {
                eprintln!("[hazemip] row {row}: {}", full.rgba.chunks_exact(4).map(|p| format!("{},{},{}", p[0], p[1], p[2])).collect::<Vec<_>>().join(" "));
            }
        }
        let mut s = [0f64; 3];
        for px in img.rgba.chunks_exact(4) { for k in 0..3 { s[k] += px[k] as f64; } }
        let n = (img.rgba.len() / 4) as f64 * 255.0;
        let band = [(s[0] / n) as f32, (s[1] / n) as f32, (s[2] / n) as f32];
        if sim::env_var!("HAZEMIP").is_ok() { eprintln!("[hazemip] level-6 row {row} mean {:?}", band.map(|v| (v * 10000.0).round() / 10000.0)); }
        Some(band)
    }

    /// BBLIT sky_copy: the scene so far into the sky texture (same size; nearest), read by the fragment shader's fog
    fn sky_copy(&mut self, gpu: &rw::Gpu, r: &mut rw::Renderer, size: (u32, u32)) -> bool {
        if self.sky.map(|s| s.1) != Some(size) {
            if let Some((t, _)) = self.sky.take() { r.destroy_texture(t); }
            let t = r.create_texture(gpu, rw::TextureDesc::render_target(size.0, size.1));
            self.sky = Some((t, size));
        }
        let Some((t, _)) = self.sky else { return false };
        r.copy_to_texture(rw::Target::Scene, None, t, [0, 0]);
        // BBLIT generates the copy's mips (render.c sky_copy, glGenerateMipmap) for the haze colour's level 6: here the
        // half-size bilinear chain (see horizon_mean)
        let mut sz = size;
        let mut want = Vec::new();
        for _ in 0..6 { sz = ((sz.0 / 2).max(1), (sz.1 / 2).max(1)); want.push(sz); }
        if self.mips.iter().map(|m| m.1).ne(want.iter().copied()) {
            for (m, _) in self.mips.drain(..) { r.destroy_texture(m); }
            for &(w, h) in &want { let m = r.create_texture(gpu, rw::TextureDesc::render_target(w, h)); self.mips.push((m, (w, h))); }
        }
        let mut src = t;
        for &(m, (w, h)) in &self.mips { r.copy_to_texture_scaled(rw::Target::Texture(src), m, [0, 0], [w, h]); src = m; }
        true
    }
}

fn draw<'a>(vb: rw::BufferId, ib: Option<rw::BufferId>, range: (u32, u32), st: &'a rw::RenderState) -> rw::Draw<'a> {
    static PARAMS: std::sync::OnceLock<rw::DrawParams> = std::sync::OnceLock::new();
    rw::Draw { layout: rw::LayoutId(0), topology: rw::Topology::TriangleList, vertices: rw::Vertices::Buffer(vb, 0),
               indices: ib.map_or(rw::Indices::None, rw::Indices::Buffer), range: Some(range), base_vertex: 0, state: st,
               params: PARAMS.get_or_init(rw::DrawParams::default), bones: None }
}

/// a GL viewport (x, y from the bottom, w, h) as retro-wgpu's (x, y from the top, w, h, depth 0..1). The frame's size
/// (host_draw) is already the scene target's, supersampling included, so the viewports derived from it need no factor
fn viewport(v: [i32; 4], ch: i32) -> [f32; 6] { [v[0] as f32, (ch - v[1] - v[3]) as f32, v[2] as f32, v[3] as f32, 0.0, 1.0] }
fn gl_vp(v: [i32; 4], _ch: i32) -> [i32; 4] { v }

/// haze_setup's camera part: C^-1 of the camera blended A -> B by t (columns for the shader) and u_scr
fn haze_cam(fi: &FrameIn, world_xscale: f64) -> Option<([[f32; 4]; 3], [f32; 4])> {
    let kb = fi.b.cam8.and_then(|w| crate::spin::Cam::from_words(&w))?;
    let ka = fi.a.and_then(|a| a.cam8).and_then(|w| crate::spin::Cam::from_words(&w)).unwrap_or_else(|| crate::spin::Cam::from_words(&fi.b.cam8.unwrap()).unwrap());
    let t = fi.alpha.clamp(0.0, ALPHA_MAX);
    let c: [f64; 9] = std::array::from_fn(|i| ka.c[i] + (kb.c[i] - ka.c[i]) * t);
    let d = c[0] * (c[4] * c[8] - c[5] * c[7]) - c[1] * (c[3] * c[8] - c[5] * c[6]) + c[2] * (c[3] * c[7] - c[4] * c[6]);
    if d.abs() < 1e-9 { return None; }
    let ci = [(c[4] * c[8] - c[5] * c[7]) / d, (c[2] * c[7] - c[1] * c[8]) / d, (c[1] * c[5] - c[2] * c[4]) / d,
              (c[5] * c[6] - c[3] * c[8]) / d, (c[0] * c[8] - c[2] * c[6]) / d, (c[2] * c[3] - c[0] * c[5]) / d,
              (c[3] * c[7] - c[4] * c[6]) / d, (c[1] * c[6] - c[0] * c[7]) / d, (c[0] * c[4] - c[1] * c[3]) / d];
    // GLSL mat3 from rows (UniformMatrix3fv with transpose): column j = (ci[j], ci[3 + j], ci[6 + j])
    let cols: [[f32; 4]; 3] = std::array::from_fn(|j| [ci[j] as f32, ci[3 + j] as f32, ci[6 + j] as f32, 0.0]);
    let o = fi.b.prims.iter().find(|p| crate::bbgpu::is_world(&fi.b.verts[p.first as usize])).map(|p| fi.b.states[p.state as usize].ortho);
    let scr = [o.map_or(400.0, |o| o[1] as f32), o.map_or(300.0, |o| o[3] as f32), world_xscale as f32, 0.0];
    Some((cols, scr))
}

#[allow(dead_code)]
fn _cmd_unused(_c: &GpuCmd) -> usize { NLIST }

#[cfg(feature = "a2c")]
/// alpha to coverage is on: the A2C switch (settings, anti-aliasing "MSAA 4x + alpha coverage") with MSAA above 1
fn a2c_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| sim::env_var!("A2C").as_deref() == Ok("1") && sim::env_var!("MSAA").ok().and_then(|v| v.parse::<u32>().ok()).unwrap_or(4) > 1)
}

#[cfg(feature = "a2c")]
/// A2CLOG=1 (diagnostics): commands per alpha-coverage branch (0 alpha-tested unblended, 1 alpha split) every 300 calls,
/// with the alpha tests seen
fn a2c_count(branch: usize, afunc: u32, aref: f32) {
    if sim::env_var!("A2CLOG").is_err() { return; }
    thread_local! { static C: std::cell::RefCell<([u64; 2], std::collections::BTreeSet<(u32, u32)>, u64)> = Default::default(); }
    C.with(|c| { let mut c = c.borrow_mut(); c.0[branch] += 1; c.1.insert((afunc, aref.to_bits())); c.2 += 1;
        if c.2 % 300 == 1 { eprintln!("[a2c] tested-unblended {} split {} tests {:?}", c.0[0], c.0[1], c.1.iter().map(|(f, r)| format!("{f:#x}/{}", f32::from_bits(*r))).collect::<Vec<_>>()); } });
}
/// the depth state of a world command under room depth: list 3 (the ordered stream) by its recorded depth function, the sky never
fn room_depth_state(list: usize, dfunc: u32, trans: bool) -> rw::DepthState {
    if list == 3 && dfunc == 0x203 && !trans { rw::DepthState { compare: rw::CompareFunction::LessEqual, write: true } }
    else { rw::DepthState { compare: rw::CompareFunction::Always, write: false } }
}


#[cfg(test)]
mod room_depth_tests {
    use super::*;
    #[test]
    fn only_opaque_rooms_test_and_leave_depth() {
        let on = rw::DepthState { compare: rw::CompareFunction::LessEqual, write: true };
        let off = rw::DepthState { compare: rw::CompareFunction::Always, write: false };
        assert_eq!(room_depth_state(3, 0x203, false), on, "a room polygon");
        for (l, f, t) in [(3, 0x207, false), (3, 0x207, true), (3, 0x203, true), (2, 0x203, false), (2, 0x207, false)] {
            assert_eq!(room_depth_state(l, f, t), off, "list {l} func {f:#x} translucent {t}");
        }
    }
}

#[cfg(test)]
mod logo_tests {
    use super::*;
    use crate::bbgpu::{FadeIn, Lists, UploadIn, TAG_ACTOR};
    use crate::bbsnap::{BbPrim, BbState, BbVert};

    /// A wide picture with the logo in two pieces; `turn` lifts its right end.
    fn title(tex: u32, turn: f32) -> Snapshot {
        let corner = |u: f32, v: f32| BbVert { x: -170.3 + 280.7 * u, y: 40.2 + 66.1 * v + turn * u, z: -2000.0, tag: TAG_ACTOR, obj: 5, u, v, rgba: 0xffff_ffff, ..Default::default() };
        let piece = |a: f32, b: f32| [corner(a, 0.1), corner(b, 0.1), corner(b, 0.9), corner(a, 0.9)];
        Snapshot { verts: [piece(0.01, 0.7), piece(0.7, 0.99)].concat(), prims: vec![BbPrim { first: 0, state: 0, nverts: 4 }, BbPrim { first: 4, state: 0, nverts: 4 }], fcull: 0.75,
                   states: vec![BbState { caps: CAP_TEXTURE, tex, ortho: [-341.5, 341.5, -192.0, 192.0, 0.0, 65536.0], ..Default::default() }], ..Default::default() }
    }

    fn built(b: &Snapshot, moved: f32) -> Upload {
        let pair = |i: usize| { let v = &b.verts[i]; ((moved != 0.0).then_some([v.x - moved, v.y, v.z]), [v.x, v.y, v.z]) };
        let vm = |_: u32| -1i8;
        let inp = UploadIn { pair: &pair, ka: None, kb: None, cam_cut: true, ghost_on: false, trans_mode: 1, fade_in: false, title_logo: 85, hud_k: 0.75, frame: 1.0, variant_mode: &vm, stream: false };
        let mut up = Upload::default();
        Lists::new().build(None, b, &FadeIn::default(), &inp, &mut up);
        up
    }

    #[test]
    fn the_logo_lies_on_whole_pixels() {
        const T: u32 = 0xf00d_0002;
        crate::glhost::mark_logo_tex(T, true);
        let still = title(T, 0.0);
        for size in [(1920, 1080), (1920, 1200), (3440, 1440), (1280, 1024)] {
            let (was, mut up) = (built(&still, 0.0), built(&still, 0.0));
            let (w, h) = logo_on_pixels(&still, &mut up, size).unwrap();
            let (vp, xs, _) = world_view(&still, size);
            let at = |up: &Upload, i: usize| [(up.verts[i].pb[0] as f64 * xs + 1.0) * 0.5 * vp[2] as f64, (up.verts[i].pb[1] as f64 + 1.0) * 0.5 * vp[3] as f64];
            for i in 0..8 {
                let (now, old, uv) = (at(&up, i), at(&was, i), up.verts[i].uv);
                let first = [now[0] - uv[0] as f64 * w as f64, now[1] - uv[1] as f64 * h as f64];
                assert!(first.iter().all(|f| (f - f.round()).abs() < 0.01), "{size:?}: {first:?}");
                assert!((0..2).all(|k| (now[k] - old[k]).abs() < 1.01), "{size:?}: {old:?} {now:?}");
                assert_eq!((up.verts[i].pa, up.verts[i].pb[2]), (up.verts[i].pb, was.verts[i].pb[2]));
            }
        }
        // while it moves, and tilted, it keeps its place but has a size
        for (b, moved) in [(&still, 3.0), (&title(T, 9.0), 0.0)] {
            let (was, mut up) = (built(b, moved), built(b, moved));
            assert!(logo_on_pixels(b, &mut up, (1920, 1080)).is_some());
            assert_eq!(up.verts, was.verts);
        }
        // another texture is not touched
        let mut up = built(&title(T + 1, 0.0), 0.0);
        assert_eq!(logo_on_pixels(&title(T + 1, 0.0), &mut up, (1920, 1080)), None);
        crate::glhost::mark_logo_tex(T, false);
    }
}
