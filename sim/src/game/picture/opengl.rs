//! What OpenGL is told besides the faces: how it draws at all, the projection, the colour behind everything, and the picture that is shown while
//! a level is loaded.
use super::super::textures::brightness::{Shade, LIGHTER, LINE};
use super::super::World;
use super::drawing::{call, gl, FOUR};
use super::eye::PICTURE_SIZE;
use super::lens::{HEIGHT, WIDTH};
use super::screen::DEPTH_BEGINS;
use super::{drawing, fade};
use crate::mem::Mem;

/// More of OpenGL's functions, by their places in the program's table.
mod function {
    pub const DEPTH_TEST_IS: u32 = 0x7c90a8;
    pub const DEPTH_RANGE: u32 = 0x7c9098;
    pub const CLEAR_COLOUR: u32 = 0x7c6274;
    pub const FACES_ARE: u32 = 0x7c6354;
    pub const SHADING: u32 = 0x7c62d4;
    pub const ALPHA_TEST_IS: u32 = 0x7c63c0;
    pub const HINT: u32 = 0x7c9070;
    pub const WINDOW: u32 = 0x7c660c;
    /// a projection without perspective: the game has worked that out itself
    pub const FLAT_PROJECTION: u32 = 0x7c946c;
    pub const CORNER_AT: u32 = 0x7c9488;
}

/// And of its numbers.
mod number {
    pub const PROJECTION: u32 = 0x1701;
    pub const NEARER_OR_EQUAL: u32 = 0x203;
    pub const MORE_THAN: u32 = 0x204;
    pub const BOTH_SIDES: u32 = 0x408;
    pub const FILLED: u32 = 0x1b02;
    pub const SMOOTH: u32 = 0x1d01;
    pub const FASTEST: u32 = 0x1101;
    pub const DEPTH_TEST: u32 = 0xb71;
    pub const SMOOTH_POINTS: u32 = 0xb10;
    pub const SMOOTH_LINES: u32 = 0xb20;
    pub const SMOOTH_FACES: u32 = 0xb41;
    pub const HIDE_BACKS: u32 = 0xb44;
    pub const LIGHTING: u32 = 0xb50;
    pub const DITHERING: u32 = 0xbd0;
    /// for hints
    pub const PERSPECTIVE: u32 = 0xc50;
    pub const EDGES_OF_FACES: u32 = 0xc53;
}

/// OpenGL's numbers with 64 bits take two words, the low one first.
fn words(numbers: &[f64]) -> Vec<u32> {
    numbers.iter().flat_map(|n| [n.to_bits() as u32, (n.to_bits() >> 32) as u32]).collect()
}

/// Everything that stays as it is while the game runs.
pub fn set_up(w: &mut World) {
    /// The usual focal length. `set_projection` comes right after and takes another number.
    const NEAREST: f64 = 400.0;
    const OFF: [u32; 8] = [
        number::DITHERING,
        number::SMOOTH_LINES,
        number::SMOOTH_POINTS,
        number::SMOOTH_FACES,
        number::HIDE_BACKS,
        number::LIGHTING,
        gl::BLEND,
        gl::ALPHA_TEST,
    ];
    let nothing = 0.0f32.to_bits();
    call(w, function::DEPTH_TEST_IS, &[number::NEARER_OR_EQUAL]);
    call(w, function::DEPTH_RANGE, &words(&[0.0, 1.0]));
    call(w, gl::ENABLE, &[number::DEPTH_TEST]);
    call(w, function::CLEAR_COLOUR, &[nothing; 4]);
    call(w, function::FACES_ARE, &[number::BOTH_SIDES, number::FILLED]);
    call(w, function::SHADING, &[number::SMOOTH]);
    call(w, gl::MIXING, &[gl::SOURCE_ALPHA, gl::ONE_MINUS_SOURCE_ALPHA]);
    call(w, function::ALPHA_TEST_IS, &[number::MORE_THAN, nothing]);
    for what in [number::EDGES_OF_FACES, number::PERSPECTIVE] {
        call(w, function::HINT, &[what, number::FASTEST]);
    }
    for what in OFF {
        call(w, gl::DISABLE, &[what]);
    }
    let window = [0, 0, w.m.u32(WIDTH), w.m.u32(HEIGHT)];
    call(w, function::WINDOW, &window);
    project(w, NEAREST);
    wipe(w);
}

/// The corners come with their places on the screen, counted from its middle, and with their distance.
pub fn set_projection(w: &mut World) {
    let nearest = w.m.i32(DEPTH_BEGINS) as f64;
    project(w, nearest);
}

fn project(w: &mut World, nearest: f64) {
    const FARTHEST: f64 = 65536.0;
    let [width, height] = [WIDTH, HEIGHT].map(|at| w.m.i32(at) as f64);
    call(w, gl::MATRIX_MODE, &[number::PROJECTION]);
    call(w, gl::LOAD_IDENTITY, &[]);
    call(w, function::FLAT_PROJECTION, &words(&[width * -0.5, width * 0.5, height * -0.5, height * 0.5, nearest, FARTHEST]));
    call(w, gl::MATRIX_MODE, &[gl::MODEL_VIEW]);
}

/// Wipes the picture with the colour behind everything.
pub fn wipe(w: &mut World) {
    call(w, gl::CLEAR, &[gl::COLOUR_AND_DEPTH]);
}

/// Sets that colour. It goes the way of the textures' colours, so that a painted sky passes over into it.
///
/// A fault of the original: here the settings' line comes before the lighter colours, for the textures it is the other way round. That only shows
/// if the settings are not the usual ones.
pub fn set_background(w: &mut World, colour: [u8; 3]) {
    /// As the PlayStation has them: five bits for each part.
    const LEVELS: u8 = 0xf8;
    let level = |c: u8| w.m.u8(LIGHTER + w.m.u8(LINE + (c & LEVELS) as u32) as u32) as f64 * (1.0 / 255.0);
    let mut colour = Shade::of(colour.map(level)).by_settings(w.m).colour();
    if w.m.u8(fade::WHAT) != 0 {
        let light = w.m.f32(drawing::BRIGHTNESS) as f64;
        colour = colour.map(|part| light * part);
    }
    let [red, green, blue] = colour.map(|part| (part as f32).to_bits());
    call(w, function::CLEAR_COLOUR, &[red, green, blue, 1.0f32.to_bits()]);
}

/// The orders for `draw_picture`. The loader fills them in, and does so for every picture: between `begin_picture` and `draw_picture` everything but
/// the colours is set anew.
mod order {
    pub const TEXTURE: u32 = 0x6235ac;
    /// left, top, width and height, for a screen of 640 x 480
    pub const PLACE: u32 = 0x6235b0;
    /// for the four corners: one number, two and four
    pub const DEPTHS: u32 = 0x6235c0;
    pub const IN_TEXTURE: u32 = 0x6235d0;
    pub const COLOURS: u32 = 0x6235f0;
    /// 0 = four corners, 1 = three (then nothing is drawn); mixed with what lies behind; with a texture. Only `begin_picture` sets them.
    pub const SHAPE: u32 = 0x6235a0;
    pub const IS_MIXED: u32 = 0x6235a4;
    pub const HAS_TEXTURE: u32 = 0x6235a8;
}

/// The usual orders: a whole texture, neither mixed nor coloured.
pub fn begin_picture(m: &mut Mem) {
    for (at, v) in [(order::SHAPE, 0), (order::IS_MIXED, 0), (order::HAS_TEXTURE, 1)] {
        m.set_i32(at, v);
    }
    // Nobody looks at these.
    for i in 0..4 {
        m.set_i32(0x623630 + 4 * i, 0xff);
    }
    let [left, right, top, bottom] = [0x467f50, 0x46834c, 0x468350, 0x46874c].map(|at| m.f32(at));
    // The last two are the wrong way round for `draw_picture`.
    for (i, place) in (0..).zip([left, top, right, top, right, bottom, left, bottom]) {
        m.set_f32(order::IN_TEXTURE + 4 * i, place);
    }
    for i in 0..16 {
        m.set_f32(order::COLOURS + 4 * i, 1.0);
    }
}

/// Draws the picture that was ordered over what is there.
///
/// The original can also draw without a texture, mix, and draw nothing at all; `begin_picture` comes before every call and nobody else sets that.
pub fn draw_picture(w: &mut World) {
    /// Parts of 640 and 480, as 32-bit numbers.
    const ACROSS: f64 = (1.0f32 / 640.0) as f64;
    const DOWN: f64 = (1.0f32 / 480.0) as f64;
    let m = &*w.m;
    let size = m.u32(PICTURE_SIZE);
    let (width, height) = ((size & 0xffff) as f64, (size >> 16) as f64);
    let [x, y, wide, high] = [0, 4, 8, 12].map(|o| m.f32(order::PLACE + o) as f64);
    // The right and the lower edge are counted from the rounded left and upper one.
    let left = (width * -0.5 + x * width * ACROSS) as f32;
    let top = (height * 0.5 - y * height * DOWN) as f32;
    let right = (wide * width * ACROSS + left as f64) as f32;
    let bottom = (top as f64 - high * height * DOWN) as f32;
    let texture = m.u32(order::TEXTURE);

    call(w, gl::ENABLE, &[gl::TEXTURES]);
    call(w, gl::BIND_TEXTURE, &[gl::TEXTURES, texture]);
    call(w, gl::DISABLE, &[gl::BLEND]);
    call(w, gl::BEGIN, &[gl::QUADS]);
    for k in FOUR {
        let colour = [0, 1, 2, 3].map(|i| w.m.u32(order::COLOURS + 16 * k + 4 * i));
        let place = [0, 1].map(|i| w.m.u32(order::IN_TEXTURE + 8 * k + 4 * i));
        let depth = w.m.u32(order::DEPTHS + 4 * k);
        let (x, y) = (if k % 2 == 0 { left } else { right }, if k < 2 { top } else { bottom });
        call(w, gl::COLOUR_4, &colour);
        call(w, gl::PLACE, &place);
        call(w, function::CORNER_AT, &[x.to_bits(), y.to_bits(), depth]);
    }
    call(w, gl::END, &[]);
}

/// The end of a step whose picture is empty or is not wanted: whatever was waiting to be drawn is forgotten.
pub fn forget_faces(m: &mut Mem) {
    /// The lists of the ways to draw without OpenGL, one for every distance. OpenGL puts nothing in them, but the original empties them here, too.
    const LISTS_BY_DISTANCE: u32 = 0x4efba0;
    const DISTANCES: u32 = 0xffff;
    for i in 0..DISTANCES {
        m.set_u32(LISTS_BY_DISTANCE + 4 * i, 0);
    }
    drawing::empty_lists(m);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_with_64_bits_begin_with_the_low_word() {
        assert_eq!(words(&[400.0, 65536.0]), [0, 0x4079_0000, 0, 0x40f0_0000]);
    }
}
