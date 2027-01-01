//! An actor's way leads into another thing: it goes around it, hits it, steps on it, bumps into it or gets into its hand.
use super::super::super::contact::{push_out, traits};
use super::super::super::floor::{ground_at, mark as floor_mark};
use super::super::super::maths::{angle_of, Point, Short};
use super::super::super::object::{shape, state, Object};
use super::blows::run_into;
use super::going::{in_level, Going};
use super::riding::{get_into_hand, get_on_top};
use super::states::Move;
use super::{does, how, kept, mark, note_meeting, Actor, RIDES};
use crate::helpers::rand;
use crate::mem::Mem;

pub(super) fn meet_things(m: &mut Mem, o: Object, now: Move, going: &mut Going) {
    const IN_THE_WAY: u32 = 0x2_0108;
    // A fault of the original: the way is three long numbers, and it hands them over as three short ones. So the question is asked with x, with
    // the upper half of x (0 or -1) for the height, and with the height in the place of z.
    let way = going.way;
    let mut left = Short::new(way.x as i16, (way.x >> 16) as i16, way.y as i16);
    let Some(other) = push_out(m, o, &mut left, IN_THE_WAY) else { return };
    note_meeting(m, o, other);

    let is_solid = other.traits(m) & traits::FIRST != 0;
    if now.how(m) & how::GETS_ON != 0 && now.target(m) as i32 == other.id(m) as i32 && !is_solid {
        get_into_hand(m, o, other);
        going.got_on = true;
    }
    run_into(m, o, now, other);
    let steps_on = is_solid && may_ride(m, o, now) && left.y > TOO_HIGH;
    if steps_on && is_free_to_ride(m, o, other) {
        get_on_top(m, o, other);
        note_meeting(m, o, other);
        going.way.y = 0;
        going.got_on = true;
    }

    if other.traits(m) & traits::SOFT == 0 && o.carried_by_address(m) != other.0 {
        if now.does(m) & does::SLIDES == 0 {
            return go_around(m, o, now, other, left, steps_on, going);
        }
        bump(m, o, now, other, going);
    }
    touch(m, o, other);
}

/// Steps up to less than this.
const TOO_HIGH: i16 = -100;

fn touch(m: &mut Mem, o: Object, other: Object) {
    o.change_state(m, 0, mark::TOUCHED);
    other.change_state(m, 0, mark::TOUCHED);
}

fn may_ride(m: &Mem, o: Object, now: Move) -> bool {
    o.traits(m) & kept::RIDES != 0 || now.how(m) & how::RIDES != 0
}

/// Nobody carries it, it does not go up in a jump, and both have a body.
fn is_free_to_ride(m: &Mem, o: Object, other: Object) -> bool {
    let goes_up = o.is(m, state::JUMPS) && !o.is(m, mark::COMES_DOWN);
    o.carried_by_address(m) == 0 && !o.is(m, RIDES) && !goes_up && other.parts_address(m) != 0 && o.parts_address(m) != 0
}

/// The way that is left beside the other thing, or up onto it, if there is ground. Nobody goes around Bugs.
fn go_around(m: &mut Mem, o: Object, now: Move, other: Object, left: Short, steps_on: bool, going: &mut Going) {
    /// walls, and what stands in the way without being one
    const STOPS: u32 = traits::WALL | 0x100;
    if other == Object::player(m) {
        return;
    }
    let g = &mut going.ground;
    g.room = o.room(m);
    ground_at(m, &mut o.at(m).plus(Point::new(left.x as i32, 0, left.z as i32)), g);
    touch(m, o, other);
    let no_ground = floor_mark::BLOCKED | if now.does(m) & does::HOLES == 0 { floor_mark::HOLE } else { 0 };
    if g.has(no_ground) || o.traits(m) & traits::SOFT != 0 || other.traits(m) & STOPS == 0 {
        return;
    }
    if steps_on && o.carried_by_address(m) == 0 {
        going.way.y = going.way.y.wrapping_add(left.y as i32);
    } else {
        (going.way.x, going.way.z) = (left.x as i32, left.z as i32);
    }
}

/// Two sledges: both turn away from each other, this one by chance a little more, and slide off at full speed.
fn bump(m: &mut Mem, o: Object, now: Move, other: Object, going: &mut Going) {
    const FULL_SPEED: i16 = 0x1000;
    const HALF_TURN: i16 = 0x800;
    const CHANCE: u32 = 0x1ff;
    let apart = o.at(m).short().minus(other.at(m).short());
    let away = angle_of(apart.x as i32, apart.z as i32);
    look(m, other, (away as i16).wrapping_add(HALF_TURN));
    Actor(other.0).set_slide(m, FULL_SPEED);
    let away = away.wrapping_add((rand(m) & CHANCE) as i32);
    look(m, o, away as i16);
    Actor(o.0).set_slide(m, FULL_SPEED);
    going.wish.z = now.speed(m);
    going.way = in_level(m, o, going.wish);
}

/// Turns a thing, and if it hangs on another one, its shape there as well.
fn look(m: &mut Mem, o: Object, direction: i16) {
    let carrier = Object(o.carried_by_address(m));
    if carrier.0 != 0 {
        let held = direction.wrapping_sub(carrier.angles(m).y);
        m.set_i16(o.0 + shape::HELD + 0x12, held);
    }
    let angles = o.angles(m);
    o.set_angles(m, Short { y: direction, ..angles });
}

#[cfg(test)]
mod tests {
    use super::super::super::super::script::tests::{memory, BUGS, THING};
    use super::*;

    #[test]
    fn one_that_goes_up_does_not_step_on_things() {
        let mut m = memory();
        for o in [THING, BUGS] {
            o.set_parts_address(&mut m, 1);
        }
        for (state, may) in [(0, true), (state::JUMPS, false), (state::JUMPS | mark::COMES_DOWN, true), (RIDES, false)] {
            THING.set_state(&mut m, state);
            assert_eq!(is_free_to_ride(&m, THING, BUGS), may);
        }
    }
}
