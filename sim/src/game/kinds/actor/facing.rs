//! An actor turns to Bugs or to another thing, or away from it.
use super::super::super::maths::{angle_of, Point, Short};
use super::super::super::object::Object;
use super::super::super::script::conditions_objects::turn_towards;
use super::super::trigger::thing_with;
use super::states::Move;
use super::{does, how, Actor};
use crate::mem::Mem;

/// Where the upright angle lies in a shape, and where a block names its shape.
const ANGLE_Y: u32 = 0x12;
const SHAPE: u32 = 0x44;

/// Whom its move is about.
fn somebody(m: &Mem, now: Move) -> Option<Object> {
    if now.does(m) & does::TO_THING != 0 {
        thing_with(m, now.target(m) as i32 as u32)
    } else {
        Some(Object::player(m)).filter(|bugs| bugs.0 != 0)
    }
}

pub(super) fn turn_to_somebody(m: &mut Mem, o: Object, now: Move, wish: &mut Short) {
    const ANY: u32 = does::FACES | does::TURNS | does::TO_THING | does::TURNS_AWAY;
    let what = now.does(m);
    if what & ANY == 0 {
        return;
    }
    let Some(other) = somebody(m, now) else { return };
    let (here, there) = (o.at(m), other.at(m));
    let turns_away = what & does::TURNS_AWAY != 0;
    if what & does::HOVERS != 0 && !turns_away {
        let head = other.box_high(m).y;
        wish.y = wish.y.wrapping_add(towards_height(there.minus(here), head));
    }
    let (from, to) = if turns_away { (there, here) } else { (here, there) };
    // The angle belongs to the shape the thing has now, and that one may hang on something that is turned itself.
    let shape = o.shape_address(m) + ANGLE_Y;
    let outer = match o.shape_parent(m) {
        0 => 0,
        block => m.i16(m.u32(block + SHAPE) + ANGLE_Y),
    };
    let angle = m.i16(shape);
    let new = if what & does::FACES != 0 {
        let way = to.minus(from);
        (angle_of(way.x, way.z) as i16).wrapping_sub(outer)
    } else {
        let left = turn_towards(from, to, angle.wrapping_add(outer));
        angle.wrapping_add(part_of_turn(left, now.how(m), Actor(o.0).turning(m)))
    };
    m.set_i16(shape, new);
}

/// Something that flies comes up or down to a place a little below the other's head, the quicker the nearer it is.
fn towards_height(way: Point, head: i16) -> i16 {
    const BELOW: i32 = 50;
    const NEAR: i32 = 0x1000;
    let way = Point { y: way.y.wrapping_add(head as i32).wrapping_add(BELOW), ..way };
    let length = way.rough_length();
    if length < NEAR { (way.y.wrapping_mul(NEAR.wrapping_sub(length)) >> 16) as i16 } else { 0 }
}

/// How much of the turn that is left is done in this step. `turning` is the thing's own number: the same angle in every step, or how often the
/// rest is halved.
fn part_of_turn(left: i32, how: u32, turning: i16) -> i16 {
    const USUAL: u32 = 4;
    if how & how::TURNS_EVENLY != 0 {
        let step = turning as i32;
        // The last bit of the way, shorter than a step, is not gone.
        return if left < 0 && left < -step {
            turning.wrapping_neg()
        } else if left > step {
            turning
        } else {
            0
        };
    }
    if how & how::TURNS_FAST != 0 {
        return (left >> 1) as i16;
    }
    let halved = if turning == 0 { USUAL } else { turning as u32 };
    match left.wrapping_shr(halved) {
        0 => left as i16,
        part => part as i16,
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::super::script::tests::{memory, BUGS, SCRIPT, THING};
    use super::*;

    #[test]
    fn parts_of_a_turn() {
        for (left, how, turning, part) in [
            (320, 0, 0, 20),
            (15, 0, 0, 15),
            (-1, 0, 0, -1),
            (320, 0, 2, 80),
            (321, how::TURNS_FAST, 2, 160),
            (320, how::TURNS_EVENLY, 7, 7),
            (-320, how::TURNS_EVENLY, 7, -7),
            (-7, how::TURNS_EVENLY, 7, 0),
        ] {
            assert_eq!(part_of_turn(left, how, turning), part, "{left} {how:#x} {turning}");
        }
    }

    #[test]
    fn to_bugs_or_away_from_him() {
        const NOW: Move = Move(SCRIPT.0 + 0x100);
        let mut m = memory();
        BUGS.set_at(&mut m, Point::new(50, 0, 0));
        for (what, angle) in [(0, 7), (does::FACES, 0x400), (does::TURNS, 7 + (0x3f9 >> 4)), (does::FACES | does::TURNS_AWAY, -0x400)] {
            NOW.set_does(&mut m, what);
            THING.set_angles(&mut m, Short::new(0, 7, 0));
            turn_to_somebody(&mut m, THING, NOW, &mut Short::default());
            assert_eq!(THING.angles(&m).y, angle);
        }
    }

    #[test]
    fn a_bird_comes_down_to_the_head() {
        assert_eq!(towards_height(Point::new(0, 1000, 0), -50), (1000 * (0x1000 - 1000) >> 16) as i16);
        assert_eq!(towards_height(Point::new(5000, 1000, 0), -50), 0);
    }
}
