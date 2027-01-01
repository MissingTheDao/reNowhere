//! Who touches whom. A thing's box turns with it: a question is asked in the box's own directions, with everything else
//! turned backwards around the thing.
use super::maths::{angle_of, Point, Short, Turn};
use super::object::{view, Object};
use crate::mem::Mem;

/// Bits of `Object::traits` the hit tests look at.
pub mod traits {
    /// pushes others away whatever else they touch
    pub const FIRST: u32 = 8;
    /// a wall: counted again in a second round, after everything else has pushed
    pub const WALL: u32 = 0x2_0000;
    /// feels a touch without pushing
    pub const SOFT: u32 = 0x200_0000;
}

const PRESENT: i16 = 2;

/// A thing's box, seen in its own directions.
#[derive(Clone, Copy)]
struct Hull {
    /// lowest x, bottom (the larger y), lowest z; highest x, top, highest z
    low: Short,
    high: Short,
    at: Short,
    /// from the level's directions into the box's own
    into: Turn,
}

impl Hull {
    fn of(m: &Mem, o: Object) -> Hull {
        Hull { low: o.box_low(m), high: o.box_high(m), at: o.at(m).short(), into: Turn::x_y_z(o.angles(m).backwards()) }
    }

    fn local(&self, p: Short) -> Short {
        self.into.short(p.minus(self.at))
    }

    fn covers(&self, p: Short, margin: i32) -> bool {
        let (x, z) = (p.x as i32, p.z as i32);
        self.low.x as i32 - margin <= x && x <= self.high.x as i32 + margin && self.low.z as i32 - margin <= z && z <= self.high.z as i32 + margin
    }

    /// Like `covers`, but a touch of the edge does not count.
    fn covers_inside(&self, p: Short, margin: i32) -> bool {
        self.covers(p, margin.wrapping_sub(1))
    }
}

/// One of the two carries the other.
fn carried(m: &Mem, a: Object, b: Object) -> bool {
    a.carried_by_address(m) == b.0 || a.carries_address(m) == b.0 || b.carried_by_address(m) == a.0
}

/// `o` may be asked for its box: it has one of the wanted traits and takes part in the level.
fn is_candidate(m: &Mem, o: Object, wanted: u32) -> bool {
    o.traits(m) & wanted != 0 && o.presence(m) == PRESENT
}

fn near(way: Short, reach_square: u32) -> bool {
    way.ground_square() as u32 <= reach_square
}

/// The two heights overlap: `a` from `a_top` to `a_bottom`, moved by `y`.
fn heights_meet(a: &Hull, y: i32, b: &Hull) -> bool {
    b.high.y as i32 <= a.low.y as i32 + y && a.high.y as i32 + y <= b.low.y as i32
}

/// The first thing in whose box `me` stands.
pub fn standing_in(m: &Mem, me: Object, wanted: u32) -> Option<Object> {
    let mine = Hull::of(m, me);
    Object::all(m).find(|&o| {
        is_candidate(m, o, wanted) && o != me && !carried(m, me, o) && o.can_be_touched(m) && {
            let other = Hull::of(m, o);
            near(mine.at.minus(other.at), o.reach_square(m)) && {
                let p = other.local(mine.at);
                other.covers(p, o.margin(m) as i32) && heights_meet(&mine, p.y as i32, &other)
            }
        }
    })
}

/// The first thing that stands in the box of `me`.
pub fn standing_in_mine(m: &Mem, me: Object, wanted: u32) -> Option<Object> {
    let mine = Hull::of(m, me);
    Object::all(m).find(|&o| {
        is_candidate(m, o, wanted) && o != me && !carried(m, me, o) && o.can_be_touched(m) && {
            let other = Hull::of(m, o);
            near(other.at.minus(mine.at), me.reach_square(m)) && {
                let p = mine.local(other.at);
                mine.covers(p, me.margin(m) as i32) && heights_meet(&other, p.y as i32, &mine)
            }
        }
    })
}

/// The first thing whose box holds a place; `but` and things with an `unwanted` trait do not count.
pub fn holding(m: &Mem, but: Object, place: Short, wanted: u32, unwanted: u32) -> Option<Object> {
    const WIDER: i32 = 4;
    Object::all(m).find(|&o| {
        is_candidate(m, o, wanted) && o != but && o.traits(m) & unwanted == 0 && o.can_be_touched(m) && {
            let b = Hull::of(m, o);
            near(place.minus(b.at), o.reach_square(m)) && {
                let p = b.local(place);
                b.covers(p, o.margin(m) as i32 + WIDER) && b.high.y <= p.y && p.y <= b.low.y
            }
        }
    })
}

/// The box of `o` holds a place.
pub fn holds(m: &Mem, o: Object, place: Short) -> bool {
    let b = Hull::of(m, o);
    near(place.minus(b.at), o.reach_square(m)) && {
        let p = b.local(place);
        b.covers_inside(p, o.margin(m) as i32) && p.y < b.low.y && b.high.y < p.y
    }
}

/// `other` stands in the box of `o` and their heights overlap.
pub fn stands_in(m: &Mem, o: Object, other: Object) -> bool {
    let (b, a) = (Hull::of(m, o), Hull::of(m, other));
    near(a.at.minus(b.at), o.reach_square(m)) && {
        let p = b.local(a.at);
        b.covers_inside(p, o.margin(m) as i32) && a.high.y as i32 + (p.y as i32) < b.low.y as i32 && (b.high.y as i32) < a.low.y as i32 + p.y as i32
    }
}

/// On which side of `o` the player is, in the thing's own directions.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    Beside = 0,
    Before = 1,
    Behind = 2,
}

pub fn side_of_player(m: &Mem, o: Object) -> Side {
    let b = Hull::of(m, o);
    let p = b.local(Object::player(m).at(m).short());
    if p.z < b.low.z {
        Side::Before
    } else if p.z <= b.high.z {
        Side::Beside
    } else {
        Side::Behind
    }
}

/// The sides of a box, as seen from its middle.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Edge {
    HighZ,
    LowZ,
    HighX,
    LowX,
}

/// Looks from the middle of a box to a place: which side lies between. `a` and `b` are the directions of the two corners.
struct Corners {
    towards_high_x: bool,
    angle: i32,
    high_z: i16,
    low_z: i16,
}

impl Corners {
    /// `low_x` is how far the low side's corners are from the middle: the two askers disagree about its margin.
    fn seen_from_middle(b: &Hull, p: Short, margin: i32, low_x_margin: i32) -> Corners {
        let middle_x = ((b.high.x >> 1) + (b.low.x >> 1)) as i32;
        let middle_z = ((b.low.z >> 1) + (b.high.z >> 1)) as i32;
        let angle = angle_of(p.x as i32 - middle_x, p.z as i32 - middle_z);
        let towards_high_x = angle >= 0;
        let side = if towards_high_x { b.high.x as i32 - middle_x + margin } else { b.low.x as i32 - middle_x + low_x_margin };
        Corners {
            towards_high_x,
            angle,
            high_z: angle_of(side, b.high.z as i32 - middle_z + margin) as i16,
            low_z: angle_of(side, b.low.z as i32 - middle_z - margin) as i16,
        }
    }

    fn edge(&self) -> Edge {
        let (angle, high_z, low_z) = (self.angle, self.high_z as i32, self.low_z as i32);
        if self.towards_high_x {
            if angle < high_z { Edge::HighZ } else if angle < low_z { Edge::HighX } else { Edge::LowZ }
        } else if high_z < angle {
            Edge::HighZ
        } else if low_z < angle {
            Edge::LowX
        } else {
            Edge::LowZ
        }
    }

    /// The place `(x, z)` lies behind this edge (and, at a side, between the two others).
    fn is_behind(&self, b: &Hull, margin: i32, (x, z): (i32, i32)) -> bool {
        let inside_x = if self.towards_high_x { x <= b.high.x as i32 + margin } else { b.low.x as i32 - margin <= x };
        let (not_above, not_below) = (z <= b.high.z as i32 + margin, b.low.z as i32 - margin <= z);
        inside_x
            && match self.edge() {
                Edge::HighZ => not_above,
                Edge::LowZ => not_below,
                Edge::HighX | Edge::LowX => not_above && not_below,
            }
    }
}

/// The four corners of a thing's box on the ground and its middle, turned with it, then seen from another box.
fn corners_in(m: &Mem, me: Object, middle_y: i16, apart: Short, other: &Hull) -> [Short; 5] {
    let (low, high, margin) = (me.box_low(m), me.box_high(m), me.margin(m));
    let (x0, x1) = (low.x.wrapping_sub(margin), high.x.wrapping_add(margin));
    let (z0, z1) = (low.z.wrapping_sub(margin), high.z.wrapping_add(margin));
    let turn = Turn::z_y_x(me.angles(m));
    [Short::new(x0, 0, z1), Short::new(x1, 0, z1), Short::new(x0, 0, z0), Short::new(x1, 0, z0), Short::new(0, middle_y, 0)].map(|c| {
        let c = turn.short(c);
        other.into.short(Short::new(c.x.wrapping_add(apart.x), c.y, c.z.wrapping_add(apart.z)))
    })
}

/// A corner or the middle of `me` lies in the box of `other`. Heights do not count.
pub fn corner_in(m: &Mem, me: Object, other: Object) -> bool {
    if !other.can_be_touched(m) {
        return false;
    }
    let b = Hull::of(m, other);
    let apart = me.at(m).short().minus(b.at);
    let margin = other.margin(m) as i32;
    let seen = Corners::seen_from_middle(&b, b.into.short(apart), margin, margin);
    corners_in(m, me, 0, apart, &b).iter().any(|c| seen.is_behind(&b, margin, (c.x as i32, c.z as i32)))
}

/// `o` hangs on `me`, directly or by others in between.
fn hangs_on(m: &Mem, o: Object, me: Object) -> bool {
    let mut carrier = o.carried_by_address(m);
    while carrier != 0 {
        if carrier == me.0 {
            return true;
        }
        carrier = Object(carrier).carried_by_address(m);
    }
    false
}

/// What stopped a way last, and how far away it was.
#[derive(Clone, Copy)]
struct Stopper {
    object: Object,
    square: u32,
    lift: i32,
}

/// Shortens and bends the way of `me` so that it does not lead into other things. Everything it touches has its say one after
/// the other; two pushes meet in the middle. If no wall was the last word, the walls are asked once more. With a touch `way.y`
/// becomes the way up to the top of the thing that counted most, and that thing is the answer.
pub fn push_out(m: &Mem, me: Object, way: &mut Short, wanted: u32) -> Option<Object> {
    let goal = me.at(m).plus(way.point()).short();
    let mut stopper: Option<Stopper> = None;
    for only_walls in [false, true] {
        for o in Object::all(m) {
            if only_walls && o.traits(m) & traits::WALL == 0 {
                continue;
            }
            if let Some((pushed, touched)) = pushed_by(m, me, o, *way, goal, wanted) {
                let is_wall = o.traits(m) & traits::WALL != 0;
                if stopper.is_none() || is_wall {
                    (way.x, way.z) = (pushed.x, pushed.z);
                } else {
                    way.x = (way.x as i32 + pushed.x as i32 >> 1) as i16;
                    way.z = (way.z as i32 + pushed.z as i32 >> 1) as i16;
                }
                if stopper.is_none_or(|old| counts_more(m, &touched, &old)) {
                    stopper = Some(touched);
                }
            }
        }
        if stopper.is_none_or(|s| s.object.traits(m) & traits::WALL != 0) {
            break;
        }
    }
    let s = stopper?;
    way.y = s.lift as i16;
    Some(s.object)
}

/// `new` takes the place of `old` as the thing that counts most.
fn counts_more(m: &Mem, new: &Stopper, old: &Stopper) -> bool {
    let (new_traits, old_traits) = (new.object.traits(m), old.object.traits(m));
    let (new_first, old_first) = (new_traits & traits::FIRST != 0, old_traits & traits::FIRST != 0);
    let nearer = new.square < old.square;
    let old_is_wall = old_traits & traits::WALL != 0;
    if old_is_wall && new_traits & traits::WALL == 0 {
        return false;
    }
    match (new_first, old_first) {
        (true, false) => true,
        (true, true) => nearer,
        (false, true) => false,
        (false, false) => nearer && !(old_is_wall && new_traits & traits::SOFT != 0),
    }
}

/// The way that is left of `way` when `o` is in it; none if it is not.
fn pushed_by(m: &Mem, me: Object, o: Object, way: Short, goal: Short, wanted: u32) -> Option<(Short, Stopper)> {
    if !is_candidate(m, o, wanted)
        || o == me
        || carried(m, me, o)
        || o.carries_address(m) == me.0
        || o.carried_by_address(m) == Object::player(m).0
        || hangs_on(m, o, me)
        || !o.can_be_touched(m)
    {
        return None;
    }
    let (mine, b) = (Hull::of(m, me), Hull::of(m, o));
    let square = goal.minus(b.at).ground_square() as u32;
    let reach = me.margin(m) as i32 + me.width(m) as i32 + o.width(m) as i32 + o.margin(m) as i32;
    if square > reach.wrapping_mul(reach) as u32 {
        return None;
    }

    let mut apart = mine.at.minus(b.at);
    apart.y = apart.y.wrapping_add(way.y);
    let p = b.into.short(apart);
    let y = p.y as i32 + way.y as i32;
    if !((b.high.y as i32) < mine.low.y as i32 + y && mine.high.y as i32 + y <= b.low.y as i32) {
        return None;
    }

    let margin = o.margin(m) as i32;
    let seen = Corners::seen_from_middle(&b, p, margin, -margin);
    let soft = o.traits(m) & traits::SOFT != 0;
    let mut way_there = b.into.short(way);
    let mut touched = false;
    for c in corners_in(m, me, mine.low.y, apart, &b) {
        if !seen.is_behind(&b, margin, (c.x as i32 + way_there.x as i32, c.z as i32 + way_there.z as i32)) {
            continue;
        }
        touched = true;
        if !soft {
            let margin = margin as i16;
            match seen.edge() {
                Edge::HighZ => way_there.z = b.high.z.wrapping_sub(c.z).wrapping_add(margin),
                Edge::LowZ => way_there.z = b.low.z.wrapping_sub(c.z).wrapping_sub(margin),
                Edge::HighX => way_there.x = b.high.x.wrapping_sub(c.x).wrapping_add(margin),
                Edge::LowX => way_there.x = b.low.x.wrapping_sub(c.x).wrapping_sub(margin),
            }
        }
    }
    touched.then(|| (Turn::z_y_x(o.angles(m)).short(way_there), Stopper { object: o, square, lift: b.high.y as i32 - p.y as i32 }))
}

/// Bends the way of something without a body, such as the camera, out of the first box with one of the `wanted` traits its goal lies in.
/// `way.y` becomes the way up to the top of that box.
pub fn keep_out(m: &Mem, from: Point, way: &mut Point, wanted: u32) -> Option<Object> {
    /// a goal this far below a box still counts
    const BELOW: i32 = 0xf0;
    let goal = from.plus(*way).short();
    for o in Object::all(m).filter(|&o| o.traits(m) & wanted != 0 && o.can_be_touched(m)) {
        let b = Hull::of(m, o);
        let apart = goal.minus(b.at);
        if !near(apart, o.reach_square(m)) {
            continue;
        }
        let margin = o.margin(m) as i32;
        let p = flat_turn(o.angles(m)).short(apart);
        if !(b.covers(p, margin) && b.high.y < p.y && p.y as i32 - BELOW <= b.low.y as i32) {
            continue;
        }
        let lift = b.high.y as i32 - p.y as i32;
        let start = b.into.short(Short::new((from.x as i16).wrapping_sub(b.at.x), 0, (from.z as i16).wrapping_sub(b.at.z)));
        let mut inside = b.into.short(way.short());
        let margin = margin + 2;
        let (low_x, high_x) = (b.low.x as i32 - margin, b.high.x as i32 + margin);
        let (low_z, high_z) = (b.low.z as i32 - margin, b.high.z as i32 + margin);
        // Seen from the thing itself, not from the middle of its box: which side does the way come from?
        let angle = angle_of(start.x as i32, start.z as i32);
        let (side, sign) = if angle < 0 { (low_x, -1) } else { (high_x, 1) };
        let angle = angle * sign;
        // Not the absolute value: a box can lie on one side of its thing altogether.
        let to_corner = |z| angle_of(side, z) * sign;
        if angle < to_corner(high_z) {
            inside.z = (high_z as i16).wrapping_sub(start.z);
        } else if angle < to_corner(low_z) {
            inside.x = (side as i16).wrapping_sub(start.x);
        } else {
            inside.z = (low_z as i16).wrapping_sub(start.z);
        }
        let turned = Turn::z_y_x(o.angles(m)).short(inside);
        *way = Point::new(turned.x as i32, lift, turned.z as i32);
        return Some(o);
    }
    None
}

/// The way into a box when it only turns about y, which most do. The original takes two opposite tilts for none.
fn flat_turn(angles: Short) -> Turn {
    let back = angles.backwards();
    if angles.x.wrapping_add(angles.z) & 0xfff != 0 { Turn::x_y_z(back) } else { Turn::NONE.then_y(back.y as i32) }
}

view! {
    /// A space of a level with a meaning of its own, water for example.
    Space {
        next_address, set_next_address: u32 at 0x00;
        flags, set_flags: u8 at 0x08;
        at, set_at: Point at 0x10;
        angles, set_angles: Short at 0x20;
        /// width, height (negative: upwards) and depth
        size, set_size: Short at 0x28;
        room, set_room: i16 at 0x34;
    }
}

impl Space {
    const STRAIGHT: u8 = 1;
    const EVERY_ROOM: u8 = 2;

    fn all(m: &Mem) -> impl Iterator<Item = Space> + '_ {
        let some = |a: u32| (a != 0).then_some(Space(a));
        std::iter::successors(some(m.u32(0x4b3238)), move |s| some(s.next_address(m)))
    }
}

/// The space `o` would be in if it stood at `place`.
pub fn space_at(m: &Mem, o: Object, place: Short) -> Option<Space> {
    let top = o.box_high(m).y as i32;
    Space::all(m).find(|s| {
        (s.flags(m) & Space::EVERY_ROOM != 0 || s.room(m) == o.room(m)) && {
            let way = place.minus(s.at(m).short());
            let size = s.size(m);
            top + way.y as i32 <= 0 && size.y <= way.y && {
                let p = if s.flags(m) & Space::STRAIGHT != 0 { way } else { Turn::x_y_z(s.angles(m).backwards()).short(way) };
                (0..=size.x).contains(&p.x) && (0..=size.z).contains(&p.z)
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Object = Object(0x10_0000);
    const B: Object = Object(0x10_1000);

    /// Two things: B at the middle of the level, 100 to each side and 200 high; A smaller, somewhere else.
    fn two(at: (i32, i32), angle: i16) -> Mem {
        let mut m = Mem::default();
        m.add(0x4b3000, vec![0; 0x1000]);
        m.add(A.0, vec![0; 0x2000]);
        m.set_u32(0x4b39ac, A.0);
        m.set_u32(0x4b324c, A.0);
        A.set_next_address(&mut m, B.0);
        for (o, side, p) in [(A, 20, Point::new(at.0, 0, at.1)), (B, 100, Point::default())] {
            o.set_box_low(&mut m, Short::new(-side, 0, -side));
            o.set_box_high(&mut m, Short::new(side, -200, side));
            o.set_presence(&mut m, PRESENT);
            o.set_traits(&mut m, 1);
            o.set_at(&mut m, p);
            o.set_reach_square(&mut m, 40_000);
            o.set_width(&mut m, 150);
        }
        B.set_angles(&mut m, Short::new(0, angle, 0));
        m
    }

    #[test]
    fn a_box_turns_with_its_thing() {
        // 130 along the axis is outside, but inside when the box stands on its corner.
        assert_eq!(standing_in(&two((130, 0), 0), A, 1), None);
        assert_eq!(standing_in(&two((130, 0), 512), A, 1), Some(B));
        assert_eq!(standing_in(&two((130, 0), 512), A, 2), None);
        assert_eq!(standing_in_mine(&two((10, 5), 0), A, 1), Some(B));
    }

    #[test]
    fn a_corner_is_enough() {
        assert!(corner_in(&two((115, 115), 0), A, B));
        assert!(!corner_in(&two((125, 115), 0), A, B));
    }

    #[test]
    fn a_way_ends_at_the_side_of_a_box() {
        let mut m = two((-200, 0), 0);
        let mut way = Short::new(100, 0, 0);
        assert_eq!(push_out(&m, A, &mut way, 1), Some(B));
        assert_eq!((way.x, way.y, way.z), (80, -200, 0));
        let mut away = Short::new(-100, 0, 0);
        assert_eq!(push_out(&m, A, &mut away, 1), None);
        assert_eq!((away.x, away.y, away.z), (-100, 0, 0));
        A.set_carries_address(&mut m, B.0);
        let mut carried = Short::new(100, 0, 0);
        push_out(&m, A, &mut carried, 1);
        assert_eq!(carried.x, 100);
    }
}
