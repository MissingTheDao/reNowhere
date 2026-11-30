//! Launcher setup: paths, launcher.cfg, disc identification, verified extraction, the game command.
//! Drafted by the local model from spec/setup.md; identify / extract / installed_ok rewritten in review (Claude).
use std::path::{Path, PathBuf};
use std::collections::BTreeMap;
use crate::manifest::{Disc, DISCS};
use std::sync::{Arc, Mutex};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::env;
use std::process::Command;

pub fn fnv1a64(h: u64, bytes: &[u8]) -> u64 {
    let mut hash = h;
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

pub const FNV_START: u64 = 0xcbf29ce484222325;

#[derive(Debug, Clone)]
pub struct Paths {
    pub root: PathBuf,
    pub game_bin: PathBuf,
    pub work: PathBuf,
    pub cfg: PathBuf,
    pub art: PathBuf,
    pub texpack: PathBuf,
    pub saves: PathBuf,
}

impl Paths {
    pub fn new() -> Paths {
        let root = if let Ok(home) = env::var("RENOWHERE_HOME") {
            PathBuf::from(home)
        } else if cfg!(windows) {
            PathBuf::from(env::var("APPDATA").unwrap_or_else(|_| ".".into())).join("renowhere")
        } else {
            if let Ok(xdg) = env::var("XDG_DATA_HOME") {
                PathBuf::from(xdg).join("renowhere")
            } else {
                env::var("HOME").map(|home| PathBuf::from(home).join(".local/share/renowhere")).unwrap_or_else(|_| PathBuf::from("."))
            }
        };

        let game_bin = root.join("run").join("game").join("bin");
        let work = root.join("work");
        let cfg = root.join("launcher.cfg");
        let art = root.join("art");
        let texpack = root.join("texpack");
        let saves = root.join("saves");

        Paths {
            root,
            game_bin,
            work,
            cfg,
            art,
            texpack,
            saves,
        }
    }

    pub fn game_root(&self) -> PathBuf {
        self.root.join("run").join("game")
    }
}

#[derive(Debug)]
pub struct Cfg {
    pub map: BTreeMap<String, String>,
}

impl Cfg {
    pub fn load(p: &Path) -> Cfg {
        let mut cfg = Cfg { map: BTreeMap::new() };
        if let Ok(content) = fs::read_to_string(p) {
            for line in content.lines() {
                if let Some((key, value)) = line.split_once('=') {
                    cfg.map.insert(key.trim().to_string(), value.trim().to_string());
                }
            }
        }
        cfg
    }

    pub fn save(&self, p: &Path) -> io::Result<()> {
        let mut tmp_path = p.to_path_buf();
        tmp_path.set_file_name(format!("{}.tmp", p.file_name().unwrap_or_default().to_string_lossy()));
        if let Some(d) = p.parent() { fs::create_dir_all(d)?; }
        {
            let mut f = File::create(&tmp_path)?;
            for (k, v) in &self.map {
                writeln!(f, "{}={}", k, v)?;
            }
        }
        fs::rename(tmp_path, p)?;
        Ok(())
    }

    pub fn get(&self, k: &str) -> Option<&str> {
        self.map.get(k).map(|s| s.as_str())
    }

    pub fn set(&mut self, k: &str, v: &str) {
        self.map.insert(k.to_string(), v.to_string());
    }
}

#[derive(Debug, Default)]
pub struct Progress {
    pub done: u64,
    pub total: u64,
    pub file: String,
    pub finished: bool,
    pub error: Option<String>,
}

pub type Shared = Arc<Mutex<Progress>>;

#[derive(Debug)]
pub enum Source {
    Iso(PathBuf),
    Folder(PathBuf),
}

impl Source {
    pub fn from_path(p: &Path) -> Source {
        if p.is_dir() {
            Source::Folder(p.to_path_buf())
        } else {
            Source::Iso(p.to_path_buf())
        }
    }
}

/// the opened source: an ISO image or a disc folder (its "Datas" resolved case-insensitively)
enum Opened { Iso(crate::iso::Iso), Folder(PathBuf) }

/// resolves `rel` ('/'-separated) under `base`, each component matched case-insensitively
fn resolve_ci(base: &Path, rel: &str) -> Option<PathBuf> {
    let mut cur = base.to_path_buf();
    for comp in rel.split('/').filter(|c| !c.is_empty()) {
        let exact = cur.join(comp);
        if exact.exists() { cur = exact; continue; }
        let hit = fs::read_dir(&cur).ok()?.flatten()
            .find(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case(comp))?;
        cur = hit.path();
    }
    Some(cur)
}

fn open_source(src: &Source) -> Result<Opened, String> {
    match src {
        Source::Iso(path) => crate::iso::Iso::open(path).map(Opened::Iso)
            .map_err(|e| format!("Could not read {} as a disc image: {}", path.display(), e)),
        Source::Folder(path) => resolve_ci(path, "Datas").filter(|d| d.is_dir()).map(Opened::Folder)
            .ok_or_else(|| format!("{} has no Datas folder: choose the disc's top folder", path.display())),
    }
}

fn source_size(o: &Opened, rel: &str) -> Option<u64> {
    match o {
        Opened::Iso(iso) => iso.find(&format!("Datas/{rel}")).filter(|e| !e.is_dir).map(|e| e.size),
        Opened::Folder(d) => resolve_ci(d, rel).and_then(|p| fs::metadata(p).ok()).filter(|m| m.is_file()).map(|m| m.len()),
    }
}

/// Identify the disc by the manifest's names and sizes (hashes are checked while copying)
pub fn identify(src: &Source) -> Result<&'static Disc, String> {
    let o = open_source(src)?;
    let mut best: Option<(usize, String)> = None;
    for disc in DISCS {
        let mut first_bad = None;
        let mut good = 0;
        for f in disc.files {
            match source_size(&o, f.path) {
                Some(n) if n == f.size => good += 1,
                Some(_) => { first_bad.get_or_insert_with(|| format!("Datas/{} has the wrong size", f.path)); }
                None => { first_bad.get_or_insert_with(|| format!("Datas/{} is missing", f.path)); }
            }
        }
        match first_bad {
            None => return Ok(disc),
            Some(m) => if best.as_ref().map_or(true, |b| good > b.0) { best = Some((good, m)); },
        }
    }
    Err(format!("This does not look like the Bugs Bunny: Lost in Time PC CD: {}",
        best.map(|b| b.1).unwrap_or_else(|| "no known disc".into())))
}

fn hash_file(path: &Path) -> io::Result<u64> {
    let mut f = File::open(path)?;
    let mut buf = vec![0u8; 1 << 20];
    let mut h = FNV_START;
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 { return Ok(h); }
        h = fnv1a64(h, &buf[..n]);
    }
}

/// a writer that hashes what passes through it
struct HashWrite<'a> { out: &'a mut File, h: u64 }
impl Write for HashWrite<'_> {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> { let n = self.out.write(b)?; self.h = fnv1a64(self.h, &b[..n]); Ok(n) }
    fn flush(&mut self) -> io::Result<()> { self.out.flush() }
}

fn set_err(p: &Shared, m: String) { if let Ok(mut g) = p.lock() { g.error = Some(m); g.finished = true; } }

/// Worker: copy and verify every manifest file, then the work folder (see spec/setup.md)
pub fn extract(src: Source, disc: &'static Disc, paths: &Paths, p: Shared) {
    if let Err(m) = extract_inner(src, disc, paths, &p) { set_err(&p, m); return; }
    if let Ok(mut g) = p.lock() { g.finished = true; }
}

fn extract_inner(src: Source, disc: &'static Disc, paths: &Paths, p: &Shared) -> Result<(), String> {
    let mut o = open_source(&src)?;
    { let mut g = p.lock().map_err(|_| "lock")?; g.total = disc.files.iter().map(|f| f.size).sum(); g.done = 0; }
    let root = paths.game_root();
    for f in disc.files {
        if let Ok(mut g) = p.lock() { g.file = f.path.to_string(); }
        let dest = root.join(f.path);
        // resume: a complete, correct file is kept
        if fs::metadata(&dest).map(|m| m.len() == f.size).unwrap_or(false) && hash_file(&dest).ok() == Some(f.fnv) {
            if let Ok(mut g) = p.lock() { g.done += f.size; }
            continue;
        }
        let dir = dest.parent().ok_or("bad path")?;
        fs::create_dir_all(dir).map_err(|e| format!("Cannot create {}: {}", dir.display(), e))?;
        let part = dest.with_file_name(format!("{}.part", dest.file_name().unwrap_or_default().to_string_lossy()));
        let mut out = File::create(&part).map_err(|e| format!("Cannot write {}: {}", part.display(), e))?;
        let base = p.lock().map(|g| g.done).unwrap_or(0);
        let mut hw = HashWrite { out: &mut out, h: FNV_START };
        let mut prog = |n: u64| { if let Ok(mut g) = p.lock() { g.done = base + n; } };
        let r = match &mut o {
            Opened::Iso(iso) => {
                let e = iso.find(&format!("Datas/{}", f.path)).map(|e| crate::iso::IsoEntry { path: e.path.clone(), lba: e.lba, size: e.size, is_dir: e.is_dir })
                    .ok_or_else(|| format!("Datas/{} is missing", f.path))?;
                iso.copy_to(&e, &mut hw, &mut prog)
            }
            Opened::Folder(d) => {
                let sp = resolve_ci(d, f.path).ok_or_else(|| format!("Datas/{} is missing", f.path))?;
                (|| -> io::Result<()> {
                    let mut inp = File::open(&sp)?;
                    let mut buf = vec![0u8; 1 << 20];
                    let mut done = 0u64;
                    loop { let n = inp.read(&mut buf)?; if n == 0 { break; } hw.write_all(&buf[..n])?; done += n as u64; prog(done); }
                    Ok(())
                })()
            }
        };
        let h = hw.h;
        r.map_err(|e| format!("Reading Datas/{} failed: {}", f.path, e))?;
        drop(out);
        if h != f.fnv {
            let _ = fs::remove_file(&part);
            return Err(format!("Datas/{} is damaged (read error or modified disc)", f.path));
        }
        fs::rename(&part, &dest).map_err(|e| format!("Cannot write {}: {}", dest.display(), e))?;
        if let Ok(mut g) = p.lock() { g.done = base + f.size; }
    }
    fs::create_dir_all(&paths.work).map_err(|e| format!("Cannot create {}: {}", paths.work.display(), e))?;
    let mut cfg = Cfg::load(&paths.cfg);
    cfg.set("disc", disc.name);
    cfg.save(&paths.cfg).map_err(|e| format!("Cannot write {}: {}", paths.cfg.display(), e))?;
    Ok(())
}

/// fast check for later launches (sizes of every file, hash of bugs.exe)
pub fn installed_ok(paths: &Paths, cfg: &Cfg) -> bool {
    let Some(disc) = cfg.get("disc").and_then(|n| DISCS.iter().find(|d| d.name == n)) else { return false };
    let root = paths.game_root();
    if !disc.files.iter().all(|f| fs::metadata(root.join(f.path)).map(|m| m.len() == f.size).unwrap_or(false)) { return false; }
    let Some(exe) = disc.files.iter().find(|f| f.path.eq_ignore_ascii_case("bin/bugs.exe")) else { return false };
    hash_file(&root.join(exe.path)).ok() == Some(exe.fnv) && paths.work.is_dir()
}

/// a program the launcher built (option C: <home>/game, crate::build::game_dir)
fn built(name: &str) -> Option<PathBuf> {
    let p = crate::build::game_dir(&Paths::new()).join(name);
    p.is_file().then_some(p)
}

pub fn game_binary() -> Option<PathBuf> {
    if let Ok(path) = env::var("RENOWHERE_GAME") { return Some(PathBuf::from(path)); }
    if let Some(p) = built(&format!("renowhere-game{}", if cfg!(windows) { ".exe" } else { "" })) { return Some(p); }
    let dir = env::current_exe().ok()?.parent()?.to_path_buf();
    let exe = if cfg!(windows) { ".exe" } else { "" };
    [dir.join(format!("renowhere-game{exe}")), dir.join("examples").join(format!("rplay{exe}"))].into_iter().find(|p| p.is_file())
}

pub fn game_command(paths: &Paths, cmdline: &str) -> Option<Command> {
    let mut command = Command::new(game_binary()?);
    // no recording argument: the game builds its machine profile from this computer (render/src/profile.rs)
    command.arg(cmdline).current_dir(&paths.work)
        .env("GAMEDIR", &paths.game_bin).env("TEXPACK", &paths.texpack).env("RENOWHERE_SAVES", &paths.saves);
    Some(command)
}

/// one file of the disc (path relative to Datas/), for the background picture before extraction finishes
pub fn read_source_file(src: &Source, rel: &str) -> Option<Vec<u8>> {
    match open_source(src).ok()? {
        Opened::Iso(mut iso) => {
            let e = iso.find(&format!("Datas/{rel}")).filter(|e| !e.is_dir && e.size < 64 << 20)
                .map(|e| crate::iso::IsoEntry { path: e.path.clone(), lba: e.lba, size: e.size, is_dir: false })?;
            let mut v = Vec::with_capacity(e.size as usize);
            iso.copy_to(&e, &mut v, &mut |_| {}).ok()?;
            Some(v)
        }
        Opened::Folder(d) => fs::read(resolve_ci(&d, rel)?).ok(),
    }
}

/// The title capture (advisor 2026-11-27): renowhere-texdump on level 0 (headless), else the game binary boots the title
/// for at most `secs` seconds, small window,
/// muted, dumping every uploaded texture (TEXDUMP); the four title textures are kept in paths.art, the dump removed.
/// Returns how many of the four textures exist afterwards. Never fails setup: 0 = the launcher keeps its plain design.
pub fn capture_art(paths: &Paths, secs: u32) -> usize {
    let dump = paths.root.join("art-dump");
    let _ = fs::remove_dir_all(&dump);
    if fs::create_dir_all(&dump).is_err() { return 0; }
    // headless first (renowhere-texdump level 0 = the title, the game's own code, no window); the game window otherwise
    if let Some(bin) = texdump_binary() {
        let st = Command::new(bin).arg(&paths.game_bin).arg(&dump).arg("0").current_dir(&paths.work)
            .stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
        if st.map(|s| s.success()).unwrap_or(false) && crate::art::harvest(&dump, &paths.art) == 4 {
            let _ = fs::remove_dir_all(&dump);
            return 4;
        }
    }
    if let Some(mut c) = game_command(paths, "bugs.exe /B00 /OPENGL") {
        c.env("TEXDUMP", &dump).env("SECS", secs.to_string()).env("MUTE", "1")
            .env("FULLSCREEN", "0").env("WIN_W", "480").env("WIN_H", "270")
            .stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        if let Ok(mut child) = c.spawn() {
            let t0 = std::time::Instant::now();
            // the logo is uploaded early: stop as soon as all four are there, at the latest after secs + 20 s
            loop {
                std::thread::sleep(std::time::Duration::from_millis(500));
                if matches!(child.try_wait(), Ok(Some(_))) { break; }
                if crate::art::harvest(&dump, &paths.art) == 4 || t0.elapsed().as_secs() > secs as u64 + 20 { let _ = child.kill(); let _ = child.wait(); break; }
            }
        }
    }
    let n = crate::art::harvest(&dump, &paths.art);
    let _ = fs::remove_dir_all(&dump);
    n
}

/// the headless texture reader (port4/texdump, the game's own code): $RENOWHERE_TEXDUMP, else "renowhere-texdump" next to
/// the launcher, else a developer build's target dir next to it. `--all <game bin> <out> <jobs>`, cwd = work.
pub fn texdump_binary() -> Option<PathBuf> {
    if let Ok(p) = env::var("RENOWHERE_TEXDUMP") { return Some(PathBuf::from(p)); }
    if let Some(p) = built(if cfg!(windows) { "renowhere-texdump.exe" } else { "renowhere-texdump" }) { return Some(p); }
    let dir = env::current_exe().ok()?.parent()?.to_path_buf();
    let p = dir.join(if cfg!(windows) { "renowhere-texdump.exe" } else { "renowhere-texdump" });
    p.is_file().then_some(p)
}

/// the texture upscaler (a separate program, retro-upscale, planned): $RENOWHERE_UPSCALE, else "renowhere-upscale" next
/// to the launcher. Protocol: `renowhere-upscale <texture dir> <texpack folder>` (texture dir = the texdump output,
/// <fnv16>_<w>x<h>.rgba), stdout lines "progress <done> <total>", exit 0 when the pack is complete. None = not built yet.
pub fn upscaler_binary() -> Option<PathBuf> {
    if let Ok(p) = env::var("RENOWHERE_UPSCALE") { return Some(PathBuf::from(p)); }
    if let Some(p) = built(if cfg!(windows) { "renowhere-upscale.exe" } else { "renowhere-upscale" }) { return Some(p); }
    let dir = env::current_exe().ok()?.parent()?.to_path_buf();
    let p = dir.join(if cfg!(windows) { "renowhere-upscale.exe" } else { "renowhere-upscale" });
    p.is_file().then_some(p)
}

/// number of texture files already in the pack
pub fn texpack_count(paths: &Paths) -> usize {
    fs::read_dir(&paths.texpack).map(|rd| rd.flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".rgba")).count()).unwrap_or(0)
}

/// the upscaling model (advisor 2026-11-27): 4x-UltraSharp by Kim2091, CC BY-NC-SA 4.0, downloaded only after the user
/// agrees, from a pinned commit of the official repository, checked by sha256 (= the copy the gates ran with)
pub const MODEL_URL: &str = "https://huggingface.co/Kim2091/UltraSharp/resolve/920fe218c211f831b43cb30327f203e2b59f5dab/4x-UltraSharp.safetensors";
pub const MODEL_SHA256: &str = "36a340b5509b699d2c06cb445ddc1d3d39199ac734d889ed6d7915f60e05bcbc";
pub const MODEL_SIZE: u64 = 66_864_028;

pub fn model_path(paths: &Paths) -> PathBuf { paths.root.join("models").join("4x-UltraSharp.safetensors") }

/// the model is in place with the right size and hash
pub fn model_ok(paths: &Paths) -> bool {
    let p = model_path(paths);
    fs::metadata(&p).map(|m| m.len() == MODEL_SIZE).unwrap_or(false) && crate::sha256::file_hex(&p).ok().as_deref() == Some(MODEL_SHA256)
}

/// Worker: curl (argv, no shell; on Windows the curl.exe Windows ships) downloads to .part; progress = .part size;
/// then the sha256 check and the rename. Errors in Progress.error.
pub fn download_model(paths: &Paths, p: Shared) {
    let dest = model_path(paths);
    let part = dest.with_extension("safetensors.part");
    let r = (|| -> Result<(), String> {
        fs::create_dir_all(dest.parent().ok_or("bad path")?).map_err(|e| e.to_string())?;
        let _ = fs::remove_file(&part);
        if let Ok(mut g) = p.lock() { g.total = MODEL_SIZE; g.file = "huggingface.co/Kim2091/UltraSharp".into(); }
        let mut child = Command::new(if cfg!(windows) { "curl.exe" } else { "curl" })
            .args(["--fail", "--location", "--proto", "=https", "--silent", "--show-error", "--output"]).arg(&part).arg(MODEL_URL)
            .stdout(std::process::Stdio::null()).stderr(std::process::Stdio::piped()).spawn()
            .map_err(|e| format!("curl did not start ({e}). Download the file yourself and use \"Choose file\": {MODEL_URL}"))?;
        let st = loop {
            if let Some(st) = child.try_wait().map_err(|e| e.to_string())? { break st; }
            if let Ok(mut g) = p.lock() { g.done = fs::metadata(&part).map(|m| m.len()).unwrap_or(0); }
            std::thread::sleep(std::time::Duration::from_millis(200));
        };
        if !st.success() {
            let mut msg = String::new();
            if let Some(mut e) = child.stderr.take() { let _ = e.read_to_string(&mut msg); }
            let _ = fs::remove_file(&part);
            return Err(format!("The download failed ({}). {}", msg.trim(), "Check the connection, or download the file yourself and use \"Choose file\"."));
        }
        let h = crate::sha256::file_hex(&part).map_err(|e| e.to_string())?;
        if h != MODEL_SHA256 { let _ = fs::remove_file(&part); return Err("The downloaded model does not match the expected file (sha256).".into()); }
        fs::rename(&part, &dest).map_err(|e| e.to_string())
    })();
    if let Ok(mut g) = p.lock() { if let Err(e) = r { g.error = Some(e); } else { g.done = MODEL_SIZE; } g.finished = true; }
}

/// a model file the user picked: checked by sha256, then copied into place
pub fn import_model(paths: &Paths, src: &Path) -> Result<(), String> {
    let h = crate::sha256::file_hex(src).map_err(|e| format!("{}: {e}", src.display()))?;
    if h != MODEL_SHA256 { return Err(format!("{} is not the 4x-UltraSharp model this launcher expects (sha256 differs).", src.display())); }
    let dest = model_path(paths);
    fs::create_dir_all(dest.parent().ok_or("bad path")?).map_err(|e| e.to_string())?;
    let part = dest.with_extension("safetensors.part");
    fs::copy(src, &part).and_then(|_| fs::rename(&part, &dest)).map(|_| ()).map_err(|e| e.to_string())
}

/// the GPU speed for the upscale ETA: `renowhere-upscale --bench` (zero weights, ~10 s): (s per run, s per padded texel);
/// Err = no usable GPU (exit 3) or the tool is missing
pub fn bench_gpu() -> Result<(f64, f64), String> {
    let bin = upscaler_binary().ok_or("the upscaler is missing")?;
    let out = Command::new(bin).arg("--bench").stderr(std::process::Stdio::null()).output().map_err(|e| e.to_string())?;
    if out.status.code() == Some(3) { return Err("no usable graphics card".into()); }
    let t = String::from_utf8_lossy(&out.stdout);
    let v: Vec<&str> = t.split_whitespace().collect();
    match v[..] { ["bench", a, b] => Ok((a.parse().map_err(|_| "bench")?, b.parse().map_err(|_| "bench")?)), _ => Err("the speed test failed".into()) }
}

/// "about 8-12 minutes" / "about 4-7 hours" for an estimate in seconds (range -20 % .. +30 %, advisor: a range, not a number)
pub fn eta_text(secs: f64) -> String {
    let (lo, hi) = (secs * 0.8, secs * 1.3);
    if hi < 90.0 * 60.0 { format!("about {}-{} minutes", (lo / 60.0).floor().max(1.0), (hi / 60.0).ceil().max(2.0)) }
    else { format!("about {}-{} hours", (lo / 3600.0).floor().max(1.0), (hi / 3600.0).ceil().max(2.0)) }
}
