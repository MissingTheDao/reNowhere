//! Everything in a level that lives by rules of the level's data: enemies, animals, doors, machines, things to pick up. One of them is in a
//! state, a state has up to five moves one after the other, and a move says what the thing does meanwhile: which animation it shows, how it
//! goes, whom it hits. Triggers belong to a move and lead to other states, or let something else happen.
//!
//! The order of a step: it reacts to a hit (`states`), it hits (`blows`), it goes (`going`), it stays with what carries it (`riding`), its
//! triggers are asked (`triggers`, `deeds`), its animation goes on (`states`), and what belongs to a few of them only (here).
//!
//! The original can do some more that no level of either disc asks for, and that is left out: bit 0x20 of what a move does (picks a thing
//! up), 1, 0x4000, 0x20000 and 0x1000000 of how it does it (swings, turns to Bugs when hit, goes straight on, feels with its hand), bit
//! 0x2000000 of a trigger (the thing goes), and the traits 0x8000000, 0x10000000 and 0x40000000 (jumps at Bugs, jumps at a thing or hits for
//! one, hurts Bugs even when he is down).
mod blows;
mod deeds;
mod facing;
mod going;
mod jumping;
mod led;
mod meeting;
mod riding;
pub mod states;
mod triggers;

use super::super::animation::flag;
use super::super::maths::Point;
use super::super::moving::place_block;
use super::super::object::{point, view, Object};
use super::super::pose::{Block, Limb};
use super::super::script::conditions_player::bits::{HIT, READY_TO_ACT, RIDES};
use super::super::{menus, thing_scripts, World};
use super::{go, playing, set_up, work_space, GOES};
use crate::mem::Mem;
use states::Move;

view! {
    /// What an actor keeps besides its state and its move. Some places mean something else from move to move.
    Actor {
        /// number of the thing that touched it last, 0 = none in this step
        touched_by, set_touched_by: u32 at 0x34;
        /// a jump: how high it is, and how far its angle `Object::fall` goes in a step
        height, set_height: i16 at 0x104;
        pace, set_pace: i16 at 0x106;
        /// which of the state's moves it makes
        index, set_index: u16 at 0x17c;
        /// going about: steps until it takes the other side, and whether it turns to the right
        turn_time, set_turn_time: i16 at 0x18e;
        turns_right, set_turns_right: i16 at 0x190;
        /// sliding: how fast it is, 0x1000 = all of its speed. Hovering: steps until it goes the other way
        slide, set_slide: i16 at 0x192;
        /// hovering: 1 = down. Bouncing: how often it has jumped
        count, set_count: i16 at 0x194;
        /// how quickly it turns to somebody, see `facing`
        turning, set_turning: i16 at 0x196;
    }
}

/// Bits of `Move::does`.
mod does {
    /// it does not go anywhere by itself
    pub const STANDS: u32 = 0x1;
    pub const GOES_AHEAD: u32 = 0x2;
    /// at the end of the move the thing is gone
    pub const GONE_AT_END: u32 = 0x4;
    pub const JUMPS: u32 = 0x10;
    pub const PUTS_DOWN: u32 = 0x40;
    /// the move is over as soon as it stands on something
    pub const ENDS_ON_GROUND: u32 = 0x80;
    pub const GOES_UP: u32 = 0x400;
    pub const GOES_DOWN: u32 = 0x800;
    /// looks at somebody, at once
    pub const FACES: u32 = 0x1000;
    /// a hard hit counts
    pub const FEELS_HARD_HIT: u32 = 0x4000;
    /// turns to somebody little by little
    pub const TURNS: u32 = 0x8000;
    /// its hand hurts Bugs / whatever can be hit
    pub const HAND_HURTS: u32 = 0x1_0000;
    pub const HITS: u32 = 0x2_0000;
    /// goes faster downhill and bumps into others
    pub const SLIDES: u32 = 0x4_0000;
    pub const HOLES: u32 = 0x8_0000;
    /// only its first part turns: a wheel, a ball
    pub const ROLLS: u32 = 0x10_0000;
    /// it goes for the thing whose number is `Move::target`, not for Bugs. The same bit makes every hit take one
    pub const TO_THING: u32 = 0x20_0000;
    pub const HITS_FOR_ONE: u32 = 0x20_0000;
    pub const THROUGH_THINGS: u32 = 0x40_0000;
    /// a touch hurts
    pub const TOUCH_HURTS: u32 = 0x80_0000;
    pub const GOES_ABOUT: u32 = 0x200_0000;
    /// jumps again and again, each time shorter
    pub const BOUNCES: u32 = 0x800_0000;
    /// looks away from somebody
    pub const TURNS_AWAY: u32 = 0x1000_0000;
    pub const HOVERS: u32 = 0x2000_0000;
    pub const OTHER_ROOMS: u32 = 0x4000_0000;
    pub const WITHOUT_FLOOR: u32 = 0x8000_0000;
}

/// Bits of `Move::how`.
mod how {
    /// does not look for a way around what is in its way
    pub const STRAIGHT_ON: u32 = 0x2;
    pub const KEEPS_HEIGHT: u32 = 0x4;
    /// every hit counts
    pub const FEELS_HIT: u32 = 0x8;
    pub const FACES_EYE: u32 = 0x10;
    /// turns to somebody by half of what is left in each step
    pub const TURNS_FAST: u32 = 0x20;
    pub const WATCHED: u32 = 0x40;
    pub const JUMPS_AT_BUGS: u32 = 0x100;
    pub const TURNS_EVENLY: u32 = 0x400;
    /// jumps even while it falls
    pub const JUMPS_FALLING: u32 = 0x800;
    /// a hard hit by Bugs himself counts
    pub const FEELS_BUGS: u32 = 0x8000;
    pub const GOES_ASIDE: u32 = 0x1_0000;
    pub const NARROW: u32 = 0x8_0000;
    pub const JUMPS_AT_THING: u32 = 0x10_0000;
    /// gets into the hand of the thing with the number `Move::target`
    pub const GETS_ON: u32 = 0x20_0000;
    /// `Move::speed` is the number of a variable
    pub const SPEED_IN_VARIABLE: u32 = 0x40_0000;
    pub const ASKS_SPACES: u32 = 0x80_0000;
    /// a treadmill: turns as fast as Bugs lets it
    pub const WHEEL: u32 = 0x200_0000;
    pub const RIDES: u32 = 0x2000_0000;
    pub const LED_BY_STICK: u32 = 0x8000_0000;
}

/// More bits of `Object::state`.
mod mark {
    /// the second half of a jump
    pub const COMES_DOWN: u32 = 0x8;
    /// Bugs himself has hit it
    pub const HIT_BY_BUGS: u32 = 0x80;
    /// on its way with the one that carries it / let go of
    pub const ON_THE_WAY: u32 = 0x800;
    pub const LET_GO: u32 = 0x1000;
    /// it has touched Bugs
    pub const TOUCHED_BUGS: u32 = 0x8000;
    pub const NO_BLOWS: u32 = 0x8_0000;
    /// has jumped for the last time
    pub const BOUNCED_OUT: u32 = 0x80_0000;
    pub const HIT_HARD: u32 = 0x400_0000;
    pub const HAS_HIT: u32 = 0x800_0000;
    /// a touch hurts now
    pub const TOUCH_HURTS: u32 = 0x2000_0000;
    pub const TOUCHED: u32 = 0x4000_0000;
}

/// More bits of `Object::traits` and of `Object::traits_2`.
mod kept {
    /// never dies of its hits
    pub const LASTS: u32 = 0x200;
    /// rides on what it lands on
    pub const RIDES: u32 = 0x4_0000;
    /// things on it stand on its first part, or on the part that holds; in the middle of it
    pub const ON_FIRST_PART: u32 = 0x8000_0000;
    pub const ON_HOLDING_PART_2: u32 = 0x40_0000;
    pub const IN_THE_MIDDLE_2: u32 = 0x100_0000;
}

/// Something hits it, hard or not.
const ANY_HIT: u32 = HIT | mark::HIT_HARD;

pub fn step(w: &mut World, o: Object) {
    if o.parts_address(w.m) == 0 && playing(o).flags(w.m) & flag::PARTS_MISSING == 0 {
        begin(w.m, o);
    }
    let Some((mut state, mut now)) = states::current(w.m, o) else { return go(w.m, o) };
    states::leave_move(w.m, now);
    blows::strike(w.m, o, now);
    let way = going::go_on(w, o, now);
    if !riding::stay_with_carrier(w.m, o) {
        return go(w.m, o);
    }
    riding::leave_carrier(w.m, o);
    going::take_way(w.m, o, now, way);
    show_strength(w.m, o);

    let asked = if menus::answer(w, o) { triggers::Outcome::Stays } else { triggers::ask(w, o, now) };
    match asked {
        triggers::Outcome::Stays => {}
        triggers::Outcome::Goes => return go(w.m, o),
        triggers::Outcome::NewState(distance) => {
            (state, now) = states::change(w.m, o, distance, now);
            states::leave_move(w.m, now);
        }
    }
    /// bit of `Object::traits`: the level's spaces do something with it
    const ASKS_SPACES: u32 = 0x100_0000;
    if o.traits(w.m) & ASKS_SPACES != 0 || now.how(w.m) & how::ASKS_SPACES != 0 {
        thing_scripts::run(w, o);
    }
    if !states::animate(w, o, state, &mut now) {
        return go(w.m, o);
    }
    states::leave_move(w.m, now);

    if now.how(w.m) & how::WHEEL != 0 {
        push_wheel(w.m, o);
    }
    draw_camera(w.m, o, now);
    follow_eye(w.m, o);
    forget_step(w.m, o);
}

/// Bit of `Object::traits_2`: the picture shows how strong it still is.
const SHOWS_STRENGTH: u32 = 0x200;
/// What it began with, and what is shown: 0x80 = all of it.
const FULL_STRENGTH: u32 = 0x4b_3ba0;
const STRENGTH: u32 = 0x4b_2261;
const ALL: u8 = 0x80;

fn begin(m: &mut Mem, o: Object) {
    const FALL_BEGINS: i16 = 0x800;
    set_up(m, o);
    states::first(m, o);
    let actor = Actor(o.0);
    actor.set_count(m, 0);
    actor.set_slide(m, 0);
    actor.set_height(m, 0x80);
    o.set_fall(m, FALL_BEGINS);
    if o.traits_2(m) & SHOWS_STRENGTH != 0 {
        m.set_u8(STRENGTH, ALL);
        let value = o.value(m);
        m.set_i16(FULL_STRENGTH, value);
    }
}

fn show_strength(m: &mut Mem, o: Object) {
    if o.traits_2(m) & SHOWS_STRENGTH != 0 {
        let left = (o.value(m) as i32 * ALL as i32).checked_div(m.i16(FULL_STRENGTH) as i32).unwrap_or(0);
        m.set_u8(STRENGTH, left as u8);
    }
}

/// How fast a treadmill turns.
const WHEEL_SPEED: u32 = 0x4b_3b8c;

/// Its animation is as fast as the wheel: two to five pictures at once. The wheel gets slower by itself.
fn turn_wheel(m: &mut Mem, o: Object) {
    const FASTEST: i32 = 0x999;
    const SLOWER: i32 = 8;
    let speed = m.i32(WHEEL_SPEED).clamp(0, FASTEST);
    playing(o).set_skip(m, ((speed * 3 >> 11) + 2) as u8);
    m.set_i32(WHEEL_SPEED, speed - SLOWER);
}

/// Bugs' steps move the second part of the thing up and down. That is what makes the wheel faster.
fn push_wheel(m: &mut Mem, o: Object) {
    /// where the part was
    const LAST: u32 = 0x4b_3c44;
    let second = Limb(Limb(o.parts_address(m)).next_address(m));
    let now = point(m, second.block(m).shape_address(m) + 0x18).y;
    if playing(o).picture(m) != 1 {
        let speed = m.i32(WHEEL_SPEED).wrapping_add(now.wrapping_sub(m.i32(LAST)));
        m.set_i32(WHEEL_SPEED, speed);
    }
    m.set_i32(LAST, now);
}

/// Some draw the camera to them, always or when Bugs is near.
fn draw_camera(m: &mut Mem, o: Object, now: Move) {
    /// the thing the camera turns to; it lasts for a step
    const WATCHED: u32 = 0x4b_3950;
    /// bits of `Object::traits_2`
    const ALWAYS: u32 = 0x10;
    const WHEN_NEAR: u32 = 0x4;
    const NEAR: i32 = 2000;
    let traits = o.traits_2(m);
    let is_near = |m: &Mem| Point { y: 0, ..Object::player(m).at(m).minus(o.at(m)) }.rough_length() < NEAR;
    if traits & ALWAYS != 0 || now.how(m) & how::WATCHED != 0 || traits & WHEN_NEAR != 0 && is_near(m) {
        m.set_u32(WATCHED, o.0);
    }
}

/// Clouds and the like go along with the eye. The thing's value says how much lower they are.
fn follow_eye(m: &mut Mem, o: Object) {
    /// bit of `Object::traits_2`
    const FOLLOWS_EYE: u32 = 0x2000_0000;
    if o.traits_2(m) & FOLLOWS_EYE != 0 {
        let mut at = point(m, EYE);
        at.y = at.y.wrapping_add(o.value(m) as i32);
        o.set_at(m, at);
        place_block(m, Block::of(o).0);
    }
}

const EYE: u32 = 0x4b_38c0;

/// Takes away what counts for one step only.
fn forget_step(m: &mut Mem, o: Object) {
    /// 0x100000: it met a wall
    const OF_THIS_STEP: u32 =
        mark::TOUCHED | mark::HAS_HIT | mark::BOUNCED_OUT | 0x10_0000 | mark::TOUCHED_BUGS | mark::ON_THE_WAY | mark::HIT_BY_BUGS;
    /// it saw a hole; it has hurt Bugs, and he has nothing left
    const OF_THIS_STEP_2: u32 = 0x20 | 0x4000 | 0x2000;
    o.change_state(m, OF_THIS_STEP, 0);
    let state_2 = o.state_2(m) & !OF_THIS_STEP_2;
    o.set_state_2(m, state_2);
    Actor(o.0).set_touched_by(m, 0);
}

/// Both remember whom they have met.
fn note_meeting(m: &mut Mem, o: Object, other: Object) {
    let (id, other_id) = (o.id(m) as u32, other.id(m) as u32);
    Actor(other.0).set_touched_by(m, id);
    Actor(o.0).set_touched_by(m, other_id);
}

#[cfg(test)]
mod tests {
    use super::super::super::script::tests::{memory, THING};
    use super::*;

    #[test]
    fn a_step_leaves_only_what_lasts() {
        let mut m = memory();
        THING.set_state(&mut m, u32::MAX);
        THING.set_state_2(&mut m, u32::MAX);
        forget_step(&mut m, THING);
        assert_eq!((THING.state(&m), THING.state_2(&m)), (0xb76f_777f, 0xffff_9fdf));
    }

    #[test]
    fn a_treadmill_gets_slower_and_stops() {
        let mut m = memory();
        for (speed, skip, then) in [(-5, 2, -8), (0x999, 5, 0x991), (99999, 5, 0x991), (700, 3, 692)] {
            m.set_i32(WHEEL_SPEED, speed);
            turn_wheel(&mut m, THING);
            assert_eq!((playing(THING).skip(&m), m.i32(WHEEL_SPEED)), (skip, then));
        }
    }

    #[test]
    fn half_of_the_strength_is_left() {
        let mut m = memory();
        THING.set_traits_2(&mut m, SHOWS_STRENGTH);
        THING.set_value(&mut m, 6);
        m.set_i16(FULL_STRENGTH, 6);
        for (value, shown) in [(6, 0x80), (3, 0x40), (0, 0)] {
            THING.set_value(&mut m, value);
            show_strength(&mut m, THING);
            assert_eq!(m.u8(STRENGTH), shown);
        }
    }
}
