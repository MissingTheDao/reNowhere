//! The floor of a level: rooms laid out in tiles, each tile in 8 by 8 small squares with a height of its own.
//! `ground_at` asks for one place, `walk` follows a way and stops at walls and edges.
use super::maths::{square_root, Point};
use super::object::view;
use crate::mem::Mem;

/// Side of a tile and of a small square.
const TILE: i32 = 0x140;
const SQUARE: i32 = 0x28;
const SQUARES: i32 = 8;

/// Two heights are none: a hole (things fall through) and a wall.
const HOLE: i16 = 0x7e;
const WALL: i16 = 0x7f;
/// A way goes up at most this far from where it began.
const HIGHEST_STEP: i32 = 100;

/// Bits of `Ground::marks`.
pub mod mark {
    pub const NO_FLOOR: u16 = 1;
    pub const FLOOR: u16 = 2;
    pub const BLOCKED: u16 = 4;
    pub const HOLE: u16 = 8;
    /// stopped on a slanting way: the two directions have to be tried one by one
    pub const TRY_EACH: u16 = 0x10;
    /// the level's data has the height with the other sign, which marks a special slope
    pub const SPECIAL: u16 = 0x20;
}

const ROOMS: u32 = 60;
const FIRST_OF_ROOM: u32 = 0x4b3c60;
const COUNT: u32 = 0x4b3d74;
const FIRST: u32 = 0x4b3da0;
const SIZE: u32 = 0x44;

view! {
    /// One rectangle of floor in the level's data. A room has one or more, one after the other.
    Record {
        room, set_room: u16 at 0x00;
        squares_address, set_squares_address: u32 at 0x20;
        tiles_address, set_tiles_address: u32 at 0x1c;
    }
}

/// A rectangle of floor, read from its record.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Floor {
    pub record: Record,
    pub room: u16,
    /// height of one step of the squares
    scale: u16,
    tiles_per_row: u16,
    width: u16,
    depth: u16,
    x: i32,
    z: i32,
    pub top: i32,
    pub ceiling: i32,
    tiles: u32,
    squares: u32,
}

impl Floor {
    fn read(m: &Mem, record: Record) -> Floor {
        let a = record.0;
        Floor {
            record,
            room: m.u16(a),
            scale: m.u16(a + 2),
            tiles_per_row: m.u16(a + 4),
            width: m.u16(a + 8),
            depth: m.u16(a + 10),
            x: m.i32(a + 0xc),
            z: m.i32(a + 0x10),
            top: m.i32(a + 0x14),
            ceiling: m.i32(a + 0x18),
            tiles: m.u32(a + 0x1c),
            squares: m.u32(a + 0x20),
        }
    }

    fn covers(&self, x: i32, z: i32) -> bool {
        self.x <= x && x < self.x.wrapping_add(self.width as i32) && self.z <= z && z < self.z.wrapping_add(self.depth as i32)
    }

    fn holds(&self, p: Point) -> bool {
        p.y <= self.top && self.ceiling < p.y && self.covers(p.x, p.z)
    }

    /// The tile at a place: its surface (four bits) and its number.
    fn tile(&self, m: &Mem, x: i32, z: i32) -> Tile {
        let index = (x.wrapping_sub(self.x) / TILE).wrapping_add((z.wrapping_sub(self.z) / TILE).wrapping_mul(self.tiles_per_row as i32));
        let t = m.u16(self.tiles.wrapping_add((index as u32).wrapping_mul(2)));
        Tile { surface: t & 0xf000, squares: self.squares.wrapping_add((t & 0xfff) as u32 * (SQUARES * SQUARES) as u32) }
    }

    /// Height of a step of the squares in the level's measure.
    fn height(&self, steps: i16) -> i16 {
        (self.scale as i16).wrapping_mul(steps)
    }
}

#[derive(Clone, Copy)]
struct Tile {
    surface: u16,
    squares: u32,
}

impl Tile {
    /// The height as the data has it, at a place inside the tile.
    fn square(&self, m: &Mem, x: i32, z: i32) -> i16 {
        m.u8(self.squares.wrapping_add((x / SQUARE + z / SQUARE * SQUARES) as u32)) as i8 as i16
    }
}

/// The floor under or around a place. `room` is where to look first; negative = nowhere in particular.
pub fn find_floor(m: &Mem, p: Point, room: i16) -> Option<Floor> {
    let first = if room < 0 { 0 } else { m.u32(FIRST_OF_ROOM + 4 * room as u32) };
    if first != 0 {
        let mut r = Record(first);
        loop {
            let floor = Floor::read(m, r);
            if floor.holds(p) {
                return Some(floor);
            }
            r = Record(r.0 + SIZE);
            if r.room(m) as i32 != room as i32 {
                break;
            }
        }
    }
    let all = m.u32(FIRST);
    (0..m.i32(COUNT).max(0) as u32).map(|i| Floor::read(m, Record(all + i * SIZE))).find(|f| f.holds(p))
}

/// Takes the floors of a level just loaded: notes the first of each room and turns the places inside the pack into addresses.
pub fn set_up(m: &mut Mem, pack: u32) {
    for room in 0..ROOMS {
        m.set_u32(FIRST_OF_ROOM + 4 * room, 0);
    }
    let count = m.i32(pack);
    m.set_i32(COUNT, count);
    m.set_u32(FIRST, pack + 4);
    for i in 0..count.max(0) as u32 {
        let r = Record(pack + 4 + i * SIZE);
        let room = r.room(m) as u32;
        assert!(room < ROOMS, "the level names room {room}, but there are only {ROOMS}");
        if m.u32(FIRST_OF_ROOM + 4 * room) == 0 {
            m.set_u32(FIRST_OF_ROOM + 4 * room, r.0);
        }
        let (tiles, squares) = (r.tiles_address(m), r.squares_address(m));
        r.set_tiles_address(m, tiles.wrapping_add(pack));
        r.set_squares_address(m, squares.wrapping_add(pack));
    }
}

/// What a place or a way found. The caller's old answer goes in: its room is the hint, and what a question does not
/// answer keeps its old value.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Ground {
    /// The height a way began with, in steps; 1 without a floor.
    pub first: i16,
    pub marks: u16,
    /// slope one square before the end, and at the end
    pub before: i16,
    pub slope: i16,
    pub surface: u16,
    pub room: i16,
    /// only `walk` tells it
    pub ceiling: i32,
    /// height with the slope; only `ground_at` tells it
    pub height: i32,
    pub floor: Option<Found>,
}

/// Which floor was found, and where the original kept what it knew of it (generated code still reads it there).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Found {
    Record(Record),
    /// the first or the second of the two floors a way remembers
    Remembered(usize, Record),
}

impl Ground {
    pub fn in_room(room: i16) -> Ground {
        Ground { first: 0, marks: 0, before: 0, slope: 0, surface: 0, room, ceiling: 0, height: 0, floor: None }
    }

    pub fn has(&self, mark: u16) -> bool {
        self.marks & mark != 0
    }

    /// Nothing but a hole, or nothing at all.
    pub fn open_below(&self) -> bool {
        self.marks == mark::HOLE || self.marks == mark::NO_FLOOR
    }

    fn nowhere(&mut self) {
        *self = Ground { first: 1, marks: mark::NO_FLOOR, before: 0, slope: 0, surface: 0, room: -1, floor: None, ..*self };
    }

    fn flat(&mut self, marks: u16) {
        self.marks = marks;
        self.before = 0;
        self.slope = 0;
    }
}

/// Steps below the floor's top, and the mark of a height with the other sign.
fn steps_of(square: i16) -> (i16, u16) {
    if square > 0 { (-square, mark::SPECIAL) } else { (square, 0) }
}

/// Asks for the ground at a place and puts the place on the floor's top.
pub fn ground_at(m: &Mem, p: &mut Point, g: &mut Ground) {
    let Some(floor) = find_floor(m, *p, g.room) else { return g.nowhere() };
    let tile = floor.tile(m, p.x, p.z);
    let square = tile.square(m, p.x % TILE, p.z % TILE);
    g.surface = tile.surface;
    p.y = floor.top;
    g.room = floor.room as i16;
    g.floor = Some(Found::Record(floor.record));
    g.height = floor.top;
    g.first = 0;
    match square {
        HOLE => g.flat(mark::HOLE),
        WALL => g.flat(mark::FLOOR | mark::BLOCKED),
        _ => {
            let (steps, special) = steps_of(square);
            g.first = square;
            g.marks = mark::FLOOR | special;
            g.slope = floor.height(steps);
            g.before = g.slope;
            g.height = floor.top.wrapping_add(g.slope as i32);
        }
    }
}

/// The heights a way has passed, with the floor each belongs to. Room for 15: then the last four move to the front.
struct Passed {
    squares: [i16; 16],
    floors: [usize; 16],
    last: usize,
}

impl Passed {
    fn new() -> Passed {
        Passed { squares: [0; 16], floors: [0; 16], last: 0 }
    }

    fn add(&mut self, square: i16, floor: usize) {
        self.last += 1;
        self.squares[self.last] = square;
        self.floors[self.last] = floor;
        if self.last == 15 {
            self.squares.copy_within(12..16, 0);
            self.floors.copy_within(12..16, 0);
            self.last = 3;
        }
    }

    fn one_before(&self) -> usize {
        self.last.saturating_sub(1)
    }
}

/// How a way crosses the lines of a grid in one direction.
#[derive(Clone, Copy)]
struct Lines {
    /// from one line to the next, with the sign of the way
    step: i32,
    /// the next line
    next: i32,
}

impl Lines {
    /// The line after `from` on a way in direction `way`; on the way back it is the last place before the line.
    fn after(from: i32, way: i32, width: i32) -> Lines {
        let line = from - from % width;
        if way > 0 { Lines { step: width, next: line + width } } else { Lines { step: -width, next: line - 1 } }
    }

    fn pass(&mut self) -> i32 {
        let line = self.next;
        self.next += self.step;
        line
    }
}

/// `goal` lies further in direction `way` than `now`.
fn before_goal(way: i32, gone: i16) -> bool {
    if way < 1 { way < gone as i32 } else { (gone as i32) < way }
}

/// The steps of a way over the lines of a grid. A slanting way takes the line that is nearer; its places come from the
/// line's own direction, cut to 12 bits, so they drift a little, as in the original.
struct Crossing {
    x: Lines,
    z: Lines,
    /// where the way meets the next line of each direction
    at_x: (i32, i32),
    at_z: (i32, i32),
    slope: Slope,
}

#[derive(Clone, Copy)]
struct Slope {
    /// z for one x and x for one z, with 12 bits behind the point; none on a straight way
    z_per_x: i32,
    x_per_z: i32,
}

impl Crossing {
    fn new((x, z): (i32, i32), way: Point, slope: Slope, width: i32) -> Crossing {
        let (lx, lz) = (Lines::after(x, way.x, width), Lines::after(z, way.z, width));
        Crossing {
            x: lx,
            z: lz,
            at_x: (lx.next, (lx.next.wrapping_sub(x).wrapping_mul(slope.z_per_x) >> 12).wrapping_add(z)),
            at_z: ((lz.next.wrapping_sub(z).wrapping_mul(slope.x_per_z) >> 12).wrapping_add(x), lz.next),
            slope,
        }
    }

    /// From `(x, z)` the next line is one of the z direction.
    fn z_is_nearer(&self, (x, z): (i32, i32)) -> bool {
        let far = |(a, b): (i32, i32)| {
            let (dx, dz) = (x.wrapping_sub(a), z.wrapping_sub(b));
            square_root(dx.wrapping_mul(dx).wrapping_add(dz.wrapping_mul(dz)))
        };
        far(self.at_z) < far(self.at_x)
    }

    fn pass_x(&mut self) -> (i32, i32) {
        let here = self.at_x;
        self.x.pass();
        self.at_x = (self.x.next, (self.slope.z_per_x.wrapping_mul(self.x.step) >> 12).wrapping_add(here.1));
        here
    }

    fn pass_z(&mut self) -> (i32, i32) {
        let here = self.at_z;
        self.z.pass();
        self.at_z = (here.0.wrapping_add(self.slope.x_per_z.wrapping_mul(self.z.step) >> 12), self.z.next);
        here
    }
}

/// The way, or the shorter one when a wall was met.
fn shorter(way: i32, gone: i32) -> i32 {
    if way < 1 { way.max(gone) } else { way.min(gone) }
}

/// A line can lie behind the goal: then back to the goal itself.
fn back_to_goal(inner: i32, base: i32, start: i32, way: i32) -> i32 {
    let goal = start.wrapping_add(way) as i16 as i32;
    let here = base.wrapping_add(inner) as i16 as i32;
    let beyond = if way < 0 { here < goal } else { goal < here };
    if beyond { inner + goal - here } else { inner }
}

impl Ground {
    fn end_on(&mut self, passed: &Passed, floor: &Floor, slot: Option<usize>) {
        self.first = passed.squares[0];
        self.room = floor.room as i16;
        self.ceiling = floor.ceiling;
        self.floor = slot.map(|k| Found::Remembered(k, floor.record));
    }
}

/// The way was not longer than nothing: the ground at the place itself.
fn stand(m: &Mem, from: &mut Point, floor: &Floor, g: &mut Ground) {
    let tile = floor.tile(m, from.x, from.z);
    let square = tile.square(m, from.x % TILE, from.z % TILE);
    from.y = floor.top;
    g.surface = tile.surface;
    g.first = 0;
    g.room = floor.room as i16;
    g.ceiling = floor.ceiling;
    g.floor = Some(Found::Record(floor.record));
    match square {
        HOLE => g.flat(mark::HOLE),
        WALL => g.flat(mark::FLOOR | mark::BLOCKED),
        _ => {
            let (steps, special) = steps_of(square);
            g.marks = mark::FLOOR | special;
            g.slope = floor.height(steps);
            g.before = g.slope;
        }
    }
}

/// The way ended where it should.
fn arrived(passed: &Passed, floor: &Floor, g: &mut Ground) {
    let square = passed.squares[passed.last];
    if square == HOLE {
        g.flat(mark::HOLE);
    } else {
        let before = passed.squares[passed.one_before()];
        let (steps, special) = steps_of(square);
        g.marks = special | if before == HOLE { mark::HOLE } else { mark::FLOOR };
        g.before = floor.height(if before == HOLE { 0 } else { steps_of(before).0 });
        g.slope = floor.height(steps);
    }
    g.end_on(passed, floor, Some(passed.floors[passed.last]));
}

/// A wall or a high step ended the way.
fn blocked(passed: &Passed, floor: &Floor, slanting: bool, g: &mut Ground) {
    let square = passed.squares[passed.last];
    let (steps, special) = if square == HOLE { (0, 0) } else { steps_of(square) };
    g.marks = mark::BLOCKED | special | if square == HOLE { mark::HOLE } else { mark::FLOOR } | if slanting { mark::TRY_EACH } else { 0 };
    g.slope = floor.height(steps);
    g.before = g.slope;
    g.end_on(passed, floor, Some(passed.floors[passed.last]));
}

/// The way led off the floor.
fn left(passed: &Passed, floor: &Floor, along_x: bool, g: &mut Ground) {
    let (before, square) = (passed.squares[passed.one_before()], passed.squares[passed.last]);
    let hole = before == HOLE || square == HOLE;
    // Only a way along x tells of a hole at the edge; the original forgot the others.
    g.marks = if hole && along_x { mark::HOLE } else { mark::FLOOR };
    let steps = |s: i16| if s == HOLE { (0, 0) } else { steps_of(s) };
    let (end, special) = steps(square);
    g.marks |= special;
    g.before = floor.height(steps(before).0);
    g.slope = floor.height(end);
    g.end_on(passed, floor, None);
}

/// Follows `way` across the floor from `from`, 40 units at a time. A wall or a step of more than 100 upwards stops it, and `way`
/// is cut to what was gone. `from` is put on the top of the floor where the way ends. `way.y` does not count. False: the way left the
/// floor, or never was on one.
pub fn walk(m: &Mem, from: &mut Point, way: &mut Point, g: &mut Ground) -> bool {
    let start = *from;
    let Some(mut floor) = find_floor(m, start, g.room) else {
        g.nowhere();
        return false;
    };
    let mut floors = [Some(floor), None];
    if way.x == 0 && way.z == 0 {
        stand(m, from, &floor, g);
        return true;
    }

    let mut on = 0;
    let mut passed = Passed::new();
    // the last place without a wall, and how far it is from the start
    let mut last = start;
    let (mut gone_x, mut gone_z) = (0i16, 0i16);
    let along_x = way.x != 0;
    let slanting = along_x && way.z != 0;
    let slope = if slanting {
        Slope { z_per_x: way.z.wrapping_shl(12).wrapping_div(way.x), x_per_z: way.x.wrapping_shl(12).wrapping_div(way.z) }
    } else {
        Slope { z_per_x: 0, x_per_z: 0 }
    };
    let mut tiles = Crossing::new((start.x, start.z), *way, slope, TILE);
    let mut at = (start.x, start.z);
    loop {
        if !floor.covers(at.0, at.1) {
            let Some(next) = find_floor(m, Point::new(at.0, start.y, at.1), g.room) else {
                from.y = floor.top;
                *way = Point::new(last.x.wrapping_sub(start.x), way.y, last.z.wrapping_sub(start.z));
                left(&passed, &floor, !slanting && along_x, g);
                return false;
            };
            floor = next;
            // Only two floors are remembered: a third one takes the place of the second, also for the heights passed there.
            on = 1;
            floors[1] = Some(next);
        }
        let tile = floor.tile(m, at.0, at.1);
        g.surface = tile.surface;
        let mut inner = (at.0 % TILE, at.1 % TILE);
        let base = (at.0 - inner.0, at.1 - inner.1);
        let mut squares = Crossing::new(inner, *way, slope, SQUARE);
        loop {
            let square = tile.square(m, inner.0, inner.1);
            passed.add(square, on);
            let height = (if square == HOLE { 0 } else if square < HOLE { steps_of(square).0 } else { square }) as i32;
            let too_high = height.wrapping_mul(floor.scale as i32).wrapping_add(floor.top).wrapping_sub(start.y) < -HIGHEST_STEP;
            if square == WALL && passed.last > 1 || too_high {
                passed.last = passed.one_before();
                let end = floors[passed.floors[passed.last]].unwrap();
                from.y = end.top;
                way.x = shorter(way.x, last.x.wrapping_sub(start.x));
                way.z = shorter(way.z, last.z.wrapping_sub(start.z));
                blocked(&passed, &end, slanting, g);
                return true;
            }
            last.x = base.0.wrapping_add(inner.0);
            last.z = base.1.wrapping_add(inner.1);
            gone_x = last.x.wrapping_sub(start.x) as i16;
            gone_z = last.z.wrapping_sub(start.z) as i16;
            if slanting {
                if squares.z_is_nearer(inner) {
                    if before_goal(way.z, gone_z) { inner = squares.pass_z() } else { gone_x = way.x as i16 }
                } else if before_goal(way.x, gone_x) {
                    inner = squares.pass_x()
                } else {
                    gone_z = way.z as i16
                }
                inner.0 = back_to_goal(inner.0, base.0, start.x, way.x);
                inner.1 = back_to_goal(inner.1, base.1, start.z, way.z);
            } else if along_x {
                inner.0 = squares.x.pass();
            } else {
                inner.1 = squares.z.pass();
            }
            let outside = !(0..TILE).contains(&inner.0) || !(0..TILE).contains(&inner.1);
            if outside || !before_goal(way.x, gone_x) && !before_goal(way.z, gone_z) {
                break;
            }
        }
        if slanting {
            at = if tiles.z_is_nearer((start.x, start.z)) { tiles.pass_z() } else { tiles.pass_x() };
        } else if along_x {
            at.0 = tiles.x.pass();
        } else {
            at.1 = tiles.z.pass();
        }
        if !before_goal(way.x, gone_x) && !before_goal(way.z, gone_z) {
            let end = floors[passed.floors[passed.last]].unwrap();
            from.y = end.top;
            arrived(&passed, &end, g);
            return true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PACK: u32 = 0x10_0000;

    /// Two rooms of three by three tiles side by side along x; `squares` can change single squares of the first tile's grid.
    fn level(change: &[(u32, i8)]) -> Mem {
        let mut m = Mem::default();
        m.add(0x4b3000, vec![0; 0x1000]);
        m.add(PACK, vec![0; 0x1000]);
        m.set_i32(PACK, 2);
        for (i, (room, x)) in [(3u16, 0i32), (4, 960)].into_iter().enumerate() {
            let a = PACK + 4 + i as u32 * SIZE;
            for (at, v) in [(0, room), (2, 10), (4, 3), (6, 3), (8, 960), (10, 960)] {
                m.set_u16(a + at, v);
            }
            for (at, v) in [(0xc, x), (0x10, 0), (0x14, 0), (0x18, -500), (0x1c, 0x200), (0x20, 0x300)] {
                m.set_i32(a + at, v);
            }
        }
        m.set_u16(PACK + 0x200 + 2, 0x2001); // the second tile of the first row: surface 2, the second grid
        for &(k, v) in change {
            m.set_u8(PACK + 0x300 + k, v as u8);
        }
        set_up(&mut m, PACK);
        m
    }

    fn go(m: &Mem, from: (i32, i32), way: (i32, i32)) -> (bool, Point, Ground) {
        let (mut p, mut w, mut g) = (Point::new(from.0, -5, from.1), Point::new(way.0, 0, way.1), Ground::in_room(3));
        let r = walk(m, &mut p, &mut w, &mut g);
        assert_eq!(p.y, 0);
        (r, w, g)
    }

    #[test]
    fn asks_for_a_place() {
        let m = level(&[(64 + 9, -7), (64 + 10, 7), (64 + 11, HOLE as i8), (64 + 12, WALL as i8)]);
        let ask = |x, z| {
            let (mut p, mut g) = (Point::new(x, -5, z), Ground::in_room(-1));
            ground_at(&m, &mut p, &mut g);
            (g.marks, g.slope, g.room, g.surface, p.y)
        };
        assert_eq!(ask(320 + 40, 40), (mark::FLOOR, -70, 3, 0x2000, 0));
        assert_eq!(ask(320 + 80, 40), (mark::FLOOR | mark::SPECIAL, -70, 3, 0x2000, 0));
        assert_eq!(ask(320 + 120, 40), (mark::HOLE, 0, 3, 0x2000, 0));
        assert_eq!(ask(320 + 160, 40), (mark::FLOOR | mark::BLOCKED, 0, 3, 0x2000, 0));
        assert_eq!(ask(1000, 40), (mark::FLOOR, 0, 4, 0, 0));
        assert_eq!(ask(-1, 40), (mark::NO_FLOOR, 0, -1, 0, -5));
    }

    #[test]
    fn free_ways_keep_their_length() {
        let m = level(&[]);
        for way in [(100, 0), (-100, 0), (0, 300), (0, -40), (70, 90), (-350, 20), (330, -330), (900, 0)] {
            let (r, w, g) = go(&m, (500, 500), way);
            assert!(r, "{way:?} {w:?} {g:?}");
            assert_eq!((w.x, w.z, g.marks), (way.0, way.1, mark::FLOOR), "{way:?}");
        }
    }

    #[test]
    fn a_wall_stops() {
        // the squares x 400..440 of the first row of tiles are wall
        let wall: Vec<(u32, i8)> = (0..8).map(|z| (64 + 8 * z + 2, WALL as i8)).collect();
        let m = level(&wall);
        let (_, w, g) = go(&m, (330, 100), (200, 0));
        assert_eq!((w.x, w.z, g.marks), (30, 0, mark::FLOOR | mark::BLOCKED));
        let (_, w, g) = go(&m, (500, 100), (-200, 0));
        // to the last place it asked about on the way there
        assert_eq!((w.x, w.z, g.marks), (-21, 0, mark::FLOOR | mark::BLOCKED));
        let (_, w, g) = go(&m, (330, 100), (200, 30));
        assert!(g.has(mark::TRY_EACH) && w.x < 70 && w.x > 0, "{w:?}");
    }

    #[test]
    fn a_way_leaves_the_floor_or_changes_the_room() {
        let m = level(&[]);
        let (r, w, g) = go(&m, (900, 500), (100, 0));
        assert_eq!((r, w.x, g.room, matches!(g.floor, Some(Found::Remembered(1, _)))), (true, 100, 4, true));
        let (r, w, g) = go(&m, (30, 500), (-100, 0));
        assert_eq!((r, w.x, g.room, g.floor), (false, 0, 3, None));
    }

    #[test]
    fn standing_still_asks_for_the_place() {
        let m = level(&[(64 + 9, -7)]);
        let (_, _, g) = go(&m, (360, 40), (0, 0));
        assert_eq!((g.slope, g.marks), (-70, mark::FLOOR));
    }
}
