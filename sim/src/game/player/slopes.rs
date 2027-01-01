//! Slopes he slides down, and slippery ground where he does not change his way at once.
use super::super::floor::{ground_at, mark as floor, Ground};
use super::super::maths::Point;
use super::super::moving::place_of_part;
use super::super::pose::Block;
use super::moves::Move;
use super::{carrier_of, kind_of, mark, steering, Step};
use crate::mem::Mem;

/// How fast he slides, and how fast he went on slippery ground, along x and z.
const SLIDE: [u32; 2] = [0x4b_3c30, 0x4b_3c38];
const DRIFT: [u32; 2] = [0x4b_3c10, 0x4b_3c18];
/// How firmly he stands: 0x800 = as ever. It is never less in the game as it is.
const FIRMNESS: u32 = 0x4b_3b90;
const FIRM: i32 = 0x800;

/// Nothing pulls him any more.
pub fn stop(m: &mut Mem) {
    for at in SLIDE.into_iter().chain(DRIFT) {
        m.set_i32(at, 0);
    }
    m.set_i32(FIRMNESS, FIRM);
}

/// Is the ground slippery, and where does it lead down?
pub fn feel(m: &mut Mem, s: &mut Step) {
    let bugs = s.bugs;
    if bugs.is(m, mark::STANDS) {
        let mut goal = bugs.at(m).plus(s.way);
        s.ground.room = bugs.room(m);
        ground_at(m, &mut goal, &mut s.ground);
        if s.ground.has(floor::SPECIAL) {
            if !bugs.is(m, mark::SLIPS) {
                set(m, DRIFT, [s.way.x >> 2, s.way.z >> 2]);
                bugs.change_state(m, 0, mark::SLIPS);
            }
            let down = way_down(m, s);
            pull(m, down);
        } else {
            bugs.change_state(m, mark::SLIPS, 0);
        }
    } else if bugs.is(m, mark::RIDES) && carrier_of(m, bugs).is_some_and(|c| c.traits_2(m) & kind_of::SLIPPERY != 0) {
        begin_drift(m, s);
        let down = way_down_on_carrier(m, s);
        pull(m, down);
    }
}

/// On a slippery thing he goes on as he came, if he does not drift already.
pub fn begin_drift(m: &mut Mem, s: &Step) {
    if !s.bugs.is(m, mark::SLIPS) {
        if get(m, DRIFT) == [0, 0] {
            set(m, DRIFT, [s.way.x, s.way.z]);
        }
        s.bugs.change_state(m, 0, mark::SLIPS);
    }
}

fn get(m: &Mem, at: [u32; 2]) -> [i32; 2] {
    at.map(|a| m.i32(a))
}

fn set(m: &mut Mem, at: [u32; 2], v: [i32; 2]) {
    m.set_i32(at[0], v[0]);
    m.set_i32(at[1], v[1]);
}

/// What a difference in height pulls.
fn weight(deeper: i32) -> i32 {
    deeper.wrapping_mul(3000) >> 12
}

/// Asks for the height on four sides. Only slippery ground not far below or above him counts.
fn way_down(m: &Mem, s: &mut Step) -> [i32; 2] {
    const SIDE: i32 = 0xa0;
    const HEIGHTS: std::ops::Range<i32> = -100..200;
    let at = s.bugs.at(m);
    let y = at.y as i16 as i32;
    let on_side = |x: i32, z: i32, g: &mut Ground| {
        let mut p = at.plus(Point::new(x, 0, z));
        g.room = -1;
        ground_at(m, &mut p, g);
        let counts = !g.has(floor::BLOCKED | floor::HOLE) && g.has(floor::SPECIAL) && HEIGHTS.contains(&g.height.wrapping_sub(at.y));
        counts.then_some(g.height)
    };
    let g = &mut s.ground;
    let mut both = |x: i32, z: i32| {
        let there = on_side(x, z, g).map_or(0, |h| weight(h.wrapping_sub(y)));
        there.wrapping_add(on_side(-x, -z, g).map_or(0, |h| weight(y.wrapping_sub(h))))
    };
    [both(SIDE, 0), both(0, SIDE)]
}

/// The original moves him to four sides on his carrier and asks how high he is there, but forgets to work out his placement in between.
/// So all four heights are the same, and what is left is the rest of a division: 0 or -1. It also forgets to begin with nothing: with a move that
/// turns him to the camera the way to the eye is still there, and he slides towards it.
fn way_down_on_carrier(m: &Mem, s: &Step) -> [i32; 2] {
    let y = s.bugs.at(m).y as i16 as i32;
    let height = place_of_part(m, Block::of(s.bugs).0).y;
    let rest = weight(height.wrapping_sub(y)).wrapping_add(weight(y.wrapping_sub(height)));
    let begin = if s.now.how(m) & Move::FACES_CAMERA != 0 { steering::way_to_eye(m, s.bugs) } else { Point::default() };
    [begin.x.wrapping_add(rest), begin.z.wrapping_add(rest)]
}

/// The slide goes towards what the slope wants by a 16th a step; the last bit it takes at once.
fn pull(m: &mut Mem, wanted: [i32; 2]) {
    for (at, wanted) in SLIDE.into_iter().zip(wanted) {
        let now = m.i32(at);
        let step = (wanted.wrapping_sub(now) >> 4) as i16;
        m.set_i32(at, if step != 0 { now.wrapping_add(step as i32) } else { wanted });
    }
}

/// Adds the slide to his way, or notes his way for it when he leaves the ground.
pub fn slide(m: &mut Mem, s: &mut Step) {
    let way = [s.way.x, s.way.z];
    if s.bugs.is(m, mark::JUMPS | mark::FALLS) {
        set(m, SLIDE, way);
    } else {
        let drift = get(m, DRIFT);
        let goes: [i32; 2] = if s.bugs.is(m, mark::SLIPS) {
            std::array::from_fn(|i| one_nearer(drift[i], way[i]))
        } else {
            let slide = get(m, SLIDE).map(three_quarters);
            set(m, SLIDE, slide);
            let firmness = m.i32(FIRMNESS);
            std::array::from_fn(|i| nearer_by_firmness(drift[i], way[i], firmness))
        };
        set(m, DRIFT, goes);
        let slide = get(m, SLIDE);
        s.way.x = goes[0].wrapping_add(slide[0]);
        s.way.z = goes[1].wrapping_add(slide[1]);
    }
    let firmness = m.i32(FIRMNESS);
    m.set_i32(FIRMNESS, if firmness >= FIRM { FIRM } else { firmness + 0x10 });
}

/// On slippery ground his way changes by one a step.
fn one_nearer(now: i32, wanted: i32) -> i32 {
    match (wanted as i16).wrapping_sub(now as i16) {
        0 => wanted,
        away if away < 0 => now.wrapping_sub(1),
        _ => now.wrapping_add(1),
    }
}

fn three_quarters(slide: i32) -> i32 {
    match (slide >> 2) as i16 {
        0 => 0,
        quarter => slide.wrapping_sub(quarter as i32),
    }
}

/// Half of the difference a step when he stands firmly, and the last bit at once.
fn nearer_by_firmness(now: i32, wanted: i32, firmness: i32) -> i32 {
    match (wanted.wrapping_sub(now).wrapping_mul(firmness) >> 12) as i16 {
        0 if firmness == FIRM => wanted,
        part => now.wrapping_add(part as i32),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ways_change_slowly() {
        assert_eq!([(0, 9), (0, -9), (4, 4)].map(|(now, wanted)| one_nearer(now, wanted)), [1, -1, 4]);
        assert_eq!([(0, 10), (0, 1), (10, 0), (0, -1)].map(|(now, wanted)| nearer_by_firmness(now, wanted, FIRM)), [5, 1, 5, -1]);
        assert_eq!([100, 3, -3].map(three_quarters), [75, 0, -2]);
    }
}
