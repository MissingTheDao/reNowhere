//! Saved games: a new one, loading, saving, and the list the title shows. The title's script asks for them with its variables.
use super::object::view;
use super::script::fields::{fixed, game};
use super::script::variables::{total, Store};
use super::World;
use crate::gen::Frame;
use crate::helpers::c_sprintf1;
use crate::mem::Mem;

view! {
    /// What is saved: the 320 bytes from 0x10000 on. Script variable n of the saved ones lies at 0x10040 + n.
    Progress {
        level, set_level: i32 at 0x10000;
        /// the sum of all bytes. It is written into the file, but nothing ever looks at it
        check, set_check: u32 at 0x10004;
        lives, set_lives: u8 at 0x10040;
        health, set_health: u8 at 0x10041;
        health_most, set_health_most: u8 at 0x10042;
        /// the clocks found; there are 124 of them
        clocks, set_clocks: u8 at 0x10045;
        next_level, set_next_level: u8 at 0x1004e;
        /// not 0 = a demo runs
        demo, set_demo: u8 at 0x1004f;
        language, set_language: u8 at 0x10050;
        button_layout, set_button_layout: u8 at 0x10051;
        /// height of the bars above and below a scene
        film_bars, set_film_bars: u8 at 0x10076;
        /// which of the saved games this is, from 1 on
        slot, set_slot: u8 at 0x100df;
    }
}

const START: u32 = 0x10000;
const SIZE: u32 = 0x140;
const VARIABLES: u32 = 0x10040;
const LIVES: u8 = 3;
const HEALTH: u8 = 6;
/// Where a new game begins.
const FIRST_LEVEL: u8 = 0x38;
/// The language of the settings.
const LANGUAGE: u32 = 0x9ca828;

impl Progress {
    pub fn of(m: &Mem) -> Progress {
        Progress(game(m))
    }

    /// What Bugs has at the start of a game.
    pub fn refill(self, m: &mut Mem) {
        self.set_health(m, HEALTH);
        self.set_lives(m, LIVES);
    }

    pub fn use_language_of_settings(self, m: &mut Mem) {
        let language = m.u8(LANGUAGE);
        self.set_language(m, language);
    }

    /// The bit of this saved game in the list.
    fn bit(self, m: &Mem) -> u32 {
        1u32.wrapping_shl((self.slot(m) as u32).wrapping_sub(1))
    }

    /// A new game.
    fn begin(self, m: &mut Mem) {
        self.empty(m);
        self.set_next_level(m, FIRST_LEVEL);
    }

    /// Nothing done yet. The stick's ranges are the ones of the PlayStation's pad.
    pub fn empty(self, m: &mut Mem) {
        /// lowest, highest and middle, first of x and then of y
        const STICK: u32 = 0x10016;
        for i in 0..0x100 {
            m.set_u8(self.0 + VARIABLES + i, 0);
        }
        self.refill(m);
        self.set_health_most(m, HEALTH);
        self.set_button_layout(m, 0);
        for (i, value) in [0, 0xff, 0x7f, 0, 0xff, 0x7f].into_iter().enumerate() {
            m.set_u16(self.0 + STICK + 2 * i as u32, value);
        }
    }
}

/// Variables of the title's script.
mod variable {
    /// 1 = the list of saved games is wanted, 2 = it is there
    pub const LIST: u16 = 3;
    /// one bit for each saved game
    pub const FOUND: u16 = 4;
    pub const RESULT: u16 = 8;
    pub const REQUEST: u16 = 10;
    pub const SCREEN: u16 = 27;
    pub const UNKNOWN: u16 = 28;
    /// the chosen row on the screen with the saved games, and on the one with start and back
    pub const ROW_OF_LIST: u16 = 36;
    pub const ROW: u16 = 37;
    /// the golden carrots of each saved game, two bytes, and then the clocks of each, one byte
    pub const CARROTS: u16 = 43;
    pub const CLOCKS: u16 = 59;
}

/// Values of `REQUEST`.
mod request {
    pub const NEW: u8 = 4;
    pub const LOAD: u8 = 5;
    pub const SAVE: u8 = 6;
}

/// Values of `RESULT`.
mod result {
    pub const SAVED: u8 = 10;
    pub const NOT_SAVED: u8 = 20;
}

/// Values of `SCREEN`.
mod screen {
    pub const LOAD_FAILED: u8 = 4;
    pub const SAVE_FAILED: u8 = 7;
    pub const LIST: u8 = 14;
    /// start or go back
    pub const START: u8 = 16;
}

/// The list: a few numbers of each saved game, in a file of its own.
mod list {
    pub const AT: u32 = 0x4b28e0;
    pub const SIZE: u32 = 0x168;
    pub const SLOTS: u8 = 6;
    /// The golden carrots and the clocks of a saved game, both in 16 bits.
    pub fn entry(slot: u8) -> u32 {
        AT + 8 + 0x2c * (slot as u32 - 1)
    }
}

/// Texts of the game: the names of the files and how they are opened. All lie next to the program, as in the original; the host decides
/// where that is.
mod text {
    /// "..\bin\Savegame%d.dat"
    pub const GAME_NAME: u32 = 0x45f3b8;
    /// "..\bin\Savedata.dat"
    pub const LIST_NAME: u32 = 0x45f3d0;
    pub const READ: u32 = 0x45f3b4;
    /// empties the file
    pub const WRITE: u32 = 0x45f3e4;
    pub const APPEND: u32 = 0x45f3e8;
}

/// Room for a file's name; files are read behind it. The host reads and writes the game's memory only, and the comparison with the
/// generated code wants its calls with the same addresses, so the sizes here are those of the original's work space, rounded up to 16.
const NAME: u32 = 0x20;

fn set(m: &mut Mem, variable: u16, value: u8) {
    Store::Level.set(m, variable, value);
}

/// Does what the title's script asked for in this step. In the levels no one asks.
pub fn step(w: &mut World) {
    let space = Frame::new(NAME + SIZE);
    let request = Store::Level.get(w.m, variable::REQUEST);
    match request {
        request::NEW => begin(w.m),
        request::LOAD => load(w, space.0),
        request::SAVE => {
            let result = if save(w) { result::SAVED } else { result::NOT_SAVED };
            set(w.m, variable::RESULT, result);
        }
        _ => {}
    }
    if request != 0 {
        set(w.m, variable::REQUEST, 0);
    }
    if Store::Level.get(w.m, variable::LIST) == 1 {
        if Progress::of(w.m).level(w.m) == 0 {
            read_list(w);
        }
        set(w.m, variable::SCREEN, screen::LIST);
        set(w.m, variable::ROW_OF_LIST, 1);
        set(w.m, variable::LIST, 2);
    }
    Progress::of(w.m).use_language_of_settings(w.m);
}

/// On to the screen with start and back.
fn show_start(m: &mut Mem) {
    set(m, variable::UNKNOWN, 0);
    set(m, variable::ROW, 1);
    set(m, variable::SCREEN, screen::START);
}

fn begin(m: &mut Mem) {
    show_start(m);
    let progress = Progress::of(m);
    let slot = progress.slot(m);
    progress.begin(m);
    progress.set_slot(m, slot);
}

/// Loads the chosen game if the list has it. If its file cannot be read a new game begins, and this one does not know its slot.
fn load(w: &mut World, space: u32) {
    let progress = Progress::of(w.m);
    if w.m.u32(fixed::SAVES) & progress.bit(w.m) == 0 {
        return;
    }
    show_start(w.m);
    let (name, buffer) = (space, space + NAME);
    write_name(w.m, name, progress);
    let file = w.out.file_open(w.m, name, text::READ);
    let is_read = file != 0 && read_and_close(w, file, buffer, SIZE);
    if is_read {
        w.m.move_bytes(progress.0 + START, buffer, SIZE);
    } else {
        set(w.m, variable::SCREEN, screen::LOAD_FAILED);
    }
    progress.set_film_bars(w.m, 0);
    if is_read {
        let level = progress.level(w.m);
        progress.set_next_level(w.m, if level == 0 { FIRST_LEVEL } else { level as u8 });
    } else {
        progress.begin(w.m);
    }
}

/// Saves the game and brings the list up to date. False: one of the files could not be written.
pub fn save(w: &mut World) -> bool {
    let progress = Progress::of(w.m);
    let saved_bytes = progress.0 + START;
    let check = sum(w.m, saved_bytes, SIZE as i32);
    progress.set_check(w.m, check as u32);

    let space = Frame::new(NAME);
    write_name(w.m, space.0, progress);
    let file = w.out.file_open(w.m, space.0, text::WRITE);
    let mut is_written = file != 0 && write_and_close(w, file, saved_bytes, SIZE);
    if is_written {
        let file = w.out.file_open(w.m, text::LIST_NAME, text::WRITE);
        if file != 0 {
            note_in_list(w.m, progress);
            is_written = write_and_close(w, file, list::AT, list::SIZE);
        }
    }
    if is_written {
        // A fault of the original: this turns the bit just set around again, so the game is gone from the list until the title reads
        // the file. If the list could not be opened, which counts as saved, the bit changes to the opposite of what it was.
        let bits = w.m.u32(fixed::SAVES) ^ progress.bit(w.m);
        w.m.set_u32(fixed::SAVES, bits);
    } else {
        set(w.m, variable::SCREEN, screen::SAVE_FAILED);
    }
    is_written
}

fn note_in_list(m: &mut Mem, progress: Progress) {
    let bits = m.u32(fixed::SAVES) | progress.bit(m);
    m.set_u32(fixed::SAVES, bits);
    let slot = progress.slot(m);
    if (1..=list::SLOTS).contains(&slot) {
        let (carrots, clocks) = (total(m), progress.clocks(m));
        m.set_u16(list::entry(slot), carrots);
        m.set_u16(list::entry(slot) + 2, clocks as u16);
    }
}

/// Reads the list and, at the title, gives its numbers to the script. If there is no such file an empty one is made. False: nothing read.
pub fn read_list(w: &mut World) -> bool {
    let space = Frame::new((list::SIZE + 15) / 16 * 16);
    let file = w.out.file_open(w.m, text::LIST_NAME, text::READ);
    let is_read = file != 0 && read_and_close(w, file, space.0, list::SIZE);
    if file == 0 {
        for i in 0..list::SIZE {
            w.m.set_u8(space.0 + i, 0);
        }
        let file = w.out.file_open(w.m, text::LIST_NAME, text::APPEND);
        if file != 0 {
            write_and_close(w, file, space.0, list::SIZE);
        }
    }

    let m = &mut *w.m;
    let progress = Progress::of(m);
    if is_read {
        m.move_bytes(list::AT, space.0, list::SIZE);
        let found = m.u32(fixed::SAVES) as u8;
        set(m, variable::FOUND, found);
        if progress.level(m) == 0 {
            show_list(m);
        }
    }
    progress.use_language_of_settings(m);
    is_read
}

fn show_list(m: &mut Mem) {
    for slot in 1..=list::SLOTS {
        let [low, high] = m.u16(list::entry(slot)).to_le_bytes();
        let clocks = m.u8(list::entry(slot) + 2);
        let i = slot as u16 - 1;
        set(m, variable::CARROTS + 2 * i, low);
        set(m, variable::CARROTS + 2 * i + 1, high);
        set(m, variable::CLOCKS + i, clocks);
    }
}

fn write_name(m: &mut Mem, at: u32, progress: Progress) {
    let slot = progress.slot(m);
    c_sprintf1(m, at, text::GAME_NAME, slot as i32);
}

fn read_and_close(w: &mut World, file: u32, to: u32, size: u32) -> bool {
    let count = w.out.file_read(w.m, to, size, 1, file);
    w.out.file_close(w.m, file);
    count != 0
}

fn write_and_close(w: &mut World, file: u32, from: u32, size: u32) -> bool {
    w.out.file_rewind(w.m, file);
    let count = w.out.file_write(w.m, from, size, 1, file);
    w.out.file_close(w.m, file);
    count != 0
}

/// The sum of bytes from -128 to 127.
pub fn sum(m: &Mem, from: u32, count: i32) -> i32 {
    (0..count.max(0) as u32).map(|i| m.u8(from.wrapping_add(i)) as i8 as i32).fold(0, i32::wrapping_add)
}

#[cfg(test)]
mod tests {
    use super::super::script::tests::{memory, Nothing};
    use super::*;
    use crate::Sim;

    fn ask(m: &mut Mem, request: u8) {
        set(m, variable::REQUEST, request);
        step(&mut World { m, sim: &Sim {}, out: &mut Nothing::default() });
        assert_eq!(Store::Level.get(m, variable::REQUEST), 0);
    }

    #[test]
    fn a_new_game_keeps_its_slot() {
        let mut m = memory();
        let progress = Progress::of(&m);
        progress.set_slot(&mut m, 3);
        progress.set_lives(&mut m, 9);
        ask(&mut m, request::NEW);
        assert_eq!((progress.slot(&m), progress.lives(&m), progress.next_level(&m)), (3, LIVES, FIRST_LEVEL));
        assert_eq!(Store::Level.get(&m, variable::SCREEN), screen::START);
    }

    #[test]
    fn without_files_nothing_is_saved_or_loaded() {
        let mut m = memory();
        let progress = Progress::of(&m);
        progress.set_slot(&mut m, 3);
        ask(&mut m, request::SAVE);
        assert_eq!(Store::Level.get(&m, variable::RESULT), result::NOT_SAVED);
        assert_eq!(Store::Level.get(&m, variable::SCREEN), screen::SAVE_FAILED);
        m.set_u32(fixed::SAVES, 1 << 2);
        ask(&mut m, request::LOAD);
        assert_eq!(Store::Level.get(&m, variable::SCREEN), screen::LOAD_FAILED);
        assert_eq!((progress.slot(&m), progress.lives(&m)), (0, LIVES));
    }
}
