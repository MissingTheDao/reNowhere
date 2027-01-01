//! Bugs himself. Once a step: which of his moves is his turn, what the stick and the buttons make of it, where that leads him past walls,
//! slopes, blocks, lifts and ropes, whom he hits, what he takes and throws, and at the end which state comes next and how he looks in it.
//!
//! The level's data gives him states of up to five moves, and with each move a list of triggers: "if this button and that, then on to
//! this state". The bits of a move (`does`, `how`) say which of the pieces below work while it runs.
pub mod air;
pub mod carrier;
pub mod ending;
pub mod hitting;
pub mod jumping;
pub mod meeting;
pub mod moves;
pub mod placing;
pub mod ropes;
pub mod slopes;
pub mod steering;
pub mod taking;
pub mod triggers;

use super::floor::{walk, Ground};
use super::maths::{Point, Short, Turn};
use super::moving::{self, place_block, place_of_part};
use super::object::{shape, turn, view, Object};
use super::pose::Block;
use super::script::fields::{fixed, game};
use super::World;
use crate::mem::Mem;
use moves::{Move, State};

view! {
    /// What Bugs keeps in his thing, and fields of others that he sets or asks for.
    Body {
        /// number of the thing that hurt it last, or that it has hurt
        hurt_by, set_hurt_by: u32 at 0x34;
        /// how far others, or he, push it in this step
        push, set_push: Short at 0x40;
        push_x, set_push_x: i16 at 0x40;
        push_z, set_push_z: i16 at 0x44;
        jump_height, set_jump_height: i16 at 0x104;
        /// how fast the jump goes through its angles
        jump_speed, set_jump_speed: i16 at 0x106;
        /// steps a picture of his animation stays
        pace, set_pace: u8 at 0x149;
        /// how he sits on what carries him
        ride_scale, set_ride_scale: Point at 0x18c;
        ride_angles, set_ride_angles: Short at 0x19c;
        ride_direction, set_ride_direction: i16 at 0x19e;
        ride_at, set_ride_at: Point at 0x1a4;
        ride_height, set_ride_height: i32 at 0x1a8;
        /// how strongly it throws him up or pulls him; 0 = as usual
        strength, set_strength: i16 at 0x196;
        /// 0 = he stood still in this step
        has_moved, set_has_moved: u32 at 0x1b4;
    }
}

/// Bits of `Object::state`, for Bugs if nothing else is said.
mod mark {
    pub use super::super::object::state::{FALLS, FALLS_SLOWLY, FLOATS, HIT_A_WALL, JUMPS, STANDS, WATCHED};
    pub use super::super::script::conditions_player::bits::{DYING, HIT, HURT, READY_TO_ACT, RIDES};
    /// the jump goes down again
    pub const COMES_DOWN: u32 = 0x8;
    /// something threw him up: his next jump begins upright
    pub const THROWN_UP: u32 = 0x80;
    /// air or a spring carries him up
    pub const LIFTED: u32 = 0x400;
    pub const PUSHES: u32 = 0x4000;
    /// a block to push is before him, or a thing to take
    pub const AT_BLOCK: u32 = 0x2_0000;
    pub const AT_THING: u32 = 0x4_0000;
    /// the ground is smooth: he does not change his way at once
    pub const SLIPS: u32 = 0x1000_0000;
    /// he is in the air
    pub const IN_THE_AIR: u32 = JUMPS | COMES_DOWN | FALLS;
    pub const CAUGHT: u32 = DYING | HIT;

    /// Of other things: he has landed on it, he touches or pushes it, it goes at the end of the step,
    /// he holds it, he has thrown it, he has put it down.
    pub const LANDED_ON: u32 = 0x80;
    pub const TOUCHED: u32 = 0x8000;
    pub const GOES: u32 = 0x100;
    pub const HELD: u32 = 0x800;
    pub const THROWN: u32 = 0x1000;
    pub const PUT_DOWN: u32 = 0x8_0000;
    /// he has hit it with himself
    pub const HIT_BY_BUGS: u32 = 0x400_0000;
}

/// Bits of `Object::state_2`.
mod mark_2 {
    /// his move is one of two special ways of going, see `Move::FIRST_WAY`
    pub const FIRST_WAY: u32 = 0x2;
    pub const SECOND_WAY: u32 = 0x4;
    /// he has landed on something that throws him up
    pub const BOUNCES: u32 = 0x40;
    /// triggers can ask for these: a script has set the first one, the second says that he has just begun to fall
    pub const BY_SCRIPT: u32 = 0x1;
    pub const BEGINS_TO_FALL: u32 = 0x200;
    pub const NOT_ACTIVE: u32 = 0x100;
}

/// Bits of `Object::traits` of the things he has to do with.
mod kind_of {
    /// a rope or pole he can hang on
    pub const ROPE: u32 = 0x4;
    /// a pole or a still rope: it is one straight piece
    pub const STILL_ROPE: u32 = 0x40_0000;
    /// can carry him
    pub const CARRIES: u32 = 0x8;
    /// can be hit
    pub const TARGET: u32 = 0x80;
    pub const PUSHABLE: u32 = 0x4000;
    /// can be taken; the last of the three is held before him with both hands
    pub const TAKEABLE: u32 = 0x2802;
    pub const LARGE: u32 = 0x2000;
    /// throws him up when he jumps from it
    pub const SPRINGY: u32 = 0x8000;
    pub const WALL: u32 = 0x2_0100;
    /// is felt but not in the way
    pub const SOFT: u32 = 0x200_0000;
    /// a stream of air: pulls along the ground, carries up in a circle, carries up everywhere above it
    pub const PULLS: u32 = 0x8_0000;
    pub const LIFTS_IN_CIRCLE: u32 = 0x10_0000;
    pub const LIFTS: u32 = 0x80_0000;
    /// its parts move, and he stands on the first of them
    pub const PARTS_CARRY: u32 = 0x8000_0000;

    /// Bits of `Object::traits_2`: he stands on the part that holds; its top is slippery.
    pub const GRIP_CARRIES: u32 = 0x40_0000;
    pub const SLIPPERY: u32 = 0x80_0000;
}

/// An enemy or another thing that acts: only these have moves that can be asked for.
const ACTOR: i16 = 0xe;

/// Numbers of his own that stay from step to step.
mod own {
    /// his state at the beginning of the step
    pub const STATE_BEFORE: u32 = 0x4b_3c24;
    /// steps in which he cannot be hurt again
    pub const SAFE_TIME: u32 = 0x4b_3160;
    /// where the camera looks, as a direction; held while he is in the air
    pub const AHEAD: u32 = 0x4b_39fe;
    /// how far he still has to turn; -1 = not at all
    pub const TURN_LEFT: u32 = 0x4b_3c20;
    /// the thing he can take
    pub const IN_REACH: u32 = 0x4b_3c00;
    /// where he was when he last stood on good ground
    pub const LAST_PLACE: u32 = 0x4b_3780;
}

/// What the pieces of a step hand on to each other.
pub struct Step {
    bugs: Object,
    state: State,
    now: Move,
    /// the first trigger of the move, 0 = none
    trigger: u32,
    /// the way he wants by himself: up, and ahead
    wish: Short,
    /// the way he is going to take, in the level's directions, and what it was before walls and things
    way: Point,
    way_before: Point,
    /// how he stood when the way was worked out
    turn: Turn,
    /// All questions about the floor of a step fill the same answer. Without a floor its height and ceiling are those of the question before,
    /// and 0 at the beginning of the step, because the original clears its work space there.
    ground: Ground,
    /// what is in his way
    met: Option<Object>,
}

pub fn step(w: &mut World, bugs: Object) {
    begin(w.m, bugs);
    if bugs.parts_address(w.m) == 0 {
        moves::set_up(w.m, bugs);
    }
    let mut s = moves::choose(w.m, bugs);
    if s.now.how(w.m) & Move::LEFT_ALONE == 0 {
        act(w, &mut s);
    } else {
        // Somebody else moves him, a scene for example. He only notes where he is.
        let at = place_of_part(w.m, Block::of(bugs).0);
        bugs.set_at(w.m, at);
    }
    ending::finish(w, &mut s);
}

/// Everything he does with his place in the level.
fn act(w: &mut World, s: &mut Step) {
    find_way(w.m, s);
    jumping::take_off(w.m, s);
    jumping::go_on(w.m, s.bugs);
    hitting::act(w.m, s);
    ropes::catch(w.m, s);
    s.way_before = s.way;
    carrier::go_along(w.m, s);
    carrier::keep_held_thing_out_of_walls(w.m, s);
    go(w.m, s);
    ropes::hang(w.m, s);
    meeting::meet(w.m, s);
    air::lift(w.m, s);
    air::pull(w.m, s);
    placing::place(w.m, s);
    placing::stay_on(w.m, s);
    taking::look_ahead(w.m, s);
    triggers::run(w, s);
    taking::take(w.m, s);
    if s.now.does(w.m) & Move::FALLS_SLOWLY != 0 {
        s.bugs.change_state(w.m, mark::IN_THE_AIR, mark::FALLS_SLOWLY);
    } else {
        s.bugs.change_state(w.m, mark::FALLS_SLOWLY, 0);
    }
}

/// The way the player, the camera and slippery ground give him.
fn find_way(m: &mut Mem, s: &mut Step) {
    let bugs = s.bugs;
    if !is_led(m, bugs) {
        steering::steer(m, s);
    }
    steering::face_camera(m, s);
    if !bugs.is(m, mark::STANDS) {
        set_lean(m, bugs, 0);
    }
    jumping::cut_short(m, s);
    steering::climb(m, s);
    ropes::climb(m, s);

    let body = Body(bugs.0);
    s.turn = Turn::z_y_x(bugs.angles(m));
    s.way = s.turn.long(s.wish).plus(body.push(m).point());
    body.set_push(m, Short::default());
    if !is_led(m, bugs) {
        slopes::feel(m, s);
    }
    slopes::slide(m, s);
}

/// In a scene he does not listen to the pad, unless the scene allows it, and nothing pulls him any more.
fn begin(m: &mut Mem, bugs: Object) {
    const SCENE: u32 = 0x100;
    const SCENE_WITH_BUTTONS: u32 = 0x200;
    const PRESSED: u32 = 0x1_000a;
    const START: u16 = 0x800;
    let before = bugs.state(m);
    m.set_u32(own::STATE_BEFORE, before);
    bugs.change_state(m, mark::AT_BLOCK | mark::AT_THING | mark::PUSHES, 0);

    let camera = m.u32(fixed::CAMERA_FLAGS);
    if !is_demo(m) && (camera & SCENE != 0 || bugs.is(m, mark::WATCHED)) {
        slopes::stop(m);
        if camera & SCENE_WITH_BUTTONS == 0 {
            let pad = game(m) + PRESSED;
            let pressed = m.u16(pad) & START;
            m.set_u16(pad, pressed);
        }
    }
    if is_not_shown(m) {
        const ACTIVE: u32 = 2;
        let (status, state_2) = (bugs.status(m) & !ACTIVE, bugs.state_2(m) | mark_2::NOT_ACTIVE);
        bugs.set_status(m, status);
        bugs.set_state_2(m, state_2);
        bugs.change_state(m, 0, mark::WATCHED);
    }
}

/// Cuts the way at walls, one direction after the other, and lets him rise, fall or stand.
fn go(m: &mut Mem, s: &mut Step) {
    let Point { x, z, .. } = s.way;
    let wish = x.wrapping_add(z);
    (s.way.x, s.way.z) = walk_by_sides(m, s, x, z);
    if !s.bugs.is(m, mark::WATCHED | mark::DYING) || is_demo(m) || is_not_shown(m) {
        moving::step(m, s.bugs, &mut s.way, &mut s.ground);
    }
    if wish != s.way.x.wrapping_add(s.way.z) {
        s.bugs.change_state(m, 0, mark::HIT_A_WALL);
    }
}

/// How far he can go along x, and how far along z, each from where he stands. Of x only the low half is kept.
fn walk_by_sides(m: &Mem, s: &mut Step, x: i32, z: i32) -> (i32, i32) {
    let at = s.bugs.at(m);
    let x = walk_from(m, s, at, Point::new(x, 0, 0)).x as i16 as i32;
    (x, walk_from(m, s, at, Point::new(0, 0, z)).z)
}

/// The part of a way that can be gone, asked from the room he is in.
fn walk_from(m: &Mem, s: &mut Step, mut from: Point, mut way: Point) -> Point {
    s.ground.room = s.bugs.room(m);
    walk(m, &mut from, &mut way, &mut s.ground);
    way
}

/// The pad comes from the level's data. Then he moves in scenes, too.
fn is_demo(m: &Mem) -> bool {
    const DEMO: u32 = 0x1_004f;
    m.u8(game(m) + DEMO) != 0
}

/// Somebody else leads him, and the player cannot.
fn is_led(m: &Mem, bugs: Object) -> bool {
    bugs.is(m, mark::WATCHED) && !is_demo(m)
}

/// The scene leaves him out of the picture.
fn is_not_shown(m: &Mem) -> bool {
    const DRAWING: u32 = 0x4b_3748;
    const WITHOUT_BUGS: u8 = 2;
    m.u8(DRAWING) & WITHOUT_BUGS != 0
}

fn some(address: u32) -> Option<Object> {
    (address != 0).then_some(Object(address))
}

fn carrier_of(m: &Mem, o: Object) -> Option<Object> {
    some(o.carried_by_address(m))
}

fn held_by(m: &Mem, o: Object) -> Option<Object> {
    some(o.carries_address(m))
}

/// The move another thing makes. None: it has none.
fn move_of(m: &Mem, o: Object) -> Option<Move> {
    Some(Move(o.sequence_address(m))).filter(|v| v.0 != 0)
}

fn set_direction(m: &mut Mem, o: Object, y: i16) {
    let angles = o.angles(m);
    o.set_angles(m, Short { y, ..angles });
}

/// How far he leans to the side.
fn set_lean(m: &mut Mem, o: Object, z: i16) {
    let angles = o.angles(m);
    o.set_angles(m, Short { z, ..angles });
}

/// Works out the placement of a thing from the shape it has now.
fn settle(m: &mut Mem, o: Object) {
    place_block(m, Block::of(o).0);
}

/// A thing stands by itself again, not on or in another one.
fn use_own_shape(m: &mut Mem, o: Object) {
    o.set_shape_parent(m, 0);
    o.set_shape_address(m, o.0 + shape::OWN);
}

/// He is not on his carrier any more. Which state that leaves him in is the caller's matter.
fn leave_carrier(m: &mut Mem, bugs: Object) {
    use_own_shape(m, bugs);
    if let Some(carrier) = carrier_of(m, bugs) {
        carrier.set_carries_address(m, 0);
    }
    bugs.set_carried_by_address(m, 0);
}

/// Turns a direction by a placement and all it hangs on.
fn turned_with(m: &Mem, block: Block, mut direction: Short) -> Short {
    let mut next = block;
    while next.0 != 0 {
        direction = turn(m, next.placement_address()).short(direction);
        next = Block(next.hangs_on(m));
    }
    direction
}

/// The strong motor of the pad, for five steps.
fn rumble(m: &mut Mem) {
    for (at, value) in [(0x4b_3242, 5), (0x4b_3243, 0x50), (0x4b_3246, 0)] {
        m.set_u8(at, value);
    }
}

#[cfg(test)]
mod tests {
    use super::super::script::tests::{memory, BLOCK, BUGS, THING};
    use super::*;

    #[test]
    fn a_scene_takes_the_buttons_away() {
        for (camera, demo, pressed) in [(0, 0, 0x848), (0x100, 0, 0x800), (0x300, 0, 0x848), (0x100, 1, 0x848)] {
            let mut m = memory();
            m.set_u16(BLOCK + 0x1_000a, 0x848);
            m.set_u8(BLOCK + 0x1_004f, demo);
            m.set_u32(fixed::CAMERA_FLAGS, camera);
            BUGS.set_state(&mut m, mark::STANDS | mark::PUSHES);
            begin(&mut m, BUGS);
            assert_eq!((m.u16(BLOCK + 0x1_000a), BUGS.state(&m)), (pressed, mark::STANDS), "{camera:#x} {demo}");
        }
    }

    #[test]
    fn who_leaves_his_carrier_stands_by_himself() {
        let mut m = memory();
        BUGS.set_carried_by_address(&mut m, THING.0);
        BUGS.set_shape_parent(&mut m, Block::of(THING).0);
        BUGS.set_shape_address(&mut m, BUGS.0 + shape::RIDING);
        THING.set_carries_address(&mut m, BUGS.0);
        leave_carrier(&mut m, BUGS);
        assert_eq!((carrier_of(&m, BUGS), held_by(&m, THING)), (None, None));
        assert_eq!((BUGS.shape_parent(&m), BUGS.shape_address(&m)), (0, BUGS.0 + shape::OWN));
    }
}
