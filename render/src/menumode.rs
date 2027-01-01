//! The menus' look and input change together. The Settings menu applies most switches at once; the title's input goes with the
//! title's look (menudraw::latch_title_new_menus: taken when a level loads), the pause menu's input starts between two pauses.
//! Before 2026-12-23 they waited for a restart while the look changed at once: a session switched from Original to Modern showed the
//! new title over the old title input, whose marked row can differ from the game's (Go back marked, Enter started a game).
use crate::settings::PortSettings;
use sim::features::{set, Feature};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Mutex;

/// what the settings ask for, until its moment comes: the title's input; the pause menu (port_pause_menu, pause_input_v2)
static TITLE: Mutex<Option<bool>> = Mutex::new(None);
static PAUSE: Mutex<Option<(bool, bool)>> = Mutex::new(None);
/// a replay of a recording made before these inputs existed: they stay as the recording had them, whatever its menus chose
pub static OLD_RECORDING: AtomicBool = AtomicBool::new(false);

pub fn old_recording() -> bool { OLD_RECORDING.load(Relaxed) }
/// a replay of a recording made before 0.4.2 (settings::PAGES_MARK): its presses were made for Original's tabbed menu, and for pages with
/// the Preset on Graphics
pub static OLD_TABS: AtomicBool = AtomicBool::new(false);
/// the same for the title: Modern's waits for the next time the title loads
pub fn title_change_waits() -> bool { *TITLE.lock().unwrap() == Some(true) }
/// a chosen menu style waits for the end of this pause
pub fn pause_change_waits() -> bool { PAUSE.lock().unwrap().is_some_and(|(menu, input)| menu && input) }
/// the feature switches are shared by all threads: tests that change them run one at a time
#[cfg(test)]
pub static ONE_TEST: Mutex<()> = Mutex::new(());

/// the Settings menu's values take effect: what can change at once does, the menu inputs at their next moment
pub fn apply_live(s: &PortSettings) {
    crate::lettering::set_shadow(s.t.letter_shadow);
    let features = s.features();
    for &(f, v) in &features { if crate::portmenu::PortMenu::live(f) { set(f, v); } }
    // the renderer changes at a restart only: until then the corrected HUD goes by the one that is running. Original -> Modern without a
    // restart left the counters tilted but neither wide nor bright (review 2026-12-23)
    let bblit = crate::glhost::BBGPU.load(Relaxed);
    let wanted = s.t.ps1_hud || features.iter().any(|&(f, v)| f == Feature::Ps1Hud && v);   // (the PS1 base of a ps1-extras build)
    set(Feature::Ps1Hud, bblit && wanted && !old_recording());
    if OLD_RECORDING.load(Relaxed) { return; }
    let get = |f: Feature| features.iter().any(|&(g, v)| g == f && v);
    *TITLE.lock().unwrap() = Some(get(Feature::TitleInputV2));
    *PAUSE.lock().unwrap() = Some((get(Feature::PortPauseMenu), get(Feature::PauseInputV2)));
}
/// a level (the title among them) loads; the last style's row does not outlive it (the old input went on hiding presses for a Go back
/// row that Original does not have: Modern -> Original on the title, then New game; matrix 2026-12-23)
pub fn title_input_due() {
    if let Some(v) = TITLE.lock().unwrap().take() { set(Feature::TitleInputV2, v); crate::menuhost::title_rows_clear(); }
}
/// the game is not paused and no menu is open; true = something was set
pub fn pause_input_due() -> bool {
    let Some((menu, input)) = PAUSE.lock().unwrap().take() else { return false };
    set(Feature::PortPauseMenu, menu); set(Feature::PauseInputV2, input);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{Preset, Toggles};

    #[test]
    fn corrected_hud_follows_the_running_renderer() {
        let _one = ONE_TEST.lock().unwrap_or_else(|e| e.into_inner());
        let (old, was, hud) = (OLD_RECORDING.swap(false, Relaxed), crate::glhost::BBGPU.load(Relaxed), sim::features::on(Feature::Ps1Hud));
        let (tb, pb) = (*TITLE.lock().unwrap(), *PAUSE.lock().unwrap());
        let mut got = vec![];
        for running in [false, true] { for p in [Preset::Modern, Preset::Original] {
            crate::glhost::BBGPU.store(running, Relaxed);
            apply_live(&settings(p));
            got.push(sim::features::on(Feature::Ps1Hud));
        } }
        crate::glhost::BBGPU.store(was, Relaxed); OLD_RECORDING.store(old, Relaxed);
        *TITLE.lock().unwrap() = tb; *PAUSE.lock().unwrap() = pb;
        for (f, v) in settings(Preset::Original).features() { if crate::portmenu::PortMenu::live(f) { set(f, v); } }
        set(Feature::Ps1Hud, hud);
        assert_eq!(got, [false, false, true, false]);
    }
    use sim::features::on;
    fn settings(p: Preset) -> PortSettings { let mut s = PortSettings::fresh(); s.set_preset(p); s }
    fn now() -> (bool, bool, bool) { (on(Feature::TitleInputV2), on(Feature::PortPauseMenu), on(Feature::PauseInputV2)) }
    /// both directions of a preset change in a session, and the replay of an old recording
    #[test]
    fn a_changed_preset_brings_its_inputs_at_their_moment() {
        let _one = ONE_TEST.lock().unwrap_or_else(|e| e.into_inner());
        for f in [Feature::TitleInputV2, Feature::PortPauseMenu, Feature::PauseInputV2] { set(f, false); }
        for (p, v) in [(Preset::Modern, true), (Preset::Original, false), (Preset::Modern, true)] {
            apply_live(&settings(p));
            assert_eq!(now(), (!v, !v, !v), "nothing changes inside the menu");
            assert!(pause_input_due());
            assert_eq!(now(), (!v, v, v), "the pause menu, once the game runs");
            title_input_due();
            assert_eq!(now(), (v, v, v), "the title, as it loads");
            assert!(!pause_input_due(), "once per change");
        }
        OLD_RECORDING.store(true, Relaxed);
        apply_live(&settings(Preset::Original)); title_input_due();
        assert!(!pause_input_due()); assert_eq!(now(), (true, true, true), "an old recording keeps its inputs");
        OLD_RECORDING.store(false, Relaxed);
    }
    /// no player's settings pair the new title with the old input: the files of 0.3.x, Original with New menus on, and the switch
    #[test]
    fn the_new_title_never_has_the_old_input() {
        assert!(!Toggles::original().title_input_v2 && Toggles::modern().title_input_v2);
        for (text, v) in [("cfg_version=2\nsettings_version=4\npreset=custom\nrestyled_menus=1\ntitle_input_v2=0\n", true),
                          ("cfg_version=2\nsettings_version=4\npreset=custom\nrestyled_menus=0\ntitle_input_v2=1\n", false)] {
            let s = PortSettings::parse(text).with_menu_input();
            assert_eq!((s.t.restyled_menus, s.t.title_input_v2), (v, v));
        }
        let old = crate::settings::migrate_player_text("cfg_version=2\npreset=custom\nfog=1\n").expect("migrated");
        assert!(old.t.restyled_menus && !old.t.title_input_v2, "the file as migrated");
        assert!(old.with_menu_input().t.title_input_v2);
    }    /// the calls that bring them are in place: the level load, the poll after what waited for the pause's end, the player's file
    #[test]
    fn the_moments_are_wired() {
        let find = |src: &str, a: &str| src.find(a).unwrap_or_else(|| panic!("missing: {a}"));
        let r = include_str!("renderhost.rs"); let entry = find(r, "pub fn r_level_entry("); let r = &r[entry..];
        assert!(find(r, "menumode::title_input_due()") < find(r, "menudraw::latch_title_new_menus()"), "the input before the look, in the level load");
        assert!(include_str!("menumode.rs").split("#[cfg(test)]\nmod tests").next().unwrap().contains("set(Feature::TitleInputV2, v); crate::menuhost::title_rows_clear();"));
        let h = include_str!("menuhost.rs"); let h = &h[find(h, "\npub fn poll(")..];
        assert!(find(h, "PENDING.with(|p| p.borrow_mut().drain") < find(h, "menumode::pause_input_due()"), "what waited runs before the style changes");
        assert!(find(h, "menumode::pause_input_due()") < find(h, "title_input(h, mem)"));
        assert!(find(h, "if title_v2() && is_open() && !crate::menumode::old_recording() { TPREV.set(raw);") > 0, "the title's last buttons follow while Settings is open");
        assert!(find(h, "held_before(!mem.u16(0x4b31c2), TPREV.get(), crate::menumode::old_recording()), crate::menumode::old_recording())") > 0);
        assert!(find(h, "if title_on(mem) || crate::menumode::old_recording() { v2 || (title_on(mem) && crate::menumode::title_change_waits()) } else { pause_v2() || crate::menumode::pause_change_waits() }") > 0, "the letters: the pause style in a level");
        let s = include_str!("settings.rs"); let s = &s[find(s, "\nfn played_settings(")..];
        assert!(find(s, "OLD_RECORDING.store(file_settings_version(&text) < 5") < find(s, "\n}\n"), "a replay's age is taken from its own settings");
        let dir = std::env::temp_dir().join(format!("renowhere-menumode-{}", std::process::id())); std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("renowhere.cfg"), "cfg_version=2\nsettings_version=5\npreset=custom\nrestyled_menus=1\ntitle_input_v2=0\n").unwrap();
        assert!(PortSettings::load(&dir).t.title_input_v2, "a player's file is read with the pair");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
