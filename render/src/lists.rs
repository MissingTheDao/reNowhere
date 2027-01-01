//! The lists of a frame: corners and draws for the graphics card. There is one store of them; it is emptied for every frame and used again, and it has a
//! limit. What is over the limit is thrown away with a message, so that an endless picture never fills the memory; a run of the gate ends there.
use retro_gl11::state::{DrawCall, Op, Vertex};
use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Mutex;

pub use sim::game::picture::drawing::MOST_FACES;
/// The corners of all pictures between two swaps. Above 3 million nothing is cut any finer (`direct::lists`), so a picture of `MOST_FACES` still fits.
pub const MOST_CORNERS: usize = 3_200_000;
/// Pictures that wait for the end of the drawing. There is one, or two when the level changes.
pub const MOST_PICTURES: usize = 8;
/// So many pairs of lists lie ready: one is made, one is on its way to the card, one is drawn.
const READY: usize = 3;

/// A pair of lists, as the renderer takes them.
pub type Pair = (Vec<Vertex>, Vec<Op>);

/// Lists that belong between the old way's: after `at` corners and `before` draws of it.
struct Part { at: usize, before: usize, corners: Range<usize>, draws: Range<usize> }

/// What was made from the faces since the last swap.
#[derive(Default)]
pub struct Store { corners: Vec<Vertex>, draws: Vec<Op>, parts: Vec<Part> }

impl Store {
    pub fn clear(&mut self) { self.corners.clear(); self.draws.clear(); self.parts.clear(); }

    /// Makes the lists of a picture with `make`, which adds to them; they belong after `at` corners and `before` draws of the old way.
    pub fn add(&mut self, (at, before): (usize, usize), make: impl FnOnce(&mut Vec<Vertex>, &mut Vec<Op>)) {
        let (first, first_draw) = (self.corners.len(), self.draws.len());
        make(&mut self.corners, &mut self.draws);
        self.parts.push(Part { at, before, corners: first..self.corners.len(), draws: first_draw..self.draws.len() });
        MOST[CORNERS].fetch_max(self.corners.len() as u64, Relaxed);
        MOST[DRAWS].fetch_max(self.draws.len() as u64, Relaxed);
        if self.corners.len() > MOST_CORNERS {
            self.clear();
            full("corners", MOST_CORNERS);
        }
    }

    /// The lists of the whole frame: the old way's, with ours where they were made. The store is empty afterwards.
    pub fn put_in(&mut self, old: Pair) -> Pair {
        if self.parts.is_empty() { return old; }
        let (mut v, mut ops) = ready();
        v.reserve(old.0.len() + self.corners.len());
        ops.reserve(old.1.len() + self.draws.len());
        // `by`: how many corners lie now before a draw's own that did not before
        let moved = |ops: &mut Vec<Op>, of: &[Op], by: i64| ops.extend(of.iter().map(|o| { let mut o = o.clone(); if let Op::Draw(DrawCall { first, .. }) = &mut o { *first = (*first as i64 + by) as u32; } o }));
        let (mut v_done, mut ops_done) = (0, 0);
        for p in &self.parts {
            let (at, before) = (p.at.clamp(v_done, old.0.len()), p.before.clamp(ops_done, old.1.len()));
            let by = v.len() as i64 - v_done as i64;
            v.extend_from_slice(&old.0[v_done..at]);
            moved(&mut ops, &old.1[ops_done..before], by);
            let by = v.len() as i64 - p.corners.start as i64;
            v.extend_from_slice(&self.corners[p.corners.clone()]);
            moved(&mut ops, &self.draws[p.draws.clone()], by);
            (v_done, ops_done) = (at, before);
        }
        let by = v.len() as i64 - v_done as i64;
        v.extend_from_slice(&old.0[v_done..]);
        moved(&mut ops, &old.1[ops_done..], by);
        self.clear();
        (v, ops)
    }

    fn bytes(&self) -> u64 { bytes(&self.corners, &self.draws) }
    /// For the report: how much memory the store has now.
    pub fn note(&self) { MOST[BYTES].fetch_max(self.bytes() + LYING.lock().unwrap().iter().map(|(v, o)| bytes(v, o)).sum::<u64>(), Relaxed); }
}

fn bytes(v: &Vec<Vertex>, ops: &Vec<Op>) -> u64 { (v.capacity() * size_of::<Vertex>() + ops.capacity() * size_of::<Op>()) as u64 }

static LYING: Mutex<Vec<Pair>> = Mutex::new(Vec::new());

fn ready() -> Pair {
    let (mut v, mut ops) = LYING.lock().unwrap().pop().unwrap_or_else(|| { MOST[MADE].fetch_add(1, Relaxed); Pair::default() });
    v.clear();
    ops.clear();
    (v, ops)
}

/// The renderer has drawn these lists (or never will).
pub fn give_back(pair: Pair) {
    if !crate::direct::is_on() { return; }
    let mut lying = LYING.lock().unwrap();
    if lying.len() < READY && pair.0.capacity() > 0 { lying.push(pair); }
}

const CORNERS: usize = 0;
const DRAWS: usize = 1;
const FACES: usize = 2;
const RECORDED: usize = 3;
const BYTES: usize = 4;
const MADE: usize = 5;
const FULL: usize = 6;
static MOST: [AtomicU64; 7] = [const { AtomicU64::new(0) }; 7];

/// A picture of this many faces was read.
pub fn note_faces(faces: usize) { MOST[FACES].fetch_max(faces as u64, Relaxed); }
/// Modern's recorder has this many corners of a picture; `full`: some found no room.
pub fn note_recorded(corners: usize, is_full: bool) {
    MOST[RECORDED].fetch_max(corners as u64, Relaxed);
    if is_full { full("recorded corners", crate::bbsnap::MAX_VERTS); }
}

/// Something found no room and is not drawn. The game goes on; a run of the gate does not.
pub fn full(what: &str, most: usize) {
    let times = MOST[FULL].fetch_add(1, Relaxed) + 1;
    if sim::env_var!("RENOWHERE_GATE") == Ok("1") { panic!("[lists] FULL: more than {most} {what} in a picture"); }
    if times <= 5 { eprintln!("[lists] FULL: more than {most} {what} in a picture; the rest of it is not drawn"); }
}

pub fn times_full() -> u64 { MOST[FULL].load(Relaxed) }

/// One line for the end of a run (LISTS=1): how far the store was filled.
pub fn report() {
    if sim::env_var!("LISTS").is_err() { return; }
    let n = |i: usize| MOST[i].load(Relaxed);
    eprintln!("[lists] at most {} of {MOST_FACES} faces, {} of {MOST_CORNERS} corners, {} draws; recorder {} of {} corners; {} KB in {} pairs; full {} times",
        n(FACES), n(CORNERS), n(DRAWS), n(RECORDED), crate::bbsnap::MAX_VERTS, n(BYTES) / 1024, n(MADE), n(FULL));
}

/// The tests that count how often something was full, one after the other.
#[cfg(test)]
pub static COUNTING: Mutex<()> = Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;
    use retro_gl11::state::PipelineKey;

    fn corner(x: f32) -> Vertex { Vertex { pos: [x, 0.0, 0.0], uv: [0.0; 2], color: [1.0; 4], src: u32::MAX } }
    fn draw(texture: u32, first: usize, count: usize) -> Op {
        let key = PipelineKey { textured: true, blend: None, alpha_test: None, depth_test: None, depth_write: true, nearest: false, clamp: false, fog: None, blend_mode: 0xff, fade: 0, stencil: 0, offset: false };
        Op::Draw(DrawCall { key, texture, first: first as u32, count: count as u32, tag: 0 })
    }
    /// Which corners each draw has, by their places: that is what must stay.
    fn shown((v, ops): &Pair) -> Vec<(u32, Vec<f32>)> {
        ops.iter().filter_map(|o| match o { Op::Draw(d) => Some((d.texture, v[d.first as usize..(d.first + d.count) as usize].iter().map(|c| c.pos[0]).collect())), _ => None }).collect()
    }
    fn picture(texture: u32, x: f32, count: usize) -> impl FnOnce(&mut Vec<Vertex>, &mut Vec<Op>) {
        move |v, ops| { ops.push(draw(texture, v.len(), count)); v.extend((0..count).map(|k| corner(x + k as f32))); }
    }
    fn old() -> Pair { ((0..6).map(|k| corner(k as f32)).collect(), vec![draw(1, 0, 3), draw(2, 3, 3)]) }

    #[test]
    fn two_pictures_between_the_old_ways_lists_and_again() {
        let mut s = Store::default();
        for round in 0..3 {
            s.add((3, 1), picture(7, 100.0, 3));
            s.add((6, 2), picture(8, 200.0, 6));
            let all = s.put_in(old());
            assert_eq!(shown(&all), [(1, vec![0.0, 1.0, 2.0]), (7, vec![100.0, 101.0, 102.0]), (2, vec![3.0, 4.0, 5.0]), (8, vec![200.0, 201.0, 202.0, 203.0, 204.0, 205.0])], "round {round}");
            assert_eq!(shown(&s.put_in(old())), shown(&old()), "nothing of the last frame is left");
        }
        let room = (s.corners.capacity(), s.draws.capacity());
        s.add((0, 0), picture(7, 0.0, 9));
        assert_eq!((s.corners.capacity(), s.draws.capacity()), room, "the same memory again");
    }

    #[test]
    fn a_full_store_is_emptied_and_says_so() {
        let _alone = COUNTING.lock();
        let mut s = Store::default();
        let before = MOST[FULL].load(Relaxed);
        s.add((0, 0), picture(7, 0.0, MOST_CORNERS));
        assert_eq!((s.parts.len(), MOST[FULL].load(Relaxed)), (1, before), "as many as there is room for");
        s.add((0, 0), picture(7, 0.0, 1));
        assert_eq!((s.parts.len(), s.corners.len(), MOST[FULL].load(Relaxed)), (0, 0, before + 1), "one more");
        s.add((0, 0), picture(9, 5.0, 3));
        assert_eq!(shown(&s.put_in((vec![], vec![]))), [(9, vec![5.0, 6.0, 7.0])], "and it goes on");
    }
}
