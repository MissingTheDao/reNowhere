//! One letter of a text on the screen.
use super::super::object::view;
use super::eye::{CORNER_SIZE, PART_CORNERS};
use super::faces::{texture_place, Node, FACE_COUNT, NEXT, WHOLE};
use super::owner::CORNER_COUNT;
use super::screen::{LETTERS_ACROSS, LETTERS_DOWN, LETTER_SIZE};
use crate::mem::Mem;

view! {
    /// A letter as the text asks for it, in dots of the flat pictures' size.
    Letter {
        x, set_x: i16 at 0x00;
        y, set_y: i16 at 0x02;
        /// one less than it is
        width, set_width: u8 at 0x04;
        height, set_height: u8 at 0x05;
        /// its texture
        row, set_row: u16 at 0x06;
        /// blue, green and red from the lowest byte up; 0 = as the texture is
        colour, set_colour: u32 at 0x20;
    }
}

const WHITE: [f32; 3] = [1.0; 3];

/// Red, green and blue as parts of one.
fn colour(of: u32) -> [f32; 3] {
    const ONE_BYTE: f32 = 1.0 / 255.0;
    if of == 0 {
        return WHITE;
    }
    [16, 8, 0].map(|shift| ((of >> shift & 0xff) as f64 * ONE_BYTE as f64) as f32)
}

/// Makes the face of a letter. Its place grows with the picture, its size only in the steps of `LETTER_SIZE`, so that the dots stay even.
pub fn draw(m: &mut Mem, letter: Letter) {
    // The text writes the letter where its face goes: everything is read before the face is written.
    let (across, down, size) = (m.f32(LETTERS_ACROSS) as f64, m.f32(LETTERS_DOWN) as f64, m.f32(LETTER_SIZE) as f64);
    let cut = |n: f64| n as i64 as i32;
    let (wide, high) = (letter.width(m) as f64 + 1.0, letter.height(m) as f64 + 1.0);
    let left = cut(letter.x(m) as f64 * across);
    let top = cut(-(letter.y(m) as f64) * down) as f32;
    let right = cut(wide * size + left as f64);
    let bottom = cut(top as f64 - high * size);
    let row = letter.row(m) as u32;
    let colour = colour(letter.colour(m));

    let node = Node { at: m.u32(NEXT), four: true };
    node.hang(m, row, false);
    Node::mark_row(m, row, false, 1);
    let first = four_corners(m);
    let (left, right, bottom) = (left as f32, right as f32, bottom as f32);
    for (k, (x, y)) in (0..).zip([(left, top), (right, top), (left, bottom), (right, bottom)]) {
        let corner = first + CORNER_SIZE * k;
        m.set_f32(corner, x);
        m.set_f32(corner + 4, y);
        m.set_f32(corner + 8, 0.0);
        node.set_corner(m, k, corner);
        let place = texture_place(m, WHOLE[k as usize]);
        node.set_place(m, k, place);
        node.set_colour(m, k, colour, 1.0);
    }
    let made = m.i32(FACE_COUNT).wrapping_add(1);
    m.set_i32(FACE_COUNT, made);
    m.set_u32(NEXT, node.at + Node::SIZE_OF_FOUR);
}

/// Takes room for the four corners of a flat picture. Their marks are not written: nobody asks them of a face that is cut nowhere.
fn four_corners(m: &mut Mem) -> u32 {
    const STORE: u32 = 0x73_4de0;
    // A second store counts the flat pictures; nothing is in it any more.
    const SECOND_STORE: u32 = 0x6a_c260;
    const SECOND_COUNT: u32 = 0x62_3650;
    const SECOND_PLACE: u32 = 0x62_3684;
    let number = m.u32(SECOND_COUNT);
    m.set_u32(SECOND_PLACE, SECOND_STORE.wrapping_add(number.wrapping_mul(CORNER_SIZE)));
    m.set_u32(SECOND_COUNT, number.wrapping_add(1));
    let filled = m.u32(CORNER_COUNT);
    let first = STORE.wrapping_add(filled.wrapping_mul(CORNER_SIZE));
    m.set_u32(PART_CORNERS, first);
    m.set_u32(CORNER_COUNT, filled.wrapping_add(4));
    first
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_letter_lies_where_its_face_goes() {
        let mut m = Mem::default();
        for a in [0x467000, 0x468000, 0x4e5000, 0x4e7000, 0x4ef000, 0x622000, 0x623000, 0x734000, 0x10_0000] {
            m.add(a, vec![0; 0x1000]);
        }
        for (a, v) in [(LETTERS_ACROSS, 1.25), (LETTERS_DOWN, 2.0), (LETTER_SIZE, 1.0)] {
            m.set_f32(a, v);
        }
        let l = Letter(0x10_0000);
        m.set_u32(NEXT, l.0);
        l.set_x(&mut m, -33);
        l.set_y(&mut m, 20);
        l.set_width(&mut m, 7);
        l.set_height(&mut m, 9);
        l.set_colour(&mut m, 0xff_0080);
        draw(&mut m, l);
        let corner = |k: u32| (m.f32(0x73_4de0 + 16 * k), m.f32(0x73_4de4 + 16 * k));
        // -41.25 is cut towards 0.
        assert_eq!([corner(0), corner(3)], [(-41.0, -40.0), (-33.0, -50.0)]);
        assert_eq!([m.f32(l.0 + 0x38), m.f32(l.0 + 0x3c), m.f32(l.0 + 0x44)], [1.0, 0.0, 1.0]);
        assert_eq!((m.u32(NEXT), m.u32(0x4e7dc4), m.u16(0x622600)), (l.0 + 0x78, l.0, 1));
    }
}
