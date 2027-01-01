//! A shot: it flies straight on, hurts what it hits, and is gone at the latest after two seconds.
use super::super::contact::holding;
use super::super::floor::{mark, walk, Ground};
use super::super::maths::{angle_of, square_root, Point, Short, Turn};
use super::super::object::{point, set_point, set_short, set_turn, short, turn, Object};
use super::super::pool;
use super::super::pose::Block;
use super::super::sequence::make_player;
use super::super::World;
use super::{build_from_one_shape, go, set_up};
use crate::mem::Mem;

/// Steps a shot flies.
const LIFE: u16 = 60;
/// Patterns for what is seen where it begins and where it ends.
const FLASH: i16 = 0x14;
const BURST: i16 = 0x13;

/// Bits of `Object::traits_2`.
const HAS_OWN_TURN: u32 = 0x20;
const MADE_BY_PLAYER: u32 = 0x2_0000;

pub fn step(w: &mut World, o: Object) {
    // In its first step it does not move yet. Later the margin is its speed.
    let speed = if o.parts_address(w.m) == 0 {
        begin(w, o);
        0
    } else {
        o.margin(w.m)
    };
    if o.timer(w.m) > LIFE {
        return go(w.m, o);
    }
    let start = o.at(w.m);
    let way = turn(w.m, Block::of(o).placement_address()).long(Short::new(0, 0, speed));
    let mut along = way;
    let mut ground = Ground::in_room(o.room(w.m));
    walk(w.m, &mut { start }, &mut along, &mut ground);
    let end = start.plus(Point { y: way.y, ..along });
    if let Some(hit) = holding(w.m, o, end.short(), HURT_BY_SHOTS, 0) {
        strike(w, o, hit);
        burst(w.m, o);
        return;
    }
    o.set_at(w.m, end);
    if ground.has(mark::BLOCKED) {
        burst(w.m, o);
    } else {
        take_over_place(w.m, o);
    }
}

/// Bits of `Object::traits`: Bugs, enemies and what breaks.
const HURT_BY_SHOTS: u32 = 0x180;

fn burst(m: &mut Mem, o: Object) {
    make_here(m, o, BURST);
    go(m, o);
}

fn make_here(m: &mut Mem, o: Object, pattern: i16) {
    let (at, angles) = (o.at(m), o.angles(m));
    pool::make(m, pattern, Some(at), Some(angles));
}

fn take_over_place(m: &mut Mem, o: Object) {
    let at = point(m, o.shape_address(m) + 0x18);
    Block::of(o).set_place(m, at);
}

fn begin(w: &mut World, o: Object) {
    const STAYS_AWAKE: u16 = 0x40;
    set_up(w.m, o);
    let part = build_from_one_shape(w, o);
    let m = &mut *w.m;
    let rules = o.wake_rules(m) | STAYS_AWAKE;
    o.set_wake_rules(m, rules);
    // The part's own shape is empty, its size too. That does no harm: its placement is not made of it.
    let own = part.0 + 0x6c;
    set_point(m, own, Point::default());
    set_short(m, own + 0x10, Short::default());
    set_point(m, own + 0x18, Point::default());
    o.set_timer(m, 0);
    if o.traits_2(m) & (HAS_OWN_TURN | MADE_BY_PLAYER) == 0 {
        aim_at_player(m, o);
        o.set_carries_address(m, 0);
    }
    take_over_place(m, o);
    if o.traits_2(m) & HAS_OWN_TURN == 0 {
        let shape = o.shape_address(m);
        let t = Turn::x_y_z(short(m, shape + 0x10)).scaled(point(m, shape));
        set_turn(m, Block::of(o).placement_address(), &t);
    }
    make_here(m, o, FLASH);
}

/// Tilts it so that it goes up or down to the middle of Bugs. To which side it goes was decided when it was thrown.
fn aim_at_player(m: &mut Mem, o: Object) {
    let player = Object::player(m);
    let way = player.at(m).minus(o.at(m));
    let up = way.y.wrapping_add(player.box_high(m).y as i32 >> 1);
    let far = square_root(way.x.wrapping_mul(way.x).wrapping_add(way.z.wrapping_mul(way.z)));
    let tilt = (angle_of(up, far) as i16).wrapping_neg();
    let angles = o.angles(m);
    o.set_angles(m, Short { x: tilt, z: 0, ..angles });
}

fn strike(w: &mut World, o: Object, hit: Object) {
    /// bits of `Object::state`: caught by something or hurt; hurt; hit by something it does not mind
    const CAUGHT: u32 = 0x300_0000;
    const HURT: u32 = 0x200_0000;
    const HIT: u32 = 0x4000_0000;
    const DAMAGE: i16 = 1;
    o.set_value(w.m, DAMAGE);
    if hit == Object::player(w.m) && !hit.is(w.m, CAUGHT) {
        let hurts = crate::gen::f_00437d90(w.m, w.sim, w.out, o.0 as i32, 0) != 0;
        // The level's data can say what he does then.
        let what_he_does = o.wheel_start(w.m) as u16;
        if hurts && what_he_does != 0 {
            make_player(w.m, o, what_he_does);
        }
        return;
    }
    let id = o.id(w.m) as u32;
    w.m.set_u32(hit.0 + TOUCHED_BY, id);
    if can_be_hurt_now(w.m, hit) {
        hit.set_damage(w.m, DAMAGE as u16);
        hit.change_state(w.m, 0, HURT);
    } else {
        hit.change_state(w.m, 0, HIT);
    }
}

/// Field of `Object`: number of the thing that hit it last.
const TOUCHED_BY: u32 = 0x34;

/// What a thing does at the moment says whether a hit counts.
fn can_be_hurt_now(m: &Mem, o: Object) -> bool {
    const RULES: u32 = 0x10;
    const CAN_BE_HURT: u8 = 8;
    let sequence = o.sequence_address(m);
    sequence != 0 && m.u8(sequence + RULES) & CAN_BE_HURT != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_tilted_to_the_middle_of_bugs() {
        let (o, player) = (Object(0x10_0000), Object(0x10_1000));
        let mut m = Mem::default();
        m.add(0x4b_0000, vec![0; 0x4000]);
        m.add(o.0, vec![0; 0x2000]);
        m.set_u32(0x4b_324c, player.0);
        player.set_at(&mut m, Point::new(300, 600, 400));
        player.set_box_high(&mut m, Short::new(0, -200, 0));
        o.set_angles(&mut m, Short::new(1, 77, 3));
        aim_at_player(&mut m, o);
        assert_eq!(o.angles(&m), Short::new(-512, 77, 0)); // 500 far, 500 down: half a right angle
    }
}
