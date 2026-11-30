//! The setup screens (spec/ui.md, spec/ui2.md). The local model's draft (layout functions, texts) was rewritten in review
//! (Claude) into one App state: its selection, worker hand-over and button actions were missing.
use crate::art;
use crate::gfx::{FontId, Gfx, GOLD, GREY, LGOLD, NAVY, TEXT, WHITE};

const CLELAND: &[u8] = include_bytes!("../../render/assets/frame/cleland_768x446.rgba");
const CL_W: u32 = 768;
const CL_H: u32 = 446;
/// 9-slice source edges of the frame (render/assets/frame/README.txt; odd spans stretch)
const CL_COLS: [f32; 6] = [0.0, 200.0, 265.0, 503.0, 568.0, 768.0];
const CL_ROWS: [f32; 4] = [0.0, 134.0, 312.0, 446.0];
use crate::setup::*;
use sdl3_sys::everything::*;
use std::ffi::{c_char, c_int, c_void, CStr};
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

pub enum Outcome { Play, Quit }

#[derive(Clone, PartialEq)]
enum Screen { Choose, Copying, Building, Art, Upscale, Model, Downloading, Upscaling, Ready, Error(String) }

#[derive(Clone, Copy, PartialEq)]
enum Act { PickIso, PickFolder, Quit, Keep, Original, Upscale, Skip, Continue, Cancel, Play, Back, Download, PickModel, Later }

/// the file / folder dialog result (the dialog callback may run on another thread)
static PICKED: Mutex<Option<String>> = Mutex::new(None);

unsafe extern "C" fn dialog_cb(_ud: *mut c_void, list: *const *const c_char, _filter: c_int) {
    if list.is_null() || (*list).is_null() { return; }
    let p = CStr::from_ptr(*list).to_string_lossy().into_owned();
    if let Ok(mut g) = PICKED.lock() { *g = Some(p); }
}

const P: (f32, f32, f32, f32) = (70.0, 190.0, 820.0, 380.0);

struct Tex { t: *mut SDL_Texture, w: f32, h: f32 }

struct App<'a> {
    g: Gfx,
    paths: &'a Paths,
    screen: Screen,
    sel: usize,
    bg: Option<Tex>,
    logo: Option<Tex>,
    /// the game's menu frame (Cleland)
    frame: Option<Tex>,
    prog: Shared,
    art_done: Arc<Mutex<Option<usize>>>,
    child: Arc<Mutex<Option<Child>>>,
    cancel: Arc<std::sync::atomic::AtomicBool>,
    t0: std::time::Instant,
    texpack_n: usize,
    upscaler: bool,
    /// the GPU speed test (advisor 2026-11-27: the ETA before the question): None = running
    bench: Arc<Mutex<Option<Result<(f64, f64), String>>>>,
    bench_started: bool,
    /// an earlier upscale run stopped before the end (launcher.cfg upscale=partial)
    partial: bool,
    /// when the current screen began
    screen_t: std::time::Instant,
    frames: u32,
    shot_n: u32,
    auto: u32,
}

impl<'a> App<'a> {
    fn tex(&self, img: &art::Image) -> Option<Tex> { self.g.texture(img).map(|t| Tex { t, w: img.w as f32, h: img.h as f32 }) }

    fn go(&mut self, s: Screen) {
        let name = |s: &Screen| match s { Screen::Error(m) => format!("Error({m})"), Screen::Choose => "Choose".into(), Screen::Copying => "Copying".into(), Screen::Building => "Building".into(), Screen::Art => "Art".into(), Screen::Upscale => "Upscale".into(), Screen::Model => "Model".into(), Screen::Downloading => "Downloading".into(), Screen::Upscaling => "Upscaling".into(), Screen::Ready => "Ready".into() };
        eprintln!("[launcher] {:.1}s screen {} -> {}", self.t0.elapsed().as_secs_f32(), name(&self.screen), name(&s));
        if s == Screen::Upscale {
            self.texpack_n = texpack_count(self.paths);
            self.upscaler = upscaler_binary().is_some() && texdump_binary().is_some();
            self.partial = Cfg::load(&self.paths.cfg).get("upscale") == Some("partial");
            if self.upscaler && !self.bench_started {
                self.bench_started = true;
                let b = self.bench.clone();
                std::thread::spawn(move || { let r = bench_gpu(); eprintln!("[launcher] GPU speed test: {r:?}"); if let Ok(mut g) = b.lock() { *g = Some(r); } });
            }
        }
        self.screen = s;
        self.screen_t = std::time::Instant::now();
        self.sel = 0;
        self.frames = 0;
        self.auto = 0;
    }

    fn load_art(&mut self) {
        let (a, t) = (&self.paths.art, &self.paths.texpack);
        // LOGO[0] holds the whole title logo; the second plaque texture is blank (all texels transparent)
        if let Some(l0) = art::load_texture(a, t, art::LOGO[0], 512, 128) { self.logo = self.tex(&l0); }
        // the frame of the game's title and pause menus (user 2026-11-27: the launcher matches the game; main b28afcf): the
        // public-domain Cleland ornament, render/assets/frame (README.txt for provenance and the release caveat)
        let f = art::Image { w: CL_W, h: CL_H, px: CLELAND.to_vec() };
        self.frame = self.tex(&f);
    }

    fn load_bg_from_game(&mut self) {
        if let Ok(b) = std::fs::read(self.paths.game_root().join("ScrnBgEn.bmp")) {
            if let Ok(img) = art::decode_bmp(&b) { self.bg = self.tex(&img); }
        }
    }

    /// the disc's upscale workload (textures, runs, texels)
    fn workload(&self) -> Option<(usize, f64, f64)> {
        let c = Cfg::load(&self.paths.cfg);
        crate::manifest::DISCS.iter().find(|d| Some(d.name) == c.get("disc")).map(|d| d.up)
    }
    /// Some(Ok(seconds)) for the remaining upscale, Some(Err) without a usable GPU, None while measuring
    fn eta(&self) -> Option<Result<f64, String>> {
        let b = self.bench.lock().ok()?.clone()?;
        Some(b.and_then(|(a, bt)| {
            let (n, runs, tex) = self.workload().ok_or("unknown disc")?;
            let left = if self.partial { (1.0 - self.texpack_n as f64 / n as f64).clamp(0.05, 1.0) } else { 1.0 };
            Ok((a * runs + bt * tex) * left)
        }))
    }

    fn buttons(&self) -> Vec<(&'static str, Act)> {
        match self.screen {
            Screen::Choose => vec![("Disc image…", Act::PickIso), ("Disc folder…", Act::PickFolder), ("Quit", Act::Quit)],
            Screen::Copying | Screen::Building | Screen::Art => vec![],
            Screen::Upscale if self.upscaler && self.partial => match self.eta() {
                None => vec![("Not now", Act::Later)],
                Some(Err(_)) => vec![("Continue", Act::Later)],
                Some(Ok(_)) => vec![("Continue upscaling", Act::Upscale), ("Not now", Act::Later)],
            },
            Screen::Upscale if self.texpack_n > 0 => vec![("Keep", Act::Keep), ("Original", Act::Original)],
            // a long estimate makes Skip the default (advisor 2026-11-27: above 30 minutes)
            Screen::Upscale if self.upscaler => match self.eta() {
                None => vec![("Skip", Act::Skip)],
                Some(Err(_)) => vec![("Continue", Act::Continue)],
                Some(Ok(t)) if t > 1800.0 => vec![("Skip", Act::Skip), ("Upscale", Act::Upscale)],
                Some(Ok(_)) => vec![("Upscale", Act::Upscale), ("Skip", Act::Skip)],
            },
            Screen::Upscale => vec![("Continue", Act::Continue)],
            Screen::Model => vec![("Download", Act::Download), ("Choose file…", Act::PickModel), ("Skip", Act::Skip)],
            Screen::Downloading => vec![],
            Screen::Upscaling => vec![("Cancel", Act::Cancel)],
            Screen::Ready => vec![("Play", Act::Play), ("Quit", Act::Quit)],
            Screen::Error(_) => vec![("Back", Act::Back), ("Quit", Act::Quit)],
        }
    }

    fn button_rect(&self, i: usize, n: usize) -> (f32, f32, f32, f32) {
        let (w, h, gap) = (230.0, 46.0, 24.0);
        let total = n as f32 * w + (n.max(1) - 1) as f32 * gap;
        (480.0 - total / 2.0 + i as f32 * (w + gap), P.1 + P.3 - 95.0, w, h)
    }

    fn heading_body(&self) -> (&'static str, String) {
        match &self.screen {
            Screen::Choose => ("Welcome to reNowhere", "To set up the game, choose the disc image (.iso) of your Bugs Bunny: Lost in Time PC CD, or the folder of the inserted disc. The game's files are copied from it once; nothing is sent anywhere.".into()),
            Screen::Copying => ("Copying the game files", String::new()),
            Screen::Building => ("Building the game", "reNowhere builds its game code from your copy of the game, once: 10 to 30 minutes, tools from their official sites.".into()),
            Screen::Art => ("Preparing the title", "Reading the title art from the game files (a few seconds).".into()),
            Screen::Upscale if self.upscaler && self.partial => ("Sharper textures", match self.eta() {
                None => "An earlier upscaling run stopped part-way. Measuring this computer's graphics card…".into(),
                Some(Err(e)) => format!("Upscaling cannot continue on this computer ({e}). The textures done so far stay in use."),
                Some(Ok(t)) => format!("An earlier upscaling run stopped part-way ({} textures done). The rest takes {} on this computer. The game uses every finished texture already.", self.texpack_n, eta_text(t)),
            }),
            Screen::Upscale if self.texpack_n > 0 => ("Sharper textures", format!("A texture pack is already installed ({} textures). Keep it, or play with the original textures?", self.texpack_n)),
            Screen::Upscale if self.upscaler => ("Sharper textures", match self.eta() {
                None => "Upscale the game's textures 4x on this computer's graphics card? Measuring its speed…".into(),
                Some(Err(e)) => format!("Upscaling needs a graphics card this computer does not offer ({e}). The game runs with its original textures."),
                Some(Ok(t)) if t > 1800.0 => format!("Upscale the game's textures 4x on this computer's graphics card? It would take {} here (about 1 GB of disk space). You can stop at any time and continue later with renowhere --setup; finished textures are used at once, level by level.", eta_text(t)),
                Some(Ok(t)) => format!("Upscale the game's textures 4x on this computer's graphics card? It takes {} here and about 1 GB of disk space. You can also do it later with renowhere --setup.", eta_text(t)),
            }),
            Screen::Upscale => ("Sharper textures", "Upscaling on this computer is not available in this build yet. The game runs with its original textures.".into()),
            Screen::Model => ("Upscaling model", "Upscaling uses the 4x-UltraSharp model by Kim2091 (huggingface.co/Kim2091/UltraSharp), licensed CC BY-NC-SA 4.0: free for non-commercial use with credit to its author. The launcher downloads it once (67 MB) and checks it.".into()),
            Screen::Downloading => ("Downloading the model", String::new()),
            Screen::Upscaling => ("Upscaling textures", String::new()),
            Screen::Ready => ("Ready", "Setup is complete. From now on, starting reNowhere goes straight to the game. Run renowhere --setup to change these choices.".into()),
            Screen::Error(m) => ("Something went wrong", m.clone()),
        }
    }

    fn set_cfg(&self, k: &str, v: &str) {
        let mut c = Cfg::load(&self.paths.cfg);
        c.set(k, v);
        if let Err(e) = c.save(&self.paths.cfg) { eprintln!("[launcher] cannot save {}: {e}", self.paths.cfg.display()); }
    }

    /// a chosen disc image / folder: identify it, show its picture, copy on a worker thread
    fn picked(&mut self, p: String) {
        if self.screen == Screen::Model {
            match import_model(self.paths, Path::new(&p)) { Ok(()) => self.start_upscaler(), Err(e) => self.go(Screen::Error(e)) }
            return;
        }
        if !matches!(self.screen, Screen::Choose | Screen::Error(_)) { return; }
        let src = Source::from_path(Path::new(&p));
        match identify(&src) {
            Err(m) => self.go(Screen::Error(m)),
            Ok(disc) => {
                if let Some(img) = read_source_file(&src, "ScrnBgEn.bmp").and_then(|b| art::decode_bmp(&b).ok()) { self.bg = self.tex(&img); }
                self.prog = Arc::new(Mutex::new(Progress::default()));
                let (paths, prog) = (self.paths.clone(), self.prog.clone());
                std::thread::spawn(move || extract(src, disc, &paths, prog));
                self.go(Screen::Copying);
            }
        }
    }

    /// the upscale job on a worker thread: 1 the game's textures read headless (renowhere-texdump, every level), 2 the
    /// upscaler over them; each phase's "progress d t" lines drive the bar, Progress.file = the phase name
    fn start_upscaler(&mut self) {
        let (Some(dump), Some(up)) = (texdump_binary(), upscaler_binary()) else { self.go(Screen::Error("The texture tools are missing next to the launcher.".into())); return };
        self.prog = Arc::new(Mutex::new(Progress::default()));
        self.cancel.store(false, std::sync::atomic::Ordering::Relaxed);
        let (paths, prog, slot, cancel) = (self.paths.clone(), self.prog.clone(), self.child.clone(), self.cancel.clone());
        std::thread::spawn(move || {
            let tex = paths.root.join("texdump");
            let mut d = Command::new(dump);
            d.arg("--all").arg(&paths.game_bin).arg(&tex).arg("4").current_dir(&paths.work);
            let mut u = Command::new(up);
            u.arg(&tex).arg(&paths.texpack).arg(model_path(&paths));
            for (label, mut c) in [("Reading the textures", d), ("Upscaling", u)] {
                let label: &str = label;
                // exit code 3 of the upscaler: no suitable GPU (software renderer / none)
                if let Ok(mut g) = prog.lock() { g.file = label.into(); g.done = 0; g.total = 0; }
                let r = (|| -> Result<(), String> {
                    let mut ch = c.stdout(Stdio::piped()).spawn().map_err(|e| format!("{label}: the program did not start ({e})"))?;
                    let out = ch.stdout.take();
                    if let Ok(mut s) = slot.lock() { *s = Some(ch); }
                    if let Some(out) = out {
                        let t0 = std::time::Instant::now();
                        let mut levels = String::new();
                        for line in BufReader::new(out).lines().map_while(Result::ok) {
                            match line.split_whitespace().collect::<Vec<_>>()[..] {
                                ["level", d, t] => levels = format!(", levels done {d} of {t}"),
                                ["progress", d, t] => if let (Ok(d), Ok(t), Ok(mut g)) = (d.parse::<u64>(), t.parse::<u64>(), prog.lock()) {
                                    g.done = d; g.total = t;
                                    // remaining time from the measured throughput of this phase
                                    let left = if d > 0 && t > d { let s = t0.elapsed().as_secs_f64() / d as f64 * (t - d) as f64; if s > 120.0 { format!(", about {} min left", (s / 60.0).round()) } else { ", about a minute left".into() } } else { String::new() };
                                    g.file = format!("{label}{levels}{left}");
                                },
                                _ => {}
                            }
                        }
                    }
                    let ch = slot.lock().ok().and_then(|mut s| s.take());
                    let st = ch.map(|mut c| c.wait()).transpose().map_err(|e| e.to_string())?;
                    if cancel.load(std::sync::atomic::Ordering::Relaxed) { return Err("cancelled".into()); }
                    match st { Some(st) if st.success() => Ok(()), Some(st) if st.code() == Some(3) => Err("This computer has no graphics card the upscaler can use. Skip to play with the original textures.".into()), Some(st) => Err(format!("{label} stopped (exit code {}).", st.code().unwrap_or(-1))), None => Err("cancelled".into()) }
                })();
                if let Err(e) = r { if let Ok(mut g) = prog.lock() { g.error = Some(e); g.finished = true; } return; }
            }
            if let Ok(mut g) = prog.lock() { g.finished = true; }
        });
        self.go(Screen::Upscaling);
    }

    fn cancel_job(&mut self) {
        self.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        // the texture reader stops its level processes itself on this file (killing only it would orphan them)
        let tex = self.paths.root.join("texdump");
        if tex.is_dir() && std::fs::write(tex.join("CANCEL"), b"").is_ok() {
            for _ in 0..30 {
                if self.child.lock().ok().and_then(|mut s| s.as_mut().map(|c| matches!(c.try_wait(), Ok(Some(_))))).unwrap_or(true) { break; }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
        if let Some(mut c) = self.child.lock().ok().and_then(|mut s| s.take()) { let _ = c.kill(); let _ = c.wait(); }
    }

    /// returns Some(outcome) when the window should close
    fn activate(&mut self, a: Act) -> Option<Outcome> {
        match a {
            Act::PickIso => unsafe {
                let f = [SDL_DialogFileFilter { name: c"Disc image".as_ptr(), pattern: c"iso".as_ptr() }];
                SDL_ShowOpenFileDialog(Some(dialog_cb), std::ptr::null_mut(), self.g.win, f.as_ptr(), 1, std::ptr::null(), false);
            },
            Act::PickFolder => unsafe { SDL_ShowOpenFolderDialog(Some(dialog_cb), std::ptr::null_mut(), self.g.win, std::ptr::null(), false); },
            Act::Quit => {
                if self.screen == Screen::Ready { self.set_cfg("setup", "done"); crate::desktop::install(); }
                return Some(Outcome::Quit);
            }
            Act::Keep => { self.set_cfg("upscale", "kept"); self.go(Screen::Ready); }
            Act::Original => {
                let off = self.paths.texpack.with_extension("off");
                if let Err(e) = std::fs::rename(&self.paths.texpack, &off) { self.go(Screen::Error(format!("Cannot rename the texture pack: {e}"))); return None; }
                self.set_cfg("upscale", "original");
                self.go(Screen::Ready);
            }
            Act::Upscale => { if model_ok(self.paths) { self.start_upscaler() } else { self.go(Screen::Model) } }
            Act::Download => {
                self.prog = Arc::new(Mutex::new(Progress::default()));
                let (paths, prog) = (self.paths.clone(), self.prog.clone());
                std::thread::spawn(move || download_model(&paths, prog));
                self.go(Screen::Downloading);
            }
            Act::PickModel => unsafe {
                let f = [SDL_DialogFileFilter { name: c"Model (.safetensors)".as_ptr(), pattern: c"safetensors".as_ptr() }];
                SDL_ShowOpenFileDialog(Some(dialog_cb), std::ptr::null_mut(), self.g.win, f.as_ptr(), 1, std::ptr::null(), false);
            },
            Act::Skip | Act::Continue => { self.set_cfg("upscale", "skipped"); self.go(Screen::Ready); }
            Act::Later => self.go(Screen::Ready),
            // a stopped run keeps every finished texture (written whole: .part + rename) and can continue later
            Act::Cancel => { self.cancel_job(); if texpack_count(self.paths) > 0 { self.set_cfg("upscale", "partial"); } self.go(Screen::Upscale); }
            Act::Play => { self.set_cfg("setup", "done"); return Some(Outcome::Play); }
            Act::Back => self.go(Screen::Choose),
        }
        None
    }

    /// worker hand-over: copy finished -> title capture; capture finished -> art; upscaler exited
    fn poll(&mut self) {
        match self.screen {
            Screen::Copying => {
                let (fin, err) = self.prog.lock().map(|g| (g.finished, g.error.clone())).unwrap_or((true, Some("internal error".into())));
                if !fin { return; }
                if let Some(e) = err { self.go(Screen::Error(e)); return; }
                if self.bg.is_none() { self.load_bg_from_game(); }
                if !crate::build::built_ok(self.paths) {
                    if let Ok(mut g) = self.prog.lock() { *g = Default::default(); }
                    let (paths, prog, child) = (self.paths.clone(), self.prog.clone(), self.child.clone());
                    let del = Cfg::load(&self.paths.cfg).get("tool_cache") == Some("delete");
                    std::thread::spawn(move || crate::build::run_build(&paths, del, prog, child));
                    self.go(Screen::Building);
                    return;
                }
                self.start_art();
            }
            Screen::Building => {
                let (fin, err) = self.prog.lock().map(|g| (g.finished, g.error.clone())).unwrap_or((true, Some("internal error".into())));
                if !fin { return; }
                if let Some(e) = err { self.go(Screen::Error(e)); return; }
                self.start_art();
            }
            Screen::Art => {
                if self.art_done.lock().map(|g| g.is_some()).unwrap_or(true) { self.load_art(); self.go(Screen::Upscale); }
            }
            _ => {}
        }
        self.poll_rest();
    }

    /// title art capture (runs the built game for a few seconds)
    fn start_art(&mut self) {
                let (paths, done) = (self.paths.clone(), self.art_done.clone());
                *done.lock().unwrap_or_else(|e| e.into_inner()) = None;
                std::thread::spawn(move || { let n = capture_art(&paths, 20); eprintln!("[launcher] title art: {n} of 4 textures"); *done.lock().unwrap_or_else(|e| e.into_inner()) = Some(n); });
                self.go(Screen::Art);
    }

    /// the model download and the upscaler
    fn poll_rest(&mut self) {
        match self.screen {
            Screen::Downloading => {
                let (fin, err) = self.prog.lock().map(|g| (g.finished, g.error.clone())).unwrap_or((true, Some("internal error".into())));
                if !fin { return; }
                match err { Some(e) => self.go(Screen::Error(e)), None => self.start_upscaler() }
            }
            Screen::Upscaling => {
                let (fin, err) = self.prog.lock().map(|g| (g.finished, g.error.clone())).unwrap_or((true, Some("internal error".into())));
                if !fin { return; }
                match err {
                    Some(e) if e == "cancelled" => self.go(Screen::Upscale),
                    Some(e) => self.go(Screen::Error(e)),
                    None => { self.set_cfg("upscale", "done"); self.go(Screen::Ready); }
                }
            }
            _ => {}
        }
    }

    fn draw(&mut self) {
        let g = &mut self.g;
        g.clear();
        match &self.bg {
            Some(b) => {
                g.cover(b.t, b.w, b.h, 0.0, 0.0, 960.0, 600.0, (120, 120, 120));
                // the picture's own logo fades under a dark band; the game's logo (or the name) is drawn on it
                for i in 0..40 { g.fill(0.0, i as f32 * 4.0, 960.0, 4.0, NAVY, (235.0 * (1.0 - i as f32 / 40.0)) as u8); }
            }
            None => {
                g.fill(0.0, 0.0, 960.0, 600.0, NAVY, 255);
                for i in 0..40 {
                    let f = i as f32 / 39.0;
                    let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * f) as u8;
                    g.fill(0.0, i as f32 * 15.0, 960.0, 15.0, (mix(8, NAVY.0), mix(10, NAVY.1), mix(40, NAVY.2)), 255);
                }
            }
        }
        match &self.logo {
            Some(l) => g.image(l.t, 200.0, 18.0, 560.0, 140.0, (255, 255, 255), 255),
            None => g.text_centered(FontId::Title, 56.0, "reNowhere", 480.0, 30.0, GOLD),
        }
        match &self.frame {
            // the game's proportions: border band 1/8 of the panel height (menudraw draw_view: 14.4 of 115.2 units)
            Some(f) => g.nine(f.t, &CL_COLS, &CL_ROWS, P.3 * 0.125 / 134.0, P.0, P.1, P.2, P.3),
            None => { g.fill(P.0, P.1, P.2, P.3, NAVY, 210); g.outline(P.0, P.1, P.2, P.3, 2.0, GOLD); }
        }
        let (head, body) = self.heading_body();
        let g = &mut self.g;
        g.text_centered(FontId::Title, 30.0, head, 480.0, P.1 + 45.0, LGOLD);
        for (i, l) in g.wrap(FontId::Body, 21.0, &body, P.2 - 140.0).iter().enumerate() {
            g.text_centered(FontId::Body, 21.0, l, 480.0, P.1 + 100.0 + 30.0 * i as f32, TEXT);
        }
        let (bx, by, bw, bh) = (180.0, P.1 + 170.0, 600.0, 22.0);
        match self.screen {
            Screen::Copying | Screen::Building | Screen::Upscaling | Screen::Downloading => {
                let (d, t, f) = self.prog.lock().map(|p| (p.done, p.total, p.file.clone())).unwrap_or_default();
                g.bar(bx, by, bw, bh, if t > 0 { d as f32 / t as f32 } else { 0.0 });
                if t == 0 && self.screen == Screen::Building {   // a stage without step counts: the moving bar
                    let ph = (self.t0.elapsed().as_secs_f32() % 2.0) / 2.0;
                    let tri = if ph < 0.5 { ph * 2.0 } else { 2.0 - ph * 2.0 };
                    g.fill(bx + 2.0 + (bw - 124.0) * tri, by + 2.0, 120.0, bh - 4.0, GOLD, 255);
                }
                let line = if self.screen == Screen::Building { if t == 0 { f.clone() } else if f.starts_with("Downloading") { format!("{f}: {:.0} / {:.0} MB", d as f64 / 1e6, t as f64 / 1e6) } else { format!("{f}: {d} / {t}") } } else if self.screen == Screen::Upscaling { if t == 0 { format!("{f}: starting…") } else { format!("{f}: {d} / {t}") } } else { format!("{:.1} / {:.1} MB  {}", d as f64 / 1e6, t as f64 / 1e6, f) };
                g.text_centered(FontId::Body, 18.0, &line, 480.0, by + 35.0, WHITE);
            }
            Screen::Art => {
                g.bar(bx, by, bw, bh, 0.0);
                let ph = (self.t0.elapsed().as_secs_f32() % 2.0) / 2.0;
                let tri = if ph < 0.5 { ph * 2.0 } else { 2.0 - ph * 2.0 };
                g.fill(bx + 2.0 + (bw - 124.0) * tri, by + 2.0, 120.0, bh - 4.0, GOLD, 255);
            }
            _ => {}
        }
        let bs = self.buttons();
        for (i, (label, _)) in bs.iter().enumerate() {
            let (x, y, w, h) = self.button_rect(i, bs.len());
            self.g.button(x, y, w, h, label, i == self.sel, true);
        }
        self.draw_games();
        // test aid: LAUNCHER_SHOTS=<dir> saves the first frame of every screen (after 30 frames on it) as BMP
        if let Ok(d) = std::env::var("LAUNCHER_SHOTS") {
            if self.frames == 0 { let _ = std::fs::create_dir_all(&d); }
            self.frames += 1;
            if self.frames == 30 {
                let name = format!("{d}/{:02}_{}.bmp", self.shot_n, match self.screen { Screen::Choose => "choose", Screen::Copying => "copying", Screen::Building => "building", Screen::Art => "art", Screen::Upscale => "upscale", Screen::Model => "model", Screen::Downloading => "downloading", Screen::Upscaling => "upscaling", Screen::Ready => "ready", Screen::Error(_) => "error" });
                self.shot_n += 1;
                unsafe {
                    let surf = SDL_RenderReadPixels(self.g.ren, std::ptr::null());
                    if surf.is_null() { eprintln!("[launcher] screenshot failed: {}", std::ffi::CStr::from_ptr(SDL_GetError()).to_string_lossy()); }
                    else { if let Ok(c) = std::ffi::CString::new(name.clone()) { if !SDL_SaveBMP(surf, c.as_ptr()) { eprintln!("[launcher] cannot write {name}: {}", std::ffi::CStr::from_ptr(SDL_GetError()).to_string_lossy()); } } SDL_DestroySurface(surf); }
                }
            }
        }
        self.g.present();
    }

    /// the game strip under the panel: this game (gold) and the sequel as a disabled "Coming soon" tease (user 2026-11-30).
    /// Not a button: never selectable by mouse, keys or pad.
    fn draw_games(&mut self) {
        const GAMES: [(&str, Option<&str>); 2] = [("Bugs Bunny: Lost in Time", None), ("Bugs Bunny & Taz: Time Busters", Some("Coming soon"))];
        let (w, h, gap, y) = (370.0, 22.0, 16.0, P.1 + P.3 + 4.0);
        let x0 = 480.0 - (2.0 * w + gap) / 2.0;
        let lh = self.g.line_h(FontId::Body, 15.0);
        for (i, (name, soon)) in GAMES.iter().enumerate() {
            let x = x0 + i as f32 * (w + gap);
            let g = &mut self.g;
            g.fill(x, y, w, h, NAVY, 200);
            if soon.is_none() { g.fill(x, y, w, h, GOLD, 40); }
            g.outline(x, y, w, h, 1.0, if soon.is_none() { GOLD } else { GREY });
            let label = match soon { Some(s) => format!("{name}  ·  {s}"), None => (*name).to_string() };
            g.text_centered(FontId::Body, 15.0, &label, x + w / 2.0, y + (h - lh) / 2.0, if soon.is_none() { LGOLD } else { GREY });
        }
    }

    /// one event; Some(outcome) closes the window
    fn event(&mut self, ev: &mut SDL_Event) -> Option<Outcome> {
        unsafe { SDL_ConvertEventToRenderCoordinates(self.g.ren, ev); }
        let ty = SDL_EventType(unsafe { ev.r#type });
        let n = self.buttons().len();
        let busy = matches!(self.screen, Screen::Copying | Screen::Building | Screen::Art | Screen::Downloading);
        let hit = |s: &Self, x: f32, y: f32| (0..n).find(|&i| { let (bx, by, bw, bh) = s.button_rect(i, n); x >= bx && x < bx + bw && y >= by && y < by + bh });
        match ty {
            SDL_EVENT_QUIT | SDL_EVENT_WINDOW_CLOSE_REQUESTED => { self.cancel_job(); return Some(Outcome::Quit); }
            SDL_EVENT_DROP_FILE => {
                let d = unsafe { ev.drop.data };
                if !d.is_null() { let p = unsafe { CStr::from_ptr(d) }.to_string_lossy().into_owned(); self.picked(p); }
            }
            SDL_EVENT_MOUSE_MOTION => { let (x, y) = unsafe { (ev.motion.x, ev.motion.y) }; if let Some(i) = hit(self, x, y) { self.sel = i; } }
            SDL_EVENT_MOUSE_BUTTON_DOWN => {
                let (b, x, y) = unsafe { (ev.button.button, ev.button.x, ev.button.y) };
                if b == SDL_BUTTON_LEFT as u8 { if let Some(i) = hit(self, x, y) { let a = self.buttons()[i].1; return self.activate(a); } }
            }
            SDL_EVENT_KEY_DOWN => {
                let k = unsafe { ev.key.key };
                if k == SDLK_ESCAPE {
                    if self.screen == Screen::Upscaling { return self.activate(Act::Cancel); }
                    if !busy { return Some(Outcome::Quit); }
                } else if (k == SDLK_RIGHT || k == SDLK_TAB) && n > 0 { self.sel = (self.sel + 1) % n; }
                else if k == SDLK_LEFT && n > 0 { self.sel = (self.sel + n - 1) % n; }
                else if (k == SDLK_RETURN || k == SDLK_KP_ENTER || k == SDLK_SPACE) && self.sel < n { let a = self.buttons()[self.sel].1; return self.activate(a); }
            }
            SDL_EVENT_GAMEPAD_ADDED => unsafe { SDL_OpenGamepad(ev.gdevice.which); },
            SDL_EVENT_GAMEPAD_BUTTON_DOWN => {
                let b = unsafe { ev.gbutton.button } as i32;
                if b == SDL_GAMEPAD_BUTTON_DPAD_RIGHT.0 && n > 0 { self.sel = (self.sel + 1) % n; }
                else if b == SDL_GAMEPAD_BUTTON_DPAD_LEFT.0 && n > 0 { self.sel = (self.sel + n - 1) % n; }
                else if b == SDL_GAMEPAD_BUTTON_SOUTH.0 && self.sel < n { let a = self.buttons()[self.sel].1; return self.activate(a); }
                else if b == SDL_GAMEPAD_BUTTON_EAST.0 {
                    if let Some(&(_, a)) = self.buttons().iter().find(|(_, a)| matches!(a, Act::Back | Act::Cancel | Act::Quit)) { return self.activate(a); }
                }
            }
            _ => {}
        }
        None
    }
}

/// opens the window and runs the setup screens
pub fn run(paths: &Paths) -> Outcome {
    let g = match Gfx::new() { Ok(g) => g, Err(e) => { eprintln!("[launcher] no window: {e}"); return Outcome::Quit; } };
    let mut app = App { g, paths, screen: Screen::Choose, sel: 0, bg: None, logo: None, frame: None,
        prog: Arc::new(Mutex::new(Progress::default())), art_done: Arc::new(Mutex::new(None)), child: Arc::new(Mutex::new(None)), cancel: Default::default(),
        t0: std::time::Instant::now(), texpack_n: 0, upscaler: false, bench: Arc::new(Mutex::new(None)), bench_started: false, partial: false, screen_t: std::time::Instant::now(), frames: 0, shot_n: 0, auto: 0 };
    // test aid: LAUNCHER_PICK=<iso or folder> picks the disc at once
    if let Ok(p) = std::env::var("LAUNCHER_PICK") { app.picked(p); }
    // --setup on an installed game: its picture and title art are there already
    if paths.game_root().join("ScrnBgEn.bmp").is_file() { app.load_bg_from_game(); }
    app.load_art();
    let mut ev: SDL_Event = unsafe { std::mem::zeroed() };
    loop {
        if unsafe { SDL_WaitEventTimeout(&mut ev, 33) } {
            if let Some(o) = app.event(&mut ev) { return o; }
            while unsafe { SDL_PollEvent(&mut ev) } { if let Some(o) = app.event(&mut ev) { return o; } }
        }
        // test aid: LAUNCHER_AUTOPRESS=1 presses the first (or a LAUNCHER_PREFER) button of every screen after 40 frames on it
        if std::env::var("LAUNCHER_AUTOPRESS").is_ok() {
            app.auto += 1;
            // not while the GPU speed test runs; LAUNCHER_PREFER=<label>,<label>.. presses a listed button instead of the first
            let measuring = app.screen == Screen::Upscale && app.upscaler && app.eta().is_none();
            if measuring { app.auto = 0; }
            let pref = std::env::var("LAUNCHER_PREFER").unwrap_or_default();
            let pick = app.buttons().iter().find(|(l, _)| pref.split(',').any(|p| !p.is_empty() && p.trim() == *l)).or(app.buttons().first()).copied();
            if app.auto == 40 && app.screen != Screen::Upscaling { if let Some((_, a)) = pick { if let Some(o) = app.activate(a) { return o; } } }
        }
        // test aid: LAUNCHER_CANCEL_AFTER=<s> presses Cancel after that long on the upscaling screen
        if app.screen == Screen::Upscaling {
            if let Some(lim) = std::env::var("LAUNCHER_CANCEL_AFTER").ok().and_then(|v| v.parse::<f32>().ok()) {
                if app.screen_t.elapsed().as_secs_f32() > lim { eprintln!("[launcher] test: cancel after {lim} s"); if let Some(o) = app.activate(Act::Cancel) { return o; } }
            }
        }
        let picked = PICKED.lock().ok().and_then(|mut g| g.take());
        if let Some(p) = picked { app.picked(p); }
        app.poll();
        app.draw();
    }
}
