//! Round shadows under things: a flat model that lies on the ground, on a slope, or on another thing.
use super::super::floor::{ground_at, mark, Ground};
use super::super::maths::{angle_of, Point, Short, Turn};
use super::super::moving::{place_block, place_of_part};
use super::super::object::{placement, point, set_point, set_short, short, turn, Object};
use super::super::World;
use super::eye;
use super::faces::{LEVEL, NEXT};
use super::owner::{self, Maker};
use super::placing::seen_into;
use super::rooms::How;
use super::things::{draw_model, pass, Part};
use crate::mem::Mem;

/// The things of this picture that have a shadow.
const LIST: u32 = 0x4b21a0;
pub const COUNT: u32 = 0x4b316a;
const MOST: i16 = 40;

/// A thing others can stand on without falling through.
const CARRIES: u32 = 8;
const CARRIES_TOO: u32 = 0x2000;
/// How large a shadow is at least, with 12 bits behind the point; it shrinks with the height.
const SMALLEST: i32 = 0x800;

/// Notes that a thing has a shadow. With the 41st the original stops for ever.
pub fn note(m: &mut Mem, o: Object) {
    const BUGS_WITHOUT_SHADOW: u32 = 0x20;
    let hidden = o == Object::player(m) && m.u32(0x4b3940) & BUGS_WITHOUT_SHADOW != 0;
    if hidden || o.parts_address(m) == 0 {
        return;
    }
    let count = m.i16(COUNT);
    if count >= MOST {
        if crate::features::on(crate::features::Feature::ShadowLimit) {
            return;
        }
        panic!("more than {MOST} shadows: the original hangs here; the setting `shadow_limit` prevents it");
    }
    m.set_i16(COUNT, count + 1);
    m.set_u32(LIST + 4 * count as u32, o.0);
}

fn is_carrier(m: &Mem, o: Object) -> bool {
    o.traits(m) & CARRIES != 0 || o.traits_2(m) & CARRIES_TOO != 0
}

/// How wide the shadow of a thing is that is `height` above it (negative: above).
fn width(height: i32) -> i32 {
    height.wrapping_mul(4).wrapping_add(0x1000).max(SMALLEST)
}

/// The flat model of a shadow in the level's data.
fn model(m: &Mem, id: u16) -> Option<u32> {
    const SHADOW: u16 = 6;
    let list = |first: u32| std::iter::successors((first != 0).then_some(first), move |a| Some(m.u32(*a)).filter(|a| *a != 0));
    let pattern = list(m.u32(0x4b2390)).find(|&p| Object(p).id(m) == id)?;
    let entry = list(Object(pattern).models(m)).map(|link| m.u32(link + 8)).find(|e| m.u16(e + 0x4e) == SHADOW)?;
    Some(m.u32(entry + 0x54))
}

/// Where a shadow lies, how large it is and how it is tilted.
struct Shape {
    scale: Point,
    angles: Short,
    at: Point,
}

/// The place under a thing: its own, or that of its second part if it has more. None: nothing of it is shown.
fn place_under(m: &Mem, o: Object) -> Option<Point> {
    let first = Part(o.parts_address(m));
    if first.0 == 0 {
        return None;
    }
    let second = Part(first.next_address(m));
    let mut at = if second.0 == 0 {
        (first.is_shown(m) != 0).then(|| o.at(m))?
    } else {
        (second.is_shown(m) != 0).then(|| place_of_part(m, second.0 + 0x1c))?
    };
    let carrier = Object(o.carried_by_address(m));
    if carrier.0 != 0 && is_carrier(m, carrier) {
        at.y = o.at(m).y;
        return Some(at);
    }
    let mut g = Ground::in_room(o.room(m));
    ground_at(m, &mut at, &mut g);
    while g.has(mark::HOLE) && g.room != -1 {
        at.y = at.y.wrapping_add(1);
        ground_at(m, &mut at, &mut g);
    }
    at.y = at.y.wrapping_add(g.slope as i32).min(m.i32(0x4b2378));
    if m.u32(0x4b3940) & 0x100 == 0 {
        at.y = at.y.max(o.at(m).y);
    }
    Some(at)
}

/// Looks for a thing under `o` that its shadow falls on, between it and the ground.
fn thing_below(m: &Mem, o: Object, shape: &mut Shape) -> Option<Object> {
    const NEVER: u32 = 1;
    let at = o.at(m);
    let below = Object::all(m).find(|&g| {
        let top = g.box_high(m).y as i32;
        let y = top.wrapping_add(g.at(m).y).wrapping_add(if top < 0x47 { 0x28 } else { 0x50 });
        at.y <= y && y <= shape.at.y && is_carrier(m, g) && g.traits(m) & NEVER == 0 && g.presence(m) == 2 && g != o && {
            let p = Turn::x_y_z(g.angles(m).backwards()).short(at.short().minus(g.at(m).short()));
            let (low, high, margin) = (g.box_low(m), g.box_high(m), g.margin(m) as i32);
            let within = |n: i16, low: i16, high: i16| low as i32 - margin <= n as i32 && n as i32 <= high as i32 + margin;
            within(p.x, low.x, high.x) && within(p.z, low.z, high.z)
        }
    })?;
    // The height of the tilted top right under the thing.
    let lies = turn(m, below.0 + 0x80);
    let top = lies.short(Short::new(0, below.box_high(m).y, 0));
    let up = lies.short(Short::new(0, 0x1000, 0));
    let up_scaled = lies.short(Short::new(0, below.scale(m).y as i16, 0));
    let apart = at.short().minus(below.at(m).short());
    let product = |a: i16, b: i16| a as i32 * b as i32;
    let rise = product(top.y, up.y)
        .wrapping_add(product(top.z, up.z))
        .wrapping_add(product(up.x, top.x))
        .wrapping_sub(product(apart.x, up.x))
        .wrapping_sub(product(apart.z, up.z));
    shape.at.y = (rise / (up_scaled.y as i32 | 1)).wrapping_add(below.at(m).y);
    let wide = width(at.y.wrapping_sub(shape.at.y));
    shape.scale = Point::new(wide, 0x1000, wide);
    shape.angles = below.angles(m);
    Some(below)
}

/// Lays the shadow on the ground, tilted as three corners of the thing's box find it.
fn lay_on_ground(m: &Mem, o: Object, shape: &mut Shape) {
    /// a corner higher or lower than this belongs to a step, not to a slope
    const STEP: i32 = 35;
    let at = o.at(m);
    let (low, high) = (o.box_low(m), o.box_high(m));
    let y = shape.at.y;
    let mut g = Ground::in_room(o.room(m));
    let mut corner = |x: i16, z: i16| {
        let mut p = Point::new(at.x.wrapping_add(x as i32), at.y, at.z.wrapping_add(z as i32));
        ground_at(m, &mut p, &mut g);
        let height = p.y.wrapping_add(g.slope as i32);
        p.y = if g.has(mark::BLOCKED) || height >= y + STEP || height <= y - STEP { y } else { height };
        p
    };
    let (a, b, c) = (corner(low.x, low.z), corner(high.x, low.z), corner(low.x, high.z));
    let wide = if y < at.y { 0x1000 } else { width(at.y.wrapping_sub(y)) };
    shape.scale = Point::new(wide, 0x1000, wide);
    shape.angles = if a.y == b.y && a.y == c.y {
        Short::new(0, o.angles(m).y, 0)
    } else {
        let (u, v) = (b.minus(a), c.minus(a));
        let cross = |p: i32, q: i32, r: i32, s: i32| p.wrapping_mul(q).wrapping_sub(r.wrapping_mul(s));
        let up = Point::new(cross(u.y, v.z, u.z, v.y), cross(v.x, u.z, u.x, v.z), cross(u.x, v.y, v.x, u.y));
        Short::new(angle_of(up.z, up.y) as i16, 0, angle_of(up.x, up.y) as i16)
    };
}

/// Draws the shadows of all things noted, and ends the picture's lists.
pub fn draw(w: &mut World) {
    const HANGS: u32 = 0x10;
    let p = pass(w.m);
    // This pass has its space four bytes further than the others.
    let how = How(p.0 + 8);
    let (own_distance, distance, darkness) = (w.m.u16(0x4b3728), w.m.u16(0x4b38a0), w.m.i16(super::fade::DARKNESS));
    how.set_own_distance(w.m, own_distance);
    how.set_distance(w.m, distance);
    how.set_fade(w.m, darkness);
    how.set_most(w.m, 1);
    how.set_step(w.m, 1);
    let half = w.m.i16(0x4b2368) as i32 as u32;
    for (at, list) in [(0x1c, 0x4b3664u32), (0x20, 0x4b36a4), (0x24, 0x4b36e4)] {
        let v = w.m.u32(list.wrapping_add(half.wrapping_mul(20)));
        w.m.set_u32(p.0 + at, v);
    }

    // One part serves for all shadows, one after the other.
    let (part, block, shape_at, seen_at) = (Part(p.0 + 0x90), p.0 + 0xac, p.0 + 0x68, p.0 + 0x48);
    let count = w.m.i16(COUNT);
    if count != 0 {
        part.set_next_address(w.m, 0);
        part.set_kind(w.m, 2);
        part.set_is_shown(w.m, 1);
        part.set_block(w.m, block);
        part.set_look(w.m, 0x4000_0000);
        w.m.set_u32(block + 0x48, 0);
        w.m.set_u32(block + 0x4c, 0);
    }
    for i in 0..count.max(0) as u32 {
        let o = Object(w.m.u32(LIST + 4 * i));
        // The renderer asks here whose shadow it is.
        w.m.set_u32(p.0 + 0x30, o.0);
        let Some(at) = place_under(w.m, o) else { continue };
        let mut shape = Shape { scale: point(w.m, shape_at), angles: short(w.m, shape_at + 0x10), at };
        let own = w.m.i16(o.0 + 0x28);
        let mut offset = if o.room(w.m) != Object::player(w.m).room(w.m) {
            0
        } else if o.is(w.m, HANGS) {
            own >> 1
        } else {
            own
        };
        let Some(mesh) = model(w.m, w.m.u16(o.0 + 0x3a)) else { continue };
        w.m.set_u32(part.0 + 0x14, mesh);

        let carrier = Object(o.carried_by_address(w.m));
        let below = if carrier.0 == 0 || !is_carrier(w.m, carrier) {
            let below = thing_below(w.m, o, &mut shape);
            if below.is_none() {
                lay_on_ground(w.m, o, &mut shape);
            }
            w.m.set_u32(p.0 + 0x34, below.map_or(0, |b| b.0));
            below
        } else {
            let wide = ((o.at(w.m).y as i16).wrapping_sub(shape.at.y as i16) as i32 * 4 + 0x1000) as i16 as i32;
            let wide = wide.max(SMALLEST);
            shape.scale = Point::new(wide, 0x1000, wide);
            shape.angles = carrier.angles(w.m);
            Some(carrier)
        };
        if let Some(b) = below {
            offset = offset.wrapping_add(w.m.i16(b.0 + 0x28));
        }
        how.set_second_offset(w.m, offset);

        set_point(w.m, shape_at, shape.scale);
        set_short(w.m, shape_at + 0x10, shape.angles);
        set_point(w.m, shape_at + 0x18, shape.at);
        w.m.set_u32(block + 0x44, shape_at);
        place_block(w.m, block);
        seen_into(w.m, block, seen_at);
        how.set_level(w.m, 0);
        // A little nearer to the eye than the ground, so that it is not lost in it.
        let mut nearer = placement(w.m, seen_at);
        nearer.at.y = nearer.at.y.wrapping_add(5);
        nearer.at.z = nearer.at.z.wrapping_add(9);
        eye::set_current_to(w.m, &nearer);
        w.m.set_i32(LEVEL, 2);
        eye::begin_part(w.m);
        owner::corners(w.m, w.out, Maker::Shadow(o), part.0, |m| eye::part_corners(m, part.0));
        draw_model(w, o, part.0, how);
        w.m.set_i32(LEVEL, 1);
    }

    if w.m.u8(0x4b3448) == 0 {
        if (0..2).contains(&w.m.i32(0x4ac094)) {
            w.m.set_i32(0x62364c, 0);
        }
        w.out.render_40cc10(w.m, 0, 0, 0);
    }
    if w.m.i32(0x4b372c) < w.m.i32(NEXT) {
        // The store is full: the original draws nothing of this picture.
        let first = w.m.u32(0x4b3450);
        w.m.set_u32(NEXT, first);
    }
}
