//! Loops that sleep while they are too far away to be heard. Part of the player's sound fixes, as is forgetting the voices of the last level.
//!
//! In the original such a loop only loses its voice: its buffer plays on at the last volume, its place in the list of loops is lost until the next
//! level, and nobody starts it again when Bugs comes back. Here the loop stops and keeps its voice, and it begins anew within earshot.
use super::super::object::Object;
use super::super::{better, World};
use super::bank::{mark, Sound, Tone};
use super::effects::{arrives, voice, wish, Sides, Voice};
use super::voices::stop_loop;
use crate::mem::Mem;

/// A voice in use that neither has a wish nor runs.
const SLEEPS: u16 = 8;
/// More of them would leave too few voices to the others.
const SLEEPERS_MOST: usize = 10;
const VOICES_FREE: usize = 3;
/// What has to arrive at one side, of 127.
const IS_EARSHOT: u8 = 8;

/// The low half of the marks says what a voice does.
fn does(m: &Mem, v: Voice, what: u16) -> bool {
    m.u16(v.0) & (voice::USED | 0xff) == voice::USED | what
}

fn sleepers(m: &Mem) -> impl Iterator<Item = Voice> + '_ {
    Voice::all().filter(move |&v| does(m, v, SLEEPS))
}

fn sample(m: &Mem, v: Voice) -> u16 {
    Tone::of(m, Sound(v.sound(m))).1
}

/// Another voice in which the same loop of the same thing sleeps.
fn same_asleep(m: &Mem, v: Voice, number: u16) -> Option<Voice> {
    let is_same = |s: &Voice| s.0 != v.0 && s.thing(m) == v.thing(m) && s.sound(m) != 0 && sample(m, *s) == number;
    sleepers(m).find(is_same)
}

/// Its thing is still in the level, and it belongs to this half of a double step.
fn belongs_here(m: &Mem, v: Voice, half: u16) -> bool {
    const GONE: u32 = 1;
    let thing = Object(v.thing(m));
    thing.0 != 0 && thing.status(m) & GONE == 0 && v.half(m) as u16 == half
}

fn is_in_earshot(m: &Mem, v: Voice) -> bool {
    let Sides { left, right } = arrives(m, Object(v.thing(m)), Sound(v.sound(m)));
    left.max(right) >= IS_EARSHOT
}

/// When the sound is set up for a level.
pub fn forget_all(m: &mut Mem) {
    if better::now().sound_fixes {
        Voice::all().for_each(|v| v.set_marks(m, 0));
    }
}

/// A loop has got out of earshot. The answer is what its voice does from now on.
pub fn fall_asleep(w: &mut World, v: Voice, number: u16, half: u16) -> u16 {
    if !better::now().sound_fixes {
        // The original does not say "used" with it, so the voice is simply free.
        return wish::STOP;
    }
    if belongs_here(w.m, v, half) {
        let is_asleep = same_asleep(w.m, v, number).is_some();
        if is_asleep || sleepers(w.m).count() < SLEEPERS_MOST {
            stop_loop(w, number as u32, v.thing(w.m));
            return if is_asleep { 0 } else { voice::USED | SLEEPS };
        }
    }
    voice::USED | wish::STOP
}

/// The step of a voice that sleeps: it begins anew within earshot, and is free when its thing has gone.
pub fn go_on(m: &mut Mem, v: Voice, half: u16) {
    if !better::now().sound_fixes || !does(m, v, SLEEPS) {
        return;
    }
    if !belongs_here(m, v, half) || v.sound(m) == 0 {
        v.set_marks(m, 0);
    } else if is_in_earshot(m, v) {
        v.set_marks(m, voice::USED | wish::START);
    }
}

/// Before the step of all voices. A thing may ask for a loop of its own that sleeps: only one of the two stays, the new one if it is heard. Then
/// sleepers give their voices back while there are too few for the others.
pub fn begin_step(m: &mut Mem, half: u16) {
    if !better::now().sound_fixes {
        return;
    }
    for v in Voice::all() {
        let repeats = does(m, v, wish::START) && v.sound(m) != 0 && Sound(v.sound(m)).marks(m) & mark::FOLLOWS != 0;
        if !repeats || !belongs_here(m, v, half) {
            continue;
        }
        if let Some(asleep) = same_asleep(m, v, sample(m, v)) {
            let goes = if is_in_earshot(m, v) { asleep } else { v };
            goes.set_marks(m, 0);
        }
    }
    for v in Voice::all() {
        if Voice::all().filter(|v| !v.is_used(m)).count() >= VOICES_FREE {
            break;
        }
        if does(m, v, SLEEPS) {
            v.set_marks(m, 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::better::{set, Better};
    use super::super::super::script::tests::Nothing;
    use super::*;
    use crate::Sim;

    const THING: u32 = 0x60_0000;
    const SOUND: u32 = 0x60_0400;
    const PLAYER_AT: u32 = 0x4b_324c;
    const TOO_FAR: i32 = 0x2000;

    /// All voices are free, and a thing far away has a loop.
    fn memory() -> Mem {
        let mut m = Mem::default();
        for (a, n) in [(0x4b_1000, 0x3000), (0x54_a000, 0x9400), (THING, 0x1000)] {
            m.add(a, vec![0; n]);
        }
        m.set_u32(PLAYER_AT, THING + 0x800);
        m.set_i32(THING + 0xe4, TOO_FAR);
        Sound(SOUND).set_marks(&mut m, mark::FOLLOWS);
        set(Better { sound_fixes: true, ..Better::ORIGINAL });
        m
    }

    fn voice(m: &mut Mem, i: usize, what: u16) -> Voice {
        let v = Voice::all().nth(i).unwrap();
        v.set_marks(m, voice::USED | what);
        v.set_thing(m, THING);
        v.set_sound(m, SOUND);
        v
    }

    fn come_near(m: &mut Mem) {
        m.set_i32(THING + 0xe4, 0);
    }

    /// What the voice of the loop does when it gets out of earshot.
    fn falls(m: &mut Mem, v: Voice, half: u16) -> u16 {
        let number = sample(m, v);
        fall_asleep(&mut World { m, sim: &Sim {}, out: &mut Nothing::default() }, v, number, half)
    }

    #[test]
    fn out_of_earshot_it_sleeps_but_only_once_and_not_without_its_thing() {
        let mut m = memory();
        let v = voice(&mut m, 0, voice::RUNS);
        assert_eq!(falls(&mut m, v, 0), voice::USED | SLEEPS);
        assert_eq!(falls(&mut m, v, 1), voice::USED | wish::STOP);
        voice(&mut m, 5, SLEEPS);
        assert_eq!(falls(&mut m, v, 0), 0);
        Object(THING).set_status(&mut m, 1);
        assert_eq!(falls(&mut m, v, 0), voice::USED | wish::STOP);
        set(Better::ORIGINAL);
        assert_eq!(falls(&mut m, v, 0), wish::STOP);
    }

    #[test]
    fn no_more_than_ten_sleep() {
        let mut m = memory();
        let v = voice(&mut m, 0, voice::RUNS);
        for i in 1..=SLEEPERS_MOST {
            let does_now = falls(&mut m, v, 0);
            assert_eq!(does_now, voice::USED | SLEEPS, "{} sleep", i - 1);
            voice(&mut m, i, SLEEPS).set_thing(&mut m, THING + 0x200);
        }
        assert_eq!(falls(&mut m, v, 0), voice::USED | wish::STOP);
    }

    #[test]
    fn it_wakes_within_earshot() {
        let mut m = memory();
        let v = voice(&mut m, 0, SLEEPS);
        go_on(&mut m, v, 0);
        assert!(does(&m, v, SLEEPS));
        come_near(&mut m);
        go_on(&mut m, v, 0);
        assert!(does(&m, v, wish::START));
    }

    #[test]
    fn its_voice_is_free_when_the_thing_has_gone() {
        let mut m = memory();
        come_near(&mut m);
        let v = voice(&mut m, 0, SLEEPS);
        Object(THING).set_status(&mut m, 1);
        go_on(&mut m, v, 0);
        assert!(!v.is_used(&m));
    }

    #[test]
    fn of_two_that_are_the_same_the_new_one_stays_if_it_is_heard() {
        for is_near in [false, true] {
            let mut m = memory();
            if is_near {
                come_near(&mut m);
            }
            let (asleep, new) = (voice(&mut m, 5, SLEEPS), voice(&mut m, 2, wish::START));
            begin_step(&mut m, 0);
            assert_eq!((asleep.is_used(&m), new.is_used(&m)), (!is_near, is_near));
        }
    }

    #[test]
    fn sleepers_make_room_until_three_voices_are_free() {
        let mut m = memory();
        for i in 0..24 {
            voice(&mut m, i, if i % 2 == 0 { SLEEPS } else { voice::RUNS });
        }
        begin_step(&mut m, 0);
        let free: Vec<usize> = (0..24).filter(|&i| !Voice::all().nth(i).unwrap().is_used(&m)).collect();
        assert_eq!(free, [0, 2, 4]);
    }

    #[test]
    fn a_new_level_begins_without_voices_and_the_original_keeps_them() {
        let mut m = memory();
        let v = voice(&mut m, 23, voice::RUNS);
        set(Better::ORIGINAL);
        forget_all(&mut m);
        assert!(v.is_used(&m));
        set(Better { sound_fixes: true, ..Better::ORIGINAL });
        forget_all(&mut m);
        assert!(!v.is_used(&m));
        assert_eq!(v.thing(&m), THING);
    }
}
