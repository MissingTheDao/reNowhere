//! The module-4 render host (hand-written harness glue, Advisor 2026-11-23): the gate host (sim::gatehost::Host) for every
//! host hook, except the render hooks, which run the generated render code (this crate and the simulation crate) with
//! this host as `out`, and `indirect`, which is total: GL entry-point slots -> glhost (retro-gl11), the OpenGL back-end
//! table installed by 0x40e790 -> its generated function, anything else -> panic (a loud failure, never a silent 0).
//!
use std::rc::Rc;
use sim::mem::Mem; use sim::Sim;
use crate::glhost::GlHost;
/// BBLIT level_gen (probe.c lvl_index, ++ at each 0x42e7a0 level load): counted at the loader's entry (r_level_load);
/// resets the haze top and the fade-in grace also on a reload (audit M11)
pub static LEVEL_GEN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// the level id of the last load (the game's [[0x52fd00] + 0x10000], as LEVELGEN prints it), for the level-entry summary
pub static LEVEL_ID: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// one step's staged picture copy for the in-between frames (stage 3: sent to the render thread)
/// the camera position and target words (0x40ceb0 reads them; high frame rate blends them)
fn cam6(m: &Mem) -> [i32; 6] { std::array::from_fn(|k| m.i32(0x4b38c0 + 4 * k as u32)) }
pub struct RenderHost { pub inner: sim::gatehost::Host, pub gl: GlHost, pub sim: Rc<Sim>, pub io: crate::loadio::LoadIo }
/// 0x40e790's OpenGL back end: table slot -> function (the decompile, 0x40e790 lines 143-164).
pub const BACKEND: &[(u32, u32)] = &[(0x4b1a70, 0x4124b0), (0x4b1a90, 0x40d440), (0x4b1a94, 0x41f800), (0x7c624c, 0x40a6c0),
    (0x7c6250, 0x40b130), (0x4b1a5c, 0x40b980), (0x4b1a60, 0x40be10), (0x4b1a64, 0x40c5e0), (0x4b1a68, 0x40c850),
    (0x4b1a74, 0x414b40), (0x4b1a78, 0x414590), (0x4b1a7c, 0x413be0), (0x4b1a8c, 0x413a20), (0x4b1a80, 0x413f00),
    (0x4b1a84, 0x413b40), (0x4b1a88, 0x413e40), (0x4b1a98, 0x40f8f0), (0x4b1a9c, 0x40efb0), (0x4b1aa0, 0x40f510),
    (0x4b1aa4, 0x40fa90), (0x7c961c, 0x411330), (0x7c9618, 0x411350)];
thread_local! { pub static SNAPS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) }; static FRAMES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) }; }
thread_local! { static DD_B: std::cell::Cell<i32> = const { std::cell::Cell::new(0) }; }
/// BBLIT draw_dist (lateinit.c default 200 %; valid 50..400)
pub const DRAW_DIST: i32 = 200;
/// BBLIT room_depth (lateinit.c default 3)
const ROOM_DEPTH: i32 = 3;
/// BBLIT probe.c count_sort_entries: the entries of the engine's per-texture sort lists (tri lists +0 / +8 linked at
/// +0xc, quad lists +4 / +0xc at +0x10, for the textures drawn this frame)
fn sort_entries(m: &Mem) -> u32 {
    let len = |head: u32, link: u32| { let (mut n, mut p) = (0u32, m.u32(head)); while p != 0 && p & 3 == 0 && n < 20000 { n += 1; p = m.u32(p + link); } n };
    let tmax = m.u32(0x4b1c90).min(0x7cf);
    let mut n = 0;
    for t in 1..=tmax {
        let ot = 0x4e7dc0 + 16 * t;
        if m.u16(0x621620 + 2 * t) == 1 { n += len(ot + 8, 0xc) + len(ot + 0xc, 0x10); }
        if m.u16(0x622600 + 2 * t) == 1 && m.u8(0x52fd69 + 48 * t) != 0 { n += len(ot, 0xc) + len(ot + 4, 0x10); }
    }
    n
}
/// STALL marks (BBLIT probe.c): the pacer's exit and the repaint's start / end, ns on sim::gen::mark_ns
pub static C80: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub static C81: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static STALL_N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// BBLIT probe.c on_pacer STALL (plan item 2), run at the pacer's entry: a main-loop iteration (pacer exit to the next pacer
/// entry) over 25 ms is split into before logic | logic (0x4065e0 from the main loop) | build+draw (our repaint
/// 0x40e270: wide pass + recorded draw) | after; -1 = that part did not run in the iteration. At most 200 lines, as BBLIT.
/// the game's first start (0x4b1a31 != 0, bugs.ini FirstTime): its logo waits cannot be skipped, nor the hold
pub static FIRST_START: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// the loading picture's hold (2026-11-27, about as long as the logos stay;
/// advisor ruling (a)): at the first main-loop iteration after a level's own load, the picture (any loading picture the load
/// drew: r_indirect 0x4b1a7c under 0x42e7a0, R1 2026-12-01; was L_P*_0.bze by name only) stays until LOGO_WAIT_MS after its first frame. The game
/// never sees the wait (sdlwin::hold_add takes it out of every clock it reads). Real-time play only; not after the
/// picture's own load, not for a reload of the same level; a key / button ends it as it ends a logo (0x406190: the
/// key flag 0x7c95f8 counts unless it is the first start, 0x4b1a31).
pub fn loading_hold() -> std::time::Duration {
    /// the original's logo wait (0x406190: while (now < start + 3000))
    const LOGO_WAIT_MS: u64 = 3000;
    if !crate::sdlwin::active() || !sim::features::on(sim::features::Feature::LoadingHold) { return std::time::Duration::ZERO; }
    let file = crate::menuhost::LOADING_FILE.lock().unwrap().clone();
    if !file.ends_with(".bze") { return std::time::Duration::ZERO; }
    // only once the picture has been shown: the next level's file can open before its first frame (title -> save ->
    // level: L_Merlin_0 then CCMerlin, 2026-11-27, the hold was lost when the pending state was taken here)
    let t_first = { let mut lp = crate::menuhost::LOADPIC.lock().unwrap(); match *lp { Some(Some(t)) => { *lp = None; t } _ => return std::time::Duration::ZERO } };
    let same = { let mut last = crate::menuhost::LAST_LEVEL.lock().unwrap(); let same = *last == file; *last = file.clone(); same };
    if same { return std::time::Duration::ZERO; }
    let until = t_first + std::time::Duration::from_millis(LOGO_WAIT_MS);
    let skippable = !FIRST_START.load(std::sync::atomic::Ordering::Relaxed);
    let t0 = std::time::Instant::now();
    // the mixer stops with the game (2026-12-01: audio desync after the intro, the hub's music before the picture
    // ended): it mixes on the real clock, so voices started by the load played on, and streams ran ~3 s ahead of the
    // game's offset clock; paused, both sides resume where they stopped, as without a hold
    crate::dsmix::PAUSED.store(true, std::sync::atomic::Ordering::Relaxed);
    while std::time::Instant::now() < until {
        let quit = crate::sdlwin::with(|w| w.pump()).unwrap_or(false);
        if quit || (skippable && crate::sdlwin::any_pressed()) { break; }
        std::thread::sleep(std::time::Duration::from_millis(10).min(until.saturating_duration_since(std::time::Instant::now())));
    }
    let held = t0.elapsed();
    crate::sdlwin::hold_add(held);
    crate::dsmix::PAUSED.store(false, std::sync::atomic::Ordering::Relaxed);
    if sim::env_var!("HOLDLOG").is_ok() { eprintln!("[hold] {file}: {:.0} ms held, picture shown {:.0} ms", held.as_secs_f64() * 1000.0, t_first.elapsed().as_secs_f64() * 1000.0); }
    held
}

/// a hold is running (r_redraw's re-entry guard)
static HOLDING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// a main-loop iteration since the last pacer entry waited in the background pause (no STALL report for the next one)
static BG_ITER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// background-pause waits so far (the level-entry log leaves out a frame gap that spans one: paused time is no stall)
pub static BG_WAITS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// this main-loop iteration held the loading picture at its repaint (no STALL report for it)
static HELD_ITER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn stall_check() {
    use std::sync::atomic::Ordering::Relaxed;
    // the texture pack's reads since the last pacer entry, taken before the early returns: a held or paused iteration
    // drops its reads (load reads, counted by [levelentry]), so the lines below name one ordinary iteration only
    let (tp_ns, tp_n) = (crate::menudraw::TP_NS.swap(0, Relaxed), crate::menudraw::TP_N.swap(0, Relaxed));
    // the loading picture's hold: at the first repaint after the load (r_redraw), else here at the first pacer entry
    // after it (a load whose iteration draws nothing); its iteration is no STALL
    if HELD_ITER.swap(false, Relaxed) || !loading_hold().is_zero() { return; }
    // an iteration that waited in the background pause is no STALL either (it logged ~the pause's length as one)
    if BG_ITER.swap(false, Relaxed) { return; }
    let now = sim::gen::mark_ns();
    let s = sim::gen::PACER_EXIT.load(Relaxed);
    // the texture pack read in an ordinary iteration (during play, not a load): flagged (advisor 2026-11-27)
    if tp_n > 0 && s != 0 && now - s <= 25_000_000 { eprintln!("[texpack] {tp_n} call(s) {:.2} ms in an ordinary iteration", tp_ns as f64 / 1e6); }
    if s == 0 || now - s <= 25_000_000 || STALL_N.fetch_add(1, Relaxed) >= 200 { return; }
    if tp_n > 0 { eprintln!("STALL texpack {tp_n} call(s) {:.1} ms in this iteration", tp_ns as f64 / 1e6); }
    let (f0, f1, c0, c1) = (sim::gen::FT0.load(Relaxed), sim::gen::FT1.load(Relaxed), C80.load(Relaxed), C81.load(Relaxed));
    let ms = |a: u64, b: u64, ok: bool| if ok { (b as f64 - a as f64) / 1e6 } else { -1.0 };
    eprintln!("STALL iteration {:.1} ms: before logic {:.1} | logic {:.1} | build+draw {:.1} | after {:.1} (ms) level_gen {}",
        (now - s) as f64 / 1e6, ms(s, f0, f0 > s), ms(f0, f1, f1 > f0 && f0 > s), ms(c0, c1, c1 > c0 && c0 > s), ms(c1.max(s), now, c1 > s),
        LEVEL_GEN.load(Relaxed));
}
/// BBLIT probe.c watchdog: while the logic tick runs over 15 ms, up to 4 samples per tick of the running generated function
pub fn start_watchdog() {
    let _ = sim::gen::PACER_HOOK.set(stall_check);
    let _ = std::thread::Builder::new().name("watch".into()).spawn(|| { use std::sync::atomic::Ordering::Relaxed; let (mut tick, mut n) = (0u64, 0);
        loop { std::thread::sleep(std::time::Duration::from_millis(4));
            let (f0, f1) = (sim::gen::FT0.load(Relaxed), sim::gen::FT1.load(Relaxed));
            if f0 == 0 || f1 > f0 { continue; }
            if f0 != tick { tick = f0; n = 0; }
            let ms = (sim::gen::mark_ns() - f0) as f64 / 1e6;
            if ms < 15.0 || n >= 4 { continue; }
            n += 1; eprintln!("WATCH logic {ms:.1} ms: running {:#x}", sim::gen::NOW_FN.load(Relaxed)); } });
}
impl RenderHost {
    pub(crate) fn run(&mut self, mem: &mut Mem, f: u32, args: &[u32]) -> u32 {
        let sim = self.sim.clone();
        match crate::byaddr::call(f, mem, &sim, self, args) {
            Some(r) => r.unwrap_or(0),
            None => panic!("renderhost: no generated function at {f:08x}"),
        }
    }
    /// The GL state 0x40e790 sets once when the OpenGL back end is installed (asm 0x40ec92..0x40ed1a): 0x40daf0,
    /// glMatrixMode(PROJECTION), glLoadIdentity, glOrtho(-w/2, w/2, -h/2, h/2, (double)int 0x4efb3c, 65536.0) with the int
    /// window size 0x467748 / 0x46774c, glMatrixMode(MODELVIEW). A renderer started mid-game needs it first.
    pub fn r_init(&mut self, mem: &mut Mem) {
        // 0x40e790 copies the word 0x9ca824 to 0x4ac094 (the active renderer; bit 2 = OpenGL), tested by the draw and
        // texture code; not in the recordings' regions, so set as the original does before anything else
        let rmode = mem.u32(0x9ca824); mem.set_u32(0x4ac094, rmode);
        if sim::env_var!("JOYLOG").is_ok() { eprintln!("JOYMAP {:?}", (0..10).map(|k| mem.u8(0x9ca85c + k)).collect::<Vec<_>>()); }
        // 0x40d1a0(*0x9ca830, *0x9ca834, 512, 240) (asm 0x40e7f0): the view setup, called by 0x40e790 before the GL
        // init; its screen bounds 0x7bd968 / 0x6225cc / 0x7c623c / 0x7c6238 drive the prep's off-screen culling
        // (2026-11-24: they were 0 in the replay, so nothing was culled: 1170 polygons instead of 840)
        picture_size_check(mem);
        let (vw, vh) = (mem.u32(0x9ca830), mem.u32(0x9ca834));
        // 0x40cbd0(*0x9ca830, *0x9ca834) (0x40e790 line 21): the client size 0x467748 / 0x46774c and the ortho bounds
        // 0x4ac09c..0x4ac0a8 (2026-11-24, real-time window: the game drew into 320 x 200, the exe's defaults)
        // wider activity (marked option, 2026-11-24, default off): the game itself runs at the wide view,
        // so its own zone visibility and object activity use the wide frustum (diverges from the original on purpose)
        match self.io.wide {
            // widescreen, single build (plan item 6; BBLIT runs the game in its wide window): the game's own view is the 4:3
            // view at the output height with the wide client size and GL bounds (the copy pass's r_view_comp without its
            // compression, which BBLIT applies around each build: r_begin_build)
            Some((ow, oh, _)) => {
                let ow4 = (oh * 4 / 3).min(ow).max(1);
                self.r_view(mem, ow4, oh, 0x200, 0xf0);
                self.run(mem, 0x40cbd0, &[ow, oh]);
                self.wide_gl(mem, ow, oh);
            }
            None => self.r_view(mem, vw, vh, 0x200, 0xf0),
        }
        self.r_tex_init(mem);
    }
    /// The view set-up of 0x40e790 (moved out of r_init 2026-11-24 for the widescreen pass): client size and ortho
    /// bounds (0x40cbd0), the view words (0x40d1a0(out w, out h, virtual w, virtual h)), 0x40daf0, the GL projection
    pub fn r_view(&mut self, mem: &mut Mem, ow: u32, oh: u32, virt_w: u32, virt_h: u32) {
        self.run(mem, 0x40cbd0, &[ow, oh]);
        self.run(mem, 0x40d1a0, &[ow, oh, virt_w, virt_h]);
        self.run(mem, 0x40daf0, &[]);
        self.gl.call(mem, 0x7c90ac, &[0x1701]);
        self.gl.call(mem, 0x7c9090, &[]);
        let (w, h, near) = (mem.i32(0x467748) as f64, mem.i32(0x46774c) as f64, mem.i32(0x4efb3c) as f64);
        let mut words = Vec::new();
        for v in [w * -0.5, w * 0.5, h * -0.5, h * 0.5, near, 65536.0] { let b = f64::to_bits(v); words.push(b as u32); words.push((b >> 32) as u32); }
        self.gl.call(mem, 0x7c946c, &words);
        self.gl.call(mem, 0x7c90ac, &[0x1700]);
    }
    /// 0x422050, the end of the GL setup (called at the end of 0x40e790): texture limits and conversion tables per GL vendor
    /// (0x4ac024 max size, 0x4b1cc0.. modes); glGetString answers 0 here, so the vendor-default case runs.
    pub fn r_tex_init(&mut self, mem: &mut Mem) { self.run(mem, 0x422050, &[]); }
    /// The level's textures, as the level load uploads them: the generated 0x422a40 (OpenGL branch: walks the in-arena
    /// TIM block at 0x4b1cb8 and converts / uploads each through 0x423490). Called once after r_init (Advisor 2026-11-23).
    pub fn r_textures(&mut self, mem: &mut Mem) { self.run(mem, 0x422a40, &[]); }
    /// A generated render-side function by address (harness use, hand-written 2026-11-24).
    pub fn r_call(&mut self, mem: &mut Mem, f: u32, args: &[u32]) -> u32 { self.run(mem, f, args) }
    pub fn r_render_parts(&mut self, mem: &mut Mem, list: u32) { self.run(mem, 0x40a1f0, &[list]); }
    pub fn r_render_44b370(&mut self, mem: &mut Mem, a: u32) { self.run(mem, 0x44b370, &[a]); }
    pub fn r_render_44c4b0(&mut self, mem: &mut Mem, a: u32) { self.run(mem, 0x44c4b0, &[a]); }
    pub fn r_render_40cc10(&mut self, mem: &mut Mem, a: u32, b: u32, c: u32) { self.run(mem, 0x40cc10, &[a, b, c]); }
    pub fn r_render_text(&mut self, mem: &mut Mem, a: u32) { if sim::env_var!("GLYPHDBG").as_deref() == Ok("2") { thread_local! { static K: std::cell::Cell<u32> = const { std::cell::Cell::new(0) }; } if K.with(|k| { k.set(k.get() + 1); k.get() % 30 == 0 }) { eprintln!("GLYPHDBG render_text buf {a:#x} n {} in_level {}", mem.i32(0x4b39a8), crate::menuhost::IN_LEVEL.load(std::sync::atomic::Ordering::Relaxed)); } } crate::menuhost::frame_end_log(mem); if !crate::menuhost::title_render_text(self, mem, a) { self.run(mem, 0x44cfa0, &[a]); } crate::padglyph::end_text(); self.io.prep_done = true; }   // the frame preparation's last call (widescreen pass trigger)
    pub fn r_present(&mut self, mem: &mut Mem) { self.run(mem, 0x40d440, &[]); }
    pub fn r_render_reset(&mut self, mem: &mut Mem) { self.run(mem, 0x413f00, &[]); }
    /// out.redraw = the window's repaint (0x40e270, WM_PAINT): the draw (*0x4b1a70)() = 0x4124b0 unless the byte 0x4b3e48
    /// is set, then in GL mode (0x4ac094 == 2) the wglSwapBuffers slot 0x7c9490 (its frame is the one the gate compares)
    pub fn r_redraw(&mut self, mem: &mut Mem) {
        // the loading picture's hold at the first repaint after the load, before the new level's first frame is drawn
        // (2026-12-01: the picture after New Game showed only briefly: in some loads the same main-loop iteration
        // draws the new level before the pacer entry, and that dark first frame stayed up for the hold; advisor PROCEED).
        // Not inside the load (0x42e7a0 on the generated call stack: its repaints present the picture itself); not
        // re-entered while waiting. The pacer entry stays the fallback (whichever comes first holds; LOADPIC is taken once).
        if !HOLDING.swap(true, std::sync::atomic::Ordering::Relaxed) {
            if !sim::gen::CALLS.with(|c| c.borrow().contains(&0x42e7a0)) && !loading_hold().is_zero() {
                HELD_ITER.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            HOLDING.store(false, std::sync::atomic::Ordering::Relaxed);
        }
        C80.store(sim::gen::mark_ns(), std::sync::atomic::Ordering::Relaxed);
        // BBLIT probe.c c8_draw: the engine's fill before the draw (vertex pool index, arena use, sort entries when the draw
        // runs), read by the next build's room-depth backoff (fog.c ft_yg_build_begin G4)
        let gate = mem.u32(0x4b1d00) == 0 && mem.i32(0x4e5e40) > 0;
        let arena = mem.u32(0x4e5e44); let cur = mem.u32(0x4efb8c);
        self.io.g4_last = (mem.u32(0x623654), if arena != 0 && cur >= arena && cur <= arena + 1_000_000 { cur - arena } else { 0 }, if gate { sort_entries(mem) } else { 0 });
        // BBLIT c8_draw: ours = gate (bb_render_ready: our renderer is up); decides snapshot vs the game's own frame
        self.gl.ours = gate;
        FIRST_START.store(mem.u8(0x4b1a31) != 0, std::sync::atomic::Ordering::Relaxed);
        self.r_redraw_inner(mem);
        C81.store(sim::gen::mark_ns(), std::sync::atomic::Ordering::Relaxed);
    }
    fn r_redraw_inner(&mut self, mem: &mut Mem) {
        self.io.prep_done = false;
        // HFR2 recorder: the camera of this picture (only the wide pass set it, so the 4:3 picture blended with a zero
        // camera and never saw a cut; fix 2026-11-25: the 4:3 picture wobbled)
        self.gl.rec_cam = cam6(mem);
        // BBLIT bb_gl_sink: the recorder records only while the draw runs in an `ours` step
        if mem.u8(0x4b3e48) == 0 { self.gl.rec_window = self.gl.ours; self.run(mem, 0x4124b0, &[]); self.gl.rec_window = false; }
        // widescreen: a redraw that is not the wide pass (logo screens, load fades, skipped frames) shows the game's 4:3
        // picture centred in the wide output (a 4:3 viewport, pillarboxed)
        if let Some((ow, oh, _)) = self.io.wide {
            self.gl.call(mem, 0x7c660c, &[0, 0, ow, oh]);   // the game's own picture is wide (single build, or wider activity)
        } else if let Some((ow, oh, _)) = self.io.wide {
            let (cw, ch) = (mem.u32(0x9ca830).max(1), mem.u32(0x9ca834).max(1));
            let vw = (cw as u64 * oh as u64 / ch as u64) as u32;
            self.gl.call(mem, 0x7c660c, &[ow.saturating_sub(vw) / 2, 0, vw, oh]);
        }
        self.gl.call(mem, 0x7c9490, &[0]);
    }
    /// out.draw_dist (0x40cc80's entry, make_0040cc80.py): the zone draw distance b passes unchanged (BBLIT scales the
    /// computed range afterwards, r_fog_post); remembered for r_fog_post's 0xfffc test
    pub fn r_draw_dist(&mut self, m: &mut Mem, d: i32) -> i32 {
        DD_B.with(|c| c.set(d));   // r_fog_post: BBLIT leaves the b = 0xfffc call (3D HUD / backdrop) as it is
        // DDLOG=1 (diagnostics): how often the former input-side clamp (b scaled x2 + K u, capped 0xffff) would have fired
        if sim::env_var!("DDLOG").is_ok() && d != 0xfffc { let fd = m.i32(0x9ca83c); let ku = if (0..=2).contains(&fd) { ((9 * fd) >> 1) as f64 * m.u16(0x4b38a0) as f64 } else { 0.0 };
            if 2.0 * (d as f64 + ku) - ku > 65535.0 { thread_local! { static N: std::cell::Cell<u32> = const { std::cell::Cell::new(0) }; } let n = N.with(|c| { c.set(c.get() + 1); c.get() }); if n % 300 == 1 { eprintln!("[dd] old 0xffff clamp would fire ({n} calls)"); } } }
        d
    }
    /// out.cull_guard (make_0040fe90.py / make_00411b10.py): kind 0 the stored x bound, 1 / 2 the stored vertical clip half
    /// (rooms / parts), 3 / 4 the portal test's x / y bound; BBLIT values while widescreen is on, else the original
    pub fn r_cull_guard(&mut self, m: &mut Mem, kind: i32, v: u32) -> u32 {
        // BBLIT fog.c ft_yg_build_begin (M5b, plan item 7), while its renderer draws (widescreen on): the engine's vertical
        // clip height for rooms and parts is h (1 + v_guard) (v_guard 30; kinds 1 and 2 store its half), the portal test's
        // bounds are x and y half-sizes (1 + portal_guard) (portal_guard 100; kinds 3 and 4); the stored x bound stays stock
        if !self.hor_on() { return v; }
        match kind {
            1 | 2 => ((m.u16(0x4efb4e) as u32 * 130 / 100).min(0xffff)) >> 1,
            3 | 4 => v.saturating_mul(200) / 100,
            _ => v,
        }
    }
    /// out.quad_cull (make_0040fdc0.py): the rplay enhancement switch
    pub fn r_quad_cull(&mut self, _m: &mut Mem) -> i32 { self.io.quad_fix as i32 }
    /// out.room_depth (make_0040fe90.py, BBLIT P-FT2): zones up to this many levels beyond their portal limit are drawn while
    /// widescreen and Draw distance are on (BBLIT room_depth 3 with the G4 backoff, r_begin_build); 0 = the original's
    /// portal limit (player report P2, 2026-12-05: keyed on widescreen alone, Draw distance off still drew the far rooms)
    pub fn r_room_depth(&mut self, _m: &mut Mem) -> i32 { if self.far_rooms() { self.io.g4_eff.0 } else { 0 } }
    /// the rooms beyond the original's portal limit are drawn (room_depth / room_mask): widescreen and the Draw distance toggle
    fn far_rooms(&self) -> bool { self.hor_on() && sim::features::on(sim::features::Feature::DrawDistance) }
    /// out.pad_post (make_004065e0.py, after the pad parse 0x4491c0 at call site 0x40660b; BBLIT-Remaster input.c n1_post jump
    /// buffer, jump_buf = 4 ticks, parity row 12): a jump press up to JUMPBUF ticks before the player can jump still jumps.
    /// The press tick sets the bit itself; the next JUMPBUF-1 ticks OR the jump bit (remap word gd+0x34) into the held
    /// words gd+0x0a and gd+0x3e until the player's state +0x17c enters a jump state (7, 9, 8, 26, 72, 78). Reset on a
    /// player change and whenever the game does not drive the player (pause, menu, load, demo). The press edge is read
    /// from the game's raw word gd+0x10 (pad and keyboard; BBLIT reads the XInput button).
    /// out.act_limit / act_last (make_00447d40.py, BBLIT M5-AR): render/src/actdist.rs
    pub fn r_act_limit(&mut self, m: &mut Mem, dist: i32, actor: i32) -> i32 { crate::actdist::limit(m, dist, actor as u32) }
    pub fn r_act_last(&mut self, _m: &mut Mem, _actor: i32) -> i32 { crate::actdist::last() }
    /// out.quad_split (render_gen.sh, BBLIT R2' no_quad_split): in widescreen the engine's quad split is off (whole quads);
    /// QUADSPLIT=1 = the original
    pub fn r_quad_split(&mut self, _m: &mut Mem) -> u32 { if self.io.wide.is_some() && sim::env_var!("QUADSPLIT").as_deref() != Ok("1") { 0 } else { 2 } }
    /// out.part_pool (make_0042e7a0.py): BBLIT's larger part pool in the playable build
    pub fn r_part_pool(&mut self, m: &mut Mem) { if sim::features::on(sim::features::Feature::PartPool) && crate::sdlwin::active() { crate::actdist::part_pool_extend(m); } }
    /// BBLIT on_levelload (probe.c 522, the pre-detour at 0x42e7a0's entry): lvl_index++ = level_gen (audit M11)
    pub fn r_level_entry(&mut self, m: &mut Mem) {
        crate::langscreen::at_level_entry(self, m);   // the Europe edition's language screen, before the first level
        // R1: a load starts without a loading picture; one drawn in this load arms the hold again (advisor: no stale
        // first-frame time from a load whose hold returned early)
        *crate::menuhost::LOADPIC.lock().unwrap() = None;
        crate::menumode::title_input_due();   // the title's input changes with its look
        crate::menudraw::latch_title_new_menus();   // the title's "New menus" for this visit (frame art and layout alike)
        // the title's menu overlay ends with the title (2026-12-01: it stayed over the loading picture after New
        // Game): its lines and panel are published per frame by the game's text drawing (menuhost::title_render_text),
        // which does not run during a load, so the last title frame's overlay lived on over the picture
        crate::menudraw::set_title_lines(None);
        crate::menudraw::set_title_panel(None);
        crate::menudraw::set_pause_hint(None);
        LEVEL_ID.store({ let b = m.u32(0x52fd00); if b != 0 { m.u32(b + 0x10000) } else { 0 } }, std::sync::atomic::Ordering::Relaxed);
        sim::otlog::level_entry(LEVEL_GEN.load(std::sync::atomic::Ordering::Relaxed).wrapping_add(1), LEVEL_ID.load(std::sync::atomic::Ordering::Relaxed));   // this level's choice: depth or order
        let g = LEVEL_GEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed); if sim::env_var!("LEVELGEN").is_ok() { eprintln!("LEVELGEN {} cow {} level {:#x}", g + 1, sim::pages::COW_COPIES.load(std::sync::atomic::Ordering::Relaxed), { let b = m.u32(0x52fd00); if b != 0 { m.u32(b + 0x10000) } else { 0 } }); } }
    /// out.cond_gate (sim::script::cond): BBLIT's dive gate, condition 0x34 false for an actor held beyond its stock range
    pub fn r_cond_gate(&mut self, _m: &mut Mem, id: u8, obj: u32, v: u32) -> u32 { if id == 0x34 && v != 0 && crate::actdist::dive_gated(obj) { 0 } else { v } }
    pub fn r_pad_post(&mut self, m: &mut Mem) {
        if !crate::sdlwin::active() { return; }
        // HINTTEST=<text id>:<step> (test aid 2026-11-30, prompt glyphs): that level text spawned as a hint (0x44e310) at the
        // n-th main-loop step inside a level
        if let Some((id, at)) = sim::env_var!("HINTTEST").ok().and_then(|v| { let (a, b) = v.split_once(':')?; Some((a.parse::<u32>().ok()?, b.parse::<u32>().ok()?)) }) {
            thread_local! { static N: std::cell::Cell<u32> = const { std::cell::Cell::new(0) }; }
            if crate::menuhost::IN_LEVEL.load(std::sync::atomic::Ordering::Relaxed) && N.with(|n| { n.set(n.get() + 1); n.get() == at }) { let r = self.run(m, 0x44e310, &[id, 0, 0]); eprintln!("HINTTEST text {id} spawned: {r:#x}"); }
        }
        // OBJTRACE=1 (diagnostics, plan item 19): objects new to the active list (0x4b39ac, next +0x10) are followed for 90
        // steps: build, object, word +0x0c, position +0xe4 / +0xe8 / +0xec (up = -y)
        if sim::env_var!("OBJTRACE").is_ok() {
            thread_local! { static OT: std::cell::RefCell<(std::collections::HashSet<u32>, Vec<(u32, u32)>)> = Default::default(); }
            let build = m.u32(0x4b18fc);
            OT.with(|ot| { let mut ot = ot.borrow_mut();
                let first = ot.0.is_empty();
                let (mut p, mut n) = (m.u32(0x4b39ac), 0);
                while p != 0 && n < 20000 { if ot.0.insert(p) && !first { ot.1.push((p, build)); } p = m.u32(p + 0x10); n += 1; }
                ot.1.retain(|&(o, b0)| build.wrapping_sub(b0) < 90 && o != 0);
                for &(o, b0) in ot.1.iter() { eprintln!("OBJ b{build} +{} {o:#x} k{:#x} pos {} {} {}", build.wrapping_sub(b0), m.u32(o + 0x0c), m.i32(o + 0xe4), m.i32(o + 0xe8), m.i32(o + 0xec)); }
            });
        }
        // BBLIT M5-AR: this step's actor-distance state, before the object pass (render/src/actdist.rs)
        if sim::features::on(sim::features::Feature::WiderActivation) && crate::actdist::on() { crate::actdist::step_begin(m); }   // the real-time host only (as r_input_poll); JBLOG=1 logs it
        thread_local! { static JB: std::cell::Cell<(i32, u16, u32, u16)> = const { std::cell::Cell::new((0, 0, 0, 0)) }; }
        static BUF: std::sync::OnceLock<i32> = std::sync::OnceLock::new();
        let buf = *BUF.get_or_init(|| sim::env_var!("JUMPBUF").ok().and_then(|v| v.parse().ok()).unwrap_or(0).clamp(0, 10));
        let ram = m.u32(0x52fd00);
        let p = m.u32(0x4b324c);
        let (mut left, mut prev, mut player, mut raw_prev) = JB.with(|c| c.get());
        let gd = ram.wrapping_add(0x10000);
        let drives = drives_player(m);
        let raw = if ram != 0 { m.u16(gd + 0x10) } else { 0 };
        if drives && analog_on() { let (lx, ly) = crate::sdlwin::left_stick(); analog_walk(m, gd, lx, ly.saturating_neg(), 0.12, 0.90); }
        if !drives {
            JB.with(|c| c.set((0, prev, player, raw)));
            return;
        }
        let jbit = m.u16(gd + 0x34);
        let st = m.u16(p + 0x17c);
        if p != player { player = p; left = 0; prev = st; }
        let jump_state = matches!(st, 7 | 9 | 8 | 26 | 72 | 78);
        if buf > 0 && jbit != 0 && raw & jbit != 0 && raw_prev & jbit == 0 {
            left = buf + 1;
        } else if left > 0 {
            if jump_state && st != prev {
                left = 0;
            } else {
                left -= 1;
                if left > 0 && jbit != 0 {
                    m.set_u16(gd + 0x0a, m.u16(gd + 0x0a) | jbit);
                    m.set_u16(gd + 0x3e, m.u16(gd + 0x3e) | jbit);
                    if sim::env_var!("JBLOG").is_ok() { eprintln!("[jb] buffered jump bit, left {left}, state {st}"); }
                }
            }
        }
        if sim::env_var!("JBLOG").as_deref() == Ok("3") { eprintln!("[jb3] st {st} v {} {} pos {} {} yaw {}", m.u16(gd + 0x12) as i16, m.u16(gd + 0x14) as i16, m.i32(p + 0xe4), m.i32(p + 0xec), m.u16(0x4b3e1a)); if sim::env_var!("JBLOG").as_deref() == Ok("3") { eprintln!("[jb4] A {:#x} 3950 {} 3940 {:#x}", m.u16(gd + 0x0a), m.u32(0x4b3950), m.u32(0x4b3940)); } }
        if sim::env_var!("JBLOG").is_ok() && st != prev { eprintln!("[jb] state {prev} -> {st}"); }
        JB.with(|c| c.set((left, st, player, raw)));
    }
    /// out.fog_post (make_0040cc80.py, BBLIT fog_post, 2026-11-26): in the widescreen picture copies the engine's vertex fog is
    /// switched off ([0x4efb60] = -3e38: emitters never fade vertices or move primitives to the blended lists) and the
    /// recorder fogs the frame per pixel instead (glhost fog_on, primsort rnFogOn). FOG=0 = the engine's fog.
    pub fn r_fog_post(&mut self, m: &mut Mem) {
        // BBLIT fog.c fog_post (435-449; advisor 2026-11-27): while its renderer draws with fog, after 0x40cc80 (not for the
        // b = 0xfffc 3D HUD / backdrop call) the computed range D [0x4efb40] is scaled by draw_dist / 100 (200; 100 = as
        // is) and capped at 200000, written back with its derived words, and the engine's vertex fog is off ([0x4efb60] =
        // -3e38; the GPU path fogs per pixel)
        if DD_B.with(|c| c.get()) == 0xfffc { return; }
        // the per-pixel fog follows Fog alone; Draw distance only scales its range (off = 100, the original's range). The
        // Draw distance gate here came from the toggle split (c36671b: ENHANCE -> DrawDistance), so Fog on did nothing
        // with Draw distance off (advisor review 2026-12-06)
        if sim::env_var!("FOG").as_deref() != Ok("1") { return; }
        let dd = if sim::features::on(sim::features::Feature::DrawDistance) { DRAW_DIST } else { 100 };
        let de = m.i32(0x4efb40);
        let dc = if dd != 100 { let x = de as f64 * dd as f64 / 100.0; if x > 200000.0 { 200000 } else { x as i32 } } else { de };
        let fd = dc as f32;
        m.set_i32(0x4efb40, dc);
        m.set_u32(0x4efb44, fd.to_bits());
        m.set_u32(0x4efb48, (-fd).to_bits());
        m.set_u32(0x4efb68, fd.to_bits());
        m.set_u32(0x4efb60, (-3.0e38f32).to_bits());
        m.set_u32(0x4efb64, (1.0f32 / (0.25 * fd)).to_bits());
        self.gl.fog_on = true;
    }
    /// out.room_mask (make_00447d40.py): 3 while rooms beyond the stock depth are drawn (they sleep their actors as marked
    /// rooms do), else 1 (the original)
    pub fn r_room_mask(&mut self, _m: &mut Mem) -> i32 {
        let on = self.far_rooms();
        if on && ROOM_DEPTH > 0 { 3 } else { 1 }
    }
    /// out.screen_x (make_00447d40.py): the actor on-screen test's half-width (BBLIT H1, set per build in r_begin_build)
    pub fn r_screen_x(&mut self, _m: &mut Mem) -> i32 { self.io.h1_n }
    pub fn r_indirect(&mut self, mem: &mut Mem, ptr: u32, args: &[u32]) -> u32 {
        if ptr == 0x7c6304 { return self.io.gl_string(mem, args.first().copied().unwrap_or(0)); }   // glGetString: the host's strings (loadio)
        if self.gl.is_gl_slot(ptr) { return self.gl.call(mem, ptr, args); }
        // R1 (BBLIT parity, 2026-12-01): 0x413be0, the file-load progress quad of 0x423bd0 (the only caller): the startup
        // logos (under 0x42e370) and every loading picture (under the level load 0x42e7a0). It is the game's own 4:3
        // picture: drawn without the Hor+ x expansion a wide build left in xscale3d (it stretched the quad to the wide
        // width; BBLIT's engine draws it at its 4:3 client). In the level load it also starts the picture's 3 s hold
        // (one recogniser for both: every loading picture is held, no name filter)
        if ptr == 0x4b1a7c {
            // no menu overlay over a logo or a loading picture (see r_level_entry)
            crate::menudraw::set_title_lines(None);
            crate::menudraw::set_title_panel(None);
            crate::menudraw::set_pause_hint(None);
            if sim::gen::CALLS.with(|c| c.borrow().contains(&0x42e7a0)) && crate::sdlwin::active() && sim::features::on(sim::features::Feature::LoadingHold) {
                let mut lp = crate::menuhost::LOADPIC.lock().unwrap();
                if lp.is_none() { *lp = Some(None); }   // its first frame is timed at the swap (glhost)
            }
            // wide: the bars beside the 4:3 picture. The game clears only at the first progress step (0x423bd0, 0x800): at its
            // 4:3 client the picture covers the screen; here later steps left the previous wide frame in the bars (seen in the
            // 2026-12-01 tour frames). Its own clear 0x413f00 before the full-screen quad (rect 0,0..639), not the bar quad.
            if self.io.wide.is_some() && mem.f32(0x6235b0) == 0.0 && mem.f32(0x6235b8) == 639.0 { self.run(mem, 0x413f00, &[]); }
            let xs = self.gl.state.xscale3d;
            self.gl.state.xscale3d = 1.0;
            let r = self.run(mem, 0x413be0, args);
            self.gl.state.xscale3d = xs;
            return r;
        }
        // SLOTLOG (diagnostics, 2026-11-24): counts of back-end slot calls by the innermost pass, printed every 300
        if sim::env_var!("SLOTLOG").is_ok() {
            thread_local! { static N: std::cell::RefCell<std::collections::BTreeMap<(u32, u32), u32>> = Default::default(); static T: std::cell::Cell<u32> = Default::default(); }
            let pass = sim::gen::CALLS.with(|c| { let c = c.borrow(); c.iter().rev().find(|f| [0x44b370u32, 0x44c4b0, 0x44bb50, 0x40efb0, 0x411b10].contains(f)).copied().unwrap_or_else(|| c.last().copied().unwrap_or(0) | 0x8000_0000) });
            N.with(|n| *n.borrow_mut().entry((pass, ptr)).or_insert(0) += 1);
            T.with(|t| { t.set(t.get() + 1); if t.get() % 20000 == 0 { N.with(|n| eprintln!("[slots] {:x?}", n.borrow())); } });
        }
        // vertex identity (HFR rebuild): the pool range a writer slot fills gets its key (BBLIT-Remaster's notes: rooms 0x4b1aa4
        // key = 2nd argument, parts 0x7c9618 key = 1st argument, billboards 0x7c624c key = 1st argument | 2)
        // audit B2 (2026-11-26, BBLIT mark.c w_pre): a shadow's part pointer is a shared scratch buffer, so a shadow is keyed by
        // its actor [[0x4efac0]+0x30] | 1; the 3D HUD (0x44b370) part | 3; a billboard by its instance's actor
        // [arg 9 + 0x34] | 2 (10th stack dword), its vertices offset by the actor's billboard ordinal in this frame << 4
        let caller = if ptr == 0x7c9618 { sim::gen::CALLS.with(|c| c.borrow().last().copied()) } else { None };
        if ptr == 0x7c9618 && sim::env_var!("SLOTDBG").is_ok() { thread_local! { static N: std::cell::Cell<u32> = const { std::cell::Cell::new(0) }; } N.with(|n| { n.set(n.get() + 1); if n.get() % 2000 == 1 { eprintln!("[slotdbg] part slot caller {:x?} arg {:#x} n {}", caller, args.first().copied().unwrap_or(0), n.get()); } }); }
        let mut bb_local = 0u16;
        let wkey = match ptr {
            0x4b1aa4 => args.get(1).copied().unwrap_or(0) & !3,
            0x7c9618 => match caller {
                // ACTOR (0x44c4b0, BBLIT ret_actor 0x44ca31): the part itself (mark.c obj = esp[1])
                Some(0x44c4b0) => args.first().copied().unwrap_or(0),   // raw, as mark.c (|1 is the shadows' mark)
                Some(0x44bb50) => { let o = mem.u32(0x4efac0); if o != 0 { mem.u32(o + 0x30) & !3 | 1 } else { 0 } }
                Some(0x44b370) => { let a = args.first().copied().unwrap_or(0); if a != 0 { a & !3 | 3 } else { 0 } }
                _ => 0,   // another caller (0x40e790): BBLIT tag PART, obj 0 (no key; advisor 2026-11-26)
            },
            0x7c624c => {
                let inst = args.get(9).copied().unwrap_or(0);
                let o = if inst != 0 { mem.u32(inst + 0x34) & !3 | 2 } else { 0 };
                // FARLOG (diagnostic, P2 (c) 2026-12-05): a billboard of an actor whose room is a far room (zone flag bit 1):
                // the actor's flags and whether it is in this step's active list 0x4b39ac (linked at +0x10)
                if o != 0 && sim::env_var!("FARLOG").is_ok() {
                    let a = o & !3; let room = mem.i16(a + 0x26);
                    let n = (mem.i16(0x4b39dc) as i32).clamp(0, 24) as u32;
                    let fl = (0..n).find(|&i| mem.i16(0x4b3460 + 0x14 * i) == room).map(|i| mem.u8(0x4b3462 + 0x14 * i));
                    if fl.is_some_and(|f| f & 2 != 0) {
                        let mut inl = false; let (mut p, mut k) = (mem.u32(0x4b39ac), 0); while p != 0 && k < 4000 { if p == a { inl = true; break; } p = mem.u32(p + 0x10); k += 1; }
                        thread_local! { static SEEN: std::cell::RefCell<std::collections::HashMap<u32, u32>> = Default::default(); }
                        let sw = self.gl.swaps;
                        if SEEN.with(|s| { let mut s = s.borrow_mut(); let e = s.entry(a).or_insert(0); let due = *e == 0 || sw.wrapping_sub(*e) >= 300; if due { *e = sw.max(1); } due }) {
                            eprintln!("[farlog] swap {sw} actor {a:#x} room {room} zflag {:#x} +4 {:#x} +8 {:#x} +18 {:#x} +24 {} +2c {} +3c {:#x} active-list {inl} pos {} {} {}", fl.unwrap(), mem.u32(a + 4), mem.u32(a + 8), mem.u32(a + 0x18), mem.i32(a + 0x24), mem.i16(a + 0x2c), mem.u8(a + 0x3c), mem.i32(a + 0xe4), mem.i32(a + 0xe8), mem.i32(a + 0xec));
                        }
                    }
                }
                if o != 0 {
                    thread_local! { static ORD: std::cell::RefCell<(u32, std::collections::HashMap<u32, u16>)> = Default::default(); }
                    let sw = self.gl.swaps;
                    bb_local = ORD.with(|c| { let mut c = c.borrow_mut(); if c.0 != sw { c.0 = sw; c.1.clear(); } let e = c.1.entry(o).or_insert(0); let n = *e; *e += 1; n }) << 4;
                }
                o
            }
            _ => 0,
        };
        // BBLIT mark.c writers: the tag over the range a slot fills, also without a key (text, overlays, bars, HUD bar)
        let btag: u8 = match ptr {
            0x4b1aa4 => 1,
            0x7c9618 => match caller { Some(0x44c4b0) => 3, Some(0x44bb50) => 4, Some(0x44b370) => 5, _ => 2 },
            0x7c624c => 6, 0x7c6250 => 7, 0x4b1a5c | 0x4b1a60 => 8, 0x4b1a64 => 9, 0x4b1a68 => 10,
            _ => 0,
        };
        if wkey == 0 && btag != 0 {
            let a0 = mem.i32(0x623654).max(0) as usize;
            let f = BACKEND.iter().find(|&&(s, _)| s == ptr).unwrap().1;
            let r = self.run(mem, f, args);
            let b0 = (mem.i32(0x623654).max(0) as usize).min(self.gl.pool_tag.len());
            for i in a0..b0 { self.gl.pool_tag[i] = btag; }
            return r;
        }
        if wkey != 0 {
            let a0 = mem.i32(0x623654).max(0) as usize;
            let f = BACKEND.iter().find(|&&(s, _)| s == ptr).unwrap().1;
            let r = self.run(mem, f, args);
            let b0 = (mem.i32(0x623654).max(0) as usize).min(self.gl.pool_obj.len());
            // the part writer's caller (BBLIT mark.c, by return address 0x44ca31 / 0x44be06 / 0x44b456 / 0x44b482; each of
            // 0x44c4b0, 0x44bb50, 0x44b370 calls the slot directly, 0x40e790 too)
            if ptr == 0x7c9618 && sim::env_var!("KINDLOG").is_ok() { thread_local! { static S: std::cell::RefCell<std::collections::HashSet<Vec<u32>>> = Default::default(); } let c = sim::gen::CALLS.with(|c| { let c = c.borrow(); c[c.len().saturating_sub(4)..].to_vec() }); if S.with(|s| s.borrow_mut().insert(c.clone())) { eprintln!("KINDLOG {:x?}", c); } }
            let kind = if ptr == 0x7c9618 { match sim::gen::CALLS.with(|c| c.borrow().last().copied()) { Some(0x44c4b0) => 1, Some(0x44bb50) => 2, Some(0x44b370) => 3, _ => 4 } } else { 0 };
            // a billboard's sky / no-fog flags from its instance's actor (BBLIT mark.c: actor_fl for 0x40a6c0 too; audit B11),
            // in the top nibble as the part writer's
            let kind = if ptr == 0x7c624c { let inst = args.get(9).copied().unwrap_or(0); if inst != 0 { sim::mem::actor_fl(mem, mem.u32(inst + 0x34)) } else { 0 } } else { kind };
            // an actor part's flags from the current object's actor [[0x4efac0]+0x34] (BBLIT mark.c w_pre, BB_TAG_ACTOR)
            let kind = if btag == 3 { let gd = mem.u32(0x4efac0); kind | if gd != 0 { sim::mem::actor_fl(mem, mem.u32(gd + 0x34)) } else { 0 } } else { kind };
            for i in a0..b0 { self.gl.pool_tag[i] = btag; if self.gl.pool_obj[i] == 0 || true { self.gl.pool_obj[i] = wkey; self.gl.pool_local[i] = bb_local.wrapping_add((i - a0) as u16); if let Some(k) = self.gl.pool_kind.get_mut(i) { *k = kind; } } }
            return r;
        }
        // object fade-in: the mesh draws (0x414590 / 0x414b40) that 0x44b370's object pass makes; the object is its
        // context's +0x34 (ctx = *0x4efac0)
        // (2026-11-24: carrots still popped in: they come from the active-list pass 0x44c4b0, same context field)
        // (again 2026-11-24, SLOTLOG: carrots in 0x44c4b0 also draw through 0x4b1aa4 / 0x4b1a9c / 0x7c624c: every back-end slot)
        if BACKEND.iter().any(|&(s, _)| s == ptr) && self.io.fade.is_some()
            && sim::gen::CALLS.with(|c| { let c = c.borrow(); c.contains(&0x44b370) || c.contains(&0x44c4b0) }) {
            let obj = mem.u32(mem.u32(0x4efac0).wrapping_add(0x34));
            let f = self.io.fade.as_mut().unwrap();
            let now = std::time::Instant::now();
            let gap = std::time::Duration::from_millis(250);
            let busy = f.any.map_or(false, |t| now.duration_since(t) < gap);   // objects were drawn just before (not a load)
            f.any = Some(now);
            // a new object (first drawn now) fades in too, unless nothing was drawn just before (a load) (fix 2026-11-24:
            // new objects got a start in the past = no fade; close carrots are created as Bugs approaches)
            let past = now - std::time::Duration::from_secs(60);
            let e = f.seen.entry(obj).or_insert((past, if busy { now } else { past }));
            if e.0 != past && now.duration_since(e.0) >= gap && busy { e.1 = now; }   // reappeared after an absence: fade from here
            e.0 = now;
            let a = (now.duration_since(e.1).as_secs_f32() / f.secs).min(1.0);
            if sim::env_var!("FADELOG").is_ok() && e.1 == now { eprintln!("[fade] start obj {obj:#x} slot {ptr:#x} pass {}", if sim::gen::CALLS.with(|c| c.borrow().contains(&0x44c4b0)) { "44c4b0" } else { "44b370" }); }
            if f.seen.len() > 4096 { f.seen.retain(|_, v| now.duration_since(v.0) < std::time::Duration::from_secs(5)); }
            let BACKEND_F = BACKEND.iter().find(|&&(s, _)| s == ptr).unwrap().1;
            let prev = self.gl.state.fade;   // nested slot calls keep the outer factor
            self.gl.state.fade = a;
            let r = self.run(mem, BACKEND_F, args);
            self.gl.state.fade = prev;
            return r;
        }
        match BACKEND.iter().find(|&&(s, _)| s == ptr) {
            Some(&(_, f)) => self.run(mem, f, args),
            // a function pointer in the game's data that is not a back-end slot (2026-11-24: the loader's 0x4ac118 =
            // 0x425f10 / 0x425d60 by mode): call what it holds now, if that is a generated function
            None => { let target = mem.u32(ptr); self.run(mem, target, args) }   // run() panics if nothing is generated there
        }
    }
}

// ---- the generated level loader's C runtime (2026-11-24): render/src/loadio.rs; qsort calls the generated comparator ----
impl RenderHost {
    /// the main loop's level loads (common.py: 0x430e60 -> level_prepare, 0x430f80 -> level_load): the generated originals,
    /// which run the generated loader 0x42e7a0 over the user's game folder and the post-load setup
    pub fn r_level_prepare(&mut self, m: &mut Mem, level: u32) { self.run(m, 0x430e60, &[level]); }
    pub fn r_level_load(&mut self, m: &mut Mem, level: u32) { crate::actdist::level_loaded(); self.run(m, 0x430f80, &[level]); }
    pub fn r_fd_open(&mut self, m: &mut Mem, p: u32, o: u32, md: u32) -> u32 { self.io.fd_open(m, p, o, md) }
    pub fn r_fd_read(&mut self, m: &mut Mem, fd: u32, b: u32, n: u32) -> u32 { self.io.fd_read(m, fd, b, n) }
    pub fn r_fd_seek(&mut self, m: &mut Mem, fd: u32, o: u32, w: u32) -> u32 { self.io.fd_seek(m, fd, o, w) }
    pub fn r_fd_close(&mut self, m: &mut Mem, fd: u32) -> u32 { self.io.fd_close(m, fd) }
    pub fn r_file_open(&mut self, m: &mut Mem, p: u32, md: u32) -> u32 { self.io.file_open(m, p, md) }
    pub fn r_file_read(&mut self, m: &mut Mem, b: u32, sz: u32, n: u32, f: u32) -> u32 { self.io.file_read(m, b, sz, n, f) }
    pub fn r_file_write(&mut self, m: &mut Mem, b: u32, sz: u32, n: u32, f: u32) -> u32 { self.io.file_write(m, b, sz, n, f) }
    pub fn r_file_close(&mut self, m: &mut Mem, f: u32) -> u32 { self.io.file_close(m, f) }
    pub fn r_file_rewind(&mut self, m: &mut Mem, f: u32) { self.io.file_rewind(m, f) }
    pub fn r_file_seek(&mut self, m: &mut Mem, f: u32, o: u32, w: u32) -> u32 { self.io.file_seek(m, f, o, w) }
    pub fn r_file_tell(&mut self, m: &mut Mem, f: u32) -> u32 { self.io.file_tell(m, f) }
    pub fn r_file_gets(&mut self, m: &mut Mem, b: u32, n: u32, f: u32) -> u32 { self.io.file_gets(m, b, n, f) }
    pub fn r_str_scanf(&mut self, m: &mut Mem, b: u32, f: u32, va: &[u32]) -> u32 { self.io.str_scanf(m, b, f, va) }
    pub fn r_chdir(&mut self, _m: &mut Mem, _p: u32) -> u32 { 0 }
    pub fn r_command_line(&mut self, m: &mut Mem) -> u32 { self.io.command_line(m) }
    pub fn r_qpf_at(&mut self, m: &mut Mem, a: u32) { let q = self.io.qpf; m.set_u32(a, q as u32); m.set_u32(a + 4, (q >> 32) as u32); }
    pub fn r_lang_id(&mut self, _m: &mut Mem) -> u32 { self.io.lang }
    /// `OemKeyScan(ch)` as Windows answers it, from the user's keyboard layout (SDL: the key that types `ch`, by its
    /// physical position); QWERTY when SDL does not know the key. Only the Europe v1.0 key-map default asks (AZERTY test).
    pub fn r_oem_key_scan(&mut self, _m: &mut Mem, ch: u32) -> u32 {
        use sdl3_sys::{keyboard::SDL_GetScancodeFromKey, keycode::SDL_Keycode};
        sim::edition::scan_via(ch, |c| {
            // SDL keycodes of letters, digits and space are their lower-case characters; scancodes are USB HID usages
            let sc = unsafe { SDL_GetScancodeFromKey(SDL_Keycode(c as u32), std::ptr::null_mut()) }.0 as u32;
            match sc {
                4..=29 => Some((b'a' + (sc - 4) as u8) as char),
                30..=38 => Some((b'1' + (sc - 30) as u8) as char),
                39 => Some('0'),
                44 => Some(' '),
                0 => sim::edition::qwerty_scan(c as u32).ne(&0xffff_ffff).then_some(c),   // unknown to SDL: QWERTY
                _ => None,
            }
        })
    }
    /// the machine-dependent init results (DirectInput device flag, GL probe, machine probe, display modes) come from
    /// the host's profile (LoadIo::probe: memory ranges); the GL probe reports a usable driver
    pub fn r_input_init(&mut self, m: &mut Mem) { self.io.apply_probe(m, "input") }
    pub fn r_gl_probe(&mut self, m: &mut Mem) -> u32 { m.set_u32(0x4b1ab4, 1); 1 }
    pub fn r_machine_probe(&mut self, m: &mut Mem) { self.io.apply_probe(m, "machine") }
    pub fn r_video_modes(&mut self, m: &mut Mem) { self.io.apply_probe(m, "video") }
    pub fn r_screen_size(&mut self, _m: &mut Mem, which: u32) -> u32 { if which == 0 { self.io.screen.0 } else { self.io.screen.1 } }
    pub fn r_ticks(&mut self, m: &mut Mem) -> u32 {
        if crate::sdlwin::active() { return crate::sdlwin::elapsed_at(crate::sdlwin::SITE_TICKS).as_millis() as u32; }
        match self.io.boot_clock.as_mut() { Some(t) => { *t += 16; *t } None => sim::phase_b::OutsideB::ticks(&mut self.inner, m) }
    }
    // real-time host (window open, hand-written 2026-11-24, step4/REALTIME_HOST.md); otherwise the gate host's
    /// BBLIT pacer.c on_pacer (plan item 5): with the frame limiter on ([0x45f2a4]), sleep to 1 ms before the deadline
    /// [0x7c95e8] + [0x7c95c8], then spin to 0.2 ms before it; late, or a reset deadline (remain > 2 periods): the original
    /// decides. On the real clock (not logged); a replay paces itself.
    fn pacer_sleep(&self, m: &Mem) {
        if m.u32(0x45f2a4) == 0 { return; }
        let q = self.io.qpf as i128;
        let tpf = (m.u32(0x7c95c8) as u64 | (m.u32(0x7c95cc) as u64) << 32) as i64 as i128;
        let deadline = (m.u32(0x7c95e8) as u64 | (m.u32(0x7c95ec) as u64) << 32) as i64 as i128 + tpf;
        let raw = || crate::sdlwin::raw_elapsed().as_nanos() as i128 * q / 1_000_000_000;
        let remain = deadline - raw();
        if tpf <= 0 || remain <= 0 || remain > 2 * tpf { return; }
        let margin = q / 1000;
        if remain > margin { std::thread::sleep(std::time::Duration::from_nanos(((remain - margin) * 1_000_000_000 / q) as u64)); }
        while raw() < deadline - q / 5000 { std::hint::spin_loop(); }
    }
    fn rt_counter(&self, site: u8) -> u64 { (crate::sdlwin::elapsed_at(site).as_nanos() * self.io.qpf as u128 / 1_000_000_000) as u64 }
    pub fn r_qpc_at(&mut self, m: &mut Mem, a: u32) {
        if !crate::sdlwin::active() { return sim::phase_b::OutsideB::qpc_at(&mut self.inner, m, a); }
        // PACESTAT=1 (diagnostics): every 10 s the intervals between the pacer's calls (a pacer QPC read over 2 ms after
        // the previous one starts a call) and its mode words (0x45f2a4 limiter, 0x4b2277, 0x4b1924 skip count, 0x4b1d00)
        if a == 0x7c95d8 && sim::env_var!("PACESTAT").is_ok() {
            thread_local! { static PS: std::cell::RefCell<(Option<std::time::Instant>, Option<std::time::Instant>, Vec<f32>, Option<std::time::Instant>)> = const { std::cell::RefCell::new((None, None, Vec::new(), None)) }; }
            PS.with(|ps| { let mut ps = ps.borrow_mut(); let now = std::time::Instant::now();
                let new_call = ps.0.is_none_or(|l| now.duration_since(l).as_secs_f32() > 0.002);
                ps.0 = Some(now);
                if new_call { if let Some(l) = ps.1 { let g = now.duration_since(l).as_secs_f32() * 1000.0; ps.2.push(g); } ps.1 = Some(now); }
                if ps.3.is_none() { ps.3 = Some(now); }
                if now.duration_since(ps.3.unwrap()).as_secs() >= 10 && !ps.2.is_empty() {
                    let mut v = std::mem::take(&mut ps.2); v.sort_by(|a, b| a.partial_cmp(b).unwrap());
                    let q = |f: f32| v[((v.len() - 1) as f32 * f) as usize];
                    eprintln!("[pacestat] n {} p1 {:.1} p10 {:.1} p50 {:.1} p90 {:.1} max {:.1} ms; 45f2a4 {} 4b2277 {} 4b1924 {} 4b1d00 {}", v.len(), q(0.01), q(0.1), q(0.5), q(0.9), q(1.0), m.i32(0x45f2a4), m.u8(0x4b2277), m.i32(0x4b1924), m.i32(0x4b1d00));
                    ps.3 = Some(now); }
            });
        }
        if a == 0x7c95d8 && sim::gen::PACER_FRESH.swap(false, std::sync::atomic::Ordering::Relaxed) && !crate::sdlwin::replaying() { self.pacer_sleep(m); }
        let c = self.rt_counter(if a == 0x7c95d8 { crate::sdlwin::SITE_PACER } else { crate::sdlwin::SITE_QPC }); m.set_u32(a, c as u32); m.set_u32(a + 4, (c >> 32) as u32);
    }
    pub fn r_qpc(&mut self, m: &mut Mem) { if crate::sdlwin::active() { self.r_qpc_at(m, 0x7c9600) } else { sim::phase_b::OutsideB::qpc(&mut self.inner, m) } }
    pub fn r_pump(&mut self, m: &mut Mem) -> u32 { crate::sdlwin::with(|w| w.pump() as u32).unwrap_or_else(|| sim::phase_b::OutsideB::pump(&mut self.inner, m)) }
    /// out.foreground (0x405950: the frame body runs only while GetForegroundWindow() == the game's window or a music
    /// change is in progress, [0x4b2277] != 0; finding 12, 2026-12-05). Live play with "Pause in Background" on: 0 while
    /// the window is not in front, so no game step, no present and no sound (the mix is silenced, voices advancing: the original's sound buffers lack
    /// the global-focus flag, so Windows mutes them while its window is not in front); the window's
    /// events are pumped here (in the original its message loop runs between iterations), and the iteration waits 10 ms
    /// instead of spinning. Never in replays (the swap_pace rule), scripted runs (SECS) or without a window: gates and recordings
    /// are unchanged.
    pub fn r_foreground(&mut self, m: &mut Mem) -> u32 {
        use std::sync::atomic::Ordering::Relaxed;
        if !crate::sdlwin::active() { return sim::phase_b::OutsideB::foreground(&mut self.inner, m); }
        // scripted runs never pause either: SECS is set only by test aids, the gates (the audio gate's live demos) and the
        // launcher's title-art fallback, never by a player (FOCUSTEST, the pause's own test aid, keeps it)
        if crate::sdlwin::replaying() || crate::sdlwin::scripted() || !sim::features::on(sim::features::Feature::PauseInBackground) || crate::sdlwin::in_front() {
            crate::sdlwin::BG_PAUSED.store(false, Relaxed); crate::dsmix::MUTED.store(false, Relaxed);
            return 1;
        }
        // a quit request (window closed) is handled by the frame body's own pump
        if crate::sdlwin::with(|w| w.pump()).unwrap_or(false) || crate::sdlwin::in_front() { crate::sdlwin::BG_PAUSED.store(false, Relaxed); crate::dsmix::MUTED.store(false, Relaxed); return 1; }
        let music = m.u8(0x4b2277) != 0;
        crate::dsmix::MUTED.store(true, Relaxed);   // silent while not in front, as the original's DirectSound buffers
        if !crate::sdlwin::BG_PAUSED.swap(!music, Relaxed) && !music { eprintln!("[bgpause] window not in front: game paused"); }
        if !music { std::thread::sleep(std::time::Duration::from_millis(10)); BG_ITER.store(true, Relaxed); BG_WAITS.fetch_add(1, Relaxed); }
        0
    }
    pub fn r_sleep(&mut self, m: &mut Mem, ms: u32) { if crate::sdlwin::active() { std::thread::sleep(std::time::Duration::from_millis(ms as u64)) } else { sim::phase_b::OutsideB::sleep(&mut self.inner, m, ms) } }
    pub fn r_key_state(&mut self, m: &mut Mem, buf: u32) -> u32 {
        let replay = pad_replay();
        let mut k = live_keys(crate::sdlwin::with(|w| w.key_state()).unwrap_or([0; 256]), replay);
        // KEYHOLD=<vk>:<from ms>-<to ms>[,...] (hand-written test aid, 2026-11-24): scripted key holds on the real clock
        if let Ok(v) = sim::env_var!("KEYHOLD") {
            let t = crate::sdlwin::elapsed().as_millis() as u32;
            for e in v.split(',') {
                let Some((vk, r)) = e.split_once(':') else { continue };
                let Some((a, b)) = r.split_once('-') else { continue };
                let vk = u32::from_str_radix(vk.trim_start_matches("0x"), 16).unwrap_or(0) as usize;
                if vk < 256 && a.parse::<u32>().map_or(false, |a| a <= t) && b.parse::<u32>().map_or(false, |b| t < b) { k[vk] = 0x80; }
            }
        }
        // KEYSTEPS=<vk>:<from>-<to>[,...] (hand-written 2026-11-24): the same on main-loop steps, repeatable whatever the speed
        if let Ok(v) = sim::env_var!("KEYSTEPS") {
            let t = crate::sdlwin::STEP.load(std::sync::atomic::Ordering::Relaxed);
            for e in v.split(',') {
                let Some((vk, r)) = e.split_once(':') else { continue };
                let Some((a, b)) = r.split_once('-') else { continue };
                let vk = u32::from_str_radix(vk.trim_start_matches("0x"), 16).unwrap_or(0) as usize;
                if vk < 256 && a.parse::<u32>().map_or(false, |a| a <= t) && b.parse::<u32>().map_or(false, |b| t < b) { k[vk] = 0x80; }
            }
        }
        crate::menuscript::held_keys(&mut k);
        // the WASD layout (wasdkeys): in the game's own key table while it is in use; never in a replay
        let wasd = crate::sdlwin::WASD.load(std::sync::atomic::Ordering::Relaxed) && crate::sdlwin::active() && !replay;
        if let Some(l) = crate::wasdkeys::poll(m, wasd) { crate::menuhost::keep_key_layout(l); }
        if wasd {
            let table = std::array::from_fn(|i| m.u8(crate::wasdkeys::TABLE + i as u32));
            let mouse = crate::sdlwin::with(|w| w.mouse_buttons()).unwrap_or((false, false));
            crate::wasdkeys::extra_keys(&mut k, table, mouse, crate::menuhost::waits_for_key());
        }
        for (i, b) in k.iter().enumerate() { m.set_u8(buf + i as u32, *b); }
        1
    }
    /// the input block of 0x4491c0 (pump, pad packet, keyboard reader) as generated code (0x4491c1) when real-time
    /// The WM_KEYDOWN case of the window procedure 0x40e270 (asm 0x40e4..; hand-written port of the decompile, small Win32
    /// glue): Esc = pause request 0x4b1908 / close the help 0x4b1a2c / 0x4b226c = 2; F1 = help; F2 = effects volume
    /// toggle (0x9ca850 <-> 0x9ca7d0, 0x41f510 / 0x41f450); F3 = music volume toggle (0x9ca854 <-> 0x9ca7d4, 0x41d5e0 /
    /// 0x41d5c0); F4 = run flag 0x45f2b0 = 0x14.
    pub fn key_down(&mut self, m: &mut Mem, vk: u32) {
        m.set_u32(0x7c95f8, 1);
        // STEPHASH_KEYS=<file> (parity runner, DM 2026-12-05, finding 10): the key-downs that reach the game's WM_KEYDOWN
        // logic (incl. the pad's Start as Esc in a level, a port addition), "<pad poll> <vk hex>"; the original's pass calls
        // its window procedure with them at the same poll (hook RENOWHERE_KEYFILE)
        let log_key = |io: &crate::loadio::LoadIo| if let (Ok(path), Some((_, k))) = (sim::env_var!("STEPHASH_KEYS"), io.pad_play.as_ref()) {
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&*path) { let _ = writeln!(f, "{} {:x}", k, vk); }
        };
        let paused = m.u8(0x4b226c);
        if crate::menuhost::key_down(self, m, vk) {   // the port settings menu takes Esc / Tab / PageUp / PageDown
            // Esc that closed the port's pause menu with a resume (0x4b226c = 2) is the original's Esc in its pause
            // (0x40e270: 0x4b226c = 2): logged as that key-down (080823 lane 1, 2026-12-06: the original stayed paused)
            if vk == 0x1b && paused != 0 && paused != 2 && m.u8(0x4b226c) == 2 { log_key(&self.io); }
            return;
        }
        log_key(&self.io);
        let game = m.u32(0x52fd00);
        match vk {
            0x1b => if m.i32(0x4b3fc0) == 0 && m.u8(0x4b2277) == 0 && m.u8(game + 0x10076) == 0 {
                if m.i32(0x4b1a2c) == 0 {
                    if m.u8(0x4b226c) == 0 { m.set_u32(0x4b1908, 1); } else { m.set_u8(0x4b226c, 2); }
                } else {
                    if m.u8(0x4b226c) != 0 { m.set_u8(0x4b226c, 2); }
                    m.set_u32(0x4b1a2c, 0);
                }
            },
            0x70 => if m.i32(0x4b3fc0) == 0 && m.i32(0x4b1908) == 0 {
                if m.u8(0x4b226c) == 0 { m.set_u32(0x4b1a2c, 1); } else { m.set_u8(0x4b226c, 2); }
            },
            0x71 => if m.i32(0x9ca850) < 1 {
                let v = m.i32(0x9ca7d0); m.set_i32(0x9ca850, if v < 1 { 100 } else { v }); self.run(m, 0x41f510, &[]);
            } else {
                let v = m.i32(0x9ca850); m.set_i32(0x9ca7d0, v); m.set_i32(0x9ca850, 0); self.run(m, 0x41f450, &[]);
            },
            0x72 => if m.i32(0x9ca854) < 1 {
                let v = m.i32(0x9ca7d4); m.set_i32(0x9ca854, if v < 1 { 100 } else { v }); self.run(m, 0x41d5e0, &[]);
            } else {
                let v = m.i32(0x9ca854); m.set_i32(0x9ca7d4, v); m.set_i32(0x9ca854, 0); self.run(m, 0x41d5c0, &[]);
            },
            0x73 => m.set_u32(0x45f2b0, 0x14),
            // F9 (port diagnostics, not in the original, 2026-11-24): the game's memory to a numbered dump for offline study
            0x78 => {
                thread_local! { static N: std::cell::Cell<u32> = const { std::cell::Cell::new(0) }; }
                let n = N.with(|c| { c.set(c.get() + 1); c.get() });
                let dir = sim::env_var!("DUMPDIR").map(str::to_string).unwrap_or_else(|_| format!("{}/renowhere-dumps", sim::env_var!("HOME").unwrap_or(".")));
                let _ = std::fs::create_dir_all(&dir);
                let path = format!("{dir}/f9_{n:02}.dump");
                m.dump(&path); eprintln!("[f9] memory dump {path}");
            }
            _ => {}
        }
    }
    pub fn r_input_poll(&mut self, m: &mut Mem) {
        if !crate::sdlwin::active() { return sim::phase_b::OutsideB::input_poll(&mut self.inner, m); }
        self.run(m, 0x4491c1, &[]);
        // a gamepad's buttons join the keyboard's in the packet (active low: pressed = bit cleared; host-side mapping,
        // step4/INPUT.md)
        let (b2, b3) = crate::sdlwin::pad_bits();
        // BBLIT n2_map_pad with pad_map 1: the packet's button bits through the game's joyMap (config 0x9ca85c[10], slot ->
        // virtual button; the in-game controls menu swaps its entries); a value over 10 = the slot itself (audit M9).
        // LT / RT swapped per cam_swap before the lookup, as BBLIT; the right stick's turn bits join L2 / R2
        let (b2, b3) = if sim::env_var!("PADMAP").as_deref() == Ok("0") { (b2, b3) } else {
            let (v, st) = crate::sdlwin::virt_buttons();
            let slot = |k: u32| { let j = m.u8(0x9ca85c + k) as usize; if j > 10 { k as usize } else { j } };
            const BIT3: [u8; 8] = [0x10, 0x20, 0x40, 0x80, 0x04, 0x08, 0x01, 0x02];
            let mut lo = 0u8;
            let swap = sim::env_var!("CAMSWAP").as_deref() == Ok("1");
            for k in 0..8u32 { let kk = if swap && (k == 6 || k == 7) { 13 - k } else { k }; if v[slot(kk)] { lo |= BIT3[k as usize]; } }
            let hi = (if v[slot(8)] { 0x04 } else { 0 }) | (if v[slot(9)] { 0x08 } else { 0 });
            ((b2 & !0x0c) | hi, lo | st)
        };
        if sim::env_var!("KEYLOG").is_ok() && m.u16(0x4b18d0) != 0 { eprintln!("[key] 0x4b18d0 {:#x} poll fn {:#x} t {} cfg {:02x?} pad {:#x} {:#x}", m.u16(0x4b18d0), m.u32(0x9ca9c0), crate::sdlwin::diag_elapsed().as_millis(), (0x9ca866..0x9ca878).map(|a| m.u8(a)).collect::<Vec<_>>(), m.u16(m.u32(0x52fd00) + 0x1000a), m.u16(m.u32(0x52fd00) + 0x10010)); }
        if sim::env_var!("PADLOG").is_ok() && b2 | b3 != 0 { eprintln!("[pad] byte2 {b2:02x} byte3 {b3:02x} packet {:02x?} actions 0x1000a {:#x}", (0..8).map(|k| m.u8(0x4b31c0 + k)).collect::<Vec<_>>(), m.u16(m.u32(0x52fd00) + 0x1000a)); }
        // analog walk (BBLIT N2 in a level: packet type 0x41 without the stick): the stick's own direction bits leave the
        // packet while the game drives the player; r_pad_post writes the analog vector and the sector bits after the parse
        let b2 = if drives_player(m) && analog_on() { b2 & !crate::sdlwin::stick_only_dirs() } else {
            // menus, pause, demo, or the analog walk off: BBLIT's DInput emulation, the stick's directions only at the
            // axis edges (20 % deadzone, ~80 % deflection) instead of our 37 % (audit M9)
            let (lx, ly) = crate::sdlwin::left_stick();
            (b2 & !crate::sdlwin::stick_only_dirs()) | crate::sdlwin::di_dirs(lx, ly)
        };
        // BBLIT n2_map_pad with pad_esc: Start is not in the packet outside the front end (level id 0..=2 or >= 100);
        // there it only opens / closes the pause (in the pause menu it used to confirm; audit M9)
        let gd = m.u32(0x52fd00);
        let front_end = gd == 0 || { let l = m.u32(gd + 0x10000); l <= 2 || l >= 100 };
        let b2 = if front_end { b2 } else { b2 & !8 };
        // B in the pause menu = back (BBLIT input.c n1_post: RD8(G_PAUSE) && edge(B) -> extraInputKeys 0x4b18d0 |= 2, the
        // keyboard's Esc condition 0x60); after the keyboard reader, which clears the word
        if sim::env_var!("PAUSELOG").is_ok() { thread_local! { static P: std::cell::Cell<u8> = const { std::cell::Cell::new(0) }; } let p = m.u8(0x4b226c); if P.with(|c| c.replace(p)) != p { eprintln!("[pause] 0x4b226c {p} at step {}", crate::sdlwin::STEP.load(std::sync::atomic::Ordering::Relaxed)); } }   // the step, not elapsed(): a clock read here is a read the recording never made and a replay with PAUSELOG left its recording (2026-12-19)
        if m.u8(0x4b226c) != 0 && crate::sdlwin::east_edge() && sim::env_var!("PADPLAY").is_err() { m.set_u16(0x4b18d0, m.u16(0x4b18d0) | 2); }
        // Back = Esc also sets the 'back' bit (BBLIT n1_post: post_esc and G_EXTRA |= 2; audit M9)
        if crate::sdlwin::take_back_esc() && sim::env_var!("PADPLAY").is_err() { m.set_u16(0x4b18d0, m.u16(0x4b18d0) | 2); }
        if b2 | b3 != 0 { m.set_u8(0x4b31c2, m.u8(0x4b31c2) & !b2); m.set_u8(0x4b31c3, m.u8(0x4b31c3) & !b3); }
        // WM_KEYDOWN (2026-11-24: Esc did not open the pause menu): the game's window procedure 0x40e270 handles the
        // key-down message itself (pause request, F1..F4); our window has no Win32 procedure, so its key-down events are
        // applied here, at the poll (the original's pump runs right before)
        // SAVELOG (module 7 diagnostics, 2026-11-24): the save request byte 0x4b226a (script variable 10; 6 = save in 0x407190)
        // and the level / game slot whenever they change
        if sim::env_var!("SAVELOG").is_ok() {
            thread_local! { static LAST: std::cell::Cell<(u8, u8)> = const { std::cell::Cell::new((0, 0)) }; }
            let game = m.u32(0x52fd00);
            let now = (m.u8(0x4b226a), m.u8(game + 0x100df));
            LAST.with(|l| if l.get() != now { eprintln!("[save] var10 {} slot {} level word {:#x}", now.0, now.1, m.u16(game + 0x10000)); l.set(now); });
        }
        // PADSYNC=<source pad>.lv (lane 2, DM 2026-12-06, as the original's RENOWHERE_PADSYNC): when the level word changes,
        // the replayed poll index jumps to the source recording's poll of the same change, so sections that take another
        // number of polls here do not shift the rest of the input
        if let (Ok(p), Some((_, k))) = (sim::env_var!("PADSYNC"), self.io.pad_play.as_mut()) {
            thread_local! { static SYNC: std::cell::RefCell<(Vec<(u32, u32)>, usize, u32, bool)> = std::cell::RefCell::new((Vec::new(), 0, 0, false)); }
            let game = m.u32(0x52fd00);
            let w = if game != 0 { m.u32(game + 0x10000) } else { 0 };
            SYNC.with(|s| { let mut s = s.borrow_mut();
                if !s.3 { s.3 = true; if let Ok(d) = std::fs::read(&*p) { s.0 = d.chunks_exact(8).map(|c| (u32::from_le_bytes(c[..4].try_into().unwrap()), u32::from_le_bytes(c[4..].try_into().unwrap()))).collect(); } }
                if w != s.2 { s.2 = w;
                    if let Some(e) = (s.1..s.0.len()).find(|&e| s.0[e].1 == w) { if *k != s.0[e].0 as usize { eprintln!("[padsync] level {w:#x}: poll {} -> {}", *k, s.0[e].0); } *k = s.0[e].0 as usize; s.1 = e + 1; } } });
        }
        // KEYPOLLS=<file of "poll vk-hex"> (lane 2): the source run's window key-downs, delivered at the same replayed poll
        if let (Ok(p), Some((_, k))) = (sim::env_var!("KEYPOLLS"), self.io.pad_play.as_ref()) {
            thread_local! { static KP: std::cell::RefCell<Option<Vec<(usize, u8)>>> = const { std::cell::RefCell::new(None) }; }
            let k = *k;
            KP.with(|kp| { let mut kp = kp.borrow_mut();
                let v = kp.get_or_insert_with(|| std::fs::read_to_string(&*p).unwrap_or_default().lines().filter_map(|l| { let mut c = l.split_whitespace(); Some((c.next()?.parse().ok()?, u8::from_str_radix(c.next()?, 16).ok()?)) }).collect());
                let keys: Vec<u8> = v.iter().filter(|e| e.0 == k).map(|e| e.1).collect();
                if !keys.is_empty() { crate::sdlwin::inject_keydowns(&keys); } });
        }
        let downs = crate::sdlwin::take_keydowns();
        // STEPHASH_WINKEYS=<file> (lane 2 source, 2026-12-06): this poll's window key-downs only, "<pad poll> <vk hex>"
        if let (Ok(p), Some((_, k)), false) = (sim::env_var!("STEPHASH_WINKEYS"), self.io.pad_play.as_ref(), downs.is_empty()) {
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&*p) { for vk in &downs { let _ = writeln!(f, "{} {:x}", k, vk); } }
        }
        for vk in downs { self.key_down(m, vk as u32); }
        // PADPLAY: this poll's recorded bytes replace the live input (past the end: the live input); PADREC: record them
        if let Some((d, k)) = self.io.pad_play.as_mut() {
            if 14 * *k + 14 <= d.len() {
                let r = &d[14 * *k..14 * *k + 14];
                for j in 0..8 { m.set_u8(0x4b31c0 + j, r[j as usize]); }
                for j in 0..2 { m.set_u8(0x4b18d0 + j, r[8 + j as usize]); }
                for j in 0..4 { m.set_u8(0x7c95f8 + j, r[10 + j as usize]); }
                *k += 1;
            } else { crate::sdlwin::REPLAY_DONE.store(true, std::sync::atomic::Ordering::Relaxed);
            }
        }
        // VARDUMP=<file>:<level hex> / POKEFILE=<file>:<level hex> (2026-11-25, short A/B with a direct level boot): at the
        // first poll where the level word game+0x10000 becomes <level>, write (VARDUMP) or apply (POKEFILE) the script
        // variables 0x4b2260..+0x100 (0x4b2364.. holds heap pointers) and the game block's progress area game+0x10000..+0x200 (records: kind u32 (0 =
        // absolute, 1 = game-relative), address u32, length u32, bytes); the original side applies the same file
        {
            // <level hex>[:<n>]: the n-th time (1-based, default 1) the level word becomes <level>
            thread_local! { static LASTW: std::cell::Cell<(u32, bool, bool)> = const { std::cell::Cell::new((0, false, false)) };
                static SEEN: std::cell::RefCell<std::collections::HashMap<u32, u32>> = std::cell::RefCell::new(Default::default()); }
            let game = m.u32(0x52fd00);
            let w = if game != 0 { m.u32(game + 0x10000) } else { 0 };
            let (lw, dumped, poked) = LASTW.with(|c| c.get());
            let (mut dumped, mut poked) = (dumped, poked);
            if w != lw && game != 0 {
                let nth = SEEN.with(|s| { let mut s = s.borrow_mut(); let e = s.entry(w).or_insert(0); *e += 1; *e });
                let at = |v: Result<&str, ()>| v.ok().and_then(|v| {
                    let mut it = v.splitn(3, ':'); let f = it.next()?.to_string(); let l = u32::from_str_radix(it.next()?, 16).ok()?;
                    let n = it.next().and_then(|x| x.parse::<u32>().ok()).unwrap_or(1);
                    Some((f, if n == nth { l } else { u32::MAX }))
                });
                let vardump = |m: &Mem| { let mut out = Vec::new();
                    for (kind, a, n) in [(0u32, 0x4b2260u32, 0x100u32), (1, 0x10000, 0x200)] {
                        let base = if kind == 1 { game } else { 0 };
                        out.extend_from_slice(&kind.to_le_bytes()); out.extend_from_slice(&a.to_le_bytes()); out.extend_from_slice(&n.to_le_bytes());
                        for j in 0..n { out.push(m.u8(base + a + j)); }
                    }
                    out };
                if let Some((f, l)) = at(sim::env_var!("VARDUMP")) { if !dumped && l == w {
                    let _ = std::fs::write(&f, vardump(m)); eprintln!("[vardump] level {w:#x} -> {f}"); dumped = true;
                } }
                // CUTMARK=<dir> (2026-12-04, per-level recording pieces): in a replay, at every level-word change, append
                // "<pad step of this poll> <level hex> <clock log byte offset> <run count left or ->" to <dir>/marks.txt and
                // write that poll's VARDUMP to <dir>/<step>_<level hex>.vardump
                if let (Ok(dir), Some((_, k))) = (sim::env_var!("CUTMARK"), self.io.pad_play.as_ref()) {
                    let step = k.saturating_sub(1);
                    let (off, left) = crate::sdlwin::clock_play_pos().unwrap_or((0, None));
                    let left = left.map_or("-".to_string(), |n| n.to_string());
                    let _ = std::fs::create_dir_all(&dir);
                    let _ = std::fs::write(format!("{dir}/{step}_{w:x}.vardump"), vardump(m));
                    use std::io::Write;
                    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(format!("{dir}/marks.txt")) { let _ = writeln!(f, "{step} {w:x} {off} {left}"); }
                }
                if let Some((f, l)) = at(sim::env_var!("POKEFILE")) { if !poked && l == w { if let Ok(d) = std::fs::read(&f) {
                    let mut i = 0;
                    while i + 12 <= d.len() {
                        let kind = u32::from_le_bytes(d[i..i + 4].try_into().unwrap()); let a = u32::from_le_bytes(d[i + 4..i + 8].try_into().unwrap()); let n = u32::from_le_bytes(d[i + 8..i + 12].try_into().unwrap()) as usize;
                        let base = if kind == 1 { game } else { 0 };
                        // the level word itself is kept (it is what triggered this)
                        for j in 0..n.min(d.len() - i - 12) { let ad = base + a + j as u32; if kind == 1 && (0x10000..0x10004).contains(&(a + j as u32)) { continue; } m.set_u8(ad, d[i + 12 + j]); }
                        i += 12 + n;
                    }
                    eprintln!("[poke] level {w:#x} <- {f}"); poked = true;
                } } }
            }
            LASTW.with(|c| c.set((w, dumped, poked)));
        }
        if let (Some(v), Some(lv)) = (self.io.pad_rec.as_ref(), self.io.pad_lv.as_mut()) {
            let game = m.u32(0x52fd00);
            let w = if game != 0 { m.u32(game + 0x10000) } else { 0 };
            let n = lv.len();
            if n < 8 || u32::from_le_bytes(lv[n - 4..].try_into().unwrap()) != w {
                lv.extend_from_slice(&((v.len() / 14) as u32).to_le_bytes()); lv.extend_from_slice(&w.to_le_bytes());
            }
        }
        if let Some(v) = self.io.pad_rec.as_mut() {
            for j in 0..8 { v.push(m.u8(0x4b31c0 + j)); }
            for j in 0..2 { v.push(m.u8(0x4b18d0 + j)); }
            for j in 0..4 { v.push(m.u8(0x7c95f8 + j)); }
        }
        // the port settings menu (PLAN 7d): its navigation from this poll's packet (recorded above, so replays repeat it),
        // its text for this step; the game then sees no input
        let before = (m.u16(0x4b31c2), m.u16(0x4b18d0), m.u8(0x4b226c));
        crate::menuscript::poll(self, m);
        crate::menuhost::poll(self, m);
        // STEPHASH_MENU=<file> (parity runner, DM 2026-12-05, finding 10): the polls where the port's own menus changed
        // what the game sees (packet, keyboard flags, pause byte), "<pad poll> <packet> <0x4b18d0> <0x4b226c>" in hex;
        // the original's pass applies them at the same poll (hook RENOWHERE_MENUFILE), as it replays the skip schedule
        if let Ok(path) = sim::env_var!("STEPHASH_MENU") {
            let after = (m.u16(0x4b31c2), m.u16(0x4b18d0), m.u8(0x4b226c));
            let extra = crate::menuhost::EXTRA.with(|e| std::mem::take(&mut *e.borrow_mut()));
            if after != before || !extra.is_empty() {
                if let Some((_, k)) = self.io.pad_play.as_ref() {
                    use std::io::Write;
                    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&*path) {
                        let poll = k.saturating_sub(1);
                        let _ = writeln!(f, "{} {:x} {:x} {:x}", poll, after.0, after.1, after.2);
                        // the menu actions' own effects on the game, in order: "<poll> x <op> <a hex> <b hex>"
                        for (op, a, b) in extra { let _ = writeln!(f, "{poll} x {op} {a:x} {b:x}"); }
                    }
                }
            }
        }
    }
    /// 0x44e310's string of an id: the port menu's own ids, else the level's string table (PLAN 7d)
    pub fn r_text_ptr(&mut self, m: &mut Mem, id: i32, obj: i32) -> i32 {
        crate::menuhost::note_text_obj(m, obj as u32);   // the font's glyph array, for the title restyle
        match crate::menuhost::text_ptr(id) { Some(a) => a as i32, None => { let p = sim::phase_b::OutsideB::text_ptr(&mut self.inner, m, id, obj); if sim::env_var!("TEXTLOG").is_ok() { eprintln!("TEXTID {id} obj {obj:#x}"); } crate::menuhost::note_source(m, p as u32); p } }
    }

    /// a positional loop out of earshot: the playable build stops it properly (0x8002, BBLIT-Remaster's fix: the original's 2
    /// left the DirectSound loop playing until the level was reloaded); harnesses keep 2. FIXSFX=0 = the original.
    /// 0x41edb0's key-off of a positional loop out of earshot (asm 0x41f3d4; BBLIT fix_sfx, render/src/sfxfix.rs):
    /// the original state 2 frees the voice without a Stop (the loop plays on until the next level load). The playable
    /// build: FIXSFX=1 (default) the virtual voice (loop stopped, voice sleeps, wakes within earshot), 2 the engine's own
    /// stop 0x8002, 0 the original
    pub fn r_voice_off(&mut self, m: &mut Mem, v: u32, smp: u32) -> i32 {
        if sim::env_var!("VOICELOG").is_ok() { eprintln!("VOICELOG positional loop out of earshot keyed off: voice {v:#x} sample {smp}"); }
        if !sim::features::on(sim::features::Feature::SoundFixes) { return 2; }
        let mode = crate::sfxfix::mode();
        if mode == crate::sfxfix::M_STOP { return 0x8002; }
        crate::sfxfix::on_keyoff(m, v, smp, mode, &mut |m, buf| { self.r_com_call(m, buf, 0x48, &[buf]); }) as i32
    }
    /// 0x41edb0's idle branch (asm 0x41f2e1): a sleeping voice (fix_sfx 1) starts again within earshot
    pub fn r_voice_idle(&mut self, m: &mut Mem, v: u32) {
        if !sim::features::on(sim::features::Feature::SoundFixes) { return; }
        crate::sfxfix::on_idle(m, v, crate::sfxfix::mode(), &mut |m, owner, def| self.run(m, 0x41f620, &[owner, def]) as u16);
    }
    /// entry of 0x41da00 (DirectSound set up again): fix_sfx drops the voices of the last session
    pub fn r_sfx_init(&mut self, m: &mut Mem) {
        if sim::features::on(sim::features::Feature::SoundFixes) { crate::sfxfix::on_init(m, crate::sfxfix::mode()); }
    }
    /// 0x4470e0's re-layout string: the game's own (2026-11-30: the console-worded string copy kept hint objects alive -> the
    /// level 0x33 crate-hint freeze; button glyphs come from the >D key-name lookup instead)
    pub fn r_text_fix(&mut self, _m: &mut Mem, p: i32, _obj: i32) -> i32 { p }
    pub fn r_prim_variant(&mut self, _m: &mut Mem, variant: i32, tex: i32, node: i32, node2: i32, mode: i32) -> i32 { crate::ps1blend::prim_variant(variant, tex, node, node2, mode) }
    pub fn r_node_blend(&mut self, _m: &mut Mem, node: i32) { crate::ps1blend::node_blend(&mut self.gl, node) }
    pub fn r_menu_act(&mut self, m: &mut Mem, id: u8, rec: u32) -> bool {
        // MENULOG=1 (diagnostics): every script action the hook sees, with its record bytes
        if sim::env_var!("MENULOG").is_ok() { eprintln!("ACT {id} rec {rec:#x} {:02x?}", (0..12).map(|k| m.u8(rec + k)).collect::<Vec<_>>()); }
        crate::menuhost::menu_act(self, m, id, rec)
    }
    pub fn r_menu_cond(&mut self, m: &mut Mem, id: u8) -> Option<u32> {
        if sim::env_var!("MENULOG").is_ok() { eprintln!("COND {id}"); }
        crate::menuhost::menu_cond(m, id)
    }
    /// Native boot (module 4 step 2, hand-written 2026-11-24, moved here from rboot.rs): the machine profile from a
    /// recording's step-0 record (what the original's Win32 probes produced on the capture machine: DirectInput flag,
    /// CD path, machine probe globals, display-mode count, QPC frequency, screen size), the command line, a host clock
    /// for the logo waits; then the generated WinMain boot part 0x405951 (game start incl. the first level load).
    pub fn boot(&mut self, mem: &mut Mem, prof: &crate::profile::Profile, cmdline: &str) -> u32 {
        self.io.probe.clear();
        for (name, a, v) in &prof.regions { self.io.probe.push((name.clone(), *a, v.clone())); }
        for name in ["input", "cd", "machine", "video"] { if !prof.regions.iter().any(|r| r.0 == name) { eprintln!("boot: no {name} profile"); } }
        // real time: keyboard input (no DirectInput device: 0x4025b0 then installs the keyboard reader 0x4028a0)
        if crate::sdlwin::active() { for p in self.io.probe.iter_mut() { if p.0 == "input" { p.2 = vec![0; p.2.len()]; } } }
        if prof.qpf != 0 { self.io.qpf = prof.qpf; }
        if prof.screen != (0, 0) { self.io.screen = prof.screen; }
        if sim::env_var!("PROFILELOG").is_ok() { for (n, a, v) in &self.io.probe { eprintln!("[profile] {n} {a:#x} {v:02x?}"); } eprintln!("[profile] qpf {} screen {:?} step {}", prof.qpf, prof.screen, prof.step); }
        self.io.cmdline = cmdline.to_string();
        if !crate::sdlwin::active() { self.io.boot_clock = Some(0); }   // real time: the logo waits run on the real clock
        let r = self.r_call(mem, 0x405951, &[]);
        self.io.boot_clock = None;   // the main loop's clock is the host's again
        r
    }
    /// BBLIT BEGINBUILD on_begin_build (mark.c 230-243) before each of the five frame builds (plan item 6): the pool marks
    /// and the part lists cleared, the dome build counted (the dome purge every 256 builds is sim::mem's), the fog build
    /// begin (fog.c 418: the draw-distance cache [0x4b1ab0] forgotten so 0x40cc80 recomputes), then bb_hor_build_begin
    /// (render.c 333-373): in widescreen the screen-x scale [0x4efb54] is saved and compressed by F_cull; the build sees
    /// the compressed view, the recorder expands 3D x by 1 / F_cull (xscale3d).
    pub fn r_begin_build(&mut self, m: &mut Mem) {
        self.gl.pool_obj.iter_mut().for_each(|x| *x = 0); self.gl.pool_tag.iter_mut().for_each(|x| *x = 0); self.gl.pool_kind.iter_mut().for_each(|x| *x = 0);
        sim::mem::PART_STARTS.with(|v| v.borrow_mut().clear()); sim::mem::PART_KINDS.with(|v| v.borrow_mut().clear()); sim::mem::PART_ENDS.with(|v| v.borrow_mut().clear());
        sim::mem::DOME_BUILD.with(|c| c.set(c.get().wrapping_add(1)));
        // BBLIT fog.c ft_yg_build_begin G4: room depth (room_depth 3) one less while the engine ran over 70 % of a capacity
        // (pool 35 000, arena 1 000 000, sort 2000) in the last draw, back up after 60 calm builds (under 50 %)
        {
            let (pool, ar, ns) = self.io.g4_last;
            let (eff, calm) = &mut self.io.g4_eff;
            if *eff < 0 || *eff > ROOM_DEPTH { *eff = ROOM_DEPTH; }
            let hot = pool > 24500 || ar > 700000 || ns > 1400;
            let quiet = pool < 17500 && ar < 500000 && ns < 1000;
            if hot && *eff > 0 { *eff -= 1; *calm = 0; if sim::env_var!("G4LOG").is_ok() { eprintln!("[g4] pool {pool} arena {ar} sort {ns}: room depth +{eff}"); } }
            else if quiet && *eff < ROOM_DEPTH { *calm += 1; if *calm >= 60 { *eff += 1; *calm = 0; } }
        }
        if !self.hor_on() { self.gl.state.xscale3d = 1.0; self.io.h1_n = 0x100; return; }
        m.set_u16(0x4b1ab0, 0xffff);
        let (ow, oh, _) = self.io.wide.unwrap();
        let (ww, wh) = self.io.win.unwrap_or((ow, oh));
        let fc = Self::wide_fcull(ww, wh);
        let sx = m.i16(0x4efb54);
        self.io.hor_sx = Some(sx);
        // BBLIT edges.c bb_edges_apply (H1 / H1-G): the actor screen test's half-width ceil(256 / F_cull) for 0.3 < F_cull < 1,
        // back to 0x100 while fewer than 48 parts are free; it stays until the next build (the object update reads it)
        self.io.h1_n = if fc > 0.3 && fc < 1.0 { let (free, cap) = crate::actdist::part_pool(m); if cap > 0 && free < 48 { 0x100 } else { (256.0 / fc).ceil() as i32 } } else { 0x100 };
        m.set_i16(0x4efb54, (sx as f64 * fc).round() as i16);
        self.gl.state.xscale3d = (1.0 / fc) as f32;
        // the wide client's viewport and GL bounds into this frame's recording (the init set them once, before the recorder's
        // frames; BBLIT's recorder shadows GL state from start-up, ours from the frame's calls)
        self.wide_gl(m, ow, oh);
    }
    /// BBLIT on_begin_build_post -> bb_hor_build_end: the screen-x scale restored
    pub fn r_end_build(&mut self, m: &mut Mem) { if let Some(sx) = self.io.hor_sx.take() { m.set_i16(0x4efb54, sx); } }
    /// BBLIT bb_hor_build_begin's F_cull (render.c 355-363): (4/3) / (client w / h) / (1 + hor_guard / 100); 1 when the
    /// window is not wider than 4:3
    fn wide_fcull(cw: u32, ch: u32) -> f64 { let f = (4.0 / 3.0) / (cw.max(1) as f64 / ch.max(1) as f64); if f >= 1.0 { return 1.0; } f / (1.0 + Self::HOR_GUARD / 100.0) }
    /// BBLIT's hor_guard (remaster.ini [remaster] hor_guard, default 20 %)
    const HOR_GUARD: f64 = 20.0;
    /// BBLIT's Hor+ (hor_plus on, a window wider than 4:3): the live game builds its frames compressed (single build)
    pub fn hor_on(&self) -> bool { self.io.wide.is_some() }
    pub fn r_pacer(&mut self, m: &mut Mem) {
        if self.io.gen_pacer { self.run(m, 0x406ee0, &[]); } else { sim::phase_b::OutsideB::pacer(&mut self.inner, m) }
    }
    /// the sound system's entries (OutsideB::sound_call): the plain table writers (0x41d5a0, 0x41d890, 0x41d8b0, 0x41dd90,
    /// 0x41de40, 0x41e030, 0x41e070: voice / channel / volume tables, no DirectSound) run as generated code; everything
    /// that talks to DirectSound stays inert until module 5 (hand-written 2026-11-24)
    /// Outside::stop_voices (hand-written object removal, sim/src/pass.rs = 0x447a50's call): 0x41f5d0, generated, when
    /// the effects are generated (2026-11-24 audit: the hook was a no-op, voices of removed objects were never stopped)
    pub fn r_stop_voices(&mut self, m: &mut Mem, obj: u32) { self.r_sound_call(m, 0x41f5d0, &[obj]); }
    pub fn r_sound_call(&mut self, m: &mut Mem, f: u32, args: &[u32]) -> u32 {
        const TABLES: &[u32] = &[0x41d5a0, 0x41d890, 0x41d8b0, 0x41dd90, 0x41de40, 0x41e030, 0x41e070];
        // module 5 music slice: init, track start / select / restart, the music state machine (gen_sound)
        const MUSIC: &[u32] = &[0x41da00, 0x41d630, 0x41d900, 0x41d5e0, 0x41e2b0, 0x41f450, 0x41f510, 0x41e1e0, 0x41e0e0,
            // 2026-11-24 audit against the decompile: volume, music stop, stream stop were no-op host hooks
            0x41d5f0, 0x41d5c0, 0x41f7f0];
        // effects: stop an object's voices (0x41f5d0; was a no-op hook, so voices of removed objects never stopped)
        const SFX: &[u32] = &[0x41f5d0];
        // 0x41f7f0 stops the speech stream: a PS1 clip playing in its place stops too ("PS1 speech")
        if f == 0x41f7f0 { self.r_speech_stop(m, 0x5532a0); }
        if TABLES.contains(&f) || (self.io.gen_sound && MUSIC.contains(&f)) || (self.io.gen_sfx && SFX.contains(&f)) { self.run(m, f, args) } else { sim::phase_b::OutsideB::sound_call(&mut self.inner, m, f, args) }
    }
    /// DirectSound on the host (module 5): the device and buffer objects live in game memory (host heap); method calls
    /// by vtable offset (dsound.rs). The play cursor runs on the counter the game's QPC reads: the ideal step clock in
    /// the gates, the real counter in real time; one step = the pacer's period 0x7c95c8 (PLAN 'Audio timing')
    pub fn ds_clock(&mut self, m: &mut Mem) -> (u64, u64) {
        let per = m.u32(0x7c95c8) as u64 | (m.u32(0x7c95cc) as u64) << 32;
        // gates: the recorder's step (main_loop entries, also during a load's nested steps; PLAN: voice ends latched in step
        // units), not the pacer's deadline, which stands still while a load re-enters the main loop
        let now = if crate::sdlwin::active() { self.rt_counter(crate::sdlwin::SITE_DS) } else { self.inner.hs.borrow().step as u64 * per };
        (now, per)
    }
    pub fn r_ds_create(&mut self, m: &mut Mem, _guid: u32, out: u32, _outer: u32) -> u32 {
        let mut ds = std::mem::take(&mut self.io.ds);
        let io = &mut self.io;
        let r = ds.create(m, &mut |mm: &mut Mem, n: u32| io.ds_alloc(mm, n), out);
        self.io.ds = ds;
        r
    }
    pub fn r_com_call(&mut self, m: &mut Mem, obj: u32, off: u32, args: &[u32]) -> u32 {
        let (now, per) = self.ds_clock(m);
        // STEPHASH_DSCLOCK=<file> (parity runner, DM 2026-12-05: the recording is the truth): this call's DirectSound clock,
        // "<vtable offset hex> <now> <per>" per line; the original's step-clock double replays it (hook RENOWHERE_DSCLOCK)
        // only buffer calls (2026-12-07): the double queues per buffer method, and a device call shares the offsets (the
        // boot's IDirectSound::GetCaps is 0x10 = GetCurrentPosition), which put every later cursor answer one call behind
        // each entry tagged with the buffer's creation ordinal and the step (the double checks the ordinal, DM 2026-12-07)
        let ord = match self.io.ds.objects.get(&obj) { Some(crate::dsound::Kind::Buffer(i)) => Some(*i), _ => None };
        if let (Ok(p), Some(ord)) = (sim::env_var!("STEPHASH_DSCLOCK"), ord) {
            let st = sim::stephash_port::CURRENT.load(std::sync::atomic::Ordering::Relaxed);
            thread_local! { static W: std::cell::RefCell<Option<std::io::LineWriter<std::fs::File>>> = const { std::cell::RefCell::new(None) }; }
            W.with(|w| { use std::io::Write; let mut w = w.borrow_mut();
                if w.is_none() { *w = std::fs::File::create(p).ok().map(std::io::LineWriter::new); }
                if let Some(f) = w.as_mut() { let _ = writeln!(f, "{off:x} {now} {per} {ord} {st}"); } });
        }
        let mut ds = std::mem::take(&mut self.io.ds);
        ds.log = sim::env_var!("DSLOG").is_ok();
        ds.ver = crate::dsound::run_version();
        if ds.log { eprintln!("[dsound] caller {:x?}", sim::gen::CALLS.with(|c| c.borrow().clone())); }
        let io = &mut self.io;
        let r = ds.call(m, &mut |mm: &mut Mem, n: u32| io.ds_alloc(mm, n), obj, off, args, now, per);
        // DSNOFREE=1 (diagnostic, 2026-12-04): the old behaviour, released buffers stay on the heap
        if sim::env_var!("DSNOFREE").is_ok() { ds.to_free.clear(); }
        for p in ds.to_free.drain(..) { self.io.ds_free(p); }
        self.io.ds = ds;
        // as on DirectSound hardware, a buffer call takes effect at once (2026-11-27: the pause menu repeated sound:
        // the game stops the music outside the sound updates, so the stop waited for the next update)
        self.ds_flush(m);
        r
    }
    /// the simulation's sound hooks (common.py): the generated originals when gen_sound, else the gate host's
    /// 0x449080 (pad device status / actuators), the generated original (2026-12-05, parity L01A 0x4b3242): in this exe
    /// 0x408a50 returns 0, so every poll clears the actuator bytes 0x4b3241-0x4b3246; the old no-op host hook kept a level
    /// script's actuator byte and the original did not
    /// (0.4.0 controller vibration, release/0.4.0-GOALS.md "Controller vibration": the Modern setting reads the level
    /// scripts' vibration requests 0x4b3240-46; it must read them BEFORE this call, which clears them every poll as the original)
    pub fn r_pad_status(&mut self, m: &mut Mem) { self.run(m, 0x449080, &[]); }
    pub fn r_music_update(&mut self, m: &mut Mem) { self.r_music_update_body(m); self.ds_flush(m); }
    fn r_music_update_body(&mut self, m: &mut Mem) {
        if !self.io.gen_sound { return sim::phase_b::OutsideB::music_update(&mut self.inner, m); }
        if sim::features::on(sim::features::Feature::SoundFixes) { if let Some(t) = crate::sfxfix::lost_track(m) {
            if sim::env_var!("MUSLOG").is_ok() { eprintln!("[mus] lost track: loaded {} wanted {t}", m.u32(0x4abf94)); }
            self.run(m, 0x41d630, &[t]);
        } }
        self.run(m, 0x41e2b0, &[]);
        // the voice table (24 x 0x14 at 0x4b3260) belongs to the sound effects (0x41edb0, not generated yet): from the gate
        // host's recording when it has one (the sound request 0x41deb0 reads it before a rand draw), PLAN host inputs
        if self.io.gen_sfx { return; }
        let v = self.inner.hs.borrow().voices.clone();
        if let Some(v) = v { for (j, b) in v.iter().enumerate() { m.set_u8(0x4b3260 + j as u32, *b); } }
    }
    pub fn r_stream_update(&mut self, m: &mut Mem) { self.r_stream_update_body(m); self.ds_flush(m); }
    fn r_stream_update_body(&mut self, m: &mut Mem) { if self.io.gen_sound { self.run(m, 0x41f450, &[]); } else { sim::phase_b::OutsideB::stream_update(&mut self.inner, m) } }
    pub fn r_stream_pause(&mut self, m: &mut Mem) { if self.io.gen_sound { self.run(m, 0x41f510, &[]); } else { sim::phase_b::OutsideB::stream_pause(&mut self.inner, m) } }
    /// the per-frame sound-effect update 0x41edb0(arg): generated when gen_sfx
    pub fn r_sound_update(&mut self, m: &mut Mem, a: u32) { self.r_sound_update_body(m, a); self.ds_flush(m); }
    fn r_sound_update_body(&mut self, m: &mut Mem, a: u32) { crate::actdist::step_end(); self.voice_log(m); if self.io.gen_sfx { if sim::features::on(sim::features::Feature::SoundFixes) && crate::sfxfix::mode() == crate::sfxfix::M_VOICE { crate::sfxfix::pre_tick(m, &mut |m, owner, def| self.run(m, 0x41f620, &[owner, def]) as u16); } self.run(m, 0x41edb0, &[a]); } else { sim::phase_b::OutsideB::sound_update(&mut self.inner, m, a) } }
    /// the step's DirectSound changes to the audio thread right after the game's sound / stream / music updates, where it
    /// makes its DirectSound calls (plan item 14; render::dsmix)
    fn ds_flush(&mut self, m: &Mem) {
        let t0 = std::time::Instant::now();
        let io = &mut self.io;
        if let Some((snd, tx)) = io.ds_out.as_mut() {
            if !io.ds.changed { return; }   // nothing the mirror copies changed since the last flush (advisor 2026-11-27)
            let ev = snd.diff(&mut io.ds, m); io.ds.changed = false;
            if sim::env_var!("DSEVLOG").is_ok() { for e in &ev { eprintln!("[dsev] b{} {}", m.u32(0x4b18fc), crate::dsmix::ev_line(e)); } }
            if !ev.is_empty() { let _ = tx.send(ev); }
        }
        // DSSTAT=1 (diagnostics): per second the flush calls, their total and the longest (us); budget 0.2 ms per step
        if sim::env_var!("DSSTAT").is_ok() {
            thread_local! { static S: std::cell::Cell<(u32, f64, f64, Option<std::time::Instant>)> = const { std::cell::Cell::new((0, 0.0, 0.0, None)) }; }
            let us = t0.elapsed().as_secs_f64() * 1e6;
            S.with(|c| { let (n, sum, mx, t) = c.get(); let t = t.unwrap_or(t0); let (n, sum, mx) = (n + 1, sum + us, mx.max(us));
                if t.elapsed().as_secs_f64() >= 1.0 { eprintln!("[dsstat] calls {n} total {sum:.0} us max {mx:.0} us"); c.set((0, 0.0, 0.0, Some(std::time::Instant::now()))); } else { c.set((n, sum, mx, Some(t))); } });
        }
    }
    /// VOICELOG: the effect voice table 0x4b3260 (24 x 0x14: state word, ?, object pointer +8) once per second
    pub fn voice_log(&mut self, m: &Mem) {
        if sim::env_var!("VOICELOG").is_err() { return; }
        thread_local! { static T: std::cell::Cell<u64> = const { std::cell::Cell::new(0) }; }
        let s = crate::sdlwin::diag_elapsed().as_secs();
        if T.with(|t| t.replace(s)) == s { return; }
        eprintln!("[pace] t {s} skip 0x4b1d00 {} 0x4b1924 {} 0x4b2368 {:#x} 0x4b39c0 {}", m.u32(0x4b1d00), m.i32(0x4b1924), m.u32(0x4b2368), m.u32(0x4b39c0));
        let v: Vec<String> = (0..24u32).filter_map(|k| { let st = m.u16(0x4b3260 + 0x14 * k); if st == 0 { None } else { let o = m.u32(0x4b3268 + 0x14 * k); Some(format!("{k}:{st:#x}/tag{}", m.u8(0x4b326e + 0x14 * k))) } }).collect();
        eprintln!("[voices] t {s} {}", v.join(" "));
    }
    pub fn r_music_select(&mut self, m: &mut Mem) { if sim::env_var!("MUSLOG").is_ok() { let n = m.u16(0x4b3652); let p = m.u32(0x4b324c); eprintln!("[mus] speech {} act {} loop {} tot {:#x} 4b3232 {} n {n} zone {:#x} cur {:#x} 54efc4 {:#x} 4b39d4 {} 4b3b76 {:#x} table {:02x?}", m.u8(0x4b2277), m.u32(0x553394), m.u32(0x553374), m.u32(0x553368), m.u8(0x4b3232) as i8, if p != 0 { m.u16(p + 0x26) } else { 0xffff }, m.u32(0x4abf94), m.u32(0x54efc4), m.u8(0x4b39d4), m.u16(0x4b3b76), (0..(n.min(12) as u32 * 3)).map(|k| m.u8(0x4b3a20 + k)).collect::<Vec<_>>()); } if self.io.gen_sound { self.run(m, 0x41d900, &[]); } else { sim::phase_b::OutsideB::music_select(&mut self.inner, m) } }
    pub fn r_music_restart(&mut self, m: &mut Mem) { if self.io.gen_sound { self.run(m, 0x41d5e0, &[]); } else { sim::phase_b::OutsideB::music_restart(&mut self.inner, m) } }
    /// 0x408910's view word: the 4:3 one during the widescreen drawing pass (HUD 4:3-anchored, PLAN original mode),
    /// unless the edge option is on; the real word otherwise
    pub fn r_hud_view(&mut self, m: &mut Mem) -> u32 {
        // HUD at the edges (BBLIT hud_aspect 178, its default): the wide view, but no wider than a 16:9 frame (on ultrawide
        // screens the counters stay within 16:9); HUDASPECT=<x100> changes the cap, 0 = the full width
        match (self.hor_on(), self.io.hud_edges) {
            (true, None) => (m.u32(0x9ca834) << 16) | (m.u32(0x9ca830) & 0xffff),
            _ => {
                let v = m.u32(0x4efb4c); let (w, h) = (v & 0xffff, v >> 16);
                let cap: u32 = sim::env_var!("HUDASPECT").ok().and_then(|x| x.parse().ok()).unwrap_or(178);
                let w = if cap > 0 { w.min(h * cap / 100) } else { w };
                (h << 16) | (w & 0xffff)
            }
        }
    }
    /// 0x44c4b0's letterbox bars (x = -5 - w/2, width w + 10): in the compressed widescreen pass the view word holds
    /// the 4:3 view at the output height, so the bars covered only the 4:3 middle; answer its x half widened to the whole
    /// output (2026-11-25). Otherwise the word itself.
    pub fn r_bar_width(&mut self, m: &mut Mem) -> u32 {
        let v = m.u32(0x4efb4c);
        match self.io.wide { Some((ow, oh, _)) if self.hor_on() => {
            let ow4 = (oh * 4 / 3).min(ow).max(1);
            let w = ((v & 0xffff) as u64 * ow as u64 / ow4 as u64).min(0xffff) as u32;
            (v & 0xffff_0000) | w
        } _ => v }
    }
    /// fix 2026-11-25 (Research REPORT F8): 0x437650, the released object's matrix rebuild (was the gate host's stub)
    pub fn r_carried_released(&mut self, m: &mut Mem, obj: u32) { self.run(m, 0x437650, &[obj]); }
    /// fix 2026-11-25 (stub audit after REPORT F8): 0x4478e0 detaches the objects riding on / carried by a removed
    /// object (was the gate host's stub)
    pub fn r_after_remove(&mut self, m: &mut Mem, obj: u32) { self.run(m, 0x4478e0, &[obj]); }
    /// fix 2026-11-25 (REPORT F8): helpers::place_player's camera snap is the original's 0x4373f0 on the placed
    /// position; as the gate stub the camera stayed far away at a level load, the first steps' activation (0x447d40,
    /// camera-centred) woke objects the original never wakes and the Nowhere hub scene ran twice and hung
    pub fn r_player_cam(&mut self, m: &mut Mem, x: i32, y: i32, z: i32) {
        let f = sim::gen::Frame::new(12);
        m.set_i32(f.0, x); m.set_i32(f.0 + 4, y); m.set_i32(f.0 + 8, z);
        self.run(m, 0x4373f0, &[f.0]);
    }
    /// the options' save (config.pc in the save folder)
    pub fn r_save_config(&mut self, m: &mut Mem) { self.io.save_config(m) }
    /// 0x4318f0's camera turn per step: 0x26; in the analog option BBLIT's K2 step round(52 t^1.5), at least 1
    pub fn r_cam_turn(&mut self, _m: &mut Mem) -> i32 { crate::sdlwin::turn_scale().unwrap_or(0x26) }
    /// BBLIT K2 (audit M10): the analog right stick's yaw step, only while the game drives the player (n1_post returns
    /// before K2 otherwise) and in live play
    // the right stick's analog step and the mouse camera's (player feedback 2026-12-02) through the same turn
    pub fn r_cam_step(&mut self, m: &mut Mem) -> i32 { if crate::sdlwin::active() && drives_player(m) && (analog_on() || crate::sdlwin::mouse_cam_on()) { crate::sdlwin::cam_step() } else { 0 } }
    pub fn r_cam_take(&mut self, m: &mut Mem) -> i32 { if crate::sdlwin::active() && drives_player(m) && (analog_on() || crate::sdlwin::mouse_cam_on()) { crate::sdlwin::cam_take() } else { 0 } }
    pub fn r_cd_path(&mut self, m: &mut Mem) { self.io.apply_probe(m, "cd") }
    /// the window + GL set-up of the boot (0x40e790): r_init; the window handle is a nonzero token
    pub fn r_window_init(&mut self, m: &mut Mem) -> u32 {
        self.r_init(m);
        // the scene renders at the configured resolution (or the widescreen output) from the first frame on: the boot's
        // logo screens drew into a corner of the window before (2026-11-24)
        let (w, h) = self.io.wide.map(|(w, h, _)| (w, h)).unwrap_or((m.u32(0x9ca830), m.u32(0x9ca834)));
        if let Some(r) = self.gl.r.as_mut() { r.set_internal_size(w, h); }
        // the size the game draws for, from the start (two-thread rplay: the boot's logo frames are scaled to the render
        // thread's size with it; 2026-11-24: the logos were not fullscreen)
        self.gl.base = Some((w, h));
        if self.io.wide.is_some() { self.wide_gl(m, w, h); }
        0x1000
    }
    /// widescreen: the GL viewport and the centred projection at the wide output size (as 0x40daf0 sets them for the
    /// client size); the game's own 4:3 drawing (logo screens, fades) then lands centred, pillarboxed
    fn wide_gl(&mut self, m: &mut Mem, w: u32, h: u32) {
        self.gl.call(m, 0x7c660c, &[0, 0, w, h]);
        self.gl.call(m, 0x7c90ac, &[0x1701]);
        self.gl.call(m, 0x7c9090, &[]);
        let near = m.i32(0x4efb3c) as f64;
        let mut words = Vec::new();
        for v in [w as f64 * -0.5, w as f64 * 0.5, h as f64 * -0.5, h as f64 * 0.5, near, 65536.0] { let b = f64::to_bits(v); words.push(b as u32); words.push((b >> 32) as u32); }
        self.gl.call(m, 0x7c946c, &words);
        self.gl.call(m, 0x7c90ac, &[0x1700]);
    }
    pub fn r_heap_alloc(&mut self, m: &mut Mem, n: u32) -> u32 { self.io.heap_alloc(m, n) }
    pub fn r_heap_free(&mut self, m: &mut Mem, p: u32) { self.io.heap_free(m, p) }
    pub fn r_fmt_sprintf(&mut self, m: &mut Mem, b: u32, f: u32, va: &[u32]) -> u32 { self.io.fmt_sprintf(m, b, f, va) }
    pub fn r_fmt_fprintf(&mut self, m: &mut Mem, s: u32, f: u32, va: &[u32]) -> u32 { self.io.fmt_fprintf(m, s, f, va) }
    pub fn r_fmt_log(&mut self, m: &mut Mem, f: u32, va: &[u32]) { self.io.fmt_log(m, f, va) }
    pub fn r_itoa(&mut self, m: &mut Mem, v: u32, b: u32, r: u32) -> u32 { self.io.itoa(m, v, b, r) }
    pub fn r_strtod(&mut self, m: &mut Mem, s: u32, e: u32) -> f64 { self.io.strtod(m, s, e) }
    /// `qsort(base, n, width, cmp)`: an insertion sort over the elements in game memory, comparing with the generated
    /// comparator `cmp(&a, &b)` (int result). The order of equal elements may differ from MSVC's qsort (not stable there
    /// either); hand-written, 2026-11-24.
    pub fn r_qsort(&mut self, m: &mut Mem, base: u32, n: u32, width: u32, cmp: u32) {
        let el = |m: &Mem, i: u32| -> Vec<u8> { (0..width).map(|k| m.u8(base + i * width + k)).collect() };
        for i in 1..n {
            let mut j = i;
            while j > 0 {
                let (a, b) = (base + (j - 1) * width, base + j * width);
                if (self.run(m, cmp, &[a, b]) as i32) <= 0 { break; }
                let (x, y) = (el(m, j - 1), el(m, j));
                for k in 0..width { m.set_u8(a + k, y[k as usize]); m.set_u8(b + k, x[k as usize]); }
                j -= 1;
            }
        }
    }
}

/// BBLIT-Remaster input.c N1 analog walk (parity row 12; draft by the local model, fixed in review): after the pad parse,
/// a left stick past the radial deadzone (and no D-pad or key direction held, raw & 0xf000) writes the analog vector
/// gd+0x12/0x14 with |v| in 51..114 (the game derives bx = (|v| - 50) * 2 and runs at bx >= 0x78) and one of eight
/// direction-bit sets into the words A, C, raw, E. `ly_up` is up-positive; dz / full are fractions of full deflection.
pub fn analog_walk(m: &mut Mem, gd: u32, lx: i16, ly_up: i16, dz: f64, full: f64) {
    let (mut nx, mut ny) = (lx as f64 / 32767.0, ly_up as f64 / 32767.0);
    let r = (nx * nx + ny * ny).sqrt();
    if m.u16(gd + 0x10) & 0xf000 != 0 || r <= dz || full <= dz { return; }
    let t = ((r - dz) / (full - dz)).min(1.0);
    nx /= r; ny /= r;
    let mut mv = 51 + (63.0 * t).round() as i32;
    let (x, y) = loop {
        let x = (mv as f64 * nx).round() as i32;
        let y = (mv as f64 * ny).round() as i32;
        let e = ((x * x + y * y) as f64).sqrt().round() as i32;
        if e >= 51 || mv >= 114 { break (x, y); }
        mv += 1;
    };
    m.set_u16(gd + 0x12, x as i16 as u16);
    m.set_u16(gd + 0x14, y as i16 as u16);
    let ang = nx.atan2(ny).to_degrees();   // C atan2(nx, ny): 0 = forward, clockwise
    let sec = (((ang / 45.0).round() as i32) + 8) & 7;
    const DIR: [u16; 8] = [0x1000, 0x3000, 0x2000, 0x6000, 0x4000, 0xc000, 0x8000, 0x9000];
    for o in [0x0a, 0x0c, 0x10, 0x3e] { m.set_u16(gd + o, m.u16(gd + o) | DIR[sec as usize]); }
}

/// BBLIT's drives_stick (input.c): the game drives the player (gameplay, title, cutscenes), not pause, menu, load or demo
pub fn drives_player(m: &Mem) -> bool {
    let ram = m.u32(0x52fd00);
    let p = m.u32(0x4b324c);
    ram != 0 && m.u8(0x4b3e48) == 0 && p != 0 && m.u16(0x4b39bc) == 0 && m.u32(p + 0x14) & 0x1000000 == 0
        && m.u8(0x4b226c) == 0 && m.u8(ram + 0x10000 + 0x4f) == 0
}

/// the analog walk is on: live play only (PADREC / PADPLAY record the packet, not the stick), ANALOG != 0
pub fn analog_on() -> bool {
    sim::env_var!("PADREC").is_err() && sim::env_var!("PADPLAY").is_err() && sim::env_var!("ANALOG").as_deref() == Ok("1")
}


#[cfg(test)]
mod analog_tests {
    use super::*;
    fn run(lx: i16, ly: i16, raw: u16) -> (i16, i16, u16) {
        let mut m = Mem::default();
        m.add(0x10000, vec![0; 0x100]);
        m.set_u16(0x10010, raw);
        analog_walk(&mut m, 0x10000, lx, ly, 0.12, 0.90);
        (m.u16(0x10012) as i16, m.u16(0x10014) as i16, m.u16(0x1000a))
    }
    #[test]
    fn analog_walk_values() {
        // full up: t = 1, |v| = 114, sector 0 (forward)
        assert_eq!(run(0, 32767, 0), (0, 114, 0x1000));
        // full diagonal up-right: |v| 114 -> 81 / 81, sector 1
        assert_eq!(run(23170, 23170, 0), (81, 81, 0x3000));
        // just past the deadzone: |v| = 51 (the game's minimum)
        assert_eq!(run(0, -4000, 0), (0, -51, 0x4000));
        // full left
        assert_eq!(run(-32767, 0, 0), (-114, 0, 0x8000));
        // inside the deadzone, or a D-pad direction held: nothing
        assert_eq!(run(0, 3000, 0), (0, 0, 0));
        assert_eq!(run(0, 32767, 0x2000), (0, 0, 0));
    }
}

/// a pad replay runs (PADPLAY set, PADREC not): the game's input comes from the recording only
pub fn pad_replay() -> bool { sim::env_var!("PADPLAY").is_ok() && sim::env_var!("PADREC").is_err() }
/// the live window keys a poll may give the game: none while a pad replay runs, so host keys and mouse buttons on a test window
/// cannot reach a replay (advisor 2026-12-17, next-bin item e: a focused test window put a held key into region 19 of a capture
/// run). The test aids KEYHOLD / KEYSTEPS stand for physical keys and keep their own path. The gamepad needs no change: PADPLAY
/// replaces the live pad bytes with the recording's while the recording lasts (past its end the live input is read, by design)
pub fn live_keys(live: [u8; 256], pad_replay: bool) -> [u8; 256] { if pad_replay { [0; 256] } else { live } }

#[cfg(test)]
mod live_key_tests {
    #[test]
    fn host_keys_do_not_reach_a_replay() {
        let mut k = [0u8; 256]; k[0x41] = 0x80; k[0x01] = 0x80;   // 'A' held and the left mouse button
        assert_eq!(super::live_keys(k, true), [0u8; 256]);
        assert_eq!(super::live_keys(k, false), k);
    }
}

/// the game's picture size in config.pc (0x9ca830 x 0x9ca834) when it is none: 0 x 0 or out of every range (a damaged file, a tool's). The
/// game then runs at its own first size, 512 x 384, and the file keeps what it has (picture_size_byte). A valid size of any shape stays
const PICTURE: [u32; 2] = [0x9ca830, 0x9ca834];
const PICTURE_FIRST: [u32; 2] = [512, 384];
static PICTURE_WAS: std::sync::Mutex<Option<[u32; 2]>> = std::sync::Mutex::new(None);
pub fn picture_size_check(mem: &mut Mem) {
    let v = PICTURE.map(|a| mem.u32(a));
    if (320..=16384).contains(&v[0]) && (200..=16384).contains(&v[1]) { return; }
    eprintln!("[display] config.pc has the picture size {}x{}: {}x{} is used instead, the file stays as it is", v[0] as i32, v[1] as i32, PICTURE_FIRST[0], PICTURE_FIRST[1]);
    *PICTURE_WAS.lock().unwrap() = Some(v);
    for (a, n) in PICTURE.into_iter().zip(PICTURE_FIRST) { mem.set_u32(a, n); }
}
/// a byte of the config block as it is saved: the file's own size while the game runs at the replacement (the game's Video menu may have
/// set another one since: that one is saved)
pub fn picture_size_byte(mem: &Mem, a: u32, v: u8) -> u8 {
    let Some(was) = *PICTURE_WAS.lock().unwrap() else { return v };
    if PICTURE.map(|a| mem.u32(a)) != PICTURE_FIRST { return v; }
    PICTURE.iter().zip(was).find(|(b, _)| (**b..**b + 4).contains(&a)).map_or(v, |(b, w)| w.to_le_bytes()[(a - b) as usize])
}
#[cfg(test)]
mod picture_size_tests {
    use super::*;
    #[test]
    fn an_impossible_size_is_replaced_and_not_saved() {
        let mut m = Mem::default(); m.add(0x9ca820, vec![0; 0x80]);
        let set = |m: &mut Mem, w: u32, h: u32| { m.set_u32(0x9ca830, w); m.set_u32(0x9ca834, h); };
        let saved = |m: &Mem| { let b: Vec<u8> = (0..8).map(|k| picture_size_byte(m, 0x9ca830 + k, m.u8(0x9ca830 + k))).collect(); (u32::from_le_bytes(b[..4].try_into().unwrap()), u32::from_le_bytes(b[4..].try_into().unwrap())) };
        for (w, h) in [(512, 384), (1280, 1024), (320, 200), (3440, 1440)] {   // valid ones, 5:4 among them
            set(&mut m, w, h); picture_size_check(&mut m);
            assert_eq!((m.u32(0x9ca830), m.u32(0x9ca834)), (w, h)); assert_eq!(saved(&m), (w, h));
        }
        for (w, h) in [(0, 0), (640, 0), (u32::MAX, 480), (5, 5)] {
            set(&mut m, w, h); picture_size_check(&mut m);
            assert_eq!((m.u32(0x9ca830), m.u32(0x9ca834)), (512, 384)); assert_eq!(saved(&m), (w, h), "the file keeps its own");
            set(&mut m, 800, 600); assert_eq!(saved(&m), (800, 600), "a size chosen since");
        }
        *PICTURE_WAS.lock().unwrap() = None;
    }
}
