//! A rope or chain Bugs can hang on. It swings by itself; its links bend, and those above his hands hang straight.
use super::super::animation::{self, flag, Playing};
use super::super::maths::{square_root, Point, Short, Turn, FULL_TURN};
use super::super::moving::place;
use super::super::object::{placement, set_turn, turn, view, Object};
use super::super::pose::{Block, Limb};
use super::super::{sounds, World};
use super::{set_up, work_space, RESTS};
use crate::mem::Mem;

/// Angles of the swing are whole degrees here.
const FULL_CIRCLE: i32 = 360;
const QUARTER: i32 = 90;
/// A step of the swing: 3 seconds to and fro.
const SWING_STEP: i32 = 4;
/// The bend of the links runs through these degrees from the lowest one up, where it is nothing any more.
const BEND_BEGINS: i32 = 280;
const BEND_ENDS: i32 = 180;
const BEND_STEP: i32 = 9;

const FIRST_STRENGTH: i32 = 100;
const MOST_STRENGTH: i32 = 300;
const USUAL_LEAST_STRENGTH: i16 = 0x80;

/// Bit of `Object::traits`: it hangs down and does not move.
const HANGS_STILL: u32 = 0x40_0000;

view! {
    /// What a rope keeps in its thing. Its animation lies before that, not where others have it.
    Rope {
        /// the lowest link
        end, set_end: u32 at 0x138;
        /// the link Bugs holds. He says it in every step
        held, set_held: u32 at 0x13c;
        angle, set_angle: i32 at 0x140;
        strength, set_strength: i32 at 0x144;
        steps, set_steps: u32 at 0x148;
        /// 1 = it swings to the one side, 0 = to the other
        side, set_side: u16 at 0x14c;
        link_length, set_link_length: i16 at 0x14e;
        sound, set_sound: i16 at 0x160;
    }
}

pub fn step(w: &mut World, o: Object) {
    let rope = Rope(o.0);
    if o.parts_address(w.m) == 0 {
        begin(w, o);
    }
    let mut angles = o.angles(w.m);
    angles.y = (angles.y as i32 % FULL_TURN) as i16;
    o.set_angles(w.m, angles);
    if o.traits(w.m) & HANGS_STILL != 0 || rope.end(w.m) == 0 {
        return;
    }
    bend(w.m, rope);
    lean(w, o);
    swing_on(w.m, o);
    fit_box(w.m, o);
}

fn begin(w: &mut World, o: Object) {
    const PLAYING: u32 = 0x100;
    /// the beginning of the work space was for its own numbers
    const WORK: u32 = 0x30;
    set_up(w.m, o);
    let work = work_space(w.m) + WORK;
    animation::play(w, o, Playing(o.0 + PLAYING), RESTS, flag::ONCE, work);
    place(w.m, o);
    drop_first_part(w, o);

    let m = &mut *w.m;
    let (count, end) = Limb::all(m, o).fold((0i16, 0), |(n, _), l| (n.wrapping_add(1), l.block_address(m)));
    let rope = Rope(o.0);
    // The level gives the height of the whole rope; from now on the box is as high as it hangs.
    let length = o.box_low(m).y as i32 / count.max(1) as i32;
    rope.set_link_length(m, length as i16);
    rope.set_end(m, end);
    rope.set_strength(m, FIRST_STRENGTH);
    rope.set_angle(m, BEND_BEGINS);
    rope.set_steps(m, 0);
    if o.value(m) == 0 {
        o.set_value(m, USUAL_LEAST_STRENGTH);
    }
    let margin = o.margin(m);
    let (low, high) = (o.box_low(m), o.box_high(m));
    o.set_box_low(m, Short { x: margin.wrapping_neg(), ..low });
    o.set_box_high(m, Short { x: margin, y: 0, ..high });
    if o.traits(m) & HANGS_STILL != 0 {
        o.set_width(m, margin as u16);
        o.set_reach_square(m, (margin as i32 * margin as i32) as u32);
    }
}

/// The first part of the model only holds the others. The rope's own place does that, so it is taken out.
fn drop_first_part(w: &mut World, o: Object) {
    const PARTS: u32 = 0x4b_2240;
    let first = Limb(o.parts_address(w.m));
    let second = Limb(first.next_address(w.m));
    o.set_parts_address(w.m, second.0);
    second.block(w.m).set_hangs_on(w.m, Block::of(o).0);
    // The original looks for it in the list the store's first part is in. Mostly it is in another one, and then it is never given back.
    let store = w.m.u32(PARTS);
    crate::gen::f_004488d0(w.m, w.sim, w.out, store, first.0);
}

/// How far a swing is at this angle, of 1024. The table begins at 0 and goes to the negative side first.
fn table(m: &Mem, degrees: i32) -> i32 {
    const TABLE: u32 = 0x4a_ddc8;
    m.i16(TABLE.wrapping_add(degrees.wrapping_mul(2) as u32)) as i32
}

fn part_of(n: i32, table: i32) -> i32 {
    table.wrapping_mul(n) >> 10
}

/// Bends the links, the lowest one first. From the one Bugs holds on they are straight.
fn bend(m: &mut Mem, rope: Rope) {
    let most = part_of(rope.strength(m), table(m, rope.angle(m)));
    let mut degrees = BEND_BEGINS;
    let mut link = Block(rope.end(m));
    while link.hangs_on(m) != 0 {
        if rope.held(m) == link.0 {
            degrees = BEND_ENDS;
        }
        let mut angle = 0;
        if degrees > BEND_ENDS {
            angle = part_of(most >> 3, table(m, degrees)) as i16;
            degrees -= BEND_STEP;
        }
        link.set_stamp(m, 0);
        set_turn(m, link.placement_address(), &Turn::z_y_x(Short::new(angle, 0, 0)));
        link = Block(link.hangs_on(m));
    }
    link.set_stamp(m, 0);
    rope.set_held(m, 0);
}

/// Leans the whole rope, a quarter ahead of its links. It creaks when it turns back.
fn lean(w: &mut World, o: Object) {
    let rope = Rope(o.0);
    let ahead = rope.angle(w.m).wrapping_add(QUARTER);
    let ahead = if ahead >= FULL_CIRCLE { ahead - FULL_CIRCLE } else { ahead };
    let tilt = part_of(rope.strength(w.m), table(w.m, ahead)) as i16;
    let mut angles = o.angles(w.m);
    let side = (angles.x > tilt) as u16;
    let other_side = 1 - side;
    let sound = rope.sound(w.m);
    if rope.side(w.m) == other_side && sound != 0 {
        sounds::start(w, Some(o), sound);
    }
    rope.set_side(w.m, side);

    angles.x = tilt;
    o.set_angles(w.m, angles);
    o.set_placed(w.m, 0);
    let (block, at) = (Block::of(o), o.at(w.m));
    set_turn(w.m, block.placement_address(), &Turn::z_x_y(angles));
    block.set_place(w.m, at);
}

/// The swing loses strength by itself; Bugs gives it more.
fn swing_on(m: &mut Mem, o: Object) {
    let rope = Rope(o.0);
    let angle = rope.angle(m).wrapping_add(SWING_STEP);
    let angle = if angle >= FULL_CIRCLE { angle - FULL_CIRCLE } else { angle };
    rope.set_angle(m, angle);
    // With steps of four degrees only one of the two is ever lost.
    let lost = 1 + (angle & 2 != 0) as i32;
    let strength = rope.strength(m).wrapping_sub(lost);
    let least = o.value(m) as i32;
    let strength = if strength < least { least } else { strength.min(MOST_STRENGTH) };
    rope.set_strength(m, strength);
}

/// Where the end of the rope hangs, seen from its hook, and the box from there on.
fn fit_box(m: &mut Mem, o: Object) {
    let rope = Rope(o.0);
    let mut v = Short::new(0, rope.link_length(m), 0);
    let mut link = Block(rope.end(m));
    while link.hangs_on(m) != 0 {
        let p = placement(m, link.placement_address());
        // Sideways nothing is carried on: the links bend to the front and back only.
        let next = p.turn.long(v).plus(p.at).short();
        v = Short { x: 0, ..next };
        link = Block(link.hangs_on(m));
    }
    let end: Point = turn(m, link.placement_address()).long(v);

    let margin = o.margin(m) as i32;
    let across = end.x.wrapping_mul(end.x).wrapping_add(end.z.wrapping_mul(end.z)).wrapping_add(margin * margin);
    let width = square_root(across) as i16;
    o.set_reach_square(m, across as u32);
    o.set_width(m, width as u16);
    // Behind the hook the box gets its width with the wrong sign: it lies on the front side, turned inside out.
    let (low, high) = if end.z < 0 { (width, 0) } else { (0, width) };
    let (old_low, old_high) = (o.box_low(m), o.box_high(m));
    o.set_box_low(m, Short { y: end.y as i16, z: low, ..old_low });
    o.set_box_high(m, Short { z: high, ..old_high });
}

#[cfg(test)]
mod tests {
    use super::super::super::object::point;
    use super::*;

    const ROPE: Object = Object(0x10_0000);
    const LINK: Block = Block(0x10_1000);

    fn memory() -> Mem {
        let mut m = Mem::default();
        m.add(ROPE.0, vec![0; 0x2000]);
        Rope(ROPE.0).set_end(&mut m, LINK.0);
        LINK.set_hangs_on(&mut m, Block::of(ROPE).0);
        set_turn(&mut m, LINK.placement_address(), &Turn::NONE);
        set_turn(&mut m, Block::of(ROPE).placement_address(), &Turn::NONE);
        m
    }

    #[test]
    fn the_strength_stays_in_its_limits() {
        let mut m = memory();
        let rope = Rope(ROPE.0);
        let cases = [(128, 200, 280, 199), (128, 200, 282, 198), (128, 128, 0, 128), (128, 900, 0, 300), (400, 350, 0, 400), (400, 450, 0, 300)];
        for (least, strength, angle, after) in cases.into_iter().chain([(128, 900, 356, 300)]) {
            ROPE.set_value(&mut m, least);
            rope.set_strength(&mut m, strength);
            rope.set_angle(&mut m, angle);
            swing_on(&mut m, ROPE);
            assert_eq!(rope.strength(&m), after, "{least} {strength} {angle}");
        }
        assert_eq!(rope.angle(&m), 0);
    }

    #[test]
    fn the_box_reaches_to_the_end() {
        for (z, low, high) in [(30, 0, 50), (-30, 50, 0)] {
            let mut m = memory();
            ROPE.set_margin(&mut m, 40);
            Rope(ROPE.0).set_link_length(&mut m, 100);
            LINK.set_place(&mut m, Point::new(7, 20, z));
            fit_box(&mut m, ROPE);
            assert_eq!((ROPE.box_low(&m), ROPE.box_high(&m)), (Short::new(0, 120, low), Short::new(0, 0, high)));
            assert_eq!((ROPE.width(&m), ROPE.reach_square(&m)), (50, 2500));
        }
        assert_eq!(point(&memory(), LINK.0 + 0x18), Point::default());
    }
}
