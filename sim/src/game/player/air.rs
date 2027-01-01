//! Streams of air: one carries him up and lets him sway there, another pulls him along the ground.
use super::super::maths::{sine, square_root, Short, FULL_TURN};
use super::super::object::{turn, Object};
use super::super::pose::Block;
use super::{held_by, kind_of, leave_carrier, mark, rumble, set_lean, settle, use_own_shape, Body, Step};
use crate::helpers::rand;
use crate::mem::Mem;

/// How hard he came into the stream from above: that carries him on downwards for a while. 0 = no more.
const FIRST_PUSH: u32 = 0x4b_3c40;
/// How far this push, or the beginning of the lift, is, as an angle.
const PUSH_ANGLE: u32 = 0x4b_3c04;
/// How wide he sways up and down, and where in it he is.
const SWAY: u32 = 0x4b_3b88;
const SWAY_ANGLE: u32 = 0x4b_3bc8;
const QUARTER_TURN: i32 = FULL_TURN / 4;
const HALF_TURN: i32 = FULL_TURN / 2;

/// No push is left over from the level before.
pub fn stop(m: &mut Mem) {
    m.set_i32(FIRST_PUSH, 0);
}

pub fn lift(m: &mut Mem, s: &mut Step) {
    const ANY: u32 = kind_of::LIFTS_IN_CIRCLE | kind_of::LIFTS;
    let bugs = s.bugs;
    let goes_up = bugs.is(m, mark::JUMPS) && !bugs.is(m, mark::COMES_DOWN);
    let Some(stream) = s.met.filter(|o| o.traits(m) & ANY != 0 && !goes_up) else { return fall_out(m, bugs) };
    stream.change_state(m, 0, mark::TOUCHED);
    rumble(m);
    if bugs.is(m, mark::RIDES) {
        set_lean(m, bugs, 0);
        leave_carrier(m, bugs);
        bugs.change_state(m, mark::RIDES | mark::FLOATS | mark::FALLS, mark::STANDS);
        settle(m, bugs);
    }
    let apart = bugs.at(m).minus(stream.at(m)).short();
    let in_circle = stream.traits(m) & kind_of::LIFTS_IN_CIRCLE != 0;
    let far = if in_circle { square_root(apart.ground_square()) as i16 as i32 } else { 0 };
    if far > stream.width(m) as i32 {
        return fall_out(m, bugs);
    }
    if !bugs.is(m, mark::LIFTED) {
        begin(m, bugs, stream, apart.y as i32);
    }
    let way = if m.i32(FIRST_PUSH) != 0 { first_push(m) } else { float(m, stream, far, apart.y as i32) };
    s.way.y = s.way.y.wrapping_add(way);
}

/// No stream carries him any more.
fn fall_out(m: &mut Mem, bugs: Object) {
    if bugs.is(m, mark::LIFTED) {
        bugs.change_state(m, mark::LIFTED | mark::FLOATS, mark::FALLS);
    }
}

/// He comes into the stream `height` above (negative) its beginning, and lets go of what he holds.
fn begin(m: &mut Mem, bugs: Object, stream: Object, height: i32) {
    const LEAST_PUSH: i32 = 5;
    let sway = (rand(m) & 7) + 7;
    m.set_u32(SWAY, sway);
    let push = -height >> 4;
    let has_push = push >= LEAST_PUSH && stream.traits(m) & kind_of::LIFTS == 0;
    m.set_i32(FIRST_PUSH, if has_push { push } else { 0 });
    m.set_i32(SWAY_ANGLE, QUARTER_TURN);
    m.set_i32(PUSH_ANGLE, QUARTER_TURN);
    bugs.change_state(m, mark::IN_THE_AIR, mark::LIFTED | mark::FLOATS);
    if let Some(held) = held_by(m, bugs) {
        held.change_state(m, mark::HELD, mark::THROWN);
        use_own_shape(m, held);
        settle(m, held);
        held.set_carried_by_address(m, 0);
        bugs.set_carries_address(m, 0);
    }
}

fn first_push(m: &mut Mem) -> i32 {
    let angle = m.i32(PUSH_ANGLE);
    if angle >= HALF_TURN {
        m.set_i32(FIRST_PUSH, 0);
        m.set_i32(PUSH_ANGLE, 0);
        return 0;
    }
    m.set_i32(PUSH_ANGLE, angle + 0x40);
    sine(angle).wrapping_mul(m.i32(FIRST_PUSH)) >> 12
}

/// Up as fast as the stream is there: it is strongest in the middle and at the bottom. At the top he sways.
fn float(m: &mut Mem, stream: Object, far: i32, height: i32) -> i32 {
    const NEAR_TOP: i32 = 10;
    const SWAY_STEP: i32 = 0x64;
    let top = stream.box_high(m).y as i32;
    let strength = if stream.traits(m) & kind_of::LIFTS_IN_CIRCLE != 0 { 0x50 } else { 0x78 };
    let lost = (height << 12) / top + (far << 12) / stream.width(m) as i32;
    let left = strength - (lost.wrapping_mul(strength) >> 12);
    let angle = m.i32(PUSH_ANGLE);
    let mut way = sine(angle).wrapping_mul(left).wrapping_neg() >> 12;
    let sway_angle = m.i32(SWAY_ANGLE);
    if angle < QUARTER_TURN {
        m.set_i32(PUSH_ANGLE, angle + 0x40);
    } else {
        way += sine(sway_angle).wrapping_mul(m.i32(SWAY)) >> 12;
    }
    if sway_angle + SWAY_STEP > FULL_TURN {
        let sway = (rand(m) & 7) + 9;
        m.set_u32(SWAY, sway);
        m.set_i32(SWAY_ANGLE, sway_angle + SWAY_STEP - FULL_TURN);
    } else {
        m.set_i32(SWAY_ANGLE, sway_angle + SWAY_STEP);
    }
    let way = way as i16 as i32;
    if height + way > top + NEAR_TOP { way } else { 0 }
}

/// The other kind of stream pulls him the way it looks, less the farther away he is.
pub fn pull(m: &mut Mem, s: &mut Step) {
    const WHOLE: i32 = 0x1000;
    let Some(stream) = s.met.filter(|o| o.traits(m) & kind_of::PULLS != 0) else { return };
    let far = square_root(s.bugs.at(m).minus(stream.at(m)).short().ground_square());
    let reach = stream.box_high(m).z as i32;
    let left = (WHOLE - (far << 12) / reach) as i16 as i32;
    let ahead = (Body(stream.0).strength(m) as i32 * left >> 12) as i16;
    let way = turn(m, Block::of(stream).placement_address()).long(Short::new(0, 0, ahead));
    s.way.x = s.way.x.wrapping_add(way.x);
    s.way.z = s.way.z.wrapping_add(way.z);
}
