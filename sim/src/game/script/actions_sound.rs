//! What scripts let us hear.
use super::super::object::Object;
use super::super::sounds;
use super::fields::{fixed, game, saved};
use super::{Script, World};
use crate::mem::Mem;

/// 34: the sound whose number is the argument, at the thing's place.
pub fn start(w: &mut World, o: Object, s: Script) {
    let sound = s.argument(w.m) as i16;
    sounds::start(w, Some(o), sound);
}

/// 82
pub fn stop(w: &mut World, o: Object, s: Script) {
    let sound = s.argument(w.m) as i16;
    sounds::stop(w, o, sound);
}

/// The sound system: it is not a part of the game's memory.
mod device {
    use super::World;

    pub fn use_music_volume(w: &mut World) {
        w.out.sound_call(w.m, 0x41d5f0, &[]);
    }

    pub fn stop_music(w: &mut World) {
        w.out.sound_call(w.m, 0x41d5c0, &[]);
    }

    pub fn stop_speech(w: &mut World) {
        w.out.sound_call(w.m, 0x41f7f0, &[]);
    }
}
pub use device::use_music_volume;

/// How speech and music stand to each other (`fixed::SPEECH`).
mod speech {
    pub const NONE: u8 = 0;
    /// everything is quiet for a scene
    pub const SILENCE: u8 = 1;
    /// a piece of speech is to begin
    pub const BEGINS: u8 = 8;
}

/// 81: with 0 a scene's silence or speech ends and the music comes back, with 1 silence begins, and any other number is the piece of speech
/// that begins.
pub fn speak(w: &mut World, s: Script) {
    const NUMBER: u32 = 0x4b322e;
    match s.argument(w.m) {
        0 => {
            w.m.set_u8(NUMBER, 0);
            if w.m.u8(fixed::SPEECH) != speech::NONE {
                w.m.set_u8(fixed::SPEECH, speech::NONE);
                bring_back_music_volume(w.m);
                w.out.music_update(w.m);
            }
        }
        1 => {
            w.m.set_u8(NUMBER, 0);
            bring_back_music_volume(w.m);
            device::use_music_volume(w);
            device::stop_music(w);
            device::stop_speech(w);
            w.m.set_u8(fixed::SPEECH, speech::SILENCE);
        }
        number => {
            w.m.set_u8(fixed::SPEECH, speech::BEGINS);
            w.m.set_u8(NUMBER, number as u8);
        }
    }
}

/// The music's volume as the level wants it, after speech has made it softer.
fn bring_back_music_volume(m: &mut Mem) {
    const OF_LEVEL: u32 = 0x4b2374;
    const MADE_SOFTER: u32 = 0x4b28c8;
    let volume = m.u8(OF_LEVEL);
    let place = game(m) + saved::MUSIC_VOLUME;
    m.set_u8(place, volume);
    m.set_u8(MADE_SOFTER, 0);
}

#[cfg(test)]
mod tests {
    use super::super::tests::{act, memory, BLOCK};
    use super::*;

    #[test]
    fn speech_and_silence() {
        let mut m = memory();
        m.set_u8(0x4b2374, 90);
        assert!(act(&mut m, 81, 0, 0).sounds.is_empty());
        assert_eq!(m.u8(BLOCK + saved::MUSIC_VOLUME), 0); // nothing was silent, nothing comes back
        act(&mut m, 81, 5, 0);
        assert_eq!((m.u8(fixed::SPEECH), m.u8(0x4b322e)), (8, 5));
        let out = act(&mut m, 81, 1, 0);
        assert_eq!(out.sounds, [0x41d5f0, 0x41d5c0, 0x41f7f0]);
        assert_eq!((m.u8(fixed::SPEECH), m.u8(0x4b322e), m.u8(BLOCK + saved::MUSIC_VOLUME)), (1, 0, 90));
        act(&mut m, 81, 0, 0);
        assert_eq!(m.u8(fixed::SPEECH), 0);
        act(&mut m, 81, 0x105, 0); // more than one byte still means speech, but only the lower one is its number
        assert_eq!((m.u8(fixed::SPEECH), m.u8(0x4b322e)), (8, 5));
    }
}
