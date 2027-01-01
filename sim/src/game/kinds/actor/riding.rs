//! An actor on something that moves: on the back of another thing, in its hand, or on its way off.
use super::super::super::contact::{corner_in, traits};
use super::super::super::floor::{walk, Ground};
use super::super::super::maths::{Point, Short, Turn};
use super::super::super::moving::{place_block, place_of_part};
use super::super::super::object::{point, set_point, shape, state, Object};
use super::super::super::pose::{Block, Limb};
use super::super::held::follow_hand;
use super::super::GOES;
use super::{kept, mark, Actor, RIDES};
use crate::mem::Mem;

/// Where a shape has its move, and a held thing the shape it has on its carrier.
const MOVE: u32 = 0x18;
const HELD_PLACE: u32 = shape::HELD + MOVE;
/// Things stand this much below the top of what they ride on.
const INTO: i32 = 4;

/// It has a shape of its own again, right where it is.
pub(super) fn stand_alone(m: &mut Mem, o: Object) {
    o.set_shape_parent(m, 0);
    o.set_shape_address(m, o.0 + shape::OWN);
    o.set_carried_by_address(m, 0);
    place_block(m, Block::of(o).0);
}

/// Its carrier does not carry it any more, if it did.
pub(super) fn is_carried_no_more(m: &mut Mem, o: Object) {
    let carrier = Object(o.carried_by_address(m));
    if carrier.0 != 0 && carrier.carries_address(m) == o.0 {
        carrier.set_carries_address(m, 0);
    }
}

/// Off its carrier with a jump.
pub(super) fn jump_off(m: &mut Mem, o: Object) {
    is_carried_no_more(m, o);
    o.change_state(m, RIDES | state::FLOATS, state::STANDS);
    stand_alone(m, o);
}

/// It goes off its carrier to where it is, or nearer if a wall lies between.
pub(super) fn walk_off(m: &mut Mem, o: Object, carrier: Object, g: &mut Ground) {
    let (at, from) = (o.at(m), carrier.at(m));
    let mut way = Point { y: 0, ..at.minus(from) };
    g.room = o.room(m);
    walk(m, &mut Point { y: at.y, ..from }, &mut way, g);
    o.set_at(m, Point { y: at.y, ..from.plus(way) });
}

/// Things on `carrier` stand on a part of it and not on the whole.
fn stands_on_part(m: &Mem, carrier: Object) -> bool {
    carrier.traits(m) & kept::ON_FIRST_PART != 0 || carrier.traits_2(m) & kept::ON_HOLDING_PART_2 != 0
}

fn top(m: &Mem, carrier: Object) -> i32 {
    carrier.box_high(m).y as i32
}

/// The move of the shape a block is made of.
fn move_of(m: &Mem, block: u32) -> Point {
    point(m, Block(block).shape_address(m) + MOVE)
}

/// It has come to stand on another thing and goes along with it from now on.
pub(super) fn get_on_top(m: &mut Mem, o: Object, carrier: Object) {
    let full = 0x1000;
    let apart = if carrier.traits_2(m) & kept::IN_THE_MIDDLE_2 != 0 {
        Short::default()
    } else {
        o.at(m).short().minus(carrier.at(m).short())
    };
    let on_it = Short { y: (top(m, carrier) + INTO) as i16, ..apart };
    let mut place = Turn::x_y_z(carrier.angles(m).backwards()).long(on_it);

    let block = if carrier.traits_2(m) & kept::ON_HOLDING_PART_2 != 0 {
        carrier.grip_part(m)
    } else if carrier.traits(m) & kept::ON_FIRST_PART != 0 {
        Limb(carrier.parts_address(m)).block_address(m)
    } else {
        Block::of(carrier).0
    };
    if stands_on_part(m, carrier) {
        place = place.minus(move_of(m, block));
    }
    let y = carrier.at(m).y.wrapping_add(top(m, carrier));
    let at = o.at(m);
    o.set_at(m, Point { y, ..at });

    // Only the upright angle: what it had for the other two on its last carrier stays.
    let direction = o.angles(m).y.wrapping_sub(carrier.angles(m).y);
    let held = o.0 + shape::HELD;
    m.set_i16(held + 0x12, direction);
    set_point(m, held, Point::new(full, full, full));
    set_point(m, o.0 + HELD_PLACE, place);
    o.set_carried_by_address(m, carrier.0);
    o.set_shape_address(m, held);
    o.set_shape_parent(m, block);
    place_block(m, Block::of(o).0);
    o.set_rise(m, 0);
    o.change_state(m, state::JUMPS | mark::COMES_DOWN | state::FALLS, mark::TOUCHED | RIDES | state::FLOATS);
    carrier.change_state(m, 0, mark::TOUCHED);
}

/// It gets into another thing's hand, or onto its back if that has none.
///
/// A fault of the original: if it still hung on something, only that one is told. It keeps its old parent and thinks that it is carried by the
/// old one.
pub(super) fn get_into_hand(m: &mut Mem, o: Object, carrier: Object) {
    /// 0x80000: no blows
    const OF_BEFORE: u32 =
        state::JUMPS | state::STANDS | mark::COMES_DOWN | RIDES | state::FALLS | mark::ON_THE_WAY | mark::LET_GO | mark::NO_BLOWS;
    let held = o.0 + shape::HELD;
    let mut scale = Point::new(0x1000, 0x1000, 0x1000);
    let old = Object(o.carried_by_address(m));
    if old.0 != 0 && old.carries_address(m) == o.0 {
        old.set_carries_address(m, 0);
    } else {
        let hand = carrier.grip_part(m);
        if hand != 0 {
            scale = point(m, Block(hand).shape_address(m));
        }
        o.set_shape_parent(m, if hand != 0 { hand } else { Block::of(carrier).0 });
        o.set_carried_by_address(m, carrier.0);
    }
    set_point(m, held, scale);
    set_point(m, o.0 + HELD_PLACE, Point::default());
    o.set_shape_address(m, held);
    carrier.set_carries_address(m, o.0);
    let room = carrier.room(m);
    o.set_room(m, room);
    let block = Block::of(o).0;
    place_block(m, block);
    let at = place_of_part(m, block);
    o.set_at(m, at);
    o.change_state(m, OF_BEFORE, mark::TOUCHED);
    carrier.change_state(m, 0, mark::TOUCHED);
}

/// What hangs on something is where that is. False: its carrier goes, and it goes along.
pub(super) fn stay_with_carrier(m: &mut Mem, o: Object) -> bool {
    /// bits of `Object::state_2`: things may hang on it; it goes together with the one that carries it
    const HAS_RIDERS: u32 = 0x800;
    const GOES_WITH_CARRIER: u32 = 0x400;
    if o.shape_parent(m) == 0 {
        return true;
    }
    let carrier = Object(o.carried_by_address(m));
    if carrier.0 != 0 && carrier.is(m, GOES) {
        if o.state_2(m) & GOES_WITH_CARRIER != 0 {
            return false;
        }
        o.change_state(m, RIDES | state::FLOATS, state::FALLS | state::STANDS);
        stand_alone(m, o);
    } else if carrier.0 != 0 {
        let room = carrier.room(m);
        o.set_room(m, room);
        let state = carrier.state_2(m) | HAS_RIDERS;
        carrier.set_state_2(m, state);
    }
    if o.is(m, RIDES) {
        stand_on_top(m, o, carrier);
    }
    follow_hand(m, o);
    true
}

/// The top of its carrier may have moved.
fn stand_on_top(m: &mut Mem, o: Object, carrier: Object) {
    let mut y = top(m, carrier).wrapping_add(INTO);
    if stands_on_part(m, carrier) {
        y = y.wrapping_sub(move_of(m, o.shape_parent(m)).y);
    }
    let on_it = point(m, o.0 + HELD_PLACE);
    set_point(m, o.0 + HELD_PLACE, Point { y, ..on_it });
    o.change_state(m, 0, mark::TOUCHED);
    carrier.change_state(m, 0, mark::TOUCHED);
    // Whoever has been met in this step already is not forgotten.
    let (id, carrier_id) = (o.id(m) as u32, carrier.id(m) as u32);
    for (thing, met) in [(carrier, id), (o, carrier_id)] {
        if Actor(thing.0).touched_by(m) == 0 {
            Actor(thing.0).set_touched_by(m, met);
        }
    }
}

/// One that rides gets off when its carrier goes or lets go of it, when that is nothing to stand on any more, and when it has walked over the
/// edge.
pub(super) fn leave_carrier(m: &mut Mem, o: Object) {
    if !o.is(m, RIDES) {
        return;
    }
    let carrier = Object(o.carried_by_address(m));
    if carrier.is(m, GOES) || carrier.traits(m) & traits::FIRST == 0 {
        o.change_state(m, RIDES | state::FLOATS, state::STANDS | state::FALLS);
        return stand_alone(m, o);
    }
    // The way off asks for the ground, but nobody wants to know what it was.
    let g = &mut Ground::in_room(o.room(m));
    if carrier.is(m, mark::LET_GO) {
        o.change_state(m, state::STANDS | state::FLOATS | RIDES | mark::ON_THE_WAY, mark::LET_GO);
        walk_off(m, o, carrier, g);
        let angles = carrier.angles(m);
        o.set_angles(m, angles);
        stand_alone(m, o);
    } else if !corner_in(m, o, carrier) {
        walk_off(m, o, carrier, g);
        o.change_state(m, RIDES | state::FLOATS, state::FALLS);
        let angles = o.angles(m);
        o.set_angles(m, Short { z: 0, ..angles });
        stand_alone(m, o);
    }
}
