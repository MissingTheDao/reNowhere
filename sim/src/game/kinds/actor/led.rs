//! An actor that goes where the player's stick points, as the camera sees it: what Bugs sits in, rolls or steers. He himself is at rest then.
use super::super::super::maths::{angle_of, square_root, Short, FULL_TURN};
use super::super::super::moving::place_block;
use super::super::super::object::{point, turn, Object};
use super::super::super::pose::{kind, Block, Limb};
use super::super::super::script::fields::{fixed, game, saved};
use super::going::{speed, turn_by};
use super::states::Move;
use super::{does, EYE};
use crate::mem::Mem;

/// Turning at once goes at most this far, and a wheel at most so fast.
const MOST_TURN: i32 = 30;
const MOST_ROLL: i32 = 0x200;

pub(super) fn go_by_stick(m: &mut Mem, o: Object, now: Move, wish: &mut Short) {
    let rolls = now.does(m) & does::ROLLS != 0;
    let fastest = speed(m, now).wrapping_mul(m.i32(fixed::STEP_TIME));
    if rolls {
        // It rolls on by itself, whether the stick is held or not.
        wish.z = wish.z.wrapping_add(fastest as i16);
    }
    let Some(stick) = Stick::read(m) else {
        if rolls {
            straighten(m, o);
        }
        return;
    };
    let speed = match fastest.wrapping_mul(stick.strength(m)) >> 7 {
        0 => 1,
        speed => speed,
    };
    let goal = seen_by_camera(m).wrapping_add(stick.direction()) % FULL_TURN;
    if o.shape_parent(m) != 0 {
        steer_in_hand(m, o, goal, speed, rolls, wish);
    } else {
        steer(m, o, goal, speed, rolls, wish);
    }
}

struct Stick {
    x: i32,
    y: i32,
}

impl Stick {
    /// None: it is not touched.
    fn read(m: &Mem) -> Option<Stick> {
        let at = game(m) + saved::STICK_X;
        let (x, y) = (m.i16(at) as i32, m.i16(at + 2) as i32);
        (x != 0 || y != 0).then_some(Stick { x, y })
    }

    fn direction(&self) -> i32 {
        angle_of(self.x, self.y)
    }

    /// 0x80 = all the way. Inside the range in which the stick counts as at rest it is negative: the thing goes back.
    fn strength(&self, m: &Mem) -> i32 {
        const DEAD_RANGE: u32 = 0x4b_3234;
        const FULL: i32 = 0x80;
        let dead = m.i16(DEAD_RANGE) as i32;
        let way = square_root(self.x.wrapping_mul(self.x).wrapping_add(self.y.wrapping_mul(self.y)));
        way.wrapping_sub(dead).wrapping_mul(FULL.checked_div(dead).unwrap_or(0)).min(FULL)
    }
}

fn seen_by_camera(m: &Mem) -> i32 {
    const LOOKS_AT: u32 = 0x4b_38cc;
    let ahead = point(m, LOOKS_AT).minus(point(m, EYE));
    angle_of(ahead.x, ahead.z)
}

/// The short way round.
fn half_turn(angle: i32) -> i32 {
    let half = FULL_TURN / 2;
    let angle = if angle > half { angle - FULL_TURN } else { angle };
    if angle < -half { angle + FULL_TURN } else { angle }
}

/// It stands by itself: a quarter of the turn that is left in each step. One that rolls turns by at most 30, and its wheel follows the turn.
fn steer(m: &mut Mem, o: Object, goal: i32, speed: i32, rolls: bool, wish: &mut Short) {
    let angles = o.angles(m);
    let own = half_turn(angles.y as i32) as i16;
    o.set_angles(m, Short { y: own, ..angles });
    let left = half_turn(half_turn(goal) - own as i32);
    if rolls {
        roll(m, o, left.clamp(-MOST_ROLL, MOST_ROLL));
        turn_by(m, o, left.clamp(-MOST_TURN, MOST_TURN) as i16);
    } else {
        wish.z = wish.z.wrapping_add(speed as i16);
        turn_by(m, o, (left >> 2) as i16);
    }
}

/// It hangs on something else: its direction comes from everything it hangs on, and only its shape turns. The wheel follows the speed here.
fn steer_in_hand(m: &mut Mem, o: Object, goal: i32, speed: i32, rolls: bool, wish: &mut Short) {
    let own = direction_in_level(m, o);
    let angles = o.angles(m);
    o.set_angles(m, Short { y: own as i16, ..angles });
    let left = half_turn(own - goal);
    let by = if rolls {
        roll(m, o, speed.clamp(-MOST_ROLL, MOST_ROLL));
        left.clamp(-MOST_TURN, MOST_TURN)
    } else {
        wish.z = wish.z.wrapping_add(speed as i16);
        left >> 2
    };
    let direction = o.shape_address(m) + ANGLE_Y;
    let angle = m.i16(direction).wrapping_sub(by as i16);
    m.set_i16(direction, angle);
}

/// Where the upright angle lies in a shape.
const ANGLE_Y: u32 = 0x12;

fn direction_in_level(m: &Mem, o: Object) -> i32 {
    const AHEAD: i16 = 1000;
    let mut ahead = Short::new(0, 0, AHEAD);
    let mut block = Block::of(o);
    while block.0 != 0 {
        ahead = turn(m, block.placement_address()).short(ahead);
        block = Block(block.hangs_on(m));
    }
    angle_of(ahead.x as i32, ahead.z as i32)
}

/// The wheel, the first part of the thing, comes nearer to an angle by a 32nd of what is left. Its animation must not turn it back.
fn roll(m: &mut Mem, o: Object, goal: i32) {
    let wheel = Limb(o.parts_address(m));
    let k = wheel.kind(m) | kind::NOT_BY_ANIMATION;
    wheel.set_kind(m, k);
    turn_part(m, wheel, |angle| angle.wrapping_sub(goal) >> 5);
}

/// The wheel goes back to where it stands straight, by an eighth of what is left, and at the end at once.
fn straighten(m: &mut Mem, o: Object) {
    let wheel = Limb(o.parts_address(m));
    turn_part(m, wheel, |angle| if angle & !7 != 0 { angle >> 3 } else { angle });
}

fn turn_part(m: &mut Mem, part: Limb, back: impl Fn(i32) -> i32) {
    let block = part.block(m);
    let shape = block.shape_address(m);
    let angle = m.i16(shape + ANGLE_Y);
    m.set_i16(shape + ANGLE_Y, angle.wrapping_sub(back(angle as i32) as i16));
    place_block(m, block.0);
}

#[cfg(test)]
mod tests {
    use super::super::super::super::script::tests::{memory, BLOCK, THING};
    use super::*;

    #[test]
    fn the_short_way_round() {
        for (angle, turn) in [(0, 0), (0x800, 0x800), (0x801, -0x7ff), (-0x800, -0x800), (-0x801, 0x7ff)] {
            assert_eq!(half_turn(angle), turn);
        }
    }

    #[test]
    fn the_stick_counts_from_the_edge_of_its_rest() {
        let mut m = memory();
        m.set_i16(0x4b_3234, 32);
        assert!(Stick::read(&m).is_none());
        for (x, strength) in [(32, 0), (48, 64), (100, 0x80), (30, -8)] {
            m.set_i16(BLOCK + saved::STICK_X, x);
            assert_eq!(Stick::read(&m).unwrap().strength(&m), strength);
        }
    }

    #[test]
    fn it_turns_towards_the_goal_by_a_quarter() {
        let mut m = memory();
        THING.set_angles(&mut m, Short::new(0, 0xf00, 0));
        let mut wish = Short::default();
        steer(&mut m, THING, 0x100, 12, false, &mut wish);
        assert_eq!((THING.angles(&m).y, wish.z), (-0x100 + 0x80, 12));
    }
}
