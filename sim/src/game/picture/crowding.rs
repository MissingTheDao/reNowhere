//! How many levels of rooms Modern draws beyond the original's. The stores for corners and faces have the original's size; when a picture
//! has filled one of them too far, the next ones do with a level less, until it has been calm for a while.
use crate::mem::Mem;
use std::cell::Cell;

const MOST_LEVELS: i8 = 3;
const CALM_PICTURES: u32 = 60;

/// What the last picture took from the stores.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Filled {
    corners: u32,
    /// bytes of faces
    faces: u32,
    /// faces that hang in the lists
    hanging: u32,
}

impl Filled {
    /// More than 70 of 100 of a store. They hold 35,000 corners, 1,000,000 bytes and, for a drawing that keeps up, 2,000 faces.
    fn is_crowded(self) -> bool {
        self.corners > 24_500 || self.faces > 700_000 || self.hanging > 1_400
    }

    /// Less than half of every store.
    fn is_calm(self) -> bool {
        self.corners < 17_500 && self.faces < 500_000 && self.hanging < 1_000
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Rooms {
    levels: i8,
    calm: u32,
}

impl Rooms {
    fn after(self, last: Filled) -> Rooms {
        if last.is_crowded() && self.levels > 0 {
            return Rooms { levels: self.levels - 1, calm: 0 };
        }
        if !last.is_calm() || self.levels == MOST_LEVELS {
            return self;
        }
        match self.calm + 1 {
            CALM_PICTURES => Rooms { levels: self.levels + 1, calm: 0 },
            calm => Rooms { calm, ..self },
        }
    }
}

thread_local! {
    static LAST: Cell<Filled> = const { Cell::new(Filled { corners: 0, faces: 0, hanging: 0 }) };
    static ROOMS: Cell<Rooms> = const { Cell::new(Rooms { levels: MOST_LEVELS, calm: 0 }) };
}

/// Notes how full the stores are. Before the drawing, which empties the lists.
pub fn note(m: &Mem) {
    const CORNERS: u32 = 0x623654;
    const STORE_OF_FACES: u32 = 0x4e5e44;
    const STORE_SIZE: u32 = 1_000_000;
    const NEXT_FACE: u32 = 0x4efb8c;
    const LATE: u32 = 0x4b1d00;
    const FACES: u32 = 0x4e5e40;
    let (store, next) = (m.u32(STORE_OF_FACES), m.u32(NEXT_FACE));
    let is_drawn = m.u32(LATE) == 0 && m.i32(FACES) > 0;
    LAST.set(Filled {
        corners: m.u32(CORNERS),
        faces: if store != 0 { next.checked_sub(store).filter(|&n| n <= STORE_SIZE).unwrap_or(0) } else { 0 },
        hanging: if is_drawn { hanging(m) } else { 0 },
    });
}

/// Before a picture is built.
pub fn begin_picture() {
    ROOMS.set(ROOMS.get().after(LAST.get()));
}

/// Levels of rooms beyond the last one of the original.
pub fn more_levels() -> i8 {
    if super::super::better::now().far_rooms { ROOMS.get().levels } else { 0 }
}

/// Counts the faces in the lists of all textures of this picture: the solid ones and the see-through ones, with three and four corners.
fn hanging(m: &Mem) -> u32 {
    const LISTS: u32 = 0x4e7dc0;
    const TEXTURE_COUNT: u32 = 0x4b1c90;
    const TEXTURES_MOST: u32 = 0x7cf;
    const SOLID_ROWS: u32 = 0x621620;
    const SEE_THROUGH_ROWS: u32 = 0x622600;
    /// in the textures' own list, 48 bytes each: it is one that can be seen through
    const CAN_BE_SEEN_THROUGH: u32 = 0x52fd69;
    /// where a face with three or four corners says which is the next
    const AFTER: [u32; 2] = [0xc, 0x10];
    /// A list that goes round in a circle ends here.
    const LONGEST: usize = 20_000;
    let length = |head: u32, after: u32| {
        let face = |a: u32| (a != 0 && a & 3 == 0).then_some(a);
        std::iter::successors(face(m.u32(head)), |&a| face(m.u32(a + after))).take(LONGEST).count() as u32
    };
    let both = |heads: u32| length(heads, AFTER[0]) + length(heads + 4, AFTER[1]);
    (1..=m.u32(TEXTURE_COUNT).min(TEXTURES_MOST))
        .map(|t| {
            let lists = LISTS + 16 * t;
            let solid = if m.u16(SOLID_ROWS + 2 * t) == 1 { both(lists + 8) } else { 0 };
            let through = m.u16(SEE_THROUGH_ROWS + 2 * t) == 1 && m.u8(CAN_BE_SEEN_THROUGH + 48 * t) != 0;
            solid + if through { both(lists) } else { 0 }
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    const CROWDED: Filled = Filled { corners: 24_501, faces: 0, hanging: 0 };
    const BETWEEN: Filled = Filled { corners: 20_000, faces: 0, hanging: 0 };
    const CALM: Filled = Filled { corners: 0, faces: 0, hanging: 0 };

    #[test]
    fn a_crowded_picture_costs_a_level_until_none_is_left() {
        let mut r = Rooms { levels: MOST_LEVELS, calm: 7 };
        for levels in [2, 1, 0, 0] {
            r = r.after(CROWDED);
            assert_eq!(r, Rooms { levels, calm: 0 });
        }
    }

    #[test]
    fn a_level_comes_back_after_sixty_calm_pictures() {
        let mut r = Rooms { levels: 2, calm: 0 };
        for _ in 0..59 {
            r = r.after(CALM);
        }
        // One that is neither calm nor crowded does not count, but does not begin anew either.
        r = r.after(BETWEEN);
        assert_eq!(r, Rooms { levels: 2, calm: 59 });
        r = r.after(CALM);
        assert_eq!(r, Rooms { levels: 3, calm: 0 });
        assert_eq!(r.after(CALM), r);
    }
}
