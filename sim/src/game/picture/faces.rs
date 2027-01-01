//! The faces of a mesh: leaves out what cannot be seen and hangs the rest into the lists the drawing goes through, one row of lists for
//! every texture.
use super::eye::{distance::Fog, CORNER_SIZE, FARTHEST, PART_CORNERS, PICTURE_SIZE};
use super::super::{better, World};
use crate::mem::Mem;

/// Where the numbers of a face lie in the level's data. Places count in half words from the face, those of colours in bytes.
#[derive(Clone, Copy)]
pub struct Format {
    /// half words from one face to the next
    pub size: u32,
    corners: [u8; 4],
    four: bool,
    picture: Picture,
    colours: u8,
    /// a colour for every corner, not one for all
    shaded: bool,
}

/// What a face shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Picture {
    /// only its colour
    Plain,
    /// a whole texture: the place of its number
    Whole(u8),
    /// a part of a texture, given by a place in it for each corner
    Part(u8),
}

/// A kind of face by its number in the level's data.
pub fn format(kind: u8) -> Option<Format> {
    let three = |size, a, b, c, picture, colours, shaded| Format { size, corners: [a, b, c, c], four: false, picture, colours, shaded };
    let four = |size, first, picture, colours, shaded| Format { size, corners: [first, first + 1, first + 2, first + 3], four: true, picture, colours, shaded };
    Some(match kind {
        0x34 => three(12, 10, 11, 7, Picture::Part(3), 16, false),
        0x38 => four(14, 10, Picture::Part(3), 16, false),
        0x3c => three(16, 14, 15, 7, Picture::Part(3), 16, true),
        0x40 => four(20, 16, Picture::Part(3), 16, true),
        0x48 => three(12, 8, 9, 10, Picture::Plain, 4, true),
        0x4a => three(14, 10, 11, 12, Picture::Whole(2), 8, true),
        0x4c => four(14, 10, Picture::Plain, 4, true),
        0x4e => four(16, 12, Picture::Whole(2), 8, true),
        _ => return None,
    })
}

/// The part of the picture a mesh is seen through, half of its width and height, and its distance.
#[derive(Clone, Copy, Debug)]
pub struct Window {
    pub half_width: i32,
    pub half_height: i32,
    pub farthest: f32,
}

impl Window {
    /// With a wide picture more above and below counts as seen, so that nothing appears at its edge.
    pub fn load(m: &Mem) -> Window {
        let size = m.u32(PICTURE_SIZE);
        let (width, height) = (size & 0xffff, size >> 16);
        let height = if better::now().wide.is_some() { (height * 130 / 100).min(0xffff) } else { height };
        Window { half_width: (width >> 1) as i32, half_height: (height >> 1) as i32, farthest: m.f32(FARTHEST) }
    }

    /// Generated code reads the window here.
    pub fn store(&self, m: &mut Mem, second_offset: f32) {
        m.set_i32(0x621614, self.half_width);
        m.set_i32(0x621610, -self.half_width);
        m.set_i32(0x62161c, self.half_height);
        m.set_i32(0x621618, -self.half_height);
        m.set_f32(0x5f8530, self.farthest);
        let nearest = m.u32(super::eye::NEAREST);
        m.set_u32(0x621604, nearest);
        m.set_f32(0x621600, second_offset);
    }
}

#[derive(Clone, Copy)]
struct Corner {
    address: u32,
    x: f32,
    y: f32,
    z: f32,
    marks: u32,
}

const TWO_SIDED: u8 = 2;
/// of a corner's marks
const OVER_THE_EDGE: u32 = 2;
const SEE_THROUGH: u8 = 8;

/// One face in the level's data.
#[derive(Clone, Copy)]
struct Face<'a> {
    at: u32,
    format: &'a Format,
}

impl Face<'_> {
    fn corner(&self, m: &Mem, k: usize) -> Corner {
        let address = (m.u16(self.at + 2 * self.format.corners[k] as u32) as u32 * CORNER_SIZE).wrapping_add(m.u32(PART_CORNERS));
        Corner { address, x: m.f32(address), y: m.f32(address + 4), z: m.f32(address + 8), marks: m.u32(address + 12) }
    }

    fn flags(&self, m: &Mem) -> u8 {
        m.u8(self.at + 2)
    }

    /// All corners lie behind the eye, too far away, or beyond the same edge. The upper edge is not asked, as in the original.
    fn is_outside(&self, m: &Mem, w: &Window) -> bool {
        let corners: [Corner; 4] = std::array::from_fn(|k| self.corner(m, k));
        let corners = &corners[..if self.format.four { 4 } else { 3 }];
        let all = |test: &dyn Fn(&Corner) -> bool| corners.iter().all(test);
        let (right, bottom) = (w.half_width as f32, w.half_height as f32);
        all(&|c| 0.0 < c.z) || all(&|c| c.z < w.farthest) || all(&|c| right < c.x) || all(&|c| c.x < -right) || all(&|c| bottom < c.y)
    }

    /// Its back is turned to the eye. A face of four corners can be bent: the original asks only its first half, `both_halves` both.
    fn is_turned_away(&self, m: &Mem, both_halves: bool) -> bool {
        let away = |a: Corner, b: Corner, c: Corner| {
            let d = |p: f32, q: f32| p as f64 - q as f64;
            d(c.y, b.y) * d(a.x, b.x) - d(c.x, b.x) * d(a.y, b.y) < 0.0
        };
        let c = |k| self.corner(m, k);
        away(c(0), c(1), c(2)) && !(both_halves && self.format.four && !away(c(1), c(3), c(2)))
    }

    fn colour(&self, m: &Mem, k: usize) -> [f32; 3] {
        let first = self.at + self.format.colours as u32 + if self.format.shaded { 4 * k as u32 } else { 0 };
        std::array::from_fn(|i| fraction(m.u8(first + i as u32)))
    }

    /// The place in the texture for a corner.
    fn place(&self, m: &Mem, k: usize) -> Option<[f32; 2]> {
        match self.format.picture {
            Picture::Plain => None,
            Picture::Whole(_) => Some(texture_place(m, WHOLE[k])),
            Picture::Part(_) => {
                let a = self.at + [4, 8, 12, 14][k];
                Some(texture_place(m, [m.u8(a), m.u8(a + 1)]))
            }
        }
    }

    /// The row of lists for its texture, and how it is mixed with what lies behind it, if it is see-through.
    fn texture(&self, m: &Mem) -> (u32, usize) {
        const ROW_OF: u32 = 0x4e5e80;
        let (number, look) = match self.format.picture {
            // Without a texture the original looks at the first byte of the face, which is the number of faces in the first one.
            Picture::Plain => (0, 0),
            Picture::Whole(at) => (m.u16(self.at + 2 * at as u32), 2 * (at as u32 + 1)),
            Picture::Part(at) => (m.u16(self.at + 2 * at as u32), 2 * (at as u32 + 2)),
        };
        (m.u32(ROW_OF + 4 * number as u32), (m.u8(self.at + look) >> 5 & 3) as usize)
    }
}

/// A byte as a part of one. The original's table has six digits.
pub fn fraction(byte: u8) -> f32 {
    ((byte as f64 / 255.0 * 1e6).round() / 1e6) as f32
}

/// The places in a texture for the four corners of a face that shows all of it.
pub const WHOLE: [[u8; 2]; 4] = [[0, 255], [255, 255], [0, 0], [255, 0]];

/// A place in a texture in the drawing's numbers. They are not simply parts of one: at the start the original narrows the two tables as the
/// graphics card needs it, so that nothing shows at the edges that belongs to the other side.
pub fn texture_place(m: &Mem, [u, v]: [u8; 2]) -> [f32; 2] {
    const ACROSS: u32 = 0x467f50;
    const DOWN: u32 = 0x468350;
    [m.f32(ACROSS + 4 * u as u32), m.f32(DOWN + 4 * v as u32)]
}

/// The texture rows: solid and see-through, each for three and for four corners.
pub const LISTS: u32 = 0x4e7dc0;
pub const SOLID_ROWS: u32 = 0x622600;
pub const SEE_THROUGH_ROWS: u32 = 0x621620;
/// On which level see-through faces are drawn: 2 for Bugs and the shadows, so that they come after the level's.
pub const LEVEL: u32 = 0x7bd970;
/// The next free face in the picture's store, and how many there are.
pub const NEXT: u32 = 0x4efb8c;
pub const FACE_COUNT: u32 = 0x4e5e40;

/// A face as the drawing reads it.
#[derive(Clone, Copy)]
pub struct Node {
    pub at: u32,
    pub four: bool,
}

impl Node {
    pub const SIZE_OF_THREE: u32 = 0x5c;
    pub const SIZE_OF_FOUR: u32 = 0x78;

    pub fn corners(self) -> u32 {
        3 + self.four as u32
    }

    pub fn corner(self, m: &Mem, k: u32) -> u32 {
        m.u32(self.at + 4 * k)
    }

    /// The next face of its list; its address is 0 behind the last.
    pub fn next(self, m: &Mem) -> Node {
        Node { at: m.u32(self.at + 4 * self.corners()), ..self }
    }

    pub fn place(self, m: &Mem, k: u32) -> [f32; 2] {
        let a = self.at + 4 * (self.corners() + 1 + 2 * k);
        [m.f32(a), m.f32(a + 4)]
    }

    /// Red, green, blue, and how much of it is there: 1 = nothing shines through.
    pub fn colour(self, m: &Mem, k: u32) -> [f32; 4] {
        let a = self.at + 4 * (3 * self.corners() + 2 + 4 * k);
        std::array::from_fn(|i| m.f32(a + 4 * i as u32))
    }

    pub fn set_corner(self, m: &mut Mem, k: u32, corner: u32) {
        m.set_u32(self.at + 4 * k, corner);
    }

    pub fn set_place(self, m: &mut Mem, k: u32, [u, v]: [f32; 2]) {
        let a = self.at + 4 * (self.corners() + 1 + 2 * k);
        m.set_f32(a, u);
        m.set_f32(a + 4, v);
    }

    /// How a see-through face is mixed. Nobody writes it for a solid one.
    pub fn set_look(self, m: &mut Mem, look: u32) {
        m.set_u32(self.at + 4 * (3 * self.corners() + 1), look);
    }

    pub fn set_colour(self, m: &mut Mem, k: u32, [r, g, b]: [f32; 3], left: f32) {
        let a = self.at + 4 * (3 * self.corners() + 2 + 4 * k);
        for (i, v) in [r, g, b, left].into_iter().enumerate() {
            m.set_f32(a + 4 * i as u32, v);
        }
    }

    /// Hangs it before the first of its list, and marks the row.
    pub fn hang(self, m: &mut Mem, row: u32, see_through: bool) {
        let head = LISTS + 16 * row + 4 * self.four as u32 + 8 * see_through as u32;
        let old = m.u32(head);
        m.set_u32(self.at + 4 * self.corners(), old);
        m.set_u32(head, self.at);
    }

    pub fn mark_row(m: &mut Mem, row: u32, see_through: bool, level: u16) {
        m.set_u16(if see_through { SEE_THROUGH_ROWS } else { SOLID_ROWS } + 2 * row, if see_through { level } else { 1 });
    }
}

/// The look of a see-through face in the drawing's numbers.
pub fn look_value(m: &Mem, look: usize) -> u32 {
    m.u32(0x467730 + 4 * look as u32)
}

/// Makes the faces of one run in the level's data and gives the end of what it wrote. `at`: where the first face goes.
pub fn make(w: &mut World, window: &Window, run: u32, count: u16, format: &Format, at: u32) -> u32 {
    let faces = (0..count as u32).map(|i| Face { at: run + i * 2 * format.size, format });
    let seen: Vec<Face> = faces.filter(|f| !f.is_outside(w.m, window)).collect();
    // Two-sidedness is asked only of the first face that is left; it counts for the whole run.
    let one_sided = seen.first().is_some_and(|f| f.flags(w.m) & TWO_SIDED == 0);
    let both_halves = one_sided && better::now().both_halves;
    let fog = Fog::load(w.m);
    let level = w.m.i32(LEVEL) as u16;
    let whole = better::now().whole_faces;
    let mut next = at;
    let mut made = 0;
    for face in seen {
        if one_sided && face.is_turned_away(w.m, both_halves) {
            continue;
        }
        let c: [Corner; 4] = std::array::from_fn(|k| face.corner(w.m, k));
        // A face over the edge of the screen is cut into two of three corners. Modern does not need that.
        let split = format.four && !whole && c.iter().any(|c| c.marks & OVER_THE_EDGE != 0);
        if format.four && !split {
            let node = Node { at: next, four: true };
            let foggy = write(w.m, &face, node, [0, 1, 2, 3], &c, [0, 1, 2, 3], &fog);
            hang(w, &face, &[(node, foggy)], level);
            next += Node::SIZE_OF_FOUR;
            made += 1;
        } else {
            let first = Node { at: next, four: false };
            let foggy = write(w.m, &face, first, [0, 1, 2, 2], &c, [0, 1, 2, 2], &fog);
            next += Node::SIZE_OF_THREE;
            made += 1;
            if split {
                // The second half takes its fog from the corners of the first: a slip of the original.
                let second = Node { at: next, four: false };
                let foggy_2 = write(w.m, &face, second, [1, 3, 2, 2], &c, [0, 1, 2, 2], &fog);
                next += Node::SIZE_OF_THREE;
                made += 1;
                hang(w, &face, &[(first, foggy), (second, foggy_2)], level);
            } else {
                hang(w, &face, &[(first, foggy)], level);
            }
        }
    }
    let total = w.m.i32(FACE_COUNT).wrapping_add(made);
    w.m.set_i32(FACE_COUNT, total);
    next
}

/// Fills a node with the `corners` of a face; `fogged`: the corners whose distance decides about the fog. Tells whether any is in it.
fn write(m: &mut Mem, face: &Face, node: Node, corners: [usize; 4], c: &[Corner; 4], fogged: [usize; 4], fog: &Fog) -> bool {
    let mut foggy = false;
    for k in 0..node.corners() as usize {
        let left = fog.left_at(c[fogged[k]].z);
        foggy |= left.is_some();
        let colour = face.colour(m, corners[k]);
        node.set_colour(m, k as u32, colour, left.unwrap_or(1.0));
        if let Some(place) = face.place(m, corners[k]) {
            node.set_place(m, k as u32, place);
        }
        node.set_corner(m, k as u32, c[corners[k]].address);
    }
    foggy
}

/// Hangs the one or two nodes of a face into its texture's lists. What is in the fog goes to the see-through ones.
fn hang(w: &mut World, face: &Face, nodes: &[(Node, bool)], level: u16) {
    const MIXED_ROWS: u32 = 0x52fd74;
    let (row, look) = face.texture(w.m);
    if face.flags(w.m) & SEE_THROUGH != 0 {
        let mixed = w.m.i32(MIXED_ROWS.wrapping_add(4 * (look as u32).wrapping_add(row.wrapping_mul(12))));
        let second = nodes.get(1).map_or(0, |n| n.0.at as i32);
        // The PlayStation's look can choose another row here.
        let mixed = w.out.prim_variant(w.m, mixed, row as i32, nodes[0].0.at as i32, second, look as i32) as u32;
        let to = if mixed == 0 { row } else { mixed };
        for (node, _) in nodes {
            if mixed != 0 {
                let value = look_value(w.m, look);
                node.set_look(w.m, value);
            }
            node.hang(w.m, to, mixed != 0);
        }
        Node::mark_row(w.m, to, mixed != 0, level);
        return;
    }
    for (node, foggy) in nodes {
        node.hang(w.m, row, *foggy);
    }
    let any = nodes.iter().any(|n| n.1);
    // Of two halves only one can be in the fog. Then the row of the solid ones stays without its mark, as in the original.
    Node::mark_row(w.m, row, any, level);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_become_fractions() {
        assert_eq!([fraction(0), fraction(1), fraction(2), fraction(255)], [0.0, 0.003922, 0.007843, 1.0]);
    }

    #[test]
    fn faces_of_every_kind_fit_into_their_size() {
        for kind in [0x34, 0x38, 0x3c, 0x40, 0x48, 0x4a, 0x4c, 0x4e] {
            let f = format(kind).unwrap();
            let corners = if f.four { 4 } else { 3 };
            assert!(f.corners.iter().all(|&c| (c as u32) < f.size), "{kind:#x}");
            assert!(f.colours as u32 + if f.shaded { 4 * corners } else { 4 } <= 2 * f.size, "{kind:#x}");
        }
        assert!(format(0x10).is_none() && format(0x44).is_none());
    }

    /// Corners at the given places on the screen, all at the same distance, and a plain face of four with them.
    fn face_over(places: [(f32, f32); 4], z: f32) -> (Mem, Format) {
        let mut m = Mem::default();
        m.add(0x10_0000, vec![0; 0x1000]);
        m.add(0x623000, vec![0; 0x1000]);
        m.set_u32(PART_CORNERS, 0x10_0800);
        for (i, (x, y)) in places.into_iter().enumerate() {
            let a = 0x10_0800 + 16 * i as u32;
            m.set_f32(a, x);
            m.set_f32(a + 4, y);
            m.set_f32(a + 8, z);
            m.set_u16(0x10_0000 + 2 * (10 + i as u32), i as u16);
        }
        (m, format(0x4c).unwrap())
    }

    const WINDOW: Window = Window { half_width: 160, half_height: 120, farthest: -4000.0 };

    #[test]
    fn what_cannot_be_seen_is_left_out() {
        let outside = |dx: f32, dy: f32, z: f32| {
            let (m, f) = face_over([(dx, dy), (dx + 10.0, dy), (dx, dy + 10.0), (dx + 10.0, dy + 10.0)], z);
            Face { at: 0x10_0000, format: &f }.is_outside(&m, &WINDOW)
        };
        assert!(!outside(0.0, 0.0, -100.0) && !outside(155.0, 0.0, -100.0));
        assert!(outside(161.0, 0.0, -100.0) && outside(-171.0, 0.0, -100.0) && outside(0.0, 121.0, -100.0));
        assert!(outside(0.0, 0.0, 1.0) && outside(0.0, 0.0, -4001.0));
        // The upper edge is not asked.
        assert!(!outside(0.0, -500.0, -100.0));
    }

    #[test]
    fn a_bent_face_is_seen_by_its_second_half() {
        let square = [(0.0, 0.0), (10.0, 0.0), (0.0, 10.0), (10.0, 10.0)];
        let (m, f) = face_over(square, -100.0);
        let front = !Face { at: 0x10_0000, format: &f }.is_turned_away(&m, false);
        let (m, f) = face_over([square[1], square[0], square[3], square[2]], -100.0);
        let back = !Face { at: 0x10_0000, format: &f }.is_turned_away(&m, false);
        assert_ne!(front, back);
        // First half turned away, second half not.
        let away = if front { [square[1], square[0], square[3], square[2]] } else { square };
        let mut bent = away;
        bent[3] = (5.0, -30.0);
        let (m, f) = face_over(bent, -100.0);
        let face = Face { at: 0x10_0000, format: &f };
        assert!(face.is_turned_away(&m, false));
        assert!(!face.is_turned_away(&m, true));
    }
}
