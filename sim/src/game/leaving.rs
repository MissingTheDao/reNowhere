//! How a thing leaves the level: out of the lists, its parts back into the store, and everything that held on to it lets go.
use super::moving::{place, place_block};
use super::object::{shape, state, Object};
use super::pool::free_parts;
use super::script::conditions_player::bits::RIDES;
use super::World;
use crate::mem::Mem;

/// All things of the level, whether they take part or not. Linked at the first place of a thing.
pub const LEVEL_LIST: u32 = 0x4b3740;
/// The things that take part in this step; see `Object::all`.
pub const STEP_LIST: u32 = 0x4b39ac;
/// The thing the camera follows.
pub const FOLLOWED: u32 = 0x4b39b8;

const FREE: u32 = 1;
/// Bits of `Object::state`: on its way with the one that carries it, and let go of.
const CARRIED_ON_THE_WAY: u32 = 0x800;
const LET_GO: u32 = 0x1000;
/// Bits of `Object::state_2`: things may hang on it; it goes together with the one that carries it.
const HAS_RIDERS: u32 = 0x800;
const GOES_WITH_CARRIER: u32 = 0x400;

const SCRIPTED: i16 = 0xe;

/// Takes a record out of a list that is linked at its first place, marks it as free and answers with the list's first record.
pub fn unlink(m: &mut Mem, first: u32, gone: u32) -> u32 {
    if first == 0 {
        return 0;
    }
    if first == gone {
        // The first one keeps its link when it goes, all others lose it.
        m.set_u32(gone + 4, FREE);
        return m.u32(gone);
    }
    let mut before = first;
    while m.u32(before) != 0 && m.u32(before) != gone {
        before = m.u32(before);
    }
    if m.u32(before) == gone {
        let next = m.u32(gone);
        m.set_u32(gone + 4, FREE);
        m.set_u32(before, next);
        m.set_u32(gone, 0);
    }
    first
}

/// It stands by itself again, with a shape of its own.
fn is_carried_no_more(m: &mut Mem, o: Object) {
    o.set_shape_parent(m, 0);
    o.set_shape_address(m, o.0 + shape::OWN);
    o.set_carried_by_address(m, 0);
}

/// Lets go what a thing carries, into the room of that thing.
fn drop_carried(m: &mut Mem, from: Object, carried: Object) {
    carried.change_state(m, CARRIED_ON_THE_WAY | RIDES | state::FLOATS, 0);
    let room = from.room(m);
    carried.set_room(m, room);
    is_carried_no_more(m, carried);
    place(m, carried);
}

/// Its parts, its place in the level and its sounds.
fn give_back(w: &mut World, o: Object) {
    const STOP_SOUNDS_OF: u32 = 0x41f5d0;
    free_parts(w.m, o);
    let first = w.m.u32(LEVEL_LIST);
    let first = unlink(w.m, first, o.0);
    w.m.set_u32(LEVEL_LIST, first);
    w.out.sound_call(w.m, STOP_SOUNDS_OF, &[o.0]);
}

/// Takes a thing out of the level.
pub fn take_out(w: &mut World, o: Object) {
    let m = &mut *w.m;
    let player = Object::player(m);
    if m.u32(FOLLOWED) == o.0 {
        m.set_u32(FOLLOWED, player.0);
    }
    if player.carries_address(m) == o.0 {
        player.set_carries_address(m, 0);
    }
    let carrier = Object(o.carried_by_address(m));
    if carrier.0 != 0 {
        if carrier.carries_address(m) == o.0 {
            carrier.set_carries_address(m, 0);
        }
        o.set_carried_by_address(m, 0);
    }
    let carried = Object(o.carries_address(m));
    if carried.0 != 0 {
        drop_carried(m, o, carried);
        carried.set_animation(m, 0);
        o.set_carries_address(m, 0);
    }
    leave_step(m, o);
    give_back(w, o);
    release_riders(w, o);
}

/// Out of the list of this step. The thing keeps its own link, so that someone who stands on it still finds the next one.
fn leave_step(m: &mut Mem, o: Object) {
    let next = o.next_address(m);
    if m.u32(STEP_LIST) == o.0 {
        m.set_u32(STEP_LIST, next);
        return;
    }
    let before = Object::all(m).find(|b| b.next_address(m) == o.0);
    if let Some(before) = before {
        before.set_next_address(m, next);
    }
}

/// What hung on a thing that is gone goes with it, or stands by itself from now on.
///
/// A thing that goes here stays in the list of the step, as in the original: what it does in this step it still does, although its place
/// in the store is free.
fn release_riders(w: &mut World, gone: Object) {
    if gone.state_2(w.m) & HAS_RIDERS == 0 {
        return;
    }
    let mut next = w.m.u32(LEVEL_LIST);
    while next != 0 {
        let o = Object(next);
        if o.carried_by_address(w.m) == gone.0 {
            if o.state_2(w.m) & GOES_WITH_CARRIER != 0 {
                let carried = Object(o.carries_address(w.m));
                if carried.0 != 0 && carried.state_2(w.m) & GOES_WITH_CARRIER == 0 {
                    drop_carried(w.m, o, carried);
                    carried.change_state(w.m, 0, LET_GO);
                    if carried.kind(w.m) == SCRIPTED {
                        carried.set_animation(w.m, 0);
                    }
                }
                // Read before the link goes, and before the riders of this one go: the next one can be among them.
                next = o.next_active(w.m);
                give_back(w, o);
                release_riders(w, o);
                continue;
            }
            is_carried_no_more(w.m, o);
            o.change_state(w.m, RIDES | state::FLOATS, LET_GO | state::FALLS | state::STANDS);
            place_block(w.m, o.0 + 0x7c);
        }
        if o.carries_address(w.m) == gone.0 {
            o.set_carries_address(w.m, 0);
        }
        next = o.next_active(w.m);
    }
}

#[cfg(test)]
mod tests {
    use super::super::script::tests::{memory, Nothing, BUGS, THING};
    use super::*;
    use crate::Sim;

    const RIDER: Object = Object(THING.0 + 0x400);

    /// Bugs, the thing and its rider in the level and in the step.
    fn level() -> Mem {
        let mut m = memory();
        m.set_u32(LEVEL_LIST, BUGS.0);
        m.set_u32(STEP_LIST, BUGS.0);
        for (o, next) in [(BUGS, THING.0), (THING, RIDER.0), (RIDER, 0)] {
            o.set_next_active(&mut m, next);
            o.set_next_address(&mut m, next);
        }
        THING.set_state_2(&mut m, HAS_RIDERS);
        RIDER.set_shape_address(&mut m, RIDER.0 + shape::HELD);
        RIDER.set_carried_by_address(&mut m, THING.0);
        m
    }

    fn take(m: &mut Mem) -> Vec<u32> {
        let mut out = Nothing::default();
        take_out(&mut World { m, sim: &Sim {}, out: &mut out }, THING);
        out.sounds
    }

    #[test]
    fn a_rider_stays() {
        let mut m = level();
        m.set_u32(FOLLOWED, THING.0);
        assert_eq!(take(&mut m), [0x41f5d0]);
        assert_eq!((m.u32(FOLLOWED), THING.status(&m), RIDER.status(&m)), (BUGS.0, 1, 0));
        assert_eq!((BUGS.next_active(&m), BUGS.next_address(&m)), (RIDER.0, RIDER.0));
        assert_eq!((RIDER.carried_by_address(&m), RIDER.state(&m), RIDER.shape_address(&m)), (0, 0x1202, RIDER.0 + shape::OWN));
    }

    #[test]
    fn a_rider_goes_along_but_stays_in_the_step() {
        let mut m = level();
        RIDER.set_state_2(&mut m, GOES_WITH_CARRIER);
        assert_eq!(take(&mut m), [0x41f5d0, 0x41f5d0]);
        assert_eq!((THING.status(&m), RIDER.status(&m)), (1, 1));
        assert_eq!((BUGS.next_active(&m), BUGS.next_address(&m)), (0, RIDER.0));
    }

    #[test]
    fn only_the_first_of_a_list_keeps_its_link() {
        let mut m = level();
        assert_eq!(unlink(&mut m, BUGS.0, BUGS.0), THING.0);
        assert_eq!(BUGS.next_active(&m), THING.0);
        assert_eq!(unlink(&mut m, THING.0, RIDER.0), THING.0);
        assert_eq!((THING.next_active(&m), RIDER.status(&m)), (0, 1));
        assert_eq!(unlink(&mut m, THING.0, BUGS.0), THING.0);
    }
}
