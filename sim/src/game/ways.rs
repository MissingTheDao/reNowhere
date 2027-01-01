//! How an enemy finds a way: straight on, or if that is blocked, more and more to one side and the other.
use super::floor::{ground_at, mark, walk, Ground};
use super::maths::{Point, Short, Turn};
use super::object::{state, Object};
use super::script::conditions_player::bits::RIDES;
use crate::mem::Mem;

const TRIES: usize = 9;
/// The angles that are tried: up to 90 degrees in steps of 30, or up to 67.5 in steps of 22.5. The first list has straight on three times.
/// Both end with one more 0 for a thing that has tried them all; in the original that is what lies behind the lists.
const WIDE: [i16; TRIES + 1] = [0, 0, 0, 341, -341, 682, -682, 1023, -1023, 0];
const NARROW: [i16; TRIES + 1] = [0, 0, 0, 256, -256, 512, -512, 768, -768, 0];

/// A step down of more than this is a hole.
const EDGE: i32 = 200;

/// `Object::state_2`: there was a hole on one of the ways it has tried.
const SAW_A_HOLE: u32 = 0x20;

/// What the thing's move allows.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Allowed {
    pub other_rooms: bool,
    pub holes: bool,
    /// turns less to the side
    pub narrow: bool,
}

/// Turns a step of a thing until the way is free, and cuts it at walls. The thing itself turns after it, at once or slowly. If all ways are
/// blocked it turns around and stays where it is.
pub fn find_way(m: &mut Mem, o: Object, way: &mut Point, allowed: Allowed) {
    let turns = if allowed.narrow { &NARROW } else { &WIDE };
    let mut g = Ground::in_room(0);
    let mut tries = 0;
    let (to, room) = loop {
        let (to, room, free) = try_way(m, o, way.short(), turns[tries], allowed, &mut g);
        if !free {
            tries += 1;
        }
        if free || tries == TRIES {
            break (to, room);
        }
    };

    let player = Object::player(m).0;
    if allowed.other_rooms {
        const FLOOR_OF_PLAYER: u32 = 0x4b3248;
        let room = if o.carried_by_address(m) == player { m.i16(m.u32(FLOOR_OF_PLAYER)) } else { room };
        o.set_room(m, room);
    }

    let at_a_hole = o.state_2(m) & SAW_A_HOLE != 0 && !allowed.holes;
    // These two marks are not taken away here: one from an earlier step counts, too.
    let is_free = !allowed.other_rooms && !o.is(m, state::HIT_A_WALL) && tries < TRIES;
    let mut angles = o.angles(m);
    angles.y = angles.y.wrapping_add(if at_a_hole || is_free { turns[tries.min(TRIES - 1)] } else { turns[tries] >> 3 });
    *way = to;
    if tries == TRIES && o.is(m, state::HIT_A_WALL) {
        angles.y = angles.y.wrapping_add(0x800);
        *way = Point::default();
    }
    o.set_angles(m, angles);
}

/// Tries one direction: how far the way goes, the room it leads to, and whether the thing can take it.
fn try_way(m: &mut Mem, o: Object, step: Short, turn: i16, allowed: Allowed, g: &mut Ground) -> (Point, i16, bool) {
    let start = o.at(m);
    let mut angles = o.angles(m);
    angles.y = turn;
    let mut to = Turn::z_y_x(angles).long(step);
    // Only the sum of both sides is compared: a way that loses as much in x as it gains in z looks whole.
    let length = |p: Point| p.x.wrapping_add(p.z);
    let whole = length(to);

    let mut end = start;
    g.room = o.room(m);
    walk(m, &mut end, &mut to, g);
    let room = g.room;
    let is_cut = length(to) != whole;
    end = Point::new(start.x.wrapping_add(to.x), end.y, start.z.wrapping_add(to.z));
    look_down(m, o, start.y, end, g);

    o.set_slope(m, g.slope);
    let is_blocked = g.has(mark::BLOCKED) || !allowed.holes && g.has(mark::HOLE) || is_cut;
    if is_blocked {
        o.change_state(m, 0, state::HIT_A_WALL);
    }
    if g.has(mark::HOLE) {
        let state = o.state_2(m) | SAW_A_HOLE;
        o.set_state_2(m, state);
    }
    let may_go_there = allowed.other_rooms || room == o.room(m);
    (to, room, may_go_there && !is_blocked)
}

/// Is the end of the way a hole for this thing? A floor right below a hole is none, a floor far below is one.
fn look_down(m: &Mem, o: Object, height: i32, end: Point, g: &mut Ground) {
    let is_deep = |floor: i32| floor.wrapping_sub(height) > EDGE;
    let hole_instead = |g: &mut Ground| g.marks = g.marks & !(mark::FLOOR | mark::BLOCKED) | mark::HOLE;
    if o.is(m, state::FLOATS) {
        g.marks = g.marks & !mark::HOLE | mark::FLOOR;
    } else if g.has(mark::HOLE) {
        let mut below = Point::new(end.x, end.y.wrapping_add(1), end.z);
        g.room = o.room(m);
        ground_at(m, &mut below, g);
        if g.room == -1 {
            g.marks |= mark::HOLE;
            g.room = o.room(m);
        } else if g.has(mark::FLOOR) && is_deep(g.height) {
            hole_instead(g);
        }
    } else if g.has(mark::FLOOR) && !o.is(m, state::JUMPS | 8 | RIDES | state::FALLS) && is_deep((g.slope as i32).wrapping_add(end.y)) {
        hole_instead(g);
    }
}

#[cfg(test)]
mod tests {
    use super::super::script::tests::{memory, BUGS, THING};
    use super::*;

    const LEVEL: u32 = 0x40_0000;
    const WALL: u8 = 0x7f;

    /// One floor of three by three tiles; with `wall` the squares x 400 to 440 of the first two rows of tiles are one.
    fn level(wall: bool) -> Mem {
        let mut m = memory();
        m.add(LEVEL, vec![0; 0x1000]);
        m.set_i32(LEVEL, 1);
        let a = LEVEL + 4;
        for (at, v) in [(0, 3), (2, 10), (4, 3), (6, 3), (8, 960), (10, 960)] { m.set_u16(a + at, v); }
        for (at, v) in [(0x18, -500), (0x1c, 0x200), (0x20, 0x300)] { m.set_i32(a + at, v); }
        for row in 0..2 { m.set_u16(LEVEL + 0x200 + 2 * (3 * row + 1), 1); }
        if wall { for z in 0..8 { m.set_u8(LEVEL + 0x300 + 64 + 8 * z + 2, WALL); } }
        super::super::floor::set_up(&mut m, LEVEL);
        THING.set_room(&mut m, 3);
        BUGS.set_room(&mut m, 3);
        m
    }

    #[test]
    fn a_free_way_stays_as_it_is() {
        let mut m = level(false);
        THING.set_at(&mut m, Point::new(500, 0, 500));
        let mut way = Point::new(0, 0, 60);
        find_way(&mut m, THING, &mut way, Allowed::default());
        assert_eq!((way, THING.angles(&m).y, THING.state(&m)), (Point::new(0, 0, 60), 0, 0));
    }

    #[test]
    fn a_wall_all_around_turns_it_back() {
        let mut m = level(false);
        // everything is wall but the square it stands on
        for k in 0..128 { m.set_u8(LEVEL + 0x300 + k, WALL); }
        m.set_u8(LEVEL + 0x300 + 64 + 8 * 4 + 4, 0);
        THING.set_at(&mut m, Point::new(500, 0, 180));
        let mut way = Point::new(-60, 0, -60);
        find_way(&mut m, THING, &mut way, Allowed::default());
        assert!(THING.is(&m, state::HIT_A_WALL));
        assert_eq!((way, THING.angles(&m).y), (Point::default(), 0x800));
    }

    #[test]
    fn beside_a_wall_it_turns_slowly() {
        let mut m = level(true);
        THING.set_at(&mut m, Point::new(380, 0, 300));
        let mut way = Point::new(60, 0, 0);
        find_way(&mut m, THING, &mut way, Allowed::default());
        // the wall stays noted, so the thing turns by an eighth of the angle that was free
        assert!(THING.is(&m, state::HIT_A_WALL));
        assert!(way != Point::default() && [-341, 341, -682, 682, -1023, 1023].map(|a| a >> 3).contains(&THING.angles(&m).y), "{way:?} {}", THING.angles(&m).y);
    }
}
