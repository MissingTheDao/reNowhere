//! The faces of a picture straight to the graphics card's lists, without OpenGL in between (0.5.0).
//!
//! `sim/src/game/picture/drawing.rs` says which faces there are, in which order, and what each looks like; `glhost/faces.rs` says what the port's settings
//! make of them; here they become the two lists the renderer takes: corners (three for every triangle) and draws (a run of corners with one look).
//! That is how pictures are drawn; DRAW=old: through OpenGL, as up to 0.4.x. DRAWCHECK=1: the old way draws, and at the end of every picture the lists of both are compared.
use retro_gl11::state::{persp_subdivide, DrawCall, Op, PipelineKey, Vertex, PERSP};
use sim::game::picture::drawing::{self, Look};
use sim::game::World;
use std::cell::{Cell, RefCell};
use std::sync::atomic::Ordering::Relaxed;
use crate::lists::{note_faces, MOST_FACES, MOST_PICTURES};

/// A corner as the game made it; `at`: its place in the store of corners.
#[derive(Clone, Copy, Default)]
pub struct Corner { pub at: u32, pub place: [f32; 3], pub in_texture: [f32; 2], pub colour: [f32; 4] }

/// `node`: where the game keeps the face.
/// `depth`: how it is compared with what is there already, and whether it leaves its own depth; None: as everything else.
pub struct Face { pub node: u32, pub look: Look, pub depth: Option<(u32, u32)>, pub four: bool, pub corners: [Corner; 4] }

/// `on_top`: the textures that were looked at on the levels on top, drawn with or not. `ordered`: the PlayStation's order, without comparing depths.
#[derive(Default)]
pub struct Picture { pub faces: Vec<Face>, pub mixed_by: (u32, u32), pub on_top: Vec<u32>, pub ordered: bool }

impl Picture {
    /// One of the see-through faces that are drawn from far to near. The old way asks how such a face is mixed only after its begin (`node_blend`).
    pub fn is_sorted(&self, look: &Look) -> bool { !self.ordered && look.mixed && look.texture != 0 && !self.on_top.contains(&look.texture) }

    /// The colour, and the place in a texture, that stay behind for what is drawn next: the last corner's. A face of only colours has no place. After the
    /// solid faces of only colours the original's order says white once more; the PlayStation's, where such a face can be the last of all, does not.
    pub fn leaves(&self) -> Option<([f32; 4], Option<[f32; 2]>)> {
        let f = self.faces.last()?;
        let c = &f.corners[2 + f.four as usize];
        Some(if f.look.fades { (c.colour, Some(c.in_texture)) } else if self.ordered { (c.colour, None) } else { ([1.0; 4], None) })
    }
}

thread_local! {
    static WAITING: RefCell<Vec<Picture>> = const { RefCell::new(Vec::new()) };
    /// pictures that were drawn: their lists are used again
    static DRAWN: RefCell<Vec<Picture>> = const { RefCell::new(Vec::new()) };
    static ASIDE: RefCell<drawing::Aside> = RefCell::default();
    static WHOLE: Cell<u32> = const { Cell::new(0) };
    static MADE: RefCell<Vec<(usize, Vec<Vertex>, Vec<Op>)>> = const { RefCell::new(Vec::new()) };
    static COUNT: RefCell<Count> = RefCell::new(Count::default());
}
/// The game draws a whole picture on one face.
pub fn whole_picture() { WHOLE.set(WHOLE.get() + 1); }
/// The picture that has waited longest.
pub fn next_waiting() -> Option<Picture> { WAITING.with_borrow_mut(|w| (!w.is_empty()).then(|| w.remove(0))) }
/// It is drawn.
pub fn done(picture: Picture) { DRAWN.with_borrow_mut(|d| if d.len() < 2 { d.push(picture) }) }
fn wait(picture: Picture) {
    let left_out = WAITING.with_borrow_mut(|w| { w.push(picture); (w.len() > MOST_PICTURES).then(|| w.remove(0)) });
    if left_out.is_some() { crate::lists::full("waiting pictures", MOST_PICTURES); }
}
pub fn is_waiting() -> bool { WAITING.with_borrow(|w| !w.is_empty()) }

pub fn checking() -> bool { sim::env_var!("DRAWCHECK").is_ok() }
#[cfg(test)]
thread_local! { /// for the tests that compare with the original's OpenGL calls
    pub static THROUGH_OPENGL: Cell<bool> = const { Cell::new(false) }; }
pub fn is_on() -> bool {
    #[cfg(test)]
    if THROUGH_OPENGL.get() { return false; }
    is_new(sim::env_var!("DRAW").ok().as_deref())
}
fn is_new(way: Option<&str>) -> bool { way != Some("old") }

/// How the game's faces are drawn; None: in the original's order through OpenGL.
pub fn way() -> Option<fn(&mut World)> {
    if checking() { return Some(draw_both); }
    if is_on() { return Some(draw); }
    crate::perf::ot::active().then_some(crate::perf::ot::draw_ordered as fn(&mut World))
}

/// The faces wait for the end of the drawing, where the host takes them (`GlHost::draw_waiting`). The picture begins as ever: much of the port goes by that.
fn draw(w: &mut World) {
    let picture = read(w.m);
    if picture.ordered { sim::otlog::clear(); }
    drawing::begin(w);
    wait(picture);
}

fn draw_both(w: &mut World) {
    let picture = read(w.m);
    let ordered = picture.ordered;
    wait(picture);
    if ordered { crate::perf::ot::draw_ordered(w) } else { drawing::draw(w) }
}

fn read(m: &sim::mem::Mem) -> Picture {
    let Picture { mut faces, mut on_top, .. } = DRAWN.with_borrow_mut(|d| d.pop()).unwrap_or_default();
    faces.clear();
    on_top.clear();
    let ordered = crate::perf::ot::active();
    let mut add = |p: drawing::Piece, depth| {
        if faces.len() == MOST_FACES { return None; }
        faces.push(face(m, p, depth));
        Some(())
    };
    let whole = if ordered { crate::perf::ot::pieces(m, add) } else { ASIDE.with_borrow_mut(|aside| drawing::pieces(m, aside, |p| add(p, None))) };
    if whole.is_none() { crate::lists::full("faces", MOST_FACES); }
    note_faces(faces.len());
    if !ordered { on_top.extend(drawing::ON_TOP.flat_map(|level| drawing::walk_rows(m, true, level))); }
    if checking() {
        let n: usize = drawing::ON_TOP.flat_map(|level| drawing::walk_rows(m, true, level)).map(|row| drawing::walk(m, row, true, false).take(MOST_FACES).count()).sum();
        COUNT.with_borrow_mut(|c| c.dropped += n as u64);
    }
    let [source, target] = drawing::mixed_by(m);
    Picture { faces, mixed_by: (source, target), on_top, ordered }
}

fn face(m: &sim::mem::Mem, p: drawing::Piece, depth: Option<(u32, u32)>) -> Face {
    let mut corners = [Corner::default(); 4];
    for (to, &k) in corners.iter_mut().zip(p.order) {
        let at = p.face.corner(m, k);
        let mut colour = p.face.colour(m, k);
        if !p.look.fades { colour[3] = 1.0; }
        *to = Corner { at, place: [0, 4, 8].map(|o| m.f32(at + o)), in_texture: p.face.place(m, k), colour };
    }
    Face { node: p.face.at, look: p.look, depth, four: p.face.four, corners }
}

/// Adds the two lists of a picture to these. `shown` says how a face is drawn; None: not at all.
pub fn lists(faces: &[Face], vertices: &mut Vec<Vertex>, ops: &mut Vec<Op>, mut shown: impl FnMut(&Face) -> Option<(PipelineKey, [Vertex; 4])>) {
    /// how the old way cuts a face with four corners in two
    const HALVES: [usize; 6] = [0, 1, 3, 1, 2, 3];
    /// above this many corners in a picture nothing is cut any finer
    const ENOUGH: usize = 3_000_000;
    let before = ops.len();
    for f in faces {
        let Some((key, corners)) = shown(f) else { continue };
        let first = vertices.len() as u32;
        let six = HALVES.map(|k| corners[k]);
        let whole: &[Vertex] = if f.four { &six } else { &corners[..3] };
        if key.textured && PERSP.load(Relaxed) && vertices.len() < ENOUGH { vertices.extend(persp_subdivide(whole, 0.5, 1.0, 10)); } else { vertices.extend_from_slice(whole); }
        let count = vertices.len() as u32 - first;
        match ops[before..].last_mut() {
            Some(Op::Draw(d)) if d.key == key && d.texture == f.look.texture => d.count += count,
            _ => ops.push(Op::Draw(DrawCall { key, texture: f.look.texture, first, count, tag: 0 })),
        }
    }
}

/// What is the same for the card: a corner without a texture has no place in one, and who made it is not sent.
fn same_corner(a: &Vertex, b: &Vertex, textured: bool) -> bool {
    let bits = |v: &Vertex| (v.pos.map(f32::to_bits), v.color.map(f32::to_bits), if textured { v.uv.map(f32::to_bits) } else { [0; 2] });
    bits(a) == bits(b)
}

/// Where the lists of `new` lie in those of `old`: behind one of its wipes, and others may follow; Err: the nearest difference.
pub fn compare(old: (&[Vertex], &[Op]), new: (&[Vertex], &[Op])) -> Result<usize, String> {
    let differs = |start: usize| -> Option<(usize, String)> {
        for (i, n) in new.1.iter().enumerate() {
            let Some(o) = old.1.get(start + i) else { return Some((i, format!("draw {i}: the old way has none"))) };
            match (o, n) {
                (Op::Clear(a), Op::Clear(b)) if a == b => {}
                (Op::Draw(a), Op::Draw(b)) => {
                    if a.key != b.key || a.texture != b.texture || a.tag != b.tag { return Some((i, format!("draw {i}: look {:?} texture {} | {:?} texture {}", a.key, a.texture, b.key, b.texture))); }
                    if a.count != b.count { return Some((i, format!("draw {i}: {} corners | {}", a.count, b.count))); }
                    for k in 0..a.count as usize {
                        let (p, q) = (&old.0[a.first as usize + k], &new.0[b.first as usize + k]);
                        if !same_corner(p, q, a.key.textured) { return Some((i, format!("draw {i} corner {k}: {p:?} | {q:?}"))); }
                    }
                }
                _ => return Some((i, format!("draw {i}: {o:?} | {n:?}"))),
            }
        }
        None
    };
    let mut nearest: Option<(usize, String)> = None;
    if new.1.is_empty() { return Err("no draws".into()); }
    for start in (1..=old.1.len()).filter(|&i| matches!(old.1[i - 1], Op::Clear(_))) {
        match differs(start) {
            None => return Ok(start),
            Some(d) => if nearest.as_ref().is_none_or(|n| d.0 > n.0) { nearest = Some(d) },
        }
    }
    Err(nearest.map_or("the old way never wiped the picture".into(), |n| n.1))
}

#[derive(Default)]
struct Count { screens: u64, beside: u64, pictures: u64, faces: u64, corners: u64, draws: u64, different: u64, dropped: u64 }

/// DRAWCHECK: the lists of a picture with this many faces, for `check`.
pub fn compare_later(faces: usize, (v, ops): (Vec<Vertex>, Vec<Op>)) { MADE.with(|m| m.borrow_mut().push((faces, v, ops))); }

/// DRAWCHECK in Modern: what its recorder has from the old way, and from the faces.
pub fn check_recorder(faces: usize, same_eye: bool, old: &crate::bbsnap::Recorder, new: &crate::bbsnap::Recorder) {
    let result = if new.faces() == 0 && faces > 0 { Some("nothing was recorded".into()) } else if !same_eye { Some("the camera or the fog".into()) } else { old.differs(new) };
    COUNT.with_borrow_mut(|c| {
        c.pictures += 1; c.faces += new.faces() as u64;
        if let Some(e) = result { c.different += 1; if c.different <= 5 { eprintln!("[drawcheck] picture {} of Modern ({faces} faces): {e}", c.pictures); } }
    });
}

/// The end of a frame (the swap): `v` and `ops` are what the old way made.
pub fn check(v: &[Vertex], ops: &[Op]) {
    let mut left: Vec<bool> = ops.iter().map(|o| matches!(o, Op::Draw(_))).collect();   // draws of the old way that no picture of ours has
    for (faces, nv, nops) in MADE.take() {
        let result = compare((v, ops), (&nv, &nops));
        if let Ok(start) = result { left[start..start + nops.len()].fill(false); }
        COUNT.with_borrow_mut(|c| {
            c.pictures += 1; c.faces += faces as u64; c.corners += nv.len() as u64; c.draws += nops.len() as u64;
            if let Err(e) = result { c.different += 1; if c.different <= 5 { eprintln!("[drawcheck] picture {} ({faces} faces, {} | {} draws): {e}", c.pictures, ops.len(), nops.len()); } }
        });
    }
    // a whole picture on one face (loading, the companies' names) is drawn by itself: `opengl::draw_picture`. It says nothing about clear points, so
    // that switch stands as the last face left it. As many of them as were asked for, no more
    let mut asked = WHOLE.replace(0);
    let mut screen = |o: &Op| { let one = asked > 0 && matches!(o, Op::Draw(d) if d.count == 6 && d.key.textured && d.key.blend.is_none()); asked -= one as u32; one };
    let (screens, beside): (Vec<&Op>, Vec<&Op>) = ops.iter().zip(&left).filter(|(_, l)| **l).map(|(o, _)| o).partition(|o| screen(o));
    COUNT.with_borrow_mut(|c| {
        if c.beside < 3 && !beside.is_empty() { eprintln!("[drawcheck] beside picture {}: {} draws, the first {:?}", c.pictures, beside.len(), beside[0]); }
        c.beside += beside.len() as u64; c.screens += screens.len() as u64;
    });
}

/// One line for the end of a run.
pub fn report() {
    if !checking() { return; }
    COUNT.with_borrow(|c| eprintln!("[drawcheck] {} pictures, {} faces, {} corners, {} draws: {} different, {} draws beside them ({} single screens, {} faces with three corners on top that nobody draws)", c.pictures, c.faces, c.corners, c.draws, c.different, c.beside, c.screens, c.dropped));
}

#[cfg(test)]
mod tests {
    use super::*;
    use retro_gl11::state::State;

    const MIXED_BY: (u32, u32) = (0x302, 0x303);
    fn face(texture: u32, mixed: bool, four: bool, x: f32) -> Face {
        let corners = std::array::from_fn(|k| Corner { at: 0, place: [x + k as f32, 0.0, -5.0], in_texture: [k as f32, 0.0], colour: [1.0; 4] });
        Face { node: 0, look: Look { texture, mixed, clear_left_out: mixed, fades: true }, depth: None, four, corners }
    }
    fn picture() -> Vec<Face> { vec![face(0, false, false, 0.0), face(3, false, true, 9.0), face(3, false, false, 20.0), face(3, true, false, 30.0)] }
    fn plain(f: &Face) -> Option<(PipelineKey, [Vertex; 4])> {
        let key = PipelineKey { textured: f.look.texture != 0, blend: f.look.mixed.then_some(MIXED_BY), alpha_test: f.look.clear_left_out.then_some((0x204, 0)), depth_test: Some(0x203),
            depth_write: true, nearest: false, clamp: false, fog: None, blend_mode: 0xff, fade: 0, stencil: 0, offset: false };
        Some((key, f.corners.map(|c| Vertex { pos: c.place, uv: c.in_texture, color: c.colour, src: u32::MAX })))
    }
    fn made(p: &[Face], shown: impl FnMut(&Face) -> Option<(PipelineKey, [Vertex; 4])>) -> (Vec<Vertex>, Vec<Op>) { let (mut v, mut ops) = Default::default(); lists(p, &mut v, &mut ops, shown); (v, ops) }
    fn new(p: &[Face]) -> (Vec<Vertex>, Vec<Op>) { made(p, plain) }

    /// The same faces through the state machine of the old way.
    fn old(p: &[Face]) -> (Vec<Vertex>, Vec<Op>) {
        let mut s = State::new();
        s.enable(0xb71); s.depth_func(0x203); s.alpha_func(0x204, 0.0); s.blend_func(MIXED_BY.0, MIXED_BY.1);
        s.clear(0x4100);
        for f in p {
            for (cap, on) in [(0xde1, f.look.texture != 0), (0xbe2, f.look.mixed), (0xbc0, f.look.clear_left_out)] { if on { s.enable(cap) } else { s.disable(cap) } }
            s.bind_texture(f.look.texture);
            s.begin(if f.four { 7 } else { 4 });
            for c in &f.corners[..3 + f.four as usize] { let [r, g, b, a] = c.colour; s.color(r, g, b, a); s.tex_coord(c.in_texture[0], c.in_texture[1]); let [x, y, z] = c.place; s.vertex(x, y, z); }
            s.end();
        }
        s.take_frame()
    }

    #[test]
    fn only_textured_see_through_faces_below_the_top_are_sorted() {
        let look = |texture, mixed| face(texture, mixed, false, 0.0).look;
        let p = |ordered| Picture { faces: Vec::new(), mixed_by: (0, 0), on_top: vec![7], ordered };
        assert_eq!([look(3, true), look(3, false), look(0, true), look(7, true)].map(|l| p(false).is_sorted(&l)), [true, false, false, false]);
        assert!(!p(true).is_sorted(&look(3, true)), "the PlayStation's order has none of its own for them");
    }

    /// Black bars are the last faces of a picture in the PlayStation's order: what comes next finds black, not white.
    #[test]
    fn the_last_face_leaves_its_colour_behind() {
        const BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
        let last = |texture: u32, mixed: bool, ordered: bool| {
            let mut f = face(texture, mixed, true, 7.0);
            f.look.fades = texture != 0 || mixed;
            f.corners[3].colour = BLACK;
            Picture { faces: vec![face(3, false, true, 0.0), f], ordered, ..Default::default() }.leaves().unwrap()
        };
        assert_eq!(last(0, false, true), (BLACK, None));
        assert_eq!(last(0, false, false), ([1.0; 4], None));
        for ordered in [true, false] { assert_eq!([last(5, false, ordered), last(0, true, ordered)], [(BLACK, Some([3.0, 0.0])); 2]); }
        assert_eq!(Picture::default().leaves(), None);
    }

    #[test]
    fn both_ways_make_the_same_lists() {
        let p = picture();
        let (o, n) = (old(&p), new(&p));
        assert_eq!((n.0.len(), n.1.len()), (15, 3), "the two with texture 3 are one draw");
        assert_eq!(compare((&o.0, &o.1), (&n.0, &n.1)), Ok(1));
        assert!(compare((&[], &[]), (&n.0, &n.1)).is_err(), "nothing to compare is no equality");
    }

    #[test]
    fn a_difference_is_found() {
        let o = old(&picture());
        let differs = |p: Vec<Face>| { let n = new(&p); compare((&o.0, &o.1), (&n.0, &n.1)).is_err() };
        assert!(!differs(picture()));
        let mut p = picture(); p[1].corners[2].place[1] = f32::from_bits(1); assert!(differs(p), "a corner's place");
        let mut p = picture(); p[3].corners[0].in_texture[0] = 0.5; assert!(differs(p), "its place in the texture");
        let mut p = picture(); p[0].corners[0].in_texture[0] = 0.5; assert!(!differs(p), "without a texture it has none");
        let mut p = picture(); p[0].corners[0].colour[3] = 0.5; assert!(differs(p), "a colour");
        let mut p = picture(); p.swap(1, 2); assert!(differs(p), "the order inside one draw");
        let mut p = picture(); p[3].look.clear_left_out = false; assert!(differs(p), "a look");
        let mut p = picture(); p.pop(); assert!(!differs(p), "the old way may draw more afterwards: `check` counts the faces");
        for change in [|k: &mut PipelineKey| k.blend_mode = 1, |k: &mut PipelineKey| k.nearest = true, |k: &mut PipelineKey| k.depth_write = false, |k: &mut PipelineKey| k.depth_test = None] {
            let n = made(&picture(), |f| plain(f).map(|(mut k, c)| { if f.look.mixed { change(&mut k); } (k, c) }));
            assert!(compare((&o.0, &o.1), (&n.0, &n.1)).is_err());
        }
        let n = new(&[]);
        assert!(compare((&o.0, &o.1), (&n.0, &n.1)).is_err(), "no faces are no equality");
    }

    #[test]
    fn a_face_that_is_not_shown_leaves_nothing() {
        let (v, ops) = made(&picture(), |f| if f.look.texture == 3 { None } else { plain(f) });
        assert_eq!((v.len(), ops.len()), (3, 1));
    }

    /// Something of the old way, our picture, something of the old way: every draw keeps its own corners.
    #[test]
    fn our_lists_go_between_those_of_the_old_way() {
        let (before, mine, after) = (vec![face(7, false, false, 100.0)], picture(), vec![face(8, false, true, 200.0)]);
        let all = |p: &[&[Face]]| { let mut s = (Vec::new(), Vec::new()); for p in p { lists(p, &mut s.0, &mut s.1, plain); } s };
        let old = all(&[&before, &after]);
        let mut store = crate::lists::Store::default();
        store.add((3, 1), |v, ops| lists(&mine, v, ops, plain));
        let (got, want) = (store.put_in(old), all(&[&before, &mine, &after]));
        assert_eq!(got.0.len(), want.0.len());
        assert!(got.0.iter().zip(&want.0).all(|(a, b)| same_corner(a, b, true)) && format!("{:?}", got.1) == format!("{:?}", want.1));
    }

    /// Two pictures after each other keep draws of their own, though they look the same.
    #[test]
    fn a_picture_does_not_go_on_with_the_last_ones_draw() {
        let (mut v, mut ops) = Default::default();
        for _ in 0..2 { lists(&[face(3, false, false, 0.0)], &mut v, &mut ops, plain); }
        assert_eq!((v.len(), ops.len()), (6, 2));
    }

    fn texture_rows(m: &mut sim::mem::Mem, first: u32, next: u32) {
        use sim::game::picture::faces::{LISTS, SOLID_ROWS};
        m.set_u32(0x4b1c90, 1);
        m.set_u16(SOLID_ROWS + 2, 1);
        m.set_u32(LISTS + 16, first);
        m.set_u32(first + 0xc, next);
    }
    #[test]
    fn only_old_draws_through_opengl() {
        assert!(is_new(None) && is_new(Some("new")) && is_new(Some("")));
        assert!(!is_new(Some("old")));
    }

    /// A list that goes round in a circle ends at the limit, is told, and what fits is drawn.
    #[test]
    fn a_list_in_a_circle_ends() {
        let _alone = crate::lists::COUNTING.lock();
        let mut m = sim::mem::Mem::default();
        m.add(0x460000, vec![0; 0x3a0000]);
        let node = 0x4d0000;
        texture_rows(&mut m, node, 0);
        assert_eq!(read(&m).faces.len(), 1);
        let before = crate::lists::times_full();
        texture_rows(&mut m, node, node);
        assert_eq!(read(&m).faces.len(), MOST_FACES);
        assert_eq!(crate::lists::times_full(), before + 1);
    }
}
