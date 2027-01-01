//! GL 1.1 calls from the game's entry-point slots (stack words) onto retro-gl11 (module 4 backend 1). Drafted by the local
//! model from tools/ai_specs/glhost_rs.md; review fixes by Claude: float arguments decoded from the words (the draft read
//! them as addresses), ub colours take the low byte, the listed no-op functions, Vertex/Op import, named unmapped panic.
mod faces;
use retro_gl11::state::{State, Vertex, Op};
/// GL output sent to another thread instead of the local renderer (two-thread rplay, step4/HIRES_HFR.md stage 3):
/// the only three points where the GL host touches the renderer
pub enum GlOut {
    Tex { name: u32, w: u32, h: u32, rgba: Vec<u8> },
    Del(u32),
    Frame { v: Vec<Vertex>, ops: Vec<Op>, proj: [f32; 16], vp: (i32, i32, i32, i32), base: Option<(u32, u32)> },
    /// HFR rebuild: one step's GL calls (recorder mode), replayed and blended on the render thread
    Rec { cam: [i32; 6], base: Option<(u32, u32)>, xs: f32, /** the game camera (crate::hfrcam) */ cam8: Option<[u32; 8]>, /** level id [[0x52fd00]+0x10000], Bugs' position y (crate::haze) and the level-load counter (renderhost::LEVEL_GEN) */ hz: (u32, i32, u32), /** the game's build counter [0x4b18fc] (BBLIT build_id) */ build: u32, /** BBLIT's snapshot of the step (BBGPU=1; crate::bbsnap) */ snap: Option<Box<crate::bbsnap::Snapshot>> },
}
/// a recorded GL call: its name and words; glVertex3fv is resolved to (x, y, z, key)
/// present with the startup-logo fill (crate::splash, BBLIT splash.c): a pillarboxed frame without 3D geometry (the startup
/// logos; in this port they are recorded frames too, so BBLIT's "before the first recorded frame" does not apply) gets its bars filled with the colour measured on the previous frame; this frame is captured and measured. `capture`:
/// the caller wants the image as well. SPLASHFILL=0 = off.
/// a frame that is one flat picture (the startup logos are one textured quad at a single depth): at most 24 vertices,
/// all at the same depth
fn image_frame(v: &[retro_gl11::state::Vertex]) -> bool { !v.is_empty() && v.len() <= 24 && v.iter().all(|q| q.pos[2] == v[0].pos[2]) }
/// R1 (2026-12-01): the x span a one-picture frame covers inside its viewport, as fractions (0..1) of the viewport
/// width, through the frame's projection: the startup logos and loading pictures are drawn 4:3 inside the wide viewport
/// (renderhost r_indirect 0x4b1a7c), so their bars are not a narrower viewport any more
pub fn image_band(v: &[retro_gl11::state::Vertex], proj: &[f32; 16]) -> Option<(f32, f32)> {
    if !image_frame(v) { return None; }
    let ndc = |p: [f32; 3]| { let w = proj[3] * p[0] + proj[7] * p[1] + proj[11] * p[2] + proj[15]; (proj[0] * p[0] + proj[4] * p[1] + proj[8] * p[2] + proj[12]) / if w != 0.0 { w } else { 1.0 } };
    let (lo, hi) = v.iter().map(|q| ndc(q.pos)).fold((f32::MAX, f32::MIN), |(a, b), x| (a.min(x), b.max(x)));
    let (lo, hi) = (((lo + 1.0) / 2.0).clamp(0.0, 1.0), ((hi + 1.0) / 2.0).clamp(0.0, 1.0));
    (lo > 0.01 && hi > lo).then_some((lo, hi))
}
thread_local! {
    /// a picture is being handed over on this thread: if wgpu gives up in it, that is no crash of ours (the crash log asks, `gives_up`)
    static HANDS_OVER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
pub fn gives_up() -> bool { HANDS_OVER.with(|h| h.get()) }

const NO_WINDOW_SURFACE: &str = "the window's surface is set up again";
/// An empty picture as the first one, before this way of drawing is taken for good: whether the window's surface could be set up shows only
/// then. A second try, for the first may have come too early. No picture for another reason (a minimised window) is no failure.
pub fn takes_pictures(r: &mut GlRenderer) -> Result<(), String> {
    let no_surface = |res: Result<Option<retro_wgpu::Image>, String>| res.err().filter(|e| e.starts_with(NO_WINDOW_SURFACE));
    match no_surface(handed_over(r, false)).and_then(|_| no_surface(handed_over(r, false))) {
        Some(why) => Err(why),
        None => Ok(()),
    }
}
/// The picture for the window. When the window's surface could not be set up, wgpu says nothing; asked for the next picture it panics instead of
/// answering. So that is caught here: the picture is lost, the surface is set up again, and the game goes on.
fn handed_over(r: &mut GlRenderer, capture: bool) -> Result<Option<retro_wgpu::Image>, String> {
    HANDS_OVER.with(|h| h.set(true));
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| { if lost_surface() { panic!("NOSURFACE") } r.present_capture(capture) }));
    HANDS_OVER.with(|h| h.set(false));
    res.unwrap_or_else(|why| {
        let why = why.downcast_ref::<String>().cloned().or_else(|| why.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
        r.host_draw().1.end_frame();
        let (w, h) = r.surface_size();
        r.resize_surface(w, h);
        Err(format!("{NO_WINDOW_SURFACE} ({})", why.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ")))
    })
}
thread_local! { static NO_SURFACE: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) }; }
/// NOSURFACE=<n> (test aid): the first n pictures find no surface
fn lost_surface() -> bool {
    NO_SURFACE.with(|l| {
        let left = l.get().unwrap_or_else(|| sim::env_var!("NOSURFACE").ok().and_then(|v| v.parse().ok()).unwrap_or(0));
        l.set(Some(left.saturating_sub(1)));
        left > 0
    })
}
/// the card gives no picture (a minimised window, a locked screen): that picture is skipped, counted and said now and then, and the
/// game goes on. What the step has uploaded waits inside wgpu for the next submit, and a skipped picture makes none: without
/// one here it piles up for as long as there is no picture.
fn picture(r: &mut GlRenderer, capture: bool) -> Result<Option<retro_wgpu::Image>, String> {
    let res = if refused() { r.host_draw().1.end_frame(); Err("no picture (NOPICTURE)".to_string()) } else { handed_over(r, capture) };
    if let Err(e) = &res {
        let gpu = r.host_draw().0;
        gpu.queue.submit(std::iter::empty::<retro_wgpu::wgpu::CommandBuffer>());
        let _ = gpu.device.poll(retro_wgpu::wgpu::PollType::Poll);
        let n = SKIPPED.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        if n <= 5 || n % 500 == 0 { eprintln!("[gl] present failed ({n}x): {e}"); }
    }
    res
}
/// pictures skipped since the start
pub static SKIPPED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// NOPICTURE=<from>-<to> (test aid): between those seconds of the run the card gives no picture
fn refused() -> bool {
    #[cfg(test)]
    if REFUSE.with(|c| c.get()) { return true; }
    sim::env_var!("NOPICTURE").ok().and_then(|v| v.split_once('-')).and_then(|(a, b)| Some((a.parse::<f32>().ok()?, b.parse::<f32>().ok()?)))
        .is_some_and(|(a, b)| (a..b).contains(&t0().elapsed().as_secs_f32()))
}
#[cfg(test)]
thread_local! { static REFUSE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
fn present_splash(r: &mut GlRenderer, splash: &mut Option<([f32; 3], u32, u32, u32, u32)>, done: bool, vp: (i32, i32, i32, i32), band: Option<(f32, f32)>, capture: bool) -> Result<Option<retro_wgpu::Image>, String> {
    r.set_vsync(crate::sdlwin::present_vsync());   // vsync only while the window is in front (player report P1; a cheap compare when unchanged)
    let (iw, _) = r.internal_size();
    // the picture's part of the viewport: the 4:3 band of a picture drawn inside the wide viewport (R1), else the viewport
    let vp = match band { Some((lo, hi)) if vp.0 == 0 => (vp.0 + (lo * vp.2 as f32).round() as i32, vp.1, ((hi - lo) * vp.2 as f32).round() as i32, vp.3), _ => vp };
    let pill = !done && vp.0 > 0 && sim::features::on(sim::features::Feature::ReplacedTextures) && sim::env_var!("SPLASHFILL").as_deref() != Ok("0");
    if sim::env_var!("SPLASHLOG").is_ok() { eprintln!("SPLASH vp {:?} internal {:?} surface {:?} done {} pill {} fill {:?}", vp, r.internal_size(), r.surface_size(), done, pill, splash); }
    if pill {
        if let Some((rgb, l, rr, tp, bt)) = *splash {
            let (sw, sh) = r.surface_size(); let (sw, sh) = (sw as f32, sh as f32);
            let c = [rgb[0], rgb[1], rgb[2], 1.0];
            let q = |x0: f32, x1: f32| { let v = |x: f32, y: f32| retro_gl11::render::OverlayVertex { pos: [x, y], color: c, uv: [0.0, 0.0] }; [v(x0, 0.0), v(x1, 0.0), v(x1, sh), v(x0, 0.0), v(x1, sh), v(x0, sh)] };
            let qy = |x0: f32, x1: f32, y0: f32, y1: f32| { let v = |x: f32, y: f32| retro_gl11::render::OverlayVertex { pos: [x, y], color: c, uv: [0.0, 0.0] }; [v(x0, y0), v(x1, y0), v(x1, y1), v(x0, y0), v(x1, y1), v(x0, y1)] };
            let mut t = Vec::new(); t.extend(q(0.0, l as f32)); t.extend(q(rr as f32, sw));
            if tp > 0 { t.extend(qy(l as f32, rr as f32, 0.0, tp as f32)); }
            if (bt as f32) < sh { t.extend(qy(l as f32, rr as f32, bt as f32, sh)); }
            r.overlay(None, &t);
        }
    } else { *splash = None; }
    let res = picture(r, pill || capture);
    if let (true, Ok(Some(img))) = (pill, res.as_ref()) {
        let sx = img.width as f64 / iw.max(1) as f64;
        let (x0, x1) = ((vp.0 as f64 * sx).round() as u32, ((vp.0 + vp.2) as f64 * sx).round() as u32);
        let new = crate::splash::analyse(&img.rgba, img.width, img.height, x0, x1);
        // the filled border reads as background next frame: keep the widest border while the colour stays
        *splash = match (*splash, new) {
            (Some((c0, l0, r0, t0, b0)), Some((c, l, rr, tp, bt))) if (0..3).all(|k| (c0[k] - c[k]).abs() < 0.02) => Some((c, l.max(l0), rr.min(r0), tp.max(t0), bt.min(b0))),
            (_, n) => n,
        };
    }
    if capture { res } else { res.map(|_| None) }
}
/// BBLIT's variant_mode (render.c scan_variants): texture `t`'s PS1 semi-transparency mode 0..=3 when it is a variant
/// texture (its slot's mode word 0x52fd72 + 48 t is the mode and its own variant pointer 0x52fd74 + 48 t + 4 mode points
/// back at it, t within the slot count 0x4b1c90 capped at 0x7cb), else -1
// BBLIT glrec.c bb_tex_seq: a texture name's last level-0 upload number (0 = never), for the variant scan
thread_local! { static TEX_SEQ: std::cell::RefCell<(Vec<u32>, u32)> = std::cell::RefCell::new((vec![0; 0x800], 0)); }
// BBLIT's variant table and the build it was scanned for
thread_local! { static VARIANTS: std::cell::RefCell<(u32, Vec<i8>)> = std::cell::RefCell::new((u32::MAX, vec![-1; 0x800])); }
/// BBLIT scan_variants (render.c 1642), once per build: for every base texture id 1..=min([0x4b1c90], 0x7cb) and mode
/// 0..3, its variant v = [0x52fd74 + 48 id + 4 abr] counts when v's slot mode [0x52fd72 + 48 v] is that mode, v refers to
/// itself, and v is the id itself or was uploaded after it (bb_tex_seq)
pub fn scan_variants(mem: &Mem) -> Vec<i8> {
    let build = mem.u32(0x4b18fc);
    VARIANTS.with(|c| {
        let mut c = c.borrow_mut();
        if c.0 == build { return c.1.clone(); }
        c.0 = build;
        let mut vm = vec![-1i8; 0x800];
        let max = mem.u32(0x4b1c90).min(0x7cb);
        TEX_SEQ.with(|q| {
            let q = q.borrow();
            for id in 1..=max { for abr in 0..4u32 {
                let v = mem.u32(0x52fd74 + 48 * id + 4 * abr);
                if v == 0 || v >= 0x800 || mem.i16(0x52fd72 + 48 * v) != abr as i16 || mem.u32(0x52fd74 + 48 * v + 4 * abr) != v { continue; }
                if v == id || q.0[v as usize] > q.0[id as usize] { vm[v as usize] = abr as i8; }
            } }
        });
        c.1 = vm.clone();
        vm
    })
}

/// texture `t`'s PS1 semi mode at its upload: the loader 0x422a40 writes the texture's own slot (mode [0x52fd72+48t],
/// [0x52fd74+48t+4*mode] = t) right before it uploads it, so this reads that slot instead of the per-build scan (which a
/// level load caches before most of its variants exist: D74 had 0 of 43 variants recognised, 2026-12-01)
/// Room depth asks it too (perf::ot): the scan's cache must not be filled by the drawing of a frame during a level load.
pub(crate) fn upload_variant_mode(mem: &Mem, t: u32) -> i16 {
    if t == 0 || t >= 0x800 { return -1; }
    let m = mem.i16(0x52fd72 + 48 * t);
    if (0..4).contains(&m) && mem.u32(0x52fd74 + 48 * t + 4 * m as u32) == t { m } else { -1 }
}
fn variant_mode(mem: &Mem, t: u32) -> i16 {
    if t >= 0x800 { return -1; }
    let _ = scan_variants(mem);
    VARIANTS.with(|c| c.borrow().1[t as usize] as i16)
}
/// what the list of the open primitive depends on (BBLIT render.c prim_list)
#[derive(Default, Clone, Copy)]
struct PrimFacts { begin: usize, n: u32, quads: bool, world: bool, tag: Option<u32>, decal: bool, trans: bool, shadow: bool, sky: bool, abr2: bool, abr: i8, kind: u8, nofog: bool }
use retro_gl11::render::GlRenderer;
use sim::mem::Mem;

/// the PS1 preset (PLAN 7c, port.cfg preset=ps1 / PRESET=ps1, read at start)
/// the process's monotonic time base shared by the game and render threads (snapshot publish times, the pacer)
/// ms since t0 (diagnostics)
pub fn t0_ms() -> u64 { t0().elapsed().as_millis() as u64 }
pub fn t0() -> std::time::Instant { static T0: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new(); *T0.get_or_init(std::time::Instant::now) }
pub static PS1: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// `GlHost::slot_ids` entry of an address that is no GL slot
const NO_SLOT: u16 = u16::MAX;
/// one 'static copy per GL name for the whole process (the slot table is built per GlHost; tools build several)
fn intern(name: &str) -> &'static str {
    static NAMES: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());
    let mut v = NAMES.lock().unwrap();
    if let Some(n) = v.iter().find(|n| **n == name) { return n; }
    let n: &'static str = Box::leak(name.to_string().into_boxed_str());
    v.push(n);
    n
}
pub struct GlHost {
    pub state: State,
    pub r: Option<GlRenderer>,
    /// the GL slot table (0.4.0 performance): slot -> name id, dense from `slot_base` in 4-byte steps (NO_SLOT = not a
    /// GL slot); one lookup per call instead of a HashMap lookup and a String clone
    slot_ids: Vec<u16>,
    slot_base: u32,
    /// name per id (interned for the process, so a call's name borrows nothing from self)
    slot_names: Vec<&'static str>,
    /// GL calls per name id (diagnostics, hand-written; `counts()` gives them by name)
    call_counts: Vec<u32>,
    pub last_frame: Option<(u32, u32, Vec<u8>)>,
    /// wglSwapBuffers calls so far (a step with more than one = the loader's progress frames)
    pub swaps: u32,
    /// called with every captured frame (w, h, rgba) at its swap (rrun saves frames by the step running then)
    pub on_frame: Option<Box<dyn FnMut(u32, u32, &[u8])>>,
    /// widescreen's 4:3 pass: GL calls are dropped (0 returned) while set
    pub mute: bool,
    /// recorder mode (HFR rebuild, game thread): calls are recorded and sent as GlOut::Rec at the swap; texture uploads
    /// still go out as GlOut::Tex
    pub rec_mode: bool,
    /// the camera of the frame being recorded (set by the host before the picture draw)
    pub rec_cam: [i32; 6],
    /// vertex identity for tick interpolation (2026-11-24, HFR rebuild; scheme from BBLIT-Remaster's notes): per engine
    /// vertex-pool index (pool 0x734de0, 16 bytes per entry, 35000 entries; fill counter 0x623654) the writer's key
    /// (object / part / room pointer, tag in the low bits) and the index within that write; set by the host around the
    /// writer slots, cleared at each frame preparation
    pub pool_obj: Vec<u32>,
    /// BBLIT's vertex tag per pool entry (mark.h: 0 NONE, 1 BLOCK, 2 PART, 3 ACTOR, 4 SHADOW, 5 HUD3D, 6 BB, 7 TEXT, 8 OVL,
    /// 9 BARS, 10 HUDBAR), set by the writer slot over the range it fills (mark.c w_post); cleared per build
    pub pool_tag: Vec<u8>,
    /// BBLIT's recorder (BBGPU=1), its shadow GL state carried from step to step
    pub bbrec: Option<crate::bbsnap::Recorder>,
    pub pool_local: Vec<u16>,
    /// per pool index the part writer's caller (BBLIT mark.c by return address): 1 actor (0x44c4b0), 2 shadow (0x44bb50),
    /// 3 3D HUD (0x44b370), 4 other part (0x40e790); 0 = not a part
    pub pool_kind: Vec<u8>,
    /// keys of this frame's vertices in draw order (KEYSTAT diagnostics / the recorder)
    pub frame_keys: Vec<u64>,
    /// how often the drawn corners were thrown away because a picture did not end; the lists beside them begin anew then, too
    thrown: u32,
    /// the frame's vertex identities in vertex order, for crate::bblayers (retro-gl11 Vertex::src indexes it)
    pub layer_keys: Vec<u64>,
    /// pictures of this frame that were drawn without OpenGL (crate::direct)
    direct: crate::lists::Store,
    /// DRAWCHECK: Modern's recorder as it was when the picture began
    before: Option<crate::bbsnap::Recorder>,
    /// crate::bblayers::enabled() as of this frame's first vertex: a frame collects every identity or none
    pub layers_on: bool,
    /// the first recorded frame has arrived (rplay): the startup logos are over (crate::splash)
    pub splash_done: bool,
    /// the frame's colour scale before the per-texture exception (scale_for)
    pub scale_base: f32,
    /// inside a PS1-path primitive (rnPs1)
    ps1_path: bool,
    /// the startup-logo fill of the last pillarboxed plain frame: colour, left fill end, right fill start (output pixels)
    splash: Option<([f32; 3], u32, u32, u32, u32)>,
    /// the camera (0x52fce0, 8 words) when this frame's first actor vertex was drawn (crate::decal::classify_frame)
    frame_cam: Option<[u32; 8]>,
    /// the fog range D ([0x4efb40]) when this frame's first world vertex was drawn (BBLIT fog: 0.75 D .. D)
    frame_fog_d: Option<i32>,
    pf: PrimFacts,
    prev_keys: Option<std::collections::HashSet<u64>>,
    /// high resolution (step4/HIRES_HFR.md A, 2026-11-24): the size the game draws for (its client / wide output size);
    /// the renderer's internal size may be larger, and the game's viewport is scaled from this size to it at the swap
    pub base: Option<(u32, u32)>,
    /// set: GL output goes to this channel instead of `r` (the simulation thread of the two-thread rplay)
    pub sink: Option<std::sync::mpsc::Sender<GlOut>>,
    pub capture: bool,
    /// BBLIT probe.c c8_draw's `ours` for this step: skip flag 0x4b1d00 clear and prims 0x4e5e40 > 0 (set by the repaint)
    pub ours: bool,
    /// the build [0x4b18fc] last presented by the game thread's own swap (present once per new frame)
    last_build: Option<u32>,
    /// BBLIT bb_gl_sink: true only while the draw 0x4124b0 runs in an `ours` step; the recorder records only then, all
    /// other calls are the game's own frame (logos, loading pictures; 2026-11-27, advisor: the loading screens were lost)
    pub rec_window: bool,
}

/// GL names of the title's plaques / its menu panel pieces (shared: the HFR2 render thread replays the colour calls)
thread_local! { static PLAQUE_SCALE: std::cell::Cell<Option<f32>> = const { std::cell::Cell::new(None) }; }
// the depth-write switch as the game's (or the ordered drawing's) last glDepthMask left it
thread_local! { static DEPTH_WRITE: std::cell::Cell<bool> = const { std::cell::Cell::new(true) }; }
/// depth writes after a decal's glEnd: on, as before; inside the ordered drawing with room depth what the pass had set, or the
/// sprites after a glow left depth and hid farther walls (rc5 review)
fn mask_after_decal(room_depth: bool, pass_mask: bool) -> bool { !room_depth || pass_mask }
#[test]
fn decal_end_keeps_the_ordered_pass_mask() {
    assert!(mask_after_decal(false, false) && mask_after_decal(false, true));
    assert!(mask_after_decal(true, true) && !mask_after_decal(true, false));
}
thread_local! { static PLAQUE_PRIM: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
static PLAQUES: std::sync::Mutex<Vec<u32>> = std::sync::Mutex::new(Vec::new());
/// the title's copyright notice while its crisp replacement is in use (crate::menudraw::is_notice)
static NOTICES: std::sync::Mutex<Vec<u32>> = std::sync::Mutex::new(Vec::new());
/// the title's logo while our sharp picture of it is shown (crate::titlelogo)
static LOGOS: std::sync::Mutex<Vec<u32>> = std::sync::Mutex::new(Vec::new());
/// plaque texture sizes (name, w, h): the uv ends go to the edge texels' centres
static PLAQUE_WH: std::sync::Mutex<Vec<(u32, u32, u32)>> = std::sync::Mutex::new(Vec::new());
static PANELS: std::sync::Mutex<Vec<u32>> = std::sync::Mutex::new(Vec::new());
/// plaques replaced by the texture pack: drawn with their own colours (no PS1 2x)
static PACKED: std::sync::Mutex<Vec<u32>> = std::sync::Mutex::new(Vec::new());
/// textures uploaded converted to their PS1 colours (variant modes 0, 1, 3): BBLIT draws them in its PS1 path, whose gain is
/// ps1_gain 2.0 instead of ps1_light 1.8 (render.c: g = u_gain; title light beams measured: 98 = BBLIT)
static PS1VAR: std::sync::Mutex<Vec<u32>> = std::sync::Mutex::new(Vec::new());
/// the title's own menu frame under the port menu (2026-11-26 screenshot: two frames): its vertices are dropped
fn hide_panel(t: u32) -> bool { crate::menuhost::OPEN_FLAG.load(std::sync::atomic::Ordering::Relaxed) && set_has(&PANELS, t) }
fn set_has(s: &std::sync::Mutex<Vec<u32>>, n: u32) -> bool { s.lock().unwrap().contains(&n) }
/// a title plaque texture (the logo and menu panel art, crate::menudraw::is_plaque)
/// the title's logo or frame, which the PlayStation shows fully lit (crate::lettering::FULL_LIGHT); a texture pack's own picture stays as it is
/// (Modern's frame is larger than the game's, too, but it is the game's own, enlarged point by point)
pub fn is_fully_lit_tex(t: u32) -> bool { set_has(&PLAQUES, t) && (!set_has(&PACKED, t) || is_logo_tex(t) || is_panel_tex(t) && crate::menudraw::frame_is_the_games()) }
pub fn is_plaque_tex(t: u32) -> bool { set_has(&PLAQUES, t) }
thread_local! { static TITLE_NEAR_SAVED: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) }; }
/// a sampling request (set_nearest, rnNearest) while the title art's nearest override holds (TITLE_NEAR_SAVED): it becomes the
/// value given back at the next bind, so it is not lost (review 2026-12-21 nit 7); otherwise it applies at once
fn nearest_request(state: &mut bool, on: bool) {
    if TITLE_NEAR_SAVED.with(|c| c.get()).is_some() { TITLE_NEAR_SAVED.with(|c| c.set(Some(on))); } else { *state = on; }
}

#[cfg(test)]
mod nearest_request_tests {
    #[test]
    fn a_request_during_the_title_art_override_survives_the_next_bind() {
        let mut state = true;   // forced by the plaque's bind
        super::TITLE_NEAR_SAVED.with(|c| c.set(Some(false)));   // the value before the plaque
        super::nearest_request(&mut state, true);               // a draw option asks for nearest meanwhile
        let restored = super::TITLE_NEAR_SAVED.with(|c| c.take()).unwrap();   // the next bind gives the saved value back
        assert!(restored, "the request was lost: the next bind restores the pre-plaque value");
        let mut s2 = false; super::nearest_request(&mut s2, true); assert!(s2, "no override: applies at once");
    }
}

/// 9.7 part 2: the title menu's art (logo, plaque) is sampled nearest under Modern's title (TitleInputV2); TITLENEAREST=0 (DIAG) off
pub fn title_art_nearest(t: u32) -> bool {
    // not our logo: made nearest, a smaller picture loses whole rows and columns, and its outlines became uneven steps
    set_has(&PLAQUES, t) && !is_logo_tex(t) && sim::features::on(sim::features::Feature::TitleInputV2) && sim::env_var!("TITLENEAREST").as_deref() != Ok("0")
}
/// our sharp picture of the title's logo (crate::titlelogo)
pub fn is_logo_tex(t: u32) -> bool { set_has(&LOGOS, t) }
#[cfg(test)]
pub fn mark_logo_tex(t: u32, on: bool) { set_put(&LOGOS, t, on); set_put(&PLAQUES, t, on); }
/// a piece of the title's menu panel (the two 128x128 plaque textures; the snapshot path's draw needs it too)
pub fn is_panel_tex(t: u32) -> bool { set_has(&PANELS, t) }
#[cfg(test)]
pub fn mark_panel_tex(t: u32, on: bool) { set_put(&PANELS, t, on); }
#[cfg(test)]
pub fn mark_enlarged_frame_tex(t: u32, on: bool) { for s in [&PANELS, &PLAQUES, &PACKED] { set_put(s, t, on); } }
/// the game's next step deadline, slept to (the pacer's clock, renderhost::pacer_sleep, without its limiter check: the
/// game draws uncapped between steps); no usable deadline: 1 ms, so a skipped swap never spins
fn sleep_to_step(mem: &Mem) {
    if crate::sdlwin::fast_replay() && crate::sdlwin::replaying() || crate::sdlwin::vclock() { return; }
    let q = (mem.u32(0x4b1918) as u64 | (mem.u32(0x4b191c) as u64) << 32).max(1) as i128;
    let tpf = (mem.u32(0x7c95c8) as u64 | (mem.u32(0x7c95cc) as u64) << 32) as i64 as i128;
    let deadline = (mem.u32(0x7c95e8) as u64 | (mem.u32(0x7c95ec) as u64) << 32) as i64 as i128 + tpf;
    let remain = deadline - crate::sdlwin::raw_elapsed().as_nanos() as i128 * q / 1_000_000_000;
    let ns = if tpf > 0 && remain > 0 && remain <= 2 * tpf { (remain * 1_000_000_000 / q) as u64 } else { 1_000_000 };
    std::thread::sleep(std::time::Duration::from_nanos(ns));
}
/// presents of the whole process (game thread and render thread): count, summed ns, longest ns of the present call
pub static PRESENTS: [std::sync::atomic::AtomicU64; 3] = [const { std::sync::atomic::AtomicU64::new(0) }; 3];
/// one present into PRESENTS (the present call's time includes its vsync block); `GlHost::swaps` counts the game's
/// wglSwapBuffers calls instead, which are not presents in the threaded path (DM 2026-12-02)
fn count_present(t0: std::time::Instant) {
    use std::sync::atomic::Ordering::Relaxed;
    let ns = t0.elapsed().as_nanos() as u64;
    // LOADLOG: the presents within 2 s after a file open, with the time and the uploads since that open
    if sim::env_var!("LOADLOG").is_ok() {
        let since = crate::loadio::LAST_OPEN_MS.load(Relaxed);
        let now = t0_ms();
        if since != 0 && now.saturating_sub(since) < 2000 {
            eprintln!("[loadlog] present t {now} ms (+{} after the last open), call {:.1} ms, uploads so far {} ({:.1} ms)", now - since, ns as f64 / 1e6,
                crate::loadio::LOAD_UPLOADS[0].load(Relaxed), crate::loadio::LOAD_UPLOADS[1].load(Relaxed) as f64 / 1000.0);
        }
    }
    PRESENTS[0].fetch_add(1, Relaxed); PRESENTS[1].fetch_add(ns, Relaxed); PRESENTS[2].fetch_max(ns, Relaxed);
}
/// a box in the renderer's -1..1 coordinates that is in the picture: during the controller screen the game keeps its frame far below it, and
/// the Settings page that came back afterwards was drawn down there, without its frame on screen
fn on_picture(x0: f32, x1: f32, y0: f32, y1: f32) -> bool { x0 > -1.0 && x1 < 1.0 && y0 > -1.0 && y1 < 1.0 }
#[test]
fn a_frame_kept_outside_the_picture_is_not_measured() {
    assert!(on_picture(-0.906, 0.906, 0.126, 0.814));
    assert!(!on_picture(-0.3, 0.3, -16.5, -15.9) && !on_picture(-1.5, 0.2, 0.1, 0.8));
}
/// where the game draws the title's frame (menudraw::set_plaque_box): the title's Settings starts from this box
fn plaque_measure(v: &[Vertex], ops: &[Op], p: &[f32; 16], vp: (i32, i32, i32, i32)) {
    let (mut x0, mut x1, mut y0, mut y1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
    for o in ops { let Op::Draw(d) = o else { continue }; if !(d.key.textured && is_panel_tex(d.texture)) { continue; }
        for q in v.iter().skip(d.first as usize).take(d.count as usize) {
            let [x, y, z] = q.pos;
            let w = p[3] * x + p[7] * y + p[11] * z + p[15];
            let (nx, ny) = ((p[0] * x + p[4] * y + p[8] * z + p[12]) / w, (p[1] * x + p[5] * y + p[9] * z + p[13]) / w);
            x0 = x0.min(nx); x1 = x1.max(nx); y0 = y0.min(ny); y1 = y1.max(ny);
        } }
    if x1 - x0 < 1e-4 || y1 - y0 < 1e-4 || vp.2 <= 0 || vp.3 <= 0 || !on_picture(x0, x1, y0, y1) { return; }
    crate::menudraw::set_plaque_box(-y1 * 120.0, -y0 * 120.0, (x1 - x0) / 2.0 * 120.0 * vp.2 as f32 / vp.3 as f32);
}
/// the title's plaque moved onto the pause panel's rectangle on the plain renderer (rc4, hand-written, local model
/// unavailable, DM OK): bbgpu::title_panel_place's twin for the frames retro-gl11 draws. The plaque's vertices go to NDC
/// through the frame's projection (column-major GL; ortho or frustum, so x and y solve back with the vertex's own z and
/// w), are mapped from their bounding box onto the panel rectangle there, and set the overlay's light, box and
/// PLAQUE_DRAWN as BBLIT does. Off (New menus off): only the overlay light is reset, the frame stays the game's own.
fn title_plaque_place(v: &mut [Vertex], ops: &[Op], p: &[f32; 16], vp: (i32, i32, i32, i32)) {
    if !crate::menudraw::title_panel_on() {
        // phase A (2026-12-18): the game's own plaque stays where it
        // is; the overlay's letters fade with it (its vertex colour, the title's fade 0xff -> 0x10)
        let light = if sim::features::on(sim::features::Feature::TitleInputV2) || crate::menuhost::original_title() { ops.iter().filter_map(|o| match o { Op::Draw(d) if d.key.textured && is_panel_tex(d.texture) => Some(d.first as usize..(d.first + d.count) as usize), _ => None })
            .flatten().filter(|&i| i < v.len()).map(|i| v[i].color[0]).fold(None, |m: Option<f32>, c| Some(m.map_or(c, |m| m.max(c)))) } else { None };
        crate::menudraw::set_overlay_light(light.unwrap_or(1.0));
        if light.is_some() { plaque_measure(v, ops, p, vp); }
        return;
    }
    let idx: Vec<usize> = ops.iter().filter_map(|o| match o { Op::Draw(d) if d.key.textured && is_panel_tex(d.texture) => Some(d.first as usize..(d.first + d.count) as usize), _ => None })
        .flatten().filter(|&i| i < v.len()).collect();
    crate::menudraw::PLAQUE_DRAWN.store(!idx.is_empty(), std::sync::atomic::Ordering::Relaxed);
    if sim::env_var!("TITLELOG").is_ok() {
        thread_local! { static LAST: std::cell::Cell<usize> = const { std::cell::Cell::new(usize::MAX) }; }
        if LAST.with(|l| l.replace(idx.len())) != idx.len() { eprintln!("[titlelog] plain path: plaque verts {}", idx.len()); }
    }
    let light = idx.iter().map(|&i| v[i].color[0]).fold(0.0f32, f32::max);
    crate::menudraw::set_overlay_light(if idx.is_empty() { 1.0 } else { light });
    if idx.is_empty() { return; }
    // hidden under the port menu, as bbdraw skips it there (two frames otherwise)
    if crate::menuhost::OPEN_FLAG.load(std::sync::atomic::Ordering::Relaxed) { for &i in &idx { v[i].color[3] = 0.0; } return; }
    let clip = |q: [f32; 3]| { let [x, y, z] = q; (p[0] * x + p[4] * y + p[8] * z + p[12], p[1] * x + p[5] * y + p[9] * z + p[13], p[3] * x + p[7] * y + p[11] * z + p[15]) };
    let ndc: Vec<(f32, f32, f32)> = idx.iter().map(|&i| { let (x, y, w) = clip(v[i].pos); (x / w, y / w, w) }).collect();
    let (mut x0, mut x1, mut y0, mut y1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
    for &(x, y, _) in &ndc { x0 = x0.min(x); x1 = x1.max(x); y0 = y0.min(y); y1 = y1.max(y); }
    if x1 - x0 < 1e-4 || y1 - y0 < 1e-4 || p[0] == 0.0 || p[5] == 0.0 { return; }
    // the 4:3 panel inside the viewport (a wide viewport: narrower in NDC)
    let k = if vp.2 > 0 && vp.3 > 0 { (4.0 / 3.0) / (vp.2 as f32 / vp.3 as f32) } else { 1.0 };
    let half_x = 0.89625 * k;
    crate::menudraw::set_title_box(-y1.max(y0) * 120.0, (x1 - x0) / 2.0 * (143.4 / half_x));
    let f = crate::menudraw::panel_scale();
    let (tx, ty) = (half_x * f, 0.48 * f);
    let oy = crate::menudraw::panel_dy() / 120.0 * if y0 + y1 > 0.0 { -1.0 } else { 1.0 };
    let map = |q: f32, a: f32, b: f32, t: f32| -t + (q - a) / (b - a) * 2.0 * t;
    for (&i, &(nx, ny, w)) in idx.iter().zip(&ndc) {
        let (mx, my) = (map(nx, x0, x1, tx), map(ny, y0, y1, ty) + oy);
        let z = v[i].pos[2];
        v[i].pos[0] = (mx * w - p[8] * z - p[12]) / p[0];
        v[i].pos[1] = (my * w - p[9] * z - p[13]) / p[5];
    }
}
/// the GL name bit of a variant texture's unconverted copy (as the engine uploaded it; BBLIT's fragment shader converts)
pub const RAW_TEX: u32 = 0x4000_0000;
/// BBLIT's GPU path on (BBGPU=1, read at start): the swap also builds BBLIT's snapshot (GPU blend step 3)
pub static BBGPU: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
fn set_put(s: &std::sync::Mutex<Vec<u32>>, n: u32, on: bool) { let mut v = s.lock().unwrap(); v.retain(|&x| x != n); if on { v.push(n); } }
thread_local! { static PANELV: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
/// glClear count: the frame id for crate::decal's per-frame table
static DLF: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
impl GlHost {
    pub fn new(glslots_tsv: &str, r: Option<GlRenderer>) -> GlHost {
        let mut pairs: Vec<(u32, &str)> = Vec::new();
        for line in glslots_tsv.lines().skip(1) {
            let parts: Vec<&str> = line.split('\t').collect();
            if parts.len() == 2 {
                let slot = u32::from_str_radix(parts[0], 16).unwrap();
                assert!(slot % 4 == 0, "glhost: GL slot {slot:08x} not 4-byte aligned");
                pairs.push((slot, parts[1]));
            }
        }
        let slot_base = pairs.iter().map(|p| p.0).min().unwrap_or(0);
        let span = pairs.iter().map(|p| (p.0 - slot_base) / 4 + 1).max().unwrap_or(0) as usize;
        let mut slot_ids = vec![NO_SLOT; span];
        let mut slot_names: Vec<&'static str> = Vec::new();
        for (slot, name) in pairs {
            let name = intern(name);
            let id = match slot_names.iter().position(|n| *n == name) { Some(i) => i, None => { slot_names.push(name); slot_names.len() - 1 } };
            // a later row for the same slot wins, as the HashMap insert did
            slot_ids[((slot - slot_base) / 4) as usize] = id as u16;
        }
        let call_counts = vec![0; slot_names.len()];
        GlHost {
            state: State::new(),
            r,
            slot_ids,
            slot_base,
            slot_names,
            call_counts,
            last_frame: None,
            swaps: 0,
            on_frame: None,
            mute: false,
            rec_mode: false,
            rec_cam: [0; 6],
            pool_obj: vec![0; 35016],
            pool_tag: vec![0; 35016],
            bbrec: None,
            pool_local: vec![0; 35016],
            pool_kind: vec![0; 35016],
            frame_keys: Vec::new(),
            thrown: 0,
            layer_keys: Vec::new(),
            direct: Default::default(),
            before: None,
            layers_on: crate::bblayers::enabled(),
            splash_done: false,
            scale_base: 1.0,
            ps1_path: false,
            splash: None,
            frame_cam: None,
            frame_fog_d: None,
            pf: PrimFacts::default(),
            prev_keys: None,
            base: None,
            sink: None,
            capture: false,
            ours: false,
            last_build: None,
            rec_window: false,
        }
    }

    pub fn is_gl_slot(&self, slot: u32) -> bool {
        self.slot_id(slot).is_some()
    }
    #[inline]
    fn slot_id(&self, slot: u32) -> Option<usize> {
        let d = slot.wrapping_sub(self.slot_base);
        if d % 4 != 0 { return None; }
        match self.slot_ids.get((d / 4) as usize) { Some(&id) if id != NO_SLOT => Some(id as usize), _ => None }
    }
    /// GL calls so far by name (diagnostics): only names called at least once, in name order
    pub fn counts(&self) -> std::collections::BTreeMap<&'static str, u32> {
        self.slot_names.iter().zip(&self.call_counts).filter(|(_, &c)| c > 0).map(|(&n, &c)| (n, c)).collect()
    }
    pub fn clear_counts(&mut self) { self.call_counts.iter_mut().for_each(|c| *c = 0); }

    /// render thread: apply one message from the simulation thread's sink to this host's renderer
    pub fn apply(&mut self, out: GlOut) {
        let Some(r) = self.r.as_mut() else { return };
        match out {
            GlOut::Tex { name, w, h, rgba } => { let _ = r.tex_image(name, w, h, &rgba); }
            GlOut::Del(name) => r.delete_texture(name),
            GlOut::Rec { .. } => {}   // replayed by the render thread (rplay)
            GlOut::Frame { v, ops, proj, vp: (x, y, w, h), base } => {
                let vp = match base {
                    Some((bw, bh)) if bw > 0 && bh > 0 && r.internal_size() != (bw, bh) => {
                        let (iw, ih) = r.internal_size();
                        let (sx, sy) = (iw as f64 / bw as f64, ih as f64 / bh as f64);
                        ((x as f64 * sx).round() as i32, (y as f64 * sy).round() as i32, (w as f64 * sx).round() as i32, (h as f64 * sy).round() as i32)
                    }
                    _ => (x, y, w, h),
                };
                r.frame(&v, &ops, &proj, vp);
                crate::menudraw::draw(r); crate::padglyph::draw(r);   // the port settings menu overlay (PLAN 7d)
                let pt = std::time::Instant::now();
                let res = present_splash(r, &mut self.splash, !image_frame(&v), vp, image_band(&v, &proj), self.capture);
                if res.is_ok() { count_present(pt); }
                if let Ok(Some(img)) = &res { self.last_frame = Some((img.width, img.height, img.rgba.clone())); }   // FRAMESHOT
                self.swaps += 1; sim::stephash_port::note_swap();
                crate::lists::give_back((v, ops));
            }
        }
    }
    pub fn call(&mut self, mem: &Mem, slot: u32, w: &[u32]) -> u32 {
        // LOADLOG (diagnostic, 2026-12-02: the loading picture stays ~280 ms against the original's ~90): the texture
        // uploads since the last file open, counted and timed (crate::loadio::LOAD_UPLOADS, printed with each present)
        if sim::env_var!("LOADLOG").is_ok() && self.slot_id(slot).is_some_and(|i| self.slot_names[i] == "glTexImage2D") {
            let t = std::time::Instant::now();
            let r = self.call_body(mem, slot, w);
            crate::loadio::LOAD_UPLOADS[0].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            crate::loadio::LOAD_UPLOADS[1].fetch_add(t.elapsed().as_micros() as u64, std::sync::atomic::Ordering::Relaxed);
            return r;
        }
        self.call_body(mem, slot, w)
    }
    fn call_body(&mut self, mem: &Mem, slot: u32, w: &[u32]) -> u32 {
        if self.mute { return 0; }
        let Some(id) = self.slot_id(slot) else { panic!("glhost: unmapped GL slot {slot:08x}") };
        let name: &'static str = self.slot_names[id];
        // the game's own menu text under the port menu (finding 11, DM 2026-12-05): the game builds it as the original does
        // (its script actions and 0x44cfa0 run unchanged, so the state matches); only its glyph vertices (the text writer's
        // tag 7) are not drawn while the port menu replaces the game's
        if name == "glVertex3fv" && (crate::menuhost::HIDE_TEXT.load(std::sync::atomic::Ordering::Relaxed) || crate::menuhost::PAUSE_HIDE.load(std::sync::atomic::Ordering::Relaxed)) {
            let p = w[0];
            let tag = if (0x734de0..0x7bd960).contains(&p) && (p - 0x734de0) & 15 == 0 { self.pool_tag.get(((p - 0x734de0) >> 4) as usize).copied() } else { None };
            // PAUSELOG (diagnostic): the vertices seen while hiding, by pool tag, once per change of the counts
            if sim::env_var!("PAUSELOG").is_ok() { crate::menuhost::hide_seen(tag); }
            if tag == Some(7) { return 0; }
        }
        // TEXTDRAWN (diagnostic): the game's own letters that are drawn, per step; none may be while the overlay draws them
        if name == "glVertex3fv" && sim::env_var!("TEXTDRAWN").is_ok() {
            let p = w[0];
            if (0x734de0..0x7bd960).contains(&p) && (p - 0x734de0) & 15 == 0 && self.pool_tag.get(((p - 0x734de0) >> 4) as usize) == Some(&7) { crate::menuhost::text_drawn(); }
        }
        // the original's wglSwapBuffers waits for the display's refresh (vsync); ours does not, so loops that draw while
        // they wait on the clock (the startup logos' 3 s waits) would spin: wait out the refresh here (real time only)
        if name == "wglSwapBuffers" { crate::sdlwin::swap_pace(); }
        // the PS1 preset (PLAN 7c, Research F15), set at each frame's clear: point sampling; the PS1's 2x texture
        // modulation (vertex / 128 vs the PC's / 256) in gameplay only, cutscenes (letterbox counter game+0x10076) keep
        // the PC lighting
        if name == "glClear" { DLF.fetch_add(1, std::sync::atomic::Ordering::Relaxed); }
        // PS1 brightness outside the PS1 style (settings ps1_light, on by default; BBLIT-Remaster's ps1_light=18): world
        // vertex colours x 1.8 in gameplay, 2D/sprites unchanged (the state scales only vertices with a z); PS1LIGHT=0 = off
        // R2 (2026-11-30): decided at every frame's clear, 1.0 when the conditions fail (it was only ever set to 1.8, so a
        // loading picture inherited the scene before it: brightness differed per picture and per path)
        if name == "glClear" && !PS1.load(std::sync::atomic::Ordering::Relaxed) { self.set_color_scale(1.0); }
        if name == "glClear" && !PS1.load(std::sync::atomic::Ordering::Relaxed) && sim::features::on(sim::features::Feature::Ps1Light)
            && sim::env_var!("PS1LIGHT").as_deref() != Ok("0")
            // only in BBLIT's steps (`ours`): the game's own frames (logos, loading pictures) are never brightened in BBLIT
            // (2026-11-27: checked on every loading picture; the docks picture came out x1.53)
            && self.ours
            // not on the startup logos (2026-11-26: they were too bright; they come before the title scene loads)
            && (crate::menuhost::IN_LEVEL.load(std::sync::atomic::Ordering::Relaxed) || crate::menuhost::title_loaded()) {
            // BBLIT applies it to all world geometry (title scene and cutscenes too); only the title's plaques stay neutral
            // (below, at the plaque's vertices; 2026-11-26)
            self.set_color_scale(1.8);
        }
        // the PS1 semi-transparency modes (crate::ps1blend): the PS1 style and, by default, the playable build (BBLIT parity)
        if name == "glClear" { crate::ps1blend::frame_start(self); }
        // ORIGNEAREST (DIAG, MENU-HIRES 12.8 k = 1 check): the game's own frame sampled nearest, so the Original's text can be compared
        // pixel for pixel with Modern's overlay (which draws the glyph art nearest by design); a player's build never reads it
        if name == "glClear" { if let Some(prev) = TITLE_NEAR_SAVED.with(|c| c.take()) { self.state.nearest = prev; } }
        if name == "glClear" && sim::env_var!("ORIGNEAREST").is_ok() { self.state.nearest = true; }
        if name == "glClear" && PS1.load(std::sync::atomic::Ordering::Relaxed) {
            let game = mem.u32(0x52fd00);
            let cut = game != 0 && mem.u8(game + 0x10076) != 0 || !crate::menuhost::IN_LEVEL.load(std::sync::atomic::Ordering::Relaxed);
            // PS1NEAREST / PS1SCALE / PS1SNAP = 0 (diagnostics, 2026-11-25): one part of the preset off
            let off = |v: Result<&str, ()>| v == Ok("0");
            if off(sim::env_var!("PS1NEAREST")) { self.state.nearest = false; } else { self.set_nearest(false); }
            // the 2x modulation only in BBLIT's steps: the game's own frames (loading pictures) keep their colours (2026-11-27)
            self.set_color_scale(if cut || off(sim::env_var!("PS1SCALE")) || !self.ours { 1.0 } else { 2.0 });
            // integer vertex positions on the game's screen (the PS1's vertex snapping)
            let snap = !off(sim::env_var!("PS1SNAP"));
            self.state.snap = snap;
        }
        self.call_counts[id] += 1;
        if crate::piecelog::on() { self.log_piece(mem, name, w); }
        if name.starts_with("glColor") && sim::env_var!("PANELLOG").is_ok() && set_has(&PLAQUES, self.state.bound_texture()) { eprintln!("PCOL {name} {:x?}", w); }
        // GLPROG=<n> (diagnostics, hand-written): every n GL calls, the entry counts of the texture path so far
        if let Some(every) = sim::env_var!("GLPROG").ok().and_then(|v| v.parse::<u32>().ok()) {
            let tot: u32 = self.call_counts.iter().sum();
            if tot % every.max(1) == 0 {
                let e = sim::gen::ENTRIES.with(|e| e.borrow().as_ref().map(|m| [0x422a40u32, 0x423490, 0x421770, 0x420d10, 0x4238e0].map(|f| m.get(&f).copied().unwrap_or(0))));
                eprintln!("GLPROG {tot} calls, last {name}, entries 422a40/423490/421770/420d10/4238e0 = {e:?}");
            }
        }
        // GLLOG=<n> (diagnostics, hand-written): the first n calls with their words (floats shown as f32)
        if let Some(n) = sim::env_var!("GLLOG").ok().and_then(|v| v.parse::<u32>().ok()) {
            let tot: u32 = self.call_counts.iter().sum();
            if tot <= n { eprintln!("GLLOG {tot} {name} {:x?} f{:?}", w, w.iter().take(4).map(|&x| f32::from_bits(x)).collect::<Vec<_>>()); }
        }
        // GLREC=<dir> (hand-written, 2026-11-24): the whole stream as text for the Mesa GL replayer (tools/glreplay.c):
        // one line per call `<name> <hex words>`; glVertex3fv as `glVertex3f` with its three float words; texture
        // images as `IMG <name> <w> <h> <file>` (RGBA8, written next to the stream) right after their glTexImage2D
        if name == "glTexImage2D" && sim::env_var!("TEXWHO").is_ok() { eprintln!("TEXWHO {}x{} src {:#x} calls {:x?}", w[3], w[4], w[8], sim::gen::CALLS.with(|c| c.borrow().clone())); eprintln!("  clut {:02x?} out {:02x?} 4ac034 {:#x} mode {:#x} flag {:#x} 4b5b40 {:02x?}", (0..64).map(|k| mem.u8(0x548c80 + k)).collect::<Vec<_>>(), (0..48).map(|k| mem.u8(w[8] + k)).collect::<Vec<_>>(), mem.u32(0x4ac034), mem.u8(0x52fd72 + 0x10a * 0x18), mem.u8(0x52fd69 + 0x10a * 0x30), (0..256).step_by(16).map(|k| mem.u8(0x4b5b40 + k)).collect::<Vec<_>>()); }
        if let Ok(d) = sim::env_var!("GLREC") {
            use std::io::Write;
            let mut f = std::fs::OpenOptions::new().create(true).append(true).open(format!("{d}/stream.txt")).unwrap();
            if name == "glVertex3fv" {
                let p = w[0];
                let _ = writeln!(f, "glVertex3f {:08x} {:08x} {:08x}", mem.u32(p), mem.u32(p + 4), mem.u32(p + 8));
            } else {
                let _ = writeln!(f, "{} {}", name, w.iter().map(|x| format!("{x:08x}")).collect::<Vec<_>>().join(" "));
            }
            if name == "glTexImage2D" && w[0] == 0x0DE1 && w[1] == 0 && w[7] == 0x1401 && (w[6] == 0x1908 || w[6] == 0x1907) {
                let (tw, th) = (w[3], w[4]); let bpp = if w[6] == 0x1908 { 4 } else { 3 };
                let mut px: Vec<u8> = (0..tw * th * bpp).map(|i| mem.u8(w[8] + i)).collect();
                if bpp == 3 { px = GlRenderer::rgb_to_rgba(&px); }
                let tn = self.state.bound_texture();
                let file = format!("{d}/tex_{}_{}.rgba", tn, self.counts().get("glTexImage2D").copied().unwrap_or(0));
                std::fs::write(&file, &px).unwrap();
                let _ = writeln!(f, "IMG {} {} {} {}", tn, tw, th, file);
            }
        }
        // BBLIT's recorder shadows the GL state from start-up (glrec.c capture_state, hooks installed at LateInit): before the
        // recorder mode starts (the game's init sets depth test, depth / alpha functions, the projection), the state calls
        // go to the snapshot recorder too (2026-11-27, single build: the init's depth test was missing from the snapshots)
        if (!self.rec_mode || !self.rec_window) && BBGPU.load(std::sync::atomic::Ordering::Relaxed) && matches!(name, "glEnable" | "glDisable" | "glBlendFunc" | "glAlphaFunc"
            | "glDepthFunc" | "glShadeModel" | "glMatrixMode" | "glLoadIdentity" | "glOrtho" | "glBindTexture" | "glColor3f" | "glColor4f" | "glTexCoord2f") {
            self.bbrec.get_or_insert_with(Default::default).call(name, w, None);
        }
        // recorder mode: inside BBLIT's record window every call is recorded; texture uploads also run now (sink), the swap
        // sends the recording. Outside the window the calls are the game's own frame (state machine below).
        if self.rec_mode && !self.ours && name == "wglSwapBuffers" {
            // BBLIT: a step without `ours` publishes no snapshot and the engine's own swap is shown: our plain frame
            return self.exec(mem, name, w);
        }
        if self.rec_mode && (self.rec_window || name == "wglSwapBuffers") {
            match name {
                "glTexImage2D" | "glDeleteTextures" | "glGenTextures" | "glTexParameterf" | "glTexParameteri" => return self.exec(mem, name, w),
                "glBindTexture" => { self.rec_feed(name, w, None); return self.exec(mem, name, w); }
                "glVertex3fv" => {
                    let p = w[0];
                    let _ = self.exec(mem, name, w);   // the key (frame_keys) and the state vertex (discarded at the swap)
                    let key = self.frame_keys.last().copied().unwrap_or(0);
                    if let Ok(l) = sim::env_var!("HIDETEX") { let t = self.state.bound_texture(); if l.split(',').any(|x| x.trim().parse::<u32>().ok() == Some(t)) { return 0; } }
                    // w[3] = BBLIT's tag (pool vertex: its writer's; outside the pool: 15 IMM, glrec.c)
                    let pi = if (0x734de0..0x7bd960).contains(&p) && (p - 0x734de0) & 15 == 0 { Some(((p - 0x734de0) >> 4) as usize) } else { None };
                    let tag = pi.map_or(15, |i| self.pool_tag.get(i).copied().unwrap_or(0) as u32);
                    // w[4] = BBLIT's vertex flags (glrec.h BB_VF_NOFOG 1, BB_VF_SKY 2) from the writer's actor flags (pool_kind 0x20 / 0x10)
                    let kf = pi.map_or(0, |i| self.pool_kind.get(i).copied().unwrap_or(0));
                    let vf = (kf & 0x20 != 0) as u32 | ((kf & 0x10 != 0) as u32) << 1;
                    let (x, y, _) = self.pool_vertex(mem, p);
                    let (z, k) = (crate::decal::LAST_Z.with(|c| c.get()), if key > 1 { key } else { 0 });
                    self.rec_feed("glVertex3f", &[], Some((x, y, z, tag as u8, k, vf as u8)));
                    return 0;
                }
                "wglSwapBuffers" => {
                    // BBLIT glrec.c bb_rec_publish: the step's snapshot, recorded call by call (rec_feed)
                    let mut snap = if BBGPU.load(std::sync::atomic::Ordering::Relaxed) { Some(Box::new(self.bbrec.get_or_insert_with(Default::default).take())) } else { None };
                    if let Some(s) = &snap { crate::lists::note_recorded(s.verts.len(), s.overflow); }
                    let cam8 = self.frame_cam.take();
                    let fog_d = self.frame_fog_d.take();   // of this picture alone: the next may be another level's
                    if sim::env_var!("CAMLOG").is_ok() { eprintln!("[cam8] {}", cam8.is_some()); }
                    // the snapshot's per-step fields and BBLIT's push-out (it reads the live actors, so here on the game thread)
                    if let Some(sn) = snap.as_mut() {
                        sn.build = mem.u32(0x4b18fc);
                        sn.t = t0().elapsed().as_secs_f64();
                        sn.level_gen = crate::renderhost::LEVEL_GEN.load(std::sync::atomic::Ordering::Relaxed);
                        sn.cam8 = cam8;
                        if sim::env_var!("BBSNAPLOG").is_ok() { eprintln!("[bbsnap] swap cam {} verts {}", cam8.is_some(), sn.verts.len()); }
                        let p = mem.u32(0x4b324c);
                        if p > 0x10000 { sn.ply = [mem.i32(p + 0xe4) as f64, mem.i32(p + 0xe8) as f64, mem.i32(p + 0xec) as f64]; }
                        let cam = cam8.and_then(|w| crate::spin::Cam::from_words(&w));
                        let (d, parts) = crate::bbgpu::pu_compute(mem, sn, cam.as_ref(), sim::env_var!("PUSHR").ok().and_then(|v| v.parse().ok()).unwrap_or(50.0));
                        sn.pu_d = d; sn.pu_parts = parts;
                        sn.variants = scan_variants(mem);
                        let g = mem.u32(0x52fd00);
                        sn.level = if g != 0 { Some(mem.u32(g + 0x10000)) } else { None };
                        sn.paused = mem.u8(0x4b226c) != 0;
                        sn.fog_d = fog_d.filter(|&d| d > 0 && sim::env_var!("FOG").as_deref() == Ok("1")).map_or(0.0, |d| d as f64);
                        // our Hor+ expands 3D x by xscale3d (aspect / 4:3); BBLIT's F_cull is the camera's compression, its inverse
                        sn.fcull = if self.state.xscale3d > 1.0 { 1.0 / self.state.xscale3d as f64 } else { 1.0 };
                    }
                    let hz = { let g = mem.u32(0x52fd00); let p = mem.u32(0x4b324c); (if g != 0 { mem.u32(g + 0x10000) } else { 0 }, if p > 0x10000 { mem.i32(p + 0xe8) } else { 0 }, crate::renderhost::LEVEL_GEN.load(std::sync::atomic::Ordering::Relaxed)) };
                    let _ = self.state.take_frame(); self.direct.clear(); self.frame_keys.clear(); self.layer_keys.clear(); self.layers_on = crate::bblayers::enabled();
                    self.ours = false;
                    let xs = self.state.xscale3d;
                    if let Some(sk) = self.sink.as_ref() { let build = mem.u32(0x4b18fc); let _ = sk.send(GlOut::Rec { cam: self.rec_cam, base: self.base, xs, cam8, hz, build, snap }); }
                    self.swaps += 1; sim::stephash_port::note_swap();
                    return 0;
                }
                _ => { self.rec_feed(name, w, None); return self.exec(mem, name, w); }
            }
        }
        self.exec(mem, name, w)
    }
    /// PIECELOG: this call for the list of drawn pieces (reads only)
    fn log_piece(&self, mem: &Mem, name: &str, w: &[u32]) {
        match name {
            "glVertex3fv" => {
                let p = w[0];
                let (x, y, z) = self.pool_vertex(mem, p);
                let owner = if (0x734de0..0x7bd960).contains(&p) && (p - 0x734de0) & 15 == 0 {
                    let i = ((p - 0x734de0) >> 4) as usize;
                    crate::piecelog::Owner { obj: self.pool_obj.get(i).copied().unwrap_or(0), local: self.pool_local.get(i).copied().unwrap_or(0),
                        tag: self.pool_tag.get(i).copied().unwrap_or(0), kind: self.pool_kind.get(i).copied().unwrap_or(0) }
                } else { crate::piecelog::Owner { tag: 15, ..Default::default() } };
                crate::piecelog::vertex([x, y, z], owner);
            }
            "glTexImage2D" => {
                let texel = match w[6] { 0x1908 => 4, 0x1907 => 3, _ => 0 };
                crate::piecelog::upload(self.state.bound_texture(), w[3], w[4], (0..w[3] * w[4] * texel).map(|i| mem.u8(w[8] + i)));
            }
            "wglSwapBuffers" => crate::piecelog::swap(mem.u32(0x4b18fc)),
            _ => crate::piecelog::call(name, w, [self.state.blend_mode as u32, self.state.color_scale.to_bits(), self.state.xscale3d.to_bits()]),
        }
    }
    /// host draw option: the following draws sample nearest-neighbour (pixel-art sprites, the title restyle's icons);
    /// travels in the recorded stream as the pseudo call rnNearest so the render thread's replay applies it too
    pub fn set_nearest(&mut self, on: bool) {
        let on = on || PS1.load(std::sync::atomic::Ordering::Relaxed);   // the PS1 preset samples everything nearest
        nearest_request(&mut self.state.nearest, on);
    }
    /// host draw option: the blend override of the following draws (the PS1 preset's modes, crate::ps1blend); pseudo
    /// call rnBlend; 0xff = none
    pub fn set_blend_mode(&mut self, m: u8) {
        self.state.blend_mode = m;
    }
    /// host draw option: RGB factor on 3D vertices (the PS1 preset's 2x modulation in gameplay); pseudo call rnColorScale
    pub fn set_color_scale(&mut self, k: f32) {
        self.scale_base = k;
        self.state.color_scale = self.scale_for(self.state.bound_texture());
    }
    /// a vertex with its key: billboards (tag 2) and the 3D HUD (tag 3) keep the neutral colour (BBLIT: sprites v_spr and
    /// screen geometry v_w <= 0 get neither ps1_light nor the PS1 gain; audit B5)
    /// a vertex read through its pointer, for both paths (state machine and recorder). The title's crisp copyright notice gets
    /// its black bar across the whole output (2026-12-22): its quad's corners 0-3 and 1-2 are the horizontal edges, and
    /// each corner moves out along its edge as the replacement picture is widened
    fn pool_vertex(&self, mem: &Mem, p: u32) -> (f32, f32, f32) {
        let at = |p: u32| [mem.f32(p), mem.f32(p + 4), mem.f32(p + 8)];
        let v = at(p);
        if (0x734de0..0x7bd960).contains(&p) && (p - 0x734de0) & 15 == 0 && set_has(&NOTICES, self.state.bound_texture()) {
            let i = self.pool_local.get(((p - 0x734de0) >> 4) as usize).map_or(4, |&i| i as i32);
            if (0..4).contains(&i) { let [x, y, z] = crate::menudraw::notice_corner(v, at(p.wrapping_add_signed(16 * (3 - 2 * i)))); return (x, y, z); }
        }
        (v[0], v[1], v[2])
    }
    fn vertex_keyed(&mut self, x: f32, y: f32, z: f32, key: u64) {
        // the vertex's identity for crate::bblayers (not uploaded; 0 / 1 = none)
        if self.layers_on { self.state.vertex_src = self.layer_keys.len() as u32; self.layer_keys.push(if key > 1 { key } else { 0 }); }
        let tag = if key > 1 { (key >> 16) & 3 } else { 0 };
        if (tag == 2 || tag == 3) && self.state.color_scale != 1.0 && sim::env_var!("SPRLIGHT").as_deref() != Ok("1") {
            let k = self.state.color_scale;
            self.state.color_scale = 1.0;
            self.state.vertex(x, y, z);
            self.state.color_scale = k;
        } else {
            self.state.vertex(x, y, z);
        }
        self.state.vertex_src = u32::MAX;
    }
    /// the colour scale for draws with texture `t`: the frame's; with the PS1 brightness (1.8, BBLIT ps1_light) a primitive in
    /// BBLIT's PS1 path (crate::primsort rnPs1: abr >= 0) gets its gain 2.0 (ps1_gain 20)
    fn scale_for(&self, _t: u32) -> f32 {
        if self.scale_base == 1.8 && self.ps1_path { 2.0 } else { self.scale_base }
    }
    /// draws a frame (vertices and ops from the state machine) and presents it: the viewport scaled to the internal size
    /// by `base`, the port menu overlay, the splash, the capture callback (the swap's present; also retained replay)
    /// BBLIT glrec.c: a recorded call straight into the snapshot recorder (vertex = x, y, z, BBLIT tag, key, vertex flags)
    fn rec_feed(&mut self, name: &str, w: &[u32], v: Option<(f32, f32, f32, u8, u64, u8)>) {
        if !BBGPU.load(std::sync::atomic::Ordering::Relaxed) { return; }
        let vert = v.map(|(x, y, z, tag, k, vf)| { let (obj, local) = if k > 1 { ((k >> 16) as u32, k as u16) } else { (0, 0) }; (x, y, z, tag, obj, local, vf) });
        self.bbrec.get_or_insert_with(Default::default).call(name, w, vert);
    }
    /// present once per new game frame (Original's game-thread path; DM 2026-12-02, the N150's Vulkan blocks): the game
    /// redraws uncapped between its 30 Hz steps, so a swap of the build already presented shows nothing new; it is not
    /// presented and the loop sleeps to the step deadline instead of blocking in the present. Presented anyway while our
    /// animated overlays are up (title menu, pause menu: display-rate animation, DM decision (b)), inside a load (0x42e7a0)
    /// and while the loading picture waits for its hold (LOADPIC), so those paths stay as they were. Real time only (the
    /// gates' harnesses compare every swap). PRESENTALL=1: off.
    fn same_frame(&mut self, mem: &Mem) -> bool {
        let build = mem.u32(0x4b18fc);
        let skip = crate::sdlwin::active() && self.last_build == Some(build) && sim::env_var!("PRESENTALL").is_err() && !crate::menudraw::overlay_animating()
            && crate::menuhost::LOADPIC.lock().unwrap().is_none() && !sim::gen::CALLS.with(|c| c.borrow().contains(&0x42e7a0));
        if skip { sleep_to_step(mem); } else { self.last_build = Some(build); }
        skip
    }
    /// a frame without the game's drawing (the port's language screen draws over it), by the path of the game's plain frames
    pub fn present_blank(&mut self) {
        match self.sink.as_ref() {
            Some(s) => { let _ = s.send(GlOut::Frame { v: Vec::new(), ops: Vec::new(), proj: self.state.matrix(0x1701), vp: self.state.viewport_rect(), base: self.base }); }
            None => self.present_frame(&[], &[]),
        }
    }
    pub fn present_frame(&mut self, v: &[retro_gl11::state::Vertex], ops: &[retro_gl11::state::Op]) {
        let Some(r) = self.r.as_mut() else { return };
        let (x, y, w, h) = self.state.viewport_rect();
        let vp = match self.base {
            Some((bw, bh)) if bw > 0 && bh > 0 && r.internal_size() != (bw, bh) => {
                let (iw, ih) = r.internal_size();
                let (sx, sy) = (iw as f64 / bw as f64, ih as f64 / bh as f64);
                ((x as f64 * sx).round() as i32, (y as f64 * sy).round() as i32, (w as f64 * sx).round() as i32, (h as f64 * sy).round() as i32)
            }
            _ => (x, y, w, h),
        };
        r.frame(v, ops, &self.state.matrix(0x1701), vp);
        crate::menudraw::draw(r); crate::padglyph::draw(r);   // the port settings menu overlay (PLAN 7d)
        let proj = self.state.matrix(0x1701);
        // FRAMESHOT=<dir>:<s>,... (test aid) on the frames the game thread presents itself (Original), as <dir>/orig_<s>.rgba
        let shot = sim::env_var!("FRAMESHOT").ok().and_then(|v| { let (d, l) = v.split_once(':')?; let t = crate::sdlwin::diag_elapsed().as_secs_f64();
            thread_local! { static DONE: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) }; }
            l.split(',').find(|x| x.parse::<f64>().is_ok_and(|s| t >= s) && !DONE.with(|dn| dn.borrow().iter().any(|y| y == x))).map(|x| { DONE.with(|dn| dn.borrow_mut().push(x.to_string())); (d.to_string(), x.to_string()) }) });
        let pt = std::time::Instant::now();
        // FRAMESTEPS=<dir>:<step>,... (test aid, 2026-12-02): the first frame presented at or after those main-loop steps,
        // as <dir>/step_<n>.rgba (step-exact, for comparing two runs of the same scene, e.g. present-once vs PRESENTALL)
        let shot = shot.or_else(|| sim::env_var!("FRAMESTEPS").ok().and_then(|v| { let (d, l) = v.split_once(':')?; let t = if sim::env_var!("FRAMESTEPS_STEPHASH").is_ok() { sim::stephash_port::CURRENT.load(std::sync::atomic::Ordering::Relaxed) } else { crate::sdlwin::STEP.load(std::sync::atomic::Ordering::Relaxed) };
            if t == u32::MAX { return None; }   // (FRAMESTEPS_STEPHASH: the parity runner's step index, none before the first record)
            thread_local! { static DONE: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) }; }
            l.split(',').find(|x| x.parse::<u32>().is_ok_and(|s| t >= s) && !DONE.with(|dn| dn.borrow().iter().any(|y| y == x))).map(|x| { DONE.with(|dn| dn.borrow_mut().push(x.to_string())); (d.to_string(), format!("s{x}")) }) }));
        let res = present_splash(r, &mut self.splash, !image_frame(v), vp, image_band(v, &proj), self.capture || shot.is_some());
        if res.is_ok() { count_present(pt); }
        match res {
            Ok(Some(img)) => {
                if let Some((d, x)) = &shot { let n = if let Some(st) = x.strip_prefix('s') { format!("step_{st}") } else { format!("orig_{x}") }; let _ = std::fs::write(format!("{d}/{n}.rgba"), &img.rgba); let _ = std::fs::write(format!("{d}/{n}.txt"), format!("{} {}", img.width, img.height)); }
                if let Some(cb) = self.on_frame.as_mut() { cb(img.width, img.height, &img.rgba); } self.last_frame = Some((img.width, img.height, img.rgba)) }
            _ => {}
        }
    }
    fn exec(&mut self, mem: &Mem, name: &str, w: &[u32]) -> u32 {
        match name {
            "rnNearest" => { nearest_request(&mut self.state.nearest, w.first().is_some_and(|&v| v != 0)); return 0; }
            "rnBlend" => { self.state.blend_mode = w.first().map_or(0xff, |&v| v as u8); return 0; }
            "rnGhost" => { return 0; }
            "rnFogCopy" => { self.state.fog_copy(); return 0; }
            "rnFogOn" => { self.state.fog = (w.len() == 2).then(|| (f32::from_bits(w[0]), f32::from_bits(w[1]))); return 0; }
            "rnFogOff" => { self.state.fog = None; return 0; }
            // the late shadow pass (crate::primsort::sort_frame_late): 0 off, 1 mark, 2 only where marked, 3 clear
            // BBLIT trans: polygon offset (-1, -4) for the translucent world and list 4 (crate::primsort)
            "rnPs1" => { self.ps1_path = w.first().is_some_and(|&v| v != 0); self.state.color_scale = self.scale_for(self.state.bound_texture()); return 0; }
            "rnTrans" => { self.state.offset = w.first().is_some_and(|&v| v != 0); return 0; }
            "rnStencil" => { match w.first().copied().unwrap_or(0) { 3 => self.state.stencil_clear(), m => self.state.stencil = m as u8 } return 0; }
            "rnClamp" => { self.state.clamp = w.first().is_some_and(|&v| v != 0); return 0; }   // the ghost-face marker (rplay draws the faces there)
            "rnSnap" => { self.state.snap = w.first().is_some_and(|&v| v != 0); return 0; }
            "rnColorScale" => { self.scale_base = w.first().map_or(1.0, |&v| f32::from_bits(v)); self.state.color_scale = self.scale_for(self.state.bound_texture()); return 0; }
            "glEnable" => {
                if w[0] == 0x0B71 && sim::env_var!("NODEPTH").is_ok() { return 0; }   // diagnostics (hand-written)
                self.state.enable(w[0]);
                0
            }
            "glDisable" => {
                self.state.disable(w[0]);
                0
            }
            "glBlendFunc" => {
                self.state.blend_func(w[0], w[1]);
                0
            }
            "glAlphaFunc" => {
                self.state.alpha_func(w[0], f32::from_bits(w[1]));
                0
            }
            "glDepthFunc" => {
                self.state.depth_func(w[0]);
                0
            }
            "glDepthMask" => {
                self.state.depth_mask(w[0] & 0xff != 0);
                DEPTH_WRITE.with(|c| c.set(w[0] & 0xff != 0));
                0
            }
            "glClearColor" => {
                self.state.clear_color(f32::from_bits(w[0]), f32::from_bits(w[1]), f32::from_bits(w[2]), f32::from_bits(w[3]));
                0
            }
            "glClear" => {
                if crate::direct::checking() && crate::direct::is_waiting() { self.before = self.bbrec.clone(); }
                self.state.clear(w[0]);
                0
            }
            "glViewport" => {
                self.state.viewport(w[0] as i32, w[1] as i32, w[2] as i32, w[3] as i32);
                0
            }
            "glMatrixMode" => {
                self.state.matrix_mode(w[0]);
                0
            }
            "glLoadIdentity" => {
                self.state.load_identity();
                0
            }
            "glOrtho" => {
                let d = |i| f64::from_bits((w[i] as u64) | ((w[i+1] as u64) << 32));
                self.state.ortho(d(0), d(2), d(4), d(6), d(8), d(10));
                0
            }
            "glBindTexture" => {
                if w[0] == 0x0DE1 {
                    self.state.bind_texture(w[1]);
                    self.state.color_scale = self.scale_for(w[1]);
                    // 9.7 part 2 (Coordinator 2026-12-21: the original menus, nearest scaled): the title menu's art (logo,
                    // plaque: PLAQUES, title-only textures by content hash) sampled nearest under Modern's title (TitleInputV2);
                    // the sampling before it comes back at the next bind, so no other texture changes
                    if let Some(prev) = TITLE_NEAR_SAVED.with(|c| c.take()) { self.state.nearest = prev; }
                    if title_art_nearest(w[1]) { TITLE_NEAR_SAVED.with(|c| c.set(Some(self.state.nearest))); self.state.nearest = true; }
                }
                0
            }
            "glColor3f" => {
                self.state.color(f32::from_bits(w[0]), f32::from_bits(w[1]), f32::from_bits(w[2]), 1.0);
                crate::decal::LAST_ALPHA.with(|c| c.set(1.0));
                0
            }
            "glColor4f" => {
                // the title's plaques: the menu panel as on the PS1: its TMD (title #3) gives vertex colour 255 there and the
                // PS1 modulates with 128 = neutral, so 255/128 (the PC draws it at 1.0); the logo's says 255 as well and gets it in
                // Modern; playable build
                if sim::features::on(sim::features::Feature::TitleLogoDepth) && sim::env_var!("PLAQUEDEPTH").as_deref() != Ok("0")
                    && set_has(&PLAQUES, self.state.bound_texture()) {
                    let t = self.state.bound_texture(); let k = if set_has(&PANELS, t) && !set_has(&PACKED, t) || crate::lettering::as_on_playstation() && is_fully_lit_tex(t) { 255.0 / 128.0 } else { 1.0 };   // pack art: its own colours (2026-11-26)
                    self.state.color(k, k, k, f32::from_bits(w[3]));
                    crate::decal::LAST_ALPHA.with(|c| c.set(f32::from_bits(w[3])));
                    return 0;
                }
                self.state.color(f32::from_bits(w[0]), f32::from_bits(w[1]), f32::from_bits(w[2]), f32::from_bits(w[3]));
                crate::decal::LAST_ALPHA.with(|c| c.set(f32::from_bits(w[3])));
                0
            }
            "glColor3ub" => {
                let r = (w[0] & 0xff) as f32 / 255.0;
                let g = (w[1] & 0xff) as f32 / 255.0;
                let b = (w[2] & 0xff) as f32 / 255.0;
                self.state.color(r, g, b, 1.0);
                crate::decal::LAST_ALPHA.with(|c| c.set(1.0));
                0
            }
            "glColor4ub" => {
                let r = (w[0] & 0xff) as f32 / 255.0;
                let g = (w[1] & 0xff) as f32 / 255.0;
                let b = (w[2] & 0xff) as f32 / 255.0;
                let a = (w[3] & 0xff) as f32 / 255.0;
                self.state.color(r, g, b, a);
                crate::decal::LAST_ALPHA.with(|c| c.set(a));
                0
            }
            "glTexCoord2f" => {
                // PANELLOG=<tex,tex> (diagnostics 2026-11-25): uv and the next vertex of draws with those textures bound
                if let Ok(v) = sim::env_var!("PANELLOG") { let t = self.state.bound_texture(); if v.split(',').any(|x| x.parse::<u32>().ok() == Some(t)) { eprint!("PANEL t{} uv {:.4} {:.4} ", t, f32::from_bits(w[0]), f32::from_bits(w[1])); PANELV.with(|c| c.set(true)); } }
                // the title's plaques (logo, menu panel) sample their whole texture as on the PS1: 0x422050's card paths 1, 2
                // and 5 (ours, the capture machine's) clamp the uv table 0x468350 to [4.5/255, 250.5/255] (0x3c909071 /
                // 0x3f7b7b7c), which cut the panel's outer gold line (2026-11-25); the PS1 and the
                // unclamped table 0x467f50 give byte / 255. The plaques' uv bytes are 0 and 255 only, so the clamp ends are
                // undone exactly (0 and 1); playable build
                if sim::features::on(sim::features::Feature::TitleLogoDepth) && sim::env_var!("PLAQUEDEPTH").as_deref() != Ok("0")
                    && set_has(&PLAQUES, self.state.bound_texture()) {
                    // ends at the edge texels' centres (0.5 / size): bilinear filtering with the renderer's repeat wrap then
                    // reads the edge texel only, no bleed from the opposite edge (2026-11-25: seams between the pieces
                    // at 0 / 1); the PS1 point-samples the same texels
                    let (tw, th) = PLAQUE_WH.lock().unwrap().iter().find(|e| e.0 == self.state.bound_texture()).map_or((128, 128), |e| (e.1, e.2));
                    let full = |t: f32, n: u32| { let h = 0.5 / n as f32; if t <= f32::from_bits(0x3c909071) { h } else if t >= f32::from_bits(0x3f7b7b7c) { 1.0 - h } else { t } };
                    self.state.tex_coord(full(f32::from_bits(w[0]), tw), full(f32::from_bits(w[1]), th));
                    return 0;
                }
                self.state.tex_coord(f32::from_bits(w[0]), f32::from_bits(w[1]));
                0
            }
            "glVertex2f" => {
                self.state.vertex(f32::from_bits(w[0]), f32::from_bits(w[1]), 0.0);
                0
            }
            "glVertex3f" => {
                if PANELV.with(|c| c.replace(false)) { eprintln!("v {:.1} {:.1} {:.1}", f32::from_bits(w[0]), f32::from_bits(w[1]), f32::from_bits(w[2])); }
                self.state.vertex(f32::from_bits(w[0]), f32::from_bits(w[1]), f32::from_bits(w[2]));
                0
            }
            "glVertex3fv" => {
                let p = w[0];
                // the vertex's identity: pool pointer -> (writer key, index within the write); outside the pool = 0 (immediate)
                let key = if (0x734de0..0x7bd960).contains(&p) && (p - 0x734de0) & 15 == 0 {
                    let i = ((p - 0x734de0) >> 4) as usize;
                    let o = self.pool_obj.get(i).copied().unwrap_or(0);
                    // BBLIT marks only slot writes (mark.c): a direct 0x411350 call's vertices stay unmarked (no key; advisor
                    // 2026-11-26: the PART_STARTS inheritance was a wrong-partner heuristic)
                    if o != 0 { (o as u64) << 16 | self.pool_local[i] as u64 } else { 0 }
                } else { 0 };
                if key == 0 && sim::env_var!("KEYSTAT").as_deref() == Ok("2") { thread_local! { static N: std::cell::Cell<u32> = const { std::cell::Cell::new(0) }; } N.with(|c| { c.set(c.get() + 1); if c.get() % 5000 == 1 { eprintln!("[keystat] unkeyed pool vertex at {p:#x} calls {:x?}", sim::gen::CALLS.with(|c| c.borrow().clone())); } }); }
                if self.thrown != self.state.overflow_resets {
                    self.thrown = self.state.overflow_resets;
                    self.frame_keys.clear();
                    self.layer_keys.clear();
                }
                self.frame_keys.push(if key == 0 && !(0x734de0..0x7bd960).contains(&p) { 1 } else { key });   // 1 = outside the pool (KEYSTAT)
                // VTXLOG (diagnostics, hand-written): every glVertex3fv position
                if sim::env_var!("VTXLOG").is_ok() { eprintln!("VTX {} {} {}", mem.f32(p), mem.f32(p+4), mem.f32(p+8)); }
                // VTXWHO=<hex word> (diagnostics, hand-written 2026-11-24): the generated call stack when a vertex word equals it
                if let Some(v) = sim::env_var!("VTXWHO").ok().and_then(|x| u32::from_str_radix(&x, 16).ok()) {
                    if (0..3).any(|k| mem.u32(p + 4 * k) == v) { eprintln!("VTXWHO {p:#x} {:x?}", sim::gen::CALLS.with(|c| c.borrow().clone())); }
                }
                let (x, y, mut z) = self.pool_vertex(mem, p);
                let mut decal = false;
                // flat-actor decals (crate::decal): pulled toward the eye, no depth writes for the primitive
                if key > 1 && (key >> 16) & 3 == 1 && crate::decal::on() && !self.rec_mode {
                    if let Some(d) = crate::decal::is_decal(mem, &self.pool_obj, (key >> 16) as u32, DLF.load(std::sync::atomic::Ordering::Relaxed)) {
                        // pulled along the view ray by the part's pull (crate::decal)
                        z = crate::decal::pulled(x, y, z, d);
                        decal = true;
                        if crate::decal::mark_prim() {
                            
                            self.state.depth_mask(false);
                        }
                    }
                }
                // translucent layers (crate::decal::trans_on): blended world primitives with a semi-transparency variant
                // texture or a vertex alpha under 1: no depth writes, a small pull toward the eye
                // (with BBLIT's list sort the sort's trans markers do it as BBLIT: no depth write and polygon offset, no pull;
                // audit M6)
                if !decal && z < 0.0 && crate::decal::trans_on() && self.state.is_enabled(0x0BE2) && !self.rec_mode {
                    let t = self.state.bound_texture();
                    let variant = variant_mode(mem, t) >= 0;
                    if variant || crate::decal::LAST_ALPHA.with(|c| c.get()) < 1.0 {
                        if sim::env_var!("TRANSDBG").is_ok() { thread_local! { static N: std::cell::Cell<(u32, u32)> = const { std::cell::Cell::new((0, 0)) }; } N.with(|n| { let (v, a) = n.get(); let c = if variant { (v + 1, a) } else { (v, a + 1) }; n.set(c); if (c.0 + c.1) % 20000 == 0 { eprintln!("TRANSDBG variant {} alpha {}", c.0, c.1); } }); }
                        z = crate::decal::pulled(x, y, z, crate::decal::TRANS_PULL);
                        if crate::decal::mark_prim() {
                            
                            self.state.depth_mask(false);
                        }
                    }
                }
                if self.rec_mode {
                    // BBLIT prim_list facts (render.c): world = a view-space vertex; the writer's tag (0 room, 1 actor part,
                    // 2 billboard) from the first vertex; translucent = blend on and a semi-transparency variant texture or
                    // a vertex alpha under 1 (is_translucent); shadow = drawn by the shadow pass 0x44bb50 (BBLIT: return
                    // 0x44be06); sky = an actor of type 9 with flag 0x2000000 (mark.c actor_fl; the dome lock is not ported);
                    // ABR 2 actor quad = variant mode 2 (subtractive "painted shadow")
                    let pf = &mut self.pf;
                    pf.n += 1;
                    // BBLIT is_translucent: any vertex of the prim with alpha < 255 (audit M2)
                    if pf.n > 1 && self.state.is_enabled(0x0BE2) && crate::decal::LAST_ALPHA.with(|c| c.get()) < 1.0 { pf.trans = true; }
                    if pf.n == 1 {
                        pf.tag = if key > 1 { Some(((key >> 16) & 3) as u32) } else { None };
                        // BBLIT is_world (render.c 312, first vertex, audit M8) on BBLIT's tag (pool_tag): HUD3D, text, overlays, bars,
                        // HUD bar and vertices outside the pool (IMM) no; billboards only z < -8 (Z_NEAR); the rest yes
                        let btag = if (0x734de0..0x7bd960).contains(&p) && (p - 0x734de0) & 15 == 0 { self.pool_tag.get(((p - 0x734de0) >> 4) as usize).copied().unwrap_or(0) } else { 15 };
                        pf.world = match btag { 5 | 7 | 8 | 9 | 10 | 15 => false, 6 => z < -8.0, _ => true };
                        let blend = self.state.is_enabled(0x0BE2);
                        let t = self.state.bound_texture();
                        let vm = variant_mode(mem, t);
                        // BBLIT is_translucent: a variant texture only with the texture cap on (audit M2); the vertex
                        // alpha test runs on every vertex below
                        pf.trans = blend && ((self.state.is_enabled(0x0DE1) && (0..=3).contains(&vm)) || crate::decal::LAST_ALPHA.with(|c| c.get()) < 1.0);
                        pf.abr2 = blend && self.state.is_enabled(0x0DE1) && vm == 2;
                        pf.abr = if blend && self.state.is_enabled(0x0DE1) && (0..=3).contains(&vm) { vm as i8 } else { -1 };
                        let pi = if (0x734de0..0x7bd960).contains(&p) { ((p - 0x734de0) >> 4) as usize } else { usize::MAX };
                        pf.kind = self.pool_kind.get(pi).copied().unwrap_or(0);
                        let mut kfl = pf.kind & 0xf0; pf.kind &= 0x0f;   // billboards carry their flags here (audit B11)
                        pf.nofog = kfl & 0x20 != 0;
                        pf.shadow = pf.kind == 2;
                        if pf.kind == 1 && self.frame_cam.is_none() { self.frame_cam = Some(crate::decal::camera_words(mem)); }
                        if sim::env_var!("KINDDBG").is_ok() { thread_local! { static H: std::cell::RefCell<[u32; 16]> = const { std::cell::RefCell::new([0; 16]) }; static N: std::cell::Cell<u32> = const { std::cell::Cell::new(0) }; } H.with(|h| h.borrow_mut()[pf.kind as usize & 15] += 1); N.with(|n| { n.set(n.get() + 1); if n.get() % 20000 == 0 { H.with(|h| eprintln!("[kinddbg] {:?}", h.borrow())); } }); }
                        // the fog of a picture with depth has the level's range, not that of the room Bugs is in
                        if z < 0.0 && self.frame_fog_d.is_none() { self.frame_fog_d = Some(sim::game::picture::eye::distance::of_level(mem)); }
                        // the backdrop actor (flags recorded at part-write time, sim PART_KINDS + 0x10; reading the current
                        // object here at draw time saw a later object, 2026-11-26)
                        pf.sky = kfl & 0x10 != 0;
                    }
                    if decal { pf.decal = true; }
                }
                if PANELV.with(|c| c.replace(false)) { eprintln!("v {:.1} {:.1} {:.1} key {key:#x} calls {:x?}", x, y, z, sim::gen::CALLS.with(|c| c.borrow().clone())); }
                // ZPROBE (diagnostic, phase A plaque depth): per object (key >> 16), the nearest depth of its vertices inside the
                // title panel's rectangle (x -232..232, y 24..156 at the panel's z -2000, scaled to each vertex's z), printed once per object
                if sim::env_var!("ZPROBE").is_ok() && z < 0.0 && !set_has(&PANELS, self.state.bound_texture()) {
                    let k = -2000.0 / z;   // the panel plane's x/y at this depth
                    if (x * k).abs() < 232.0 && (24.0..156.0).contains(&(y * k)) {
                        thread_local! { static ZP: std::cell::RefCell<std::collections::HashMap<u64, f32>> = Default::default(); }
                        let o = key as u64 >> 16;
                        ZP.with(|m| { let mut m = m.borrow_mut(); let e = m.entry(o).or_insert(f32::MIN);
                            if z > *e + 50.0 { *e = z; eprintln!("ZPROBE obj {o:#x} z {z:.0} tex {} at ({:.0},{:.0})", self.state.bound_texture(), x * k, y * k); } });
                    }
                }
                // the title's plaques (logo, menu panel): closer to the eye (crate::menudraw::is_plaque); playable build
                // (recorder mode: rplay does it at replay, with BBLIT's title_scan of the same frame; audit M13)
                // phase A (2026-12-18): the menu panel
                // keeps the game's own depth and depth test (the scene's models in front cover it as on the PC); the logo as before
                if z < 0.0 && !self.rec_mode && sim::features::on(sim::features::Feature::TitleLogoDepth) && sim::env_var!("PLAQUEDEPTH").as_deref() != Ok("0")
                    && set_has(&PLAQUES, self.state.bound_texture()) && !(sim::features::on(sim::features::Feature::TitleInputV2) && set_has(&PANELS, self.state.bound_texture())) {
                    z *= crate::menudraw::PLAQUE_DEPTH;
                    // BBLIT: the plaques carry the sprite flag, so ps1_light does not burn them out; neutral for the primitive
                    if self.state.color_scale != 1.0 && PLAQUE_SCALE.with(|c| c.get()).is_none() {
                        PLAQUE_SCALE.with(|c| c.set(Some(self.state.color_scale)));
                        self.set_color_scale(1.0);
                    }
                    // drawn over the scene as on the PS1 (no depth buffer there): the depth test is off for the primitive
                    // (2026-11-25: the panel was still cut by scene geometry at z x 0.85)
                    if self.state.is_enabled(0x0B71) && !PLAQUE_PRIM.with(|c| c.replace(true)) {
                        
                        self.state.disable(0x0B71);
                    }
                }
                if z < 0.0 && !self.rec_mode && sim::features::on(sim::features::Feature::TitleInputV2) && set_has(&PANELS, self.state.bound_texture()) { z *= crate::menudraw::PANEL_PS1_DEPTH; }
                crate::decal::LAST_Z.with(|c| c.set(z));
                if hide_panel(self.state.bound_texture()) { return 0; }
                // HIDETEX=<id,..> (diagnostics): vertices drawn with these textures are dropped
                if let Ok(l) = sim::env_var!("HIDETEX") { let t = self.state.bound_texture(); if l.split(',').any(|x| x.trim().parse::<u32>().ok() == Some(t)) { return 0; } }
                self.vertex_keyed(x, y, z, key as u64);
                0
            }
            "glEnd" if { thread_local! { static SEEN: std::cell::Cell<u32> = const { std::cell::Cell::new(0) }; } let n = self.state.overflow_resets; SEEN.with(|c| { let new = n != c.get(); if new { c.set(n); eprintln!("[gl] frame overflow #{n}: 4M vertices without a swap; drawing in {:x?}", sim::gen::CALLS.with(|c| c.borrow().clone())); } false }) } => 0,
            "glBegin" => {
                // quads: BBLIT's painted-shadow rule tests p->nverts == 4 per quad (audit M8), not the body's vertex count
                if self.rec_mode {
                    // the PS1 mode from the state at glBegin (BBLIT abr0, render.c 3028), also for primitives without pool
                    // vertices (screen list; audit M12)
                    let vm = variant_mode(mem, self.state.bound_texture());
                    let abr = if self.state.is_enabled(0x0BE2) && self.state.is_enabled(0x0DE1) && (0..=3).contains(&vm) { vm as i8 } else { -1 };
                    self.pf = PrimFacts { quads: w[0] == 7, abr, ..Default::default() };
                }
                self.state.begin(w[0]);
                0
            }
            "glEnd" => {
                // PRIMLOG (diagnostics, hand-written): one line per primitive: texture, alpha test / blend / texture enable
                if sim::env_var!("PRIMLOG").is_ok() { eprintln!("PRIM tex {} at {} bl {} t2d {}", self.state.bound_texture(), self.state.is_enabled(0x0BC0), self.state.is_enabled(0x0BE2), self.state.is_enabled(0x0DE1)); }
                self.state.end();
                if let Some(k) = PLAQUE_SCALE.with(|c| c.take()) { self.set_color_scale(k); }
                if PLAQUE_PRIM.with(|c| c.replace(false)) {
                    
                    self.state.enable(0x0B71);
                }
                if crate::decal::take_prim() {
                    
                    self.state.depth_mask(mask_after_decal(sim::otlog::room_depth(), DEPTH_WRITE.with(|c| c.get())));
                }
                0
            }
            "glTexImage2D" => {
                if sim::env_var!("MIPLOG").is_ok() { thread_local! { static S: std::cell::RefCell<std::collections::BTreeMap<(u32, u32), u32>> = Default::default(); static N: std::cell::Cell<u32> = const { std::cell::Cell::new(0) }; } S.with(|m| *m.borrow_mut().entry((w[1], w[6])).or_insert(0) += 1); N.with(|n| { n.set(n.get() + 1); if n.get() % 200 == 0 { S.with(|m| eprintln!("[miplog] (level, format) counts {:?}", m.borrow())); } }); }
                // BBLIT glrec.c: a level-0 upload numbers its texture name (bb_tex_seq, for scan_variants)
                if w[1] == 0 { let t = self.state.bound_texture(); if t < 0x800 { TEX_SEQ.with(|q| { let mut q = q.borrow_mut(); q.1 += 1; let n = q.1; q.0[t as usize] = n; }); } }
                // (target, level, internalformat, width, height, border, format, type, pixels); review fix 2026-11-23: the draft
                // checked format and type in swapped positions, so nothing was uploaded. Mip levels > 0 are not kept yet.
                if w[0] == 0x0DE1 && w[1] == 0 && w[7] == 0x1401 && (w[6] == 0x1908 || w[6] == 0x1907) {
                    let name = self.state.bound_texture();
                    if name != 0 {
                        let width = w[3] as u32;
                        let height = w[4] as u32;
                        let format = w[6];
                        let pixels = w[8];
                        let size = width * height * if format == 0x1908 { 4 } else { 3 };
                        let mut rgba = Vec::with_capacity(size as usize);
                        for i in 0..size {
                            rgba.push(mem.u8(pixels + i));
                        }
                        // ALPHAHIST=<id,id,..> (diagnostics): the alpha values of these textures as the game uploads them
                        if let Ok(l) = sim::env_var!("ALPHAHIST") { if (l == "all" && variant_mode(mem, name) >= 0 || l.split(',').any(|x| x.trim().parse::<u32>().ok() == Some(name))) && format == 0x1908 {
                            let mut h = std::collections::BTreeMap::new(); for px in rgba.chunks(4) { *h.entry(px[3]).or_insert(0u32) += 1; }
                            eprintln!("ALPHAHIST tex {name} {width}x{height} vm {} {:?}", variant_mode(mem, name), h);
                        } }
                        if format == 0x1907 {
                            rgba = GlRenderer::rgb_to_rgba(&rgba);
                        }
                        // TEXDUMP=<dir> (diagnostics, hand-written): every uploaded level-0 image as <name>_<w>x<h>.rgba
                        crate::menudraw::offer_texture(width, height, &rgba);   // the title panel for the port menu (PLAN 7d)
                        crate::menudraw::offer_glyph(name, width, height, &rgba);   // the game's font glyphs for the phase-A title words
                        set_put(&PLAQUES, name, crate::menudraw::is_plaque(width, height, &rgba));
                        set_put(&NOTICES, name, crate::menudraw::is_notice(width, height, &rgba));
                        let plaque = crate::menudraw::is_plaque(width, height, &rgba);
                        set_put(&PANELS, name, (width, height) == (128, 128) && crate::menudraw::is_plaque(width, height, &rgba));
                        if let Ok(d) = sim::env_var!("TEXDUMP") { let _ = std::fs::write(format!("{d}/{name}_{width}x{height}.rgba"), &rgba); }
                        // playable-build replacements (the copyright notice at 4x); harnesses keep the originals
                        let (w0, h0) = (width, height);
                        let piece = crate::menudraw::panel_piece(width, height, &rgba);
                        let see_through = matches!(upload_variant_mode(mem, name), 0..=3);
                        if (width, height) == (512, 128) { crate::i18n::set_lang(crate::menuhost::language(mem)); }   // the title is loaded before the first poll
                        let (width, height, rgba) = crate::menudraw::replace_texture(width, height, &rgba, see_through).unwrap_or((width, height, rgba));
                        if let Some(i) = piece { crate::menudraw::offer_panel_art(i, width, height, &rgba); }   // as drawn (a texture pack's too)
                        // PS1 semi-transparency (crate::primsort::ps1_split): a variant texture's colour back to the PS1 texel's
                        // (BBLIT's ps1_color, the inverse of the PC's conversion 0x420d90): m = min(1, a x (2, 4/3, 4) for mode
                        // 0, 1, 3), rgb = (max(rgb^1.2 - (1 - m), 0))^(1/1.2); mode 2 keeps its colour. Only while the frame
                        // sort draws every variant in its PS1 mode.
                        let rgba = {
                            let m = upload_variant_mode(mem, name);
                            set_put(&PS1VAR, name, crate::ps1blend::enabled() && matches!(m, 0 | 1 | 3));
                            // UPLOADVAR=1 (diagnostics, 2026-12-01): an upload where the per-build scan and the texture's own slot disagree
                            if sim::env_var!("UPLOADVAR").is_ok() { let c = variant_mode(mem, name); eprintln!("UPLOADVAR tex {name} slot {m} scan {c}{}", if c != m { " MISS" } else { "" }); }
                            if sim::env_var!("TEXCOUNT").ok().and_then(|v| v.parse::<u32>().ok()) == Some(name) { eprintln!("TEXUPLOAD {name} vm {m} on {}", crate::ps1blend::enabled()); }
                            if crate::ps1blend::enabled() && matches!(m, 0 | 1 | 3) {
                                // BBLIT's GPU path converts per texel in its fragment shader (ps1_color): the texture as the
                                // engine uploaded it, under RAW_TEX | name (GPU blend step 2, advisor 2026-11-26)
                                if let Some(s) = self.sink.as_ref() { let _ = s.send(GlOut::Tex { name: RAW_TEX | name, w: width, h: height, rgba: rgba.clone() }); }
                                else if let Some(r) = self.r.as_mut() { let _ = r.tex_image(RAW_TEX | name, width, height, &rgba); }
                                let k = match m { 0 => 2.0f32, 1 => 4.0 / 3.0, _ => 4.0 };
                                let mut v = rgba;
                                for px in v.chunks_mut(4) {
                                    let mm = (px[3] as f32 / 255.0 * k).min(1.0);
                                    for c in &mut px[..3] {
                                        let x = (*c as f32 / 255.0).powf(1.2) - (1.0 - mm);
                                        *c = (x.max(0.0).powf(1.0 / 1.2) * 255.0).round() as u8;
                                    }
                                }
                                v
                            } else { rgba }
                        };
                        if sim::env_var!("SHRINKLOG").is_ok() && (width, height) != (w0, h0) { eprintln!("[shrink] tex {name}: {w0}x{h0} replaced by {width}x{height}"); }
                        set_put(&LOGOS, name, plaque && height != h0 && crate::titlelogo::is_picture(width, height));
                        set_put(&PACKED, name, plaque && (width, height) != (w0, h0));   // a texture-pack version (its own colours)
                        { let mut v = PLAQUE_WH.lock().unwrap(); v.retain(|e| e.0 != name); if plaque { v.push((name, width, height)); } }   // the size as drawn (a texture-pack upscale is larger)
                        if let Some(s) = self.sink.as_ref() { let _ = s.send(GlOut::Tex { name, w: width, h: height, rgba }); }
                        else if let Some(r) = self.r.as_mut() {
                            let _ = r.tex_image(name, width, height, &rgba);
                        }
                    }
                }
                0
            }
            "glDeleteTextures" => {
                let n = w[0];
                let ptr = w[1];
                if let Some(s) = self.sink.as_ref() { for i in 0..n { let t = mem.u32(ptr + 4 * i); let _ = s.send(GlOut::Del(t)); let _ = s.send(GlOut::Del(RAW_TEX | t)); } }
                else if let Some(r) = self.r.as_mut() {
                    for i in 0..n {
                        let name = mem.u32(ptr + 4 * i);
                        r.delete_texture(name);
                        r.delete_texture(RAW_TEX | name);   // its unconverted copy, if any
                    }
                }
                0
            }
            "glTexParameterf" | "glTexParameteri" if sim::env_var!("MIPLOG").is_ok() => { thread_local! { static S: std::cell::RefCell<std::collections::BTreeSet<(u32, u32)>> = Default::default(); } let v = if name == "glTexParameterf" { f32::from_bits(w[2]) as u32 } else { w[2] }; if S.with(|m| m.borrow_mut().insert((w[1], v))) { eprintln!("[miplog] {name} pname {:#x} value {:#x}", w[1], v); } 0 }
            "glDepthRange" | "glTexParameterf" | "glTexParameteri" | "glTexEnvf" | "glTexEnvi" | "glHint" | "glShadeModel"
            | "glPolygonMode" | "glFinish" | "glPixelStorei" | "glCullFace" | "glFrontFace" => 0,
            "glFlush" => { self.draw_waiting(mem); 0 }
            "glGetError" => 0,
            "glGetString" => 0,
            "wglSwapBuffers" => {
                self.swaps += 1; sim::stephash_port::note_swap();
                // KEYSTAT: how many keyed vertices of this frame had the same key in the previous frame (match quality)
                let keys = std::mem::take(&mut self.frame_keys);
                if sim::env_var!("KEYSTAT").is_ok() {
                    let set: std::collections::HashSet<u64> = keys.iter().copied().filter(|k| *k > 1).collect();
                    let keyed = keys.iter().filter(|k| **k > 1).count(); let outside = keys.iter().filter(|k| **k == 1).count(); eprintln!("[keystat] outside the pool {outside}, in the pool unkeyed {}", keys.iter().filter(|k| **k == 0).count());
                    let dup = keyed - set.len();
                    if let Some(pk) = self.prev_keys.as_ref() { let m = set.iter().filter(|k| pk.contains(k)).count(); eprintln!("[keystat] vertices {} keyed {} unique {} dup {} matched-prev {} ({:.1}%)", keys.len(), keyed, set.len(), dup, m, 100.0 * m as f64 / set.len().max(1) as f64); }
                    self.prev_keys = Some(set);
                }
                if sim::env_var!("SWAPLOG").is_ok() { thread_local! { static T0: std::time::Instant = std::time::Instant::now(); } T0.with(|t| eprintln!("[swap] {:.3}", t.elapsed().as_secs_f64() * 1000.0)); }
                if sim::env_var!("LISTS").is_ok() { self.direct.note(); }
                let (mut v, mut ops) = self.direct.put_in(self.state.take_frame());
                if crate::direct::checking() { crate::direct::check(&v, &ops); }
                // the title's plaque on the pause panel rectangle in plain frames (BBLIT's snapshot frames: bbgpu::title_panel_place;
                // they return before this). Both presets: Modern draws the title as plain frames too (the snapshot gate is off there)
                title_plaque_place(&mut v, &ops, &self.state.matrix(0x1701), self.state.viewport_rect());
                // floor layers (crate::bblayers): layers drawn over their own surface as the PS1 draws them
                if self.layers_on { crate::bblayers::mark_layers_gl(&v, &mut ops, &self.layer_keys); }
                self.layer_keys.clear();
                self.layers_on = crate::bblayers::enabled();
                if sim::env_var!("SWAPLOG").as_deref() == Ok("2") && self.sink.is_some() && self.swaps % 200 == 0 { eprintln!("[swap-sink] {} calls {:x?} ops {}", self.swaps, sim::gen::CALLS.with(|c| c.borrow().clone()), ops.len()); }
                // the loading picture's first frame (the hold counts from it)
                { let mut lp = crate::menuhost::LOADPIC.lock().unwrap(); if *lp == Some(None) { *lp = Some(Some(std::time::Instant::now())); } }
                if let Some(s) = self.sink.as_ref() {
                    let _ = s.send(GlOut::Frame { v, ops, proj: self.state.matrix(0x1701), vp: self.state.viewport_rect(), base: self.base });
                } else {
                    if !self.same_frame(mem) { self.present_frame(&v, &ops); }
                    crate::lists::give_back((v, ops));
                }
                1
            }
            "wglChoosePixelFormat" => 1,
            "wglSetPixelFormat" => 1,
            "wglMakeCurrent" => 1,
            "wglDeleteContext" => 1,
            "wglCreateContext" => 1,
            _ => panic!("glhost: unhandled GL call {name}"),
        }
    }
}

#[cfg(test)]
mod plaque_tests {
    use super::*;
    use retro_gl11::state::{DrawCall, PipelineKey};
    fn key() -> PipelineKey { PipelineKey { textured: true, blend: None, alpha_test: None, depth_test: None, depth_write: false, nearest: false, clamp: false, fog: None, blend_mode: 0xff, fade: 0, stencil: 0, offset: false } }
    fn vert(x: f32, y: f32, z: f32) -> Vertex { Vertex { pos: [x, y, z], uv: [0.0, 0.0], color: [0.5, 0.5, 0.5, 1.0], src: u32::MAX } }
    fn ndc_box(v: &[Vertex], p: &[f32; 16]) -> (f32, f32, f32, f32) {
        let (mut x0, mut x1, mut y0, mut y1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for q in v { let [x, y, z] = q.pos; let w = p[3] * x + p[7] * y + p[11] * z + p[15];
            let (nx, ny) = ((p[0] * x + p[8] * z + p[12]) / w, (p[5] * y + p[9] * z + p[13]) / w);
            x0 = x0.min(nx); x1 = x1.max(nx); y0 = y0.min(ny); y1 = y1.max(ny); }
        (x0, x1, y0, y1)
    }
    /// the plaque (two panel-textured quads in the upper half) lands on +-tx across and ty around panel_dy, under an ortho
    /// and a frustum projection alike; the expected values come from the box the call stored, not from the function
    #[test]
    fn title_plaque_on_the_panel_rectangle() {
        set_put(&PANELS, 77, true);
        crate::menudraw::set_title_panel(Some("test"));
        let ortho: [f32; 16] = [2.0 / 640.0, 0.0, 0.0, 0.0, 0.0, -2.0 / 480.0, 0.0, 0.0, 0.0, 0.0, -1.0, 0.0, -1.0, 1.0, 0.0, 1.0];
        // glFrustum(-1, 1, -0.75, 0.75, 1, 100)
        let (n, fa) = (1.0f32, 100.0f32);
        let frustum: [f32; 16] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0 / 0.75, 0.0, 0.0, 0.0, 0.0, -(fa + n) / (fa - n), -1.0, 0.0, 0.0, -2.0 * fa * n / (fa - n), 0.0];
        for (p, quad) in [(ortho, [(200.0, 80.0, 0.0), (440.0, 80.0, 0.0), (440.0, 180.0, 0.0), (200.0, 180.0, 0.0)]),
                          (frustum, [(-3.0, 1.0, -10.0), (3.0, 1.0, -10.0), (3.0, 4.0, -10.0), (-3.0, 4.0, -10.0)])] {
            let mut v: Vec<Vertex> = quad.iter().chain(quad.iter()).map(|&(x, y, z)| vert(x, y, z)).collect();
            v.push(vert(1.0, 2.0, -5.0));   // not the plaque: unchanged
            let ops = vec![Op::Draw(DrawCall { key: key(), texture: 77, first: 0, count: 8, tag: 0 }), Op::Draw(DrawCall { key: key(), texture: 5, first: 8, count: 1, tag: 0 })];
            title_plaque_place(&mut v, &ops, &p, (0, 0, 640, 480));
            assert!(crate::menudraw::PLAQUE_DRAWN.load(std::sync::atomic::Ordering::Relaxed));
            let f = crate::menudraw::panel_scale();
            let (tx, ty) = (0.89625 * f, 0.48 * f);
            let oy = -crate::menudraw::panel_dy() / 120.0;   // the plaque is in the upper half
            let (x0, x1, y0, y1) = ndc_box(&v[..8], &p);
            for (got, want) in [(x0, -tx), (x1, tx), (y0, -ty + oy), (y1, ty + oy)] { assert!((got - want).abs() < 1e-4, "{got} vs {want}"); }
            assert_eq!(v[8].pos, [1.0, 2.0, -5.0]);
            for q in &v[..8] { assert_eq!(q.color, [0.5, 0.5, 0.5, 1.0]); }
        }
        // New menus off: nothing moves
        crate::menudraw::set_title_panel(None);
        let mut v = vec![vert(200.0, 80.0, 0.0), vert(440.0, 180.0, 0.0)];
        title_plaque_place(&mut v, &[Op::Draw(DrawCall { key: key(), texture: 77, first: 0, count: 2, tag: 0 })], &ortho, (0, 0, 640, 480));
        assert_eq!(v[1].pos, [440.0, 180.0, 0.0]);
    }
}

#[cfg(test)]
mod slot_table_tests {
    use super::GlHost;
    const SLOTS: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../tools/c2rs_in/glslots.tsv"));

    /// the dense slot table answers exactly as a map from the file does: every slot its name, nothing else a slot
    #[test]
    fn slot_table_matches_the_file() {
        let gl = GlHost::new(SLOTS, None);
        let mut want = std::collections::HashMap::new();
        for line in SLOTS.lines().skip(1) {
            let p: Vec<&str> = line.split('\t').collect();
            if p.len() == 2 { want.insert(u32::from_str_radix(p[0], 16).unwrap(), p[1]); }
        }
        assert!(want.len() > 300);
        let (lo, hi) = (*want.keys().min().unwrap(), *want.keys().max().unwrap());
        for a in lo.saturating_sub(64)..=hi + 64 {
            match want.get(&a) {
                Some(n) => { assert!(gl.is_gl_slot(a), "{a:x}"); assert_eq!(gl.slot_names[gl.slot_id(a).unwrap()], *n, "{a:x}"); }
                None => assert!(!gl.is_gl_slot(a), "{a:x}"),
            }
        }
        for a in [0, 1, 0x4b1a7c, 0x7c961c, 0x7c9618, u32::MAX, u32::MAX - 3] { assert_eq!(gl.is_gl_slot(a), want.contains_key(&a), "{a:x}"); }
    }

    /// a later row for the same slot wins (the old HashMap insert); names are shared between hosts
    #[test]
    fn duplicate_rows_and_interning() {
        let a = GlHost::new("slot\tname\n00000010\tglBegin\n00000014\tglEnd\n00000010\tglFlush\n", None);
        assert_eq!(a.slot_names[a.slot_id(0x10).unwrap()], "glFlush");
        assert_eq!(a.slot_names[a.slot_id(0x14).unwrap()], "glEnd");
        assert!(!a.is_gl_slot(0x18) && !a.is_gl_slot(0x0c) && !a.is_gl_slot(0x12));
        let b = GlHost::new("slot\tname\n00000020\tglEnd\n", None);
        assert!(std::ptr::eq(a.slot_names[a.slot_id(0x14).unwrap()], b.slot_names[b.slot_id(0x20).unwrap()]));
        assert!(a.counts().is_empty());
    }
}

#[cfg(test)]
mod skipped_pictures {
    use super::*;
    /// Needs a graphics card (no window): `cargo test -- --ignored no_picture`.
    /// The card refuses 200 pictures in a row while every step uploads new geometry, as Modern does: the game goes on, the lists
    /// come back, and what the card holds does not grow. The same steps without the submit do grow, so the measure is shown to see it.
    #[test]
    #[ignore]
    fn no_picture_is_skipped_and_nothing_piles_up() {
        const STEPS: usize = 200; const BYTES: usize = 256 * 1024;
        let mut r = GlRenderer::new_headless(retro_wgpu::Backend::Vulkan, 64, 64).expect("a card");
        let held = |r: &mut GlRenderer| r.host_draw().0.device.generate_allocator_report().expect("report").total_allocated_bytes;
        let step = |r: &mut GlRenderer, old: &mut Option<retro_wgpu::BufferId>| {
            let (gpu, rr, ..) = r.host_draw();
            if let Some(b) = old.take() { rr.destroy_buffer(b); }
            *old = Some(rr.create_vertex_buffer(gpu, &vec![7u8; BYTES]));
        };
        let (mut splash, mut old, vp) = (None, None, (0, 0, 64, 64));
        assert!(present_splash(&mut r, &mut splash, true, vp, None, false).is_ok());
        let start = held(&mut r);
        REFUSE.with(|c| c.set(true));
        let before = SKIPPED.load(std::sync::atomic::Ordering::Relaxed);
        for _ in 0..STEPS { step(&mut r, &mut old); assert!(present_splash(&mut r, &mut splash, true, vp, None, false).is_err()); }
        assert_eq!(SKIPPED.load(std::sync::atomic::Ordering::Relaxed) - before, STEPS as u64);
        let grown = held(&mut r).saturating_sub(start);
        assert!(grown < 20 * BYTES as u64, "{grown} bytes more after {STEPS} skipped pictures");
        for _ in 0..STEPS { step(&mut r, &mut old); r.host_draw().1.end_frame(); }
        let piled = held(&mut r).saturating_sub(start);
        assert!(piled > 100 * BYTES as u64, "without a submit only {piled} bytes more: this test measures nothing");
        eprintln!("skipped pictures: {} KB more with the submit, {} KB without", grown / 1024, piled / 1024);
        REFUSE.with(|c| c.set(false));
        assert!(present_splash(&mut r, &mut splash, true, vp, None, false).is_ok(), "the next picture is shown again");
        // a surface that could not be set up: wgpu panics, two pictures are lost, the third is shown
        NO_SURFACE.with(|n| n.set(Some(2)));
        for _ in 0..2 {
            let why = present_splash(&mut r, &mut splash, true, vp, None, false).expect_err("no surface");
            assert!(why.contains("set up again (NOSURFACE)") && !gives_up(), "{why}");
        }
        assert!(present_splash(&mut r, &mut splash, true, vp, None, false).is_ok());
        // before a way of drawing is chosen: one lost picture is forgiven, two are not
        for (lost, fine) in [(0, true), (1, true), (2, false)] {
            NO_SURFACE.with(|n| n.set(Some(lost)));
            assert_eq!(takes_pictures(&mut r).is_ok(), fine, "{lost}");
        }
    }
}
