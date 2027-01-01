//! Ropes, chains and poles: he catches them in a jump, climbs, and falls off where they end or a wall is.
use super::super::maths::{Point, Short, Turn, ONE};
use super::super::moving::place_of_part;
use super::super::object::{point, shape, short, turn, view, Object};
use super::super::pose::{Block, Limb};
use super::moves::Move;
use super::{carrier_of, kind_of, leave_carrier, mark, set_direction, settle, Body, Step};
use crate::mem::Mem;

/// His hands are this far above the place that counts as his.
const HANDS: i32 = 300;

view! {
    /// What a rope says of itself, see `kinds::rope`.
    Rope {
        /// the link he holds
        held, set_held: u32 at 0x13c;
        /// length of a link; of a pole its whole length
        length, set_length: i16 at 0x14e;
    }
}

/// Where his hands are on the rope, between its links.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hands {
    OnRope = 0,
    BelowEnd = 1,
    /// he has climbed up as far as he can
    AboveTop = 2,
}

/// Asks where his hands are, tells the rope which link they hold, and lets him go down off its end.
pub fn climb(m: &mut Mem, s: &mut Step) {
    let bugs = s.bugs;
    let Some(rope) = carrier_of(m, bugs) else { return };
    let does = s.now.does(m);
    if does & Move::HANGS == 0 {
        return;
    }
    let body = Body(bugs.0);
    let seat = Point { y: body.ride_height(m), ..Point::default() };
    body.set_ride_at(m, seat);
    // The original takes the way ahead for the way up here. No move on a rope has one, so it asks for the height before this step.
    let height = (s.wish.z as u16 as i32).wrapping_add(seat.y);
    match hands_on(m, rope, height) {
        Hands::OnRope => {}
        Hands::AboveTop => {
            if does & Move::CLIMBS_UP != 0 {
                s.wish.y = 0;
            }
        }
        Hands::BelowEnd => {
            let direction = body.ride_direction(m);
            leave_carrier(m, bugs);
            set_direction(m, bugs, direction);
            bugs.change_state(m, mark::FLOATS, 0);
            let next = bugs.asked_step(m).wrapping_add(1);
            bugs.set_asked_step(m, next);
        }
    }
}

pub fn hands_on(m: &mut Mem, o: Object, place: i32) -> Hands {
    let height = place.wrapping_sub(HANDS);
    let rope = Rope(o.0);
    let length = rope.length(m);
    if o.traits(m) & kind_of::STILL_ROPE != 0 {
        return if height <= 0 {
            Hands::AboveTop
        } else if height >= length as i32 {
            Hands::BelowEnd
        } else {
            Hands::OnRope
        };
    }
    let mut end = 0i16;
    let link = Limb::all(m, o).find(|_| {
        end = end.wrapping_add(length);
        height < end as i32
    });
    let is_on_rope = height > 0 && link.is_some();
    let held = if is_on_rope { link } else { Limb::all(m, o).next() };
    let held = held.map_or(0, |l| l.block_address(m));
    rope.set_held(m, held);
    if is_on_rope {
        Hands::OnRope
    } else if height <= 0 {
        Hands::AboveTop
    } else {
        Hands::BelowEnd
    }
}

/// Some moves catch a rope he comes by on his way down. The rope is not told, so `carries` of it stays empty.
pub fn catch(m: &mut Mem, s: &mut Step) {
    let bugs = s.bugs;
    let comes_down = mark::COMES_DOWN | mark::FALLS | mark::FALLS_SLOWLY;
    if s.now.does(m) & Move::CATCHES == 0 || !bugs.is(m, comes_down) || carrier_of(m, bugs).is_some() {
        return;
    }
    let Some((rope, height)) = in_reach(m, bugs) else { return };
    let body = Body(bugs.0);
    bugs.set_carried_by_address(m, rope.0);
    bugs.set_shape_address(m, bugs.0 + shape::RIDING);
    body.set_ride_at(m, Point::new(0, height as i32, 0));
    body.set_ride_angles(m, Short::default());
    bugs.set_shape_parent(m, Block::of(rope).0);
    settle(m, bugs);
    let at = place_of_part(m, Block::of(bugs).0);
    bugs.set_at(m, at);
    s.way = Point::default();
    bugs.change_state(m, mark::IN_THE_AIR, mark::FLOATS);
}

/// The first rope or pole in his room his hands can reach, and how far down on it he is.
pub fn in_reach(m: &mut Mem, bugs: Object) -> Option<(Object, i16)> {
    const PRESENT: i16 = 2;
    let ropes: Vec<Object> = Object::all(m).collect();
    for o in ropes {
        let may = o.traits(m) & (kind_of::ROPE | kind_of::STILL_ROPE) != 0
            && !o.is(m, mark::JUMPS)
            && o.room(m) == bugs.room(m)
            && o.presence(m) == PRESENT
            && o != bugs
            && o.parts_address(m) != 0;
        let apart = bugs.at(m).short().minus(o.at(m).short());
        if !may || apart.ground_square() as u32 > o.reach_square(m) {
            continue;
        }
        let back = Short::new(0, ONE.wrapping_sub(o.angles(m).y), 0);
        let at = Turn::x_y_z(back).long(apart);
        if o.traits(m) & kind_of::STILL_ROPE != 0 {
            if is_at_pole(m, o, at) {
                return Some((o, at.y as i16));
            }
        } else if let Some(link) = links(m, o).into_iter().find(|l| l.is_at(at, o.margin(m) as i32)) {
            Rope(o.0).set_held(m, link.block.0);
            return Some((o, at.y as i16));
        }
    }
    None
}

fn is_at_pole(m: &Mem, o: Object, at: Point) -> bool {
    let margin = o.margin(m) as i32;
    let beside = -margin..=margin;
    beside.contains(&at.x) && beside.contains(&at.z) && (0..=Rope(o.0).length(m) as i32).contains(&at.y.wrapping_sub(HANDS))
}

/// One link of a rope: its lower end, seen from the rope, and how far up and aside its upper end is.
struct Link {
    block: Block,
    end: Short,
    high: i16,
    aside: i16,
}

impl Link {
    fn is_at(&self, at: Point, margin: i32) -> bool {
        let (y, z, aside) = (self.end.y as i32, self.end.z as i32, self.aside as i32);
        let in_depth = if aside >= 0 { (z - margin..=z + aside + margin).contains(&at.z) } else { (z + aside - margin..=z + margin).contains(&at.z) };
        let hands = at.y.wrapping_sub(HANDS);
        (-margin..=margin).contains(&at.x) && in_depth && y < hands && hands < y + self.high as i32
    }
}

/// The links from the lowest up. Each hangs on the next one, so its end is turned by all that are above it. The highest part of the model
/// is the rope's root and no link.
fn links(m: &Mem, rope: Object) -> Vec<Link> {
    const MOST: usize = 20;
    let moved = |b: Block| point(m, b.shape_address(m) + 0x18).short();
    let mut block = Limb::all(m, rope).last().expect("a rope without parts").block(m);
    let mut found: Vec<(Block, Short)> = Vec::new();
    while block.hangs_on(m) != 0 && found.len() < MOST {
        let here = moved(block);
        // The link the new one carries turns and moves all below it. Of the highest one the original forgets this.
        if let [below @ .., (last, end)] = &mut found[..] {
            let (turned, end) = (turn(m, last.placement_address()), *end);
            for (_, p) in below {
                *p = turned.short(*p).point().plus(end.point()).short();
            }
        }
        found.push((block, here));
        block = Block(block.hangs_on(m));
    }
    let root = short(m, block.shape_address(m) + 0x10);
    let turned = Turn::x_y_z(Short::new(root.x, 0, 0));
    for (_, p) in &mut found {
        *p = turned.short(*p);
    }
    let mut above = None;
    let length = Rope(rope.0).length(m);
    found
        .into_iter()
        .map(|(block, end)| {
            let (high, aside) = above.map_or((length, 0), |a: Short| (a.y.wrapping_sub(end.y), a.z.wrapping_sub(end.z)));
            above = Some(end);
            Link { block, end, high, aside }
        })
        .collect()
}

/// As long as he hangs on a rope no wall bends his way. But one that he touches pulls him off, and so does the end of the floor.
pub fn hang(m: &mut Mem, s: &mut Step) {
    const NOWHERE: i16 = -1;
    if s.now.does(m) & Move::HANGS == 0 {
        return;
    }
    s.way = s.way_before;
    let bugs = s.bugs;
    let on_rope = carrier_of(m, bugs).is_some_and(|c| c.traits(m) & kind_of::ROPE != 0);
    if (on_rope || bugs.carries_address(m) != 0) && (bugs.is(m, mark::HIT_A_WALL) || s.ground.room == NOWHERE) {
        leave_carrier(m, bugs);
        bugs.change_state(m, mark::RIDES | mark::FLOATS | mark::STANDS, mark::FALLS);
    }
}
