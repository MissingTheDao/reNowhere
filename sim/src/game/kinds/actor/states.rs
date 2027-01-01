//! Which state an actor is in and which move it makes: at the beginning, when something hits it, when a trigger leads on, and when an
//! animation has ended.
use super::super::super::animation::{self, answer, flag};
use super::super::super::object::{state, view, Object};
use super::super::super::sequence::find;
use super::super::super::{named_difference, World};
use super::{does, how, kept, mark, playing, work_space, Actor, ANY_HIT, HIT, RIDES};
use crate::mem::Mem;

view! {
    /// One of a thing's moves.
    Move {
        animation, set_animation: u16 at 0x06;
        /// how the animation begins, see `animation::flag`
        begins, set_begins: u16 at 0x08;
        /// the number its triggers have, 0 = none, and where in the thing's list the first one is
        triggers, set_triggers: u16 at 0x0a;
        first_trigger, set_first_trigger: u16 at 0x1e;
        /// see the modules with these names
        does, set_does: u32 at 0x0c;
        how, set_how: u32 at 0x10;
        /// units in a step
        speed, set_speed: i16 at 0x14;
        /// how much its hit takes; or the number of the thing it is about
        target, set_target: i16 at 0x16;
        /// a jump: how far its angle goes in a step, and how high it is. Going up or down: how far in a step
        pace, set_pace: i16 at 0x18;
        height, set_height: i16 at 0x1a;
        /// what Bugs does when it has hurt him, 0 = nothing
        makes_bugs, set_makes_bugs: u16 at 0x1c;
    }
}

/// One of a thing's states: its number and its moves.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct State(pub u32);

impl State {
    const FIRST: u16 = 1;
    /// for the step in which the thing appears
    const APPEARS: u16 = 2;
    const HURT: u16 = 3;
    const DIES: u16 = 4;
    const MOVES: u16 = 5;
    const NO_MOVE: u16 = 0xfff0;

    fn numbered(m: &Mem, o: Object, number: u16) -> Option<State> {
        let record = find(m, o.states_address(m), number);
        (record != 0).then_some(State(record))
    }

    /// Every thing that comes to life has a state 1. Without one the original ends with a wrong address; here the state is empty.
    fn first(m: &Mem, o: Object) -> State {
        State::numbered(m, o, State::FIRST).unwrap_or(State(0))
    }

    /// Where a move lies, as the loader has worked it out: the distance from the first one of the thing.
    fn distance(self, m: &Mem, index: u16) -> u16 {
        const LIST: u32 = 6;
        m.u16(self.0 + LIST + 2 * index as u32)
    }

    fn nth_move(self, m: &Mem, o: Object, index: u16) -> Option<Move> {
        if index >= State::MOVES {
            return None;
        }
        let distance = self.distance(m, index);
        (distance != State::NO_MOVE).then(|| Move::at(m, o, distance))
    }
}

impl Move {
    /// The animation goes on if the move before has shown the same one.
    const KEEPS_ANIMATION: u16 = 0x40;

    fn at(m: &Mem, o: Object, distance: u16) -> Move {
        Move(o.moves_address(m).wrapping_add(distance as u32))
    }

    /// The move that was made until now, none at the very beginning.
    fn last(m: &Mem, o: Object) -> Option<Move> {
        let a = o.sequence_address(m);
        (a != 0).then_some(Move(a))
    }

    fn goes_on_after(self, m: &Mem, last: Option<Move>) -> bool {
        self.begins(m) & Move::KEEPS_ANIMATION != 0 && self.animation(m) == last.map_or(0, |l| l.animation(m))
    }
}

/// Begins a state with its first move. The animation is left to the caller.
fn enter(m: &mut Mem, o: Object, state: State) -> Move {
    let first = Move::at(m, o, state.distance(m, 0));
    o.set_state_record(m, state.0);
    o.set_sequence_address(m, first.0);
    Actor(o.0).set_index(m, 0);
    first
}

pub(super) fn first(m: &mut Mem, o: Object) {
    let state = State::numbered(m, o, State::APPEARS).unwrap_or_else(|| State::first(m, o));
    let now = enter(m, o, state);
    leave_move(m, now);
}

/// The state and the move of this step. None: it dies and has no state for that, so it is gone.
pub(super) fn current(m: &mut Mem, o: Object) -> Option<(State, Move)> {
    if feels_hit(m, o) {
        return react_to_hit(m, o);
    }
    let state = State(o.state_record(m));
    if state.nth_move(m, o, Actor(o.0).index(m)).is_some() {
        return Some((state, Move(o.sequence_address(m))));
    }
    // After the last move of a state comes the first state.
    let last = Move::last(m, o);
    let state = State::first(m, o);
    let now = enter(m, o, state);
    if !now.goes_on_after(m, last) {
        playing(o).set_id(m, 0);
    }
    o.change_state(m, ANY_HIT, 0);
    Some((state, now))
}

/// Something has hit it, and its move is one in which that counts.
fn feels_hit(m: &Mem, o: Object) -> bool {
    if !o.is(m, ANY_HIT) {
        return false;
    }
    let now = Move(o.sequence_address(m));
    let is_hard = o.is(m, mark::HIT_HARD);
    now.does(m) & does::FEELS_HARD_HIT != 0 && is_hard
        || now.how(m) & how::FEELS_BUGS != 0 && is_hard && o.is(m, mark::HIT_BY_BUGS)
        || now.how(m) & how::FEELS_HIT != 0 && o.is(m, HIT)
}

/// It gets weaker, and is hurt or dies.
fn react_to_hit(m: &mut Mem, o: Object) -> Option<(State, Move)> {
    let left = o.value(m).wrapping_sub(o.damage(m) as i16);
    o.set_value(m, left);
    o.set_damage(m, 0);
    let dies = o.traits(m) & kept::LASTS == 0 && left <= 0;
    let last = Move::last(m, o);
    let number = if dies { State::DIES } else { State::HURT };
    let Some(state) = State::numbered(m, o, number) else {
        if dies {
            return None;
        }
        return Some(borrow_move(m, o));
    };
    let now = enter(m, o, state);
    if !now.goes_on_after(m, last) {
        let p = playing(o);
        p.set_id(m, 0);
        p.set_ticks(m, 0xff);
        p.set_picture(m, 0xffff);
    }
    o.change_state(m, state::JUMPS | mark::COMES_DOWN, 0);
    let carried = Object(o.carries_address(m));
    if carried.0 != 0 {
        carried.change_state(m, 0, mark::LET_GO);
    }
    Some((state, now))
}

/// Where an actor leaves the move it has made, in the space that functions of the original pass on to each other.
const LEFT_MOVE: u32 = 0xac;

pub(super) fn leave_move(m: &mut Mem, now: Move) {
    let place = work_space(m) + LEFT_MOVE;
    m.set_u32(place, now.0);
}

/// A fault of the original: a thing that is hurt and has no state for that makes the move of the actor that had its turn before, with its own
/// triggers, and is in no state at all. That lasts until a trigger leads on or the mark of the hit goes. If something that is no actor had its
/// turn in between, or a picture was drawn, the original finds other numbers there and mostly ends; here it is still the last actor's move.
fn borrow_move(m: &Mem, o: Object) -> (State, Move) {
    match m.u32(work_space(m) + LEFT_MOVE) {
        0 => {
            named_difference("an actor is hurt, has no state for it and there was no actor before: its own move goes on");
            (State(o.state_record(m)), Move(o.sequence_address(m)))
        }
        left => (State(0), Move(left)),
    }
}

/// A trigger leads to another state: `distance` says where in the thing's list it lies.
pub(super) fn change(m: &mut Mem, o: Object, distance: u16, last: Move) -> (State, Move) {
    let state = State(o.states_address(m).wrapping_add(distance as u32));
    let now = enter(m, o, state);
    if !now.goes_on_after(m, Some(last)) {
        playing(o).set_id(m, 0);
    }
    o.change_state(m, ANY_HIT | state::JUMPS | mark::COMES_DOWN | state::FALLS, 0);
    Actor(o.0).set_count(m, 0);
    (state, now)
}

/// Goes on with the animation of the move, or begins it. When it has ended, or when the thing stands and that ends the move, the next one
/// begins, for the next step. False: the thing is gone with this move.
pub(super) fn animate(w: &mut World, o: Object, state: State, now: &mut Move) -> bool {
    const BEHIND_OWN_NUMBERS: u32 = 0x128;
    /// 0x80000: no blows; 0x1000: let go of
    const OF_ANIMATION: u32 = ANY_HIT | mark::NO_BLOWS | mark::LET_GO;
    let p = playing(o);
    let animation = now.animation(w.m) as u32;
    let runs = p.id(w.m) == animation;
    let (id, asked) = if runs { (0, 0) } else { (animation, now.begins(w.m) as u32) };
    let work = work_space(w.m) + BEHIND_OWN_NUMBERS;
    let answered = animation::play(w, o, p, id, asked, work);

    let m = &mut *w.m;
    let is_gone = now.does(m) & does::GONE_AT_END != 0;
    if p.flags(m) & flag::ENDED != 0 {
        o.change_state(m, OF_ANIMATION, 0);
    }
    if answered == answer::ENDED {
        o.change_state(m, OF_ANIMATION, 0);
        p.set_id(m, 0);
        if is_gone {
            return false;
        }
    } else if runs && now.does(m) & does::ENDS_ON_GROUND != 0 && o.is(m, state::STANDS | RIDES) {
        o.change_state(m, ANY_HIT, 0);
        if is_gone {
            return false;
        }
        o.change_state(m, mark::LET_GO, 0);
    } else {
        return true;
    }
    if let Some(next) = next_move(m, o, state) {
        *now = next;
    }
    true
}

/// Behind the last move of a state there is none, and the next step begins the first state.
fn next_move(m: &mut Mem, o: Object, state: State) -> Option<Move> {
    let actor = Actor(o.0);
    let index = actor.index(m).wrapping_add(1);
    actor.set_index(m, index);
    let next = state.nth_move(m, o, index)?;
    o.set_sequence_address(m, next.0);
    let p = playing(o);
    p.set_id(m, 0);
    p.set_picture(m, 0);
    p.set_ticks(m, 0);
    Some(next)
}

#[cfg(test)]
mod tests {
    use super::super::super::super::script::tests::{memory, SCRIPT, THING};
    use super::*;

    const STATES: u32 = SCRIPT.0 + 0x100;
    const MOVES: u32 = SCRIPT.0 + 0x200;
    const WORK_SPACE: u32 = 0x4e_fac0;

    /// The states `numbers`, each with one move of its own; every move feels a hard hit.
    fn thing(numbers: &[u16]) -> Mem {
        let mut m = memory();
        m.add(WORK_SPACE & !0xfff, vec![0; 0x1000]);
        THING.set_states_address(&mut m, STATES);
        THING.set_moves_address(&mut m, MOVES);
        for (i, number) in numbers.iter().enumerate() {
            let (i, s) = (i as u32, STATES + 0x10 * i as u32);
            m.set_u32(s, if i as usize + 1 < numbers.len() { s + 0x10 } else { 0 });
            m.set_u16(s + 4, *number);
            for k in 0..5 {
                m.set_u16(s + 6 + 2 * k, if k == 0 { 0x20 * i as u16 } else { State::NO_MOVE });
            }
            Move(MOVES + 0x20 * i).set_does(&mut m, does::FEELS_HARD_HIT);
        }
        first(&mut m, THING);
        m
    }

    #[test]
    fn a_hit_hurts_or_kills() {
        for (damage, lasts, state) in [(1, false, Some(1)), (2, false, Some(2)), (2, true, Some(1))] {
            let mut m = thing(&[1, 3, 4]);
            THING.set_value(&mut m, 2);
            THING.set_damage(&mut m, damage);
            THING.set_traits(&mut m, if lasts { kept::LASTS } else { 0 });
            THING.set_state(&mut m, mark::HIT_HARD);
            assert_eq!(current(&mut m, THING).map(|(s, _)| s), state.map(|i| State(STATES + 0x10 * i)));
        }
    }

    #[test]
    fn without_the_state_it_is_gone_or_goes_on() {
        let mut m = thing(&[1]);
        THING.set_value(&mut m, 5);
        THING.set_damage(&mut m, 1);
        THING.set_state(&mut m, mark::HIT_HARD);
        assert_eq!(current(&mut m, THING), Some((State(STATES), Move(MOVES))));
        m.set_u32(WORK_SPACE, SCRIPT.0 + 0x800);
        leave_move(&mut m, Move(MOVES + 0x20));
        assert_eq!(current(&mut m, THING), Some((State(0), Move(MOVES + 0x20))));
        THING.set_damage(&mut m, 9);
        assert_eq!(current(&mut m, THING), None);
    }

    #[test]
    fn a_soft_hit_does_not_count_here() {
        let mut m = thing(&[1, 3]);
        THING.set_value(&mut m, 5);
        THING.set_damage(&mut m, 1);
        THING.set_state(&mut m, HIT);
        assert_eq!(current(&mut m, THING), Some((State(STATES), Move(MOVES))));
        assert_eq!(THING.value(&m), 5);
    }
}
