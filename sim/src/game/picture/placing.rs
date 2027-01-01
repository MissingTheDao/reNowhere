//! Where things that hang on each other stand. Every part has a place of its own in the part it hangs on; what comes out of the chain is
//! kept for the rest of the picture.
use super::super::maths::Placement;
use super::super::object::{placement, set_placement};
use crate::mem::Mem;

/// Address of a part's block: a stamp, its own placement, the one in the level, its shape and the part it hangs on.
const OWN: u32 = 0x04;
const IN_LEVEL: u32 = 0x24;
const HANGS_ON: u32 = 0x48;
/// The number of this picture. A block with it is done.
const STAMP: u32 = 0x7c6248;

/// The placement of a block in the level.
pub fn in_level(m: &mut Mem, block: u32) -> Placement {
    let stamp = m.u32(STAMP);
    let mut to_do = Vec::new();
    let mut b = block;
    while b != 0 && m.u32(b) != stamp {
        to_do.push(b);
        b = m.u32(b + HANGS_ON);
    }
    for b in to_do.into_iter().rev() {
        m.set_u32(b, stamp);
        let outer = m.u32(b + HANGS_ON);
        if outer == 0 {
            // a copy of all 32 bytes, the two unused ones among them too
            m.move_bytes(b + IN_LEVEL, b + OWN, 0x20);
        } else {
            let p = placement(m, outer + IN_LEVEL).of_part(&placement(m, b + OWN));
            set_placement(m, b + IN_LEVEL, &p);
        }
    }
    placement(m, block + IN_LEVEL)
}

/// The placement of a block as the camera sees it. None: the thing has shrunk to nothing.
pub fn seen(m: &mut Mem, block: u32) -> Option<Placement> {
    const CAMERA: u32 = 0x4efae0;
    const CAMERA_PLACE: u32 = 0x4efb20;
    let mut p = in_level(m, block);
    let t = p.turn.0;
    // Of the last number only the upper half counts.
    let nothing = t.iter().flatten().take(8).all(|n| *n == 0) && t[2][2] & !0xff == 0;
    if nothing {
        return None;
    }
    p.at = p.at.plus(super::super::object::point(m, CAMERA_PLACE));
    Some(placement(m, CAMERA).of_part(&p))
}

/// The same, written to `at`: 32 bytes. Two of them belong to no number and nobody reads them; the original leaves there what its stack held.
pub fn seen_into(m: &mut Mem, block: u32, at: u32) -> bool {
    const UNUSED: u32 = 0x12;
    let Some(p) = seen(m, block) else { return false };
    set_placement(m, at, &p);
    m.set_u16(at + UNUSED, 0);
    true
}

#[cfg(test)]
mod tests {
    use super::super::super::maths::{Point, Turn};
    use super::*;

    #[test]
    fn a_chain_is_followed_once() {
        let mut m = Mem::default();
        m.add(0x7c6000, vec![0; 0x1000]);
        m.add(0x10_0000, vec![0; 0x1000]);
        m.set_u32(STAMP, 7);
        let (hand, arm) = (0x10_0000, 0x10_0100);
        m.set_u32(hand + HANGS_ON, arm);
        for (b, x) in [(hand, 10), (arm, 100)] {
            set_placement(&mut m, b + OWN, &Placement { turn: Turn::NONE, at: Point::new(x, 0, 0) });
        }
        assert_eq!(in_level(&mut m, hand).at, Point::new(110, 0, 0));
        // Moved after it was done: counts from the next picture on.
        set_placement(&mut m, arm + OWN, &Placement { turn: Turn::NONE, at: Point::new(500, 0, 0) });
        assert_eq!(in_level(&mut m, hand).at, Point::new(110, 0, 0));
        m.set_u32(STAMP, 8);
        assert_eq!(in_level(&mut m, hand).at, Point::new(510, 0, 0));
    }
}
