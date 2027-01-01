//! A picture as the PlayStation has it (a TIM file): flags, then the list of its colours if it has one, then its dots.
use crate::mem::Mem;

/// How a picture gives its dots.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Dots {
    /// four bits: a place in a list of 16 colours
    Of16,
    /// eight bits: a place in a list of 256
    Of256,
    /// two bytes: the colour itself
    Colours,
    /// three bytes: the colour in full. The game measures one wrongly and does not convert it. All levels together have one (217 in L03B).
    FullColours,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Picture(pub u32);

impl Picture {
    const FLAGS: u32 = 0x04;
    const HAS_COLOURS: u8 = 8;
    /// The list of colours: its size in bytes with this head, its place in the PlayStation's memory, and how many colours in how many rows.
    const COLOURS_SIZE: u32 = 0x08;
    pub(super) const COLOUR_COUNT: u32 = 0x10;
    pub(super) const COLOURS: u32 = 0x14;
    /// From here on without a list of colours, else that much further: the dots' place, their width in half words, and their height.
    const PLACE: u32 = 0x0c;
    const WIDTH: u32 = 0x10;
    const HEIGHT: u32 = 0x12;
    const DOTS: u32 = 0x14;

    pub fn dots(self, m: &Mem) -> Option<Dots> {
        match m.u32(self.0 + Self::FLAGS) & 7 {
            0 => Some(Dots::Of16),
            1 => Some(Dots::Of256),
            2 => Some(Dots::Colours),
            3 => Some(Dots::FullColours),
            _ => None,
        }
    }

    pub fn has_colours(self, m: &Mem) -> bool {
        m.u8(self.0 + Self::FLAGS) & Self::HAS_COLOURS != 0
    }

    /// How many bytes the list of colours takes.
    fn colours_size(self, m: &Mem) -> u32 {
        if self.has_colours(m) { m.i16(self.0 + Self::COLOURS_SIZE) as u32 } else { 0 }
    }

    fn after_colours(self, m: &Mem, place: u32) -> u32 {
        self.0.wrapping_add(self.colours_size(m)).wrapping_add(place)
    }

    /// Where the dots belong in the PlayStation's memory.
    pub fn place(self, m: &Mem) -> [u16; 2] {
        let at = self.after_colours(m, Self::PLACE);
        [m.u16(at), m.u16(at + 2)]
    }

    /// The width in half words.
    pub fn stored_width(self, m: &Mem) -> u16 {
        m.u16(self.after_colours(m, Self::WIDTH))
    }

    pub fn height(self, m: &Mem) -> u16 {
        m.u16(self.after_colours(m, Self::HEIGHT))
    }

    pub fn first_dot(self, m: &Mem) -> u32 {
        self.after_colours(m, Self::DOTS)
    }

    /// The width in dots; None: the flags name no kind of picture.
    pub fn width(self, m: &Mem) -> Option<i32> {
        let stored = self.stored_width(m) as i32;
        Some(match self.dots(m)? {
            Dots::Of16 => stored * 4,
            Dots::Of256 => stored * 2,
            Dots::Colours => stored,
            // Three bytes a dot are two thirds of the half words; the original divides by six.
            Dots::FullColours => stored / 6,
        })
    }

    /// How many bytes the game keeps of it: four more than it has.
    pub fn kept_size(self, m: &Mem) -> u32 {
        (self.stored_width(m) as u32 * 2)
            .wrapping_mul(self.height(m) as u32)
            .wrapping_add(self.colours_size(m))
            .wrapping_add(Self::DOTS + 4)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_with_and_without_colours() {
        let mut m = Mem::default();
        m.add(0x1000, vec![0; 0x100]);
        let picture = Picture(0x1000);
        m.set_u32(0x1004, 2);
        m.set_u16(0x1010, 6);
        m.set_u16(0x1012, 5);
        assert_eq!((picture.width(&m), picture.height(&m), picture.first_dot(&m), picture.kept_size(&m)), (Some(6), 5, 0x1014, 0x18 + 60));
        // 16 colours with their head of 12 bytes
        m.set_u32(0x1004, 8);
        m.set_u32(0x1008, 12 + 32);
        m.set_u16(0x1010 + 44, 8);
        m.set_u16(0x1012 + 44, 4);
        assert_eq!((picture.width(&m), picture.height(&m), picture.first_dot(&m), picture.kept_size(&m)), (Some(32), 4, 0x1014 + 44, 0x18 + 44 + 64));
        m.set_u32(0x1004, 5);
        assert_eq!(picture.width(&m), None);
    }
}
