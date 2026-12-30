//! Launcher setup: paths, launcher.cfg, disc identification, verified extraction, the game command.
//! Drafted by the local model from spec/setup.md; identify / extract / installed_ok rewritten in review (Claude).
use std::path::{Path, PathBuf};
use std::collections::BTreeMap;
use crate::installrec::{InstallRecord, RecDisc, files_present, offered_languages, store_present};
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

/// portable mode: a file `portable.txt` next to the launcher (the AppImage's folder on Linux) keeps everything in
/// `renowhere-data` beside it (the build cache, the game, saves and settings) instead of %APPDATA% / ~/.local/share,
/// and no Start menu or app menu entry is written. RENOWHERE_HOME still wins.
pub fn portable_root() -> Option<PathBuf> {
    let exe = appimage().or_else(|| env::current_exe().ok())?;
    portable_root_for(&exe, &user_root())
}

/// the AppImage file this launcher runs from, and its mounted folder (QA X1, 2026-12-02): $APPIMAGE / $APPDIR are trusted
/// only when this program itself lies under $APPDIR (a launcher started from another AppImage, e.g. a game manager,
/// inherits that one's variables)
pub fn appimage() -> Option<PathBuf> { appimage_of(env::var_os("APPIMAGE"), env::var_os("APPDIR"), env::current_exe().ok()).map(|x| x.0) }
pub fn appdir() -> Option<PathBuf> { appimage_of(env::var_os("APPIMAGE"), env::var_os("APPDIR"), env::current_exe().ok()).map(|x| x.1) }

fn appimage_of(image: Option<std::ffi::OsString>, dir: Option<std::ffi::OsString>, exe: Option<PathBuf>) -> Option<(PathBuf, PathBuf)> {
    let (image, dir, exe) = (PathBuf::from(image?), PathBuf::from(dir?), exe?);
    let canon = |p: &Path| fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    (image.is_absolute() && dir.is_absolute() && canon(&exe).starts_with(canon(&dir))).then_some((image, dir))
}

/// review 2026-12-01: a player who already has a per-user install (0.2.2 and older) keeps it, saves and build included,
/// even with portable.txt; portable mode starts only when renowhere-data exists or there is no older install
fn portable_root_for(exe: &std::path::Path, user: &std::path::Path) -> Option<PathBuf> {
    let dir = exe.parent()?;
    let data = dir.join("renowhere-data");
    (dir.join("portable.txt").is_file() && (data.is_dir() || !user.join("launcher.cfg").is_file())).then_some(data)
}

/// the per-user data folder: %APPDATA%\renowhere on Windows, $XDG_DATA_HOME/renowhere or ~/.local/share/renowhere
pub fn user_root() -> PathBuf {
    if cfg!(windows) {
        // QA X5: no APPDATA -> an empty (relative) root, refused by main (never the current folder)
        env::var_os("APPDATA").map(PathBuf::from).filter(|p| p.is_absolute()).map(|p| p.join("renowhere")).unwrap_or_default()
    } else if let Some(xdg) = env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute()) {
        // review B7: the XDG spec says an empty or relative XDG_DATA_HOME is ignored
        xdg.join("renowhere")
    } else {
        env::var_os("HOME").map(PathBuf::from).filter(|p| p.is_absolute()).map(|h| h.join(".local/share/renowhere")).unwrap_or_default()
    }
}

/// QA X4 (2026-12-02): one launcher per data folder: an OS lock on <root>/launcher.lock, held while the launcher runs
/// (released by the OS when it ends or crashes; not inherited by the game it starts). Err: another launcher holds it.
pub fn lock_instance(root: &Path) -> Result<File, String> {
    fs::create_dir_all(root).map_err(|e| format!("Cannot create {}: {e}", root.display()))?;
    let p = root.join("launcher.lock");
    let f = fs::OpenOptions::new().create(true).truncate(false).write(true).open(&p).map_err(|e| format!("Cannot open {}: {e}", p.display()))?;
    match f.try_lock() {
        Ok(()) => Ok(f),
        Err(fs::TryLockError::WouldBlock) => Err("reNowhere is already running (another launcher uses this data folder). Close it first.".into()),
        Err(fs::TryLockError::Error(e)) => { eprintln!("[launcher] {} cannot be locked ({e}); going on without the lock", p.display()); Ok(f) }
    }
}

/// the length of a path as Windows counts it (UTF-16 units)
pub fn path_len(p: &Path) -> usize { p.to_string_lossy().encode_utf16().count() }

/// Windows' limit is 259 characters. The game's own files take up to 70 below the data folder (the build's, which take more,
/// go elsewhere: crate::build::build_root_for)
pub const MAX_DATA_ROOT: usize = 180;

/// QA X5 (2026-12-02): the data folder must be an absolute path; an empty or relative one (RENOWHERE_HOME="", no
/// APPDATA / HOME) would create and delete the stores relative to the current folder
pub fn root_problem(root: &Path) -> Option<String> {
    let n = path_len(root);
    if cfg!(windows) && n > MAX_DATA_ROOT {
        return Some(format!("The folder reNowhere is in has a path that is too long for Windows ({n} characters, at most {MAX_DATA_ROOT} work): {}\n\nMove reNowhere to a shorter place, for example {}, and start it again.", root.display(), crate::build::PLAIN_EXAMPLE));
    }
    (!root.is_absolute()).then(|| format!("The data folder is not a full path ({:?}). Set RENOWHERE_HOME to a full path, or start reNowhere from a normal user session.", root.display().to_string()))
}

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
        } else if let Some(p) = portable_root() {
            p
        } else {
            user_root()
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

    /// the install record (crate::installrec): the imported discs and their files, next to launcher.cfg
    pub fn record(&self) -> PathBuf { self.root.join("discs.tsv") }
    /// the per-disc stores (crate::discstore): run/discs/<disc id>
    pub fn stores(&self) -> PathBuf { self.root.join("run").join("discs") }
    /// what the last assembly of the game folder placed (crate::discstore::reconcile)
    pub fn view_state(&self) -> PathBuf { self.root.join("view.tsv") }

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
    /// the build's warnings about the player's own tools (driver TOOL lines with status warn)
    pub warn: Vec<String>,
    /// pinned files a failed download left missing (driver MISSING lines: file names for <build cache>/downloads)
    pub missing: Vec<String>,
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

pub fn hash_file(path: &Path) -> io::Result<u64> {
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
    // the record before anything is written (QA L1, 2026-12-02): an older install's other discs move into their stores;
    // the disc being imported is not migrated (its files come from the disc now: the recovery when a file of an older
    // install differs, and --setup on an older install)
    let mut rec = record_migrated(paths, Some(disc.name))?;
    // into the disc's staged store (run/discs/<id>.part), verified file by file; it becomes the store when complete
    let root = crate::discstore::part_dir(&paths.stores(), disc.id);
    let need: u64 = disc.files.iter().filter(|f| fs::metadata(root.join(f.path)).map(|m| m.len() != f.size).unwrap_or(true)).map(|f| f.size).sum();
    if let Some(free) = crate::discstore::free_bytes(&paths.root) {
        if free < need + (64 << 20) { return Err(format!("Not enough free disk space for the game files: {} MB needed, {} MB free.", (need >> 20) + 64, free >> 20)); }
    }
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
    crate::discstore::commit_store(&paths.stores(), disc.id).map_err(|e| format!("Cannot store the disc files: {e}"))?;
    // a re-import renews this disc's files in the game folder (review 2026-12-01)
    crate::discstore::forget_disc(&paths.view_state(), disc.name)?;
    // the record: this disc added (a re-import replaces its entry; the first disc of an install is the base), then the
    // game folder assembled from the stores (edition gating step 2, advisor 2026-12-01)
    rec.add_disc(RecDisc::from_disc(disc));
    rec.save(&paths.record()).map_err(|e| format!("Cannot write {}: {}", paths.record().display(), e))?;
    assemble(paths, &rec)?;
    Ok(())
}

/// the disc of a record entry
pub fn disc_of(name: &str) -> Option<&'static Disc> { DISCS.iter().find(|d| d.name == name) }

/// the install record as it is now. A pre-store install (record version 1 or none: the files of its one disc directly
/// in the game folder) is migrated: the files that match the disc by size and hash move into its store; a file that
/// does not match stops it (import the disc again). Unrecorded files stay in the game folder.
pub fn current_record(paths: &Paths) -> Result<InstallRecord, String> { record_migrated(paths, None) }

/// current_record, without migrating the disc `skip` (one being imported)
fn record_migrated(paths: &Paths, skip: Option<&str>) -> Result<InstallRecord, String> {
    let mut rec = match InstallRecord::load(&paths.record()) {
        Some(r) => r,
        None => match Cfg::load(&paths.cfg).get("disc").and_then(disc_of) {
            Some(d) => InstallRecord { discs: vec![RecDisc::from_disc(d)], base: Some(d.name.to_string()) },
            None => return Ok(InstallRecord::default()),
        },
    };
    // QA X3: a recorded disc lists only files of its manifest (a hand-edited row cannot name another path)
    for d in rec.discs.iter_mut() {
        if let Some(m) = disc_of(&d.name) { d.files.retain(|f| m.files.iter().any(|x| x.path == f.path)); }
    }
    for d in rec.discs.iter().filter(|d| Some(d.name.as_str()) != skip) {
        let id = disc_of(&d.name).map(|x| x.id).ok_or_else(|| format!("Unknown disc in the install record: {}", d.name))?;
        if !crate::discstore::store_dir(&paths.stores(), id).exists() {
            if let Err(e) = crate::discstore::migrate(d, id, &paths.stores(), &paths.game_root()) {
                // a hand-edited bin/config.pc (review 2026-12-01): the disc's original cannot be rebuilt without the
                // disc; the edit is kept as the save folder's config.pc (read first by the game) when there is none yet
                let edited = paths.game_bin.join("config.pc");
                if e.starts_with("bin/config.pc") && edited.is_file() && !paths.saves.join("config.pc").exists() {
                    let kept = fs::create_dir_all(&paths.saves).and_then(|_| fs::copy(&edited, paths.saves.join("config.pc"))).is_ok();
                    if kept { return Err(format!("{e} (your changed config.pc was kept in the save folder)")); }
                }
                return Err(e);
            }
        }
    }
    if rec.base.is_none() { rec.base = rec.base_disc().map(|d| d.name.clone()); }
    // a record that cannot be written (read-only data folder, full disk) is still the record (QA L3): logged only
    if let Err(e) = rec.save(&paths.record()) { eprintln!("[launcher] cannot write {}: {e}", paths.record().display()); }
    Ok(rec)
}

/// the game folder assembled as the record's view (idempotent; also the recovery of an interrupted change): hard links
/// into the stores where the file system allows them, else copies (reconcile checks the free space for what it copies)
pub fn assemble(paths: &Paths, rec: &InstallRecord) -> Result<(), String> {
    use crate::discstore::{reconcile, Mode};
    let view = paths.game_root();
    fs::create_dir_all(&view).map_err(|e| format!("Cannot create {}: {}", view.display(), e))?;
    // link probe: a link from a store into the game folder
    let mode = match rec.base_disc().and_then(|b| disc_of(&b.name)).map(|d| crate::discstore::store_dir(&paths.stores(), d.id)) {
        Some(st) => {
            let probe = view.join(".link-probe");
            let _ = fs::remove_file(&probe);
            let ok = crate::discstore::files_in(&st).first().is_some_and(|f| fs::hard_link(f, &probe).is_ok());
            let _ = fs::remove_file(&probe);
            if ok { Mode::Link } else { Mode::Copy }
        }
        None => Mode::Copy,
    };
    let id_of = |n: &str| disc_of(n).map(|d| d.id.to_string());
    let r = reconcile(rec, &id_of, &paths.stores(), &view, &paths.view_state(), mode)?;
    if r.placed + r.removed > 0 { eprintln!("[launcher] game folder ({mode:?}): {} placed, {} removed, {} kept, {} copied", r.placed, r.removed, r.kept, r.copied); }
    let mut cfg = Cfg::load(&paths.cfg);
    if let Some(b) = rec.base_disc() { cfg.set("disc", &b.name); }
    cfg.save(&paths.cfg).map_err(|e| format!("Cannot write {}: {}", paths.cfg.display(), e))
}

/// check for later launches: the install record (migrated from an older install if needed), every disc's store, the
/// game folder re-assembled from them (cheap when nothing changed: sizes only), and the base disc's bugs.exe hashed
pub fn installed_ok(paths: &Paths, _cfg: &Cfg) -> bool {
    let rec = match current_record(paths) { Ok(r) => r, Err(e) => { eprintln!("[launcher] {e}"); return false } };
    let Some(base) = rec.base_disc() else { return false };
    let stores_ok = rec.discs.iter().all(|d| disc_of(&d.name).is_some_and(|x| store_present(d, &crate::discstore::store_dir(&paths.stores(), x.id))));
    if !stores_ok { eprintln!("[launcher] a disc's stored files are incomplete"); return false; }
    // QA L3 (2026-12-02): a write error while re-assembling (read-only data folder, a locked file, full disk) does not make
    // a complete install "not installed"; only missing or wrong game files below do
    if let Err(e) = assemble(paths, &rec) { eprintln!("[launcher] {e}"); }
    let root = paths.game_root();
    if !files_present(&rec, &root) { return false; }
    let Some(exe) = base.files.iter().find(|f| f.path.eq_ignore_ascii_case("bin/bugs.exe")) else { return false };
    hash_file(&root.join(&exe.path)).ok() == Some(exe.fnv) && paths.work.is_dir()
}

/// after a switch or a removal (never at a plain start: a hand-edited value is not clamped, as the original): a saved
/// game language the new game folder does not offer goes back to the base disc's installed value
pub fn reset_language_if_gone(paths: &Paths, rec: &InstallRecord) -> Result<(), String> {
    let Some(l) = current_language(paths) else { return Ok(()) };
    if paths.saves.join("config.pc").is_file() && !offered_languages(rec, &paths.game_root()).contains(&l) {
        if let Some(b) = fs::read(paths.game_bin.join("config.pc")).ok().filter(|b| b.len() > 8).map(|b| b[8]) { set_language(paths, b)?; }
    }
    Ok(())
}

/// the built game is for the current base disc (launcher.cfg built_base = its id, written after a build)
pub fn built_for_base(paths: &Paths) -> bool {
    let Some(rec) = InstallRecord::load(&paths.record()) else { return false };
    let Some(id) = rec.base_disc().and_then(|b| disc_of(&b.name)).map(|d| d.id) else { return false };
    // no key: a game built before it existed, from the install's first disc (review 2026-12-01: adding a disc to such an
    // install keeps that base and needs no rebuild)
    let first = rec.discs.first().and_then(|d| disc_of(&d.name)).map(|d| d.id);
    match Cfg::load(&paths.cfg).get("built_base") { Some(b) => b == id, None => first == Some(id) }
}

/// the game languages a player may choose in the launcher: only with a disc whose install offered a choice (the
/// Europe disc; the US disc's installer fixed the language) and, of those, the languages whose speech and loading
/// screens are installed (crate::installrec::offered_languages). Empty: no choice here, also when the game is the Europe
/// edition, which asks for the language itself at every start.
pub fn language_choices(paths: &Paths) -> Vec<u8> {
    let Some(rec) = InstallRecord::load(&paths.record()) else { return Vec::new() };
    if !rec.discs.iter().any(|r| DISCS.iter().any(|d| d.name == r.name && d.choose_language)) { return Vec::new(); }
    if base_chooses(&rec) { return Vec::new(); }
    offered_languages(&rec, &paths.game_root())
}

/// the game folder's base disc is one whose game opens with the language screen (the Europe edition)
fn base_chooses(rec: &InstallRecord) -> bool { rec.base_disc().and_then(|b| disc_of(&b.name)).is_some_and(|d| d.choose_language) }
pub fn opens_with_languages(paths: &Paths) -> bool { InstallRecord::load(&paths.record()).is_some_and(|r| base_chooses(&r)) }

/// the language the game will start in: config.pc byte 8 of the save folder's copy (the game reads it first), else of
/// the installed one
pub fn current_language(paths: &Paths) -> Option<u8> {
    [paths.saves.join("config.pc"), paths.game_bin.join("config.pc")].iter()
        .find_map(|p| fs::read(p).ok().filter(|b| b.len() > 8).map(|b| b[8]))
}

/// the player's language choice into config.pc byte 8 of the save folder's copy (made from the installed one when
/// missing); the installed files stay as the disc wrote them
pub fn set_language(paths: &Paths, lang: u8) -> Result<(), String> {
    let dst = paths.saves.join("config.pc");
    let src = if dst.is_file() { dst.clone() } else { paths.game_bin.join("config.pc") };
    let mut b = fs::read(&src).map_err(|e| format!("Cannot read {}: {}", src.display(), e))?;
    if b.len() <= 8 { return Err(format!("{} is too short", src.display())); }
    b[8] = lang;
    fs::create_dir_all(&paths.saves).map_err(|e| format!("Cannot create {}: {}", paths.saves.display(), e))?;
    let part = dst.with_extension("pc.part");
    fs::write(&part, &b).and_then(|_| fs::rename(&part, &dst)).map_err(|e| format!("Cannot write {}: {}", dst.display(), e))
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
    crate::renderer::apply(&mut command);   // under Wine: Vulkan or OpenGL, its DX12 shows a black window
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
        let st = crate::console::no_window(&mut Command::new(bin)).arg(&paths.game_bin).arg(&dump).arg("0").current_dir(&paths.work)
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
    // (until 0.4.0 curl.exe read its arguments in the ANSI code page, N150 S5 "テスト": the data folder became "???"): written into
    // the build folder (crate::build::build_root, plain ASCII), and the checked file is moved into place from Rust
    let part = crate::build::cache_dir(paths).join("downloads").join("4x-UltraSharp.safetensors.part");
    let r = (|| -> Result<(), String> {
        fs::create_dir_all(dest.parent().ok_or("bad path")?).map_err(|e| e.to_string())?;
        fs::create_dir_all(part.parent().ok_or("bad path")?).map_err(|e| e.to_string())?;
        // the part of an earlier attempt stays: net.rs goes on with it
        if let Ok(mut g) = p.lock() { g.total = MODEL_SIZE; g.file = "huggingface.co/Kim2091/UltraSharp".into(); }
        if let Err(e) = crate::net::download(MODEL_URL, &part, &mut |done, _| { if let Ok(mut g) = p.lock() { g.done = done; } }) {
            return Err(format!("The download failed ({e}). Check the connection (a new try goes on where this one stopped), or download the file yourself and use \"Choose file\"."));
        }
        let h = crate::sha256::file_hex(&part).map_err(|e| e.to_string())?;
        if h != MODEL_SHA256 { let _ = fs::remove_file(&part); return Err("The downloaded model does not match the expected file (sha256).".into()); }
        // another drive than the build folder: copied, then the part removed
        fs::rename(&part, &dest).or_else(|_| fs::copy(&part, &dest).map(|_| { let _ = fs::remove_file(&part); })).map_err(|e| format!("{}: {e}", dest.display()))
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
    let out = crate::console::no_window(&mut Command::new(bin)).arg("--bench").stderr(std::process::Stdio::null()).output().map_err(|e| e.to_string())?;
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

#[cfg(test)]
mod appimage_test {
    /// QA X1: the AppImage variables count only for a program inside $APPDIR
    #[test]
    fn appimage_vars_only_for_our_own_appimage() {
        use std::path::PathBuf;
        let d = std::env::temp_dir().join(format!("rn-appdir-{}", std::process::id()));
        std::fs::create_dir_all(d.join("usr/bin")).unwrap();
        std::fs::write(d.join("usr/bin/renowhere"), b"").unwrap();
        let img = Some("/games/renowhere.AppImage".into());
        let ours = super::appimage_of(img.clone(), Some(d.clone().into_os_string()), Some(d.join("usr/bin/renowhere")));
        assert_eq!(ours, Some((PathBuf::from("/games/renowhere.AppImage"), d.clone())));
        assert_eq!(super::appimage_of(img.clone(), Some(d.clone().into_os_string()), Some(PathBuf::from("/usr/bin/renowhere"))), None, "another AppImage's variables");
        assert_eq!(super::appimage_of(img, None, Some(d.join("usr/bin/renowhere"))), None);
        assert_eq!(super::appimage_of(Some("rel.AppImage".into()), Some(d.clone().into_os_string()), Some(d.join("usr/bin/renowhere"))), None);
        let _ = std::fs::remove_dir_all(&d);
    }
}

#[cfg(test)]
mod lock_test {
    /// QA X4: a second launcher on the same data folder is refused until the first ends
    #[test]
    fn one_launcher_per_data_folder() {
        let d = std::env::temp_dir().join(format!("rn-lock-{}", std::process::id()));
        let first = super::lock_instance(&d).unwrap();
        assert!(super::lock_instance(&d).unwrap_err().contains("already running"));
        drop(first);
        // a test on another thread that starts a process forks while the lock file is open: the child holds a copy of
        // the descriptor (and so the flock) until its exec closes it (O_CLOEXEC), a window of microseconds; it made this
        // check fail now and then in the parallel suite (2026-12-02). Free again within 2 s, as a launcher sees it.
        let free = (0..100).any(|_| { let ok = super::lock_instance(&d).is_ok(); if !ok { std::thread::sleep(std::time::Duration::from_millis(20)); } ok });
        assert!(free, "free again after the first ends");
        let _ = std::fs::remove_dir_all(&d);
    }
}

#[cfg(test)]
mod root_test {
    /// QA X5: only an absolute data folder is accepted
    #[test]
    fn data_folder_must_be_absolute() {
        use std::path::Path;
        assert!(super::root_problem(Path::new("")).is_some());
        assert!(super::root_problem(Path::new(".")).is_some());
        assert!(super::root_problem(Path::new("data/renowhere")).is_some());
        assert!(super::root_problem(&std::env::temp_dir().join("renowhere")).is_none());
    }
}

#[cfg(test)]
mod portable_test {
    /// portable.txt next to the launcher puts the root in renowhere-data beside it
    #[test]
    fn portable_root() {
        let d = std::env::temp_dir().join(format!("rn-portable-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&d);
        let exe = d.join("renowhere.AppImage");
        let user = d.join("user");
        assert_eq!(super::portable_root_for(&exe, &user), None);
        std::fs::write(d.join("portable.txt"), b"").unwrap();
        assert_eq!(super::portable_root_for(&exe, &user), Some(d.join("renowhere-data")), "no older install: portable");
        std::fs::create_dir_all(&user).unwrap();
        std::fs::write(user.join("launcher.cfg"), b"").unwrap();
        assert_eq!(super::portable_root_for(&exe, &user), None, "an older per-user install is kept");
        std::fs::create_dir_all(d.join("renowhere-data")).unwrap();
        assert_eq!(super::portable_root_for(&exe, &user), Some(d.join("renowhere-data")), "an existing portable folder wins");
        let _ = std::fs::remove_dir_all(&d);
    }
}

/// the pack is complete: the upscaler's completion marker (complete.txt, written after its last texture), or for a pack made
/// before the marker at least the disc's texture count (player report P7, 2026-12-05: a run ended by closing the launcher
/// left 1059 of 4121 textures, and the Upscale screen took it for a finished pack)
pub fn texpack_complete(dir: &std::path::Path, expected: Option<usize>) -> bool {
    dir.join("complete.txt").is_file() || expected.is_some_and(|n| n > 0 && texpack_count_in(dir) >= n)
}
fn texpack_count_in(dir: &std::path::Path) -> usize {
    fs::read_dir(dir).map(|rd| rd.flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".rgba")).count()).unwrap_or(0)
}

/// the colour tag of a texture pack folder: None when it has no "*.rgba" file; Some("ps1") when <dir>/colour.txt (trimmed)
/// is exactly "ps1"; otherwise Some("pc") (no tag file = a pack made before the tag, graded PC colours; 2026-12-02)
pub fn texpack_colour(dir: &std::path::Path) -> Option<&'static str> {
    let any = fs::read_dir(dir).ok()?.flatten().any(|e| e.file_name().to_string_lossy().ends_with(".rgba"));
    if !any { return None; }
    Some(if fs::read_to_string(dir.join("colour.txt")).map(|t| t.trim() == "ps1").unwrap_or(false) { "ps1" } else { "pc" })
}

#[cfg(test)]
mod texpack_colour_tests {
    use super::texpack_colour;
    use std::fs;
    #[test]
    fn tag_of_a_pack_folder() {
        let d = std::env::temp_dir().join(format!("rn-texpack-colour-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        assert_eq!(texpack_colour(&d), None, "empty");
        fs::write(d.join("abc_4x4.rgba"), "").unwrap();
        assert_eq!(texpack_colour(&d), Some("pc"), "no tag");
        fs::write(d.join("colour.txt"), "ps1\n").unwrap();
        assert_eq!(texpack_colour(&d), Some("ps1"));
        fs::write(d.join("colour.txt"), "pc").unwrap();
        assert_eq!(texpack_colour(&d), Some("pc"));
        fs::remove_dir_all(&d).unwrap();
        assert_eq!(texpack_colour(&d), None, "missing folder");
    }
    /// P7 (2026-12-05): a pack the launcher's close cut short is not complete; the marker or (packs from before it) the full
    /// count is
    #[test]
    fn pack_complete_by_marker_or_count() {
        let d = std::env::temp_dir().join(format!("rn-texpack-complete-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        for i in 0..3 { fs::write(d.join(format!("{i:016x}_4x4.rgba")), "").unwrap(); }
        fs::write(d.join("colour.txt"), "ps1\n").unwrap();
        fs::write(d.join("0000000000000009_4x4.rgba.part"), "").unwrap();
        assert!(!super::texpack_complete(&d, Some(5)), "3 of 5, tagged, no marker: partial (the N150 case)");
        assert!(!super::texpack_complete(&d, None), "unknown disc, no marker");
        assert!(super::texpack_complete(&d, Some(3)), "an old pack with the full count");
        fs::write(d.join("complete.txt"), "5\n").unwrap();
        assert!(super::texpack_complete(&d, Some(5)) && super::texpack_complete(&d, None), "the marker");
        fs::remove_dir_all(&d).unwrap();
    }
}

#[cfg(test)]
mod language_tests {
    use super::*;
    /// only a game whose base disc is the Europe edition opens with the language screen (and starts without a level); with the
    /// US disc as the base the launcher's own button stays
    #[test]
    fn the_base_disc_decides() {
        let d = |id: &str| RecDisc::from_disc(DISCS.iter().find(|d| d.id == id).unwrap());
        let rec = |discs: Vec<RecDisc>, base: Option<&str>| InstallRecord { base: base.map(|b| d(b).name), discs };
        assert!(!base_chooses(&rec(vec![], None)), "nothing installed");
        assert!(!base_chooses(&rec(vec![d("us16")], None)) && base_chooses(&rec(vec![d("eu10")], None)));
        assert!(base_chooses(&rec(vec![d("us16"), d("eu10")], Some("eu10"))));
        assert!(!base_chooses(&rec(vec![d("us16"), d("eu10")], Some("us16"))));
    }
}
