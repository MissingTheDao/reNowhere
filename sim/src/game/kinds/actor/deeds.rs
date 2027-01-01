//! What happens when a trigger of an actor holds: sounds, new things, somebody taken along or let go, Bugs told what to do, the level left.
use super::super::super::animation::set_shape;
use super::super::super::contact::{side_of_player, Side};
use super::super::super::hurting::die;
use super::super::super::maths::Short;
use super::super::super::moving::{place_block, place_of_part};
use super::super::super::object::{point, set_point, shape, state, Object};
use super::super::super::pool;
use super::super::super::pose::Block;
use super::super::super::sequence::{make_player, put_player};
use super::super::super::{sounds, World};
use super::super::trigger::{does, thing_with, Trigger};
use super::riding::{is_carried_no_more, stand_alone};
use super::{go, mark, RIDES};
use crate::helpers::rand;
use crate::mem::Mem;

/// More bits of `Trigger::does`. What the argument and the second argument mean stands behind them.
mod more {
    /// this thing gets off what it hangs on
    pub const GET_OFF: u32 = 0x8;
    /// makes a thing after the pattern with the second number, where the hand is; and it looks anywhere
    pub const MAKE: u32 = 0x100;
    pub const MAKE_TURNED: u32 = 0x4_0000;
    /// takes the thing with the second number into the hand
    pub const TAKE: u32 = 0x2000_0000;
    /// with MAKE: the new thing goes along with the hand. With TAKE: the thing does not count as carried
    pub const GOES_ALONG: u32 = 0x80;
    /// with MAKE and TAKE: not this thing has it, but Bugs. Alone: this thing goes along with Bugs
    pub const ON_BUGS: u32 = 0x1000;
    /// with MAKE and TAKE: it gets this thing's value
    pub const WITH_VALUE: u32 = 0x100_0000;
    /// leads to the state in the argument if Bugs is before this thing, to the second one if he is behind it
    pub const BY_SIDE: u32 = 0x20;
    /// from another level Bugs comes back to this place
    pub const WAY_BACK: u32 = 0x10_0000;
    /// Bugs is put where the hand is and looks as this thing does
    pub const PUT_BUGS: u32 = 0x800;
    pub const LET_GO: u32 = 0x4000;
}

/// What came of a trigger.
pub(super) enum Done {
    /// it had no answer for this case: the next one has its turn, whatever this one says about that
    Not,
    LeadsTo(u16),
    Goes,
}

/// Does everything a trigger says except for its script.
pub(super) fn happen(w: &mut World, o: Object, t: Trigger, what: u32) -> Done {
    let has = |bit: u32| what & bit != 0;
    if has(more::GET_OFF) && o.carried_by_address(w.m) != 0 {
        get_off(w.m, o);
    }
    sound(w, o, t, what);
    let m = &mut *w.m;
    let Some(leads_to) = with_somebody(m, o, t, what) else { return Done::Not };

    if has(does::LEAVE_LEVEL) {
        t.leave_level(m);
    }
    if has(does::MAKE_PLAYER) {
        let how = t.argument_2(m) as u16;
        make_player(m, o, how);
    }
    if has(more::WAY_BACK) {
        set_way_back(m, o);
    }
    if has(more::PUT_BUGS) {
        put_bugs(m, o);
    }
    if has(more::LET_GO) {
        let_go(m, o);
    }
    if has(does::THING_GOES) {
        const KILLS_BUGS: u32 = 1;
        if t.argument_2(m) != KILLS_BUGS {
            return Done::Goes;
        }
        let how = t.argument(m) as u16;
        die(w, how, None);
    }
    Done::LeadsTo(leads_to)
}

/// The deeds of which a trigger does only the first it names. The answer is where it leads to; none if Bugs is on neither side.
fn with_somebody(m: &mut Mem, o: Object, t: Trigger, what: u32) -> Option<u16> {
    let has = |bit: u32| what & bit != 0;
    if has(more::MAKE | more::MAKE_TURNED) {
        make(m, o, t, what);
    } else if has(more::TAKE) {
        if let Some(thing) = thing_with(m, t.argument_2(m)) {
            take(m, o, thing, what);
        }
    } else if has(more::ON_BUGS) {
        hang_on_bugs(m, o);
    } else if has(more::BY_SIDE) {
        return match side_of_player(m, o) {
            Side::Before => Some(t.argument(m) as u16),
            Side::Behind => Some(t.argument_2(m) as u16),
            Side::Beside => None,
        };
    } else if has(does::REMOVE_OTHER) {
        if let Some(other) = thing_with(m, t.argument_2(m)) {
            go(m, other);
        }
    }
    Some(t.leads_to(m))
}

/// A trigger here either starts its sound or stops it, never both.
fn sound(w: &mut World, o: Object, t: Trigger, what: u32) {
    let number = t.argument(w.m) as i16;
    if what & does::SOUND_STARTS != 0 {
        sounds::start(w, Some(o), number);
    } else if what & does::SOUND_STOPS != 0 {
        sounds::stop(w, o, number);
    }
}

fn place_in_level(m: &Mem, o: Object) -> super::Point {
    place_of_part(m, Block::of(o).0)
}

/// Stands alone where it is in the level now. The marks of a rider stay on it.
fn get_off(m: &mut Mem, o: Object) {
    is_carried_no_more(m, o);
    let at = place_in_level(m, o);
    o.set_at(m, at);
    stand_alone(m, o);
}

fn make(m: &mut Mem, o: Object, t: Trigger, what: u32) {
    /// all directions of a full turn
    const ANY_DIRECTION: u32 = 0xfff;
    let hand = o.grip_part(m);
    let (at, angles) = (if hand != 0 { o.grip(m) } else { o.at(m) }, o.angles(m));
    let pattern = t.argument_2(m) as i16;
    let Some(new) = pool::make(m, pattern, Some(at), Some(angles)) else { return };
    give_value(m, o, new, what);
    if what & more::GOES_ALONG != 0 {
        return hang(m, o, new, what);
    }
    if hand != 0 {
        let scale = point(m, Block(hand).shape_address(m));
        new.set_scale(m, scale);
    }
    let room = o.room(m);
    new.set_room(m, room);
    if what & more::MAKE_TURNED != 0 {
        let y = (rand(m) & ANY_DIRECTION) as i16;
        let angles = new.angles(m);
        new.set_angles(m, Short { y, ..angles });
    }
}

fn give_value(m: &mut Mem, o: Object, thing: Object, what: u32) {
    if what & more::WITH_VALUE != 0 {
        let value = o.value(m);
        thing.set_value(m, value);
    }
}

/// A slip of the original: if somebody else has the thing, not the thing but the one that takes it loses the marks of a rider.
fn take(m: &mut Mem, o: Object, thing: Object, what: u32) {
    give_value(m, o, thing, what);
    if thing.carried_by_address(m) != 0 {
        is_carried_no_more(m, thing);
        o.change_state(m, RIDES | state::FLOATS, 0);
    }
    if what & more::GOES_ALONG == 0 {
        o.set_carries_address(m, thing.0);
    }
    hang(m, o, thing, what);
}

/// Hangs a thing in full size on the hand of `o`, on `o` itself if that has none, or on Bugs. The room is that of `o` in any case.
fn hang(m: &mut Mem, o: Object, thing: Object, what: u32) {
    const BUGS: u16 = 1;
    /// bit of `Object::state_2`: things may hang on it
    const HAS_RIDERS: u32 = 0x800;
    if thing.id(m) == BUGS {
        camera_begins_anew(m);
    }
    let (carrier, parent) = if what & more::ON_BUGS != 0 {
        let player = Object::player(m);
        (player, Block::of(player).0)
    } else {
        let state = o.state_2(m) | HAS_RIDERS;
        o.set_state_2(m, state);
        let hand = o.grip_part(m);
        (o, if hand != 0 { hand } else { Block::of(o).0 })
    };
    let room = o.room(m);
    hang_by(m, thing, carrier, parent, room);
}

fn hang_by(m: &mut Mem, thing: Object, carrier: Object, parent: u32, room: i16) {
    let held = thing.0 + shape::HELD;
    set_shape(m, held);
    thing.set_carried_by_address(m, carrier.0);
    thing.set_shape_parent(m, parent);
    thing.set_shape_address(m, held);
    thing.set_room(m, room);
    place_block(m, Block::of(thing).0);
    let at = place_in_level(m, thing);
    thing.set_at(m, at);
}

fn camera_begins_anew(m: &mut Mem) {
    const CHOSEN_DIRECTION: u32 = 0x4b_3c20;
    const BUGS_WAS_PUT: u32 = 0x4b_3748;
    m.set_u16(CHOSEN_DIRECTION, 0xffff);
    let put = m.u32(BUGS_WAS_PUT) | 1;
    m.set_u32(BUGS_WAS_PUT, put);
}

/// This thing goes along with Bugs, in full size, also when it leaves him again.
fn hang_on_bugs(m: &mut Mem, o: Object) {
    let full = 0x1000;
    o.set_scale(m, super::Point::new(full, full, full));
    let player = Object::player(m);
    let room = player.room(m);
    hang_by(m, o, player, Block::of(player).0, room);
}

fn set_way_back(m: &mut Mem, o: Object) {
    const PLACE: u32 = 0x4b_2460;
    const DIRECTION: u32 = 0x4b_246c;
    let (at, angles) = (o.at(m), o.angles(m));
    set_point(m, PLACE, at);
    m.set_i32(DIRECTION, angles.y as i32);
}

fn put_bugs(m: &mut Mem, o: Object) {
    let at = if o.grip_part(m) != 0 { o.grip(m) } else { o.at(m) };
    put_player(m, at);
    let player = Object::player(m);
    let (direction, angles) = (o.angles(m).y, player.angles(m));
    player.set_angles(m, Short { y: direction, ..angles });
}

/// Lets go what it carries, right where that is, upright.
fn let_go(m: &mut Mem, o: Object) {
    const OF_THE_WAY: u32 = state::JUMPS | mark::COMES_DOWN | state::FALLS | mark::ON_THE_WAY;
    let carried = Object(o.carries_address(m));
    if carried.0 == 0 {
        return;
    }
    carried.change_state(m, OF_THE_WAY, mark::LET_GO);
    let (at, room, angles) = (place_in_level(m, carried), o.room(m), carried.angles(m));
    carried.set_at(m, at);
    carried.set_room(m, room);
    carried.set_angles(m, Short { x: 0, z: 0, ..angles });
    stand_alone(m, carried);
    o.set_carries_address(m, 0);
}

#[cfg(test)]
mod tests {
    use super::super::super::super::leaving::LEVEL_LIST;
    use super::super::super::super::script::tests::{memory, Nothing, BUGS, SCRIPT, THING};
    use super::super::Point;
    use super::*;
    use crate::Sim;

    const T: Trigger = Trigger(SCRIPT.0 + 0x100);
    const OTHER: Object = Object(SCRIPT.0 + 0x400);

    fn level() -> Mem {
        let mut m = memory();
        m.set_u32(LEVEL_LIST, OTHER.0);
        OTHER.set_id(&mut m, 5);
        T.set_argument_2(&mut m, 5);
        T.set_leads_to(&mut m, 0x20);
        for o in [THING, BUGS, OTHER] {
            o.set_shape_address(&mut m, o.0 + shape::OWN);
            o.set_scale(&mut m, Point::new(0x1000, 0x1000, 0x1000));
        }
        THING.set_at(&mut m, Point::new(10, 20, 30));
        place_block(&mut m, Block::of(THING).0);
        m
    }

    fn act(m: &mut Mem, what: u32) -> Done {
        happen(&mut World { m, sim: &Sim {}, out: &mut Nothing::default() }, THING, T, what)
    }

    #[test]
    fn a_thing_is_taken_and_let_go() {
        let mut m = level();
        assert!(matches!(act(&mut m, more::TAKE), Done::LeadsTo(0x20)));
        assert_eq!((THING.carries_address(&m), OTHER.carried_by_address(&m), OTHER.at(&m)), (OTHER.0, THING.0, Point::new(10, 20, 30)));
        act(&mut m, more::LET_GO);
        assert_eq!((THING.carries_address(&m), OTHER.carried_by_address(&m), OTHER.shape_address(&m)), (0, 0, OTHER.0 + shape::OWN));
        assert!(OTHER.is(&m, mark::LET_GO));
    }

    #[test]
    fn the_side_decides_where_it_leads() {
        for (z, state) in [(-100, Some(7)), (100, Some(5)), (0, None)] {
            let mut m = level();
            T.set_argument(&mut m, 7);
            let at = THING.at(&m);
            BUGS.set_at(&mut m, Point { z: at.z + z, ..at });
            let led = match act(&mut m, more::BY_SIDE) {
                Done::LeadsTo(state) => Some(state),
                _ => None,
            };
            assert_eq!(led, state);
        }
    }

    #[test]
    fn another_thing_goes_or_this_one() {
        let mut m = level();
        assert!(matches!(act(&mut m, does::REMOVE_OTHER), Done::LeadsTo(_)));
        assert!(OTHER.is(&m, super::super::GOES));
        assert!(matches!(act(&mut m, does::THING_GOES), Done::Goes));
    }
}
