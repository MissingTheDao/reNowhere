//! Everything that sounds: the effects of things, the music of the rooms, and speech. `system` starts it all, `bank` holds what a level can
//! sound like, `effects` takes the wishes of things, and `voices` fulfils them once a step. Music and speech come from files while they are
//! heard: `streams` fills their buffers, `decoding` unpacks them. `sleeping` is for loops too far away to be heard, one of the player's sound fixes. `device` is the only file that speaks with the sound device.
//!
//! Every call to the device counts, with its order and its numbers: recordings of the original are compared by them.
pub mod bank;
pub mod decoding;
pub mod device;
pub mod effects;
pub mod music;
pub mod samples;
pub mod sleeping;
pub mod speech;
pub mod streams;
pub mod system;
pub mod voices;

use crate::mem::Mem;

/// Volume of the music as the player set it, 0 to 100. Below `music::HEARD_FROM` neither music nor speech is played at all.
const MUSIC_VOLUME: u32 = 0x9ca854;
const EFFECTS_VOLUME: u32 = 0x9ca850;

/// The game counts loudness in 128 steps. They are spread over 30 decibels (the device wants hundredths), for left and right, too.
fn hundredths(steps: i32) -> i32 {
    steps * 3000 >> 7
}

/// How loud a part of one is in hundredths of a decibel, as the device wants it. Nothing is as soft as it can be.
fn decibels(part: f64) -> i32 {
    const SILENCE: i32 = -10_000;
    if part <= 0.0 { SILENCE } else { ((2000.0 * part.log10()).round() as i32).clamp(SILENCE, 0) }
}

/// The level that is played, as its place in the list of levels.
fn level(m: &Mem) -> i32 {
    super::saves::Progress::of(m).level(m)
}

const LEVEL_OF_MERLIN: i32 = 51;

fn clear(m: &mut Mem, at: u32, size: u32) {
    for i in 0..size {
        m.set_u8(at + i, 0);
    }
}
