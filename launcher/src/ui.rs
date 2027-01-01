//! The setup screens: what each shows, its buttons and its work. The look is the game's title menu: one
//! gold-framed panel in the warehouse, words instead of button boxes, the chosen word yellow. Which art, colours and names
//! = theme.rs, the texts in six languages = text.rs, drawing = gfx.rs.
use crate::gameart::ArtSet;
use crate::gfx::{wrap, Al, Device, Gfx, LINE};
use crate::text::{self, tr, trf};
use crate::theme::THEME;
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
enum Screen { Choose, Copying, Building, Upscale, Model, Downloading, Upscaling, Look, Ready, Discs, Error(String), OwnTools }

#[derive(Clone, Copy, PartialEq, Debug)]
enum Act { PickIso, PickFolder, Quit, Keep, Original, Upscale, Skip, Continue, Cancel, Play, Back, Download, PickModel, Later, Language, Discs, SwitchBase, RemoveOther,
           OwnTools, Toggle(usize), PickTool(usize), Test, Done, Retry, OpenDownloads, Modern, OldLook }

/// the Ready screen's language word, in the language it names (installrec::LANG_NAMES order)
const LANG_WORDS: [&str; 6] = ["Language: English", "Langue: Français", "Sprache: Deutsch", "Idioma: Español", "Lingua: Italiano", "Taal: Nederlands"];

/// the file / folder dialog result (the dialog callback may run on another thread)
static PICKED: Mutex<Option<String>> = Mutex::new(None);

unsafe extern "C" fn dialog_cb(_ud: *mut c_void, list: *const *const c_char, _filter: c_int) {
    if list.is_null() || (*list).is_null() { return; }
    let p = CStr::from_ptr(*list).to_string_lossy().into_owned();
    if let Ok(mut g) = PICKED.lock() { *g = Some(p); }
}

/// the middle of the panel and the width its texts may take
const CX: f32 = 640.0;
const TEXT_W: f32 = 900.0;
/// the first row under the heading, and the top of the lowest row of words
const TOP: f32 = 292.0;
const WORDS: f32 = 526.0;
/// the middles of the two answers to the first question
const LOOK: [f32; 2] = [410.0, 870.0];
/// sizes of the texts (units per texel), the largest that fits is taken
const BODY: [f32; 4] = [2.0, 1.875, 1.625, 1.5];
const WORD: [f32; 4] = [2.5, 2.25, 2.0, 1.75];

/// the top of row i of the Own tools screen
fn own_row_y(i: usize) -> f32 { TOP - 6.0 + i as f32 * 31.0 }

const SLOW_HELP: &str = "Your browser may be faster: Open folder, the links are in MISSING.txt there. Put the finished file into that folder, and the setup goes on with it by itself.";
const OWN_HELP: &str = "Use tools you installed yourself instead of downloading them. A version other than the pinned one is allowed; the build warns about it.";

/// the steps of a build as shown, and the step of a driver stage (build.rs)
const STEPS: [&str; 6] = ["Download tools", "Unpack tools", "Read the game", "Generate code", "Compile", "Install"];
fn step_of(stage: &str) -> Option<usize> {
    Some(match stage { "fetch" => 0, "unpack" | "rust" => 1, "decompile" => 2, "gen" => 3, "cargo" => 4, "install" | "cleanup" => 5, _ => return None })
}

type Rect = (f32, f32, f32, f32);

struct App<'a> {
    g: Gfx,
    paths: &'a Paths,
    screen: Screen,
    sel: usize,
    /// the actions of the buttons last shown (the selection resets when they change)
    last_acts: Vec<Act>,
    /// the art on screen is the game's own (from the disc)
    original: bool,
    prog: Shared,
    /// the running copy is the PS1 disc import ("PS1 sounds"): when it ends the setup is done
    ps1_import: bool,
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
    /// the sharp logo is not there yet; last looked for
    logo_waits: Option<std::time::Instant>,
    /// what an error came from: a translated hint above the message
    hint: Option<&'static str>,
    /// what the player used last (the button prompts follow it)
    device: Device,
    /// the pad's left stick is held in a direction (one step per push)
    stick: bool,
    /// since when the current word is chosen (it blinks from there on)
    sel_t: (usize, std::time::Instant),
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
                s += ", ";
                s += &if left < 60.0 { tr("less than a minute left").to_string() } else if left < 5400.0 { trf("about {0} min left", &[&(left / 60.0).round()]) } else { trf("about {0} h left", &[&(left / 3600.0).round()]) };
            }
        }
        Some(_) if done < total => { s += ", "; s += tr("waiting for the server"); }
        _ => {}
    }
    s
}

impl<'a> App<'a> {
    fn go(&mut self, s: Screen) {
        let s = if s == Screen::Ready && self.ask_look { Screen::Look } else { s };
        let name = |s: &Screen| match s { Screen::Error(m) => format!("Error({m})"), Screen::Choose => "Choose".into(), Screen::Look => "Look".into(), Screen::Copying => "Copying".into(), Screen::Building => "Building".into(), Screen::Upscale => "Upscale".into(), Screen::Model => "Model".into(), Screen::Downloading => "Downloading".into(), Screen::Upscaling => "Upscaling".into(), Screen::Ready => "Ready".into(), Screen::Discs => "Discs".into(), Screen::OwnTools => "OwnTools".into() };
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
            self.texpack_n = texpack_count(self.paths);
            self.speak();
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
        if !matches!(s, Screen::Error(_)) { self.hint = None; }
        self.screen = s;
        self.sel_t = (0, std::time::Instant::now());
        self.screen_t = std::time::Instant::now();
        self.sel = 0;
        self.frames = 0;
        self.auto = 0;
    }

    /// the launcher's language: the one saved with the game (its config.pc in the save folder), else the computer's
    fn speak(&self) {
        text::set(std::env::var("LAUNCHER_LANG").ok().and_then(|v| v.parse().ok())
            .or_else(|| std::fs::read(self.paths.saves.join("config.pc")).ok()?.get(8).copied()).unwrap_or_else(text::system));
    }

    /// the original look from the game's files, once they are there
    fn use_art(&mut self, pack: Option<Vec<u8>>, exe: Option<Vec<u8>>) {
        if self.original { return; }
        let (Some(p), Some(e)) = (pack, exe) else { return };
        match ArtSet::from_game(&p, &e, &THEME) {
            Some(a) => { self.g.set_art(a); self.original = true; self.load_logo(); }
            None => eprintln!("[launcher] the title art of this disc was not recognised: the launcher's own art stays"),
        }
    }
    /// the traced logo in the language of the game, for this window
    fn load_logo(&mut self) {
        let logo = crate::titlelogo::load(&self.paths.root, text::lang(), self.g.lines() > 1200);
        self.g.set_sharp_logo(logo.as_ref());
        self.logo_waits = logo.is_none().then(std::time::Instant::now);
    }
    fn load_art(&mut self) {
        let d = self.paths.game_root();
        self.use_art(std::fs::read(d.join(THEME.pack)).ok(), std::fs::read(d.join(THEME.exe)).ok());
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
    /// The label is the English one (the test aids name buttons by it); it is translated where it is drawn.
    fn controls(&self) -> Vec<(&'static str, Act, Rect)> {
        let mut out = Vec::new();
        if self.screen == Screen::OwnTools {
            let own = crate::owntools::load(&Cfg::load(&self.paths.cfg));
            for (i, o) in own.iter().enumerate() {
                let y = own_row_y(i);
                out.push((if o.on { "On" } else { "Off" }, Act::Toggle(i), (190.0, y, 66.0, 30.0)));
                out.push(("Folder…", Act::PickTool(i), (970.0, y, 120.0, 30.0)));
            }
        }
        let bs = self.buttons();
        let (_, rects) = self.word_rows(&bs.iter().map(|b| b.0).collect::<Vec<_>>());
        out.extend(bs.iter().zip(rects).map(|(b, r)| (b.0, b.1, r)));
        if self.screen == Screen::Look { for (c, x) in out.iter_mut().zip(LOOK) { c.2 .0 = x - c.2 .2 / 2.0; } }
        out
    }

    /// the places of the words at the foot of the panel: one row, or two when they do not fit one, in the largest size that
    /// does; the first word stays the first
    fn word_rows(&self, labels: &[&'static str]) -> (f32, Vec<Rect>) {
        let words: Vec<String> = labels.iter().map(|l| word(l)).collect();
        let mut best = (WORD[WORD.len() - 1], Vec::new());
        for (rows, k) in WORD[..3].iter().map(|&k| (1, k)).chain(WORD.iter().map(|&k| (2, k))) {
            let gap = 20.0 * k;
            let w: Vec<f32> = words.iter().map(|s| self.g.width(s, k)).collect();
            let split = if rows == 1 { words.len() } else { words.len().div_ceil(2) };
            let len = |r: std::ops::Range<usize>| w[r.clone()].iter().sum::<f32>() + gap * r.len().saturating_sub(1) as f32;
            let fits = len(0..split) <= TEXT_W && len(split..words.len()) <= TEXT_W;
            let mut out = Vec::new();
            for (r, y) in [(0..split, if rows == 1 { WORDS } else { WORDS - 40.0 }), (split..words.len(), WORDS)] {
                let mut x = CX - len(r.clone()) / 2.0;
                for i in r { out.push((x - 10.0, y, w[i] + 20.0, 38.0)); x += w[i] + gap; }
            }
            best = (k, out);
            if fits { break; }
        }
        best
    }

    /// the pack's disk space from the workload (the disc's padded texels)
    fn disk(&self) -> String { disk_text(self.workload().map_or(29_209_952.0, |w| w.2)) }

    fn buttons(&self) -> Vec<(&'static str, Act)> {
        match self.screen {
            Screen::Choose => vec![("Disc image…", Act::PickIso), ("Disc folder…", Act::PickFolder), ("Own tools…", Act::OwnTools), ("Quit", Act::Quit)],
            Screen::Building if self.slow => vec![("Open folder", Act::OpenDownloads)],
            Screen::Copying | Screen::Building => vec![],
            Screen::Upscale => upscale_buttons(self.upscaler, self.partial, self.texpack_n, self.pack_pc, self.eta()),
            Screen::Model => vec![("Download", Act::Download), ("Choose file…", Act::PickModel), ("Skip", Act::Skip)],
            Screen::Downloading => vec![],
            Screen::Upscaling => vec![("Cancel", Act::Cancel)],
            Screen::Look => vec![("Modern", Act::Modern), ("Original (1999)", Act::OldLook)],
            // the Europe edition asks for its language itself; the US one with the other disc's languages is told here
            Screen::Ready if !self.langs.is_empty() => vec![("Play", Act::Play),
                (self.lang.and_then(|l| LANG_WORDS.get(l as usize).copied()).unwrap_or("Language"), Act::Language), ("Discs…", Act::Discs), ("Quit", Act::Quit)],
            Screen::Ready => vec![("Play", Act::Play), ("Discs…", Act::Discs), ("Quit", Act::Quit)],
            // the imported PC discs: add one; with two, play as the other (a rebuild follows) or remove the other
            Screen::Discs => {
                let mut v = vec![("Add disc image…", Act::PickIso), ("Add disc folder…", Act::PickFolder)];
                if let Some(o) = self.other_disc() {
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

    /// the heading and the text of the screen, in the player's language
    fn heading_body(&self) -> (String, String) {
        let up = "Sharper textures";
        let (h, b): (&'static str, String) = match &self.screen {
            Screen::Choose => ("", trf("Choose your {0} PC CD: its disc image (.iso, .bin or .cue) or the folder of the inserted disc. You can also drop it on this window. The files are copied once; nothing is sent anywhere.", &[&THEME.game])),
            Screen::Copying => ("Copying the game files", String::new()),
            Screen::Building => ("Building the game", tr("Once only: 10 to 30 minutes, with tools from their official sites.").into()),
            Screen::Upscale if self.upscaler && self.partial => (up, match self.eta() {
                None => tr("An earlier upscaling run stopped part-way. Measuring this computer's graphics card…").into(),
                Some(Err(e)) => trf("Upscaling cannot continue on this computer ({0}). The textures done so far stay in use.", &[&e]),
                Some(Ok(t)) => trf("An earlier upscaling run stopped part-way ({0} textures done). The rest takes {1} on this computer. The game uses every finished texture already.", &[&self.texpack_n, &eta_text(t)]),
            }),
            Screen::Upscale if self.texpack_n > 0 && self.pack_pc && self.upscaler && !self.partial => (up, trf(
                "Your texture pack ({0} textures) was made for the PC colours. The Modern look uses the PlayStation's colours and leaves it out. Upscale again for them ({1}), keep the pack for the PC colours, or play with the original textures?",
                &[&self.texpack_n, &match self.eta() { None => tr("measuring this computer's speed…").to_string(), Some(Err(_)) => tr("not possible on this computer").to_string(), Some(Ok(t)) => trf("{0} and {1} of disk space", &[&eta_text(t), &self.disk()]) }])),
            Screen::Upscale if self.texpack_n > 0 => (up, trf("A texture pack is already installed ({0} textures). Keep it, or play with the original textures?", &[&self.texpack_n])),
            Screen::Upscale if self.upscaler => (up, match self.eta() {
                None => tr("Upscale the game's textures 4x on this computer's graphics card? Measuring its speed…").into(),
                Some(Err(e)) => trf("Upscaling needs a graphics card this computer does not offer ({0}). The game runs with its original textures.", &[&e]),
                Some(Ok(t)) if t > LONG_ETA => trf("Upscale the game's textures 4x on this computer's graphics card? It would take {0} here ({1} of disk space). You can stop at any time and continue later with {2}; finished textures are used at once, level by level.", &[&eta_text(t), &self.disk(), &THEME.setup]),
                Some(Ok(t)) => trf("Upscale the game's textures 4x on this computer's graphics card? It takes {0} here and {1} of disk space. You can also do it later with {2}.", &[&eta_text(t), &self.disk(), &THEME.setup]),
            }),
            Screen::Upscale => (up, tr("Upscaling on this computer is not available in this build yet. The game runs with its original textures.").into()),
            Screen::Model => ("Upscaling model", tr("Upscaling uses the 4x-UltraSharp model by Kim2091 (huggingface.co/Kim2091/UltraSharp), licensed CC BY-NC-SA 4.0: free for non-commercial use with credit to its author. The launcher downloads it once (67 MB) and checks it.").into()),
            Screen::Downloading => ("Downloading the model", String::new()),
            Screen::Upscaling => ("Upscaling textures", String::new()),
            Screen::Look => (crate::look::QUESTION, tr(crate::look::LATER).into()),
            Screen::Ready => ("Ready to play", trf("From now on {0} starts the game at once. To change these choices, run {1}.", &[&THEME.app, &THEME.setup])),
            Screen::Discs => ("Game discs", tr(if self.other_disc().is_some() { "The languages and loading screens of both discs are used. Playing as the other disc builds the game again (a few minutes)." }
                else { "Add the other PC disc for its languages; its files are checked and kept next to this one's." }).into()),
            Screen::Error(_) => ("Something went wrong", {
                let missing = self.build_failed && self.prog.lock().map(|g| !g.missing.is_empty()).unwrap_or(false);
                tr(if missing { "Put the missing files into the downloads folder (MISSING.txt there lists their checksums and official links), or choose your own tools; then try again." }
                   else { self.hint.unwrap_or("") }).into()
            }),
            Screen::OwnTools => ("Own tools", String::new()),
        };
        // the only heading with a value
        if self.screen == Screen::Choose { return (trf("Welcome to {0}", &[&THEME.app]), b); }
        (tr(h).to_string(), b)
    }

    /// an error's own message (English, with names and paths); a failed download: short, with the missing files (the
    /// driver's full message is in the log)
    fn error_detail(&self, m: &str) -> String {
        let missing = if self.build_failed { self.prog.lock().map(|g| g.missing.clone()).unwrap_or_default() } else { vec![] };
        if missing.is_empty() { m.to_string() } else { format!("{}. {} {}", m.split(" (").next().unwrap_or(m), tr("Missing:"), missing.join(", ")) }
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
            Err(m) => { self.hint = Some("This is not the right PC CD, or it cannot be read. Choose its disc image or its folder again."); self.go(Screen::Error(m)) }
            Ok(disc) => {
                self.use_art(read_source_file(&src, THEME.pack), read_source_file(&src, THEME.exe));   // the original look from here on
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
                let shown = tr(label);
                // exit code 3 of the upscaler: no suitable GPU (software renderer / none)
                if let Ok(mut g) = prog.lock() { g.file = shown.into(); g.done = 0; g.total = 0; }
                let r = (|| -> Result<(), String> {
                    let mut ch = c.stdout(Stdio::piped()).spawn().map_err(|e| format!("{label}: the program did not start ({e})"))?;
                    let out = ch.stdout.take();
                    if let Ok(mut s) = slot.lock() { *s = Some(ch); }
                    if let Some(out) = out {
                        let t0 = std::time::Instant::now();
                        let mut levels = String::new();
                        for line in BufReader::new(out).lines().map_while(Result::ok) {
                            match line.split_whitespace().collect::<Vec<_>>()[..] {
                                ["level", d, t] => levels = format!(", {}", trf("levels done: {0} of {1}", &[&d, &t])),
                                ["progress", d, t] => if let (Ok(d), Ok(t), Ok(mut g)) = (d.parse::<u64>(), t.parse::<u64>(), prog.lock()) {
                                    g.done = d; g.total = t;
                                    // remaining time from the measured throughput of this phase
                                    let left = if d > 0 && t > d { let s = t0.elapsed().as_secs_f64() / d as f64 * (t - d) as f64; if s > 120.0 { format!(", {}", trf("about {0} min left", &[&(s / 60.0).round()])) } else { format!(", {}", tr("about a minute left")) } } else { String::new() };
                                    g.file = format!("{shown}{levels}{left}");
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

    /// the imported discs for the Discs screen: number, short name, languages, the game runs as it
    fn disc_rows(&self) -> Vec<(String, &'static str, bool)> {
        let Some(r) = InstallRecord::load(&self.paths.record()) else { return Vec::new() };
        let base = r.base_disc().map(|b| b.name.clone()).unwrap_or_default();
        r.discs.iter().map(|d| match edition(&d.name) { Some(e) => (e.short.to_string(), e.languages, d.name == base), None => (d.name.clone(), "", d.name == base) }).collect()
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
                    Ok(()) => { eprintln!("[launcher] language {}", crate::installrec::LANG_NAMES[next as usize]); self.lang = Some(next); self.speak(); self.load_logo(); }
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

    /// worker hand-over: copied -> build -> the upscale question; upscaler exited
    fn poll(&mut self) {
        // a new set of buttons (the speed test's answer, another screen) starts on its first, the default (N150
        // 2026-12-01: a selection kept across a change can turn Enter into another choice)
        let acts: Vec<Act> = self.buttons().iter().map(|b| b.1).collect();
        self.sel = sel_after(&self.last_acts, &acts, self.sel);
        self.last_acts = acts;
        // the sharp logo appears as soon as it is made
        if self.original && self.logo_waits.is_some_and(|t| t.elapsed().as_secs() >= 2) { self.load_logo(); }
        let (d, t, f, stage) = self.prog.lock().map(|p| (p.done, p.total, p.file.clone(), p.stage.clone())).unwrap_or_default();
        if matches!(self.screen, Screen::Building | Screen::Downloading) && (self.screen == Screen::Downloading || stage == "fetch") {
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
                if let Some(e) = err { self.ps1_import = false; self.hint = Some("The disc could not be copied. Check the disc and the free space, then try again."); self.go(Screen::Error(e)); return; }
                if std::mem::take(&mut self.ps1_import) { self.go(Screen::Ready); return; }
                self.load_art();
                crate::logo::begin(self.paths);
                if std::mem::take(&mut self.adding) && crate::build::built_ok(self.paths) && crate::setup::built_for_base(self.paths) {
                    self.go(Screen::Ready);   // an added disc: the base (the game code) is unchanged
                    return;
                }
                if !crate::build::built_ok(self.paths) || !crate::setup::built_for_base(self.paths) {
                    self.start_build();
                    return;
                }
                self.go(Screen::Upscale);
            }
            Screen::Building => {
                let (fin, err) = self.prog.lock().map(|g| (g.finished, g.error.clone())).unwrap_or((true, Some("internal error".into())));
                if !fin { return; }
                if let Some(e) = err {
                    eprintln!("[launcher] build failed: {e}");
                    self.build_failed = true;
                    self.hint = Some("The game could not be built. Try again; if it fails again, your own tools may help.");
                    self.go(Screen::Error(e));
                    return;
                }
                if let Some(id) = InstallRecord::load(&self.paths.record()).and_then(|r| r.base_disc().and_then(|b| crate::setup::disc_of(&b.name)).map(|d| d.id)) {
                    self.set_cfg("built_base", id);
                }
                self.go(Screen::Upscale);
            }
            _ => {}
        }
        self.poll_rest();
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
        let c = &THEME.colours;
        self.g.begin();
        self.g.logo();
        self.g.panel();
        let (head, body) = self.heading_body();
        let k = self.g.fit_k(&head, TEXT_W - 60.0, &WORD);
        self.g.text(&head, CX, 243.0, k, c.sel, Al::Centre);
        let controls = self.controls();
        // where the words begin: everything else ends above them
        let foot = controls.iter().filter(|b| b.2.1 > 470.0).map(|b| b.2.1).fold(WORDS + 34.0, f32::min) - 6.0;
        match self.screen.clone() {
            Screen::Copying | Screen::Upscaling | Screen::Downloading => self.draw_progress(foot),
            Screen::Building => self.draw_building(&body, foot),
            Screen::OwnTools => self.draw_own_tools(foot),
            Screen::Ready => {
                let base = InstallRecord::load(&self.paths.record()).and_then(|r| r.base_disc().map(|d| d.name.clone())).unwrap_or_default();
                let disc = edition(&base).map(|e| e.short.to_string()).unwrap_or(base);
                let tex = if self.texpack_n > 0 { trf("Upscaled ({0})", &[&self.texpack_n]) } else { tr("Original").to_string() };
                let mut rows = vec![(tr("Disc"), disc, c.done)];
                rows.push((tr("Textures"), tex, c.text));
                for (i, (a, v, col)) in rows.iter().enumerate() {
                    let y = TOP - 4.0 + 31.0 * i as f32;
                    let k = self.g.fit_k(a, 230.0, &BODY);
                    self.g.text(a, 200.0, y, k, c.text, Al::Left);
                    let k = self.g.fit_k(v, 640.0, &BODY);
                    self.g.text(v, 440.0, y, k, *col, Al::Left);
                }
                // the folders as rows below them, in the smooth font
                let mut y = TOP - 4.0 + 31.0 * rows.len() as f32;
                for (a, v) in self.folders() {
                    let k = self.g.fit_k(a, 230.0, &BODY);
                    self.g.text(a, 200.0, y, k, c.text, Al::Left);
                    let v = fit_left(&self.g.known(&v), |s| self.g.small_width(19.0, s), 640.0);
                    self.g.small(&v, 440.0, y + 4.0, 19.0, c.small, Al::Left);
                    y += 31.0;
                }
                self.draw_body(&body, y + 4.0, foot, c.small);
            }
            Screen::Choose => {
                self.draw_body(&body, TOP, foot - 26.0, c.text);
                let (a, v) = self.folders().remove(0);
                let l = fit_left(&self.g.known(&format!("{a}: {v}")), |s| self.g.small_width(17.0, s), TEXT_W);
                self.g.small(&l, CX, foot - 24.0, 17.0, c.small, Al::Centre);
            }
            Screen::Discs => {
                let rows = self.disc_rows();
                for (i, (name, langs, base)) in rows.iter().enumerate() {
                    let y = TOP - 4.0 + 58.0 * i as f32;
                    let s = format!("{}. {name}", i + 1);
                    self.g.text(&s, 200.0, y, 2.0, if *base { c.done } else { c.text }, Al::Left);
                    if *base { let l = tr("Played"); let k = self.g.fit_k(l, 260.0, &BODY); self.g.text(l, 1080.0, y, k, c.done, Al::Right); }
                    self.g.small(langs, 238.0, y + 30.0, 17.0, c.small, Al::Left);
                }
                self.draw_body(&body, TOP + 58.0 * rows.len() as f32, foot, c.small);
            }
            Screen::Error(m) => {
                // the hint in the game's letters, the message itself (names, paths) in the smooth font, as large as fits
                let y = if body.is_empty() { TOP + 8.0 } else { self.draw_body(&body, TOP - 4.0, TOP + 88.0, c.text) + 14.0 };
                let m = self.g.known(&self.error_detail(&m));
                let (mut px, mut lines) = (19.0, vec![]);
                for p in [19.0f32, 17.0, 15.0, 13.0] {
                    px = p;
                    lines = wrap(&m, TEXT_W, |s| self.g.small_width(p, s));
                    if lines.len() as f32 * p * 1.35 <= foot - y { break; }
                }
                // still too long: the end is in the log
                let room = ((foot - y) / (px * 1.35)).floor().max(1.0) as usize;
                if lines.len() > room { lines.truncate(room); if let Some(l) = lines.last_mut() { l.push('…'); } }
                for (i, l) in lines.iter().enumerate() { self.g.small(l, CX, y + i as f32 * px * 1.35, px, c.small, Al::Centre); }
            }
            Screen::Look => {
                // the two answers side by side, each with its word below it
                for (x, t) in [(LOOK[0], crate::look::MODERN), (LOOK[1], crate::look::ORIGINAL)] {
                    let (k, lines) = self.g.fit(tr(t), 400.0, foot - 44.0 - TOP, &BODY);
                    for (i, l) in lines.iter().enumerate() { self.g.text(l, x, TOP + i as f32 * LINE * k, k, c.text, Al::Centre); }
                }
                self.draw_body(&body, foot - 36.0, foot, c.small);
            }
            Screen::Upscale | Screen::Model => { self.draw_body(&body, TOP, foot, c.text); }
        }
        self.draw_controls(&controls);
        self.draw_strip(&controls);
        self.shot();
        self.g.present();
    }

    /// a text in the game's letters, centred in the space from y to end; returns where it ends
    fn draw_body(&mut self, s: &str, y: f32, end: f32, c: crate::theme::Rgb) -> f32 {
        let (k, lines) = self.g.fit(s, TEXT_W, end - y, &BODY);
        let h = lines.len() as f32 * LINE * k;
        let y = y + ((end - y - h) / 2.0).clamp(0.0, 24.0);
        for (i, l) in lines.iter().enumerate() { self.g.text(l, CX, y + i as f32 * LINE * k, k, c, Al::Centre); }
        y + h
    }

    /// the data folder in use (DM 2026-12-02: a portable download yields to an older per-user install, so say which folder
    /// it is) and the build files' folder when that is elsewhere. Long paths are shortened from the left where they are
    /// drawn (the end of a path names the folder).
    fn folders(&self) -> Vec<(&'static str, String)> {
        let mut v = vec![(tr("Data folder"), home_short(&self.paths.root, std::env::var_os("HOME").map(std::path::PathBuf::from).as_deref()))];
        let br = crate::build::build_root(self.paths);
        if br != self.paths.root { v.push((tr("Build files"), br.display().to_string())); }
        v
    }

    /// a row of carrots: those before `f` lit, the next one lighting up; None = one light running along the row
    fn draw_carrots(&self, y: f32, f: Option<f32>) {
        const N: usize = 14;
        const DARK: f32 = 0.3;
        for i in 0..N {
            let lit = match f {
                Some(f) => (f * N as f32 - i as f32).clamp(0.0, 1.0),
                None => { let p = (self.t0.elapsed().as_secs_f32() * 0.5) % 2.0; let at = if p < 1.0 { p } else { 2.0 - p } * (N - 1) as f32; (1.6 - (at - i as f32).abs()).clamp(0.0, 1.0) }
            };
            self.g.icon(CX - 434.0 + 62.0 * i as f32, y, 1.875, DARK + (1.0 - DARK) * lit);
        }
    }

    fn draw_progress(&mut self, foot: f32) {
        let c = &THEME.colours;
        let (d, t, f) = self.prog.lock().map(|p| (p.done, p.total, p.file.clone())).unwrap_or_default();
        self.draw_carrots(TOP + 44.0, (t > 0).then(|| d as f32 / t as f32));
        if self.screen == Screen::Upscaling {
            let n = if t == 0 { tr("starting…").to_string() } else { format!("{d} / {t}") };
            self.g.text(&n, CX, TOP + 92.0, 2.5, c.sel, Al::Centre);
            self.draw_body(&f, TOP + 136.0, foot, c.text);
        } else {
            let n = format!("{:.0} / {:.0} MB", d as f64 / 1e6, t as f64 / 1e6);
            self.g.text(&n, CX, TOP + 92.0, 2.5, c.sel, Al::Centre);
            let f = fit_left(&self.g.known(&f), |s| self.g.small_width(18.0, s), TEXT_W);
            self.g.small(&f, CX, TOP + 144.0, 18.0, c.small, Al::Centre);
        }
    }

    /// the build: its steps like the save slots of the title menu (green = done, yellow = now), the carrots for the step
    fn draw_building(&mut self, body: &str, foot: f32) {
        let c = &THEME.colours;
        let (d, t, f, stage, warn) = self.prog.lock().map(|p| (p.done, p.total, p.file.clone(), p.stage.clone(), p.warn.last().cloned())).unwrap_or_default();
        let now = step_of(&stage);
        for (i, s) in STEPS.iter().enumerate() {
            let (x, y) = (200.0 + 450.0 * (i / 3) as f32, TOP - 3.0 + 30.0 * (i % 3) as f32);
            let s = format!("{}. {}", i + 1, tr(s));
            let k = self.g.fit_k(&s, 430.0, &BODY);
            self.g.text(&s, x, y, k, match now { Some(n) if i < n => c.done, Some(n) if i == n => c.sel, _ => c.text }, Al::Left);
        }
        self.draw_carrots(TOP + 96.0, (t > 0).then(|| d as f32 / t as f32));
        let line = if t == 0 { f } else if stage == "fetch" { format!("{f}: {}", download_text(d, t, self.speed.rate())) } else { format!("{f}: {d} / {t}") };
        let line = fit_left(&self.g.known(&line), |s| self.g.small_width(19.0, s), TEXT_W);
        self.g.small(&line, CX, TOP + 134.0, 19.0, c.sel, Al::Centre);
        // a warning about the player's own tools (a version other than the pinned one) takes the place of the text
        match warn {
            // a slow download: the way around it matters more
            _ if self.slow => {
                let ls = wrap(tr(SLOW_HELP), TEXT_W, |s| self.g.small_width(17.0, s));
                for (i, l) in ls.iter().enumerate() { self.g.small(l, CX, TOP + 164.0 + 23.0 * i as f32, 17.0, c.warn, Al::Centre); }
            }
            Some(w) => {
                let mut l = wrap(&self.g.known(&w), TEXT_W, |s| self.g.small_width(16.0, s));
                if l.len() > 4 { l.truncate(4); if let Some(l) = l.last_mut() { l.push('…'); } }
                for (i, l) in l.iter().enumerate() { self.g.small(l, CX, TOP + 164.0 + 22.0 * i as f32, 16.0, c.warn, Al::Centre); }
            }
            None => { self.draw_body(body, TOP + 166.0, foot, c.small); }
        }
    }

    /// the words: the chosen one in the game's yellow, blinking as in its menus (steady in the test aids' pictures)
    fn draw_controls(&mut self, controls: &[(&'static str, Act, Rect)]) {
        let c = &THEME.colours;
        if self.sel_t.0 != self.sel { self.sel_t = (self.sel, std::time::Instant::now()); }
        let (on, off) = THEME.blink;
        let lit = std::env::var_os("LAUNCHER_SHOTS").is_some() || self.sel_t.1.elapsed().as_secs_f32() % (on + off) < on;
        let rows = controls.iter().filter(|b| !matches!(b.1, Act::Toggle(_) | Act::PickTool(_))).map(|b| b.0).collect::<Vec<_>>();
        let (k, _) = self.word_rows(&rows);
        for (i, (label, act, r)) in controls.iter().enumerate() {
            let s = word(label);
            let k = if matches!(act, Act::Toggle(_) | Act::PickTool(_)) { self.g.fit_k(&s, r.2, &BODY) } else { k };
            let idle = if *label == "On" { c.done } else { c.text };
            self.g.text(&s, r.0 + r.2 / 2.0, r.1 + (r.3 - 18.0 * k) / 2.0, k, if i == self.sel && lit { c.sel } else { idle }, Al::Centre);
        }
    }

    /// the foot of the window: what the device in use does here
    fn draw_strip(&mut self, controls: &[(&'static str, Act, Rect)]) {
        let c = &THEME.colours;
        const Y: f32 = 672.0;
        if controls.is_empty() { return; }
        let back = match back_of(controls) { Some(Act::Back | Act::Done) => Some("Back"), Some(Act::Cancel) => Some("Cancel"), Some(_) => Some("Quit"), None => (self.device == Device::Keys).then_some("Quit") };
        let mut x = 1240.0;
        for (which, label) in [(1u8, back), (0, Some("Select"))] {
            let Some(l) = label else { continue };
            let l = tr(l);
            x -= self.g.width(l, 1.875);
            self.g.text(l, x, Y, 1.875, c.small, Al::Left);
            x -= 38.0;
            self.g.prompt(self.device, which, x, Y, 32.0);
            x -= 24.0;
        }
    }

    /// test aid: LAUNCHER_SHOTS=<dir> saves the first frame of every screen (after 30 frames on it) as BMP
    /// (QA X7: only inside the data folder; a relative name is taken there)
    fn shot(&mut self) {
        let Some(d) = std::env::var("LAUNCHER_SHOTS").ok().and_then(|d| shots_dir(&self.paths.root, &d)) else { return };
        if self.frames == 0 { let _ = std::fs::create_dir_all(&d); }
        self.frames += 1;
        if self.frames != 30 { return; }
        let name = d.join(format!("{:02}_{}.bmp", self.shot_n, match self.screen { Screen::Choose => "choose", Screen::Copying => "copying", Screen::Building => "building", Screen::Upscale => "upscale", Screen::Model => "model", Screen::Downloading => "downloading", Screen::Upscaling => "upscaling", Screen::Look => "look", Screen::Ready => "ready", Screen::Discs => "discs", Screen::OwnTools => "owntools", Screen::Error(_) => "error" }));
        self.shot_n += 1;
        let err = || unsafe { CStr::from_ptr(SDL_GetError()).to_string_lossy().into_owned() };
        unsafe {
            let surf = SDL_RenderReadPixels(self.g.ren, std::ptr::null());
            if surf.is_null() { eprintln!("[launcher] screenshot failed: {}", err()); return; }
            if let Ok(c) = std::ffi::CString::new(name.to_string_lossy().into_owned()) { if !SDL_SaveBMP(surf, c.as_ptr()) { eprintln!("[launcher] cannot write {}: {}", name.display(), err()); } }
            SDL_DestroySurface(surf);
        }
    }

    /// the Own tools rows: name, folder, the checked version (or the pinned download), and the selected row's message
    fn draw_own_tools(&mut self, foot: f32) {
        let c = &THEME.colours;
        let own = crate::owntools::load(&Cfg::load(&self.paths.cfg));
        let status = self.tool_status.lock().ok().and_then(|g| g.clone());
        for (i, (t, o)) in crate::owntools::tools().iter().zip(&own).enumerate() {
            let y = own_row_y(i);
            let k = self.g.fit_k(t.label, 230.0, &BODY);
            self.g.text(t.label, 272.0, y, k, if o.on { c.done } else { c.text }, Al::Left);
            // shortened from the left: the end of a path names the tool
            let p = if o.path.is_empty() { tr("not set").to_string() } else { fit_left(&self.g.known(&o.path), |s| self.g.small_width(17.0, s), 270.0) };
            self.g.small(&p, 516.0, y + 5.0, 17.0, if o.on { c.small } else { c.dim }, Al::Left);
            let st = status.as_ref().and_then(|r| r.as_ref().ok()).and_then(|v| v.iter().find(|s| s.key == t.key));
            let (label, col) = match st {
                _ if !o.on => (tr("download").to_string(), c.dim),   // the pinned version is downloaded
                None if self.checking => ("…".to_string(), c.small),
                None => (String::new(), c.small),
                Some(s) if s.status == "ok" => (format!("{} ok", s.version), c.done),
                Some(s) if s.status == "warn" => (format!("{} !", s.version), c.warn),
                Some(_) => (tr("error").to_string(), c.bad),
            };
            self.g.small(&label, 806.0, y + 5.0, 17.0, col, Al::Left);
        }
        // the message: the selected row's check text, a failed check, or the help
        let row = self.controls().get(self.sel).and_then(|(_, a, _)| match a { Act::Toggle(i) | Act::PickTool(i) => Some(*i), _ => None });
        let off = row.and_then(|i| crate::owntools::tools().get(i).zip(own.get(i))).filter(|(_, o)| !o.on).map(|(t, _)| t);
        let help = || (tr(OWN_HELP).to_string(), c.small);
        let (msg, col) = match (&status, off) {
            (_, Some(t)) => (trf("{0}: the build downloads the pinned version {1}. Choose a folder to use your own.", &[&t.label, &t.pinned]), c.small),
            (Some(Err(e)), _) => (e.clone(), c.bad),
            (Some(Ok(v)), _) => match row.and_then(|i| crate::owntools::tools().get(i)).and_then(|t| v.iter().find(|s| s.key == t.key)).filter(|s| !s.text.is_empty()) {
                Some(s) => (s.text.clone(), if s.status == "error" { c.bad } else { c.small }),
                None => help(),
            },
            (None, _) => help(),
        };
        let y = own_row_y(own.len()) + 8.0;
        let room = ((foot - y) / 23.0).floor().max(1.0) as usize;
        let mut ls = wrap(&self.g.known(&msg), TEXT_W, |s| self.g.small_width(17.0, s));
        if ls.len() > room { ls.truncate(room); if let Some(l) = ls.last_mut() { l.push('…'); } }
        for (i, l) in ls.iter().enumerate() { self.g.small(l, CX, y + 23.0 * i as f32, 17.0, col, Al::Centre); }
    }

    /// one event; Some(outcome) closes the window
    fn event(&mut self, ev: &mut SDL_Event) -> Option<Outcome> {
        unsafe { SDL_ConvertEventToRenderCoordinates(self.g.ren, ev); }
        let ty = SDL_EventType(unsafe { ev.r#type });
        let controls = self.controls();
        let rects: Vec<Rect> = controls.iter().map(|c| c.2).collect();
        let n = controls.len();
        let busy = matches!(self.screen, Screen::Copying | Screen::Building | Screen::Downloading);
        let g = &self.g;
        let hit = |x: f32, y: f32| { let (x, y) = g.unit(x, y); rects.iter().position(|(bx, by, bw, bh)| x >= *bx && x < bx + bw && y >= *by && y < by + bh) };
        let act = |i: usize| controls.get(i).map(|c| c.1);
        let back = back_of(&controls);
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
                self.device = Device::Keys;
                let k = unsafe { ev.key.key };
                if k == SDLK_ESCAPE {
                    if let Some(a) = back { return self.activate(a); }
                    if !busy { return Some(Outcome::Quit); }
                }
                else if k == SDLK_TAB && n > 0 { self.sel = (self.sel + if unsafe { ev.key.r#mod } & SDL_KMOD_SHIFT != 0 { n - 1 } else { 1 }) % n; }
                else if k == SDLK_RIGHT { self.sel = step_to(&rects, self.sel, (1, 0)); }
                else if k == SDLK_LEFT { self.sel = step_to(&rects, self.sel, (-1, 0)); }
                else if k == SDLK_DOWN { self.sel = step_to(&rects, self.sel, (0, 1)); }
                else if k == SDLK_UP { self.sel = step_to(&rects, self.sel, (0, -1)); }
                else if k == SDLK_RETURN || k == SDLK_KP_ENTER || k == SDLK_SPACE { if let Some(a) = act(self.sel) { return self.activate(a); } }
            }
            SDL_EVENT_GAMEPAD_ADDED => unsafe { SDL_OpenGamepad(ev.gdevice.which); },
            SDL_EVENT_GAMEPAD_REMOVED => unsafe { self.device = Device::Keys; let p = SDL_GetGamepadFromID(ev.gdevice.which); if !p.is_null() { SDL_CloseGamepad(p); } },
            SDL_EVENT_GAMEPAD_AXIS_MOTION => {
                // the left stick: one step per push
                let (id, axis, v) = unsafe { (ev.gaxis.which, SDL_GamepadAxis(ev.gaxis.axis as i32), ev.gaxis.value as i32) };
                if axis != SDL_GAMEPAD_AXIS_LEFTX && axis != SDL_GAMEPAD_AXIS_LEFTY { return None; }
                if self.stick {
                    let other = unsafe { SDL_GetGamepadAxis(SDL_GetGamepadFromID(id), if axis == SDL_GAMEPAD_AXIS_LEFTX { SDL_GAMEPAD_AXIS_LEFTY } else { SDL_GAMEPAD_AXIS_LEFTX }) } as i32;
                    if v.abs().max(other.abs()) < 9000 { self.stick = false; }
                } else if v.abs() > 18000 {
                    self.stick = true;
                    self.device = device_of(id);
                    self.sel = step_to(&rects, self.sel, if axis == SDL_GAMEPAD_AXIS_LEFTX { (v.signum(), 0) } else { (0, v.signum()) });
                }
            }
            SDL_EVENT_GAMEPAD_BUTTON_DOWN => {
                let (id, b) = unsafe { (ev.gbutton.which, SDL_GamepadButton(ev.gbutton.button as i32)) };
                self.device = device_of(id);
                // confirm and back by the button's label: A / cross and B / circle (A is the right one on a Nintendo pad)
                let (yes, no) = if self.device == Device::Nintendo { (SDL_GAMEPAD_BUTTON_EAST, SDL_GAMEPAD_BUTTON_SOUTH) } else { (SDL_GAMEPAD_BUTTON_SOUTH, SDL_GAMEPAD_BUTTON_EAST) };
                if b == SDL_GAMEPAD_BUTTON_DPAD_RIGHT { self.sel = step_to(&rects, self.sel, (1, 0)); }
                else if b == SDL_GAMEPAD_BUTTON_DPAD_LEFT { self.sel = step_to(&rects, self.sel, (-1, 0)); }
                else if b == SDL_GAMEPAD_BUTTON_DPAD_DOWN { self.sel = step_to(&rects, self.sel, (0, 1)); }
                else if b == SDL_GAMEPAD_BUTTON_DPAD_UP { self.sel = step_to(&rects, self.sel, (0, -1)); }
                else if b == yes { if let Some(a) = act(self.sel) { return self.activate(a); } }
                else if b == no { if let Some(a) = back { return self.activate(a); } }
            }
            _ => {}
        }
        None
    }
}

/// what Esc and the pad's back button do: the screen's way back, else its Quit
fn back_of(controls: &[(&'static str, Act, Rect)]) -> Option<Act> {
    let find = |f: fn(&Act) -> bool| controls.iter().map(|c| c.1).find(f);
    find(|a| matches!(a, Act::Back | Act::Cancel | Act::Done)).or_else(|| find(|a| *a == Act::Quit))
}

/// the button prompts of a pad: by the labels its face buttons carry
fn device_of(id: SDL_JoystickID) -> Device {
    let l = unsafe { let p = SDL_GetGamepadFromID(id); if p.is_null() { return Device::Xbox; } SDL_GetGamepadButtonLabel(p, SDL_GAMEPAD_BUTTON_SOUTH) };
    if l == SDL_GAMEPAD_BUTTON_LABEL_CROSS { Device::PlayStation } else if l == SDL_GAMEPAD_BUTTON_LABEL_B { Device::Nintendo } else { Device::Xbox }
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

/// a folder as the Ready and Choose screens show it: the home folder as ~ (not on Windows)
fn home_short(root: &std::path::Path, home: Option<&std::path::Path>) -> String {
    match home.filter(|_| !cfg!(windows)).and_then(|h| root.strip_prefix(h).ok()) {
        Some(rel) => format!("~/{}", rel.display()),
        None => root.display().to_string(),
    }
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

/// a button's word: translated, without the three dots of its English name (the game's menus have none)
fn word(label: &'static str) -> String { tr(label).trim_end_matches('…').to_string() }

fn edition(disc: &str) -> Option<&'static crate::theme::Edition> {
    let id = crate::setup::disc_of(disc)?.id;
    THEME.editions.iter().find(|e| e.id == id)
}

/// the control reached from `sel` in a direction: the nearest one that way, else (at the edge) the next or the previous in order
fn step_to(rects: &[Rect], sel: usize, dir: (i32, i32)) -> usize {
    let n = rects.len();
    if n == 0 { return 0; }
    let mid = |r: &Rect| (r.0 + r.2 / 2.0, r.1 + r.3 / 2.0);
    let (x, y) = mid(&rects[sel.min(n - 1)]);
    let near = rects.iter().enumerate().filter(|(i, _)| *i != sel).filter_map(|(i, r)| {
        let (dx, dy) = (mid(r).0 - x, mid(r).1 - y);
        let (along, across) = if dir.0 != 0 { (dx * dir.0 as f32, dy.abs()) } else { (dy * dir.1 as f32, dx.abs()) };
        // left and right stay on the row
        if along < 8.0 || (dir.0 != 0 && across > 8.0) { return None; }
        Some((i, along * if dir.0 != 0 { 1.0 } else { 4.0 } + across))
    }).min_by(|a, b| a.1.total_cmp(&b.1));
    match near { Some((i, _)) => i, None if dir.0 + dir.1 > 0 => (sel + 1) % n, None => (sel + n - 1) % n }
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
    if b >= 0.95e9 { trf("about {0} GB", &[&format!("{:.1}", b / 1e9).trim_end_matches(".0")]) }
    else { trf("about {0} MB", &[&(((b / 1e6) / 10.0).round() * 10.0).max(10.0)]) }
}

/// Test aid (cargo feature "gallery", never in a release): LAUNCHER_GALLERY=1 shows every screen once with a made-up state,
/// so LAUNCHER_SHOTS gets a picture of each and texts that do not fit are listed. Only with a scratch data folder
/// (RENOWHERE_HOME): it writes an install record.
#[cfg(feature = "gallery")]
impl<'a> App<'a> {
    fn show(&mut self, s: Screen) {
        self.screen = s;
        self.frames = 0;
        self.sel = 0;
        for _ in 0..31 { self.draw(); }
        self.g.clipped.sort();
        self.g.clipped.dedup();
        for c in self.g.clipped.drain(..) { eprintln!("[gallery] {:?} lang {}: {c}", std::mem::discriminant(&self.screen), text::lang()); }
    }
    /// LAUNCHER_GALLERY=input: keys, mouse and pad events given straight to the event handler (nothing leaves the process)
    fn input_check(&mut self) {
        fn ev(f: impl FnOnce(&mut SDL_Event)) -> SDL_Event { let mut e = SDL_Event::default(); f(&mut e); e }
        let key = |k| ev(|e| { e.key.r#type = SDL_EVENT_KEY_DOWN; e.key.key = k; });
        let pad = |b: SDL_GamepadButton| ev(|e| { e.gbutton.r#type = SDL_EVENT_GAMEPAD_BUTTON_DOWN; e.gbutton.which = SDL_JoystickID(9999); e.gbutton.button = b.0 as u8; });
        let stick = |v: i16| ev(|e| { e.gaxis.r#type = SDL_EVENT_GAMEPAD_AXIS_MOTION; e.gaxis.which = SDL_JoystickID(9999); e.gaxis.axis = SDL_GAMEPAD_AXIS_LEFTX.0 as u8; e.gaxis.value = v; });
        self.screen = Screen::Choose; self.sel = 0; self.draw();
        for (k, want) in [(SDLK_RIGHT, 1), (SDLK_DOWN, 2), (SDLK_LEFT, 1), (SDLK_UP, 0), (SDLK_LEFT, 3), (SDLK_TAB, 0)] { assert!(self.event(&mut key(k)).is_none()); assert_eq!(self.sel, want); }
        self.sel = 2;
        self.event(&mut key(SDLK_RETURN)); assert!(self.screen == Screen::OwnTools, "Enter");
        self.draw();
        // a tool row, down the column, across to its folder, back to the words
        self.sel = 0;
        for (k, want) in [(SDLK_DOWN, 2), (SDLK_RIGHT, 3), (SDLK_DOWN, 5), (SDLK_LEFT, 4)] { self.event(&mut key(k)); assert_eq!(self.sel, want, "own tools"); }
        self.event(&mut key(SDLK_ESCAPE)); assert!(self.screen == Screen::Choose, "Esc = Done");
        self.sel = 0; self.draw();
        assert!(self.device == Device::Keys);
        self.event(&mut pad(SDL_GAMEPAD_BUTTON_DPAD_RIGHT)); assert_eq!(self.sel, 1); assert!(self.device == Device::Xbox);
        for (v, want) in [(30000, 2), (31000, 2), (100, 2), (30000, 3), (0, 3), (-30000, 2)] { self.event(&mut stick(v)); assert_eq!(self.sel, want, "stick {v}"); }
        self.event(&mut pad(SDL_GAMEPAD_BUTTON_SOUTH)); assert!(self.screen == Screen::OwnTools, "pad confirm");
        self.event(&mut pad(SDL_GAMEPAD_BUTTON_EAST)); assert!(self.screen == Screen::Choose, "pad back");
        // the mouse, at every word's middle
        self.draw();
        let (z, zero) = (self.g.s, self.g.unit(0.0, 0.0));
        let at = |r: &Rect| ((r.0 + r.2 / 2.0 - zero.0) * z, (r.1 + r.3 / 2.0 - zero.1) * z);
        for (i, c) in self.controls().iter().enumerate() { let (x, y) = at(&c.2); self.event(&mut ev(|e| { e.motion.r#type = SDL_EVENT_MOUSE_MOTION; e.motion.x = x; e.motion.y = y; })); assert_eq!(self.sel, i, "mouse"); }
        let (x, y) = at(&self.controls()[2].2);
        self.event(&mut ev(|e| { e.button.r#type = SDL_EVENT_MOUSE_BUTTON_DOWN; e.button.button = SDL_BUTTON_LEFT as u8; e.button.x = x; e.button.y = y; })); assert!(self.screen == Screen::OwnTools, "click");
        self.screen = Screen::Building;
        assert!(self.event(&mut key(SDLK_ESCAPE)).is_none() && self.event(&mut key(SDLK_RETURN)).is_none(), "a build is not left by a key");
        self.screen = Screen::Discs;
        assert!(self.event(&mut key(SDLK_ESCAPE)).is_none() && self.screen == Screen::Ready, "Esc on Discs = Back");
        assert!(self.event(&mut key(SDLK_ESCAPE)).is_some(), "Esc on Ready = Quit");
        eprintln!("[gallery] input ok");
    }
    fn gallery(&mut self) {
        assert!(std::env::var_os("RENOWHERE_HOME").is_some(), "the gallery needs a scratch RENOWHERE_HOME");
        std::env::set_var("XDG_DATA_HOME", self.paths.root.join("xdg"));   // Quit on Ready writes the app menu entry: not the player's
        if std::env::var("LAUNCHER_GALLERY").as_deref() == Ok("input") { return self.input_check(); }
        use crate::installrec::RecDisc;
        let discs = crate::manifest::DISCS;
        let rec = |n: usize| InstallRecord { discs: discs[..n].iter().map(RecDisc::from_disc).collect(), base: Some(discs[0].name.into()) };
        let set = |a: &Self, stage: &str, d: u64, t: u64, f: &str| { let mut g = a.prog.lock().unwrap(); g.stage = stage.into(); g.done = d; g.total = t; g.file = f.into(); };
        self.set_cfg("disc", discs[0].name);
        let _ = std::fs::remove_file(self.paths.record());
        self.show(Screen::Choose);
        self.show(Screen::OwnTools);
        {
            let mut c = Cfg::load(&self.paths.cfg);
            for t in crate::owntools::tools() { crate::owntools::set_path(&mut c, t.key, "/home/player/a folder with a long name/tools/toolchain-1.2.3"); }
            let _ = c.save(&self.paths.cfg);
            let v = crate::owntools::tools().iter().zip(["ok", "warn", "error"].iter().cycle()).map(|(t, s)| crate::owntools::Status { key: t.key.into(), status: s.to_string(), version: t.pinned.into(), text: "this version is not the pinned one, the decompile may differ from the release's manifest".into() }).collect();
            *self.tool_status.lock().unwrap() = Some(Ok(v));
            self.show(Screen::OwnTools);
            for t in crate::owntools::tools() { crate::owntools::toggle(&mut c, t.key); }
            let _ = c.save(&self.paths.cfg);
        }
        self.hint = Some("This is not the right PC CD, or it cannot be read. Choose its disc image or its folder again.");
        self.show(Screen::Error("This does not look like the Bugs Bunny: Lost in Time PC CD: Datas/bin/bugs.exe is missing".into()));
        set(self, "", 201_000_000, 433_000_000, "speeches/speech00.xa"); self.show(Screen::Copying);
        set(self, "", 0, 0, tr("Preparing the source files")); self.show(Screen::Building);
        set(self, "fetch", 91_000_000, 212_000_000, tr("Downloading tools")); self.show(Screen::Building);
        // a slow download: its speed, the time left, the way around it
        self.speed = Speed { file: String::new(), seen: [(0.0, 71_000_000), (20.0, 91_000_000)].into() }; self.slow = true;
        self.show(Screen::Building);
        self.speed = Speed::default(); self.slow = false;
        set(self, "decompile", 0, 0, tr("Reading the game program")); self.show(Screen::Building);
        set(self, "cargo", 214, 501, tr("Compiling")); self.show(Screen::Building);
        self.prog.lock().unwrap().warn.push("Your java 24.0.1: older than the pinned 25.0.5.1; a different Java can decompile differently, which the build detects by comparing the decompile with the release's manifest".into());
        self.show(Screen::Building);
        self.build_failed = true;
        self.hint = Some("The game could not be built. Try again; if it fails again, your own tools may help.");
        self.show(Screen::Error("The build folder /home/player/.cache/renowhere/build-0123456789abcdef could not be created (Permission denied (os error 13)). Details: /home/player/.local/share/renowhere/build-cache/logs".into()));
        self.prog.lock().unwrap().missing = vec!["ghidra_12.2_PUBLIC.zip".into(), "OpenJDK25U-jdk_x64_linux_hotspot_25.0.5.1.tar.gz".into(), "rust-1.100.0-x86_64-unknown-linux-gnu.tar.xz".into()];
        self.show(Screen::Error("A download failed (curl: (6) Could not resolve host)".into()));
        self.build_failed = false;
        self.upscaler = true;
        self.texpack_n = 0;
        self.show(Screen::Upscale);
        let bench = |a: &Self, v| *a.bench.lock().unwrap() = Some(v);
        bench(self, Err("no Vulkan or DirectX 12 device".into())); self.show(Screen::Upscale);
        bench(self, Ok((0.05, 1e-5))); self.show(Screen::Upscale);
        bench(self, Ok((1.5, 1e-4))); self.show(Screen::Upscale);
        self.partial = true; self.texpack_n = 1250; self.show(Screen::Upscale);
        self.partial = false; self.pack_pc = true; self.texpack_n = 4107; self.show(Screen::Upscale);
        self.pack_pc = false; self.show(Screen::Upscale);
        self.show(Screen::Model);
        set(self, "", 31_000_000, 66_864_028, "4x-UltraSharp.safetensors"); self.show(Screen::Downloading);
        set(self, "", 1802, 4107, &format!("{}, {}, {}", tr("Upscaling"), trf("levels done: {0} of {1}", &[&21, &62]), trf("about {0} min left", &[&9]))); self.show(Screen::Upscaling);
        rec(1).save(&self.paths.record()).unwrap();
        self.texpack_n = 0;
        self.show(Screen::Look);
        self.show(Screen::Ready);
        self.show(Screen::Discs);
        rec(2).save(&self.paths.record()).unwrap();
        self.langs = vec![0, 1, 2, 3, 4, 5];
        self.lang = Some(text::lang());
        self.texpack_n = 4107;
        self.show(Screen::Ready);
        self.show(Screen::Discs);
        self.device = Device::Nintendo;
        self.show(Screen::Discs);
        let _ = std::fs::remove_file(self.paths.record());
    }
}

/// launcher.cfg: the window as it was left
const WINDOW: &str = "window";
fn kept_window(paths: &Paths) -> Option<crate::gfx::Kept> { Cfg::load(&paths.cfg).get(WINDOW).and_then(crate::gfx::Kept::read) }

impl Drop for App<'_> {
    /// the next setup opens as large as this one was left; not after a test with a size of its own, and not where nothing was set up
    fn drop(&mut self) {
        if std::env::var_os("LAUNCHER_WINDOW").is_some() || !self.paths.cfg.exists() { return; }
        let before = kept_window(self.paths);
        if let Some(k) = self.g.kept(before).filter(|k| Some(*k) != before) { self.set_cfg(WINDOW, &k.write()); }
    }
}

/// opens the window and runs the setup screens
pub fn run(paths: &Paths) -> Outcome {
    let g = match Gfx::new(&THEME, kept_window(paths)) { Ok(g) => g, Err(e) => { eprintln!("[launcher] no window: {e}"); return Outcome::Quit; } };
    let mut app = App { g, paths, screen: Screen::Choose, sel: 0, original: false,
        prog: Arc::new(Mutex::new(Progress::default())), ps1_import: false, child: Arc::new(Mutex::new(None)), cancel: Default::default(),
        t0: std::time::Instant::now(), texpack_n: 0, upscaler: false, bench: Arc::new(Mutex::new(None)), bench_started: false, partial: false, pack_pc: false, last_acts: Vec::new(), screen_t: std::time::Instant::now(), frames: 0, shot_n: 0, auto: 0, langs: Vec::new(), lang: None, adding: false, seq_at: 0,
        ret: Screen::Choose, tool_status: Arc::new(Mutex::new(None)), checking: false, pick_tool: None, build_failed: false, ask_look: crate::look::asks(paths),
        speed: Speed::default(), slow: false, logo_waits: None,
        hint: None, device: Device::Keys, stick: false, sel_t: (0, std::time::Instant::now()) };
    app.langs = crate::setup::language_choices(paths);
    app.lang = crate::setup::current_language(paths);
    app.speak();
    // test aid: LAUNCHER_PICK=<iso or folder> picks the disc at once
    if let Ok(p) = std::env::var("LAUNCHER_PICK") { app.picked(p); }
    app.load_art();   // --setup on an installed game: its art is there already
    #[cfg(feature = "gallery")]
    if std::env::var_os("LAUNCHER_GALLERY").is_some() { app.gallery(); return Outcome::Quit; }
    // an update (DM 2026-12-02): the disc files are installed (installed_ok also migrates an older install into the disc
    // stores), but the game is not built from this source or for this base disc: build at once, no disc needed. Not with
    // a disc picked on the command line (LAUNCHER_PICK).
    if app.screen == Screen::Choose && Cfg::load(&paths.cfg).get("setup") == Some("done") && installed_ok(paths, &Cfg::load(&paths.cfg))
        && !(crate::build::built_ok(paths) && crate::setup::built_for_base(paths)) {
        eprintln!("[launcher] installed game files found, the game is not built for them: building");
        crate::logo::begin(paths);
        app.start_build();
    }
    // test aid: with LAUNCHER_SEQ an installed and built game opens on Ready (main does not start it), so a sequence can
    // reach Discs and the language button
    if app.screen == Screen::Choose && std::env::var_os("LAUNCHER_SEQ").is_some() && Cfg::load(&paths.cfg).get("setup") == Some("done")
        && installed_ok(paths, &Cfg::load(&paths.cfg)) && crate::build::built_ok(paths) && crate::setup::built_for_base(paths) {
        eprintln!("[launcher] test: installed and built: Ready");
        app.go(Screen::Ready);
    }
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
                            None => { eprintln!("[launcher] test: no button {step:?} on this screen: {:?}", app.controls().iter().map(|b| b.0).collect::<Vec<_>>()); return Outcome::Quit; }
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
            let pick = cs.iter().find(|(l, _, _)| pref.split(',').any(|p| !p.is_empty() && p.trim() == *l)).or(cs.first()).map(|c| c.1);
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
            assert_eq!(home_short(std::path::Path::new("/home/ann/.local/share/renowhere"), Some(home)), "~/.local/share/renowhere");
        }
        assert_eq!(home_short(std::path::Path::new("/games/rn/renowhere-data"), Some(home)), "/games/rn/renowhere-data");
        assert_eq!(home_short(std::path::Path::new("/games/rn/renowhere-data"), None), "/games/rn/renowhere-data");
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
    fn arrows_follow_the_layout() {
        // two rows of words: 0 1 2 / 3 4
        let r = [(0.0, 0.0, 90.0, 38.0), (100.0, 0.0, 90.0, 38.0), (200.0, 0.0, 90.0, 38.0), (50.0, 40.0, 90.0, 38.0), (150.0, 40.0, 90.0, 38.0)];
        assert_eq!((step_to(&r, 0, (1, 0)), step_to(&r, 1, (-1, 0))), (1, 0));
        assert_eq!((step_to(&r, 2, (0, 1)), step_to(&r, 4, (0, -1))), (4, 1));
        assert_eq!(step_to(&r, 2, (1, 0)), 3, "the end of a row goes on to the next word");
        assert_eq!((step_to(&r, 4, (1, 0)), step_to(&r, 0, (-1, 0))), (0, 4), "around");
        // one row: down and up are next and previous, as before
        assert_eq!((step_to(&r[..3], 0, (0, 1)), step_to(&r[..3], 0, (0, -1))), (1, 2));
        assert_eq!(step_to(&[], 0, (1, 0)), 0);
    }

    #[test]
    fn every_build_stage_has_its_step() {
        let v: Vec<_> = ["preflight", "fetch", "unpack", "rust", "decompile", "gen", "cargo", "install", "cleanup"].iter().map(|s| step_of(s)).collect();
        assert_eq!(v, [None, Some(0), Some(1), Some(1), Some(2), Some(3), Some(4), Some(5), Some(5)]);
        assert!(THEME.editions.iter().all(|e| crate::manifest::DISCS.iter().any(|d| d.id == e.id)));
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
