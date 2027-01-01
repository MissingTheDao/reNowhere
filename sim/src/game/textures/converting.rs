//! From a picture of the PlayStation to the numbers of an OpenGL texture: red, green, blue and, if it is not solid everywhere, a fourth one
//! for how much of it is seen.
use super::super::World;
use super::picture::{Dots, Picture};
use super::{brightness, mark, Look, Texture};
use crate::mem::Mem;

/// Red, green, blue and how much of it is seen.
type Colour = [u8; 4];
/// This much is seen of a solid colour.
const SOLID: u8 = 255;

/// Writes the picture to `to`, stretched or shrunk to `size`, for the look the texture has now. False: a kind of
/// picture that cannot be converted, then nothing is written.
pub fn convert(w: &mut World, picture: Picture, number: u32, to: u32, size: (i32, i32)) -> bool {
    const SIGN: u8 = 0x10;
    let texture = Texture::numbered(number);
    texture.set_marks(w.m, 0);
    let (Some(dots), SIGN) = (picture.dots(w.m), w.m.u8(picture.0)) else { return false };
    if dots == Dots::FullColours {
        return false;
    }
    w.m.set_i32(COLOUR_COUNT, 0);
    let source = if dots == Dots::Colours {
        // Neither the look nor the brightness counts for these: they are the pictures of the loading screens.
        Source::behind_its_size(w.m, dots, picture.0 + Picture::COLOURS)
    } else {
        let count = list_colours(w, picture, texture);
        // It takes for granted that the list has one row.
        Source::behind_its_size(w.m, dots, (picture.0 + Picture::COLOURS).wrapping_add_signed(4 * (count >> 1)).wrapping_add(IMAGE_HEAD))
    };
    let marks = texture.marks(w.m);
    note_format(w.m, marks);
    write_dots(w.m, &source, to, size, marks);
    true
}

/// The head of the dots, up to the dots themselves.
const IMAGE_HEAD: u32 = 12;

// ---- the list of colours ----

/// The colours of the picture that is being converted, and how many there are.
pub(super) const COLOURS: u32 = 0x548c80;
pub(super) const COLOUR_COUNT: u32 = 0x548c60;
pub(super) const COLOUR_SIZE: u32 = 4;
/// Behind the last of them.
const COLOURS_END: u32 = 0x52fd40;
/// For drawing in 256 colours: which of them is nearest to each one of the list. With OpenGL every number stands for itself.
const NEAREST: u32 = 0x4b5c40;

/// Fills the list of colours for a look and tells how many there are.
fn list_colours(w: &mut World, picture: Picture, texture: Texture) -> i32 {
    let count = w.m.i16(picture.0 + Picture::COLOUR_COUNT) as i32;
    let look = Look::from_number(texture.look(w.m)).expect("the look is set before a texture is made");
    let is_brightened = brightness::is_on(w);
    let m = &mut *w.m;
    m.set_i32(COLOUR_COUNT, count);
    for k in 0..count.max(0) as u32 {
        let stored = m.u16(picture.0 + Picture::COLOURS + 2 * k);
        let mut colour = full_colour(stored);
        if stored == 0 {
            let marks = texture.marks(m) | mark::HOLES;
            texture.set_marks(m, marks);
        } else {
            colour = for_look(colour, look);
        }
        if is_brightened {
            for c in &mut colour[..3] {
                *c = brightness::through_tables(m, *c);
            }
        }
        m.set_u32(COLOURS + COLOUR_SIZE * k, u32::from_le_bytes(colour));
    }
    m.set_u32(COLOURS_END, COLOURS + COLOUR_SIZE * count.max(0) as u32);
    if look != Look::Solid {
        let marks = texture.marks(m) | mark::MIXED;
        texture.set_marks(m, marks);
    }
    if is_brightened {
        brightness::set_by_settings(m);
    }
    for k in 0..256 {
        m.set_u8(NEAREST + k, k as u8);
    }
    if look == Look::Difference {
        // Black covers what lies behind it, more of it where the colour was brighter.
        for k in 0..count.max(0) as u32 {
            for c in 0..3 {
                m.set_u8(COLOURS + COLOUR_SIZE * k + c, 0);
            }
        }
    }
    count
}

/// A colour of the PlayStation has five bits for each of the three; 0 in all of it is a hole. The bit that is left, with which it decides for
/// every colour whether it is mixed, is not looked at.
fn full_colour(stored: u16) -> Colour {
    let part = |shift: u32| ((stored >> shift) << 3) as u8;
    [part(0), part(5), part(10), if stored == 0 { 0 } else { SOLID }]
}

/// OpenGL can mix only by how much is seen of a colour, so what makes a colour bright goes there and the colour itself gets as bright as it can.
fn for_look([r, g, b, _]: Colour, look: Look) -> Colour {
    let brightest = r.max(g).max(b);
    let seen = match look {
        Look::Solid => return [r, g, b, SOLID],
        // As bright as it looks to the eye.
        Look::Difference => return [r, g, b, (0.299 * r as f64 + 0.587 * g as f64 + 0.114 * b as f64) as u8],
        Look::Half => brightest / 2,
        Look::Sum => brightest - brightest / 4,
        Look::Quarter => brightest / 4,
    };
    let missing = 255 - brightest;
    [r + missing, g + missing, b + missing, seen]
}

// ---- the dots ----

/// The dots of a picture, first row on top.
struct Source {
    dots: Dots,
    width: i32,
    height: i32,
    at: u32,
    colours: [Colour; 256],
}

impl Source {
    /// `at`: the first dot. The width and height stand before it.
    fn behind_its_size(m: &Mem, dots: Dots, at: u32) -> Source {
        let stored = m.i16(at - 4) as i32;
        let width = match dots {
            Dots::Of16 => 4 * stored,
            Dots::Of256 => 2 * stored,
            _ => stored,
        };
        Source::new(m, dots, at, width, m.i16(at - 2) as i32)
    }

    fn new(m: &Mem, dots: Dots, at: u32, width: i32, height: i32) -> Source {
        // A list can be shorter: behind it are the colours of the pictures before.
        let colours = std::array::from_fn(|k| m.u32(COLOURS + COLOUR_SIZE * k as u32).to_le_bytes());
        Source { dots, width, height, at, colours }
    }

    fn dot(&self, m: &Mem, x: i32, y: i32) -> Colour {
        let byte = |place: i32| m.u8(self.at.wrapping_add_signed(place)) as usize;
        match self.dots {
            Dots::Of16 => {
                let two = byte((self.width >> 1) * y + (x >> 1));
                self.colours[if x & 1 == 0 { two & 15 } else { two >> 4 }]
            }
            Dots::Of256 => self.colours[byte(self.width * y + x)],
            _ => full_colour(m.u16(self.at.wrapping_add_signed(2 * (self.width * y + x)))),
        }
    }

    /// The middle of a dot and its eight neighbours, as far as they are in the picture. Black dots are left out if there are holes, and a
    /// black dot stays black.
    fn middle(&self, m: &Mem, x: i32, y: i32, has_marks: bool) -> Colour {
        let is_black = |c: Colour| has_marks && c[..3] == [0; 3];
        let own = self.dot(m, x, y);
        if is_black(own) {
            return own;
        }
        let mut sum = [0u32; 4];
        let mut count = 0;
        for y in (y - 1).max(0)..(y + 2).min(self.height) {
            for x in (x - 1).max(0)..(x + 2).min(self.width) {
                let colour = self.dot(m, x, y);
                if !is_black(colour) {
                    for (s, c) in sum.iter_mut().zip(colour) {
                        *s += c as u32;
                    }
                    count += 1;
                }
            }
        }
        sum.map(|s| (s / count) as u8)
    }
}

/// The dots of the texture, last row first, as OpenGL wants them. A larger texture repeats dots, a smaller one takes the middle of some.
fn write_dots(m: &mut Mem, source: &Source, mut to: u32, (width, height): (i32, i32), marks: u8) {
    let step = |from: i32, to: i32| (from as f64 / to as f64) as f32;
    let (across, down) = (step(source.width, width), step(source.height, height));
    let is_smaller = width < source.width || height < source.height;
    let mut y = (source.height - 1) as f32;
    for _ in 0..height {
        let mut x = 0f32;
        for _ in 0..width {
            let colour = if is_smaller { source.middle(m, x as i32, y as i32, marks != 0) } else { source.dot(m, x as i32, y as i32) };
            to += write_dot(m, to, colour, marks != 0);
            x += across;
        }
        y -= down;
    }
}

/// Writes one dot and tells how many bytes it takes.
fn write_dot(m: &mut Mem, to: u32, colour: Colour, with_fourth: bool) -> u32 {
    if with_fourth {
        m.set_u32(to, u32::from_le_bytes(colour));
        4
    } else {
        for (k, c) in (0..).zip(&colour[..3]) {
            m.set_u8(to + k, *c);
        }
        3
    }
}

/// The original describes how a dot is laid out: how many bits for each of the four and how far they are shifted, how many bits together, and the
/// marks. Only its own conversion reads it.
fn note_format(m: &mut Mem, marks: u8) {
    const FORMAT: u32 = 0x4ac038;
    const BITS: u8 = 8;
    let numbers: u8 = if marks == 0 { 3 } else { 4 };
    // For the fourth nothing is said if there is none.
    for k in 0..numbers {
        m.set_u8(FORMAT + 2 * k as u32, BITS);
        m.set_u8(FORMAT + 2 * k as u32 + 1, BITS * k);
    }
    m.set_u8(FORMAT + 8, BITS * numbers);
    m.set_u8(FORMAT + 9, marks);
}

/// The single steps, for the generated code and the comparison with it.
pub mod step {
    use super::*;

    /// One dot of a picture of `width` x `height`, or the middle of it and its neighbours.
    pub fn dot(m: &Mem, dots: Dots, at: u32, (width, height): (i32, i32), (x, y): (i32, i32)) -> Colour {
        Source::new(m, dots, at, width, height).dot(m, x, y)
    }

    pub fn middle(m: &Mem, dots: Dots, at: u32, (width, height): (i32, i32), (x, y): (i32, i32), has_marks: bool) -> Colour {
        Source::new(m, dots, at, width, height).middle(m, x, y, has_marks)
    }

    pub fn write(m: &mut Mem, to: u32, colour: Colour, with_fourth: bool) {
        write_dot(m, to, colour, with_fourth);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_for_the_looks() {
        assert_eq!(full_colour(0x7c1f), [248, 0, 248, 255]);
        assert_eq!(full_colour(0x8000), [0, 0, 0, 255], "black with the mixing bit is no hole");
        assert_eq!(full_colour(0), [0, 0, 0, 0]);
        assert_eq!(for_look([200, 100, 0, 255], Look::Half), [255, 155, 55, 100]);
        assert_eq!(for_look([200, 100, 0, 255], Look::Sum), [255, 155, 55, 150]);
        assert_eq!(for_look([200, 100, 0, 255], Look::Quarter), [255, 155, 55, 50]);
        assert_eq!(for_look([200, 100, 0, 255], Look::Difference), [200, 100, 0, 118]);
        assert_eq!(for_look([80, 80, 80, 255], Look::Half), [255, 255, 255, 40]);
    }
}
