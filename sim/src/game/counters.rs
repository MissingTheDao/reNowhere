//! The counters in front of the picture. Each is a group of things that come from behind when a number changes, stay for a while and
//! fly towards the eye until they are gone.
use super::maths::{Placement, Point, Turn};
use super::object::{set_placement, set_turn, turn, Object};
use super::pool::{change_into, Part};
use super::World;
use crate::mem::Mem;

/// The things of all groups, what they look like (a pattern of the level) and where they stand. A group is a run in these three lists.
const THINGS: u32 = 0x4b23a0;
const PATTERNS: u32 = 0x4ae248;
const PLACES: u32 = 0x4ae288;
/// The patterns of the ten digits.
pub(super) const DIGITS: u32 = 0x4ae230;

/// The groups.
pub(super) mod group {
    pub const COLLECTED: u32 = 0;
    pub const FIRST_OF_LEVEL: u32 = 3;
    pub const SECOND_OF_LEVEL: u32 = 7;
    pub const STRENGTH: u32 = 11;
    pub const ENERGY: u32 = 14;
    pub const CLOCK: u32 = 17;
    pub const SIGN: u32 = 26;
}

/// What a thing of a group is doing, in its number at 0x1e.
mod doing {
    /// stays until its time is over, then flies away
    pub const STAYS: i16 = 0;
    pub const COMES: i16 = 1;
    /// goes at once, because another digit takes its place
    pub const GOES: i16 = 2;
}

const VISIBLE: u32 = 2;
/// Distances from the eye.
const PLACE: i32 = 1200;
const GONE: i32 = 8000;
const STEPS_A_SECOND: i16 = 30;

const PAUSE: u32 = 0x4b226c;

pub(super) fn thing(m: &Mem, i: u32) -> Object {
    Object(m.u32(THINGS + 4 * i))
}

fn group_of(m: &Mem, first: u32) -> [Object; 3] {
    [0, 1, 2].map(|i| thing(m, first + i))
}

fn is_visible(m: &Mem, o: Object) -> bool {
    o.status(m) & VISIBLE != 0
}

fn hide(m: &mut Mem, o: Object) {
    let s = o.status(m) & !VISIBLE;
    o.set_status(m, s);
}

fn doing(m: &Mem, o: Object) -> i16 {
    m.i16(o.0 + 0x1e)
}

fn set_doing(m: &mut Mem, o: Object, what: i16, time: i16) {
    m.set_i16(o.0 + 0x1e, what);
    m.set_i16(o.0 + 0x22, time);
}

fn time(m: &Mem, o: Object) -> i16 {
    m.i16(o.0 + 0x22)
}

/// Where the part of a counter stands, in front of the picture.
fn seen_at(m: &Mem, o: Object) -> u32 {
    o.parts_address(m) + 0x94
}

/// The distance from the eye.
pub(super) fn distance_at(m: &Mem, o: Object) -> u32 {
    seen_at(m, o) + 0x1c
}

/// Puts a pattern into place `i`. `at_once`: it is there; else it comes from behind.
pub(super) fn show(w: &mut World, i: u32, o: Object, id: i16, at_once: bool) {
    const HAS_MODEL: u8 = 2;
    const WITHOUT_MODEL: u32 = 0x100;
    let m = &mut *w.m;
    if !change_into(m, o, id) {
        return;
    }
    let models = o.models(m);
    if models == 0 {
        o.change_state(m, 0, WITHOUT_MODEL);
        return;
    }
    let part = Part::take(m).expect("no part is left in the store").0;
    o.set_parts_address(m, part);
    let entry = m.u32(models + 8);
    let block = m.u32(part + 0x10);
    if m.u8(entry + 10) & HAS_MODEL != 0 {
        let kind = m.u16(part + 8) | 2;
        m.set_u16(part + 8, kind);
        for at in [4, 0x24] {
            set_placement(m, block + at, &Placement { turn: Turn::NONE, at: Point::default() });
        }
        m.set_u32(block, 0);
        m.set_u32(block + 0x4c, 0);
        m.set_u32(block + 0x48, o.0 + 0x7c);
        let mesh = m.u32(entry + 0x54);
        m.set_u32(part + 0x14, mesh);
    }
    o.set_placed(m, 0);
    m.set_u32(part + 0x0c, 0);
    let (x, y) = (m.i16(PLACES + 4 * i) as i32, m.i16(PLACES + 4 * i + 2) as i32);
    let z = if at_once { PLACE } else { GONE };
    set_placement(m, part + 0x94, &Placement { turn: Turn::NONE, at: Point::new(x, y, z) });
    if at_once {
        set_doing(m, o, doing::STAYS, 60);
    } else {
        set_doing(m, o, doing::COMES, 0);
    }
}

pub(super) fn pattern(m: &Mem, i: u32) -> i16 {
    m.i16(PATTERNS + 2 * i)
}

/// Shows a number of two digits behind its sign. True when the new last digit has just been put there: then the count goes one on.
pub fn show_number(w: &mut World, first: u32, number: u16, at_once: bool) -> bool {
    let number = number % 100;
    let digit = |m: &Mem, n: u16| m.i16(DIGITS + 2 * n as u32);
    let (tens, ones) = (digit(w.m, number / 10), digit(w.m, number % 10));
    let [sign, left, right] = group_of(w.m, first);
    let come_back = |m: &mut Mem, o: Object| {
        if doing(m, o) == doing::STAYS && time(m, o) == 0 {
            m.set_i16(o.0 + 0x1e, doing::COMES);
        }
    };

    if !is_visible(w.m, sign) {
        let id = pattern(w.m, first);
        show(w, first, sign, id, at_once);
    } else {
        come_back(w.m, sign);
    }

    if !is_visible(w.m, left) {
        show(w, first + 1, left, tens, at_once);
    } else if doing(w.m, left) == doing::GOES || left.id(w.m) as i32 == tens as i32 || w.m.i32(distance_at(w.m, right)) > PLACE {
        come_back(w.m, left);
    } else {
        set_doing(w.m, left, doing::GOES, 0);
        let z = w.m.i32(distance_at(w.m, right));
        let at = distance_at(w.m, left);
        w.m.set_i32(at, z);
    }

    if !is_visible(w.m, right) {
        show(w, first + 2, right, ones, at_once);
        return true;
    }
    if right.id(w.m) as i32 != ones as i32 {
        set_doing(w.m, right, doing::GOES, 0);
    } else {
        come_back(w.m, right);
    }
    false
}

/// One step of a group: coming, staying, flying away. The three keep together.
pub fn move_group(m: &mut Mem, first: u32, speed: i32) {
    const TOGETHER: i16 = 41;
    let things = group_of(m, first);
    let [sign, left, right] = things;
    if !is_visible(m, sign) {
        return;
    }
    if doing(m, left) == doing::STAYS {
        if doing(m, right) == doing::STAYS {
            let t = time(m, left);
            m.set_i16(sign.0 + 0x22, t);
        } else {
            m.set_i16(sign.0 + 0x22, TOGETHER);
            m.set_i16(left.0 + 0x22, TOGETHER);
        }
    } else if doing(m, sign) == doing::STAYS && doing(m, left) == doing::COMES {
        m.set_i16(sign.0 + 0x22, TOGETHER);
    }
    for o in things {
        let t = time(m, o);
        if t != 0 {
            m.set_i16(o.0 + 0x22, t.wrapping_sub(1));
            continue;
        }
        let at = distance_at(m, o);
        let z = m.i32(at);
        match doing(m, o) {
            doing::STAYS => {
                let z = (z >> 2).wrapping_add(200).wrapping_add(z);
                m.set_i32(at, z);
                if z > GONE {
                    hide(m, o);
                }
            }
            doing::COMES => {
                let z = z.wrapping_sub(z >> 2).wrapping_sub(speed);
                m.set_i32(at, z);
                if z < PLACE {
                    set_doing(m, o, doing::STAYS, 40);
                    m.set_i32(at, PLACE);
                }
            }
            doing::GOES => {
                hide(m, o);
                m.set_i32(at, 0);
            }
            _ => {}
        }
    }
}

/// Bugs' energy: three pictures, each whole, half or empty.
pub fn show_energy(w: &mut World, first: u32, at_once: bool) {
    let energy = w.m.u8(0x4b3730) as i32;
    let most = w.m.u8(game(w.m) + 0x10042) as i32;
    for (i, half) in (0..most).step_by(2).enumerate() {
        assert!(i < 3, "there is room for three pictures of energy, not for {most} halves");
        let look = match energy - half {
            n if n >= 2 => 0,
            1 => 1,
            _ => 2,
        };
        let i = i as u32;
        let (o, id) = (thing(w.m, first + i), pattern(w.m, first + look));
        show(w, first + i, o, id, at_once);
    }
}

/// The strength of an enemy: a turning picture and a bar that gets shorter.
pub fn strength_bar(w: &mut World, first: u32) {
    const STRENGTH: u32 = 0x4b2261;
    const SHOWN: u32 = 0x4b322a;
    const ANGLE: u32 = 0x4b3b78;
    let things = group_of(w.m, first);
    let [picture, bar, _] = things;
    let strength = w.m.u8(STRENGTH);
    let mut shown = w.m.u8(SHOWN);
    if strength == 0 && shown == 0 {
        if is_visible(w.m, picture) {
            things.into_iter().for_each(|o| hide(w.m, o));
        }
        return;
    }
    if shown == 0 {
        shown = strength;
    }
    shown = if shown < strength { shown + 1 } else if strength < shown { shown - 1 } else { shown };
    w.m.set_u8(SHOWN, shown);
    if !is_visible(w.m, picture) {
        let ids = [0, 1, 2].map(|i| pattern(w.m, first + i));
        for i in 0..3 {
            show(w, first + i, things[i as usize], ids[i as usize], true);
        }
        w.m.set_i16(ANGLE, 0);
    } else {
        let angle = w.m.i16(ANGLE).wrapping_add(0x50);
        let angle = if angle > 0xfff { angle - 0x1000 } else { angle };
        w.m.set_i16(ANGLE, angle);
        let at = seen_at(w.m, picture);
        set_turn(w.m, at, &Turn::NONE.then_y(angle as i32));
        let at = seen_at(w.m, bar);
        set_turn(w.m, at, &Turn::NONE);
    }
    let at = seen_at(w.m, bar);
    let shorter = turn(w.m, at).scaled(Point::new(0x1000 - 0x20 * shown as i32, 0x1000, 0x1000));
    set_turn(w.m, at, &shorter);
}

/// A clock with two hands; `left`: steps, none = away with it.
pub fn clock(w: &mut World, first: u32, left: Option<i32>) {
    let things = group_of(w.m, first);
    let Some(left) = left else {
        things.into_iter().for_each(|o| hide(w.m, o));
        return;
    };
    if !is_visible(w.m, things[0]) {
        let ids = [0, 1, 2].map(|i| pattern(w.m, first + i));
        for i in 0..3 {
            show(w, first + i, things[i as usize], ids[i as usize], true);
        }
    }
    // One hand goes around in 32 seconds, the other in 256.
    for (o, around, kept) in [(things[0], 0x3c0, 0x4b3b7c), (things[1], 0x1e00, 0x4b3b80)] {
        let angle = left.wrapping_mul(0x1000) / around + 0x800;
        let angle = if angle > 0xfff { angle & 0xfff } else { angle };
        w.m.set_i32(kept, angle);
        let at = seen_at(w.m, o);
        set_turn(w.m, at, &Turn::NONE.then_z(angle));
    }
}

fn game(m: &Mem) -> u32 {
    m.u32(0x52fd00)
}

/// A number of the game and how much of it the counter shows already. 255 = nothing yet: then it is there at once.
fn count(w: &mut World, first: u32, shown_at: u32, value_at: u32, most: Option<u8>, only_up: bool) {
    const NOTHING: u8 = 0xff;
    let mut value = w.m.u8(value_at);
    let mut shown = w.m.u8(shown_at);
    if value != shown {
        if let Some(most) = most.filter(|&most| value > most) {
            value = most;
            w.m.set_u8(value_at, value);
        }
        let at_once = shown == NOTHING;
        let next = if at_once {
            shown = value;
            w.m.set_u8(shown_at, shown);
            value as u16
        } else if shown < value || only_up {
            shown as u16 + 1
        } else if value < shown {
            (shown as u16).wrapping_sub(1)
        } else {
            shown as u16
        };
        if show_number(w, first, next, at_once) {
            let value = w.m.u8(value_at);
            if shown < value || only_up && shown != value {
                shown = shown.wrapping_add(1);
                shown = most.map_or(shown, |most| shown.min(most));
            } else if value < shown {
                shown -= 1;
            }
            w.m.set_u8(shown_at, shown);
        }
    }
    // Only the collected things hurry when there are many.
    let hurry = if most.is_some() && shown < w.m.u8(value_at) { (w.m.u8(value_at) - shown) as i32 } else { 1 };
    move_group(w.m, first, 200 * hurry);
}

/// One of the four clocks a script can start: where it asks for one, where it can read what is left, and the steps.
fn run_clock(w: &mut World, asked: u32, left: u32, steps_at: u32, rounded_up: bool) {
    const STOP: u8 = 0xff;
    const SCENE: u32 = 0x100;
    let g = game(w.m);
    let seconds = w.m.u8(g + asked);
    if seconds != 0 {
        let steps = if seconds == STOP { 1 } else { seconds as i16 * STEPS_A_SECOND };
        w.m.set_i16(steps_at, steps);
        w.m.set_u8(g + asked, 0);
    }
    let mut steps = w.m.i16(steps_at);
    if steps == 0 {
        return;
    }
    if w.m.u8(PAUSE) == 0 && w.m.u32(0x4b3940) & SCENE == 0 {
        steps = steps.wrapping_sub(1);
        w.m.set_i16(steps_at, steps);
    }
    let shown = if steps == 0 { 0 } else { (steps / STEPS_A_SECOND) as u8 + rounded_up as u8 };
    clock(w, group::CLOCK, (steps != 0).then_some(steps as i32));
    w.m.set_u8(g + left, shown);
}

fn sign(w: &mut World, i: u32, on: bool) {
    let o = thing(w.m, i);
    if !on {
        hide(w.m, o);
    } else if !is_visible(w.m, o) {
        let id = pattern(w.m, i);
        show(w, i, o, id, true);
    }
}

/// One step of all counters.
pub fn step(w: &mut World) {
    const ENERGY_SHOWN: u32 = 0x4b3730;
    const DIES_OF: u32 = 0x4b39d8;
    const DIES_OF_USUALLY: u32 = 0x4b2370;
    const CAUGHT: u32 = 0x100_0000;
    const WITHOUT_COUNTERS: u32 = 3;
    let g = game(w.m);
    let energy_at = g + 0x10041;
    if w.m.u32(g + 0x10000) == WITHOUT_COUNTERS || w.m.i16(0x4b39bc) != 0 || w.m.u8(PAUSE) != 0 {
        let energy = w.m.u8(energy_at);
        w.m.set_u8(ENERGY_SHOWN, energy);
        w.m.set_i32(DIES_OF, 0);
        return;
    }

    let variables = g + 0x10040;
    count(w, group::COLLECTED, 0x4b3a9f, variables + 3, Some(99), false);
    let first = variables + w.m.u8(g + 0x100f6) as u32;
    count(w, group::FIRST_OF_LEVEL, 0x4b39fc, first, None, false);
    let second = variables + w.m.u8(g + 0x100f8) as u32;
    count(w, group::SECOND_OF_LEVEL, 0x4b316c, second, None, true);

    let shown = w.m.u8(ENERGY_SHOWN);
    if w.m.u8(energy_at) != shown {
        if (w.m.u8(energy_at) as i8) < 1 && !Object::player(w.m).is(w.m, CAUGHT) {
            w.m.set_u8(energy_at, 0);
            let how = match w.m.i32(DIES_OF) {
                0 => w.m.i32(DIES_OF_USUALLY),
                how => how,
            };
            crate::gen::f_00437b90(w.m, w.sim, w.out, how as u16, 0);
        }
        let energy = w.m.u8(energy_at);
        w.m.set_u8(ENERGY_SHOWN, energy);
        show_energy(w, group::ENERGY, shown == 0xff);
    }
    move_group(w.m, group::ENERGY, 200);

    if w.m.u8(g + 0x100d0) == 0 {
        w.m.set_u8(0x4b322a, 0);
        group_of(w.m, group::STRENGTH).into_iter().for_each(|o| hide(w.m, o));
    } else {
        strength_bar(w, group::STRENGTH);
    }
    run_clock(w, 0x10049, 0x1004a, 0x4b39be, false);
    run_clock(w, 0x1004b, 0x1004c, 0x4b3648, true);
    run_clock(w, 0x10070, 0x10071, 0x4b3168, true);
    run_clock(w, 0x10072, 0x10073, 0x4b3654, true);
    let (signs, more) = (w.m.u8(g + 0x10048), w.m.u8(g + 0x1006d));
    sign(w, group::SIGN, signs & 0x80 != 0);
    sign(w, group::SIGN + 2, more & 2 != 0);
    sign(w, group::SIGN + 1, more & 4 != 0);
    w.m.set_i32(DIES_OF, 0);
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIRST: u32 = 0x10_0000;

    /// A group whose three things have a part each, all visible at their place.
    fn group() -> (Mem, [Object; 3]) {
        let mut m = Mem::default();
        m.add(0x4b2000, vec![0; 0x2000]);
        m.add(FIRST, vec![0; 0x3000]);
        let things = [0, 1, 2].map(|i| Object(FIRST + 0x400 * i));
        for (i, o) in things.into_iter().enumerate() {
            m.set_u32(THINGS + 4 * i as u32, o.0);
            o.set_status(&mut m, VISIBLE);
            o.set_parts_address(&mut m, FIRST + 0x2000 + 0x100 * i as u32);
            let at = distance_at(&m, o);
            m.set_i32(at, PLACE);
        }
        (m, things)
    }

    #[test]
    fn a_group_flies_away_when_its_time_is_over() {
        let (mut m, things) = group();
        things.map(|o| set_doing(&mut m, o, doing::STAYS, 1));
        move_group(&mut m, 0, 200);
        assert_eq!(m.i32(distance_at(&m, things[2])), PLACE);
        move_group(&mut m, 0, 200);
        assert_eq!(m.i32(distance_at(&m, things[2])), 1700);
        for _ in 0..8 {
            move_group(&mut m, 0, 200);
        }
        assert!(things.iter().all(|&o| !is_visible(&m, o)));
    }

    #[test]
    fn the_sign_waits_for_the_digits() {
        let (mut m, [sign, left, right]) = group();
        set_doing(&mut m, sign, doing::STAYS, 1);
        set_doing(&mut m, left, doing::STAYS, 1);
        set_doing(&mut m, right, doing::COMES, 0);
        m.set_i32(FIRST + 0x2200 + 0x94 + 0x1c, 4000);
        move_group(&mut m, 0, 200);
        assert_eq!((time(&m, sign), time(&m, left)), (40, 40));
        assert_eq!(m.i32(distance_at(&m, right)), 2800);
        move_group(&mut m, 0, 200);
        move_group(&mut m, 0, 200);
        move_group(&mut m, 0, 200);
        assert_eq!((m.i32(distance_at(&m, right)), doing(&m, right), time(&m, right)), (PLACE, doing::STAYS, 40));
    }
}
