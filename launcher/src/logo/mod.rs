//! The title's logo made sharp, on the player's computer and from the player's own disc: a process of its own beside the setup
//! (`renowhere --title-logo`) at the lowest priority. It writes the pictures that titlelogo.rs here and in the game read. The setup
//! does not wait for it, and whatever goes wrong in it, the game's own texture stays.
mod fit;
mod languages;
mod num;
mod paint;
mod shape;
mod title;
use crate::setup::Paths;
use crate::titlelogo::{file, LANGUAGES, POINTS};
use std::path::{Path, PathBuf};

/// pixels for four points, for lower and for higher screens
const SIZES: [u32; 2] = [9, 12];
/// raised when the pictures come out differently: what an earlier version gave up on is tried again
const VERSION: &str = "1";
/// so many starts that ended without all pictures (the computer switched off, a fault), then no more
const TRIES: u32 = 5;
const MAGIC: &[u8] = b"reNowhere title pictures 1\n";

fn folder(root: &Path) -> PathBuf { root.join("title-logo") }
/// the small pictures of the other languages, kept from the disc; the installed game has no use for them
fn kept(root: &Path) -> PathBuf { folder(root).join("disc-pictures.bin") }
fn state(root: &Path) -> PathBuf { folder(root).join("state.txt") }

fn is_there(root: &Path, l: &str) -> bool {
    SIZES.iter().all(|k| std::fs::metadata(folder(root).join(file(l, POINTS.0 * k / 4, POINTS.1 * k / 4))).is_ok_and(|m| m.is_file() && m.len() == (POINTS.0 * k / 4 * (POINTS.1 * k / 4) * 4) as u64))
}
/// the languages whose picture is missing and can be made
fn missing(root: &Path) -> Vec<&'static str> {
    let all = kept(root).is_file();
    LANGUAGES.into_iter().filter(|l| (*l == "en" || all) && !is_there(root, l)).collect()
}
/// how often it was begun without an end; u32::MAX: it cannot be done with what is there
fn tries(root: &Path) -> u32 {
    let t = std::fs::read_to_string(state(root)).unwrap_or_default();
    match t.trim().split_once(' ') { Some((VERSION, "never")) => u32::MAX, Some((VERSION, n)) => n.parse().unwrap_or(0), _ => 0 }
}

fn write(p: &Path, b: &[u8]) -> std::io::Result<()> {
    if let Some(d) = p.parent() { std::fs::create_dir_all(d)?; }
    let tmp = p.with_extension("part");
    std::fs::write(&tmp, b)?;
    std::fs::rename(&tmp, p)
}

/// the disc's start program, while the disc is there: its pictures are kept. Without them only English gets a sharp logo
pub fn keep_pictures(root: &Path, program: Option<Vec<u8>>) {
    let _ = std::fs::remove_file(state(root));
    let Some(p) = program.as_deref().and_then(languages::pictures) else { eprintln!("[launcher] the disc's small title pictures were not found: a sharp logo in English only"); return };
    let mut b = MAGIC.to_vec();
    for p in &p { b.extend(p.px.iter().flat_map(|c| [c[0] as u8, c[1] as u8, c[2] as u8])); }
    if let Err(e) = write(&kept(root), &b) { eprintln!("[launcher] the disc's small title pictures cannot be kept: {e}"); }
}
fn read_pictures(root: &Path) -> Option<Vec<title::Pic>> {
    let b = std::fs::read(kept(root)).ok()?;
    let (w, h) = languages::SIZE;
    let b = b.strip_prefix(MAGIC).filter(|b| b.len() == w * h * 3 * languages::PICTURES.len())?;
    Some(b.chunks_exact(w * h * 3).map(|p| title::Pic { w, h, px: p.chunks_exact(3).map(|c| [c[0] as f64, c[1] as f64, c[2] as f64, 255.0]).collect() }).collect())
}

/// the process is started when a picture is missing and the game's files are there; it ends at once when another one runs
pub fn begin(paths: &Paths) {
    if missing(&paths.root).is_empty() || tries(&paths.root) >= TRIES || !paths.game_root().join(crate::theme::THEME.pack).is_file() { return; }
    let Ok(exe) = std::env::current_exe() else { return };
    let mut c = std::process::Command::new(exe);
    c.arg("--title-logo").stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    #[cfg(unix)]
    { use std::os::unix::process::CommandExt; c.process_group(0); }
    #[cfg(windows)]
    { use std::os::windows::process::CommandExt; c.creation_flags(0x0800_0000 | 0x40); }   // CREATE_NO_WINDOW, IDLE_PRIORITY_CLASS
    match c.spawn() { Ok(_) => eprintln!("[launcher] the title logo is being made in the background"), Err(e) => eprintln!("[launcher] the title logo is not made: {e}") }
}

#[cfg(unix)]
fn step_back() {
    extern "C" { fn nice(by: std::ffi::c_int) -> std::ffi::c_int; }
    unsafe { nice(19); }
}
#[cfg(not(unix))]
fn step_back() {}   // the process was started so

/// the process
pub fn run(paths: &Paths) {
    step_back();
    let root = &paths.root;
    if std::fs::create_dir_all(folder(root)).is_err() { return; }
    let Ok(lock) = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(folder(root).join("lock")) else { return };
    if let Err(std::fs::TryLockError::WouldBlock) = lock.try_lock() { return; }
    if missing(root).is_empty() || tries(root) >= TRIES { return; }
    if write(&state(root), format!("{VERSION} {}\n", tries(root) + 1).as_bytes()).is_err() { return; }
    let t = std::time::Instant::now();
    let threads = std::thread::available_parallelism().map_or(1, |n| (n.get() / 2).max(1));
    let r = make(root, std::fs::read(paths.game_root().join(crate::theme::THEME.pack)).ok(), threads);
    let text = match &r { Ok(l) => format!("made in {} s with {threads} threads: {}\n", t.elapsed().as_secs(), l.join(" ")), Err(e) => format!("not made: {e}\n") };
    let _ = write(&folder(root).join("log.txt"), text.as_bytes());
    match r {
        Ok(_) => { let _ = std::fs::remove_file(state(root)); }
        Err(Fault::Never(_)) => { let _ = write(&state(root), format!("{VERSION} never\n").as_bytes()); }
        Err(Fault::Later(_)) => {}
    }
}

enum Fault { Never(&'static str), Later(String) }
impl std::fmt::Display for Fault { fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { match self { Fault::Never(e) => f.write_str(e), Fault::Later(e) => f.write_str(e) } } }

/// the missing pictures, English first
fn make(root: &Path, pack: Option<Vec<u8>>, threads: usize) -> Result<Vec<&'static str>, Fault> {
    let want = missing(root);
    let pack = pack.ok_or(Fault::Later("the game's files cannot be read".into()))?;
    let i = crate::gameart::logo_texture(&pack, &crate::theme::THEME).ok_or(Fault::Never("this disc's title has another picture"))?;
    // the disc's 32 steps of each colour as the game shows them, eight apart (the reader stretches them to 255)
    let step = |v: u8| (v & 0xf8) as f64;
    let a = title::Pic { w: i.w as usize, h: i.h as usize, px: i.px.chunks_exact(4).map(|c| [step(c[0]), step(c[1]), step(c[2]), c[3] as f64]).collect() };
    let t = title::trace(&a, threads).ok_or(Fault::Never("the title's letters were not found"))?;
    let en = title::finish(&t, &a).ok_or(Fault::Never("the title's colours were not found"))?;
    let save = |l: &'static str, f: &title::Logo| -> Result<(), Fault> {
        for k in SIZES {
            let (w, h, px) = title::draw(f, k as f64 / 4.0, [POINTS.0 as f64, POINTS.1 as f64]);
            write(&folder(root).join(file(l, w as u32, h as u32)), &px).map_err(|e| Fault::Later(format!("cannot be written ({})", e.kind())))?;
        }
        Ok(())
    };
    if want.contains(&"en") { save("en", &en)?; }
    if want.iter().any(|l| *l != "en") {
        let p = read_pictures(root).ok_or(Fault::Never("the kept pictures of the disc are damaged"))?;
        for (l, f) in languages::trace(&p, &t, &en, threads).ok_or(Fault::Never("the other languages' letters were not found"))? { if want.contains(&l) { save(l, &f)?; } }
    }
    Ok(want)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn root(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("title-logo-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(folder(&d)).unwrap();
        d
    }
    fn put(d: &Path, l: &str) { for k in SIZES { let (w, h) = (POINTS.0 * k / 4, POINTS.1 * k / 4); std::fs::write(folder(d).join(file(l, w, h)), vec![1; (w * h * 4) as usize]).unwrap(); } }

    #[test]
    fn only_what_is_missing_and_possible_is_made() {
        let d = root("missing");
        assert_eq!(missing(&d), ["en"]);
        keep_pictures(&d, None);
        keep_pictures(&d, Some(vec![0; 5000]));
        assert_eq!(missing(&d), ["en"], "a program without pictures");
        std::fs::write(kept(&d), b"").unwrap();
        assert_eq!(missing(&d), LANGUAGES);
        for l in ["en", "de"] { put(&d, l); }
        assert_eq!(missing(&d), ["fr", "es", "nl"]);
        std::fs::write(folder(&d).join(file("de", 1224, 288)), [1; 40]).unwrap();
        assert!(missing(&d).contains(&"de"), "a picture cut off is made again");
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn a_fault_leaves_no_picture_and_is_not_repeated_for_ever() {
        let d = root("fault");
        assert!(matches!(make(&d, None, 1), Err(Fault::Later(_))));
        assert!(matches!(make(&d, Some(vec![0xff; 4096]), 1), Err(Fault::Never(_))));
        assert_eq!(missing(&d), ["en"]);
        assert_eq!(tries(&d), 0);
        for (text, n) in [("1 3\n", 3), ("1 never\n", u32::MAX), ("0 never\n", 0), ("rubbish", 0), ("1 x", 0)] { std::fs::write(state(&d), text).unwrap(); assert_eq!(tries(&d), n, "{text}"); }
        std::fs::write(state(&d), "1 never\n").unwrap();
        keep_pictures(&d, None);
        assert_eq!(tries(&d), 0, "a disc chosen again is a new beginning");
        std::fs::write(kept(&d), b"broken").unwrap();
        assert!(read_pictures(&d).is_none());
        std::fs::remove_dir_all(&d).unwrap();
    }
}
