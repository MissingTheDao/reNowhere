//! What is in his way: he gets on a lift, pushes a block, lands on an enemy, or stops at a wall.
use super::super::contact::push_out;
use super::super::maths::{Point, Short, Turn, ONE};
use super::super::object::{point, shape, Object};
use super::super::pose::Block;
use super::carrier::ABOVE_BOX;
use super::hitting::{hurt, remember, BUGS};
use super::moves::Move;
use super::{carrier_of, held_by, kind_of, mark, mark_2, move_of, own, settle, slopes, taking, walk_by_sides, Body, Step, ACTOR};
use crate::mem::Mem;

/// Everything he does not simply go through.
const IN_THE_WAY: u32 = kind_of::CARRIES
    | kind_of::TAKEABLE
    | kind_of::PUSHABLE
    | kind_of::WALL
    | kind_of::PULLS
    | kind_of::LIFTS_IN_CIRCLE
    | kind_of::LIFTS;
/// If its top is less than this above his feet he gets on it.
const STEP_UP: i16 = -100;
/// If it is less than this he does not stop at it.
const NO_WALL: i16 = -30;

/// Asks what is in the way he is going to take, and lets that thing have its say. `s.met` is that thing afterwards.
pub fn meet(m: &mut Mem, s: &mut Step) {
    let bugs = s.bugs;
    s.way_before = s.way;
    // What is left of the way, and in y how far up the top of the thing is.
    let mut left = s.way.short();
    s.met = push_out(m, bugs, &mut left, IN_THE_WAY);
    let Some(met) = s.met else { return };
    if s.now.does(m) & Move::TAKES == 0 {
        m.set_u32(own::IN_REACH, met.0);
    }
    let (x, z) = walk_by_sides(m, s, left.x as i32, left.z as i32);
    (left.x, left.z) = (x as i16, z as i16);

    let is = |traits: u32| met.traits(m) & traits != 0;
    let carried_by_it = carrier_of(m, bugs) == Some(met);
    if is(kind_of::CARRIES) && can_get_on(m, bugs, left) {
        get_on(m, s, met);
    } else if is(kind_of::PUSHABLE) && !bugs.is(m, mark::JUMPS | mark::RIDES) {
        push(m, s, met, left);
    } else if held_by(m, bugs).is_none() && is(kind_of::TAKEABLE) && !carried_by_it {
        touch_takeable(m, s, met, left);
    } else if is(kind_of::WALL) && held_by(m, bugs) != Some(met) && !carried_by_it {
        touch_wall(m, s, met, left);
    }
}

fn can_get_on(m: &Mem, bugs: Object, left: Short) -> bool {
    let goes_up = bugs.is(m, mark::JUMPS) && !bugs.is(m, mark::COMES_DOWN);
    !bugs.is(m, mark::DYING | mark::RIDES) && !goes_up && left.y > STEP_UP
}

fn stop_at(s: &mut Step, left: Short) {
    s.way.x = left.x as i32;
    s.way.z = left.z as i32;
}

/// From now on the thing carries him: his place counts from it, or from the part of it he stands on.
fn get_on(m: &mut Mem, s: &mut Step, carrier: Object) {
    let (bugs, body) = (s.bugs, Body(s.bugs.0));
    bugs.set_carried_by_address(m, carrier.0);
    let top = carrier.box_high(m).y as i32 + ABOVE_BOX;
    let apart = bugs.at(m).minus(carrier.at(m)).plus(Point { y: 0, ..s.way }).short();
    let mut seat = Point { y: top, ..Turn::x_y_z(carrier.angles(m).backwards()).long(apart) };
    s.way.y = 0;
    let at = Point { y: carrier.at(m).y.wrapping_add(top), ..bugs.at(m) };
    bugs.set_at(m, at);
    let direction = bugs.angles(m).y.wrapping_sub(carrier.angles(m).y);
    body.set_ride_direction(m, direction);
    body.set_ride_scale(m, Point::new(ONE as i32, ONE as i32, ONE as i32));
    bugs.set_shape_address(m, bugs.0 + shape::RIDING);
    let part = part_under_him(m, carrier);
    if let Some(part) = part {
        seat = seat.minus(point(m, part.shape_address(m) + 0x18));
    }
    body.set_ride_at(m, seat);
    bugs.set_shape_parent(m, part.unwrap_or(Block::of(carrier)).0);
    carrier.set_carries_address(m, bugs.0);
    settle(m, bugs);

    bugs.set_rise(m, 0);
    let in_the_air = mark::FALLS | mark::COMES_DOWN;
    if !bugs.is(m, mark::FALLS_SLOWLY) && bugs.is(m, in_the_air) && m.u32(own::STATE_BEFORE) & in_the_air != 0 {
        carrier.change_state(m, 0, mark::LANDED_ON);
    }
    if let Some(v) = move_landed_on(m, carrier) {
        let is_well = !bugs.is(m, mark::CAUGHT);
        feel_landing(m, bugs, carrier, v, is_well);
    }
    let keeps_jumping = bugs.state_2(m) & mark_2::BOUNCES != 0;
    bugs.change_state(m, mark::STANDS | if keeps_jumping { 0 } else { mark::IN_THE_AIR }, mark::RIDES | mark::FLOATS);
    if carrier.traits_2(m) & kind_of::SLIPPERY != 0 {
        slopes::begin_drift(m, s);
    }
}

/// None: the whole thing carries him, not one of its parts.
fn part_under_him(m: &Mem, carrier: Object) -> Option<Block> {
    const BLOCK_OF_PART: u32 = 0x10;
    if carrier.traits_2(m) & kind_of::GRIP_CARRIES != 0 {
        Some(Block(carrier.grip_part(m)))
    } else if carrier.traits(m) & kind_of::PARTS_CARRY != 0 {
        Some(Block(m.u32(carrier.parts_address(m) + BLOCK_OF_PART)))
    } else {
        None
    }
}

/// The move of an enemy he has landed on.
fn move_landed_on(m: &Mem, o: Object) -> Option<Move> {
    if o.is(m, mark::LANDED_ON) && o.kind(m) == ACTOR { move_of(m, o) } else { None }
}

/// Some enemies are hurt when he lands on them, some throw him up, and some do both.
fn feel_landing(m: &mut Mem, bugs: Object, enemy: Object, its_move: Move, may_bounce: bool) {
    let how = its_move.how(m);
    if how & Move::HURT_FROM_ABOVE != 0 {
        hurt(m, enemy, BUGS, 1, 0);
        remember(m, bugs, enemy);
    }
    if how & Move::THROWS_UP != 0 && may_bounce {
        let state_2 = bugs.state_2(m) | mark_2::BOUNCES;
        bugs.set_state_2(m, state_2);
    }
}

/// He touches something that does not carry him. True: it is an enemy he has landed on, and that is all that happens.
fn touch(m: &mut Mem, bugs: Object, met: Object, left: Short) -> bool {
    met.change_state(m, 0, mark::TOUCHED);
    let comes_down = bugs.is(m, mark::FALLS | mark::COMES_DOWN) && !bugs.is(m, mark::FALLS_SLOWLY);
    if comes_down && left.y > STEP_UP {
        met.change_state(m, 0, mark::LANDED_ON);
    }
    if bugs.is(m, mark::CAUGHT) {
        return false;
    }
    let Some(v) = move_landed_on(m, met) else { return false };
    feel_landing(m, bugs, met, v, true);
    true
}

fn touch_takeable(m: &mut Mem, s: &mut Step, met: Object, left: Short) {
    s.bugs.change_state(m, 0, mark::AT_THING);
    let is_done = touch(m, s.bugs, met, left);
    if !is_done && met.traits(m) & kind_of::SOFT == 0 && s.now.does(m) & Move::THROWS == 0 && left.y < NO_WALL {
        stop_at(s, left);
    }
}

fn touch_wall(m: &mut Mem, s: &mut Step, met: Object, left: Short) {
    if touch(m, s.bugs, met, left) {
        return;
    }
    let can_carry = !s.bugs.is(m, mark::RIDES) && met.traits(m) & kind_of::CARRIES != 0;
    if can_carry && left.y > STEP_UP {
        s.way.y = s.way.y.wrapping_add(left.y as i32);
    } else if met.traits(m) & kind_of::SOFT == 0 && left.y < NO_WALL {
        stop_at(s, left);
    }
}

/// A block goes with him only if it is right before him, he goes towards it, and his move is one for pushing. The block does the rest.
fn push(m: &mut Mem, s: &mut Step, block: Object, left: Short) {
    const REACH: i16 = 150;
    let bugs = s.bugs;
    let is_before = taking::thing_ahead(m, bugs, 0, REACH, kind_of::PUSHABLE) == Some(block) && s.wish.z != 0;
    if is_before {
        bugs.change_state(m, 0, mark::AT_BLOCK);
    }
    block.change_state(m, 0, mark::TOUCHED);
    if is_before && s.now.does(m) & Move::PUSHES != 0 {
        let way = s.way.short();
        Body(block.0).set_push_x(m, way.x);
        Body(block.0).set_push_z(m, way.z);
        bugs.change_state(m, 0, mark::PUSHES);
        block.set_carried_by_address(m, bugs.0);
    } else {
        stop_at(s, left);
    }
}
