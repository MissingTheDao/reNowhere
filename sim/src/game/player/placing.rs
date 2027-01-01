//! He takes his place at the end of the way.
use super::super::contact::corner_in;
use super::super::maths::{Point, Short, Turn};
use super::super::moving::{self, place_of_part};
use super::super::pose::Block;
use super::moves::Move;
use super::{carrier_of, kind_of, leave_carrier, mark, set_lean, settle, walk_from, Body, Step};
use crate::mem::Mem;

pub fn place(m: &mut Mem, s: &mut Step) {
    let (bugs, body) = (s.bugs, Body(s.bugs.0));
    let does = s.now.does(m);
    if does & Move::HANGS != 0 {
        let height = body.ride_height(m).wrapping_add(s.way.y);
        body.set_ride_height(m, height);
        take_place_on_carrier(m, s);
    } else if bugs.shape_parent(m) != 0 {
        // The way is the level's. His seat counts from the carrier, of which only the direction is looked at here.
        let direction = carrier_of(m, bugs).map_or(0, |c| c.angles(m).y);
        s.way = Turn::z_y_x(Short::new(0, direction.wrapping_neg(), 0)).point(s.way);
        let seat = body.ride_at(m).plus(s.way);
        body.set_ride_at(m, seat);
        take_place_on_carrier(m, s);
    } else {
        let at = bugs.at(m).plus(s.way);
        bugs.set_at(m, at);
        if does & Move::BY_LEVEL != 0 {
            // Only the place counts, his turn stays as it was.
            Block::of(bugs).set_place(m, at);
        } else {
            moving::place(m, bugs);
        }
    }
}

/// His place in the level follows from his seat.
fn take_place_on_carrier(m: &mut Mem, s: &Step) {
    settle(m, s.bugs);
    let at = place_of_part(m, Block::of(s.bugs).0);
    s.bugs.set_at(m, at);
}

/// On a carrier he has to stay in its box, or he goes on by himself from there.
pub fn stay_on(m: &mut Mem, s: &mut Step) {
    let bugs = s.bugs;
    if !bugs.is(m, mark::RIDES) {
        return;
    }
    let off = mark::RIDES | mark::FLOATS | mark::FALLS;
    let Some(carrier) = carrier_of(m, bugs).filter(|c| c.traits(m) & kind_of::CARRIES != 0) else {
        return bugs.change_state(m, off, mark::STANDS);
    };
    if corner_in(m, bugs, carrier) && !bugs.is(m, mark::STANDS) {
        return carrier.change_state(m, 0, mark::TOUCHED);
    }
    let (at, middle) = (bugs.at(m), carrier.at(m));
    let way = walk_from(m, s, Point { y: at.y, ..middle }, Point { y: 0, ..at.minus(middle) });
    bugs.set_at(m, Point { y: at.y, ..middle.plus(way) });
    set_lean(m, bugs, 0);
    leave_carrier(m, bugs);
    bugs.change_state(m, off, mark::STANDS);
    settle(m, bugs);
}
