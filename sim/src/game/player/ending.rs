//! The end of a step: his animation goes on, his box follows from it, he dies or comes back, and he is put back on good ground.
use super::super::animation::{self, answer};
use super::super::floor::{ground_at, mark as floor};
use super::super::hurting::keep_sounds;
use super::super::kinds::playing;
use super::super::maths::{square_root, Point, Short};
use super::super::moving;
use super::super::object::{point, set_point, Object};
use super::super::picture::fade;
use super::super::script::fields::{fixed, game, saved};
use super::super::{camera, sounds, thing_scripts, World};
use super::hitting::forget_held_box;
use super::moves::{Move, State};
use super::{carrier_of, held_by, kind_of, mark, mark_2, own, set_direction, Body, Step};
use crate::helpers::rand;
use crate::mem::Mem;

pub fn finish(w: &mut World, s: &mut Step) {
    let bugs = s.bugs;
    animate(w, s);
    let number = s.now.number(w.m);
    keep_sounds(w, number);
    fit_box(w.m, s);
    if bugs.is(w.m, mark::DYING) {
        darken(w.m, bugs);
    }
    keep_on_good_ground(w.m, s);
    if let Some(held) = held_by(w.m, bugs) {
        let room = bugs.room(w.m);
        held.set_room(w.m, room);
    }
    forget_marks(w.m, bugs);
    count_safe_time(w.m, bugs);
    if !bugs.is(w.m, mark::DYING) {
        thing_scripts::run(w, bugs);
    }
    note_movement(w.m, s);
    if let Some(held) = held_by(w.m, bugs) {
        keep_in_room(w.m, held);
    }
    leave_in_memory(w.m, bugs);
}

/// Begins the animation of his move, or goes a step on with it. At its end comes the next move of the state.
fn animate(w: &mut World, s: &Step) {
    /// The original's animations take their work space behind its own.
    const OWN_WORK_SPACE: u32 = 0x148;
    /// the highest bit of `how_to_play`; no level uses it
    const ONLY_IF_HE_GOES: i16 = i16::MIN;
    let bugs = s.bugs;
    let work = w.m.u32(0x4e_fac0) + OWN_WORK_SPACE;
    let (id, how) = (s.now.animation(w.m), s.now.how_to_play(w.m));
    if bugs.animation(w.m) != id as i32 {
        animation::play(w, bugs, playing(bugs), id as u32, how as u16 as u32, work);
        return;
    }
    if how & ONLY_IF_HE_GOES != 0 && s.wish.z == 0 {
        return;
    }
    if animation::play(w, bugs, playing(bugs), 0, 0, work) == answer::ENDED {
        if s.state.0 != 0 && s.state.number(w.m) == State::USUAL {
            // Standing still he does one of a few things.
            let any = (rand(w.m) & 3) as u16;
            bugs.set_asked_step(w.m, any);
        }
        next_move(w, bugs);
        if bugs.is(w.m, mark::DYING) {
            come_back(w.m, bugs);
        }
    } else if s.now.does(w.m) & Move::ENDS_ON_GROUND != 0 && bugs.is(w.m, mark::STANDS | mark::RIDES) {
        next_move(w, bugs);
    }
}

fn next_move(w: &mut World, bugs: Object) {
    /// In this level a sound that goes on belongs to his moves.
    const LEVEL_WITH_SOUND: u32 = 3;
    const SOUND: i16 = 0x4a;
    if w.m.u32(game(w.m) + saved::LEVEL) == LEVEL_WITH_SOUND {
        sounds::stop(w, bugs, SOUND);
    }
    let next = bugs.asked_step(w.m).wrapping_add(1);
    bugs.set_asked_step(w.m, next);
    bugs.set_animation(w.m, 0);
}

/// After his death he stands at the place the level keeps for it, with all his health, and it gets light again.
fn come_back(m: &mut Mem, bugs: Object) {
    const PLACE: u32 = 0x4b_2460;
    const DIRECTION: u32 = 0x4b_246c;
    const CAMERA_DIRECTION: u32 = 0x4b_3e1a;
    const SAFE_STEPS: u32 = 30;
    const HEALTH: u8 = 6;
    bugs.set_state(m, 0);
    let (place, direction) = (point(m, PLACE), m.i16(DIRECTION));
    bugs.set_at(m, place);
    m.set_i16(CAMERA_DIRECTION, direction);
    set_direction(m, bugs, direction);
    camera::jump_to(m, place);
    m.set_u32(own::SAFE_TIME, SAFE_STEPS);
    let health = game(m) + saved::HEALTH;
    m.set_u8(health, HEALTH);
    fade::from_dark(m, 1, FADE_SPEED);
}

const FADE_SPEED: u16 = 0x200;

/// It gets dark over the last steps of the animation he dies in.
fn darken(m: &mut Mem, bugs: Object) {
    const GETS_DARK: u8 = 2;
    const STEPS: i16 = 8;
    const BACKGROUND: [u32; 3] = [0x4b_236a, 0x4b_236b, 0x4b_2190];
    let p = playing(bugs);
    let left = p.last(m).wrapping_sub(p.picture(m)).wrapping_mul(p.pace(m) as u16) as i16;
    if m.u8(fixed::FADE) & GETS_DARK == 0 && left <= STEPS {
        for colour in BACKGROUND {
            m.set_u8(colour, 0);
        }
        fade::from_light(m, GETS_DARK, FADE_SPEED);
    }
}

/// His box for the hit tests. Under something he holds it is that thing's, and a large one before him makes it deeper.
fn fit_box(m: &mut Mem, s: &Step) {
    let bugs = s.bugs;
    let held = held_by(m, bugs);
    if s.now.how(m) & Move::SECOND_WAY != 0 {
        if let Some(held) = held {
            let (low, high) = (held.box_low(m), held.box_high(m));
            let (width, reach) = (held.width(m), held.reach_square(m));
            bugs.set_box_low(m, low);
            bugs.set_box_high(m, high);
            bugs.set_width(m, width);
            bugs.set_reach_square(m, reach);
        }
        return;
    }
    forget_held_box(m, bugs);
    let large = held.filter(|o| o.traits(m) & kind_of::LARGE != 0 && s.now.does(m) & Move::THROWS == 0);
    if let Some(large) = large {
        reach_out(m, bugs, large);
    }
}

fn reach_out(m: &mut Mem, bugs: Object, held: Object) {
    const ARMS: i16 = 90;
    const HALF_WIDTH: i16 = 70;
    const LEAST_SQUARE: i16 = 6500;
    let depth = held.margin(m).wrapping_add(held.box_high(m).z).wrapping_add(ARMS);
    let high = bugs.box_high(m);
    bugs.set_box_high(m, Short { z: depth, ..high });
    // Only 16 bits: with something very deep the square is too large for them, and the least one counts.
    let square = depth.wrapping_mul(depth).wrapping_add(HALF_WIDTH * HALF_WIDTH).max(LEAST_SQUARE) as i32;
    bugs.set_width(m, square_root(square) as u16);
    bugs.set_reach_square(m, square as u32);
}

/// In a wall he goes back to where he was last. Otherwise he notes this place for the next time.
fn keep_on_good_ground(m: &mut Mem, s: &mut Step) {
    let bugs = s.bugs;
    let at = bugs.at(m);
    let mut asked = at;
    s.ground.room = bugs.room(m);
    ground_at(m, &mut asked, &mut s.ground);
    if !s.ground.has(floor::BLOCKED) {
        return set_point(m, own::LAST_PLACE, at);
    }
    let last = point(m, own::LAST_PLACE);
    bugs.set_at(m, last);
    s.way = Point::default();
    moving::step(m, bugs, &mut s.way, &mut s.ground);
    let at = Point { y: last.y.wrapping_add(s.way.y), ..last };
    bugs.set_at(m, at);
    set_point(m, own::LAST_PLACE, at);
}

/// The marks that count for one step only.
fn forget_marks(m: &mut Mem, bugs: Object) {
    bugs.change_state(m, mark::WATCHED | mark::HIT_A_WALL | mark::AT_BLOCK | mark::THROWN, 0);
    let state_2 = bugs.state_2(m) & !(mark_2::BY_SCRIPT | mark_2::BOUNCES | mark_2::BEGINS_TO_FALL);
    bugs.set_state_2(m, state_2);
    if bugs.is(m, mark::RIDES | mark::FLOATS | mark::STANDS) || carrier_of(m, bugs).is_some() {
        bugs.change_state(m, mark::FALLS, 0);
    }
}

/// After a hit nothing hurts him for a while. From the second step of it on he is not marked as hit any more.
fn count_safe_time(m: &mut Mem, bugs: Object) {
    const WHOLE: i32 = 30;
    let left = m.i32(own::SAFE_TIME);
    if left == 0 {
        return;
    }
    if left < WHOLE {
        bugs.change_state(m, mark::HIT | mark::HURT, 0);
    }
    m.set_i32(own::SAFE_TIME, left.wrapping_sub(1));
}

/// On a rope he counts as moving even if he keeps still.
fn note_movement(m: &mut Mem, s: &Step) {
    let hangs = carrier_of(m, s.bugs).is_some_and(|c| c.traits(m) & kind_of::CARRIES == 0);
    let way = (s.way.x | s.way.y | s.way.z).wrapping_add(hangs as i32);
    Body(s.bugs.0).set_has_moved(m, way as u32);
}

/// What he holds is in the room of the floor he stands on.
fn keep_in_room(m: &mut Mem, held: Object) {
    const FLOOR_OF_PLAYER: u32 = 0x4b_3248;
    let floor = m.u32(FLOOR_OF_PLAYER);
    if floor != 0 {
        let room = m.i16(floor);
        held.set_room(m, room);
    }
}

/// Numbers the original keeps from here and nobody ever asks for; the comparison of whole recordings sees them.
fn leave_in_memory(m: &mut Mem, bugs: Object) {
    const NOW: u32 = 0x4b_3180;
    const BEFORE: u32 = 0x4b_3ac0;
    const LONGS: [u32; 5] = [0x00, 0x08, 0x14, 0x18, 0x1c];
    const SHORTS: [u32; 3] = [0x0c, 0x0e, 0x10];
    const LAST_REST: u32 = 0x4b_3890;
    for at in LONGS {
        let v = m.u32(NOW + at);
        m.set_u32(BEFORE + at, v);
    }
    for at in SHORTS {
        let v = m.u16(NOW + at);
        m.set_u16(BEFORE + at, v);
    }
    m.set_u32(NOW, 0);
    m.set_u32(NOW + 8, 5000);
    let busy = mark::IN_THE_AIR | mark::RIDES | mark::FLOATS | mark::DYING;
    if bugs.is(m, mark::STANDS) && !bugs.is(m, busy) {
        let at = bugs.at(m);
        set_point(m, LAST_REST, at);
    }
}
