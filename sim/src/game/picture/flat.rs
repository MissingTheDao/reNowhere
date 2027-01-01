//! A flat picture with four corners on the screen.
use super::super::World;
use super::eye::{CORNER_SIZE, FLAT_SIZE, PART_CORNERS, PICTURE_SIZE};
use super::faces::{look_value, texture_place, Node, FACE_COUNT, NEXT, WHOLE};
use super::owner::CORNER_COUNT;

const WHITE: [f32; 3] = [1.0; 3];

/// Draws the picture of a record: four places for a screen of the game's old size, its texture and how it is mixed. `last`: after all else that is
/// see-through.
pub fn draw(w: &mut World, record: u32, depth: i32, last: bool) {
    const SEE_THROUGH: u8 = 8;
    let node = Node { at: w.m.u32(NEXT), four: true };
    let mut row = w.m.u16(record + 6) as u32;
    let see_through = w.m.u8(record + 0x20) & SEE_THROUGH != 0;
    if see_through {
        let look = (w.m.u8(record + 0x0e) >> 5 & 3) as usize;
        row = w.out.prim_variant(w.m, row as i32, row as i32, node.at as i32, 0, look as i32) as u32;
        let value = look_value(w.m, look);
        node.set_look(w.m, value);
    }
    node.hang(w.m, row, see_through);
    Node::mark_row(w.m, row, see_through, if last { 4 } else { 1 });

    // A second store counts the flat pictures; nothing is in it any more.
    let number = w.m.u32(0x623650);
    w.m.set_u32(0x623684, 0x6ac260u32.wrapping_add(number.wrapping_mul(16)));
    w.m.set_u32(0x623650, number.wrapping_add(1));

    let filled = w.m.u32(CORNER_COUNT);
    let first = 0x73_4de0u32.wrapping_add(filled.wrapping_mul(CORNER_SIZE));
    w.m.set_u32(PART_CORNERS, first);
    w.m.set_u32(CORNER_COUNT, filled.wrapping_add(4));
    let (size, flat) = (w.m.u32(PICTURE_SIZE), w.m.u32(FLAT_SIZE));
    let stretch = |n: i16, to: u32, from: u32| (n as i32).wrapping_mul(to as i32).wrapping_div(from as i32);
    for k in 0..4 {
        let (x, y) = (w.m.i16(record + 8 * k), w.m.i16(record + 8 * k + 2));
        let corner = first + CORNER_SIZE * k;
        w.m.set_f32(corner, stretch(x, size & 0xffff, flat & 0xffff) as f32);
        w.m.set_f32(corner + 4, stretch(y, size >> 16, flat >> 16).wrapping_neg() as f32);
        w.m.set_f32(corner + 8, depth as f32);
        node.set_corner(w.m, k, corner);
        let place = texture_place(w.m, WHOLE[k as usize]);
        node.set_place(w.m, k, place);
        node.set_colour(w.m, k, WHITE, 1.0);
    }
    let made = w.m.i32(FACE_COUNT).wrapping_add(1);
    w.m.set_i32(FACE_COUNT, made);
    w.m.set_u32(NEXT, node.at + Node::SIZE_OF_FOUR);
}
