//! Option C (2026-11-27): the launcher builds the game from the shipped source tree and the player's own bugs.exe by
//! running the Python driver tools/build_game.py (fetches the pinned tools, decompiles, generates, compiles) and showing
//! its progress. Windows gets its Python from the pinned embeddable zip first. Draft by the local model (spec5);
//! rewritten in review (no panics, the pin parser offsets, the curl wait, STAGE parsing, the child handle, stderr).
use std::env;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::setup::{Paths, Shared};

/// the driver's cache: downloads, tools, Rust toolchain, decompile, build target, logs
pub fn cache_dir(paths: &Paths) -> PathBuf { paths.root.join("build-cache") }

/// the built game programs (renowhere-game, renowhere-texdump, renowhere-upscale) and build-id.txt
pub fn game_dir(paths: &Paths) -> PathBuf { paths.root.join("game") }

const EXT: &str = if cfg!(windows) { ".exe" } else { "" };

/// the source tree the game is built from: $RENOWHERE_SRC, else `source/port4` next to the launcher (the package), else
/// the port4 tree a developer build runs from (an ancestor with tools/build_game.py)
pub fn source_tree() -> Option<PathBuf> {
    if let Ok(src) = env::var("RENOWHERE_SRC") { return Some(PathBuf::from(src)); }
    let mut dir = env::current_exe().ok()?.parent()?.to_path_buf();
    for _ in 0..7 {
        // the package: source/port4
        let pkg = dir.join("source").join("port4");
        if pkg.join("tools").join("build_game.py").is_file() { return Some(pkg); }
        if dir.join("tools").join("build_game.py").is_file() { return Some(dir); }
        dir = dir.parent()?.to_path_buf();
    }
    None
}

/// a completed build is installed
pub fn built_ok(paths: &Paths) -> bool {
    let d = game_dir(paths);
    d.join("build-id.txt").is_file() && d.join(format!("renowhere-game{EXT}")).is_file() && same_source(&d)
}

/// the installed game was built from this launcher's source: the package's tree.sha256 hash equals the one the build
/// recorded (source-id.txt); an update (or a game from 0.2.0, which recorded none) is built again. A developer tree
/// without tree.sha256 counts as the same.
fn same_source(game: &Path) -> bool {
    let Some(tree) = source_tree().map(|t| t.join("tree.sha256")).filter(|t| t.is_file()) else { return true };
    let Ok(want) = crate::sha256::file_hex(&tree) else { return true };
    fs::read_to_string(game.join("source-id.txt")).map(|s| s.trim() == want).unwrap_or(false)
}

/// (url, sha256) of a tool in tools/build_tools.json (plain text search, no JSON crate)
pub fn tool_pin(tree: &Path, name: &str) -> Option<(String, String)> {
    let text = fs::read_to_string(tree.join("tools").join("build_tools.json")).ok()?;
    let at = text.find(&format!("\"{name}\":"))?;
    let field = |key: &str| -> Option<String> {
        let pat = format!("\"{key}\": \"");
        let s = at + text[at..].find(&pat)? + pat.len();
        Some(text[s..s + text[s..].find('"')?].to_string())
    };
    Some((field("url")?, field("sha256")?))
}

/// the Python that runs the driver: python3 on Linux (a listed prerequisite); on Windows the pinned embeddable package,
/// downloaded once into the cache (curl.exe and tar.exe ship with Windows 10+)
pub fn python(paths: &Paths, tree: &Path, p: &Shared) -> Result<PathBuf, String> {
    if !cfg!(windows) { return Ok(PathBuf::from("python3")); }
    let dir = cache_dir(paths).join("python");
    if dir.join("python.exe").is_file() { return Ok(dir.join("python.exe")); }
    let (url, sha) = tool_pin(tree, "python-windows").ok_or("The source tree has no Python pin (tools/build_tools.json).")?;
    let name = url.rsplit('/').next().unwrap_or("python.zip").to_string();
    let dl = cache_dir(paths).join("downloads");
    fs::create_dir_all(&dl).map_err(|e| e.to_string())?;
    let (zip, part) = (dl.join(&name), dl.join(format!("{name}.part")));
    if crate::sha256::file_hex(&zip).ok().as_deref() != Some(sha.as_str()) {
        let _ = fs::remove_file(&part);
        let mut c = Command::new("curl.exe")
            .args(["--fail", "--location", "--proto", "=https", "--silent", "--show-error", "--output"]).arg(&part).arg(&url)
            .stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e| format!("curl did not start ({e})"))?;
        if let Ok(mut g) = p.lock() { g.file = "Downloading Python".into(); g.total = 0; }
        let st = loop {
            if let Some(st) = c.try_wait().map_err(|e| e.to_string())? { break st; }
            if let Ok(mut g) = p.lock() { g.done = fs::metadata(&part).map(|m| m.len()).unwrap_or(0); }
            std::thread::sleep(Duration::from_millis(200));
        };
        if !st.success() { let _ = fs::remove_file(&part); return Err(format!("The Python download failed ({url}). Check the connection.")); }
        if crate::sha256::file_hex(&part).map_err(|e| e.to_string())? != sha {
            let _ = fs::remove_file(&part);
            return Err("The Python download does not match its checksum.".into());
        }
        fs::rename(&part, &zip).map_err(|e| e.to_string())?;
    }
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let st = Command::new("tar.exe").arg("-xf").arg(&zip).arg("-C").arg(&dir).status().map_err(|e| format!("tar did not start ({e})"))?;
    if !st.success() || !dir.join("python.exe").is_file() { return Err("Unpacking Python failed.".into()); }
    Ok(dir.join("python.exe"))
}

fn label(stage: &str) -> &str {
    match stage {
        "preflight" => "Checking", "fetch" => "Downloading tools", "unpack" => "Unpacking tools", "rust" => "Installing Rust",
        "decompile" => "Reading the game program", "gen" => "Generating the game code", "cargo" => "Compiling",
        "install" => "Installing", "cleanup" => "Cleaning up", s => s,
    }
}

/// worker thread: runs the driver and maps its STAGE / PROGRESS / ERROR / BUILD lines into `p`; the running driver is
/// kept in `child` (so the launcher can stop it); errors end in p.error, the end in p.finished
pub fn run_build(paths: &Paths, delete_cache: bool, p: Shared, child: Arc<Mutex<Option<Child>>>) {
    let r = (|| -> Result<(), String> {
        let tree = source_tree().ok_or("The game's source files are missing next to the launcher.")?;
        let tree = writable_tree(paths, &tree, &p)?;
        let exe = ["bugs.exe", "BUGS.EXE"].iter().map(|n| paths.game_bin.join(n)).find(|p| p.is_file())
            .ok_or("bugs.exe is missing from the copied game files.")?;
        let py = python(paths, &tree, &p)?;
        let mut cmd = Command::new(&py);
        cmd.arg(tree.join("tools").join("build_game.py")).arg("--exe").arg(&exe)
            .arg("--cache").arg(cache_dir(paths)).arg("--out").arg(game_dir(paths));
        if delete_cache { cmd.arg("--delete-cache"); }
        // the driver's own stderr (a Python start-up error before it can print ERROR) goes to the build logs
        let logs = cache_dir(paths).join("logs");
        let _ = std::fs::create_dir_all(&logs);
        let err_log = std::fs::File::create(logs.join("driver-stderr.log")).map(Stdio::from).unwrap_or_else(|_| Stdio::null());
        cmd.env("PYTHONUTF8", "1");
        let mut c = cmd.current_dir(&tree).stdout(Stdio::piped()).stderr(err_log).spawn()
            .map_err(|e| format!("The build did not start ({}: {e}).", py.display()))?;
        let out = c.stdout.take().ok_or("no build output")?;
        if let Ok(mut g) = child.lock() { *g = Some(c); }
        let (mut err, mut id) = (None, None);
        for line in BufReader::new(out).lines() {
            let Ok(line) = line else { break };
            let mut w = line.splitn(5, ' ');
            match w.next() {
                Some("STAGE") => {
                    let st = w.next().unwrap_or("");
                    if w.next() == Some("start") { if let Ok(mut g) = p.lock() { g.file = label(st).into(); g.done = 0; g.total = 0; } }
                }
                Some("PROGRESS") => {
                    let st = w.next().unwrap_or("");
                    let done = w.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                    let total = w.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                    let text = w.next().unwrap_or("").trim();
                    if let Ok(mut g) = p.lock() {
                        g.done = done; g.total = total;
                        g.file = if text.is_empty() { label(st).into() } else { format!("{} – {text}", label(st)) };
                    }
                }
                Some("ERROR") => err = Some(line[6..].to_string()),
                Some("BUILD") => id = Some(line[6..].to_string()),
                _ => {}
            }
        }
        let st = child.lock().ok().and_then(|mut g| g.take()).map(|mut c| c.wait());
        if let Some(e) = err { return Err(e); }
        match st {
            Some(Ok(s)) if s.success() && id.is_some() => Ok(()),
            Some(Ok(s)) => Err(format!("The build stopped (exit {}). Details: {}", s.code().unwrap_or(-1), cache_dir(paths).join("logs").display())),
            _ => Err("The build was stopped.".into()),
        }
    })();
    if let Ok(mut g) = p.lock() { if let Err(e) = r { g.error = Some(e); } g.finished = true; }
}
/// the source tree the build runs in: `tree` itself, except inside an AppImage (APPIMAGE set), whose files are read-only:
/// then the shipped `source` folder (the nearest ancestor named "source") is copied once to <cache>/source, again when its
/// marker .tree.sha256 differs from tree/tree.sha256 (a new version). Draft by the local model; review fixes: the copy
/// helper (a lock held across its recursion, symlinks followed).
pub fn writable_tree(paths: &Paths, tree: &Path, p: &Shared) -> Result<PathBuf, String> {
    if env::var_os("APPIMAGE").is_none() { return Ok(tree.to_path_buf()); }

    let source_dir = tree.ancestors().find(|a| a.file_name().is_some_and(|n| n == "source"))
        .ok_or("The source folder inside the AppImage was not found.")?;

    let cache_source = cache_dir(paths).join("source");
    let marker_file = cache_source.join(".tree.sha256");

    let tree_sha256 = fs::read_to_string(tree.join("tree.sha256")).unwrap_or_default();
    let cache_sha256 = fs::read_to_string(&marker_file).unwrap_or_default();

    if tree_sha256 != cache_sha256 {
        let _ = fs::remove_dir_all(&cache_source);
        if let Err(e) = fs::create_dir_all(&cache_source) {
            return Err(format!("Failed to create cache source dir: {}", e));
        }

        if let Ok(mut g) = p.lock() { g.file = "Preparing the source files".into(); g.done = 0; g.total = 0; }
        copy_recursive(source_dir, &cache_source)?;
        fs::write(&marker_file, tree_sha256).map_err(|e| format!("Failed to write marker: {}", e))?;
    }

    let rel_path = tree.strip_prefix(source_dir)
        .map_err(|_| "Failed to determine relative path".to_string())?;
    Ok(cache_source.join(rel_path))
}

/// `source` into `dest`: directories and regular files only (symlinks and special files are skipped)
fn copy_recursive(source: &Path, dest: &Path) -> Result<(), String> {
    fs::create_dir_all(dest).map_err(|e| format!("Copying the source failed ({}: {e})", dest.display()))?;
    for entry in fs::read_dir(source).map_err(|e| format!("Copying the source failed ({}: {e})", source.display()))? {
        let entry = entry.map_err(|e| format!("Copying the source failed ({e})"))?;
        let (from, to) = (entry.path(), dest.join(entry.file_name()));
        let kind = entry.file_type().map_err(|e| format!("Copying the source failed ({e})"))?;
        if kind.is_dir() { copy_recursive(&from, &to)?; }
        else if kind.is_file() { fs::copy(&from, &to).map_err(|e| format!("Copying the source failed ({}: {e})", from.display()))?; }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_source_follows_the_tree_manifest() {
        let base = env::temp_dir().join(format!("rn-same-source-{}", std::process::id()));
        let (tree, game) = (base.join("port4"), base.join("game"));
        fs::create_dir_all(&tree).unwrap(); fs::create_dir_all(&game).unwrap();
        fs::write(tree.join("tree.sha256"), "abc  x\n").unwrap();
        env::set_var("RENOWHERE_SRC", &tree);
        assert!(!same_source(&game), "a game without source-id.txt (0.2.0) is rebuilt");
        let id = crate::sha256::file_hex(&tree.join("tree.sha256")).unwrap();
        fs::write(game.join("source-id.txt"), format!("{id}\n")).unwrap();
        assert!(same_source(&game), "the same source is not rebuilt");
        // on a small stack (the Windows main thread has 1 MB; a 1 MiB stack buffer overflowed it, N150 0.2.1 test)
        let g2 = game.clone();
        assert!(std::thread::Builder::new().stack_size(512 * 1024).spawn(move || same_source(&g2)).unwrap().join().unwrap());
        fs::write(tree.join("tree.sha256"), "abd  x\n").unwrap();
        assert!(!same_source(&game), "an update is rebuilt");
        fs::remove_file(tree.join("tree.sha256")).unwrap();
        assert!(same_source(&game), "a developer tree without a manifest counts as the same");
        env::remove_var("RENOWHERE_SRC");
        let _ = fs::remove_dir_all(&base);
    }
}
