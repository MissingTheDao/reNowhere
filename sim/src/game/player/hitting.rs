//! What he does to others: he hits, throws or puts down what he holds, and makes a rope swing.
use super::super::contact::{holding, push_out, standing_in};
use super::super::maths::{Point, Short};
use super::super::object::Object;
use super::super::script::fields::game;
use super::moves::Move;
use super::{carrier_of, held_by, kind_of, mark, move_of, settle, use_own_shape, walk_from, Body, Step, ACTOR};
use crate::mem::Mem;

pub fn act(m: &mut Mem, s: &mut Step) {
    let does = s.now.does(m);
    if does & (Move::HITS | Move::HITS_WITH_BODY) != 0 {
        s.bugs.change_state(m, 0, mark::READY_TO_ACT);
    } else {
        s.bugs.change_state(m, mark::READY_TO_ACT, 0);
    }
    if does & Move::HITS_WITH_BODY != 0 {
        hit_with_body(m, s.bugs);
    }
    let has_hand = s.bugs.grip_part(m) != 0;
    if does & Move::HITS != 0 && has_hand {
        hit_with_hand(m, s.bugs);
    }
    if has_hand && lets_go(m, s.now) {
        if let Some(held) = held_by(m, s.bugs) {
            throw(m, s, held);
            forget_held_box(m, s.bugs);
        }
    }
    if does & Move::HANGS != 0 {
        swing_rope(m, s.bugs);
    }
}

/// The move throws what he holds, or puts it down.
pub fn lets_go(m: &Mem, now: Move) -> bool {
    now.does(m) & Move::THROWS != 0 || now.how(m) & Move::PUTS_DOWN != 0
}

/// Of the things that act only those can be hit whose move allows it.
fn can_be_hit(m: &Mem, o: Object) -> bool {
    o.kind(m) != ACTOR || move_of(m, o).is_some_and(|v| v.does(m) & Move::CAN_BE_HIT != 0)
}

/// `by`: the number of what it believes has hit it. The thing takes the damage when it is its turn.
pub fn hurt(m: &mut Mem, o: Object, by: u32, damage: u16, marks: u32) {
    o.change_state(m, 0, mark::HIT_BY_BUGS | marks);
    o.set_damage(m, damage);
    Body(o.0).set_hurt_by(m, by);
}

/// Bugs has the number 1 as the one who hurts, and remembers whom he has hurt.
pub const BUGS: u32 = 1;

pub fn remember(m: &mut Mem, bugs: Object, victim: Object) {
    let id = victim.id(m) as u32;
    Body(bugs.0).set_hurt_by(m, id);
}

/// No move of the levels does this.
fn hit_with_body(m: &mut Mem, bugs: Object) {
    if let Some(victim) = standing_in(m, bugs, kind_of::TARGET).filter(|&o| can_be_hit(m, o)) {
        hurt(m, victim, BUGS, 1, 0);
        remember(m, bugs, victim);
    }
}

/// Hits what is where his hand is. With something in it, that thing's own move says how much it hurts.
fn hit_with_hand(m: &mut Mem, bugs: Object) {
    let hand = bugs.grip(m).short();
    let Some(victim) = holding(m, bugs, hand, kind_of::TARGET, 0).filter(|&o| can_be_hit(m, o)) else { return };
    if let Some(weapon) = held_by(m, bugs) {
        let damage = move_of(m, weapon).map_or(1, |v| v.damage(m));
        let id = weapon.id(m) as u32;
        hurt(m, victim, id, damage, mark::HIT);
    } else {
        hurt(m, victim, BUGS, 1, 0);
    }
    remember(m, bugs, victim);
}

/// What he holds is at his hand from now on, but not behind a wall.
fn throw(m: &mut Mem, s: &mut Step, held: Object) {
    let bugs = s.bugs;
    let how = if s.now.how(m) & Move::PUTS_DOWN != 0 { mark::PUT_DOWN } else { mark::THROWN };
    held.change_state(m, mark::HELD | mark::FLOATS | mark::STANDS, how);
    let (at, hand) = (bugs.at(m), bugs.grip(m));
    let mut way = hand.minus(at).short();
    push_out(m, bugs, &mut way, kind_of::WALL);
    let way = walk_from(m, s, at, Point::new(way.x as i32, 0, way.z as i32));
    held.set_at(m, Point { y: hand.y, ..at.plus(way) });
    use_own_shape(m, held);
    let (room, direction) = (bugs.room(m), bugs.angles(m).y);
    held.set_room(m, room);
    super::set_direction(m, held, direction);
    held.set_carried_by_address(m, 0);
    bugs.set_carries_address(m, 0);
    settle(m, held);
}

/// His box when he holds nothing large.
pub fn forget_held_box(m: &mut Mem, bugs: Object) {
    const HALF_WIDTH: i16 = 70;
    const HALF_DEPTH: i16 = 40;
    let (low, high) = (bugs.box_low(m), bugs.box_high(m));
    bugs.set_box_low(m, Short::new(-HALF_WIDTH, low.y, -HALF_DEPTH));
    bugs.set_box_high(m, Short::new(HALF_WIDTH, high.y, HALF_DEPTH));
    bugs.set_width(m, 80);
    bugs.set_reach_square(m, 80 * 80);
}

/// On a rope one of the buttons makes it swing more.
fn swing_rope(m: &mut Mem, bugs: Object) {
    const PRESSED: u32 = 0x1_000a;
    const SWINGS: u8 = 8;
    /// field of a rope: how strongly it swings
    const STRENGTH: u32 = 0x144;
    if m.u8(game(m) + PRESSED) & SWINGS == 0 {
        return;
    }
    if let Some(rope) = carrier_of(m, bugs).filter(|r| r.traits(m) & kind_of::STILL_ROPE == 0) {
        let strength = m.i32(rope.0 + STRENGTH).wrapping_add(4);
        m.set_i32(rope.0 + STRENGTH, strength);
    }
}
