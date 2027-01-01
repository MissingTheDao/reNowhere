// release builds on Windows are GUI programs (no console window; Coordinator 2026-12-19): started from a terminal they attach to
// its console (below), started by the launcher they write into the launcher's log (inherited stdio)
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
//! rplay: real-time native player (step4/REALTIME_HOST.md). Drafted by the local model from
//! tools/ai_specs/rplay_rs.md.
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io::Read;
use std::rc::Rc;
use sim::gatehost::*;
use sim::Sim;
use render::{glhost::GlHost, renderhost::RenderHost};

/// PRESENTLOG=1 (diagnostic, 2026-12-02): wgpu's own lines about the surface (the present mode it resolved from
/// AutoVsync / AutoNoVsync, the configuration), which it writes only through the `log` crate
struct PresentLog;
/// FRAMECSV (diagnostic, player report P1 2026-12-05): wgpu-core's own api_log lines counted per kind (render pipelines,
/// textures, texture writes, shader modules), read and reset per presented frame
/// the game thread's main-loop call count (the recordings' step), for STEPSHOT on the render thread
static STEP_NOW: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// STEPSHOT=<dir>:<from>-<to>/<every>[,<from>-<to>/<every>...] (test aid, player report P4/P6 2026-12-05): the BBLIT frame
/// read back once the game step reaches each target (from, from + every, ... up to to), as <dir>/step_<step>.rgba + .txt
fn stepshot_due() -> Option<(String, u32)> {
    let v = sim::env_var!("STEPSHOT").ok()?; let (d, l) = v.split_once(':')?;
    let k = STEP_NOW.load(std::sync::atomic::Ordering::Relaxed);
    thread_local! { static NEXT: std::cell::RefCell<Vec<u32>> = const { std::cell::RefCell::new(Vec::new()) }; }
    let ranges: Vec<(u32, u32, u32)> = l.split(',').filter_map(|r| { let (a, e) = r.split_once('/')?; let (f, t) = a.split_once('-')?; Some((f.parse().ok()?, t.parse().ok()?, e.parse::<u32>().ok()?.max(1))) }).collect();
    NEXT.with(|n| { let mut n = n.borrow_mut(); if n.len() != ranges.len() { *n = ranges.iter().map(|r| r.0).collect(); }
        for (i, r) in ranges.iter().enumerate() { if n[i] <= r.1 && k >= n[i] { while n[i] <= k { n[i] += r.2; } return Some((d.to_string(), k)); } }
        None })
}
static WGPU_EV: [std::sync::atomic::AtomicU32; 4] = [const { std::sync::atomic::AtomicU32::new(0) }; 4];
static PRESENTLOG_ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
impl log::Log for PresentLog {
    // the level-entry summary counts wgpu-core's api_log lines always (device and queue calls only, so the other trace
    // lines are not formatted); PRESENTLOG takes every wgpu line
    fn enabled(&self, m: &log::Metadata) -> bool {
        let t = m.target();
        t.starts_with("wgpu_core::device::global") || t.starts_with("wgpu_core::device::queue") || (PRESENTLOG_ON.load(std::sync::atomic::Ordering::Relaxed) && t.starts_with("wgpu"))
    }
    fn log(&self, r: &log::Record) {
        if !self.enabled(r.metadata()) { return; }
        let t = r.args().to_string();
        {
            let k = if t.starts_with("Device::create_render_pipeline") { Some(0) } else if t.starts_with("Device::create_texture") { Some(1) }
                else if t.starts_with("Queue::write_texture") { Some(2) } else if t.starts_with("Device::create_shader_module") { Some(3) } else { None };
            if let Some(k) = k { WGPU_EV[k].fetch_add(1, std::sync::atomic::Ordering::Relaxed); }
        }
        if PRESENTLOG_ON.load(std::sync::atomic::Ordering::Relaxed) && (t.contains("present") || t.contains("surface") || t.contains("Surface")) { eprintln!("[presentlog] {}: {t}", r.target()); }
    }
    fn flush(&self) {}
}
static PRESENT_LOG: PresentLog = PresentLog;
fn main() {
    #[cfg(all(windows, not(debug_assertions)))]
    {
        #[link(name = "kernel32")] extern "system" { fn AttachConsole(pid: u32) -> i32; }
        unsafe { AttachConsole(u32::MAX); }   // ATTACH_PARENT_PROCESS: a terminal's console, if started from one
    }
    PRESENTLOG_ON.store(sim::env_var!("PRESENTLOG").is_ok(), std::sync::atomic::Ordering::Relaxed);
    // NOWGPULOG=1 (diagnostic, for measuring only): no logger, so the wgpu log macros stay off: the logger's cost is measured
    // against this. It also zeroes the [levelentry] pipelines/textures/texture writes/shaders counters, which come from this logger
    if sim::env_var!("NOWGPULOG").is_err() && log::set_logger(&PRESENT_LOG).is_ok() { log::set_max_level(log::LevelFilter::Trace); }
    // PLAN 7d: port.cfg in the save folder fills the option variables not set in the environment (first, before threads)
    // the toggles: ENHANCE=0 (tests) keeps the original for everything; otherwise the settings fill them (presets)
    let player = sim::env_var!("ENHANCE").as_deref() != Ok("0");
    sim::features::boot(player);
    let _settings = render::settings::apply_boot();
    // SETTINGSCHECK=1 (parity preflight, 2026-12-07): the effective features of this pass's saves and recording, then exit
    // (no window, no game): the menu mask rows need font_texts off
    if sim::env_var!("SETTINGSCHECK").is_ok() {
        println!("settings: font_texts={} font_menus={}", sim::features::on(sim::features::Feature::FontTexts) as u8, sim::features::on(sim::features::Feature::FontMenus) as u8);
        // the window the pass would open (A/B still set's capture guard, perf04 2026-12-17: a capture never goes fullscreen)
        println!("window: fullscreen={} size={}x{} bbgpu={} preset={}", (sim::env_var!("FULLSCREEN").as_deref() == Ok("1")) as u8,
            sim::env_var!("WIN_W").unwrap_or_default(), sim::env_var!("WIN_H").unwrap_or_default(), sim::env_var!("BBGPU").unwrap_or_default(), sim::env_var!("PRESET").unwrap_or_default());
        return;
    }
    if !player { sim::features::boot(false); }
    render::menuhost::LAYOUT.store(_settings.button_layout & 3, std::sync::atomic::Ordering::Relaxed);   // the button layout (port.cfg)
    render::glhost::PS1.store(sim::env_var!("PRESET").as_deref() == Ok("ps1"), std::sync::atomic::Ordering::Relaxed);   // PLAN 7c
    render::langscreen::detect(std::path::Path::new(&sim::env_var!("GAMEDIR").unwrap_or("../run/game/bin".into())));
    let a: Vec<String> = std::env::args().collect();
    // review fix (Claude): the documented defaults
    // argv: [<recording.rnsc>] [<command line>]. With a recording the machine profile is its step-0 record (tests,
    // replays: byte-identical boots); without one it is built from this machine (release; advisor 2026-11-27)
    let rec_path = a.get(1).filter(|p| p.ends_with(".rnsc")).cloned();
    let mut cmdline = a.get(if rec_path.is_some() { 2 } else { 1 }).cloned().unwrap_or_else(|| if render::langscreen::europe() { "bugs.exe /OPENGL".into() } else { "bugs.exe /B04 /OPENGL /no_skip".into() });
    // the original's developer palette tool (finding 20, 2026-12-07): /PAL, /pal, /PAL:<name> and /? (substring matches, as the
    // exe's parser 0x408f70 finds them) switch on the non-GL software-palette / inverse-map builder, which the port does not
    // translate (its generated path panics); the switches are dropped before the game sees them
    {
        let keep: Vec<&str> = cmdline.split(' ').filter(|w| !(w.contains("/PAL") || w.contains("/pal") || w.contains("/?"))).collect();
        if keep.len() != cmdline.split(' ').count() {
            eprintln!("command line: the palette tool mode (/PAL, /pal, /PAL:<name>, /?) is not supported; switch dropped");
            cmdline = keep.join(" ");
        }
    }
    // the language screen (hand-written 2026-11-30): when it is due (settings: Original never, Modern the first start,
    // the PS1 look every start) and the launcher converted LANGUAGE.BZE from the player's PS1 disc, the game starts
    // without its level argument: the exe then loads level 2, the PS1's language screen, and the title after it
    {
        let game = std::path::PathBuf::from(sim::env_var!("GAMEDIR").unwrap_or("../run/game/bin".into())).parent().map(|p| p.to_path_buf()).unwrap_or_default();
        let saved = render::settings::saves_dir().is_some_and(|d| d.join("config.pc").is_file());
        if game.join("ps1lang").join("language.bze").is_file() && render::langscreen::ps1_screen(&cmdline, render::langscreen::europe(), _settings.language_screen_due(saved)) {
            cmdline = cmdline.split(' ').filter(|w| !(w.len() >= 2 && w[..2].eq_ignore_ascii_case("/b"))).collect::<Vec<_>>().join(" ");
            eprintln!("language screen: {cmdline}");
        } else {
            // the Europe edition's start without a level: the port's own screen, then the title (render::langscreen)
            let (c, show) = render::langscreen::plain_start(&cmdline, render::langscreen::europe(), _settings.start_language_due(saved));
            cmdline = c; render::langscreen::DUE.store(show, std::sync::atomic::Ordering::Relaxed);
        }
    }
    let pad = vec![];
    let rec_prof = rec_path.map(|p| {
        let mut f = std::io::BufReader::with_capacity(1 << 22, std::fs::File::open(&p).expect("recording"));
        let mut hdr = [0u8; 12]; f.read_exact(&mut hdr).unwrap();
        let rec = loop { let r = next_point0(&mut f).expect("step not in the recording"); if r.step == 0 { break r; } };
        // the C runtime's rand state 0x4ae610 at step 0 (replays seed from it)
        let seed = rec.regs.iter().find(|(b, d)| *b <= 0x4ae610 && 0x4ae614 <= *b + d.len() as u32).map(|(b, d)| u32::from_le_bytes(d[(0x4ae610 - b) as usize..(0x4ae614 - b) as usize].try_into().unwrap()));
        (render::profile::Profile::of_rec(&rec), seed)
    });
    let (rec_prof, rec_seed) = match rec_prof { Some((p, s)) => (Some(p), s), None => (None, None) };
    let first_step = rec_prof.as_ref().map_or(0, |p| p.step);
    let exe = exe_data();
    let mut mem = sim::mem::Mem::default();
    for (base, bytes) in exe.iter() {
        mem.add(*base, bytes.clone());
    }
    sim::mem::DEMAND_ZERO.with(|d| d.set(true));
    let hs = Rc::new(RefCell::new(HostStep { step: first_step as usize, ticks: 0, music: None, load: None, voices: None }));
    let w: i32 = sim::env_var!("WIN_W").ok().and_then(|v| v.parse().ok()).unwrap_or(1280);
    let h: i32 = sim::env_var!("WIN_H").ok().and_then(|v| v.parse().ok()).unwrap_or(720);
    let (win, handles) = unsafe { render::sdlwin::SdlWin::open(c"Bugs Bunny: Lost in Time (reNowhere)", w as u32, h as u32) }.expect("window");
    render::sdlwin::install(win);
    render::renderhost::start_watchdog();   // BBLIT probe.c WATCH (plan item 2)
    render::bigcores::pin("game thread");   // BBLIT big_cores (plan item 16)
    render::glhost::BBGPU.store(sim::env_var!("BBGPU").as_deref() != Ok("0"), std::sync::atomic::Ordering::Relaxed);   // BBLIT's GPU path, the default (advisor 2026-11-26); BBGPU=0 = the old path until it is deleted; set before the boot so the snapshot recorder shadows the init's GL state
    // the clock log starts with the window (root cause of the replay drift, 2026-11-26: it started after the boot, so the
    // boot's clock reads (DirectSound cursor, the pacer's first deadline) came from the live clock and every replay began
    // from a slightly different state)
    if sim::env_var!("PADREC").is_ok() { render::sdlwin::clock_record(); }
    // PADPLAY + PADREC (lane 2, DM 2026-12-06): the source's inputs replayed on the live clock and recorded as a new
    // recording; its own clock log is not replayed
    if let (Ok(p), Err(_)) = (sim::env_var!("PADPLAY"), sim::env_var!("PADREC")) { if let Ok(c) = std::fs::read(format!("{p}.clk")) { eprintln!("clock log {p}.clk: {} bytes", c.len()); render::sdlwin::clock_play(c); } }
    // port.cfg fullscreen (PLAN 7d resolution switch): the saved resolution as the display mode
    if sim::env_var!("FULLSCREEN").as_deref() == Ok("1") { render::sdlwin::with(|win| win.set_resolution(w as u32, h as u32, true)); }
    // VPAD=1 (test aid, hand-written 2026-11-24): an in-process virtual SDL gamepad holding the right stick to the right
    // from second 12 to 20 (the camera turn), opened before the real pads so it is the first gamepad
    let mut vpad = if sim::env_var!("VPAD").is_ok() || sim::env_var!("VPADSEQ").is_ok() { retro_sdl::gamepad::VirtualPad::attach(retro_sdl::gamepad::Family::Xbox, None).ok() } else { None };
    render::sdlwin::open_pads();   // module 6: the first SDL3 gamepad (PS1 Configuration 1 layout)
    // the GL slot table, built in (2026-11-30: it was read from the build tree at run time, so deleting the build
    // cache broke the installed game)
    let slots: String = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../tools/c2rs_in/glslots.tsv")).to_string();
    // two threads (step4/HIRES_HFR.md stage 3, Advisor 2026-11-24; with HFR=1, THREADS=0 = one thread): this thread runs
    // the game and sends its GL output and per-step snapshots; the render thread owns the renderer and draws the
    // in-between frames continuously
    // default on since 2026-11-24; HFR=0 = the original 30 fps drawing
    // HFR (threaded in-between frames) is OFF by default since 2026-11-24 (single-threaded looks better; advisor:
    // the per-display-frame re-prep decides visibility at blended cameras; to be rebuilt as tick-vertex interpolation): HFR=1 on
    let hfr = sim::env_var!("HFR").ok().as_deref() == Some("1") && sim::env_var!("WIDE").ok().as_deref() != Some("0");
    // HFR2=1 (rebuild, 2026-11-24): the game thread draws each step normally with its GL in recorder mode; the render thread
    // replays the newest step and blends matched vertices from the previous one (step4/HIRES_HFR.md "HFR rebuild")
    // the render thread draws 3D only from BBLIT's snapshots (BBGPU=1): without them it showed the last plain frame for
    // the whole run (player report P3, 2026-12-05), so HFR2 needs BBGPU (settings::Toggles::effective exports it so)
    let hfr2 = sim::env_var!("HFR2").as_deref() != Ok("0") && !hfr && render::glhost::BBGPU.load(std::sync::atomic::Ordering::Relaxed);   // default on since the check of 2026-11-24
    // NORENDER=1 (parity tool, 2026-12-09; DIAG): no renderer and no render thread; the game thread's GL output is
    // dropped (GlHost without a renderer or sink). A CPU-only port pass for the step hashes, taint and states; frame
    // captures (FRAMESTEPS) need a renderer and are refused. Use with SDL_VIDEODRIVER=dummy/offscreen.
    let norender = sim::env_var!("NORENDER").as_deref() == Ok("1");
    if norender && sim::env_var!("FRAMESTEPS").is_ok() { panic!("NORENDER=1 has no renderer: FRAMESTEPS cannot capture frames"); }
    let threaded = !norender && (hfr || hfr2) && sim::env_var!("THREADS").ok().as_deref() != Some("0");
    let wide0: Option<(u32, u32, u32)> = match sim::env_var!("WIDE").ok().as_deref() {
        Some("0") => None,
        Some(v) => { let n: Vec<u32> = v.split(',').filter_map(|x| x.parse().ok()).collect(); (n.len() == 3).then(|| (n[0], n[1], n[2])) }
        None => { let ow = ((384.0 * w as f64 / h as f64).round() as u32).max(512); Some((ow, 384, ow)) }
    };
    let mut ctl_tx: Option<std::sync::mpsc::Sender<Ctl>> = None;
    let mut gl_tx: Option<std::sync::mpsc::Sender<render::glhost::GlOut>> = None;
    let mut render_join = None;
    let mut snap_join: Option<std::thread::JoinHandle<(u32, bool)>> = None;   // BBSNAPREC with NORENDER=1
    let mut gl = if threaded {
        let (gtx, grx) = std::sync::mpsc::channel::<render::glhost::GlOut>();
        let (ctx, crx) = std::sync::mpsc::channel::<Ctl>();
        gl_tx = Some(gtx); ctl_tx = Some(ctx);
        let h2 = SendHandles(handles);
        let slots2 = slots.clone();
        let hz = render::sdlwin::with(|win| win.display_hz()).unwrap_or(0);   // the display's rate (the pacer derives its own)
        RENDER_LIVE.store(true, std::sync::atomic::Ordering::SeqCst);
        render_join = Some(std::thread::spawn(move || render_thread(h2, w as u32, h as u32, slots2, wide0, grx, crx, hz)));
        GlHost::new(&slots, None)
    } else if norender {
        eprintln!("[renderer] none (NORENDER=1)");
        // BBSNAPREC=<file> without a renderer (references of 0.4.2): what the render thread would be given goes into the same stream
        // (rbbplay draws it later), with a time counted from the build, so two runs give the same bytes.
        // BBSNAPREC_BUILDS=<from>-<to>: the snapshots of these builds [0x4b18fc] only (the textures always)
        if let (Ok(path), true) = (sim::env_var!("BBSNAPREC"), hfr2) {
            let (from, to) = sim::env_var!("BBSNAPREC_BUILDS").ok().and_then(|v| { let (a, b) = v.split_once('-')?; Some((a.parse::<u32>().ok()?, b.parse::<u32>().ok()?)) }).unwrap_or((0, u32::MAX));
            let mut out = render::bbrec::Writer::create(path).unwrap_or_else(|e| { eprintln!("BBSNAPREC {path}: {e}"); std::process::exit(2) });
            let (tx, rx) = std::sync::mpsc::channel::<render::glhost::GlOut>();
            gl_tx = Some(tx);
            snap_join = Some(std::thread::spawn(move || {
                use render::{bbrec::Msg, glhost::GlOut};
                let (mut n, mut ok) = (0u32, true);
                while let Ok(o) = rx.recv() {
                    let m = match o {
                        GlOut::Tex { name, w, h, rgba } => Msg::Tex { name, w, h, rgba },
                        GlOut::Del(name) => Msg::Del(name),
                        GlOut::Rec { cam, base, xs, cam8, hz, build, snap: Some(snap) } if (from..=to).contains(&build) => {
                            n += 1;
                            Msg::Rec { t: build as f64 / 30.0, cam, base, xs, cam8, hz, build, title: Vec::new(), snap: Some(snap) }
                        }
                        _ => continue,
                    };
                    ok &= out.put(&m).is_ok();
                }
                (n, ok & out.flush().is_ok())
            }));
        }
        GlHost::new(&slots, None)
    } else {
        let mut r = unsafe { open_renderer(handles, w as u32, h as u32, true) };
        render::bbframe::apply_aa(&mut r);
        GlHost::new(&slots, Some(r))
    };
    gl.capture = false;
    gl.sink = gl_tx;
    let mut host = RenderHost { inner: Host { pad, log: BTreeMap::new(), hs: hs.clone() }, gl, sim: Rc::new(Sim {}), menus: render::renderhost::own_menus(),
        io: render::loadio::LoadIo::new(std::path::PathBuf::from(sim::env_var!("GAMEDIR").unwrap_or("../run/game/bin".into())), render::loadio::HEAP_BASE, render::loadio::HEAP_SIZE) };
    let sim = host.sim.clone();
    // WIDE=<output w>,<output h>,<virtual w> (step4/WIDESCREEN.md): the drawing pass at a wider view
    // the demo default (hand-written 2026-11-24): widescreen matched to the window's aspect (height 384, width and virtual
    // width 384 * aspect: the original maps its 512 x 240 virtual screen onto 512 x 384); WIDE=0: the original 4:3
    host.io.wide = wide0;
    host.io.win = Some((w as u32, h as u32));
    if sim::env_var!("HUDEDGES").is_ok() { host.io.hud_edges = Some(()); }   // widescreen HUD at the edges (option)
    // speed: the harness hooks of every memory access are not used by the player (MEMHOOKS=1 keeps them)
    // TAINTCHECK=1 (parity runner, 2026-12-07): the taint check armed from the boot on (sim::taint: TAINTOUT, STALEOUT,
    // STALERANGES, TAINTALLOW); it needs the hooks
    if sim::env_var!("TAINTCHECK").as_deref() == Ok("1") { mem.set_tracked(true); sim::taint::arm_check(); }
    else if sim::env_var!("MEMHOOKS").is_err() { sim::taint::set_hooks(false); }
    // STAMPWATCH=<file> (DM 2026-12-15, pin move item 6): stamp-slot reader watch; turns the hooks on after the line above
    sim::stampwatch::arm();
    sim::sitehits::arm();   // SITEHITS=<file> SITEHITS_SITES=<tsv>: RT open-site hit counts (diagnostic, off by default)
    if hfr2 && threaded || snap_join.is_some() { host.gl.rec_mode = true; }
    host.io.gen_pacer = true;
    host.io.gen_sound = sim::env_var!("NOSOUND").is_err();
    host.io.gen_sfx = host.io.gen_sound;   // module 5: the generated sound code (music)
    host.io.log = sim::env_var!("LOADLOG").is_ok();
    // FNDUMP=<fn hex>[:<skip>]:<path> (as rrun): memory at that function's entry
    if let Ok(v) = sim::env_var!("FNDUMP") { let p: Vec<&str> = v.split(':').collect();
        let (f, skip, path) = if p.len() == 3 { (p[0], p[1].parse().unwrap(), p[2]) } else { (p[0], 0u32, p[1]) };
        sim::mem::DUMPAT.with(|d| *d.borrow_mut() = Some((u32::from_str_radix(f, 16).unwrap(), skip, path.to_string()))); }
    // PROFILEHOST=1 (test aid): the host profile with the recording's screen size, for boot-identity checks
    let rec_prof = match (rec_prof, sim::env_var!("PROFILEHOST").is_ok()) { (Some(p), true) => Some(render::profile::Profile::from_host(p.screen, render::profile::host_cpu_mhz())), (p, _) => p };
    let prof = rec_prof.unwrap_or_else(|| render::profile::Profile::from_host(render::sdlwin::with(|w| w.display_size()).unwrap_or((0, 0)), render::profile::host_cpu_mhz()));
    // module 7 (2026-11-24; set before the boot since 2026-11-30: the boot reads config.pc, so a written one is used at the
    // next start - the language screen's choice): saves and settings the game writes go to $RENOWHERE_SAVES or $XDG_DATA_HOME/renowhere/saves
    // (default ~/.local/share/renowhere/saves), never into the game folder; SAVES=0 = off (writes dropped)
    if sim::env_var!("SAVES").as_deref() != Ok("0") {
        let d = sim::env_var!("RENOWHERE_SAVES").map(std::path::PathBuf::from).unwrap_or_else(|_| {
            sim::env_var!("XDG_DATA_HOME").map(std::path::PathBuf::from).unwrap_or_else(|_| std::path::PathBuf::from(sim::env_var!("HOME").unwrap_or(".".into())).join(".local/share")).join("renowhere/saves") });
        eprintln!("saves: {}", d.display());
        host.io.save_dir = Some(d);
    }
    if let Some(c) = ctl_tx.clone() { render::langscreen::RESIZE.with(|f| *f.borrow_mut() = Some(Box::new(move |w, h| { let _ = c.send(Ctl::Surface(w, h)); }))); }
    let r = host.boot(&mut mem, &prof, &cmdline);
    eprintln!("boot -> {r:#x} cow {}", sim::pages::COW_COPIES.load(std::sync::atomic::Ordering::Relaxed));
    if r == 0 {
        // the game's start-up (WinMain's init 0x405951) gave up: closed by the user during start-up (exit 0), else an error with
        // what failed (exit 1); both leave through the same teardown as a normal quit
        let closed = render::sdlwin::with(|w| w.quit()).unwrap_or(false);
        if closed { eprintln!("rplay: the window was closed during start-up"); } else {
            eprintln!("rplay: error: the game's start-up (0x405951) returned 0, the game did not start (game folder {}); check that the game files are complete", sim::env_var!("GAMEDIR").unwrap_or_else(|_| ".".into())); }
        close_window(host);
        std::process::exit(if closed { 0 } else { 1 });
    }
    // PADREC=<file> / PADPLAY=<file> (2026-11-24): the input of every poll is
    // recorded / replayed; both seed rand from the profile recording (as rrun SEEDRAND) so a replay takes the same choices
    // perspective-correct texturing (2026-11-24: textures warped with the view): on by default, PERSP=0 =
    // the original's affine look (its glOrtho draws of CPU-projected vertices)
    retro_gl11::state::PERSP.store(sim::env_var!("PERSP").map_or(true, |v| v != "0"), std::sync::atomic::Ordering::Relaxed);   // default on again: the level-load overflow was the whole-frame-per-draw upload (retro-gl11 3a8f65f)
    // FADEIN=<seconds> (default 1.0 since the user found 0.4 too subtle; 0 = off, the original's instant pop-in): objects that come into view fade in
    let fade_s = sim::env_var!("FADEIN").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(-1.0);   // < 0: BBLIT's fade-in (render/src/fadein.rs) instead
    if fade_s > 0.0 { host.io.fade = Some(render::loadio::Fade { secs: fade_s, ..Default::default() }); }
    host.io.quad_fix = sim::env_var!("QUADFIX").as_deref() != Ok("0");   // pop-in: quads with one half facing the camera stay
    let pad_rec_path = sim::env_var!("PADREC").ok();
    if pad_rec_path.is_some() { host.io.pad_rec = Some(Vec::new()); host.io.pad_lv = Some(Vec::new()); }
    if let Ok(p) = sim::env_var!("PADPLAY") {
        host.io.pad_play = Some((std::fs::read(&p).expect("PADPLAY file"), 0));
        // the clock log next to it (<file>.clk), when there is one: replay independent of this machine's speed
    }
    if pad_rec_path.is_some() || host.io.pad_play.is_some() || sim::env_var!("SEEDRAND").is_ok() {
        if let Some(v) = rec_seed {
            mem.set_u32(0x4ae610, v); eprintln!("SEEDRAND {v:#x}");
        }
    }
    // hand-written (Claude): the scene renders at the game's configured resolution (config.pc: 0x9ca830 x 0x9ca834,
    // which its glViewport uses); the presenter scales it to the window, keeping the 4:3 aspect
    render::renderhost::picture_size_check(&mut mem);
    let (iw, ih) = host.io.wide.map(|(w, h, _)| (w, h)).unwrap_or((mem.u32(0x9ca830), mem.u32(0x9ca834)));
    // the game's picture size, updated when a resolution switch changes the window's aspect (PLAN 7d)
    let base_wh = std::rc::Rc::new(std::cell::Cell::new((iw, ih)));
    let base_fit = base_wh.clone();
    host.gl.base = Some((iw, ih));
    if let Some(c) = ctl_tx.as_ref() { let _ = c.send(Ctl::Base(iw, ih)); }
    // high resolution (step4/HIRES_HFR.md A, default on; HIRES=0 = the game's size): the scene renders at the window's
    // size with the game's aspect, the game's viewport scaled to it; RES=WxH forces a size (4K test)
    let hires = sim::env_var!("HIRES").ok().as_deref() != Some("0");
    let fit = move |sw: u32, sh: u32| -> (u32, u32) {
        let (iw, ih) = base_fit.get();
        // the PS1 resolution option (its own setting, 2026-11-25): 256 lines (PAL 512x256, Research F15), as wide as
        // the game's aspect, then scaled up
        if sim::env_var!("PS1RES").as_deref() == Ok("1") { return (((256u64 * iw as u64) / ih as u64) as u32, 256); }
        if let Some((a, b)) = sim::env_var!("RES").ok().and_then(|v| v.split_once('x').and_then(|(a, b)| Some((a.parse::<u32>().ok()?, b.parse::<u32>().ok()?)))) { return (a, b); }
        if !hires { return (iw, ih); }
        let h = sh.min((sw as u64 * ih as u64 / iw as u64) as u32).max(1);
        let w = ((h as u64 * iw as u64) / ih as u64) as u32;
        // within 1 % of the window: the window's own size (2026-11-26: the game's 683x384
        // gave 1919x1079 in a 1920x1080 window, and the scale to the window blurred the whole picture by a fraction of a pixel)
        if sw.abs_diff(w) * 100 <= sw && sh.abs_diff(h) * 100 <= sh { return (sw, sh); }
        (w, h)
    };
    let (sw0, sh0) = render::sdlwin::with(|w| w.size()).unwrap_or((iw, ih));
    let (fw, fh) = fit(sw0, sh0);
    if let Some(r) = host.gl.r.as_mut() { r.set_internal_size(fw, fh); }
    if let Some(c) = ctl_tx.as_ref() { let _ = c.send(Ctl::Size(fw, fh)); }
    eprintln!("render size {fw}x{fh} (game {iw}x{ih})");
    // audio (hand-written by Claude, 2026-11-24, module 5): the generated sound code writes PCM into the host DirectSound
    // buffers in game memory; after every main-loop step the bytes the play cursor (step clock) passed are sent to a
    // retro-audio stream voice on the SDL3 output, which plays them in real time (silence while nothing is queued)
    // audio thread (advisor 2026-11-26, root cause RC2): the game thread sends the DirectSound buffers' stores, written
    // regions and voice states once per step (render::dsmix::Sender); this thread keeps copies and mixes them on the real
    // clock into a retro-audio stream on the SDL3 output, so a slow or stalled step no longer silences the sound
    let (tx, rx) = std::sync::mpsc::channel::<Vec<render::dsmix::DsEvent>>();
    let audio_quit = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let audio_join = {
        let quit = audio_quit.clone();
        std::thread::Builder::new().name("audio".into()).spawn(move || -> Vec<f32> {
            let dump_on = sim::env_var!("AUDIODUMP").is_ok();
            let dump = std::sync::Arc::new(std::sync::Mutex::new(Vec::<f32>::new()));
            // the output stays alive (and playing) while `_o` lives
            let Some((_o, mut eng)) = start_audio() else { return Vec::new() };
            let ring = render::dsmix::stream_ring(_o.device_frames());
            let mut mirror = render::dsmix::Mirror::new();
            let mute = sim::env_var!("MUTE").is_ok();
            let d2 = dump.clone();
            let src = move |out: &mut [f32]| -> usize {
                while let Ok(v) = rx.try_recv() { for e in v { mirror.apply(e); } }
                mirror.mix(out);
                if dump_on { d2.lock().unwrap().extend_from_slice(out); }
                // MUTE=1: the mix still runs, the output gets silence
                if mute { out.iter_mut().for_each(|x| *x = 0.0); }
                out.len() / 2
            };
            // the stream ring: the mix runs this far ahead of the output (render::dsmix::STREAM_RING; 4096 before 0.3.0)
            let voice = match eng.play_stream(src, retro_audio::buffer::Channels::Stereo, 44100, ring, retro_audio::engine::PlayOptions::default()) {
                Ok(v) => v,
                Err(e) => { eprintln!("audio stream: {e}"); return Vec::new(); }
            };
            let lat = sim::env_var!("AUDIOLAT").ok();
            let (mut last, mut fill) = (std::time::Instant::now(), (usize::MAX, 0usize));
            while !quit.load(std::sync::atomic::Ordering::Relaxed) {
                eng.update();
                // AUDIOLAT: per second the stream ring's fill range and its underrun frames so far
                if lat.is_some() { if let Some(r) = eng.stream_ring(voice) { let a = r.available(); fill = (fill.0.min(a), fill.1.max(a));
                    if last.elapsed().as_secs() >= 1 { eprintln!("[audiolat] ring fill {}..{} frames, underrun frames {}", fill.0, fill.1, r.underrun_frames()); fill = (usize::MAX, 0); last = std::time::Instant::now(); } } }
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            if let (Some(path), Some(p)) = (lat.as_ref(), AUDIO_PROBE.get()) { let _ = p.write_csv(std::path::Path::new(path)); eprintln!("[audiolat] probe written to {path}"); }
            drop(eng);
            let v = std::mem::take(&mut *dump.lock().unwrap()); v
        }).ok()
    };
    host.io.ds_out = Some((render::dsmix::Sender::default(), tx));
    let started = std::time::Instant::now();
    let mut calls = 0u32;
    // ENTRIESALL=<file> (perf04 2026-12-18, next-binary item 12): the generated functions' entry counts over the whole run (the
    // sim::gen::ENTRIES counter armed from the start; it counts in diagnostic runs, memory hooks on), written at the end
    let entries_all = sim::env_var!("ENTRIESALL").ok().map(str::to_string);
    if entries_all.is_some() { sim::gen::ENTRIES.with(|e| *e.borrow_mut() = Some(Default::default())); }
    // crash log + freeze watchdog (module 7 harness, Advisor 2026-11-24, hand-written): a panic writes step, message and
    // backtrace to ~/renowhere-dumps/crash_<unix time>.log; a main loop without a new step for WATCHDOG seconds (default
    // 15, 0 = off) is logged to ~/renowhere-dumps/freeze_<unix time>.log (the step it hung in)
    let dumps = std::path::PathBuf::from(sim::env_var!("HOME").unwrap_or(".".into())).join("renowhere-dumps");
    {
        let dumps = dumps.clone();
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if render::glhost::gives_up() { return; }   // a picture that could not be handed over: caught and said there
            let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
            let _ = std::fs::create_dir_all(&dumps);
            let p = dumps.join(format!("crash_{t}.log"));
            let msg = format!("step {}\n{info}\n{}\n", render::sdlwin::STEP.load(std::sync::atomic::Ordering::Relaxed), std::backtrace::Backtrace::force_capture());
            if std::fs::write(&p, msg).is_ok() { eprintln!("[crash] log: {}", p.display()); }
            // the renderer before the window (see PANIC_QUIT); not when the render thread itself panics (its unwinding drops it)
            // PANICNOWAIT=1 (diagnostic test aid): the old order, for the before/after test of this path
            if sim::env_var!("PANICNOWAIT").is_err() {
                PANIC_QUIT.store(true, std::sync::atomic::Ordering::SeqCst);
                if RENDER_TID.get() != Some(&std::thread::current().id()) && RENDER_LIVE.load(std::sync::atomic::Ordering::SeqCst) {
                    let t0 = std::time::Instant::now();
                    while RENDER_LIVE.load(std::sync::atomic::Ordering::SeqCst) && t0.elapsed() < std::time::Duration::from_secs(2) { std::thread::sleep(std::time::Duration::from_millis(10)); }
                    let live = RENDER_LIVE.load(std::sync::atomic::Ordering::SeqCst);
                    eprintln!("[panic] render thread {} after {} ms", if live { "still holds its renderer (2 s timeout)" } else { "released its renderer" }, t0.elapsed().as_millis());
                }
            }
            prev(info);
        }));
    }
    let wd_secs = sim::env_var!("WATCHDOG").ok().and_then(|v| v.parse::<u64>().ok()).unwrap_or(15);
    if wd_secs > 0 {
        let dumps = dumps.clone();
        std::thread::spawn(move || {
            let (mut last, mut since, mut logged) = (u32::MAX, std::time::Instant::now(), false);
            loop {
                std::thread::sleep(std::time::Duration::from_secs(1));
                let s = render::sdlwin::STEP.load(std::sync::atomic::Ordering::Relaxed);
                if s != last { last = s; since = std::time::Instant::now(); logged = false; continue; }
                if !logged && since.elapsed().as_secs() >= wd_secs {
                    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
                    let _ = std::fs::create_dir_all(&dumps);
                    let p = dumps.join(format!("freeze_{t}.log"));
                    let _ = std::fs::write(&p, format!("no new step for {wd_secs} s; stuck in main-loop call {s}\n"));
                    eprintln!("[watchdog] frozen at step {s}: {}", p.display());
                    logged = true;
                }
            }
        });
    }
    // run state 0x13 (the Video menu's Apply, 0x42e050): the original's WinMain recreates the display (0x40dd40) and goes
    // on with run state 1; here the output keeps its size and only Display (0x9ca838: nonzero = fullscreen) is applied
    // (fix 2026-11-25: selecting some options ended the game)
    while matches!(mem.u32(0x45f2b0), 1 | 0x13) {
        if mem.u32(0x45f2b0) == 0x13 {
            let full = mem.u32(0x9ca838) != 0;
            render::sdlwin::with(|w| w.set_fullscreen(full));
            eprintln!("[display] Video menu apply: fullscreen {full}, {}x{} (output size kept)", mem.u32(0x9ca830), mem.u32(0x9ca834));
            // the zone draw distance (0x40cc80, with Fog distance 0x9ca83c) is recomputed only on a zone change (cache
            // 0x4b1ab0); the original's display rebuild forces it, so does this (2026-11-25: fog did nothing)
            mem.set_u16(0x4b1ab0, 0xffff);
            mem.set_u32(0x45f2b0, 1);
        }
        sim::gen::f_00405950(&mut mem, &sim, &mut host);
        calls += 1;
        // PTRSAT=<n> (diagnostic, parity runner 2026-12-05): the allocation pointers of the stepcap regions after iteration n
        if sim::env_var!("PTRSAT").ok().and_then(|v| v.parse::<u32>().ok()) == Some(calls) {
            eprintln!("[ptrs] game {:#x} ctx {:#x} draw {:#x} 4b1ca4 {:#x} 4b1d08 {:#x} 4b1cb8 {:#x} 4b1cbc {:#x}", mem.u32(0x52fd00), mem.u32(0x4efac0), mem.u32(0x4e5e44), mem.u32(0x4b1ca4), mem.u32(0x4b1d08), mem.u32(0x4b1cb8), mem.u32(0x4b1cbc)); }
        render::sdlwin::STEP.store(calls, std::sync::atomic::Ordering::Relaxed);
        // with FRAMESTEPS (test aid): the steps this level left undrawn because a frame came late (0x4b18f8, cleared at the level's
        // end). Some animations advance on drawn steps only, so a still counts only when this stays 0 up to its step
        if sim::env_var!("FRAMESTEPS").is_ok() {
            static LAST: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(u32::MAX);
            let n = mem.u32(0x4b18f8); let was = LAST.swap(n, std::sync::atomic::Ordering::Relaxed);
            if n != was { eprintln!("[undrawn] step {calls} total {n}"); }
        }
        // FORCELEVEL=<call>:<level hex> (test aid, 2026-11-25): at that main-loop call, request a level change as a level
        // exit does (0x4384a0: game+0x10000 = level, 0x4b39bc = 1), e.g. to enter Nowhere from a directly booted level
        // (2026-12-01: also a list <call>:<level>,<call>:<level>,... for a scripted tour of several loads)
        if let Ok(v) = sim::env_var!("FORCELEVEL") { for (c, l) in v.split(',').filter_map(|e| e.split_once(':')) { if c.parse::<u32>().ok() == Some(calls) {
            let g = mem.u32(0x52fd00); if g != 0 { mem.set_u32(g + 0x10000, u32::from_str_radix(l, 16).unwrap_or(3)); mem.set_u16(0x4b39bc, 1); eprintln!("[forcelevel] call {calls} -> level {l}"); } } } }
        // PANICAT=<call> (diagnostic test aid, 2026-12-08): a panic in the main loop at that call, for the panic path's
        // teardown order (the renderer before the window)
        if sim::env_var!("PANICAT").ok().and_then(|v| v.parse::<u32>().ok()) == Some(calls) { panic!("PANICAT: test panic at main-loop call {calls}"); }
        // PAUSEAT=<call> (test aid, 2026-12-01): at that main-loop call, the pause request Esc makes (0x4b1908 = 1)
        if sim::env_var!("PAUSEAT").ok().and_then(|v| v.parse::<u32>().ok()) == Some(calls) { mem.set_u32(0x4b1908, 1); eprintln!("[pauseat] call {calls}"); }
        // CLOSEAT=<call>:back|confirm (test aid, 2026-12-01): at that main-loop call, close the port pause menu as Esc / B /
        // Start (back) or Continue (confirm) do
        if let Some((c, how)) = sim::env_var!("CLOSEAT").ok().and_then(|v| v.split_once(':').map(|(a, b)| (a.parse::<u32>().ok(), b.to_string()))) {
            if c == Some(calls) { render::menuhost::test_nav(&mut host, &mut mem, how == "back"); eprintln!("[closeat] call {calls} {how}"); }
        }
        // DUMPSTEP=<call>[,<call>...]:<dir> (2026-11-25): the game's memory at the start of those main-loop calls (dir/step_N.dump)
        if let Ok(v) = sim::env_var!("DUMPSTEP") { if let Some((l, d)) = v.split_once(':') { if l.split(',').any(|x| x.parse::<u32>().ok() == Some(calls)) {
            let _ = std::fs::create_dir_all(d); let p = format!("{d}/step_{calls}.dump"); mem.dump(&p); eprintln!("[dumpstep] {p}"); } } }
        // MEMHOOKS_AT=<main-loop call>: memory hooks (MEMWATCH ...) only from that call on, so a replay keeps its speed until then
        if sim::env_var!("MEMHOOKS_AT").ok().and_then(|v| v.parse::<u32>().ok()) == Some(calls) { sim::mem::MEM_HOOKS.store(true, std::sync::atomic::Ordering::Relaxed); eprintln!("[memhooks] on at call {calls}"); }
        // PADREC is also written every 300 steps (10 s), so a killed or crashed run keeps its recording
        if calls % 300 == 0 { if let (Some(p), Some(v)) = (pad_rec_path.as_ref(), host.io.pad_rec.as_ref()) { let _ = std::fs::write(p, v); if let Some(c) = render::sdlwin::clock_bytes() { let _ = std::fs::write(format!("{p}.clk"), c); } if let Some(l) = host.io.pad_lv.as_ref() { let _ = std::fs::write(format!("{p}.lv"), l); } } }
        // MEMDUMP=<dir>:<call>[,<call>...] (test aid, 2026-12-04 L03A2 freeze): every mapped region at the start of those
        // main-loop calls to <dir>/mem_<call>.dump (statediff.py format: base u32, length u32, bytes), with the level word
        if let Ok(v) = sim::env_var!("MEMDUMP") { if let Some((dir, list)) = v.split_once(':') {
            if list.split(',').any(|c| c.trim().parse::<u32>().ok() == Some(calls)) {
                let mut o = Vec::new();
                for (b, p) in mem.regions() { let d = p.to_vec(); o.extend_from_slice(&b.to_le_bytes()); o.extend_from_slice(&(d.len() as u32).to_le_bytes()); o.extend_from_slice(&d); }
                let f = format!("{dir}/mem_{calls}.dump"); let _ = std::fs::write(&f, o);
                let g = mem.u32(0x52fd00); eprintln!("[memdump] call {calls} level {:#x} -> {f}", if g != 0 { mem.u32(g + 0x10000) } else { 0 });
            } } }
        // FNSTEP=<step> (test aid): the generated functions entered during that one main-loop call, with counts
        if let Some(fs) = sim::env_var!("FNSTEP").ok().and_then(|v| v.parse::<u32>().ok()) {
            if calls == fs { sim::gen::ENTRIES.with(|e| *e.borrow_mut() = Some(Default::default())); }
            if calls == fs + 1 { if let Some(m) = sim::gen::ENTRIES.with(|e| e.borrow_mut().take()) { let mut v: Vec<_> = m.into_iter().collect(); v.sort(); eprintln!("FNSTEP {fs}: 4b3e48 {} 45f2ac {} 4b3232 {} 4b39b0 {} 4e5e40 {} level {:#x} # {}", mem.u8(0x4b3e48), mem.u32(0x45f2ac), mem.u8(0x4b3232) as i8, mem.i32(0x4b39b0), mem.i32(0x4e5e40), mem.u32(mem.u32(0x52fd00) + 0x10000), v.iter().map(|(f, n)| format!("{f:x}:{n}")).collect::<Vec<_>>().join(" ")); } }
        }
        // AUDIOLOG=<file> (audio gate, 2026-12-02): the audio state (sim::audiolog::BUGS) every poll, one JSON line per poll
        if let Ok(f) = sim::env_var!("AUDIOLOG") { use std::io::Write;
            if let Ok(mut o) = std::fs::OpenOptions::new().create(true).append(true).open(&f) { let _ = writeln!(o, "{}", sim::audiolog::record(&mem, &sim::audiolog::BUGS, calls)); } }
        STEP_NOW.store(calls, std::sync::atomic::Ordering::Relaxed);   // STEPSHOT (render thread)
        // SHOTSTEPS=<dir>:<step>,<step>... (test aid): a screenshot of the active window (spectacle) at those steps
        if let Ok(v) = sim::env_var!("SHOTSTEPS") { if let Some((d, l)) = v.split_once(':') { if l.split(',').any(|x| x.parse::<u32>().ok() == Some(calls)) {
            let _ = std::process::Command::new("spectacle").args(["-b", "-n", "-a", "-o", &format!("{d}/shot_{calls:05}.png")]).spawn(); } } }
        if let Some(vp) = vpad.as_mut() {
            let t = started.elapsed().as_secs_f32();
            let mut snap = retro_sdl::gamepad::Snapshot::default();
            let (a, b) = sim::env_var!("VPAD").ok().and_then(|v| v.split_once('-').map(|(a, b)| (a.parse().unwrap_or(12.0), b.parse().unwrap_or(20.0)))).unwrap_or((12.0f32, 20.0f32));
            if (a..b).contains(&t) && sim::env_var!("VPADSTART").is_err() && sim::env_var!("VPAD").is_ok() { snap.axes[retro_sdl::gamepad::RIGHT_X] = 30000; }
            // VPADSTART=<s> (test aid 2026-11-25): the virtual pad presses Start for 0.3 s at second s (pause-menu checks)
            if let Some(at) = sim::env_var!("VPADSTART").ok().and_then(|v| v.parse::<f32>().ok()) { if (at..at + 0.3).contains(&t) { snap.buttons[retro_sdl::gamepad::START] = true; if sim::env_var!("PADLOG").is_ok() { eprintln!("[padlog] vpad start set t {t:.2}"); } } }
            // VPADSEQ=<t>:<button>,<t0>-<t1>:<axis>=<value>,... (test aid 2026-11-26): scripted presses (0.3 s) of south/east/
            // west/north/start/back/up/down/left/right, and stick axes lx/ly/rx/ry held between t0 and t1 (seconds from start)
            if let Ok(seq) = sim::env_var!("VPADSEQ") {
                use retro_sdl::gamepad as g;
                // times with an L prefix count from the first frame in a level (render::menuhost::IN_LEVEL), so a route
                // does not depend on how long the boot and the load take
                thread_local! { static LT0: std::cell::Cell<Option<f32>> = const { std::cell::Cell::new(None) }; }
                if render::menuhost::IN_LEVEL.load(std::sync::atomic::Ordering::Relaxed) && LT0.with(|c| c.get()).is_none() { LT0.with(|c| c.set(Some(t))); }
                let lt = LT0.with(|c| c.get()).map(|t0| t - t0);
                for it in seq.split(',') {
                    let Some((when, what)) = it.split_once(':') else { continue };
                    let (when, t) = match when.strip_prefix('L') { Some(w) => match lt { Some(l) => (w, l), None => continue }, None => (when, t) };
                    if let Some((ax, val)) = what.split_once('=') {
                        let Some((t0, t1)) = when.split_once('-') else { continue };
                        let (t0, t1) = (t0.parse().unwrap_or(f32::MAX), t1.parse().unwrap_or(0.0f32));
                        let k = match ax { "lx" => g::LEFT_X, "ly" => g::LEFT_Y, "rx" => g::RIGHT_X, "ry" => g::RIGHT_Y, _ => continue };
                        if (t0..t1).contains(&t) { snap.axes[k] = val.parse().unwrap_or(0); }
                    } else {
                        let at: f32 = when.parse().unwrap_or(f32::MAX);
                        // <button>/<seconds>: a press of that length (jump-buffer taps); default 0.3 s
                        let (what, dur) = match what.split_once('/') { Some((w, d)) => (w, d.parse().unwrap_or(0.3f32)), None => (what, 0.3) };
                        let b = match what { "south" => g::SOUTH, "east" => g::EAST, "west" => g::WEST, "north" => g::NORTH, "start" => g::START, "back" => g::BACK,
                            "up" => g::DPAD_UP, "down" => g::DPAD_DOWN, "left" => g::DPAD_LEFT, "right" => g::DPAD_RIGHT, "lb" => g::LEFT_SHOULDER, "rb" => g::RIGHT_SHOULDER, _ => continue };
                        if (at..at + dur).contains(&t) { snap.buttons[b] = true; }
                    }
                }
            }
            vp.set(&snap);
        }
        if render::sdlwin::with(|w| w.quit()).unwrap_or(true) { break; }
        if render::sdlwin::REPLAY_DONE.load(std::sync::atomic::Ordering::Relaxed) { eprintln!("[replay] recording ended: quitting"); break; }
        // STOP_ON_DIVERGE (parity runner, DM 2026-12-05): a replay that left its recording ends here, never runs on the live clock
        if sim::env_var!("STOP_ON_DIVERGE").is_ok() && render::sdlwin::diverged().is_some() { eprintln!("[replay] diverged: stopping (STOP_ON_DIVERGE)"); break; }
        // STEPHASH_CAP=<n> (parity runner, 2026-12-06): stop once the step hash has recorded step n-1 (the original pass's cap)
        if let Some(cap) = sim::env_var!("STEPHASH_CAP").ok().and_then(|v| v.parse::<u32>().ok()) {
            let cur = sim::stephash_port::CURRENT.load(std::sync::atomic::Ordering::Relaxed);
            if cur != u32::MAX && cur + 1 >= cap { eprintln!("[replay] step cap {cap} reached: stopping (STEPHASH_CAP)"); break; }
        }
        render::loadio::game_prof(started.elapsed().as_secs_f64(), false);   // GAMEPROF (diagnostic)
        // SECS=<n> (2026-11-24): quit after n seconds (scripted A/B runs)
        if sim::env_var!("SECS").ok().and_then(|v| v.parse::<f32>().ok()).map_or(false, |n| started.elapsed().as_secs_f32() >= n) { break; }
        if let Some((sw, sh)) = render::sdlwin::with(|w| w.take_resize()).flatten() {
            // resolution switch (PLAN 7d): the widescreen view follows the window's aspect, as at the start (unless WIDE
            // gives it explicitly)
            if host.io.wide.is_some() && sim::env_var!("WIDE").is_err() && sh > 0 {
                let ow = ((384.0 * sw as f64 / sh as f64).round() as u32).max(512);
                host.io.wide = Some((ow, 384, ow));
                host.gl.base = Some((ow, 384));
                base_wh.set((ow, 384));
                if let Some(c) = ctl_tx.as_ref() { let _ = c.send(Ctl::Base(ow, 384)); let _ = c.send(Ctl::Wide(ow, 384, ow)); }
                eprintln!("[display] {sw}x{sh}: game picture {ow}x384");
            }
            if let Some(r) = host.gl.r.as_mut() { r.resize_surface(sw, sh); let (fw, fh) = fit(sw, sh); r.set_internal_size(fw, fh); }
            host.io.win = Some((sw, sh)); if let Some(c) = ctl_tx.as_ref() { let _ = c.send(Ctl::Surface(sw, sh)); let (fw, fh) = fit(sw, sh); let _ = c.send(Ctl::Size(fw, fh)); }
        }
    }
    if sim::sitehits::armed() && !sim::sitehits::finish() { eprintln!("[sitehits] could not write the report"); }
    if let Some(p) = entries_all.as_ref() { if let Some(m) = sim::gen::ENTRIES.with(|e| e.borrow_mut().take()) {
        let mut v: Vec<_> = m.into_iter().collect(); v.sort();
        let _ = std::fs::write(p, v.iter().map(|(f, n)| format!("{f:08x} {n}\n")).collect::<String>());
        eprintln!("[entriesall] {} functions entered, written to {p}", v.len()); } }
    sim::stephash_port::finish();   // parity runner: flush the per-step hash stream
    render::menuhost::title_menu_write();   // a recording's <pad>.menu with the whole fed-input stream
    if !render::menuhost::title_events_ok() { eprintln!("[replay] FAILED: menu decisions differ from the recording's events; exit code 6"); std::process::exit(6); }
    render::direct::report();
    render::lists::report();
    render::piecelog::finish();   // PIECELOG: its end record
    sim::taint::finish();   // TAINTCHECK: the last step's uses, the files flushed
    let stampwatch_collect_fail = sim::stampwatch::armed() && !sim::stampwatch::finish() && sim::stampwatch::collect();
    if sim::mem::MEM_HOOKS.load(std::sync::atomic::Ordering::Relaxed) { eprintln!("[callseq] CALL_SEQ/CALLS length mismatches: {}", sim::gen::CALLSEQ_MISMATCH.load(std::sync::atomic::Ordering::Relaxed)); }   // DM 2026-12-15: must be 0   // STAMPWATCH: summary file (the runner reads its last line)
    audio_quit.store(true, std::sync::atomic::Ordering::Relaxed);
    let dump = audio_join.and_then(|j| j.join().ok()).unwrap_or_default();
    if let Ok(p) = sim::env_var!("AUDIODUMP") {
        let mut w = Vec::new();
        let n = (dump.len() * 2) as u32;
        w.extend_from_slice(b"RIFF"); w.extend_from_slice(&(36 + n).to_le_bytes()); w.extend_from_slice(b"WAVEfmt ");
        w.extend_from_slice(&16u32.to_le_bytes()); w.extend_from_slice(&1u16.to_le_bytes()); w.extend_from_slice(&2u16.to_le_bytes());
        w.extend_from_slice(&44100u32.to_le_bytes()); w.extend_from_slice(&176400u32.to_le_bytes()); w.extend_from_slice(&4u16.to_le_bytes());
        w.extend_from_slice(&16u16.to_le_bytes()); w.extend_from_slice(b"data"); w.extend_from_slice(&n.to_le_bytes());
        for x in &dump { w.extend_from_slice(&((x.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()); }
        std::fs::write(&p, w).unwrap(); eprintln!("audio dump: {p} ({} s)", dump.len() / 2 / 44100);
    }
    if let (Some(p), Some(v)) = (pad_rec_path.as_ref(), host.io.pad_rec.as_ref()) {
        std::fs::write(p, v).unwrap(); eprintln!("PADREC {p}: {} polls", v.len() / 14);
        if let Some(c) = render::sdlwin::clock_bytes() { std::fs::write(format!("{p}.clk"), &c).unwrap(); eprintln!("clock log {p}.clk: {} bytes", c.len()); }
        if let Some(l) = host.io.pad_lv.as_ref() { std::fs::write(format!("{p}.lv"), l).unwrap(); eprintln!("level sync {p}.lv: {} changes", l.len() / 8); }
    }
    let elapsed = started.elapsed();
    if let Some(j) = snap_join.take() {
        host.gl.sink = None;   // the writer ends with the last message
        let (n, ok) = j.join().unwrap_or((0, false));
        eprintln!("[snaprec] end: {n} snapshots, written {ok}");
        if n == 0 || !ok { close_window(host); std::process::exit(7); }
    }
    if let Some(c) = ctl_tx.as_ref() { let _ = c.send(Ctl::Quit); }
    if let Some(j) = render_join.take() { let _ = j.join(); }
    // "presents": calls that reached the swapchain, either thread (a blocking vsync present is one shown frame); "game
    // swaps": the game's wglSwapBuffers calls, which in the threaded path are snapshot sends, not presents (DM 2026-12-02)
    let pr: [u64; 3] = std::array::from_fn(|i| render::glhost::PRESENTS[i].load(std::sync::atomic::Ordering::Relaxed));
    let secs = elapsed.as_secs_f64().max(1e-9);
    render::loadio::game_prof(started.elapsed().as_secs_f64(), true);
    sim::mem::stack_report();   // STACKLOW (diagnostic)
    if sim::env_var!("MEMREGIONS").is_ok() {   // diagnostic (2026-12-03): the Mem region list at the end of a run
        eprintln!("[memregions] {} regions", mem.regions().len());
        for (i, (b, d)) in mem.regions().iter().enumerate() { eprintln!("[memregions] {i} {b:#010x} +{:#x}", d.len()); }
    }
    eprintln!("main loop iterations: {calls}, presents: {} ({:.1}/s, call avg {:.2} ms, max {:.1} ms), game swaps: {}, elapsed: {:.3}s, game run flag 0x45f2b0 = {}, window quit = {:?}",
        pr[0], pr[0] as f64 / secs, pr[1] as f64 / pr[0].max(1) as f64 / 1e6, pr[2] as f64 / 1e6, host.gl.swaps, secs, mem.u32(0x45f2b0), render::sdlwin::with(|w| w.quit()));
    // a replay that left its recording fails, however the caller reads the log (DM 2026-12-03: the live-clock fallback
    // is for watching only)
    if let Some((step, rec, now)) = render::sdlwin::diverged() {
        eprintln!("[replay] FAILED: left the recording at step {step} (recorded {rec}, read site {now}); exit code 3");
        close_window(host);   // the renderer, then the window, then exit (the order every exit path keeps)
        std::process::exit(3);
    }
    // STAMPWATCH_COLLECT=1: a diagnostic run with unlisted (or no) stamp readers fails at its end (DM 2026-12-15)
    if stampwatch_collect_fail { eprintln!("[stampwatch] collect mode: unlisted readers or no reads; exit code 6"); std::process::exit(6); }
    // the renderer, then the window, then exit (close_window; N150 run3b: exit 0 once the window is dropped first)
    close_window(host);
}

/// the end of every run after the window exists: the renderer (wgpu surface and swapchain) is dropped first, then the window
/// (SDL_DestroyWindow + SDL_Quit) before the process exits. The other order ended quits with SIGSEGV (Vulkan swapchain
/// teardown into the closed Wayland display, 2026-12-01); an early exit without the window teardown hung (the boot -> 0
/// path, 2026-12-01); left to Windows' thread-local teardown it ended DX12 runs with exit code 2170
fn close_window<T>(host: T) {
    drop(host);
    render::sdlwin::uninstall();
}

/// The panic path's teardown order (DM 2026-12-08, the Wayland crash class another port hit): a panicking thread asks the
/// render thread to drop its renderer (the wgpu surface) and waits for it (at most 2 s) before unwinding ends in the process
/// exit, where the window's thread-local (sdlwin WIN) is destroyed. Without this the render thread kept presenting into a
/// window SDL had already destroyed (its control channel only disconnects; try_iter never sees Ctl::Quit).
static PANIC_QUIT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// the render thread holds its renderer (set before the thread is spawned, cleared after it dropped the renderer)
static RENDER_LIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static RENDER_TID: std::sync::OnceLock<std::thread::ThreadId> = std::sync::OnceLock::new();

/// render-thread control messages (two-thread rplay)
enum Ctl { Size(u32, u32), Surface(u32, u32), Base(u32, u32), Wide(u32, u32, u32), Quit }

struct SendHandles(retro_wgpu::present::WindowHandles);
unsafe impl Send for SendHandles {}

/// the render thread (step4/HIRES_HFR.md stage 3): owns the renderer and its own RenderHost; applies the game thread's
/// GL output (textures, plain frames such as logos, menus, loads) and, from each step's snapshot, draws blended
/// frames as fast as vsync allows; a plain frame from the game thread ends the in-between frames until the next snapshot
/// rigid fit (Horn's quaternion method, rotation + translation) of a -> t over point pairs; None below 4 pairs
/// (2026-11-25: per-object fit of unmatched vertices, as BBLIT rebuilds them from the object's matched ones)
/// BBLIT pacer.c bb_pacer_swapped (M4f): the display's vblank period measured from swap returns (the lowest cluster of
/// 16 intervals 2..40 ms, then smoothed by 1/16), and a smoothed vblank grid (phase pulled by 1/8 of the error); a mode
/// change (120 rejected intervals, or 8 grid misses) restarts the capture. Times in seconds.
/// the renderer APIs to try, in order (DM 2026-12-02, GTX 1060 report: Vulkan on Windows is a known limit there):
/// RENDERER=vulkan / dx12 / gl names one (no fallback); otherwise retro-wgpu's order for the platform, Windows DX12,
/// Vulkan, GL, elsewhere Vulkan, GL
fn backend_order(env: Option<&str>, windows: bool) -> Vec<retro_wgpu::Backend> {
    use retro_wgpu::Backend::*;
    if let Some(b) = env.and_then(retro_wgpu::Backend::parse) { return vec![b]; }
    if windows { vec![Dx12, Vulkan, Gl] } else { vec![Vulkan, Gl] }
}
/// the window's renderer on the first API that comes up; the log names it and every failed one before it
unsafe fn open_renderer(handles: retro_wgpu::present::WindowHandles, w: u32, h: u32, vsync: bool) -> retro_gl11::render::GlRenderer {
    let mut errs = Vec::new();
    for b in backend_order(sim::env_var!("RENDERER").ok(), cfg!(windows)) {
        match unsafe { retro_gl11::render::GlRenderer::new_window(b, handles, w, h, vsync) } {
            Ok(mut r) => if let Err(e) = render::glhost::takes_pictures(&mut r) { errs.push(format!("{b:?}: {e}")); } else { eprintln!("[renderer] {b:?}{}", if errs.is_empty() { String::new() } else { format!(" (fallback; failed: {})", errs.join("; ")) }); return r; }
            Err(e) => errs.push(format!("{b:?}: {e}")),
        }
    }
    panic!("renderer: no graphics API came up ({})", errs.join("; "));
}
/// BBLIT P27's per-second stage times: (sum, max, count) for prep, upload, draw, present
struct P27S { t: std::time::Instant, frames: u32, s: [(f32, f32, u32); 4] }
impl Default for P27S { fn default() -> Self { P27S { t: std::time::Instant::now(), frames: 0, s: [(0.0, 0.0, 0); 4] } } }
impl P27S { fn add(&mut self, k: usize, v: f32) { let e = &mut self.s[k]; e.0 += v; e.1 = e.1.max(v); e.2 += 1; } }
thread_local! { static P27: std::cell::RefCell<P27S> = std::cell::RefCell::new(P27S::default()); }
#[derive(Default)]
struct VbGrid { prev: f64, period: f64, grid: f64, cap: Vec<f64>, rej: u32, miss: u32, /** BBLIT vb_missed: frames shown a vblank late since the last log */ missed: u32 }
impl VbGrid {
    fn swapped(&mut self, t: f64) {
        let dt = t - self.prev; self.prev = t;
        if self.period <= 0.0 {
            if !(0.002..=0.040).contains(&dt) { return; }
            self.cap.push(dt);
            if self.cap.len() < 16 { return; }
            let mn = self.cap.iter().cloned().fold(f64::MAX, f64::min);
            let low: Vec<f64> = self.cap.iter().cloned().filter(|&d| d <= mn * 23.0 / 20.0).collect();
            self.cap.clear();
            if low.len() < 6 { return; }
            self.period = low.iter().sum::<f64>() / low.len() as f64; self.grid = 0.0; self.rej = 0;
            if sim::env_var!("RTLOG").is_ok() { eprintln!("[vb] period {:.3} ms", self.period * 1000.0); }
            return;
        }
        // BBLIT M4g: a frame shown a vblank late (pacer.c 67)
        if dt > self.period * 23.0 / 20.0 && dt < self.period * 4.0 { self.missed += 1; }
        if dt < self.period / 2.0 || dt > self.period * 8.0 / 5.0 {
            self.rej += 1;
            if self.rej >= 120 { let missed = self.missed; *self = VbGrid { prev: t, missed, ..Default::default() }; }
            return;
        }
        self.rej = 0;
        self.period += (dt - self.period) / 16.0;
        let p = self.period;
        if self.grid <= 0.0 { self.grid = t; return; }
        let n = ((t - self.grid) / p + 0.5).floor(); let e = t - (self.grid + n * p);
        if e.abs() < p / 4.0 { self.grid += n * p + e / 8.0; self.miss = 0; }
        else { self.miss += 1; if self.miss >= 8 { self.grid = t; self.miss = 0; } }
    }
    /// the next vblank of the grid after t + 1 ms (BBLIT: disp = grid + (floor(x / P) + 1) P), or t without a grid
    fn display_time(&self, t: f64) -> f64 {
        if self.period <= 0.0 || self.grid <= 0.0 { return t; }
        let x = t + 0.001 - self.grid;
        if x <= -self.period || x >= 8.0 * self.period { return t; }
        self.grid + ((x / self.period).floor() + 1.0) * self.period
    }
}


thread_local! { static WORK: std::cell::RefCell<Vec<(f32, f32)>> = const { std::cell::RefCell::new(Vec::new()) }; }
// RTLOG: per frame the ms of the position step (blend) and of the GL replay (state machine, vertex build, GPU submit)
thread_local! { static SPLIT: std::cell::RefCell<Vec<(f32, f32)>> = const { std::cell::RefCell::new(Vec::new()) }; }
/// BBLIT bb_pacer_init (pacer.c): the frame rate from remaster.ini fps (port.cfg fps -> FPS): >0 that rate, 0 the display's
/// rate; outside 30..500 60; <0 the display's rate rounded down to a multiple of 30 (plan item 11, advisor 2026-11-27)
/// BBLIT pacer sleep_until: sleep to 0.5 ms before the target when more than 0.5 ms remain, then spin
fn pace_until(t: std::time::Instant) {
    let now = std::time::Instant::now();
    if t > now { let remain = t - now; if remain > std::time::Duration::from_micros(500) { std::thread::sleep(remain - std::time::Duration::from_micros(500)); } }
    while std::time::Instant::now() < t { std::hint::spin_loop(); }
}
// whole Hz as BBLIT (pacer.c, dmDisplayFrequency). Measured 2026-11-30 (review C1, advisor: measure first): 320 Hz display,
// vsync, B07, 60 s: FPS=319 showed 319 frames/s and FPS=320 320 frames/s, 0 missed vblanks in both; kept.
fn pacer_hz(fps: i32, display: i32) -> i32 {
    let mut hz = if fps > 0 { fps } else { 0 };
    if hz <= 0 { hz = display; }
    if !(30..=500).contains(&hz) { hz = 60; }
    if fps < 0 { hz = hz / 30 * 30; }
    hz
}
fn render_thread(h: SendHandles, w: u32, hh: u32, slots: String, wide: Option<(u32, u32, u32)>,
                 grx: std::sync::mpsc::Receiver<render::glhost::GlOut>,
                 crx: std::sync::mpsc::Receiver<Ctl>, display: i32) {
    let _ = RENDER_TID.set(std::thread::current().id());
    // frame rate (port.cfg fps / vsync -> FPS / VSYNC; the pause menu's Frame rate row changes them live via RATE_REQ)
    let fps0: i32 = sim::env_var!("FPS").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(0);
    let mut vsync = sim::env_var!("VSYNC").as_deref() != Ok("0") && sim::env_var!("NOVSYNC").is_err();
    let mut r = unsafe { open_renderer(h.0, w, hh, vsync) };
    render::sdlwin::VSYNC_WANT.store(vsync, std::sync::atomic::Ordering::Relaxed);   // glhost applies it while the window is in front
    render::bbframe::apply_aa(&mut r);
    // plan item 11: BBLIT presents with one queued frame. FRAMELAT=<n> / NOVSYNC=1 (diagnostics, N150 Vulkan at ~30/s)
    r.set_frame_latency(sim::env_var!("FRAMELAT").ok().and_then(|v| v.parse().ok()).unwrap_or(1));
    render::bigcores::pin("render thread");   // BBLIT big_cores (plan item 16)
    let mut gl = GlHost::new(&slots, Some(r)); gl.capture = false;
    let hs = Rc::new(RefCell::new(HostStep { step: 0, ticks: 0, music: None, load: None, voices: None }));
    let mut host = RenderHost { inner: Host { pad: vec![], log: BTreeMap::new(), hs }, gl, sim: Rc::new(Sim {}), menus: render::renderhost::own_menus(),
        io: render::loadio::LoadIo::new(std::path::PathBuf::from("."), render::loadio::HEAP_BASE, render::loadio::HEAP_SIZE) };
    host.io.wide = wide;
    host.io.win = Some((w, hh));
    let rt0 = render::glhost::t0();   // HFRLOG2 time base; shared with the game thread (snapshot publish times)
    // deterministic benchmark (2026-11-26: the input replays desync, so A/B runs measured different scenes):
    // BBSNAPREC=<file> records the render thread's textures and step snapshots with their arrival times; BBBENCH=<file>
    // plays such a recording on the same clock instead of the game's messages (which are dropped), then prints the frame
    // statistics and quits. Every run draws the same frames.
    let mut snaprec = sim::env_var!("BBSNAPREC").ok().and_then(|p| render::bbrec::Writer::create(&p).ok());
    // BBSTEPLOCK=1 (A/B still set, BBLIT path, perf04 2026-12-17): step-locked test mode: messages are taken up to the next
    // snapshot, that snapshot is prepared and drawn exactly once at alpha 1 (no interpolation), the haze smoothing advances one
    // tick per frame (haze::FIXED_DT). BBSHOT=<dir>:<build>,<build>... | all: those snapshots' frames read back as
    // <dir>/bb_<build>.rgba (+ .txt "w h"). The offline player (examples/rbbplay) runs the same code in the same mode.
    let steplock = sim::env_var!("BBSTEPLOCK").as_deref() == Ok("1");
    if steplock { render::haze::FIXED_DT.store(true, std::sync::atomic::Ordering::Relaxed); }
    let bbshot: Option<(String, Option<Vec<u32>>)> = sim::env_var!("BBSHOT").ok().and_then(|v| { let (d, l) = v.split_once(':')?;
        Some((d.to_string(), if l == "all" { None } else { Some(l.split(',').filter_map(|x| x.parse().ok()).collect()) })) });
    let mut pending: std::collections::VecDeque<render::glhost::GlOut> = std::collections::VecDeque::new();
    let mut bbshot_done: std::collections::HashSet<u32> = std::collections::HashSet::new();   // BBSHOT: the first frame of each build only
    let mut bench: Option<(Vec<render::bbrec::Msg>, usize)> = sim::env_var!("BBBENCH").ok().map(|p| (render::bbrec::read_all(&p).expect("BBBENCH file"), 0));
    let bench_t0 = bench.as_ref().and_then(|b| b.0.iter().find_map(|m| if let render::bbrec::Msg::Rec { t, .. } = m { Some(*t) } else { None })).unwrap_or(0.0);
    let bench_start = rt0.elapsed().as_secs_f64();
    let bench_t1 = bench.as_ref().and_then(|b| b.0.iter().rev().find_map(|m| if let render::bbrec::Msg::Rec { t, .. } = m { Some(*t) } else { None })).unwrap_or(0.0);
    let (mut bench_frames, mut bench_slow, mut bench_last, mut bench_max): (u64, u64, Option<std::time::Instant>, f32) = (0, 0, None, 0.0);
    let fade_s = sim::env_var!("FADEIN").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(-1.0);   // < 0: BBLIT's fade-in (render/src/fadein.rs) instead   // as the game thread
    if fade_s > 0.0 { host.io.fade = Some(render::loadio::Fade { secs: fade_s, ..Default::default() }); }
    let mut nframes = 0u32;
    // HFR2: the newest recorded step (calls, camera, base size, 3D x scale), when it arrived, and the previous step's keyed
    // vertex positions and camera
    let mut rec_cur: Option<([i32; 6], Option<(u32, u32)>, f32, Option<[u32; 8]>)> = None;   // the newest step: camera, base, x scale, camera words
    let mut vbg = VbGrid::default();
    // a plain frame (the game's own: logos, loading pictures) newer than the last snapshot: BBLIT frames wait for the next
    // snapshot (BBLIT pacer.c: in-between frames only while a suppressed swap is pending)
    let mut plain_newer = false;
    let mut rec_t = std::time::Instant::now();
    // T2: the last shown frame's (build, alpha)
    let mut shown_last: Option<(u32, f32)> = None;
    // BBLIT pacer.c m4_loop (audit D13/D14): the tick grid (tk_*) and the pair's publication times, builds and level_gen
    let (mut tk_build, mut tk_t, mut tk_prev_build, mut tk_prev_t) = (0u32, 0f64, 0u32, 0f64);
    let mut pair_a: Option<(f64, u32, u32)> = None;   // (publication time, build, level_gen) of the previous step
    let mut pair_b: Option<(f64, u32, u32)> = None;
    // BBLIT's GPU path on its own snapshots: the pair (A, B), its blend state, list state, fade-in, half-step state and
    // the uploaded buffers
    let (mut bs_a, mut bs_b): (Option<Box<render::bbsnap::Snapshot>>, Option<Box<render::bbsnap::Snapshot>>) = (None, None);
    let mut bb_pair = render::bblend::Blend::new();
    let mut bb_lists = render::bbgpu::Lists::new();
    let mut bb_fadein = render::bbgpu::FadeIn::default();
    let mut bb_half = render::bblend::HalfRate::default();
    let mut bb_spin = render::spin::SpinHide::default();
    let mut bb_up = render::bbgpu::Upload::default();
    let mut bb_draw = render::bbdraw::BbDraw::default();
    let bb_cfg = render::bbgpu::BbCfg::default();
    let mut bb_haze = render::haze::HazeTop::default();
    let mut rec_hz = (0u32, 0i32, 0u32);
    let (mut stat, mut stat_t) = ((0u32, 0u32, 0u32), std::time::Instant::now());
    let (mut last_draw, mut gaps): (Option<std::time::Instant>, Vec<f32>) = (None, Vec::new());   // RTDUMP=<path>: the 2000th in-between frame as raw RGBA (test aid)
    // the pacer period; None = Unlimited (fps 0 without vsync: no pacer, decided 2026-11-27, beyond BBLIT's 500 cap)
    let rate = |fps: i32, vsync: bool| -> Option<std::time::Duration> {
        if fps == 0 && !vsync { None } else { Some(std::time::Duration::from_secs_f64(1.0 / pacer_hz(fps, display) as f64)) } };
    let mut period = rate(fps0, vsync);
    eprintln!("[pacer] {} vsync {vsync}", period.map_or("unlimited".to_string(), |p| format!("{:.0} Hz", 1.0 / p.as_secs_f64())));
    loop {
        // RATESEQ=<s>:<fps>:<vsync>,... (test aid 2026-11-27): posts Frame rate changes at those seconds, as the menu does
        if let Ok(seq) = sim::env_var!("RATESEQ") {
            thread_local! { static DONE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }
            let t = rt0.elapsed().as_secs_f64();
            let items: Vec<(f64, i32, bool)> = seq.split(',').filter_map(|it| { let p: Vec<&str> = it.split(':').collect(); if p.len() != 3 { return None; } Some((p[0].parse().ok()?, p[1].parse().ok()?, p[2] != "0")) }).collect();
            let k = DONE.with(|d| d.get());
            if k < items.len() && t >= items[k].0 { *render::settings::RATE_REQ.lock().unwrap() = Some((items[k].1, items[k].2)); DONE.with(|d| d.set(k + 1)); }
        }
        // a Frame rate change from the pause menu: present mode, pacer period, and the vblank grid starts over (advisor)
        if let Some((f, v)) = render::settings::RATE_REQ.lock().unwrap().take() {
            vsync = v; period = rate(f, v); vbg = VbGrid::default();
            render::sdlwin::VSYNC_WANT.store(v, std::sync::atomic::Ordering::Relaxed);   // applied at the next present (present_splash)
            eprintln!("[pacer] {} vsync {vsync}", period.map_or("unlimited".to_string(), |p| format!("{:.0} Hz", 1.0 / p.as_secs_f64())));
        }
        let frame_t0 = std::time::Instant::now();   // BBLIT pacer: t0 at the top of the frame
        let mut quit = false;
        for c in crx.try_iter() {
            match c {
                Ctl::Size(a, b) => { if let Some(r) = host.gl.r.as_mut() { r.set_internal_size(a, b); } }
                Ctl::Wide(a, b, c) => { host.io.wide = Some((a, b, c)); }
                Ctl::Surface(a, b) => { host.io.win = Some((a, b)); if let Some(r) = host.gl.r.as_mut() { r.resize_surface(a, b); } }
                Ctl::Base(a, b) => host.gl.base = Some((a, b)),
                Ctl::Quit => quit = true,
            }
        }
        if quit || PANIC_QUIT.load(std::sync::atomic::Ordering::SeqCst) { break; }
        // textures in order; of the plain frames only the newest (the boot's progress bar sends thousands)
        let mut plain = false;
        let mut latest = None;
        let incoming: Vec<render::glhost::GlOut> = if let Some((msgs, k)) = bench.as_mut() {
            for _ in grx.try_iter() {}
            let now = rt0.elapsed().as_secs_f64() - bench_start + bench_t0;
            let mut v = Vec::new();
            while *k < msgs.len() {
                let due = match &msgs[*k] { render::bbrec::Msg::Rec { t, .. } => *t <= now, _ => true };
                if !due { break; }
                let m = std::mem::replace(&mut msgs[*k], render::bbrec::Msg::Del(0));
                *k += 1;
                v.push(match m {
                    render::bbrec::Msg::Tex { name, w, h, rgba } => render::glhost::GlOut::Tex { name, w, h, rgba },
                    render::bbrec::Msg::Del(n) => render::glhost::GlOut::Del(n),
                    render::bbrec::Msg::Rec { t, cam, base, xs, cam8, hz, build, mut snap, .. } => { if let Some(sn) = snap.as_mut() { sn.t = t - bench_t0 + bench_start; } render::glhost::GlOut::Rec { cam, base, xs, cam8, hz, build, snap } },
                });
            }
            if *k >= msgs.len() && now > bench_t1 + 1.0 {
                eprintln!("[bench] frames {bench_frames} over 3.6 ms {bench_slow} ({:.2} %) worst {bench_max:.1} ms", 100.0 * bench_slow as f64 / bench_frames.max(1) as f64);
                break;
            }
            v
        } else if steplock {
            // up to and including the next message with a snapshot (one frame per snapshot)
            pending.extend(grx.try_iter());
            let mut v = Vec::new();
            while let Some(m) = pending.pop_front() {
                let snap = matches!(&m, render::glhost::GlOut::Rec { snap: Some(_), .. });
                v.push(m);
                if snap { break; }
            }
            v
        } else { grx.try_iter().collect() };
        let mut new_snap = false;
        for o in incoming {
            // STEPLOG=1 (diagnostics): game steps that arrive over 100 ms after the previous one (freezes)
            if let render::glhost::GlOut::Rec { build, .. } = &o { if sim::env_var!("STEPLOG").is_ok() {
                thread_local! { static LS: std::cell::Cell<Option<(std::time::Instant, u32)>> = const { std::cell::Cell::new(None) }; }
                let now = std::time::Instant::now();
                if let Some((l, lb)) = LS.with(|c| c.replace(Some((now, *build)))) { let g = now.duration_since(l).as_secs_f32() * 1000.0;
                    if g > 100.0 { eprintln!("[step] t {:.2}s gap {g:.0} ms builds {lb} -> {build}", rt0.elapsed().as_secs_f32()); } }
            } }
            // STEPSTAT=1 (diagnostics): every 10 s the spread of the step intervals the render thread sees (30 Hz = 33.3 ms)
            if let render::glhost::GlOut::Rec { .. } = &o { if sim::env_var!("STEPSTAT").is_ok() {
                thread_local! { static ST: std::cell::RefCell<(Option<std::time::Instant>, Vec<f32>, Option<std::time::Instant>)> = const { std::cell::RefCell::new((None, Vec::new(), None)) }; }
                ST.with(|st| { let mut st = st.borrow_mut(); let now = std::time::Instant::now();
                    if let Some(l) = st.0 { let g = now.duration_since(l).as_secs_f32() * 1000.0; st.1.push(g); }
                    st.0 = Some(now); if st.2.is_none() { st.2 = Some(now); }
                    if now.duration_since(st.2.unwrap()).as_secs() >= 10 && !st.1.is_empty() {
                        let mut v = std::mem::take(&mut st.1); v.sort_by(|a, b| a.partial_cmp(b).unwrap());
                        let q = |f: f32| v[((v.len() - 1) as f32 * f) as usize];
                        let off = v.iter().filter(|&&g| (g - 33.33).abs() > 4.0).count();
                        eprintln!("[stepstat] t {:.0}s n {} p1 {:.1} p10 {:.1} p50 {:.1} p90 {:.1} p99 {:.1} max {:.1} ms; over 4 ms off 33.3: {off}", rt0.elapsed().as_secs_f32(), v.len(), q(0.01), q(0.1), q(0.5), q(0.9), q(0.99), q(1.0));
                        st.2 = Some(now); }
                });
            } }
            if let Some(w) = snaprec.as_mut() {
                let t = rt0.elapsed().as_secs_f64();
                let m = match &o {
                    render::glhost::GlOut::Tex { name, w: tw, h, rgba } => Some(render::bbrec::Msg::Tex { name: *name, w: *tw, h: *h, rgba: rgba.clone() }),
                    render::glhost::GlOut::Del(n) => Some(render::bbrec::Msg::Del(*n)),
                    render::glhost::GlOut::Rec { cam, base, xs, cam8, hz, build, snap } if snap.is_some() =>
                        Some(render::bbrec::Msg::Rec { t, cam: *cam, base: *base, xs: *xs, cam8: *cam8, hz: *hz, build: *build, title: Vec::new(), snap: snap.clone() }),
                    _ => None,
                };
                if let Some(m) = m { let _ = w.put(&m); let _ = w.flush(); }
            }
            match o {
                render::glhost::GlOut::Frame { .. } => latest = Some(o),
                render::glhost::GlOut::Rec { cam, base, xs, cam8, hz, build, snap, .. } => {
                    let snap_t = snap.as_ref().map(|s| s.t).filter(|&t| t > 0.0);
                    if let Some(s) = snap.as_ref() { if sim::env_var!("BBSNAPLOG").is_ok() { eprintln!("[bbsnap] verts {} prims {} states {} overflow {}", s.verts.len(), s.prims.len(), s.states.len(), s.overflow); } }
                    // BBLIT prepare_pair + gpu_upload, once per step
                    if snap.is_some() { new_snap = true; }
                    if let Some(sn) = snap { plain_newer = false; let t0 = std::time::Instant::now(); bs_a = bs_b.take(); bs_b = Some(sn); let pu = render::bbframe::bb_prepare(&bs_a, bs_b.as_deref_mut().unwrap(), &mut bb_pair, &mut bb_lists, &mut bb_fadein, &mut bb_half, &mut bb_spin, &mut bb_up, &bb_cfg, &mut host.gl, &mut bb_draw); P27.with(|p| { let mut p = p.borrow_mut(); p.add(0, pu.0); p.add(1, pu.1); }); if sim::env_var!("PREPLOG").is_ok() { let ms = t0.elapsed().as_secs_f32() * 1000.0; if ms > 1.0 { eprintln!("[prep] {ms:.2} ms verts {}", bs_b.as_ref().map_or(0, |b| b.verts.len())); } } }
                    rec_hz = hz;
                    host.gl.splash_done = true;
                    rec_cur = Some((cam, base, xs, cam8)); rec_t = std::time::Instant::now();
                    // BBLIT m4_loop's tick grid: on a new build the grid follows the publication by 1/16 of the error,
                    // re-synced when the build gap is over 3 or the error over a third of a tick
                    // BBLIT: the step's publish time (game thread), not this thread's receive time
                    let now = snap_t.unwrap_or_else(|| rt0.elapsed().as_secs_f64());
                    pair_a = pair_b; pair_b = Some((now, build, hz.2));
                    if build != tk_build {
                        let tick = 1.0 / 30.0;
                        let gap = build.wrapping_sub(tk_build);
                        let pred = tk_t + gap as f64 * tick;
                        tk_prev_build = tk_build; tk_prev_t = tk_t;
                        tk_t = if tk_build != 0 && gap <= 3 && (now - pred).abs() < tick / 3.0 { pred + (now - pred) / 16.0 } else { now };
                        tk_build = build;
                    }
                }
                o => host.gl.apply(o),
            }
        }
        // BBLIT render_common: nothing is drawn without a snapshot, or with an empty or overflowed one (plan item 12)
        // the background pause (finding 12): the game presents nothing while paused, the render thread neither
        if let (Some((_cam, base, xs, _cam8)), true) = (rec_cur.as_ref(), !plain_newer && (!steplock || new_snap) && !render::sdlwin::bg_paused() && bs_b.as_deref().is_some_and(|b| !b.prims.is_empty() && !b.overflow) && host.gl.r.is_some()) {
            let work_t0 = std::time::Instant::now();   // RTLOG: the CPU time of this frame's blend + draw (2026-11-25)
            // blend factor: time since the newest step x 30 (one step of latency); a camera cut (position or target jump
            // over 1500 units) or no previous step = the newest step as it is
            // BBLIT pacer.c M4f (alpha_vb): the blend factor for the frame's display time, the next vblank of the smoothed
            // grid after now + 1 ms, not the start of rendering; up to ALPHA_MAX 1.3 (extrapolation past the tick)
            let tnow = rt0.elapsed().as_secs_f64();
            let tdisp = vbg.display_time(tnow);
            let amax = 1.3;
            // BBLIT m4_loop: no pair (A = NULL, B shown as is) across a level load or when the steps are over 3 ticks or
            // under a quarter tick apart; alpha = (t - tb) / (tb - ta) on the tick grid (alpha_vb)
            let tick = 1.0 / 30.0;
            let pair_ok = match (pair_a, pair_b) { (Some(a), Some(b)) => a.2 == b.2 && b.0 - a.0 <= 3.0 * tick && b.0 - a.0 >= 0.25 * tick, _ => false };
            let mut alpha = if !pair_ok { 1.0 }
                else {
                    let (a, b) = (pair_a.unwrap(), pair_b.unwrap());
                    let (tb, ta) = (tk_t, if a.1 == tk_prev_build { tk_prev_t } else { tk_t - (b.0 - a.0) });
                    (((tdisp - tb) / (tb - ta)).clamp(0.0, amax)) as f32
                };
            // T2 (advisor-approved deviation 2026-11-26, plan item 10): the shown game time (build - 1 + alpha) never goes
            // back across a pair change: the new pair's alpha is at least the last shown alpha minus the build gap (BBLIT
            // cannot step back because it presents nothing while its logic runs; our frames run on during it)
            // T2 completion (advisor 2026-11-27): the floor also holds within the same build until the natural alpha catches
            // up (the frame after a lifted one fell back), and resets when there is no pair
            if let (Some(b), true) = (bs_b.as_deref(), pair_ok) {
                if let Some((lb, la)) = shown_last {
                    if b.build != lb { let floor = (la - b.build.wrapping_sub(lb) as f32).max(0.0); if alpha < floor { alpha = floor.min(amax as f32); } }
                    else if alpha < la { alpha = la; }
                }
                shown_last = Some((b.build, alpha));
            } else if !pair_ok { shown_last = None; }
            if steplock { alpha = 1.0; }   // BBSTEPLOCK: snapshot B as it is (no interpolation)
            host.gl.base = *base; host.gl.state.xscale3d = *xs;
            let blend_ms = work_t0.elapsed().as_secs_f32() * 1000.0;
            {
                // BBLIT's frame: its passes into the frame being recorded, then the present
                let b = bs_b.as_deref().unwrap();
                let (ft0, ft1, ft2) = render::bbframe::draw_frame(&mut host.gl, bs_a.as_deref(), b, alpha, rec_hz.0, &mut bb_haze, &mut bb_draw, &bb_up, &bb_cfg);
                // FRAMESHOT=<dir>:<s>,<s>... (test aid 2026-11-27): the game's own frame (menu overlay included) read back at
                // those seconds as <dir>/frame_<s>.rgba + .txt (w h), independent of window focus and screenshot tools
                let shot = sim::env_var!("FRAMESHOT").ok().and_then(|v| { let (d, l) = v.split_once(':')?; let t = rt0.elapsed().as_secs_f64();
                    thread_local! { static DONE: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) }; }
                    l.split(',').find(|x| x.parse::<f64>().is_ok_and(|s| t >= s) && !DONE.with(|dn| dn.borrow().iter().any(|y| y == x))).map(|x| { DONE.with(|dn| dn.borrow_mut().push(x.to_string())); (d.to_string(), x.to_string()) }) });
                let sshot = stepshot_due();
                // BBSHOT in either mode (normal mode: the first frame drawn for that snapshot, at whatever alpha; the tie check)
                let bshot = bbshot.as_ref().filter(|(_, l)| !bbshot_done.contains(&b.build) && l.as_ref().is_none_or(|l| l.contains(&b.build))).map(|(d, _)| (d.clone(), b.build));
                if let Some((_, k)) = bshot.as_ref() { bbshot_done.insert(*k); }
                if shot.is_some() || sshot.is_some() || bshot.is_some() { host.gl.capture = true; }
                host.gl.present_frame(&[], &[]);
                if let Some((d, k)) = bshot { host.gl.capture = false; if let Some((w, h, px)) = host.gl.last_frame.as_ref() { let _ = std::fs::write(format!("{d}/bb_{k:06}.rgba"), px); let _ = std::fs::write(format!("{d}/bb_{k:06}.txt"), format!("{w} {h}\n")); } }
                if let Some((d, k)) = sshot { host.gl.capture = false; if let Some((w, h, px)) = host.gl.last_frame.as_ref() { let _ = std::fs::write(format!("{d}/step_{k:06}.rgba"), px); let _ = std::fs::write(format!("{d}/step_{k:06}.txt"), format!("{w} {h}")); } }
                if let Some((d, x)) = shot { host.gl.capture = false; if let Some((w, h, px)) = host.gl.last_frame.as_ref() { let _ = std::fs::write(format!("{d}/frame_{x}.rgba"), px); let _ = std::fs::write(format!("{d}/frame_{x}.txt"), format!("{w} {h}")); eprintln!("[frameshot] {d}/frame_{x} {w}x{h}"); } }
                if let Some(p) = period { pace_until(frame_t0 + p); }
                // BBLIT P27 (render.c 3805-3868; plan item 3): per second, pair preparation and upload, frame draw and present
                // (us avg/max) and the frames shown a vblank late (LOGSEC=1, as BBLIT's log_sec)
                P27.with(|p| { let mut p = p.borrow_mut(); p.add(2, (ft2 - ft1) * 1000.0); p.add(3, (ft0.elapsed().as_secs_f32() * 1000.0 - ft2) * 1000.0); p.frames += 1;
                    if p.t.elapsed().as_secs_f32() >= 1.0 { if sim::env_var!("LOGSEC").is_ok() {
                        let f = |k: usize| format!("{:.0}/{:.0}", p.s[k].0 / p.s[k].2.max(1) as f32, p.s[k].1);
                        eprintln!("P27 frames {} pairs {}: prep {} upload {} draw {} present {} us avg/max | missed vblank {}", p.frames, p.s[0].2, f(0), f(1), f(2), f(3), vbg.missed); }
                        vbg.missed = 0; *p = P27S::default(); } });
                // ALPHASTAT=1 (diagnostics): the shown game time (pair's build - 1 + alpha) advances by the same amount every
                // frame when the motion is even; every 10 s the spread of its per-frame advance in steps (ideal 30 / refresh)
                if sim::env_var!("ALPHASTAT").is_ok() {
                    thread_local! { static PREVDBG: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) }; }
                    thread_local! { static AS: std::cell::RefCell<(Option<f64>, Vec<f64>, Option<std::time::Instant>, u32)> = const { std::cell::RefCell::new((None, Vec::new(), None, 0)) }; }
                    let gt = b.build as f64 - 1.0 + alpha as f64;
                    AS.with(|st| { let mut st = st.borrow_mut(); let now = std::time::Instant::now();
                        if let Some(l) = st.0 { let d = gt - l; if d.abs() < 2.0 { st.1.push(d); } else { st.3 += 1; }
                            if d < 0.0 { eprintln!("[alphaback] prev [{}] gt {l:.4} d {d:.4} build {} alpha {alpha:.4} pair_ok {pair_ok} shown_last {shown_last:?} tdisp {tdisp:.5} tk_t {tk_t:.5} tk_prev ({tk_prev_build}, {tk_prev_t:.5})", PREVDBG.with(|p| p.borrow().clone()), b.build); } }
                        PREVDBG.with(|p| *p.borrow_mut() = format!("build {} alpha {alpha:.4} pair_ok {pair_ok} shown_last {shown_last:?} tdisp {tdisp:.5} tk_t {tk_t:.5} tk_build {tk_build}", b.build));
                        st.0 = Some(gt); if st.2.is_none() { st.2 = Some(now); }
                        if now.duration_since(st.2.unwrap()).as_secs() >= 10 && !st.1.is_empty() {
                            let mut v = std::mem::take(&mut st.1); v.sort_by(|a, b| a.partial_cmp(b).unwrap());
                            let q = |f: f64| v[((v.len() - 1) as f64 * f) as usize];
                            let back = v.iter().filter(|&&d| d < 0.0).count(); let zero = v.iter().filter(|&&d| d == 0.0).count();
                            eprintln!("[alphastat] n {} advance per frame p1 {:.3} p10 {:.3} p50 {:.3} p90 {:.3} p99 {:.3}; backwards {back} still {zero} jumps {}", v.len(), q(0.01), q(0.1), q(0.5), q(0.9), q(0.99), st.3);
                            st.2 = Some(now); st.3 = 0; }
                    });
                }
                if bench.is_some() {
                    let now = std::time::Instant::now();
                    if let Some(l) = bench_last { let g = now.duration_since(l).as_secs_f32() * 1000.0; bench_frames += 1; if g > 3.6 { bench_slow += 1; } bench_max = bench_max.max(g); }
                    bench_last = Some(now);
                }
                // FRAMELOG=1 (diagnostics): frames whose present-to-present gap passes 5 ms, with the parts (haze readback,
                // + draw recording, + present)
                // FRAMECSV=<path> (diagnostic, player report P1 2026-12-05): one row per BBLIT frame: time since the render
                // thread's start, gap to the previous frame, haze / draw / present ms, the snapshot's level_gen and build,
                // and the wgpu-core events of this frame (render pipelines created, textures created, texture writes, shaders)
                // the level-entry summary (always on, player report P1): the wgpu events of this frame, read and reset here
                let ev: [u32; 4] = std::array::from_fn(|k| WGPU_EV[k].swap(0, std::sync::atomic::Ordering::Relaxed));
                {
                    thread_local! { static LE: std::cell::RefCell<(render::levelentry::LevelEntry, Option<std::time::Instant>, u32)> = std::cell::RefCell::new(Default::default()); }
                    LE.with(|le| { let mut le = le.borrow_mut(); let now = std::time::Instant::now();
                        let gap = le.1.map_or(0.0, |l| now.duration_since(l).as_secs_f64() * 1000.0); le.1 = Some(now);
                        // a gap spanning a background-pause wait is paused time, not a stall
                        let bw = render::renderhost::BG_WAITS.load(std::sync::atomic::Ordering::Relaxed); let gap = if bw != le.2 { le.2 = bw; 0.0 } else { gap };
                        let tp = (render::menudraw::TP_TOTAL.0.load(std::sync::atomic::Ordering::Relaxed), render::menudraw::TP_TOTAL.1.load(std::sync::atomic::Ordering::Relaxed));
                        if let Some(l) = le.0.frame(b.level_gen, render::renderhost::LEVEL_ID.load(std::sync::atomic::Ordering::Relaxed), rt0.elapsed().as_secs_f64(), gap,
                            (ft2 - ft1) as f64, (ft0.elapsed().as_secs_f32() * 1000.0 - ft2) as f64, ev, tp) { eprintln!("{l}"); } });
                }
                if let Ok(p) = sim::env_var!("FRAMECSV") { use std::io::Write;
                    thread_local! { static W: std::cell::RefCell<Option<(std::io::BufWriter<std::fs::File>, Option<std::time::Instant>, u32)>> = const { std::cell::RefCell::new(None) }; }
                    let (lg, bd) = (b.level_gen, b.build);
                    W.with(|w| { let mut w = w.borrow_mut();
                        if w.is_none() { if let Ok(f) = std::fs::File::create(&p) { let mut bw = std::io::BufWriter::new(f); let _ = writeln!(bw, "t,gap_ms,haze_ms,draw_ms,present_ms,level_gen,build,pipelines,textures,tex_writes,shaders"); *w = Some((bw, None, 0)); } }
                        if let Some((bw, last, n)) = w.as_mut() { let now = std::time::Instant::now();
                            let gap = last.map_or(0.0, |l| now.duration_since(l).as_secs_f64() * 1000.0); *last = Some(now);
                            let _ = writeln!(bw, "{:.4},{gap:.3},{ft1:.3},{:.3},{:.3},{lg},{bd},{},{},{},{}", rt0.elapsed().as_secs_f64(), ft2 - ft1, ft0.elapsed().as_secs_f32() * 1000.0 - ft2, ev[0], ev[1], ev[2], ev[3]);
                            *n += 1; if *n % 256 == 0 { let _ = bw.flush(); } } });
                }
                if sim::env_var!("FRAMELOG").is_ok() {
                    thread_local! { static LP: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) }; static T0: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) }; }
                    let now = std::time::Instant::now();
                    let t0 = T0.with(|t| { if t.get().is_none() { t.set(Some(now)); } t.get().unwrap() });
                    if let Some(l) = LP.with(|l| l.replace(Some(now))) { let gap = now.duration_since(l).as_secs_f32() * 1000.0;
                        if gap > 5.0 { eprintln!("[frame] t {:.2}s gap {gap:.1} ms: haze {ft1:.2} draw {:.2} present {:.2} verts {}", now.duration_since(t0).as_secs_f32(), ft2 - ft1, ft0.elapsed().as_secs_f32() * 1000.0 - ft2, b.verts.len()); } }
                }
            }
            // without vsync the swap does not return on a vblank: no grid, the shown time is the frame's own clock (advisor)
            if vsync && render::sdlwin::present_vsync() { vbg.swapped(rt0.elapsed().as_secs_f64()); }   // no vblank grid from a present without vsync (window not in front)
            WORK.with(|w| w.borrow_mut().push((blend_ms, work_t0.elapsed().as_secs_f32() * 1000.0)));
            plain = true;   // drawn this loop
            stat.1 += 1;
        }
        if let Some(f) = latest { plain = true; plain_newer = true; host.io.hfr = None;
            // FRAMESHOT on plain frames too (diagnostic; the same readback as the BBLIT branch)
            let shot = sim::env_var!("FRAMESHOT").ok().and_then(|v| { let (d, l) = v.split_once(':')?; let t = rt0.elapsed().as_secs_f64();
                thread_local! { static DONE: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) }; }
                l.split(',').find(|x| x.parse::<f64>().is_ok_and(|s| t >= s) && !DONE.with(|dn| dn.borrow().iter().any(|y| y == x))).map(|x| { DONE.with(|dn| dn.borrow_mut().push(x.to_string())); (d.to_string(), x.to_string()) }) });
            if shot.is_some() { host.gl.capture = true; }
            host.gl.apply(f);
            if let Some((d, x)) = shot { host.gl.capture = false; if let Some((w, h, px)) = host.gl.last_frame.as_ref() { let _ = std::fs::write(format!("{d}/plain_{x}.rgba"), px); let _ = std::fs::write(format!("{d}/plain_{x}.txt"), format!("{w} {h}")); eprintln!("[frameshot] {d}/plain_{x} {w}x{h}"); } } if sim::env_var!("HFRLOG2").is_ok() { eprintln!("[hfr2] t {:.4} PLAIN frame from the game thread", rt0.elapsed().as_secs_f64()); } }
        if plain { stat.2 += 1; }
        if host.io.hfr.is_some() { stat.1 += 1; }
        if stat_t.elapsed().as_secs() >= 1 && sim::env_var!("RTLOG").is_ok() {
            gaps.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let q = |f: f32| gaps.get(((gaps.len() as f32 - 1.0) * f) as usize).copied().unwrap_or(0.0);
            eprintln!("[rt] snapshots {} blended {} plain {} gap ms p50 {:.2} p90 {:.2} max {:.2}", stat.0, stat.1, stat.2, q(0.5), q(0.9), q(1.0));
            WORK.with(|w| { let mut v = w.borrow_mut(); if !v.is_empty() {
                let mut b: Vec<f32> = v.iter().map(|x| x.0).collect(); let mut t: Vec<f32> = v.iter().map(|x| x.1).collect();
                b.sort_by(|x, y| x.partial_cmp(y).unwrap()); t.sort_by(|x, y| x.partial_cmp(y).unwrap());
                let pq = |a: &Vec<f32>, f: f32| a[((a.len() as f32 - 1.0) * f) as usize];
                eprintln!("[rt] work ms: blend p50 {:.2} p90 {:.2} max {:.2}; blend+draw+present p50 {:.2} p90 {:.2} max {:.2}", pq(&b, 0.5), pq(&b, 0.9), pq(&b, 1.0), pq(&t, 0.5), pq(&t, 0.9), pq(&t, 1.0));
                v.clear(); } });
            SPLIT.with(|w| { let mut v = w.borrow_mut(); if !v.is_empty() {
                let mut a: Vec<f32> = v.iter().map(|x| x.0).collect(); let mut b: Vec<f32> = v.iter().map(|x| x.1).collect();
                a.sort_by(|x, y| x.partial_cmp(y).unwrap()); b.sort_by(|x, y| x.partial_cmp(y).unwrap());
                eprintln!("[rt] split ms: positions p50 {:.2} p90 {:.2}; gl replay p50 {:.2} p90 {:.2}; calls {}", a[a.len() / 2], a[a.len() * 9 / 10], b[b.len() / 2], b[b.len() * 9 / 10], rec_cur.as_ref().map_or(0, |c| c.0.len()));
                v.clear(); } });
            stat = (0, 0, 0); stat_t = std::time::Instant::now(); gaps.clear();
        }
        let dump = sim::env_var!("RTDUMP").ok();
        if dump.is_some() && host.io.hfr.is_some() { nframes += 1; host.gl.capture = nframes == 300; }
        let drew = false;   // (the old HFR=1 in-between draw is gone with the copy pass)
        if drew { let now = std::time::Instant::now(); if let Some(l) = last_draw { gaps.push(now.duration_since(l).as_secs_f32() * 1000.0); } last_draw = Some(now); }
        if !plain && !drew { std::thread::sleep(std::time::Duration::from_millis(1)); }
        if let (Some(p), true) = (dump.as_ref(), nframes == 300) { if let Some((fw, fh, px)) = host.gl.last_frame.take() { let _ = std::fs::write(format!("{p}_{fw}x{fh}.rgba"), &px); eprintln!("RTDUMP {p} {fw}x{fh}"); } host.gl.capture = false; }
    }
    // the renderer (wgpu surface) goes before the window; the main thread's panic path waits for this (PANIC_QUIT)
    drop(host);
    RENDER_LIVE.store(false, std::sync::atomic::Ordering::SeqCst);
}

/// the SDL3 audio output, started (N150 2026-12-01: "audio output did not start" with WASAPI and DirectSound, SDL's
/// reason not logged): the default device at 44100 Hz, else at its own rate, else the same on every other audio driver
/// (not dummy / disk); each failure logs SDL's error, the first also the playback devices. None = the game plays silent
/// (the game thread ignores the closed channel). Local-model draft, review fixes by Claude (mutable output, no unwrap,
/// owned driver names, the first attempt leaves SDL's driver choice alone).
/// the AUDIOLAT probe (diagnostics), attached in start_audio
static AUDIO_PROBE: std::sync::OnceLock<std::sync::Arc<retro_audio::probe::ProbeLog>> = std::sync::OnceLock::new();

fn start_audio() -> Option<(retro_audio::backend::Sdl3Output, retro_audio::engine::Engine)> {
    use retro_audio::backend::{AudioOutput, Sdl3Output};
    use std::ffi::CString;

    let mut devices_logged = false;

    // Try default driver first
    let drivers = [None]
        .into_iter()
        .chain((0..unsafe { sdl3_sys::audio::SDL_GetNumAudioDrivers() })
            .filter_map(|i| {
                let driver = unsafe { sdl3_sys::audio::SDL_GetAudioDriver(i) };
                if driver.is_null() {
                    None
                } else {
                    let driver_str = unsafe { std::ffi::CStr::from_ptr(driver) }.to_string_lossy().into_owned();
                    if driver_str == "dummy" || driver_str == "disk" {
                        None
                    } else {
                        Some(Some(driver_str))
                    }
                }
            }));

    for driver_opt in drivers {
        let driver_name = match &driver_opt {
            Some(name) => {
                let Ok(cname) = CString::new(name.as_str()) else { continue };
                // override: an SDL_AUDIO_DRIVER from the environment would win over a normal hint
                unsafe { sdl3_sys::hints::SDL_SetHintWithPriority(sdl3_sys::hints::SDL_HINT_AUDIO_DRIVER, cname.as_ptr(), sdl3_sys::hints::SDL_HINT_OVERRIDE) };
                name.clone()
            }
            None => "default".to_string(),
        };

        // Try two opening attempts per driver
        for &rate in &[44100u32, 0] {
            let output = match rate {
                0 => Sdl3Output::open_default(),
                _ => Sdl3Output::open_default_at(rate),
            };

            let mut output = match output {
                Ok(output) => output,
                Err(e) => {
                    eprintln!("[audio] open failed (driver {driver_name}): {e}");
                    continue;
                }
            };

            let sample_rate = output.format().sample_rate;
            let (engine, mixer) = retro_audio::engine::Engine::new(
                retro_audio::engine::EngineConfig {
                    sample_rate,
                    ..Default::default()
                }
            );

            // AUDIOLAT=<csv> (diagnostics, 2026-12-02 audio delay): retro-audio's SDL3 probe (per callback: the SDL queue
            // before it, the frames rendered) is written to <csv> at exit
            if sim::env_var!("AUDIOLAT").is_ok() {
                let p = retro_audio::probe::ProbeLog::new(1, 1 << 16);
                output.set_probe(p.clone());
                let _ = AUDIO_PROBE.set(p);
                eprintln!("[audiolat] device period {:?} frames, stream ring {} frames", output.device_frames(), render::dsmix::stream_ring(output.device_frames()));
            }
            match output.start(mixer) {
                Ok(()) => {
                    let current_driver = unsafe {
                        let ptr = sdl3_sys::audio::SDL_GetCurrentAudioDriver();
                        if ptr.is_null() {
                            "unknown".to_string()
                        } else {
                            std::ffi::CStr::from_ptr(ptr).to_string_lossy().into_owned()
                        }
                    };
                    eprintln!("[audio] {current_driver} at {sample_rate} Hz");
                    return Some((output, engine));
                }
                Err(e) => {
                    eprintln!("[audio] start failed (driver {driver_name}, {sample_rate} Hz): {e}");
                    {
                        if !devices_logged {
                            devices_logged = true;
                            let mut count = 0;
                            let devices = unsafe { sdl3_sys::audio::SDL_GetAudioPlaybackDevices(&mut count) };
                            if !devices.is_null() {
                                for i in 0..count {
                                    let id = unsafe { *devices.add(i as usize) };
                                    let name = unsafe {
                                        let ptr = sdl3_sys::audio::SDL_GetAudioDeviceName(id);
                                        if ptr.is_null() {
                                            "unknown".to_string()
                                        } else {
                                            std::ffi::CStr::from_ptr(ptr).to_string_lossy().into_owned()
                                        }
                                    };
                                    eprintln!("[audio] device {}: {name}", id.0);
                                }
                                unsafe { sdl3_sys::stdinc::SDL_free(devices as *mut std::ffi::c_void) };
                            }
                        }
                    }
                    drop(output);
                }
            }
        }
    }

    eprintln!("audio output did not start: the game plays silent");
    unsafe { sdl3_sys::hints::SDL_ResetHint(sdl3_sys::hints::SDL_HINT_AUDIO_DRIVER) };
    None
}

#[cfg(test)]
mod backend_tests {
    use super::backend_order;
    use retro_wgpu::Backend::*;
    #[test]
    fn order_per_platform_and_override() {
        assert_eq!(backend_order(None, true), vec![Dx12, Vulkan, Gl]);
        assert_eq!(backend_order(None, false), vec![Vulkan, Gl]);
        assert_eq!(backend_order(Some("VULKAN"), true), vec![Vulkan]);
        assert_eq!(backend_order(Some("d3d12"), true), vec![Dx12]);
        assert_eq!(backend_order(Some("gl"), false), vec![Gl]);
        // an unknown name: the platform's order, as if unset
        assert_eq!(backend_order(Some("metal"), true), vec![Dx12, Vulkan, Gl]);
    }
}
