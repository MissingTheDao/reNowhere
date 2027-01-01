//! What a level can sound like: the sounds its things ask for by number, the tones these are played with, and the samples of the tones.
use super::super::object::view;
use super::super::script::fields::fixed;
use super::super::World;
use super::device::{device, Buffer};
use super::{clear, system};
use crate::mem::Mem;

view! {
    /// How a sound of the level is played.
    Sound {
        number, set_number: u16 at 0;
        bank, set_bank: u8 at 2;
        tone_in_bank, set_tone_in_bank: u8 at 3;
        /// see `mark`
        marks, set_marks: u16 at 4;
        /// 0 to 127
        volume, set_volume: u8 at 6;
        /// how often of 256 times it is left out
        left_out, set_left_out: u8 at 7;
    }
}

/// Bits of `Sound::marks`.
pub mod mark {
    /// as loud as `volume` says wherever it is
    pub const EVERYWHERE: u16 = 2;
    /// ends when its thing is taken out of the level
    pub const ENDS_WITH_THING: u16 = 0x10;
    /// if it repeats it gets louder and softer with the distance, as long as it runs
    pub const FOLLOWS: u16 = 0x20;
    /// the dice decide whether it is heard
    pub const BY_CHANCE: u16 = 0x80;
    /// comes from the second part of its thing
    pub const FROM_SECOND_PART: u16 = 0x100;
    /// `volume` is added to what the distance leaves
    pub const LOUDER: u16 = 0x200;
    /// the level asks for it again and again, so it need not wait for Bugs. The original does not know this mark
    pub const ASKED_AGAIN: u16 = 0x800;
    /// its tone is in the level's own banks, not in those of the whole game
    pub const OWN_BANKS: u16 = 0x400;
}

const SOUNDS: u32 = 0x4b24c0;
const SOUND_COUNT: u32 = 0x4b2a48;
const MOST_SOUNDS: i16 = 128;

impl Sound {
    pub const SIZE: u32 = 8;

    /// The sounds of the level.
    pub fn all(m: &Mem) -> impl Iterator<Item = Sound> {
        (0..m.u16(SOUND_COUNT) as u32).map(Sound::at)
    }

    fn at(i: u32) -> Sound {
        Sound(SOUNDS + Sound::SIZE * i)
    }

    /// The place behind the last one.
    pub fn end(m: &Mem) -> Sound {
        Sound::at(m.u16(SOUND_COUNT) as u32)
    }

    /// Scripts ask with a number that has a sign, so one from 0x8000 on is never found.
    pub fn is(self, m: &Mem, number: i16) -> bool {
        self.number(m) as i32 == number as i32
    }
}

/// Before a level is read. A fault of the original: only the first 24 sounds are emptied. The others stay from the level before, but the count
/// keeps them out of sight (all but one, see `effects::begin`).
pub fn forget_sounds(m: &mut Mem) {
    const EMPTIED: u32 = 24;
    clear(m, SOUNDS, EMPTIED * Sound::SIZE);
    m.set_u32(system::SAMPLES_OF_GAME, 1);
    m.set_u16(SOUND_COUNT, 0);
}

/// One sound of the level's file. With too many of them the program ends.
pub fn add_sound(m: &mut Mem, from: u32) {
    let count = m.i16(SOUND_COUNT);
    if count == MOST_SOUNDS {
        m.set_u32(fixed::RUNNING, 0);
        return;
    }
    m.set_i16(SOUND_COUNT, count + 1);
    m.move_bytes(Sound::at(count as u32).0, from, Sound::SIZE);
}

view! {
    /// A sample and how it is played, 16 to a bank.
    Tone {
        sample, set_sample: u16 at 0;
        volume, set_volume: u8 at 4;
        /// the key it is played with, 60 = as it was recorded
        key, set_key: u8 at 6;
    }
}

/// Banks of the whole game and of the level: the number of banks, then the tones.
#[derive(Clone, Copy)]
pub enum Banks {
    Game = 0x54afc0,
    Level = 0x54f1e0,
}

const BANK_SIZE: u32 = 0x80;

impl Banks {
    pub fn are_there(self, m: &Mem) -> bool {
        m.i32(self as u32) > 0
    }

    /// Takes them from the level's file.
    pub fn load(self, m: &mut Mem, from: u32) {
        const ROOM: u32 = 0x4004;
        if device(m).is_none() {
            return;
        }
        let count = m.u32(from);
        clear(m, self as u32, ROOM);
        m.move_bytes(self as u32, from, 4 + BANK_SIZE * count);
    }
}

impl Tone {
    const SIZE: u32 = 8;

    /// The tone of a sound, and the number of its sample.
    pub fn of(m: &Mem, sound: Sound) -> (Tone, u16) {
        /// how many samples come before those of the level
        const SAMPLES_BEFORE: u32 = 0x4b1c80;
        let is_own = sound.marks(m) & mark::OWN_BANKS != 0;
        let banks = if is_own { Banks::Level } else { Banks::Game };
        let number = sound.bank(m) as u32 * 16 + sound.tone_in_bank(m) as u32;
        let tone = Tone(banks as u32 + 4 + number * Tone::SIZE);
        let before = if is_own { m.u16(SAMPLES_BEFORE) } else { 0 };
        (tone, tone.sample(m).wrapping_add(before))
    }
}

view! {
    /// Ten buffers with the same samples, so that a sound can be heard several times at once. One that repeats has five pairs: its beginning, which
    /// is heard once, and the rest, which goes round.
    Sample {
        /// how long the beginning is, in bytes
        beginning, set_beginning: u32 at 0x28;
        /// where the part that repeats ends
        end, set_end: u32 at 0x2c;
        rate, set_rate: u32 at 0x30;
        repeats, set_repeats: u32 at 0x34;
    }
}

const SAMPLES: u32 = 0x54efe0;
const SAMPLE_COUNT: u32 = 0x4b1c7c;
pub const MOST_SAMPLES: u16 = 128;

impl Sample {
    pub const BUFFERS: u32 = 10;

    /// They are numbered from 1.
    pub fn numbered(m: &Mem, number: u32) -> Option<Sample> {
        Some(Sample(m.u32(SAMPLES + 4 * number))).filter(|s| s.0 != 0)
    }

    pub fn count(m: &Mem) -> i32 {
        m.i32(SAMPLE_COUNT)
    }

    pub fn buffer(self, m: &Mem, i: u32) -> Buffer {
        Buffer(m.u32(self.0 + 4 * i))
    }

    pub fn is_repeated(self, m: &Mem) -> bool {
        self.repeats(m) != 0
    }
}

pub fn no_samples(m: &mut Mem) {
    clear(m, SAMPLES, 4 * MOST_SAMPLES as u32);
}

/// Loads the samples of a file that lies in the memory: their number and where each begins. `load_one` makes the ten buffers of one and answers
/// where it put them, 0 = it could not. Then there is no sound at all from now on.
pub fn load_samples(w: &mut World, file: u32, mut load_one: impl FnMut(&mut World, u32) -> u32) {
    if device(w.m).is_none() {
        return;
    }
    for i in 0..w.m.i32(file).max(0) as u32 {
        let begins = file.wrapping_add(w.m.u32(file + 4 + 4 * i));
        let sample = load_one(w, begins);
        let number = Sample::count(w.m) + 1;
        w.m.set_u32(SAMPLES + 4 * number as u32, sample);
        if sample == 0 {
            system::give_up(w);
            break;
        }
        w.m.set_i32(SAMPLE_COUNT, number);
    }
    let count = Sample::count(w.m);
    w.m.set_i32(system::SAMPLES_OF_GAME, count);
}

/// Gives the memory of all samples back, the last one first. Before each, `before` may still use it.
pub fn free_samples(w: &mut World, mut before: impl FnMut(&mut World, Sample)) {
    while Sample::count(w.m) > 0 {
        let number = Sample::count(w.m);
        let place = SAMPLES + 4 * number as u32;
        if let Some(sample) = Sample::numbered(w.m, number as u32) {
            before(w, sample);
            w.out.heap_free(w.m, sample.0);
            w.m.set_u32(place, 0);
        }
        w.m.set_i32(SAMPLE_COUNT, number - 1);
    }
}

/// The rate in the head of a sample: a number of ten bytes as the Macintosh wrote it, the high byte first. One bit of sign and 15 of exponent, then
/// 64 of the number, which the original reads as two halves.
pub fn long_number(m: &Mem, at: u32) -> f64 {
    const INFINITE: u32 = 0x4ae620;
    let bytes: [u8; 10] = std::array::from_fn(|i| m.u8(at + i as u32));
    let word = |i: usize| u32::from_be_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]);
    let exponent = (bytes[0] as i32 & 0x7f) << 8 | bytes[1] as i32;
    let (high, low) = (word(2), word(6));
    let size = if exponent == 0 && high == 0 && low == 0 {
        0.0
    } else if exponent == 0x7fff {
        m.f64(INFINITE)
    } else {
        signed_twice(low) * 2f64.powi(exponent - 0x403e) + signed_twice(high) * 2f64.powi(exponent - 0x401e)
    };
    if bytes[0] & 0x80 != 0 { -size } else { size }
}

/// The way of the original from a word without a sign to a number: 2^31 is added within 32 bits, and again as a number. A fault: that is only right
/// for words from 2^31 on. The high half always is one; the low half can come out 2^32 too large, far behind the point of any rate.
fn signed_twice(word: u32) -> f64 {
    word.wrapping_add(0x8000_0000) as f64 + 2_147_483_648.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rate_of_a_sample() {
        let mut m = Mem::default();
        m.add(0x1000, vec![0; 0x20]);
        // 22050 as in the files: 0x5622 shifted up until the highest bit is set
        for (i, b) in (0..).zip([0x40, 0x0d, 0xac, 0x44, 0, 0, 0, 0, 0, 0]) { m.set_u8(0x1000 + i, b); }
        assert_eq!(long_number(&m, 0x1000), 22050.0 + 2f64.powi(-17));
        m.set_u8(0x1000, 0xc0);
        assert_eq!(long_number(&m, 0x1000) as i32, -22050);
    }
}
