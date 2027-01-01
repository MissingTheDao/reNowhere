//! The voices: once a step the wishes of the things are fulfilled, sounds that repeat follow their things, and what has come to its end is freed.
use super::super::object::Object;
use super::super::{better, World};
use super::bank::{mark, Banks, Sample, Sound, Tone, MOST_SAMPLES};
use super::device::{device, status, Space};
use super::effects::{arrives, voice, wish, Sides, Voice};
use super::{decibels, hundredths, music, sleeping, EFFECTS_VOLUME};
use crate::mem::Mem;

/// Places of the device's answers, see `device::Space`.
mod answer {
    pub const NEXT: u32 = 0;
    pub const POSITION: u32 = 4;
    pub const REST_STATUS: u32 = 0x10;
    pub const RUNS_STILL: u32 = 0x14;
    pub const STATUS: u32 = 0x28;
}

/// One step of everything that sounds but speech. `half`: which half of a double step it is.
pub fn step(w: &mut World, half: u16) {
    sleeping::begin_step(w.m, half);
    let space = Space::new(w.m, 0x30);
    if device(w.m).is_none() {
        return;
    }
    music::go_on(w);
    Loop::all_after_their_beginning(w, &space);
    if !Banks::Game.are_there(w.m) {
        return;
    }
    let mut i = 0;
    while let Some(voice) = Voice::all().nth(i) {
        if voice.is_used(w.m) {
            if let Some(loops) = serve(w, voice, half, &space) {
                // A fault of the original: it counts the loops with the same variable as the voices. After a sound that repeats has begun it goes on
                // behind the voice with their number, so some voices are looked at twice in this step, or not at all.
                i = loops;
            }
        }
        i += 1;
    }
}

/// Returns how many loops there were, if it had to look through them to begin one.
fn serve(w: &mut World, voice: Voice, half: u16, space: &Space) -> Option<usize> {
    let m = &*w.m;
    let marks = voice.marks(m);
    let (tone, number) = Tone::of(m, Sound(voice.sound(m)));
    if number >= MOST_SAMPLES {
        return None;
    }
    let sample = Sample::numbered(m, number as u32).filter(|s| s.buffer(m, 0).0 != 0)?;
    let player = Player { voice, sound: Sound(voice.sound(m)), tone, number: number as u32, sample };
    if marks & wish::START != 0 {
        if voice.half(m) as u16 == half {
            return player.start(w, space);
        }
    } else if marks & wish::STOP != 0 {
        player.stop(w);
    } else if marks & voice::RUNS != 0 {
        player.go_on(w, half, space);
    } else {
        sleeping::go_on(w.m, voice, half);
    }
    None
}

/// A voice with everything that belongs to it.
struct Player {
    voice: Voice,
    sound: Sound,
    tone: Tone,
    number: u32,
    sample: Sample,
}

impl Player {
    /// See `serve`.
    fn start(&self, w: &mut World, space: &Space) -> Option<usize> {
        let m = &mut *w.m;
        let thing = self.voice.thing(m);
        if thing == 0 {
            // A fault of the original: a sound without a thing is never heard, not even one that is the same everywhere.
            self.voice.set_marks(m, 0);
            return None;
        }
        let marks = self.voice.marks(m) & !wish::START | voice::RUNS;
        self.voice.set_marks(m, marks);
        let sides = if self.sound.marks(m) & mark::EVERYWHERE != 0 {
            Sides::both(self.sound.volume(m))
        } else {
            arrives(m, Object(thing), self.sound)
        };
        self.voice.set_sides(m, sides);

        let repeats = self.sample.is_repeated(m);
        let i = if repeats { self.free_pair(w, space) } else { self.free_buffer(w, space) }?;
        let how = Playing {
            frequency: self.frequency(w.m),
            pan: pan(sides),
            volume: self.volume(w.m, sides),
        };
        how.set(w, self.sample, i);
        if repeats {
            return self.start_loop(w, thing, i, &how);
        }
        self.sample.buffer(w.m, i).play(w, false);
        own_buffer::note(self.voice, i);
        None
    }

    /// The beginning is played now. The rest gets ready; `Loop::all_after_their_beginning` lets it follow. See `serve`.
    fn start_loop(&self, w: &mut World, thing: u32, pair: u32, how: &Playing) -> Option<usize> {
        let loops = Loop::all(w.m).count();
        if loops >= Loop::MOST {
            return None;
        }
        if Loop::all(w.m).any(|l| l.belongs_to(w.m, self.number, thing)) {
            return Some(loops);
        }
        Loop::add(w.m, self.number, pair, thing);
        self.sample.buffer(w.m, pair).play(w, false);
        let rest = self.sample.buffer(w.m, pair + 1);
        // Left and right are the other way around here than for the beginning and for all sounds that do not repeat. A fault of the original in
        // one of the two places.
        rest.set_pan(w, if better::now().sides_follow { how.pan } else { -how.pan });
        rest.set_frequency(w, how.frequency);
        rest.set_volume(w, how.volume);
        Some(loops)
    }

    /// The first buffer that does not play.
    fn free_buffer(&self, w: &mut World, space: &Space) -> Option<u32> {
        (0..Sample::BUFFERS).find(|&i| self.sample.buffer(w.m, i).status(w, space.at(answer::STATUS)).1 & status::PLAYS == 0)
    }

    /// The first pair of which neither the beginning plays nor the rest goes round.
    fn free_pair(&self, w: &mut World, space: &Space) -> Option<u32> {
        (0..Sample::BUFFERS).step_by(2).find(|&i| {
            let beginning = self.sample.buffer(w.m, i).status(w, space.at(answer::STATUS)).1;
            let rest = self.sample.buffer(w.m, i + 1).status(w, space.at(answer::REST_STATUS)).1;
            beginning & status::PLAYS == 0 && rest & status::REPEATS == 0
        })
    }

    /// The device's volume, from what arrives, the tone and what the player wants.
    fn volume(&self, m: &Mem, sides: Sides) -> i32 {
        if better::now().loud_as_near {
            let of_player = m.i32(EFFECTS_VOLUME) as f64 / 100.0;
            return decibels(part(sides.left.max(sides.right)) * part(self.tone.volume(m).min(127)) * of_player);
        }
        let middle = (sides.left as i32 + sides.right as i32) >> 1;
        let wanted = middle.wrapping_mul(m.i32(EFFECTS_VOLUME)) / 100;
        let tone = (self.tone.volume(m) as i32 + 100).min(127);
        hundredths((tone.wrapping_mul(wanted) >> 7) - 127)
    }

    /// A sound that does not repeat stops wherever it plays, for other things, too.
    fn stop(&self, w: &mut World) {
        if self.sample.is_repeated(w.m) {
            let thing = self.voice.thing(w.m);
            stop_loop(w, self.number, thing);
        } else {
            for i in 0..Sample::BUFFERS {
                self.sample.buffer(w.m, i).stop(w);
            }
        }
        self.voice.set_marks(w.m, 0);
    }

    fn go_on(&self, w: &mut World, half: u16, space: &Space) {
        if !self.sample.is_repeated(w.m) {
            if self.has_ended(w, space) {
                self.voice.set_marks(w.m, 0);
            } else if self.sound.marks(w.m) & (mark::FOLLOWS | mark::EVERYWHERE) == mark::FOLLOWS {
                self.follow_once(w);
            }
            return;
        }
        if self.sound.marks(w.m) & mark::FOLLOWS == 0 {
            return;
        }
        let thing = self.voice.thing(w.m);
        if thing != 0 {
            let sides = arrives(w.m, Object(thing), self.sound);
            self.voice.set_sides(w.m, sides);
            if sides != Sides::NOT_HEARD {
                self.follow(w, sides);
                return;
            }
        }
        // A fault of the original: the voice is free then, but the buffer plays on. See `sleeping`.
        let marks = sleeping::fall_asleep(w, self.voice, self.number as u16, half);
        self.voice.set_marks(w.m, marks);
    }

    /// A loop goes along with its thing.
    fn follow(&self, w: &mut World, sides: Sides) {
        let better = better::now();
        let volume = self.volume(w.m, sides);
        let own = Loop::all(w.m).find(|l| l.belongs_to(w.m, self.number, self.voice.thing(w.m))).map(|l| l.pair(w.m));
        for i in 0..Sample::BUFFERS {
            let is_own = own.is_some_and(|pair| i == pair || i == pair + 1);
            // In the original only the volume follows, left and right stay as they were at the start. And all ten are set, those of other
            // things, too: of two machines that sound the same, the last one decides how loud both are.
            if is_own || !better.loud_as_near {
                self.sample.buffer(w.m, i).set_volume(w, volume);
            }
            if is_own && better.sides_follow {
                self.sample.buffer(w.m, i).set_pan(w, pan(sides));
            }
        }
    }

    /// Improved, a sound that is played once goes along, too, if it says so. In the original it stays as it began.
    fn follow_once(&self, w: &mut World) {
        let better = better::now();
        let thing = self.voice.thing(w.m);
        let Some(i) = own_buffer::of(self.voice).filter(|_| thing != 0 && (better.loud_as_near || better.sides_follow)) else { return };
        let sides = arrives(w.m, Object(thing), self.sound);
        self.voice.set_sides(w.m, sides);
        let buffer = self.sample.buffer(w.m, i);
        if better.loud_as_near {
            let volume = self.volume(w.m, sides);
            buffer.set_volume(w, volume);
        }
        if better.sides_follow {
            buffer.set_pan(w, pan(sides));
        }
    }

    fn frequency(&self, m: &Mem) -> u32 {
        /// "Goodbye, Merlin": the level's name in the list of levels, the number of the sound, and how much too short it was made for the PC.
        const SQUEEZED: (i32, u16, f64) = (super::LEVEL_OF_MERLIN, 85, 0.70);
        let (level, sound, part) = SQUEEZED;
        let as_made = frequency(self.sample.rate(m), self.tone.key(m));
        if better::now().loud_as_near && self.sound.number(m) == sound && super::level(m) == level { (as_made as f64 * part) as u32 } else { as_made }
    }

    /// Asks the first buffer only, whichever plays, and ten times before it believes the end.
    fn has_ended(&self, w: &mut World, space: &Space) -> bool {
        let first = self.sample.buffer(w.m, 0);
        for _ in 0..10 {
            let (went_well, status) = first.status(w, space.at(answer::RUNS_STILL));
            if status & status::PLAYS != 0 {
                return false;
            }
            if !went_well {
                break;
            }
        }
        true
    }
}

/// Where between left and right: for the device a number below 0 is left.
///
/// The original gives it the wrong way around, and spreads the difference over 30 decibels.
fn pan(sides: Sides) -> i32 {
    let (better, Sides { left, right }) = (better::now(), sides);
    let wrong_way = if better.loud_as_near {
        // The louder side has the volume, the other one is so much softer.
        let softer = |a: u8, b: u8| if b == 0 { 0 } else { decibels(a as f64 / b as f64) };
        if left < right { softer(left, right) } else { -softer(right, left) }
    } else {
        hundredths(left as i32 - right as i32)
    };
    if better.sides_follow { -wrong_way } else { wrong_way }
}

/// Of 127 steps, as a part of one.
fn part(steps: u8) -> f64 {
    steps as f64 / 127.0
}

/// Which of the ten buffers plays the sound of a voice. The original does not remember it, so it does not lie in the game's memory.
mod own_buffer {
    use super::Voice;
    use std::cell::RefCell;
    use std::collections::HashMap;

    thread_local! { static OWN: RefCell<HashMap<u32, u32>> = RefCell::default(); }

    pub fn note(v: Voice, buffer: u32) {
        OWN.with_borrow_mut(|own| own.insert(v.0, buffer));
    }

    pub fn of(v: Voice) -> Option<u32> {
        OWN.with_borrow(|own| own.get(&v.0).copied())
    }
}

/// How a buffer is to play.
struct Playing {
    frequency: u32,
    pan: i32,
    volume: i32,
}

impl Playing {
    fn set(&self, w: &mut World, sample: Sample, i: u32) {
        let buffer = sample.buffer(w.m, i);
        buffer.set_frequency(w, self.frequency);
        buffer.set_pan(w, self.pan);
        buffer.set_volume(w, self.volume);
    }
}

/// Twelve keys are an octave, and an octave is twice the frequency.
pub fn frequency(rate: u32, key: u8) -> u32 {
    let octaves = 5.0 - key as f64 * (1.0 / 12.0);
    (rate as f64 * 2f64.powf(octaves)).round_ties_even() as i64 as u32
}

/// A sound that repeats and which of its five pairs plays it.
#[derive(Clone, Copy)]
struct Loop(u32);

const LOOPS: u32 = 0x553200;
const LOOP_COUNT: u32 = 0x4b1c84;

impl Loop {
    const SIZE: u32 = 0x10;
    const MOST: usize = 10;

    fn at(i: i32) -> Loop {
        Loop(LOOPS + Loop::SIZE * i as u32)
    }

    fn all(m: &Mem) -> impl Iterator<Item = Loop> {
        (0..m.i32(LOOP_COUNT)).map(Loop::at)
    }

    fn sample(self, m: &Mem) -> Sample {
        Sample::numbered(m, m.u32(self.0)).unwrap_or(Sample(0))
    }

    /// The number of the first buffer of its pair.
    fn pair(self, m: &Mem) -> u32 {
        m.u32(self.0 + 4)
    }

    fn goes_round(self, m: &Mem) -> bool {
        m.u32(self.0 + 8) != 0
    }

    fn belongs_to(self, m: &Mem, sample: u32, thing: u32) -> bool {
        m.u32(self.0) == sample && m.u32(self.0 + 0xc) == thing
    }

    fn add(m: &mut Mem, sample: u32, pair: u32, thing: u32) {
        let count = m.i32(LOOP_COUNT);
        for (i, v) in (0..).zip([sample, pair, 0, thing]) {
            m.set_u32(Loop::at(count).0 + 4 * i, v);
        }
        m.set_i32(LOOP_COUNT, count + 1);
    }

    /// Those that have played their beginning go on with the rest, which repeats.
    fn all_after_their_beginning(w: &mut World, space: &Space) {
        for l in Loop::all(w.m) {
            if l.goes_round(w.m) {
                continue;
            }
            let (sample, pair) = (l.sample(w.m), l.pair(w.m));
            let (beginning, rest) = (sample.buffer(w.m, pair), sample.buffer(w.m, pair + 1));
            let position = beginning.position(w, space.at(answer::POSITION), space.at(answer::NEXT));
            if position.is_some_and(|p| sample.beginning(w.m) <= p) {
                rest.play(w, true);
                beginning.stop(w);
                w.m.set_u32(l.0 + 8, 1);
            }
        }
    }

    /// Stops both buffers. The later ones in the list move up.
    fn stop(self, w: &mut World) {
        let (sample, pair) = (self.sample(w.m), self.pair(w.m));
        sample.buffer(w.m, pair).stop(w);
        sample.buffer(w.m, pair + 1).stop(w);
        let count = w.m.i32(LOOP_COUNT) - 1;
        w.m.set_i32(LOOP_COUNT, count);
        let end = Loop::at(count).0;
        w.m.move_bytes(self.0, self.0 + Loop::SIZE, end - self.0);
    }
}

/// The loop of a sample at a thing, if it runs.
pub fn stop_loop(w: &mut World, sample: u32, thing: u32) {
    let found = Loop::all(w.m).find(|l| l.belongs_to(w.m, sample, thing));
    if let Some(found) = found {
        found.stop(w);
    }
}

pub fn no_loops(m: &mut Mem) {
    m.set_i32(LOOP_COUNT, 0);
}

/// What was stopped for a pause: how many samples, and behind it their numbers.
const HALTED: u32 = 0x5533a0;

pub fn nothing_halted(m: &mut Mem) {
    m.set_u32(HALTED, 0);
}

/// Stops all sounds for a pause and notes which there were.
pub fn halt(w: &mut World) {
    let space = Space::new(w.m, 0x10);
    if device(w.m).is_none() || w.m.u32(HALTED) != 0 {
        return;
    }
    let mut halted = 0;
    for number in 1..=Sample::count(w.m).max(0) as u32 {
        let Some(sample) = Sample::numbered(w.m, number) else { continue };
        let mut was_heard = false;
        for buffer in (0..Sample::BUFFERS).map(|i| sample.buffer(w.m, i)).collect::<Vec<_>>() {
            if buffer.0 != 0 && buffer.status(w, space.at(8)).1 & (status::PLAYS | status::REPEATS) != 0 {
                buffer.stop(w);
                was_heard = true;
            }
        }
        if was_heard {
            halted += 1;
            w.m.set_u32(HALTED + 4 * halted, number);
        }
    }
    w.m.set_u32(HALTED, halted);
}

/// After the pause they go on where they were: of each sound that does not repeat only the first buffer, and all loops.
pub fn go_on(w: &mut World) {
    if device(w.m).is_none() {
        return;
    }
    for i in 1..=w.m.i32(HALTED).max(0) as u32 {
        let number = w.m.u32(HALTED + 4 * i);
        if let Some(sample) = Sample::numbered(w.m, number).filter(|s| !s.is_repeated(w.m)) {
            sample.buffer(w.m, 0).play(w, false);
        }
    }
    for l in Loop::all(w.m) {
        let goes_round = l.goes_round(w.m);
        let buffer = l.sample(w.m).buffer(w.m, l.pair(w.m) + goes_round as u32);
        buffer.play(w, goes_round);
    }
    nothing_halted(w.m);
}

#[cfg(test)]
mod tests {
    use super::super::super::better::{set, Better};
    use super::*;

    const LEFT: Sides = Sides { left: 100, right: 50 };
    const RIGHT: Sides = Sides { left: 50, right: 100 };

    #[test]
    fn below_nothing_is_left_for_the_device() {
        set(Better::ORIGINAL);
        assert!(pan(LEFT) > 0 && pan(RIGHT) < 0, "the original has it the wrong way around");
        assert_eq!((pan(LEFT), pan(RIGHT)), (1171, -1172));
        set(Better { sides_follow: true, ..Better::ORIGINAL });
        assert_eq!((pan(LEFT), pan(RIGHT)), (-1171, 1172));
    }

    #[test]
    fn half_as_loud_is_six_decibels_less() {
        set(Better { sides_follow: true, loud_as_near: true, ..Better::ORIGINAL });
        assert_eq!((pan(LEFT), pan(RIGHT), pan(Sides::both(80)), pan(Sides::NOT_HEARD)), (-602, 602, 0, 0));
        assert_eq!([0.0, 0.25, 0.5, 1.0].map(decibels), [-10_000, -1204, -602, 0]);
    }
}
