//! Phase B: the port's pause menu over the game's own (MENU-HIRES-DESIGN 12.2), called from menuhost::pause_input and guide_poll. As the
//! title (menuhost::title_decide): the game runs its own pause menu (object, script, sounds, the pause itself), the port decides move /
//! confirm from the raw input and feeds only that into the pad word. The row state is read from the game's selection table; only the guide
//! to the binding screens (pauseguide) sets a row in it.

/// the game's menu selection table (conditions 0x5c / 0x5d, 0x42ba20 / 0x42ba70): 16 bytes per menu id: +0 parent, +4 the parent's
/// row that makes it live, +8 the selected row, +0xc the row count (act 105, 0x42dc90). The cursor moves are act 102 (0x42dbe0,
/// next: +1, wrapping to 0 at the count) and act 103 (0x42dc20, previous: -1, wrapping to the last row): the menus wrap
pub const SEL_TABLE: u32 = 0x4b3e80;
/// the game's "one of its option screens is open" flag (actions 120 / 121); the pause resumes only with it 0
pub const SUBSCREEN: u32 = 0x4b3fc0;
/// the pause menu's id (rows 0 Continue, 1 Video, 2 Controls, 3 Sound, 4 Quit Game) and its quit confirmation's
pub const PAUSE_MENU: u32 = 1;
pub const QUIT_CONFIRM: u32 = 0x13;
pub const GAME_ROWS: u8 = 5;

/// a menu is live when its parent is 0 or the parent's selected row equals its +4
pub fn menu_live(rd32: &dyn Fn(u32) -> u32, id: u32) -> bool {
    let e = SEL_TABLE + 16 * id;
    let parent = rd32(e);
    parent == 0 || rd32(SEL_TABLE + 16 * parent + 8) == rd32(e + 4)
}
/// the pause menu's rows are up: the game is paused with its menu (0x4b226c == 1), menu 1 live, the quit confirmation not; the
/// game's selected row (read only)
pub fn pause_rows_up(rd8: &dyn Fn(u32) -> u8, rd32: &dyn Fn(u32) -> u32) -> Option<u8> {
    if rd8(0x4b226c) != 1 || !menu_live(rd32, PAUSE_MENU) { return None; }
    // one of the game's own screens (Video / Controls / Sound) is open: action 120 (0x42e210) sets 0x4b3fc0 := 1, action 121
    // (0x42e220, its Return) clears it, and the game resumes only with it 0 (0x4065e0). Menu 1 stays live under those screens
    // (parent 0), so without this the port went on deciding the pause rows over the Sound screen and swallowed its Down
    // (phase B inventory O1, trace 2026-12-19: the game's action 102 on menu 0x0d missing at the first Sound-screen press)
    if rd32(SUBSCREEN) != 0 { return None; }
    if rd32(SEL_TABLE + 16 * QUIT_CONFIRM) == PAUSE_MENU && menu_live(rd32, QUIT_CONFIRM) { return None; }
    Some((rd32(SEL_TABLE + 16 * PAUSE_MENU + 8) as u8).min(GAME_ROWS - 1))
}

/// port rows: 0 Continue, 1 Settings (the port's), 2 Quit Game (2026-12-23: Video, Controls and Sound stand under Settings,
/// to keep the menu uncluttered). The game keeps its five rows underneath; its cursor is only ever on Continue or Quit Game
pub const PORT_ROWS: u8 = 3;
pub const SETTINGS: u8 = 1;
fn game_row_of(port: u8) -> Option<u8> { match port { 0 => Some(0), SETTINGS => None, _ => Some(GAME_ROWS - 1) } }

/// the port's row for the game's: the only place the rows are mapped. Video, Controls and Sound (which the port never leaves the
/// cursor on) are under Settings
pub fn port_row_of(game: u8) -> u8 { if game == 0 { 0 } else if game >= GAME_ROWS - 1 { PORT_ROWS - 1 } else { SETTINGS } }
/// the press that takes the game's cursor from `from` to `to`: its rows wrap (acts 102 / 103), so Continue and Quit Game are one step
/// apart, whichever way the player went through Settings
fn game_press(from: u8, to: u8) -> u16 {
    if from == to { 0 } else if (from + 1) % GAME_ROWS == to { PAD_DOWN } else { PAD_UP }
}
/// one poll, before pause_decide: the port's row and the game row it expects follow the game's own cursor when that is not the
/// expected one. Compared is the game's row with the expected game row, never with the port's row (on Settings the game stands on
/// Continue or Quit). No wait is needed: the game's script runs once per poll and a fed move (acts 102 / 103)
/// writes the table in the step it is fed, so at the next poll a different row means the game did not make the move or moved by
/// itself. It does so once per pause: the pause object's first record (while the pause byte 0x4b226c is 1: act 104, 0x42dc50,
/// row 0 of menu 1) runs in the pause's first step, after the poll that finds the rows up, and puts the
/// cursor on Continue (traces 2026-12-23, two levels). Before this the port kept the last pause's row from the second pause on
pub fn follow_game(row: u8, expected: u8, game: u8) -> (u8, u8) { follow(row, expected, game, port_row_of) }
/// the rule for every menu where the port keeps a row beside the game's cursor (the pause rows, the title's Start / Settings / Go
/// back): `port_row` gives the port's row for a game row
pub fn follow(row: u8, expected: u8, game: u8, port_row: fn(u8) -> u8) -> (u8, u8) {
    if game == expected { (row, expected) } else { (port_row(game), game) }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PauseAct { None, Move(u8), Select(u8), Settings }
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PauseStep { pub row: u8, pub game_row: u8, pub feed: u16, pub act: PauseAct }
pub const PAD_UP: u16 = 0x0010;
pub const PAD_DOWN: u16 = 0x0040;
pub const PAD_CROSS: u16 = 0x4000;

/// one poll: the port's row, the game's row, this and the last poll's pad word (active low), the keyboard confirm edge
pub fn pause_decide(row: u8, game_row: u8, cur: u16, prev: u16, key_confirm: bool) -> PauseStep {
    let pressed = |bit: u16| cur & bit == 0 && prev & bit != 0;
    let row = row.min(PORT_ROWS - 1);
    // the game's table menus wrap (acts 102 / 103), so the port's rows wrap too
    let (up, down) = (pressed(PAD_UP), pressed(PAD_DOWN));
    let to = if up { (row + PORT_ROWS - 1) % PORT_ROWS } else if down { (row + 1) % PORT_ROWS } else { row };
    if to != row {
        let want = game_row_of(to).unwrap_or(game_row);   // on Settings the game's cursor stays where it was
        let feed = game_press(game_row, want);
        return PauseStep { row: to, game_row: want, feed, act: PauseAct::Move(to) };
    }
    if pressed(PAD_CROSS) || key_confirm {
        if row == SETTINGS { return PauseStep { row, game_row, feed: 0, act: PauseAct::Settings }; }
        return PauseStep { row, game_row, feed: PAD_CROSS, act: PauseAct::Select(row) };
    }
    PauseStep { row, game_row, feed: 0, act: PauseAct::None }
}

// Answers for the hook-in (desk + traces 2026-12-18; nothing open but the key, item 4 of the phase-A GO):
// 1. Back / resume: the window procedure 0x40e270 on WM_KEYDOWN 0x1b (Esc): not paused -> the pause request 0x4b1908 := 1; paused
//    (0x4b226c != 0) -> 0x4b226c := 2, the resume that 0x4065e0 carries out (streams, loops, clock: MENU-HIRES-DESIGN 12.1); F1 (0x70)
//    toggles the menu-less pause 0x4b1a2c. Continue is the menu's own row 0 (its confirm record sets var 0x0c := 2). So the port's
//    Back (menuhost::closes_pause) sets the same state 2 under the same conditions.
// 2. Repeat: none. The pause object's move record is act 102 (when the input word 0x42b4a0 reads has Down, the
//    next row): four 3-poll Down presses moved four rows, and one Down held 40 polls moved one row (holdtest, 2026-12-18): one move
//    per press, as pause_decide's edge rule.
// 3. The quit confirmation: menu 0x13, parent 1 at row 4 (Quit Game), rows 0 (yes: the level exits) and 1 (no), each with a lit
//    and an unlit record (strings 0x41 / 0x42); a table menu like menu 1 (wraps, acts 102 / 103). Its port rows: yes / no, fed the same
//    way (Cross on yes exits; authored-pause1r: Cross, Cross -> level 3).
// 4. The key pause_input_v2 (Modern on, Original off, MIGRATION 0 up to the current settings_version): 053714 / 080823 / 154834
//    stay on the old pause input; versions test as title_input_v2.
// 5. Hand-over: the pause opens on a window key, not a pad press, so the pad presses held as the rows come up are play input (a
//    held direction, jump); as the title, what is held as the rows come up keeps reaching the game until released, then the port
//    decides (THELD), so the game sees the hold it sees in Original.

/// script action 120 (the game's pause menu: sub 1 Video, sub 3 Sound) opens the port's old settings menu instead of the game's
/// screen only on the legacy path (port_pause_menu on, pause_input_v2 off: the recordings made with it). Original (port_pause_menu
/// off) and phase B (the game's own pause menu with the port's Settings row) run the game's own screens. Found 2026-12-19 on
/// batch-0418 (Original: the old menu opened, and closing it left the game's Sound text over the play for ~330 steps); not in
/// 0.3.x, where the port's pause menu opened on every pause.
pub fn act120_port_menu(port_pause_menu: bool, pause_input_v2: bool) -> bool { port_pause_menu && !pause_input_v2 }

#[cfg(test)]
mod tests {
    use super::*;
    const N: u16 = 0xffff;
    fn down(b: u16) -> u16 { N & !b }
    #[test]
    fn the_selection_table_gives_the_rows_and_the_confirmation_hides_them() {
        let mut m = std::collections::HashMap::<u32, u32>::new();
        m.insert(SEL_TABLE + 16 + 8, 3);   // menu 1: parent 0, row 3 (Sound)
        let paused = |a: u32| if a == 0x4b226c { 1u8 } else { 0 };
        assert_eq!(pause_rows_up(&paused, &|a| *m.get(&a).unwrap_or(&0)), Some(3));
        assert_eq!(pause_rows_up(&|_| 0u8, &|a| *m.get(&a).unwrap_or(&0)), None, "not paused");
        m.insert(SUBSCREEN, 1);
        assert_eq!(pause_rows_up(&paused, &|a| *m.get(&a).unwrap_or(&0)), None, "the game's Sound screen is open (action 120)");
        m.insert(SUBSCREEN, 0);
        assert_eq!(pause_rows_up(&paused, &|a| *m.get(&a).unwrap_or(&0)), Some(3), "its Return (action 121): the rows are back");
        // the quit confirmation: parent 1, live when menu 1's row is 4
        m.insert(SEL_TABLE + 16 * QUIT_CONFIRM, 1); m.insert(SEL_TABLE + 16 * QUIT_CONFIRM + 4, 4);
        assert_eq!(pause_rows_up(&paused, &|a| *m.get(&a).unwrap_or(&0)), Some(3), "row 3: the confirmation is not live");
        m.insert(SEL_TABLE + 16 + 8, 4);
        assert_eq!(pause_rows_up(&paused, &|a| *m.get(&a).unwrap_or(&0)), None, "row 4 confirmed: the confirmation is up");
    }
    #[test]
    fn three_rows_and_the_game_steps_only_between_continue_and_quit() {
        let dn = |r, g| pause_decide(r, g, down(PAD_DOWN), N, false);
        let up = |r, g| pause_decide(r, g, down(PAD_UP), N, false);
        let mv = |row, game_row, feed| PauseStep { row, game_row, feed, act: PauseAct::Move(row) };
        assert_eq!(dn(0, 0), mv(1, 0, 0));            // onto Settings: the game stays on Continue
        assert_eq!(dn(1, 0), mv(2, 4, PAD_UP));       // Quit Game: one step up for the game (it wraps 0 -> 4)
        assert_eq!(dn(2, 4), mv(0, 0, PAD_DOWN));     // and round: 4 -> 0
        assert_eq!(up(0, 0), mv(2, 4, PAD_UP));
        assert_eq!(up(2, 4), mv(1, 4, 0));            // Settings from below: the game stays on Quit Game
        assert_eq!(up(1, 4), mv(0, 0, PAD_DOWN));
        assert_eq!(dn(1, 4), mv(2, 4, 0));
        // any walk: the row the game confirms is the row the player sees
        let mut x = 12345u32; let (mut r, mut g) = (0u8, 0u8); let mut table = 0u8;
        for _ in 0..500 {
            x = x.wrapping_mul(1103515245).wrapping_add(12345);
            let s = if x >> 16 & 1 == 0 { dn(r, g) } else { up(r, g) };
            match s.feed { PAD_UP => table = (table + GAME_ROWS - 1) % GAME_ROWS, PAD_DOWN => table = (table + 1) % GAME_ROWS, _ => {} }
            (r, g) = (s.row, s.game_row);
            assert_eq!(table, g); if r != SETTINGS { assert_eq!(port_row_of(table), r); }
        }
    }
    #[test]
    fn the_port_follows_the_game_only_when_it_is_not_where_it_should_be() {
        assert_eq!(follow_game(2, 4, 0), (0, 0), "the reset after opening");
        assert_eq!([0, 1, 2, 3, 4].map(port_row_of), [0, 1, 1, 1, 2]);
        // Settings has no row of the game's: the game stays on Continue or on Quit
        for g in [0, 4] { assert_eq!(follow_game(SETTINGS, g, g), (SETTINGS, g)); }
        // a move the game did not make: back to where it is
        assert_eq!(follow_game(2, 4, 0), (0, 0));
    }
    #[test]
    fn action_120_is_intercepted_only_on_the_legacy_path() {
        // (port_pause_menu, pause_input_v2): Original, the legacy Modern of the old recordings, phase B Modern, an odd Custom
        assert!(!act120_port_menu(false, false), "Original: the game's own Video / Sound screens");
        assert!(act120_port_menu(true, false), "the recordings made with the old port pause menu replay as recorded");
        assert!(!act120_port_menu(true, true), "phase B: the game's own screens under the game's own pause menu");
        assert!(!act120_port_menu(false, true));
    }
    #[test]
    fn a_held_confirm_fires_nothing_and_settings_feeds_nothing() {
        assert_eq!(pause_decide(0, 0, down(PAD_CROSS), down(PAD_CROSS), false).act, PauseAct::None);
        assert_eq!(pause_decide(0, 0, down(PAD_CROSS), N, false), PauseStep { row: 0, game_row: 0, feed: PAD_CROSS, act: PauseAct::Select(0) });
        assert_eq!(pause_decide(SETTINGS, 4, down(PAD_CROSS), N, false), PauseStep { row: SETTINGS, game_row: 4, feed: 0, act: PauseAct::Settings });
        assert_eq!(pause_decide(2, 4, N, N, true).feed, PAD_CROSS, "keyboard confirm as Cross");
    }
}
