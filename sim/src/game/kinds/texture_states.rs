//! A texture of the level that changes by rules: a face with a dozen looks, a screen, a sign. The thing itself is not seen. It has states as an
//! enemy has them: a state shows up to five animations one after the other, and triggers lead from one state to another, mostly because a
//! variable says so.
use super::super::animation::{answer, flag};
use super::super::flat_animation;
use super::super::object::{view, Object};
use super::super::sequence::{find, make_player};
use super::super::{sounds, World};
use super::trigger::{does, is_lucky, thing_with, Trigger};
use super::{go, playing, set_up};
use crate::mem::Mem;

view! {
    /// What such a thing keeps besides its state and its move.
    Progress {
        /// which of the state's moves it is at
        index, set_index: u16 at 0x17c;
    }
}

/// One of a thing's states: its number and its moves.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct State(u32);

impl State {
    const FIRST: u16 = 1;
    /// for the step in which the thing appears
    const APPEARS: u16 = 2;
    const MOVES: u16 = 5;
    const NO_MOVE: u16 = 0xfff0;

    fn with(m: &Mem, o: Object, number: u16) -> Option<State> {
        let record = find(m, o.states_address(m), number);
        (record != 0).then_some(State(record))
    }

    /// The loader has turned the numbers of the moves into distances in the thing's list.
    fn one_move(self, m: &Mem, o: Object, index: u16) -> Option<Move> {
        const LIST: u32 = 6;
        if index >= State::MOVES {
            return None;
        }
        let distance = m.u16(self.0 + LIST + 2 * index as u32);
        (distance != State::NO_MOVE).then(|| Move(o.moves_address(m).wrapping_add(distance as u32)))
    }
}

view! {
    /// One of a thing's moves: an animation and the triggers that count meanwhile.
    Move {
        animation, set_animation: u16 at 0x06;
        /// how the animation begins, see `animation::flag`
        begins, set_begins: u16 at 0x08;
        /// the number its triggers have, 0 = none, and where in the thing's list the first one is
        triggers, set_triggers: u16 at 0x0a;
        does, set_does: u32 at 0x0c;
        first_trigger, set_first_trigger: u16 at 0x1e;
    }
}

/// Bit of `Move::does`: the thing goes when the animation has ended.
const GOES_AT_END: u32 = 4;

/// More bits of `Trigger::does`.
mod when {
    /// only at the end of the picture the argument names / of the last picture
    pub const AT_PICTURE: u32 = 0x40;
    pub const AT_LAST_PICTURE: u32 = 0x4;
    /// something happens, but the state stays
    pub const STATE_STAYS: u32 = 0x10;
}

/// What the triggers have led to.
enum Outcome {
    Nothing,
    NewState(State),
    Goes,
}

pub fn step(w: &mut World, o: Object) {
    if o.parts_address(w.m) == 0 {
        begin(w.m, o);
    }
    let (mut state, mut now) = current(w.m, o);
    match ask_triggers(w, o, now) {
        Outcome::Nothing => {}
        Outcome::Goes => return go(w.m, o),
        Outcome::NewState(new) => {
            state = new;
            now = enter(w.m, o, new);
            playing(o).set_id(w.m, 0);
        }
    }
    if show(w, o, now) == answer::ENDED {
        next_move(w.m, o, state, now);
    }
}

fn begin(m: &mut Mem, o: Object) {
    /// Bits of `Object::traits`: a picture that turns to the camera; a texture that changes. It is the second, whatever the level says.
    const FACES_THE_CAMERA: u32 = 0x20_0000;
    const CHANGES_A_TEXTURE: u32 = 0x20;
    let traits = o.traits(m) & !FACES_THE_CAMERA | CHANGES_A_TEXTURE;
    o.set_traits(m, traits);
    set_up(m, o);
    let state = State::with(m, o, State::APPEARS).unwrap_or_else(|| first_state(m, o));
    enter(m, o, state);
}

fn first_state(m: &Mem, o: Object) -> State {
    State::with(m, o, State::FIRST).expect("a thing without a first state")
}

/// Begins a state with its first move.
fn enter(m: &mut Mem, o: Object, state: State) -> Move {
    let first = state.one_move(m, o, 0).expect("a state without a move");
    o.set_state_record(m, state.0);
    o.set_sequence_address(m, first.0);
    Progress(o.0).set_index(m, 0);
    first
}

/// The state and the move it is in. After the last move the first state begins.
fn current(m: &mut Mem, o: Object) -> (State, Move) {
    let state = State(o.state_record(m));
    if state.one_move(m, o, Progress(o.0).index(m)).is_some() {
        return (state, Move(o.sequence_address(m)));
    }
    let state = first_state(m, o);
    (state, enter(m, o, state))
}

/// The time for this trigger has come, and it is lucky.
fn is_time(m: &mut Mem, o: Object, t: Trigger) -> bool {
    let what = t.does(m);
    let p = playing(o);
    let in_time = if what & when::AT_PICTURE != 0 {
        t.argument(m) == p.picture(m) as u32 && p.ticks(m) == 0
    } else if what & when::AT_LAST_PICTURE != 0 {
        p.flags(m) & flag::LAST_PICTURE != 0 && p.ticks(m) == 0
    } else {
        true
    };
    let most = [t.argument(m), t.argument_2(m)];
    in_time && is_lucky(m, what, most)
}

/// Goes through the triggers of the move. They stand one behind the other in the thing's list and have the same number.
fn ask_triggers(w: &mut World, o: Object, now: Move) -> Outcome {
    let number = now.triggers(w.m);
    if number == 0 {
        return Outcome::Nothing;
    }
    let first = o.triggers_address(w.m).wrapping_add(now.first_trigger(w.m) as u32);
    let mut next = (first != 0).then_some(Trigger(first));
    while let Some(t) = next.filter(|t| t.number(w.m) == number) {
        next = t.next(w.m);
        if !is_time(w.m, o, t) || !t.holds(w, o) {
            continue;
        }
        t.run(w, o);
        let what = t.does(w.m);
        let has = |bit: u32| what & bit != 0;
        if has(does::SOUND_STARTS | does::SOUND_STOPS) {
            sound(w, o, t);
        }
        if has(does::REMOVE_OTHER) {
            if let Some(other) = thing_with(w.m, t.argument_2(w.m)) {
                go(w.m, other);
            }
        }
        if has(does::LEAVE_LEVEL) {
            t.leave_level(w.m);
        }
        if has(does::MAKE_PLAYER) {
            let how = t.argument_2(w.m) as u16;
            make_player(w.m, o, how);
        }
        if has(does::THING_GOES) {
            return Outcome::Goes;
        }
        if has(does::GO_ON) {
            continue;
        }
        if has(when::STATE_STAYS) {
            return Outcome::Nothing;
        }
        return Outcome::NewState(State(o.states_address(w.m).wrapping_add(t.leads_to(w.m) as u32)));
    }
    Outcome::Nothing
}

/// Unlike other kinds a trigger here either starts its sound or stops it, never both.
fn sound(w: &mut World, o: Object, t: Trigger) {
    let number = t.argument(w.m) as i16;
    if t.does(w.m) & does::SOUND_STARTS != 0 {
        sounds::start(w, Some(o), number);
    } else {
        sounds::stop(w, o, number);
    }
}

/// Goes on with the animation of the move, or begins it.
fn show(w: &mut World, o: Object, now: Move) -> i32 {
    let p = playing(o);
    let animation = now.animation(w.m) as u32;
    let (animation, asked) = if p.id(w.m) == animation { (0, 0) } else { (animation, now.begins(w.m) as u32) };
    flat_animation::play(w, o, p, animation, asked)
}

/// The animation has ended: the thing goes, or the state's next move begins. After the last one the next step begins the first state.
fn next_move(m: &mut Mem, o: Object, state: State, now: Move) {
    let p = playing(o);
    p.set_id(m, 0);
    if now.does(m) & GOES_AT_END != 0 {
        return go(m, o);
    }
    let progress = Progress(o.0);
    let index = progress.index(m).wrapping_add(1);
    progress.set_index(m, index);
    if let Some(next) = state.one_move(m, o, index) {
        o.set_sequence_address(m, next.0);
        p.set_picture(m, 0);
        p.set_ticks(m, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::script::tests::{memory, SCRIPT, THING};
    use super::*;

    const STATES: u32 = SCRIPT.0 + 0x100;
    const MOVES: u32 = SCRIPT.0 + 0x200;

    /// The states 1 and 5; the second has two moves, the first one.
    fn thing() -> Mem {
        let mut m = memory();
        THING.set_states_address(&mut m, STATES);
        THING.set_moves_address(&mut m, MOVES);
        m.set_u32(STATES, STATES + 0x10);
        for (state, number, moves) in [(STATES, 1, [0x00, 0xfff0]), (STATES + 0x10, 5, [0x20, 0x40])] {
            m.set_u16(state + 4, number);
            for i in 0..5 {
                m.set_u16(state + 6 + 2 * i, *moves.get(i as usize).unwrap_or(&0xfff0));
            }
        }
        m
    }

    #[test]
    fn moves_follow_each_other_and_then_comes_the_first_state() {
        let mut m = thing();
        let five = State::with(&m, THING, 5).unwrap();
        let first = enter(&mut m, THING, five);
        assert_eq!(first, Move(MOVES + 0x20));
        next_move(&mut m, THING, five, first);
        assert_eq!(current(&mut m, THING), (five, Move(MOVES + 0x40)));
        next_move(&mut m, THING, five, Move(MOVES + 0x40));
        assert_eq!(current(&mut m, THING), (State(STATES), Move(MOVES)));
        assert_eq!(Progress(THING.0).index(&m), 0);
    }

    #[test]
    fn a_thing_can_go_at_the_end_of_a_move() {
        let mut m = thing();
        let first = first_state(&m, THING);
        let now = enter(&mut m, THING, first);
        now.set_does(&mut m, GOES_AT_END);
        next_move(&mut m, THING, first, now);
        assert_eq!((THING.state(&m), Progress(THING.0).index(&m)), (super::super::GOES, 0));
    }
}
