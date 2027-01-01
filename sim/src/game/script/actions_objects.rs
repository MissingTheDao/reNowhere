//! What scripts do with the thing they belong to.
use super::super::moving::place_block;
use super::super::object::{shape, Object};
use super::conditions_objects::{seconds, towards_player};
use super::fields::{fixed, game, saved};
use super::variables::Store;
use super::Script;
use crate::mem::Mem;

/// Bits of `Object::state`.
mod bits {
    /// it goes at the end of the step
    pub const GOES: u32 = 0x100;
    pub const CARRIED_ON_THE_WAY: u32 = 0x800;
    pub const LET_GO: u32 = 0x1000;
    /// a platform that takes Bugs along with it, and one that does not
    pub const TAKES_ALONG: u32 = 0x20_0000;
    pub const LEAVES_BEHIND: u32 = 0x40_0000;
}

/// Bits of `Object::state_2`.
const STAYS_WITHOUT_CARRIER: u32 = 0x400;

/// Bits of `Object::wake_rules`.
const ALWAYS_AWAKE: u16 = 0x40;

/// Bits of `Object::animation_marks`.
const STOPPED: u32 = 0x10;

/// 1; 2 also counts up one of the level's variables, 24 two of them.
pub fn remove(m: &mut Mem, o: Object) {
    o.change_state(m, 0, bits::GOES);
}

/// 50: the first thing with this number goes. With 255 all texts go.
pub fn remove_others(m: &mut Mem, s: Script) {
    const ALL_TEXTS: u16 = 0xff;
    const TEXT: i16 = 0x20;
    const FIRST: u32 = 0x4b3740;
    let number = s.argument(m);
    let mut next = m.u32(FIRST);
    while next != 0 {
        let o = Object(next);
        if number == ALL_TEXTS {
            if o.kind(m) == TEXT {
                remove(m, o);
            }
        } else if o.id(m) == number {
            remove(m, o);
            return;
        }
        next = o.next_active(m);
    }
}

/// 29: takes one off a variable of the level every two seconds, until it is 0.
pub fn count_down_every_two_seconds(m: &mut Mem, o: Object, s: Script) {
    let variable = s.target(m);
    if Store::Level.get(m, variable) != 0 && seconds(m, o) > 1 {
        Store::Level.subtract(m, variable, 1);
        o.set_timer(m, 0);
    }
}

/// 30 yes, 31 no: a platform takes Bugs along when it moves.
pub fn carries_player_along(m: &mut Mem, o: Object, yes: bool) {
    let (off, on) = if yes { (bits::LEAVES_BEHIND, bits::TAKES_ALONG) } else { (bits::TAKES_ALONG, bits::LEAVES_BEHIND) };
    o.change_state(m, off, on);
}

/// 64 yes, 32 no: the thing takes part in the level wherever Bugs is.
pub fn stay_awake(m: &mut Mem, o: Object, yes: bool) {
    let rules = o.wake_rules(m) & !ALWAYS_AWAKE;
    o.set_wake_rules(m, if yes { rules | ALWAYS_AWAKE } else { rules });
}

/// 33: lets go what the thing carries, where it is now, with the thing's room and angles.
pub fn let_go(m: &mut Mem, o: Object) {
    use super::super::object::state::FLOATS;
    use super::conditions_player::bits::RIDES;
    let carried = Object(o.carries_address(m));
    if carried.0 == 0 {
        return;
    }
    carried.change_state(m, FLOATS | RIDES | bits::CARRIED_ON_THE_WAY, bits::LET_GO);
    carried.set_shape_parent(m, 0);
    carried.set_shape_address(m, carried.0 + shape::OWN);
    let (room, angles) = (o.room(m), o.angles(m));
    carried.set_room(m, room);
    carried.set_angles(m, angles);
    carried.set_carried_by_address(m, 0);
    place_block(m, carried.0 + 0x7c);
    o.set_carries_address(m, 0);
}

/// 63: what the thing carries goes for good.
pub fn use_up_carried(m: &mut Mem, o: Object) {
    let carried = Object(o.carries_address(m));
    if carried.0 == 0 {
        return;
    }
    remove(m, carried);
    if carried.carried_by_address(m) == o.0 {
        carried.set_carried_by_address(m, 0);
    }
    o.set_carries_address(m, 0);
}

/// Turns the thing in the shape it has now, which is another one while it is carried.
fn turn_by(m: &mut Mem, o: Object, by: i16) {
    let angle = o.shape_address(m).wrapping_add(0x12);
    let new = m.i16(angle).wrapping_add(by);
    m.set_i16(angle, new);
    place_block(m, o.0 + 0x7c);
}

/// How far a turn goes in this step when the stick decides, for a full `amount`.
fn by_stick(m: &Mem, amount: i32) -> i16 {
    let stick = m.i16(game(m) + saved::STICK_X) as i32;
    (amount.wrapping_mul(stick).wrapping_mul(m.i32(fixed::STEP_TIME)) >> 7) as i16
}

/// Argument and target as one angle, the argument in 256ths of a full turn.
fn angle_of_script(m: &Mem, s: Script) -> i32 {
    ((s.argument(m) as i32) << 4) + s.target(m) as i32
}

/// 38
pub fn turn(m: &mut Mem, o: Object, s: Script) {
    let by = angle_of_script(m, s);
    turn_by(m, o, by as i16);
}

/// 53: the variable of the level has a sign.
pub fn turn_by_variable(m: &mut Mem, o: Object, s: Script) {
    let by = Store::Level.get_signed(m, s.target(m));
    turn_by(m, o, by as i16);
}

/// 75
pub fn turn_with_stick(m: &mut Mem, o: Object, s: Script) {
    let by = by_stick(m, angle_of_script(m, s));
    turn_by(m, o, by);
}

/// 76
pub fn turn_by_variable_with_stick(m: &mut Mem, o: Object, s: Script) {
    let by = by_stick(m, Store::Level.get_signed(m, s.target(m)) as i32);
    turn_by(m, o, by);
}

/// 45: only the lower half of the value fits.
pub fn value_to_variable(m: &mut Mem, o: Object, s: Script) {
    let (variable, value) = (s.target(m), o.value(m) as u8);
    Store::Level.set(m, variable, value);
}

/// 46: the value is never negative after it.
pub fn value_from_variable(m: &mut Mem, o: Object, s: Script) {
    let value = Store::Level.get(m, s.target(m));
    o.set_value(m, value as i16);
}

/// 54 yes, 55 no.
pub fn stop_animation(m: &mut Mem, o: Object, yes: bool) {
    let marks = o.animation_marks(m) & !STOPPED;
    o.set_animation_marks(m, if yes { marks | STOPPED } else { marks });
}

/// 56: a wheel that lifts its thing stands still, and where the thing is now is where it begins.
pub fn stop_wheel(m: &mut Mem, o: Object) {
    const SPEED: u32 = 0x4b3b8c;
    const ANGLE: u32 = 0x4b3c44;
    m.set_i32(SPEED, 0);
    m.set_i32(ANGLE, 0);
    o.set_wheel_way(m, 0);
    let height = o.at(m).y as i16;
    o.set_wheel_start(m, height);
}

/// 87: the thing stays in the level when the one that carries it goes.
pub fn stay_without_carrier(m: &mut Mem, o: Object) {
    let state = o.state_2(m) | STAYS_WITHOUT_CARRIER;
    o.set_state_2(m, state);
}

/// 89: how far the thing would have to turn to look at Bugs, into a variable of the level. A full turn is 256, one side is negative.
pub fn direction_to_variable(m: &mut Mem, o: Object, s: Script) {
    let (variable, turn) = (s.target(m), towards_player(m, o) >> 4);
    Store::Level.set(m, variable, turn as u8);
}

#[cfg(test)]
mod tests {
    use super::super::super::maths::{Point, Short};
    use super::super::tests::{act, memory, BLOCK, BUGS, THING};
    use super::*;

    #[test]
    fn bits_go_on_and_off() {
        let mut m = memory();
        act(&mut m, 30, 0, 0);
        assert_eq!(THING.state(&m), 0x20_0000);
        act(&mut m, 31, 0, 0);
        assert_eq!(THING.state(&m), 0x40_0000);
        THING.set_wake_rules(&mut m, 3);
        act(&mut m, 64, 0, 0);
        assert_eq!(THING.wake_rules(&m), 0x43);
        act(&mut m, 32, 0, 0);
        assert_eq!(THING.wake_rules(&m), 3);
        act(&mut m, 54, 0, 0);
        assert_eq!(THING.animation_marks(&m), 0x10);
        act(&mut m, 55, 0, 0);
        assert_eq!(THING.animation_marks(&m), 0);
        act(&mut m, 87, 0, 0);
        assert_eq!(THING.state_2(&m), 0x400);
    }

    #[test]
    fn others_go() {
        let mut m = memory();
        m.set_u32(0x4b3740, THING.0);
        THING.set_next_active(&mut m, BUGS.0);
        for o in [THING, BUGS] {
            o.set_id(&mut m, 5);
            o.set_kind(&mut m, 0x20);
        }
        act(&mut m, 50, 5, 0);
        assert_eq!((THING.state(&m), BUGS.state(&m)), (0x100, 0));
        act(&mut m, 50, 255, 0);
        assert_eq!((THING.state(&m), BUGS.state(&m)), (0x100, 0x100));
    }

    #[test]
    fn two_seconds_are_needed() {
        let mut m = memory();
        Store::Level.set(&mut m, 30, 2);
        THING.set_timer(&mut m, 59);
        act(&mut m, 29, 0, 30);
        assert_eq!((Store::Level.get(&m, 30), THING.timer(&m)), (2, 59));
        THING.set_timer(&mut m, 60);
        act(&mut m, 29, 0, 30);
        assert_eq!((Store::Level.get(&m, 30), THING.timer(&m)), (1, 0));
    }

    #[test]
    fn turns() {
        let mut m = memory();
        act(&mut m, 38, 0x10, 5);
        assert_eq!(THING.angles(&m).y, 0x105);
        Store::Level.set(&mut m, 30, 0xff);
        act(&mut m, 53, 0, 30);
        assert_eq!(THING.angles(&m).y, 0x104);
        // half of the stick to the left, usual steps: 2 * -64 / 128 = -1 for each
        m.set_i16(BLOCK + saved::STICK_X, -64);
        m.set_i32(fixed::STEP_TIME, 2);
        act(&mut m, 75, 1, 2);
        assert_eq!(THING.angles(&m).y, 0x104 - 0x12);
        act(&mut m, 76, 0, 30);
        assert_eq!(THING.angles(&m).y, 0x104 - 0x12 + 1);
    }

    #[test]
    fn what_it_carries() {
        let mut m = memory();
        THING.set_carries_address(&mut m, BUGS.0);
        BUGS.set_carried_by_address(&mut m, THING.0);
        BUGS.set_state(&mut m, 0x815);
        THING.set_room(&mut m, 4);
        act(&mut m, 33, 0, 0);
        assert_eq!((BUGS.state(&m), BUGS.room(&m), BUGS.carried_by_address(&m), THING.carries_address(&m)), (0x1001, 4, 0, 0));
        // A thing that another one carries by now keeps that one.
        THING.set_carries_address(&mut m, BUGS.0);
        BUGS.set_carried_by_address(&mut m, 0x1234);
        act(&mut m, 63, 0, 0);
        assert_eq!((BUGS.state(&m), BUGS.carried_by_address(&m), THING.carries_address(&m)), (0x1101, 0x1234, 0));
    }

    #[test]
    fn numbers_for_variables() {
        let mut m = memory();
        THING.set_value(&mut m, 0x1ff);
        act(&mut m, 45, 0, 30);
        act(&mut m, 46, 0, 30);
        assert_eq!(THING.value(&m), 0xff);
        THING.set_angles(&mut m, Short::new(0, 0x100, 0));
        BUGS.set_at(&mut m, Point::new(0, 0, 50));
        act(&mut m, 89, 0, 30);
        assert_eq!(Store::Level.get_signed(&m, 30), -16);
    }
}
