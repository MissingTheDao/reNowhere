//! Questions about the thing the script belongs to: its value, its timer, and how it and Bugs stand to each other.
use super::super::maths::{angle_of, Point, FULL_TURN};
use super::super::object::{point, Object};
use super::Script;
use crate::mem::Mem;

/// The steps of a second.
pub const SECOND: u16 = 30;
const MINUTE: u16 = 60 * SECOND;
/// Within this much to either side of its nose somebody faces a place: 58 degrees.
const FACES: i32 = 0x294;

/// 43, and 13 for the opposite.
pub fn carries_something(m: &Mem, o: Object) -> bool {
    o.carries_address(m) != 0
}

/// 58. The operand is never negative, here and below.
pub fn value_is(m: &Mem, o: Object, s: Script) -> bool {
    o.value(m) == s.operand(m) as i16
}

/// 59
pub fn value_is_more(m: &Mem, o: Object, s: Script) -> bool {
    o.value(m) > s.operand(m) as i16
}

/// 60
pub fn value_is_less(m: &Mem, o: Object, s: Script) -> bool {
    o.value(m) < s.operand(m) as i16
}

/// 74, and 75 for the opposite.
pub fn is_in_room(m: &Mem, o: Object, s: Script) -> bool {
    o.room(m) == s.operand(m) as i16
}

/// Full seconds on the timer: 24 less, 25 more than the long operand.
pub fn seconds(m: &Mem, o: Object) -> u16 {
    o.timer(m) / SECOND
}

/// Full minutes on the timer: 27 less, 28 more than, 29 equal to the long operand.
pub fn minutes(m: &Mem, o: Object) -> u16 {
    o.timer(m) / MINUTE
}

/// For 26, which holds in a single step only; 29 holds for a whole minute.
pub fn a_second_begins(m: &Mem, o: Object) -> bool {
    o.timer(m) % SECOND == 0
}

/// 50: the thing looks in a direction between the two operands, both excluded. 256 are a full turn.
pub fn looks_between(m: &Mem, o: Object, s: Script) -> bool {
    let direction = (o.angles(m).y as i32 % FULL_TURN) >> 4;
    let direction = if direction < 0 { direction + 0x100 } else { direction };
    (s.operand(m) as i32) < direction && direction < s.variable(m) as i32
}

fn from_zero(angle: i32) -> i32 {
    if angle < 0 { angle + FULL_TURN } else { angle }
}

/// How far somebody at `from` who looks along `facing` has to turn to look at `to`: more than -2048, up to 2048.
pub fn turn_towards(from: Point, to: Point, facing: i16) -> i32 {
    let way = to.minus(from);
    let turn = from_zero(from_zero(angle_of(way.x, way.z)) - from_zero(facing as i32 % FULL_TURN));
    if turn > FULL_TURN / 2 { turn - FULL_TURN } else { turn }
}

fn is_ahead(turn: i32) -> bool {
    turn.abs() < FACES
}

/// From Bugs' nose to the direction that leads from the thing to him and beyond.
fn away_from_thing(m: &Mem, o: Object) -> i32 {
    let bugs = point(m, m.u32(0x4b3724));
    turn_towards(o.at(m), bugs, Object::player(m).angles(m).y)
}

/// From the thing's nose to Bugs.
pub fn towards_player(m: &Mem, o: Object) -> i32 {
    turn_towards(o.at(m), Object::player(m).at(m), o.angles(m).y)
}

/// Bugs looks away from the thing: 18 with a side, 17 for the opposite with a side.
pub fn player_has_his_back_to(m: &Mem, o: Object) -> bool {
    is_ahead(away_from_thing(m, o))
}

/// The thing looks at Bugs: 19 with a side, 20 for the opposite with a side.
pub fn faces_player(m: &Mem, o: Object) -> bool {
    is_ahead(towards_player(m, o))
}

/// The side these four conditions also ask for.
pub struct Side(i32);

impl Side {
    pub fn of_player_view(m: &Mem, o: Object) -> Side {
        Side(away_from_thing(m, o))
    }

    pub fn of_thing_view(m: &Mem, o: Object) -> Side {
        Side(towards_player(m, o))
    }

    /// Operand 1: not to the positive side; 2: not to the negative side; anything else: both will do.
    pub fn allowed(&self, m: &Mem, s: Script) -> bool {
        match s.operand(m) {
            1 => self.0 <= 0,
            2 => self.0 >= 0,
            _ => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::maths::Short;
    use super::super::tests::{ask, memory, BUGS, THING};
    use super::*;

    #[test]
    fn times() {
        let mut m = memory();
        THING.set_timer(&mut m, 0x9000); // 36864 steps: 1228 seconds and a bit, 20 minutes
        assert!(ask(&mut m, 22, 0xff, 0x7f) && !ask(&mut m, 21, 0xff, 0x7f));
        assert!(ask(&mut m, 23, 0x00, 0x90) && !ask(&mut m, 23, 0x90, 0x00));
        let [low, high] = 1228u16.to_le_bytes();
        assert!(!ask(&mut m, 24, low, high) && !ask(&mut m, 25, low, high) && !ask(&mut m, 26, low, high));
        assert!(ask(&mut m, 24, low + 1, high) && ask(&mut m, 25, low - 1, high));
        assert!(ask(&mut m, 29, 20, 0) && ask(&mut m, 27, 21, 0) && ask(&mut m, 28, 19, 0));
        THING.set_timer(&mut m, 1228 * 30);
        assert!(ask(&mut m, 26, low, high));
    }

    #[test]
    fn a_negative_value_is_less() {
        let mut m = memory();
        THING.set_value(&mut m, -1);
        assert!(ask(&mut m, 60, 0, 0) && !ask(&mut m, 59, 0, 0) && !ask(&mut m, 58, 255, 0));
    }

    #[test]
    fn directions_between() {
        let mut m = memory();
        THING.set_angles(&mut m, Short::new(0, -0x400, 0)); // three quarters of a turn: 192 of 256
        assert!(ask(&mut m, 50, 191, 193));
        assert!(!ask(&mut m, 50, 192, 193) && !ask(&mut m, 50, 191, 192));
    }

    #[test]
    fn who_looks_at_whom() {
        let mut m = memory();
        BUGS.set_at(&mut m, Point::new(0, 0, 1000)); // straight ahead of the thing
        assert!(ask(&mut m, 19, 0, 0) && !ask(&mut m, 20, 0, 0));
        assert!(ask(&mut m, 18, 0, 0) && !ask(&mut m, 17, 0, 0)); // Bugs looks along the same way: on, away from it
        BUGS.set_angles(&mut m, Short::new(0, 0x800, 0)); // now he has turned round
        assert!(!ask(&mut m, 18, 0, 0) && ask(&mut m, 17, 0, 0));

        THING.set_angles(&mut m, Short::new(0, 0x100, 0)); // Bugs is 256 to the negative side of its nose
        assert!(ask(&mut m, 19, 1, 0) && !ask(&mut m, 19, 2, 0));
        THING.set_angles(&mut m, Short::new(0, -0x400, 0)); // and now 1024 to the positive side
        assert!(!ask(&mut m, 19, 0, 0));
        assert!(!ask(&mut m, 20, 1, 0) && ask(&mut m, 20, 2, 0));
    }
}
