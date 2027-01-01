// release builds on Windows are GUI programs: no console window on a double-click (console.rs; Coordinator 2026-12-19)
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
//! reNowhere launcher. First launch: setup window (disc image -> verified extraction -> art -> optional
//! upscaling); later launches: start the game directly. `--setup` reopens the setup.
mod art;
mod build;
mod console;
mod desktop;
mod discstore;
mod gameart;
mod logo;
mod titlelogo;
mod gfx;
mod installrec;
mod iso;
mod look;
mod manifest;
mod own;
mod owntools;
mod ps1import;
mod setup;
mod sha256;
mod ui;
mod unzip;
mod net;
mod renderer;
mod room;
mod text;
mod theme;

fn make_manifest(iso_path: &str, name: &str) -> std::io::Result<()> {
    let mut iso = iso::Iso::open(std::path::Path::new(iso_path))?;
    let dirs = ["bin/", "bze/", "data/", "speeches/", "track/"];
    let mut files: Vec<iso::IsoEntry> = iso.entries.iter().filter(|e| !e.is_dir)
        .filter_map(|e| e.path.strip_prefix("Datas/").filter(|r| dirs.iter().any(|d| r.starts_with(d)) || r.eq_ignore_ascii_case("ScrnBgEn.bmp")).map(|r| iso::IsoEntry { path: r.to_string(), lba: e.lba, size: e.size, is_dir: false }))
        .collect();
    files.sort_by(|a, b| a.path.cmp(&b.path));
    println!("    Disc {{ name: {name:?}, id: \"new\", choose_language: false, files: &[");   // set true when the disc's installer offers languages
    for f in &files {
        struct H(u64); impl std::io::Write for H { fn write(&mut self, b: &[u8]) -> std::io::Result<usize> { self.0 = setup::fnv1a64(self.0, b); Ok(b.len()) } fn flush(&mut self) -> std::io::Result<()> { Ok(()) } }
        let mut h = H(setup::FNV_START);
        let e = iso::IsoEntry { path: format!("Datas/{}", f.path), lba: f.lba, size: f.size, is_dir: false };
        iso.copy_to(&e, &mut h, &mut |_| {})?;
        println!("        ManFile {{ path: {:?}, size: {}, fnv: 0x{:016x} }},", f.path, f.size, h.0);
    }
    println!("    ], up: (0, 0.0, 0.0) }},");
    Ok(())
}

/// the game's command line = what the disc's own starter Datas\BugsBunny.exe passes to bin\bugs.exe (" /opengl /b00":
/// the title). Without a level the game loads level 2, ..\BZE\LANGUAGE.BZE (language selection), which this disc does
/// not have, and quits at once (N150 run B, 2026-11-27; the original and BBLIT do the same).
const CMDLINE: &str = "bugs.exe /OPENGL /B00";
/// the Europe edition's: no level, so that the game opens with its language screen (drawn by the port, render::langscreen)
const CMDLINE_LANGUAGE: &str = "bugs.exe /OPENGL";
fn cmdline(paths: &setup::Paths) -> &'static str { if setup::opens_with_languages(paths) { CMDLINE_LANGUAGE } else { CMDLINE } }

fn start_game(paths: &setup::Paths) -> ! {
    desktop::install();   // the app menu entry, refreshed at every start
    logo::begin(paths);   // what an earlier start did not finish
    let Some(mut c) = setup::game_command(paths, cmdline(paths)) else {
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
    // --download <https url> <file>: one download for the build driver (tools/build_game.py fetch, Windows), which checks the
    // file's sha256; no window, no log, no instance lock (the launcher that runs the build holds it)
    if a.get(1).map(|s| s.as_str()) == Some("--download") {
        let (Some(url), Some(dest)) = (a.get(2), a.get(3)) else { eprintln!("--download <https url> <file>"); std::process::exit(2) };
        if let Err(e) = net::download(url, std::path::Path::new(dest), &mut |_, _| {}) { eprintln!("{e}"); std::process::exit(1); }
        return;
    }
    // --title-logo: the sharp logo beside the setup or the game (crate::logo); no window, no instance lock
    if a.get(1).map(|s| s.as_str()) == Some("--title-logo") { logo::run(&setup::Paths::new()); return; }
    let force_setup = a.iter().any(|s| s == "--setup");
    let paths = setup::Paths::new();
    console::attach_or_log(&paths.root);   // Windows release: the parent's console, else <data>/launcher.log
    if let Some(m) = setup::root_problem(&paths.root) {
        eprintln!("[launcher] {m}");
        if let Ok(c) = std::ffi::CString::new(m) {
            unsafe { sdl3_sys::everything::SDL_ShowSimpleMessageBox(sdl3_sys::everything::SDL_MESSAGEBOX_ERROR, c"reNowhere".as_ptr(), c.as_ptr(), std::ptr::null_mut()); }
        }
        std::process::exit(2);
    }
    // QA X4: one launcher per data folder (two raced on the game folder and the install record)
    let _lock = match setup::lock_instance(&paths.root) {
        Ok(f) => f,
        Err(m) => {
            eprintln!("[launcher] {m}");
            if let Ok(c) = std::ffi::CString::new(m) {
                unsafe { sdl3_sys::everything::SDL_ShowSimpleMessageBox(sdl3_sys::everything::SDL_MESSAGEBOX_ERROR, c"reNowhere".as_ptr(), c.as_ptr(), std::ptr::null_mut()); }
            }
            std::process::exit(2);
        }
    };
    let cfg = setup::Cfg::load(&paths.cfg);
    // LAUNCHER_SEQ (test aid): the launcher opens on Ready instead of starting the game (crate::ui)
    if !force_setup && cfg.get("setup") == Some("done") && std::env::var_os("LAUNCHER_SEQ").is_none() {
        if setup::installed_ok(&paths, &cfg) && build::built_ok(&paths) && setup::built_for_base(&paths) && !look::asks(&paths) { start_game(&paths); }
        eprintln!("[launcher] the game is not ready to start (files, build or the first question): checking");
    }
    match ui::run(&paths) {
        ui::Outcome::Play => start_game(&paths),
        ui::Outcome::Quit => {}
    }
}

#[cfg(test)]
mod t { #[test] fn list() { let i = crate::iso::Iso::open(std::path::Path::new(&std::env::var("RENOWHERE_TEST_ISO").expect("RENOWHERE_TEST_ISO: the disc image for this test"))).unwrap(); println!("{} {}", i.volume_id, i.entries.len()); for e in i.entries.iter().take(12) { println!("{:?}", e); } } }
/// one test at a time from setting RENOWHERE_HOME to reading it: the variable belongs to the whole process, and two tests now and
/// then got the same folder (2026-12-23)
#[cfg(test)]
static HOME_VAR: std::sync::Mutex<()> = std::sync::Mutex::new(());
#[cfg(test)]
mod extract_test {
    const US_ISO: &str = concat!(env!("HOME"), "/Projects/renowhere/bugsbunny/Bugs Bunny Lost in Time.iso");
    fn eu_iso() -> String { std::env::var("RENOWHERE_TEST_EU").expect("RENOWHERE_TEST_EU: the European disc image") }
    fn import(paths: &crate::setup::Paths, iso: &str) {
        let src = crate::setup::Source::from_path(std::path::Path::new(iso));
        let disc = crate::setup::identify(&src).unwrap();
        let p: crate::setup::Shared = Default::default();
        crate::setup::extract(src, disc, paths, p.clone());
        let g = p.lock().unwrap();
        assert!(g.error.is_none(), "{:?}", g.error);
    }
    /// the game folder: (path, size, fnv) of every file, sorted (unrecorded files included)
    fn listing(root: &std::path::Path) -> Vec<(String, u64, u64)> {
        let mut v: Vec<(String, u64, u64)> = crate::discstore::files_in(root).iter().map(|p| (p.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/"),
            std::fs::metadata(p).unwrap().len(), crate::setup::hash_file(p).unwrap())).collect();
        v.sort();
        v
    }
    fn home(name: &str) -> crate::setup::Paths {
        let h = std::path::PathBuf::from(std::env::var("RENOWHERE_TEST_HOME").expect("RENOWHERE_TEST_HOME")).join(name);
        if h.exists() { crate::discstore::remove_tree(&h).unwrap(); }
        let _one = crate::HOME_VAR.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var("RENOWHERE_HOME", &h);
        crate::setup::Paths::new()
    }
    fn change(paths: &crate::setup::Paths, f: impl FnOnce(&mut crate::installrec::InstallRecord)) {
        let mut r = crate::setup::current_record(paths).unwrap();
        f(&mut r);
        r.save(&paths.record()).unwrap();
        crate::setup::assemble(paths, &r).unwrap();
        crate::setup::reset_language_if_gone(paths, &r).unwrap();
    }
    /// LOCAL (both ISOs): US then EU, the union, the language choice, switch, removal, import-order purity, unrecorded
    /// files kept, a pre-store install migrated (edition gating step 2)
    /// QA L1 (2026-12-02): an older install (files in the game folder, no record) with a changed file asks for a new
    /// import; that import works, also as a retry after the failed import of 0.3.0-rc (its store left as us16.old)
    #[test] fn reimport_on_an_older_install() {
        let us = crate::manifest::DISCS[0].name;
        for retry in [false, true] {
            let c = home(if retry { "l1b" } else { "l1a" });
            import(&c, US_ISO);
            let st = c.stores().join("us16");
            for f in crate::discstore::files_in(&st) { crate::discstore::make_writable(&f); }
            crate::discstore::remove_tree(&c.game_root()).unwrap();
            std::fs::rename(&st, c.game_root()).unwrap();
            std::fs::remove_dir_all(c.stores()).unwrap();
            std::fs::remove_file(c.record()).unwrap();
            let _ = std::fs::remove_file(c.view_state());
            let mut cfg = crate::setup::Cfg::load(&c.cfg); cfg.set("disc", us); cfg.set("setup", "done"); cfg.save(&c.cfg).unwrap();
            std::fs::write(c.game_root().join("bin/bugs.exe"), b"changed").unwrap();
            assert!(!crate::setup::installed_ok(&c, &cfg), "a changed file: not installed");
            if retry {
                // the state the failed import left: the record written, the store moved aside
                let bin = c.game_root().join("bin");
                std::fs::create_dir_all(c.stores().join("us16.old")).unwrap();
                std::fs::write(c.stores().join("us16.old/x"), b"x").unwrap();
                crate::installrec::InstallRecord { discs: vec![crate::installrec::RecDisc::from_disc(&crate::manifest::DISCS[0])], base: Some(us.into()) }.save(&c.record()).unwrap();
                assert!(bin.is_dir());
            }
            import(&c, US_ISO);
            assert!(crate::setup::installed_ok(&c, &cfg), "after the new import (retry {retry})");
            assert!(st.is_dir() && !c.stores().join("us16.old").exists() && !c.stores().join("us16.part").exists());
            let exe = crate::manifest::DISCS[0].files.iter().find(|f| f.path == "bin/bugs.exe").unwrap();
            assert_eq!(crate::setup::hash_file(&c.game_root().join("bin/bugs.exe")).unwrap(), exe.fnv, "the changed file is renewed");
        }
    }
    #[cfg(unix)]
    /// QA L3: a complete install in a data folder that cannot be written still counts as installed
    #[test] fn readonly_data_folder_is_still_installed() {
        use std::os::unix::fs::PermissionsExt;
        let c = home("l3");
        import(&c, US_ISO);
        let mut cfg = crate::setup::Cfg::load(&c.cfg); cfg.set("setup", "done"); cfg.save(&c.cfg).unwrap();
        std::fs::set_permissions(&c.root, std::fs::Permissions::from_mode(0o555)).unwrap();
        let ok = crate::setup::installed_ok(&c, &cfg);
        std::fs::set_permissions(&c.root, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(ok, "read-only data folder");
        // a missing game file still is not installed
        std::fs::remove_file(c.game_root().join("bin/bugs.exe")).unwrap();
        std::fs::set_permissions(&c.root, std::fs::Permissions::from_mode(0o555)).unwrap();
        let gone = crate::setup::installed_ok(&c, &cfg);
        std::fs::set_permissions(&c.root, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(!gone, "a missing file with a read-only data folder");
    }
    #[test] fn multi_disc() {
        let (us, eu) = (crate::manifest::DISCS[0].name, crate::manifest::DISCS[1].name);
        // A: US alone, then a converter file, then EU added
        let a = home("a");
        import(&a, US_ISO);
        let us_only = listing(&a.game_root());
        std::fs::write(a.game_root().join("bze/LANGUAGE.BZE"), b"converter output").unwrap();
        assert!(crate::setup::built_for_base(&a), "a one-disc install without built_base");
        import(&a, &eu_iso());
        assert!(crate::setup::built_for_base(&a), "adding a disc to an install without built_base keeps its base: no rebuild");
        let r = crate::installrec::InstallRecord::load(&a.record()).unwrap();
        assert_eq!(r.base_disc().unwrap().name, us);
        assert_eq!(r.discs.len(), 2);
        assert_eq!(crate::setup::language_choices(&a), vec![0, 1, 2, 3, 4, 5]);
        let v = listing(&a.game_root());
        let union: std::collections::HashSet<String> = crate::manifest::DISCS[..2].iter().flat_map(|d| d.files.iter().map(|f| f.path.to_ascii_lowercase())).collect();
        assert_eq!(v.len(), union.len() + 1, "the union of both discs' paths and the converter file");
        let exe = |l: &Vec<(String, u64, u64)>| l.iter().find(|x| x.0 == "bin/bugs.exe").unwrap().2;
        assert_eq!(exe(&v), crate::manifest::DISCS[0].files.iter().find(|f| f.path == "bin/bugs.exe").unwrap().fnv);
        // a saved language (German, from the EU disc) survives a plain start (no clamping at start, review 2026-12-01)
        crate::setup::set_language(&a, 2).unwrap();
        let mut cfg = crate::setup::Cfg::load(&a.cfg);
        cfg.set("setup", "done");
        assert!(crate::setup::installed_ok(&a, &cfg));
        assert_eq!(crate::setup::current_language(&a), Some(2));
        // switch to EU, then remove US
        change(&a, |r| { r.set_base(eu); });
        let v_eu_base = listing(&a.game_root());
        assert_eq!(exe(&v_eu_base), crate::manifest::DISCS[1].files.iter().find(|f| f.path == "bin/bugs.exe").unwrap().fnv);
        change(&a, |r| { assert!(r.remove_disc(us)); });
        assert_eq!(crate::setup::current_language(&a), Some(2), "German is still offered by the EU disc");
        let mut eu_alone = listing(&a.game_root());
        assert!(eu_alone.iter().any(|x| x.0 == "bze/LANGUAGE.BZE"), "an unrecorded file survives switch and removal");
        eu_alone.retain(|x| x.0 != "bze/LANGUAGE.BZE");
        assert_eq!(eu_alone.len(), 402);
        // D: US base + EU, German chosen, EU removed: German is gone, the language goes back to the US disc's value
        let d = home("d");
        import(&d, US_ISO);
        import(&d, &eu_iso());
        let us_lang = std::fs::read(d.game_bin.join("config.pc")).unwrap()[8];
        crate::setup::set_language(&d, 2).unwrap();
        change(&d, |r| { assert!(r.remove_disc(eu)); });
        assert_eq!(crate::setup::current_language(&d), Some(us_lang));
        // B: EU then US (EU base) == A after the switch to EU
        let b = home("b");
        import(&b, &eu_iso());
        import(&b, US_ISO);
        assert_eq!(crate::installrec::InstallRecord::load(&b.record()).unwrap().base_disc().unwrap().name, eu);
        let mut va = v_eu_base.clone();
        va.retain(|x| x.0 != "bze/LANGUAGE.BZE");
        assert_eq!(listing(&b.game_root()), va, "same base, same game folder, whatever the import order");
        // C: a pre-store install (files in the game folder, record version 1) migrates to the same folder as a fresh one
        let c = home("c");
        import(&c, US_ISO);
        let st = c.stores().join("us16");
        for f in crate::discstore::files_in(&st) { crate::discstore::make_writable(&f); }
        crate::discstore::remove_tree(&c.game_root()).unwrap();
        std::fs::rename(&st, c.game_root()).unwrap();
        std::fs::remove_dir_all(c.stores()).unwrap();
        std::fs::write(c.record(), crate::installrec::InstallRecord::load(&c.record()).unwrap().to_text().replace("record 2", "record 1").replace(&format!("base\t{us}\n"), "")).unwrap();
        let _ = std::fs::remove_file(c.view_state());
        let mut cfg = crate::setup::Cfg::load(&c.cfg);
        cfg.set("setup", "done");
        assert!(crate::setup::installed_ok(&c, &cfg));
        assert_eq!(listing(&c.game_root()), us_only, "the migrated game folder equals today's install");
        assert!(st.is_dir());
    }

    /// copies the user's ISO into a scratch home and checks the installed check (LOCAL: needs the ISO)
    #[test] fn extract_iso() {
        let home = std::env::var("RENOWHERE_TEST_HOME").expect("RENOWHERE_TEST_HOME: a scratch home for this test");
        let paths = { let _one = crate::HOME_VAR.lock().unwrap_or_else(|e| e.into_inner());
            std::env::set_var("RENOWHERE_HOME", home); crate::setup::Paths::new() };
        // RENOWHERE_TEST_SRC: another disc image (e.g. the European one), else the US ISO
        let iso = std::env::var("RENOWHERE_TEST_SRC").unwrap_or_else(|_| concat!(env!("HOME"), "/Projects/renowhere/bugsbunny/Bugs Bunny Lost in Time.iso").into());
        let src = crate::setup::Source::from_path(std::path::Path::new(&iso));
        let disc = crate::setup::identify(&src).unwrap();
        let p: crate::setup::Shared = Default::default();
        let t = std::time::Instant::now();
        crate::setup::extract(src, disc, &paths, p.clone());
        let g = p.lock().unwrap();
        println!("disc {:?}: extract {:?} {} / {} err {:?}", disc.name, t.elapsed(), g.done, g.total, g.error);
        assert!(g.error.is_none() && g.done == g.total);
        let mut cfg = crate::setup::Cfg::load(&paths.cfg);
        cfg.set("setup", "done");
        assert!(crate::setup::installed_ok(&paths, &cfg));
        // golden (eu10-gating step 1): the game folder holds exactly the disc's manifest files, the install record is
        // that list, and only a disc with its own language choice offers one (US: none; Europe: all six)
        let root = paths.game_root();
        let mut have = Vec::new();
        let mut stack = vec![root.clone()];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).unwrap().flatten() {
                if e.path().is_dir() { stack.push(e.path()); } else { have.push(e.path().strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/")); }
            }
        }
        have.sort();
        let mut want: Vec<String> = disc.files.iter().map(|f| f.path.to_string()).collect();
        want.sort();
        assert_eq!(have, want, "installed files differ from the disc manifest");
        let rec = crate::installrec::InstallRecord::load(&paths.record()).expect("install record");
        assert_eq!(rec.discs, vec![crate::installrec::RecDisc::from_disc(disc)]);
        let choices = crate::setup::language_choices(&paths);
        println!("disc {:?}: language choices {:?}", disc.name, choices);
        assert!(choices.is_empty(), "one disc: the Europe edition asks in the game, the US one has no choice");
        assert_eq!(crate::setup::opens_with_languages(&paths), disc.choose_language);
        assert_eq!(crate::installrec::offered_languages(&rec, &root), if disc.choose_language { vec![0, 1, 2, 3, 4, 5] } else { vec![0, 1, 3] });
    }
}
