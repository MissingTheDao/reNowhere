//! Questions about Bugs.
use super::super::object::{state, Object};
use super::fields;
use super::Script;
use crate::mem::Mem;

/// Bits of `Object::state` with a meaning for Bugs.
pub mod bits {
    pub const RIDES: u32 = 0x10;
    pub const HURT: u32 = 0x20;
    /// his move lets things near him act on him
    pub const READY_TO_ACT: u32 = 0x40;
    pub const DYING: u32 = 0x100_0000;
    /// something has hit him or knocked him over
    pub const HIT: u32 = 0x200_0000;
}

/// Bits of `Object::state_2`: his running move is one of two special ways of going. The move itself says so.
const FIRST_WAY: u32 = 2;
const SECOND_WAY: u32 = 4;

/// 11, and 32 for the opposite.
pub fn is_unhurt(m: &Mem) -> bool {
    !Object::player(m).is(m, bits::HIT | bits::HURT)
}

/// 36, and 48 for the opposite.
pub fn is_dying(m: &Mem) -> bool {
    Object::player(m).is(m, bits::DYING)
}

/// 41, and 42 for the opposite.
pub fn is_ready_to_act(m: &Mem) -> bool {
    Object::player(m).is(m, bits::READY_TO_ACT)
}

/// 33 and 76, and 77 for the opposite.
pub fn rides(m: &Mem) -> bool {
    Object::player(m).is(m, bits::RIDES)
}

/// 51, and 53 for the opposite.
pub fn is_in_first_way(m: &Mem) -> bool {
    Object::player(m).state_2(m) & FIRST_WAY != 0
}

/// 52, and 54 for the opposite: under the ground, for example.
pub fn is_in_second_way(m: &Mem) -> bool {
    Object::player(m).state_2(m) & SECOND_WAY != 0
}

/// 86
pub fn carries_something(m: &Mem) -> bool {
    Object::player(m).carries_address(m) != 0
}

/// 12: the move he was last asked for is the operand.
pub fn is_asked_for(m: &Mem, s: Script) -> bool {
    Object::player(m).asked(m) == s.operand(m) as u16
}

/// 78: the step he is at in his state has the operand as its move.
pub fn step_shows(m: &Mem, s: Script) -> bool {
    let p = Object::player(m);
    let step = p.state_record(m).wrapping_add(6 + 2 * p.asked_step(m) as u32);
    m.u16(step) == s.operand(m) as u16
}

/// 14, and 44 for the opposite.
pub fn is_in_room(m: &Mem, s: Script) -> bool {
    Object::player(m).room(m) == s.operand(m) as i16
}

/// 84: his height is between the two operands, both included and with a sign, in pieces of 256. Down is positive.
pub fn is_at_height(m: &Mem, s: Script) -> bool {
    let y = Object::player(m).at(m).y >> 8;
    s.operand(m) as i8 as i32 <= y && y <= s.variable(m) as i8 as i32
}

/// What the bits of the operand of 82 and 83 stand for in his state, lowest first ...
const FIRST_BYTE: [u32; 8] = [state::JUMPS, state::STANDS, bits::RIDES, 8, state::FALLS, 0x400, 0x4000, bits::DYING];
/// ... and those of the second byte in his second state. The upper three bits stand for nothing.
const SECOND_BYTE: [u32; 5] = [0x200_0000, 0x1000_0000, 0x8000_0000, FIRST_WAY, SECOND_WAY];

/// 82, and 83 for the opposite: he is in at least one of the states the two operands list.
pub fn has_some_state(m: &Mem, s: Script) -> bool {
    let p = Object::player(m);
    let wanted = |list: &[u32], operand: u8| list.iter().enumerate().filter(|(i, _)| operand & 1 << i != 0).fold(0, |all, (_, bit)| all | bit);
    p.is(m, wanted(&FIRST_BYTE, s.operand(m))) || p.state_2(m) & wanted(&SECOND_BYTE, s.variable(m)) != 0
}

/// His health, below 0 after a hard hit.
pub fn health(m: &Mem) -> i8 {
    m.u8(fields::game(m) + fields::saved::HEALTH) as i8
}

#[cfg(test)]
mod tests {
    use super::super::super::maths::Point;
    use super::super::tests::{ask, memory, BUGS};
    use super::*;

    #[test]
    fn single_states() {
        // state, second state, the conditions that hold, their opposites
        for (first, second, yes, no) in [(0x20, 0, 32, 11), (0x200_0000, 0, 32, 11), (0x100_0000, 0, 36, 48), (0x40, 0, 41, 42), (0x10, 0, 76, 77), (0x10, 0, 33, 77), (0, 2, 51, 53), (0, 4, 52, 54)] {
            let mut m = memory();
            assert!(!ask(&mut m, yes, 0, 0) && ask(&mut m, no, 0, 0), "{yes} without");
            BUGS.set_state(&mut m, first);
            BUGS.set_state_2(&mut m, second);
            assert!(ask(&mut m, yes, 0, 0) && !ask(&mut m, no, 0, 0), "{yes} with");
        }
    }

    #[test]
    fn a_list_of_states() {
        let mut m = memory();
        BUGS.set_state(&mut m, 0x4000);
        assert!(ask(&mut m, 82, 0x40, 0) && !ask(&mut m, 83, 0x40, 0));
        assert!(!ask(&mut m, 82, 0xbf, 0xff) && ask(&mut m, 83, 0xbf, 0xff));
        BUGS.set_state(&mut m, 0);
        BUGS.set_state_2(&mut m, 4);
        assert!(ask(&mut m, 82, 0, 0x10) && !ask(&mut m, 82, 0xff, 0xef));
    }

    #[test]
    fn a_height_above_the_middle_is_negative() {
        let mut m = memory();
        BUGS.set_at(&mut m, Point::new(0, -300, 0)); // -300 / 256 is cut downwards: -2
        assert!(ask(&mut m, 84, -2i8 as u8, -2i8 as u8));
        assert!(!ask(&mut m, 84, -1i8 as u8, 5));
        assert!(!ask(&mut m, 84, -9i8 as u8, -3i8 as u8));
    }

    #[test]
    fn moves_and_rooms() {
        let mut m = memory();
        BUGS.set_asked(&mut m, 0x107);
        assert!(!ask(&mut m, 12, 7, 0));
        BUGS.set_asked(&mut m, 7);
        assert!(ask(&mut m, 12, 7, 0));
        BUGS.set_state_record(&mut m, 0x20_0100);
        BUGS.set_asked_step(&mut m, 2);
        m.set_u16(0x20_010a, 33);
        assert!(ask(&mut m, 78, 33, 0));
        BUGS.set_room(&mut m, -1);
        assert!(!ask(&mut m, 14, 255, 0) && ask(&mut m, 44, 255, 0));
    }
}
