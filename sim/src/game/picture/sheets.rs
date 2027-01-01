//! Sheets of one colour in front of the picture: the dark of a fade and of the pause, and the bars above and below a scene.
use super::super::{better, World};
use super::drawing::BRIGHTNESS;
use super::eye::{begin_part, CORNER_SIZE, PART_CORNERS, PICTURE_SIZE};
use super::faces::{Node, FACE_COUNT};
use super::owner::CORNER_COUNT;
use super::screen::{LETTERS_ACROSS, LETTERS_DOWN};
use crate::mem::Mem;

/// Lists of faces belong to a texture; this one is for those without.
const WITHOUT_TEXTURE: u32 = 0;

/// A sheet over the whole picture.
struct Sheet {
    depth: f32,
    colour: [f32; 3],
    /// how much of it is there, 1 = nothing shines through
    left: f32,
}

/// From edge to edge. A wide picture is wider than the game knows.
pub fn width_of_picture(m: &Mem) -> u32 {
    let width = m.u32(PICTURE_SIZE) & 0xffff;
    better::now().wide.map_or(width, |wide| wide.from_edge_to_edge(width))
}

/// The dark of a fade. It takes the colour behind everything, as dark as that is now.
pub fn draw_fade(w: &mut World, at: u32) -> u32 {
    /// red, green, blue
    const BACKGROUND: [u32; 3] = [0x4b2190, 0x4b236b, 0x4b236a];
    let light = w.m.f32(BRIGHTNESS);
    let colour = BACKGROUND.map(|c| (w.m.u8(c) as f64 * light as f64 * (1.0 / 256.0)) as f32);
    draw_sheet(w, at, Sheet { depth: 0.0, colour, left: light }, past_the_edges())
}

/// The grey of the pause.
pub fn draw_pause(w: &mut World, at: u32) -> u32 {
    // Improved, black stays black, and about half of the light is left.
    let (grey, left) = if better::now().pause_only_darkens { (0.0, 0.49) } else { (0.2, 0.5) };
    draw_sheet(w, at, Sheet { depth: -10.0, colour: [grey; 3], left }, past_the_edges())
}

/// The original's sheets end a point before every edge, which stays bright. With the better pause they go past it.
fn past_the_edges() -> i32 {
    if better::now().pause_only_darkens { 2 } else { 0 }
}

/// `past`: how many points further than the original's on each side.
fn draw_sheet(w: &mut World, at: u32, sheet: Sheet, past: i32) -> u32 {
    let node = begin(w.m, at);
    let width = width_of_picture(w.m);
    let height = w.m.u32(PICTURE_SIZE) >> 16;
    let [x, y] = [width, height].map(|size| (size >> 1) as i32 - 1 + past);
    set_corners(w.m, node, [x, -x], [y, -y], sheet.depth);
    finish(w.m, node, true, sheet.colour, sheet.left);
    at + Node::SIZE_OF_FOUR
}

/// A bar as its record says: whether it is mixed with what lies behind it, left, top, width, height and its colour.
///
/// Two slips of the original do not show, because every bar is black and solid: colours are parts of one, but go up to 255 here; and a mixed bar would
/// hang in the list of the solid ones.
pub fn draw_bar(w: &mut World, record: u32, at: u32) -> u32 {
    /// Two words more than a face has.
    const SIZE: u32 = 0x80;
    let node = begin(w.m, at);
    let m = &mut *w.m;
    let [x, y] = [4, 6].map(|o| m.i16(record + o) as i32);
    let [width, height] = [8, 10].map(|o| m.u16(record + o) as i32);
    set_corners(m, node, [x, x + width - 1], [y, y + height - 1], 0.0);
    let colour = [12, 13, 14].map(|o| m.u8(record + o) as f32);
    let left = if m.i32(record) == 0 { 1.0 } else { 0.5 };
    finish(m, node, false, colour, left);
    at + SIZE
}

/// Room for four corners and a face.
fn begin(m: &mut Mem, at: u32) -> Node {
    begin_part(m);
    for (count, more) in [(CORNER_COUNT, 4), (FACE_COUNT, 1)] {
        let sum = m.i32(count).wrapping_add(more);
        m.set_i32(count, sum);
    }
    Node { at, four: true }
}

fn set_corners(m: &mut Mem, node: Node, x: [i32; 2], y: [i32; 2], depth: f32) {
    let first = m.u32(PART_CORNERS);
    for k in 0..4 {
        let corner = first + CORNER_SIZE * k;
        set_corner(m, corner, x[k as usize % 2] as f32, y[k as usize / 2] as f32, depth);
        node.set_corner(m, k, corner);
    }
}

fn set_corner(m: &mut Mem, at: u32, x: f32, y: f32, z: f32) {
    for (o, v) in [(0, x), (4, y), (8, z)] {
        m.set_f32(at + o, v);
    }
}

fn finish(m: &mut Mem, node: Node, see_through: bool, colour: [f32; 3], left: f32) {
    /// The face in work. Nobody else looks at it.
    const IN_WORK: u32 = 0x52fba0;
    m.set_u32(IN_WORK, node.at);
    node.hang(m, WITHOUT_TEXTURE, see_through);
    node.set_look(m, left.to_bits());
    for k in 0..4 {
        node.set_colour(m, k, colour, left);
    }
}

/// The bar for Bugs' energy: the four corners of its frame, and nearer those of its inside. `points` has their places for a screen of 512 x 240.
///
/// Only the corners are made and no face, so nothing is seen of it.
pub fn place_energy_bar(m: &mut Mem, points: u32) {
    const LAYERS: [f32; 2] = [-200.0, -100.0];
    let first = m.u32(PART_CORNERS);
    let (across, down) = (m.f32(LETTERS_ACROSS) as f64, m.f32(LETTERS_DOWN) as f64);
    for i in 0..8 {
        let (x, y) = (m.i16(points + 4 * i) as f64, -(m.i16(points + 4 * i + 2) as i32) as f64);
        set_corner(m, first + CORNER_SIZE * i, (x * across) as f32, (y * down) as f32, LAYERS[i as usize / 4]);
    }
    let count = m.i32(CORNER_COUNT).wrapping_add(8);
    m.set_i32(CORNER_COUNT, count);
}

#[cfg(test)]
mod tests {
    use super::super::super::better::Better;
    use super::*;
    use super::super::super::script::tests::Nothing;
    use crate::Sim;

    /// The right and lower end of the sheet, seen from the middle, in a picture of 640 x 480.
    fn ends(better: Better, draw: fn(&mut World, u32) -> u32) -> [f32; 2] {
        const AT: u32 = 0x10_0000;
        let mut m = Mem::default();
        m.add(0x46_7000, vec![0; 0x1000]);
        m.add(0x4b_0000, vec![0; 0x8_0000]);
        m.add(0x53_0000, vec![0; 0x10_0000]);
        m.add(0x73_4000, vec![0; 0x2000]);   // the corners
        m.add(AT, vec![0; 0x1000]);
        m.set_u32(PICTURE_SIZE, 480 << 16 | 640);
        m.set_f32(BRIGHTNESS, 0.5);
        better::set(better);
        draw(&mut World { m: &mut m, sim: &Sim {}, out: &mut Nothing::default() }, AT);
        better::set(Better::ORIGINAL);
        let first = m.u32(PART_CORNERS);
        [m.f32(first), m.f32(first + 4)]
    }

    #[test]
    fn a_better_sheet_leaves_no_edge_bright() {
        for draw in [draw_fade, draw_pause] {
            assert_eq!(ends(Better::ORIGINAL, draw), [319.0, 239.0], "a point before the edge");
            let [x, y] = ends(Better { pause_only_darkens: true, ..Better::ORIGINAL }, draw);
            assert!(x > 320.0 && y > 240.0, "{x} {y}");
        }
    }
}
