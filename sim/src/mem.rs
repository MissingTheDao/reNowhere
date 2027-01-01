/// A set of byte regions, each at its original address (the arena, the globals 0x4b1800..0x4b4000, the camera
/// block 0x52fce0, the focal 0x4efb30, the pass context at *0x4efac0, the game block). All values little-endian.
///
/// Lookup (first-match segments, 0.4.0 perf step 1, 2026-12-03): `segs` holds, sorted by address, the ranges in which each
/// region is the FIRST region holding the address (the region minus every earlier region). An access wholly inside one
/// segment belongs to that segment's region, the answer of the in-order scan; anything else (a straddle across a segment
/// edge, len 0) takes the scan. `blocks[addr >> 16]` is the first segment touching that 64 KiB block (u32::MAX: none), so a
/// lookup is one table load and a bounds check (the first version's binary search cost more than the old scan). `regions` is private so every change goes through push_region / set_region_pages, which
/// rebuild `segs` (a derived clone copies an equal table). Debug and test builds assert every answer against the scan.
#[derive(Debug, Clone, Default)]
pub struct Mem {
    regions: Vec<(u32, crate::pages::Pages)>, segs: Vec<Seg>, blocks: std::sync::Arc<[u32]>,
    /// the page table of the fast path (MEMFAST, perf04 2026-12-18): see FastTable; rebuilt with the segments
    fast: FastTable,
    /// test aid: this memory keeps no page table (the differential test's reference side)
    nofast: bool,
    /// the memory the taint tracking follows (crate::taint, TAINTCHECK): its region loads are checked against stale
    /// bytes; the harnesses' copies (State::grab, load_dump) are not
    tracked: bool,
}
/// a first-match segment: [lo, hi) of region `idx` (based at `base`)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Seg { lo: u32, hi: u64, base: u32, idx: u32 }
/// The fast path's page table (MEMFAST; perf04 2026-12-18, side-session-notes perf04-memfast-design.md section 5; hand-written
/// after review: the local model's draft computed no per-page entries and dropped the found-region write). `top[addr >> 16]`
/// is a block number or NONE; `blocks[b][(addr >> 12) & 15]` is (region index << 20) | page index in that region's Pages,
/// or NONE. A guest page [p, p + 4096) has an entry only when it lies wholly inside ONE first-match segment and on its
/// region's page grid ((p - base) % 4096 == 0), so its bytes are exactly one Pages page, the answer the segment lookup gives.
/// Entries hold indices, not pointers: clones and copy-on-write copies never invalidate them; only a region change does,
/// and every region change rebuilds the table with the segments (rebuild_segs). MEMFAST=0 (or a test's nofast) builds
/// none: every access takes the segment lookup, the reference.
#[derive(Debug, Clone, Default)]
struct FastTable { top: std::sync::Arc<[u32]>, blocks: std::sync::Arc<[[u32; 16]]> }
const FAST_NONE: u32 = u32::MAX;
#[cfg(test)]
thread_local! { static FAST_HITS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) }; }
fn memfast_env_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| crate::env_var!("MEMFAST").as_deref() != Ok("0"))
}
impl FastTable {
    fn build(regions: &[(u32, crate::pages::Pages)], segs: &[Seg]) -> FastTable {
        let mut top = vec![FAST_NONE; 0x10000];
        let mut blocks: Vec<[u32; 16]> = Vec::new();
        for sg in segs {
            let (base, hi) = (sg.base as u64, sg.hi);
            if sg.idx >= 1 << 12 || regions.get(sg.idx as usize).is_none() { continue; }
            let mut p = (sg.lo as u64 + 0xfff) & !0xfff;   // the first 4 KiB guest page starting inside the segment
            while p + 0x1000 <= hi {
                if (p - base) % 0x1000 == 0 {
                    let page = (p - base) >> 12;
                    if page < 1 << 20 {
                        let b = (p >> 16) as usize;
                        if top[b] == FAST_NONE { top[b] = blocks.len() as u32; blocks.push([FAST_NONE; 16]); }
                        blocks[top[b] as usize][((p >> 12) & 15) as usize] = sg.idx << 20 | page as u32;
                    }
                }
                p += 0x1000;
            }
        }
        FastTable { top: top.into(), blocks: blocks.into() }
    }
}
/// the harness hooks of every access (taint / uninit / port-write tracking, watch points): on by default; the real-time
/// player switches them off (hand-written 2026-11-24, speed: rplay uses none of them)
pub static MEM_HOOKS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
impl Mem {
    /// DEMAND_ZERO (freerun): a write to unmapped memory above the null page maps a zero-filled 64 KiB page owned by the
    /// port and lands there (render working memory the simulation writes before it reads: draw-list scratch, polygon
    /// buffers); reads of never-written memory stay misses. Hand-written harness aid; off unless armed.
    fn demand_write(&mut self, a: u32, bytes: &[u8]) -> bool {
        if !DEMAND_ZERO.with(|d| d.get()) || a < 0x10000 { return false; }
        let end = a.wrapping_add(bytes.len() as u32 - 1);
        for page in [a & !0xffff, end & !0xffff] {
            if self.find(page.max(a.min(page.wrapping_add(0xffff))), 1).is_none() && self.find(if page == a & !0xffff { a } else { end }, 1).is_none() {
                if self.tracked { crate::taint::region_write(page, 0x10000, a..a.wrapping_add(bytes.len() as u32), |x| self.find(x, 1).is_none()); }
                self.push_unchecked(page, crate::pages::Pages::zeroed(0x10000));
            }
        }
        for (k, b) in bytes.iter().enumerate() {
            let ad = a.wrapping_add(k as u32);
            if let Some((idx, off)) = self.find(ad, 1) { self.regions[idx].1.set(off, *b); } else { return false; }
        }
        true
    }
    pub fn add(&mut self, base: u32, bytes: Vec<u8>) {
        self.push_region(base, crate::pages::Pages::from(bytes));
    }
    /// the regions in lookup order (read only: changes go through push_region / set_region_pages)
    pub fn regions(&self) -> &[(u32, crate::pages::Pages)] { &self.regions }
    /// appends a region (it is found only where no earlier region holds the address) and rebuilds the segments
    pub fn push_region(&mut self, base: u32, pages: crate::pages::Pages) {
        // armed taint tracking: no load over a stale byte (the bytes it makes visible: those no region held)
        if self.tracked { crate::taint::region_write(base, pages.len(), 0..0, |x| self.find(x, 1).is_none()); }
        self.push_unchecked(base, pages);
    }
    /// marks this memory as the one the taint tracking follows (rplay with TAINTCHECK; tests)
    pub fn set_tracked(&mut self, on: bool) { self.tracked = on; }
    fn push_unchecked(&mut self, base: u32, pages: crate::pages::Pages) {
        self.regions.push((base, pages));
        self.rebuild_segs();
    }
    /// replaces region `i`'s bytes (its length may change) and rebuilds the segments (freerun's BSS swap)
    pub fn set_region_pages(&mut self, i: usize, pages: crate::pages::Pages) {
        if self.tracked { crate::taint::region_write(self.regions[i].0, pages.len().max(self.regions[i].1.len()), 0..0, |x| self.find(x, 1).map(|r| r.0) == Some(i)); }
        self.regions[i].1 = pages;
        self.rebuild_segs();
    }
    /// parity diagnostic (FINDINGS.md P1): every region's header is self-consistent and every segment lies inside its
    /// region's current length; panics with the region and the call site otherwise
    pub fn check_headers(&self, at: &str) {
        for (i, (base, p)) in self.regions.iter().enumerate() {
            let (len, n, ptr) = p.header();
            if n != len.div_ceil(crate::pages::PAGE) { panic!("[P1] {at}: region {i} base {base:#x} header broken: len {len:#x} pages {n} at {ptr:#x}"); }
        }
        for sg in &self.segs {
            let ok = self.regions.get(sg.idx as usize).is_some_and(|(b, p)| *b == sg.base && sg.hi <= *b as u64 + p.len() as u64 && sg.lo >= *b);
            if !ok { panic!("[P1] {at}: segment {sg:x?} outside its region {:x?}", self.regions.get(sg.idx as usize).map(|(b, p)| (*b, p.header()))); }
        }
    }
    fn rebuild_segs(&mut self) {
        let mut covered: Vec<(u64, u64)> = Vec::new();   // the earlier regions' union: sorted, disjoint, merged
        let mut segs = Vec::new();
        for (idx, (base, data)) in self.regions.iter().enumerate() {
            let (lo, hi) = (*base as u64, *base as u64 + data.len() as u64);
            if lo >= hi { continue; }
            let mut cur = lo;
            for &(c0, c1) in &covered {
                if c1 <= cur { continue; }
                if c0 >= hi { break; }
                if c0 > cur { segs.push(Seg { lo: cur as u32, hi: c0, base: *base, idx: idx as u32 }); }
                cur = c1;
                if cur >= hi { break; }
            }
            if cur < hi { segs.push(Seg { lo: cur as u32, hi, base: *base, idx: idx as u32 }); }
            covered.push((lo, hi));
            covered.sort_unstable();
            let mut merged: Vec<(u64, u64)> = Vec::with_capacity(covered.len());
            for (a, b) in covered { match merged.last_mut() { Some(m) if a <= m.1 => m.1 = m.1.max(b), _ => merged.push((a, b)) } }
            covered = merged;
        }
        segs.sort_unstable_by_key(|s| s.lo);
        let mut blocks = vec![u32::MAX; 0x10000];
        for (k, sg) in segs.iter().enumerate() {
            for b in (sg.lo >> 16) as usize..=((sg.hi - 1) >> 16) as usize { if blocks[b] == u32::MAX { blocks[b] = k as u32; } }
        }
        self.segs = segs;
        self.blocks = blocks.into();
        self.fast = if self.nofast || !memfast_env_on() { FastTable::default() } else { FastTable::build(&self.regions, &self.segs) };
    }
    /// test aid: this memory keeps no page table, now and after every region change (the differential test's reference)
    #[cfg(test)]
    pub(crate) fn set_nofast(&mut self) { self.nofast = true; self.fast = FastTable::default(); }
    /// the fast path's lookup: (region index, page index, offset in the page) when [a, a + n) lies in one table page
    #[inline(always)]
    fn fast_lookup(&self, a: u32, n: usize) -> Option<(usize, usize, usize)> {
        let off = (a & 0xfff) as usize;
        if off + n > 0x1000 { return None; }
        let b = *self.fast.top.get((a >> 16) as usize)?;
        if b == FAST_NONE { return None; }
        let e = self.fast.blocks.get(b as usize)?[((a >> 12) & 15) as usize];
        if e == FAST_NONE { return None; }
        let r = ((e >> 20) as usize, (e & 0xfffff) as usize, off);
        #[cfg(test)] FAST_HITS.with(|h| h.set(h.get() + 1));
        debug_assert_eq!(Some((r.0, r.1 * 0x1000 + r.2)), self.find(a, n), "fast lookup {a:#x}+{n} differs from the segment lookup");
        Some(r)
    }
    /// The region holding [addr, addr + len), and the offset in it; None if no single region holds it. The first such
    /// region in list order wins (regions overlap: the exe data 0x45e000..0x4b1a00 and the demand page 0x4b0000..).
    #[inline]
    pub fn find(&self, addr: u32, len: usize) -> Option<(usize, usize)> {
        let r = self.find_seg(addr, len);
        debug_assert_eq!(r, self.find_scan(addr, len), "segment lookup {addr:#x}+{len} differs from the scan");
        r
    }
    /// the block's first segment, then the following ones while they start at or below addr (a mixed block such as
    /// 0x4b0000: the exe data's segment, then the demand page's); a straddle, len 0 or no segment take the scan
    #[inline(always)]
    fn find_seg(&self, addr: u32, len: usize) -> Option<(usize, usize)> {
        let end = addr as u64 + len as u64;
        if let Some(&first) = self.blocks.get((addr >> 16) as usize) {
            let mut i = first as usize;
            while let Some(sg) = self.segs.get(i) {
                if addr < sg.lo || len == 0 { break; }
                if end <= sg.hi { return Some((sg.idx as usize, (addr - sg.base) as usize)); }
                if (addr as u64) < sg.hi { break; }   // straddles this segment's end
                i += 1;
            }
        }
        self.find_scan(addr, len)
    }
    /// the reference lookup: every region in order, the first that holds [addr, addr + len)
    #[inline(never)]
    fn find_scan(&self, addr: u32, len: usize) -> Option<(usize, usize)> {
        for (idx, (base, data)) in self.regions.iter().enumerate() {
            if addr >= *base && addr as usize + len <= *base as usize + data.len() { return Some((idx, (addr - base) as usize)); }
        }
        None
    }
    #[inline]
    pub fn u8(&self, a: u32) -> u8 {
        let v = if let Some((r, p, o)) = self.fast_lookup(a, 1) { self.regions[r].1.page_bytes(p)[o] }
            else { self.find(a, 1).map(|(idx, off)| self.regions[idx].1.get(off)).unwrap_or_else(|| miss(a)) };
        read_hit(a, 1, v as u64);
        v
    }
    #[inline]
    pub fn u16(&self, a: u32) -> u16 {
        let v = if let Some((r, p, o)) = self.fast_lookup(a, 2) { u16::from_le_bytes(self.regions[r].1.page_bytes(p)[o..o + 2].try_into().unwrap()) }
            else { self.find(a, 2).map(|(idx, off)| u16::from_le_bytes(self.regions[idx].1.read::<2>(off)))
            .unwrap_or_else(|| miss(a)) };
        read_hit(a, 2, v as u64);
        v
    }
    #[inline]
    pub fn i16(&self, a: u32) -> i16 {
        let v = if let Some((r, p, o)) = self.fast_lookup(a, 2) { i16::from_le_bytes(self.regions[r].1.page_bytes(p)[o..o + 2].try_into().unwrap()) }
            else { self.find(a, 2).map(|(idx, off)| i16::from_le_bytes(self.regions[idx].1.read::<2>(off)))
            .unwrap_or_else(|| miss(a)) };
        read_hit(a, 2, v as u16 as u64);
        v
    }
    #[inline]
    pub fn u32(&self, a: u32) -> u32 {
        let v = if let Some((r, p, o)) = self.fast_lookup(a, 4) { u32::from_le_bytes(self.regions[r].1.page_bytes(p)[o..o + 4].try_into().unwrap()) }
            else { self.find(a, 4).map(|(idx, off)| u32::from_le_bytes(self.regions[idx].1.read::<4>(off)))
            .unwrap_or_else(|| miss(a)) };
        read_hit(a, 4, v as u64);
        v
    }
    #[inline]
    pub fn i32(&self, a: u32) -> i32 {
        let v = if let Some((r, p, o)) = self.fast_lookup(a, 4) { i32::from_le_bytes(self.regions[r].1.page_bytes(p)[o..o + 4].try_into().unwrap()) }
            else { self.find(a, 4).map(|(idx, off)| i32::from_le_bytes(self.regions[idx].1.read::<4>(off)))
            .unwrap_or_else(|| miss(a)) };
        read_hit(a, 4, v as u32 as u64);
        v
    }
    /// f32 / f64 views (x87 float operands of the generated code)
    #[inline]
    pub fn f32(&self, a: u32) -> f32 { f32::from_bits(self.u32(a)) }
    #[inline]
    pub fn f64(&self, a: u32) -> f64 { f64::from_bits(self.u32(a) as u64 | (self.u32(a + 4) as u64) << 32) }
    /// 8 raw bytes (Ghidra's untyped 8-byte type, module 4; hand-written).
    #[inline]
    pub fn u64(&self, a: u32) -> u64 { self.u32(a) as u64 | (self.u32(a + 4) as u64) << 32 }
    #[inline]
    pub fn set_u64(&mut self, a: u32, v: u64) { self.set_u32(a, v as u32); self.set_u32(a + 4, (v >> 32) as u32) }
    #[inline]
    pub fn set_f32(&mut self, a: u32, v: f32) { self.set_u32(a, v.to_bits()) }
    #[inline]
    pub fn set_f64(&mut self, a: u32, v: f64) { let b = v.to_bits(); self.set_u32(a, b as u32); self.set_u32(a + 4, (b >> 32) as u32) }
    #[inline]
    /// `len` bytes from `a` on are 0 again and need no memory (a block the game cannot reach any more)
    pub fn forget(&mut self, a: u32, len: u32) {
        if let Some((idx, off)) = self.find(a, len as usize) { self.regions[idx].1.forget(off, off + len as usize); }
    }
    pub fn set_u8(&mut self, a: u32, v: u8) {
        watch_hit(a, 1, v as i64);
        if let Some((r, p, o)) = self.fast_lookup(a, 1) { self.regions[r].1.page_bytes_mut(p)[o] = v; }
        else if let Some((idx, off)) = self.find(a, 1) {
            self.regions[idx].1.set(off, v);
        } else if !self.demand_write(a, &[v]) { miss::<u8>(a); }   // dropped write: counted with the unmapped reads
    }
    #[inline]
    pub fn set_u16(&mut self, a: u32, v: u16) {
        watch_hit(a, 2, v as i64);
        if let Some((r, p, o)) = self.fast_lookup(a, 2) { self.regions[r].1.page_bytes_mut(p)[o..o + 2].copy_from_slice(&v.to_le_bytes()); }
        else if let Some((idx, off)) = self.find(a, 2) {
            self.regions[idx].1.write(off, &v.to_le_bytes());
        } else if !self.demand_write(a, &v.to_le_bytes()) { miss::<u8>(a); }   // dropped write: counted with the unmapped reads
    }
    #[inline]
    pub fn set_i16(&mut self, a: u32, v: i16) {
        watch_hit(a, 2, v as i64);
        if let Some((r, p, o)) = self.fast_lookup(a, 2) { self.regions[r].1.page_bytes_mut(p)[o..o + 2].copy_from_slice(&v.to_le_bytes()); }
        else if let Some((idx, off)) = self.find(a, 2) {
            self.regions[idx].1.write(off, &v.to_le_bytes());
        } else if !self.demand_write(a, &v.to_le_bytes()) { miss::<u8>(a); }   // dropped write: counted with the unmapped reads
    }
    #[inline]
    pub fn set_u32(&mut self, a: u32, v: u32) {
        watch_hit(a, 4, v as i64);
        if let Some((r, p, o)) = self.fast_lookup(a, 4) { self.regions[r].1.page_bytes_mut(p)[o..o + 4].copy_from_slice(&v.to_le_bytes()); }
        else if let Some((idx, off)) = self.find(a, 4) {
            self.regions[idx].1.write(off, &v.to_le_bytes());
        } else if !self.demand_write(a, &v.to_le_bytes()) { miss::<u8>(a); }   // dropped write: counted with the unmapped reads
    }
    #[inline]
    pub fn set_i32(&mut self, a: u32, v: i32) {
        watch_hit(a, 4, v as i64);
        if let Some((r, p, o)) = self.fast_lookup(a, 4) { self.regions[r].1.page_bytes_mut(p)[o..o + 4].copy_from_slice(&v.to_le_bytes()); }
        else if let Some((idx, off)) = self.find(a, 4) {
            self.regions[idx].1.write(off, &v.to_le_bytes());
        } else if !self.demand_write(a, &v.to_le_bytes()) { miss::<u8>(a); }   // dropped write: counted with the unmapped reads
    }
    /// memmove of `n` bytes, overlap-safe: a byte loop through the accessors (each byte read, then written: the taint
    /// copy rule carries every byte's origin), forwards when dst is below src, backwards otherwise
    pub fn move_bytes(&mut self, dst: u32, src: u32, n: u32) {
        if dst.wrapping_sub(src) >= n { for i in 0..n { let b = self.u8(src.wrapping_add(i)); self.set_u8(dst.wrapping_add(i), b); } }
        else { for i in (0..n).rev() { let b = self.u8(src.wrapping_add(i)); self.set_u8(dst.wrapping_add(i), b); } }
    }
}


// Debug aid (hand-written harness code): MEMWATCH=<hex addr> reports every write that covers it, with the last
// C line recorded by the generated code's trace (crate::gen::tr, only for functions generated with --trace).
/// Addresses the port wrote since the set was armed (freerun's write-based classification; hand-written).
thread_local! { pub static DEMAND_ZERO: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
thread_local! { pub static PORTW: std::cell::RefCell<Option<std::collections::HashSet<u32>>> = const { std::cell::RefCell::new(None) }; }
/// the hook: one inlined flag load, the body out of line (0.4.0 perf step 2, inlining only)
#[inline(always)]
fn watch_hit(a: u32, n: u32, v: i64) {
    if MEM_HOOKS.load(std::sync::atomic::Ordering::Relaxed) { watch_hit_on(a, n, v); }
}
#[inline(never)] #[cold]
fn watch_hit_on(a: u32, n: u32, v: i64) {
    // POOLWRITES=1 (diagnostic, parity finding 16, 2026-12-06): writes into the screen-vertex pool 0x734de0.. by the
    // indexed transforms 0x40f510 / 0x40f8f0 (a re-transform of an already transformed vertex writes its 16 bytes again)
    if POOLW_ON.with(|o| *o) && (0x734de0..0x7bd960).contains(&a) {
        let f = crate::gen::where_now().0;
        if f == 0x40f510 || f == 0x40f8f0 { POOLW.with(|c| c.set(c.get() + 1)); }
    }
    if crate::slotwatch::enabled() { crate::slotwatch::write(a, n, v); }   // SLOTWATCH (finding 11 closure)
    if crate::stampwatch::armed() { crate::stampwatch::on_write(a, n, v); }   // STAMPWATCH shadow / tick values / 0x440120 own store
    crate::perf::harness::log_write(a, n, v);   // the equality harness's host-call write record (perf/harness.rs)
    PORTW.with(|p| if let Some(set) = p.borrow_mut().as_mut() { for j in 0..n { set.insert(a + j); } });
    crate::taint::on_write(a, n, v);   // stale origins, uninitialised frames, the reader check (crate::taint)
    // MEMWATCH=<hex>[,<hex>...]: several addresses (comma list, 2026-11-25)
    thread_local! { static W: Vec<u32> = crate::env_var!("MEMWATCH").map(|x| x.split(',').filter_map(|t| u32::from_str_radix(t.trim().trim_start_matches("0x"), 16).ok()).collect()).unwrap_or_default(); }
    WRITELOG.with(|l| if let Some(v) = l.borrow_mut().as_mut() {
        let t = crate::gen::TRACE.lock().unwrap().len();
        v.push((a, n, crate::gen::where_now(), t));
    });
    W.with(|ws| for &w in ws.iter() {
        if a <= w && w < a.wrapping_add(n) {
            eprintln!("MEMWATCH {:x} <- write {:x}/{} value {:#x} in {:x?} (innermost generated function, C line or 0) step {}", w, a, n, v, crate::gen::where_now(), crate::stephash_port::CURRENT.load(std::sync::atomic::Ordering::Relaxed) as i32);
            if crate::env_var!("MEMWATCHPATH").is_ok() {
                // the recent path: the last trace entry of each function change, newest first (up to 12)
                let t = crate::gen::TRACE.lock().unwrap();
                let mut path: Vec<(u32, u32)> = Vec::new();
                for e in t.iter().rev() { if path.last().map_or(true, |p| p.0 != e.0) { path.push(*e); if path.len() >= 12 { break; } } }
                eprintln!("    path {:x?}", path);
            }
        }
    });
}

thread_local! {
    /// Debug/harness aid: when Some, every write is logged as (address, length, last traced (function, line), trace length).
    pub static WRITELOG: std::cell::RefCell<Option<Vec<(u32, u32, (u32, u32), usize)>>> = std::cell::RefCell::new(None);
}

// the stale-store rule, origins and the reader check live in crate::taint (2026-12-07); re-exported for the harnesses
pub use crate::taint::{STALE_ORIGIN, TAINT, TAINTMASK, TAINTREADS, UNINIT};
thread_local! {
    /// Harness aid: when Some, reads and writes that no region holds are counted (a dropped write is a harness gap:
    /// e.g. a list cursor kept in an unmapped context block never advances and the walk does not end)
    /// — per 64 KiB page (address >> 16).
    pub static MISSES: std::cell::RefCell<Option<std::collections::BTreeMap<u32, usize>>> = std::cell::RefCell::new(None);
}
/// the hook: one inlined flag load, the body out of line (0.4.0 perf step 2, inlining only)
#[inline(always)]
fn read_hit(a: u32, n: u32, v: u64) {
    if MEM_HOOKS.load(std::sync::atomic::Ordering::Relaxed) { read_hit_on(a, n, v); }
}
#[inline(never)] #[cold]
fn read_hit_on(a: u32, n: u32, v: u64) {
    if crate::slotwatch::enabled() { crate::slotwatch::read(a, n); }   // SLOTWATCH (finding 11 closure)
    if crate::stampwatch::armed() { crate::stampwatch::on_read(a, n, v); }   // STAMPWATCH (FINDINGS P11 reader watch)
    if crate::sitehits::armed() { crate::sitehits::on_read(a, n, v); }   // SITEHITS (RT open-site hit counter)
    crate::taint::on_read(a, n, v);   // stale origins and the reader check (crate::taint)
}

fn miss<T: Default>(a: u32) -> T {
    MISSES.with(|m| if let Some(m) = m.borrow_mut().as_mut() { *m.entry(if crate::env_var!("MISSFULL").is_ok() { a } else { a >> 16 }).or_insert(0) += 1; });
    T::default()
}

// ---- hand-written harness aid: memory dumps for entry-state diffs (freerun DUMPAT / callcheck DUMPCALL) ----
impl Mem {
    /// Writes every region as (base u32, len u32, bytes) to `path`.
    pub fn dump(&self, path: &str) {
        let mut v = Vec::new();
        for (b, d) in &self.regions { v.extend_from_slice(&b.to_le_bytes()); v.extend_from_slice(&(d.len() as u32).to_le_bytes()); d.write_to(&mut v); }
        std::fs::write(path, v).expect("dump");
    }
}
thread_local! {
    /// (function address, entries still to skip, path): kinds::dispatch dumps memory at that handler's entry.
    pub static DUMPAT: std::cell::RefCell<Option<(u32, u32, String)>> = const { std::cell::RefCell::new(None) };
}
thread_local! {
    /// (function address, callback): every generated function with that address calls the callback with the live
    /// memory at its entry (the gate compares at each main_loop entry, nested ones included; hand-written).
    pub static ENTRY_CB: std::cell::RefCell<Option<(u32, Box<dyn FnMut(&mut Mem)>)>> = std::cell::RefCell::new(None);
}
/// Entry hook of every generated function (emitted by c2rs): DUMPAT and ENTRY_CB; a no-op unless armed.
thread_local! {
    /// Leftover-read sites (hand-written harness aid, Advisor 2026-11-18): (function, argument index, offset lo, hi):
    /// at every entry of that function the bytes argument + lo .. + hi become allowed leftover reads for that function.
    pub static LEFTOVER_SITES: std::cell::RefCell<Vec<(u32, usize, u32, u32)>> = const { std::cell::RefCell::new(Vec::new()) };
    /// The allowed (address, reader function) pairs collected in the current step (the gate clears it per step).
    pub static LEFTOVER_ALLOWED: std::cell::RefCell<std::collections::HashSet<(u32, u32)>> = std::cell::RefCell::new(Default::default());
}
/// per PART_STARTS entry the writer's caller kind (BBLIT mark.c by return address): 1 actor (0x44c4b0), 2 shadow
/// (0x44bb50), 3 3D HUD (0x44b370), 4 other (0x40e790)
/// the build counter (render host frame preparation) and BBLIT mark.c's sky-dome table: (actor, build, run)
thread_local! { static PURGED: std::cell::Cell<u32> = const { std::cell::Cell::new(u32::MAX) }; }
thread_local! { pub static DOME_BUILD: std::cell::Cell<u32> = const { std::cell::Cell::new(0) }; }
thread_local! { static DOME: std::cell::RefCell<Vec<(u32, u32, u32)>> = const { std::cell::RefCell::new(Vec::new()) }; }
/// BBLIT mark.c dome_locked: the actor's position (+0xe4 / +0xec) within 400 units of the eye [0x4b38c0] in x and z (eye
/// not at 0, 0) for 4 builds in a row; one test per build, at most 8 actors tracked
/// BBLIT mark.c actor_fl: flag 0x2000000 and (type 9 or flag 0x20000000) = no fog (0x20); the backdrop (type 9) or a dome
/// locked to the eye (sky_dome, dome_locked; L03A's islands / sun) = sky too (0x30); used for parts and billboards (audit B11)
pub fn actor_fl(mem: &Mem, actor: u32) -> u8 {
    if actor < 0x10000 { return 0; }
    let f = mem.u32(actor.wrapping_add(0xc)); let ty = mem.i16(actor.wrapping_add(0x2c));
    if f & 0x200_0000 == 0 || !(ty == 9 || f & 0x2000_0000 != 0) { 0 }
    else if ty == 9 || (crate::env_var!("SKYDOME").as_deref() == Ok("1") && dome_locked(mem, actor)) { 0x30 } else { 0x20 }
}
fn dome_locked(mem: &Mem, actor: u32) -> bool {
    let d = |k: u32| mem.i32(actor.wrapping_add(0xe4 + 4 * k)).wrapping_sub(mem.i32(0x4b38c0 + 4 * k));
    let on_eye = (-399..400).contains(&d(0)) && (-399..400).contains(&d(2)) && (mem.u32(0x4b38c0) | mem.u32(0x4b38c8)) != 0;
    let b = DOME_BUILD.with(|c| c.get());
    DOME.with(|t| {
        let mut t = t.borrow_mut();
        // BBLIT on_begin_build: every 256 builds entries unseen for over 64 builds are forgotten (another level's dome)
        PURGED.with(|p| if b % 256 == 0 && p.get() != b { p.set(b); t.retain(|e| b.wrapping_sub(e.1) <= 64); });
        let k = match t.iter().position(|e| e.0 == actor) {
            Some(k) => k,
            None => { if !on_eye || t.len() == 8 { return false; } t.push((actor, b.wrapping_sub(1), 0)); t.len() - 1 }
        };
        if t[k].1 != b { t[k].1 = b; t[k].2 = if on_eye { t[k].2 + 1 } else { 0 }; }
        t[k].2 >= 4
    })
}
thread_local! { pub static PART_KINDS: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) }; }
thread_local! { pub static PART_STARTS: std::cell::RefCell<Vec<(u32, u32)>> = const { std::cell::RefCell::new(Vec::new()) }; }
/// the pool fill index when each PART_STARTS writer had returned (taken at the next function entry outside 0x411350;
/// u32::MAX while open): the part's own range (flat-actor decals, render/src/decal.rs)
thread_local! { pub static PART_ENDS: std::cell::RefCell<Vec<u32>> = const { std::cell::RefCell::new(Vec::new()) }; }
thread_local! { pub static PART_CTX: std::cell::Cell<(u32, u32)> = const { std::cell::Cell::new((0, 0)) }; }
const HUD_IDENT: [i16; 9] = [4096, 0, 0, 0, 4096, 0, 0, 0, 4096];

/// the PS1's HUD tilt as the PC's part matrix (4096 = 1.0): RotX(50) x RotY(-78), angles in 4096ths of a turn (about
/// 4.4 and -6.9 degrees). Measured on the running PS1 game (USA disc, attract-mode demo levels): its 3D HUD uses
/// diag(1, 0.625, 1) x RotX(50) x RotY(-78) in every level checked. The 0.625 line scale is left out: it maps the
/// PS1's 240 lines to a 4:3 picture, which the PC's 384-line view already does.
fn hud_ps1() -> [i16; 9] {
    let a = |n: f64| n * std::f64::consts::TAU / 4096.0;
    let (sx, cx, sy, cy) = (a(50.0).sin(), a(50.0).cos(), a(-78.0).sin(), a(-78.0).cos());
    let m = [cy, 0.0, sy, sx * sy, cx, -sx * cy, -cx * sy, sx, cx * cy];
    m.map(|v| (v * 4096.0).round() as i16)
}

/// PS1 HUD tilt (Feature::Ps1Hud): the PS1's 3D HUD is drawn tilted (hud_ps1), the PC's with the identity. Only
/// identity matrices are replaced and only ours restored, so an animated part is never touched. Drafted by the local
/// model, reviewed.
pub fn ps1_hud_tilt(mem: &mut Mem, list: u32, on: bool) {
    let hud_ps1 = hud_ps1();
    let mut node_count = 0;
    let mut node = list;
    while node != 0 && node_count < 256 {
        let mut part_count = 0;
        let mut part = mem.u32(node.wrapping_add(0x78));
        while part != 0 && part_count < 64 {
            let mut r = [0i16; 9];
            for i in 0..9 {
                r[i] = mem.i16(part.wrapping_add(0x94 + i as u32 * 2));
            }
            if on && r == HUD_IDENT {
                for i in 0..9 {
                    mem.set_i16(part.wrapping_add(0x94 + i as u32 * 2), hud_ps1[i]);
                }
            } else if !on && r == hud_ps1 {
                for i in 0..9 {
                    mem.set_i16(part.wrapping_add(0x94 + i as u32 * 2), HUD_IDENT[i]);
                }
            }
            part = mem.u32(part);
            part_count += 1;
        }
        node = mem.u32(node);
        node_count += 1;
    }
}
thread_local! {
    /// the overlay list whose parts carry the tilt while its drawer 0x44b370 runs (0 = none)
    static HUD_TILTED: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}
/// STACKLOW=1 (diagnostic, 2026-12-03): every generated function's lowest entry SP, printed by stack_report() at the end
/// of a run (rplay); with each function's frame size it gives the deepest stack reach (port-owned regions must stay above
/// it: the menu text slots at 0x7ffe0000 lay inside 0x4124b0's frame)
thread_local! { static STACKLOW: Option<std::cell::RefCell<std::collections::HashMap<u32, u32>>> = crate::env_var!("STACKLOW").ok().map(|_| Default::default()); }
thread_local! { static POOLW_ON: bool = crate::env_var!("POOLWRITES").is_ok(); static POOLW: std::cell::Cell<u64> = const { std::cell::Cell::new(0) }; }
pub fn stack_report() {
    if POOLW_ON.with(|o| *o) { eprintln!("[poolwrites] 0x40f510/0x40f8f0 writes into the vertex pool: {}", POOLW.with(|c| c.get())); }
    STACKLOW.with(|s| if let Some(m) = s { let mut v: Vec<(u32, u32)> = m.borrow().iter().map(|(f, sp)| (*f, *sp)).collect(); v.sort_by_key(|x| x.1);
        for (f, sp) in v { eprintln!("[stacklow] {f:#08x} {sp:#010x}"); } });
}
pub fn dump_at(mem: &mut Mem, f: u32, args: &[u32]) {
    if f == 0x4065e0 {
        // FINDINGS.md P1: the region headers checked around the parity record (parity passes only)
        let chk = crate::stephash_port::active();
        if chk { mem.check_headers("before the parity record"); }
        crate::stephash_port::on_entry(mem);
        if chk { mem.check_headers("after the parity record"); }
        crate::taint::step_entry();
        crate::stampwatch::step_entry(mem);   // STAMPWATCH: this step's stamp slots
    }
    if f == 0x447d40 { crate::stephash_port::RESETS.fetch_add(1, std::sync::atomic::Ordering::Relaxed); }   // menu rows: the loader's second reset
    if crate::stephash_port::EMITTERS.contains(&f) { crate::stephash_port::EMITTED.store(true, std::sync::atomic::Ordering::Relaxed); }   // menu rows: a 2D quad   // parity runner: per-step hash stream (STEPHASH), taint check (TAINTCHECK)
    STACKLOW.with(|s| if let Some(m) = s { let sp = { let fr = crate::gen::Frame::new(0); fr.0 }; let mut m = m.borrow_mut(); let e = m.entry(f).or_insert(u32::MAX); if sp < *e { *e = sp; } });
    // PS1 ordered drawing (crate::otlog, PS1ORDER=1): the node runs of the part and sprite writers, and the PS1 depth of
    // every vertex the transform writes
    if crate::otlog::enabled() {
        match f {
            0x40f150 => crate::otlog::note_vertices(mem, args.first().copied().unwrap_or(0)),
            0x411350 => crate::otlog::note_part_vertices(mem, args.first().copied().unwrap_or(0)),
            0x44cb90 => crate::otlog::note_object(mem, args.first().copied().unwrap_or(0)),
            0x411b10 | 0x40fe90 | 0x40a6c0 | 0x40b130 | 0x41f800 | 0x44cfa0 => crate::otlog::note_part(mem, f, args),
            0x414590 | 0x414b40 => crate::otlog::note_run(mem, args.first().copied().unwrap_or(0)),
            _ => {}
        }
    }
    if f == 0x44b370 {
        // in levels only (BBLIT hud_gameplay's 2 < id < 100; the PS1 matrix was read in levels, menus not checked)
        let g = mem.u32(0x52fd00);
        let level = if g != 0 { mem.u32(g.wrapping_add(0x10000)) } else { 0 };
        let on = crate::features::on(crate::features::Feature::Ps1Hud) && level > 2 && level < 100;
        if on { let list = args.first().copied().unwrap_or(0); HUD_TILTED.with(|t| t.set(list)); ps1_hud_tilt(mem, list, true); }
    } else if HUD_TILTED.with(|t| t.get()) != 0 && !crate::gen::CALLS.with(|c| c.borrow().contains(&0x44b370)) {
        // the drawer has returned: the game's own matrices again, so no step ends with a tilted matrix (a frame's later
        // calls follow in every step); what stays until the next frame are the vertices drawn with it
        ps1_hud_tilt(mem, HUD_TILTED.with(|t| t.replace(0)), false);
    }
    // vertex identity for the HFR rebuild (hand-written 2026-11-24): the part 0x411b10 is drawing and the pool fill index at
    // its entry; the GL host keys pool vertices not covered by a writer slot as (part, index - entry index)
    if f == 0x411b10 { PART_CTX.with(|c| c.set((args.first().copied().unwrap_or(0), mem.u32(0x623654)))); }
    // the part writer 0x411350 (also called directly, not only through slot 0x7c9618): (pool index at entry, part)
    PART_ENDS.with(|e| { let mut e = e.borrow_mut(); if e.last() == Some(&u32::MAX) && !crate::gen::CALLS.with(|c| c.borrow().iter().rev().skip(1).any(|&g| g == 0x411350)) { *e.last_mut().unwrap() = mem.u32(0x623654); } });
    if f == 0x411350 {
        PART_STARTS.with(|v| v.borrow_mut().push((mem.u32(0x623654), args.first().copied().unwrap_or(0)))); PART_ENDS.with(|e| e.borrow_mut().push(u32::MAX));
        let caller = crate::gen::CALLS.with(|c| { let c = c.borrow(); c.len().checked_sub(2).map(|i| c[i]).unwrap_or(0) });
        // + 0x10: the actor is the backdrop (BBLIT mark.c actor_fl: flag 0x2000000 and type 9 -> NOFOG | SKY), + 0x20: no fog
        // (flag 0x2000000 and flag 0x20000000); the actor is the current object's +0x34 at write time ([0x4efac0])
        let gd = mem.u32(0x4efac0);
        let actor = if gd != 0 { mem.u32(gd.wrapping_add(0x34)) } else { 0 };
        let fl = actor_fl(mem, actor);
        PART_KINDS.with(|v| v.borrow_mut().push(fl | match caller { 0x44c4b0 => 1, 0x44bb50 => 2, 0x44b370 => 3, _ => 4 }));
    }
    poke_tainted(mem, f);
    // BIGLOOP=1 (hand-written debug aid, 2026-11-30 freeze in level 0x33): 0x411ad0 loops over the count at
    // [[obj + 0x14] + 4]; report entries whose count is implausible (> 65536), with the object and its caller
    thread_local! { static BIGLOOP: bool = crate::env_var!("BIGLOOP").is_ok(); }
    if (f == 0x411ad0 || f == 0x411350) && BIGLOOP.with(|b| *b) {
        let obj = args.first().copied().unwrap_or(0);
        let model = mem.u32(obj.wrapping_add(0x14));
        let n = mem.u32(model.wrapping_add(4));
        if n > 65536 {
            let caller = crate::gen::CALLS.with(|c| { let c = c.borrow(); c.len().checked_sub(2).map(|i| c[i]).unwrap_or(0) });
            let head: Vec<u32> = (0..16).map(|k| mem.u32(obj.wrapping_add(4 * k))).collect();
            let mh: Vec<u32> = (0..8).map(|k| mem.u32(model.wrapping_add(4 * k))).collect();
            // the object 0x44c4b0 is walking ([0x4efac0] + 0x34): kind +0x2c (7 = skipped by the original), flags +4, id +0x1c
            let gd = mem.u32(0x4efac0); let w = if gd != 0 { mem.u32(gd.wrapping_add(0x34)) } else { 0 };
            eprintln!("BIGLOOP {f:x} from {caller:x}: obj {obj:#x} model {model:#x} count {n:#x}; obj {head:x?}; model {mh:x?}; walking {w:#x} kind {:#x} flags4 {:#x} id {:#x} parts {:#x}",
                mem.u16(w.wrapping_add(0x2c)), mem.u8(w.wrapping_add(4)), mem.u16(w.wrapping_add(0x1c)), mem.u32(w.wrapping_add(0x78)));
        }
    }
    // POSELOG=1 (debug aid, 2026-11-30 freeze): 0x44e400 (pose_build) entries, once per (actor, model) pair, with the
    // model's mesh table base [model + 0x20] and the level generation, to tie a bad part pointer to its level file
    thread_local! { static POSELOG: Option<std::cell::RefCell<std::collections::HashSet<(u32, u32)>>> = crate::env_var!("POSELOG").ok().map(|_| Default::default()); }
    if f == 0x44e400 { POSELOG.with(|p| if let Some(p) = p { let (a, m) = (args.first().copied().unwrap_or(0), args.get(1).copied().unwrap_or(0)); if p.borrow_mut().insert((a, m)) { eprintln!("POSE actor {a:#x} model {m:#x} meshes {:#x} anim {:#x} part-list {:#x} level {:#x}", mem.u32(m.wrapping_add(0x20)), mem.u32(m.wrapping_add(0x24)), args.get(2).copied().unwrap_or(0), { let g = mem.u32(0x52fd00); if g != 0 { mem.u32(g.wrapping_add(0x10000)) } else { 0 } }); } }); }
    // GLYPHLOG=1 (debug aid, 2026-11-30 freeze: 0x44d100's glyph cursor 0x4b2170 ran past the glyph buffer 0x4b373c of
    // 0x4b3640 entries into the level's model tables): every 0x44d100 entry with the cursor index and the text; prints
    // the last 12 entries once the index passes 3/4 of the capacity, then every entry while over it (300 lines max)
    thread_local! { static GLYPHLOG: std::cell::RefCell<(bool, std::collections::VecDeque<String>, i32)> = std::cell::RefCell::new((crate::env_var!("GLYPHLOG").is_ok(), Default::default(), 300)); }
    if f == 0x44d100 { GLYPHLOG.with(|g| { let mut g = g.borrow_mut(); if !g.0 || g.2 <= 0 { return; }
        let (cur, start, cap, n) = (mem.u32(0x4b2170), mem.u32(0x4b373c), mem.u16(0x4b3640) as i16 as i32, mem.u16(0x4b39a8) as i16 as i32);
        let idx = (cur.wrapping_sub(start) as i32) / 8;
        let t = args.get(1).copied().unwrap_or(0);
        let txt: Vec<u8> = (0..48).map(|k| mem.u8(t.wrapping_add(k))).take_while(|&c| c != 0).collect();
        let line = format!("GLYPH obj {:#x} text {t:#x} {:?} idx {idx} n {n} cap {cap} buf {start:#x} state {:#x}", args.first().copied().unwrap_or(0), String::from_utf8_lossy(&txt), args.get(2).copied().unwrap_or(0));
        if idx * 4 > cap * 3 { for l in g.1.drain(..) { eprintln!("{l}"); } eprintln!("{line}"); g.2 -= 1; }
        else { g.1.push_back(line); if g.1.len() > 12 { g.1.pop_front(); } }
    }); }
    // POSEALL=1 (debug aid, 2026-11-30 freeze on the crate pickup): every 0x44e400 call while the player carries an
    // object ([player + 0x6c] != 0), up to 300 calls: args, the carried object and the model's first 0x30 bytes
    thread_local! { static POSEALL: std::cell::Cell<i32> = std::cell::Cell::new(if crate::env_var!("POSEALL").is_ok() { 300 } else { -1 }); }
    if f == 0x44e400 && POSEALL.with(|c| c.get() > 0) {
        let pl = mem.u32(0x4b324c);
        let carried = if pl > 0x10000 { mem.u32(pl.wrapping_add(0x6c)) } else { 0 };
        if carried != 0 {
            POSEALL.with(|c| c.set(c.get() - 1));
            let m = args.get(1).copied().unwrap_or(0);
            let mh: Vec<u32> = (0..12).map(|k| mem.u32(m.wrapping_add(4 * k))).collect();
            let caller = crate::gen::CALLS.with(|c| { let c = c.borrow(); c.len().checked_sub(2).map(|i| c[i]).unwrap_or(0) });
            eprintln!("POSEALL from {caller:x} args {args:x?} player {pl:#x} carried {carried:#x} model {mh:x?}");
        }
    }
    // ARGLOG=<fn hex> (hand-written debug aid): print each entry's arguments and the innermost caller
    thread_local! { static ARGLOG: Option<u32> = crate::env_var!("ARGLOG").ok().and_then(|x| u32::from_str_radix(x.trim_start_matches("0x"), 16).ok()); }
    ARGLOG.with(|a| if *a == Some(f) { let caller = crate::gen::CALLS.with(|c| { let c = c.borrow(); c.len().checked_sub(2).map(|i| c[i]).unwrap_or(0) }); println!("ARGLOG {f:x} from {caller:x} {:x?}", args); if let Ok(g) = crate::env_var!("ARGG") { println!("ARGG {}", g.split(',').filter_map(|x| u32::from_str_radix(x.trim_start_matches("0x"), 16).ok()).map(|x| format!("{x:x}={:#x}", mem.u32(x))).collect::<Vec<_>>().join(" ")); } if let (Ok(n), Some(&p)) = (crate::env_var!("ARGMEM"), args.first()) { let n: u32 = n.parse().unwrap_or(32); let v: Vec<u8> = (0..n).map(|k| mem.u8(p.wrapping_add(k))).collect(); let nz = v.iter().filter(|&&x| x != 0).count(); if let Ok(fp) = crate::env_var!("ARGMEMFILE") { let _ = std::fs::write(format!("{fp}_{:x}x{:x}", args.get(3).copied().unwrap_or(0), args.get(4).copied().unwrap_or(0)), &v); } println!("ARGMEM {p:#x} nonzero {nz}/{n} head {:02x?}", &v[..crate::env_var!("ARGHEAD").ok().and_then(|x| x.parse().ok()).unwrap_or(48usize).min(v.len())]); } });
    // NEWFN=1 (hand-written debug aid): print every generated function on its first entry, with its caller
    thread_local! { static NEWFN: Option<std::cell::RefCell<std::collections::HashSet<u32>>> = crate::env_var!("NEWFN").ok().map(|_| Default::default()); }
    NEWFN.with(|n| if let Some(n) = n { if n.borrow_mut().insert(f) { let caller = crate::gen::CALLS.with(|c| { let c = c.borrow(); c.len().checked_sub(2).map(|i| c[i]).unwrap_or(0) }); eprintln!("NEWFN {f:x} from {caller:x}"); } });
    LEFTOVER_SITES.with(|s| for &(sf, ai, lo, hi) in s.borrow().iter() {
        if sf == f { if let Some(&b) = args.get(ai) { LEFTOVER_ALLOWED.with(|a| { let mut a = a.borrow_mut(); for o in lo..hi { a.insert((b.wrapping_add(o), f)); } }); } }
    });
    let cb = ENTRY_CB.with(|c| { let mut c = c.borrow_mut(); match c.as_ref() { Some((a, _)) if *a == f => c.take(), _ => None } });
    if let Some((a, mut cb)) = cb { cb(mem); ENTRY_CB.with(|c| { let mut c = c.borrow_mut(); if c.is_none() { *c = Some((a, cb)); } }); }
    DUMPAT.with(|d| {
        let mut d = d.borrow_mut();
        let hit = match d.as_mut() { Some((fa, skip, _)) if *fa == f => { if *skip == 0 { true } else { *skip -= 1; false } } _ => false };
        if hit { let (_, _, p) = d.take().unwrap(); mem.dump(&p); eprintln!("DUMPAT {f:x} -> {p}"); }
    });
}
impl Mem {
    /// Reads a dump written by `dump` (hand-written harness aid).
    pub fn load_dump(path: &str) -> Mem {
        let d = std::fs::read(path).expect("dump"); let mut m = Mem::default(); let mut i = 0;
        while i + 8 <= d.len() { let b = u32::from_le_bytes(d[i..i + 4].try_into().unwrap()); let n = u32::from_le_bytes(d[i + 4..i + 8].try_into().unwrap()) as usize;
            m.push_region(b, d[i + 8..i + 8 + n].to_vec().into()); i += 8 + n; }
        m
    }
}

thread_local! {
    /// (function addresses, ctx range start, ctx range end, value): set by the harness (POKETAINT); None = off.
    pub static POKE_TAINTED: std::cell::RefCell<Option<(Vec<u32>, u32, u32, u16)>> = const { std::cell::RefCell::new(None) };
}
/// At the entry of one of the listed functions, overwrite every byte in [start, end) that is still in the TAINT set
/// with the corresponding byte of `value` (little-endian u16, byte (addr - start) % 2), and count the bytes written.
/// Drafted by the local model (tools/ai_specs/poke_tainted.md); review fixes by Claude: the config match, an invalid
/// `let` statement, and TAINT is an Option around the set.
pub fn poke_tainted(mem: &mut Mem, f: u32) -> usize {
    let Some((addrs, start, end, value)) = POKE_TAINTED.with(|cell| cell.borrow().clone()) else { return 0 };
    if !addrs.contains(&f) { return 0; }
    let value_bytes = value.to_le_bytes();
    // POKESTALE (hand-written variant, 2026-11-18): poke only bytes whose last write was a stale-stack store
    let only_stale = crate::env_var!("POKESTALE").is_ok();
    // POKERANGE=<hex lo>-<hex hi> (ctx offsets; hand-written): restrict the poke to that range of the block
    let (start, end) = match crate::env_var!("POKERANGE").ok().and_then(|r| { let (a, b) = r.split_once('-')?; Some((u32::from_str_radix(a, 16).ok()?, u32::from_str_radix(b, 16).ok()?)) }) {
        Some((a, b)) => (start + a, start + b),
        None => { if crate::env_var!("POKERANGE").is_ok() { panic!("POKERANGE is not <hex lo>-<hex hi>"); } (start, end) } };
    let bytes_to_write: Vec<(u32, u8)> = if only_stale {
        STALE_ORIGIN.with(|o| { let o = o.borrow(); (start..end).filter(|a| o.contains_key(a)).map(|a| (a, value_bytes[((a - start) % 2) as usize])).collect() })
    } else { TAINT.with(|t| match t.borrow().as_ref() {
        Some(set) => (start..end).filter(|a| set.contains(a)).map(|a| (a, value_bytes[((a - start) % 2) as usize])).collect(),
        None => Vec::new(),
    }) };
    for &(addr, byte_val) in &bytes_to_write {
        let origin = STALE_ORIGIN.with(|o| o.borrow().get(&addr).copied());
        mem.set_u8(addr, byte_val);
        if let (true, Some(id)) = (only_stale, origin) { STALE_ORIGIN.with(|o| { o.borrow_mut().insert(addr, id); }); }
        TAINT.with(|t| { if let Some(set) = t.borrow_mut().as_mut() { set.insert(addr); } });
    }
    bytes_to_write.len()
}

#[cfg(test)]
mod ps1_hud_tests {
    use super::*;

    #[test]
    fn tilt_matrix_from_the_angles() {
        // rows 1 and 3 as the PS1 shows them (+-1 rounding); row 2 is the PS1's divided by its 0.625 line scale
        assert_eq!(hud_ps1(), [4067, 0, -489, -37, 4084, -312, 487, 314, 4055]);
    }

    #[test]
    fn tilt_written_and_restored() {
        // two nodes: node A (two parts), node B (one part, animated: not identity)
        let mut m = Mem::default();
        m.add(0x1000, vec![0u8; 0x1000]);
        let (na, nb, p1, p2, p3) = (0x1000u32, 0x1100u32, 0x1200u32, 0x1300u32, 0x1400u32);
        m.set_u32(na, nb); m.set_u32(na + 0x78, p1); m.set_u32(nb, 0); m.set_u32(nb + 0x78, p3);
        m.set_u32(p1, p2); m.set_u32(p2, 0); m.set_u32(p3, 0);
        let put = |m: &mut Mem, p: u32, r: [i16; 9]| for (i, v) in r.iter().enumerate() { m.set_i16(p + 0x94 + i as u32 * 2, *v); };
        let get = |m: &Mem, p: u32| -> [i16; 9] { std::array::from_fn(|i| m.i16(p + 0x94 + i as u32 * 2)) };
        let anim = [4000, 10, 0, 0, 4096, 0, 0, 0, 4096];
        put(&mut m, p1, HUD_IDENT); put(&mut m, p2, HUD_IDENT); put(&mut m, p3, anim);
        ps1_hud_tilt(&mut m, na, true);
        assert_eq!((get(&m, p1), get(&m, p2), get(&m, p3)), (hud_ps1(), hud_ps1(), anim));
        ps1_hud_tilt(&mut m, na, true);   // idempotent
        assert_eq!(get(&m, p1), hud_ps1());
        ps1_hud_tilt(&mut m, na, false);
        assert_eq!((get(&m, p1), get(&m, p2), get(&m, p3)), (HUD_IDENT, HUD_IDENT, anim));
        ps1_hud_tilt(&mut m, 0, true);    // no list: nothing to do
    }
}

/// first-match segments vs the scan (local-model draft from a spec, 2026-12-03; review: edge queries, the clone's index)
#[cfg(test)]
mod segment_tests {
    use super::*;
    use crate::pages::Pages;

    fn lcg(s: &mut u64) -> u64 {
        *s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        *s >> 33
    }

    #[test]
    fn random_overlapping_sets() {
        for seed in 0..200 {
            let mut s = seed as u64;
            let mut m = Mem::default();
            let region_count = 1 + (lcg(&mut s) % 10) as usize;
            for _ in 0..region_count {
                let base = 0x1000 + (lcg(&mut s) % 0x8000) as u32;
                let len = 1 + (lcg(&mut s) % 0x3000) as usize;
                m.add(base, vec![0u8; len]);
            }
            for _ in 0..2000 {
                let a = if lcg(&mut s) % 2 == 0 {
                    0x0f00 + (lcg(&mut s) % 0xb100) as u32
                } else {
                    let region_idx = lcg(&mut s) % region_count as u64;
                    let region = &m.regions()[region_idx as usize];
                    let base = region.0;
                    let len = region.1.len();
                    // a region edge (its base or its end), -8..=8 around it
                    let edge = if lcg(&mut s) % 2 == 0 { base } else { base + len as u32 };
                    edge + (lcg(&mut s) % 17) as u32 - 8
                };
                let len = [1, 2, 4, 8][(lcg(&mut s) % 4) as usize];
                let result1 = m.find(a, len);
                let result2 = m.find_scan(a, len);
                assert_eq!(result1, result2, "seed {}, addr {:#x}, len {}", seed, a, len);
                // Query twice to test caching
                let result3 = m.find(a, len);
                assert_eq!(result1, result3);
            }
        }
    }

    /// the random sets again, spread over many 64 KiB blocks and up to the top of the address space (block table)
    #[test]
    fn random_sets_across_blocks() {
        for seed in 0..100u64 {
            let mut s = seed;
            let mut m = Mem::default();
            let n = 1 + (lcg(&mut s) % 10) as usize;
            for _ in 0..n {
                let base = if lcg(&mut s) % 4 == 0 { 0xfffc_0000 + (lcg(&mut s) % 0x3_0000) as u32 } else { 0x4a_0000 + (lcg(&mut s) % 0x4_0000) as u32 };
                let len = 1 + (lcg(&mut s) % 0x3_0000) as usize;
                let len = len.min((0x1_0000_0000u64 - base as u64) as usize);
                m.add(base, vec![0u8; len]);
            }
            for _ in 0..3000 {
                let r = &m.regions()[(lcg(&mut s) % n as u64) as usize];
                let edge = if lcg(&mut s) % 3 == 0 { r.0 as u64 + r.1.len() as u64 } else if lcg(&mut s) % 2 == 0 { r.0 as u64 } else { (r.0 as u64 & !0xffff) + 0x1_0000 };
                let a = (edge + (lcg(&mut s) % 17)).wrapping_sub(8) as u32;
                let len = [1, 2, 4, 8][(lcg(&mut s) % 4) as usize];
                assert_eq!(m.find(a, len), m.find_scan(a, len), "seed {seed}, addr {a:#x}, len {len}");
            }
        }
    }

    #[test]
    fn straddle_at_the_exe_data_end() {
        let mut m = Mem::default();
        m.add(0x45e000, vec![0x11; 0x53a00]);
        m.push_region(0x4b0000, Pages::zeroed(0x10000));
        
        for a in 0x4b19e0..0x4b1a20 {
            for &len in &[1, 2, 4, 8] {
                let result1 = m.find(a, len);
                let result2 = m.find_scan(a, len);
                assert_eq!(result1, result2, "addr {:#x}, len {}", a, len);
            }
        }

        assert_eq!(m.find(0x4b19fc, 4), Some((0, 0x539fc)));
        assert_eq!(m.find(0x4b19fe, 4), Some((1, 0x19fe)));
        assert_eq!(m.find(0x4b1a00, 4), Some((1, 0x1a00)));
        assert_eq!(m.find(0x4b0000, 4), Some((0, 0x52000)));

        // Interleave test
        for _ in 0..100 {
            assert_eq!(m.find(0x4b1a00, 4), Some((1, 0x1a00)));
            assert_eq!(m.find(0x4b19fe, 4), Some((1, 0x19fe)));
            assert_eq!(m.find(0x4b19fc, 4), Some((0, 0x539fc)));
        }

        m.set_u32(0x4b19fe, 0xaabbccdd);
        assert_eq!(m.u32(0x4b19fe), 0xaabbccdd);
        assert_eq!(m.u8(0x4b19fe), 0x11);
    }

    #[test]
    fn changes_while_cached() {
        // Test case a)
        let mut m = Mem::default();
        m.add(0x2000, vec![1; 0x1000]);
        m.add(0x2800, vec![2; 0x1000]);
        let _ = m.find(0x2900, 4); // Cache hit
        let _ = m.find(0x2900, 4); // Second query to ensure caching
        m.set_region_pages(0, Pages::from(vec![3u8; 0x100]));
        for a in (0x1f00..0x3900).step_by(3) {
            for &len in &[1, 4] {
                let result1 = m.find(a, len);
                let result2 = m.find_scan(a, len);
                assert_eq!(result1, result2);
            }
        }
        assert_eq!(m.find(0x2900, 4), Some((1, 0x100)));

        // Test case b)
        let mut m = Mem::default();
        m.add(0x10000, vec![0; 0x100]);
        let _ = m.find(0x10010, 4); // Cache hit
        m.push_region(0x10080, Pages::zeroed(0x100));
        for a in 0xfff0..0x10200 {
            for &len in &[1, 4] {
                let result1 = m.find(a, len);
                let result2 = m.find_scan(a, len);
                assert_eq!(result1, result2);
            }
        }

        // Test case c)
        let mut m = Mem::default();
        m.add(0x1000, vec![0; 0x100]);
        let mut c = m.clone();
        c.push_region(0x20000, Pages::zeroed(0x100));
        assert_eq!(c.find(0x20010, 4), c.find_scan(0x20010, 4));
        assert_eq!(c.find(0x20010, 4), Some((1, 0x10)));   // review: the pushed region is index 1 (draft had 0)
        assert_eq!(m.find(0x20010, 4), None);
        for a in 0x1000..0x20000 {
            let result1 = m.find(a, 1);
            let result2 = m.find_scan(a, 1);
            assert_eq!(result1, result2);
            let result3 = c.find(a, 1);
            let result4 = c.find_scan(a, 1);
            assert_eq!(result3, result4);
        }
    }
}

/// The fast path's differential test (perf04 2026-12-18; design note section 4, advisor condition 3a; hand-written: the local
/// model's draft did not compile and kept every address inside one region). Two memories with the same regions, one with
/// the page table, one without (the segment lookup, the reference), run the same random operations; after every operation
/// the values, the miss maps, the write-hook log and the copy-on-write count delta must be equal, and every 64 operations
/// (and at the end) the bytes of every region. The regions overlap, start off the page grid, end mid-page; addresses are
/// drawn near region starts and ends, 4 KiB and 64 KiB edges and in unmapped space.
#[cfg(test)]
mod memfast_tests {
    use super::*;
    struct Rng(u64);
    impl Rng { fn next(&mut self) -> u32 { self.0 ^= self.0 << 13; self.0 ^= self.0 >> 7; self.0 ^= self.0 << 17; (self.0 >> 16) as u32 }
               fn below(&mut self, n: u32) -> u32 { self.next() % n.max(1) } }
    fn fill(len: usize, seed: u8) -> Vec<u8> { (0..len).map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed)).collect() }
    fn regions_of(m: &Mem) -> Vec<(u32, Vec<u8>)> { m.regions().iter().map(|(b, p)| (*b, p.to_vec())).collect() }
    fn addr(rng: &mut Rng, m: &Mem) -> u32 {
        let rs = m.regions();
        let (b, p) = &rs[rng.below(rs.len() as u32) as usize];
        let end = b.wrapping_add(p.len() as u32);
        let near = |x: u32, r: &mut Rng| x.wrapping_add(r.below(9)).wrapping_sub(4);
        match rng.below(8) {
            0 => near(*b, rng), 1 => near(end, rng),
            2 => near((b.wrapping_add(rng.below(p.len() as u32))) & !0xfff, rng),
            3 => near((b.wrapping_add(rng.below(p.len() as u32))) & !0xffff, rng),
            4 => 0x3f_0000 + rng.below(0x9_0000),   // around and between the regions, incl. unmapped space
            _ => b.wrapping_add(rng.below(p.len() as u32 + 8)),
        }
    }
    fn log_take() -> Vec<(u32, u32)> { WRITELOG.with(|l| l.borrow_mut().as_mut().map(|v| v.drain(..).map(|e| (e.0, e.1)).collect()).unwrap_or_default()) }
    fn misses() -> std::collections::BTreeMap<u32, usize> { MISSES.with(|m| m.borrow().clone().unwrap_or_default()) }
    fn base_mem(nofast: bool) -> Mem {
        let mut m = Mem::default();
        if nofast { m.set_nofast(); }
        m.add(0x40_0000, fill(0x2_3456, 1));          // ends mid-page
        m.add(0x41_0800, fill(0x8000, 2));            // overlaps the first, off the page grid
        m.add(0x45_0000, fill(0x2_0000, 3));          // page aligned
        m.add(0x46_f000, fill(0x3000, 4));            // overlaps the third's end
        m.add(0x47_8123, fill(0x1_1000, 5));          // off the grid, crosses a 64 KiB edge
        m
    }
    #[test]
    fn fast_path_equals_the_segment_lookup() {
        MEM_HOOKS.store(true, std::sync::atomic::Ordering::Relaxed);
        WRITELOG.with(|l| *l.borrow_mut() = Some(Vec::new()));
        let (mut a, mut b) = (base_mem(false), base_mem(true));
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
        let (mut miss_a, mut miss_b) = (std::collections::BTreeMap::new(), std::collections::BTreeMap::new());
        let mut fast_hits = 0u64;
        for step in 0..20000u32 {
            let op = rng.below(16);
            let x = addr(&mut rng, &a); let y = addr(&mut rng, &a); let v = rng.next(); let n = rng.below(40);
            let dz = rng.below(4) == 0;
            let mut run = |m: &mut Mem, misses_out: &mut std::collections::BTreeMap<u32, usize>| -> (u64, Vec<(u32, u32)>, u64) {
                MISSES.with(|mm| *mm.borrow_mut() = Some(std::mem::take(misses_out)));
                DEMAND_ZERO.with(|d| d.set(dz));
                let cow0 = crate::pages::COW_THREAD.with(|c| c.get());
                let h0 = FAST_HITS.with(|h| h.get());
                let r = match op {
                    0 => m.u8(x) as u64, 1 => m.u16(x) as u64, 2 => m.i16(x) as i64 as u64, 3 => m.u32(x) as u64, 4 => m.i32(x) as i64 as u64,
                    5 => { m.set_u8(x, v as u8); 0 } 6 => { m.set_u16(x, v as u16); 0 } 7 => { m.set_i16(x, v as i16); 0 }
                    8 | 9 => { m.set_u32(x, v); 0 } 10 => { m.set_i32(x, v as i32); 0 }
                    11 => { m.move_bytes(x, y, n); 0 }
                    12 => { m.move_bytes(x, x.wrapping_add(n / 3), n); 0 }   // overlapping, both directions over the run
                    13 => m.f64(x).to_bits() ^ m.u64(y),
                    14 => { m.set_f64(x, f64::from_bits(v as u64 * 0x1_0000_0001)); 0 }
                    _ => m.u32(y) as u64,
                };
                let hits = FAST_HITS.with(|h| h.get()) - h0;
                *misses_out = misses();
                DEMAND_ZERO.with(|d| d.set(false));
                (r, log_take(), crate::pages::COW_THREAD.with(|c| c.get()) - cow0 + (hits << 32))
            };
            let ra = run(&mut a, &mut miss_a);
            let rb = run(&mut b, &mut miss_b);
            fast_hits += ra.2 >> 32;
            assert_eq!(rb.2 >> 32, 0, "the reference took the fast path at step {step}");
            assert_eq!((ra.0, &ra.1, ra.2 & 0xffff_ffff), (rb.0, &rb.1, rb.2 & 0xffff_ffff), "step {step}: op {op} at {x:#x}/{y:#x}");
            assert_eq!(miss_a, miss_b, "step {step}: miss maps");
            match rng.below(97) {
                0 => { a = a.clone(); b = b.clone(); }                                     // clones share pages (copy-on-write)
                1 => { let base = 0x48_0000 + rng.below(0x2_0000) & !0x7ff; let d = fill(0x1800 + rng.below(0x3000) as usize, step as u8);
                       a.push_region(base, crate::pages::Pages::from(d.clone())); b.push_region(base, crate::pages::Pages::from(d)); }
                2 => { let i = rng.below(a.regions().len() as u32) as usize; let d = fill(0x1000 + rng.below(0x8000) as usize, step as u8 ^ 0x55);
                       a.set_region_pages(i, crate::pages::Pages::from(d.clone())); b.set_region_pages(i, crate::pages::Pages::from(d)); }
                _ => {}
            }
            if step % 64 == 0 { assert_eq!(regions_of(&a), regions_of(&b), "step {step}: region bytes"); }
        }
        assert_eq!(regions_of(&a), regions_of(&b), "region bytes at the end");
        WRITELOG.with(|l| *l.borrow_mut() = None);
        // not vacuous: most operations went through the page table on the fast side
        assert!(fast_hits > 10000, "fast path taken only {fast_hits} times");
    }
    #[test]
    fn table_entries_only_for_whole_pages_on_the_grid() {
        let m = base_mem(false);
        // a page inside the first region only, on its grid: an entry; the page holding the first region's end: none
        assert!(m.fast_lookup(0x40_1000, 4).is_some());
        assert!(m.fast_lookup(0x42_3000, 1).is_none(), "the page with the region end 0x423456 must not have an entry");
        // the second region (off the grid, under the first): addresses there belong to the first region
        assert_eq!(m.fast_lookup(0x41_2000, 1).map(|r| r.0), Some(0));
        // the fifth region starts at 0x478123: its pages are off the grid, so none of them has an entry
        assert!(m.fast_lookup(0x47_9000, 4).is_none());
        // an access crossing a page edge never takes the table
        assert!(m.fast_lookup(0x40_1ffe, 4).is_none());
        // MEMFAST off on a memory: no entries
        assert!(base_mem(true).fast_lookup(0x40_1000, 4).is_none());
    }
}
