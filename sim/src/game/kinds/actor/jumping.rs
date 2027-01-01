//! How an actor jumps: just so, bouncing until it lies still, or so that it lands on Bugs or on another thing.
use super::super::super::floor::Ground;
use super::super::super::maths::square_root;
use super::super::super::object::{state, Object};
use super::super::super::World;
use super::super::GOES;
use super::riding::{jump_off, walk_off};
use super::states::Move;
use super::{does, how, mark, Actor, RIDES};
use crate::mem::Mem;

pub(super) fn jump(w: &mut World, o: Object, now: Move, g: &mut Ground) {
    let falling = if now.how(w.m) & how::JUMPS_FALLING != 0 { 0 } else { state::FALLS };
    if !o.is(w.m, state::JUMPS | mark::COMES_DOWN | falling) {
        begin(w.m, o, now, g);
    }
    if o.is(w.m, state::JUMPS) {
        crate::gen::f_0043a250(w.m, w.sim, w.out, o.0 as i32);
    }
}

fn begin(m: &mut Mem, o: Object, now: Move, g: &mut Ground) {
    if o.is(m, RIDES) {
        let carrier = Object(o.carried_by_address(m));
        walk_off(m, o, carrier, g);
    }
    if now.does(m) & does::BOUNCES != 0 && o.is(m, state::STANDS | RIDES) {
        return bounce(m, o, now);
    }
    let goal = if now.how(m) & how::JUMPS_AT_BUGS != 0 {
        Some(Object::player(m)).filter(|bugs| bugs.0 != 0)
    } else if now.how(m) & how::JUMPS_AT_THING != 0 {
        let number = now.target(m) as i32;
        Object::all(m).find(|t| t.id(m) as i32 == number && !t.is(m, GOES))
    } else {
        let pace = now.pace(m);
        jump_off(m, o);
        return take_off(m, o, now, pace);
    };
    if let Some(goal) = goal {
        jump_at(m, o, now, goal);
    }
}

/// Up it goes: `pace` is how far the angle of the jump goes in a step, so a larger one makes the jump shorter.
fn take_off(m: &mut Mem, o: Object, now: Move, pace: i16) {
    /// a quarter of a turn: a jump begins with its fastest way up
    const BEGINS: i16 = 0x400;
    /// no meaning is known for the last two
    const OF_THE_GROUND: u32 = state::STANDS | state::FLOATS | mark::COMES_DOWN | state::FALLS | 0x400 | 0x1000_0000;
    let actor = Actor(o.0);
    o.set_fall(m, BEGINS);
    o.set_rise(m, 0);
    let height = now.height(m);
    actor.set_height(m, height);
    actor.set_pace(m, pace);
    o.change_state(m, OF_THE_GROUND, state::JUMPS);
}

/// Each jump is quicker over than the one before, and one that would last a single step does not happen any more.
fn bounce(m: &mut Mem, o: Object, now: Move) {
    const TOO_SHORT: i32 = 0x400;
    /// 0x80000 no blows, 0x1000 let go of
    const OF_BEFORE: u32 = mark::NO_BLOWS | mark::LET_GO;
    let actor = Actor(o.0);
    let count = actor.count(m).wrapping_add(1);
    actor.set_count(m, count);
    let pace = now.pace(m) as i32 * count as i32;
    if pace >= TOO_SHORT {
        return o.change_state(m, OF_BEFORE, mark::BOUNCED_OUT);
    }
    jump_off(m, o);
    take_off(m, o, now, pace as i16);
}

/// Lets the jump last as long as the way takes at the speed of the move. The way counts as shorter if the goal lies lower. Too near for a step:
/// it lets itself fall.
fn jump_at(m: &mut Mem, o: Object, now: Move, goal: Object) {
    const HALF_TURN: i32 = 0x800;
    /// what a fall makes in a step
    const FALL: i32 = 70;
    let (here, there) = (o.at(m), goal.at(m));
    let way = there.short().minus(here.short());
    let distance = square_root(way.ground_square());
    let lower = (goal.box_high(m).y as i32 >> 1).wrapping_sub(here.y).wrapping_add(there.y);
    let speed = now.speed(m) as i32;
    let distance = distance.wrapping_sub((lower / FALL).wrapping_mul(speed));
    jump_off(m, o);
    let steps = if distance > 0 { distance.checked_div(speed).unwrap_or(0) } else { 0 };
    if steps != 0 {
        take_off(m, o, now, (HALF_TURN / steps) as i16);
    } else {
        o.change_state(m, 0, state::FALLS);
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::super::maths::Point;
    use super::super::super::super::script::tests::{memory, BUGS, SCRIPT, THING};
    use super::*;

    const NOW: Move = Move(SCRIPT.0 + 0x100);

    #[test]
    fn a_ball_lies_still_after_some_jumps() {
        let mut m = memory();
        NOW.set_pace(&mut m, 0x180);
        let paces: Vec<i16> = (0..3)
            .map(|_| {
                THING.set_state(&mut m, state::STANDS);
                Actor(THING.0).set_pace(&mut m, 0);
                bounce(&mut m, THING, NOW);
                Actor(THING.0).pace(&m)
            })
            .collect();
        assert_eq!(paces, [0x180, 0x300, 0]);
        assert!(THING.is(&m, mark::BOUNCED_OUT));
    }

    #[test]
    fn a_jump_lasts_as_long_as_the_way() {
        let mut m = memory();
        NOW.set_speed(&mut m, 10);
        for (at, pace, jumps) in [((300, 0), 0x800 / 30, true), ((300, 700), 0x800 / 20, true), ((5, 0), 0, false), ((-300, 9000), 0, false)] {
            THING.set_state(&mut m, state::STANDS);
            Actor(THING.0).set_pace(&mut m, 0);
            BUGS.set_at(&mut m, Point::new(at.0, at.1, 0));
            jump_at(&mut m, THING, NOW, BUGS);
            assert_eq!((Actor(THING.0).pace(&m), THING.is(&m, state::JUMPS), THING.is(&m, state::FALLS)), (pace, jumps, !jumps));
        }
    }
}
