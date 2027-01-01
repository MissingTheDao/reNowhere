//! What happens to Bugs: he is hurt, he dies, and two sounds that go on as long as he does something.
use super::maths::Point;
use super::moving::place_block;
use super::object::{set_point, shape, state, view, Object};
use super::script::conditions_player::bits::{DYING, HIT, RIDES};
use super::script::conditions_player::health;
use super::script::fields::{fixed, game, saved};
use super::World;
use crate::mem::Mem;

/// Steps in which he cannot be hurt again.
const UNHURT_TIME: u32 = 0x4b3160;
const HANGS_ON_HIM: i16 = 0x22;

view! {
    /// The part of a move, his or an enemy's, that says what it does to others.
    Blow {
        does, set_does: u32 at 0x0c;
        damage, set_damage: i16 at 0x16;
    }
}

/// Something hurts Bugs, with this move or just by its touch. False: he cannot be hurt now.
pub fn hurt(m: &mut Mem, by: Object, blow: Option<Blow>) -> bool {
    /// 1 = the level has switched it off
    const UNHURTABLE: u32 = 0x4b2263;
    /// `Object::state`: it has reached for Bugs; bits of its second state: it has hurt him, he has nothing left
    const TOUCHED: u32 = 0x8000;
    const HAS_HURT: u32 = 0x4000;
    const HAS_KILLED: u32 = 0x2000;
    /// a move of Bugs in which he can be hurt
    const CAN_BE_HURT: u32 = 0x4000;
    /// who hurt the thing last, by number
    const HURT_BY: u32 = 0x34;

    let p = Object::player(m);
    if m.i32(UNHURT_TIME) > 0 || m.u16(fixed::LEAVE) != 0 || m.u8(fixed::FADE) != 0 || m.u8(UNHURTABLE) != 0 {
        return false;
    }
    if is_safe_in_scene(m, p) || p.is(m, DYING) {
        return false;
    }
    by.change_state(m, 0, TOUCHED);
    let his_move = Blow(p.sequence_address(m));
    if his_move.0 == 0 || his_move.does(m) & CAN_BE_HURT == 0 {
        return false;
    }

    let id = by.id(m) as u32;
    m.set_u32(p.0 + HURT_BY, id);
    m.set_u32(by.0 + HURT_BY, 1);
    if let Some(damage) = damage(m, by, blow) {
        const SAFE_STEPS: i32 = 30;
        p.set_damage(m, damage);
        let left = (health(m) as u8).wrapping_sub(damage as u8);
        let place = game(m) + saved::HEALTH;
        m.set_u8(place, left);
        p.change_state(m, 0, HIT);
        m.set_i32(UNHURT_TIME, SAFE_STEPS);
    }
    let marks = by.state_2(m) | HAS_HURT | if health(m) <= 0 { HAS_KILLED } else { 0 };
    by.set_state_2(m, marks);
    true
}

/// A scene keeps him safe unless it allows danger.
fn is_safe_in_scene(m: &Mem, p: Object) -> bool {
    const SCENE: u32 = 0x100;
    const SCENE_WITH_DANGER: u32 = 0x200;
    let camera = m.u32(fixed::CAMERA_FLAGS);
    (camera & SCENE != 0 || p.is(m, state::WATCHED)) && camera & SCENE_WITH_DANGER == 0
}

/// How much it hurts. None: the move takes nothing, although it counts as a hit for the one that did it.
fn damage(m: &Mem, by: Object, blow: Option<Blow>) -> Option<u16> {
    const SHOT: i16 = 0x1f;
    const MOST: i16 = 2;
    /// `Object::traits`: its jump takes one, whatever its moves say; and a move that takes one
    const JUMP_TAKES_ONE: u32 = 0x1000_0000;
    const TAKES_ONE: u32 = 0x20_0000;
    if by.kind(m) == SHOT {
        return Some(by.value(m) as u16);
    }
    match blow {
        Some(blow) if !(by.traits(m) & JUMP_TAKES_ONE != 0 && by.is(m, state::JUMPS)) && blow.does(m) & TAKES_ONE == 0 => {
            let damage = blow.damage(m);
            (damage != 0).then_some(damage.min(MOST) as u16)
        }
        _ => Some(1),
    }
}

/// Bugs dies with this move. He lets go of everything; with a place he comes back there, and the camera with him.
pub fn die(w: &mut World, how: u16, comes_back_at: Option<Point>) {
    const RUMBLE: u32 = 0x4b3241;
    const RUMBLE_TIME: u32 = 0x4b3242;
    const CAMERA_WAITS: u32 = 0x4b3dac;
    /// how strong the picture shakes, and where it is shaken to
    const SHAKE: [u32; 3] = [0x4b3948, 0x4b394c, 0x4b394e];
    const CHOSEN_DIRECTION: u32 = 0x4b3c20;

    let m = &mut *w.m;
    let p = Object::player(m);
    m.set_u8(RUMBLE_TIME, 0);
    m.set_u8(RUMBLE, 0);
    m.set_i32(UNHURT_TIME, 0);
    m.set_u16(CAMERA_WAITS, 0);
    p.set_asked_step(m, 0);
    p.set_asked(m, how);
    p.change_state(m, state::FALLS_SLOWLY, DYING | state::FLOATS);
    for at in SHAKE {
        m.set_u16(at, 0);
    }
    get_off(m, p);
    let_go(m, p);
    if let Some(place) = comes_back_at {
        come_back(m, p, place);
    }
    keep_sounds(w, 0);
    w.m.set_u16(CHOSEN_DIRECTION, 0xffff);
}

/// He leaves what he rides on. Then he does not float while he dies, otherwise he does.
fn get_off(m: &mut Mem, p: Object) {
    let carrier = Object(p.carried_by_address(m));
    if carrier.0 != 0 {
        p.set_shape_parent(m, 0);
        p.set_shape_address(m, p.0 + shape::OWN);
        carrier.set_carries_address(m, 0);
        p.set_carried_by_address(m, 0);
        p.change_state(m, RIDES | state::FLOATS, 0);
    }
}

/// What he carries stays where his hand was. What belongs to him alone goes.
fn let_go(m: &mut Mem, p: Object) {
    const GOES: u32 = 0x100;
    const ON_THE_WAY: u32 = 0x800;
    const LET_GO: u32 = 0x1000;
    let carried = Object(p.carries_address(m));
    if carried.0 == 0 {
        return;
    }
    if carried.kind(m) == HANGS_ON_HIM {
        carried.change_state(m, 0, GOES);
    }
    carried.change_state(m, ON_THE_WAY, LET_GO);
    carried.set_shape_parent(m, 0);
    carried.set_shape_address(m, carried.0 + shape::OWN);
    carried.set_carried_by_address(m, 0);
    p.set_carries_address(m, 0);
    place_block(m, carried.0 + 0x7c);
}

fn come_back(m: &mut Mem, p: Object, place: Point) {
    const EYE: u32 = 0x4b38c0;
    const LOOKS_AT: u32 = 0x4b38cc;
    const DIRECTION: u32 = 0x4b3e1a;
    const LAST_DIRECTION: u32 = 0x4b3e2c;
    p.set_at(m, place);
    let mut angles = p.angles(m);
    angles.y = 0;
    p.set_angles(m, angles);
    // In him, for now: the next step of the camera finds its way from there.
    set_point(m, EYE, place);
    set_point(m, LOOKS_AT, place);
    for at in [DIRECTION, LAST_DIRECTION] {
        m.set_i16(at, 0x800);
    }
}

/// Starts and ends the sounds of falling slowly and of going under the ground. `now`: the number of his move.
pub fn keep_sounds(w: &mut World, now: u16) {
    const FALLING: (u8, i16) = (0x08, 0x0d);
    const DIGGING: (u8, i16) = (0x10, 0x1b);
    const GOES_UNDER_GROUND: u16 = 0x8b;
    /// a bit of his second state
    const UNDER_GROUND: u32 = 4;
    const ANY_DIRECTION: u16 = 0xf000;

    let p = Object::player(w.m);
    let falls = p.is(w.m, state::FALLS_SLOWLY);
    keep_sound(w, p, FALLING, falls);
    let digs = p.state_2(w.m) & UNDER_GROUND != 0 && w.m.u16(game(w.m) + saved::ACTIONS) & ANY_DIRECTION != 0 && now == GOES_UNDER_GROUND;
    keep_sound(w, p, DIGGING, digs);
}

/// A sound that is heard as long as `wanted`; `bit` notes that it is on.
fn keep_sound(w: &mut World, p: Object, (bit, sound): (u8, i16), wanted: bool) {
    const RUNNING: u32 = 0x4b39d0;
    let running = w.m.u8(RUNNING);
    if (running & bit != 0) == wanted {
        return;
    }
    w.m.set_u8(RUNNING, running ^ bit);
    if wanted {
        super::sounds::start(w, Some(p), sound);
    } else {
        super::sounds::stop(w, p, sound);
    }
}

#[cfg(test)]
mod tests {
    use super::super::script::tests::{memory, BLOCK, BUGS, SCRIPT, THING};
    use super::*;

    const HIS_MOVE: Blow = Blow(SCRIPT.0 + 0x100);
    const BLOW: Blow = Blow(SCRIPT.0 + 0x200);

    fn level() -> Mem {
        let mut m = memory();
        m.set_u8(BLOCK + saved::HEALTH, 3);
        HIS_MOVE.set_does(&mut m, 0x4000);
        BUGS.set_sequence_address(&mut m, HIS_MOVE.0);
        THING.set_id(&mut m, 77);
        m
    }

    #[test]
    fn a_blow_takes_two_at_most() {
        for (damage, left, marks) in [(1, 2, 0x4000), (2, 1, 0x4000), (9, 1, 0x4000), (0, 3, 0x4000)] {
            let mut m = level();
            BLOW.set_damage(&mut m, damage);
            assert!(hurt(&mut m, THING, Some(BLOW)));
            assert_eq!((health(&m), THING.state_2(&m), BUGS.is(&m, HIT)), (left, marks, damage != 0), "{damage}");
        }
    }

    #[test]
    fn a_touch_takes_one_and_the_last_one_counts_as_a_kill() {
        let mut m = level();
        m.set_u8(BLOCK + saved::HEALTH, 1);
        assert!(hurt(&mut m, THING, None));
        assert_eq!((health(&m), THING.state_2(&m), m.i32(UNHURT_TIME)), (0, 0x6000, 30));
        assert!(!hurt(&mut m, THING, None));
    }

    #[test]
    fn some_moves_cannot_be_hit() {
        let mut m = level();
        HIS_MOVE.set_does(&mut m, 0);
        assert!(!hurt(&mut m, THING, None));
        assert_eq!((health(&m), THING.state(&m)), (3, 0x8000));
        let mut m = level();
        BUGS.set_state(&mut m, DYING);
        assert!(!hurt(&mut m, THING, None));
        assert_eq!(THING.state(&m), 0);
    }
}
