//! Jumps: off the ground, off a rope and off what carries him, and the curve of the jump.
use super::super::maths::{sine, Point, Short, Turn};
use super::super::object::{set_turn, Object};
use super::super::pose::Block;
use super::super::script::fields::game;
use super::moves::Move;
use super::{carrier_of, is_demo, kind_of, leave_carrier, mark, move_of, set_direction, walk_from, Body, Step, ACTOR};
use crate::mem::Mem;

/// Angles of a jump: it begins at a quarter turn with full speed, is highest at half a turn, and falls fastest at three quarters.
const BEGINS: i16 = 0x400;
const HIGHEST: i16 = 0x800;
const ENDS: i16 = 0xc00;

/// The button was let go: from a certain height on the jump goes no higher.
pub fn cut_short(m: &mut Mem, s: &Step) {
    const HELD: u32 = 0x1_000c;
    const JUMP: u8 = 0x40;
    const LOW: i16 = 0x600;
    let may = s.now.does(m) & Move::JUMPS != 0 && s.now.how(m) & Move::WHOLE_JUMP == 0;
    let let_go = m.u8(game(m) + HELD) & JUMP == 0;
    if may && let_go && !s.bugs.is(m, mark::COMES_DOWN) && LOW < s.bugs.fall(m) && s.bugs.fall(m) < HIGHEST {
        s.bugs.set_fall(m, HIGHEST);
    }
}

/// The move is a jump and he is not in the air yet, or on a stream of air.
pub fn take_off(m: &mut Mem, s: &mut Step) {
    let bugs = s.bugs;
    if s.now.does(m) & Move::JUMPS == 0 || bugs.is(m, mark::IN_THE_AIR) && !bugs.is(m, mark::LIFTED) {
        return;
    }
    let mut speed = s.now.jump_speed(m);
    match carrier_of(m, bugs) {
        None => {
            if bugs.is(m, mark::THROWN_UP) {
                stand_upright(m, s);
            }
        }
        Some(rope) if rope.traits(m) & kind_of::ROPE != 0 => {
            let direction = Body(bugs.0).ride_direction(m).wrapping_add(rope.angles(m).y);
            leave_carrier(m, bugs);
            set_direction(m, bugs, direction);
        }
        Some(carrier) if carrier.traits(m) & kind_of::CARRIES != 0 => {
            speed = speed_off(m, carrier, speed);
            step_beside(m, s, carrier);
            leave_carrier(m, bugs);
            bugs.change_state(m, mark::RIDES | mark::FLOATS, 0);
        }
        Some(_) => return,
    }
    let (body, height) = (Body(bugs.0), s.now.height(m));
    bugs.set_rise(m, 0);
    bugs.set_fall(m, BEGINS);
    body.set_jump_speed(m, speed);
    body.set_jump_height(m, height);
    bugs.change_state(m, mark::SLIPS | mark::LIFTED | mark::FALLS | mark::COMES_DOWN | mark::FLOATS | mark::STANDS, mark::JUMPS);
}

/// He was thrown up with a tilt. The jump goes the way he wants, from an upright body.
fn stand_upright(m: &mut Mem, s: &mut Step) {
    let angles = Short { x: 0, ..s.bugs.angles(m) };
    s.bugs.set_angles(m, angles);
    s.turn = Turn::z_y_x(angles);
    set_turn(m, Block::of(s.bugs).placement_address(), &s.turn);
    s.way = s.turn.long(s.wish);
    s.bugs.change_state(m, mark::THROWN_UP | mark::FLOATS, mark::STANDS);
}

/// The speed of a jump from something that carries him: some things throw him up in their own way.
fn speed_off(m: &Mem, carrier: Object, usual: i16) -> i16 {
    const BLOCK: i16 = 5;
    let throws = |v: Move| v.how(m) & Move::THROWS_UP != 0;
    let is_springy = carrier.traits(m) & kind_of::SPRINGY != 0 || carrier.kind(m) == ACTOR && move_of(m, carrier).is_some_and(throws);
    if !is_springy {
        return usual;
    }
    let own = if carrier.kind(m) == BLOCK { carrier.value(m) } else { Body(carrier.0).strength(m) };
    match own {
        // slower through the jump, so it is higher
        0 => (usual as i32 * 2600 >> 12) as i16,
        _ => own,
    }
}

/// He leaves his carrier where he is. If a wall is between its middle and him he starts from there.
fn step_beside(m: &mut Mem, s: &mut Step, carrier: Object) {
    let (at, middle) = (s.bugs.at(m), carrier.at(m));
    let way = walk_from(m, s, Point { y: at.y, ..middle }, Point { y: 0, ..at.minus(middle) });
    s.bugs.set_at(m, Point { y: at.y, ..middle.plus(way) });
}

/// One step of the jump, if he jumps and nothing else moves him up or down.
pub fn go_on(m: &mut Mem, bugs: Object) {
    let jumps = bugs.is(m, mark::JUMPS) && (!bugs.is(m, mark::FALLS) || bugs.is(m, mark::LIFTED));
    if jumps && (!bugs.is(m, mark::WATCHED) || is_demo(m)) {
        rise(m, bugs);
    }
}

/// Goes one step on with the curve of the jump, or ends it.
pub fn rise(m: &mut Mem, bugs: Object) {
    let body = Body(bugs.0);
    let angle = bugs.fall(m);
    if angle < HIGHEST {
        bugs.change_state(m, mark::COMES_DOWN, 0);
    } else {
        bugs.change_state(m, 0, mark::COMES_DOWN);
    }
    let is_free = !bugs.is(m, mark::FLOATS) || bugs.is(m, mark::RIDES);
    if angle > ENDS || !is_free {
        bugs.set_rise(m, 0);
        bugs.change_state(m, mark::JUMPS | mark::COMES_DOWN, 0);
        if !bugs.is(m, mark::STANDS) {
            bugs.change_state(m, 0, mark::FALLS);
        }
        return;
    }
    let height = (sine(angle as i32) * body.jump_height(m) as i32).wrapping_neg();
    // Down it goes twice as fast, and always by an even number.
    let way = if bugs.is(m, mark::COMES_DOWN) { height >> 11 & !1 } else { height >> 12 };
    bugs.set_rise(m, way as i16);
    let next = angle.wrapping_add(body.jump_speed(m));
    bugs.set_fall(m, next);
}

#[cfg(test)]
mod tests {
    use super::super::super::script::tests::{memory, BUGS};
    use super::*;

    #[test]
    fn a_jump_goes_up_and_comes_down() {
        let mut m = memory();
        let body = Body(BUGS.0);
        BUGS.set_state(&mut m, mark::JUMPS);
        BUGS.set_fall(&mut m, BEGINS);
        body.set_jump_height(&mut m, 39);
        body.set_jump_speed(&mut m, 0x100);
        let ways: Vec<i16> = (0..10)
            .map(|_| {
                go_on(&mut m, BUGS);
                BUGS.rise(&m)
            })
            .collect();
        assert_eq!(ways, [-39, -37, -28, -15, 0, 28, 54, 72, 78, 0]);
        assert_eq!(BUGS.state(&m), mark::FALLS);
    }
}
