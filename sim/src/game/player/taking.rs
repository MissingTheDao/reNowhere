//! Things he can take: he looks for one before him, and takes it in his hands.
use super::super::animation::set_shape;
use super::super::contact::holding;
use super::super::maths::{Point, Short, Turn};
use super::super::object::{shape, Object};
use super::moves::Move;
use super::{carrier_of, held_by, kind_of, mark, own, settle, some, Step};
use crate::mem::Mem;

/// He reaches this far.
const REACH: i16 = 100;

/// The thing with one of the `wanted` traits that is so far ahead of him and aside.
pub fn thing_ahead(m: &Mem, bugs: Object, aside: i16, ahead: i16, wanted: u32) -> Option<Object> {
    const ABOVE_FEET: i16 = -50;
    let place = Turn::z_y_x(bugs.angles(m)).long(Short::new(aside, ABOVE_FEET, ahead)).plus(bugs.at(m));
    holding(m, bugs, place.short(), wanted, kind_of::SOFT)
}

/// When he stands still and touches nothing he can still take what is before him.
pub fn look_ahead(m: &mut Mem, s: &mut Step) {
    if s.met.is_some() || s.way != Point::default() {
        return;
    }
    s.met = thing_ahead(m, s.bugs, 0, REACH, kind_of::TAKEABLE);
    if let Some(thing) = s.met {
        m.set_u32(own::IN_REACH, thing.0);
        s.bugs.change_state(m, 0, mark::AT_THING);
        thing.change_state(m, 0, mark::TOUCHED);
    }
}

/// Some moves take what he touched last. A large thing has to be right before him still, or a little to one side.
pub fn take(m: &mut Mem, s: &Step) {
    let bugs = s.bugs;
    if held_by(m, bugs).is_some() || s.now.does(m) & Move::TAKES == 0 || bugs.grip_part(m) == 0 {
        return;
    }
    let touched = some(m.u32(own::IN_REACH)).filter(|&o| o.traits(m) & kind_of::TAKEABLE != 0 && carrier_of(m, bugs) != Some(o));
    let Some(mut thing) = touched else { return };
    if thing.traits(m) & kind_of::LARGE != 0 {
        let look = |aside| thing_ahead(m, bugs, aside, REACH, kind_of::TAKEABLE);
        let Some(there) = [0, -REACH, REACH].into_iter().find_map(look) else { return };
        thing = there;
    }
    if let Some(other) = carrier_of(m, thing).filter(|c| held_by(m, *c) == Some(thing)) {
        other.set_carries_address(m, 0);
        thing.set_carried_by_address(m, 0);
    }
    m.set_u32(own::IN_REACH, 0);
    put_in_hands(m, bugs, thing);
}

fn put_in_hands(m: &mut Mem, bugs: Object, thing: Object) {
    bugs.set_carries_address(m, thing.0);
    thing.change_state(m, mark::PUT_DOWN | mark::THROWN | mark::RIDES | mark::STANDS, mark::HELD);
    let hand = bugs.grip_part(m);
    thing.set_shape_parent(m, hand);
    thing.set_shape_address(m, thing.0 + shape::HELD);
    set_shape(m, thing.0 + shape::HELD);
    thing.set_carried_by_address(m, bugs.0);
    settle(m, thing);
}
