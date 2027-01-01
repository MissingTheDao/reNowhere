//! The size of the picture and all that follows from it, and the colour behind everything.
use super::super::World;
use super::eye::{set_shift, FLAT_SIZE, PICTURE_SIZE};
use super::opengl;
use super::view::{FLAT_STRETCH_DOWN, STRETCH_ACROSS, STRETCH_DOWN};
use crate::mem::Mem;

/// How much larger than the flat pictures' size the picture is, across and down.
pub const LETTERS_ACROSS: u32 = 0x4efb7c;
pub const LETTERS_DOWN: u32 = 0x4efb80;
/// How large a dot of a letter becomes, and how far the letters stand apart.
pub const LETTER_SIZE: u32 = 0x4efb84;
const LETTER_STEP: u32 = 0x4efb88;

/// Which way of drawing is in use: 2 = OpenGL, 0 and 1 = the two others the original has.
pub const RENDERER: u32 = 0x4ac094;
pub const OPENGL: u32 = 2;

/// Where OpenGL's depth begins; always 0.
pub const DEPTH_BEGINS: u32 = 0x4efb3c;

/// Letters grow in steps with the width of the picture; in a small one they are set wider apart to stay readable.
fn letter_size(across: f32) -> (f32, f32) {
    if across >= 2.0 {
        (2.0, 1.0)
    } else if across >= 1.5 {
        (1.5, 1.0)
    } else if across >= 1.0 {
        (1.0, 1.0)
    } else {
        (0.85, 1.5)
    }
}

/// Level 0, a test level, has other letters in a small picture: narrower, and not set apart.
pub fn use_letters_of_level_0(m: &mut Mem) {
    if m.f32(LETTERS_ACROSS) < 1.0 {
        m.set_f32(LETTER_SIZE, 0.65);
        m.set_f32(LETTER_STEP, 1.0);
    }
}

/// Height against width, 4096 for a picture of 4 to 3.
fn steepness(width: u16, height: u16) -> i64 {
    (height as f64 / (width as f64 * 0.75) * 4096.0) as i64
}

/// Sets the size of the picture and the one its flat pictures are made for, each as width and height. None of them is 0.
pub fn set_size(m: &mut Mem, picture: (u16, u16), flat: (u16, u16)) {
    const HALF: u32 = 0x4efb50;
    const FARTHEST: u32 = 0x4efb40;
    let (width, height) = picture;
    for (at, (across, down)) in [(FLAT_SIZE, flat), (PICTURE_SIZE, picture), (HALF, (width >> 1, height >> 1))] {
        m.set_u16(at, across);
        m.set_u16(at + 2, down);
    }
    let across = (width as f64 / flat.0 as f64) as f32;
    let (size, step) = letter_size(across);
    m.set_f32(LETTERS_ACROSS, across);
    m.set_f32(LETTERS_DOWN, (height as f64 / flat.1 as f64) as f32);
    m.set_f32(LETTER_SIZE, size);
    m.set_f32(LETTER_STEP, step);
    m.set_i32(DEPTH_BEGINS, 0);
    // Until the first room brings its own distance.
    m.set_i32(FARTHEST, 10_000);

    let stretch = (across as f64 * 4096.0) as i64 as i16;
    m.set_i16(FLAT_STRETCH_DOWN, steepness(flat.0, flat.1) as i16);
    m.set_i16(STRETCH_ACROSS, stretch);
    m.set_i16(STRETCH_DOWN, ((steepness(width, height) as i16 as i32).wrapping_mul(stretch as i32) >> 12) as i16);

    // The edges, counted from the middle: as whole numbers and in floating point.
    let (x, y) = ((width >> 1) as i32, (height >> 1) as i32);
    for (whole, float, edge) in [(0x7bd964, 0x7bd968, -x), (0x6225c4, 0x6225cc, x - 1), (0x6225c0, 0x7c623c, 1 - y), (0x7c6244, 0x7c6238, y)] {
        m.set_i32(whole, edge);
        m.set_f32(float, edge as f32);
    }
    set_shift(m, 0.0, 0.0, 0.0);
}

/// Sets the colour the picture is wiped with. Every way of drawing has its own function for it.
pub fn set_background(w: &mut World, colour: [u8; 3]) {
    /// the function of the renderer in use, if it is not OpenGL
    const OTHER: u32 = 0x565fe0;
    let renderer = w.m.u32(RENDERER);
    if renderer & OPENGL != 0 {
        opengl::set_background(w, colour);
    } else if renderer < OPENGL {
        crate::kinds::indirect(w.m, w.sim, w.out, OTHER, &colour.map(u32::from));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_original_size() {
        let mut m = Mem::default();
        for a in [0x4ef000, 0x622000, 0x7bd000, 0x7c6000] {
            m.add(a, vec![0; 0x1000]);
        }
        set_size(&mut m, (640, 480), (512, 240));
        assert_eq!((m.f32(LETTERS_ACROSS), m.f32(LETTERS_DOWN), m.f32(LETTER_SIZE), m.f32(LETTER_STEP)), (1.25, 2.0, 1.0, 1.0));
        // 240 lines instead of 384 make the flat pictures flat.
        assert_eq!([m.i16(FLAT_STRETCH_DOWN), m.i16(STRETCH_ACROSS), m.i16(STRETCH_DOWN)], [2560, 5120, 5120]);
        assert_eq!([m.f32(0x7bd968), m.f32(0x6225cc), m.f32(0x7c623c), m.f32(0x7c6238)], [-320.0, 319.0, -239.0, 240.0]);
        assert_eq!((m.u32(PICTURE_SIZE), m.u32(FLAT_SIZE)), (480 << 16 | 640, 240 << 16 | 512));
    }

    #[test]
    fn letters_in_a_small_picture_stand_apart() {
        assert_eq!([letter_size(0.625), letter_size(1.0), letter_size(1.6), letter_size(3.0)], [(0.85, 1.5), (1.0, 1.0), (1.5, 1.0), (2.0, 1.0)]);
    }
}
