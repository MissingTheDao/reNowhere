//! The rooms: beginning with the one the camera is in, through every door that is seen, into the next.
use super::super::object::{view, Object};
use super::super::{better, World};
use super::crowding;
use super::eye::{self, distance, Eye, CORNER_SIZE, FARTHEST, NEAREST, PICTURE_SIZE, ROOM_CORNERS};
use super::faces::{format, make, Window, NEXT};
use super::owner::{self, Maker};
use super::placing::seen;
use crate::mem::Mem;

/// The rooms of this picture in the order they were found.
const FOUND: u32 = 0x4b3460;
const FOUND_COUNT: u32 = 0x4b39dc;
const FOUND_MOST: u32 = 24;
/// Rooms a script has hidden.
const HIDDEN: u32 = 0x4b2480;
const HIDDEN_COUNT: u32 = 0x4b39de;
const ROOM_PARTS: u32 = 0x4b37a0;

view! {
    /// One of the rooms found.
    Found {
        room, set_room: i16 at 0x00;
        marks, set_marks: u16 at 0x02;
        left, set_left: i32 at 0x04;
        right, set_right: i32 at 0x08;
        top, set_top: i32 at 0x0c;
        bottom, set_bottom: i32 at 0x10;
    }
}

/// Marks of `Found`.
mod found {
    /// too many doors away, or hidden: neither drawn nor looked through
    pub const NOT_DRAWN: u16 = 1;
    /// Modern draws it although the original would not; things in it stay asleep
    pub const FAR: u16 = 2;
}

impl Found {
    fn nth(i: i16) -> Found {
        Found(FOUND.wrapping_add((i as i32 as u32).wrapping_mul(0x14)))
    }
}

view! {
    /// How a room or a thing is to be drawn; lies in the space the passes share.
    How {
        /// doors away from the camera
        level, set_level: u8 at 0x00;
        /// doors one can look through from here at most
        most, set_most: u8 at 0x01;
        step, set_step: u8 at 0x02;
        /// how much nearer a room counts in the PlayStation's order; for a flat picture its place in it
        offset, set_offset: i16 at 0x04;
        /// how much nearer a thing counts, or a room's marked groups
        second_offset, set_second_offset: i16 at 0x06;
        fade, set_fade: i16 at 0x08;
        /// how far one sees, in fours: what a thing brings, what its place gives
        own_distance, set_own_distance: u16 at 0x0c;
        distance, set_distance: u16 at 0x0e;
    }
}

/// What lies in a room's data between the runs of faces.
const GROUP: u8 = 0x00;
const GROUP_IN_FRONT: u8 = 0x04;
const BOX: u8 = 0x08;
const BOX_IN_FRONT: u8 = 0x0c;
const DOOR: u8 = 0x10;
const CORNERS: u8 = 0x44;
const NOTHING: u8 = 0x64;

fn is_any(corners: &[[f32; 3]], test: impl Fn(&[f32; 3]) -> bool) -> bool {
    corners.iter().any(test)
}

fn corners(m: &Mem, numbers: u32, count: u32) -> Vec<[f32; 3]> {
    let base = m.u32(ROOM_CORNERS);
    (0..count)
        .map(|i| {
            let a = base.wrapping_add(m.u16(numbers + 2 * i) as u32 * CORNER_SIZE);
            [m.f32(a), m.f32(a + 4), m.f32(a + 8)]
        })
        .collect()
}

/// A flat group is in the picture: every edge has a corner on its inner side.
fn group_is_seen(m: &Mem, w: &Window, at: u32) -> bool {
    let c = corners(m, at + 8, 4);
    let (near, far) = (m.f32(NEAREST), m.f32(FARTHEST));
    let (x, y) = (w.half_width as f32, w.half_height as f32);
    is_any(&c, |c| c[2] <= near)
        && is_any(&c, |c| far <= c[2])
        && is_any(&c, |c| c[0] < x)
        && is_any(&c, |c| -x < c[0])
        && is_any(&c, |c| c[1] < y)
        && is_any(&c, |c| -y < c[1])
}

/// The same for a box, where a corner on the edge itself is enough.
fn box_is_seen(m: &Mem, w: &Window, at: u32) -> bool {
    let count = m.u8(at + 6).wrapping_shl(2) as i8;
    if count < 0 {
        // Too many for the original's counter: it never looks and takes the box as seen.
        return true;
    }
    let c = corners(m, at + 8, count as u32);
    let (near, far) = (m.f32(NEAREST), m.f32(FARTHEST));
    let (x, y) = (w.half_width as f32, w.half_height as f32);
    is_any(&c, |c| c[2] <= near)
        && is_any(&c, |c| far <= c[2])
        && is_any(&c, |c| c[0] <= x)
        && is_any(&c, |c| -x <= c[0])
        && is_any(&c, |c| c[1] <= y)
        && is_any(&c, |c| -y <= c[1])
}

/// What Modern sees more of through a door.
struct Doors {
    /// half the width and height a door is judged by
    half_width: u32,
    half_height: u32,
    /// levels beyond the last one of the original
    more_levels: i8,
}

/// Looks through a door and notes the room behind it, or widens the part of the picture it is seen in.
fn look_through(m: &mut Mem, w: &Window, how: How, doors: &Doors, at: u32) {
    let c = corners(m, at + 8, 4);
    let far = m.f32(FARTHEST);
    let (x, y) = (doors.half_width as i32 as f32, doors.half_height as i32 as f32);
    let seen = is_any(&c, |c| c[2] <= 1.0)
        && is_any(&c, |c| far <= c[2])
        && is_any(&c, |c| c[0] < x)
        && is_any(&c, |c| -x < c[0])
        && is_any(&c, |c| c[1] < y);
    if !seen {
        return;
    }
    let edge = |k: usize, pick: fn(f64, f64, f64, f64) -> f64| {
        // Cut to 64 bits and then to 32, as the original's library does it.
        pick(c[0][k] as f64, c[1][k] as f64, c[2][k] as f64, c[3][k] as f64).trunc() as i64 as i32
    };
    use crate::helpers::{x87_max4 as largest, x87_min4 as smallest};
    let left = edge(0, smallest).max(-w.half_width);
    let right = edge(0, largest).min(w.half_width);
    let top = edge(1, smallest).max(-w.half_height);
    let bottom = edge(1, largest).min(w.half_height);

    let room = m.u16(at + 16);
    let count = m.i16(FOUND_COUNT);
    let known = (0..count).map(Found::nth).find(|f| f.room(m) as u16 == room);
    if let Some(f) = known {
        let (l, r, t, b) = (f.left(m).min(left), f.right(m).max(right), f.top(m).min(top), f.bottom(m).max(bottom));
        f.set_left(m, l);
        f.set_right(m, r);
        f.set_top(m, t);
        f.set_bottom(m, b);
    }
    // The marks go to the place after the last one even when the room is known already.
    let next = Found::nth(count);
    let (level, most) = (how.level(m) as i8, how.most(m) as i8);
    let marks = if most.wrapping_add(doors.more_levels) < level {
        found::NOT_DRAWN
    } else {
        let hidden = (0..m.u16(HIDDEN_COUNT) as u32).any(|i| m.u16(HIDDEN + 2 * i) as u32 == m.u32(at + 16));
        if hidden {
            found::NOT_DRAWN
        } else if most < level {
            found::FAR
        } else {
            0
        }
    };
    next.set_marks(m, marks);
    if known.is_none() {
        m.set_i16(FOUND_COUNT, count.wrapping_add(1));
        next.set_room(m, room as i16);
        next.set_left(m, left);
        next.set_right(m, right);
        next.set_top(m, top);
        next.set_bottom(m, bottom);
    }
}

/// Goes through a room's data and makes the faces in the picture. The room's placement is the current one. Gives the end of the faces;
/// 0 when the data has something unknown, as the original does.
pub fn draw_room(w: &mut World, part: u32, at: u32, how: How) -> u32 {
    let fours = how.distance(w.m);
    distance::change_to(w.m, fours);
    let offset = how.offset(w.m) as i32 - owner::PLAYSTATION_OFFSET;
    let second = how.second_offset(w.m) as i32 - owner::PLAYSTATION_OFFSET;
    let first_level = how.level(w.m) == 0;
    Eye::of_current(w.m);
    let size = w.m.u32(PICTURE_SIZE);
    let window = Window::load(w.m);
    window.store(w.m, 0.0);
    if first_level {
        let camera = Object(w.m.u32(0x4b39b4));
        let room = camera.room(w.m);
        w.m.set_i16(FOUND_COUNT, 1);
        Found::nth(0).set_room(w.m, room);
        for i in 1..FOUND_MOST as i16 {
            Found::nth(i).set_room(w.m, -1);
        }
    }
    let level = how.level(w.m).wrapping_add(1);
    how.set_level(w.m, level);
    let mesh = w.m.u32(part + 0x14);
    if mesh == 0 {
        return at;
    }
    let (points, value) = (w.m.u32(mesh), w.m.u32(mesh + 8));
    w.m.set_u32(0x7bd960, points);
    w.m.set_u32(0x6225c8, value);
    let mut next = at;
    let (mut entry, mut left) = (w.m.u32(mesh + 0x10), w.m.i32(mesh + 0x14));
    if crate::otlog::enabled() {
        crate::otlog::begin_room(at, offset, second, entry, first_level);
    }
    eye::room_corners(w.m, mesh);
    // For a wide picture the space around a door counts twice as large, so that the room behind is there before the door is seen.
    let larger = if better::now().wide.is_some() { 2 } else { 1 };
    let doors = Doors { half_width: ((size & 0xffff) >> 1) * larger, half_height: (size >> 17) * larger, more_levels: crowding::more_levels() };
    while left != 0 {
        let (count, kind) = (w.m.u16(entry), w.m.u8(entry + 3));
        match kind {
            GROUP | GROUP_IN_FRONT | BOX | BOX_IN_FRONT => {
                let is_box = kind >= BOX;
                let in_front = if kind & GROUP_IN_FRONT != 0 { how.second_offset(w.m) as i32 * 4 } else { 0 };
                w.m.set_f32(0x621600, in_front as f32);
                let is_seen = if is_box { box_is_seen(w.m, &window, entry) } else { group_is_seen(w.m, &window, entry) };
                if is_seen {
                    entry += if is_box { 56 } else { 16 };
                    left -= 1;
                } else {
                    // All that belongs to it is left out.
                    let words = if is_box { w.m.u16(entry + 4) as u32 } else { w.m.u32(entry + 4) };
                    entry = entry.wrapping_add(words.wrapping_mul(4));
                    left = left.wrapping_sub(count as i32);
                }
            }
            DOOR => {
                look_through(w.m, &window, how, &doors, entry);
                entry += 20;
                left -= 1;
            }
            CORNERS => {
                let numbers = entry + 4;
                owner::corners(w.m, w.out, Maker::Room, numbers, |m| eye::run_of_corners(m, count, numbers));
                entry += 12 * count as u32 + 4;
                left -= 1;
            }
            NOTHING => {
                assert!(count != 0, "an empty entry in a room's data has no end");
                entry += 16 * count as u32;
                left -= count as i32;
            }
            _ => {
                let Some(f) = format(kind) else { return 0 };
                if crate::otlog::enabled() {
                    crate::otlog::begin_run(w.m, next, entry);
                }
                next = make(w, &window, entry, count, &f, next);
                entry += 2 * f.size * count as u32;
                left -= count as i32;
            }
        }
    }
    next
}

/// Draws one room and tells how many doors it is away.
fn draw_found(w: &mut World, room: i16, how: How, level: u8, step: u8) {
    let part = w.m.u32(ROOM_PARTS.wrapping_add((room as i32 as u32).wrapping_mul(4)));
    let block = w.m.u32(part + 0x10);
    let Some(p) = seen(w.m, block) else { return };
    eye::set_current_to(w.m, &p);
    let most = w.m.u8(part + 0xb5);
    how.set_level(w.m, level);
    how.set_most(w.m, most);
    how.set_step(w.m, step);
    reset_colours(w.m);
    let at = w.m.u32(NEXT);
    let end = draw_room(w, part, at, how);
    w.m.set_u32(NEXT, end);
}

/// The original empties a list of colours here that nothing fills any more.
pub fn reset_colours(m: &mut Mem) {
    m.set_u16(0x4b3b74, 0);
    m.set_u32(0x4b3224, 0x4b2a60);
}

/// Draws all rooms of the picture. `camera_part`: the part with the room the camera is in; `display`: the thing the rooms belong to.
pub fn draw_rooms(w: &mut World, camera_part: u32, how: How, display: Object) {
    const STANDS_STILL: u32 = 0x300;
    how.set_step(w.m, 1);
    how.set_most(w.m, 1);
    how.set_level(w.m, 0);
    reset_colours(w.m);
    eye::set_current(w.m, camera_part + 0x94);
    let at = w.m.u32(NEXT);
    let end = draw_room(w, camera_part, at, how);
    w.m.set_u32(NEXT, end);
    let camera_room = display.room(w.m);
    w.m.set_i16(0x4b3aa0, camera_room);

    // Bugs' room is drawn as if it were the camera's, whatever doors lie between.
    let own = if w.m.u32(0x4b3940) & STANDS_STILL == 0 { Object::player(w.m).room(w.m) } else { -1 };
    if own != camera_room && own != -1 {
        draw_found(w, own, how, 0, 1);
        Found::nth(0).set_room(w.m, own);
    }

    how.set_second_offset(w.m, 0);
    let (mut level, mut end_of_level) = (1u8, w.m.i16(FOUND_COUNT));
    let mut i = 1;
    while i < w.m.i16(FOUND_COUNT) {
        if i == end_of_level {
            level = level.wrapping_add(1);
            end_of_level = w.m.i16(FOUND_COUNT);
        }
        let f = Found::nth(i);
        if f.marks(w.m) & found::NOT_DRAWN == 0 && f.room(w.m) != own {
            let room = f.room(w.m);
            draw_found(w, room, how, level, (i as u8).wrapping_add(1));
        }
        i += 1;
    }
    if own != camera_room {
        let n = w.m.i16(FOUND_COUNT);
        w.m.set_i16(FOUND_COUNT, n.wrapping_add(1));
        let f = Found::nth(n);
        f.set_marks(w.m, 0);
        f.set_room(w.m, camera_room);
    }
    how.set_level(w.m, 0);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn memory(places: [[f32; 3]; 4], room: u16) -> Mem {
        let mut m = Mem::default();
        for (a, n) in [(0x4b2000, 0x2000), (0x4ef000, 0x1000), (0x7c6000, 0x1000), (0x10_0000, 0x1000)] {
            m.add(a, vec![0; n]);
        }
        m.set_u32(ROOM_CORNERS, 0x10_0800);
        m.set_f32(FARTHEST, -4000.0);
        m.set_f32(NEAREST, -10.0);
        for (i, p) in places.iter().enumerate() {
            m.set_u16(0x10_0008 + 2 * i as u32, i as u16);
            for k in 0..3 {
                m.set_f32(0x10_0800 + 16 * i as u32 + 4 * k as u32, p[k]);
            }
        }
        m.set_u16(0x10_0010, room);
        m.set_i16(FOUND_COUNT, 1);
        m
    }

    const W: Window = Window { half_width: 160, half_height: 120, farthest: -4000.0 };
    const HOW: How = How(0x10_0400);
    const ORIGINAL: Doors = Doors { half_width: 160, half_height: 120, more_levels: 0 };
    const DOOR_AHEAD: [[f32; 3]; 4] = [[-20.7, -300.0, -50.0], [20.2, -300.0, -50.0], [-20.7, 30.9, -50.0], [20.2, 30.9, -50.0]];

    #[test]
    fn a_door_shows_a_room_in_its_part_of_the_picture() {
        let mut m = memory(DOOR_AHEAD, 5);
        HOW.set_level(&mut m, 1);
        HOW.set_most(&mut m, 1);
        look_through(&mut m, &W, HOW, &ORIGINAL, 0x10_0000);
        let f = Found::nth(1);
        assert_eq!((m.i16(FOUND_COUNT), f.room(&m), f.marks(&m)), (2, 5, 0));
        assert_eq!((f.left(&m), f.right(&m), f.top(&m), f.bottom(&m)), (-20, 20, -120, 30));
    }

    #[test]
    fn a_room_too_many_doors_away_is_noted_but_not_drawn() {
        for (more_levels, hidden, marks) in [(0, false, found::NOT_DRAWN), (1, false, found::FAR), (1, true, found::NOT_DRAWN)] {
            let mut m = memory(DOOR_AHEAD, 5);
            HOW.set_level(&mut m, 2);
            HOW.set_most(&mut m, 1);
            if hidden {
                m.set_u16(HIDDEN_COUNT, 1);
                m.set_u16(HIDDEN, 5);
            }
            look_through(&mut m, &W, HOW, &Doors { more_levels, ..ORIGINAL }, 0x10_0000);
            assert_eq!((m.i16(FOUND_COUNT), Found::nth(1).marks(&m)), (2, marks));
        }
    }

    #[test]
    fn a_group_beside_the_picture_is_not_seen() {
        let beside = |x: f32| [[x, 0.0, -50.0], [x + 5.0, 0.0, -50.0], [x, 5.0, -50.0], [x + 5.0, 5.0, -50.0]];
        let seen = |x| group_is_seen(&memory(beside(x), 0), &W, 0x10_0000);
        assert!(seen(0.0) && seen(159.0) && !seen(160.0) && !seen(-165.0));
    }
}
