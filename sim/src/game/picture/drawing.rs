//! The end of a picture: the lists of faces that were made (`faces`) go to the graphics card, texture by texture, and the lists are empty again.
//! This is the original's way, with a depth buffer: solid faces in any order, see-through ones from far to near. `ordered` in the renderer is the other
//! way, that of the PlayStation; it uses the same pieces.
use super::super::World;
use super::faces::{Node, FACE_COUNT, LISTS, SEE_THROUGH_ROWS, SOLID_ROWS};
use crate::mem::Mem;

/// The functions of OpenGL, by their places in the program's table, and its numbers.
pub mod gl {
    pub const CLEAR: u32 = 0x7c6318;
    pub const MATRIX_MODE: u32 = 0x7c90ac;
    pub const LOAD_IDENTITY: u32 = 0x7c9090;
    pub const DISABLE: u32 = 0x7c639c;
    pub const ENABLE: u32 = 0x7c632c;
    pub const BEGIN: u32 = 0x7c64d8;
    pub const END: u32 = 0x7c62a8;
    pub const COLOUR_3: u32 = 0x7c64c0;
    pub const COLOUR_4: u32 = 0x7c64ac;
    pub const PLACE: u32 = 0x7c905c;
    pub const CORNER: u32 = 0x7c6538;
    pub const BIND_TEXTURE: u32 = 0x7c6368;
    pub const MIXING: u32 = 0x7c63c8;
    pub const FLUSH: u32 = 0x7c63a4;
    pub const FINISH: u32 = 0x7c90c4;

    pub const COLOUR_AND_DEPTH: u32 = 0x4100;
    pub const MODEL_VIEW: u32 = 0x1700;
    pub const TEXTURES: u32 = 0xde1;
    pub const BLEND: u32 = 0xbe2;
    pub const ALPHA_TEST: u32 = 0xbc0;
    pub const TRIANGLES: u32 = 4;
    pub const QUADS: u32 = 7;
    pub const SOURCE_ALPHA: u32 = 0x302;
    pub const ONE_MINUS_SOURCE_ALPHA: u32 = 0x303;
}

/// The renderer draws nothing (while a level loads).
const SWITCHED_OFF: u32 = 0x4b1d00;
/// How many textures there are; row 0 of the lists is for faces without one.
const TEXTURE_COUNT: u32 = 0x4b1c90;
/// In the record of a texture (0x30 bytes): parts of it can be seen through.
const HAS_SEE_THROUGH_POINTS: u32 = 0x52fd69;
const TEXTURE_RECORD: u32 = 0x30;
/// The setting for the brightness: on, and what every colour is multiplied by.
const BRIGHTER: u32 = 0x4b3232;
pub const BRIGHTNESS: u32 = 0x467740;
/// How see-through faces are mixed with what is behind them: two of OpenGL's numbers.
const MIXED_BY: [u32; 2] = [0x4ac028, 0x4ac02c];
/// Whether points that are nearly clear are left out among the faces drawn from far to near.
const CLEAR_POINTS_LEFT_OUT: u32 = 0x4ac030;
/// The store of corners: how much is used, and up to where it was used when the thing began.
const CORNERS_USED: [u32; 2] = [0x623654, 0x623650];

/// The levels of the see-through lists that are drawn one after the other, on top of what is sorted: Bugs, the shadows and what the pause menu shows.
pub const ON_TOP: std::ops::RangeInclusive<u16> = 2..=4;

/// In which order the corners go to the card.
pub const THREE: [u32; 3] = [2, 1, 0];
pub const FOUR: [u32; 4] = [2, 3, 1, 0];
/// The see-through faces without a texture have their three corners the other way round.
pub const THREE_WITHOUT_TEXTURE: [u32; 3] = [0, 1, 2];

pub fn call(w: &mut World, function: u32, with: &[u32]) {
    crate::kinds::indirect(w.m, w.sim, w.out, function, with);
}

/// One of the four lists of a texture.
pub fn list(m: &Mem, row: u32, see_through: bool, four: bool) -> impl Iterator<Item = Node> + use<> {
    let first = Node { at: m.u32(LISTS + 16 * row + 4 * four as u32 + 8 * see_through as u32), four };
    // Drawing changes the colours only, so the whole list can be read first.
    std::iter::successors(Some(first), |n| Some(n.next(m))).take_while(|n| n.at != 0).collect::<Vec<_>>().into_iter()
}

/// Both lists, those with three corners first.
pub fn both(m: &Mem, row: u32, see_through: bool) -> impl Iterator<Item = Node> + use<> {
    list(m, row, see_through, false).chain(list(m, row, see_through, true))
}

/// The level a texture's list was marked with; 0: nothing in it.
pub fn level(m: &Mem, row: u32, see_through: bool) -> u16 {
    m.u16(if see_through { SEE_THROUGH_ROWS } else { SOLID_ROWS } + 2 * row)
}

/// The textures whose lists have this level.
pub fn rows(m: &Mem, see_through: bool, wanted: u16) -> Vec<u32> {
    (1..=texture_count(m)).filter(|&row| level(m, row, see_through) == wanted).collect()
}

pub fn texture_count(m: &Mem) -> u32 {
    m.i32(TEXTURE_COUNT).max(0) as u32
}

pub fn has_see_through_points(m: &Mem, row: u32) -> bool {
    m.u8(HAS_SEE_THROUGH_POINTS + TEXTURE_RECORD * row) != 0
}

pub fn mixed_by(m: &Mem) -> [u32; 2] {
    MIXED_BY.map(|a| m.u32(a))
}

pub fn clear_points_left_out(m: &Mem) -> bool {
    m.u32(CLEAR_POINTS_LEFT_OUT) != 0
}

fn shape(four: bool) -> u32 {
    if four { gl::QUADS } else { gl::TRIANGLES }
}

/// The corners of a face without a texture: their colours, never see-through.
pub fn plain_corners(w: &mut World, face: Node) {
    for &k in order(face) {
        let [r, g, b, _] = face.colour(w.m, k);
        call(w, gl::COLOUR_3, &[r, g, b].map(f32::to_bits));
        let corner = face.corner(w.m, k);
        call(w, gl::CORNER, &[corner]);
    }
}

pub fn corners(w: &mut World, face: Node, order: &[u32]) {
    for &k in order {
        let (colour, place, corner) = (face.colour(w.m, k), face.place(w.m, k), face.corner(w.m, k));
        call(w, gl::COLOUR_4, &colour.map(f32::to_bits));
        call(w, gl::PLACE, &place.map(f32::to_bits));
        call(w, gl::CORNER, &[corner]);
    }
}

pub fn order(face: Node) -> &'static [u32] {
    if face.four { &FOUR } else { &THREE }
}

/// One face, between begin and end. The port is asked first how it is mixed (`node_blend`: the PlayStation's ways).
pub fn face(w: &mut World, face: Node, corners: impl FnOnce(&mut World, Node)) {
    w.out.node_blend(w.m, face.at as i32);
    call(w, gl::BEGIN, &[shape(face.four)]);
    corners(w, face);
    call(w, gl::END, &[]);
}

/// A list with a begin and an end around it, too, though each face has its own.
fn wrapped(w: &mut World, four: bool, faces: impl Iterator<Item = Node>, order: &[u32]) {
    call(w, gl::BEGIN, &[shape(four)]);
    for f in faces {
        face(w, f, |w, f| corners(w, f, order));
    }
    call(w, gl::END, &[]);
}

fn textured(w: &mut World, row: u32, see_through: bool, four: bool) {
    let mut faces = list(w.m, row, see_through, four).peekable();
    if faces.peek().is_some() {
        wrapped(w, four, faces, if four { &FOUR } else { &THREE });
    }
}

fn bind(w: &mut World, row: u32) {
    call(w, gl::BIND_TEXTURE, &[gl::TEXTURES, row]);
}

/// The setting for the brightness: multiplies the colours of the faces that are drawn, but not of the see-through ones without a texture.
pub fn brighten(m: &mut Mem) {
    if m.u8(BRIGHTER) == 0 {
        return;
    }
    let by = m.f32(BRIGHTNESS);
    let solid = [0].into_iter().chain(rows(m, false, 1)).map(|row| (row, false));
    let see_through = (1..=*ON_TOP.end()).flat_map(|level| rows(m, true, level)).map(|row| (row, true));
    for (row, see_through) in solid.chain(see_through).collect::<Vec<_>>() {
        for face in both(m, row, see_through) {
            for k in 0..face.corners() {
                let [r, g, b, left] = face.colour(m, k);
                face.set_colour(m, k, [r, g, b].map(|c| by * c), left);
            }
        }
    }
}

/// Wipes the picture, and everything off.
pub fn begin(w: &mut World) {
    call(w, gl::CLEAR, &[gl::COLOUR_AND_DEPTH]);
    call(w, gl::MATRIX_MODE, &[gl::MODEL_VIEW]);
    call(w, gl::LOAD_IDENTITY, &[]);
    for what in [gl::TEXTURES, gl::BLEND, gl::ALPHA_TEST] {
        call(w, gl::DISABLE, &[what]);
    }
}

/// How far away a face is: the middle of its corners' depths. What is seen has negative ones.
fn depth(m: &Mem, face: Node) -> f32 {
    /// the program's number, 32 bits
    const THIRD: f32 = 1.0 / 3.0;
    let sum: f64 = (0..face.corners()).map(|k| m.f32(face.corner(m, k) + 8) as f64).sum();
    (sum * if face.four { 0.25 } else { THIRD as f64 }) as f32
}

/// From far to near. The way of sorting decides which of two equally far faces comes first, so it is the original's: every place is compared with all
/// that come after it.
fn sort<T>(faces: &mut [(f32, T)]) {
    for i in 0..faces.len() {
        for j in i + 1..faces.len() {
            if faces[j].0 < faces[i].0 {
                faces.swap(i, j);
            }
        }
    }
}

/// What a face looks like to the card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    /// 0: only its colours
    pub texture: u32,
    /// the picture behind it shines through
    pub mixed: bool,
    /// its points that are nearly clear are left out
    pub clear_left_out: bool,
    /// its corners can be partly clear
    pub fades: bool,
}

/// A face in the order of drawing, and in which order its corners go to the card.
#[derive(Clone, Copy)]
pub struct Piece {
    pub face: Node,
    pub look: Look,
    pub order: &'static [u32],
}

/// More faces than the game's store has room for (a million bytes, 92 and more for a face). A list that goes round in a circle ends here, too.
pub const MOST_FACES: usize = 20_000;

/// What reading a picture's faces needs beside them. It is kept and used again.
#[derive(Default)]
pub struct Aside {
    sorted: Vec<(f32, (u32, Node))>,
    later: Vec<u32>,
}

/// One of the four lists of a texture, read while it is gone through: for those who change nothing.
pub fn walk(m: &Mem, row: u32, see_through: bool, four: bool) -> impl Iterator<Item = Node> + use<'_> {
    let first = Node { at: m.u32(LISTS + 16 * row + 4 * four as u32 + 8 * see_through as u32), four };
    std::iter::successors(Some(first), |n| Some(n.next(m))).take_while(|n| n.at != 0)
}

fn walk_both(m: &Mem, row: u32, see_through: bool) -> impl Iterator<Item = Node> + use<'_> {
    walk(m, row, see_through, false).chain(walk(m, row, see_through, true))
}

/// The textures whose lists have this level, as `rows`.
pub fn walk_rows(m: &Mem, see_through: bool, wanted: u16) -> impl Iterator<Item = u32> + use<'_> {
    (1..=texture_count(m)).filter(move |&row| level(m, row, see_through) == wanted)
}

/// All faces of the picture in the original's order: solid ones; see-through ones without a texture; the others from far to near; and what lies on top.
/// The same order as `draw`, without OpenGL. `add` takes one after the other and says None when it has no room left; then, or with more than
/// `MOST_FACES` to sort, the reading ends with None.
pub fn pieces(m: &Mem, aside: &mut Aside, mut add: impl FnMut(Piece) -> Option<()>) -> Option<()> {
    let Aside { sorted, later } = aside;
    sorted.clear();
    later.clear();
    let mut add = |face: Node, texture: u32, mixed: bool, clear_left_out: bool, fades: bool, order: &'static [u32]| {
        add(Piece { face, look: Look { texture, mixed, clear_left_out, fades }, order })
    };
    for f in walk_both(m, 0, false) {
        add(f, 0, false, false, false, order(f))?;
    }
    for row in walk_rows(m, false, 1) {
        if has_see_through_points(m, row) {
            later.push(row);
            continue;
        }
        for f in walk_both(m, row, false) {
            add(f, row, false, false, true, order(f))?;
        }
    }
    for f in walk(m, 0, true, true) {
        add(f, 0, true, true, true, &FOUR)?;
    }
    for f in walk(m, 0, true, false) {
        add(f, 0, true, true, true, &THREE_WITHOUT_TEXTURE)?;
    }
    for (row, see_through) in walk_rows(m, true, 1).map(|row| (row, true)).chain(later.iter().map(|&row| (row, false))) {
        for f in walk_both(m, row, see_through) {
            if sorted.len() == MOST_FACES {
                return None;
            }
            sorted.push((depth(m, f), (row, f)));
        }
    }
    sort(sorted);
    for &(_, (row, f)) in sorted.iter() {
        add(f, row, true, clear_points_left_out(m), true, order(f))?;
    }
    for row in ON_TOP.flat_map(|level| walk_rows(m, true, level)) {
        for f in walk(m, row, true, true) {
            add(f, row, true, true, true, &FOUR)?;
        }
    }
    Some(())
}

/// The original's order: solid faces; see-through ones without a texture; the others sorted; and what lies on top.
pub fn draw(w: &mut World) {
    begin(w);
    for f in both(w.m, 0, false) {
        face(w, f, plain_corners);
    }
    call(w, gl::COLOUR_4, &[1.0f32.to_bits(); 4]);

    call(w, gl::ENABLE, &[gl::TEXTURES]);
    call(w, gl::DISABLE, &[gl::BLEND]);
    call(w, gl::DISABLE, &[gl::ALPHA_TEST]);
    let (later, now): (Vec<u32>, Vec<u32>) = rows(w.m, false, 1).into_iter().partition(|&row| has_see_through_points(w.m, row));
    for row in now {
        bind(w, row);
        textured(w, row, false, false);
        textured(w, row, false, true);
    }

    call(w, gl::ENABLE, &[gl::ALPHA_TEST]);
    call(w, gl::ENABLE, &[gl::BLEND]);
    let by = mixed_by(w.m);
    call(w, gl::MIXING, &by);
    call(w, gl::DISABLE, &[gl::TEXTURES]);
    let (three, four) = (list(w.m, 0, true, false), list(w.m, 0, true, true));
    wrapped(w, true, four, &FOUR);
    wrapped(w, false, three, &THREE_WITHOUT_TEXTURE);

    let see_through = rows(w.m, true, 1).into_iter().map(|row| (row, true)).chain(later.into_iter().map(|row| (row, false)));
    let mut sorted: Vec<(f32, (u32, Node))> =
        see_through.flat_map(|(row, see_through)| both(w.m, row, see_through).map(move |f| (row, f))).map(|(row, f)| (depth(w.m, f), (row, f))).collect();
    sort(&mut sorted);
    call(w, gl::ENABLE, &[gl::TEXTURES]);
    call(w, if clear_points_left_out(w.m) { gl::ENABLE } else { gl::DISABLE }, &[gl::ALPHA_TEST]);
    for (_, (row, f)) in sorted {
        bind(w, row);
        // As `face`, but the port is asked after the begin.
        call(w, gl::BEGIN, &[shape(f.four)]);
        w.out.node_blend(w.m, f.at as i32);
        corners(w, f, order(f));
        call(w, gl::END, &[]);
    }

    // Faces with three corners are never drawn on these levels. A shadow over the edge of the screen is cut into two of them, so the original loses
    // it; Modern does not cut faces (`better::now().whole_faces`).
    call(w, gl::ENABLE, &[gl::ALPHA_TEST]);
    for level in ON_TOP {
        for row in rows(w.m, true, level) {
            bind(w, row);
            textured(w, row, true, true);
        }
    }
    call(w, gl::MIXING, &[gl::SOURCE_ALPHA, gl::ONE_MINUS_SOURCE_ALPHA]);
}

/// Draws the picture that was made and empties the lists. `ordered`: the port's other way of drawing, if it is on.
pub fn finish(w: &mut World, ordered: Option<impl FnOnce(&mut World)>) {
    if w.m.u32(SWITCHED_OFF) == 0 && w.m.i32(FACE_COUNT) > 0 {
        brighten(w.m);
        match ordered {
            Some(draw) => draw(w),
            None => draw(w),
        }
    }
    call(w, gl::FLUSH, &[]);
    call(w, gl::FINISH, &[]);
    empty(w.m);
}

fn empty(m: &mut Mem) {
    empty_lists(m);
    CORNERS_USED.map(|a| m.set_u32(a, 0));
}

/// No faces are waiting any more.
pub fn empty_lists(m: &mut Mem) {
    for row in 0..=texture_count(m) {
        for k in 0..4 {
            m.set_u32(LISTS + 16 * row + 4 * k, 0);
        }
        m.set_u16(SOLID_ROWS + 2 * row, 0);
        m.set_u16(SEE_THROUGH_ROWS + 2 * row, 0);
    }
    m.set_i32(FACE_COUNT, 0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equally_far_faces_change_places() {
        // The far one goes to the front, and the first of the two equal ones to where it was: behind the second.
        let mut faces = [(-5.0, 'a'), (-5.0, 'b'), (-9.0, 'c')];
        sort(&mut faces);
        assert_eq!(faces.map(|f| f.1), ['c', 'b', 'a']);
        // What is no number stays where it is.
        let mut faces = [(f32::NAN, 'a'), (-5.0, 'b'), (-9.0, 'c')];
        sort(&mut faces);
        assert_eq!(faces.map(|f| f.1), ['a', 'c', 'b']);
    }
}
