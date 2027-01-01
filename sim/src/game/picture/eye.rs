//! From places in the level to places on the screen.
use super::super::maths::{Placement, Point, Turn};
use super::super::object::{placement, set_placement};
use super::owner::CORNER_COUNT;
use crate::mem::Mem;

/// Where the thing that is being drawn stands, seen from the camera.
pub const CURRENT: u32 = 0x4e5e60;
/// The same in floating point, as the transforms read it.
const FLOATS: u32 = 0x6ac220;
/// The store of finished corners, and where the running part's or room's corners begin.
const STORE: u32 = 0x73_4de0;
pub const CORNER_SIZE: u32 = 16;
pub const PART_CORNERS: u32 = 0x623688;
pub const ROOM_CORNERS: u32 = 0x7c6240;

pub const FARTHEST: u32 = 0x4efb48;
pub const NEAREST: u32 = 0x4efb38;
const FOCAL_LENGTH: u32 = 0x4efb30;

/// The picture's size: width in the low half, height in the high half.
pub const PICTURE_SIZE: u32 = 0x4efb4c;
/// The size the game's flat pictures are made for.
pub const FLAT_SIZE: u32 = 0x4efb58;

/// One with 12 bits behind the point, as a fraction. The original's number has only five digits.
const TWELVE_BITS: f32 = 0.00024414;

/// The current placement in floating point.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Eye {
    turn: [[f32; 3]; 3],
    at: [f32; 3],
}

/// Which two of the three products are added first. It decides the last bit.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Sum {
    XyFirst,
    YzFirst,
    XzFirst,
}

/// Shifts the corners of a counter to its place and gives them one distance.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Shift {
    x: f32,
    y: f32,
    z: u32,
}

/// The current placement, taken over from a placement in memory.
pub fn set_current(m: &mut Mem, from: u32) {
    // With the two bytes that belong to no number.
    m.move_bytes(CURRENT, from, 0x20);
}

pub fn set_current_to(m: &mut Mem, p: &Placement) {
    set_placement(m, CURRENT, p);
    // The two bytes that belong to no number: the original copies what its stack held.
    m.set_u16(CURRENT + 0x12, 0);
}

/// Puts a counter's part in front of the picture: turned half around, with its place as a shift on the screen.
/// `size` is the picture the place counts in: a narrower one than the whole picture keeps the counters together.
pub fn set_current_flat(m: &mut Mem, part: u32, size: (u32, u32)) {
    let p = placement(m, part);
    let stretch = Turn([[m.i16(0x4efb54), 0, 0], [0, m.i16(0x4efb56), 0], [0, 0, 0x1000]]).then_x(0x800);
    let turn = stretch.after(&p.turn);
    set_placement(m, CURRENT, &Placement { turn, at: Point::new(0, 0, p.at.z.wrapping_neg()) });
    m.set_f32(0x4efb6c, ((size.0 as i32).wrapping_mul(p.at.x) / 512) as f32);
    m.set_f32(0x4efb70, ((size.1 as i32).wrapping_mul(p.at.y) / -240) as f32);
    m.set_u8(0x4efb78, 1);
}

/// Shifts everything drawn from now on; three zeros end it.
pub fn set_shift(m: &mut Mem, x: f32, y: f32, z: f32) {
    m.set_f32(0x4efb6c, x);
    m.set_f32(0x4efb70, y);
    m.set_f32(0x4efb74, z);
    // Two zeros are enough if the first is one of them.
    m.set_u8(0x4efb78, !(x == 0.0 && (y == 0.0 || z == 0.0)) as u8);
}

impl Eye {
    /// Reads the current placement and leaves it in floating point for the transforms that follow.
    pub fn of_current(m: &mut Mem) -> Eye {
        let p = placement(m, CURRENT);
        let eye = Eye {
            turn: p.turn.0.map(|row| row.map(|n| (n as f64 * TWELVE_BITS as f64) as f32)),
            at: [p.at.x as f32, p.at.y as f32, p.at.z as f32],
        };
        for (i, v) in eye.turn.iter().flatten().chain(&eye.at).enumerate() {
            m.set_f32(FLOATS + 4 * i as u32, *v);
        }
        eye
    }

    fn load(m: &Mem) -> Eye {
        let f = |i: usize| m.f32(FLOATS + 4 * i as u32);
        Eye { turn: std::array::from_fn(|r| std::array::from_fn(|c| f(3 * r + c))), at: std::array::from_fn(|i| f(9 + i)) }
    }

    fn seen(&self, p: [f32; 3], sum: Sum) -> [f64; 3] {
        std::array::from_fn(|r| {
            let [x, y, z] = std::array::from_fn(|c| self.turn[r][c] as f64 * p[c] as f64);
            (match sum {
                Sum::XyFirst => x + y + z,
                Sum::YzFirst => y + z + x,
                Sum::XzFirst => x + z + y,
            }) + self.at[r] as f64
        })
    }
}

/// The lens and the edges of the screen.
struct Screen {
    focal_length: f64,
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
}

impl Screen {
    fn load(m: &Mem) -> Screen {
        Screen {
            focal_length: m.i32(FOCAL_LENGTH) as f64,
            left: m.f32(0x7bd968),
            right: m.f32(0x6225cc),
            top: m.f32(0x7c623c),
            bottom: m.f32(0x7c6238),
        }
    }

    /// How large a thing at this distance is. What lies in front is negative; behind the eye one is added, so that nothing is divided by 0.
    fn scale(&self, z: f64) -> f64 {
        self.focal_length / if z < 0.0 { -z } else { z + 1.0 }
    }

    /// Marks a corner that lies outside of the screen.
    fn mark(&self, m: &mut Mem, a: u32) {
        let (x, y) = (m.f32(a), m.f32(a + 4));
        let outside = x < self.left || self.right < x || y < self.top || self.bottom < y;
        m.set_u32(a + 12, 1 | if outside { OUTSIDE } else { 0 });
    }
}

/// Mark of a corner outside of the screen.
pub const OUTSIDE: u32 = 2;

fn floats(m: &Mem, a: u32) -> [f32; 3] {
    [m.f32(a), m.f32(a + 4), m.f32(a + 8)]
}

fn next_corner(m: &Mem) -> u32 {
    STORE.wrapping_add(m.u32(CORNER_COUNT).wrapping_mul(CORNER_SIZE))
}

/// The corners from here on belong to the next part.
pub fn begin_part(m: &mut Mem) {
    let a = next_corner(m);
    m.set_u32(PART_CORNERS, a);
}

/// The corners of a room's edges: portals and groups are judged by them. `mesh` holds their address and number.
pub fn room_corners(m: &mut Mem, mesh: u32) {
    let (eye, screen) = (Eye::load(m), Screen::load(m));
    let first = next_corner(m);
    let (points, count) = (m.u32(mesh), m.u32(mesh + 4));
    let filled = m.u32(CORNER_COUNT).wrapping_add(count);
    m.set_u32(CORNER_COUNT, filled);
    m.set_u32(PART_CORNERS, first);
    m.set_u32(ROOM_CORNERS, first);
    for i in 0..count {
        let a = first + i * CORNER_SIZE;
        let [x, y, z] = eye.seen(floats(m, points + 16 * i), Sum::YzFirst);
        m.set_f32(a + 8, z as f32);
        let scale = screen.scale(z);
        let across = scale * (x as f32) as f64;
        m.set_f32(a, across as f32);
        m.set_f32(a + 4, (scale * (y as f32) as f64) as f32);
        screen.mark(m, a);
        if across < screen.left as f64 {
            // The left edge is asked before the number is rounded.
            m.set_u32(a + 12, 1 | OUTSIDE);
        }
    }
}

/// A run of corners in a room's data, for the faces behind it.
pub fn run_of_corners(m: &mut Mem, count: u16, points: u32) {
    let (eye, screen) = (Eye::load(m), Screen::load(m));
    let first = next_corner(m);
    let filled = m.u32(CORNER_COUNT);
    m.set_u32(0x623680, 0x6236a0u32.wrapping_add(filled.wrapping_mul(16)));
    m.set_u32(PART_CORNERS, first);
    m.set_u32(CORNER_COUNT, filled.wrapping_add(count as u32));
    for i in 0..count as u32 {
        let a = first + i * CORNER_SIZE;
        let [x, y, z] = eye.seen(floats(m, points + 12 * i), Sum::XyFirst).map(|v| v as f32 as f64);
        m.set_f32(a + 8, z as f32);
        let scale = screen.scale(z);
        m.set_f32(a, (scale * x) as f32);
        m.set_f32(a + 4, (scale * y) as f32);
        screen.mark(m, a);
    }
}

/// The corners of a part. A corner two parts share lies in the middle between where each of them puts it. Gives their number.
pub fn part_corners(m: &mut Mem, part: u32) -> u32 {
    const SHARED: u32 = 0x8000;
    let eye = Eye::of_current(m);
    let screen = Screen::load(m);
    let shift = (m.u8(0x4efb78) != 0).then(|| Shift { x: m.f32(0x4efb6c), y: m.f32(0x4efb70), z: m.u32(0x4efb74) });
    let mesh = m.u32(part + 0x14);
    let (points, count) = (m.u32(mesh), m.u32(mesh + 4));
    if crate::otlog::enabled() {
        crate::otlog::note_part_vertices(m, part);
    }
    let base = m.u32(PART_CORNERS);
    let mut own = 0;
    for i in 0..count {
        let p = points + 16 * i;
        let number = m.u32(p + 12);
        let a = base.wrapping_add((number & 0x7fff) * CORNER_SIZE);
        let [x, y, z] = eye.seen(floats(m, p), Sum::XzFirst);
        m.set_f32(a + 8, z as f32);
        let scale = screen.scale(z);
        let (mut x, mut y) = (scale * (x as f32) as f64, scale * (y as f32) as f64);
        if number & SHARED == 0 {
            own += 1;
            (x, y) = (x as f32 as f64, y as f32 as f64);
            if let Some(s) = shift {
                (x, y) = (s.x as f64 + x, s.y as f64 + y);
            }
        } else {
            (x, y) = (x + m.f32(a) as f64, y + m.f32(a + 4) as f64);
            if let Some(s) = shift {
                (x, y) = (x + s.x as f64, y + s.y as f64);
            }
            (x, y) = (x * 0.5, y * 0.5);
        }
        if let Some(s) = shift {
            m.set_u32(a + 8, s.z);
        }
        m.set_f32(a, x as f32);
        m.set_f32(a + 4, y as f32);
        screen.mark(m, a);
    }
    let filled = m.u32(CORNER_COUNT).wrapping_add(own);
    m.set_u32(CORNER_COUNT, filled);
    count
}

/// Keeps room for the corners of a part that is not shown, so that the parts behind it find theirs.
pub fn skip_part_corners(m: &mut Mem, part: u32) {
    let mesh = m.u32(part + 0x14);
    let (points, count) = (m.u32(mesh), m.u32(mesh + 4));
    let own = (0..count).filter(|i| m.u32(points + 16 * i + 12) & 0x8000 == 0).count() as u32;
    let filled = m.u32(CORNER_COUNT).wrapping_add(own);
    m.set_u32(CORNER_COUNT, filled);
}

/// How far one sees, and the fog in front of it.
pub mod distance {
    use super::super::super::better;
    use crate::mem::Mem;
    use std::cell::Cell;

    thread_local! {
        /// Nothing is added to the distances of the level's data, neither by the player's setting nor by Modern.
        static PLAIN: Cell<bool> = const { Cell::new(false) };
    }

    /// From here on one sees as far as the level itself says, with its fog.
    pub fn begin_plain(m: &mut Mem) {
        PLAIN.set(true);
        forget(m);
    }

    pub fn end_plain(m: &mut Mem) {
        PLAIN.set(false);
        forget(m);
    }

    /// Of the last room or thing, in fours.
    const OF_LAST: u32 = 0x4b1ab0;

    /// The distance of the counters and of what lies behind everything. For them nobody looks farther, and they have the corners' fog.
    const OF_NO_PLACE: i32 = 0xfffc;
    /// Every corner is nearer than this.
    const NO_FOG_AT_CORNERS: f32 = -3.0e38;

    /// Sets the distance of a room or a thing if it is another one than before.
    pub fn change_to(m: &mut Mem, fours: u16) {
        if fours as i32 != m.i16(OF_LAST) as i32 {
            m.set_u16(OF_LAST, fours);
            set(m, (fours as i32) << 2);
        }
    }

    /// The next room sets its distance, whether it is another one or not.
    pub fn forget(m: &mut Mem) {
        m.set_u16(OF_LAST, 0xffff);
    }

    /// The original adds a bonus by its detail setting and stops at 65,535. Modern looks farther from there, where it makes the fog itself.
    pub fn set(m: &mut Mem, distance: i32) {
        let is_plain = PLAIN.get();
        let better = Some(better::now()).filter(|b| b.fog_by_dots && distance != OF_NO_PLACE && !is_plain);
        let distance = if is_plain { distance } else { with_detail(m, distance) };
        let distance = better.map_or(distance, |b| farther(distance, b.sight));
        let d = distance as f32;
        m.set_i32(0x4efb40, distance);
        m.set_f32(0x4efb44, d);
        m.set_f32(super::FARTHEST, distance.wrapping_neg() as f32);
        // The last quarter of the way is fog.
        m.set_f32(0x4efb68, d);
        m.set_f32(FOG_BEGINS, if better.is_some() { NO_FOG_AT_CORNERS } else { (d as f64 * -0.75) as f32 });
        m.set_f32(0x4efb64, (1.0 / (d as f64 * 0.25)) as f32);
    }

    /// A quarter of how far one sees in the level where its rooms do not say it themselves.
    const OF_LEVEL: u32 = 0x4b38a0;

    fn with_detail(m: &Mem, distance: i32) -> i32 {
        const DETAIL: u32 = 0x9ca83c;
        let detail = m.i32(DETAIL);
        if (0..3).contains(&detail) {
            distance.wrapping_add((detail * 9 / 2).wrapping_mul(m.u16(OF_LEVEL) as i32)).min(0xffff)
        } else {
            distance
        }
    }

    /// Where the fog ends that the renderer makes: the same for all rooms of the level, so that it does not jump at a door.
    pub fn of_level(m: &Mem) -> i32 {
        farther(with_detail(m, 4 * m.u16(OF_LEVEL) as i32), better::now().sight)
    }

    fn farther(distance: i32, sight: i32) -> i32 {
        const FARTHEST: f64 = 200_000.0;
        if sight == 100 { distance } else { (distance as f64 * sight as f64 / 100.0).min(FARTHEST) as i32 }
    }

    /// Corners farther than this are in the fog. Distances are negative.
    pub const FOG_BEGINS: u32 = 0x4efb60;

    /// How much of a corner is left in the fog; none = outside of it.
    pub struct Fog {
        begins: f32,
        farthest: f32,
        end: f32,
        slope: f32,
    }

    impl Fog {
        pub fn load(m: &Mem) -> Fog {
            Fog { begins: m.f32(FOG_BEGINS), farthest: m.f32(super::FARTHEST), end: m.f32(0x4efb68), slope: m.f32(0x4efb64) }
        }

        pub fn left_at(&self, z: f32) -> Option<f32> {
            if self.begins <= z {
                None
            } else if self.farthest <= z {
                Some(((self.end as f64 + z as f64) * self.slope as f64) as f32)
            } else {
                Some(0.0)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn memory() -> Mem {
        let mut m = Mem::default();
        for (a, n) in [(0x4b1000, 0x3000), (0x4e5000, 0xb000), (0x623000, 0x1000), (0x622000, 0x1000), (0x6ac000, 0x1000), (0x734000, 0x2000), (0x7bd000, 0x1000), (0x7c6000, 0x1000), (0x9ca000, 0x1000), (0x10_0000, 0x1000)] {
            m.add(a, vec![0; n]);
        }
        m.set_i32(FOCAL_LENGTH, 256);
        for (a, v) in [(0x7bd968, -160.0), (0x6225cc, 160.0), (0x7c623c, -120.0), (0x7c6238, 120.0)] {
            m.set_f32(a, v);
        }
        m
    }

    /// A part with the given corners; `Some(n)` shares corner n of the part before.
    fn part(m: &mut Mem, corners: &[([f32; 3], u32)]) -> u32 {
        let (part, mesh, points) = (0x10_0000, 0x10_0100, 0x10_0200);
        m.set_u32(part + 0x14, mesh);
        m.set_u32(mesh, points);
        m.set_u32(mesh + 4, corners.len() as u32);
        for (i, (p, number)) in corners.iter().enumerate() {
            for k in 0..3 {
                m.set_f32(points + 16 * i as u32 + 4 * k as u32, p[k]);
            }
            m.set_u32(points + 16 * i as u32 + 12, *number);
        }
        part
    }

    #[test]
    fn a_corner_in_front_lands_on_the_screen() {
        let mut m = memory();
        set_current_to(&mut m, &Placement { turn: Turn::NONE, at: Point::new(0, 0, -512) });
        begin_part(&mut m);
        let p = part(&mut m, &[([100.0, -50.0, 0.0], 0), ([400.0, 0.0, 0.0], 1)]);
        assert_eq!(part_corners(&mut m, p), 2);
        // 4096 * 0.00024414 is a little less than one.
        assert!((m.f32(STORE) - 50.0).abs() < 0.01 && (m.f32(STORE + 4) + 25.0).abs() < 0.01);
        assert_eq!((m.f32(STORE + 8), m.u32(STORE + 12), m.u32(STORE + 28)), (-512.0, 1, 1 | OUTSIDE));
        assert_eq!(m.u32(CORNER_COUNT), 2);
    }

    #[test]
    fn a_shared_corner_lies_in_the_middle() {
        let mut m = memory();
        set_current_to(&mut m, &Placement { turn: Turn::NONE, at: Point::new(0, 0, -256) });
        begin_part(&mut m);
        m.set_f32(STORE, 10.0);
        m.set_f32(STORE + 4, 20.0);
        let p = part(&mut m, &[([0.0, 0.0, 0.0], 0x8000)]);
        part_corners(&mut m, p);
        assert_eq!((m.f32(STORE), m.f32(STORE + 4), m.u32(CORNER_COUNT)), (5.0, 10.0, 0));
    }

    #[test]
    fn the_last_quarter_is_fog() {
        let mut m = memory();
        m.set_i32(0x9ca83c, -1);
        distance::set(&mut m, 4000);
        let fog = distance::Fog::load(&m);
        assert_eq!([fog.left_at(-2999.0), fog.left_at(-3000.0), fog.left_at(-3500.0), fog.left_at(-4001.0)], [None, None, Some(0.5), Some(0.0)]);
        m.set_i32(0x9ca83c, 2);
        m.set_u16(0x4b38a0, 100);
        distance::set(&mut m, 4000);
        assert_eq!(m.i32(0x4efb40), 4900);
        distance::begin_plain(&mut m);
        distance::change_to(&mut m, 1000);
        assert_eq!(m.i32(0x4efb40), 4000, "without the setting");
        distance::end_plain(&mut m);
        distance::change_to(&mut m, 1000);
        assert_eq!(m.i32(0x4efb40), 4900, "the same distance again, but with it");
        distance::set(&mut m, 65_000);
        assert_eq!(m.i32(0x4efb40), 0xffff);
    }
}
