//! What the stick makes of him: where he turns, how fast he goes, up and down on a rope.
use super::super::maths::{angle_of, square_root, Point, Short, FULL_TURN};
use super::super::object::{point, Object};
use super::super::pose::Block;
use super::super::script::fields::{fixed, game};
use super::moves::Move;
use super::{own, set_direction, set_lean, turned_with, Body, Step};
use crate::mem::Mem;

const EYE: u32 = 0x4b_38c0;
const LOOKS_AT: u32 = 0x4b_38cc;
const HALF_TURN: i32 = FULL_TURN / 2;
/// The stick pushed as far as it goes, and from where on he runs.
const WHOLE_TILT: i16 = 0x80;
const RUNS_FROM: i16 = 0x78;

pub fn steer(m: &mut Mem, s: &mut Step) {
    if s.now.does(m) & Move::STEERED != 0 {
        if s.bugs.state(m) & super::mark::IN_THE_AIR == 0 {
            let ahead = point(m, LOOKS_AT).minus(point(m, EYE));
            m.set_i16(own::AHEAD, angle_of(ahead.x, ahead.z) as i16);
        }
        if let Some(stick) = stick(m) {
            go_where_it_points(m, s, stick);
        }
        go_ahead(m, s);
    } else {
        go_ahead(m, s);
        swing_upright(m, s.bugs);
    }
    turn_on(m, s.bugs);
}

/// None: nobody touches it.
fn stick(m: &Mem) -> Option<(i32, i32)> {
    let pad = game(m);
    let (x, y) = (m.i16(pad + 0x1_0012), m.i16(pad + 0x1_0014));
    ((x, y) != (0, 0)).then_some((x as i32, y as i32))
}

/// Some moves go ahead by themselves.
fn go_ahead(m: &Mem, s: &mut Step) {
    if s.now.does(m) & Move::GOES_AHEAD != 0 {
        let way = s.now.speed(m).wrapping_mul(m.i16(fixed::STEP_TIME));
        s.wish.z = s.wish.z.wrapping_add(way);
    }
}

/// Without the stick a lean gets smaller. It changes its side in every step, as in the original.
fn swing_upright(m: &mut Mem, bugs: Object) {
    let lean = bugs.angles(m).z;
    set_lean(m, bugs, -(lean >> 2));
}

/// Turns by a quarter of what is left to turn.
fn turn_on(m: &mut Mem, bugs: Object) {
    let left = m.i16(own::TURN_LEFT);
    if left == -1 {
        return;
    }
    let quarter = left >> 2;
    let (part, rest) = if quarter != 0 { (quarter, left - quarter) } else { (left, -1) };
    m.set_i16(own::TURN_LEFT, rest);
    turn_shape(m, bugs, part);
}

/// Turns him as he stands, or as he sits on what carries him.
fn turn_shape(m: &mut Mem, bugs: Object, by: i16) {
    let at = bugs.shape_address(m) + 0x12;
    let y = m.i16(at).wrapping_add(by);
    m.set_i16(at, y);
}

/// The nearer way round, if an angle is more than half a turn.
fn nearer_way(angle: i32) -> i32 {
    let angle = if angle > HALF_TURN { angle - FULL_TURN } else { angle };
    if angle < -HALF_TURN { angle + FULL_TURN } else { angle }
}

fn length((x, y): (i32, i32)) -> i16 {
    square_root(x * x + y * y) as i16
}

/// The way of a step for a stick that is pushed this far.
fn speed_at(m: &Mem, now: Move, tilt: i16) -> i16 {
    ((now.speed(m) as i32 * tilt as i32).wrapping_mul(m.i32(fixed::STEP_TIME)) >> 7) as i16
}

fn go_where_it_points(m: &mut Mem, s: &mut Step, stick: (i32, i32)) {
    /// The middle of the stick, where it counts as untouched.
    const DEAD: u32 = 0x4b_3234;
    let dead = m.i16(DEAD);
    let away = length(stick).wrapping_sub(dead) as i32;
    let tilt = (away.wrapping_mul(WHOLE_TILT as i32 / dead as i32) as i16).min(WHOLE_TILT);
    let how = s.now.how(m);
    if how & Move::WALKS_OR_RUNS != 0 {
        s.bugs.set_asked_step(m, (tilt >= RUNS_FROM) as u16);
    }
    if how & Move::PACE_BY_STICK != 0 {
        set_pace(m, s.bugs, tilt, how & Move::WALKS_OR_RUNS != 0);
    }
    let speed = match speed_at(m, s.now, tilt) {
        0 => 1,
        speed => speed,
    };
    let left = if s.bugs.shape_parent(m) != 0 { turn_on_carrier(m, s.bugs, stick) } else { turn_free(m, s, stick) };
    // He goes slower the more he has to turn, and not at all if he has to turn round.
    let way = (HALF_TURN - left) as i16 as i32 * speed as i32 >> 11;
    s.wish.z = s.wish.z.wrapping_add(way as i16);
}

/// The pictures of his animation follow each other faster if the stick is pushed far. What does not make a whole step is kept.
fn set_pace(m: &mut Mem, bugs: Object, tilt: i16, two_moves: bool) {
    const KEPT: u32 = 0x4b_3bc0;
    const SLOWEST: u8 = 5;
    const ONE_FASTER: i32 = 32;
    let mut tilt = tilt as i32;
    if two_moves && tilt < RUNS_FROM as i32 {
        // For walking the end of its own part of the way counts as the whole.
        tilt = tilt * 0x1111 >> 12;
    }
    let sum = m.i32(KEPT).wrapping_add(tilt);
    Body(bugs.0).set_pace(m, SLOWEST.wrapping_sub((sum / ONE_FASTER) as u8));
    m.set_i32(KEPT, sum % ONE_FASTER);
}

/// On something that carries him his direction in the level is worked out through all it hangs on. Answers how far he has to turn.
fn turn_on_carrier(m: &mut Mem, bugs: Object, (x, y): (i32, i32)) -> i32 {
    let ahead = turned_with(m, Block::of(bugs), Short::new(0, 0, 1000));
    let looks = angle_of(ahead.x as i32, ahead.z as i32);
    set_direction(m, bugs, looks as i16);
    let wanted = angle_of(x, y) + m.i16(own::AHEAD) as i32;
    let back = nearer_way(looks - wanted % FULL_TURN);
    m.set_i16(own::TURN_LEFT, (back as i16).wrapping_neg());
    back.abs()
}

/// The same on his own feet, where he leans into the turn.
fn turn_free(m: &mut Mem, s: &Step, (x, y): (i32, i32)) -> i32 {
    let nearer = |angle: i16| nearer_way(angle as i32) as i16;
    let mut wanted = angle_of(x, y) as i16;
    if s.now.does(m) & Move::BY_LEVEL == 0 {
        wanted = wanted.wrapping_add(m.i16(own::AHEAD));
    }
    let looks = nearer(s.bugs.angles(m).y);
    let left = nearer(nearer(wanted).wrapping_sub(looks));
    let angles = s.bugs.angles(m);
    s.bugs.set_angles(m, Short { y: looks, z: left >> 3, ..angles });
    m.set_i16(own::TURN_LEFT, left);
    (left as i32).abs()
}

/// The way from him to the camera's eye.
pub fn way_to_eye(m: &Mem, bugs: Object) -> Point {
    point(m, EYE).minus(bugs.at(m))
}

/// Some moves turn him to the camera, whatever the stick says.
pub fn face_camera(m: &mut Mem, s: &Step) {
    if s.now.how(m) & Move::FACES_CAMERA == 0 {
        return;
    }
    let way = way_to_eye(m, s.bugs);
    let towards = angle_of(way.x, way.z);
    if s.bugs.shape_parent(m) == 0 {
        set_direction(m, s.bugs, towards as i16);
    } else {
        let away = nearer_way(s.bugs.angles(m).y as i32 - towards % FULL_TURN);
        turn_shape(m, s.bugs, (away as i16).wrapping_neg());
    }
}

/// On a rope the stick, pushed anywhere, moves him the way the move goes.
pub fn climb(m: &Mem, s: &mut Step) {
    const MOST: i16 = 0x7f;
    let does = s.now.does(m);
    if does & (Move::CLIMBS_UP | Move::CLIMBS_DOWN) == 0 {
        return;
    }
    let Some(stick) = stick(m) else { return };
    let tilt = length(stick).min(MOST);
    let tilt = if does & Move::CLIMBS_UP != 0 { tilt.wrapping_neg() } else { tilt };
    s.wish.y = s.wish.y.wrapping_add(speed_at(m, s.now, tilt));
}

#[cfg(test)]
mod tests {
    use super::super::super::script::tests::{memory, BUGS};
    use super::*;

    #[test]
    fn a_turn_takes_a_quarter_a_step() {
        let mut m = memory();
        m.set_i16(own::TURN_LEFT, 100);
        turn_on(&mut m, BUGS);
        assert_eq!((BUGS.angles(&m).y, m.i16(own::TURN_LEFT)), (25, 75));
        m.set_i16(own::TURN_LEFT, 3);
        turn_on(&mut m, BUGS);
        assert_eq!((BUGS.angles(&m).y, m.i16(own::TURN_LEFT)), (28, -1));
        // To the left the last quarter is never nothing, because it is cut downwards.
        m.set_i16(own::TURN_LEFT, -3);
        turn_on(&mut m, BUGS);
        assert_eq!((BUGS.angles(&m).y, m.i16(own::TURN_LEFT)), (27, -2));
    }

    #[test]
    fn the_nearer_way_round() {
        assert_eq!([0, 0x800, 0x801, -0x800, -0x801, 0xfff].map(nearer_way), [0, 0x800, -0x7ff, -0x800, 0x7ff, -1]);
    }

    #[test]
    fn the_pace_keeps_the_rest() {
        let mut m = memory();
        set_pace(&mut m, BUGS, 40, false);
        assert_eq!((Body(BUGS.0).pace(&m), m.i32(0x4b_3bc0)), (4, 8));
        set_pace(&mut m, BUGS, 0x80, true);
        assert_eq!((Body(BUGS.0).pace(&m), m.i32(0x4b_3bc0)), (1, 8));
    }
}
