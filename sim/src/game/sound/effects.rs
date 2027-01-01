//! What things want to be heard: a wish takes one of 24 voices, and `voices` fulfils it in the next step. Things and scripts ask through
//! `game::sounds`.
use super::super::maths::angle_of;
use super::super::better;
use super::super::moving::place_of_part;
use super::super::object::{point, view, Object};
use super::bank::{mark, Sound};
use crate::helpers::rand;
use crate::mem::Mem;

/// What is asked for.
pub mod wish {
    pub const START: u16 = 1;
    pub const STOP: u16 = 2;
}

/// `Voice::marks`. The two wishes stand there, too, until they are fulfilled.
pub mod voice {
    pub const RUNS: u16 = 4;
    pub const USED: u16 = 0x8000;
}

view! {
    /// One sound of one thing.
    Voice {
        marks, set_marks: u16 at 0;
        /// the thing, 0 = none
        thing, set_thing: u32 at 4;
        sound, set_sound: u32 at 8;
        left, set_left: u8 at 0xc;
        right, set_right: u8 at 0xd;
        /// the half of a double step it was asked for in; it begins in the same one
        half, set_half: u8 at 0xe;
    }
}

impl Voice {
    pub fn all() -> impl Iterator<Item = Voice> {
        const VOICES: u32 = 0x4b3260;
        const COUNT: u32 = 24;
        const SIZE: u32 = 0x14;
        (0..COUNT).map(|i| Voice(VOICES + SIZE * i))
    }

    pub fn is_used(self, m: &Mem) -> bool {
        self.marks(m) & voice::USED != 0
    }

    pub fn set_sides(self, m: &mut Mem, sides: Sides) {
        self.set_left(m, sides.left);
        self.set_right(m, sides.right);
    }
}

/// Asks for the sound `number` of the level to start or to stop, at a thing or (0) without a place. `half`: which half of a double step it is.
pub fn ask(m: &mut Mem, thing: u32, number: i16, what: u16, half: u8) {
    if what & wish::START != 0 {
        start(m, thing, number, what, half);
    } else if what & wish::STOP != 0 {
        stop(m, thing, number, half);
    }
}

/// With all voices taken, nothing happens.
fn start(m: &mut Mem, thing: u32, number: i16, what: u16, half: u8) {
    let Some(voice) = Voice::all().find(|v| !v.is_used(m)) else { return };
    let found = Sound::all(m).find(|s| s.is(m, number));
    // A fault of the original: if the level has no such sound, the place behind the last one decides whether the dice are thrown. That is seen
    // in the game, everything else that depends on chance comes out differently.
    let sound = found.unwrap_or(Sound::end(m));
    if sound.marks(m) & mark::BY_CHANCE != 0 && rand(m) < sound.left_out(m) as u32 * 128 {
        return;
    }
    if found.is_none() || better::now().loud_as_near && is_out_of_earshot(m, thing, sound) {
        return;
    }
    voice.set_thing(m, thing);
    voice.set_sound(m, sound.0);
    voice.set_marks(m, what | voice::USED);
    voice.set_half(m, half);
}

/// Improved, such a sound takes no voice. One that follows its thing does, it may be heard later; a few of them are asked for again by their level.
fn is_out_of_earshot(m: &Mem, thing: u32, sound: Sound) -> bool {
    let marks = sound.marks(m);
    let waits = marks & (mark::FOLLOWS | mark::ASKED_AGAIN) == mark::FOLLOWS;
    thing != 0 && !waits && marks & mark::EVERYWHERE == 0 && arrives(m, Object(thing), sound) == Sides::NOT_HEARD
}

/// The one of this thing, or if it has none, the first one of any thing with this number.
fn stop(m: &mut Mem, thing: u32, number: i16, half: u8) {
    let sounds = |v: &Voice| v.is_used(m) && Sound(v.sound(m)).is(m, number);
    let found = Voice::all().filter(sounds).find(|v| v.thing(m) == thing).or_else(|| Voice::all().find(sounds));
    if let Some(voice) = found {
        voice.set_half(m, half);
        voice.set_marks(m, wish::STOP | voice::USED);
    }
}

/// A thing goes out of the level: its sounds end, but for those that are to be heard to their end.
pub fn thing_goes(m: &mut Mem, thing: u32) {
    for voice in Voice::all() {
        if voice.is_used(m) && voice.thing(m) == thing && Sound(voice.sound(m)).marks(m) & mark::ENDS_WITH_THING != 0 {
            // What has not begun yet never will.
            let marks = if voice.marks(m) & wish::START != 0 { 0 } else { wish::STOP | voice::USED };
            voice.set_marks(m, marks);
        }
    }
}

/// Loudness left and right, 0 to 127.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Sides {
    pub left: u8,
    pub right: u8,
}

impl Sides {
    pub const NOT_HEARD: Sides = Sides { left: 0, right: 0 };

    pub fn both(volume: u8) -> Sides {
        Sides { left: volume, right: volume }
    }
}

/// How loud a sound of a thing arrives. Distance is measured from the place the camera looks at, the direction from the camera.
pub fn arrives(m: &Mem, thing: Object, sound: Sound) -> Sides {
    const EYE: u32 = 0x4b38c0;
    const LOOKS_AT: u32 = 0x4b38cc;
    const OF_PLAYER: u8 = 100;
    const TOO_FAR: i32 = 0x1000;
    if thing == Object::player(m) {
        return Sides::both(OF_PLAYER);
    }
    let marks = sound.marks(m);
    let mut at = thing.at(m);
    if marks & mark::FROM_SECOND_PART != 0 {
        if let Some(second) = second_part(m, thing) {
            // The original takes the part's own way as it is, whichever way the thing is turned.
            at = if better::now().sides_follow { place_of_part(m, second + BLOCK) } else { at.plus(point(m, second + SHIFT)) };
        }
    }
    let (eye, looks_at) = (point(m, EYE), point(m, LOOKS_AT));
    let distance = at.minus(looks_at).rough_length();
    let mut sides = if distance < TOO_FAR {
        let (to_sound, ahead) = (at.minus(eye), looks_at.minus(eye));
        from_direction(distance, angle_of(to_sound.x, to_sound.z) - angle_of(ahead.x, ahead.z))
    } else {
        Sides::NOT_HEARD
    };
    if marks & mark::LOUDER != 0 {
        let louder = |side: u8| (side as u16 + sound.volume(m) as u16).min(127) as u8;
        sides = Sides { left: louder(sides.left), right: louder(sides.right) };
    }
    sides
}

/// Of a part: where it stands, see `pose::Block`, and its way from the part it hangs on.
const BLOCK: u32 = 0x1c;
const SHIFT: u32 = 0x84;

fn second_part(m: &Mem, thing: Object) -> Option<u32> {
    let first = thing.parts_address(m);
    let second = if first != 0 { m.u32(first) } else { 0 };
    (second != 0).then_some(second)
}

/// `aside`: the angle from where the camera looks, 4096 = all around. The side that is turned away gets less, none at a right angle. Behind the
/// camera is like in front.
fn from_direction(distance: i32, aside: i32) -> Sides {
    const HALF_TURN: i32 = 0x800;
    const RIGHT_ANGLE: i32 = 0x400;
    let mut aside = aside;
    if aside > HALF_TURN {
        aside -= 2 * HALF_TURN;
    }
    if aside < -HALF_TURN {
        aside += 2 * HALF_TURN;
    }
    if aside < -RIGHT_ANGLE {
        aside = -HALF_TURN - aside;
    } else if aside > RIGHT_ANGLE {
        aside = HALF_TURN - aside;
    }
    let near = 127 - (distance << 7 >> 12);
    // Below 0 for a side that is on the left; rounding goes down for both.
    let less = aside.wrapping_mul(near) >> 10;
    if aside < 0 {
        Sides { left: near as u8, right: (near + less) as u8 }
    } else {
        Sides { left: (near - less) as u8, right: near as u8 }
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::better::{set, Better};
    use super::super::super::object::set_point;
    use super::super::super::maths::Point;
    use super::*;

    const THING: u32 = 0x60_0000;
    const PLAYER_AT: u32 = 0x4b_324c;
    const NUMBER: i16 = 7;
    const IMPROVED: Better = Better { loud_as_near: true, sides_follow: true, ..Better::ORIGINAL };

    /// The camera looks along z at a place before it, and a thing stands `aside` of that place. The level has one sound.
    fn memory(aside: i32, marks: u16) -> Mem {
        let mut m = Mem::default();
        for (a, n) in [(0x4b_1000, 0x3000), (THING, 0x1000)] {
            m.add(a, vec![0; n]);
        }
        m.set_u32(PLAYER_AT, THING + 0x800);
        set_point(&mut m, 0x4b_38cc, Point::new(0, 0, 1000));
        Object(THING).set_at(&mut m, Point::new(aside, 0, 1000));
        let sound = Sound::end(&m);
        sound.set_number(&mut m, NUMBER as u16);
        sound.set_marks(&mut m, marks);
        m.set_u16(0x4b_2a48, 1);
        m
    }

    fn takes_a_voice(m: &mut Mem) -> bool {
        ask(m, THING, NUMBER, wish::START, 0);
        Voice::all().any(|v| v.is_used(m))
    }

    #[test]
    fn the_right_side_is_louder_for_what_stands_right() {
        let m = memory(1000, 0);
        let sides = arrives(&m, Object(THING), Sound::all(&m).next().unwrap());
        assert_eq!(sides, Sides { left: 48, right: 96 });
        let m = memory(-1000, 0);
        let sides = arrives(&m, Object(THING), Sound::all(&m).next().unwrap());
        assert_eq!(sides, Sides { left: 96, right: 48 });
    }

    #[test]
    fn out_of_earshot_only_what_can_come_nearer_takes_a_voice() {
        const FAR: i32 = 0x2000;
        for (aside, marks, improved, original) in [
            (0, 0, true, true),
            (FAR, 0, false, true),
            (FAR, mark::FOLLOWS, true, true),
            (FAR, mark::FOLLOWS | mark::ASKED_AGAIN, false, true),
            (FAR, mark::EVERYWHERE, true, true),
        ] {
            set(IMPROVED);
            assert_eq!(takes_a_voice(&mut memory(aside, marks)), improved, "{aside} {marks:#x}");
            set(Better::ORIGINAL);
            assert_eq!(takes_a_voice(&mut memory(aside, marks)), original, "{aside} {marks:#x}, original");
        }
    }

    #[test]
    fn a_turned_thing_takes_its_second_part_along() {
        const PART: u32 = THING + 0x400;
        const SECOND: u32 = THING + 0x500;
        let mut m = memory(0, mark::FROM_SECOND_PART);
        Object(THING).set_parts_address(&mut m, PART);
        m.set_u32(PART, SECOND);
        // The part's own way, and where that is in the level: the thing has turned by a quarter.
        set_point(&mut m, SECOND + SHIFT, Point::new(1000, 0, 0));
        set_point(&mut m, SECOND + BLOCK + 4 + 0x14, Point::new(-1000, 0, 1000));
        let sides = |m: &Mem| arrives(m, Object(THING), Sound::all(m).next().unwrap());
        set(Better::ORIGINAL);
        assert_eq!(sides(&m), Sides { left: 48, right: 96 });
        set(IMPROVED);
        assert_eq!(sides(&m), Sides { left: 96, right: 48 });
    }
}
