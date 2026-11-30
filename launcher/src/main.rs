//! reNowhere launcher. First launch: setup window (disc image -> verified extraction -> art -> optional
//! upscaling); later launches: start the game directly. `--setup` reopens the setup.
mod art;
mod build;
mod desktop;
mod gfx;
mod iso;
mod manifest;
mod setup;
mod sha256;
mod ui;

fn make_manifest(iso_path: &str, name: &str) -> std::io::Result<()> {
    let mut iso = iso::Iso::open(std::path::Path::new(iso_path))?;
    let dirs = ["bin/", "bze/", "data/", "speeches/", "track/"];
    let mut files: Vec<iso::IsoEntry> = iso.entries.iter().filter(|e| !e.is_dir)
        .filter_map(|e| e.path.strip_prefix("Datas/").filter(|r| dirs.iter().any(|d| r.starts_with(d)) || r.eq_ignore_ascii_case("ScrnBgEn.bmp")).map(|r| iso::IsoEntry { path: r.to_string(), lba: e.lba, size: e.size, is_dir: false }))
        .collect();
    files.sort_by(|a, b| a.path.cmp(&b.path));
    println!("    Disc {{ name: {name:?}, files: &[");
    for f in &files {
        struct H(u64); impl std::io::Write for H { fn write(&mut self, b: &[u8]) -> std::io::Result<usize> { self.0 = setup::fnv1a64(self.0, b); Ok(b.len()) } fn flush(&mut self) -> std::io::Result<()> { Ok(()) } }
        let mut h = H(setup::FNV_START);
        let e = iso::IsoEntry { path: format!("Datas/{}", f.path), lba: f.lba, size: f.size, is_dir: false };
        iso.copy_to(&e, &mut h, &mut |_| {})?;
        println!("        ManFile {{ path: {:?}, size: {}, fnv: 0x{:016x} }},", f.path, f.size, h.0);
    }
    println!("    ] }},");
    Ok(())
}

/// the game's command line = what the disc's own starter Datas\BugsBunny.exe passes to bin\bugs.exe (" /opengl /b00":
/// the title). Without a level the game loads level 2, ..\BZE\LANGUAGE.BZE (language selection), which this disc does
/// not have, and quits at once (N150 run B, 2026-11-27; the original and BBLIT do the same).
const CMDLINE: &str = "bugs.exe /OPENGL /B00";

fn start_game(paths: &setup::Paths) -> ! {
    desktop::install();   // the app menu entry, refreshed at every start
    let Some(mut c) = setup::game_command(paths, CMDLINE) else {
        eprintln!("[launcher] the game program was not found next to the launcher (renowhere-game)");
        std::process::exit(2);
    };
    eprintln!("[launcher] starting {:?}", c.get_program());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let e = c.exec();   // the launcher becomes the game (one process for the desktop / Steam)
        eprintln!("[launcher] cannot start the game: {e}");
        std::process::exit(2);
    }
    #[cfg(not(unix))]
    match c.status() {
        Ok(s) => std::process::exit(s.code().unwrap_or(0)),
        Err(e) => { eprintln!("[launcher] cannot start the game: {e}"); std::process::exit(2); }
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.get(1).map(|s| s.as_str()) == Some("--make-manifest") {
        if let Err(e) = make_manifest(&a[2], a.get(3).map(|s| s.as_str()).unwrap_or("PC CD 1999")) { eprintln!("{e}"); std::process::exit(1); }
        return;
    }
    let force_setup = a.iter().any(|s| s == "--setup");
    let paths = setup::Paths::new();
    let cfg = setup::Cfg::load(&paths.cfg);
    if !force_setup && cfg.get("setup") == Some("done") {
        if setup::installed_ok(&paths, &cfg) && build::built_ok(&paths) { start_game(&paths); }
        eprintln!("[launcher] the installed game files are incomplete: setup again");
    }
    match ui::run(&paths) {
        ui::Outcome::Play => start_game(&paths),
        ui::Outcome::Quit => {}
    }
}

#[cfg(test)]
mod t { #[test] fn list() { let i = crate::iso::Iso::open(std::path::Path::new(&std::env::var("RENOWHERE_TEST_ISO").expect("RENOWHERE_TEST_ISO: the disc image for this test"))).unwrap(); println!("{} {}", i.volume_id, i.entries.len()); for e in i.entries.iter().take(12) { println!("{:?}", e); } } }
#[cfg(test)]
mod extract_test {
    /// copies the user's ISO into a scratch home and checks the installed check (LOCAL: needs the ISO)
    #[test] fn extract_iso() {
        let home = std::env::var("RENOWHERE_TEST_HOME").expect("RENOWHERE_TEST_HOME: a scratch home for this test");
        std::env::set_var("RENOWHERE_HOME", home);
        let paths = crate::setup::Paths::new();
        let src = crate::setup::Source::from_path(std::path::Path::new(concat!(env!("HOME"), "/Projects/renowhere/bugsbunny/Bugs Bunny Lost in Time.iso")));
        let disc = crate::setup::identify(&src).unwrap();
        let p: crate::setup::Shared = Default::default();
        let t = std::time::Instant::now();
        crate::setup::extract(src, disc, &paths, p.clone());
        let g = p.lock().unwrap();
        println!("extract {:?} {} / {} err {:?}", t.elapsed(), g.done, g.total, g.error);
        assert!(g.error.is_none() && g.done == g.total);
        let mut cfg = crate::setup::Cfg::load(&paths.cfg);
        cfg.set("setup", "done");
        assert!(crate::setup::installed_ok(&paths, &cfg));
    }
}
