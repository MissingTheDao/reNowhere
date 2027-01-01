//! What carries him takes him along, and what he holds before him keeps its distance to walls.
use super::super::maths::{angle_of, Point, Short, ONE};
use super::super::moving::place_of_part;
use super::super::object::{set_short, Object};
use super::super::pose::Block;
use super::{carrier_of, held_by, hitting, kind_of, mark, set_direction, settle, turned_with, walk_from, Body, Step};
use crate::mem::Mem;

/// He stands this much above the box of what carries him.
pub const ABOVE_BOX: i32 = 4;

/// His seat has moved since the last step. What walls cut off from that way is taken off his own.
pub fn go_along(m: &mut Mem, s: &mut Step) {
    let bugs = s.bugs;
    if bugs.shape_parent(m) == 0 {
        return;
    }
    if let Some(carrier) = carrier_of(m, bugs).filter(|_| bugs.is(m, mark::RIDES)) {
        let height = height_on(m, carrier, Block(bugs.shape_parent(m)));
        Body(bugs.0).set_ride_height(m, height);
    }
    settle(m, bugs);
    let block = Block::of(bugs);
    let ahead = turned_with(m, block, Short::new(0, 0, ONE));
    let taken = place_of_part(m, block.0).minus(bugs.at(m));
    let left = walk_from(m, s, bugs.at(m), taken);
    let cut = taken.short();
    s.way.x = s.way.x.wrapping_add(left.x.wrapping_sub(cut.x as i32));
    s.way.z = s.way.z.wrapping_add(left.z.wrapping_sub(cut.z as i32));
    set_direction(m, bugs, angle_of(ahead.x as i32, ahead.z as i32) as i16);
}

/// How high he stands on a carrier, seen from the part of it he stands on.
fn height_on(m: &Mem, carrier: Object, part: Block) -> i32 {
    let top = carrier.box_high(m).y as i32 + ABOVE_BOX;
    let on_part = carrier.traits(m) & kind_of::PARTS_CARRY != 0 || carrier.traits_2(m) & kind_of::GRIP_CARRIES != 0;
    if on_part { top.wrapping_sub(m.i32(part.shape_address(m) + 0x1c)) } else { top }
}

/// With a large thing in his hands he stops before a wall when the thing would touch it: the four sides of his box go ahead of him.
pub fn keep_held_thing_out_of_walls(m: &mut Mem, s: &mut Step) {
    const IN_HAND: i16 = 0x22;
    /// looks from here, so that a step does not count as a wall
    const HIGHER: i32 = 100;
    let bugs = s.bugs;
    let Some(held) = held_by(m, bugs) else { return };
    if held.traits(m) & kind_of::LARGE == 0 && held.kind(m) != IN_HAND || hitting::lets_go(m, s.now) {
        return;
    }
    let sides = ways_of_sides(m, s);
    let from = bugs.at(m).minus(Point::new(0, HIGHER, 0));
    for side in sides {
        let left = walk_from(m, s, from, side.point());
        for way in [&mut s.way, &mut s.way_before] {
            way.x = way.x.wrapping_add(left.x.wrapping_sub(side.x as i32));
            way.z = way.z.wrapping_add(left.z.wrapping_sub(side.z as i32));
        }
    }
}

/// The ways from his middle to where the four sides of his turned box will be, the lower x and z first.
fn ways_of_sides(m: &mut Mem, s: &Step) -> [Short; 4] {
    let (low, high) = (s.bugs.box_low(m), s.bugs.box_high(m));
    let corners = [(low.x, high.z), (high.x, high.z), (low.x, low.z), (high.x, low.z)].map(|(x, z)| s.turn.short(Short::new(x, 0, z)));
    // His middle counts as well: a side is never behind it.
    let (x, z) = (corners.map(|c| c.x), corners.map(|c| c.z));
    let least = |side: [i16; 4]| side.into_iter().fold(0, i16::min);
    let most = |side: [i16; 4]| side.into_iter().fold(0, i16::max);
    let way = s.way.short();
    let sides = [
        Short::new(least(x).wrapping_add(way.x), 0, 0),
        Short::new(most(x).wrapping_add(way.x), 0, 0),
        Short::new(0, 0, least(z).wrapping_add(way.z)),
        Short::new(0, 0, most(z).wrapping_add(way.z)),
    ];
    leave_in_memory(m, &sides);
    sides
}

/// The original works these four out at a fixed place. Nothing reads them there, but the comparison of whole recordings sees them.
fn leave_in_memory(m: &mut Mem, sides: &[Short; 4]) {
    const SIDES: u32 = 0x4b_3be0;
    const LAST_USED: u32 = 0x4b_3bc4;
    let mut at = SIDES;
    for side in sides {
        set_short(m, at, *side);
        at += 8;
    }
    m.set_u32(LAST_USED, at);
}
