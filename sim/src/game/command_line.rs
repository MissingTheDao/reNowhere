//! The words of the command line. The port writes one itself: `/OPENGL`, `/no_skip` and mostly `/B` with a level.
//!
//! Every word is searched for anywhere in the line, in capitals and in small letters, so one is also found inside of another or in the
//! program's path: `C:/bugs/bugs.exe` holds a `/b` and starts level 0.
use super::pacing;
use super::pads::recorder;
use super::textures::palette_tool;
use super::World;
use crate::mem::Mem;

/// Texts and settings the words set.
pub mod set {
    /// two digits: the level to begin with
    pub const LEVEL: u32 = 0x4b1a38;
    /// 0 = without the makers' signs
    pub const SHOW_SIGNS: u32 = 0x45f2a8;
    /// the file of the developers' recorder of buttons
    pub const RECORDING: u32 = 0x7c9360;
    /// in the settings file: the size of the picture, whether it fills the screen, and how it is drawn (see `renderer`)
    pub const WIDTH: u32 = 0x9ca830;
    pub const HEIGHT: u32 = 0x9ca834;
    pub const FULLSCREEN: u32 = 0x9ca838;
    pub const RENDERER: u32 = 0x9ca824;
    /// The name of the OpenGL to load. The port has its own.
    pub const OPENGL_FILE: u32 = 0x4673f0;
    /// The artists' palette tool: which level's colours it works out, or -1 = those of a file, -100 = a word for help. And that file.
    pub const PALETTE_OF: u32 = 0x4b1ce0;
    pub const PALETTE_FILE: u32 = 0x7c9120;
}

mod renderer {
    /// without a card, in 256 colours and in more
    pub const FEW_COLOURS: i32 = 0;
    pub const MANY_COLOURS: i32 = 1;
    pub const OPENGL: i32 = 2;
}

/// A word: where it lies in the program in its two spellings, the one asked for first in front.
type Word = [u32; 2];

const LEVEL: Word = [0x4676b0, 0x4676ac]; // /B
const PLAY: Word = [0x4676a8, 0x4676a4]; // /P:
const RECORD: Word = [0x4676a0, 0x46769c]; // /R:
const OPENGL_FILE: Word = [0x46756c, 0x467564]; // /DLL:
const PALETTE_OF_LEVEL: Word = [0x46755c, 0x467554]; // /PAL
const PALETTE_OF_FILE: Word = [0x46754c, 0x467544]; // /PAL:
const HELP: Word = [0x467538, 0x467538]; // /?
const EVERY_PICTURE: Word = [0x467668, 0x46765c]; // /no_skip

/// A number follows at once.
const NUMBERS: [(Word, u32); 2] = [
    ([0x467698, 0x467694], set::WIDTH), // /X
    ([0x467690, 0x46768c], set::HEIGHT), // /Y
];

/// Words that set a number. If there are several for one place the last in this list counts.
const SWITCHES: [(Word, u32, i32); 11] = [
    ([0x467654, 0x46764c], set::FULLSCREEN, 1), // /FULL
    ([0x467644, 0x46763c], set::FULLSCREEN, 0), // /WIN
    ([0x467634, 0x46762c], set::RENDERER, renderer::OPENGL), // /OGL
    ([0x467624, 0x46761c], set::RENDERER, renderer::OPENGL), // /OPENGL
    ([0x467614, 0x46760c], set::RENDERER, renderer::MANY_COLOURS), // /SOFT; it is found in all that follow
    ([0x467604, 0x4675fc], set::RENDERER, renderer::FEW_COLOURS), // /SOFT8
    ([0x4675f0, 0x4675e4], set::RENDERER, renderer::FEW_COLOURS), // /SOFTPAL
    ([0x4675d8, 0x4675cc], set::RENDERER, renderer::MANY_COLOURS), // /SOFTRGB
    ([0x4675c4, 0x4675bc], set::RENDERER, renderer::MANY_COLOURS), // /SOFT16
    ([0x4675b4, 0x4675ac], set::RENDERER, renderer::MANY_COLOURS), // /SOFT24
    ([0x4675a0, 0x467594], set::SHOW_SIGNS, 0), // /skip_intro
];
/// Two that nobody looks at in this version: /cons and /fntp.
const WITHOUT_EFFECT: [(Word, u32, i32); 2] = [([0x46758c, 0x467584], 0x4b18e8, 1), ([0x46757c, 0x467574], 0x4b1ce4, 1)];
const NEVER_WAIT: (Word, u32, i32) = ([0x467680, 0x467674], pacing::WAITS, 0); // /no_sync

/// Where a word begins in the line.
fn find(w: &mut World, line: u32, word: Word) -> Option<u32> {
    word.into_iter().map(|spelling| w.out.str_str(w.m, line, spelling)).find(|at| *at != 0)
}

fn turn_on(w: &mut World, line: u32, (word, at, value): (Word, u32, i32)) {
    if find(w, line, word).is_some() {
        w.m.set_i32(at, value);
    }
}

/// How long the text at `at` is up to the first of `ends`, but not less than `from`.
fn length(m: &Mem, at: u32, from: u32, ends: &[u8]) -> u32 {
    (from..).find(|&i| { let c = m.u8(at + i); c == 0 || ends.contains(&c) }).unwrap_or(from)
}

/// Copies the name behind a word. Nobody checks whether there is room for it.
fn take_name(w: &mut World, from: u32, ends: &[u8], to: u32) -> u32 {
    let length = length(w.m, from, 0, ends);
    w.out.str_ncpy(w.m, to, from, length);
    w.m.set_u8(to + length, 0);
    length
}

/// Reads the line of this start.
pub fn read(w: &mut World) {
    let line = w.out.command_line(w.m);
    w.m.set_u8(set::RECORDING, 0);
    if let Some(at) = find(w, line, LEVEL) {
        const DIGITS: u32 = 2;
        w.out.str_ncpy(w.m, set::LEVEL, at + 2, DIGITS);
        w.m.set_u8(set::LEVEL + DIGITS, 0);
    }
    // The length of the last name, see `take_palette`.
    let mut last_length = None;
    for (word, state) in [(PLAY, recorder::PLAYS), (RECORD, recorder::RECORDS)] {
        if let Some(at) = find(w, line, word) {
            last_length = Some(take_name(w, at + 3, b" ", set::RECORDING));
            w.m.set_u32(recorder::STATE, state);
        }
    }
    for (word, to) in NUMBERS {
        if let Some(at) = find(w, line, word) {
            let number = w.out.str_atoi(w.m, at + 2);
            w.m.set_u32(to, number);
        }
    }
    turn_on(w, line, NEVER_WAIT);
    let every_picture = find(w, line, EVERY_PICTURE).is_some();
    if every_picture {
        // Nobody looks at this one.
        w.m.set_i32(0x45f2a0, 0);
    }
    w.m.set_i32(pacing::EVERY_PICTURE, every_picture as i32);
    for switch in SWITCHES.into_iter().chain(WITHOUT_EFFECT) {
        turn_on(w, line, switch);
    }
    if let Some(at) = find(w, line, OPENGL_FILE) {
        last_length = Some(take_name(w, at + 5, b" /", set::OPENGL_FILE));
    }
    read_palette_words(w, line, last_length);
}

/// Words of the artists' tool, which works without OpenGL only. The port takes them out of its line (all but those of `palette_tool`), because the
/// tool is not in it.
fn read_palette_words(w: &mut World, line: u32, last_length: Option<u32>) {
    const FROM_FILE: i32 = -1;
    const SHOW_HELP: i32 = -100;
    if find(w, line, PALETTE_OF_LEVEL).is_some() {
        let level = w.out.str_atoi(w.m, set::LEVEL);
        w.m.set_u32(set::PALETTE_OF, level);
    }
    if let Some(at) = find(w, line, PALETTE_OF_FILE) {
        take_palette(w.m, at + 5, last_length);
        w.m.set_i32(set::PALETTE_OF, FROM_FILE);
    }
    if find(w, line, HELP).is_some() {
        w.m.set_i32(set::PALETTE_OF, SHOW_HELP);
    }
    palette_tool::read_words(w, line);
}

/// The palette's file lies in the folder of the levels. The whole rest of the line is put behind the folder, and then cut where the name ends.
///
/// A fault of the original: it does not search for the end from the start, but from as far on as the last name in the line was long.
fn take_palette(m: &mut Mem, from: u32, last_length: Option<u32>) {
    /// "..\bze\" with its end
    const FOLDER: u32 = 0x46753c;
    const FOLDER_SIZE: u32 = 8;
    if last_length.is_none() {
        // What stands there then was left by whoever ran before.
        super::named_difference("where the name of /PAL: ends is searched for from a place that depends on chance");
    }
    let rest = length(m, from, 0, b"") + 1;
    m.move_bytes(set::PALETTE_FILE, FOLDER, FOLDER_SIZE);
    m.move_bytes(set::PALETTE_FILE + FOLDER_SIZE - 1, from, rest);
    let from = last_length.unwrap_or(0);
    let whole = FOLDER_SIZE - 1 + rest - 1;
    let end = if from < whole { length(m, set::PALETTE_FILE, from, b" /") } else { from };
    m.set_u8(set::PALETTE_FILE + end, 0);
}
