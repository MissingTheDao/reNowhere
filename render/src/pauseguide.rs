//! The game's own Joystick and Keyboard screens, opened from the port's Controls page and left back to it (2026-12-23: the pause
//! menu is Continue / Settings / Quit Game, so the game's Controls page has no row of its own any more).
//!
//! How the game's pause works (read in the level scripts, the same records in every level): the pause object shows the rows while
//! script variable 0x2a is 0. Confirm on Controls (row 2 of menu 1) sets "a screen is open" (0x4b3fc0) and the variable to 3; the
//! Controls page (menu 0x0a) sets it to 5 on row 0 (Joystick, menu 0x0c) and to 4 on row 1 (Keyboard, menu 0x0b), and their last row
//! sets it back to 3. Every one of these screens has a cancel record (condition 0x60, bit 2 of the keys word: Escape, also while it
//! waits for a button): the open flag goes off, the variable to 1, and the pause object shows its rows again.
//!
//! So the way there is the game's own: the cursor put on the row, then one confirm, twice. The way back is one cancel. Nothing else of
//! the game is written, and a step the game does not take is only asked again.
use crate::pausefeed::{PAD_CROSS, PAUSE_MENU};

/// the script variable that names the open screen
pub const SCREEN_VAR: u32 = 0x4b2260 + 0x2a;
pub const CONTROLS: u8 = 3;
pub const KEYBOARD: u8 = 4;
pub const JOYSTICK: u8 = 5;
const CONTROLS_MENU: u32 = 0x0a;
const CONTROLS_ROW: u32 = 2;
/// the keys word's cancel bit (condition 0x60)
pub const KEY_CANCEL: u16 = 2;
const PAD_CIRCLE: u16 = 0x2000;
/// one confirm in this many polls: the game wants it released before it goes on
const PRESS_EVERY: u32 = 5;
/// polls after which a way that does not get anywhere is given up (the game's own menu is then left as it is)
const GIVE_UP: u32 = 240;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Phase { Open, Guest, Back }
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Guide { pub target: u8, pub phase: Phase, polls: u32, since: u32, place: Option<(u32, u32)>, /** the pause row to go back to */ pub row: u8 }
/// what the port sees in one poll
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Seen { pub rows: bool, pub screen: u8, pub open: bool, /** the screen waits for the button or key to bind */ pub capture: bool, pub cur: u16, pub prev: u16, pub keys: u16 }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum End { No, Page, GiveUp }
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Told { /** pad bits the game gets; None = the player's own */ pub pad: Option<u16>, pub keys: u16, /** a menu's row to set */ pub row: Option<(u32, u32)>, pub end: End }

/// the game's Keyboard screen is open
pub fn keyboard_screen(mem: &sim::mem::Mem) -> bool { mem.i32(crate::pausefeed::SUBSCREEN) != 0 && mem.u8(SCREEN_VAR) == KEYBOARD }

impl Guide {
    pub fn new(target: u8, row: u8) -> Guide { Guide { target, phase: Phase::Open, polls: 0, since: 0, place: None, row } }
    fn go(&mut self, p: Phase) { self.phase = p; self.polls = 0; }
    pub fn poll(&mut self, s: Seen) -> Told {
        let none = Told { pad: Some(0), keys: 0, row: None, end: End::No };
        self.polls += 1;
        if self.phase == Phase::Open {
            if s.open && s.screen == self.target { self.go(Phase::Guest); }
            else if self.polls > GIVE_UP { self.go(Phase::Back); }
            else {
                // the other of the two screens (the cursor was moved between): out again, then once more
                if s.open && (s.screen == KEYBOARD || s.screen == JOYSTICK) { return Told { keys: KEY_CANCEL, ..none }; }
                let place = if s.rows { Some((PAUSE_MENU, CONTROLS_ROW)) } else if s.open && s.screen == CONTROLS { Some((CONTROLS_MENU, (self.target != JOYSTICK) as u32)) } else { None };
                self.since = if place == self.place { self.since + 1 } else { 0 };
                self.place = place;
                return Told { pad: Some(if place.is_some() && self.since % PRESS_EVERY == 1 { PAD_CROSS } else { 0 }), row: place, ..none };
            }
        }
        if self.phase == Phase::Guest {
            if s.open && s.screen == self.target {
                // the pad's B comes with the cancel bit of its own (renderhost r_input_poll; recorded with the poll) and goes back like
                // Escape. Circle alone is no B: the keyboard's crouch key gives it too, and must stay a key to bind (review 2026-12-24).
                // While Joystick waits for a button, B is a button to bind
                let keys = if self.target == JOYSTICK && s.capture && s.cur & PAD_CIRCLE == 0 { s.keys & !KEY_CANCEL } else { s.keys };
                return Told { pad: None, keys, row: None, end: End::No };
            }
            self.go(Phase::Back);
        }
        if s.rows { return Told { row: Some((PAUSE_MENU, self.row as u32)), end: End::Page, ..none }; }
        if self.polls > GIVE_UP { return Told { end: End::GiveUp, ..none }; }
        Told { keys: if s.open { KEY_CANCEL } else { 0 }, ..none }
    }
}

/// the pressed buttons as the game's joystick numbers (0..9), from the packet word the game was given (active low) and its button map
/// (0x9ca85c): the reverse of the poll's own mapping, so a recording replays the same binding
pub fn joystick_buttons(pad: u16, map: &dyn Fn(u32) -> u8, swap: bool) -> u32 {
    const BIT: [u16; 10] = [0x1000, 0x2000, 0x4000, 0x8000, 0x0400, 0x0800, 0x0100, 0x0200, 0x0004, 0x0008];
    let mut b = 0;
    for (k, bit) in BIT.iter().enumerate() {
        if pad & bit != 0 { continue; }
        let kk = if swap && (k == 6 || k == 7) { 13 - k as u32 } else { k as u32 };
        let j = map(kk) as u32;
        b |= 1 << if j > 10 { kk } else { j };
    }
    b
}

/// The Joystick screen waits for a button. The game binds whatever its joystick read gives, and a joystick with nothing pressed gives
/// "none" (0xfe) at once, so no button could be set (2026-12-23). While it waits the port says "no joystick" until a button is down;
/// the one that opened the wait counts only after it was let go.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Wait { pub last: u32, pub released: bool }
impl Wait {
    pub fn there(&mut self, step: u32, buttons: u32) -> bool {
        if step.wrapping_sub(self.last) > 1 { self.released = false; }
        self.last = step;
        self.released |= buttons == 0;
        self.released && buttons != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_button_is_bound_only_when_one_is_pressed() {
        let mut w = Wait::default();
        // confirm still held, let go, nothing yet, then a press; the game reads twice in a step
        assert_eq!([(100, 4), (100, 4), (101, 4), (102, 0), (103, 0), (104, 2), (104, 2)].map(|(s, b)| w.there(s, b)), [false, false, false, false, false, true, true]);
        assert!(!w.there(300, 4), "the next wait starts anew");
    }
    const N: u16 = 0xffff;
    /// the game's side, from the level script: the pause object, the Controls page and the two binding screens as state machines that
    /// take one record per step and want the confirm released before they act
    struct Game { var: u8, open: bool, rows: [u32; 0x14], waiting: bool, held: bool, joystick: bool, capture: bool, bound: u32, closed_at: u32, deaf: bool }
    impl Game {
        fn new() -> Game { Game { var: 0, open: false, rows: [0; 0x14], waiting: false, held: false, joystick: true, capture: false, bound: 0, closed_at: 0, deaf: false } }
        fn step(&mut self, pad: u16, keys: u16) {
            if self.deaf { return; }
            if self.closed_at > 0 { self.closed_at -= 1; if self.closed_at == 0 { self.var = 0; self.open = false; } return; }
            if self.open && keys & KEY_CANCEL != 0 { self.var = 1; self.waiting = false; self.capture = false; self.closed_at = 2; return; }
            let cross = pad & PAD_CROSS != 0;
            let press = cross && !self.held; self.held = cross;
            if self.var == JOYSTICK && !self.joystick { self.var = CONTROLS; self.rows[0xa] = 0; return; }
            if self.capture { if pad & !PAD_CROSS != 0 { self.bound += 1; self.capture = false; } return; }
            if press { self.waiting = true; return; }
            if !self.waiting || cross { return; }
            self.waiting = false;
            match (self.open, self.var) {
                (false, 0) => match self.rows[1] { 2 => { self.open = true; self.var = CONTROLS; self.rows[0xa] = 0; } r => panic!("the pause confirmed row {r}") },
                (true, CONTROLS) => { self.var = [JOYSTICK, KEYBOARD, 1][self.rows[0xa] as usize]; self.rows[0xb] = 0; self.rows[0xc] = 0; }
                (true, v) => { let m = if v == JOYSTICK { 0xc } else { 0xb }; if self.rows[m] == 8 { self.var = CONTROLS; self.rows[0xa] = 0; } else { self.capture = true; } }
                x => panic!("{x:?}"),
            }
        }
        fn seen(&self, cur: u16, prev: u16, keys: u16) -> Seen { Seen { rows: !self.open && self.closed_at == 0, screen: self.var, open: self.open, capture: self.capture, cur, prev, keys } }
    }
    fn run(g: &mut Guide, game: &mut Game, player: &dyn Fn(u32) -> (u16, u16), stop: &dyn Fn(&Guide, &Game) -> bool) -> (u32, End) {
        let mut prev = N;
        for n in 0..1000 {
            let (cur, keys) = player(n);
            let t = g.poll(game.seen(cur, prev, keys)); prev = cur;
            if let Some((m, r)) = t.row { game.rows[m as usize] = r; }
            if t.end != End::No { return (n, t.end); }
            game.step(t.pad.unwrap_or(!cur), t.keys);
            if stop(g, game) { return (n, End::No); }
        }
        panic!("no end: {g:?}")
    }
    #[test]
    fn both_screens_are_reached_and_left_to_the_same_row() {
        for target in [JOYSTICK, KEYBOARD] { for row in [0u8, 4] {
            let (mut g, mut game) = (Guide::new(target, row), Game::new());
            game.rows[1] = row as u32;
            let (n, _) = run(&mut g, &mut game, &|_| (N, 0), &|g, _| g.phase == Phase::Guest);
            assert!(n < 25 && game.var == target, "there in {n} polls");
            // B leaves: one press, back on the pause's rows with the row it had
            let (n, end) = run(&mut g, &mut game, &|n| (if n >= 1 { N & !PAD_CIRCLE } else { N }, if n == 1 { KEY_CANCEL } else { 0 }), &|_, _| false);
            assert_eq!((end, game.rows[1], game.var, game.open), (End::Page, row as u32, 0, false), "after {n}");
        } }
    }
    #[test]
    fn the_players_held_confirm_and_direction_never_reach_the_game_on_the_way() {
        let (mut g, mut game) = (Guide::new(KEYBOARD, 0), Game::new());
        let mut prev = N;
        for _ in 0..60 {
            let cur = N & !PAD_CROSS & !0x0040;
            let t = g.poll(game.seen(cur, prev, 1)); prev = cur;
            if g.phase != Phase::Open { break; }
            assert_eq!(t.keys & 1, 0); assert!(t.pad.unwrap() & !PAD_CROSS == 0);
            if let Some((m, r)) = t.row { game.rows[m as usize] = r; }
            game.step(t.pad.unwrap(), t.keys);
        }
        assert_eq!((g.phase, game.capture), (Phase::Guest, false));
    }
    #[test]
    fn the_screens_own_return_row_goes_to_our_page_not_to_the_games_controls() {
        let (mut g, mut game) = (Guide::new(KEYBOARD, 0), Game::new());
        run(&mut g, &mut game, &|_| (N, 0), &|g, _| g.phase == Phase::Guest);
        game.rows[0xb] = 8;
        let (_, end) = run(&mut g, &mut game, &|n| (if n == 1 { N & !PAD_CROSS } else { N }, 0), &|_, _| false);
        assert_eq!((end, game.open), (End::Page, false));
    }
    #[test]
    fn circle_is_bound_while_joystick_waits_and_goes_back_everywhere_else() {
        for (target, bound) in [(JOYSTICK, 1), (KEYBOARD, 0)] {
            let (mut g, mut game) = (Guide::new(target, 0), Game::new());
            run(&mut g, &mut game, &|_| (N, 0), &|g, _| g.phase == Phase::Guest);
            game.capture = true;
            // the poll itself sets the cancel bit for B in a pause (renderhost r_input_poll)
            let mut prev = N;
            let t = g.poll(game.seen(N & !PAD_CIRCLE, prev, KEY_CANCEL)); prev = N & !PAD_CIRCLE;
            game.step(PAD_CIRCLE, t.keys);
            assert_eq!((game.bound, t.keys & KEY_CANCEL != 0), (bound, bound == 0), "{target}");
            // still held afterwards: no second meaning
            let t = g.poll(game.seen(N & !PAD_CIRCLE, prev, 0));
            if target == JOYSTICK { assert_eq!((t.keys, g.phase), (0, Phase::Guest), "the button just bound does not leave the screen"); }
        }
    }
    /// the crouch key gives Circle without the cancel bit: held after it was bound, or pressed for another action while the screen waits
    #[test]
    fn the_crouch_key_never_leaves_a_binding_screen() {
        for target in [KEYBOARD, JOYSTICK] { for capture in [true, false] {
            let (mut g, mut game) = (Guide::new(target, 0), Game::new());
            run(&mut g, &mut game, &|_| (N, 0), &|g, _| g.phase == Phase::Guest);
            game.capture = capture;
            let mut prev = N;
            for cur in [N, N & !PAD_CIRCLE, N & !PAD_CIRCLE, N, N & !PAD_CIRCLE] {
                let t = g.poll(game.seen(cur, prev, 0)); prev = cur;
                assert_eq!((t.pad, t.keys, t.end, g.phase), (None, 0, End::No, Phase::Guest), "{target} {capture}");
            }
            // the pad's B afterwards still goes back
            game.capture = false;
            assert_eq!(g.poll(game.seen(N & !PAD_CIRCLE, N, KEY_CANCEL)).keys, KEY_CANCEL);
        } }
    }
    #[test]
    fn escape_works_while_it_waits() {
        let (mut g, mut game) = (Guide::new(JOYSTICK, 0), Game::new());
        run(&mut g, &mut game, &|_| (N, 0), &|g, _| g.phase == Phase::Guest);
        game.capture = true;
        let (_, end) = run(&mut g, &mut game, &|_| (N, KEY_CANCEL), &|_, _| false);
        assert_eq!((end, game.capture), (End::Page, false));
    }
    #[test]
    fn a_way_that_leads_nowhere_ends_and_no_joystick_comes_back() {
        let (mut g, mut game) = (Guide::new(JOYSTICK, 0), Game::new());
        game.joystick = false;
        // the game sends the player from Joystick straight back to Controls: the page is there again, no endless try
        let (n, end) = run(&mut g, &mut game, &|_| (N, 0), &|_, _| false);
        assert!(end == End::Page && n < 60, "{end:?} after {n}");
        let (mut g, mut game) = (Guide::new(JOYSTICK, 0), Game::new());
        game.deaf = true;
        assert_eq!(run(&mut g, &mut game, &|_| (N, 0), &|_, _| false).1, End::Page, "the rows are still there");
        game.open = true; game.var = 9;
        let mut g = Guide::new(JOYSTICK, 0);
        assert_eq!(run(&mut g, &mut game, &|_| (N, 0), &|_, _| false).1, End::GiveUp);
    }
    #[test]
    fn joystick_numbers_are_the_reverse_of_the_button_map() {
        let id = |k: u32| k as u8;
        for (bit, n) in [(0x1000u16, 0u32), (0x2000, 1), (0x4000, 2), (0x8000, 3), (0x0400, 4), (0x0100, 6), (0x0008, 9)] {
            assert_eq!(joystick_buttons(N & !bit, &id, false), 1 << n);
        }
        assert_eq!(joystick_buttons(N, &id, false), 0);
        assert_eq!(joystick_buttons(N & !0x0100, &id, true), 1 << 7, "swapped camera triggers");
        // Cross and Circle exchanged: the packet's Cross comes from button 1
        let m = |k: u32| match k { 1 => 2, 2 => 1, k => k as u8 };
        assert_eq!(joystick_buttons(N & !0x4000, &m, false), 1 << 1);
        assert_eq!(joystick_buttons(N & !0x4000, &|_| 0xff, false), 1 << 2, "an unset map entry is the button itself");
    }
}
