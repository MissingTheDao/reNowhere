//! The per-frame log behind the PlayStation-style ordered drawing (render/src/perf/ot.rs).
//!
//! The PlayStation sorts every primitive by its screen depth into ordering tables, with an offset per object; the PC
//! version draws with a depth buffer and drops both. This log restores what the ordered drawing needs per node of the
//! frame's draw lists: which writer made it (a mesh part with its object's offset, the other mesh path, or a sprite),
//! and the PlayStation's own integer screen depth of every vertex the transform writes. It is filled from function
//! entry hooks during the frame, read once by the frame's flush, and cleared at the flush's end. PS1ORDER=1 turns it on
//! (a diagnostic switch for now: release builds compile it out).
//! Local-model draft (spec_otlog.md), corrected by Claude: the object pointer read, slot types, a sorted lookup.

use crate::mem::Mem;
use std::cell::RefCell;

/// The node pool's current pointer (every writer allocates its nodes from it).
const NODE_POOL: u32 = 0x4efb8c;
/// The vertex pool the transform writes (16 bytes per vertex) and its fill index.
const VERTEX_POOL: u32 = 0x734de0;
const VERTEX_FILL: u32 = 0x623654;
/// The camera's depth row (three 4.12 fixed-point values) and depth translation, as integers.
const ROW3: u32 = 0x4e5e6c;
const TRZ: u32 = 0x4e5e7c;
/// The draw context and its current object (the loop of the world's fixed objects).
const DRAW_CTX: u32 = 0x4efac0;
/// The loop of the world's fixed objects and the object type the PlayStation gives the larger offset.
const FIXED_LOOP: u32 = 0x44b370;
const WIDE_TYPE: i16 = 0x1ed;
/// The loop of an object's meshes; objects with this flag (at +0xc) take the PlayStation's second mesh path.
const OBJECT_LOOP: u32 = 0x44cb90;
const SECOND_PATH: u32 = 0x2000000;
/// The run of room polygons being written (the first entry of the writers' input list).
const ROOM_RUN: u32 = 0x60414c;

/// Levels where the port draws by depth although the PlayStation's order is on, because the order leaves more visible
/// faults there than depth does (level numbers as in /B<n>, decimal). The only place to change for another level.
/// Judged from pictures of a recorded walk through every level, with the order on and off. Two examples:
/// 3 = the time machine: gaps in the sky's ribbons; 51 = Nowhere: triangles of the bank over the water
pub const DEPTH_LEVELS: &[u32] = &[3, 6, 13, 15, 20, 21, 26, 27, 28, 29, 30, 31, 32, 33, 34, 36, 38, 39, 40, 43, 46, 47, 48, 49, 50, 51, 54,
    59, 61, 66, 68, 70];   // 59 on = story scenes

/// One bit per level load (the load counter modulo 64): this load's level is one of DEPTH_LEVELS. The drawing runs up to
/// a few pictures behind the game, so around a load a picture asks for its own load's bit, not for the newest one.
static DEPTH_LOADS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static LOAD: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// A level load starts: `load` = the load counter from now on, `level` = the level's number. Nothing else changes the
/// choice, so it holds for the whole level.
pub fn level_entry(load: u32, level: u32) {
    use std::sync::atomic::Ordering::Relaxed;
    let bit = 1u64 << (load % 64);
    if DEPTH_LEVELS.contains(&level) { DEPTH_LOADS.fetch_or(bit, Relaxed); } else { DEPTH_LOADS.fetch_and(!bit, Relaxed); }
    LOAD.store(load, Relaxed);
}

/// The choice from its parts. `room_depth` is off in the PS1 look, which keeps the PlayStation's own order everywhere.
fn ordered(order: bool, room_depth: bool, depth_level: bool) -> bool { order && !(room_depth && depth_level) }

/// The ordered drawing is on now: the setting (Feature::Ps1Order, checked per call: the menu can change it while playing)
/// in a level that is not one of DEPTH_LEVELS, or the harness override PS1ORDER=1 / PS1ORDER=0 (read once, every level).
pub fn enabled() -> bool { enabled_in(LOAD.load(std::sync::atomic::Ordering::Relaxed)) }

/// `enabled` for a picture made during the level load `load`
pub fn enabled_in(load: u32) -> bool {
    use crate::features::{on, Feature};
    static ENV: std::sync::OnceLock<Option<bool>> = std::sync::OnceLock::new();
    ENV.get_or_init(|| crate::env_var!("PS1ORDER").ok().and_then(|v| match &*v { "1" => Some(true), "0" => Some(false), _ => None }))
        .unwrap_or_else(|| ordered(on(Feature::Ps1Order), on(Feature::RoomDepth), (DEPTH_LOADS.load(std::sync::atomic::Ordering::Relaxed) >> (load % 64)) & 1 != 0))
}

/// Room depth within the ordered drawing (Feature::RoomDepth, harness override ROOMDEPTH=1 / 0): opaque room polygons are
/// tested against each other's depth. The PlayStation keys a room polygon by its farthest corner, so a long one running
/// toward the camera is drawn before the wall beside it and the wall covers it.
pub fn room_depth() -> bool { room_depth_in(LOAD.load(std::sync::atomic::Ordering::Relaxed)) }

/// `room_depth` for a picture made during the level load `load`
pub fn room_depth_in(load: u32) -> bool {
    static ENV: std::sync::OnceLock<Option<bool>> = std::sync::OnceLock::new();
    enabled_in(load) && ENV.get_or_init(|| crate::env_var!("ROOMDEPTH").ok().and_then(|v| match &*v { "1" => Some(true), "0" => Some(false), _ => None }))
        .unwrap_or_else(|| crate::features::on(crate::features::Feature::RoomDepth))
}

#[cfg(test)]
mod depth_level_tests {
    use super::*;
    use crate::features::{on, set, Feature};

    #[test]
    fn only_the_listed_levels_and_only_with_the_order_on() {
        assert!(!DEPTH_LEVELS.is_empty() && DEPTH_LEVELS.iter().all(|l| (1..=70).contains(l)));
        for (order, room, listed, want) in [(true, true, false, true), (true, true, true, false),
            (true, false, true, true),                                      // the PS1 look keeps its order
            (false, false, true, false), (false, false, false, false)] {    // Original, or the row off: no order anywhere
            assert_eq!(ordered(order, room, listed), want, "order {order} room depth {room} listed {listed}");
        }
        let was = (on(Feature::Ps1Order), on(Feature::RoomDepth));
        set(Feature::Ps1Order, true); set(Feature::RoomDepth, true);
        for level in 0..=70 {
            level_entry(level, level);
            let want = !DEPTH_LEVELS.contains(&level);
            assert_eq!((enabled(), room_depth()), (want, want), "level {level}");
        }
        // a level left behind keeps its choice for the pictures still to be drawn; a bit used again starts anew
        level_entry(100, DEPTH_LEVELS[0]); level_entry(101, 14);
        assert!(!enabled_in(100) && enabled_in(101) && enabled());
        level_entry(164, 14);
        assert!(enabled_in(164));
        set(Feature::Ps1Order, false); set(Feature::RoomDepth, false);
        assert!((101..=164).all(|l| !enabled_in(l) && !room_depth_in(l)), "the row off is off everywhere");
        set(Feature::Ps1Order, was.0); set(Feature::RoomDepth, was.1);
    }
}

/// Where a run of nodes came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source { Mesh, OtherMesh, Sprite }

/// One entry: nodes from `start` up to the next entry's start belong to this source; `bias` = the object's offset;
/// `max`: keyed by the largest vertex depth (the PlayStation's second mesh path) instead of the mean; `key`: the
/// ordering-table key itself where the writer's caller has computed it (sprites, screen overlays).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PartRec { pub start: u32, pub source: Source, pub bias: Option<i32>, pub max: bool, pub key: Option<i32> }

/// The way through one room's data as the PlayStation goes it. The data is a row of runs of polygons, corner lists,
/// portals and groups; a group outside the picture is skipped whole. Behind a group of the second kind the PlayStation
/// orders by the room object's own offset instead of the room's: for as long as a counter of entries lasts, and only in
/// a room drawn at the first level.
struct RoomWalk { at: u32, left: i16, prev: u16, first_level: bool }

impl RoomWalk {
    fn new(at: u32, first_level: bool) -> Self { RoomWalk { at, left: 0, prev: 0, first_level } }

    /// Goes on to the run of polygons at `run`, which is about to be drawn: does it take the second offset? None: the
    /// run is not on the way (the data is not what this walk expects).
    /// The counter is the PlayStation's to the letter: tested first, then lowered by the size of the entry before (a
    /// corner list counts its corners), so the entry after the last counted one still takes the offset.
    fn reach(&mut self, run: u32, word: &impl Fn(u32) -> u32) -> Option<bool> {
        for _ in 0..4096 {
            if self.at > run { return None; }
            let (at, head) = (self.at, word(self.at));
            let (count, kind) = (head as u16, head >> 24);
            let counted = self.left != 0;
            if counted { self.left = self.left.wrapping_sub(self.prev as i16); }
            self.prev = count;
            let size = match kind {
                0 | 4 | 8 | 0xc => {
                    let (inside, whole) = if kind < 8 { (16, word(at + 4).wrapping_mul(4)) } else { (56, (word(at + 4) & 0xffff) * 4) };
                    // the run lies in this group: the group is in the picture
                    if run >= at.wrapping_add(inside) && run < at.wrapping_add(whole) {
                        self.left = 0;
                        if kind & 4 != 0 {
                            self.prev = 0;
                            if self.first_level { self.left = (count as i16).wrapping_sub(1); }
                        }
                        inside
                    } else { whole }
                }
                0x10 => 20,
                0x44 => count as u32 * 12 + 4,
                0x64 => count as u32 * 16,
                0x34 | 0x48 => count as u32 * 24,
                0x38 | 0x4a | 0x4c => count as u32 * 28,
                0x3c | 0x4e => count as u32 * 32,
                0x40 => count as u32 * 40,
                _ => return None,
            };
            self.at = at.wrapping_add(size);
            if at == run { return Some(counted && self.first_level); }
            if size == 0 { return None; }
        }
        None
    }
}

/// The room being written: its first run of nodes (with the room's own offset), the second offset, and whether the runs
/// take it at the moment.
struct Room { walk: RoomWalk, part: PartRec, second: i32, marked: bool }

#[derive(Default)]
struct Log {
    room: Option<Room>,
    parts: Vec<PartRec>,
    /// parts sorted by start (stable: equal starts keep their order, the later entry wins)
    sorted: bool,
    /// the PlayStation screen depth per vertex pool slot
    depth: Vec<Option<u16>>,
    with_depth: usize,
    non_integer: usize,
    /// the object the object-mesh loop is drawing takes the second mesh path (its flag 0x2000000 at +0xc)
    max_object: bool,
}

thread_local! { static LOG: RefCell<Log> = RefCell::new(Log::default()); }

/// From the entry hook of the node writers: the start of a new run of nodes.
pub fn note_part(mem: &Mem, f: u32, args: &[u32]) {
    if !enabled() { return; }
    let arg = |i: usize| args.get(i).copied().unwrap_or(0);
    let rec = match f {
        0x411b10 => {
            let caller = crate::gen::CALLS.with(|c| { let c = c.borrow(); c.len().checked_sub(2).map(|i| c[i]).unwrap_or(0) });
            let max = caller == OBJECT_LOOP && LOG.with(|l| l.borrow().max_object);
            let bias = if caller == FIXED_LOOP {
                let object = mem.u32(mem.u32(DRAW_CTX).wrapping_add(0x34));
                if mem.i16(object.wrapping_add(0x1c)) == WIDE_TYPE { 500 } else { 0x118 }
            } else {
                // the object's offset as the draw context holds it (the second path: the field before it), less the
                // PlayStation's final 0x80
                mem.i16(arg(2).wrapping_add(if max { 4 } else { 6 })) as i32 - 0x80
            };
            PartRec { start: arg(1), source: Source::Mesh, bias: Some(bias), max, key: None }
        }
        // the room meshes: always the second path, its offset in the field before the object's (note_run: some of its runs
        // take the object's)
        0x40fe90 => PartRec { start: arg(1), source: Source::OtherMesh, bias: Some(mem.i16(arg(2).wrapping_add(4)) as i32 - 0x80), max: true, key: None },
        // the actor sprite: its caller has stored the key in the draw context (+8): the actor's depth / 4 less the
        // context's offset (which on the PC lacks the PlayStation's 0x80), or 0 for a sprite drawn in front (flag 0x10)
        0x40a6c0 => {
            let (ctx, flags) = (arg(8), arg(9));
            let k = if flags & 0x10 != 0 { 0 } else { mem.i16(ctx.wrapping_add(8)) as i32 + 0x80 };
            PartRec { start: mem.u32(NODE_POOL), source: Source::Sprite, bias: Some(0), max: false, key: Some(k) }
        }
        // the screen overlays: the PlayStation puts them in the near table's first slot
        0x40b130 | 0x44cfa0 => PartRec { start: mem.u32(NODE_POOL), source: Source::Sprite, bias: Some(0), max: false, key: Some(0) },
        // not matched to a PlayStation emitter yet (not called in the levels checked so far)
        0x41f800 => PartRec { start: mem.u32(NODE_POOL), source: Source::Sprite, bias: None, max: false, key: None },
        _ => return,
    };
    let room = (f == 0x40fe90).then(|| {
        let mesh = mem.u32(arg(0).wrapping_add(0x14));
        let runs = if mesh == 0 { 0 } else { mem.u32(mesh.wrapping_add(0x10)) };
        Room { walk: RoomWalk::new(runs, mem.u8(arg(2)) == 0), part: rec, second: mem.i16(arg(2).wrapping_add(6)) as i32 - 0x80, marked: false }
    });
    LOG.with(|l| { let mut l = l.borrow_mut(); l.parts.push(rec); l.sorted = false; l.room = room; });
}

/// A run of nodes begins, and its maker says so itself (the readable functions; the hooks here ask the call stack).
pub fn begin(rec: PartRec) {
    LOG.with(|l| { let mut l = l.borrow_mut(); l.parts.push(rec); l.sorted = false; l.room = None; });
}

/// The faces of a room begin: `offset` and `second` as in [`Room`], `runs` = its data.
pub fn begin_room(start: u32, offset: i32, second: i32, runs: u32, first_level: bool) {
    let part = PartRec { start, source: Source::OtherMesh, bias: Some(offset), max: true, key: None };
    begin(part);
    LOG.with(|l| l.borrow_mut().room = Some(Room { walk: RoomWalk::new(runs, first_level), part, second, marked: false }));
}

/// The run of polygons at `run` in the room's data begins at node `start`.
pub fn begin_run(mem: &Mem, start: u32, run: u32) {
    LOG.with(|l| l.borrow_mut().run(start, run, &|a| mem.u32(a)));
}

/// From the entry hook of the two polygon writers (their first parameter: the first node): a room's run of polygons that
/// changes between the room's offset and the second one starts a new run of nodes.
pub fn note_run(mem: &Mem, start: u32) {
    if !enabled() { return; }
    LOG.with(|l| l.borrow_mut().run(start, mem.u32(ROOM_RUN), &|a| mem.u32(a)));
}

impl Log {
    fn run(&mut self, start: u32, run: u32, word: &impl Fn(u32) -> u32) {
        let Some(r) = self.room.as_mut() else { return };
        let Some(marked) = r.walk.reach(run, word) else { crate::perf_hit!("room data not followed"); self.room = None; return };
        if marked != r.marked {
            crate::perf_hit!("second room offset");
            r.marked = marked;
            self.parts.push(PartRec { start, bias: if marked { Some(r.second) } else { r.part.bias }, ..r.part });
            self.sorted = false;
        }
    }
}

/// From the entry hook of the object-mesh loop (its first parameter: the object).
pub fn note_object(mem: &Mem, object: u32) {
    if !enabled() { return; }
    let max = mem.u32(object.wrapping_add(0xc)) & SECOND_PATH != 0;
    LOG.with(|l| l.borrow_mut().max_object = max);
}

/// The PlayStation's screen depth of one vertex: the camera's depth row times the vertex plus the translation, in 4.12
/// fixed point, shifted down. The PC's camera faces the other way (visible depths are negative), so the sum is negated.
fn sz_from(trz: i64, r: [i64; 3], v: [i64; 3]) -> u16 {
    let mac = trz * 4096 + r[0] * v[0] + r[1] * v[1] + r[2] * v[2];
    ((-mac) >> 12).clamp(0, 0xffff) as u16
}

/// From the entry hook of the vertex transform (its parameter `p`: the input vertices and their count).
pub fn note_vertices(mem: &Mem, p: u32) {
    if !enabled() { return; }
    let count = mem.u32(p.wrapping_add(4));
    let input = mem.u32(p);
    let first = mem.i32(VERTEX_FILL);
    if first < 0 { return; }
    let r = [mem.i16(ROW3) as i64, mem.i16(ROW3 + 2) as i64, mem.i16(ROW3 + 4) as i64];
    let trz = mem.i32(TRZ) as i64;
    LOG.with(|l| {
        let mut l = l.borrow_mut();
        let end = first as usize + count as usize;
        if l.depth.len() < end { l.depth.resize(end, None); }
        for k in 0..count {
            let a = input.wrapping_add(16 * k);
            let f = [mem.f32(a), mem.f32(a.wrapping_add(4)), mem.f32(a.wrapping_add(8))];
            let slot = first as usize + k as usize;
            if f.iter().all(|x| x.fract() == 0.0 && x.abs() < 32768.0) {
                l.depth[slot] = Some(sz_from(trz, r, f.map(|x| x as i64)));
                l.with_depth += 1;
            } else {
                l.depth[slot] = None;
                l.non_integer += 1;
            }
        }
    });
}

/// From the entry hook of the part writer (its parameter: the part). Its input vertices carry their pool slot in the
/// fourth word (relative to the part's pool base); their PlayStation depth is stored by that slot. While the draw loop
/// forces one fixed depth for an object (the flag at 0x4efb78), nothing is stored: the forced depth is used as it is.
pub fn note_part_vertices(mem: &Mem, part: u32) {
    if !enabled() || mem.u8(0x4efb78) != 0 { return; }
    let list = mem.u32(part.wrapping_add(0x14));
    let (input, count) = (mem.u32(list), mem.u32(list.wrapping_add(4)));
    let base = mem.u32(0x623688);
    let r = [mem.i16(ROW3) as i64, mem.i16(ROW3 + 2) as i64, mem.i16(ROW3 + 4) as i64];
    let trz = mem.i32(TRZ) as i64;
    LOG.with(|l| {
        let mut l = l.borrow_mut();
        for k in 0..count {
            let a = input.wrapping_add(16 * k);
            let Some(slot) = slot_of(base.wrapping_add(16 * (mem.u32(a.wrapping_add(12)) & 0x7fff))) else { continue };
            if l.depth.len() <= slot { l.depth.resize(slot + 1, None); }
            let f = [mem.f32(a), mem.f32(a.wrapping_add(4)), mem.f32(a.wrapping_add(8))];
            if f.iter().all(|x| x.fract() == 0.0 && x.abs() < 32768.0) {
                l.depth[slot] = Some(sz_from(trz, r, f.map(|x| x as i64)));
                l.with_depth += 1;
            } else {
                l.depth[slot] = None;
                l.non_integer += 1;
            }
        }
    });
}

/// The pool slot of a vertex address, if it lies in the vertex pool.
fn slot_of(addr: u32) -> Option<usize> {
    let off = addr.checked_sub(VERTEX_POOL)?;
    (off % 16 == 0).then_some((off / 16) as usize)
}

/// The PlayStation depth of a pool vertex written this frame.
pub fn gte_sz(addr: u32) -> Option<u16> {
    let slot = slot_of(addr)?;
    LOG.with(|l| l.borrow().depth.get(slot).copied().flatten())
}

/// The run a node belongs to: the entry with the largest start <= node.
pub fn part_of(node: u32) -> Option<PartRec> {
    LOG.with(|l| {
        let mut l = l.borrow_mut();
        if !l.sorted { l.parts.sort_by_key(|p| p.start); l.sorted = true; }
        let i = l.parts.partition_point(|p| p.start <= node);
        i.checked_sub(1).map(|i| l.parts[i])
    })
}

/// This frame: (runs logged, vertices with a PlayStation depth, vertices with non-integer input).
pub fn stats() -> (usize, usize, usize) {
    LOG.with(|l| { let l = l.borrow(); (l.parts.len(), l.with_depth, l.non_integer) })
}

/// Ends the frame's log.
pub fn clear() {
    LOG.with(|l| {
        let mut l = l.borrow_mut();
        l.room = None; l.parts.clear(); l.sorted = true; l.with_depth = 0; l.non_integer = 0;
        l.depth.iter_mut().for_each(|d| *d = None);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn part_of_takes_the_last_start_at_or_below() {
        clear();
        LOG.with(|l| {
            let mut l = l.borrow_mut();
            for (s, b) in [(0x1000, 1), (0x500, 2), (0x2000, 3)] { l.parts.push(PartRec { start: s, source: Source::Mesh, bias: Some(b), max: false, key: None }); }
            l.sorted = false;
        });
        assert_eq!(part_of(0x1000).map(|p| p.bias), Some(Some(1)));
        assert_eq!(part_of(0x1fff).map(|p| p.bias), Some(Some(1)));
        assert_eq!(part_of(0x600).map(|p| p.bias), Some(Some(2)));
        assert_eq!(part_of(0x2500).map(|p| p.bias), Some(Some(3)));
        assert_eq!(part_of(0x100), None);
        clear();
    }

    /// Room data in memory: (address, word) from entries (kind, count, groups: words to skip).
    struct Data { words: Vec<(u32, u32)>, end: u32 }
    impl Data {
        fn new() -> Self { Data { words: vec![], end: 0x1000 } }
        fn head(&mut self, kind: u32, count: u32) -> u32 { let a = self.end; self.words.push((a, kind << 24 | count)); a }
        fn run(&mut self, count: u32) -> u32 { let a = self.head(0x40, count); self.end += 40 * count; a }
        fn corners(&mut self, count: u32) { self.head(0x44, count); self.end += 12 * count + 4; }
        /// a group (kind 0 or 4) over `count - 1` entries that take `bytes`
        fn group(&mut self, kind: u32, count: u32, bytes: u32) { let a = self.head(kind, count); self.words.push((a + 4, (16 + bytes) / 4)); self.end += 16; }
        fn word(&self) -> impl Fn(u32) -> u32 + '_ { |a| self.words.iter().find(|w| w.0 == a).map_or(0, |w| w.1) }
    }
    /// The offsets of nodes 0x100, 0x200, .. written by the runs `drawn`, in a room with the offsets -128 and -384.
    fn offsets(d: &Data, first_level: bool, drawn: &[u32]) -> (Vec<Option<i32>>, usize) {
        clear();
        let part = PartRec { start: 0x100, source: Source::OtherMesh, bias: Some(-128), max: true, key: None };
        LOG.with(|l| {
            let mut l = l.borrow_mut();
            l.parts.push(part); l.room = Some(Room { walk: RoomWalk::new(0x1000, first_level), part, second: -384, marked: false });
            for (i, &r) in drawn.iter().enumerate() { l.run(0x100 * (i as u32 + 1), r, &d.word()); }
        });
        let r = (1..=drawn.len() as u32).map(|i| part_of(0x100 * i + 8).unwrap().bias).collect();
        let n = stats().0; clear(); (r, n)
    }

    #[test]
    fn a_marked_group_of_a_first_level_room_takes_the_second_offset_to_its_end() {
        let mut d = Data::new();
        let a = d.run(2); d.group(4, 6, 200); let b = d.run(2); let c = d.run(3); let e = d.run(1); let f = d.run(1);
        // 5 entries: b, c, and (tested before it is lowered, as on the PlayStation) the entry after them
        assert_eq!(offsets(&d, true, &[a, b, c, e, f]), (vec![Some(-128), Some(-384), Some(-384), Some(-384), Some(-128)], 3));
        // a room behind the first level: no effect, no new runs of nodes
        assert_eq!(offsets(&d, false, &[a, b, c, e, f]), (vec![Some(-128); 5], 1));
        // the group is outside the picture: skipped whole
        assert_eq!(offsets(&d, true, &[a, e, f]), (vec![Some(-128); 3], 1));
    }

    #[test]
    fn a_plain_group_ends_the_second_offset_and_corner_lists_count_their_corners() {
        let mut d = Data::new();
        // the counter 9 is lowered by the 7 corners, then by the 2 polygons
        d.group(4, 10, 7 * 12 + 4 + 80); d.corners(7); let a = d.run(2); let b = d.run(1); let c = d.run(1);
        assert_eq!(offsets(&d, true, &[a, b, c]).0, vec![Some(-384), Some(-384), Some(-128)]);
        let mut d = Data::new();
        // the counter runs past zero: the offset lasts until the next group in the picture
        d.group(4, 3, 7 * 12 + 4 + 80); d.corners(7); let a = d.run(2); let b = d.run(1); d.group(0, 2, 40); let c = d.run(1);
        assert_eq!(offsets(&d, true, &[a, b, c]).0, vec![Some(-384), Some(-384), Some(-128)]);
    }

    #[test]
    fn rooms_without_marked_groups_and_unknown_data_keep_their_runs_of_nodes() {
        let mut d = Data::new();
        d.corners(4); let a = d.run(2); d.group(0, 3, 80); let b = d.run(2); let c = d.run(1);
        assert_eq!(offsets(&d, true, &[a, b, c]), (vec![Some(-128); 3], 1));
        let mut d = Data::new();
        d.group(4, 3, 80); d.head(0x7f, 1); d.end += 40; let b = d.run(1);
        assert_eq!(offsets(&d, true, &[b]), (vec![Some(-128)], 1));
    }

    #[test]
    fn slots_of_the_vertex_pool() {
        assert_eq!(slot_of(VERTEX_POOL), Some(0));
        assert_eq!(slot_of(VERTEX_POOL + 32), Some(2));
        assert_eq!(slot_of(VERTEX_POOL + 15), None);
        assert_eq!(slot_of(VERTEX_POOL - 16), None);
    }

    #[test]
    fn depth_formula() {
        // trz = -1000, row = (0, 0, -4096) i.e. -1.0, v = (5, 7, 300):
        // mac = -1000*4096 + (-4096*300) = -4096000 - 1228800 = -5324800; -mac >> 12 = 5324800 / 4096 = 1300
        assert_eq!(sz_from(-1000, [0, 0, -4096], [5, 7, 300]), 1300);
        // a fraction is floored: mac = -(4096*10 + 4095) = -45055 -> 45055 >> 12 = 10
        assert_eq!(sz_from(-10, [-4095, 0, 0], [1, 0, 0]), 10);
        // behind the camera -> 0; beyond the range -> 0xffff
        assert_eq!(sz_from(10, [0, 0, 0], [0, 0, 0]), 0);
        assert_eq!(sz_from(-70000, [0, 0, 0], [0, 0, 0]), 0xffff);
    }
}
