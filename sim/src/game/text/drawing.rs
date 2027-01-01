//! Draws the letters `layout` has set.
use super::super::flat_animation::Picture;
use super::super::object::view;
use super::super::picture::faces::NEXT;
use super::super::World;
use super::layout::{Letter, COUNT};
use crate::mem::Mem;

view! {
    /// A flat picture as the backend takes it. The first corner has the picture's size, less 1, where the others have their place in the
    /// texture.
    Flat {
        x_0, set_x_0: i16 at 0x00;
        y_0, set_y_0: i16 at 0x02;
        width, set_width: u8 at 0x04;
        height, set_height: u8 at 0x05;
        colours, set_colours: u16 at 0x06;
        x_1, set_x_1: i16 at 0x08;
        y_1, set_y_1: i16 at 0x0a;
        left_1, set_left_1: u8 at 0x0c;
        top_1, set_top_1: u8 at 0x0d;
        page, set_page: u16 at 0x0e;
        x_2, set_x_2: i16 at 0x10;
        y_2, set_y_2: i16 at 0x12;
        left_2, set_left_2: u8 at 0x14;
        top_2, set_top_2: u8 at 0x15;
        x_3, set_x_3: i16 at 0x18;
        y_3, set_y_3: i16 at 0x1a;
        left_3, set_left_3: u8 at 0x1c;
        top_3, set_top_3: u8 at 0x1d;
        tint, set_tint: u32 at 0x20;
    }
}

/// Draws all letters of the step. `letters`: the first of them; the port's own menus can bring theirs.
pub fn draw(w: &mut World, letters: u32) {
    /// the backend's function for a flat picture
    const DRAW: u32 = 0x7c6250;
    let mut i = 0;
    while i < w.m.i16(COUNT) as i32 {
        let letter = Letter(letters + Letter::SIZE * i as u32);
        let flat = Flat(w.m.u32(NEXT));
        fill(w.m, flat, letter);
        if !is_drawn_by_port(w, letter, flat) {
            crate::kinds::indirect(w.m, w.sim, w.out, DRAW, &[flat.0]);
        }
        begin_again_if_full(w.m);
        i += 1;
    }
}

/// Modern: a letter that stands for a button of the pad or for a key is drawn by the port. Original: no letter is.
fn is_drawn_by_port(w: &mut World, letter: Letter, flat: Flat) -> bool {
    w.out.glyph(w.m, letter.0, flat.0) != 0
}

fn fill(m: &mut Mem, flat: Flat, letter: Letter) {
    let picture = Picture(letter.picture(m));
    let (left, top) = (picture.left(m), picture.top(m));
    let (width, height) = (picture.width(m).wrapping_sub(1), picture.height(m).wrapping_sub(1));
    let (right, bottom) = (left.wrapping_add(width as u8), top.wrapping_add(height as u8));
    let (x, y) = (letter.x(m), letter.y(m) as i8 as i16);
    let (x_end, y_end) = (x.wrapping_add(width as i16), y.wrapping_add(height as i16));
    let (colours, page, tint) = (picture.colours(m), picture.page(m), tint(letter.colour(m)));

    flat.set_x_0(m, x);
    flat.set_y_0(m, y);
    flat.set_width(m, width as u8);
    flat.set_height(m, height as u8);
    flat.set_colours(m, colours);

    flat.set_x_1(m, x_end);
    flat.set_y_1(m, y);
    flat.set_left_1(m, right);
    flat.set_top_1(m, top);
    flat.set_page(m, page);

    flat.set_x_2(m, x);
    flat.set_y_2(m, y_end);
    flat.set_left_2(m, left);
    flat.set_top_2(m, bottom);

    flat.set_x_3(m, x_end);
    flat.set_y_3(m, y_end);
    flat.set_left_3(m, right);
    flat.set_top_3(m, bottom);

    flat.set_tint(m, tint);
}

/// What the white letters are coloured with: white, yellow, green, blue, red. The other numbers belong to the pictures of buttons, which have
/// colours of their own; 0 leaves them as they are.
fn tint(colour: u8) -> u32 {
    const TINTS: [u32; 5] = [0xffff_ffff, 0xffff_ff00, 0xff00_ff00, 0xff00_00ff, 0xffff_0000];
    TINTS.get(colour as usize).copied().unwrap_or(0)
}

/// The room for what is drawn in a picture. If it is full, the next letters take the place of the first things.
fn begin_again_if_full(m: &mut Mem) {
    const FIRST: u32 = 0x4b3450;
    const LAST: u32 = 0x4b372c;
    if m.i32(LAST) < m.i32(NEXT) {
        let first = m.u32(FIRST);
        m.set_u32(NEXT, first);
    }
}
