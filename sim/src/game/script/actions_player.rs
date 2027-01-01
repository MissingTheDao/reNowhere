//! What scripts do with Bugs.
use super::super::object::{shape, state, Object};
use super::conditions_player::{bits, health};
use super::fields::{fixed, game, saved};
use super::variables::Store;
use super::{Script, World};
use crate::mem::Mem;

/// Steps in which he cannot be hurt again.
const UNHURT_TIME: u32 = 0x4b3160;
/// The way he dies: of the level, and one that counts for the next time only (0 = none).
const DEATH: u32 = 0x4b2370;
const DEATH_NOW: u32 = 0x4b39d8;

/// 26: the thing throws Bugs: he turns his back to where it looks, does the move of the argument, and falls off what he rides on.
/// What he rode on still believes that it carries him, as in the original.
pub fn knock_over(m: &mut Mem, o: Object, s: Script) {
    let p = Object::player(m);
    let mut angles = p.angles(m);
    angles.y = o.angles(m).y.wrapping_add(0x800);
    p.set_angles(m, angles);
    let mv = s.argument(m);
    p.set_asked_step(m, 0);
    p.set_asked(m, mv);
    p.change_state(m, 0, bits::HIT);
    let carrier = p.carried_by_address(m);
    if carrier != 0 {
        p.set_shape_parent(m, 0);
        p.set_shape_address(m, p.0 + shape::OWN);
        // Whether the carrier carries itself: the original asks the wrong one of the two.
        let on = Object(carrier);
        if on.carries_address(m) == carrier {
            on.set_carries_address(m, 0);
        }
        p.set_carried_by_address(m, 0);
        p.change_state(m, bits::RIDES | state::FLOATS, 0);
    }
}

/// 35: Bugs loses his health and dies; he comes back at the place the level keeps for it.
pub fn die(w: &mut World) {
    const COMES_BACK_AT: u32 = 0x4b2180;
    let place = game(w.m) + saved::HEALTH;
    w.m.set_u8(place, 0);
    let now = w.m.i32(DEATH_NOW);
    let way = if now != 0 { now } else { w.m.i32(DEATH) };
    crate::gen::f_00437b90(w.m, w.sim, w.out, way as u16, COMES_BACK_AT);
}

/// 92: the move Bugs dies with when he does so next.
pub fn die_this_way_now(m: &mut Mem, s: Script) {
    let way = s.argument(m);
    m.set_i32(DEATH_NOW, way as i32);
}

/// 43: Bugs looks in this direction, in 256ths of a full turn.
pub fn face(m: &mut Mem, s: Script) {
    let p = Object::player(m);
    let mut angles = p.angles(m);
    angles.y = (s.argument(m) << 4) as i16;
    p.set_angles(m, angles);
}

/// 44: Bugs is drawn as if he stood this much nearer.
pub fn draw_nearer(m: &mut Mem, s: Script) {
    let by = s.argument(m);
    Object::player(m).set_drawn_nearer(m, by);
}

/// 47: sets the lowest bit of his second state; triggers can ask for it.
pub fn set_first_mark(m: &mut Mem) {
    let p = Object::player(m);
    let state = p.state_2(m) | 1;
    p.set_state_2(m, state);
}

/// 48: one more health. If nothing is missing, a saved variable goes up instead; the total does not carry on here.
pub fn heal(m: &mut Mem, s: Script) {
    let block = game(m);
    let now = m.u8(block + saved::HEALTH);
    if now == m.u8(block + saved::HEALTH_MOST) {
        let variable = s.target(m);
        Store::Saved.change(m, variable, |v| v.wrapping_add(1));
    } else {
        m.set_u8(block + saved::HEALTH, now.wrapping_add(1));
    }
}

/// 72: the thing hurts Bugs by the argument. Not while he is safe after the last time, while the level ends or the picture fades, and in a
/// scene only if the scene allows it.
pub fn hurt(m: &mut Mem, o: Object, s: Script) {
    const SCENE: u32 = 0x100;
    const SCENE_WITH_DANGER: u32 = 0x200;
    const SAFE_STEPS: i32 = 30;
    /// bits of the second state of the one that hurt him
    const HAS_HURT: u32 = 0x4000;
    const HAS_KILLED: u32 = 0x2000;
    let p = Object::player(m);
    if m.i32(UNHURT_TIME) > 0 || m.u16(fixed::LEAVE) != 0 || m.u8(fixed::FADE) != 0 {
        return;
    }
    let camera = m.u32(fixed::CAMERA_FLAGS);
    if (camera & SCENE != 0 || p.is(m, state::WATCHED)) && camera & SCENE_WITH_DANGER == 0 {
        return;
    }
    let by = s.argument(m);
    p.set_damage(m, by);
    let left = health(m).wrapping_sub(by as i8);
    let place = game(m) + saved::HEALTH;
    m.set_u8(place, left as u8);
    p.change_state(m, 0, bits::HIT);
    m.set_i32(UNHURT_TIME, SAFE_STEPS);
    let killed = left <= 0 && !p.is(m, bits::DYING);
    let state = o.state_2(m) | HAS_HURT | if killed { HAS_KILLED } else { 0 };
    o.set_state_2(m, state);
}

/// 86: the player cannot steer him, as in a scene.
pub fn keep_still(m: &mut Mem) {
    Object::player(m).change_state(m, 0, state::WATCHED);
}

/// 97
pub fn end_jump(m: &mut Mem) {
    Object::player(m).change_state(m, state::JUMPS | 8, 0);
}

#[cfg(test)]
mod tests {
    use super::super::tests::{act, memory, BLOCK, BUGS, THING};
    use super::*;

    #[test]
    fn a_hit_and_the_time_after_it() {
        let mut m = memory();
        m.set_u8(BLOCK + saved::HEALTH, 3);
        act(&mut m, 72, 2, 0);
        assert_eq!((health(&m), BUGS.damage(&m), BUGS.state(&m), THING.state_2(&m)), (1, 2, 0x200_0000, 0x4000));
        act(&mut m, 72, 2, 0);
        assert_eq!(health(&m), 1);
        m.set_i32(UNHURT_TIME, 0);
        act(&mut m, 72, 2, 0);
        // -1 is no health left, not 255
        assert_eq!((health(&m), THING.state_2(&m)), (-1, 0x6000));
    }

    #[test]
    fn a_scene_protects() {
        let mut m = memory();
        m.set_u32(fixed::CAMERA_FLAGS, 0x100);
        act(&mut m, 72, 1, 0);
        assert_eq!(health(&m), 0);
        m.set_u32(fixed::CAMERA_FLAGS, 0x300);
        act(&mut m, 72, 1, 0);
        assert_eq!(health(&m), -1);
    }

    #[test]
    fn healing_beyond_the_most() {
        let mut m = memory();
        m.set_u8(BLOCK + saved::HEALTH_MOST, 1);
        act(&mut m, 48, 0, 30);
        assert_eq!((health(&m), Store::Saved.get(&m, 30)), (1, 0));
        act(&mut m, 48, 0, 30);
        assert_eq!((health(&m), Store::Saved.get(&m, 30)), (1, 1));
    }

    #[test]
    fn thrown_off() {
        let mut m = memory();
        BUGS.set_carried_by_address(&mut m, THING.0);
        THING.set_carries_address(&mut m, BUGS.0);
        BUGS.set_state(&mut m, 0x15);
        BUGS.set_asked_step(&mut m, 3);
        act(&mut m, 26, 40, 0);
        assert_eq!((BUGS.asked(&m), BUGS.asked_step(&m), BUGS.angles(&m).y, BUGS.state(&m)), (40, 0, 0x800, 0x200_0001));
        assert_eq!((BUGS.carried_by_address(&m), THING.carries_address(&m)), (0, BUGS.0));
    }

    #[test]
    fn a_direction_and_a_jump() {
        let mut m = memory();
        BUGS.set_state(&mut m, 0x20b);
        act(&mut m, 97, 0, 0);
        assert_eq!(BUGS.state(&m), 0x202);
        act(&mut m, 43, 0x40, 0);
        assert_eq!(BUGS.angles(&m).y, 0x400);
    }
}
