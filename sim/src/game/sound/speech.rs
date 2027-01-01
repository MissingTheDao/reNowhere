//! Speech: a file for each language, all pieces one behind the other. The music stops, the piece is heard, then the music comes back. Without
//! sound the time passes all the same, because scenes wait for the end.
use super::super::script::fields::fixed;
use super::super::World;
use super::device::{device, files, Space};
use super::streams::{self, MUSIC, SPEECH};
use super::music;
use crate::mem::Mem;

/// The number of the open file.
const FILE: u32 = 0x4abf98;
/// Which piece is to be heard; the first is number 2.
const PIECE: u32 = 0x4b322e;
const FIRST_PIECE: u8 = 2;
/// 0 = the piece is not heard, only its time passes.
const IS_HEARD: u32 = 0x4abf9c;
const BEGAN_AT: u32 = 0x4b1c68;
/// Milliseconds the piece takes.
const TAKES: u32 = 0x4b1c60;

/// `fixed::SPEECH`, how speech and music stand to each other. Scripts set `MUSIC_STOPS`, and `SILENCE` for a scene without either.
mod state {
    pub const MUSIC_PLAYS: u8 = 0;
    pub const BEGINS: u8 = 2;
    pub const RUNS: u8 = 4;
    pub const MUSIC_STOPS: u8 = 8;
}

/// Which language is spoken. The program answers that: the player can choose English speech with texts in another language.
pub type Language = fn(&Mem) -> u32;

/// The player's PlayStation speech takes the place of the original's stream if it is on. Then these answer, else the stream is asked.
mod piece {
    use super::*;

    pub fn stop(w: &mut World) {
        if !w.out.speech_stop(w.m, SPEECH.0) {
            streams::stop(w, SPEECH);
        }
    }

    /// From where the file stands now.
    pub fn begin(w: &mut World, length: u32, file: u32) -> bool {
        match w.out.speech_open(w.m, SPEECH.0, length as i32, file) {
            Some(error) => error == 0,
            None => streams::begin(w, SPEECH, length, file, false),
        }
    }

    pub fn play(w: &mut World) {
        if !w.out.speech_play(w.m, SPEECH.0) {
            streams::play(w, SPEECH);
        }
    }

    /// Keeps it going for one more step. True: it is over.
    pub fn go_on(w: &mut World) -> bool {
        if w.out.speech_fill(w.m, SPEECH.0).is_none() {
            streams::fill(w, SPEECH, None, None);
        }
        match w.out.speech_done(w.m, SPEECH.0) {
            Some(done) => done != 0,
            None => streams::is_over(w, SPEECH),
        }
    }

    /// Frames of a piece that is not heard.
    pub fn length(w: &mut World, language: u32, number: u8) -> u32 {
        w.out.speech_len(w.m, language, number as u32).unwrap_or_else(|| listed_length(w.m, language, number))
    }
}

/// The exe has the length of every piece, 64 for each language.
fn listed_length(m: &Mem, language: u32, number: u8) -> u32 {
    const LENGTHS: u32 = 0x45c338;
    m.u32(LENGTHS + 4 * (64 * language + number as u32))
}

/// Opens the file of the language and gives speech its buffer. For the level loader.
pub fn open(w: &mut World, language: Language) {
    /// "Speech%02d", and the file for a language that does not exist
    const NAME: u32 = 0x4abfcc;
    const NAME_OF_FIRST: u32 = 0x4abfb4;
    const LANGUAGES: u32 = 6;
    const SIZES: u32 = 0x45c950;
    let space = Space::new(w.m, 0x20);
    if device(w.m).is_none() {
        return;
    }
    files::close(w, FILE);
    let language = language(w.m);
    let name = space.at(0);
    if language < LANGUAGES {
        w.out.fmt_sprintf(w.m, name, NAME, &[language]);
    } else {
        w.out.fmt_sprintf(w.m, name, NAME_OF_FIRST, &[]);
    }
    let file = files::open(w, name);
    w.m.set_u32(FILE, file);
    streams::open(w, SPEECH, SIZES);
}

/// Ends the piece that is heard.
pub fn stop(w: &mut World) {
    streams::stop(w, SPEECH);
}

/// Once a step: brings speech and music on to what comes next.
pub fn step(w: &mut World, language: Language) {
    music::find_lost_track(w);
    let space = Space::new(w.m, 0x10);
    let is_heard = device(w.m).is_some() && music::is_heard(w.m);
    let next = match w.m.u8(fixed::SPEECH) {
        state::MUSIC_PLAYS => {
            if is_heard {
                piece::stop(w);
                music::restart(w);
            }
            return;
        }
        state::MUSIC_STOPS => {
            if is_heard && MUSIC.buffer(w.m).is_some() {
                streams::pause(w, MUSIC);
            }
            state::BEGINS
        }
        state::BEGINS => {
            if is_heard && begin(w, language) {
                piece::play(w);
            } else {
                only_let_time_pass(w, language);
            }
            state::RUNS
        }
        state::RUNS => {
            // A fault of the original: `IS_HEARD` never comes back. After one piece without sound, because the volume was low, the time of that one
            // counts for all later pieces: they are cut off after one step, until the program is started again.
            let is_over = if is_heard && w.m.u32(IS_HEARD) != 0 { piece::go_on(w) } else { time_is_over(w, &space) };
            if !is_over {
                return;
            }
            state::MUSIC_PLAYS
        }
        _ => return,
    };
    w.m.set_u8(fixed::SPEECH, next);
}

/// Finds the piece in the file and fills the buffer. False: that did not work.
fn begin(w: &mut World, language: Language) -> bool {
    let number = w.m.u8(PIECE);
    piece::stop(w);
    let file = w.m.u32(FILE);
    if file == files::NONE {
        return false;
    }
    let language = language(w.m);
    let before = (FIRST_PIECE..number).fold(0u32, |sum, n| sum.wrapping_add(listed_length(w.m, language, n)));
    if w.out.fd_seek(w.m, file, before, files::from::START) != before {
        return false;
    }
    let length = listed_length(w.m, language, number).wrapping_mul(streams::file_align(w.m));
    piece::begin(w, length, file)
}

fn only_let_time_pass(w: &mut World, language: Language) {
    w.m.set_u32(IS_HEARD, 0);
    w.out.qpc_at(w.m, BEGAN_AT);
    let number = w.m.u8(PIECE);
    let time = if number < FIRST_PIECE {
        0
    } else {
        let language = language(w.m);
        let frames = piece::length(w, language, number);
        (frames as u64 * 1000 / streams::file_bytes_a_second(w.m) as u64) as u32
    };
    w.m.set_u32(TAKES, time);
}

fn time_is_over(w: &mut World, space: &Space) -> bool {
    const MILLISECONDS_PER_TICK: u32 = 0x7c95c0;
    let now = space.at(0);
    w.out.qpc_at(w.m, now);
    let passed = w.m.u64(now).wrapping_sub(w.m.u64(BEGAN_AT)) as i64;
    let passed = (passed as f64 * w.m.f32(MILLISECONDS_PER_TICK) as f64) as i64;
    passed >= w.m.u32(TAKES) as i64
}
