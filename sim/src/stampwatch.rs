//! stampwatch (parity diagnostic, opt-in STAMPWATCH=<file>, DM 2026-12-15 pin move item 6; FINDINGS P11 closure): a
//! runtime reader-PC watch on the transform-cache stamp words (dword 0 of a transform node: ctx+0xac, pool obj+0x7c, part
//! +0x1c). At each step entry the slot set is recomputed from game memory; every hooked game read (not under
//! crate::taint::Quiet) that touches a slot byte is counted per reader (the innermost generated function). Allowed readers:
//! the cache walkers 0x40a050, 0x40a150, 0x40a530. Any other reader fails the pass at once (panic "stampwatch: STOP: ...",
//! fail closed, as the noread check); the summary file is written first. finish() writes per-reader counts and
//! "STAMPWATCH: PASS" (allowed reads only, at least one), "FAIL (no reads: vacuous)" or "FAIL (unlisted reader)".
//! Drafted by the local model (ask-local.py, qwen3-coder), corrected by hand (byte set, no per-read clone, borrow errors,
//! hit-only where_now, per-read counting, summary before the STOP, slot count).
//! Guard (DM 2026-12-15 06:40): a shadow of every watched slot (filled at step entry, kept by the write hook) and the set of
//! tick values issued in this run (writes to 0x7c6248 and its value at each step entry). A reader that is not a walker and
//! not a listed block copy, reading a slot that holds a tick-class value, is a STOP (a pointer equal to a tick too: inspect).
//! "guarded" readers (0x440120, 0x438280) may read the slots otherwise. Counter: 0x440120's reads of the ctx slot with no own
//! store in the same call (leftover), split pointer / tick / zero. Hand-written (local model down).
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};

pub const ALLOWED: [u32; 3] = [0x40a050, 0x40a150, 0x40a530];
/// copy readers (DM 2026-12-15): whole-record copies into a watched slot, no compare or arithmetic on the stamp (asm
/// spot-checked by the Coordinator): 0x448d40 object spawn (template -> free pool slot, 0x7d dwords, 0x448dbb-0x448dc4);
/// 0x449c00 object re-template (0x7d dwords, 0x449c58-0x449c61)
pub const COPY_READERS: [u32; 2] = [0x448d40, 0x449c00];
/// guarded readers (DM 2026-12-15): read the slot as their own data (0x440120: an animation pointer in ctx+0xac; 0x438280: a
/// projected vertex in part+0x1c); allowed unless the slot holds a tick-class value
pub const GUARDED: [u32; 3] = [0x440120, 0x438280, 0x44c170];   // 0x44c170: copy to the render-hook argument (0x40a6c0)
pub const TICK: u32 = 0x7c6248;
/// the class of a reader: "walker", "copy", "guarded" or "UNLISTED"
pub fn class(f: u32) -> &'static str {
    if ALLOWED.contains(&f) { "walker" } else if COPY_READERS.contains(&f) { "copy" } else if GUARDED.contains(&f) { "guarded" } else { "UNLISTED" }
}

#[derive(Default)]
struct State { path: String, slot_of: HashMap<u32, (u32, u8)>, shadow: HashMap<u32, u32>, ticks: HashSet<u32>, slots: usize,
    readers: BTreeMap<u32, (u64, i64)>, unlisted: Option<(i64, u32, u32, u32, u32)>, collect: bool,
    samples: BTreeMap<u32, Vec<(i64, u32, u32, u8)>>,
    /// guard hits: (step, reader, address, slot value)
    tick_reads: Vec<(i64, u32, u32, u32)>, tick_read_count: u64,
    /// 0x440120: the call instance (depth, entry seq) that stored the ctx slot last; read counters
    own: Option<(usize, u64)>, own_reads: u64, leftover: [u64; 3],
    /// table moves inside a step (a write to a slot table global): the watch is suspended until the next step entry
    moves: u64, first_move: Option<i64>,
    /// per-byte provenance (DM 2026-12-15 08:40): true = stamp-class (last written by a walker or a listed copy, or a same-call
    /// value-equal copy of stamp-class bytes; bytes never written since arm: seeded at step entry from the dword being
    /// tick-class); kept across steps, cleared on a table move
    prov: HashMap<u32, bool>,
    /// the last read of stamp-class bytes on this thread: (call instance, width, value) - the copy rule's source
    last_stamp_read: Option<((usize, u64), u32, u64)>,
    /// non-walker non-copy writes that leave a tick-class dword in a slot, per writer (reported, not a STOP)
    tick_writes: BTreeMap<u32, (u64, i64)>,
    /// the last writer of each slot byte, and the reads the old condition would have stopped that provenance clears:
    /// reader -> (count, first (step, address, dword, last writer of the read's first byte))
    last_writer: HashMap<u32, u32>, old_only: BTreeMap<u32, (u64, (i64, u32, u32, u32))> }
/// the globals the slot set is computed from: ctx block, pool table and count, part table and count
const TABLE_GLOBALS: [(u32, u32); 5] = [(0x4efac0, 4), (0x4b24a0, 4), (0x4b28c0, 2), (0x4b2240, 4), (0x4b2244, 2)];

thread_local! { static ST: RefCell<Option<State>> = const { RefCell::new(None) }; }
/// threads with an armed watch (the hooks' fast path: one atomic load when none is armed; DM 2026-12-15 box (iv) speed)
static ARMED_THREADS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn step_now() -> i64 { let s = crate::stephash_port::CURRENT.load(std::sync::atomic::Ordering::Relaxed); if s == u32::MAX { -1 } else { s as i64 } }
/// the current call instance of this thread: (CALLS depth, unique id of the innermost call; 0 without hooks)
fn call_id() -> (usize, u64) {
    (crate::gen::CALLS.with(|c| c.borrow().len()), crate::gen::CALL_ID.with(|c| c.borrow().last().copied().unwrap_or(0)))
}

/// STAMPWATCH=<file>: arm the watch (turns MEM_HOOKS on); no-op if unset. Called once at start (rplay).
pub fn arm() {
    if let Ok(p) = crate::env_var!("STAMPWATCH") { arm_to(p); if crate::env_var!("STAMPWATCH_COLLECT") == Ok("1") { set_collect(true); } }
}
/// STAMPWATCH_COLLECT=1 (DM 2026-12-15, diagnostic runs only): unlisted readers and guard hits are counted to the end, no
/// STOP; the run then fails at its end (rplay exits 6). Counted runs stay fail-fast.
pub fn set_collect(on: bool) { ST.with(|s| if let Some(s) = s.borrow_mut().as_mut() { s.collect = on; }); if on { eprintln!("[stampwatch] collect mode: unlisted readers and guard hits are listed, the run fails at its end"); } }
pub fn collect() -> bool { ST.with(|s| s.borrow().as_ref().is_some_and(|s| s.collect)) }
/// arm with an explicit summary path (tests, arm())
pub fn arm_to(path: &str) {
    let was = ST.with(|s| s.borrow_mut().replace(State { path: path.to_string(), ..Default::default() }).is_some());
    if !was { ARMED_THREADS.fetch_add(1, std::sync::atomic::Ordering::Relaxed); }
    crate::mem::MEM_HOOKS.store(true, std::sync::atomic::Ordering::Relaxed);
    eprintln!("[stampwatch] armed: stamp-slot readers, walkers {:x?}, copies {:x?}, guarded {:x?}, summary {path}", ALLOWED, COPY_READERS, GUARDED);
}
#[inline] pub fn armed() -> bool { ARMED_THREADS.load(std::sync::atomic::Ordering::Relaxed) != 0 && ST.with(|s| s.borrow().is_some()) }

/// the slot starts at this step: ctx+0xac, every pool slot +0x7c (k < i16 0x4b28c0), every part slot +0x1c (k < i16 0x4b2244)
pub fn slots(mem: &crate::mem::Mem) -> Vec<u32> {
    let _q = crate::taint::Quiet::new();   // the watch's own reads are not the game's
    slots_kind(mem).into_iter().map(|(a, _)| a).collect()
}
/// the slot starts with their kind (0 ctx, 1 pool, 2 part)
pub fn slots_kind(mem: &crate::mem::Mem) -> Vec<(u32, u8)> {
    let _q = crate::taint::Quiet::new();
    let mut v = Vec::new();
    let c = mem.u32(0x4efac0); if c != 0 { v.push((c.wrapping_add(0xac), 0)); }
    let p = mem.u32(0x4b24a0); if p != 0 { for k in 0..mem.i16(0x4b28c0).max(0) as u32 { v.push((p.wrapping_add(500 * k).wrapping_add(0x7c), 1)); } }
    let q = mem.u32(0x4b2240); if q != 0 { for k in 0..mem.i16(0x4b2244).max(0) as u32 { v.push((q.wrapping_add(0xb8 * k).wrapping_add(0x1c), 2)); } }
    v
}
/// at each step entry (mem::dump_at at 0x4065e0, after the step record): the slot set and their values from memory now, and
/// the current tick as an issued tick value
pub fn step_entry(mem: &crate::mem::Mem) {
    if !armed() { return; }
    let s = slots_kind(mem);
    let vals: Vec<u32> = { let _q = crate::taint::Quiet::new(); s.iter().map(|&(a, _)| mem.u32(a)).collect() };
    let tick = { let _q = crate::taint::Quiet::new(); mem.u32(TICK) };
    ST.with(|st| if let Some(st) = st.borrow_mut().as_mut() {
        st.slot_of.clear(); st.shadow.clear(); st.slots = s.len();
        if tick != 0 { st.ticks.insert(tick); }
        for (&(a, kd), &v) in s.iter().zip(&vals) {
            let seed = v != 0 && st.ticks.contains(&v);
            for k in 0..4 { st.slot_of.insert(a.wrapping_add(k), (a, kd)); st.prov.entry(a.wrapping_add(k)).or_insert(seed); }
            st.shadow.insert(a, v);
        }
    });
}
/// the write hook (mem::watch_hit_on): keeps the slot shadow, collects issued tick values, marks 0x440120's own ctx store
pub fn on_write(a: u32, n: u32, v: i64) {
    if crate::taint::quiet() { return; }
    ST.with(|st| {
        let mut st = st.borrow_mut();
        let Some(st) = st.as_mut() else { return };
        if a == TICK && n == 4 && v as u32 != 0 { st.ticks.insert(v as u32); }
        // a slot table moved or resized inside the step (a level load): the slot set is stale until the next step entry
        if TABLE_GLOBALS.iter().any(|&(g, l)| a < g.wrapping_add(l) && g < a.wrapping_add(n)) {
            if !st.slot_of.is_empty() { st.moves += 1; st.first_move.get_or_insert(step_now()); }
            st.slot_of.clear(); st.shadow.clear(); st.prov.clear(); st.last_writer.clear();
            return;
        }
        let f = crate::gen::current_fn();
        let cls = class(f);
        // the copy rule (taint's): a write by the call that last read stamp-class bytes, same width, same value, keeps the class
        let mask = if n >= 8 { u64::MAX } else { (1u64 << (8 * n)) - 1 };
        let copy_of_stamp = st.last_stamp_read.is_some_and(|(id, w, rv)| w == n && (rv & mask) == ((v as u64) & mask) && id == call_id());
        let mut touched: Option<u32> = None;
        for k in 0..n.min(8) {
            if let Some(&(s, kd)) = st.slot_of.get(&a.wrapping_add(k)) {
                let b = ((v as u64) >> (8 * k)) as u8 as u32; let sh = 8 * (a.wrapping_add(k) - s);
                let e = st.shadow.entry(s).or_insert(0); *e = (*e & !(0xff << sh)) | (b << sh);
                st.prov.insert(a.wrapping_add(k), cls == "walker" || cls == "copy" || copy_of_stamp);
                st.last_writer.insert(a.wrapping_add(k), f);
                if kd == 0 && f == 0x440120 { st.own = Some(call_id()); }
                touched = Some(s);
            }
        }
        if let Some(s) = touched {
            let d = st.shadow.get(&s).copied().unwrap_or(0);
            if cls != "walker" && cls != "copy" && d != 0 && st.ticks.contains(&d) {
                let step = step_now(); let e = st.tick_writes.entry(f).or_insert((0, step)); e.0 += 1;
            }
        }
    });
}
/// the read hook (mem::read_hit_on): a game read of n bytes at a
pub fn on_read(a: u32, n: u32, v: u64) {
    if crate::taint::quiet() { return; }
    let hit = ST.with(|st| st.borrow().as_ref().and_then(|st| (0..n).find_map(|k| st.slot_of.get(&a.wrapping_add(k)).copied())));
    let Some((slot, kd)) = hit else { return };
    let f = crate::gen::current_fn();   // lock-free (thread-local): the hot path takes no mutex
    let step = step_now();
    let cls = class(f);
    // (stop, why): why 1 = unlisted reader, 2 = a tick-class value read by a non-walker non-copy reader
    let stop = ST.with(|st| {
        let mut st = st.borrow_mut();
        let st = st.as_mut().unwrap();
        let e = st.readers.entry(f).or_insert((0, step)); e.0 += 1;
        let val = st.shadow.get(&slot).copied().unwrap_or(0);
        let is_tick = val != 0 && st.ticks.contains(&val);
        // provenance: does the read touch a stamp-class byte (last written by a walker / copy, or seeded at step entry)?
        let stampy = (0..n).any(|k| st.slot_of.contains_key(&a.wrapping_add(k)) && st.prov.get(&a.wrapping_add(k)).copied().unwrap_or(false));
        if stampy { st.last_stamp_read = Some((call_id(), n, v)); }
        if f == 0x440120 && kd == 0 {
            if st.own == Some(call_id()) { st.own_reads += 1; }
            else { st.leftover[if val == 0 { 2 } else if is_tick { 1 } else { 0 }] += 1; }
        }
        // the guard = the old condition (non-walker non-copy reader, tick-class dword) AND provenance (a stamp-class byte read)
        if cls != "walker" && cls != "copy" && is_tick && !stampy {
            let lw = st.last_writer.get(&a).copied().unwrap_or(0);
            let e = st.old_only.entry(f).or_insert((0, (step, a, val, lw))); e.0 += 1;
        }
        if cls != "walker" && cls != "copy" && is_tick && stampy {
            st.tick_read_count += 1;
            if st.tick_reads.len() < 20 { st.tick_reads.push((step, f, a, val)); }
            if !st.collect { return 2; }
        }
        if cls != "UNLISTED" { return 0; }
        // an unlisted reader of a non-tick value is not a STOP (DM 2026-12-15 07:45: the gate is the guard); logged per PC
        let l = crate::gen::where_now().1;
        st.unlisted.get_or_insert((step, a, n, f, l));
        let v = st.samples.entry(f).or_default(); if v.len() < 8 { v.push((step, a, l, kd)); }
        0
    });
    if stop != 0 {
        finish();
        panic!("stampwatch: STOP: tick-class value read by {cls} reader {f:#x} at stamp slot byte {a:#x} len {n} at step {step}");
    }
}
/// the summary text (also what finish() writes)
pub fn summary() -> Option<(String, bool)> {
    ST.with(|st| st.borrow().as_ref().map(|st| {
        let mut o = String::new();
        for (f, (n, s)) in &st.readers { o += &format!("reader {f:#x} reads {n} first step {s} {}\n", class(*f)); }
        for (f, v) in &st.samples { for (s, a, l, kd) in v { o += &format!("sample {f:#x}:{l} step {s} addr {a:#x} slot {}\n", ["ctx+0xac", "pool+0x7c", "part+0x1c"].get(*kd as usize).copied().unwrap_or("?")); } }
        if let Some((s, a, n, f, l)) = st.unlisted { o += &format!("first non-tick read by an unlisted reader (not traced, not a STOP): step {s} addr {a:#x} len {n} by {f:#x}:{l}\n"); }
        o += &format!("guard: tick-class reads by non-walker non-copy readers: {}\n", st.tick_read_count);
        for (s, f, a, v) in &st.tick_reads { o += &format!("tick-class read: step {s} reader {f:#x} addr {a:#x} value {v:#x}\n"); }
        o += &format!("0x440120 ctx+0xac reads: own store this call {}; leftover (no own store this call) pointer {} tick {} zero {}\n", st.own_reads, st.leftover[0], st.leftover[1], st.leftover[2]);
        o += &format!("issued tick values {}\n", st.ticks.len());
        for (f, (n, (s, a, v, w))) in &st.old_only { o += &format!("old-condition read cleared by provenance (own write, not a stamp): reader {f:#x} {n} reads, first step {s} addr {a:#x} value {v:#x} last writer {w:#x}\n"); }
        for (f, (n, s)) in &st.tick_writes { o += &format!("tick-class dword left by a non-walker non-copy write: writer {f:#x} {n} writes, first step {s}\n"); }
        o += &format!("table moves inside a step (watch suspended to the next step entry): {}{}\n", st.moves, st.first_move.map(|s| format!(", first at step {s}")).unwrap_or_default());
        o += &format!("slots last step {}\n", st.slots);
        let total: u64 = st.readers.values().map(|x| x.0).sum();
        let pass = total > 0 && st.tick_read_count == 0;
        let nu = st.readers.keys().filter(|f| class(**f) == "UNLISTED").count();
        o += &format!("non-tick readers, not traced: {nu}\n");
        let last = if st.tick_read_count > 0 { format!("STAMPWATCH: FAIL (guard: {} tick-class reads)\n", st.tick_read_count) }
            else if total == 0 { "STAMPWATCH: FAIL (no reads: vacuous)\n".to_string() } else { "STAMPWATCH: PASS\n".to_string() };
        o += &last;
        (o, pass)
    }))
}
/// end of run (rplay; also before a STOP): write the summary file; true when PASS (or not armed)
pub fn finish() -> bool {
    let Some((text, pass)) = summary() else { return true };
    let path = ST.with(|st| st.borrow().as_ref().map(|s| s.path.clone())).unwrap_or_default();
    if let Err(e) = std::fs::write(&path, &text) { eprintln!("[stampwatch] {path}: {e}"); }
    eprintln!("[stampwatch] {}", text.lines().last().unwrap_or(""));
    pass
}
/// disarm (tests)
pub fn disarm() { if ST.with(|s| s.borrow_mut().take().is_some()) { ARMED_THREADS.fetch_sub(1, std::sync::atomic::Ordering::Relaxed); } }
#[cfg(test)]
mod tests {
    // drafted by the local model (ask-local.py, qwen3-coder), corrected by hand (panic text, vacuous cases, temp paths)
    use crate::mem::Mem;
    use crate::stampwatch;
    use std::fs;
    use std::panic::{catch_unwind, AssertUnwindSafe};

    /// a unique summary path per test and process
    fn tmp(name: &str) -> std::path::PathBuf { std::env::temp_dir().join(format!("stampwatch_{name}_{}", std::process::id())) }
    fn world() -> Mem {
        let mut m = Mem::default();
        m.add(0x4b0000, vec![0u8; 0x40000]);
        m.add(0x100000, vec![0u8; 0x600]);
        m.add(0x200000, vec![0u8; 1000]);
        m.add(0x300000, vec![0u8; 0x300]);
        m.set_u32(0x4efac0, 0x100000);
        m.set_u32(0x4b24a0, 0x200000);
        m.set_i16(0x4b28c0, 2);
        m.set_u32(0x4b2240, 0x300000);
        m.set_i16(0x4b2244, 3);
        m
    }

    #[test]
    fn copy_reader_passes_unlisted_non_tick_logged() {
        // DM 2026-12-15 07:45: an unlisted reader of a non-tick value is logged, not a STOP
        let mut m = world();
        let path = tmp("copy");
        stampwatch::arm_to(&path.to_string_lossy());
        stampwatch::step_entry(&m);
        { let _e = crate::gen::Enter::new(0x448d40); let _ = m.u32(0x20007c); }   // the spawn's template copy: a copy reader
        { let _e = crate::gen::Enter::new(0x40a150); let _ = m.u32(0x1000ac); }
        { let _e = crate::gen::Enter::new(0x445a60); let _ = m.u32(0x200270); }   // unlisted, the slot holds 0: no STOP
        assert!(stampwatch::finish());
        stampwatch::disarm();
        let c = fs::read_to_string(&path).unwrap();
        assert!(c.contains("reader 0x448d40 reads 1 first step") && c.contains(" copy\n"), "{c}");
        assert!(c.contains("reader 0x445a60 reads 1 first step -1 UNLISTED") && c.contains("non-tick readers, not traced: 1"), "{c}");
        assert!(c.ends_with("STAMPWATCH: PASS\n"), "{c}");
    }
    #[test]
    fn copy_reader_alone_passes() {
        let mut m = world();
        let path = tmp("copyonly");
        stampwatch::arm_to(&path.to_string_lossy());
        stampwatch::step_entry(&m);
        { let _e = crate::gen::Enter::new(0x448d40); let _ = m.u32(0x3000d4); }
        { let _e = crate::gen::Enter::new(0x40a530); let _ = m.u32(0x3000d4); }
        assert!(stampwatch::finish());
        stampwatch::disarm();
        assert!(fs::read_to_string(&path).unwrap().ends_with("STAMPWATCH: PASS\n"));
    }
    #[test]
    fn collect_mode_lists_all_unlisted() {
        let mut m = world();
        let path = tmp("collect");
        stampwatch::arm_to(&path.to_string_lossy());
        stampwatch::set_collect(true);
        stampwatch::step_entry(&m);
        { let _e = crate::gen::Enter::new(0x445a60); let _ = m.u32(0x20007c); let _ = m.u16(0x200272); }
        { let _e = crate::gen::Enter::new(0x4318f0); let _ = m.u32(0x30001c); }
        { let _e = crate::gen::Enter::new(0x40a050); let _ = m.u32(0x1000ac); }
        let pass = stampwatch::finish();
        assert!(stampwatch::collect());
        stampwatch::disarm();
        assert!(pass, "non-tick reads only: PASS");
        let c = fs::read_to_string(&path).unwrap();
        assert!(c.contains("reader 0x445a60 reads 2 first step") && c.contains("reader 0x4318f0 reads 1 first step"), "{c}");
        assert!(c.contains("addr 0x20007c slot pool+0x7c") && c.contains("addr 0x30001c slot part+0x1c"), "{c}");
        assert!(c.contains("non-tick readers, not traced: 2"), "{c}");
    }
    /// the tick writer issues a tick, a walker stamps the slot with it (both through the write hook)
    fn stamp(m: &mut Mem, slot: u32, tick: u32) {
        { let _e = crate::gen::Enter::new(0x40a1f0); m.set_u32(0x7c6248, tick); }
        { let _e = crate::gen::Enter::new(0x40a050); m.set_u32(slot, tick); }
    }
    fn world_tick() -> Mem { let mut m = world(); m.add(0x7c6000, vec![0u8; 0x400]); m }
    #[test]
    fn guard_tick_read_by_guarded_reader_stops() {
        // mutation test (DM 2026-12-15): a forced tick-class read by a non-walker (0x440120 reading the ctx slot the walker
        // stamped, with no own store in this call) fails the gate; the leftover counter records it as tick
        let mut m = world_tick();
        let path = tmp("guardtick");
        stampwatch::arm_to(&path.to_string_lossy());
        stampwatch::step_entry(&m);
        stamp(&mut m, 0x1000ac, 0x2553);
        let r = catch_unwind(AssertUnwindSafe(|| { let _e = crate::gen::Enter::new(0x440120); let _ = m.u32(0x1000ac); }));
        stampwatch::disarm();
        let e = r.unwrap_err();
        assert!(e.downcast_ref::<String>().is_some_and(|s| s.contains("tick-class value read by guarded reader 0x440120")), "{:?}", e.downcast_ref::<String>());
        let c = fs::read_to_string(&path).unwrap();
        assert!(c.contains("guard: tick-class reads by non-walker non-copy readers: 1"), "{c}");
        assert!(c.contains("leftover (no own store this call) pointer 0 tick 1 zero 0"), "{c}");
        assert!(c.ends_with("STAMPWATCH: FAIL (guard: 1 tick-class reads)\n"), "{c}");
    }
    #[test]
    fn guarded_pointer_own_and_leftover_counted() {
        // 0x440120 stores a pointer and reads it in the same call (own); a later call reads the leftover pointer (no STOP);
        // no tr() inside the calls: the call-instance id alone separates the two calls
        let mut m = world_tick();
        let path = tmp("guardptr");
        stampwatch::arm_to(&path.to_string_lossy());
        stampwatch::step_entry(&m);
        stamp(&mut m, 0x1000ac, 0x2553);
        { let _e = crate::gen::Enter::new(0x440120); m.set_u32(0x1000ac, 0x060ab39c); let _ = m.u32(0x1000ac); }
        { let _e = crate::gen::Enter::new(0x440120); let _ = m.u32(0x1000ac); }
        { let _e = crate::gen::Enter::new(0x40a050); let _ = m.u32(0x1000ac); }
        assert!(stampwatch::finish());
        stampwatch::disarm();
        let c = fs::read_to_string(&path).unwrap();
        assert!(c.contains("own store this call 1; leftover (no own store this call) pointer 1 tick 0 zero 0"), "{c}");
        assert!(c.contains("guard: tick-class reads by non-walker non-copy readers: 0"), "{c}");
    }
    #[test]
    fn partial_write_then_read_by_guarded_passes() {
        // 0x438280 writes the low half of a stamped part slot (a vertex coordinate) and reads it back: not tick-class
        let mut m = world_tick();
        let path = tmp("guardpart");
        stampwatch::arm_to(&path.to_string_lossy());
        stampwatch::step_entry(&m);
        stamp(&mut m, 0x30001c, 0x2553);
        { let _e = crate::gen::Enter::new(0x438280); m.set_u16(0x30001c, 0x0040); let _ = m.u16(0x30001c); }
        { let _e = crate::gen::Enter::new(0x40a530); let _ = m.u32(0x30001c); }
        assert!(stampwatch::finish());
        stampwatch::disarm();
        assert!(fs::read_to_string(&path).unwrap().contains("guard: tick-class reads by non-walker non-copy readers: 0"));
    }
    #[test]
    fn pointer_equal_to_a_tick_stops_and_copy_is_exempt() {
        // a copy reader may read a tick-class slot; a guarded reader may not, even when the value looks like a pointer
        let mut m = world_tick();
        let path = tmp("guardcoll");
        stampwatch::arm_to(&path.to_string_lossy());
        stampwatch::step_entry(&m);
        stamp(&mut m, 0x20007c, 0x0600_0000);
        { let _e = crate::gen::Enter::new(0x448d40); let _ = m.u32(0x20007c); }
        let r = catch_unwind(AssertUnwindSafe(|| { let _e = crate::gen::Enter::new(0x438280); let _ = m.u32(0x20007c); }));
        stampwatch::disarm();
        assert!(r.is_err());
        assert!(fs::read_to_string(&path).unwrap().contains("tick-class read: step"));
    }
    #[test]
    fn table_move_suspends_until_step_entry() {
        // the loader moves the pool table inside a step: reads of the old slot addresses are not stamp reads; the next step
        // entry watches the new table
        let mut m = world();
        m.add(0x400000, vec![0u8; 0x400]);
        let path = tmp("move");
        stampwatch::arm_to(&path.to_string_lossy());
        stampwatch::step_entry(&m);
        { let _e = crate::gen::Enter::new(0x42e7a0); m.set_u32(0x4b24a0, 0x400000); }   // the loader moves the pool table
        { let _e = crate::gen::Enter::new(0x41e950); let _ = m.u32(0x20007c); }        // old slot address, reused: no STOP
        stampwatch::step_entry(&m);
        { let _e = crate::gen::Enter::new(0x41e950); let _ = m.u32(0x40007c); }   // a slot of the new table: watched again
        assert!(stampwatch::finish());
        stampwatch::disarm();
        let c = fs::read_to_string(&path).unwrap();
        assert!(c.contains("reader 0x41e950 reads 1 first step"), "only the read after the step entry is a slot read: {c}");
        assert!(c.contains("table moves inside a step (watch suspended to the next step entry): 1"), "{c}");
    }
    #[test]
    fn provenance_copy_rule_no_laundering() {
        // (1) an unlisted partial copy of a stamp keeps the class: the destination read trips too (collect mode counts both)
        let mut m = world_tick();
        let path = tmp("launder");
        stampwatch::arm_to(&path.to_string_lossy());
        stampwatch::set_collect(true);
        stampwatch::step_entry(&m);
        stamp(&mut m, 0x20007c, 0x2553);   // walker stamp in pool slot 0 (an issued tick with a zero high half)
        { let _e = crate::gen::Enter::new(0x445a60); let v = m.u16(0x20007c); m.set_u16(0x200270, v); }   // read + same-value write
        { let _e = crate::gen::Enter::new(0x4318f0); let _ = m.u32(0x200270); }                          // the destination
        let pass = stampwatch::finish();
        stampwatch::disarm();
        assert!(!pass);
        let c = fs::read_to_string(&path).unwrap();
        assert!(c.contains("guard: tick-class reads by non-walker non-copy readers: 2"), "{c}");
        assert!(c.contains("reader 0x4318f0 addr 0x200270 value 0x2553"), "{c}");
    }
    #[test]
    fn provenance_own_write_regression_0x438280() {
        // (2) 0x438280 overwrites the low half of a stamped part slot with a coordinate that equals an issued tick and reads it
        // back: the old condition holds (non-walker reader, tick-class dword), the new guard does not trip (own write, not a
        // stamp); the write is reported in the tick-class write histogram
        let mut m = world_tick();
        let path = tmp("ownwrite");
        stampwatch::arm_to(&path.to_string_lossy());
        stampwatch::step_entry(&m);
        { let _e = crate::gen::Enter::new(0x40a1f0); m.set_u32(0x7c6248, 0x2553); }   // an earlier issued tick
        stamp(&mut m, 0x30001c, 0x9999);                                               // the walker's stamp (high half 0)
        { let _e = crate::gen::Enter::new(0x438280); m.set_u16(0x30001c, 0x2553); let _ = m.u16(0x30001c); }
        assert!(stampwatch::finish(), "no trip");
        stampwatch::disarm();
        let c = fs::read_to_string(&path).unwrap();
        assert!(c.contains("guard: tick-class reads by non-walker non-copy readers: 0"), "{c}");
        assert!(c.contains("tick-class dword left by a non-walker non-copy write: writer 0x438280 1 writes"), "{c}");
        assert!(c.contains("old-condition read cleared by provenance (own write, not a stamp): reader 0x438280 1 reads") && c.contains("last writer 0x438280"), "{c}");
    }
    #[test]
    fn provenance_new_guard_is_a_subset_of_the_old() {
        // (4) new trip = old condition AND provenance: a stamp-class but non-tick dword never trips; a real leftover stamp trips
        // under both (guard_tick_read_by_guarded_reader_stops); the own write trips only the old (regression test above)
        let mut m = world_tick();
        let path = tmp("subset");
        stampwatch::arm_to(&path.to_string_lossy());
        stampwatch::step_entry(&m);
        stamp(&mut m, 0x1000ac, 0x2553);
        { let _e = crate::gen::Enter::new(0x448d40); m.set_u32(0x20007c, 0x1234_5678); }   // a copy: stamp-class, not a tick
        { let _e = crate::gen::Enter::new(0x4318f0); let _ = m.u32(0x20007c); }
        assert!(stampwatch::finish());
        stampwatch::disarm();
        assert!(fs::read_to_string(&path).unwrap().contains("guard: tick-class reads by non-walker non-copy readers: 0"));
    }
    #[test]
    fn current_fn_matches_where_now() {
        // the lock-free reader lookup names the same function as where_now(), nested and after a drop
        assert_eq!(crate::gen::current_fn(), crate::gen::where_now().0);
        { let _a = crate::gen::Enter::new(0x40a050);
          assert_eq!(crate::gen::current_fn(), 0x40a050);
          { let _b = crate::gen::Enter::new(0x448d40); assert_eq!(crate::gen::current_fn(), 0x448d40); assert_eq!(crate::gen::current_fn(), crate::gen::where_now().0); }
          assert_eq!(crate::gen::current_fn(), 0x40a050); }
        // another thread has its own stack: no shared state, no race
        let h = std::thread::spawn(|| { let _c = crate::gen::Enter::new(0x40a530); crate::gen::current_fn() });
        assert_eq!(h.join().unwrap(), 0x40a530);
    }
    #[test]
    fn callseq_mismatch_counted() {
        // under the hooks, consistent nesting counts nothing; a CALL_SEQ entry without its CALLS entry is counted at the
        // next Enter and at the drop (the counter is process-wide: only increases are asserted)
        crate::mem::MEM_HOOKS.store(true, std::sync::atomic::Ordering::Relaxed);
        let c = || crate::gen::CALLSEQ_MISMATCH.load(std::sync::atomic::Ordering::Relaxed);
        let len = || (crate::gen::CALLS.with(|x| x.borrow().len()), crate::gen::CALL_SEQ.with(|x| x.borrow().len()));
        { let _a = crate::gen::Enter::new(0x40a050); let _b = crate::gen::Enter::new(0x40a150); assert_eq!(len().0, len().1); }
        let before = c();
        crate::gen::CALL_SEQ.with(|x| x.borrow_mut().push(0));   // the injected mismatch
        { let _a = crate::gen::Enter::new(0x40a530); }
        assert!(c() >= before + 2, "mismatch at the Enter and at its drop: {} -> {}", before, c());
        crate::gen::CALL_SEQ.with(|x| x.borrow_mut().clear());
    }
    #[test]
    fn slots_from_memory() {
        let m = world();
        let slots = stampwatch::slots(&m);
        let expected = vec![0x1000ac, 0x20007c, 0x200270, 0x30001c, 0x3000d4, 0x30018c];
        assert_eq!(slots, expected);
    }

    #[test]
    fn allowed_reader_passes() {
        let mut m = world();
        let path = tmp("allowed");
        stampwatch::arm_to(&path.to_string_lossy());
        stampwatch::step_entry(&m);
        {
            let _e = crate::gen::Enter::new(0x40a050);
            let _ = m.u32(0x1000ac);
        }
        {
            let _e = crate::gen::Enter::new(0x40a530);
            let _ = m.u32(0x3000d4);
        }
        let pass = stampwatch::finish();
        stampwatch::disarm();
        assert!(pass);
        let content = fs::read_to_string(&path).unwrap();
        assert!(content.contains("STAMPWATCH: PASS"));
        assert!(content.contains("reader 0x40a050 reads 1"));
    }

    #[test]
    fn byte_and_word_reads_of_a_tick_slot_trip_the_guard() {
        // DM 2026-12-15 07:45: the guard classifies by the slot's current dword: a word read of ctx+0xae (the high half) and a
        // byte read of a part slot holding a tick both stop, by any non-walker non-copy reader (unlisted included)
        for (slot, a, n, f) in [(0x1000acu32, 0x1000aeu32, 2u32, 0x4318f0u32), (0x30001c, 0x30001f, 1, 0x436c20), (0x20007c, 0x20007d, 1, 0x44c170)] {
            let mut m = Mem::default();
            m.add(0x4b0000, vec![0u8; 0x40000]); m.add(0x100000, vec![0u8; 0x600]); m.add(0x200000, vec![0u8; 1000]);
            m.add(0x300000, vec![0u8; 0x300]); m.add(0x7c6000, vec![0u8; 0x400]);
            m.set_u32(0x4efac0, 0x100000); m.set_u32(0x4b24a0, 0x200000); m.set_i16(0x4b28c0, 2); m.set_u32(0x4b2240, 0x300000); m.set_i16(0x4b2244, 3);
            let path = tmp(&format!("bw{n}_{a:x}"));
            stampwatch::arm_to(&path.to_string_lossy());
            stampwatch::step_entry(&m);
            { let _e = crate::gen::Enter::new(0x40a1f0); m.set_u32(0x7c6248, 0x0001_2553); }
            { let _e = crate::gen::Enter::new(0x40a050); m.set_u32(slot, 0x0001_2553); }
            let r = catch_unwind(AssertUnwindSafe(|| { let _e = crate::gen::Enter::new(f); if n == 2 { let _ = m.u16(a); } else { let _ = m.u8(a); } }));
            stampwatch::disarm();
            let e = r.unwrap_err();
            assert!(e.downcast_ref::<String>().is_some_and(|s| s.contains("tick-class value read by") && s.contains(&format!("{f:#x}"))), "{:?}", e.downcast_ref::<String>());
        }
    }

    #[test]
    fn non_slot_read_ignored() {
        let mut m = world();
        let path = tmp("non_slot");
        stampwatch::arm_to(&path.to_string_lossy());
        stampwatch::step_entry(&m);
        {
            let _e = crate::gen::Enter::new(0x445a60);
            let _ = m.u32(0x1000b0);
            let _ = m.u32(0x200080);
        }
        let pass = stampwatch::finish();
        stampwatch::disarm();
        assert!(!pass);
        let content = fs::read_to_string(&path).unwrap();
        assert!(content.contains("STAMPWATCH: FAIL (no reads: vacuous)"));
    }

    #[test]
    fn quiet_read_ignored() {
        let mut m = world();
        let path = tmp("quiet");
        stampwatch::arm_to(&path.to_string_lossy());
        stampwatch::step_entry(&m);
        {
            let _e = crate::gen::Enter::new(0x445a60);
            let _q = crate::taint::Quiet::new();
            let _ = m.u32(0x1000ac);   // an observer read by an unlisted function: no STOP
        }
        let pass = stampwatch::finish();
        stampwatch::disarm();
        assert!(!pass, "no counted read: vacuous");
        assert!(fs::read_to_string(&path).unwrap().contains("STAMPWATCH: FAIL (no reads: vacuous)"));
    }

    #[test]
    fn slots_follow_memory() {
        let mut m = world();
        m.set_i16(0x4b28c0, 1);
        let path = tmp("follow");
        stampwatch::arm_to(&path.to_string_lossy());
        stampwatch::step_entry(&m);
        {
            let _e = crate::gen::Enter::new(0x445a60);
            let _ = m.u32(0x200270);   // pool slot 1 is gone with the count 1: not a slot, no STOP
        }
        {
            let _e = crate::gen::Enter::new(0x40a150);
            let _ = m.u32(0x20007c);   // slot 0 is still watched
        }
        let pass = stampwatch::finish();
        stampwatch::disarm();
        assert!(pass);
        assert!(fs::read_to_string(&path).unwrap().contains("slots last step 5"));
    }
}
