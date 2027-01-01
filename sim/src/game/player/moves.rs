//! His states and moves: which one it is in this step.
use super::super::floor::Ground;
use super::super::maths::{Point, Short, Turn, ONE};
use super::super::object::{set_point, view, Object};
use super::super::sequence::find;
use super::super::camera;
use super::{kind_of, leave_carrier, mark, mark_2, own, rumble, set_direction, slopes, Body, Step};
use crate::mem::Mem;

view! {
    /// Up to five moves, one after the other. The original stops with an error if he is sent to a state the level does not have; here such a
    /// record reads as zeros. (Some triggers of the levels name one, for things that cannot happen there.)
    State {
        number, set_number: u16 at 0x04;
        first_move, set_first_move: u16 at 0x06;
    }
}

impl State {
    /// What every level has, and what he begins with where there is one.
    pub const USUAL: u16 = 1;
    pub const APPEARS: u16 = 2;
    const MOVES: u16 = 5;
    /// stands behind the last move if there are fewer
    const END: u16 = 0xfff0;

    pub fn numbered(m: &Mem, bugs: Object, number: u16) -> State {
        State(find(m, bugs.states_address(m), number))
    }

    /// None: the state is over.
    fn nth_move(self, m: &Mem, n: u16) -> Option<u16> {
        let number = m.u16(self.0 + 6 + 2 * n as u32);
        (number != State::END && n < State::MOVES).then_some(number)
    }
}

view! {
    /// One move: an animation and what he does or can do while it runs. The moves of other things have the same fields in the same places.
    Move {
        number, set_number: u16 at 0x04;
        animation, set_animation: i16 at 0x06;
        /// see `animation::flag`
        how_to_play, set_how_to_play: i16 at 0x08;
        /// number of its triggers, 0 = none
        triggers, set_triggers: u16 at 0x0a;
        does, set_does: u32 at 0x0c;
        how, set_how: u32 at 0x10;
        speed, set_speed: i16 at 0x14;
        /// how high it jumps; what it takes away from others
        height, set_height: i16 at 0x16;
        damage, set_damage: u16 at 0x16;
        /// how fast it goes through the jump
        jump_speed, set_jump_speed: i16 at 0x18;
    }
}

/// Bits of `Move::does`.
impl Move {
    pub const STEERED: u32 = 0x2;
    pub const JUMPS: u32 = 0x10;
    /// takes what is in reach
    pub const TAKES: u32 = 0x20;
    pub const THROWS: u32 = 0x40;
    /// ends as soon as he has ground under his feet
    pub const ENDS_ON_GROUND: u32 = 0x80;
    /// catches a rope
    pub const CATCHES: u32 = 0x100;
    /// hangs on a rope; with one of the others the stick moves him up or down on it
    pub const HANGS: u32 = 0x200;
    pub const CLIMBS_UP: u32 = 0x400;
    pub const CLIMBS_DOWN: u32 = 0x800;
    pub const FALLS_SLOWLY: u32 = 0x2000;
    /// of another thing: this move of it can be hit
    pub const CAN_BE_HIT: u32 = 0x4000;
    /// The stick counts from the level's directions, not from the camera's, and he does not turn into them. No level uses it.
    pub const BY_LEVEL: u32 = 0x8000;
    /// hits with the hand / with himself (no level uses that one)
    pub const HITS: u32 = 0x1_0000;
    pub const HITS_WITH_BODY: u32 = 0x80_0000;
    /// goes ahead by itself
    pub const GOES_AHEAD: u32 = 0x10_0000;
    pub const PUSHES: u32 = 0x400_0000;
}

/// Bits of `Move::how`.
impl Move {
    pub const FACES_CAMERA: u32 = 0x10;
    /// when it begins he is not in the air any more, whatever he was before
    pub const ENDS_FLIGHT: u32 = 0x800;
    pub const FIRST_WAY: u32 = 0x1000;
    /// under the ground, for example. His box is then the one of what he holds, if he holds something
    pub const SECOND_WAY: u32 = 0x2000;
    pub const PUTS_DOWN: u32 = 0x4_0000;
    /// one move for a stick that is pushed a little and the next for one pushed far
    pub const WALKS_OR_RUNS: u32 = 0x400_0000;
    /// the animation goes as fast as the stick is pushed
    pub const PACE_BY_STICK: u32 = 0x800_0000;
    /// the jump keeps its height even if the button is let go
    pub const WHOLE_JUMP: u32 = 0x4000_0000;
    pub const LEFT_ALONE: u32 = 0x8000_0000;
    /// Of another thing: who lands on it hurts it, who lands on it or jumps from it is thrown up.
    pub const HURT_FROM_ABOVE: u32 = 0x8000;
    pub const THROWS_UP: u32 = 0x1000_0000;

    fn numbered(m: &Mem, bugs: Object, number: u16) -> Move {
        Move(find(m, bugs.moves_address(m), number))
    }

    /// The first of its triggers; they stand one behind the other.
    pub fn first_trigger(self, m: &Mem, bugs: Object) -> u32 {
        find(m, bugs.triggers_address(m), self.triggers(m))
    }
}

/// The original notes here which animation ran before; nothing ever asks for it.
const ANIMATION_BEFORE: u32 = 0x4b_3444;

/// His first step in a level.
pub fn set_up(m: &mut Mem, bugs: Object) {
    const CAMERA_WAITS: u32 = 0x4b_3dac;
    /// how fast a turning wheel goes
    const WHEEL: u32 = 0x4b_3b8c;
    /// Only the original's function for Bugs sets these, always to 0, and nobody asks for them.
    const UNUSED: [u32; 5] = [0x4b_3c28, 0x4b_3bb0, 0x4b_3bb4, 0x4b_3bb8, 0x4b_3b94];
    const UNUSED_SHORT: [u32; 3] = [0x4b_3b98, 0x4b_3b9a, 0x4b_3b9c];
    let angles = bugs.angles(m);
    bugs.set_angles(m, Short::new(0, angles.y, 0));
    for at in UNUSED.into_iter().chain([own::SAFE_TIME, own::IN_REACH, WHEEL]) {
        m.set_u32(at, 0);
    }
    for at in UNUSED_SHORT.into_iter().chain([CAMERA_WAITS]) {
        m.set_u16(at, 0);
    }
    let mut state = State::numbered(m, bugs, State::APPEARS);
    if state.0 == 0 {
        state = State::numbered(m, bugs, State::USUAL);
    }
    let number = state.number(m);
    enter(m, bugs, number, state);
    super::air::stop(m);
    slopes::stop(m);
    Body(bugs.0).set_ride_scale(m, Point::new(ONE as i32, ONE as i32, ONE as i32));
    let at = bugs.at(m);
    set_point(m, own::LAST_PLACE, at);
    m.set_i16(own::TURN_LEFT, -1);
    bugs.set_state(m, 0);
    camera::start(m);
    bugs.set_state_2(m, 0);
    bugs.set_state(m, 0);
}

/// Takes a state from its first move. Gives the move and its first trigger.
fn enter(m: &mut Mem, bugs: Object, number: u16, state: State) -> (Move, u32) {
    let now = Move::numbered(m, bugs, state.first_move(m));
    let trigger = now.first_trigger(m, bugs);
    bugs.set_asked(m, number);
    bugs.set_asked_step(m, 0);
    bugs.set_state_record(m, state.0);
    bugs.set_sequence_address(m, now.0);
    bugs.set_trigger_record(m, trigger);
    (now, trigger)
}

/// The same for a state that comes after another one: its animation begins anew.
pub fn change(m: &mut Mem, s: &mut Step, number: u16) {
    let before = s.bugs.animation(m) as u16;
    m.set_u16(ANIMATION_BEFORE, before);
    s.state = State::numbered(m, s.bugs, number);
    (s.now, s.trigger) = enter(m, s.bugs, number, s.state);
    s.bugs.set_animation(m, 0);
}

/// The move of this step. Behind the last one of its state he goes back to the usual state.
pub fn choose(m: &mut Mem, bugs: Object) -> Step {
    let state = State::numbered(m, bugs, bugs.asked(m));
    let mut s = Step {
        bugs,
        state,
        now: Move(0),
        trigger: 0,
        wish: Short::default(),
        way: Point::default(),
        way_before: Point::default(),
        turn: Turn::NONE,
        ground: Ground::in_room(0),
        met: None,
    };
    bugs.set_state_record(m, state.0);
    if let Some(number) = state.nth_move(m, bugs.asked_step(m)) {
        s.now = Move::numbered(m, bugs, number);
        s.trigger = s.now.first_trigger(m, bugs);
        bugs.set_sequence_address(m, s.now.0);
    } else {
        bugs.change_state(m, mark::HIT | mark::HURT, 0);
        change(m, &mut s, State::USUAL);
        let on_rope = super::carrier_of(m, bugs).is_some_and(|c| c.traits(m) & kind_of::ROPE != 0);
        if on_rope && bugs.is(m, mark::STANDS) {
            let direction = Body(bugs.0).ride_direction(m);
            leave_carrier(m, bugs);
            set_direction(m, bugs, direction);
            bugs.change_state(m, mark::FLOATS, 0);
        }
    }
    mark_ways_of_going(m, bugs, s.now);
    s
}

/// Scripts ask for the two special ways of going. In the second one the pad rumbles as long as he moves.
fn mark_ways_of_going(m: &mut Mem, bugs: Object, now: Move) {
    let how = now.how(m);
    let mut marks = bugs.state_2(m) & !(mark_2::FIRST_WAY | mark_2::SECOND_WAY);
    if how & Move::FIRST_WAY != 0 {
        marks |= mark_2::FIRST_WAY;
    }
    if how & Move::SECOND_WAY != 0 {
        marks |= mark_2::SECOND_WAY;
    }
    bugs.set_state_2(m, marks);
    if how & Move::SECOND_WAY != 0 && Body(Object::player(m).0).has_moved(m) != 0 {
        rumble(m);
    }
}
