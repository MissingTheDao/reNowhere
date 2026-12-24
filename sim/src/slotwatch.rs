//! SLOTWATCH=1 (parity finding 11 closure, DM 2026-12-06; diagnostic, opt-in, needs MEMHOOKS=1; hand-written: the local
//! model was blocked by the running parity run). The object table *0x4b24a0 (500-byte slots, count u16 0x4b28c0; a slot
//! is free while bit 0 of its byte +4 is set): the slot words 0x80..0x94 and 0xdc..0xe4 (the finding-11 words) are
//! marked; a write clears the mark, a read of a marked byte is logged ("SLOTUSE", with the step and the innermost
//! generated function). A read followed by a same-width write is a copy: the marks move to the destination.
//! Sub-switches (read only while SLOTWATCH is set, so not in the DIAG list):
//! - SLOTWATCH_MARK=alloc (default: mark when a slot goes free -> live), free (mark when a slot goes live -> free: the
//!   freed object's words stay marked through reuse until written), both.
//! - SLOTWATCH_WIN=<from>,<to> (default 11976,38279): the step window of the cleared-mark statistics.
//! - SLOTWATCH_SLOTS=<i>[,<i>...]: trace these slots: every write of their flag byte +4 and their marked words (value,
//!   function, call stack, step) as SLOTTRACE, and reads of the words per (function, live) as counts.
//! Cleared marks are counted per reason: write (by function), realloc (the table moved), host (the byte changed with no
//! hooked write, seen at the next step scan). Frees of slots still holding marks are counted too (they clear nothing).
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};

const TABLE: u32 = 0x4b24a0;
const COUNT: u32 = 0x4b28c0;
const SLOT: u32 = 500;
const WORDS: [(u32, u32); 2] = [(0x80, 0x14), (0xdc, 0x8)];
const ORIGIN_ALLOC: u8 = 1;
const ORIGIN_FREE: u8 = 2;

/// one marked byte: why it was marked, the step, the value seen at the first step scan after marking (None = not yet)
#[derive(Clone, Copy)]
struct Mark { origin: u8, at: i64, val: Option<u8> }

#[derive(Default)]
struct State { base: u32, count: u32, live: Vec<bool>, marked: HashMap<u32, Mark>, allocs: u64, frees: u64, reads: u64,
    mode_alloc: bool, mode_free: bool, win: (i64, i64), trace: Vec<u32>,
    /// per (innermost generated function, slot offset, live, mark origin): reads and the first step
    seen: BTreeMap<(u32, u32, bool, u8), (u64, i64)>,
    /// the last read of marked bytes, not yet resolved: (address, length, marked-byte mask, function, step). A write of
    /// the same length right after it is a copy (the marks move to the destination); anything else makes it a use.
    pending: Option<(u32, u32, u32, u32, i64)>,
    /// copies per function
    copies: BTreeMap<u32, u64>,
    /// cleared marked bytes in the window: (reason, function) -> (bytes, first step); reason 0 write, 1 realloc, 2 host
    cleared: BTreeMap<(u8, u32), (u64, i64)>,
    /// cleared marked bytes in the window per (reason, writer, origin, slot offset)
    cleared_off: BTreeMap<(u8, u32, u8, u32), u64>,
    /// frees of slots that still held marked bytes in the window (slot frees clear nothing): (frees, bytes)
    free_marked: (u64, u64),
    /// traced slots: reads of their words per (function, offset, live)
    trace_reads: BTreeMap<(u32, u32, bool), (u64, i64)> }

thread_local! { static ST: RefCell<Option<State>> = const { RefCell::new(None) }; }
thread_local! { static SKIP: Cell<bool> = const { Cell::new(false) }; }

pub fn enabled() -> bool {
    thread_local! { static ON: bool = crate::env_var!("SLOTWATCH").is_ok(); }
    ON.with(|o| *o)
}

fn step() -> i64 { crate::stephash_port::CURRENT.load(std::sync::atomic::Ordering::Relaxed) as i32 as i64 }

fn stack() -> Vec<u32> { crate::gen::CALLS.with(|c| { let c = c.borrow(); c.iter().rev().take(6).copied().collect() }) }

fn residue_off(o: u32) -> bool { WORDS.iter().any(|&(w, l)| o >= w && o < w + l) }

fn new_state() -> State {
    let mode = crate::env_var!("SLOTWATCH_MARK").map(|v| v.to_string()).unwrap_or_else(|_| "alloc".into());
    let win = crate::env_var!("SLOTWATCH_WIN").ok().and_then(|w| { let mut i = w.split(',').map(|x| x.trim().parse::<i64>().ok()); Some((i.next()??, i.next()??)) }).unwrap_or((11976, 38279));
    let trace = crate::env_var!("SLOTWATCH_SLOTS").map(|x| x.split(',').filter_map(|t| t.trim().parse().ok()).collect()).unwrap_or_default();
    eprintln!("SLOTWATCH mode {mode} window {win:?} traced slots {trace:?}");
    State { mode_alloc: mode == "alloc" || mode == "both", mode_free: mode == "free" || mode == "both", win, trace, ..Default::default() }
}

impl State {
    fn in_win(&self, st: i64) -> bool { st >= self.win.0 && st <= self.win.1 }
    fn slot_of(&self, a: u32) -> Option<(u32, u32)> {
        if self.base != 0 && a >= self.base && a < self.base + self.count * SLOT { Some(((a - self.base) / SLOT, (a - self.base) % SLOT)) } else { None }
    }
    /// the pending read was not a copy: a use of marked words (logged once per function, slot offset, live, origin)
    fn resolve_use(&mut self) {
        let Some((a, n, mask, f, st)) = self.pending.take() else { return };
        self.reads += 1;
        let (i, o) = self.slot_of(a).unwrap_or((u32::MAX, a));
        let live = self.live.get(i as usize).copied().unwrap_or(true);
        let origin = (0..n).filter(|j| mask & (1 << j) != 0).filter_map(|j| self.marked.get(&(a + j)).map(|m| m.origin)).next().unwrap_or(0);
        let e = self.seen.entry((f, o, live, origin)).or_insert((0, st));
        e.0 += 1;
        if e.0 == 1 { eprintln!("SLOTUSE step {st} slot {i} off {o:#x} len {n} at {a:#x} live {live} origin {origin} in {f:#x} stack {:x?} (first use by this function here; slot u32::MAX = a copy outside the table, off = its address)", stack()); }
    }
    /// drop the mark of byte b (if any), counted as `reason` by function f
    fn clear(&mut self, b: u32, reason: u8, f: u32) {
        let Some(m) = self.marked.remove(&b) else { return };
        let st = step();
        if !self.in_win(st) { return; }
        let e = self.cleared.entry((reason, f)).or_insert((0, st)); e.0 += 1;
        let o = self.slot_of(b).map(|x| x.1).unwrap_or(u32::MAX);
        *self.cleared_off.entry((reason, f, m.origin, o & !3)).or_insert(0) += 1;
    }
    fn mark_slot(&mut self, i: u32, origin: u8) {
        let sb = self.base + i * SLOT; let at = step();
        for (o, l) in WORDS { for k in 0..l { self.marked.insert(sb + o + k, Mark { origin, at, val: None }); } }
    }
    fn traced(&self, a: u32) -> Option<(u32, u32)> {
        let (i, o) = self.slot_of(a)?;
        if self.trace.contains(&i) && (residue_off(o) || o / 4 == 1) { Some((i, o)) } else { None }
    }
}

/// Once per step (stephash_port::on_entry): the table's base and count and every slot's live bit, read from memory;
/// marked bytes changed since the last scan without a hooked write are cleared as host writes.
/// A new base or count (the table reallocated at a level load) drops the marks: the table's slots start over.
pub fn scan(mem: &crate::mem::Mem) {
    if !enabled() { return; }
    // memory first: these reads go through the read hook (read() borrows the state)
    let (base, count) = (mem.u32(TABLE), mem.u16(COUNT) as u32);
    let live: Vec<bool> = (0..count).map(|i| base != 0 && mem.u8(base + i * SLOT + 4) & 1 == 0).collect();
    let addrs: Vec<u32> = ST.with(|s| s.borrow().as_ref().map(|s| s.marked.keys().copied().collect()).unwrap_or_default());
    SKIP.with(|k| k.set(true));
    let vals: Vec<(u32, u8)> = addrs.iter().map(|&a| (a, mem.u8(a))).collect();
    SKIP.with(|k| k.set(false));
    ST.with(|s| {
        let mut g = s.borrow_mut();
        let s = g.get_or_insert_with(new_state);
        s.resolve_use();
        if (s.base, s.count) != (base, count) {
            eprintln!("SLOTWATCH step {} table {base:#x} count {count} (was {:#x} {}): marks dropped ({} bytes)", step(), s.base, s.count, s.marked.len());
            let all: Vec<u32> = s.marked.keys().copied().collect();
            for b in all { s.clear(b, 1, 0); }
            s.base = base; s.count = count;
        } else {
            for (a, v) in vals {
                let Some(m) = s.marked.get_mut(&a) else { continue };
                match m.val { None => m.val = Some(v), Some(x) if x != v => { s.clear(a, 2, 0); } _ => {} }
            }
        }
        s.live = live;
        let st = step();
        if st % 3000 == 0 {
            let (mut in_live, mut in_free) = (0u64, 0u64);
            for &a in s.marked.keys() { match s.slot_of(a) { Some((i, _)) if s.live.get(i as usize) == Some(&true) => in_live += 1, Some(_) => in_free += 1, None => {} } }
            let outside = s.marked.len() as u64 - in_live - in_free;
            eprintln!("SLOTWATCH step {st} allocations {} frees {} marked bytes {} (live slots {in_live}, free slots {in_free}, copies outside {outside}) uses {}", s.allocs, s.frees, s.marked.len(), s.reads);
            let mut by_fn: BTreeMap<u32, (u64, i64)> = Default::default();
            for (&(f, _, _, _), &(c, st)) in &s.seen { let e = by_fn.entry(f).or_insert((0, st)); e.0 += c; e.1 = e.1.min(st); }
            for (f, (c, st)) in by_fn { eprintln!("SLOTWATCH   reader {f:#x}: {c} reads, first at step {st}"); }
            for (f, c) in &s.copies { eprintln!("SLOTWATCH   copier {f:#x}: {c} copies"); }
            for (&(r, f), &(c, st)) in &s.cleared { eprintln!("SLOTWATCH   cleared (window) {} {f:#x}: {c} bytes, first at step {st}", ["write", "realloc", "host"][r as usize]); }
            for (&(r, f, o, off), &c) in &s.cleared_off { eprintln!("SLOTWATCH     cleared (window) {} {f:#x} origin {o} off {off:#x}: {c} bytes", ["write", "realloc", "host"][r as usize]); }
            eprintln!("SLOTWATCH   frees of marked slots (window): {} frees, {} marked bytes kept", s.free_marked.0, s.free_marked.1);
            for (&(f, o, l), &(c, st)) in &s.trace_reads { eprintln!("SLOTWATCH   traced read {f:#x} off {o:#x} live {l}: {c} reads, first at step {st}"); }
        }
    });
}

/// A write of `n` bytes (1, 2 or 4) with value `v` at `a`: clears the marks it covers; a write of a slot's byte +4 that
/// makes a free slot live (or a live slot free) marks that slot's words, per SLOTWATCH_MARK.
pub fn write(a: u32, n: u32, v: i64) {
    ST.with(|s| {
        let mut g = s.borrow_mut();
        let Some(s) = g.as_mut() else { return };
        let f = crate::gen::where_now().0;
        if let Some((i, o)) = s.traced(a) {
            eprintln!("SLOTTRACE step {} slot {i} off {o:#x} write len {n} value {v:#x} in {f:#x} stack {:x?}", step(), stack());
        }
        match s.pending {
            Some((pa, pn, mask, pf, _)) if pn == n => {
                // a copy: the destination carries the marks now
                s.pending = None;
                *s.copies.entry(pf).or_insert(0) += 1;
                for j in 0..n {
                    let src = s.marked.get(&(pa + j)).copied();
                    match src { Some(m) if mask & (1 << j) != 0 => { s.clear(a + j, 0, f); s.marked.insert(a + j, Mark { val: None, ..m }); } _ => s.clear(a + j, 0, f) }
                }
            }
            Some(_) => { s.resolve_use(); for j in 0..n { s.clear(a + j, 0, f); } }
            None => for j in 0..n { s.clear(a + j, 0, f); },
        }
        if s.base == 0 || s.count == 0 { return; }
        let end = s.base + s.count * SLOT;
        for j in 0..n {
            let b = a + j;
            if b < s.base || b >= end || (b - s.base) % SLOT != 4 { continue; }
            let i = (b - s.base) / SLOT;
            let live = (v >> (8 * j)) & 1 == 0;
            let was = s.live[i as usize];
            if live && !was {
                s.allocs += 1;
                if s.mode_alloc { s.mark_slot(i, ORIGIN_ALLOC); }
            }
            if !live && was {
                s.frees += 1;
                let sb = s.base + i * SLOT;
                let held = WORDS.iter().flat_map(|&(o, l)| (0..l).map(move |k| sb + o + k)).filter(|x| s.marked.contains_key(x)).count() as u64;
                if held > 0 && s.in_win(step()) { s.free_marked.0 += 1; s.free_marked.1 += held; }
                if s.mode_free { s.mark_slot(i, ORIGIN_FREE); }
            }
            if s.trace.contains(&i) && live != was { eprintln!("SLOTTRACE step {} slot {i} {} in {f:#x} stack {:x?}", step(), if live { "ALLOC" } else { "FREE" }, stack()); }
            s.live[i as usize] = live;
        }
    });
}

/// A read of `n` bytes at `a` that touches marked bytes: a copy if the next access is a write of the same length, else a
/// use (logged as SLOTUSE once per function, slot offset, live state and mark origin).
pub fn read(a: u32, n: u32) {
    if SKIP.with(|k| k.get()) { return; }
    ST.with(|s| {
        let mut g = s.borrow_mut();
        let Some(s) = g.as_mut() else { return };
        s.resolve_use();   // a read after a marked read: that one was not a copy
        if !s.trace.is_empty() {
            if let Some((i, o)) = s.traced(a) {
                if o / 4 != 1 {
                    let live = s.live.get(i as usize).copied().unwrap_or(true);
                    let e = s.trace_reads.entry((crate::gen::where_now().0, o, live)).or_insert((0, step())); e.0 += 1;
                }
            }
        }
        if s.marked.is_empty() { return; }
        let mask = (0..n).filter(|j| s.marked.contains_key(&(a + j))).fold(0u32, |m, j| m | 1 << j);
        if mask != 0 { s.pending = Some((a, n, mask, crate::gen::where_now().0, step())); }
    });
}
