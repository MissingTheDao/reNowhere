//! The stores things and their parts are taken from. Their number is fixed, as in the original.
use super::maths::{Point, Short};
use super::object::{shape, Object};
use crate::mem::Mem;

const OBJECT_SIZE: u32 = 0x1f4;
const PART_SIZE: u32 = 0xb8;
const FREE: u32 = 1;
const IN_LEVEL: u32 = 2;

const TEMPLATES: u32 = 0x4b2390;
const OBJECTS: u32 = 0x4b24a0;
const OBJECT_COUNT: u32 = 0x4b28c0;
const ACTIVE: u32 = 0x4b3740;
const LEVEL_LIST: u32 = 0x4b39ac;
const PARTS: u32 = 0x4b2240;
const PART_COUNT: u32 = 0x4b2244;

/// Follows a list whose links lie at `link` in each member.
fn list(m: &Mem, first: u32, link: u32) -> impl Iterator<Item = u32> + '_ {
    let some = |a: u32| (a != 0).then_some(a);
    std::iter::successors(some(first), move |a| some(m.u32(a + link)))
}

/// The last record of a list that has at least one.
pub(super) fn last(m: &Mem, first: u32) -> u32 {
    list(m, first, 0).last().expect("the list has a first record")
}

/// Hangs a record at the end of a list.
pub(super) fn append(m: &mut Mem, head: u32, link: u32, new: u32) {
    let last = list(m, m.u32(head), link).last();
    m.set_u32(last.map_or(head, |l| l + link), new);
    m.set_u32(new + link, 0);
}

/// Makes a thing after the level's pattern with this number. Without a place or angles it gets those of the pattern.
/// None: there is no such pattern, or the store is empty.
pub fn make(m: &mut Mem, id: i16, at: Option<Point>, angles: Option<Short>) -> Option<Object> {
    if id <= 0 {
        return None;
    }
    let pattern = pattern(m, id)?;
    let first = m.u32(OBJECTS);
    let new = (0..m.i16(OBJECT_COUNT).max(0) as u32).map(|i| Object(first + i * OBJECT_SIZE)).find(|o| o.status(m) & FREE != 0)?;
    m.move_bytes(new.0, pattern, OBJECT_SIZE);
    append(m, ACTIVE, 0, new.0);
    new.set_shape_address(m, new.0 + shape::OWN);
    let status = new.status(m) | IN_LEVEL;
    new.set_status(m, status);
    if let Some(at) = at {
        new.set_at(m, at);
    }
    if let Some(angles) = angles {
        new.set_angles(m, angles);
    }
    if m.u32(LEVEL_LIST) != 0 {
        append(m, LEVEL_LIST, 0x10, new.0);
    }
    Some(new)
}

/// The level's pattern with this number.
fn pattern(m: &Mem, id: i16) -> Option<u32> {
    list(m, m.u32(TEMPLATES), 0).find(|&t| Object(t).id(m) as i32 == id as i32)
}

/// How many places for parts are free, and how many there are.
pub fn free_part_places(m: &Mem) -> (i32, i32) {
    let (first, count) = (m.u32(PARTS), m.i16(PART_COUNT) as i32);
    if first == 0 || count <= 0 {
        return (0, 0);
    }
    let free = (0..count as u32).filter(|i| m.u8(first + i * PART_SIZE + 4) as u32 & FREE != 0).count();
    (free as i32, count)
}

pub fn parts_of(m: &Mem, o: Object) -> impl Iterator<Item = u32> + '_ {
    list(m, o.parts_address(m), 0)
}

pub fn empty_part(m: &mut Mem, part: u32) {
    for k in 0..PART_SIZE / 4 {
        m.set_u32(part + 4 * k, 0);
    }
    m.set_u32(part + 4, FREE);
}

/// Gives all parts of a thing back.
pub fn free_parts(m: &mut Mem, o: Object) {
    let parts: Vec<u32> = list(m, o.parts_address(m), 0).collect();
    for p in parts {
        m.set_u32(p, 0);
        m.set_u32(p + 4, FREE);
    }
    o.set_parts_address(m, 0);
    // The original takes the thing for the first of its parts and marks it, too. The mark reads as "placement is up to date".
    o.set_placed(m, 1);
}

/// Turns a thing into another one of the level's patterns. It keeps its places in the lists. False: there is no such pattern.
pub fn change_into(m: &mut Mem, o: Object, id: i16) -> bool {
    if o.parts_address(m) != 0 {
        free_parts(m, o);
    }
    let Some(pattern) = pattern(m, id) else { return false };
    let (next, next_active) = (m.u32(o.0), m.u32(o.0 + 0x10));
    m.move_bytes(o.0, pattern, OBJECT_SIZE);
    m.set_u32(o.0, next);
    m.set_u32(o.0 + 0x10, next_active);
    o.set_shape_address(m, o.0 + shape::OWN);
    let status = o.status(m) | IN_LEVEL;
    o.set_status(m, status);
    true
}

/// One piece of a thing's body.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Part(pub u32);

impl Part {
    const NUMBER: u32 = 0x18;

    /// Takes a part out of the store and empties it.
    pub fn take(m: &mut Mem) -> Option<Part> {
        let first = m.u32(PARTS);
        let a = (0..m.i16(PART_COUNT).max(0) as u32).map(|i| first + i * PART_SIZE).find(|a| m.u8(a + 4) & FREE as u8 != 0)?;
        let placement = a + 0x1c;
        for (at, v) in [(0x04, 0), (0x00, 0), (0x0c, 0x8000_0000), (0x18, u32::MAX), (0x10, placement), (0x60, a + 0x6c), (0x14, 0)] {
            m.set_u32(a + at, v);
        }
        m.set_u16(a + 8, 0);
        m.set_u32(placement + 0x48, 0);
        Some(Part(a))
    }

    /// Hangs a new part with this number on a thing.
    pub fn add(m: &mut Mem, o: Object, number: u32) -> Part {
        let part = Part::take(m).expect("no part is left in the store");
        append(m, o.0 + 0x78, 0, part.0);
        m.set_u16(part.0 + 8, 0x8008);
        m.set_u32(part.0 + Part::NUMBER, number);
        part
    }

    /// Takes the part with this number off a thing and gives it back.
    pub fn remove(m: &mut Mem, o: Object, number: u32) {
        let mut link = o.0 + 0x78;
        loop {
            let part = m.u32(link);
            assert!(part != 0, "the thing has no part {number}");
            if m.u32(part + Part::NUMBER) == number {
                let next = m.u32(part);
                m.set_u32(link, next);
                m.set_u32(part + 4, FREE);
                if link != o.0 + 0x78 {
                    // The first part keeps its link when it goes, all others lose it.
                    m.set_u32(part, 0);
                }
                return;
            }
            link = part;
        }
    }
}
