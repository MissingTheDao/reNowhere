//! The pause: its rows and the pages behind them.
//!
//! Seven things of the level make it up, one for the rows and one for each page. Each has its turn in every step, in the level's order, and
//! that order counts: a page that is opened by a thing has its first turn in the same step if its own thing comes later. So a press does here
//! what it did there, in the same step. Which page is open is written in two variables of the level's script, for the things ask each other
//! that way: `IS_PAUSED` and `OPEN`.
//!
//! A button counts once: after every press the page waits until none is held.
use super::super::kinds::trigger::{does, Trigger};
use super::super::object::Object;
use super::super::script::actions_menu as set;
use super::super::script::actions_text::ask;
use super::super::script::conditions_input::{escape_key, is_held};
use super::super::script::conditions_menu as keys;
use super::super::script::fields::Row;
use super::super::script::variables::Store::Level;
use super::super::World;
use super::{button, Settings};
use crate::mem::Mem;

/// Variable of the level: 1 = the pause is open, 2 = it is to end, 3 = only the word "pause" without a menu.
const IS_PAUSED: u16 = 12;
const OPEN_MENU: u8 = 1;
const ENDS: u8 = 2;
/// Variable of the level: the page that is open, 0 = none.
const OPEN: u16 = 42;
const ROWS: u8 = 1;

/// The pages behind the rows, with the number the variable `OPEN` has for each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Page {
    Picture = 2,
    Controls = 3,
    Keys = 4,
    Stick = 5,
    Sound = 6,
    /// "Do you want to leave the level?"
    Leave = 10,
}

impl Page {
    const ALL: [Page; 6] = [Page::Picture, Page::Controls, Page::Keys, Page::Stick, Page::Sound, Page::Leave];

    fn number(n: u8) -> Option<Page> {
        Page::ALL.into_iter().find(|p| *p as u8 == n)
    }

    fn presses(self) -> &'static [(u8, Press)] {
        match self {
            Page::Picture | Page::Sound => PRESSES_WITH_VALUES,
            Page::Controls | Page::Keys | Page::Stick => PRESSES_DOWN_FIRST,
            Page::Leave => PRESSES_SIDEWAYS,
        }
    }

    /// The lines of the page: what they show is kept in the game's own list of rows.
    fn lines(self) -> Lines {
        match self {
            Page::Picture => Lines(row::PICTURE),
            Page::Controls => Lines(row::CONTROLS),
            Page::Keys => Lines(row::KEYS),
            Page::Stick => Lines(row::STICK),
            Page::Sound => Lines(row::SOUND),
            Page::Leave => Lines(row::LEAVE),
        }
    }
}

/// Which of the pause's things it is whose turn it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Rows,
    Page(Page),
}

impl Place {
    /// The first trigger of such a thing asks whether its page is open. None: it is no thing of the pause.
    pub fn of(m: &Mem, o: Object) -> Option<Place> {
        const ACTOR: i16 = 0x0e;
        const EQUALS: u8 = 1;
        const EQUALS_NOT: u8 = 37;
        if o.kind(m) as i16 != ACTOR {
            return None;
        }
        let s = Trigger::first(m, o)?.script();
        match (s.condition(m), s.variable(m) as u16, s.operand(m)) {
            (EQUALS, IS_PAUSED, OPEN_MENU) => Some(Place::Rows),
            (EQUALS | EQUALS_NOT, OPEN, page) => Page::number(page).map(Place::Page),
            _ => None,
        }
    }
}

/// What a page is doing. The names say what the next turn is for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Closed,
    /// waits for a press
    Choosing,
    /// waits until no button is held
    LettingGo,
    /// the cross was pressed on the row it stands on
    Chosen,
    /// left (false) or right (true) was pressed on it
    Turned(bool),
    /// the rows: a page is open. The question: the answer was yes
    Away,
    /// an action gets another key: waits until the button that chose it is let go, then for the new one
    KeyLettingGo,
    KeyWanted,
}

/// What the pause remembers. Two of its things can be busy at once: the rows, which wait, and the page that is open.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pause {
    rows: Phase,
    page: Option<(Page, Phase)>,
    settings: Settings,
}


/// The numbers of the rows, and of the texts each choice of a row has: (it stands there, it does not).
mod row {
    use super::super::super::script::fields::Row;
    pub type Texts = &'static [(i32, i32)];

    pub const MAIN: u32 = 1;
    pub const PICTURE_ROW: u32 = 2;
    pub const SIZE: u32 = 3;
    pub const DISTANCE: u32 = 4;
    pub const FULLSCREEN: u32 = 5;
    pub const RENDERER: u32 = 6;
    pub const SOUND_ROW: u32 = 13;
    pub const MUSIC: u32 = 14;
    pub const EFFECTS: u32 = 15;

    pub const PICTURE: &[(u32, Texts)] = &[
        (PICTURE_ROW, &[(99, 98), (113, 112), (115, 114), (121, 120), (129, 128), (111, 110)]),
        (SIZE, &[(131, 130), (101, 100), (103, 102), (105, 104), (107, 106), (109, 108), (133, 132), (135, 134)]),
        (DISTANCE, &[(137, 136), (139, 138), (141, 140)]),
        (FULLSCREEN, &[(119, 118), (117, 116)]),
        (RENDERER, &[(123, 122), (125, 124), (127, 126)]),
    ];
    pub const CONTROLS: &[(u32, Texts)] = &[(10, &[(143, 142), (145, 144), (147, 146)])];
    pub const KEYS: &[(u32, Texts)] = &[(11, &[(149, 148), (151, 150), (153, 152), (155, 154), (157, 156), (159, 158), (161, 160), (163, 162), (165, 164)])];
    pub const STICK: &[(u32, Texts)] = &[(12, &[(175, 174), (177, 176), (179, 178), (181, 180), (183, 182), (185, 184), (187, 186), (189, 188), (191, 190)])];
    pub const SOUND: &[(u32, Texts)] = &[
        (SOUND_ROW, &[(10, 9), (12, 11), (201, 200)]),
        (MUSIC, &[(28, 19), (29, 20), (30, 21), (31, 22), (32, 23), (33, 24), (34, 25), (35, 26), (36, 27), (203, 202), (205, 204)]),
        (EFFECTS, &[(46, 37), (47, 38), (48, 39), (49, 40), (50, 41), (51, 42), (52, 43), (53, 44), (54, 45), (207, 206), (209, 208)]),
    ];
    pub const LEAVE: &[(u32, Texts)] = &[(19, &[(65, 64), (67, 66)])];

    pub fn at(number: u32) -> Row {
        Row::number(number)
    }
}

/// The text that has no words: it chooses the place and the letters of those that follow.
const BEGINNING: i32 = 0;
const LEAVE_QUESTION: i32 = 63;

#[derive(Clone, Copy)]
struct Lines(&'static [(u32, row::Texts)]);

impl Lines {
    /// The row with which one goes up and down the page.
    fn main(self) -> Row {
        row::at(self.0[0].0)
    }

    fn show(self, w: &mut World) {
        for &(number, texts) in self.0 {
            show_row(w, row::at(number), texts);
        }
    }
}

/// Puts up what a row can show: the choice it stands on in one colour, the others in the other one. A row that belongs to one line of the page,
/// the sizes for example, puts up only its own choice: it stands there while the page stands on that line.
fn show_row(w: &mut World, row: Row, texts: &[(i32, i32)]) {
    for (choice, &(on_it, beside_it)) in (0..).zip(texts) {
        if keys::is_chosen(w.m, row, choice) {
            ask(w, on_it);
        }
        if keys::is_not_chosen(w.m, row, choice) {
            ask(w, beside_it);
        }
    }
}

impl Pause {
    /// The host says in every step whether it has settings to show.
    pub fn offer_settings(&mut self, offered: bool) {
        self.settings.offer(offered);
    }

    /// None: the row is not to be seen now. Some(true): the menu stands on it.
    pub fn settings_row(&self) -> Option<bool> {
        let rows_are_shown = matches!(self.rows, Phase::Choosing | Phase::LettingGo | Phase::Chosen);
        self.settings.row().filter(|_| rows_are_shown)
    }

    /// True once for each time the row was chosen.
    pub fn take_settings(&mut self) -> bool {
        self.settings.take()
    }

    /// The page that is open besides the rows.
    pub fn open(&self, m: &Mem) -> Option<Page> {
        self.page.map(|(page, _)| page).filter(|_| Level.get(m, IS_PAUSED) != 0)
    }

    /// One step of the thing `o`, which is the rows or a page.
    pub fn turn(&mut self, w: &mut World, o: Object, place: Place) {
        match place {
            Place::Rows => {
                self.rows = rows(w, o, self.rows, &mut self.settings);
                if self.rows == Phase::Closed && self.settings != Settings::NotOffered {
                    self.settings = Settings::Beside;
                }
            }
            Place::Page(page) => {
                let phase = self.page.filter(|(open, _)| *open == page).map_or(Phase::Closed, |(_, phase)| phase);
                match (phase, turn_page(w, o, page, phase)) {
                    (Phase::Closed, Phase::Closed) => {}
                    (_, Phase::Closed) => self.page = None,
                    (_, phase) => self.page = Some((page, phase)),
                }
            }
        }
    }
}

fn is_paused(m: &Mem) -> bool {
    Level.get(m, IS_PAUSED) == OPEN_MENU
}

fn open(m: &mut Mem, page: u8) {
    Level.set(m, OPEN, page);
}

/// Continue, Video, Controls, Sound, Quit.
fn rows(w: &mut World, o: Object, phase: Phase, settings: &mut Settings) -> Phase {
    const CONTINUE: i32 = 0;
    let row = row::at(row::MAIN);
    match phase {
        Phase::Closed => {
            if !is_paused(w.m) {
                return Phase::Closed;
            }
            open(w.m, ROWS);
            row.choose(w.m, CONTINUE);
            Phase::Choosing
        }
        Phase::Away => {
            if !is_paused(w.m) {
                open(w.m, 0);
                Phase::Closed
            } else if Level.get(w.m, OPEN) == ROWS {
                set::set_submenu(w.m, false);
                Phase::LettingGo
            } else {
                Phase::Away
            }
        }
        _ => {
            ask(w, BEGINNING);
            if phase == Phase::Choosing {
                row.use_count(w.m, 5);
            }
            let quit = quit_texts(w.m, o);
            let texts = [(2, 1), (91, 90), (93, 92), (95, 94), quit];
            if settings.row() == Some(true) {
                texts.iter().for_each(|&(_, beside_it)| ask(w, beside_it));
            } else {
                show_row(w, row, &texts);
            }
            if !is_paused(w.m) {
                open(w.m, 0);
                return Phase::Closed;
            }
            match phase {
                Phase::Choosing => settings.press(w.m, row).unwrap_or_else(|| wait_for_press(w.m, MAIN_PRESSES, row)),
                Phase::LettingGo => let_go(w.m, button::UP_DOWN_CROSS),
                _ => choose_row(w.m, row),
            }
        }
    }
}

impl Settings {
    /// What a press does when it has to do with this row, which comes after the last and before the first. None: it is the game's rows' own.
    fn press(&mut self, m: &mut Mem, row: Row) -> Option<Phase> {
        const LAST: i32 = 4;
        let press = MAIN_PRESSES.iter().find(|(buttons, _)| is_held(m, *buttons)).map(|&(_, press)| press);
        *self = match (*self, press) {
            (Settings::NotOffered, _) => return None,
            (Settings::Beside, Some(Press::On)) if row.value(m) == LAST => Settings::StandsThere,
            (Settings::Beside, Some(Press::Back)) if row.value(m) == 0 => Settings::StandsThere,
            (Settings::Beside, _) => return None,
            (Settings::Chosen, _) | (Settings::StandsThere, None | Some(Press::Turn(_))) => return Some(Phase::Choosing),
            (Settings::StandsThere, Some(Press::Choose)) => Settings::Chosen,
            (Settings::StandsThere, Some(way @ (Press::On | Press::Back))) => {
                row.choose(m, if matches!(way, Press::On) { 0 } else { LAST });
                Settings::Beside
            }
        };
        Some(Phase::LettingGo)
    }
}

fn choose_row(m: &mut Mem, row: Row) -> Phase {
    let page = match row.value(m) {
        0 => {
            Level.set(m, IS_PAUSED, ENDS);
            return Phase::Closed;
        }
        1 => Page::Picture,
        2 => Page::Controls,
        3 => Page::Sound,
        4 => Page::Leave,
        _ => return Phase::Choosing,
    };
    set::set_submenu(m, true);
    open(m, page as u8);
    Phase::Away
}

/// The last row has another text in one level. It is the only thing of the pause's texts that a level decides.
fn quit_texts(m: &Mem, o: Object) -> (i32, i32) {
    const QUIT: u8 = 4;
    const SHOWS: u8 = 49;
    let text = |condition: u8, usual: i32| {
        triggers(m, o)
            .map(|t| t.script())
            .find(|s| (s.condition(m), s.operand(m), s.action(m)) == (condition, QUIT, SHOWS))
            .map_or(usual, |s| s.argument(m) as i32)
    };
    (text(92, 97), text(93, 96))
}

fn triggers(m: &Mem, o: Object) -> impl Iterator<Item = Trigger> + '_ {
    std::iter::successors(Trigger::first(m, o), |t| t.next(m))
}

/// What a held button leads to.
#[derive(Clone, Copy)]
enum Press {
    Back,
    On,
    Turn(bool),
    Choose,
}

/// The buttons in the order in which they count when more than one is held.
const MAIN_PRESSES: &[(u8, Press)] = &[(button::UP, Press::Back), (button::DOWN, Press::On), (button::CROSS, Press::Choose)];
const PRESSES_WITH_VALUES: &[(u8, Press)] =
    &[(button::UP, Press::Back), (button::DOWN, Press::On), (button::LEFT, Press::Turn(false)), (button::RIGHT, Press::Turn(true)), (button::CROSS, Press::Choose)];
const PRESSES_DOWN_FIRST: &[(u8, Press)] = &[(button::DOWN, Press::On), (button::UP, Press::Back), (button::CROSS, Press::Choose)];
/// Yes and no stand side by side.
const PRESSES_SIDEWAYS: &[(u8, Press)] = &[(button::LEFT, Press::On), (button::RIGHT, Press::Back), (button::CROSS, Press::Choose)];

fn wait_for_press(m: &mut Mem, presses: &[(u8, Press)], row: Row) -> Phase {
    let Some(&(_, press)) = presses.iter().find(|(buttons, _)| is_held(m, *buttons)) else { return Phase::Choosing };
    match press {
        Press::Back => row.go_back(m),
        Press::On => row.go_on(m),
        Press::Turn(right) => return Phase::Turned(right),
        Press::Choose => return Phase::Chosen,
    }
    Phase::LettingGo
}

fn let_go(m: &Mem, buttons: u8) -> Phase {
    if is_held(m, buttons) { Phase::LettingGo } else { Phase::Choosing }
}

/// One step of a page.
fn turn_page(w: &mut World, o: Object, page: Page, phase: Phase) -> Phase {
    if phase == Phase::Closed {
        if Level.get(w.m, OPEN) != page as u8 {
            return Phase::Closed;
        }
        return begin(w.m, page);
    }
    if phase == Phase::Away {
        return Phase::Away;
    }
    if escape_key(w.m) {
        set::set_submenu(w.m, false);
        open(w.m, ROWS);
        return Phase::Closed;
    }
    ask(w, BEGINNING);
    if page == Page::Leave {
        ask(w, LEAVE_QUESTION);
    }
    let lines = page.lines();
    if phase == Phase::KeyWanted {
        return want_key(w, page, lines);
    }
    if !matches!(phase, Phase::Turned(right) if show_as_level_does(w, o, right)) {
        lines.show(w);
    }
    let row = lines.main();
    match phase {
        Phase::LettingGo => let_go(w.m, if page == Page::Sound { button::ANY } else { button::ANY_OF_FIVE }),
        Phase::KeyLettingGo => if is_held(w.m, button::ANY_OF_FIVE) { Phase::KeyLettingGo } else { Phase::KeyWanted },
        Phase::Turned(right) => {
            if turn_value(w, page, row.value(w.m), right) { Phase::LettingGo } else { Phase::Choosing }
        }
        Phase::Chosen => choose(w, o, page, row.value(w.m)),
        _ => wait_for_press(w.m, page.presses(), row),
    }
}

/// Test aid, MENUORDER=level: while a value is turned the level puts up the same texts, but some of them in another order, and not every level in
/// the same one. Nobody sees that, for it lasts a step and no letter covers another; but the letters lie in other places of the store then, and
/// two runs cannot be compared. With this the order is the level's.
fn show_as_level_does(w: &mut World, o: Object, right: bool) -> bool {
    const SHOWS: u8 = 49;
    const IT_STANDS_THERE: u8 = 92;
    const IT_DOES_NOT: u8 = 93;
    if crate::env_var!("MENUORDER").as_deref() != Ok("level") {
        return false;
    }
    let turning = if right { 0x19a } else { 0x199 };
    let scripts: Vec<_> = triggers(w.m, o).filter(|t| t.number(w.m) == turning).map(|t| t.script()).filter(|s| s.action(w.m) == SHOWS).collect();
    for s in scripts {
        let (row, choice) = (row::at(s.variable(w.m) as u32), s.operand(w.m) as i32);
        let shows = match s.condition(w.m) {
            IT_STANDS_THERE => keys::is_chosen(w.m, row, choice),
            IT_DOES_NOT => keys::is_not_chosen(w.m, row, choice),
            // The text without words is up already.
            _ => false,
        };
        if shows {
            let number = s.argument(w.m);
            ask(w, number as i32);
        }
    }
    true
}

/// The page opens: its rows get their choices and show what is set.
fn begin(m: &mut Mem, page: Page) -> Phase {
    match page {
        Page::Picture => {
            use row::*;
            for (line, (number, count)) in (0..).zip([(SIZE, 8), (DISTANCE, 3), (FULLSCREEN, 2), (RENDERER, 3)]) {
                belongs_to(m, at(number), PICTURE_ROW, line);
                at(number).use_count(m, count);
            }
            at(PICTURE_ROW).use_count(m, 6);
            set::show_picture_size(m, at(SIZE));
            set::show_view_distance(m, at(DISTANCE));
            set::show_fullscreen(m, at(FULLSCREEN));
            set::show_renderer(m, at(RENDERER));
            at(PICTURE_ROW).choose(m, 0);
        }
        Page::Sound => {
            use row::*;
            for (line, number) in [MUSIC, EFFECTS].into_iter().enumerate() {
                belongs_to(m, at(number), SOUND_ROW, line as i32);
                at(number).use_count(m, 11);
            }
            at(SOUND_ROW).use_count(m, 3);
            set::show_music(m, at(MUSIC));
            set::show_effects(m, at(EFFECTS));
            at(SOUND_ROW).choose(m, 0);
        }
        Page::Stick if !keys::stick_in_use(m) => {
            open(m, Page::Controls as u8);
            return Phase::Closed;
        }
        // The choice is made before the row knows how many it has: the first time the row stays on the first one.
        Page::Controls | Page::Keys | Page::Stick | Page::Leave => {
            let (count, first) = match page {
                Page::Controls => (3, 0),
                Page::Leave => (2, 1),
                _ => (9, 0),
            };
            let row = page.lines().main();
            row.choose(m, first);
            row.use_count(m, count);
        }
    }
    Phase::LettingGo
}

fn belongs_to(m: &mut Mem, row: Row, other: u32, line: i32) {
    row.set_depends_on(m, other as i32);
    row.set_depends_value(m, line);
}

/// Left or right on a line. False: there is nothing to turn on it.
fn turn_value(w: &mut World, page: Page, line: i32, right: bool) -> bool {
    use row::*;
    let step = |m: &mut Mem, number: u32| if right { at(number).go_on(m) } else { at(number).go_back(m) };
    match (page, line) {
        (Page::Picture, 0) if right => set::take_larger(w.m, at(SIZE)),
        (Page::Picture, 0) => set::take_smaller(w.m, at(SIZE)),
        (Page::Picture, 1) => step(w.m, DISTANCE),
        (Page::Picture, 2) => step(w.m, FULLSCREEN),
        (Page::Picture, 3) => {
            step(w.m, RENDERER);
            set::limit_size(w.m, at(RENDERER), at(SIZE));
        }
        (Page::Sound, 0) => {
            if right { set::music_louder(w) } else { set::music_softer(w) }
            step(w.m, MUSIC);
        }
        (Page::Sound, 1) => {
            if right { set::effects_louder(w) } else { set::effects_softer(w) }
            step(w.m, EFFECTS);
        }
        _ => return false,
    }
    true
}

/// The cross on a line.
fn choose(w: &mut World, o: Object, page: Page, line: i32) -> Phase {
    let back_to = |m: &mut Mem, page: u8| {
        open(m, page);
        Phase::Closed
    };
    match (page, line) {
        (Page::Picture, 4) => {
            apply_picture(w);
            Phase::Choosing
        }
        (Page::Picture, 5) | (Page::Sound, 2) | (Page::Controls, 2) | (Page::Leave, 1) => back_to(w.m, ROWS),
        (Page::Controls, 0) => back_to(w.m, Page::Stick as u8),
        (Page::Controls, 1) => back_to(w.m, Page::Keys as u8),
        (Page::Keys | Page::Stick, 0..=7) => Phase::KeyLettingGo,
        (Page::Keys | Page::Stick, 8) => back_to(w.m, Page::Controls as u8),
        (Page::Leave, 0) => {
            open(w.m, 0);
            // Where that leads the level says: to the choice of levels, or from there to the title.
            let way_out = triggers(w.m, o).find(|t| t.does(w.m) & does::LEAVE_LEVEL != 0);
            if let Some(t) = way_out {
                t.leave_level(w.m);
            }
            Phase::Away
        }
        (Page::Picture | Page::Sound, _) => Phase::Choosing,
        _ => Phase::LettingGo,
    }
}

/// Everything the page of the picture shows is taken over together. The game's run ends for it, and the picture is set up anew.
fn apply_picture(w: &mut World) {
    use row::*;
    set::limit_size(w.m, at(RENDERER), at(SIZE));
    set::wish_for_picture_size(w.m, at(SIZE));
    set::wish_for_view_distance(w.m, at(DISTANCE));
    set::wish_for_fullscreen(w.m, at(FULLSCREEN));
    set::wish_for_renderer(w.m, at(RENDERER));
    set::apply_display_from(w, at(SIZE));
}

/// The chosen action asks for its key: its own text says so, and the others stay as they are.
fn want_key(w: &mut World, page: Page, lines: Lines) -> Phase {
    let (number, texts) = lines.0[0];
    let row = row::at(number);
    let (back, actions) = texts.split_last().expect("the page has rows");
    let first_question = if page == Page::Keys { 166 } else { 192 };
    let chosen = row.value(w.m);
    if (0..actions.len() as i32).contains(&chosen) {
        ask(w, first_question + chosen);
    }
    for (i, &(_, beside_it)) in (0..).zip(actions) {
        if keys::is_not_chosen(w.m, row, i) {
            ask(w, beside_it);
        }
    }
    ask(w, back.1);
    tell_host(w, page);
    let is_bound = if page == Page::Keys { keys::take_key(w, row) } else { keys::take_stick_button(w, row) };
    if is_bound { Phase::LettingGo } else { Phase::KeyWanted }
}

/// Our own way to the page of the keys has to know that a key is asked for.
fn tell_host(w: &mut World, page: Page) {
    super::super::script::screen_waits_for_input(w, if page == Page::Keys { 94 } else { 95 });
}

#[cfg(test)]
mod tests {
    use super::super::super::script::fields::{fixed, game, saved};
    use super::super::super::script::tests::{memory, Nothing, BLOCK, SCRIPT, THING};
    use super::*;
    use crate::Sim;
    use std::collections::{HashMap, HashSet, VecDeque};

    const PLACES: [Place; 7] = [
        Place::Rows,
        Place::Page(Page::Picture),
        Place::Page(Page::Controls),
        Place::Page(Page::Keys),
        Place::Page(Page::Stick),
        Place::Page(Page::Sound),
        Place::Page(Page::Leave),
    ];
    const UP: u16 = 0x1000;
    const RIGHT: u16 = 0x2000;
    const DOWN: u16 = 0x4000;
    const LEFT: u16 = 0x8000;
    const CROSS: u16 = 0x40;
    const ESCAPE: u16 = 2;

    fn step(p: &mut Pause, m: &mut Mem, pad: u16, keys: u16) {
        m.set_u16(BLOCK + saved::PAD, pad);
        m.set_u16(fixed::KEYS, keys);
        for place in PLACES {
            p.turn(&mut World { m: &mut *m, sim: &Sim {}, out: &mut Nothing::default() }, THING, place);
        }
    }

    /// A button for three steps and then none for three.
    fn press(p: &mut Pause, m: &mut Mem, pad: u16, keys: u16) {
        for _ in 0..3 {
            step(p, m, pad, keys);
        }
        for _ in 0..3 {
            step(p, m, 0, 0);
        }
    }

    fn opened(stick: bool) -> (Pause, Mem) {
        let (mut p, mut m) = (Pause::default(), memory());
        m.set_i32(0x9ca858, stick as i32);
        step(&mut p, &mut m, 0, 0);
        assert_eq!(p, Pause::default(), "nothing is open before the game says so");
        Level.set(&mut m, IS_PAUSED, OPEN_MENU);
        step(&mut p, &mut m, 0, 0);
        step(&mut p, &mut m, 0, 0);
        (p, m)
    }

    fn page(p: &Pause) -> Option<Page> {
        p.page.map(|(page, _)| page)
    }

    /// Goes to a page from the rows: down so often, then the cross.
    fn go_to(p: &mut Pause, m: &mut Mem, downs: usize) {
        for _ in 0..downs {
            press(p, m, DOWN, 0);
        }
        press(p, m, CROSS, 0);
    }

    #[test]
    fn each_row_opens_its_page_and_the_key_closes_it() {
        for (downs, expected) in [(1, Page::Picture), (2, Page::Controls), (3, Page::Sound), (4, Page::Leave)] {
            let (mut p, mut m) = opened(false);
            go_to(&mut p, &mut m, downs);
            assert_eq!((page(&p), p.rows), (Some(expected), Phase::Away));
            press(&mut p, &mut m, 0, ESCAPE);
            assert_eq!((page(&p), p.rows, m.i32(0x4b3fc0)), (None, Phase::Choosing, 0));
            assert_eq!(row::at(row::MAIN).value(&m), downs as i32);
        }
        let (mut p, mut m) = opened(false);
        press(&mut p, &mut m, CROSS, 0);
        assert_eq!((Level.get(&m, IS_PAUSED), p), (ENDS, Pause::default()));
    }

    /// From everywhere one can get by any presses there is a way back to the rows. No page is a trap, and every page is found.
    #[test]
    fn every_place_has_a_way_back() {
        type Seen = (String, u8, Vec<i32>);
        let seen_as = |p: &Pause, m: &Mem| -> Seen { (format!("{p:?}"), Level.get(m, OPEN), [1, 2, 10, 11, 12, 13, 19].map(|n| row::at(n).value(m)).to_vec()) };
        let (p, m) = opened(true);
        let mut known: HashMap<Seen, (Pause, Vec<Seen>)> = HashMap::new();
        let mut queue = VecDeque::from([(p, m.clone())]);
        let mut pages = HashSet::new();
        while let Some((p, m)) = queue.pop_front() {
            let here = seen_as(&p, &m);
            if known.contains_key(&here) {
                continue;
            }
            pages.extend(page(&p).map(|page| page as u8));
            let mut ways = Vec::new();
            for (pad, keys) in [(UP, 0), (DOWN, 0), (LEFT, 0), (RIGHT, 0), (CROSS, 0), (0, ESCAPE)] {
                // These two end the run and the level: what comes then is no menu.
                let ends = match page(&p) {
                    Some(Page::Picture) => row::at(row::PICTURE_ROW).value(&m) == 4,
                    Some(Page::Leave) => row::at(19).value(&m) == 0,
                    None => row::at(row::MAIN).value(&m) == 0,
                    _ => false,
                };
                if ends && pad == CROSS {
                    continue;
                }
                let (mut p, mut m) = (p, m.clone());
                press(&mut p, &mut m, pad, keys);
                ways.push(seen_as(&p, &m));
                queue.push_back((p, m));
            }
            known.insert(here, (p, ways));
        }
        assert_eq!(pages, HashSet::from([2, 3, 4, 5, 6, 10]));
        assert!(known.len() > 100, "{} places", known.len());
        let mut good: HashSet<&Seen> = known.iter().filter(|(_, (p, _))| p.rows == Phase::Choosing).map(|(s, _)| s).collect();
        loop {
            let more: Vec<&Seen> = known.iter().filter(|(s, (_, ways))| !good.contains(s) && ways.iter().any(|w| good.contains(w))).map(|(s, _)| s).collect();
            if more.is_empty() {
                break;
            }
            good.extend(more);
        }
        let traps: Vec<&Seen> = known.keys().filter(|s| !good.contains(s)).collect();
        assert!(traps.is_empty(), "{traps:?}");
    }

    /// The row of ours: reached from both ends, chosen once for a press, and without it everything is as in the original.
    #[test]
    fn settings_stand_below_the_last_row() {
        let main = |m: &Mem| row::at(row::MAIN).value(m);
        let (mut p, mut m) = opened(false);
        assert_eq!(p.settings_row(), None);
        p.offer_settings(true);
        assert_eq!(p.settings_row(), Some(false));
        for (way, back, rest_on) in [(UP, DOWN, 0), (DOWN, UP, 4)] {
            for _ in 0..rest_on {
                press(&mut p, &mut m, DOWN, 0);
            }
            press(&mut p, &mut m, way, 0);
            assert_eq!((p.settings_row(), main(&m)), (Some(true), rest_on), "the game's row stays where it was");
            for buttons in [LEFT, RIGHT] {
                press(&mut p, &mut m, buttons, 0);
            }
            assert!(!p.take_settings());
            press(&mut p, &mut m, CROSS, 0);
            assert_eq!((p.take_settings(), p.take_settings(), p.settings_row(), page(&p)), (true, false, Some(true), None));
            press(&mut p, &mut m, back, 0);
            assert_eq!((p.settings_row(), main(&m)), (Some(false), rest_on));
        }
        // past it, on to the first row
        press(&mut p, &mut m, DOWN, 0);
        press(&mut p, &mut m, DOWN, 0);
        assert_eq!((p.settings_row(), main(&m)), (Some(false), 0));
        // a page is open: the row is not to be seen; the game goes on: it is left
        go_to(&mut p, &mut m, 1);
        assert_eq!((page(&p), p.settings_row()), (Some(Page::Picture), None));
        press(&mut p, &mut m, 0, ESCAPE);
        press(&mut p, &mut m, UP, 0);
        press(&mut p, &mut m, UP, 0);
        assert_eq!(p.settings_row(), Some(true));
        Level.set(&mut m, IS_PAUSED, 0);
        step(&mut p, &mut m, 0, 0);
        assert_eq!((p.settings_row(), p.settings), (None, Settings::Beside));
    }

    #[test]
    fn a_press_that_is_held_counts_once() {
        let (mut p, mut m) = opened(false);
        for _ in 0..40 {
            step(&mut p, &mut m, DOWN, 0);
        }
        assert_eq!(row::at(row::MAIN).value(&m), 1);
        // The cross that opens a page does not choose anything on it.
        step(&mut p, &mut m, 0, 0);
        for _ in 0..40 {
            step(&mut p, &mut m, CROSS, 0);
        }
        assert_eq!((page(&p), row::at(row::PICTURE_ROW).value(&m)), (Some(Page::Picture), 0));
    }

    #[test]
    fn the_page_of_the_stick_needs_one() {
        for (stick, expected) in [(false, Page::Controls), (true, Page::Stick)] {
            let (mut p, mut m) = opened(stick);
            go_to(&mut p, &mut m, 2);
            press(&mut p, &mut m, CROSS, 0);
            assert_eq!(page(&p), Some(expected));
        }
    }

    #[test]
    fn an_action_gets_another_key() {
        let (mut p, mut m) = opened(false);
        go_to(&mut p, &mut m, 2);
        go_to(&mut p, &mut m, 1);
        assert_eq!(page(&p), Some(Page::Keys));
        press(&mut p, &mut m, DOWN, 0);
        press(&mut p, &mut m, CROSS, 0);
        assert_eq!(p.page, Some((Page::Keys, Phase::KeyWanted)));
        press(&mut p, &mut m, UP, 0);
        assert_eq!(p.page, Some((Page::Keys, Phase::KeyWanted)), "a direction is no key");
        m.set_u8(0x9ca8c0 + 0x13, 0x80);
        press(&mut p, &mut m, 0, 0);
        assert_eq!((p.page, m.u8(0x9ca86f)), (Some((Page::Keys, Phase::Choosing)), 0x13));
    }

    #[test]
    fn yes_goes_where_the_level_says() {
        let (mut p, mut m) = opened(false);
        let t = Trigger(SCRIPT.0 + 0x100);
        t.set_does(&mut m, does::LEAVE_LEVEL);
        t.set_argument(&mut m, 3);
        THING.set_triggers_address(&mut m, t.0);
        go_to(&mut p, &mut m, 4);
        // As in the original the question stands on yes the first time, for the row does not know its two choices yet.
        assert_eq!(row::at(19).value(&m), 0);
        press(&mut p, &mut m, 0, ESCAPE);
        press(&mut p, &mut m, CROSS, 0);
        assert_eq!(row::at(19).value(&m), 1, "from then on it stands on no");
        press(&mut p, &mut m, LEFT, 0);
        press(&mut p, &mut m, CROSS, 0);
        let level = game(&m) + saved::LEVEL;
        assert_eq!((m.u32(level), m.u16(fixed::LEAVE), Level.get(&m, OPEN)), (3, 1, 0));
    }

    #[test]
    fn a_thing_of_the_pause_is_known_by_its_first_trigger() {
        let mut m = memory();
        let t = Trigger(SCRIPT.0 + 0x100);
        THING.set_triggers_address(&mut m, t.0);
        THING.set_kind(&mut m, 0x0e);
        for (condition, operand, variable, place) in [
            (1, 1, 12, Some(Place::Rows)),
            (1, 2, 42, Some(Place::Page(Page::Picture))),
            (37, 5, 42, Some(Place::Page(Page::Stick))),
            (1, 7, 42, None),
            (1, 2, 12, None),
            (3, 2, 42, None),
        ] {
            let s = t.script();
            s.set_condition(&mut m, condition);
            s.set_operand(&mut m, operand);
            s.set_variable(&mut m, variable);
            assert_eq!(Place::of(&m, THING), place);
        }
        THING.set_kind(&mut m, 3);
        assert_eq!(Place::of(&m, THING), None);
    }
}
