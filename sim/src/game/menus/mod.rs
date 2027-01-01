//! The game's menus, written once. In the original every level carries them along as things whose triggers and scripts are the pages, the same
//! ones in each level; here they are code. The things stay in the level, so everything in it keeps its place and its order, but their triggers
//! are not asked any more: `answer` answers for them.
//!
//! The host decides once, when the program starts, whether these menus are used (`OutsideB::menus`). Without them the things do it as before.
pub mod pause;
pub mod title;

/// Buttons as `script::conditions_input::is_held` knows them.
mod button {
    pub const TRIANGLE: u8 = 0x01;
    pub const CROSS: u8 = 0x04;
    pub const UP: u8 = 0x10;
    pub const RIGHT: u8 = 0x20;
    pub const DOWN: u8 = 0x40;
    pub const LEFT: u8 = 0x80;
    pub const DIRECTIONS: u8 = UP | RIGHT | DOWN | LEFT;
    pub const UP_DOWN_CROSS: u8 = UP | DOWN | CROSS;
    pub const ANY_OF_FIVE: u8 = DIRECTIONS | CROSS;
    pub const ANY: u8 = 0xff;
}

use super::object::Object;
use super::World;
use crate::mem::Mem;
use pause::{Page, Pause};

/// What the menus remember from step to step. The row a menu stands on is not here: it is where the game has it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Menus {
    pub pause: Pause,
    /// on the title's page before a game begins, between its two rows
    pub title_settings: Settings,
}

/// "Settings", a row of ours among the game's. The level has no such row and no text for it: the host offers it, writes the word, and opens the page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Settings {
    #[default]
    NotOffered,
    /// it is there, and the menu stands on another row
    Beside,
    StandsThere,
    /// the cross was pressed on it
    Chosen,
}

impl Settings {
    pub fn offer(&mut self, offered: bool) {
        *self = match (offered, *self) {
            (false, _) => Settings::NotOffered,
            (true, Settings::NotOffered) => Settings::Beside,
            (true, now) => now,
        };
    }

    /// None: it is not there. Some(true): the menu stands on it.
    pub fn row(self) -> Option<bool> {
        (self != Settings::NotOffered).then_some(self != Settings::Beside)
    }

    /// True once for each time it was chosen.
    pub fn take(&mut self) -> bool {
        let chosen = *self == Settings::Chosen;
        if chosen {
            *self = Settings::StandsThere;
        }
        chosen
    }
}

/// If the thing `o` is one of the menu and the menus are ours, its turn is ours, too. False: its triggers are asked.
pub fn answer(w: &mut World, o: Object) -> bool {
    /// bit of `Object::traits_2`: it has its turn while the game is paused
    const GOES_ON_IN_PAUSE: u32 = 0x4000_0000;
    if o.traits_2(w.m) & GOES_ON_IN_PAUSE == 0 {
        return false;
    }
    let Some(mut menus) = w.out.menus().map(|m| *m) else { return false };
    let Some(place) = pause::Place::of(w.m, o) else { return false };
    menus.pause.turn(w, o, place);
    if let Some(m) = w.out.menus() {
        *m = menus;
    }
    true
}

/// The same for an unseen place of the title. None: its triggers are asked; true: it goes.
pub fn answer_place(w: &mut World, o: Object) -> Option<bool> {
    let mut settings = w.out.menus()?.title_settings;
    let place = title::Place::of(w.m, o)?;
    let goes = title::turn(w, o, place, &mut settings);
    if let Some(m) = w.out.menus() {
        m.title_settings = settings;
    }
    Some(goes)
}

/// A new level begins with all menus closed.
pub fn level_is_loaded(w: &mut World) {
    if let Some(m) = w.out.menus() {
        *m = Menus::default();
    }
}

/// The page that is open, for whoever draws or listens.
pub fn open_page(menus: &Menus, m: &Mem) -> Option<Page> {
    menus.pause.open(m)
}
