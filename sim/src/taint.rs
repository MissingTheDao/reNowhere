//! Port-side taint check (parity runner, finding-13 class). Hand-written 2026-12-07 (the local model was away).
//!
//! The original copies uninitialised stack bytes into game memory where the port writes zeros. This module tracks,
//! per byte, where such stale data came from, and reports every read of it that is not a plain copy (a use):
//! - `UNINIT`: frame bytes not written since the frame's entry, with their frame (function, frame base);
//! - `STALE_ORIGIN`: bytes holding stale data, with an origin id (`Origin`): a c2rs stale store (one gen/stale.rs row:
//!   the listed line holds one store, checked at run time and by a test) or a frame byte (function, frame offset) that
//!   was read while uninitialised and copied; copies inherit the origin byte by byte;
//! - `TAINT`: the reader check's set (stale-store bytes and their copies, plus whatever a harness seeds);
//! - `TAINTREADS` / `TAINTMASK`: the reads that touched tainted bytes (in strict mode, TAINTCHECK: also stale bytes).
//!
//! Copy rule (DM 2026-12-07, with value equality): the reads since the last write form a run; each write directly
//! after that run is matched against it in order: the earliest read at or after the cursor whose bytes at some offset
//! (at or after the cursor's offset within the cursor's read) equal the written bytes. A match is a copy: the written
//! bytes inherit the read bytes' origin and taint, the cursor moves past them, and the matched read's taint record is
//! withdrawn (a narrower write is a partial copy: the rest of that read was dropped, not used). Reads the cursor skips
//! keep their records (an address or a value computed from them is a use). A write that matches nothing ends the run:
//! every later write until the next read is a plain write. So `mem.set_u32(d, mem.u32(s))`, split copies (read u32,
//! write two u16), f64 copies (read, read, write, write) and byte loops (memmove) propagate per byte. A read of
//! stale bytes followed by a store of a different value, or by no store, stays a use.
//! Limits: the port's stale bytes are zeros, so an operation that keeps zero (`x & m`, `x * k`) is taken for a copy
//! (conservative for the origin: the result still counts as stale), and a branch on a value that is then stored
//! unchanged is not seen as a use (the planned differential fill pass covers both).
//!
//! Bypasses: memory written past the accessors (a region load over a stale byte) fails loudly while armed, and the
//! memory hooks cannot be switched off while armed (`set_hooks`). Harness side runs on copies of the memory suspend the
//! tracking (`suspend`), observers read quietly (`Quiet`).
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::hash::BuildHasherDefault;

/// The u32-keyed tracking maps' hasher (2026-12-10, DM: the per-step cost; SipHash with a random seed was ~26 % of a parity
/// port pass). A fixed multiplicative (Fx-style) hash: deterministic, so the maps' internal layout no longer varies per
/// process. No output depends on map order (the outputs were byte-identical across processes under random seeds), so
/// the outputs stay the same; proven byte-identical on LB02 and L03C before use.
#[derive(Default, Clone, Copy)]
pub struct U32Hasher(u64);
impl std::hash::Hasher for U32Hasher {
    #[inline] fn finish(&self) -> u64 { self.0 }
    #[inline] fn write(&mut self, bytes: &[u8]) { for &b in bytes { self.0 = (self.0.rotate_left(5) ^ b as u64).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95); } }
    #[inline] fn write_u32(&mut self, i: u32) { self.0 = (self.0.rotate_left(5) ^ i as u64).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95); }
}
pub type U32Map<V> = HashMap<u32, V, BuildHasherDefault<U32Hasher>>;
pub type U32Set = HashSet<u32, BuildHasherDefault<U32Hasher>>;
use std::io::Write as _;

/// Where a stale byte's data came from.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Origin {
    /// a c2rs stale store: the row index in gen/stale.rs (one store per listed line)
    Store(u32),
    /// an uninitialised frame byte: (function owning the frame, offset in the frame)
    Frame(u32, u32),
}

/// the stale-store rows: (function, C line, first byte, end byte)
type Row = (u32, u32, u32, u32);

#[derive(Default)]
struct Origins { list: Vec<Origin>, ids: HashMap<Origin, u32> }

/// One read of the current read run.
#[derive(Clone, Copy)]
struct ReadRec { n: u32, bytes: [u8; 4], stale: u8, taint: u8, origins: [u32; 4], idx: Option<usize> }

#[derive(Default)]
struct Window { reads: Vec<ReadRec>, after_write: bool, open: bool, cur: (usize, u32) }

/// TAINTCHECK's outputs (rplay)
struct Check { taint_out: Option<std::io::BufWriter<std::fs::File>>, stale_out: Option<std::io::BufWriter<std::fs::File>>, ranges: Vec<(u32, u32)>, cond: bool, prev: i64 }

thread_local! {
    /// Stale tracking: when Some, frame bytes not written since frame entry -> (function, frame base).
    pub static UNINIT: RefCell<Option<U32Map<(u32, u32)>>> = const { RefCell::new(None) };
    /// Bytes holding stale data -> origin id (`origin_of`); kept across steps until overwritten.
    pub static STALE_ORIGIN: RefCell<U32Map<u32>> = RefCell::new(U32Map::default());
    /// Reader check: when Some, the set of tainted bytes; reads of them go to TAINTREADS.
    pub static TAINT: RefCell<Option<U32Set>> = const { RefCell::new(None) };
    /// (address, read length, (innermost generated function, its traced C line)) of every read that is a use.
    pub static TAINTREADS: RefCell<Vec<(u32, u32, (u32, u32))>> = const { RefCell::new(Vec::new()) };
    /// Per TAINTREADS entry: which bytes of the read were tainted (strict: or stale) at the read (bit j = byte a + j).
    pub static TAINTMASK: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
    /// Per TAINTREADS entry: the origin id of each stale byte of the read at the read (u32::MAX: none), for TAINTOUT's
    /// origin column and the noread check (2026-12-09)
    pub static TAINTORG: RefCell<Vec<[u32; 4]>> = const { RefCell::new(Vec::new()) };
    /// the mask table's noread rows (stephash_port at load): a use of a byte with one of their origins fails the pass
    pub static NOREAD: RefCell<Vec<crate::stepmask::Row>> = const { RefCell::new(Vec::new()) };
    /// strict mode (TAINTCHECK): a read of any stale byte (origin or uninitialised frame byte) is reported too
    pub static STRICT: Cell<bool> = const { Cell::new(false) };
    static QUIET: Cell<u32> = const { Cell::new(0) };
    static WIN: RefCell<Window> = RefCell::new(Window::default());
    static ORIGINS: RefCell<Origins> = RefCell::new(Origins::default());
    static STORES: RefCell<Vec<Row>> = RefCell::new(crate::gen::stale::STALE_STORES.to_vec());
    /// the allow-list of origin keys (TAINTALLOW) and the ids already checked against it
    static ALLOW: RefCell<Option<(HashSet<String>, U32Map<bool>)>> = const { RefCell::new(None) };
    /// the last stale-store match: (row, trace entry count TR_SEQ): a second store on the same line execution fails
    static LAST_SITE: Cell<Option<(usize, usize)>> = const { Cell::new(None) };
    static CHECK: RefCell<Option<Check>> = const { RefCell::new(None) };
    /// STALERANGES=cond: this step's cond-row byte ranges, set by the step hash before step_entry (stephash_port)
    static COND_RANGES: RefCell<Option<Vec<(u32, u32)>>> = const { RefCell::new(None) };
}

pub fn origin_id(o: Origin) -> u32 {
    ORIGINS.with(|x| {
        let mut x = x.borrow_mut();
        if let Some(&i) = x.ids.get(&o) { return i; }
        let i = x.list.len() as u32;
        x.list.push(o); x.ids.insert(o, i);
        i
    })
}
pub fn origin_of(id: u32) -> Origin { ORIGINS.with(|x| x.borrow().list[id as usize]) }
/// The origin's text key (allow-list and port.stale.txt): `s:<fn hex>:<C line>` or `f:<fn hex>+<frame offset hex>`.
pub fn origin_key(id: u32) -> String {
    match origin_of(id) {
        Origin::Store(k) => { let r = STORES.with(|s| s.borrow()[k as usize]); format!("s:{:x}:{}", r.0, r.1) }
        Origin::Frame(f, o) => format!("f:{f:x}+{o:x}"),
    }
}

/// tracking armed: the uninitialised-frame set or the reader check
#[inline]
/// a crate::taint::Quiet section is open (observer reads; stampwatch skips them too)
pub fn quiet() -> bool { QUIET.with(|q| q.get()) != 0 }
pub fn armed() -> bool { UNINIT.with(|u| u.borrow().is_some()) || TAINT.with(|t| t.borrow().is_some()) }

/// Observer reads and the frame fill: the tracking ignores accesses while one is alive.
pub struct Quiet(());
impl Quiet {
    #[inline] pub fn new() -> Quiet { QUIET.with(|q| q.set(q.get() + 1)); Quiet(()) }
}
impl Default for Quiet { fn default() -> Self { Quiet::new() } }
impl Drop for Quiet { #[inline] fn drop(&mut self) { QUIET.with(|q| q.set(q.get() - 1)); } }

/// The tracking state, taken out for a harness side run on a copy of the memory (perf/harness.rs) and put back on drop:
/// the state is keyed by address, so writes to the copy would change the real run's state.
pub struct Suspended {
    uninit: Option<U32Map<(u32, u32)>>, origin: U32Map<u32>, taint: Option<U32Set>,
    reads: Vec<(u32, u32, (u32, u32))>, masks: Vec<u32>, orgs: Vec<[u32; 4]>, win: Window,
}
pub fn suspend() -> Suspended {
    Suspended {
        uninit: UNINIT.with(|u| u.borrow_mut().take()), origin: STALE_ORIGIN.with(|o| std::mem::take(&mut *o.borrow_mut())),
        taint: TAINT.with(|t| t.borrow_mut().take()), reads: TAINTREADS.with(|r| std::mem::take(&mut *r.borrow_mut())),
        masks: TAINTMASK.with(|m| std::mem::take(&mut *m.borrow_mut())), orgs: TAINTORG.with(|m| std::mem::take(&mut *m.borrow_mut())), win: WIN.with(|w| std::mem::take(&mut *w.borrow_mut())),
    }
}
impl Drop for Suspended {
    fn drop(&mut self) {
        UNINIT.with(|u| *u.borrow_mut() = self.uninit.take());
        STALE_ORIGIN.with(|o| *o.borrow_mut() = std::mem::take(&mut self.origin));
        TAINT.with(|t| *t.borrow_mut() = self.taint.take());
        TAINTREADS.with(|r| *r.borrow_mut() = std::mem::take(&mut self.reads));
        TAINTMASK.with(|m| *m.borrow_mut() = std::mem::take(&mut self.masks));
        TAINTORG.with(|m| *m.borrow_mut() = std::mem::take(&mut self.orgs));
        WIN.with(|w| *w.borrow_mut() = std::mem::take(&mut self.win));
    }
}

/// Switches Mem's access hooks; switching them off while the tracking is armed fails (every write would bypass it).
pub fn set_hooks(on: bool) {
    if !on && armed() { panic!("taint: memory hooks switched off while the taint tracking is armed (writes would bypass it)"); }
    crate::mem::MEM_HOOKS.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// A write past the accessors (a region load of the tracked memory: Mem::add / push_region / set_region_pages) over
/// [base, base + len): fails when a byte whose visible value it changes (`changes`) has an origin, except the bytes
/// of the accessor write that caused it (`exempt`: the demand-zero page a set_* maps).
pub fn region_write(base: u32, len: usize, exempt: std::ops::Range<u32>, changes: impl Fn(u32) -> bool) {
    if !armed() { return; }
    let end = base as u64 + len as u64;
    STALE_ORIGIN.with(|o| for (&ad, &id) in o.borrow().iter() {
        if ad >= base && (ad as u64) < end && !exempt.contains(&ad) && changes(ad) {
            panic!("taint: a write past Mem's accessors (region load {base:#x}+{len:#x}) covers stale byte {ad:#x} (origin {})", origin_key(id));
        }
    });
}

/// TAINTALLOW: the allowed origin keys (one per line, first word; `#` comments). None = no check.
pub fn set_allow(keys: Option<HashSet<String>>) { ALLOW.with(|a| *a.borrow_mut() = keys.map(|k| (k, U32Map::default()))); }
pub fn parse_allow(text: &str) -> HashSet<String> {
    text.lines().filter_map(|l| l.split('#').next()).filter_map(|l| l.split_whitespace().next()).map(str::to_string).collect()
}
fn check_allowed(id: u32, ad: u32) {
    let ok = ALLOW.with(|a| {
        let mut a = a.borrow_mut();
        let Some((keys, seen)) = a.as_mut() else { return true };
        *seen.entry(id).or_insert_with(|| keys.contains(&origin_key(id)))
    });
    if !ok { panic!("taint: unlisted stale store: origin {} at {ad:#x} in {:x?} (not in the TAINTALLOW list)", origin_key(id), crate::gen::where_now()); }
}

/// The stale-store row matching this write (function running = the traced function, its last traced line listed):
/// (row, byte range of the write that holds stale data). Any store width: the row's bytes within the write.
fn stale_site(n: u32) -> Option<(usize, std::ops::Range<u32>)> {
    let f = crate::gen::CALLS.with(|c| c.borrow().last().copied().unwrap_or(0));
    STORES.with(|s| {
        let s = s.borrow();
        if !s.iter().any(|r| r.0 == f) { return None; }
        let last = crate::gen::TRACE.lock().map(|t| t.last().copied()).ok()?;
        let tlen = crate::gen::TR_SEQ.load(std::sync::atomic::Ordering::Relaxed) as usize;
        let (tf, tl) = last?;
        if tf != f { return None; }
        // the trace entry must be this call's own (a function traced on few lines leaves its last line in the trace
        // for its next call's earlier stores)
        if crate::gen::CALL_SEQ.with(|c| c.borrow().last().copied()).is_some_and(|e| tlen as u64 <= e) { return None; }
        let k = s.iter().position(|r| (r.0, r.1) == (tf, tl))?;
        if LAST_SITE.with(|l| l.get()) == Some((k, tlen)) {
            panic!("taint: two stores on the listed stale line {tf:#x}:{tl} (one store per listed line is assumed; key the origin per store)");
        }
        LAST_SITE.with(|l| l.set(Some((k, tlen))));
        let r = s[k];
        Some((k, r.2.min(n)..r.3.min(n)))
    })
}

/// The read hook (Mem's accessors, after the value is known).
pub fn on_read(a: u32, n: u32, v: u64) {
    if QUIET.with(|q| q.get()) != 0 || n > 4 { return; }
    let has_u = UNINIT.with(|u| u.borrow().is_some());
    let has_t = TAINT.with(|t| t.borrow().is_some());
    if !has_u && !has_t { return; }
    let (mut org, mut stale, mut taint) = ([u32::MAX; 4], 0u8, 0u8);
    STALE_ORIGIN.with(|o| { let o = o.borrow(); if o.is_empty() { return; }
        for j in 0..n { if let Some(&id) = o.get(&a.wrapping_add(j)) { org[j as usize] = id; stale |= 1 << j; } } });
    if has_u {
        let fr: [Option<(u32, u32)>; 4] = UNINIT.with(|u| { let u = u.borrow(); let m = u.as_ref().unwrap();
            std::array::from_fn(|j| if (j as u32) < n && stale & (1 << j) == 0 { m.get(&a.wrapping_add(j as u32)).copied() } else { None }) });
        for (j, e) in fr.iter().enumerate() {
            if let Some((f, b)) = *e { org[j] = origin_id(Origin::Frame(f, a.wrapping_add(j as u32).wrapping_sub(b))); stale |= 1 << j; }
        }
    }
    if has_t { TAINT.with(|t| { let t = t.borrow(); let s = t.as_ref().unwrap(); for j in 0..n { if s.contains(&a.wrapping_add(j)) { taint |= 1 << j; } } }); }
    let strict = STRICT.with(|s| s.get());
    let idx = if has_t && (taint != 0 || (strict && stale != 0)) {
        let mask = if strict { taint | stale } else { taint } as u32;
        if let Some(d) = crate::env_var!("TAINTDBG").ok().and_then(|x| u32::from_str_radix(x.trim_start_matches("0x"), 16).ok()) {
            if a <= d && d < a.wrapping_add(n) { eprintln!("TAINTDBG tainted read {d:x} in {:x?}", crate::gen::where_now()); }
        }
        TAINTMASK.with(|m| m.borrow_mut().push(mask));
        TAINTORG.with(|m| m.borrow_mut().push(org));
        TAINTREADS.with(|r| { let mut r = r.borrow_mut(); r.push((a, n, crate::gen::where_now())); Some(r.len() - 1) })
    } else { None };
    let mut bytes = [0u8; 4];
    bytes[..n as usize].copy_from_slice(&v.to_le_bytes()[..n as usize]);
    WIN.with(|w| {
        let mut w = w.borrow_mut();
        if w.after_write || !w.open { w.reads.clear(); w.after_write = false; w.open = true; w.cur = (0, 0); }
        if w.reads.len() >= 16 { w.reads.remove(0); if w.cur.0 > 0 { w.cur.0 -= 1; } else { w.cur.1 = 0; } }
        w.reads.push(ReadRec { n, bytes, stale, taint, origins: org, idx });
    });
}

/// removes TAINTREADS entry `i` (a withdrawn copy) and renumbers the run's later records
fn withdraw(w: &mut Window, ri: usize) {
    let Some(i) = w.reads[ri].idx.take() else { return };
    TAINTREADS.with(|r| { r.borrow_mut().remove(i); });
    TAINTMASK.with(|m| { m.borrow_mut().remove(i); });
    TAINTORG.with(|m| { m.borrow_mut().remove(i); });
    for r in w.reads.iter_mut() { if let Some(k) = r.idx.as_mut() { if *k > i { *k -= 1; } } }
}

fn taint_break() -> bool { static B: std::sync::OnceLock<bool> = std::sync::OnceLock::new(); *B.get_or_init(|| crate::env_var!("TAINTBREAK").is_ok()) }

/// The write hook (Mem's set_* accessors; `v` = the written value, little-endian over `n` bytes).
pub fn on_write(a: u32, n: u32, v: i64) {
    if QUIET.with(|q| q.get()) != 0 { return; }
    let has_u = UNINIT.with(|u| u.borrow().is_some());
    let has_t = TAINT.with(|t| t.borrow().is_some());
    if !has_u && !has_t { return; }
    let vb = (v as u64).to_le_bytes();
    // the copy rule: (matched read, offset of the copied bytes in it)
    let m: Option<(ReadRec, u32)> = WIN.with(|w| {
        let mut w = w.borrow_mut();
        w.after_write = true;
        if !w.open || n > 4 { w.open = false; return None; }
        let (r0, o0) = w.cur;
        for ri in r0..w.reads.len() {
            let r = w.reads[ri];
            if n > r.n { continue; }
            let k0 = if ri == r0 { o0 } else { 0 };
            if let Some(k) = (k0..=r.n - n).find(|&k| r.bytes[k as usize..(k + n) as usize] == vb[..n as usize]) {
                w.cur = if k + n == r.n { (ri + 1, 0) } else { (ri, k + n) };
                withdraw(&mut w, ri);
                return Some((r, k));
            }
        }
        w.open = false;
        None
    });
    let st = stale_site(n);
    let strict = STRICT.with(|s| s.get());
    let store_id = st.as_ref().map(|(k, _)| origin_id(Origin::Store(*k as u32)));
    for j in 0..n {
        let ad = a.wrapping_add(j);
        let in_st = st.as_ref().is_some_and(|(_, r)| r.contains(&j));
        let (o, t) = if in_st { (store_id, true) } else if let Some((r, k)) = m {
            let b = k + j;
            let s = r.stale & (1 << b) != 0;
            (s.then_some(r.origins[b as usize]), r.taint & (1 << b) != 0 && (strict || s))
        } else { (None, false) };
        if has_u { UNINIT.with(|u| { u.borrow_mut().as_mut().unwrap().remove(&ad); }); }
        match o {
            // TAINTBREAK=1 (proof control only, 2026-12-10): drop the origin of every even byte, so the byte-identity proof
            // of a changed build has a run it must fail; never set in a pass that counts
            Some(_) if taint_break() && ad & 1 == 0 => STALE_ORIGIN.with(|x| { x.borrow_mut().remove(&ad); }),
            Some(id) => { check_allowed(id, ad); STALE_ORIGIN.with(|x| { x.borrow_mut().insert(ad, id); }); }
            None => STALE_ORIGIN.with(|x| { let mut x = x.borrow_mut(); if !x.is_empty() { x.remove(&ad); } }),
        }
        if has_t { TAINT.with(|s| { let mut s = s.borrow_mut(); let s = s.as_mut().unwrap(); if t { s.insert(ad); } else { s.remove(&ad); } }); }
    }
    // TAINTDBG=<hex addr>: what this write does to that byte (hand-written debug aid)
    if let Some(d) = crate::env_var!("TAINTDBG").ok().and_then(|x| u32::from_str_radix(x.trim_start_matches("0x"), 16).ok()) {
        if a <= d && d < a.wrapping_add(n) {
            eprintln!("TAINTDBG write {d:x} in {:x?}: stale store {} copy {:?} -> origin {:?} tainted {}", crate::gen::where_now(),
                st.as_ref().is_some_and(|(_, r)| r.contains(&(d - a))), m.map(|(_, k)| k),
                STALE_ORIGIN.with(|x| x.borrow().get(&d).map(|&id| origin_key(id))), TAINT.with(|s| s.borrow().as_ref().is_some_and(|s| s.contains(&d))));
        }
    }
}

/// A new frame [base, base + size) of the innermost generated function (crate::gen::frame_enter, after its quiet zero
/// fill; a hand-written replacement that keeps its locals in Rust calls it for the frame it would have had): the bytes
/// lose their origin and taint and count as uninitialised.
pub fn frame_entered(base: u32, size: u32) {
    if !armed() { return; }
    let f = crate::gen::CALLS.with(|c| c.borrow().last().copied().unwrap_or(0));
    let end = base as u64 + size as u64;
    let inside = |a: &u32| *a >= base && (*a as u64) < end;
    STALE_ORIGIN.with(|o| { let mut o = o.borrow_mut(); if (o.len() as u64) < size as u64 { o.retain(|a, _| !inside(a)); } else { for i in 0..size { o.remove(&base.wrapping_add(i)); } } });
    TAINT.with(|t| if let Some(s) = t.borrow_mut().as_mut() { if (s.len() as u64) < size as u64 { s.retain(|a| !inside(a)); } else { for i in 0..size { s.remove(&base.wrapping_add(i)); } } });
    UNINIT.with(|u| if let Some(m) = u.borrow_mut().as_mut() { for i in 0..size { m.insert(base.wrapping_add(i), (f, base)); } });
}

/// The bytes holding stale data inside `ranges` ([lo, hi) pairs; empty = everywhere), as runs (address, length, origin
/// id of the first byte): one run per origin, a frame origin running on with consecutive frame offsets.
pub fn stale_runs(ranges: &[(u32, u32)]) -> Vec<(u32, u32, u32)> {
    let mut v: Vec<(u32, u32)> = STALE_ORIGIN.with(|o| o.borrow().iter().map(|(&a, &id)| (a, id))
        .filter(|(a, _)| ranges.is_empty() || ranges.iter().any(|&(lo, hi)| lo <= *a && *a < hi)).collect());
    v.sort_unstable();
    let mut runs: Vec<(u32, u32, u32, u32)> = Vec::new();   // (addr, len, first id, last id)
    for (a, id) in v {
        if let Some(r) = runs.last_mut() {
            let next = r.0.wrapping_add(r.1) == a && (r.3 == id || match (origin_of(r.3), origin_of(id)) {
                (Origin::Frame(f0, o0), Origin::Frame(f1, o1)) => f0 == f1 && o0.wrapping_add(1) == o1, _ => false });
            if next { r.1 += 1; r.3 = id; continue; }
        }
        runs.push((a, 1, id, id));
    }
    runs.into_iter().map(|(a, n, id, _)| (a, n, id)).collect()
}

/// TAINTCHECK=1 (rplay, at boot): arms the uninitialised-frame, origin and strict reader tracking. TAINTOUT=<file>: the
/// uses (rows "step addr len fn line mask", hex addr/fn/mask; step = the step that ran, -1 before the first stephash
/// step); STALEOUT=<file>: the stale runs at every step entry (rows "step addr len origin": the state the step's hash
/// record sees); STALERANGES=<hex lo>-<hex hi>[,...]: only those ranges in STALEOUT (`cond`: the mask table's cond
/// rows, the original side's RENOWHERE_STALEFILE); TAINTALLOW=<file>: the allowed
/// origin keys (an unlisted one fails). Exit status unchanged.
pub fn arm_check() {
    UNINIT.with(|u| *u.borrow_mut() = Some(U32Map::default()));
    TAINT.with(|t| *t.borrow_mut() = Some(U32Set::default()));
    STRICT.with(|s| s.set(true));
    crate::mem::MEM_HOOKS.store(true, std::sync::atomic::Ordering::Relaxed);
    if let Ok(p) = crate::env_var!("TAINTALLOW") {
        let text = std::fs::read_to_string(p).unwrap_or_else(|e| panic!("TAINTALLOW {p}: {e}"));
        set_allow(Some(parse_allow(&text)));
    }
    // STALERANGES=cond: only the mask table's cond rows (resolved per step by the step hash)
    let cond = crate::env_var!("STALERANGES") == Ok("cond");
    let ranges = if cond { Vec::new() } else { crate::env_var!("STALERANGES").map(parse_ranges).unwrap_or_default() };
    let open = |p: Result<&str, ()>| p.ok().map(|p| std::io::BufWriter::new(std::fs::File::create(p).unwrap_or_else(|e| panic!("{p}: {e}"))));
    let (taint_out, stale_out) = (open(crate::env_var!("TAINTOUT")), open(crate::env_var!("STALEOUT")));
    CHECK.with(|c| *c.borrow_mut() = Some(Check { taint_out, stale_out, ranges, cond, prev: -1 }));
    eprintln!("[taintcheck] armed: uninitialised frames, stale origins, strict reader check");
}
/// "<hex lo>-<hex hi>,..." -> [lo, hi) pairs
pub fn parse_ranges(s: &str) -> Vec<(u32, u32)> {
    s.split(',').filter_map(|r| { let (a, b) = r.trim().split_once('-')?;
        Some((u32::from_str_radix(a.trim_start_matches("0x"), 16).ok()?, u32::from_str_radix(b.trim_start_matches("0x"), 16).ok()?)) }).collect()
}
fn drain_reads(c: &mut Check, step: i64) {
    WIN.with(|w| *w.borrow_mut() = Window::default());   // a copy does not span a step entry: the open run's reads are uses
    let reads = TAINTREADS.with(|r| std::mem::take(&mut *r.borrow_mut()));
    let masks = TAINTMASK.with(|m| std::mem::take(&mut *m.borrow_mut()));
    let orgs = TAINTORG.with(|m| std::mem::take(&mut *m.borrow_mut()));
    // the origin keys of each use's stale bytes ("-": none), unique, comma-joined: TAINTOUT's 7th column (2026-12-09)
    let keys = |og: &[u32; 4]| { let mut k: Vec<String> = og.iter().filter(|&&id| id != u32::MAX).map(|&id| origin_key(id)).collect(); k.dedup(); k };
    for (((a, n, (f, l)), mk), og) in reads.iter().zip(masks.iter()).zip(orgs.iter()) {
        let k = keys(og);
        if let Some(o) = c.taint_out.as_mut() { let _ = writeln!(o, "{step} {a:x} {n} {f:x} {l} {mk:x} {}", if k.is_empty() { "-".to_string() } else { k.join(",") }); }
        // the standing reader check (DM 2026-12-09): a use of a noread row's origin fails the pass loudly
        if let Some(row) = k.iter().find_map(|key| NOREAD.with(|r| crate::stepmask::noread_row(&r.borrow(), key)).map(|row| (key.clone(), row))) {
            if let Some(o) = c.taint_out.as_mut() { let _ = o.flush(); }
            panic!("taintcheck: noread origin {} (mask row {}) used at step {step}: read {a:#x} len {n} by {f:#x}:{l}", row.0, row.1);
        }
    }
}
/// The step entry (crate::mem::dump_at at 0x4065e0, after the step hash): the previous step's uses and the stale runs now.
pub fn step_entry() {
    CHECK.with(|c| {
        let mut c = c.borrow_mut();
        let Some(c) = c.as_mut() else { return };
        if !crate::mem::MEM_HOOKS.load(std::sync::atomic::Ordering::Relaxed) { panic!("taint: memory hooks are off while TAINTCHECK is armed"); }
        let cur = crate::stephash_port::CURRENT.load(std::sync::atomic::Ordering::Relaxed);
        let step = if cur == u32::MAX { -1 } else { cur as i64 };
        let prev = c.prev;
        drain_reads(c, prev);
        let cond_ranges = COND_RANGES.with(|r| r.borrow_mut().take());
        if c.stale_out.is_some() && (!c.cond || cond_ranges.as_ref().is_some_and(|r| !r.is_empty())) {
            let runs = stale_runs(if c.cond { cond_ranges.as_deref().unwrap() } else { &c.ranges });
            let o = c.stale_out.as_mut().unwrap();
            for (a, n, id) in runs { let _ = writeln!(o, "{step} {a:x} {n} {}", origin_key(id)); }
        }
        c.prev = step;
    });
}
/// the mask table's noread rows (stephash_port, at the table load)
pub fn set_noread(rows: &[crate::stepmask::Row]) { NOREAD.with(|r| *r.borrow_mut() = rows.iter().filter(|x| x.noread).cloned().collect()); }
/// TAINTCHECK is armed (rplay): the step hash's cond rows have their stale source.
pub fn check_armed() -> bool { CHECK.with(|c| c.borrow().is_some()) }
/// the origin key of the stale data a byte holds now (None: not stale): the step hash's cond-row mask, port side
pub fn stale_key(a: u32) -> Option<String> { STALE_ORIGIN.with(|o| o.borrow().get(&a).copied()).map(origin_key) }
/// this step's cond-row ranges for STALERANGES=cond (the step hash, before step_entry)
pub fn set_cond_ranges(r: Vec<(u32, u32)>) { COND_RANGES.with(|c| *c.borrow_mut() = Some(r)); }
/// The end of the run: the last step's uses, the files flushed (rplay).
pub fn finish() {
    CHECK.with(|c| if let Some(mut c) = c.borrow_mut().take() {
        let prev = c.prev;
        drain_reads(&mut c, prev);
        if let Some(o) = c.taint_out.as_mut() { let _ = o.flush(); }
        if let Some(o) = c.stale_out.as_mut() { let _ = o.flush(); }
    });
}

#[cfg(test)]
pub(crate) fn set_stores_for_test(rows: Vec<Row>) { STORES.with(|s| *s.borrow_mut() = rows); }

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::mem::Mem;

    /// a fresh armed state (strict, as TAINTCHECK) on this test thread, and a memory with one region
    /// gen::TRACE / TR_SEQ are process-wide: tests that trace lines must not run in parallel. setup() takes this lock and
    /// keeps the guard in a thread-local until the test's thread ends (the harness runs each test on its own thread), so
    /// the tests serialise under any --test-threads (DM 2026-12-10: safe under parallel threads, not only by a note)
    static SERIAL_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    thread_local! { static SERIAL: RefCell<Option<std::sync::MutexGuard<'static, ()>>> = const { RefCell::new(None) }; }
    pub(crate) fn serial() { SERIAL.with(|s| if s.borrow().is_none() { let g = SERIAL_LOCK.lock().unwrap_or_else(|e| e.into_inner()); *s.borrow_mut() = Some(g); }); }
    fn setup() -> Mem {
        serial();
        UNINIT.with(|u| *u.borrow_mut() = Some(U32Map::default()));
        TAINT.with(|t| *t.borrow_mut() = Some(U32Set::default()));
        STRICT.with(|s| s.set(true));
        STALE_ORIGIN.with(|o| o.borrow_mut().clear());
        TAINTREADS.with(|r| r.borrow_mut().clear()); TAINTMASK.with(|m| m.borrow_mut().clear()); TAINTORG.with(|m| m.borrow_mut().clear()); NOREAD.with(|r| r.borrow_mut().clear());
        WIN.with(|w| *w.borrow_mut() = Window::default());
        set_allow(None);
        let mut m = Mem::default();
        m.add(0x1000, vec![0; 0x100]);
        m.add(0x2000, vec![0; 0x100]);
        m.set_tracked(true);
        m
    }
    fn frame(f: u32, base: u32, size: u32) -> crate::gen::Enter {
        let e = crate::gen::Enter::new(f);
        frame_entered(base, size);
        e
    }
    fn org(a: u32) -> Option<Origin> { STALE_ORIGIN.with(|o| o.borrow().get(&a).map(|&id| origin_of(id))) }
    fn reads() -> usize { TAINTREADS.with(|r| r.borrow().len()) }

    #[test]
    fn copy_with_the_same_value_inherits_the_origin() {
        let mut m = setup();
        let _e = frame(0x400100, 0x1000, 0x10);
        let v = m.u32(0x1004);   // uninitialised: a use until the copy
        assert_eq!(reads(), 1);
        m.set_u32(0x2000, v);
        assert_eq!(reads(), 0, "a copy withdraws the read");
        for j in 0..4 { assert_eq!(org(0x2000 + j), Some(Origin::Frame(0x400100, 4 + j))); }
        // the copy of the copy keeps the frame origin
        let w = m.u32(0x2000);
        m.set_u32(0x2010, w);
        assert_eq!(org(0x2013), Some(Origin::Frame(0x400100, 7)));
        assert_eq!(reads(), 0);
        // a later write of another value removes it
        m.set_u32(0x2010, 5);
        assert_eq!(org(0x2010), None);
    }

    #[test]
    fn store_of_a_different_value_is_a_use() {
        let mut m = setup();
        let _e = frame(0x400100, 0x1000, 0x10);
        let v = m.u32(0x1000);
        m.set_u32(0x2000, v.wrapping_add(1));
        assert_eq!(reads(), 1, "the read stays a use");
        assert_eq!(org(0x2000), None);
        let r = TAINTREADS.with(|r| r.borrow()[0]);
        assert_eq!((r.0, r.1, r.2.0), (0x1000, 4, 0x400100));
        // no store at all: a use too
        let _ = m.u16(0x1008);
        assert_eq!(reads(), 2);
        // a store wider than the read is not a copy
        let h = m.u16(0x100a);
        m.set_u32(0x2020, h as u32);
        assert_eq!(reads(), 3);
        // a read at a computed address (skipped by the cursor) stays a use; the value read after it is copied
        let p = m.u32(0x1000);   // stale, 0: used as an address
        let x = m.u8(0x2000 + p);
        m.set_u8(0x2040, x.wrapping_add(7));
        assert_eq!(reads(), 4, "the address read is a use, the clean read is not reported");
    }

    #[test]
    fn partial_and_split_copies_per_byte() {
        let mut m = setup();
        let _e = frame(0x400200, 0x1000, 0x10);
        m.set_u8(0x1001, 0x11);   // byte 1 initialised; 0, 2, 3 stay uninitialised
        // split: one u32 read, two u16 writes (low half, high half)
        let v = m.u32(0x1000);
        m.set_u16(0x2000, v as u16);
        m.set_u16(0x2002, (v >> 16) as u16);
        assert_eq!(reads(), 0);
        assert_eq!(org(0x2000), Some(Origin::Frame(0x400200, 0)));
        assert_eq!(org(0x2001), None, "an initialised byte copies as clean");
        assert_eq!(org(0x2002), Some(Origin::Frame(0x400200, 2)));
        assert_eq!(org(0x2003), Some(Origin::Frame(0x400200, 3)));
        // partial: only the high half of a u32 kept (truncation drops the rest: not a use)
        m.set_u8(0x1006, 0x22);
        let w = m.u32(0x1004);
        m.set_u16(0x2010, (w >> 16) as u16);
        assert_eq!(reads(), 0);
        assert_eq!(org(0x2010), None);
        assert_eq!(org(0x2011), Some(Origin::Frame(0x400200, 7)));
        // f64-style copy: read, read, write, write
        let (lo, hi) = (m.u32(0x1008), m.u32(0x100c));
        m.set_u32(0x2020, lo); m.set_u32(0x2024, hi);
        assert_eq!(reads(), 0);
        assert_eq!(org(0x2027), Some(Origin::Frame(0x400200, 0xf)));
        // the block copy helper (memmove, overlapping both ways) keeps every byte's origin
        m.move_bytes(0x2031, 0x2020, 8);   // dst above src: copied backwards
        assert_eq!(org(0x2031 + 7), Some(Origin::Frame(0x400200, 0xf)));
        m.move_bytes(0x2030, 0x2031, 8);   // dst below src: forwards
        assert_eq!(org(0x2030 + 7), Some(Origin::Frame(0x400200, 0xf)));
        assert_eq!(org(0x2030), Some(Origin::Frame(0x400200, 8)));
        assert_eq!(reads(), 0, "memmove is a copy");
    }

    #[test]
    fn stale_store_origin_is_keyed_per_store_row() {
        let mut m = setup();
        set_stores_for_test(vec![(0x400300, 17, 2, 4), (0x400300, 21, 0, 4)]);
        let _e = crate::gen::Enter::new(0x400300);
        crate::gen::tr(0x400300, 17);
        m.set_u32(0x2000, 0x1234);
        assert_eq!(org(0x2001), None);
        assert_eq!(org(0x2002), Some(Origin::Store(0)));
        crate::gen::tr(0x400300, 21);
        m.set_u16(0x2010, 7);   // a 2-byte store of the row: its bytes within the write
        assert_eq!(org(0x2010), Some(Origin::Store(1)));
        assert_eq!(origin_key(STALE_ORIGIN.with(|o| o.borrow()[&0x2010])), "s:400300:21");
        // reading the stale-store bytes and using them is reported (they are tainted)
        crate::gen::tr(0x400300, 30);   // an unlisted line
        let x = m.u32(0x2000);
        m.set_u32(0x2040, x ^ 1);
        assert_eq!(reads(), 1);
        assert_eq!(org(0x2042), None);
        // the next call's stores before its own trace entry are not the listed store (the trace still ends on line 21)
        {
            let _again = crate::gen::Enter::new(0x400300);
            m.set_u16(0x2030, 7);
            assert_eq!(org(0x2030), None, "an older call's trace entry does not mark this call's store");
        }
        // a second store on the same line execution fails
        crate::gen::tr(0x400300, 17);
        m.set_u32(0x2020, 1);
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| m.set_u32(0x2024, 1)));
        assert!(r.is_err(), "two stores on one listed line must fail");
        set_stores_for_test(crate::gen::stale::STALE_STORES.to_vec());
    }

    /// every gen/stale.rs row's line holds exactly one store in the generated function (the per-store key)
    #[test]
    fn one_store_per_listed_line() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/gen/fns");
        for &(f, l, _, _) in crate::gen::stale::STALE_STORES {
            let Ok(src) = std::fs::read_to_string(dir.join(format!("f_{f:08x}.rs"))) else { continue };   // a tree without generated code
            let mark = format!("crate::gen::tr({f:#010x}, {l});");
            let i = src.find(&mark).unwrap_or_else(|| panic!("{f:#x}:{l} not traced"));
            let rest = &src[i + mark.len()..];
            let body = &rest[..rest.find("crate::gen::tr(").unwrap_or(rest.len())];
            assert_eq!(body.matches("mem.set_").count(), 1, "{f:#x}:{l}: one store per listed line");
        }
    }

    #[test]
    fn unlisted_origin_fails() {
        let mut m = setup();
        set_allow(Some(parse_allow("f:400400+0   # allowed\n")));
        let _e = frame(0x400400, 0x1000, 0x10);
        let v = m.u8(0x1000);
        m.set_u8(0x2000, v);   // listed
        assert_eq!(org(0x2000), Some(Origin::Frame(0x400400, 0)));
        let w = m.u8(0x1001);
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| m.set_u8(0x2001, w)));
        let msg = r.expect_err("unlisted origin must fail");
        assert!(msg.downcast_ref::<String>().is_some_and(|s| s.contains("unlisted stale store") && s.contains("f:400400+1")));
        set_allow(None);
    }

    #[test]
    fn bypass_write_over_a_stale_byte_fails() {
        let mut m = setup();
        let _e = frame(0x400500, 0x1000, 0x10);
        let v = m.u32(0x1000);
        m.set_u32(0x2000, v);
        // a region load next to the stale bytes is fine, and so is one hidden behind the region holding them
        m.add(0x3000, vec![1; 0x10]);
        m.add(0x2000, vec![1; 0x10]);
        // replacing the bytes of the region holding them fails
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| m.set_region_pages(1, crate::pages::Pages::zeroed(0x100))));
        assert!(r.is_err(), "a region write over a stale byte must fail");
        // a stale byte at an unmapped address (a dropped write) made visible by a load fails too
        let w = m.u32(0x1000);
        m.set_u32(0x5000, w);
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| m.add(0x5000, vec![0; 4]))).is_err());
        // a copy of the memory (a harness state) is not the tracked memory
        let mut c = Mem::default();
        c.add(0x2000, vec![0; 0x10]);
        // the hooks cannot be switched off while armed
        assert!(std::panic::catch_unwind(|| set_hooks(false)).is_err());
        assert!(crate::mem::MEM_HOOKS.load(std::sync::atomic::Ordering::Relaxed));
    }

    #[test]
    fn suspend_keeps_side_runs_out() {
        let mut m = setup();
        let _e = frame(0x400600, 0x1000, 0x10);
        let v = m.u32(0x1000);
        m.set_u32(0x2000, v);
        {
            let _s = suspend();
            let mut side = m.clone();
            side.set_u32(0x2000, 9);   // a copy of the memory: must not clear the real origin
            assert!(!armed());
        }
        assert_eq!(org(0x2000), Some(Origin::Frame(0x400600, 0)));
        assert!(armed());
    }

    #[test]
    fn runs_and_quiet_reads() {
        let mut m = setup();
        let _e = frame(0x400700, 0x1000, 0x10);
        let v = m.u32(0x1004);
        m.set_u32(0x2008, v);
        let runs = stale_runs(&[(0x2000, 0x2100)]);
        assert_eq!(runs.len(), 1);
        assert_eq!((runs[0].0, runs[0].1, origin_key(runs[0].2)), (0x2008, 4, "f:400700+4".to_string()));
        assert!(stale_runs(&[(0x3000, 0x3100)]).is_empty());
        { let _q = Quiet::new(); let _ = m.u32(0x2008); }
        assert_eq!(reads(), 0, "an observer read is not a use");
    }

    // ---- mutation tests of the cond mask rows (DM 2026-12-07): the taint state as the port's stale source ----
    /// the provisional rows as the table lists them (ctx block at 0x2000 in these tests)
    const TABLE: &str = "ctx\t0x5a\t0x2\ts\tcond origins=f:4088b0+12\nctx\t0x2c\t0x4\ts\tcond origins=s:408260:28\nctx\t0x4a\t0x2\ts\tcond origins=\n";
    fn ctx(a: u32) -> u32 { if a == 0x4efac0 { 0x2000 } else { 0 } }
    fn masked(rows: &[crate::stepmask::Row]) -> Vec<u32> {
        let m = crate::stepmask::region_mask(rows, 13, 0x2000, 0x100, &ctx, &|_| 0, &crate::stepmask::Ctx { stale: Some(&stale_key), ..Default::default() });
        m.iter().enumerate().filter(|(_, x)| **x).map(|(j, _)| 0x2000 + j as u32).collect()
    }
    /// 0x4088b0's frame at 0x1000 copying its byte pair +0x12 to ctx+0x5a (the f:4088b0+12 origin)
    fn frame_copy_to_5a(m: &mut Mem) {
        let _e = frame(0x4088b0, 0x1000, 0x20);
        let v = m.u16(0x1012);
        m.set_u16(0x205a, v);
    }

    #[test]
    fn mutation_right_origin_on_the_right_row_masks_exactly_those_bytes() {
        let mut m = setup();
        set_stores_for_test(vec![(0x408260, 28, 0, 4)]);
        let rows = crate::stepmask::parse(TABLE).unwrap();
        assert!(masked(&rows).is_empty(), "nothing stale: every cond byte compared");
        frame_copy_to_5a(&mut m);
        assert_eq!(masked(&rows), vec![0x205a, 0x205b]);
        { let _e = crate::gen::Enter::new(0x408260); crate::gen::tr(0x408260, 28); m.set_u32(0x202c, 0); }
        assert_eq!(masked(&rows), vec![0x202c, 0x202d, 0x202e, 0x202f, 0x205a, 0x205b]);
        assert_eq!(crate::stepmask::cond_masked(&rows, &ctx, &|_| 0, &stale_key).len(), 6);
        // a real write ends the stale state: compared again
        m.set_u16(0x205a, 3);
        assert_eq!(masked(&rows), vec![0x202c, 0x202d, 0x202e, 0x202f]);
        set_stores_for_test(crate::gen::stale::STALE_STORES.to_vec());
    }

    #[test]
    fn mutation_allowed_origin_on_the_wrong_row_fails() {
        let mut m = setup();
        set_stores_for_test(vec![(0x408260, 28, 0, 4)]);
        let rows = crate::stepmask::parse(TABLE).unwrap();
        // 0x408260's stale store lands on ctx+0x58..0x5c: s:408260:28 is allowed on ctx+0x2c, not on ctx+0x5a
        { let _e = crate::gen::Enter::new(0x408260); crate::gen::tr(0x408260, 28); m.set_u32(0x2058, 0); }
        let e = std::panic::catch_unwind(|| masked(&rows)).unwrap_err();
        assert!(e.downcast_ref::<String>().is_some_and(|s| s.contains("cond row ctx+0x5a: stale origin s:408260:28 not allowed")), "{:?}", e.downcast_ref::<String>());
        // a frame origin at the wrong offset (+14 where the row allows +12) fails too
        let mut m = setup();
        let _e = frame(0x4088b0, 0x1000, 0x20);
        let v = m.u16(0x1014);
        m.set_u16(0x205a, v);
        assert!(std::panic::catch_unwind(|| masked(&rows)).is_err());
        // and any stale origin on a row without a list (ctx+0x4a)
        let mut m = setup();
        let _e = frame(0x4088b0, 0x1000, 0x20);
        let v = m.u8(0x1012);
        m.set_u8(0x204a, v);
        let e = std::panic::catch_unwind(|| masked(&rows)).unwrap_err();
        assert!(e.downcast_ref::<String>().is_some_and(|s| s.contains("cond row ctx+0x4a: stale origin f:4088b0+12 not allowed")));
        set_stores_for_test(crate::gen::stale::STALE_STORES.to_vec());
    }

    #[test]
    fn mutation_unnamed_stale_store_into_a_provisional_row_fails() {
        let mut m = setup();
        // the allow-list holds the table's origins; an unnamed stale store (a row c2rs would add) writes ctx+0x5a
        set_allow(Some(parse_allow("f:4088b0+12\nf:4088b0+13\ns:408260:28\n")));
        set_stores_for_test(vec![(0x408260, 28, 0, 4), (0x400900, 5, 0, 2)]);
        let _e = crate::gen::Enter::new(0x400900);
        crate::gen::tr(0x400900, 5);
        let e = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| m.set_u16(0x205a, 0))).unwrap_err();
        assert!(e.downcast_ref::<String>().is_some_and(|s| s.contains("unlisted stale store") && s.contains("s:400900:5")));
        set_allow(None);
        set_stores_for_test(crate::gen::stale::STALE_STORES.to_vec());
    }

    #[test]
    fn mutation_bypass_overwrite_of_a_masked_byte_fails() {
        let mut m = setup();
        let rows = crate::stepmask::parse(TABLE).unwrap();
        frame_copy_to_5a(&mut m);
        assert_eq!(masked(&rows), vec![0x205a, 0x205b]);
        // a raw region write over the masked bytes (the ctx block's region replaced) fails instead of staying masked
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| m.set_region_pages(1, crate::pages::Pages::zeroed(0x100))));
        assert!(r.is_err());
        // switching the hooks off while armed (every write would then skip the tracking) fails
        assert!(std::panic::catch_unwind(|| set_hooks(false)).is_err());
        assert!(crate::mem::MEM_HOOKS.load(std::sync::atomic::Ordering::Relaxed));
        // the bytes are still stale and still masked: nothing was silently dropped
        assert_eq!(masked(&rows), vec![0x205a, 0x205b]);
    }
    #[test]
    fn noread_origin_used_fails_the_pass() {
        // the standing reader check (DM 2026-12-09): a use of a byte whose origin a noread row lists panics at the step's
        // drain; a use of another origin is only reported
        let mut m = setup();
        let rows = crate::stepmask::parse("pool\t0x4e\t0x2\ts\tcond origins=f:400700+4 noread\n").unwrap();
        set_noread(&rows);
        let mut c = Check { taint_out: None, stale_out: None, ranges: Vec::new(), cond: false, prev: -1 };
        { let _e = frame(0x400700, 0x1000, 0x10); let _ = m.u16(0x1008); }   // f:400700+8: not listed
        drain_reads(&mut c, 5);
        { let _e = frame(0x400700, 0x1000, 0x10); let _ = m.u16(0x1005); }   // f:400700+5 = byte 1 of the row
        let e = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drain_reads(&mut c, 6))).unwrap_err();
        assert!(e.downcast_ref::<String>().is_some_and(|s| s.contains("noread origin f:400700+5") && s.contains("step 6")), "{:?}", e.downcast_ref::<String>());
        set_noread(&[]);
    }

    // ---- mutation proof of candidate-AB rows 95/96 (pool +0x4e/+0x56, finding 13; DM 2026-12-10) ----
    /// the two rows exactly as candidate-AB.tsv lists them (rows 95/96); MUT_TABLE=<candidate-AB.tsv> checks the file still
    /// holds these lines byte for byte
    const POOL_9596: &str = "pool\t0x4e\t0x2\tfinding 13 class, 0x4081c0 from 0x445a60 at 0x445b53 (static 2026-12-09, 154834 L03D1 slot 214)\tstale stack: 4th short of a 3-short vector; no known reader, static untraced: 0x401000-0x41e8a2, 0x42ff06, 0x43a53c, whole-slot copies PROVISIONAL (decided 2026-12-07) cond origins=s:4081c0:17 noread count\npool\t0x56\t0x2\tfinding 13 class, 0x4081c0 from 0x445a60 at 0x445b61 (static 2026-12-09, 154834 L03D1 slot 214)\tstale stack: 4th short of a 3-short vector; no known reader, static untraced: 0x401000-0x41e8a2, 0x42ff06, 0x43a53c, whole-slot copies PROVISIONAL (decided 2026-12-07) cond origins=s:4081c0:17 noread count\n";
    /// one live pool slot at 0x2000 (pool base 0x4b24a0, count 0x4b28c0): rows 95/96 are 0x204e..0x2050 and 0x2056..0x2058
    fn pool_rd32(a: u32) -> u32 { if a == 0x4b24a0 { 0x2000 } else { 0 } }
    fn pool_rd16(a: u32) -> i16 { if a == 0x4b28c0 { 1 } else { 0 } }
    fn pool_masked(rows: &[crate::stepmask::Row]) -> Vec<u32> {
        let m = crate::stepmask::region_mask(rows, 27, 0x2000, 0x100, &pool_rd32, &pool_rd16, &crate::stepmask::Ctx { stale: Some(&stale_key), ..Default::default() });
        m.iter().enumerate().filter(|(_, x)| **x).map(|(j, _)| 0x2000 + j as u32).collect()
    }
    /// a u32 store at `a` by function `f` at C line `l` (the real stale-store rows: bytes 2..4 of 0x4081c0:17 / 0x408b00:17
    /// are stack garbage, bytes 0..4 of 0x408260:28)
    fn store_as(m: &mut Mem, f: u32, l: u32, a: u32) { let _e = crate::gen::Enter::new(f); crate::gen::tr(f, l); m.set_u32(a, 0x1234_5678); }

    #[test]
    fn mut9596_rows_are_the_table_rows() {
        let rows = crate::stepmask::parse(POOL_9596).unwrap();
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|r| r.cond && r.noread && r.count && r.origins == vec!["s:4081c0:17".to_string()]));
        assert_eq!((rows[0].a, rows[0].len, rows[1].a, rows[1].len), (0x4e, 2, 0x56, 2));
        assert!(crate::gen::stale::STALE_STORES.contains(&(0x4081c0, 17, 2, 4)), "the generated stale-store row the origin names");
        if let Ok(f) = crate::env_var!("MUT_TABLE") {
            let t = std::fs::read_to_string(&f).unwrap();
            // content-based (DM 2026-12-11; was positional rows 95/96, which broke on the row-A split): each pinned row is in the
            // table exactly once, byte for byte, and no other row of the table covers pool +0x4e or +0x56
            let lines: Vec<&str> = t.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#')).collect();
            for want in POOL_9596.lines() {
                assert_eq!(lines.iter().filter(|l| **l == want).count(), 1, "{f}: pinned row not in the table exactly once: {want}");
            }
            let all = crate::stepmask::parse(&(lines.join("\n") + "\n")).unwrap();
            let cover: Vec<u32> = all.iter().filter(|r| r.kind == crate::stepmask::Kind::Pool && [0x4eu32, 0x4f, 0x56, 0x57].iter().any(|&b| r.a <= b && b < r.a + r.len)).map(|r| r.a).collect();
            assert_eq!(cover, vec![0x4e, 0x56], "{f}: pool +0x4e/+0x56 covered by exactly the two pinned rows");
        }
    }
    #[test]
    fn mut9596_listed_origin_masks_exactly_the_rows() {
        // positive control: 0x4081c0's stale store (C line 17) at slot +0x4c and +0x54 leaves bytes +0x4e/+0x4f and
        // +0x56/+0x57 stale; exactly those are masked
        let mut m = setup();
        set_stores_for_test(crate::gen::stale::STALE_STORES.to_vec());
        let rows = crate::stepmask::parse(POOL_9596).unwrap();
        assert!(pool_masked(&rows).is_empty(), "nothing stale: compared");
        store_as(&mut m, 0x4081c0, 17, 0x204c);
        assert_eq!(pool_masked(&rows), vec![0x204e, 0x204f]);
        store_as(&mut m, 0x4081c0, 17, 0x2054);
        assert_eq!(pool_masked(&rows), vec![0x204e, 0x204f, 0x2056, 0x2057]);
        m.set_u16(0x204e, 3);   // a real write: compared again
        assert_eq!(pool_masked(&rows), vec![0x2056, 0x2057]);
    }
    #[test]
    fn mut9596_other_stale_origin_fails() {
        // a stale store from an origin other than s:4081c0:17 into either row fails the pass (no mask, no silent compare)
        let rows = crate::stepmask::parse(POOL_9596).unwrap();
        for (f, l, a, row, key) in [(0x408b00, 17, 0x204c, "pool 0x4e", "s:408b00:17"), (0x408260, 28, 0x2054, "pool 0x56", "s:408260:28"), (0x408260, 28, 0x204c, "pool 0x4e", "s:408260:28")] {
            let mut m = setup();
            set_stores_for_test(crate::gen::stale::STALE_STORES.to_vec());
            store_as(&mut m, f, l, a);
            let e = std::panic::catch_unwind(|| pool_masked(&rows)).unwrap_err();
            let want = format!("cond row {row}: stale origin {key} not allowed");
            assert!(e.downcast_ref::<String>().is_some_and(|s| s.contains(&want)), "{want}: {:?}", e.downcast_ref::<String>());
        }
        // an uninitialised frame byte (f: origin) copied into +0x4e fails too
        let mut m = setup();
        { let _e = frame(0x445a60, 0x1000, 0x20); let v = m.u16(0x1010); m.set_u16(0x204e, v); }
        let e = std::panic::catch_unwind(|| pool_masked(&rows)).unwrap_err();
        assert!(e.downcast_ref::<String>().is_some_and(|s| s.contains("cond row pool 0x4e: stale origin f:445a60+10 not allowed")), "{:?}", e.downcast_ref::<String>());
    }
    #[test]
    fn mut9596_read_of_the_rows_fails_noread() {
        // a synthetic reader: a use of +0x4e (and of +0x56) holding 0x4081c0:17's stale bytes fails the port pass
        for (a, rd) in [(0x204c, 0x204e), (0x2054, 0x2056)] {
            let mut m = setup();
            set_stores_for_test(crate::gen::stale::STALE_STORES.to_vec());
            let rows = crate::stepmask::parse(POOL_9596).unwrap();
            set_noread(&rows);
            let mut c = Check { taint_out: None, stale_out: None, ranges: Vec::new(), cond: false, prev: -1 };
            store_as(&mut m, 0x4081c0, 17, a);
            drain_reads(&mut c, 9);   // stored, not read: passes
            { let _e = crate::gen::Enter::new(0x43a880); crate::gen::tr(0x43a880, 99); let v = m.u16(rd); m.set_u16(0x2080, v ^ 1); }
            let e = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drain_reads(&mut c, 10))).unwrap_err();
            assert!(e.downcast_ref::<String>().is_some_and(|s| s.contains("noread origin s:4081c0:17") && s.contains("step 10")), "{:?}", e.downcast_ref::<String>());
            set_noread(&[]);
        }
    }

    // ---- mutation proof of the five ctx finding-13 cond rows (ctx +0x6/+0x156/+0x176/+0x196/+0x1b6; DM 2026-12-10).
    // Drafted by the local model (Qwen, ask-local.py), reviewed and corrected by hand (addresses, expected values, the
    // table check, a 0x200 ctx block). Serialised by setup()'s lock (gen::TRACE / TR_SEQ are process-wide), safe under parallel
    // test threads. The rows exactly as candidate-AB.tsv lists them; MUT_TABLE=<file> checks each is a
    // whole line of the file.
    const CTX5: &str = "ctx	0x6	0x2	finding 13, 0x4081c0 from 0x43a880 at 0x43c8bb (p3 = ctx; static + stalewatch 2026-12-10)	stale stack: 4th short of 0x4081c0's 3-short vector at ctx+0; LIVE field otherwise: 0x436c20 (all 3 exits) and 0x434cd0 (every feasible exit; the 0x436b54 exit is infeasible: needs [arg4+0x10]=[arg4+0x14]=0, sent to 0x436991 at 0x434e19) write it before the ten 0x445a60 reads; masked only while the last writer is the 0x43c8bb store; SETTLED by static dominance (DM 2026-12-10), execution counts at the ten 0x445a60 read sites not measured cond origins=s:4081c0:17 noread\nctx	0x156	0x2	finding 13, 0x4081c0 from 0x434b00 at 0x434bdf (p3 = ctx+0x150 via 0x440120 -> 0x4384a0 -> 0x434b00, base ctx+0x128)	stale stack: live inside 0x433190 (fresh write at 0x4332fb before the 0x433339 read), stale after 0x434bdf; two writers, one fresh, one stale cond origins=s:4081c0:17 noread\nctx	0x176	0x2	finding 13, 0x4081c0 via 0x433500/0x434230/0x434740 (base ctx+0x128, p3 = base+0x48) and 0x434b00 (base ctx+0x148, p3 = base+0x28)	stale stack: base-relative readers in 0x433190/0x433500/0x434230/0x434740/0x434b00/0x4384a0 all preceded by an in-function write; large sets (0x434cd0 other args, 0x4178a0, 0x438280, 0x43f520, +0x12 copies) unclassified cond origins=s:4081c0:17 noread\nctx	0x196	0x2	finding 13, 0x4081c0 via 0x433500/0x434230 (base ctx+0x148, p3 = base+0x48), 0x433500 (base ctx+0x128, p3 = base+0x68) and 0x44b4f0 (stalewatch-dyn 2026-12-10; static base not traced)	stale stack: base-relative readers all preceded by an in-function write; word reads at +0x196 elsewhere use other bases (actor args 0x440120/0x446d10/0x447280, loaded pointers 0x43a880); large sets unclassified cond origins=s:4081c0:17 noread\nctx	0x1b6	0x2	finding 13, 0x4081c0 via 0x433500 (base ctx+0x148, p3 = base+0x68); copied by 0x434cd0 from 0x4376f0 (copy rule, origin kept; stalewatch-dyn 2026-12-10)	stale stack: 0x433500's [base+0x8c] dword (ctx+0x1b4 for base ctx+0x128) written at 0x433622 before its reads; no other reader in the scanned set; large sets unclassified cond origins=s:4081c0:17 noread\n";
    const CTX5_OFFS: [u32; 5] = [0x6, 0x156, 0x176, 0x196, 0x1b6];
    fn ctx5_rd32(a: u32) -> u32 { if a == 0x4efac0 { 0x2000 } else { 0 } }
    /// the armed state of setup() with a 0x200-byte ctx block at 0x2000 and a scratch block at 0x3000
    fn ctx5_setup() -> Mem {
        let _ = setup();
        set_stores_for_test(crate::gen::stale::STALE_STORES.to_vec());
        let mut m = Mem::default();
        m.add(0x2000, vec![0; 0x200]);
        m.add(0x3000, vec![0; 0x100]);
        m.set_tracked(true);
        m
    }
    fn ctx5_masked(rows: &[crate::stepmask::Row]) -> Vec<u32> {
        let m = crate::stepmask::region_mask(rows, 13, 0x2000, 0x200, &ctx5_rd32, &|_| 0, &crate::stepmask::Ctx { stale: Some(&stale_key), ..Default::default() });
        m.iter().enumerate().filter(|(_, x)| **x).map(|(j, _)| 0x2000 + j as u32).collect()
    }

    #[test]
    fn ctx5_rows_are_the_table_rows() {
        let rows = crate::stepmask::parse(CTX5).unwrap();
        assert_eq!(rows.len(), 5);
        assert!(rows.iter().all(|r| r.cond && r.noread && r.origins == vec!["s:4081c0:17".to_string()] && r.len == 2));
        assert_eq!(rows.iter().map(|r| r.a).collect::<Vec<u32>>(), CTX5_OFFS.to_vec());
        assert!(crate::gen::stale::STALE_STORES.contains(&(0x4081c0, 17, 2, 4)), "the generated stale-store row the origin names");
        if let Ok(f) = crate::env_var!("MUT_TABLE") {
            let t = std::fs::read_to_string(&f).unwrap();
            for l in CTX5.lines() { assert!(t.lines().any(|x| x == l), "{f}: row not in the table byte for byte: {l}"); }
        }
    }
    #[test]
    fn ctx5_stale_pair_masked_live_pair_compared() {
        // 0x4081c0's line-17 store at p3+4 leaves p3+6/+7 stale: masked exactly there; a live write compares them again
        let rows = crate::stepmask::parse(CTX5).unwrap();
        for o in CTX5_OFFS {
            let mut m = ctx5_setup();
            assert!(ctx5_masked(&rows).is_empty(), "nothing stale: compared");
            store_as(&mut m, 0x4081c0, 17, 0x2000 + o - 2);
            assert_eq!(ctx5_masked(&rows), vec![0x2000 + o, 0x2001 + o], "row ctx+{o:#x}");
            m.set_u16(0x2000 + o, 7);
            assert!(ctx5_masked(&rows).is_empty(), "row ctx+{o:#x}: a live write is compared");
        }
    }
    #[test]
    fn ctx5_ctx6_live_writer_is_compared() {
        // ctx+6 stale from 0x43c8bb's 0x4081c0 store, then 0x436c20 writes it (a live writer): compared
        let rows = crate::stepmask::parse(CTX5).unwrap();
        let mut m = ctx5_setup();
        store_as(&mut m, 0x4081c0, 17, 0x2004);
        assert_eq!(ctx5_masked(&rows), vec![0x2006, 0x2007]);
        { let _e = crate::gen::Enter::new(0x436c20); crate::gen::tr(0x436c20, 1); m.set_u16(0x2006, 0x10); }
        assert!(ctx5_masked(&rows).is_empty());
    }
    #[test]
    fn ctx5_ctx156_rewrite_by_433190_is_compared() {
        // 0x434b00's 0x4081c0 call (p3 = ctx+0x150) leaves ctx+0x156 stale; 0x433190's call (p3 = ctx+0x154) writes its
        // first dword live over ctx+0x154..0x157 (compared) and its own stale pair lands at ctx+0x15a (no row: not masked)
        let rows = crate::stepmask::parse(CTX5).unwrap();
        let mut m = ctx5_setup();
        store_as(&mut m, 0x4081c0, 17, 0x2154);
        assert_eq!(ctx5_masked(&rows), vec![0x2156, 0x2157]);
        { let _o = crate::gen::Enter::new(0x433190); { let _e = crate::gen::Enter::new(0x4081c0); crate::gen::tr(0x4081c0, 1); m.set_u32(0x2154, 0x0001_0002); }
          store_as(&mut m, 0x4081c0, 17, 0x2158); }
        assert!(ctx5_masked(&rows).is_empty());
        assert_eq!(stale_key(0x215a).as_deref(), Some("s:4081c0:17"), "the new stale pair is tracked, just not masked");
    }
    #[test]
    fn ctx5_adjacent_bytes_are_compared() {
        // stale pairs next to a row (below and above) are not masked: a mutation there is detected
        let rows = crate::stepmask::parse(CTX5).unwrap();
        for o in CTX5_OFFS {
            let mut m = ctx5_setup();
            store_as(&mut m, 0x4081c0, 17, 0x2000 + o - 4);   // stale o-2, o-1
            store_as(&mut m, 0x4081c0, 17, 0x2000 + o);       // stale o+2, o+3 (and o, o+1 written live)
            assert!(ctx5_masked(&rows).is_empty(), "row ctx+{o:#x}: neighbours masked");
        }
    }
    #[test]
    fn ctx5_rows_key_on_origin_not_writer() {
        // a copy by 0x434cd0 (from 0x4376f0) into ctx+0x1b6 keeps s:4081c0:17 and is masked; a 0x4081c0 store reached from
        // 0x44b4f0 into ctx+0x196 is masked too
        let rows = crate::stepmask::parse(CTX5).unwrap();
        let mut m = ctx5_setup();
        store_as(&mut m, 0x4081c0, 17, 0x3000);   // stale 0x3002/0x3003 outside the ctx block
        { let _a = crate::gen::Enter::new(0x4376f0); let _e = crate::gen::Enter::new(0x434cd0); crate::gen::tr(0x434cd0, 1); let v = m.u16(0x3002); m.set_u16(0x21b6, v); }
        assert_eq!(ctx5_masked(&rows), vec![0x21b6, 0x21b7]);
        { let _e = crate::gen::Enter::new(0x44b4f0); store_as(&mut m, 0x4081c0, 17, 0x2194); }
        assert_eq!(ctx5_masked(&rows), vec![0x2196, 0x2197, 0x21b6, 0x21b7]);
    }
    #[test]
    fn ctx5_other_origin_fails() {
        let rows = crate::stepmask::parse(CTX5).unwrap();
        for o in CTX5_OFFS {
            let mut m = ctx5_setup();
            store_as(&mut m, 0x408b00, 17, 0x2000 + o - 2);
            let e = std::panic::catch_unwind(|| ctx5_masked(&rows)).unwrap_err();
            let want = format!("cond row ctx+{o:#x}: stale origin s:408b00:17 not allowed");
            assert!(e.downcast_ref::<String>().is_some_and(|s| s.contains(&want)), "{want}: {:?}", e.downcast_ref::<String>());
        }
    }
    #[test]
    fn part_cond_row_consuming_read_fails_the_run() {
        // DM 2026-12-15 08:35, the live half of noreadgate's "PASS (live)": with the judge table's part 0xa6 row loaded
        // (cond origins=f:4088b0+12 noread, live in rplay on the new pin), a consuming read of that origin in a part slot
        // fails the run at the step's drain. The row text below is the judge table's; MUT_JUDGE=<file> checks it byte for byte.
        let line = "part\t0xa6\t0x2\tfinding 13 class (as ctx 0x4a), 0x4088b0 temp-matrix pad +0x12 copied by 0x40a1f0 rep movs to part+0x94..0xb3 (stalewatch + static 2026-12-10); noread complete incl. draw path (limits as stated in FINDINGS, DM 2026-12-11)\tstale stack: the pad of 0x4088b0's temp matrix (never written by 0x408690) lands at part+0xa6 PROVISIONAL (decided 2026-12-07 per-level decision, the class of ctx 0x4a); unconditional: stepmask allows conditional rows only on kinds abs, ctx and pool cond origins=f:4088b0+12 noread";
        if let Ok(f) = crate::env_var!("MUT_JUDGE") {
            let t = std::fs::read_to_string(&f).unwrap();
            assert!(t.lines().any(|x| x == line), "{f}: the part 0xa6 row is not in the judge table byte for byte");
        }
        let rows = crate::stepmask::parse(&format!("{line}\n")).unwrap();
        assert!(rows[0].kind == crate::stepmask::Kind::Part && rows[0].cond && rows[0].noread, "the part arm parses the row");
        let mut m = setup();
        set_noread(&rows);
        let mut c = Check { taint_out: None, stale_out: None, ranges: Vec::new(), cond: false, prev: -1 };
        // 0x4088b0's frame byte pair +0x12 copied into a part slot's +0xa6 word (here 0x20a6): the f:4088b0+12 origin
        { let _e = frame(0x4088b0, 0x1000, 0x20); let v = m.u16(0x1012); m.set_u16(0x20a6, v); }
        assert_eq!(stale_key(0x20a6).as_deref(), Some("f:4088b0+12"));
        drain_reads(&mut c, 5);
        // a consuming read (the value used, stored changed) by game code
        { let _e = crate::gen::Enter::new(0x40a6c0); crate::gen::tr(0x40a6c0, 1); let v = m.u16(0x20a6); m.set_u16(0x2080, v ^ 1); }
        let e = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drain_reads(&mut c, 6))).unwrap_err();
        assert!(e.downcast_ref::<String>().is_some_and(|s| s.contains("noread origin f:4088b0+12") && s.contains("step 6")), "{:?}", e.downcast_ref::<String>());
        set_noread(&[]);
    }
    #[test]
    fn ctx5_noread_use_fails() {
        // a read of stale ctx+0x156 used as a value (stored changed, not copied) fails the pass at the step's drain
        let mut m = ctx5_setup();
        let rows = crate::stepmask::parse(CTX5).unwrap();
        set_noread(&rows);
        let mut c = Check { taint_out: None, stale_out: None, ranges: Vec::new(), cond: false, prev: -1 };
        store_as(&mut m, 0x4081c0, 17, 0x2154);
        drain_reads(&mut c, 5);
        { let _e = crate::gen::Enter::new(0x433190); crate::gen::tr(0x433190, 1); let v = m.u16(0x2156); m.set_u16(0x3080, v ^ 1); }
        let e = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drain_reads(&mut c, 6))).unwrap_err();
        assert!(e.downcast_ref::<String>().is_some_and(|s| s.contains("noread origin s:4081c0:17") && s.contains("step 6")), "{:?}", e.downcast_ref::<String>());
        set_noread(&[]);
    }

    // ---- the ctx +0x19e / +0x1be finding-13 cond rows (DM 2026-12-15): rows exactly as candidate-AB lists them. Both bytes
    // are copies by 0x434cd0 (dword copies, origin kept): +0x19e from ctx+0x17c (0x4353e5, a4 = ctx+0x148 from 0x43a880),
    // +0x1be from ctx+0x18c (0x43536e, a4 = ctx+0x168 via 0x436ff0); the sources are 0x44b4f0's 0x4081c0 outputs.
    // Hand-written (local model down), on the CTX2 pattern.
    const CTXCP: &str = "ctx\t0x19e\t0x2\tACCEPTED-13 (2026-12-15), finding 13, s:4081c0:17 copied by 0x434cd0 at 0x4353e5 (a4 = ctx+0x148 from 0x43a880) from ctx+0x17e, the stale word of 0x44b4f0's 0x4081c0 output (static + stalewatch-dyn 43a880>434cd0 + port stale tracker r1214, perf04 2026-12-15)\tstale stack: the high short at p3+6 (p3 = ctx+0x198); exercised in L03C at 1 step (17007), 0 elsewhere; strict stale reads of it: 0 in the 8 (taint.out) no consuming reader: 0x434cd0 reads [a4+0x54] only as ring copies dominated by its own store, other hits are actor fields (completeness limit: struct-field aliases, FINDINGS P12) cond origins=s:4081c0:17 noread\nctx\t0x1be\t0x2\tACCEPTED-13 (2026-12-15), finding 13, s:4081c0:17 copied by 0x434cd0 at 0x43536e (a4 = ctx+0x168 via 0x43a880 -> 0x437390 -> 0x436ff0) from ctx+0x18e, the stale word of 0x44b4f0's 0x4081c0 output (static + stalewatch-dyn 436ff0>434cd0 + port stale tracker r1214, perf04 2026-12-15)\tstale stack: the high short at p3+6 (p3 = ctx+0x1b8); exercised in L05A3A at 46 steps (from 3586) and L04C1 at 7 (from 3551), 0 elsewhere; strict stale reads of it: 0 in the 8 (taint.out) no consuming reader: 0x434cd0 reads [a4+0x54] only as ring copies dominated by its own store, other hits are actor fields (completeness limit: struct-field aliases, FINDINGS P12) cond origins=s:4081c0:17 noread\n";
    const CTXCP_CASES: [(u32, u32, u32); 2] = [(0x19e, 0x17c, 0x43a880), (0x1be, 0x18c, 0x436ff0)];   // row, copy source dword, caller
    /// 0x44b4f0's 0x4081c0 store (marks its address + 2/+3) leaves src+2/+3 stale; 0x434cd0 (called from `caller`) copies the dword src -> row-2
    fn ctxcp_copy(m: &mut Mem, row: u32, src: u32, caller: u32) {
        { let _e = crate::gen::Enter::new(0x44b4f0); store_as(m, 0x4081c0, 17, 0x2000 + src); }
        let _a = crate::gen::Enter::new(caller); let _e = crate::gen::Enter::new(0x434cd0); crate::gen::tr(0x434cd0, 1);
        let v = m.u32(0x2000 + src); m.set_u32(0x2000 + row - 2, v);
    }
    #[test]
    fn ctxcp_rows_are_the_table_rows() {
        let rows = crate::stepmask::parse(CTXCP).unwrap();
        assert_eq!(rows.iter().map(|r| (r.a, r.len, r.cond, r.noread, r.origins.clone())).collect::<Vec<_>>(),
            vec![(0x19e, 2, true, true, vec!["s:4081c0:17".to_string()]), (0x1be, 2, true, true, vec!["s:4081c0:17".to_string()])]);
        if let Ok(f) = crate::env_var!("MUT_TABLE") {
            let t = std::fs::read_to_string(&f).unwrap();
            for l in CTXCP.lines() { assert!(t.lines().any(|x| x == l), "{f}: row not in the table byte for byte: {l}"); }
        }
    }
    #[test]
    fn ctxcp_copy_masked_live_write_compared() {
        // the copy keeps s:4081c0:17: masked exactly at row/row+1; the copied low half and the neighbours are compared; a
        // mutated value written live afterwards is compared (DIFFER)
        let rows = crate::stepmask::parse(CTXCP).unwrap();
        for (o, src, caller) in CTXCP_CASES {
            let mut m = ctx5_setup();
            ctxcp_copy(&mut m, o, src, caller);
            assert_eq!(stale_key(0x2000 + o).as_deref(), Some("s:4081c0:17"), "row ctx+{o:#x}: origin kept by the copy");
            let got: Vec<u32> = ctx5_masked(&rows).into_iter().filter(|a| *a >= 0x2000 + o - 2 && *a <= 0x2001 + o).collect();
            assert_eq!(got, vec![0x2000 + o, 0x2001 + o], "row ctx+{o:#x}");
            m.set_u16(0x2000 + o, 0x5a5a);
            assert!(!ctx5_masked(&rows).contains(&(0x2000 + o)), "row ctx+{o:#x}: a live value is compared");
        }
    }
    #[test]
    fn ctxcp_wrong_origin_fails() {
        let rows = crate::stepmask::parse(CTXCP).unwrap();
        for (o, _, _) in CTXCP_CASES {
            let mut m = ctx5_setup();
            store_as(&mut m, 0x408b00, 17, 0x2000 + o - 2);
            let e = std::panic::catch_unwind(|| ctx5_masked(&rows)).unwrap_err();
            let want = format!("cond row ctx+{o:#x}: stale origin s:408b00:17 not allowed");
            assert!(e.downcast_ref::<String>().is_some_and(|s| s.contains(&want)), "{want}: {:?}", e.downcast_ref::<String>());
        }
    }
    #[test]
    fn ctxcp_read_fails() {
        // a read of the copied stale half used as a value (stored changed, not copied) fails the pass at the step's drain
        for (o, src, caller) in CTXCP_CASES {
            let mut m = ctx5_setup();
            let rows = crate::stepmask::parse(CTXCP).unwrap();
            set_noread(&rows);
            let mut c = Check { taint_out: None, stale_out: None, ranges: Vec::new(), cond: false, prev: -1 };
            ctxcp_copy(&mut m, o, src, caller);
            drain_reads(&mut c, 5);
            { let _e = crate::gen::Enter::new(0x434cd0); crate::gen::tr(0x434cd0, 2); let v = m.u16(0x2000 + o); m.set_u16(0x3080, v ^ 1); }
            let e = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drain_reads(&mut c, 6))).unwrap_err();
            assert!(e.downcast_ref::<String>().is_some_and(|s| s.contains("noread origin s:4081c0:17") && s.contains("step 6")), "row ctx+{o:#x}: {:?}", e.downcast_ref::<String>());
            set_noread(&[]);
        }
    }

    // ---- the ctx +0x36 / +0x18a finding-13 cond rows (DM 2026-12-10): rows exactly as candidate-AB lists them ----
    const CTX2: &str = "ctx\t0x36\t0x2\tfinding 13, 0x4081c0 from 0x444b50 at 0x444d7a / 0x444da1 (p3 = edi = ctx+0x30, 0x444d0a; static + stalewatch-dyn 2026-12-10)\tstale stack: 4th short of the 3-short vector at ctx+0x30; no reader in the scanned set (0x447280 0x4473af writes the dword live); stalewatch-dyn: 0 uses in 6 sessions cond origins=s:4081c0:17 noread\nctx\t0x18a\t0x2\tfinding 13, 0x4081c0 from 0x433380 at 0x433492 (p3 = esi+0x3c, esi = arg5 = ctx+0x148 from 0x43a880 0x43c2ea/0x43d3d4/0x43e1c5/0x43e680; static + stalewatch-dyn 2026-12-10)\tstale stack: 4th short of the 3-short vector at ctx+0x184; no reader in the scanned set (0x433500/0x434230 write +0x42 of base ctx+0x148 live); stalewatch-dyn: 0 uses in 6 sessions cond origins=s:4081c0:17 noread\n";
    #[test]
    fn ctx2_rows_are_the_table_rows() {
        let rows = crate::stepmask::parse(CTX2).unwrap();
        assert_eq!(rows.iter().map(|r| (r.a, r.len, r.cond, r.noread, r.origins.clone())).collect::<Vec<_>>(),
            vec![(0x36, 2, true, true, vec!["s:4081c0:17".to_string()]), (0x18a, 2, true, true, vec!["s:4081c0:17".to_string()])]);
        if let Ok(f) = crate::env_var!("MUT_TABLE") {
            let t = std::fs::read_to_string(&f).unwrap();
            for l in CTX2.lines() { assert!(t.lines().any(|x| x == l), "{f}: row not in the table byte for byte: {l}"); }
        }
    }
    #[test]
    fn ctx2_masked_only_inside_the_condition() {
        // stale from the listed store: masked; a mutated value written live (outside the condition): compared (DIFFER)
        let rows = crate::stepmask::parse(CTX2).unwrap();
        for o in [0x36u32, 0x18a] {
            let mut m = ctx5_setup();
            store_as(&mut m, 0x4081c0, 17, 0x2000 + o - 2);
            assert_eq!(ctx5_masked(&rows), vec![0x2000 + o, 0x2001 + o], "row ctx+{o:#x}");
            m.set_u16(0x2000 + o, 0x23c0);
            assert!(ctx5_masked(&rows).is_empty(), "row ctx+{o:#x}: a live value is compared");
        }
    }
    #[test]
    fn ctx2_wrong_origin_fails() {
        let rows = crate::stepmask::parse(CTX2).unwrap();
        for o in [0x36u32, 0x18a] {
            let mut m = ctx5_setup();
            store_as(&mut m, 0x408b00, 17, 0x2000 + o - 2);
            let e = std::panic::catch_unwind(|| ctx5_masked(&rows)).unwrap_err();
            let want = format!("cond row ctx+{o:#x}: stale origin s:408b00:17 not allowed");
            assert!(e.downcast_ref::<String>().is_some_and(|s| s.contains(&want)), "{want}: {:?}", e.downcast_ref::<String>());
        }
    }
    #[test]
    fn ctx2_read_fails() {
        for o in [0x36u32, 0x18a] {
            let mut m = ctx5_setup();
            let rows = crate::stepmask::parse(CTX2).unwrap();
            set_noread(&rows);
            let mut c = Check { taint_out: None, stale_out: None, ranges: Vec::new(), cond: false, prev: -1 };
            store_as(&mut m, 0x4081c0, 17, 0x2000 + o - 2);
            drain_reads(&mut c, 5);
            { let _e = crate::gen::Enter::new(0x445a60); crate::gen::tr(0x445a60, 1); let v = m.u16(0x2000 + o); m.set_u16(0x3080, v ^ 1); }
            let e = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drain_reads(&mut c, 6))).unwrap_err();
            assert!(e.downcast_ref::<String>().is_some_and(|s| s.contains("noread origin s:4081c0:17") && s.contains("step 6")), "{:?}", e.downcast_ref::<String>());
            set_noread(&[]);
        }
    }

    // ---- the 11 host-constant abs rows (DM 2026-12-10 step 4: writers host-derived, readers R2/R4, no stopping row) ----
    const ABS11: &str = "abs	0x4b18c0	0x4	host value: COM interface pointer, CoCreateInstance out-parameter (0x4026ac), zeroed after Release (static 2026-12-10)	host constant: original non-null, port 0. Readers R2 only: vtable calls in host-layer COM code 0x402000/0x402610/0x402790, not translated in the port (phase_b shims)\nabs	0x4b18c8	0x4	host value: interface pointer from a method of the 0x4b18c0 object (0x402719), zeroed after Release (static 2026-12-10)	host constant: original non-null, port 0. Readers R2 only: vtable calls in host-layer code 0x4025b0/0x402610/0x402790/0x402810, not translated in the port\nabs	0x4b1ac4	0x4	host value: DirectDraw object pointer, out-parameter of the DDRAW import thunk 0x44fc18 (0x40e90a), zeroed after Release (static 2026-12-10)	host constant: original non-null, port 0. Readers R2 only: vtable calls in host-layer display code 0x40d6e0/0x40d850/0x40dc80/0x40dd40/0x40e790, not translated in the port\nabs	0x4b1c2c	0x4	host value: HCURSOR from LoadCursorA (0x40e439) (static 2026-12-10)	host constant: original non-null, port 0. Reader R2 only: 0x40e270 cursor setup (host layer, not translated)\nabs	0x4b1c74	0x4	host value: IDirectSound pointer, DirectSoundCreate out-parameter (0x41dac4), zeroed after Release (static 2026-12-10)	host constant. Readers R2 only: 33 vtable calls / null tests in the sound layer 0x41d5c0..0x41f510, none translated in the port (the port audio side owns its state)\nabs	0x4b1cec	0x4	host value: the game window handle (result of the display init 0x40e790; DestroyWindow 0x40e897) (static 2026-12-10)	host constant: original a per-run HWND, port 0x1000; not deletable (the original HWND varies per run). Readers R2 (InvalidateRect/UpdateWindow/MessageBoxA/COM cooperative level/DestroyWindow) and R4 0x405e3e (cmp with GetForegroundWindow; the port shim foreground() = 1, the original records only frame steps: same branch)\nabs	0x4b1dc8	0x4	host value: GlobalMemoryStatus free virtual memory (0x42a1b4) (static 2026-12-10)	host constant. Reader R2 only: 0x42a66a log \"AvailVirtual(free user byte) %d\" (0x42a620, host layer); sizes no pool, selects no asset path\nabs	0x4b1de4	0x4	host value: CPU speed in MHz from the rdtsc calibration 0x429de0 (0x42a5fd/0x42a60f) (static 2026-12-10)	host constant. Readers R4: cmp 0x12c (300) at 0x405d70 / 0x40de61 / 0x409b66, both sides >= 300 in every session (orig 373-449, port 373-449): same branch; R2: log \"CPU speed %i\" 0x42a77d\nabs	0x4b1dec	0x4	host value: rdtsc high dword (0x429e9b / 0x429f2b) (static 2026-12-10)	host constant: original non-zero, port 0. No reader\nabs	0x4b1df0	0x4	host value: rdtsc low dword (0x429e96 / 0x429f26) (static 2026-12-10)	host constant: original non-zero, port 0. Readers only inside the calibration 0x429de0 (0x429ea6 / 0x429f34), not translated in the port\nabs	0x4b1e3c	0x4	host value: heap pointer returned by the allocation wrapper 0x44fc30 (0x456e78) (static 2026-12-10)	host constant: original non-null, port 0. No reader\n";
    /// the bytes a table masks in a region 0x4b1800..0x4b1f00 (abs rows need no reads)
    fn abs_masked(rows: &[crate::stepmask::Row]) -> Vec<u32> {
        let m = crate::stepmask::region_mask(rows, 28, 0x4b1800, 0x700, &|_| 0, &|_| 0, &crate::stepmask::Ctx::default());
        m.iter().enumerate().filter(|(_, x)| **x).map(|(j, _)| 0x4b1800 + j as u32).collect()
    }
    #[test]
    fn abs11_rows_mask_exactly_their_bytes() {
        let _ = setup();
        let rows = crate::stepmask::parse(ABS11).unwrap();
        assert_eq!(rows.len(), 11);
        let want: Vec<u32> = [0x4b18c0u32, 0x4b18c8, 0x4b1ac4, 0x4b1c2c, 0x4b1c74, 0x4b1cec, 0x4b1dc8, 0x4b1de4, 0x4b1dec, 0x4b1df0, 0x4b1e3c]
            .iter().flat_map(|&a| a..a + 4).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
        assert!(rows.iter().all(|r| r.kind == crate::stepmask::Kind::Abs && r.len == 4 && !r.cond));
        assert_eq!(abs_masked(&rows), want, "exactly the 11 dwords");
        if let Ok(f) = crate::env_var!("MUT_TABLE") {
            let t = std::fs::read_to_string(&f).unwrap();
            for l in ABS11.lines() { assert!(t.lines().any(|x| x == l), "{f}: row not in the table byte for byte: {l}"); }
        }
    }
    #[test]
    fn abs11_widened_or_moved_row_is_detected() {
        let _ = setup();
        for (i, l) in ABS11.lines().enumerate() {
            let c: Vec<&str> = l.split('\t').collect();
            let a = u32::from_str_radix(c[1].trim_start_matches("0x"), 16).unwrap();
            let base = crate::stepmask::parse(&format!("{l}\n")).unwrap();
            let wide = crate::stepmask::parse(&format!("abs\t{}\t0x8\t{}\t{}\n", c[1], c[3], c[4])).unwrap();
            let moved = crate::stepmask::parse(&format!("abs\t{:#x}\t0x4\t{}\t{}\n", a + 4, c[3], c[4])).unwrap();
            assert_eq!(abs_masked(&base), (a..a + 4).collect::<Vec<_>>(), "row {i}");
            assert_ne!(abs_masked(&wide), abs_masked(&base), "row {i}: a widened row masks more");
            assert_ne!(abs_masked(&moved), abs_masked(&base), "row {i}: a moved row masks other bytes");
            assert!(!abs_masked(&base).contains(&(a + 4)) && !abs_masked(&base).contains(&(a.wrapping_sub(1))), "row {i}: neighbours compared");
        }
    }

    // ---- the ctx +0xee finding-13 cond row (DM 2026-12-11), as candidate-AB lists it ----
    const CTXEE: &str = "ctx\t0xee\t0x2\tACCEPTED-13 (2026-12-11), finding 13, 0x4081c0 (p3 = ctx+0xe8) from 0x43a880 at 0x43afc5 (static + eediag_053714 measured 2026-12-11)\tstale stack: 4th short of the 3-short vector at ctx+0xe8; no reader (static scan, 0 dynamic uses in 8 passes); every differing step (LS01 3, 141431 11, 154834 9) is stale at entry with s:4081c0:17, original 0x23c0 or 0x667f; also masks equal stale-at-entry steps (LS01 5286/5287/5289, residue 0), acceptable only because nothing reads it cond origins=s:4081c0:17 noread\n";
    #[test]
    fn ctxee_row_is_the_table_row_and_masks_only_its_stale_pair() {
        let rows = crate::stepmask::parse(CTXEE).unwrap();
        assert_eq!((rows[0].a, rows[0].len, rows[0].cond, rows[0].noread, rows[0].origins.clone()), (0xee, 2, true, true, vec!["s:4081c0:17".to_string()]));
        if let Ok(f) = crate::env_var!("MUT_TABLE") { let t = std::fs::read_to_string(&f).unwrap(); assert!(t.lines().any(|x| x == CTXEE.trim_end()), "{f}: row not in the table byte for byte"); }
        let mut m = ctx5_setup();
        store_as(&mut m, 0x4081c0, 17, 0x20ec);                       // the 0x43afc5 store: p3 = ctx+0xe8, p3+4 = ctx+0xec
        assert_eq!(ctx5_masked(&rows), vec![0x20ee, 0x20ef]);
        m.set_u16(0x20ee, 0x23c0);                                     // a live write (0x4318f0 / 0x43a880): compared
        assert!(ctx5_masked(&rows).is_empty());
        let mut m = ctx5_setup();
        store_as(&mut m, 0x4081c0, 17, 0x20f0);                       // a stale pair next to the row: not masked
        assert!(ctx5_masked(&rows).is_empty());
        let mut m = ctx5_setup();
        store_as(&mut m, 0x408b00, 17, 0x20ec);                       // a foreign origin fails
        let e = std::panic::catch_unwind(|| ctx5_masked(&rows)).unwrap_err();
        assert!(e.downcast_ref::<String>().is_some_and(|s| s.contains("cond row ctx+0xee: stale origin s:408b00:17 not allowed")));
    }
    #[test]
    fn ctxee_read_fails() {
        let mut m = ctx5_setup();
        let rows = crate::stepmask::parse(CTXEE).unwrap();
        set_noread(&rows);
        let mut c = Check { taint_out: None, stale_out: None, ranges: Vec::new(), cond: false, prev: -1 };
        store_as(&mut m, 0x4081c0, 17, 0x20ec);
        drain_reads(&mut c, 5);
        { let _e = crate::gen::Enter::new(0x445a60); crate::gen::tr(0x445a60, 1); let v = m.u16(0x20ee); m.set_u16(0x3080, v ^ 1); }
        let e = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drain_reads(&mut c, 6))).unwrap_err();
        assert!(e.downcast_ref::<String>().is_some_and(|s| s.contains("noread origin s:4081c0:17") && s.contains("step 6")));
        set_noread(&[]);
    }

    // ---- the four matrix-pad rows (perf04 2026-12-15, PROVISIONAL desk; hand-written, local model off during the LONG) ----
    // abs 0x4efaf2 / 0x4efb12 / 0x52fcf2 (origin f:408640+12) and ctx+0x5a (f:4088b0+12): the +0x12 pad short of a 3x3 i16
    // matrix, copied from a temp the writer's helper (0x4082f0 / 0x408690) never fills. Rows as they would be promoted (noread).
    const PAD4: &str = "abs\t0x4efaf2\t0x2\ts\tcond origins=f:408640+12 noread\nabs\t0x4efb12\t0x2\ts\tcond origins=f:408640+12 noread\nabs\t0x52fcf2\t0x2\ts\tcond origins=f:408640+12 noread\nctx\t0x5a\t0x2\ts\tcond origins=f:4088b0+12 noread\n";
    /// (row address in memory, writer, region base, region length): the abs rows at their own addresses, ctx at 0x2000
    const PAD4_AT: [(u32, u32, u32, u32); 4] = [(0x4efaf2, 0x408640, 0x4efa80, 0x140), (0x4efb12, 0x408640, 0x4efa80, 0x140), (0x52fcf2, 0x408640, 0x52fba0, 0x160), (0x205a, 0x4088b0, 0x2000, 0x100)];
    /// the four rows as promoted (DM GO 2026-12-15 16:05), byte for byte as both candidate-AB tables list them
    const PAD4_FINAL: [&str; 4] = [
        "abs\t0x4efaf2\t0x2\tACCEPTED-13 (2026-12-15), finding 13, 0x408640 (temp from 0x4082f0, rep movs 8 dwords at 0x40867d): the +0x12 pad of the 3x3 i16 matrix at 0x4efae0 (static asm + taint 7 sessions 2026-12-15, perf04; DM GO 16:05)\tstale stack copied into the camera matrices: the pad short of the matrix 0x4efae0 (0x40ceb0 rotation target), never written by the temp's builder; strict stale reads of it: 0 in the 7 pin1215 sessions (taint.out) no reader: matrix consumers touch +0x10 at most, +0x12 only in whole-matrix copies (completeness limit: FINDINGS P14) cond origins=f:408640+12 noread",
        "abs\t0x4efb12\t0x2\tACCEPTED-13 (2026-12-15), finding 13, 0x408640 (temp from 0x4082f0, rep movs 8 dwords at 0x40867d): the +0x12 pad of the 3x3 i16 matrix at 0x4efb00 (static asm + taint 7 sessions 2026-12-15, perf04; DM GO 16:05)\tstale stack copied into the camera matrices: the pad short of the matrix 0x4efb00 (0x40ceb0 rotation target; copied whole to 0x52fce0 at 0x40d046), never written by the temp's builder; strict stale reads of it: 0 in the 7 pin1215 sessions (taint.out) no reader: matrix consumers touch +0x10 at most, +0x12 only in whole-matrix copies (completeness limit: FINDINGS P14) cond origins=f:408640+12 noread",
        "abs\t0x52fcf2\t0x2\tACCEPTED-13 (2026-12-15), finding 13, 0x408640 (temp from 0x4082f0, rep movs 8 dwords at 0x40867d): the +0x12 pad of the 3x3 i16 matrix at 0x52fce0 (static asm + taint 7 sessions 2026-12-15, perf04; DM GO 16:05)\tstale stack copied into the camera matrices: the pad short of the camera matrix 0x52fce0, never written by the temp's builder; strict stale reads of it: 0 in the 7 pin1215 sessions (taint.out) no reader: matrix consumers touch +0x10 at most, +0x12 only in whole-matrix copies (completeness limit: FINDINGS P14) cond origins=f:408640+12 noread",
        "ctx\t0x5a\t0x2\tACCEPTED-13 (2026-12-15), finding 13, 0x4088b0 (temp from 0x408690, rep movs 8 dwords at 0x4088d8): the +0x12 pad of the 3x3 i16 matrix at ctx+0x48 (static asm + taint 7 sessions 2026-12-15, perf04; DM GO 16:05)\tstale stack copied into the camera matrices: the pad short of the matrix at ctx+0x48, never written by the temp's builder; strict stale reads of it: 0 in the 7 pin1215 sessions (taint.out) no reader: matrix consumers touch +0x10 at most, +0x12 only in whole-matrix copies (completeness limit: FINDINGS P14) cond origins=f:4088b0+12 noread",
    ];
    fn pad4_setup() -> Mem { let mut m = setup(); m.add(0x4efa80, vec![0; 0x140]); m.add(0x52fba0, vec![0; 0x160]); m }
    fn pad4_masked(rows: &[crate::stepmask::Row], base: u32, len: u32) -> Vec<u32> {
        let m = crate::stepmask::region_mask(rows, 13, base, len, &ctx, &|_| 0, &crate::stepmask::Ctx { stale: Some(&stale_key), ..Default::default() });
        m.iter().enumerate().filter(|(_, x)| **x).map(|(j, _)| base + j as u32).collect()
    }
    /// the writer's frame at 0x1000 copying its byte pair +off to `to` (the f:<writer>+<off> origin)
    fn pad4_copy(m: &mut Mem, writer: u32, off: u32, to: u32) { let _e = frame(writer, 0x1000, 0x20); let v = m.u16(0x1000 + off); m.set_u16(to, v); }

    #[test]
    fn pad4_right_origin_masks_exactly_the_pad() {
        let rows = crate::stepmask::parse(PAD4).unwrap();
        assert!(rows.iter().all(|r| r.cond && r.noread && r.len == 2));
        for (i, &(a, w, b, l)) in PAD4_AT.iter().enumerate() {
            let mut m = pad4_setup();
            assert!(pad4_masked(&rows, b, l).is_empty(), "row {i}: nothing stale, everything compared");
            pad4_copy(&mut m, w, 0x12, a);
            assert_eq!(pad4_masked(&rows, b, l), vec![a, a + 1], "row {i}: exactly the pad pair");
            m.set_u16(a, 0x1234);
            assert!(pad4_masked(&rows, b, l).is_empty(), "row {i}: a live write is compared again");
        }
    }
    #[test]
    fn pad4_foreign_origin_fails() {
        let rows = crate::stepmask::parse(PAD4).unwrap();
        for (i, &(a, w, b, l)) in PAD4_AT.iter().enumerate() {
            let mut m = pad4_setup();
            let other = if w == 0x408640 { 0x4088b0 } else { 0x408640 };
            pad4_copy(&mut m, other, 0x12, a);
            let e = std::panic::catch_unwind(|| pad4_masked(&rows, b, l)).unwrap_err();
            assert!(e.downcast_ref::<String>().is_some_and(|s| s.contains(&format!("f:{other:x}+12 not allowed"))), "row {i}: {:?}", e.downcast_ref::<String>());
            // the right writer at another frame offset (+14) is foreign too
            let mut m = pad4_setup();
            pad4_copy(&mut m, w, 0x14, a);
            assert!(std::panic::catch_unwind(|| pad4_masked(&rows, b, l)).is_err(), "row {i}: +14 accepted");
        }
    }
    #[test]
    fn pad4_widened_row_is_detected() {
        for (i, (line, &(a, w, b, l))) in PAD4.lines().zip(PAD4_AT.iter()).enumerate() {
            let base = crate::stepmask::parse(&format!("{line}\n")).unwrap();
            let wide = crate::stepmask::parse(&format!("{}\n", line.replacen("\t0x2\t", "\t0x4\t", 1))).unwrap();
            let mut m = pad4_setup();
            pad4_copy(&mut m, w, 0x12, a);
            pad4_copy(&mut m, w, 0x14, a + 2);   // the neighbour (translation word) stale with another origin
            assert_eq!(pad4_masked(&base, b, l), vec![a, a + 1], "row {i}: the neighbour stays compared");
            // a widened row reaches the neighbour: it either masks more than the pad (the origin's offset advances per byte)
            // or fails on the neighbour's origin; never the same two bytes
            match std::panic::catch_unwind(|| pad4_masked(&wide, b, l)) {
                Ok(v) => assert_eq!(v, vec![a, a + 1, a + 2, a + 3], "row {i}: a widened row masks the neighbour too"),
                Err(_) => {}
            }
        }
    }
    #[test]
    fn pad4_noread_use_fails() {
        let rows = crate::stepmask::parse(PAD4).unwrap();
        for (i, &(a, w, _, _)) in PAD4_AT.iter().enumerate() {
            let mut m = pad4_setup();
            set_noread(&rows);
            let mut c = Check { taint_out: None, stale_out: None, ranges: Vec::new(), cond: false, prev: -1 };
            pad4_copy(&mut m, w, 0x12, a);
            drain_reads(&mut c, 5);
            // a consuming read (the value used, stored changed) by game code
            { let _e = crate::gen::Enter::new(0x408260); crate::gen::tr(0x408260, 1); let v = m.u16(a); m.set_u16(0x2080, v ^ 1); }
            let e = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drain_reads(&mut c, 6))).unwrap_err();
            assert!(e.downcast_ref::<String>().is_some_and(|s| s.contains(&format!("noread origin f:{w:x}+12")) && s.contains("step 6")), "row {i}: {:?}", e.downcast_ref::<String>());
            set_noread(&[]);
        }
    }
    #[test]
    fn pad4_final_rows_are_the_table_rows() {
        // the promoted texts parse to the rows the pad4 tests use; MUT_TABLE=<file> (run or judge table) holds them byte for byte
        let test_rows = crate::stepmask::parse(PAD4).unwrap();
        for (i, l) in PAD4_FINAL.iter().enumerate() {
            let r = &crate::stepmask::parse(&format!("{l}\n")).unwrap()[0];
            let t = &test_rows[i];
            assert_eq!((r.kind, r.a, r.len, r.cond, r.noread, r.origins.clone()), (t.kind, t.a, t.len, t.cond, t.noread, t.origins.clone()), "row {i}");
            assert!(l.contains("ACCEPTED-13 (2026-12-15)"), "row {i}: promoted");
        }
        if let Ok(f) = crate::env_var!("MUT_TABLE") {
            let t = std::fs::read_to_string(&f).unwrap();
            for l in PAD4_FINAL { assert!(t.lines().any(|x| x == l), "{f}: row not in the table byte for byte: {l}"); }
        }
    }

    // ---- ctx 0x2c / 0x56 / 0x4a / 0x17e and part 0xa6 (advisor 2026-12-15 18:00: noread added, 0x17e converted; tests
    // hand-written by perf04, local model > 1 h away; every expected address recomputed by hand: ctx = 0x2000 (ctx5_rd32),
    // particle array at 0x3000 (*0x4b2240), count 1 (*0x4b2244), stride 0xb8, so part+0xa6 = 0x30a6)
    const ROW_2C: &str = "ctx\t0x2c\t0x4\tfinding 13, 0x408260 (decompile + RENOWHERE_WATCH ctx,2c)\tstale stack: 0x408260 (matrix x vector) stores its uninitialized local into out[3]; the original copies stack garbage, the port its zeroed scratch stack PROVISIONAL (DM 2026-12-06: stale stack is read, not unread (finding 11 class); re-check by the writer method) Only when 0x408260 wrote it last; otherwise 0x447d40/0x43a880/0x44c4b0 write real values every step. cond origins=s:408260:28 noread (2026-12-07: masked only at the steps and bytes the port taint state marks stale)";
    const ROW_56: &str = "ctx\t0x56\t0x2\tfinding 13, 0x408b00 (decompile + RENOWHERE_WATCH ctx,54)\tstale stack: 0x408b00 stores a local whose high half is never set into out[1] (here ctx+0x54); the high half is stack garbage in the original PROVISIONAL (DM 2026-12-06: stale stack is read, not unread (finding 11 class); re-check by the writer method) Shared scratch: real writes every step (0x407da0, 0x407c30, 0x407a50, 0x43a880 line 0x23, 0x40a1f0, 0x40a150; port watch 154834 B00, 300 steps); stale only when 0x408b00 wrote it last. cond origins=s:408b00:17 noread (2026-12-07: masked only at the steps and bytes the port taint state marks stale)";
    // r4_* env combinations (all opt-in, default runs check only the built-in rows):
    //   MUT_TABLE=<run table candidate-AB.tsv>                              valid
    //   MUT_TABLE=<judge table candidate-AB.judge.tsv> MUT_JUDGE=<same file>  valid
    //   MUT_JUDGE=<judge table file> alone                                   valid
    //   MUT_TABLE=<run table> with MUT_JUDGE=<judge table>: fails 8 row tests by design (the
    //   run table has no noread on part 0xa6); MUT_JUDGE takes a file path, not a flag (MUT_JUDGE=1 fails).
    const ROW_4A: &str = "ctx\t0x4a\t0x2\tfinding 13, 0x4088b0 (watch ctx,48 + step-2220 state, 154834 quiet 2026-12-07)\tstale stack: when 0x4088b0 outputs to ctx+0x38, its rep movs copies the temp matrix pad +0x12 (never written by 0x408690) to ctx+0x4a; 0x4088f0 then copies that matrix to the renderer camera, the pad to 0x4e5e72, which nothing reads (watch R1). When the output is ctx+0x48 the same word is element 1 (computed, equal on both sides). PROVISIONAL (DM 2026-12-07: finding-13 group) Shared scratch: real writes every step (0x407da0, 0x407a50, 0x43a880 line 0x23, 0x40a150, 0x40a050; port watch 154834 B00, 300 steps); stale only when 0x4088b0 wrote it last. cond origins=f:4088b0+12 noread (the row's documented writer: 0x4088b0 rep movs copies the temp matrix pad +0x12, never written by 0x408690, to ctx+0x4a when it outputs to ctx+0x38; watch ctx,48 + step-2220 state; reached by the origin check in 154834_orig2 step 2217) (2026-12-07: masked only at the steps and bytes the port taint state marks stale)";
    const ROW_17E: &str = "ctx\t0x17e\t0x2\tfinding 13, 0x4081c0 from 0x44b4f0 at 0x44b647 / 0x44b90b (p3 = esi+0x30, esi = arg4 = ctx+0x148 from 0x44bb50 0x44bb57/0x44bb73; static 2026-12-15)\tstale stack below SP copied into the ctx block (STALE_ORIGIN) PROVISIONAL (DM 2026-12-06: stale stack is read, not unread (finding 11 class); re-check by the writer method) Shared scratch: real writes every step (0x436c20, 0x434cd0, 0x4477a0; port watch 154834 B00, 300 steps); stale only when a stale-stack copy (STALE_ORIGIN) wrote it last. cond origins=s:4081c0:17 noread (154834_orig1 step 1571: 0x4081c0 stores out[1] from a local whose high word is never written: 0x40823e mov word [esp+0x10],di; 0x408243 mov edx,dword [esp+0x10]; 0x40824b mov dword [eax+0x04],edx; the high half lands at ctx+0x17e; asm checked 2026-12-07) (2026-12-07: masked only at the steps and bytes the port taint state marks stale)";
    const ROW_A6: &str = "part\t0xa6\t0x2\tfinding 13 class (as ctx 0x4a), 0x4088b0 temp-matrix pad +0x12 copied by 0x40a1f0 rep movs to part+0x94..0xb3 (stalewatch + static 2026-12-10); noread complete incl. draw path (limits as stated in FINDINGS, DM 2026-12-11)\tstale stack: the pad of 0x4088b0's temp matrix (never written by 0x408690) lands at part+0xa6 PROVISIONAL (decided 2026-12-07 per-level decision, the class of ctx 0x4a); unconditional: stepmask allows conditional rows only on kinds abs, ctx and pool cond origins=f:4088b0+12 noread";
    fn r1(s: &str) -> Vec<crate::stepmask::Row> { crate::stepmask::parse(&format!("{s}\n")).unwrap() }
    fn r4_table_check(rows: &[&str], var: &str) {
        if let Ok(f) = std::env::var(var) {
            let t = std::fs::read_to_string(&f).unwrap();
            for l in rows { assert!(t.lines().any(|x| x == *l), "{f}: row not in the table byte for byte: {l}"); }
        }
    }
    /// ctx5_setup plus a writer frame region at 0x1000 (pad4_copy); ctx = 0x2000, particle array at 0x3000
    fn r4_fsetup() -> Mem { let mut m = ctx5_setup(); m.add(0x1000, vec![0; 0x100]); m }
    fn part_rd32(a: u32) -> u32 { if a == 0x4b2240 { 0x3000 } else { 0 } }
    fn part_rd16(a: u32) -> i16 { if a == 0x4b2244 { 1 } else { 0 } }
    fn part_masked(rows: &[crate::stepmask::Row]) -> Vec<u32> {
        let m = crate::stepmask::region_mask(rows, 0, 0x3000, 0x100, &part_rd32, &part_rd16, &crate::stepmask::Ctx { stale: Some(&stale_key), ..Default::default() });
        m.iter().enumerate().filter(|(_, x)| **x).map(|(j, _)| 0x3000 + j as u32).collect()
    }

    #[test]
    fn r4_rows_are_the_table_rows() {
        use crate::stepmask::Kind;
        let p = |s: &str| { let r = &r1(s)[0]; (r.kind, r.a, r.len, r.cond, r.noread, r.origins.clone()) };
        assert_eq!(p(ROW_2C), (Kind::Ctx, 0x2c, 4, true, true, vec!["s:408260:28".to_string()]));
        assert_eq!(p(ROW_56), (Kind::Ctx, 0x56, 2, true, true, vec!["s:408b00:17".to_string()]));
        assert_eq!(p(ROW_4A), (Kind::Ctx, 0x4a, 2, true, true, vec!["f:4088b0+12".to_string()]));
        assert_eq!(p(ROW_17E), (Kind::Ctx, 0x17e, 2, true, true, vec!["s:4081c0:17".to_string()]));
        assert_eq!(p(ROW_A6), (Kind::Part, 0xa6, 2, true, true, vec!["f:4088b0+12".to_string()]));
        for s in [(0x408260, 28, 0, 4), (0x408b00, 17, 2, 4), (0x4081c0, 17, 2, 4)] {
            assert!(crate::gen::stale::STALE_STORES.contains(&s), "generated stale-store row {s:x?}");
        }
        // MUT_TABLE = run or judge table: the four ctx rows byte for byte; MUT_JUDGE = the judge table: part+0xa6 too
        // (judge-only cond row, DM 2026-12-10 option A)
        r4_table_check(&[ROW_2C, ROW_56, ROW_4A, ROW_17E], "MUT_TABLE");
        r4_table_check(&[ROW_2C, ROW_56, ROW_4A, ROW_17E, ROW_A6], "MUT_JUDGE");
    }
    #[test]
    fn r4_ctx_masked_exactly_and_live_compared() {
        // (row, store fn, C line, store address, masked bytes); ctx = 0x2000
        let cases: [(&str, u32, u32, u32, Vec<u32>); 3] = [
            (ROW_2C, 0x408260, 28, 0x202c, vec![0x202c, 0x202d, 0x202e, 0x202f]), // out[3]: all 4 bytes stack garbage
            (ROW_56, 0x408b00, 17, 0x2054, vec![0x2056, 0x2057]),                 // out[1] at ctx+0x54: its high half
            (ROW_17E, 0x4081c0, 17, 0x217c, vec![0x217e, 0x217f]),                // p3+4 at ctx+0x17c: its high half
        ];
        for (row, f, l, at, want) in cases {
            let rows = r1(row);
            let mut m = ctx5_setup();
            assert!(ctx5_masked(&rows).is_empty(), "{f:x}: nothing stale, compared");
            store_as(&mut m, f, l, at);
            assert_eq!(ctx5_masked(&rows), want, "{f:x}: exactly the stale row bytes");
            m.set_u16(want[0], 0x23c0);
            assert_eq!(ctx5_masked(&rows), want[2..].to_vec(), "{f:x}: a live write is compared again");
        }
    }
    #[test]
    fn r4_ctx_neighbours_stay_compared() {
        // a stale store straddling the row edge: only the row's own bytes are masked (a widened row would take more)
        let rows = r1(ROW_2C);
        let mut m = ctx5_setup();
        store_as(&mut m, 0x408260, 28, 0x202a); // stale 0x202a..0x202d; row 0x202c..0x202f
        assert_eq!(ctx5_masked(&rows), vec![0x202c, 0x202d]);
        for (row, f, at, o) in [(ROW_56, 0x408b00u32, 0x2052u32, 0x56u32), (ROW_17E, 0x4081c0, 0x217a, 0x17e)] {
            let rows = r1(row);
            let mut m = ctx5_setup();
            store_as(&mut m, f, 17, at); // stale at+2..at+3: the two bytes below the row
            assert!(ctx5_masked(&rows).is_empty(), "ctx+{o:#x}: the bytes below are not masked");
            store_as(&mut m, f, 17, at + 4); // row bytes written live, stale at+6..at+7: the two bytes above
            assert!(ctx5_masked(&rows).is_empty(), "ctx+{o:#x}: the bytes above are not masked");
        }
    }
    #[test]
    fn r4_ctx_foreign_origin_fails() {
        for (row, f, l, at, o) in [(ROW_2C, 0x408b00u32, 17u32, 0x202cu32, 0x2cu32), (ROW_56, 0x4081c0, 17, 0x2054, 0x56), (ROW_17E, 0x408b00, 17, 0x217c, 0x17e)] {
            let rows = r1(row);
            let mut m = ctx5_setup();
            store_as(&mut m, f, l, at);
            let e = std::panic::catch_unwind(|| ctx5_masked(&rows)).unwrap_err();
            let want = format!("cond row ctx+{o:#x}: stale origin s:{f:x}:{l} not allowed");
            assert!(e.downcast_ref::<String>().is_some_and(|s| s.contains(&want)), "{want}: {:?}", e.downcast_ref::<String>());
        }
    }
    #[test]
    fn r4_ctx4a_pad_origin() {
        let rows = r1(ROW_4A);
        let mut m = r4_fsetup();
        assert!(ctx5_masked(&rows).is_empty());
        pad4_copy(&mut m, 0x4088b0, 0x12, 0x204a);
        assert_eq!(ctx5_masked(&rows), vec![0x204a, 0x204b], "exactly the pad pair");
        m.set_u16(0x204a, 0x1234);
        assert!(ctx5_masked(&rows).is_empty(), "a live write is compared again");
        for (w, off) in [(0x408640u32, 0x12u32), (0x4088b0, 0x14)] {
            let mut m = r4_fsetup();
            pad4_copy(&mut m, w, off, 0x204a);
            assert!(std::panic::catch_unwind(|| ctx5_masked(&rows)).is_err(), "f:{w:x}+{off:x} accepted");
        }
        let mut m = r4_fsetup();
        pad4_copy(&mut m, 0x4088b0, 0x10, 0x2048); // the element below the pad, stale from the same frame
        assert!(ctx5_masked(&rows).is_empty(), "the element below the pad stays compared");
    }
    #[test]
    fn r4_part_a6() {
        // particle array 0x3000, 1 slot: part+0xa6 = 0x30a6
        let rows = r1(ROW_A6);
        let mut m = r4_fsetup();
        assert!(part_masked(&rows).is_empty());
        pad4_copy(&mut m, 0x4088b0, 0x12, 0x30a6);
        assert_eq!(part_masked(&rows), vec![0x30a6, 0x30a7], "exactly the pad pair of slot 0");
        m.set_u16(0x30a6, 0x1234);
        assert!(part_masked(&rows).is_empty(), "a live write is compared again");
        for (w, off) in [(0x408640u32, 0x12u32), (0x4088b0, 0x14)] {
            let mut m = r4_fsetup();
            pad4_copy(&mut m, w, off, 0x30a6);
            assert!(std::panic::catch_unwind(|| part_masked(&rows)).is_err(), "f:{w:x}+{off:x} accepted");
        }
        let mut m = r4_fsetup();
        pad4_copy(&mut m, 0x4088b0, 0x12, 0x30a4); // the pad at another slot offset
        assert!(part_masked(&rows).is_empty(), "+0xa4 is not the row");
    }
    #[test]
    fn r4_noread_use_fails() {
        for i in 0..5 {
            let mut m = r4_fsetup();
            let (row, key, at) = match i {
                0 => (ROW_2C, "s:408260:28", 0x202cu32), 1 => (ROW_56, "s:408b00:17", 0x2056), 2 => (ROW_17E, "s:4081c0:17", 0x217e),
                3 => (ROW_4A, "f:4088b0+12", 0x204a), _ => (ROW_A6, "f:4088b0+12", 0x30a6),
            };
            let rows = r1(row);
            set_noread(&rows);
            let mut c = Check { taint_out: None, stale_out: None, ranges: Vec::new(), cond: false, prev: -1 };
            match i {
                0 => store_as(&mut m, 0x408260, 28, 0x202c), 1 => store_as(&mut m, 0x408b00, 17, 0x2054),
                2 => store_as(&mut m, 0x4081c0, 17, 0x217c), _ => pad4_copy(&mut m, 0x4088b0, 0x12, at),
            }
            drain_reads(&mut c, 5);
            // a consuming read (the value used, a changed value stored) by game code
            { let _e = crate::gen::Enter::new(0x445a60); crate::gen::tr(0x445a60, 1); let v = m.u16(at); m.set_u16(0x3080, v ^ 1); }
            let e = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drain_reads(&mut c, 6))).unwrap_err();
            assert!(e.downcast_ref::<String>().is_some_and(|s| s.contains(&format!("noread origin {key}")) && s.contains("step 6")), "row {i}: {:?}", e.downcast_ref::<String>());
            set_noread(&[]);
        }
    }
}
