//! How wide the camera sees: its focal length, and the half sizes of the window.
use super::super::World;
use super::eye::NEAREST;
use super::opengl;
use super::screen::{OPENGL, RENDERER};
use crate::mem::Mem;

/// The size of the window.
pub const WIDTH: u32 = 0x467748;
pub const HEIGHT: u32 = 0x46774c;

/// Sets the focal length. Nothing nearer than half of it is drawn. OpenGL is told its projection again, which does not depend on it.
pub fn set_focal_length(w: &mut World, length: i32) {
    const LENGTH: u32 = 0x4efb30;
    /// the same as a fraction, for the other ways of drawing
    const AS_FRACTION: u32 = 0x4efb34;
    w.m.set_f32(AS_FRACTION, length as f32);
    w.m.set_i32(LENGTH, length);
    w.m.set_f32(NEAREST, -(length / 2) as f32);
    if w.m.u32(RENDERER) & OPENGL != 0 {
        opengl::set_projection(w);
    }
}

/// Notes the size of the window; the middle of it is 0 for the projection.
pub fn set_window(m: &mut Mem, width: i32, height: i32) {
    /// left, right, lower and upper edge, counted from the middle. Nobody looks at them any more.
    const EDGES: u32 = 0x4ac09c;
    m.set_i32(WIDTH, width);
    m.set_i32(HEIGHT, height);
    for (i, edge) in (0..).zip([-(width / 2), width / 2, -(height / 2), height / 2]) {
        m.set_i32(EDGES + 4 * i, edge);
    }
}
