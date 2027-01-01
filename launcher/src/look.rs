//! The first question of a new install: Modern or Original. The answer is the game's settings file with that preset, written once; the
//! player changes it later in the game's Settings. An install that was finished before the question existed, or that has settings or
//! saved games, is never asked.
use crate::setup::{Cfg, Paths};
use std::io;

/// launcher.cfg: the setup is finished but the question is still open (the window was closed on it)
pub const KEY: &str = "look";
const ASK: &str = "ask";
pub const QUESTION: &str = "How do you want to play?";
pub const MODERN: &str = "Widescreen, sharp and smooth on today's screens, with new menus and many of the game's bugs fixed.";
pub const ORIGINAL: &str = "The game as it came on the disc in 1999, with its own picture, menus and bugs.";
pub const LATER: &str = "You can change this later in Settings, first line: Preset.";

/// settings or saved games are there: someone has played here
fn played(paths: &Paths) -> bool {
    ["renowhere.cfg", "port.cfg"].iter().any(|f| paths.saves.join(f).exists())
        || std::fs::read_dir(&paths.saves).is_ok_and(|d| d.flatten().any(|e| { let n = e.file_name().to_string_lossy().to_ascii_lowercase(); n.starts_with("save") && n.ends_with(".dat") }))
}
/// the question comes before the first game
pub fn asks(paths: &Paths) -> bool {
    let cfg = Cfg::load(&paths.cfg);
    (cfg.get("setup") != Some("done") || cfg.get(KEY) == Some(ASK)) && !played(paths)
}
/// the question is on screen: the setup behind it is finished, only the answer is missing
pub fn open(cfg: &mut Cfg) { cfg.set("setup", "done"); cfg.set(KEY, ASK); }
fn file(modern: bool) -> String { format!("cfg_version=2\nsettings_version=6\npreset={}\n", if modern { "modern" } else { "original" }) }
/// writes the answer; a settings file that is there stays as it is
pub fn answer(paths: &Paths, modern: bool) -> io::Result<()> {
    let f = paths.saves.join("renowhere.cfg");
    if !f.exists() {
        std::fs::create_dir_all(&paths.saves)?;
        let new = paths.saves.join("renowhere.cfg.new");
        std::fs::write(&new, file(modern))?;
        std::fs::rename(&new, &f)?;
    }
    let mut c = Cfg::load(&paths.cfg);
    c.set(KEY, if modern { "modern" } else { "original" });
    c.save(&paths.cfg)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn paths(name: &str) -> Paths {
        let r = std::env::temp_dir().join(format!("renowhere-look-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&r);
        std::fs::create_dir_all(r.join("saves")).unwrap();
        Paths { game_bin: r.join("run/game/bin"), work: r.join("work"), cfg: r.join("launcher.cfg"), texpack: r.join("texpack"), saves: r.join("saves"), root: r }
    }
    fn set(p: &Paths, k: &str, v: &str) { let mut c = Cfg::load(&p.cfg); c.set(k, v); c.save(&p.cfg).unwrap(); }
    #[test]
    fn a_new_install_is_asked_until_it_answers() {
        for modern in [true, false] {
            let p = paths(if modern { "m" } else { "o" });
            assert!(asks(&p), "nothing there yet");
            set(&p, "disc", "x");
            assert!(asks(&p), "a setup that is not finished");
            let mut c = Cfg::load(&p.cfg); open(&mut c); c.save(&p.cfg).unwrap();
            assert!(asks(&p), "the window was closed on the question");
            assert_eq!(Cfg::load(&p.cfg).get("setup"), Some("done"), "and the disc is not read again");
            answer(&p, modern).unwrap();
            assert!(!asks(&p));
            assert_eq!(std::fs::read_to_string(p.saves.join("renowhere.cfg")).unwrap(), file(modern));
            std::fs::remove_file(p.saves.join("renowhere.cfg")).unwrap();
            assert!(!asks(&p), "answered, the settings file deleted later");
            std::fs::remove_dir_all(&p.root).unwrap();
        }
    }
    #[test]
    fn an_older_install_is_never_asked() {
        let p = paths("old");
        set(&p, "setup", "done");
        assert!(!asks(&p), "finished by 0.4.1, never played, no settings file");
        std::fs::remove_file(&p.cfg).unwrap();
        assert!(asks(&p));
        for f in ["renowhere.cfg", "port.cfg", "Savedata.dat", "Savegame1.dat"] {
            std::fs::write(p.saves.join(f), b"x").unwrap();
            assert!(!asks(&p), "{f}");
            answer(&p, true).unwrap();
            if f == "renowhere.cfg" { assert_eq!(std::fs::read(p.saves.join(f)).unwrap(), b"x", "never overwritten"); }
            for g in ["renowhere.cfg", f] { let _ = std::fs::remove_file(p.saves.join(g)); }
            std::fs::remove_file(&p.cfg).unwrap();
        }
        std::fs::remove_dir_all(&p.root).unwrap();
    }
    /// the file has the version the game writes, or the game would take it for an older one and rewrite it
    #[test]
    fn the_file_has_the_games_version() {
        let game = include_str!("../../render/src/settings.rs");
        let v = game.split("pub const SETTINGS_VERSION: u32 = ").nth(1).and_then(|t| t.split(';').next()).expect("the game's settings version");
        assert!(file(true).contains(&format!("settings_version={v}\n")), "{v}");
    }
}
