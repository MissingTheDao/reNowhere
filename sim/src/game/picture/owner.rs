//! Whose corners and faces are being made. The renderer needs it to follow a thing from picture to picture, to leave the sky out of the
//! fog, to cast shadows, and to put the faces in the PlayStation's order.
use super::super::object::Object;
use crate::mem::{Mem, PART_ENDS, PART_KINDS, PART_STARTS};
use crate::otlog::{self, PartRec, Source};
use crate::phase_b::OutsideB;

/// What made a run of corners.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Maker {
    Room,
    /// a part of a thing in the level
    Thing(Object),
    /// a shadow, of this thing
    Shadow(Object),
    Counter,
    /// a flat picture that stands for this thing
    Sprite(Object),
}

/// How far the picture's store of corners is filled.
pub const CORNER_COUNT: u32 = 0x623654;

/// Tells the renderer whose corners those from `first` up to `end` are. `source` is the same in every picture: the part, or where the corners
/// come from in the level's data.
pub fn tell(m: &mut Mem, out: &mut dyn OutsideB, maker: Maker, source: u32, first: u32, end: u32) {
    let (number, thing) = match maker {
        Maker::Room => (1, 0),
        Maker::Thing(o) => (3, o.0),
        Maker::Shadow(o) => (4, o.0),
        Maker::Counter => (5, 0),
        Maker::Sprite(o) => (6, o.0),
    };
    out.corners_made(m, first, end, number, thing, source);
}

/// Runs `make` and tells the renderer whose corners came out of it.
pub fn corners<R>(m: &mut Mem, out: &mut dyn OutsideB, maker: Maker, source: u32, make: impl FnOnce(&mut Mem) -> R) -> R {
    let first = m.u32(CORNER_COUNT);
    if !matches!(maker, Maker::Room | Maker::Sprite(_)) {
        PART_STARTS.with(|v| v.borrow_mut().push((first, source)));
        PART_KINDS.with(|v| v.borrow_mut().push(part_kind(m, maker)));
    }
    let answer = make(m);
    let end = m.u32(CORNER_COUNT);
    if !matches!(maker, Maker::Room | Maker::Sprite(_)) {
        PART_ENDS.with(|v| v.borrow_mut().push(end));
    }
    tell(m, out, maker, source, first, end);
    answer
}

/// The renderer's number for a kind of part, with the marks of its thing: backdrop, no fog.
pub fn part_kind(m: &Mem, maker: Maker) -> u8 {
    let (kind, thing) = match maker {
        Maker::Room => (0, None),
        Maker::Thing(o) => (1, Some(o)),
        Maker::Shadow(o) => (2, Some(o)),
        Maker::Counter => (3, None),
        Maker::Sprite(o) => (0, Some(o)),
    };
    kind | thing.map_or(0, |o| crate::mem::actor_fl(m, o.0))
}

/// The order in which the PlayStation would draw the faces that begin at `start`. `offset`: how much nearer than it is a thing counts;
/// `farthest`: by its farthest corner and not by the middle.
pub fn faces(start: u32, source: Source, offset: i32, farthest: bool) {
    if otlog::enabled() {
        otlog::begin(PartRec { start, source, bias: Some(offset), max: farthest, key: None });
    }
}

/// The same for a flat picture, whose place in the order its maker knows.
pub fn flat_face(start: u32, key: i32) {
    if otlog::enabled() {
        otlog::begin(PartRec { start, source: Source::Sprite, bias: Some(0), max: false, key: Some(key) });
    }
}

/// The PlayStation takes this off every offset at the end; the PC does not.
pub const PLAYSTATION_OFFSET: i32 = 0x80;
