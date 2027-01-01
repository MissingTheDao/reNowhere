//! From the level onto the screen, in whole numbers: 512 wide and 240 high whatever the picture's size, with the middle at (0, 0).
//! The rules of the game ask this way whether something can be seen; the picture itself is made in floating point (`picture/eye.rs`).
use super::maths::{Placement, Point, Short};
use super::object::placement;
use crate::mem::Mem;

/// The placement of the level as the camera sees it.
const LEVEL_SEEN: u32 = 0x52fce0;
const FOCAL_LENGTH: u32 = 0x4efb30;

/// Where a point lies on the screen. Behind the camera `depth` is negative and the other two mean nothing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Seen {
    pub x: i16,
    pub y: i16,
    pub depth: i32,
}

/// How the camera sees the level in this step.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct View {
    level: Placement,
    focal_length: i32,
}

impl View {
    pub fn load(m: &Mem) -> View {
        View { level: placement(m, LEVEL_SEEN), focal_length: m.i32(FOCAL_LENGTH) }
    }

    /// Where a place of the level is seen. Only the low halves of its numbers count, as everywhere in this kind of sum.
    pub fn of(&self, place: Short) -> Seen {
        on_screen(self.level.turn.long(place).plus(self.level.at), self.focal_length)
    }
}

/// The place on the screen of a point given in the camera's directions.
pub fn on_screen(p: Point, focal_length: i32) -> Seen {
    // Never 0, and the sign is dropped, so that a point behind the camera does not change sides.
    let far = if p.z < 0 { p.z.wrapping_neg() } else { p.z.wrapping_add(1) };
    let side = |n: i32| n.wrapping_mul(focal_length).wrapping_div(far).clamp(i16::MIN as i32, i16::MAX as i32) as i16;
    Seen { x: side(p.x), y: side(p.y), depth: p.z }
}

/// The original's functions do these sums in steps and leave the numbers at fixed places in between: a turn, a move, a point, and the
/// results. The readable functions do not use them; this goes with the last generated caller.
pub mod registers {
    use super::super::maths::{Placement, Point, Short, Turn};
    use super::super::object::{point, short, turn};
    use super::{on_screen, Seen, FOCAL_LENGTH};
    use crate::mem::Mem;

    /// The turn, row by row. Its last number has 32 bits, the others 16.
    const TURN: [[u32; 3]; 3] = [[0x7c94a4, 0x7c94a6, 0x7c94ac], [0x7c94ae, 0x7c94b4, 0x7c94b6], [0x7c94bc, 0x7c94be, LAST_OF_TURN]];
    const LAST_OF_TURN: u32 = 0x7c94c4;
    const MOVE: [u32; 3] = [0x7c94cc, 0x7c94d4, 0x7c94dc];
    /// The point; its z has 32 bits.
    const POINT: [u32; 3] = [0x7c94a0, 0x7c94a2, 0x7c94a8];
    const TURNED: [u32; 3] = [0x7c94e8, 0x7c94f0, 0x7c94f8];
    const SCREEN: u32 = 0x7c9510;
    const DEPTH: u32 = 0x7c9578;

    pub fn set_turn(m: &mut Mem, from: u32) {
        let t = turn(m, from);
        for (at, n) in TURN.iter().flatten().zip(t.0.iter().flatten()) {
            if *at == LAST_OF_TURN { m.set_i32(*at, *n as i32) } else { m.set_i16(*at, *n) }
        }
    }

    pub fn set_move(m: &mut Mem, from: u32) {
        let p = point(m, from);
        for (at, n) in MOVE.into_iter().zip([p.x, p.y, p.z]) {
            m.set_i32(at, n);
        }
    }

    pub fn set_point(m: &mut Mem, from: u32) {
        let p = short(m, from);
        m.set_i16(POINT[0], p.x);
        m.set_i16(POINT[1], p.y);
        m.set_i32(POINT[2], p.z as i32);
    }

    fn the_turn(m: &Mem) -> Turn {
        Turn(TURN.map(|row| row.map(|at| m.i16(at))))
    }

    fn the_point(m: &Mem) -> Short {
        let [x, y, z] = POINT.map(|at| m.i16(at));
        Short::new(x, y, z)
    }

    /// Turns the point.
    pub fn turn_point(m: &mut Mem) {
        let p = the_turn(m).long(the_point(m));
        for (at, n) in TURNED.into_iter().zip([p.x, p.y, p.z]) {
            m.set_i32(at, n);
        }
    }

    pub fn turned(m: &Mem) -> Short {
        let [x, y, z] = TURNED.map(|at| m.i16(at));
        Short::new(x, y, z)
    }

    /// Turns the point, moves it and notes where it lies on the screen.
    pub fn project(m: &mut Mem) {
        let [x, y, z] = MOVE.map(|at| m.i32(at));
        let level = Placement { turn: the_turn(m), at: Point::new(x, y, z) };
        let seen = on_screen(level.turn.long(the_point(m)).plus(level.at), m.i32(FOCAL_LENGTH));
        m.set_i32(DEPTH, seen.depth);
        m.set_i16(SCREEN, seen.x);
        m.set_i16(SCREEN + 2, seen.y);
    }

    pub fn seen(m: &Mem) -> Seen {
        Seen { x: m.i16(SCREEN), y: m.i16(SCREEN + 2), depth: m.i32(DEPTH) }
    }
}

#[cfg(test)]
mod tests {
    use super::super::maths::Turn;
    use super::*;

    #[test]
    fn far_things_come_to_the_middle() {
        assert_eq!(on_screen(Point::new(100, -50, 999), 500), Seen { x: 50, y: -25, depth: 999 });
        assert_eq!(on_screen(Point::new(100, -50, 0), 500), Seen { x: i16::MAX, y: -25000, depth: 0 });
        // behind the camera: the same side, one step further away
        assert_eq!(on_screen(Point::new(100, -50, -1000), 500), Seen { x: 50, y: -25, depth: -1000 });
    }

    #[test]
    fn the_level_is_moved_after_it_is_turned() {
        let view = View { level: Placement { turn: Turn::NONE.then_y(1024), at: Point::new(0, 10, 99) }, focal_length: 100 };
        // a quarter turn: z goes to x
        assert_eq!(view.of(Short::new(0, 0, 30)), Seen { x: 30, y: 10, depth: 99 });
    }
}
