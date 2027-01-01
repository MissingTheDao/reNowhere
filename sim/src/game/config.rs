//! The two files next to the program: `config.pc` with the player's settings, and `bugs.ini`, which only tells whether the game runs for the
//! first time. The host decides where they lie; what is written goes to the player's own folder.
use super::sound::device::Space;
use super::World;

/// How files are opened.
mod open {
    pub const READ: u32 = 0x45f3b4;
    pub const READ_TEXT: u32 = 0x467700;
    /// to read and write, with everything in it
    pub const CHANGE: u32 = 0x467720;
    /// empties the file
    pub const WRITE: u32 = 0x4676b4;
}

/// A name in the program, with its end.
struct Name {
    at: u32,
    size: u32,
}

impl Name {
    /// The original opens a copy in its work space, and the comparison with the generated code wants the host's calls with the same addresses.
    fn open(&self, w: &mut World, space: &Space, offset: u32, how: u32) -> Option<u32> {
        let copy = space.at(offset);
        w.m.move_bytes(copy, self.at, self.size);
        Some(w.out.file_open(w.m, copy, how)).filter(|file| *file != 0)
    }
}

/// "..\bin\config.pc"
const SETTINGS_NAME: Name = Name { at: 0x4676b8, size: 17 };
/// "..\bin\bugs.ini"
const INI_NAME: Name = Name { at: 0x467704, size: 16 };

/// Not 0 = the game runs for the first time; then the makers' signs cannot be skipped.
pub const FIRST_TIME: u32 = 0x4b1a31;

/// Reads the player's settings. A file that is not there, that has another size or comes from another version is replaced by the usual settings.
pub fn read(w: &mut World) {
    const SETTINGS: u32 = 0x9ca820;
    const SIZE: u32 = 0x80;
    /// A second set, which the original's own window uses. It does not fill the screen.
    const SECOND: u32 = 0x9ca7a0;
    const FULLSCREEN: u32 = 0x18;
    const START: u32 = 0;
    const END: u32 = 2;

    let space = Space::new(w.m, 0x210);
    if let Some(file) = SETTINGS_NAME.open(w, &space, 0, open::READ) {
        w.out.file_seek(w.m, file, 0, END);
        let size = w.out.file_tell(w.m, file);
        w.out.file_seek(w.m, file, 0, START);
        let fits = size == SIZE;
        if fits {
            w.out.file_read(w.m, SETTINGS, SIZE, 1, file);
        }
        w.out.file_close(w.m, file);
        // If the read failed, what was there before counts.
        if fits && w.m.u32(SETTINGS) == VERSION {
            return;
        }
    }
    set_usual(w, SETTINGS);
    set_usual(w, SECOND);
    w.m.set_u32(SECOND + FULLSCREEN, 0);
    if let Some(file) = SETTINGS_NAME.open(w, &space, 0x104, open::WRITE) {
        w.out.file_write(w.m, SETTINGS, SIZE, 1, file);
        w.out.file_close(w.m, file);
    }
}

/// The version of the settings; it stands at their start.
const VERSION: u32 = 0x10;

/// Places in the settings.
mod setting {
    pub const RENDERER: u32 = 0x04;
    pub const LANGUAGE: u32 = 0x08;
    /// not 0: the card has OpenGL
    pub const CARD: u32 = 0x0c;
    pub const WIDTH: u32 = 0x10;
    pub const HEIGHT: u32 = 0x14;
    pub const FULLSCREEN: u32 = 0x18;
    pub const VIEW_DISTANCE: u32 = 0x1c;
    pub const EFFECTS: u32 = 0x30;
    pub const MUSIC: u32 = 0x34;
    pub const STICK_IS_USED: u32 = 0x38;
    pub const BUTTONS: u32 = 0x3c;
    pub const KEYS_AT: u32 = 0x46;
    /// how many bits each dot of the screen has
    pub const SCREEN_DEPTH: u32 = 0x56;
    /// a texture with an odd size is made larger, not smaller
    pub const LARGER: u32 = 0x57;
    /// The colours: what is added to the hue, and factors for strength and light.
    pub const TURN_HUE: u32 = 0x58;
    pub const STRENGTH: u32 = 0x60;
    pub const LIGHT: u32 = 0x68;
}

/// Writes the usual settings to an address: those of a player who starts for the first time. Language and renderer are asked from the computer.
fn set_usual(w: &mut World, to: u32) {
    const WITH_16_BITS: u32 = 1;
    const WITH_8_BITS: u32 = 0;
    const OPENGL: u32 = 2;
    const FAR: u32 = 2;
    /// As the keyboard numbers them: up, down, right, left, Q W E R, A S D F, Tab, Return, and Tab and Return once more for select and start.
    const KEYS: [u8; 16] = [0xc8, 0xd0, 0xcd, 0xcb, 0x10, 0x11, 0x12, 0x13, 0x1e, 0x1f, 0x20, 0x21, 0x0f, 0x1c, 0x0f, 0x1c];
    /// How fast the computer is, in megahertz.
    const SPEED: u32 = 0x4b1de4;
    const FAST: i32 = 300;

    let language = use_language_of_computer(w);
    let renderer = if w.out.gl_probe(w.m) != 0 {
        OPENGL
    } else if w.m.i32(SPEED) < FAST {
        WITH_8_BITS
    } else {
        WITH_16_BITS
    };
    let card = w.out.gl_probe(w.m);
    let m = &mut *w.m;
    use setting::*;
    for (at, v) in [(0, VERSION), (LANGUAGE, language), (RENDERER, renderer), (CARD, card), (WIDTH, 512), (HEIGHT, 384), (FULLSCREEN, 1), (VIEW_DISTANCE, FAR),
        (EFFECTS, 100), (MUSIC, 100), (STICK_IS_USED, 0)] {
        m.set_u32(to + at, v);
    }
    // Three of them nobody looks at.
    for (at, v) in [(0x20, 1.0), (0x28, 1.0), (TURN_HUE, 0.0), (STRENGTH, 1.0), (LIGHT, 1.0), (0x70, 1.0)] {
        m.set_f64(to + at, v);
    }
    for i in 0..10 {
        m.set_u8(to + BUTTONS + i, i as u8);
    }
    for (at, key) in (to + KEYS_AT..).zip(KEYS) {
        m.set_u8(at, key);
    }
    m.set_u8(to + SCREEN_DEPTH, 16);
    m.set_u8(to + LARGER, 1);
    m.set_u8(to + 0x78, 0);
}

/// Takes the computer's language if the game has it, else English, also for the program's own messages. Answers with its number.
fn use_language_of_computer(w: &mut World) -> u32 {
    /// Windows' numbers, in the order of the game: English is 0 and the rest.
    const LANGUAGES: [(u32, u32); 5] = [(0x0c, 1), (0x07, 2), (0x0a, 3), (0x10, 4), (0x13, 5)];
    /// The upper bits say in which country.
    const WITHOUT_COUNTRY: u32 = 0x3ff;
    const MESSAGES: u32 = 0x45f344;
    /// For each language six numbers of texts.
    const TABLES: u32 = 0x45f2b8;
    const TABLE_SIZE: u32 = 0x18;
    let computer = w.out.lang_id(w.m) & WITHOUT_COUNTRY;
    let language = LANGUAGES.iter().find(|(id, _)| *id == computer).map_or(0, |l| l.1);
    w.m.set_u32(MESSAGES, TABLES + TABLE_SIZE * language);
    language
}

/// Reads `bugs.ini`: a line `Language=` and a line `FirstTime=`. False: there is none.
///
/// Both numbers go to one place, and the language is not used: the settings have it. A fault of the original: if the second line is not there,
/// the language counts as `FirstTime`, so every start is the first in any language but English.
pub fn read_first_time(w: &mut World) -> bool {
    /// "Language" and "Language=%i"; "FirstTime" and "FirstTime=%i"
    const LINES: [(u32, u32); 2] = [(0x4676f4, 0x4676e8), (0x4676dc, 0x4676cc)];
    let space = Space::new(w.m, 0x160);
    let (number, line) = (space.at(0), space.at(4));
    let Some(file) = INI_NAME.open(w, &space, 0x54, open::READ_TEXT) else { return false };
    // Without any number the original takes what its work space held. In the port that has always been 0, and it only decides whether the makers'
    // signs can be skipped.
    for (word, form) in LINES {
        w.out.file_rewind(w.m, file);
        find_line(w, file, line, word);
        w.out.str_scanf(w.m, line, form, &[number]);
    }
    let first_time = w.m.u8(number);
    w.m.set_u8(FIRST_TIME, first_time);
    w.out.file_close(w.m, file);
    true
}

/// Reads lines to `line` up to one with this word. If there is none the last one stays there.
fn find_line(w: &mut World, file: u32, line: u32, word: u32) {
    const LONGEST: u32 = 0x50;
    /// a mark in the C library's record of an open file: its end was met
    const MARKS: u32 = 0xc;
    const AT_THE_END: u8 = 0x10;
    while w.m.u8(file + MARKS) & AT_THE_END == 0 && w.out.file_gets(w.m, line, LONGEST, file) != 0 {
        if w.out.str_str(w.m, line, word) != 0 {
            break;
        }
    }
}

/// Writes the digit behind `FirstTime=` anew, in the file as it is. The start calls it after `FIRST_TIME` went to 0, so the digit always is 0.
/// False: there is no such file.
pub fn write_first_time(w: &mut World) -> bool {
    /// "FirstTime="
    const WORD: u32 = 0x467714;
    const WORD_SIZE: u32 = 10;
    /// A longer file keeps the rest as it is.
    const LONGEST: u32 = 0x1000;
    let space = Space::new(w.m, 2 * LONGEST);
    let text = space.at(LONGEST);
    let Some(file) = INI_NAME.open(w, &space, 0, open::CHANGE) else { return false };
    w.out.file_rewind(w.m, file);
    let size = w.out.file_read(w.m, text, 1, LONGEST, file);
    if size != 0 {
        let at = w.out.str_str(w.m, text, WORD);
        if at != 0 {
            let digit = b'0' + (w.m.u8(FIRST_TIME) != 0) as u8;
            w.m.set_u8(at + WORD_SIZE, digit);
        }
        w.out.file_rewind(w.m, file);
        w.out.file_write(w.m, text, size, 1, file);
    }
    w.out.file_close(w.m, file);
    true
}
