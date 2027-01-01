//! The title: the word that asks for a press of Start, the choice between a saved game and a new one, the page with the six places, the page
//! before a game begins, the four pictures of the controller, and the messages in between.
//!
//! Each page is an unseen place of the title's level that has its turn in every step. The pages keep nothing for themselves: all of it is in
//! the level's variables, for the scene behind them (Bugs, his books, the camera) looks at two of them, `PAGE` and `ANSWER`, and changes some
//! as well. The program that loads and saves uses others. So a page may write only what it wrote in the original, and in the same step.
use super::super::kinds::trigger::{thing_with, Trigger};
use super::super::object::Object;
use super::super::script::actions_level::{end_run, fade_to_white, leave};
use super::super::script::actions_text::{ask, choose_found_slot, show_slots};
use super::super::script::conditions_input::{escape_key, is_held, is_start_held};
use super::super::script::fields::{fixed, game, saved};
use super::super::script::variables::Store::{Level, Saved};
use super::super::sequence::change_state;
use super::super::{sounds, World};
use super::{button, Settings};
use crate::mem::Mem;

/// Variables of the title's level.
mod variable {
    /// not 0 = no pause here
    pub const NO_PAUSE: u16 = 0;
    pub const ESCAPED: u16 = 2;
    pub const GREETED: u16 = 3;
    /// 0 = no saved game was found
    pub const GAMES_FOUND: u16 = 4;
    /// what is asked of the program: see `asked`
    pub const ASKED: u16 = 10;
    /// 0 to 19, one more in every step
    pub const CLOCK: u16 = 11;
    /// 1 = a button counts only after it was let go
    pub const USED: u16 = 16;
    /// the page that is open, see `page`
    pub const PAGE: u16 = 27;
    /// the answer of the first page: 1 = a saved game, 2 = a new one. 0 = none yet
    pub const ANSWER: u16 = 28;
    /// what the questions with two answers stand on: 1 left, 2 right, 0 = the question is not open
    pub const CREATES_FILE: u16 = 29;
    pub const GOES_ON: u16 = 30;
    pub const PLAYS_WITHOUT: u16 = 31;
    pub const CLOSED_32: u16 = 32;
    pub const CREATES_NOW: u16 = 34;
    /// a message has two steps: 0 = it waits for the button, 1 = it goes on
    pub const MESSAGE_READ: u16 = 35;
    /// the first page: 1 a saved game, 2 a new one, 3 the end. 0 = it is closed
    pub const FIRST_CHOICE: u16 = 36;
    /// the page before the game: 1 begin, 2 back
    pub const BEGIN_CHOICE: u16 = 37;
    /// the pictures of the controller: which of the four, and 0 = the picture is being changed
    pub const PICTURE: u16 = 39;
    pub const PICTURE_IS_THERE: u16 = 40;
    /// bit 1: the controller was shown, bit 2: its page is closed for good
    pub const SEEN: u16 = 41;
    pub const OVERWRITE: u16 = 26;
}

/// Variables of the saved game.
mod kept {
    pub const BUTTONS: u16 = 17;
    pub const FIRST_LEVEL: u16 = 14;
    /// bit 1: the title runs, bit 2: Start was pressed
    pub const TITLE: u16 = 141;
    pub const NEW_GAME: u16 = 158;
    /// 1 to 6, the place of a saved game that is chosen; 0 = none
    pub const SLOT: u16 = 159;
    pub const NEW_GAME_2: u16 = 164;
}

/// Values of `variable::PAGE`. Most are about the memory card of the PlayStation: the PC's program answers so that few of them are ever seen.
mod page {
    /// 1 to 8 have a text and no answer of their own; this one says that the card is looked at
    pub const CARD: u8 = 1;
    pub const NO_CARD: u8 = 4;
    pub const CARD_FULL: u8 = 7;
    pub const FORMATTING: u8 = 10;
    pub const FORMATTED: u8 = 11;
    pub const FORMAT_FAILED: u8 = 12;
    pub const CREATING: u8 = 13;
    pub const FILES: u8 = 14;
    /// "without a file nothing can be saved"
    pub const WITHOUT_FILE: u8 = 15;
    pub const BEGIN: u8 = 16;
    pub const PICTURES: u8 = 18;
    pub const OVERWRITE: u8 = 19;
    pub const LOAD_FAILED: u8 = 20;
    pub const GREETING: u8 = 21;
    pub const NOT_FORMATTED: u8 = 22;
    pub const NOT_CREATED: u8 = 23;
}

/// Values of `variable::ASKED`.
mod asked {
    pub const LOOK_AT_CARD: u8 = 1;
    pub const FORMAT_CARD: u8 = 2;
    pub const CREATE_FILE: u8 = 3;
    pub const NEW: u8 = 4;
    pub const LOAD: u8 = 5;
}

/// The texts of the title, by their numbers in the level.
mod text {
    pub const NONE: i32 = 0;
    /// "Accept", in both colours
    pub const ACCEPT: (i32, i32) = (31, 32);
    pub const FIRST: (i32, [i32; 3]) = (140, [141, 142, 143]);
    pub const LOAD_TITLE: i32 = 141;
    pub const NEW_TITLE: i32 = 142;
    pub const BEGIN: (i32, i32) = (37, 38);
    pub const BACK: (i32, i32) = (41, 42);
    pub const PICTURES: [i32; 3] = [94, 95, 95];
    /// each picture of the controller: the first of its eleven texts, and its headline
    pub const PICTURE: [(i32, i32); 4] = [(96, 90), (107, 91), (118, 92), (129, 93)];
}

/// Which place of the title it is. The original has some of the messages twice, once for each of their two steps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Start,
    Clock,
    CreatesFile,
    Formatting,
    GoesOn,
    CreatesNow,
    Message { page: u8, read: bool },
    First,
    Files,
    Creating,
    Begin,
    WithoutFile,
    Overwrite,
    LoadFailed,
    Greeting,
    Failed { page: u8, text: i32 },
    Escape,
    Pictures,
    Picture(u8),
}

impl Place {
    /// A place of the menu is known by what its first trigger asks, and by the second one where two begin alike.
    pub fn of(m: &Mem, o: Object) -> Option<Place> {
        const LOADED: u32 = 0x4b3650;
        const TITLE: u16 = 0;
        if m.u16(LOADED) != TITLE {
            return None;
        }
        let first = Trigger::first(m, o)?;
        let asks = |t: Trigger| {
            let s = t.script();
            (s.condition(m), s.operand(m), s.variable(m) as u16)
        };
        /// "it is", "it is not", "one of these bits is set", "always"; the escape key
        const IS: u8 = 1;
        const IS_NOT: u8 = 37;
        const SOME_BIT: u8 = 30;
        const ALWAYS: u8 = 0;
        const ESCAPE: u8 = 96;
        const AT_MOST: u8 = 9;
        use variable::*;
        let second = || first.next(m).map(asks);
        Some(match asks(first) {
            (IS_NOT, 0, PAGE) => Place::Start,
            (ALWAYS, ..) if (first.script().action(m), first.script().target(m)) == (3, CLOCK) => Place::Clock,
            (IS, 0, CREATES_FILE) => Place::CreatesFile,
            (IS, 0, GOES_ON) => Place::GoesOn,
            (IS, 0, CREATES_NOW) => Place::CreatesNow,
            (IS, 0, FIRST_CHOICE) => Place::First,
            (IS, 0, OVERWRITE) => Place::Overwrite,
            (IS, 0, PAGE) if second()?.0 == ESCAPE => Place::Escape,
            (IS_NOT, page::PICTURES, PAGE) => match second()? {
                (SOME_BIT, 2, SEEN) => Place::Pictures,
                (IS, 0, PICTURE_IS_THERE) => match asks(first.next(m)?.next(m)?) {
                    (IS_NOT, n @ 0..=3, PICTURE) => Place::Picture(n),
                    _ => return None,
                },
                _ => return None,
            },
            (IS_NOT, page @ (page::CARD_FULL | page::FORMATTED | page::FORMAT_FAILED), PAGE) => match second()? {
                (IS_NOT, step @ 0..=1, MESSAGE_READ) => Place::Message { page, read: step == 1 },
                _ => return None,
            },
            (IS_NOT, page, PAGE) => match page {
                page::FORMATTING => Place::Formatting,
                page::CREATING => Place::Creating,
                page::FILES => Place::Files,
                page::WITHOUT_FILE => Place::WithoutFile,
                page::BEGIN => Place::Begin,
                page::LOAD_FAILED => Place::LoadFailed,
                // Another place waits for this page, too: it sends the book.
                page::GREETING if second()?.0 == AT_MOST => Place::Greeting,
                page::NOT_FORMATTED => Place::Failed { page, text: 44 },
                page::NOT_CREATED => Place::Failed { page, text: 45 },
                _ => return None,
            },
            _ => return None,
        })
    }
}

fn get(m: &Mem, variable: u16) -> u8 {
    Level.get(m, variable)
}

fn set(m: &mut Mem, variable: u16, value: u8) {
    Level.set(m, variable, value);
}

fn go_to(m: &mut Mem, page: u8) {
    set(m, variable::PAGE, page);
}

/// What is chosen changes its colour: ten steps of one, ten of the other.
fn is_bright(m: &Mem) -> bool {
    get(m, variable::CLOCK) > 10
}

/// The cross, once for each press.
fn is_pressed(m: &mut Mem) -> bool {
    if !is_held(m, button::CROSS) || get(m, variable::USED) == 1 {
        return false;
    }
    set(m, variable::USED, 1);
    true
}

fn note_let_go(m: &mut Mem, buttons: u8) {
    if !is_held(m, buttons) {
        set(m, variable::USED, 0);
    }
}

/// One step of a place of the title. True: the place goes, for good.
pub fn turn(w: &mut World, o: Object, place: Place, settings: &mut Settings) -> bool {
    let is_open = |w: &World, page: u8| get(w.m, variable::PAGE) == page;
    match place {
        Place::Start => return wait_for_start(w, o),
        Place::Clock => clock(w),
        Place::CreatesFile => {
            if let Some(answer) = question(w, variable::CREATES_FILE, None, (10, [11, 12]), false) {
                set(w.m, variable::ANSWER, answer);
                set(w.m, variable::CREATES_FILE, 0);
            }
        }
        Place::GoesOn => {
            if let Some(answer) = question(w, variable::GOES_ON, None, (13, [14, 15]), true) {
                set(w.m, variable::ANSWER, answer);
                set(w.m, variable::GOES_ON, 0);
            }
        }
        Place::CreatesNow => {
            if let Some(answer) = question(w, variable::CREATES_NOW, None, (24, [25, 26]), false) {
                set(w.m, variable::ANSWER, answer);
                set(w.m, variable::CREATES_NOW, 0);
            }
        }
        Place::First => first_page(w, o),
        Place::Escape => escape(w.m),
        Place::Overwrite if is_open(w, page::OVERWRITE) => overwrite(w),
        Place::Message { page, read } if is_open(w, page) && get(w.m, variable::MESSAGE_READ) == read as u8 => message(w, page, read),
        Place::Formatting if is_open(w, page::FORMATTING) => {
            const TEXT: i32 = 20;
            if get(w.m, variable::PLAYS_WITHOUT) == 1 {
                o.set_timer(w.m, 0);
                set(w.m, variable::PLAYS_WITHOUT, 0);
            }
            if stands_long_enough(w, o, TEXT) {
                set(w.m, variable::ASKED, asked::FORMAT_CARD);
                go_to(w.m, 0);
            }
        }
        Place::Creating if is_open(w, page::CREATING) => {
            const TEXT: i32 = 27;
            if get(w.m, variable::ANSWER) == 0 {
                o.set_timer(w.m, 0);
                set(w.m, variable::ANSWER, 1);
            }
            if stands_long_enough(w, o, TEXT) {
                set(w.m, variable::ASKED, asked::CREATE_FILE);
                go_to(w.m, 0);
                set(w.m, variable::ANSWER, 0);
            }
        }
        Place::Files if is_open(w, page::FILES) => files(w),
        Place::Begin if is_open(w, page::BEGIN) => begin(w, settings),
        Place::WithoutFile if is_open(w, page::WITHOUT_FILE) => without_file(w),
        Place::LoadFailed if is_open(w, page::LOAD_FAILED) => {
            const TEXT: i32 = 23;
            ask(w, TEXT);
            if is_accepted(w) {
                go_to(w.m, page::FILES);
                set(w.m, variable::FIRST_CHOICE, 1);
            }
        }
        Place::Greeting if is_open(w, page::GREETING) => return greeting(w),
        Place::Failed { page, text } if is_open(w, page) => {
            ask(w, text);
            if is_accepted(w) {
                set(w.m, variable::MESSAGE_READ, 0);
                set(w.m, variable::GOES_ON, 1);
                go_to(w.m, page::NO_CARD);
            }
        }
        Place::Pictures if is_open(w, page::PICTURES) => pictures(w),
        Place::Picture(n) if is_open(w, page::PICTURES) && get(w.m, variable::PICTURE_IS_THERE) != 0 && get(w.m, variable::PICTURE) == n => {
            let (first, headline) = text::PICTURE[n as usize];
            for number in (first..first + 11).chain([headline]) {
                ask(w, number);
            }
        }
        _ => {}
    }
    false
}

/// Nothing is open: a press of Start leads to the greeting, but not in the first six seconds and only while the word is to be seen.
fn wait_for_start(w: &mut World, o: Object) -> bool {
    const STARTS_TO_LISTEN: u16 = 190;
    const RUNS: u8 = 1;
    const START_PRESSED: u8 = 2;
    if get(w.m, variable::PAGE) != 0 {
        return false;
    }
    Saved.change(w.m, kept::TITLE, |v| v | RUNS);
    set(w.m, variable::NO_PAUSE, 1);
    if o.timer(w.m) < STARTS_TO_LISTEN {
        return false;
    }
    if get(w.m, variable::CLOCK) == 0 {
        ask(w, text::NONE);
    }
    if is_start_held(w.m) {
        Saved.change(w.m, kept::TITLE, |v| v | START_PRESSED);
    }
    if Saved.get(w.m, kept::TITLE) & START_PRESSED == 0 || !is_bright(w.m) {
        return false;
    }
    set(w.m, variable::USED, 1);
    go_to(w.m, page::GREETING);
    true
}

/// Counts for the two colours, and puts up what has only a text and no answer.
fn clock(w: &mut World) {
    const STEPS: u8 = 20;
    let now = get(w.m, variable::CLOCK).wrapping_add(1);
    set(w.m, variable::CLOCK, if now == STEPS { 0 } else { now });
    if let page @ 1..=8 = get(w.m, variable::PAGE) {
        ask(w, page as i32 + 1);
    }
}

/// A question with two answers side by side; none while `variable` is 0. `texts`: neither is bright, and one for each that is. Some of the
/// questions take no left or right as long as a button is held.
fn question(w: &mut World, variable: u16, above: Option<i32>, (plain, bright): (i32, [i32; 2]), waits: bool) -> Option<u8> {
    if above.is_none() && get(w.m, variable) == 0 {
        return None;
    }
    if !waits || get(w.m, variable::USED) == 0 {
        for (button, answer) in [(button::LEFT, 1), (button::RIGHT, 2)] {
            if is_held(w.m, button) {
                set(w.m, variable, answer);
            }
        }
    }
    note_let_go(w.m, button::CROSS);
    if let Some(above) = above {
        ask(w, above);
    }
    let answer = get(w.m, variable);
    show_choice(w, answer, plain, &bright);
    is_pressed(w.m).then_some(answer)
}

/// One text shows all choices: `plain`, or in the bright half of the time the one in which the chosen one is bright.
fn show_choice(w: &mut World, chosen: u8, plain: i32, bright: &[i32]) {
    if let Some(&number) = bright.get((chosen as usize).wrapping_sub(1)) {
        ask(w, if is_bright(w.m) { number } else { plain });
    }
}

fn show_accept(w: &mut World) {
    let (plain, bright) = text::ACCEPT;
    ask(w, if is_bright(w.m) { bright } else { plain });
}

/// The word "Accept" under a message, and whether it was pressed.
fn is_accepted(w: &mut World) -> bool {
    show_accept(w);
    note_let_go(w.m, button::CROSS);
    is_pressed(w.m)
}

/// A message that goes by itself after a moment.
fn stands_long_enough(w: &mut World, o: Object, text: i32) -> bool {
    /// steps
    const LONG_ENOUGH: u16 = 3;
    ask(w, text);
    o.timer(w.m) > LONG_ENOUGH
}

/// Something went wrong with the saved games. The press closes the message, and the next step says where it leads.
fn message(w: &mut World, page: u8, read: bool) {
    match page {
        page::FORMATTED => ask(w, 21),
        page::FORMAT_FAILED => ask(w, 22),
        _ => {}
    }
    if !read {
        let accepted = if page == page::CARD_FULL {
            show_accept(w);
            is_held(w.m, button::CROSS)
        } else {
            is_accepted(w)
        };
        if accepted {
            set(w.m, variable::MESSAGE_READ, 1);
        }
        return;
    }
    if page == page::FORMAT_FAILED {
        // The original looks at another variable than the clock here, one that is always 1: the word does not change its colour.
        let (plain, bright) = text::ACCEPT;
        ask(w, if get(w.m, variable::NO_PAUSE) > 10 { bright } else { plain });
    } else {
        show_accept(w);
    }
    if page == page::CARD_FULL && is_held(w.m, button::CROSS) {
        return;
    }
    set(w.m, variable::MESSAGE_READ, 0);
    if page == page::FORMATTED {
        set(w.m, variable::ASKED, asked::LOOK_AT_CARD);
        go_to(w.m, page::CARD);
    } else {
        set(w.m, variable::GOES_ON, 1);
        go_to(w.m, page::NO_CARD);
    }
}

/// A saved game, a new one, or the end.
fn first_page(w: &mut World, o: Object) {
    const LOAD: u8 = 1;
    const QUIT: u8 = 3;
    const NOTHING_TO_LOAD: i16 = 65;
    let choice = get(w.m, variable::FIRST_CHOICE);
    if choice == 0 {
        return;
    }
    let mut choice = choice;
    if get(w.m, variable::USED) == 0 {
        if is_held(w.m, button::LEFT) {
            choice = choice.wrapping_sub(1);
        }
        if is_held(w.m, button::RIGHT) {
            choice = choice.wrapping_add(1);
        }
        choice = match choice {
            0 => LOAD,
            4 => QUIT,
            n => n,
        };
        set(w.m, variable::FIRST_CHOICE, choice);
        if is_held(w.m, button::LEFT | button::RIGHT) {
            set(w.m, variable::USED, 1);
        }
    }
    note_let_go(w.m, button::LEFT | button::RIGHT | button::CROSS);
    let (plain, bright) = text::FIRST;
    show_choice(w, choice, plain, &bright);
    Saved.set(w.m, kept::SLOT, 0);
    show_slots(w, kept::SLOT);
    if !is_held(w.m, button::CROSS) {
        return;
    }
    if choice == QUIT {
        if quits_at_once(w.m, o) {
            set(w.m, variable::USED, 1);
        }
        end_run(w.m);
    }
    if !is_pressed(w.m) {
        return;
    }
    if get(w.m, variable::GAMES_FOUND) == 0 && choice == LOAD {
        return sounds::start(w, Some(o), NOTHING_TO_LOAD);
    }
    set(w.m, variable::ANSWER, choice);
    set(w.m, variable::FIRST_CHOICE, 0);
    set(w.m, variable::USED, 1);
    Saved.set(w.m, kept::SLOT, 1);
}

/// The Europe edition does nothing more once the end was chosen. The US one answers the page as well, while the program already ends.
fn quits_at_once(m: &Mem, o: Object) -> bool {
    const SETS: u8 = 18;
    std::iter::successors(Trigger::first(m, o), |t| t.next(m))
        .map(|t| t.script())
        .any(|s| (s.condition(m), s.operand(m), s.variable(m) as u16, s.action(m)) == (1, 3, variable::FIRST_CHOICE, SETS))
}

/// The six places, two columns of three: which one is loaded, or where the new game goes.
fn files(w: &mut World) {
    const LAST: u8 = 6;
    const COLUMN: u8 = 3;
    const LOAD: u8 = 1;
    const NEW: u8 = 2;
    let answer = get(w.m, variable::ANSWER);
    if answer == 0 {
        return;
    }
    if get(w.m, variable::USED) == 0 {
        let held = |button: u8| is_held(w.m, button) as u8;
        let slot = Saved.get(w.m, kept::SLOT);
        let slot = slot.wrapping_sub(held(button::UP)).max(1);
        let slot = slot.wrapping_add(held(button::DOWN)).min(LAST);
        // There is no way out of the columns to the side.
        let left = slot.wrapping_sub(COLUMN * held(button::LEFT));
        let slot = if (left as i8) < 1 { left.wrapping_add(COLUMN) } else { left };
        let right = slot + COLUMN * held(button::RIGHT);
        let slot = if right > LAST { right - COLUMN } else { right };
        Saved.set(w.m, kept::SLOT, slot);
        if is_held(w.m, button::DIRECTIONS) {
            set(w.m, variable::USED, 1);
        }
    }
    note_let_go(w.m, button::DIRECTIONS | button::CROSS);
    if answer == LOAD {
        choose_found_slot(w.m, kept::SLOT);
    }
    show_slots(w, kept::SLOT);
    match answer {
        LOAD => ask(w, text::LOAD_TITLE),
        NEW => ask(w, text::NEW_TITLE),
        _ => {}
    }
    if is_held(w.m, button::TRIANGLE) {
        set(w.m, variable::FIRST_CHOICE, answer);
        set(w.m, variable::ANSWER, 0);
        set(w.m, variable::USED, 1);
        return;
    }
    if is_pressed(w.m) {
        match answer {
            LOAD => set(w.m, variable::ASKED, asked::LOAD),
            NEW => set(w.m, variable::ASKED, asked::NEW),
            _ => {}
        }
    }
}

/// There is a game in this place already: write over it?
fn overwrite(w: &mut World) {
    const YES: u8 = 1;
    const NO: u8 = 2;
    const TEXTS: (i32, [i32; 2]) = (28, [29, 30]);
    const NEW: u8 = 2;
    if get(w.m, variable::OVERWRITE) == 0 {
        return;
    }
    if get(w.m, variable::USED) == 0 {
        for (button, answer) in [(button::LEFT, YES), (button::RIGHT, NO)] {
            if is_held(w.m, button) {
                set(w.m, variable::OVERWRITE, answer);
                set(w.m, variable::USED, 1);
            }
        }
    }
    note_let_go(w.m, button::LEFT | button::RIGHT | button::CROSS);
    show_slots(w, kept::SLOT);
    let answer = get(w.m, variable::OVERWRITE);
    show_choice(w, answer, TEXTS.0, &TEXTS.1);
    if !is_pressed(w.m) {
        return;
    }
    match answer {
        YES => set(w.m, variable::ASKED, asked::NEW),
        NO => {
            go_to(w.m, page::FILES);
            set(w.m, variable::ANSWER, NEW);
            set(w.m, variable::OVERWRITE, 0);
        }
        _ => {}
    }
}

/// Begin, or back.
fn begin(w: &mut World, settings: &mut Settings) {
    const BEGIN: u8 = 1;
    const BACK: u8 = 2;
    const THIRD: u8 = 3;
    const CONTROLLER_SHOWN: u8 = 1;
    if get(w.m, variable::SEEN) & CONTROLLER_SHOWN != 0 {
        return;
    }
    let has_settings = settings.row().is_some();
    if has_settings && get(w.m, variable::USED) == 0 {
        // Ours stands between the two, and the rows go round.
        let way = if is_held(w.m, button::UP) { 2 } else if is_held(w.m, button::DOWN) { 1 } else { 0 };
        if way != 0 {
            let row = if settings.row() == Some(true) { 1 } else if get(w.m, variable::BEGIN_CHOICE) == BACK { 2 } else { 0 };
            let next = (row + way) % 3;
            *settings = if next == 1 { Settings::StandsThere } else { Settings::Beside };
            if next != 1 {
                set(w.m, variable::BEGIN_CHOICE, if next == 0 { BEGIN } else { BACK });
            }
            set(w.m, variable::USED, 1);
        }
    } else if get(w.m, variable::USED) == 0 {
        let mut choice = get(w.m, variable::BEGIN_CHOICE);
        for (button, way) in [(button::UP, 0xff), (button::DOWN, 1)] {
            if is_held(w.m, button) {
                choice = choice.wrapping_add(way);
            }
        }
        // Down from the second line leads to a third one that is not there; the next press leads back. So the original does it.
        choice = match choice {
            0 => BEGIN,
            n if n > THIRD => BACK,
            n => n,
        };
        set(w.m, variable::BEGIN_CHOICE, choice);
        if is_held(w.m, button::UP | button::DOWN) {
            set(w.m, variable::USED, 1);
        }
    }
    note_let_go(w.m, button::UP | button::DOWN | button::CROSS);
    set(w.m, variable::GREETED, 0);
    let choice = get(w.m, variable::BEGIN_CHOICE);
    // Here the chosen one is bright in the first half.
    let on_settings = settings.row() == Some(true);
    let shown = if is_bright(w.m) || on_settings { None } else { Some(choice) };
    for (line, (plain, bright)) in [(BEGIN, text::BEGIN), (BACK, text::BACK)] {
        ask(w, if shown == Some(line) { bright } else { plain });
    }
    if !is_pressed(w.m) {
        return;
    }
    if on_settings {
        *settings = Settings::Chosen;
        return;
    }
    match choice {
        BEGIN => {
            Saved.set(w.m, kept::TITLE, 0);
            leave(w.m);
        }
        BACK => {
            const TITLE: u32 = 0;
            Saved.set(w.m, kept::TITLE, 0);
            let level = game(w.m) + saved::LEVEL;
            w.m.set_u32(level, TITLE);
            w.m.set_u16(fixed::LEAVE, 1);
        }
        _ => {}
    }
}

/// Without a file nothing can be saved: begin all the same, or look at the card again?
fn without_file(w: &mut World) {
    const TEXT: i32 = 36;
    const YES: u8 = 1;
    const NO: u8 = 2;
    const EVERYTHING: u8 = 255;
    const FIRST_LEVEL: u8 = 56;
    let Some(answer) = question(w, variable::PLAYS_WITHOUT, Some(TEXT), (13, [14, 15]), false) else { return };
    match answer {
        YES => {
            go_to(w.m, page::BEGIN);
            Saved.set(w.m, kept::NEW_GAME, EVERYTHING);
            Saved.set(w.m, kept::NEW_GAME_2, EVERYTHING);
            Saved.set(w.m, kept::FIRST_LEVEL, FIRST_LEVEL);
            set(w.m, variable::BEGIN_CHOICE, 1);
        }
        NO => {
            go_to(w.m, page::CARD);
            set(w.m, variable::ASKED, asked::LOOK_AT_CARD);
        }
        _ => {}
    }
    set(w.m, variable::PLAYS_WITHOUT, 0);
}

/// The first thing after Start. It looks for saved games as soon as the button is let go of for the first time; true: it was seen for good.
fn greeting(w: &mut World) -> bool {
    show_accept(w);
    if get(w.m, variable::USED) == 1 {
        set(w.m, variable::USED, 0);
        return false;
    }
    Saved.set(w.m, kept::NEW_GAME, 0);
    Saved.set(w.m, kept::NEW_GAME_2, 0);
    set(w.m, variable::USED, 1);
    go_to(w.m, page::CARD);
    let is_new = get(w.m, variable::GREETED) == 0;
    if is_new {
        set(w.m, variable::GREETED, 1);
    }
    is_new
}

/// Escape leads back to the first page from everywhere but the title's beginning.
fn escape(m: &mut Mem) {
    if get(m, variable::PAGE) == 0 {
        return;
    }
    if escape_key(m) {
        set(m, variable::ESCAPED, 1);
    }
    if get(m, variable::ESCAPED) != 1 {
        return;
    }
    set(m, variable::ESCAPED, 0);
    go_to(m, page::FILES);
    use variable::*;
    for closed in [ANSWER, CREATES_FILE, GOES_ON, CREATES_NOW, CLOSED_32, MESSAGE_READ] {
        set(m, closed, 0);
    }
    set(m, FIRST_CHOICE, 1);
}

/// The controller from four sides, with what each button does. Left and right turn the pages of a book.
fn pictures(w: &mut World) {
    const CLOSED: u8 = 2;
    const SHOWN: u8 = 1;
    const LAST: u8 = 3;
    const BOOK: u32 = 0x226;
    const TURNS_A_PAGE: u16 = 0xab;
    if get(w.m, variable::SEEN) & CLOSED != 0 {
        return;
    }
    for number in text::PICTURES {
        ask(w, number);
    }
    if get(w.m, variable::PICTURE_IS_THERE) == 0 {
        return;
    }
    if get(w.m, variable::USED) == 0 {
        let mut picture = get(w.m, variable::PICTURE) as i8;
        if is_held(w.m, button::LEFT) {
            picture = picture.wrapping_sub(1);
        }
        if picture < 0 {
            picture = LAST as i8;
        }
        if is_held(w.m, button::RIGHT) {
            picture = picture.wrapping_add(1);
        }
        if picture as u8 > LAST {
            picture = 0;
        }
        set(w.m, variable::PICTURE, picture as u8);
        if is_held(w.m, button::LEFT | button::RIGHT) {
            if let Some(book) = thing_with(w.m, BOOK) {
                change_state(w.m, book, TURNS_A_PAGE);
                set(w.m, variable::USED, 1);
            }
            set(w.m, variable::PICTURE_IS_THERE, 0);
        }
    }
    note_let_go(w.m, button::LEFT | button::RIGHT | button::CROSS);
    if get(w.m, variable::USED) != 0 || !is_held(w.m, button::CROSS) {
        return;
    }
    set(w.m, variable::USED, 1);
    let picture = get(w.m, variable::PICTURE);
    Saved.set(w.m, kept::BUTTONS, picture);
    go_to(w.m, page::BEGIN);
    set(w.m, variable::SEEN, get(w.m, variable::SEEN) | SHOWN);
    fade_to_white(w);
}

#[cfg(test)]
mod tests {
    use super::super::super::script::tests::{memory, Nothing, BLOCK, THING};
    use super::*;
    use crate::Sim;

    const UP: u16 = 0x1000;
    const DOWN: u16 = 0x4000;
    const CROSS: u16 = 0x40;

    fn before_the_game() -> Mem {
        let mut m = memory();
        go_to(&mut m, page::BEGIN);
        set(&mut m, variable::BEGIN_CHOICE, 1);
        m
    }

    /// A button for three steps and then none for three. (which row of the game's, is it on ours)
    fn press(m: &mut Mem, settings: &mut Settings, pad: u16) -> (u8, Option<bool>) {
        for held in [pad, pad, pad, 0, 0, 0] {
            m.set_u16(BLOCK + saved::PAD, held);
            turn(&mut World { m: &mut *m, sim: &Sim {}, out: &mut Nothing::default() }, THING, Place::Begin, settings);
        }
        (get(m, variable::BEGIN_CHOICE), settings.row())
    }

    #[test]
    fn settings_stand_between_the_two_rows() {
        let (mut m, mut s) = (before_the_game(), Settings::default());
        s.offer(true);
        assert_eq!(press(&mut m, &mut s, 0), (1, Some(false)));
        assert_eq!(press(&mut m, &mut s, DOWN), (1, Some(true)), "the game's row stays where it was");
        assert_eq!(press(&mut m, &mut s, DOWN), (2, Some(false)));
        assert_eq!(press(&mut m, &mut s, DOWN), (1, Some(false)), "round to the first");
        assert_eq!(press(&mut m, &mut s, UP), (2, Some(false)), "and back");
        assert_eq!(press(&mut m, &mut s, UP), (2, Some(true)));
        // chosen once for a press, and neither a game begins nor the page closes
        assert!(!s.take());
        press(&mut m, &mut s, CROSS);
        assert_eq!((s.take(), s.take(), s.row()), (true, false, Some(true)));
        assert_eq!((get(&m, variable::PAGE), m.u16(fixed::LEAVE)), (page::BEGIN, 0));
        assert_eq!(press(&mut m, &mut s, UP), (1, Some(false)));
    }

    /// Without it the page is the original's, with its third row that is not there.
    #[test]
    fn without_settings_the_rows_are_the_originals() {
        let (mut m, mut s) = (before_the_game(), Settings::default());
        let ways: Vec<u8> = [DOWN, DOWN, DOWN, UP, UP, UP].iter().map(|&b| press(&mut m, &mut s, b).0).collect();
        assert_eq!((ways, s), (vec![2, 3, 2, 1, 1, 1], Settings::NotOffered));
    }
}
