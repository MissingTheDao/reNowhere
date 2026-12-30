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
use crate::installrec::InstallRecord;
use sdl3_sys::everything::*;
use std::ffi::{c_char, c_int, c_void, CStr};
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

pub enum Outcome { Play, Quit }

#[derive(Clone, PartialEq, Debug)]
enum Screen { Choose, Copying, Building, Art, Upscale, Model, Downloading, Upscaling, Look, Ready, Discs, Error(String), OwnTools }

#[derive(Clone, Copy, PartialEq, Debug)]
enum Act { PickIso, PickFolder, Quit, Keep, Original, Upscale, Skip, Continue, Cancel, Play, Back, Download, PickModel, Later, Language, Discs, SwitchBase, RemoveOther,
           OwnTools, Toggle(usize), PickTool(usize), Test, Done, Retry, OpenDownloads, Modern, OldLook }

/// the Ready screen's language button (crate::installrec::LANG_NAMES order)
const LANG_BUTTONS: [&str; 6] = ["Language: English", "Language: Français", "Language: Deutsch", "Language: Español", "Language: Italiano", "Language: Nederlands"];

/// the file / folder dialog result (the dialog callback may run on another thread)
static PICKED: Mutex<Option<String>> = Mutex::new(None);

unsafe extern "C" fn dialog_cb(_ud: *mut c_void, list: *const *const c_char, _filter: c_int) {
    if list.is_null() || (*list).is_null() { return; }
    let p = CStr::from_ptr(*list).to_string_lossy().into_owned();
    if let Ok(mut g) = PICKED.lock() { *g = Some(p); }
}

const P: (f32, f32, f32, f32) = (70.0, 190.0, 820.0, 380.0);

/// the top of row i of the Own tools screen
fn own_row_y(i: usize) -> f32 { P.1 + 80.0 + i as f32 * 30.0 }

const SLOW_HELP: &str = "Your browser may be faster: Open folder, the links are in MISSING.txt there. Put the finished file into that folder, and the setup goes on with it by itself.";
const OWN_HELP: &str = "Use tools you installed yourself instead of downloading them. A version other than the pinned one is allowed; the build warns about it.";

struct Tex { t: *mut SDL_Texture, w: f32, h: f32 }

struct App<'a> {
    g: Gfx,
    paths: &'a Paths,
    screen: Screen,
    sel: usize,
    /// the actions of the buttons last shown (the selection resets when they change)
    last_acts: Vec<Act>,
    bg: Option<Tex>,
    logo: Option<Tex>,
    /// the game's menu frame (Cleland)
    frame: Option<Tex>,
    prog: Shared,
    /// the running copy is the PS1 disc import ("PS1 sounds"): when it ends the setup is done
    ps1_import: bool,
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
    /// the installed pack was made for the PC colours (setup::texpack_colour)
    pack_pc: bool,
    /// when the current screen began
    screen_t: std::time::Instant,
    frames: u32,
    shot_n: u32,
    auto: u32,
    /// the languages the player may choose (Europe disc: those with speech and loading screens installed; else none)
    langs: Vec<u8>,
    /// the language the game starts in (config.pc byte 8)
    lang: Option<u8>,
    /// a disc import started from the Discs screen (an added disc: back to Ready when the base is unchanged)
    adding: bool,
    /// LAUNCHER_SEQ position (test aid)
    seq_at: usize,
    /// for OwnTools screen
    ret: Screen,
    tool_status: Arc<Mutex<Option<Result<Vec<crate::owntools::Status>, String>>>>,
    checking: bool,
    pick_tool: Option<&'static str>,
    build_failed: bool,
    /// a new install: Modern or Original is asked before Ready (crate::look)
    ask_look: bool,
    /// the running download's speed, and whether it is slow enough for the hint about the browser
    speed: Speed,
    slow: bool,
}

/// the speed of a download over the last seconds, from the bytes seen so far
#[derive(Default)]
struct Speed { file: String, seen: std::collections::VecDeque<(f64, u64)> }

impl Speed {
    /// seconds the speed is measured over
    const OVER: f64 = 15.0;
    /// `now` in seconds; another file, or fewer bytes than before, starts anew
    fn add(&mut self, now: f64, file: &str, done: u64) {
        if self.file != file || self.seen.back().is_some_and(|b| done < b.1) { self.file = file.to_string(); self.seen.clear(); }
        if self.seen.back().is_some_and(|b| now - b.0 < 0.5) { return; }
        self.seen.push_back((now, done));
        while self.seen.len() > 2 && now - self.seen[1].0 >= Self::OVER { self.seen.pop_front(); }
    }
    /// bytes a second, after the first three seconds
    fn rate(&self) -> Option<f64> {
        let (a, b) = (self.seen.front()?, self.seen.back()?);
        (b.0 - a.0 >= 3.0).then(|| (b.1 - a.1) as f64 / (b.0 - a.0))
    }
    /// measured over the whole time, and the rest would take more than five minutes at under 2 MB/s
    fn slow(&self, total: u64) -> bool {
        let (Some(a), Some(b), Some(r)) = (self.seen.front(), self.seen.back(), self.rate()) else { return false };
        b.0 - a.0 >= Self::OVER * 0.9 && total > b.1 && r < 2e6 && (total - b.1) as f64 > r * 300.0
    }
}

/// "120 / 570 MB, 2.4 MB/s, about 3 min left"
fn download_text(done: u64, total: u64, rate: Option<f64>) -> String {
    let mut s = format!("{:.0} / {:.0} MB", done as f64 / 1e6, total as f64 / 1e6);
    match rate {
        Some(r) if r >= 1000.0 => {
            s += &if r >= 1e5 { format!(", {:.1} MB/s", r / 1e6) } else { format!(", {:.0} KB/s", r / 1e3) };
            if done < total {
                let left = (total - done) as f64 / r;
                s += &if left < 60.0 { ", less than a minute left".into() } else if left < 5400.0 { format!(", about {:.0} min left", left / 60.0) } else { format!(", about {:.0} h left", left / 3600.0) };
            }
        }
        Some(_) if done < total => s += ", waiting for the server",
        _ => {}
    }
    s
}

impl<'a> App<'a> {
    fn tex(&self, img: &art::Image) -> Option<Tex> { self.g.texture(img).map(|t| Tex { t, w: img.w as f32, h: img.h as f32 }) }

    fn go(&mut self, s: Screen) {
        let s = if s == Screen::Ready && self.ask_look { Screen::Look } else { s };
        let name = |s: &Screen| match s { Screen::Error(m) => format!("Error({m})"), Screen::Choose => "Choose".into(), Screen::Look => "Look".into(), Screen::Copying => "Copying".into(), Screen::Building => "Building".into(), Screen::Art => "Art".into(), Screen::Upscale => "Upscale".into(), Screen::Model => "Model".into(), Screen::Downloading => "Downloading".into(), Screen::Upscaling => "Upscaling".into(), Screen::Ready => "Ready".into(), Screen::Discs => "Discs".into(), Screen::OwnTools => "OwnTools".into() };
        eprintln!("[launcher] {:.1}s screen {} -> {}", self.t0.elapsed().as_secs_f32(), name(&self.screen), name(&s));
        if s == Screen::Look {
            let mut c = Cfg::load(&self.paths.cfg);
            crate::look::open(&mut c);
            if let Err(e) = c.save(&self.paths.cfg) { eprintln!("[launcher] cannot save {}: {e}", self.paths.cfg.display()); }
        }
        if s == Screen::Ready {
            // setup is done once Ready shows (QA, N150 rc2-eu 2026-12-02): before, only Play or the Quit button wrote it, so a
            // player who closed the window on Ready came back to Choose and imported the disc again
            if Cfg::load(&self.paths.cfg).get("setup") != Some("done") { self.set_cfg("setup", "done"); }
            self.langs = crate::setup::language_choices(self.paths);
            self.lang = crate::setup::current_language(self.paths);
        }
        if s == Screen::Upscale {
            self.texpack_n = texpack_count(self.paths);
            self.pack_pc = crate::setup::texpack_colour(&self.paths.texpack) == Some("pc");
            self.upscaler = upscaler_binary().is_some() && texdump_binary().is_some();
            // partial: stopped with Cancel (launcher.cfg), or ended any other way before the end (no completion marker and
            // fewer textures than the disc has; P7: the launcher closed during the upscale)
            let complete = crate::setup::texpack_complete(&self.paths.texpack, self.workload().map(|w| w.0));
            self.partial = partial_state(Cfg::load(&self.paths.cfg).get("upscale") == Some("partial") || !complete, self.texpack_n);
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
        // the frame of the game's title and pause menus (2026-11-27: the launcher matches the game; main b28afcf): the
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

    /// every clickable control of the screen with its rectangle: the button row, and on OwnTools a toggle and a folder
    /// button per tool row first
    fn controls(&self) -> Vec<(String, Act, (f32, f32, f32, f32))> {
        let mut out = Vec::new();
        if self.screen == Screen::OwnTools {
            let own = crate::owntools::load(&Cfg::load(&self.paths.cfg));
            for (i, o) in own.iter().enumerate() {
                let y = own_row_y(i);
                out.push((if o.on { "On" } else { "Off" }.to_string(), Act::Toggle(i), (P.0 + 40.0, y, 64.0, 26.0)));
                out.push(("Folder…".to_string(), Act::PickTool(i), (P.0 + P.2 - 168.0, y, 128.0, 26.0)));
            }
        }
        let bs = self.buttons();
        for (i, (label, a)) in bs.iter().enumerate() { out.push((label.to_string(), *a, self.button_rect(i, bs.len()))); }
        out
    }

    /// the pack's disk space from the workload (the disc's padded texels)
    fn disk(&self) -> String { disk_text(self.workload().map_or(29_209_952.0, |w| w.2)) }

    fn buttons(&self) -> Vec<(&'static str, Act)> {
        match self.screen {
            Screen::Choose => vec![("Disc image…", Act::PickIso), ("Disc folder…", Act::PickFolder), ("Own tools…", Act::OwnTools), ("Quit", Act::Quit)],
            Screen::Building if self.slow => vec![("Open folder", Act::OpenDownloads)],
            Screen::Copying | Screen::Building | Screen::Art => vec![],
            Screen::Upscale => upscale_buttons(self.upscaler, self.partial, self.texpack_n, self.pack_pc, self.eta()),
            Screen::Model => vec![("Download", Act::Download), ("Choose file…", Act::PickModel), ("Skip", Act::Skip)],
            Screen::Downloading => vec![],
            Screen::Upscaling => vec![("Cancel", Act::Cancel)],
            Screen::Look => vec![("Modern", Act::Modern), ("Original", Act::OldLook)],
            Screen::Ready if !self.langs.is_empty() => vec![("Play", Act::Play),
                (self.lang.and_then(|l| LANG_BUTTONS.get(l as usize).copied()).unwrap_or("Language"), Act::Language), ("Discs…", Act::Discs), ("Quit", Act::Quit)],
            Screen::Ready => vec![("Play", Act::Play), ("Discs…", Act::Discs), ("Quit", Act::Quit)],
            // the imported PC discs: add one; with two, play as the other (a rebuild follows) or remove the other
            Screen::Discs => {
                let mut v = vec![("Add disc image…", Act::PickIso), ("Add disc folder…", Act::PickFolder)];
                if let Some(o) = self.other_disc() {
                    // short labels: "Play as Europe 1.0" (237 px in the button font) does not fit a 230 button
                    v.push((if o.id == "eu10" { "Play as EU 1.0" } else { "Play as US 1.6" }, Act::SwitchBase));
                    v.push((if o.id == "eu10" { "Remove EU 1.0" } else { "Remove US 1.6" }, Act::RemoveOther));
                }
                v.push(("Back", Act::Back));
                v
            }
            // a failed build: again, with own tools, or (a download failed) the folder for files fetched by hand
            Screen::Error(_) if self.build_failed => {
                let mut v = vec![("Retry", Act::Retry), ("Own tools…", Act::OwnTools)];
                if self.prog.lock().map(|g| !g.missing.is_empty()).unwrap_or(false) { v.push(("Open folder", Act::OpenDownloads)); }
                v.push(("Quit", Act::Quit));
                v
            }
            Screen::Error(_) => vec![("Back", Act::Back), ("Quit", Act::Quit)],
            Screen::OwnTools => vec![("Test", Act::Test), ("Done", Act::Done)],
        }
    }

    /// up to 3 buttons on one row (230 wide); 4 on two rows (300 wide): the middle two above, the first and the last below (Play
    /// keeps the first place for the keys and the pad); more: the first half above
    fn button_rect(&self, i: usize, n: usize) -> (f32, f32, f32, f32) {
        let (h, gap) = (46.0, 24.0);
        let labels: Vec<&str> = self.buttons().iter().map(|b| b.0).collect();
        // one row (230 wide, narrower for four: they fit the panel); four whose labels do not fit (the language button:
        // up to 286 px) take two rows of 300: the middle two above, the first and the last below (Play keeps the first
        // place for the keys and the pad); more than four: the first half above
        let one_w = 230f32.min((P.2 - 100.0 - gap * (n.max(1) - 1) as f32) / n.max(1) as f32);
        let fits = labels.len() != n || labels.iter().all(|l| self.g.measure(FontId::Title, 22.0, l) + 12.0 <= one_w);
        let (per_row, row, k) = match n {
            0..=4 if fits => (n, 1, i),
            4 => if i == 1 || i == 2 { (2, 0, i - 1) } else { (2, 1, if i == 0 { 0 } else { 1 }) },
            0..=3 => (n, 1, i),
            _ => { let top = n / 2; if i < top { (top, 0, i) } else { (n - top, 1, i - top) } }
        };
        let w: f32 = if per_row == n && fits && n <= 4 { one_w } else if n == 4 { 300.0 } else { 230.0 };
        let total = per_row as f32 * w + (per_row.max(1) - 1) as f32 * gap;
        let y = P.1 + P.3 - 95.0 - if row == 0 { h + 14.0 } else { 0.0 };
        (480.0 - total / 2.0 + k as f32 * (w + gap), y, w, h)
    }

    fn heading_body(&self) -> (&'static str, String) {
        match &self.screen {
            Screen::Choose => ("Welcome to reNowhere", "To set up the game, choose the disc image (.iso, .bin or .cue) of your Bugs Bunny: Lost in Time PC CD, or the folder of the inserted disc. The game's files are copied from it once; nothing is sent anywhere.".into()),
            Screen::Copying => ("Copying the game files", String::new()),
            Screen::Building => ("Building the game", "reNowhere builds its game code from your copy of the game, once: 10 to 30 minutes, tools from their official sites.".into()),
            Screen::Art => ("Preparing the title", "Reading the title art from the game files (a few seconds).".into()),
            Screen::Upscale if self.upscaler && self.partial => ("Sharper textures", match self.eta() {
                None => "An earlier upscaling run stopped part-way. Measuring this computer's graphics card…".into(),
                Some(Err(e)) => format!("Upscaling cannot continue on this computer ({e}). The textures done so far stay in use."),
                Some(Ok(t)) => format!("An earlier upscaling run stopped part-way ({} textures done). The rest takes {} on this computer. The game uses every finished texture already.", self.texpack_n, eta_text(t)),
            }),
            Screen::Upscale if self.texpack_n > 0 && self.pack_pc && self.upscaler && !self.partial => ("Sharper textures", format!(
                "Your texture pack ({} textures) was made for the PC colours. The Modern look now uses the PlayStation's colours, so it does not use this pack. Upscale again for them ({}), keep this pack for the PC colours, or play with the original textures?",
                self.texpack_n, match self.eta() { None => "measuring this computer's speed…".to_string(), Some(Err(_)) => "not possible on this computer".to_string(), Some(Ok(t)) => format!("{} and {} of disk space", eta_text(t), self.disk()) })),
            Screen::Upscale if self.texpack_n > 0 => ("Sharper textures", format!("A texture pack is already installed ({} textures). Keep it, or play with the original textures?", self.texpack_n)),
            Screen::Upscale if self.upscaler => ("Sharper textures", match self.eta() {
                None => "Upscale the game's textures 4x on this computer's graphics card? Measuring its speed…".into(),
                Some(Err(e)) => format!("Upscaling needs a graphics card this computer does not offer ({e}). The game runs with its original textures."),
                Some(Ok(t)) if t > 1800.0 => format!("Upscale the game's textures 4x on this computer's graphics card? It would take {} here ({} of disk space). You can stop at any time and continue later with renowhere --setup; finished textures are used at once, level by level.", eta_text(t), self.disk()),
                Some(Ok(t)) => format!("Upscale the game's textures 4x on this computer's graphics card? It takes {} here and {} of disk space. You can also do it later with renowhere --setup.", eta_text(t), self.disk()),
            }),
            Screen::Upscale => ("Sharper textures", "Upscaling on this computer is not available in this build yet. The game runs with its original textures.".into()),
            Screen::Model => ("Upscaling model", "Upscaling uses the 4x-UltraSharp model by Kim2091 (huggingface.co/Kim2091/UltraSharp), licensed CC BY-NC-SA 4.0: free for non-commercial use with credit to its author. The launcher downloads it once (67 MB) and checks it.".into()),
            Screen::Downloading => ("Downloading the model", String::new()),
            Screen::Upscaling => ("Upscaling textures", String::new()),
            Screen::Look => (crate::look::QUESTION, crate::look::TEXT.into()),
            Screen::Ready => ("Ready", "Setup is complete. From now on, starting reNowhere goes straight to the game. Run renowhere --setup to change these choices.".into()),
            Screen::Discs => ("Game discs", self.discs_text()),
            Screen::Error(m) => ("Something went wrong", {
                let missing = if self.build_failed { self.prog.lock().map(|g| g.missing.clone()).unwrap_or_default() } else { vec![] };
                // a failed download: short (the driver's full message with curl's error and the paths is in the log)
                if missing.is_empty() { m.clone() } else {
                    format!("{}. Put the missing files into the downloads folder (Open folder: MISSING.txt there lists their checksums and official links), or choose your own tools; then Retry. Missing: {}.",
                        m.split(" (").next().unwrap_or(m), missing.join(", "))
                }
            }),
            Screen::OwnTools => ("Own tools", String::new()),
        }
    }

    fn set_cfg(&self, k: &str, v: &str) {
        let mut c = Cfg::load(&self.paths.cfg);
        c.set(k, v);
        if let Err(e) = c.save(&self.paths.cfg) { eprintln!("[launcher] cannot save {}: {e}", self.paths.cfg.display()); }
    }

    /// a chosen disc image / folder: identify it, show its picture, copy on a worker thread
    fn picked(&mut self, p: String) {
        if self.screen == Screen::OwnTools {
            if let Some(key) = self.pick_tool.take() {
                let mut c = Cfg::load(&self.paths.cfg);
                crate::owntools::set_path(&mut c, key, &p);
                if let Err(e) = c.save(&self.paths.cfg) { eprintln!("[launcher] cannot save {}: {e}", self.paths.cfg.display()); }
                self.start_check();
            }
            return;
        }
        if self.screen == Screen::Model {
            match import_model(self.paths, Path::new(&p)) { Ok(()) => self.start_upscaler(), Err(e) => self.go(Screen::Error(e)) }
            return;
        }
        if !matches!(self.screen, Screen::Choose | Screen::Discs | Screen::Error(_)) { return; }
        self.adding = self.screen == Screen::Discs;
        let src = Source::from_path(Path::new(&p));
        match identify(&src) {
            // the player's PS1 disc (installed PC game): its sounds for the "PS1 sounds" option (crate::ps1import)
            Err(_) if cfg!(feature = "ps1-extras") && crate::ps1import::is_ps1_disc(&src) && installed_ok(self.paths, &Cfg::load(&self.paths.cfg)) => {
                self.prog = Arc::new(Mutex::new(Progress::default()));
                self.ps1_import = true;
                let (paths, prog) = (self.paths.clone(), self.prog.clone());
                std::thread::spawn(move || crate::ps1import::import(src, &paths, prog));
                self.go(Screen::Copying);
            }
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
            // an installed pack of the PC colours stays in use until its PS1 replacement is complete (swap_in_pack)
            let replace = crate::setup::texpack_colour(&paths.texpack) == Some("pc");
            let tex = paths.root.join(if replace { "texdump-ps1" } else { "texdump" });
            let dest = if replace { paths.root.join("texpack-ps1") } else { paths.texpack.clone() };
            let mut d = Command::new(dump);
            crate::console::no_window(&mut d);
            // a new pack is made for the PS1 colours (Modern, where the pack is used; DM + advisor 2026-12-02): the dump
            // without the PC's colour grade, tagged ps1 (texdump writes colour.txt, the upscaler copies it to the pack)
            d.arg("--all").arg(&paths.game_bin).arg(&tex).arg("4").current_dir(&paths.work).env("RENOWHERE_TEXCOLOUR", "ps1");
            let mut u = Command::new(up);
            crate::console::no_window(&mut u);
            u.arg(&tex).arg(&dest).arg(model_path(&paths));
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
            if replace {
                match swap_in_pack(&paths.texpack, &dest) {
                    Ok(None) => eprintln!("[launcher] the PS1-colour pack replaced the PC-colour pack"),
                    Ok(Some(w)) => eprintln!("[launcher] the PS1-colour pack replaced the PC-colour pack; {w}"),
                    Err(e) => { if let Ok(mut g) = prog.lock() { g.error = Some(e); g.finished = true; } return; }
                }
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
        if let Some(mut c) = self.child.lock().ok().and_then(|mut s| s.take()) { crate::build::kill_tree(&mut c); }
    }

    /// the imported PC disc that is not the base (two discs imported)
    fn other_disc(&self) -> Option<&'static crate::manifest::Disc> {
        let r = InstallRecord::load(&self.paths.record())?;
        let base = r.base_disc()?.name.clone();
        r.discs.iter().find(|d| d.name != base).and_then(|d| crate::setup::disc_of(&d.name))
    }

    fn discs_text(&self) -> String {
        let Some(r) = InstallRecord::load(&self.paths.record()) else { return String::new() };
        let base = r.base_disc().map(|b| b.name.clone()).unwrap_or_default();
        let mut t = format!("The game runs as: {base}.");
        if let Some(o) = r.discs.iter().find(|d| d.name != base) {
            t += &format!(" Also imported: {} (its languages and loading screens are used). Playing as the other disc builds the game again (a few minutes).", o.name);
        } else {
            t += " Add the other PC disc for its languages; its files are checked and kept next to this one's.";
        }
        t
    }

    /// a change of the imported discs (switch or removal): record, game folder, the saved language if it is gone, then a
    /// rebuild when the base changed. false: it failed (the error screen shows why)
    fn change_discs(&mut self, f: impl FnOnce(&mut InstallRecord)) -> bool {
        let mut r = match crate::setup::current_record(self.paths) { Ok(r) => r, Err(e) => { self.go(Screen::Error(e)); return false } };
        f(&mut r);
        if let Err(e) = r.save(&self.paths.record()).map_err(|e| e.to_string()).and_then(|_| crate::setup::assemble(self.paths, &r))
            .and_then(|_| crate::setup::reset_language_if_gone(self.paths, &r)) {
            self.go(Screen::Error(e));
            return false;
        }
        if crate::setup::built_for_base(self.paths) { self.go(Screen::Ready); return true; }
        if let Ok(mut g) = self.prog.lock() { *g = Default::default(); }
        let (paths, prog, child) = (self.paths.clone(), self.prog.clone(), self.child.clone());
        let del = Cfg::load(&self.paths.cfg).get("tool_cache") == Some("delete");
        std::thread::spawn(move || crate::build::run_build(&paths, del, prog, child));
        self.go(Screen::Building);
        true
    }

    /// returns Some(outcome) when the window should close
    fn activate(&mut self, a: Act) -> Option<Outcome> {
        match a {
            Act::PickIso => unsafe {
                let f = [SDL_DialogFileFilter { name: c"Disc image".as_ptr(), pattern: c"iso;bin;cue".as_ptr() }];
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
            Act::Modern | Act::OldLook => {
                if let Err(e) = crate::look::answer(self.paths, a == Act::Modern) { self.go(Screen::Error(format!("Cannot write the settings: {e}"))); return None; }
                self.ask_look = false;
                self.go(Screen::Ready);
            }
            // a stopped run keeps every finished texture (written whole: .part + rename) and can continue later
            Act::Cancel => { self.cancel_job(); if texpack_count(self.paths) > 0 { self.set_cfg("upscale", "partial"); } self.go(Screen::Upscale); }
            Act::Play => { self.set_cfg("setup", "done"); return Some(Outcome::Play); }
            Act::Back if self.screen == Screen::Discs => self.go(Screen::Ready),
            Act::Back => { self.build_failed = false; self.go(Screen::Choose); }
            Act::Discs => self.go(Screen::Discs),
            Act::SwitchBase => {
                let Some(o) = self.other_disc() else { return None };
                let _ = self.change_discs(|r| { r.set_base(o.name); });
            }
            Act::RemoveOther => {
                let Some(o) = self.other_disc() else { return None };
                // its store goes only once the record and the game folder no longer use it (review 2026-12-01)
                if self.change_discs(|r| { r.remove_disc(o.name); }) {
                    if let Err(e) = crate::discstore::remove_tree(&crate::discstore::store_dir(&self.paths.stores(), o.id)) {
                        eprintln!("[launcher] the removed disc's files could not all be deleted: {e}");
                    }
                }
            }
            // the next offered language (a value that is not offered, e.g. from a hand-edited config.pc, goes to the first)
            Act::Language => {
                let next = match self.lang.and_then(|l| self.langs.iter().position(|&x| x == l)) {
                    Some(i) => self.langs[(i + 1) % self.langs.len()],
                    None => self.langs[0],
                };
                match crate::setup::set_language(self.paths, next) {
                    Ok(()) => { eprintln!("[launcher] language {}", crate::installrec::LANG_NAMES[next as usize]); self.lang = Some(next); }
                    Err(e) => self.go(Screen::Error(e)),
                }
            }
            Act::OwnTools => {
                if self.screen != Screen::OwnTools { self.ret = self.screen.clone(); }
                self.go(Screen::OwnTools);
                self.start_check();
            }
            Act::Toggle(i) => {
                let Some(t) = crate::owntools::tools().get(i) else { return None };
                let mut cfg = Cfg::load(&self.paths.cfg);
                crate::owntools::toggle(&mut cfg, t.key);
                if let Err(e) = cfg.save(&self.paths.cfg) { eprintln!("[launcher] cannot save {}: {e}", self.paths.cfg.display()); }
                self.start_check();
            }
            Act::PickTool(i) => {
                let Some(t) = crate::owntools::tools().get(i) else { return None };
                self.pick_tool = Some(t.key);
                unsafe { SDL_ShowOpenFolderDialog(Some(dialog_cb), std::ptr::null_mut(), self.g.win, std::ptr::null(), false); }
            }
            Act::Test => self.start_check(),
            Act::Done => { let r = std::mem::replace(&mut self.ret, Screen::Choose); self.go(r); }
            Act::Retry => { self.build_failed = false; self.start_build(); }
            Act::OpenDownloads => {
                let dir = crate::build::cache_dir(self.paths).join("downloads");
                let _ = std::fs::create_dir_all(&dir);
                let p = dir.to_string_lossy().replace('\\', "/");
                let url = if p.starts_with('/') { format!("file://{p}") } else { format!("file:///{p}") };
                if let Ok(c) = std::ffi::CString::new(url) { unsafe { SDL_OpenURL(c.as_ptr()); } }
            }
        }
        None
    }

    /// the game build on a worker thread (the driver tools/build_game.py), with the player's own tools if set
    fn start_build(&mut self) {
        if let Ok(mut g) = self.prog.lock() { *g = Default::default(); }
        let (paths, prog, child) = (self.paths.clone(), self.prog.clone(), self.child.clone());
        let del = Cfg::load(&self.paths.cfg).get("tool_cache") == Some("delete");
        std::thread::spawn(move || crate::build::run_build(&paths, del, prog, child));
        self.go(Screen::Building);
    }

    /// worker hand-over: copy finished -> title capture; capture finished -> art; upscaler exited
    fn poll(&mut self) {
        // a new set of buttons (the speed test's answer, another screen) starts on its first, the default (N150
        // 2026-12-01: a selection kept across a change can turn Enter into another choice)
        let acts: Vec<Act> = self.buttons().iter().map(|b| b.1).collect();
        self.sel = sel_after(&self.last_acts, &acts, self.sel);
        self.last_acts = acts;
        let (d, t, f) = self.prog.lock().map(|p| (p.done, p.total, p.file.clone())).unwrap_or_default();
        if matches!(self.screen, Screen::Building | Screen::Downloading) && (self.screen == Screen::Downloading || f.starts_with("Downloading")) {
            if self.speed.file != f { self.slow = false; }
            self.speed.add(self.t0.elapsed().as_secs_f64(), &f, d);
            // once shown it stays until the file is there
            if !self.slow && self.screen == Screen::Building && self.speed.slow(t) {
                self.slow = true;
                self.frames = 0;   // LAUNCHER_SHOTS: a picture of the page with its hint too
            }
        } else {
            self.speed = Speed::default();
            self.slow = false;
        }
        if self.checking && self.tool_status.lock().map(|g| g.is_some()).unwrap_or(true) { self.checking = false; }
        match self.screen {
            Screen::Copying => {
                let (fin, err) = self.prog.lock().map(|g| (g.finished, g.error.clone())).unwrap_or((true, Some("internal error".into())));
                if !fin { return; }
                if let Some(e) = err { self.ps1_import = false; self.go(Screen::Error(e)); return; }
                if std::mem::take(&mut self.ps1_import) { self.go(Screen::Ready); return; }
                if self.bg.is_none() { self.load_bg_from_game(); }
                if std::mem::take(&mut self.adding) && crate::build::built_ok(self.paths) && crate::setup::built_for_base(self.paths) {
                    self.go(Screen::Ready);   // an added disc: the base (the game code) is unchanged
                    return;
                }
                if !crate::build::built_ok(self.paths) || !crate::setup::built_for_base(self.paths) {
                    self.start_build();
                    return;
                }
                self.start_art();
            }
            Screen::Building => {
                let (fin, err) = self.prog.lock().map(|g| (g.finished, g.error.clone())).unwrap_or((true, Some("internal error".into())));
                if !fin { return; }
                if let Some(e) = err {
                    eprintln!("[launcher] build failed: {e}");
                    self.build_failed = true;
                    self.go(Screen::Error(e));
                    return;
                }
                if let Some(id) = InstallRecord::load(&self.paths.record()).and_then(|r| r.base_disc().and_then(|b| crate::setup::disc_of(&b.name)).map(|d| d.id)) {
                    self.set_cfg("built_base", id);
                }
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

    /// the driver's check of the player's own tools (versions, warnings) on a worker thread
    fn start_check(&mut self) {
        let args = crate::owntools::args(&Cfg::load(&self.paths.cfg));
        if args.is_empty() {
            if let Ok(mut g) = self.tool_status.lock() { *g = Some(Ok(vec![])); }
            self.checking = false;
            return;
        }
        self.checking = true;
        if let Ok(mut g) = self.tool_status.lock() { *g = None; }
        let (paths, out) = (self.paths.clone(), self.tool_status.clone());
        std::thread::spawn(move || {
            let prog: Shared = Default::default();
            let r = (|| -> Result<Vec<crate::owntools::Status>, String> {
                let tree = crate::build::source_tree().ok_or("The game's source files are missing next to the launcher.")?;
                crate::build::prepare_cache(&paths)?;
                let tree = crate::build::writable_tree(&paths, &tree, &prog)?;
                let py = crate::build::python(&paths, &tree, &prog)?;
                crate::owntools::check(&py, &tree, &args)
            })();
            if let Ok(mut g) = out.lock() { *g = Some(r); }
        });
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
        // a long text (an error) in a smaller size, so it stays above the buttons
        let count = |px: f32| body.split('\n').map(|p| g.wrap(FontId::Body, px, p, P.2 - 140.0).len()).sum::<usize>();
        let (px, step, most) = if count(21.0) <= 6 { (21.0, 30.0, 6) } else if count(17.0) <= 8 { (17.0, 23.0, 8) } else { (14.0, 19.0, 9) };
        let mut y = P.1 + 100.0;
        let mut left = most;
        for part in body.split('\n') {
            let ls = crate::gfx::at_most(g.wrap(FontId::Body, px, part, P.2 - 140.0), left);   // the whole text is in the log
            left -= ls.len();
            for l in ls { g.text_centered(FontId::Body, px, &l, 480.0, y, TEXT); y += step; }
            y += 10.0;   // between two paragraphs
        }
        let (bx, by, bw, bh) = (180.0, P.1 + 170.0, 600.0, 22.0);
        match self.screen {
            Screen::Copying | Screen::Building | Screen::Upscaling | Screen::Downloading => {
                let (d, t, f) = self.prog.lock().map(|p| (p.done, p.total, p.file.clone())).unwrap_or_default();
                let rate = self.speed.rate();
                g.bar(bx, by, bw, bh, if t > 0 { d as f32 / t as f32 } else { 0.0 });
                if t == 0 && self.screen == Screen::Building {   // a stage without step counts: the moving bar
                    let ph = (self.t0.elapsed().as_secs_f32() % 2.0) / 2.0;
                    let tri = if ph < 0.5 { ph * 2.0 } else { 2.0 - ph * 2.0 };
                    g.fill(bx + 2.0 + (bw - 124.0) * tri, by + 2.0, 120.0, bh - 4.0, GOLD, 255);
                }
                let line = if self.screen == Screen::Building { if t == 0 { f.clone() } else if f.starts_with("Downloading") { format!("{f}: {}", download_text(d, t, rate)) } else { format!("{f}: {d} / {t}") } } else if self.screen == Screen::Upscaling { if t == 0 { format!("{f}: starting…") } else { format!("{f}: {d} / {t}") } } else if self.screen == Screen::Downloading { format!("{}  {f}", download_text(d, t, rate)) } else { format!("{:.1} / {:.1} MB  {}", d as f64 / 1e6, t as f64 / 1e6, f) };
                g.text_centered(FontId::Body, 18.0, &line, 480.0, by + 35.0, WHITE);
                // a warning about the player's own tools (a version other than the pinned one)
                let warn = if self.screen == Screen::Building { self.prog.lock().ok().and_then(|p| p.warn.last().cloned()) } else { None };
                if self.slow {
                    for (i, l) in g.wrap(FontId::Body, 16.0, SLOW_HELP, P.2 - 140.0).iter().enumerate() {
                        g.text_centered(FontId::Body, 16.0, l, 480.0, by + 64.0 + 19.0 * i as f32, GOLD);
                    }
                } else if let Some(w) = warn {
                    for (i, l) in g.wrap(FontId::Body, 16.0, &w, P.2 - 140.0).iter().take(3).enumerate() {
                        g.text_centered(FontId::Body, 16.0, l, 480.0, by + 60.0 + 20.0 * i as f32, GOLD);
                    }
                }
            }
            Screen::OwnTools => self.draw_own_tools(),
            // the data folder in use (DM 2026-12-02: a portable download yields to an older per-user install, so say which
            // folder it is), at the foot of the window, shortened from the left
            // inside the panel above the buttons (N150 rc4: at the foot it lay under the game strip and could not be
            // read); the build files on their own line when they are outside the data folder; long paths are shortened
            // from the left (the end of a path names the folder), characters the font lacks shown as '?'
            Screen::Ready | Screen::Choose => {
                let mut lines = vec![data_line(&self.paths.root, std::env::var_os("HOME").map(std::path::PathBuf::from).as_deref())];
                let br = crate::build::build_root(self.paths);
                // on Ready only: Choose has a three-line text over two button rows, and nothing is built yet there
                if br != self.paths.root && self.screen == Screen::Ready { lines.push(format!("Build files: {}", br.display())); }
                let n = self.buttons().len();
                let top = (0..n).map(|i| self.button_rect(i, n).1).fold(P.1 + P.3 - 95.0, f32::min);
                let g = &mut self.g;
                for (k, l) in lines.iter().enumerate() {
                    let l: String = l.chars().map(|c| if g.has_glyph(FontId::Body, c) || c == ' ' { c } else { '?' }).collect();
                    let shown = fit_left(&l, |s| g.measure(FontId::Body, 14.0, s), P.2 - 120.0);
                    g.text_centered(FontId::Body, 14.0, &shown, 480.0, top - 12.0 - 20.0 * (lines.len() - k) as f32, GREY);
                }
            }
            Screen::Art => {
                g.bar(bx, by, bw, bh, 0.0);
                let ph = (self.t0.elapsed().as_secs_f32() % 2.0) / 2.0;
                let tri = if ph < 0.5 { ph * 2.0 } else { 2.0 - ph * 2.0 };
                g.fill(bx + 2.0 + (bw - 124.0) * tri, by + 2.0, 120.0, bh - 4.0, GOLD, 255);
            }
            _ => {}
        }
        for (i, (label, _, (x, y, w, h))) in self.controls().iter().enumerate() {
            self.g.button(*x, *y, *w, *h, label, i == self.sel, true);
        }
        self.draw_games();
        // test aid: LAUNCHER_SHOTS=<dir> saves the first frame of every screen (after 30 frames on it) as BMP
        // (QA X7: only inside the data folder; a relative name is taken there)
        if let Some(d) = std::env::var("LAUNCHER_SHOTS").ok().and_then(|d| shots_dir(&self.paths.root, &d)) {
            let d = d.to_string_lossy().into_owned();
            if self.frames == 0 { let _ = std::fs::create_dir_all(&d); }
            self.frames += 1;
            if self.frames == 30 {
                let name = format!("{d}/{:02}_{}.bmp", self.shot_n, match self.screen { Screen::Choose => "choose", Screen::Look => "look", Screen::Copying => "copying", Screen::Building => "building", Screen::Art => "art", Screen::Upscale => "upscale", Screen::Model => "model", Screen::Downloading => "downloading", Screen::Upscaling => "upscaling", Screen::Ready => "ready", Screen::Discs => "discs", Screen::OwnTools => "owntools", Screen::Error(_) => "error" });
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

    /// the Own tools rows: name, folder, the checked version (or the pinned download), and the selected row's message
    fn draw_own_tools(&mut self) {
        const RED: (u8, u8, u8) = (220, 80, 60);
        let own = crate::owntools::load(&Cfg::load(&self.paths.cfg));
        let status = self.tool_status.lock().ok().and_then(|g| g.clone());
        let (lh17, lh15) = (self.g.line_h(FontId::Body, 17.0), self.g.line_h(FontId::Body, 15.0));
        for (i, (t, o)) in crate::owntools::tools().iter().zip(&own).enumerate() {
            let y = own_row_y(i);
            let g = &mut self.g;
            g.text(FontId::Body, 17.0, t.label, P.0 + 116.0, y + (26.0 - lh17) / 2.0, if o.on { LGOLD } else { TEXT });
            let ty = y + (26.0 - lh15) / 2.0;
            if o.path.is_empty() { g.text(FontId::Body, 15.0, "not set", P.0 + 242.0, ty, GREY); }
            else {
                // shortened from the left: the end of a path names the tool
                let mut p: Vec<char> = o.path.chars().collect();
                let mut shown = o.path.clone();
                while g.measure(FontId::Body, 15.0, &shown) > 262.0 && p.len() > 1 { p.remove(0); shown = format!("…{}", p.iter().collect::<String>()); }
                g.text(FontId::Body, 15.0, &shown, P.0 + 242.0, ty, if o.on { TEXT } else { GREY });
            }
            let st = status.as_ref().and_then(|r| r.as_ref().ok()).and_then(|v| v.iter().find(|s| s.key == t.key));
            let (label, c) = match st {
                _ if !o.on => ("download".to_string(), GREY),   // the pinned version is downloaded
                None if self.checking => ("…".to_string(), TEXT),
                None => (String::new(), TEXT),
                Some(s) if s.status == "ok" => (format!("{} ok", s.version), WHITE),
                Some(s) if s.status == "warn" => (format!("{} !", s.version), GOLD),
                Some(_) => ("error".to_string(), RED),
            };
            g.text(FontId::Body, 15.0, &label, P.0 + 515.0, ty, c);
        }
        // the message: the selected row's check text, a failed check, or the help
        let row = self.controls().get(self.sel).and_then(|(_, a, _)| match a { Act::Toggle(i) | Act::PickTool(i) => Some(*i), _ => None });
        let off = row.and_then(|i| crate::owntools::tools().get(i).zip(own.get(i))).filter(|(_, o)| !o.on).map(|(t, _)| t);
        let (msg, c) = match &status {
            _ if off.is_some() => (off.map(|t| format!("{}: the build downloads the pinned version {}. Choose a folder to use your own.", t.label, t.pinned)).unwrap_or_default(), TEXT),
            Some(Err(e)) => (e.clone(), RED),
            Some(Ok(v)) => match row.and_then(|i| crate::owntools::tools().get(i)).and_then(|t| v.iter().find(|s| s.key == t.key)).filter(|s| !s.text.is_empty()) {
                Some(s) => (s.text.clone(), if s.status == "error" { RED } else { TEXT }),
                None => (OWN_HELP.to_string(), TEXT),
            },
            None => (OWN_HELP.to_string(), TEXT),
        };
        // room for two lines under three rows (Linux), one under six (Windows: the line ends in "…")
        let (y0, lines) = (own_row_y(own.len()) + 4.0, if own.len() > 3 { 1 } else { 2 });
        let mut ls = self.g.wrap(FontId::Body, 14.0, &msg, P.2 - 70.0);
        if ls.len() > lines { ls.truncate(lines); if let Some(l) = ls.last_mut() { l.push('…'); } }
        for (i, l) in ls.iter().enumerate() {
            self.g.text_centered(FontId::Body, 14.0, l, 480.0, y0 + 18.0 * i as f32, c);
        }
    }

    /// the game strip under the panel: this game (gold) and the sequel as a disabled "Coming soon" tease (2026-11-30).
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
        let controls = self.controls();
        let n = controls.len();
        let busy = matches!(self.screen, Screen::Copying | Screen::Building | Screen::Art | Screen::Downloading);
        let hit = |x: f32, y: f32| controls.iter().position(|(_, _, (bx, by, bw, bh))| x >= *bx && x < bx + bw && y >= *by && y < by + bh);
        let act = |i: usize| controls.get(i).map(|c| c.1);
        match ty {
            SDL_EVENT_QUIT | SDL_EVENT_WINDOW_CLOSE_REQUESTED => { self.cancel_job(); return Some(Outcome::Quit); }
            SDL_EVENT_DROP_FILE => {
                let d = unsafe { ev.drop.data };
                if !d.is_null() { let p = unsafe { CStr::from_ptr(d) }.to_string_lossy().into_owned(); self.picked(p); }
            }
            SDL_EVENT_MOUSE_MOTION => { let (x, y) = unsafe { (ev.motion.x, ev.motion.y) }; if let Some(i) = hit(x, y) { self.sel = i; } }
            SDL_EVENT_MOUSE_BUTTON_DOWN => {
                let (b, x, y) = unsafe { (ev.button.button, ev.button.x, ev.button.y) };
                if b == SDL_BUTTON_LEFT as u8 { if let Some(a) = hit(x, y).and_then(act) { return self.activate(a); } }
            }
            SDL_EVENT_KEY_DOWN => {
                let k = unsafe { ev.key.key };
                if k == SDLK_ESCAPE {
                    if self.screen == Screen::Upscaling { return self.activate(Act::Cancel); }
                    if self.screen == Screen::OwnTools { return self.activate(Act::Done); }
                    if !busy { return Some(Outcome::Quit); }
                } else if (k == SDLK_RIGHT || k == SDLK_TAB || k == SDLK_DOWN) && n > 0 { self.sel = (self.sel + 1) % n; }
                else if (k == SDLK_LEFT || k == SDLK_UP) && n > 0 { self.sel = (self.sel + n - 1) % n; }
                else if k == SDLK_RETURN || k == SDLK_KP_ENTER || k == SDLK_SPACE { if let Some(a) = act(self.sel) { return self.activate(a); } }
            }
            SDL_EVENT_GAMEPAD_ADDED => unsafe { SDL_OpenGamepad(ev.gdevice.which); },
            SDL_EVENT_GAMEPAD_BUTTON_DOWN => {
                let b = unsafe { ev.gbutton.button } as i32;
                if (b == SDL_GAMEPAD_BUTTON_DPAD_RIGHT.0 || b == SDL_GAMEPAD_BUTTON_DPAD_DOWN.0) && n > 0 { self.sel = (self.sel + 1) % n; }
                else if (b == SDL_GAMEPAD_BUTTON_DPAD_LEFT.0 || b == SDL_GAMEPAD_BUTTON_DPAD_UP.0) && n > 0 { self.sel = (self.sel + n - 1) % n; }
                else if b == SDL_GAMEPAD_BUTTON_SOUTH.0 { if let Some(a) = act(self.sel) { return self.activate(a); } }
                else if b == SDL_GAMEPAD_BUTTON_EAST.0 {
                    if let Some(a) = controls.iter().map(|c| c.1).find(|a| matches!(a, Act::Back | Act::Cancel | Act::Quit | Act::Done)) { return self.activate(a); }
                }
            }
            _ => {}
        }
        None
    }
}

/// a "<label>: <path>" line within `max` pixels: as it is, or the label, "…" and the end of the path
fn fit_left(line: &str, width: impl Fn(&str) -> f32, max: f32) -> String {
    if width(line) <= max { return line.to_string(); }
    let (label, path) = match line.find(": ") { Some(i) => (&line[..i + 2], &line[i + 2..]), None => ("", line) };
    let chars: Vec<char> = path.chars().collect();
    for k in 1..chars.len() {
        let s = format!("{label}…{}", chars[k..].iter().collect::<String>());
        if width(&s) <= max { return s; }
    }
    format!("{label}…")
}

/// "Data folder: <path>" for the Ready and Choose screens; the home folder shown as ~ (not on Windows)
fn data_line(root: &std::path::Path, home: Option<&std::path::Path>) -> String {
    let p = match home.filter(|_| !cfg!(windows)).and_then(|h| root.strip_prefix(h).ok()) {
        Some(rel) => format!("~/{}", rel.display()),
        None => root.display().to_string(),
    };
    format!("Data folder: {p}")
}

/// the LAUNCHER_SHOTS folder (test aid; QA X7): inside the data folder only, a relative name below it; None otherwise
fn shots_dir(root: &std::path::Path, d: &str) -> Option<std::path::PathBuf> {
    let p = std::path::Path::new(d);
    if p.components().any(|c| matches!(c, std::path::Component::ParentDir)) { return None; }
    let p = if p.is_absolute() { p.to_path_buf() } else { root.join(p) };
    p.starts_with(root).then_some(p)
}

/// a LAUNCHER_SEQ step (test aid): `@pick:<disc image or folder>` (as the file dialog would give it: on Choose, Discs or an
/// error), `@lang:<0-5 or name>` (Ready: the language button until that language), else a button label (alternatives split
/// by '|', e.g. "Play as EU 1.0|Play as US 1.6")
#[derive(Debug, PartialEq)]
enum SeqStep { Pick(String), Lang(u8), Button(Vec<String>) }

fn seq_step(step: &str) -> SeqStep {
    if let Some(p) = step.strip_prefix("@pick:") { return SeqStep::Pick(p.to_string()); }
    if let Some(l) = step.strip_prefix("@lang:") {
        let l = l.trim();
        let n = l.parse::<u8>().ok().filter(|&n| n < 6)
            .or_else(|| crate::installrec::LANG_NAMES.iter().position(|x| x.eq_ignore_ascii_case(l)).map(|i| i as u8));
        if let Some(n) = n { return SeqStep::Lang(n); }
    }
    SeqStep::Button(step.split('|').map(str::to_string).collect())
}

/// remaining time above which the safe choice is the default (advisor 2026-11-27: 30 minutes)
const LONG_ETA: f64 = 1800.0;

/// the Upscale screen's buttons, the default first. A long estimate puts the safe choice first in both states, also
/// for a run stopped part-way (N150 2026-12-01, 0.2.3: "Continue upscaling" was first at 7.8 h and Enter took it)
fn upscale_buttons(upscaler: bool, partial: bool, texpack_n: usize, pack_pc: bool, eta: Option<Result<f64, String>>) -> Vec<(&'static str, Act)> {
    match eta {
        _ if upscaler && partial => match eta {
            None => vec![("Not now", Act::Later)],
            Some(Err(_)) => vec![("Continue", Act::Later)],
            Some(Ok(t)) if t > LONG_ETA => vec![("Not now", Act::Later), ("Continue upscaling", Act::Upscale)],
            Some(Ok(_)) => vec![("Continue upscaling", Act::Upscale), ("Not now", Act::Later)],
        },
        // a pack made for the PC colours: Modern ("PS1 colours") does not use it, so the upscale is offered again for them
        // (Keep stays the default; 2026-12-02)
        _ if texpack_n > 0 && pack_pc && upscaler => vec![("Keep", Act::Keep), ("Upscale again", Act::Upscale), ("Original", Act::Original)],
        _ if texpack_n > 0 => vec![("Keep", Act::Keep), ("Original", Act::Original)],
        _ if upscaler => match eta {
            None => vec![("Skip", Act::Skip)],
            Some(Err(_)) => vec![("Continue", Act::Continue)],
            Some(Ok(t)) if t > LONG_ETA => vec![("Skip", Act::Skip), ("Upscale", Act::Upscale)],
            Some(Ok(_)) => vec![("Upscale", Act::Upscale), ("Skip", Act::Skip)],
        },
        _ => vec![("Continue", Act::Continue)],
    }
}

/// a run stopped part-way: the cfg says so and the pack has textures (a stale `partial` with an empty pack, as on the
/// N150 after an earlier test, is a fresh start)
fn partial_state(cfg_partial: bool, texpack_n: usize) -> bool { cfg_partial && texpack_n > 0 }

/// the selection after the buttons may have changed: the first (the default) on a change, else kept
fn sel_after(prev: &[Act], now: &[Act], sel: usize) -> usize { if prev != now { 0 } else { sel } }

/// "about 1 GB" / "about 50 MB": the pack size from the padded texels of the workload (measured 2026-12-02: the PC
/// pack 34.1 bytes and a PS1 pack 34.5 bytes per padded texel; 35 with a margin)
fn disk_text(texels: f64) -> String {
    let b = texels * 35.0;
    if b >= 0.95e9 { format!("about {} GB", format!("{:.1}", b / 1e9).trim_end_matches(".0")) }
    else { format!("about {} MB", (((b / 1e6) / 10.0).round() * 10.0).max(10.0)) }
}

/// opens the window and runs the setup screens
pub fn run(paths: &Paths) -> Outcome {
    let g = match Gfx::new() { Ok(g) => g, Err(e) => { eprintln!("[launcher] no window: {e}"); return Outcome::Quit; } };
    let mut app = App { g, paths, screen: Screen::Choose, sel: 0, bg: None, logo: None, frame: None,
        prog: Arc::new(Mutex::new(Progress::default())), ps1_import: false, art_done: Arc::new(Mutex::new(None)), child: Arc::new(Mutex::new(None)), cancel: Default::default(),
        t0: std::time::Instant::now(), texpack_n: 0, upscaler: false, bench: Arc::new(Mutex::new(None)), bench_started: false, partial: false, pack_pc: false, last_acts: Vec::new(), screen_t: std::time::Instant::now(), frames: 0, shot_n: 0, auto: 0, langs: Vec::new(), lang: None, adding: false, seq_at: 0,
        ret: Screen::Choose, tool_status: Arc::new(Mutex::new(None)), checking: false, pick_tool: None, build_failed: false, ask_look: crate::look::asks(paths),
        speed: Speed::default(), slow: false };
    // test aid: LAUNCHER_PICK=<iso or folder> picks the disc at once
    if let Ok(p) = std::env::var("LAUNCHER_PICK") { app.picked(p); }
    // --setup on an installed game: its picture and title art are there already
    if paths.game_root().join("ScrnBgEn.bmp").is_file() { app.load_bg_from_game(); }
    app.load_art();
    // an update (DM 2026-12-02): the disc files are installed (installed_ok also migrates an older install into the disc
    // stores), but the game is not built from this source or for this base disc: build at once, no disc needed. Not with
    // a disc picked on the command line (LAUNCHER_PICK).
    if app.screen == Screen::Choose && Cfg::load(&paths.cfg).get("setup") == Some("done") && installed_ok(paths, &Cfg::load(&paths.cfg))
        && !(crate::build::built_ok(paths) && crate::setup::built_for_base(paths)) {
        eprintln!("[launcher] installed game files found, the game is not built for them: building");
        app.start_build();
    }
    // test aid: with LAUNCHER_SEQ an installed and built game opens on Ready (main does not start it), so a sequence can
    // reach Discs and the language button
    if app.screen == Screen::Choose && std::env::var_os("LAUNCHER_SEQ").is_some() && Cfg::load(&paths.cfg).get("setup") == Some("done")
        && installed_ok(paths, &Cfg::load(&paths.cfg)) && crate::build::built_ok(paths) && crate::setup::built_for_base(paths) {
        eprintln!("[launcher] test: installed and built: Ready");
        app.go(Screen::Ready);
    }
    // everything is there but the answer to the first question (the window was closed on it)
    if app.screen == Screen::Choose && app.ask_look && Cfg::load(&paths.cfg).get("setup") == Some("done")
        && installed_ok(paths, &Cfg::load(&paths.cfg)) && crate::build::built_ok(paths) && crate::setup::built_for_base(paths) { app.go(Screen::Look); }
    let mut ev: SDL_Event = unsafe { std::mem::zeroed() };
    loop {
        if unsafe { SDL_WaitEventTimeout(&mut ev, 33) } {
            if let Some(o) = app.event(&mut ev) { return o; }
            while unsafe { SDL_PollEvent(&mut ev) } { if let Some(o) = app.event(&mut ev) { return o; } }
        }
        // test aid: LAUNCHER_CANCEL_AFTER=<s> presses Cancel after that long on the upscaling screen (before the
        // LAUNCHER_SEQ branch, whose `continue` skipped it: N150 pass 3b, 2026-12-07)
        if app.screen == Screen::Upscaling {
            if let Some(lim) = std::env::var("LAUNCHER_CANCEL_AFTER").ok().and_then(|v| v.parse::<f32>().ok()) {
                if app.screen_t.elapsed().as_secs_f32() > lim { eprintln!("[launcher] test: cancel after {lim} s"); if let Some(o) = app.activate(Act::Cancel) { return o; } }
            }
        }
        // test aid: LAUNCHER_AUTOPRESS=1 presses the first (or a LAUNCHER_PREFER) button of every screen after 40 frames on it
        if std::env::var("LAUNCHER_AUTOPRESS").is_ok() {
            app.auto = if app.screen == Screen::Building { 0 } else { app.auto + 1 };   // never the slow download's Open folder
            // a failed build ends the test there (N150 S5-10: pressing Retry every 1.4 s hid the error in a loop)
            if app.auto >= 40 && autopress_stops(&app.screen, app.build_failed) { eprintln!("[launcher] test: the build failed, stopping (no automatic Retry)"); return Outcome::Quit; }
            // not while the GPU speed test runs; LAUNCHER_PREFER=<label>,<label>.. presses a listed button instead of the first
            let measuring = app.screen == Screen::Upscale && app.upscaler && app.eta().is_none();
            if measuring { app.auto = 0; }
            let pref = std::env::var("LAUNCHER_PREFER").unwrap_or_default();
            // LAUNCHER_SEQ=<step>;<step>.. (test aid, see seq_step): a step 40 frames after the screen appeared or after the
            // previous step; an installed and built game opens on Ready instead of starting (Discs, languages)
            if let Ok(seq) = std::env::var("LAUNCHER_SEQ") {
                let steps: Vec<&str> = seq.split(';').filter(|x| !x.is_empty()).collect();
                if app.auto == 40 && app.screen != Screen::Upscaling && !app.controls().is_empty() {
                    let Some(step) = steps.get(app.seq_at) else { eprintln!("[launcher] test: sequence done"); return Outcome::Quit };
                    app.seq_at += 1;
                    eprintln!("[launcher] test: step {} {step:?}", app.seq_at);
                    app.auto = 0;   // a step that keeps the screen (a language) still lets the next one run
                    match seq_step(step) {
                        SeqStep::Pick(p) => { app.picked(p); continue; }
                        SeqStep::Lang(n) => {
                            for _ in 0..6 {
                                if app.lang == Some(n) || app.screen != Screen::Ready || !app.langs.contains(&n) { break; }
                                if let Some(o) = app.activate(Act::Language) { return o; }
                            }
                            if app.lang != Some(n) { eprintln!("[launcher] test: language {n} not offered here (offered {:?}, screen {:?})", app.langs, app.screen); return Outcome::Quit; }
                        }
                        SeqStep::Button(alts) => match app.controls().iter().find(|(l, _, _)| alts.iter().any(|x| x == l)).map(|c| c.1) {
                            Some(a) => { if let Some(o) = app.activate(a) { return o; } }
                            None => { eprintln!("[launcher] test: no button {step:?} on this screen: {:?}", app.controls().iter().map(|b| b.0.clone()).collect::<Vec<_>>()); return Outcome::Quit; }
                        },
                    }
                }
                let picked = PICKED.lock().ok().and_then(|mut g| g.take());
                if let Some(p) = picked { app.picked(p); }
                app.poll();
                app.draw();
                continue;
            }
            let cs = app.controls();
            let pick = cs.iter().find(|(l, _, _)| pref.split(',').any(|p| !p.is_empty() && p.trim() == l)).or(cs.first()).map(|c| c.1);
            if app.auto == 40 && app.screen != Screen::Upscaling { if let Some(a) = pick { if let Some(o) = app.activate(a) { return o; } } }
        }
        let picked = PICKED.lock().ok().and_then(|mut g| g.take());
        if let Some(p) = picked { app.picked(p); }
        app.poll();
        app.draw();
    }
}

/// after a completed upscale into `new` (a pack for the PS1 colours that replaces the PC-colour pack at `current`): `current`
/// renamed to <current>-pc-old, `new` renamed to `current`, then <current>-pc-old deleted. Never two folders named
/// `current` at once; a failed second rename undoes the first. A failed delete of the old folder is not an error
/// (Ok(Some(message))). Drafted by the local model; review: Path has no with_suffix, paths in the errors, std only.
fn swap_in_pack(current: &std::path::Path, new: &std::path::Path) -> Result<Option<String>, String> {
    let name = current.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let old = current.with_file_name(format!("{name}-pc-old"));
    let _ = std::fs::remove_dir_all(&old);   // a leftover of an earlier, interrupted swap
    std::fs::rename(current, &old).map_err(|e| format!("{} -> {}: {e}", current.display(), old.display()))?;
    if let Err(e) = std::fs::rename(new, current) {
        return Err(match std::fs::rename(&old, current) {
            Ok(()) => format!("{} -> {}: {e}", new.display(), current.display()),
            Err(e2) => format!("{} -> {}: {e}; restoring {} failed: {e2}", new.display(), current.display(), old.display()),
        });
    }
    Ok(std::fs::remove_dir_all(&old).err().map(|e| format!("{} could not be deleted: {e}", old.display())))
}

/// test aid LAUNCHER_AUTOPRESS: a screen it must not press through (a failed build's Retry would start the build again)
fn autopress_stops(screen: &Screen, build_failed: bool) -> bool { matches!(screen, Screen::Error(_)) && build_failed }

#[cfg(test)]
mod upscale_offer_tests {
    use super::*;
    fn first(v: Vec<(&'static str, Act)>) -> Act { v[0].1 }

    /// the safe choice is the default above 30 minutes, also for a run stopped part-way (N150 0.2.3)
    #[test]
    fn pc_pack_offers_ps1_upscale() {
        let labels = |v: Vec<(&'static str, Act)>| v.into_iter().map(|b| b.0).collect::<Vec<_>>();
        assert_eq!(labels(upscale_buttons(true, false, 5, true, None)), ["Keep", "Upscale again", "Original"]);
        assert_eq!(labels(upscale_buttons(true, false, 5, false, None)), ["Keep", "Original"]);
        assert_eq!(labels(upscale_buttons(false, false, 5, true, None)), ["Keep", "Original"]);
    }

    #[test]
    fn swap_in_pack_replaces_the_pack() {
        let d = std::env::temp_dir().join(format!("rn-swap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let (cur, new) = (d.join("texpack"), d.join("texpack-ps1"));
        std::fs::create_dir_all(&cur).unwrap(); std::fs::create_dir_all(&new).unwrap();
        std::fs::write(cur.join("a.rgba"), "").unwrap(); std::fs::write(new.join("b.rgba"), "").unwrap(); std::fs::write(new.join("colour.txt"), "ps1").unwrap();
        assert_eq!(swap_in_pack(&cur, &new), Ok(None));
        assert!(cur.join("b.rgba").is_file() && cur.join("colour.txt").is_file() && !cur.join("a.rgba").exists());
        assert!(!new.exists() && !d.join("texpack-pc-old").exists());
        // no new pack: an error, the old pack stays where it was
        assert!(swap_in_pack(&cur, &new).is_err());
        assert!(cur.join("b.rgba").is_file());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn fit_left_keeps_the_label_and_the_end() {
        let w = |s: &str| s.chars().count() as f32;   // one unit per character
        assert_eq!(fit_left("Data folder: C:\\a\\b", w, 40.0), "Data folder: C:\\a\\b", "fits: unchanged");
        let long = "Data folder: C:\\rn test\\Bob's stuff\\renowhere-data";
        let s = fit_left(long, w, 30.0);
        assert!(w(&s) <= 30.0 && s.starts_with("Data folder: …") && long.ends_with(&s["Data folder: …".len()..]), "{s}");
        assert!(w(&fit_left(long, w, 31.0)) > w(&s), "as much of the end as fits");
        assert_eq!(fit_left("Build files: x", w, 5.0), "Build files: …", "nothing of the path fits");
    }

    #[test]
    fn autopress_stops_after_a_failed_build() {
        assert!(autopress_stops(&Screen::Error("cargo failed".into()), true));
        assert!(!autopress_stops(&Screen::Error("disc not found".into()), false));
        assert!(!autopress_stops(&Screen::Building, true));
        assert!(!autopress_stops(&Screen::Ready, false));
    }

    #[test]
    fn long_estimate_defaults_to_the_safe_choice() {
        assert_eq!(first(upscale_buttons(true, true, 5, false, Some(Ok(28_000.0)))), Act::Later, "partial, 7.8 h: Not now first");
        assert_eq!(first(upscale_buttons(true, true, 5, false, Some(Ok(600.0)))), Act::Upscale, "partial, 10 min: Continue first");
        assert_eq!(first(upscale_buttons(true, false, 0, false, Some(Ok(28_000.0)))), Act::Skip);
        assert_eq!(first(upscale_buttons(true, false, 0, false, Some(Ok(600.0)))), Act::Upscale);
        assert_eq!(first(upscale_buttons(true, false, 0, false, None)), Act::Skip, "while measuring only Skip");
        assert_eq!(first(upscale_buttons(true, false, 7, false, Some(Ok(600.0)))), Act::Keep);
    }

    #[test]
    fn data_folder_line() {
        let home = std::path::Path::new("/home/ann");
        if !cfg!(windows) {
            assert_eq!(data_line(std::path::Path::new("/home/ann/.local/share/renowhere"), Some(home)), "Data folder: ~/.local/share/renowhere");
        }
        assert_eq!(data_line(std::path::Path::new("/games/rn/renowhere-data"), Some(home)), "Data folder: /games/rn/renowhere-data");
        assert_eq!(data_line(std::path::Path::new("/games/rn/renowhere-data"), None), "Data folder: /games/rn/renowhere-data");
    }

    #[test]
    fn launcher_shots_stay_in_the_data_folder() {
        let r = std::path::Path::new("/data/rn");
        assert_eq!(shots_dir(r, "/data/rn/shots"), Some("/data/rn/shots".into()));
        assert_eq!(shots_dir(r, "shots"), Some("/data/rn/shots".into()));
        assert_eq!(shots_dir(r, "/tmp/x"), None);
        assert_eq!(shots_dir(r, "/data/rn/../x"), None);
        assert_eq!(shots_dir(r, "../x"), None);
    }

    #[test]
    fn launcher_seq_steps() {
        assert_eq!(seq_step("@pick:/d/eu.iso"), SeqStep::Pick("/d/eu.iso".into()));
        assert_eq!(seq_step("@pick:C:\\discs\\a b.cue"), SeqStep::Pick("C:\\discs\\a b.cue".into()));
        assert_eq!(seq_step("@lang:2"), SeqStep::Lang(2));
        assert_eq!(seq_step("@lang:Français"), SeqStep::Lang(1));
        assert_eq!(seq_step("@lang:nederlands"), SeqStep::Lang(5));
        assert_eq!(seq_step("@lang:9"), SeqStep::Button(vec!["@lang:9".into()]));
        assert_eq!(seq_step("Play as EU 1.0|Play as US 1.6"), SeqStep::Button(vec!["Play as EU 1.0".into(), "Play as US 1.6".into()]));
        assert_eq!(seq_step("Discs…"), SeqStep::Button(vec!["Discs…".into()]));
    }

    #[test]
    fn empty_partial_is_a_fresh_start() {
        assert!(!partial_state(true, 0), "upscale=partial with an empty pack (N150 home after a test)");
        assert!(partial_state(true, 356) && !partial_state(false, 356));
    }

    #[test]
    fn selection_resets_when_the_buttons_change() {
        let measuring = [Act::Skip];
        let answer = [Act::Skip, Act::Upscale];
        assert_eq!(sel_after(&measuring, &answer, 1), 0);
        assert_eq!(sel_after(&answer, &answer, 1), 1, "unchanged buttons keep the selection");
    }

    #[test]
    fn disk_from_the_workload() {
        assert_eq!(disk_text(29_209_952.0), "about 1 GB", "the PC disc (pack 996 MB)");
        assert_eq!(disk_text(1_530_208.0), "about 50 MB", "the level-4 PS1 subset (pack 53 MB)");
        assert_eq!(disk_text(60_000_000.0), "about 2.1 GB");
        assert_eq!(disk_text(1000.0), "about 10 MB");
    }
}

#[cfg(test)]
mod speed_test {
    use super::{download_text, Speed};
    #[test]
    fn speed_and_time_left() {
        let mut s = Speed::default();
        assert_eq!(s.rate(), None);
        // 0.5 MB/s for 20 s, looked at 60 times a second
        for i in 0..1200u64 { s.add(i as f64 / 60.0, "a", i * 500_000 / 60); }
        assert!((s.rate().unwrap() - 5e5).abs() < 1e4, "{:?}", s.rate());
        assert!(s.seen.len() < 40);
        assert!(s.slow(570_000_000));
        assert!(!s.slow(50_000_000), "soon done all the same");
        assert!(!s.slow(0), "an unknown size");
        assert_eq!(download_text(120_000_000, 570_000_000, Some(2.5e6)), "120 / 570 MB, 2.5 MB/s, about 3 min left");
        assert_eq!(download_text(0, 570_000_000, Some(40_000.0)), "0 / 570 MB, 40 KB/s, about 4 h left");
        assert_eq!(download_text(1_000_000, 570_000_000, None), "1 / 570 MB");
        assert_eq!(download_text(1_000_000, 570_000_000, Some(0.0)), "1 / 570 MB, waiting for the server");
        // another file, and a download that began anew, start over
        s.add(21.0, "b", 5);
        assert_eq!(s.seen.len(), 1);
        s.add(22.0, "b", 9);
        s.add(23.0, "b", 1);
        assert_eq!(s.seen.len(), 1);
        // fast: no hint, however much is left
        let mut f = Speed::default();
        for i in 0..40u64 { f.add(i as f64, "a", i * 5_000_000); }
        assert!(!f.slow(u64::MAX / 2));
    }
}
