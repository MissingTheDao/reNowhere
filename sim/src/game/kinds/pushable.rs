//! Crates and blocks Bugs can push. Bugs says how far he pushes in this step; the block goes as far as things, walls and edges let it, and he
//! follows. It scrapes over the floor meanwhile, and falls as everything does.
use super::super::contact::{push_out, standing_in, traits};
use super::super::floor::{ground_at, mark, walk, Ground};
use super::super::maths::{Point, Short, Turn};
use super::super::moving::{self, place};
use super::super::object::{state, view, Object};
use super::super::{sounds, thing_scripts, World};
use super::trigger::Trigger;
use super::{build_from_one_shape, set_up};
use crate::mem::Mem;

view! {
    /// What a block keeps in its thing.
    Pushable {
        /// number of the thing that touched it last
        touched_by, set_touched_by: u32 at 0x34;
        /// how far Bugs pushes it in this step
        push_x, set_push_x: i16 at 0x40;
        push_z, set_push_z: i16 at 0x44;
        /// see `rule`
        rules, set_rules: u16 at 0x17c;
    }
}

/// Bits of `Pushable::rules`: how the level lets it move. All blocks of the game go along one of the two directions only, most stop at
/// edges, and a few can not come back; the others are never used. Bit 8 is set in every one, but nothing here asks for it.
mod rule {
    pub const ALONG_X: u16 = 0x1;
    pub const ALONG_Z: u16 = 0x2;
    /// goes the whole slanting way at once, without looking at each of its corners
    pub const AT_ONCE: u16 = 0x4;
    pub const FLOATS: u16 = 0x20;
    /// does not move at all: Bugs is pushed back
    pub const STANDS_FAST: u16 = 0x40;
    pub const STOPS_AT_EDGES: u16 = 0x80;
    /// never towards smaller / larger x or z
    pub const NEVER_DOWN: u16 = 0x100;
    pub const NEVER_UP: u16 = 0x200;
}

/// Bits of `Object::state`: Bugs pushes this one; and of Bugs himself: he pushes.
const IS_PUSHED: u32 = 0x8000;
const PUSHES: u32 = 0x4000;
/// at an end of its way; only platforms say it
const AT_AN_END: u32 = 0x2000;
/// something touched it that does not hurt it
const TOUCHED: u32 = 0x4000_0000;
/// Bit of `Object::state_2`: it was pushed in the step before.
const WAS_PUSHED: u32 = 0x8000;

pub fn step(w: &mut World, o: Object) {
    /// bit of `Object::traits`: the level's spaces do something with it
    const ASKS_SPACES: u32 = 0x100_0000;
    let block = Pushable(o.0);
    if o.parts_address(w.m) == 0 {
        begin(w, o);
    }
    // The original takes a leftover for the ceiling if there is no floor. Only what jumps asks for it, and blocks do not.
    let mut g = Ground::in_room(o.room(w.m));
    if block.rules(w.m) & rule::STANDS_FAST != 0 {
        push_back(w.m, block);
    } else if is_pushed(w.m, o) {
        if block.rules(w.m) & rule::AT_ONCE != 0 {
            go_at_once(w.m, o, &mut g);
        } else {
            go(w, o, &mut g);
        }
        run_trigger(w, o);
        o.set_carried_by_address(w.m, 0);
    } else if o.state_2(w.m) & WAS_PUSHED != 0 {
        let state = o.state_2(w.m) & !WAS_PUSHED;
        o.set_state_2(w.m, state);
        scrape(w, o, false);
    }

    let mut way = Point::default();
    moving::step(w.m, o, &mut way, &mut g);
    let at = o.at(w.m).plus(Point::new(0, way.y, 0));
    o.set_at(w.m, at);
    place(w.m, o);
    forget_push(w.m, block);
    o.change_state(w.m, IS_PUSHED | AT_AN_END, 0);
    if o.traits(w.m) & ASKS_SPACES != 0 {
        thing_scripts::run(w, o);
    }
}

fn begin(w: &mut World, o: Object) {
    set_up(w.m, o);
    build_from_one_shape(w, o);
    let m = &mut *w.m;
    // The level gives the box for the full size.
    let size = Turn::NONE.scaled(o.scale(m));
    let (low, high) = (size.short(o.box_low(m)), size.short(o.box_high(m)));
    o.set_box_low(m, low);
    o.set_box_high(m, high);
    for unused in [0x4e, 0x56] {
        // The original writes whole words, and the last half of each corner is nobody's.
        m.set_u16(o.0 + unused, 0);
    }
    place(m, o);
    if Pushable(o.0).rules(m) & rule::FLOATS != 0 {
        o.change_state(m, 0, state::FLOATS);
    }
}

/// Bugs pushes it, or it stands in a thing that is a wall.
fn is_pushed(m: &Mem, o: Object) -> bool {
    o.is(m, IS_PUSHED) && Object::player(m).is(m, PUSHES) || standing_in(m, o, traits::WALL).is_some()
}

fn push(m: &Mem, block: Pushable) -> Point {
    Point::new(block.push_x(m) as i32, 0, block.push_z(m) as i32)
}

fn forget_push(m: &mut Mem, block: Pushable) {
    block.set_push_x(m, 0);
    block.set_push_z(m, 0);
}

/// Bugs has already taken his step into the block. Without it he goes back.
fn push_back(m: &mut Mem, block: Pushable) {
    let player = Object::player(m);
    let at = player.at(m).minus(push(m, block));
    player.set_at(m, at);
    forget_push(m, block);
}

/// The way Bugs wants, as far as the rules of the block allow it.
fn allowed_way(m: &Mem, block: Pushable) -> Point {
    let rules = block.rules(m);
    let allowed = |along: u16, n: i32| {
        let wrong_way = rules & rule::NEVER_DOWN != 0 && n < 0 || rules & rule::NEVER_UP != 0 && n > 0;
        if rules & along != 0 && !wrong_way { n } else { 0 }
    };
    let wish = push(m, block);
    Point::new(allowed(rule::ALONG_X, wish.x), 0, allowed(rule::ALONG_Z, wish.z))
}

/// Cuts the way at other things. The two that touch remember each other.
fn stop_at_things(m: &mut Mem, o: Object, way: &mut Point) {
    const IN_THE_WAY: u32 = 0x2_690a;
    let block = Pushable(o.0);
    let mut left = way.short();
    let Some(hit) = push_out(m, o, &mut left, IN_THE_WAY) else { return };
    hit.change_state(m, 0, TOUCHED);
    let (mine, others) = (o.id(m) as u32, hit.id(m) as u32);
    Pushable(hit.0).set_touched_by(m, mine);
    block.set_touched_by(m, others);
    if hit.traits(m) & traits::SOFT == 0 {
        let rules = block.rules(m);
        if rules & rule::ALONG_X != 0 {
            way.x = left.x as i32;
        }
        if rules & rule::ALONG_Z != 0 {
            way.z = left.z as i32;
        }
    }
}

/// The two ends of the box as it is turned now, a quarter of the margin wider.
fn corners(m: &Mem, o: Object) -> (Short, Short) {
    let wider = (o.margin(m) as i32 >> 2) as i16;
    let (low, high) = (o.box_low(m), o.box_high(m));
    let low = Short { x: low.x.wrapping_sub(wider), z: low.z.wrapping_sub(wider), ..low };
    let high = Short { x: high.x.wrapping_add(wider), z: high.z.wrapping_add(wider), ..high };
    let turn = Turn::z_y_x(o.angles(m));
    (turn.short(low), turn.short(high))
}

/// The block has to stop: here is a hole, or the floor is much lower than it stands.
fn is_edge(m: &Mem, o: Object, g: &Ground, floor_top: i32) -> bool {
    const TOO_DEEP: i32 = 200;
    if Pushable(o.0).rules(m) & rule::STOPS_AT_EDGES == 0 {
        return false;
    }
    let deep = (g.slope as i32).wrapping_add(floor_top).wrapping_sub(o.at(m).y);
    g.has(mark::HOLE) || g.has(mark::FLOOR) && deep > TOO_DEEP
}

/// The same for its middle at the end of the way.
fn stop_at_edge(m: &Mem, o: Object, way: &mut Point, g: &mut Ground) {
    if Pushable(o.0).rules(m) & rule::STOPS_AT_EDGES != 0 {
        let mut at = o.at(m).plus(*way);
        g.room = o.room(m);
        ground_at(m, &mut at, g);
        if is_edge(m, o, g, at.y) {
            *way = Point::default();
        }
    }
}

fn move_by(m: &mut Mem, o: Object, way: Point) {
    let at = o.at(m).plus(way);
    o.set_at(m, at);
}

fn go(w: &mut World, o: Object, g: &mut Ground) {
    let m = &mut *w.m;
    let block = Pushable(o.0);
    let player = Object::player(m);
    let mut way = allowed_way(m, block);
    // As long as Bugs counts as its carrier he is not in its way.
    o.set_carried_by_address(m, player.0);
    stop_at_things(m, o, &mut way);
    o.set_carried_by_address(m, 0);
    stop_at_walls(m, o, &mut way, g);
    /// Bit of `Object::traits_2`
    const FRONT_MAY_HANG_OVER: u32 = 0x80;
    if o.traits_2(m) & FRONT_MAY_HANG_OVER == 0 {
        stop_with_whole_front(m, o, &mut way, g);
    }
    stop_at_edge(m, o, &mut way, g);
    move_by(m, o, way);

    let sound = o.value(m);
    m.set_i16(SCRAPING, sound);
    let state = o.state_2(m) | WAS_PUSHED;
    o.set_state_2(m, state);
    scrape(w, o, way != Point::default());

    // Bugs keeps his distance, but a wall stops him by himself.
    let m = &mut *w.m;
    let mut rest = way.minus(push(m, block));
    g.room = o.room(m);
    walk(m, &mut player.at(m), &mut rest, g);
    move_by(m, player, Point { y: 0, ..rest });
}

/// Each of the four corners goes along x and then along z. The way that is left goes on to the next. A slip of the original: for the third
/// corner it goes along x from the low side but along z from the high one, so nobody asks for the way along z from that corner.
fn stop_at_walls(m: &Mem, o: Object, way: &mut Point, g: &mut Ground) {
    let (low, high) = corners(m, o);
    for (x, x_for_z, z) in [(low.x, low.x, low.z), (high.x, high.x, low.z), (low.x, high.x, high.z), (high.x, high.x, high.z)] {
        for along_x in [true, false] {
            let corner = o.at(m).plus(Point::new(if along_x { x } else { x_for_z } as i32, 0, z as i32));
            let mut part = if along_x { Point::new(way.x, 0, 0) } else { Point::new(0, 0, way.z) };
            let mut at = corner;
            g.room = o.room(m);
            walk(m, &mut at, &mut part, g);
            if along_x {
                way.x = part.x;
            } else {
                way.z = part.z;
            }
            if is_edge(m, o, g, at.y) {
                *way = Point::default();
            }
        }
    }
}

/// Goes along the side of the box that is ahead: a wall may be narrower than the block and miss its corners. The box counts as if it was not
/// turned, and the line begins half a margin before the one corner but ends at the other.
fn stop_with_whole_front(m: &Mem, o: Object, way: &mut Point, g: &mut Ground) {
    let half = o.margin(m) as i32 >> 1;
    let (low, high) = (o.box_low(m).point(), o.box_high(m).point());
    let mut is_blocked = |x: i32, z: i32, mut line: Point| {
        let mut from = o.at(m).plus(Point::new(x, 0, z));
        g.room = o.room(m);
        walk(m, &mut from, &mut line, g);
        g.has(mark::BLOCKED)
    };
    if way.x != 0 {
        let front = if way.x < 0 { low.x - half } else { high.x + half };
        if is_blocked(front, low.z - half, Point::new(0, 0, half - low.z + high.z)) {
            way.x = 0;
        }
    }
    if way.z != 0 {
        let front = if way.z < 0 { low.z - half } else { high.z + half };
        if is_blocked(low.x - half, front, Point::new(half - low.x + high.x, 0, 0)) {
            way.z = 0;
        }
    }
}

/// The simple kind of block: only its two ends go the way, and Bugs comes along wherever that leads him. It makes no sound.
fn go_at_once(m: &mut Mem, o: Object, g: &mut Ground) {
    let block = Pushable(o.0);
    let mut way = allowed_way(m, block);
    let (low, high) = corners(m, o);
    let rules = block.rules(m);
    let end = |m: &Mem, corner: Short| {
        let aside = |along: u16, n: i16| if rules & along != 0 { n as i32 } else { 0 };
        o.at(m).plus(Point::new(aside(rule::ALONG_X, corner.x), 0, aside(rule::ALONG_Z, corner.z)))
    };
    stop_at_things(m, o, &mut way);
    for corner in [low, high] {
        g.room = o.room(m);
        walk(m, &mut end(m, corner), &mut way, g);
    }
    stop_at_edge(m, o, &mut way, g);
    move_by(m, o, way);
    let rest = way.minus(push(m, block));
    move_by(m, Object::player(m), rest);
}

/// The number of the scraping sound.
const SCRAPING: u32 = 0x4b_2160;

/// Lets the block be heard, or not any more.
fn scrape(w: &mut World, o: Object, wanted: bool) {
    /// sounds that go on by themselves, one bit each
    const RUNNING: u32 = 0x4b_39d0;
    const BIT: u8 = 1;
    let running = w.m.u8(RUNNING);
    if (running & BIT != 0) == wanted {
        return;
    }
    w.m.set_u8(RUNNING, running ^ BIT);
    let sound = w.m.i16(SCRAPING);
    if wanted {
        sounds::start(w, Some(o), sound);
    } else {
        sounds::stop(w, o, sound);
    }
}

/// Runs the first trigger that holds. Of a block's triggers only the script counts.
fn run_trigger(w: &mut World, o: Object) {
    let mut next = Trigger::first(w.m, o);
    while let Some(t) = next {
        next = t.next(w.m);
        if t.is_for_state(w.m, o) && t.holds(w, o) {
            return t.run(w, o);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::script::tests::{memory, Nothing, BUGS, THING};
    use super::*;
    use crate::Sim;

    #[test]
    fn the_rules_cut_the_way() {
        let mut m = memory();
        let block = Pushable(THING.0);
        block.set_push_x(&mut m, -7);
        block.set_push_z(&mut m, 9);
        for (rules, way) in [(0, (0, 0)), (1, (-7, 0)), (2, (0, 9)), (3, (-7, 9)), (0x103, (0, 9)), (0x203, (-7, 0)), (0x303, (0, 0))] {
            block.set_rules(&mut m, rules);
            let allowed = allowed_way(&m, block);
            assert_eq!((allowed.x, allowed.z), way, "{rules:#x}");
        }
    }

    #[test]
    fn the_sound_begins_and_ends_once() {
        let mut m = memory();
        let mut out = Nothing::default();
        let w = &mut World { m: &mut m, sim: &Sim {}, out: &mut out };
        for (wanted, bits) in [(false, 8), (true, 9), (true, 9), (false, 8)] {
            if bits == 8 && !wanted && w.m.u8(0x4b_39d0) == 0 {
                w.m.set_u8(0x4b_39d0, 8);
            }
            scrape(w, THING, wanted);
            assert_eq!(w.m.u8(0x4b_39d0), bits);
        }
    }

    #[test]
    fn a_block_that_stands_fast_pushes_bugs_back() {
        let mut m = memory();
        BUGS.set_at(&mut m, Point::new(100, 5, 200));
        let block = Pushable(THING.0);
        block.set_push_x(&mut m, 4);
        block.set_push_z(&mut m, -6);
        push_back(&mut m, block);
        assert_eq!((BUGS.at(&m), push(&m, block)), (Point::new(96, 5, 206), Point::default()));
    }
}
