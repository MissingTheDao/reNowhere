//! How a thing goes: along the floor, up and down slopes, falling and jumping.
use super::floor::{ground_at, mark, walk, Ground};
use super::maths::{sine, Placement, Point, Turn};
use super::object::{placement, set_placement, short, state, Object};
use crate::mem::Mem;

/// No thing goes up or down faster than this in a step.
const FASTEST: i32 = 0x46;
/// Falling slowly, for example on a parachute.
const SLOW_FALL: i32 = 0xc;
/// A fall begins at half a turn; from there to three quarters it gets faster.
const FALL_BEGINS: i16 = 0x800;
const FALL_FASTEST: i16 = 0xc00;
const FALL_STEP: i16 = 0x44;
/// A way down of this much or more is a fall, not a slope.
const EDGE: i32 = 200;

/// One step of a thing on foot. `way` is the wish; what is left of it afterwards is where the thing really goes.
pub fn step(m: &mut Mem, o: Object, way: &mut Point, g: &mut Ground) {
    g.room = o.room(m);
    along_the_floor(m, o, way, g);
    if g.has(mark::BLOCKED) {
        o.change_state(m, 0, state::HIT_A_WALL);
    }
    if g.room != -1 {
        o.set_room(m, g.room);
    }
    up_or_down(m, o, way, g);
    fall_or_stand(m, o, way, g);
}

/// Cuts a way at walls and notes the ground at its end. If a slanting way is blocked, what is left of it is tried along x and then
/// along z, so that the thing slides along the wall. The thing itself stays where it is.
pub fn along_the_floor(m: &mut Mem, o: Object, way: &mut Point, g: &mut Ground) {
    let start = o.at(m);
    let mut at = start;
    // On the way up the feet count, not the place the jump began.
    at.y = at.y.wrapping_add((o.rise(m) as i32).min(0));
    let y = at.y;
    let wish = way.short();

    walk(m, &mut at, way, g);
    let mut gone = (way.x, way.z);
    at.x = at.x.wrapping_add(way.x);
    at.z = at.z.wrapping_add(way.z);
    if g.has(mark::TRY_EACH) {
        let left_z = wish.z.wrapping_sub(way.z as i16);
        (way.x, way.z) = ((wish.x as i32).wrapping_sub(way.x), 0);
        at.y = y;
        walk(m, &mut at, way, g);
        if way.x == 0 {
            o.set_push_x(m, 0);
        } else {
            gone.0 = gone.0.wrapping_add(way.x);
            at.x = at.x.wrapping_add(way.x);
        }
        (way.x, way.z) = (0, left_z as i32);
        at.y = y;
        walk(m, &mut at, way, g);
        if way.z == 0 {
            o.set_push_z(m, 0);
        } else {
            gone.1 = gone.1.wrapping_add(way.z);
            at.z = at.z.wrapping_add(way.z);
        }
    } else if g.has(mark::BLOCKED) {
        o.set_push_x(m, 0);
        o.set_push_z(m, 0);
        o.change_state(m, 0, state::HIT_A_WALL);
    }
    if g.has(mark::HOLE) && (o == Object::player(m) || !o.is(m, state::JUMPS)) {
        // A hole: what lies one below it?
        at.y = at.y.wrapping_add(1);
        let room = g.room;
        ground_at(m, &mut at, g);
        g.room = room;
    }
    o.set_ground(m, at.y);
    o.set_slope(m, g.slope);
    (way.x, way.z) = gone;
}

/// The way up or down that brings the thing to the ground, to the ceiling or on with its jump.
pub fn up_or_down(m: &mut Mem, o: Object, way: &mut Point, g: &Ground) {
    let y = o.at(m).y;
    let ground = (o.slope(m) as i32).wrapping_add(o.ground(m));
    if !o.is(m, state::JUMPS) {
        if o.is(m, state::FLOATS) {
            if ground < y.wrapping_add(way.y) {
                way.y = ground.wrapping_sub(y);
            }
        } else {
            way.y = if g.has(mark::NO_FLOOR) { EDGE } else { ground.wrapping_sub(y) };
        }
        return;
    }

    let next = (o.rise(m) as i32).wrapping_add(y);
    let head = o.box_high(m).y as i32;
    let goes_up = o.fall(m) <= FALL_BEGINS;
    let end = if goes_up && next.wrapping_add(head) < g.ceiling {
        (next <= ground)
            .then(|| {
                // Is there a room above the ceiling?
                let mut above = Point::new(o.at(m).x.wrapping_add(way.x), g.ceiling.wrapping_sub(1), o.at(m).z.wrapping_add(way.z));
                let mut there = Ground::in_room(-1);
                ground_at(m, &mut above, &mut there);
                if !there.has(mark::HOLE) { Some(g.ceiling.wrapping_sub(head).min(ground)) } else { (next < ground).then_some(next) }
            })
            .flatten()
    } else {
        // Without a floor only the step that passes the old ground lowers it; over a hole every step does.
        if !goes_up && g.open_below() && (g.marks == mark::HOLE || next <= ground) {
            o.set_ground(m, o.ground(m).wrapping_add(1));
        }
        (next < ground).then_some(next)
    };
    let end = end.unwrap_or_else(|| {
        // The jump is over.
        o.change_state(m, state::JUMPS | 8, 0);
        ground
    });
    way.y = end.wrapping_sub(y);
}

/// Decides between standing, going down a slope and falling, and keeps the speed downwards in its limits.
pub fn fall_or_stand(m: &mut Mem, o: Object, way: &mut Point, g: &Ground) {
    let wish = way.y;
    let y = o.at(m).y;
    if wish < EDGE || o.is(m, state::JUMPS) {
        if !o.is(m, state::JUMPS) {
            if o.is(m, state::STANDS) {
                // Half of the way, so that steps of the ground look like slopes.
                if wish & !1 != 0 && (wish >= 1 || wish > -FASTEST) {
                    way.y = wish >> 1;
                }
            } else if !o.is(m, state::FLOATS) {
                way.y = wish.clamp(-FASTEST, FASTEST);
            }
        }
        o.set_last_drop(m, way.y as i16);
        let on_the_ground = way.y.wrapping_add(y) == (o.slope(m) as i32).wrapping_add(o.ground(m));
        if on_the_ground && !g.open_below() {
            land(m, o, g);
        } else if !o.is(m, state::STANDS | state::JUMPS | state::FLOATS) {
            o.change_state(m, 0, state::FALLS);
        }
    } else {
        let angle = if o.fall(m) >= FALL_FASTEST { FALL_FASTEST } else { o.fall(m) };
        let speed = (FASTEST as i16).wrapping_sub((sine(angle as i32 + 0x400).wrapping_mul(-FASTEST) >> 12) as i16);
        o.set_fall(m, angle.wrapping_add(FALL_STEP));
        o.set_last_drop(m, speed);
        let speed = if o.is(m, state::FALLS_SLOWLY) { SLOW_FALL } else { speed as i32 };
        if wish <= speed {
            if g.open_below() {
                o.change_state(m, state::STANDS, 0);
                if !o.is(m, state::FLOATS) {
                    o.change_state(m, 0, state::FALLS);
                }
            } else {
                land(m, o, g);
            }
        } else {
            way.y = speed;
            o.change_state(m, state::STANDS, 0);
            if !o.is(m, state::FLOATS) {
                o.change_state(m, 0, state::FALLS);
            }
        }
    }
    if o.is(m, state::FLOATS) {
        way.y = wish;
    }
}

fn land(m: &mut Mem, o: Object, g: &Ground) {
    o.set_ground_surface(m, g.surface);
    o.set_fall(m, FALL_BEGINS);
    o.change_state(m, state::FALLS | state::FALLS_SLOWLY, state::STANDS);
}

/// Puts `o` down beside `from`: where it is now, or nearer if a wall lies between the two.
pub fn put_down(m: &mut Mem, from: Object, o: Object) {
    let start = from.at(m);
    let mut way = o.at(m).minus(start);
    let mut ground = Ground::in_room(from.room(m));
    let mut at = start;
    walk(m, &mut at, &mut way, &mut ground);
    let y = o.at(m).y;
    o.set_at(m, Point::new(way.x.wrapping_add(start.x), y, way.z.wrapping_add(start.z)));
}

/// Works out the placement of a thing from its scale, its angles and its move.
pub fn place(m: &mut Mem, o: Object) {
    if o.parts_address(m) != 0 && o.traits(m) & 0x20_0000 == 0 {
        place_block(m, o.0 + 0x7c);
    }
}

/// The same for the block a thing, a part or the camera has of it: a mark, the placement and, 0x44 further, the address of the shape.
pub fn place_block(m: &mut Mem, block: u32) {
    m.set_u32(block, 0);
    let shape = m.u32(block + 0x44);
    let scale = super::object::point(m, shape);
    let turn = Turn::z_y_x(short(m, shape + 0x10)).scaled(scale);
    let at = super::object::point(m, shape + 0x18);
    set_placement(m, block + 4, &Placement { turn, at });
}

/// Where the root of a part is in the level: up through all the parts it hangs on. The numbers are cut to their low halves on every level.
pub fn place_of_part(m: &Mem, mut block: u32) -> Point {
    let mut p = Point::default();
    while block != 0 {
        let outer = placement(m, block + 4);
        p = outer.turn.long(p.short()).plus(outer.at);
        block = m.u32(block + 0x48);
    }
    p
}
