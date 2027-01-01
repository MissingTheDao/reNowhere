//! What Bugs holds in his hand and hits with. It hangs on the hand, so its own place in the level is worked out for the hits, and when nobody
//! holds it any more it is gone.
use super::super::animation::{self, answer, flag};
use super::super::contact::standing_in_mine;
use super::super::maths::{angle_of, Short, ONE};
use super::super::moving::place_of_part;
use super::super::object::{turn, view, Object};
use super::super::pose::Block;
use super::super::sequence::find;
use super::super::World;
use super::{go, playing, set_up, work_space};
use crate::mem::Mem;

view! {
    /// Which of its states it is in, and which of the state's moves it makes.
    Held {
        step, set_step: u16 at 0x17c;
        state, set_state: u16 at 0x17e;
    }
}

/// States every thing of this kind has or can have.
const USUAL: u16 = 1;
const APPEARS: u16 = 2;

view! {
    /// A record of the level's list of states. Its moves are named by their distance from the first one of the thing.
    State {
        next_address, set_next_address: u32 at 0x00;
        first_move, set_first_move: u16 at 0x06;
    }
}

impl State {
    const MOVES: u16 = 5;
    /// Stands behind the last move if there are fewer.
    const END: u16 = 0xfff0;

    fn numbered(m: &Mem, o: Object, number: u16) -> Option<State> {
        Some(State(find(m, o.states_address(m), number))).filter(|state| state.0 != 0)
    }

    /// None: it has no such move.
    fn nth_move(self, m: &Mem, o: Object, step: u16) -> Option<Move> {
        let distance = m.u16(self.0 + 6 + 2 * step as u32);
        (distance != State::END && step < State::MOVES).then(|| Move::at(m, o, distance))
    }
}

view! {
    Move {
        animation, set_animation: u16 at 0x06;
        how, set_how: u16 at 0x08;
        does, set_does: u32 at 0x0c;
        damage, set_damage: u16 at 0x16;
    }
}

impl Move {
    /// Bits of `does`.
    const GOES_AT_END: u32 = 4;
    const HITS: u32 = 0x2_0000;

    fn at(m: &Mem, o: Object, distance: u16) -> Move {
        Move(o.moves_address(m).wrapping_add(distance as u32))
    }
}

pub fn step(w: &mut World, o: Object) {
    if o.parts_address(w.m) == 0 && o.animation_marks(w.m) & flag::PARTS_MISSING == 0 {
        appear(w.m, o);
    }
    let now = choose_move(w.m, o);
    if now.does(w.m) & Move::HITS != 0 {
        hit(w.m, o, now);
    }
    let is_over = animate(w, o, now);
    if is_over {
        return go(w.m, o);
    }
    if o.shape_parent(w.m) != 0 {
        follow_hand(w.m, o);
    }
    if o.carried_by_address(w.m) == 0 {
        go(w.m, o);
    }
}

fn appear(m: &mut Mem, o: Object) {
    set_up(m, o);
    let (number, state) = match State::numbered(m, o, APPEARS) {
        Some(state) => (APPEARS, state),
        None => (USUAL, usual(m, o)),
    };
    enter(m, o, number, state);
}

fn usual(m: &Mem, o: Object) -> State {
    State::numbered(m, o, USUAL).expect("a thing for the hand without its usual state")
}

fn enter(m: &mut Mem, o: Object, number: u16, state: State) {
    let held = Held(o.0);
    held.set_state(m, number);
    held.set_step(m, 0);
    o.set_state_record(m, state.0);
    let first = Move::at(m, o, state.first_move(m));
    o.set_sequence_address(m, first.0);
}

/// The move of this step. Behind the last one of its state it goes back to the usual state.
fn choose_move(m: &mut Mem, o: Object) -> Move {
    /// bits of `Object::state` that go with the old state: hurt, and what its last move has left behind
    const OF_OLD_STATE: u32 = 0x600_0020;
    let held = Held(o.0);
    let state = State::numbered(m, o, held.state(m)).expect("a thing for the hand is in a state it does not have");
    if let Some(now) = state.nth_move(m, o, held.step(m)) {
        o.set_sequence_address(m, now.0);
        o.set_state_record(m, state.0);
        return now;
    }
    let state = usual(m, o);
    enter(m, o, USUAL, state);
    o.change_state(m, OF_OLD_STATE, 0);
    o.set_animation(m, 0);
    Move(o.sequence_address(m))
}

/// Hits the first thing that stands in its box. Both remember whom they have met.
fn hit(m: &mut Mem, o: Object, now: Move) {
    /// trait of what can be hit
    const CAN_BE_HIT: u32 = 0x80;
    /// bit of `Object::state`
    const HURT: u32 = 0x200_0000;
    /// field of `Object`: number of the thing that hit it last
    const TOUCHED_BY: u32 = 0x34;
    let Some(other) = standing_in_mine(m, o, CAN_BE_HIT) else { return };
    other.change_state(m, 0, HURT);
    let (id, other_id, damage) = (o.id(m), other.id(m), now.damage(m));
    m.set_u32(other.0 + TOUCHED_BY, id as u32);
    m.set_u32(o.0 + TOUCHED_BY, other_id as u32);
    other.set_damage(m, damage);
}

/// One step of the move's animation. True: it was the last move, and the thing goes with it.
fn animate(w: &mut World, o: Object, now: Move) -> bool {
    const BEHIND_OWN_NUMBERS: u32 = 0x44;
    let work = work_space(w.m) + BEHIND_OWN_NUMBERS;
    let id = now.animation(w.m) as u32;
    if o.animation(w.m) as u32 != id {
        let how = now.how(w.m) as u32;
        animation::play(w, o, playing(o), id, how, work);
        return false;
    }
    if animation::play(w, o, playing(o), 0, 0, work) != answer::ENDED {
        return false;
    }
    o.set_animation(w.m, 0);
    if now.does(w.m) & Move::GOES_AT_END != 0 {
        return true;
    }
    let held = Held(o.0);
    let step = held.step(w.m).wrapping_add(1);
    held.set_step(w.m, step);
    false
}

/// Notes where in the level it is and which way it points, up through the hand and everything that hangs on.
pub(super) fn follow_hand(m: &mut Mem, o: Object) {
    let block = Block::of(o);
    let at = place_of_part(m, block.0).short().point();
    let mut ahead = Short::new(0, 0, ONE);
    let mut outer = block;
    while outer.0 != 0 {
        ahead = turn(m, outer.placement_address()).short(ahead);
        outer = Block(outer.hangs_on(m));
    }
    let direction = angle_of(ahead.x as i32, ahead.z as i32) as i16;
    o.set_angles(m, Short::new(0, direction, 0));
    o.set_at(m, at);
}

#[cfg(test)]
mod tests {
    use super::super::super::maths::{Placement, Point, Turn};
    use super::super::super::object::set_placement;
    use super::super::super::script::tests::{memory, THING};
    use super::*;

    const DATA: u32 = 0x30_0000;

    #[test]
    fn after_its_moves_it_is_in_its_usual_state() {
        let mut m = memory();
        m.add(DATA, vec![0; 0x1000]);
        let (usual, appears, moves) = (DATA, DATA + 0x20, DATA + 0x100);
        THING.set_states_address(&mut m, usual);
        THING.set_moves_address(&mut m, moves);
        m.set_u32(usual, appears);
        for (state, number, list) in [(usual, 1, [0x20, 0xfff0]), (appears, 2, [0x40, 0x60])] {
            m.set_u16(state + 4, number);
            for (i, distance) in (0..).zip(list) {
                m.set_u16(state + 6 + 2 * i, distance);
            }
            m.set_u16(state + 10, 0xfff0);
        }
        appear(&mut m, THING);
        assert_eq!(choose_move(&mut m, THING).0, moves + 0x40);
        Held(THING.0).set_step(&mut m, 1);
        assert_eq!(choose_move(&mut m, THING).0, moves + 0x60);
        Held(THING.0).set_step(&mut m, 2);
        assert_eq!(choose_move(&mut m, THING).0, moves + 0x20);
        assert_eq!((Held(THING.0).state(&m), Held(THING.0).step(&m)), (1, 0));
    }

    #[test]
    fn it_is_where_the_hand_is() {
        let mut m = memory();
        m.add(DATA, vec![0; 0x1000]);
        let own = Block::of(THING);
        set_placement(&mut m, own.placement_address(), &Placement { turn: Turn::NONE, at: Point::new(0, 0, 50) });
        own.set_hangs_on(&mut m, DATA);
        set_placement(&mut m, DATA + 4, &Placement { turn: Turn::NONE.then_y(1024), at: Point::new(100, -30, 0) });
        follow_hand(&mut m, THING);
        assert_eq!(THING.at(&m), Point::new(150, -30, 0));
        assert_eq!(THING.angles(&m), Short::new(0, 1024, 0));
    }
}
