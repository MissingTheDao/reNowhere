//! Vectors, turns and placements in whole numbers.
//!
//! A number of a turn has 12 bits behind the point (4096 is one). An angle is a 4096th of a full turn. Sums wrap and
//! every product is cut downwards by its 12 bits, as the PlayStation's vector unit did it.

use std::sync::OnceLock;

/// One, with 12 bits behind the point.
pub const ONE: i16 = 0x1000;
/// A full turn.
pub const FULL_TURN: i32 = 0x1000;

const STEPS: usize = 0x1000;

fn sine_table() -> &'static [i32; STEPS] {
    static TABLE: OnceLock<[i32; STEPS]> = OnceLock::new();
    TABLE.get_or_init(|| std::array::from_fn(|i| (4096.0 * (std::f64::consts::TAU * i as f64 / 4096.0).sin()) as i32))
}

/// Sine of an angle, 4096 for one. Any angle is allowed, negative ones too.
pub fn sine(angle: i32) -> i32 {
    sine_table()[angle as usize & (STEPS - 1)]
}

/// Cosine of an angle, 4096 for one.
pub fn cosine(angle: i32) -> i32 {
    // The table is a quarter turn ahead in the sine's; the sign of the angle is dropped first, as in the original.
    sine((angle.unsigned_abs() as i32).wrapping_add(0x400))
}

/// The whole number nearest to the square root; a half goes to the even neighbour, a negative number gives the smallest number.
pub fn square_root(n: i32) -> i32 {
    if n < 0 { i32::MIN } else { (n as f64).sqrt().round_ties_even() as i32 }
}

/// The direction from (0, 0) to (`ahead`, `aside`) as an angle from -2048 to 2048.
pub fn angle_of(aside: i32, ahead: i32) -> i32 {
    /// 4096 / (2 pi) with the original's last digits
    const STEPS_PER_RADIAN: f64 = 651.89865;
    ((aside as f64).atan2(ahead as f64) * STEPS_PER_RADIAN).round_ties_even() as i32
}

/// Three whole numbers: a place in the level or a way.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Point {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

/// Three short numbers: a way between near things, a corner of a model, or three angles.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Short {
    pub x: i16,
    pub y: i16,
    pub z: i16,
}

impl Point {
    pub const fn new(x: i32, y: i32, z: i32) -> Self {
        Point { x, y, z }
    }

    pub fn plus(self, o: Point) -> Point {
        Point::new(self.x.wrapping_add(o.x), self.y.wrapping_add(o.y), self.z.wrapping_add(o.z))
    }

    pub fn minus(self, o: Point) -> Point {
        Point::new(self.x.wrapping_sub(o.x), self.y.wrapping_sub(o.y), self.z.wrapping_sub(o.z))
    }

    /// The low halves of the three numbers.
    pub fn short(self) -> Short {
        Short { x: self.x as i16, y: self.y as i16, z: self.z as i16 }
    }

    /// Each number times itself.
    pub fn squares(self) -> Point {
        Point::new(self.x.wrapping_mul(self.x), self.y.wrapping_mul(self.y), self.z.wrapping_mul(self.z))
    }

    /// A quick length without a root: the longest side and a quarter of the other two.
    pub fn rough_length(self) -> i32 {
        let (x, y, z) = (self.x.wrapping_abs(), self.y.wrapping_abs(), self.z.wrapping_abs());
        let (small, large) = if y < x { (y, x) } else { (x, y) };
        if z < large {
            (z.wrapping_add(small) >> 2).wrapping_add(large)
        } else {
            (large.wrapping_add(small) >> 2).wrapping_add(z)
        }
    }
}

impl Short {
    pub const fn new(x: i16, y: i16, z: i16) -> Self {
        Short { x, y, z }
    }

    pub fn minus(self, o: Short) -> Short {
        Short::new(self.x.wrapping_sub(o.x), self.y.wrapping_sub(o.y), self.z.wrapping_sub(o.z))
    }

    pub fn point(self) -> Point {
        Point::new(self.x as i32, self.y as i32, self.z as i32)
    }

    /// The angles that turn back what these angles turned (when applied in the opposite order).
    pub fn backwards(self) -> Short {
        Short::new(ONE.wrapping_sub(self.x), ONE.wrapping_sub(self.y), ONE.wrapping_sub(self.z))
    }

    /// Square of the distance across the ground; the height does not count.
    pub fn ground_square(self) -> i32 {
        (self.x as i32 * self.x as i32).wrapping_add(self.z as i32 * self.z as i32)
    }
}

/// `a` times `b`, cut to 12 bits behind the point.
fn part(a: i32, b: i16) -> i16 {
    (a.wrapping_mul(b as i32) >> 12) as i16
}

/// A turn (with a scale, when it has one): three rows of three.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Turn(pub [[i16; 3]; 3]);

impl Turn {
    pub const NONE: Turn = Turn([[ONE, 0, 0], [0, ONE, 0], [0, 0, ONE]]);

    /// Turns about z first, then y, then x.
    pub fn z_y_x(angles: Short) -> Turn {
        Turn::about_z(angles.z).then_y(angles.y as i32).then_x(angles.x as i32)
    }

    /// Turns about z first, then x, then y.
    pub fn z_x_y(angles: Short) -> Turn {
        Turn::about_z(angles.z).then_x(angles.x as i32).then_y(angles.y as i32)
    }

    /// Turns about x first, then y, then z.
    pub fn x_y_z(angles: Short) -> Turn {
        let (s, c) = (sine(angles.x as i32) as i16, cosine(angles.x as i32) as i16);
        Turn([[ONE, 0, 0], [0, c, s.wrapping_neg()], [0, s, c]]).then_y(angles.y as i32).then_z(angles.z as i32)
    }

    fn about_z(angle: i16) -> Turn {
        let (s, c) = (sine(angle as i32) as i16, cosine(angle as i32) as i16);
        Turn([[c, s.wrapping_neg(), 0], [s, c, 0], [0, 0, ONE]])
    }

    /// Mixes two rows: the first loses, the second gains `s` parts of the other.
    fn mix(mut self, first: usize, second: usize, angle: i32) -> Turn {
        let (s, c) = (sine(angle), cosine(angle));
        for k in 0..3 {
            let (a, b) = (self.0[first][k], self.0[second][k]);
            self.0[first][k] = part(c, a).wrapping_sub(part(s, b));
            self.0[second][k] = part(c, b).wrapping_add(part(s, a));
        }
        self
    }

    pub fn then_x(self, angle: i32) -> Turn {
        self.mix(1, 2, angle)
    }

    pub fn then_y(self, angle: i32) -> Turn {
        self.mix(2, 0, angle)
    }

    pub fn then_z(self, angle: i32) -> Turn {
        self.mix(0, 1, angle)
    }

    /// Every column times its scale.
    pub fn scaled(mut self, scale: Point) -> Turn {
        for row in &mut self.0 {
            row[0] = part(scale.x, row[0]);
            row[1] = part(scale.y, row[1]);
            row[2] = part(scale.z, row[2]);
        }
        self
    }

    /// First `inner`, then this one.
    pub fn after(&self, inner: &Turn) -> Turn {
        let (a, b) = (&self.0, &inner.0);
        Turn(std::array::from_fn(|r| {
            std::array::from_fn(|c| {
                let sum = (0..3).fold(0i32, |sum, k| sum.wrapping_add(a[r][k] as i32 * b[k][c] as i32));
                (sum >> 12) as i16
            })
        }))
    }

    /// Turns a point.
    pub fn point(&self, p: Point) -> Point {
        let row = |r: &[i16; 3]| {
            (r[0] as i32).wrapping_mul(p.x).wrapping_add((r[1] as i32).wrapping_mul(p.y)).wrapping_add((r[2] as i32).wrapping_mul(p.z)) >> 12
        };
        Point::new(row(&self.0[0]), row(&self.0[1]), row(&self.0[2]))
    }

    /// Turns a short way into a long one.
    pub fn long(&self, v: Short) -> Point {
        self.point(v.point())
    }

    /// Turns a short way; the result keeps only its low halves.
    pub fn short(&self, v: Short) -> Short {
        self.long(v).short()
    }
}

/// A turn and a move: where a thing stands and how.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Placement {
    pub turn: Turn,
    pub at: Point,
}

impl Placement {
    /// The placement of a part inside this one, seen from outside.
    pub fn of_part(&self, part: &Placement) -> Placement {
        Placement { turn: self.turn.after(&part.turn), at: self.turn.point(part.at).plus(self.at) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sine_is_cut_towards_zero() {
        assert_eq!([sine(0), sine(1), sine(2), sine(4), sine(1024), sine(-1)], [0, 6, 12, 25, 4096, -6]);
        assert_eq!([cosine(0), cosine(1), cosine(-1), cosine(2048)], [4096, 4095, 4095, -4096]);
    }

    #[test]
    fn roots_and_angles() {
        assert_eq!([square_root(0), square_root(2), square_root(3), square_root(16), square_root(-1)], [0, 1, 2, 4, i32::MIN]);
        assert_eq!([angle_of(0, 0), angle_of(1, 0), angle_of(0, -1), angle_of(-1, 0), angle_of(5, 5)], [0, 1024, 2048, -1024, 512]);
    }

    #[test]
    fn a_quarter_turn_moves_the_axes() {
        let quarter = |t: Turn| [t.long(Short::new(ONE, 0, 0)), t.long(Short::new(0, ONE, 0)), t.long(Short::new(0, 0, ONE))].map(|p| [p.x, p.y, p.z]);
        assert_eq!(quarter(Turn::NONE.then_x(1024)), [[4096, 0, 0], [0, 0, 4096], [0, -4096, 0]]);
        assert_eq!(quarter(Turn::NONE.then_y(1024)), [[0, 0, -4096], [0, 4096, 0], [4096, 0, 0]]);
        assert_eq!(quarter(Turn::NONE.then_z(1024)), [[0, 4096, 0], [-4096, 0, 0], [0, 0, 4096]]);
    }

    #[test]
    fn rough_length_takes_the_longest_side() {
        assert_eq!(Point::new(3, -100, 5).rough_length(), 102);
        assert_eq!(Point::new(-8, 4, 40).rough_length(), 43);
    }

    #[test]
    fn a_part_of_a_turned_thing() {
        let whole = Placement { turn: Turn::NONE.then_y(1024), at: Point::new(10, 20, 30) };
        let part = Placement { turn: Turn::NONE, at: Point::new(100, 0, 0) };
        assert_eq!(whole.of_part(&part), Placement { turn: whole.turn, at: Point::new(10, 20, -70) });
    }
}
