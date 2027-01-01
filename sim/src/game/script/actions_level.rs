//! What scripts do with the level as a whole and with its picture.
use super::fields::{fixed, game, saved};
use super::{Script, World};
use crate::mem::Mem;

const FAST: u16 = 0x400;
const SLOW: u16 = 0x100;
/// The lowest height at which a shadow is drawn, the top of water for example; the level's data gives the first one. Down is positive.
const LOWEST_SHADOW: u32 = 0x4b2378;

/// 17: names an opening between two rooms for this step; the drawing looks it up when it goes from room to room. There is space for eight.
pub fn open_door(m: &mut Mem, s: Script) {
    const DOORS: u32 = 0x4b2480;
    const COUNT: u32 = 0x4b39de;
    let count = m.u16(COUNT);
    if count < 8 {
        let door = s.argument(m);
        m.set_u16(COUNT, count + 1);
        m.set_u16(DOORS + 2 * count as u32, door);
    }
}

/// 42: on to the level whose number is in the saved variable for it.
pub fn leave(m: &mut Mem) {
    let block = game(m);
    let next = m.u8(block + saved::NEXT_LEVEL);
    m.set_u32(block + saved::LEVEL, next as u32);
    m.set_u16(fixed::LEAVE, 1);
}

/// 69: one part of the colour that lies behind everything. Target 0 is red, 1 green, 2 blue.
pub fn set_background(m: &mut Mem, s: Script) {
    let place = match s.target(m) {
        0 => 0x4b2190,
        1 => 0x4b236b,
        2 => 0x4b236a,
        _ => return,
    };
    let part = s.argument_byte(m);
    m.set_u8(place, part);
}

/// 70: the picture goes dark (0) or comes back (1).
pub fn fade(w: &mut World, s: Script) {
    const DARKER: u8 = 1;
    const LIGHTER: u8 = 2;
    match s.argument(w.m) {
        0 => crate::gen::f_0044be90(w.m, w.sim, w.out, DARKER, SLOW),
        1 => crate::gen::f_0044bec0(w.m, w.sim, w.out, LIGHTER, SLOW),
        _ => {}
    }
}

/// 71
pub fn fade_to_white(w: &mut World) {
    const TO_WHITE: u8 = 0x41;
    crate::gen::f_0044be90(w.m, w.sim, w.out, TO_WHITE, FAST);
}

/// 88: hundreds in the argument and the rest in the target, both a byte with a sign.
pub fn set_lowest_shadow_in_hundreds(m: &mut Mem, s: Script) {
    let height = s.argument_byte(m) as i8 as i32 * 100 + s.target_byte(m) as i8 as i32;
    m.set_i32(LOWEST_SHADOW, height);
}

/// 91: argument times 256 with the bits of the target. This one cannot be above the middle of the level.
pub fn set_lowest_shadow(m: &mut Mem, s: Script) {
    let height = (s.argument(m) as u32) << 8 | s.target(m) as u32;
    m.set_u32(LOWEST_SHADOW, height);
}

/// 128: ends the run of the game; the frame around it decides what comes then.
pub fn end_run(m: &mut Mem) {
    const END_BY_SCRIPT: i32 = 0x14;
    super::actions_menu::stop_running(m, END_BY_SCRIPT);
}

#[cfg(test)]
mod tests {
    use super::super::tests::{act, memory, BLOCK};
    use super::*;

    #[test]
    fn eight_doors_and_no_more() {
        let mut m = memory();
        for door in 1..=9 {
            act(&mut m, 17, door, 0);
        }
        assert_eq!((m.u16(0x4b39de), m.u16(0x4b2480), m.u16(0x4b248e), m.u16(0x4b2490)), (8, 1, 8, 0));
    }

    #[test]
    fn heights_with_and_without_a_sign() {
        let mut m = memory();
        act(&mut m, 88, 0x00ff, 0x00fe);
        assert_eq!(m.i32(LOWEST_SHADOW), -102);
        act(&mut m, 91, 0x00ff, 0x01fe);
        assert_eq!(m.i32(LOWEST_SHADOW), 0xfffe);
    }

    #[test]
    fn colours() {
        let mut m = memory();
        act(&mut m, 69, 10, 0);
        act(&mut m, 69, 20, 1);
        act(&mut m, 69, 30, 2);
        act(&mut m, 69, 40, 3);
        assert_eq!((m.u8(0x4b2190), m.u8(0x4b236b), m.u8(0x4b236a)), (10, 20, 30));
    }

    #[test]
    fn on_to_the_next() {
        let mut m = memory();
        m.set_u8(BLOCK + saved::NEXT_LEVEL, 0xfe);
        act(&mut m, 42, 0, 0);
        assert_eq!((m.u32(BLOCK + saved::LEVEL), m.u16(fixed::LEAVE)), (0xfe, 1));
        m.set_i32(fixed::RUNNING, 1);
        act(&mut m, 128, 0, 0);
        assert_eq!((m.i32(fixed::RAN_BEFORE), m.i32(fixed::RUNNING)), (1, 0x14));
    }
}
