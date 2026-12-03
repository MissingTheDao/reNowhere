/// A set of byte regions, each at its original address (the arena, the globals 0x4b1800..0x4b4000, the camera
/// block 0x52fce0, the focal 0x4efb30, the pass context at *0x4efac0, the game block). All values little-endian.
#[derive(Debug, Clone, Default)]
pub struct Mem { pub regions: Vec<(u32, crate::pages::Pages)>, last: std::cell::Cell<usize> }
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
                self.regions.push((page, crate::pages::Pages::zeroed(0x10000)));
            }
        }
        for (k, b) in bytes.iter().enumerate() {
            let ad = a.wrapping_add(k as u32);
            if let Some((idx, off)) = self.find(ad, 1) { self.regions[idx].1.set(off, *b); } else { return false; }
        }
        true
    }
    pub fn add(&mut self, base: u32, bytes: Vec<u8>) {
        self.regions.push((base, crate::pages::Pages::from(bytes)));
    }
    /// The region holding [addr, addr + len), and the offset in it; None if no single region holds it.
    pub fn find(&self, addr: u32, len: usize) -> Option<(usize, usize)> {
        // the region of the previous hit first (speed, 2026-11-24); only overlap-free regions are cached (see below)
        let l = self.last.get();
        if let Some((base, data)) = self.regions.get(l) {
            if addr >= *base && addr as usize + len <= *base as usize + data.len() { return Some((l, (addr - base) as usize)); }
        }
        for (idx, (base, data)) in self.regions.iter().enumerate() {
            let base = *base;
            let len_data = data.len();
            if addr >= base && addr as usize + len <= base as usize + len_data {
                // cache only a region no earlier region overlaps: regions DO overlap (exe data 0x45e000.. reaches into
                // 0x4b0000..), and the first match must win (fix 2026-11-24: the cache returned the later copy)
                let (lo, hi) = (base as u64, base as u64 + len_data as u64);
                if !self.regions[..idx].iter().any(|(b, d)| (*b as u64) < hi && lo < *b as u64 + d.len() as u64) { self.last.set(idx); }
                return Some((idx, (addr - base) as usize));
            }
        }
        None
    }
    pub fn u8(&self, a: u32) -> u8 {
        read_hit(a, 1);
        self.find(a, 1).map(|(idx, off)| self.regions[idx].1.get(off)).unwrap_or_else(|| miss(a))
    }
    pub fn u16(&self, a: u32) -> u16 {
        read_hit(a, 2);
        self.find(a, 2).map(|(idx, off)| u16::from_le_bytes(self.regions[idx].1.read::<2>(off)))
            .unwrap_or_else(|| miss(a))
    }
    pub fn i16(&self, a: u32) -> i16 {
        read_hit(a, 2);
        self.find(a, 2).map(|(idx, off)| i16::from_le_bytes(self.regions[idx].1.read::<2>(off)))
            .unwrap_or_else(|| miss(a))
    }
    pub fn u32(&self, a: u32) -> u32 {
        read_hit(a, 4);
        self.find(a, 4).map(|(idx, off)| u32::from_le_bytes(self.regions[idx].1.read::<4>(off)))
            .unwrap_or_else(|| miss(a))
    }
    pub fn i32(&self, a: u32) -> i32 {
        read_hit(a, 4);
        self.find(a, 4).map(|(idx, off)| i32::from_le_bytes(self.regions[idx].1.read::<4>(off)))
            .unwrap_or_else(|| miss(a))
    }
    /// f32 / f64 views (x87 float operands of the generated code)
    pub fn f32(&self, a: u32) -> f32 { f32::from_bits(self.u32(a)) }
    pub fn f64(&self, a: u32) -> f64 { f64::from_bits(self.u32(a) as u64 | (self.u32(a + 4) as u64) << 32) }
    /// 8 raw bytes (Ghidra's untyped 8-byte type, module 4; hand-written).
    pub fn u64(&self, a: u32) -> u64 { self.u32(a) as u64 | (self.u32(a + 4) as u64) << 32 }
    pub fn set_u64(&mut self, a: u32, v: u64) { self.set_u32(a, v as u32); self.set_u32(a + 4, (v >> 32) as u32) }
    pub fn set_f32(&mut self, a: u32, v: f32) { self.set_u32(a, v.to_bits()) }
    pub fn set_f64(&mut self, a: u32, v: f64) { let b = v.to_bits(); self.set_u32(a, b as u32); self.set_u32(a + 4, (b >> 32) as u32) }
    pub fn set_u8(&mut self, a: u32, v: u8) {
        watch_hit(a, 1, v as i64);
        if let Some((idx, off)) = self.find(a, 1) {
            self.regions[idx].1.set(off, v);
        } else if !self.demand_write(a, &[v]) { miss::<u8>(a); }   // dropped write: counted with the unmapped reads
    }
    pub fn set_u16(&mut self, a: u32, v: u16) {
        watch_hit(a, 2, v as i64);
        if let Some((idx, off)) = self.find(a, 2) {
            self.regions[idx].1.write(off, &v.to_le_bytes());
        } else if !self.demand_write(a, &v.to_le_bytes()) { miss::<u8>(a); }   // dropped write: counted with the unmapped reads
    }
    pub fn set_i16(&mut self, a: u32, v: i16) {
        watch_hit(a, 2, v as i64);
        if let Some((idx, off)) = self.find(a, 2) {
            self.regions[idx].1.write(off, &v.to_le_bytes());
        } else if !self.demand_write(a, &v.to_le_bytes()) { miss::<u8>(a); }   // dropped write: counted with the unmapped reads
    }
    pub fn set_u32(&mut self, a: u32, v: u32) {
        watch_hit(a, 4, v as i64);
        if let Some((idx, off)) = self.find(a, 4) {
            self.regions[idx].1.write(off, &v.to_le_bytes());
        } else if !self.demand_write(a, &v.to_le_bytes()) { miss::<u8>(a); }   // dropped write: counted with the unmapped reads
    }
    pub fn set_i32(&mut self, a: u32, v: i32) {
        watch_hit(a, 4, v as i64);
        if let Some((idx, off)) = self.find(a, 4) {
            self.regions[idx].1.write(off, &v.to_le_bytes());
        } else if !self.demand_write(a, &v.to_le_bytes()) { miss::<u8>(a); }   // dropped write: counted with the unmapped reads
    }
}


// Debug aid (hand-written harness code): MEMWATCH=<hex addr> reports every write that covers it, with the last
// C line recorded by the generated code's trace (crate::gen::tr, only for functions generated with --trace).
/// Addresses the port wrote since the set was armed (freerun's write-based classification; hand-written).
thread_local! { pub static DEMAND_ZERO: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
thread_local! { pub static PORTW: std::cell::RefCell<Option<std::collections::HashSet<u32>>> = const { std::cell::RefCell::new(None) }; }
fn watch_hit(a: u32, n: u32, v: i64) {
    if !MEM_HOOKS.load(std::sync::atomic::Ordering::Relaxed) { return; }
    PORTW.with(|p| if let Some(set) = p.borrow_mut().as_mut() { for j in 0..n { set.insert(a + j); } });
    // whether the copied value came from a read of a host-tainted byte (the reader check's own propagation; hand-written)
    let host_copy = LAST_UNINIT_READ.with(|l| l.get().map(|x| x.2).unwrap_or(false));
    UNINIT.with(|u| if let Some(set) = u.borrow_mut().as_mut() {
        let last = LAST_UNINIT_READ.with(|l| l.take());
        STALE_COPIED.with(|sc| {
            let mut sc = sc.borrow_mut();
            for j in 0..n { set.remove(&(a + j)); sc.remove(&(a + j)); }
            if let Some((len, mask, reported)) = last {
                if len == n {
                    for j in 0..n { if mask & (1 << j) != 0 { sc.insert(a + j); } }
                    // a copy is not a use: withdraw the taint read the copy's load reported
                    if reported { TAINTREADS.with(|r| { r.borrow_mut().pop(); }); TAINTMASK.with(|m| { m.borrow_mut().pop(); }); }
                }
            }
        });
    });
    // MEMWATCH=<hex>[,<hex>...]: several addresses (comma list, 2026-11-25)
    thread_local! { static W: Vec<u32> = crate::env_var!("MEMWATCH").map(|x| x.split(',').filter_map(|t| u32::from_str_radix(t.trim().trim_start_matches("0x"), 16).ok()).collect()).unwrap_or_default(); }
    WRITELOG.with(|l| if let Some(v) = l.borrow_mut().as_mut() {
        let t = crate::gen::TRACE.lock().unwrap().len();
        v.push((a, n, crate::gen::where_now(), t));
    });
    TAINT.with(|t| if let Some(set) = t.borrow_mut().as_mut() {
        let last = crate::gen::TRACE.lock().unwrap().last().copied().unwrap_or((0, 0));
        // the stale-store rule applies only while the traced function is the one running (hand-written fix: the last
        // trace entry outlives its function, and every later untraced write was taken for its stale store)
        let st = if crate::gen::where_now().0 == last.0 { stale_bytes(last, n) } else { 0..0 };
        let copied = STALE_COPIED.with(|sc| { let sc = sc.borrow(); (0..n).map(|j| sc.contains(&(a + j))).collect::<Vec<_>>() });
        // a stale-stack copy stays tainted only when it copies a tainted byte (host taint is not the stale rule's)
        for j in 0..n { if st.contains(&j) || (copied[j as usize] && host_copy) { set.insert(a + j); } else { set.remove(&(a + j)); } }
        // stale-stack origin (hand-written, 2026-11-18): bytes whose last write was a stale-stack store (gen/stale.rs)
        // (stale copies too: a copy of uninitialised frame bytes, e.g. 0x4088b0 copying 0x408690's unwritten pad)
        STALE_ORIGIN.with(|o| { let mut o = o.borrow_mut(); for j in 0..n { if st.contains(&j) || copied[j as usize] { o.insert(a + j); } else { o.remove(&(a + j)); } } });
        // TAINTDBG=<hex addr>: report what this write does to that byte's taint (hand-written debug aid)
        if let Some(d) = crate::env_var!("TAINTDBG").ok().and_then(|x| u32::from_str_radix(x.trim_start_matches("0x"), 16).ok()) {
            if a <= d && d < a.wrapping_add(n) { eprintln!("TAINTDBG write {d:x} in {:x?}: stale {} copied {} host_copy {} -> tainted {}", crate::gen::where_now(), st.contains(&(d - a)), copied[(d - a) as usize], host_copy, set.contains(&d)); }
        }
    });
    W.with(|ws| for &w in ws.iter() {
        if a <= w && w < a.wrapping_add(n) {
            eprintln!("MEMWATCH {:x} <- write {:x}/{} value {:#x} in {:x?} (innermost generated function, C line or 0)", w, a, n, v, crate::gen::where_now());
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

/// Bytes of a store that the ORIGINAL takes from an uninitialised stack local (stale stack contents), by the store's
/// traced (function, C line): 0x4081c0 (the high half of its second output word) and 0x408260 (its fourth output word).
/// Since 2026-11-18 the sites come from c2rs (stale_stores: locals stored while (partly) uninitialised), not a hand list.
pub fn stale_bytes(last: (u32, u32), len: u32) -> std::ops::Range<u32> {
    if len != 4 { return 0..0; }
    crate::gen::stale::STALE_STORES.iter().find(|r| (r.0, r.1) == last).map(|r| r.2..r.3).unwrap_or(0..0)
}
thread_local! {
    /// Bytes whose last write was a stale-stack store (the original writes its stack garbage there; masked by origin
    /// in the gate as in callcheck, decision 2026-11-17 (a); kept across steps until overwritten).
    pub static STALE_ORIGIN: std::cell::RefCell<std::collections::HashSet<u32>> = std::cell::RefCell::new(Default::default());
}
thread_local! {
    /// Reader check: when Some, the set of bytes currently holding stale-stack data; reads of them go to TAINTREADS.
    pub static TAINT: std::cell::RefCell<Option<std::collections::HashSet<u32>>> = std::cell::RefCell::new(None);
    /// (address, read length, last traced (function, line)) of every read that touched a stale byte.
    pub static TAINTREADS: std::cell::RefCell<Vec<(u32, u32, (u32, u32))>> = std::cell::RefCell::new(Vec::new());
    /// Per TAINTREADS entry: which bytes of the read were tainted at the time of the read (bit j = byte a + j).
    pub static TAINTMASK: std::cell::RefCell<Vec<u32>> = std::cell::RefCell::new(Vec::new());
}
thread_local! {
    /// Harness aid: when Some, reads and writes that no region holds are counted (a dropped write is a harness gap:
    /// e.g. a list cursor kept in an unmapped context block never advances and the walk does not end)
    /// — per 64 KiB page (address >> 16).
    pub static MISSES: std::cell::RefCell<Option<std::collections::BTreeMap<u32, usize>>> = std::cell::RefCell::new(None);
}
thread_local! {
    /// Stale tracking (harness aid): when Some, frame bytes not yet written since frame entry (the original's
    /// uninitialised stack). A read of such bytes directly followed by a store of the same width marks the stored
    /// bytes STALE_COPIED (the original copies its stack garbage there, e.g. 0x408640's matrix pad); every write
    /// clears the bytes it covers from both sets first.
    pub static UNINIT: std::cell::RefCell<Option<std::collections::HashSet<u32>>> = std::cell::RefCell::new(None);
    pub static STALE_COPIED: std::cell::RefCell<std::collections::HashSet<u32>> = std::cell::RefCell::new(Default::default());
    static LAST_UNINIT_READ: std::cell::Cell<Option<(u32, u32, bool)>> = std::cell::Cell::new(None);   // (len, byte mask, reported as a taint read)
}
fn read_hit(a: u32, n: u32) {
    if !MEM_HOOKS.load(std::sync::atomic::Ordering::Relaxed) { return; }
    UNINIT.with(|u| if let Some(set) = u.borrow().as_ref() {
        // uninitialised frame bytes, or bytes already holding a stale copy (propagates through further copies)
        let mask = STALE_COPIED.with(|sc| { let sc = sc.borrow();
            (0..n).filter(|j| set.contains(&(a + j)) || sc.contains(&(a + j))).fold(0u32, |m, j| m | 1 << j) });
        LAST_UNINIT_READ.with(|l| l.set(if mask != 0 { Some((n, mask, false)) } else { None }));
    });
    TAINT.with(|t| if let Some(set) = t.borrow().as_ref() {
        if (0..n).any(|j| set.contains(&(a + j))) {
            TAINTREADS.with(|r| r.borrow_mut().push((a, n, crate::gen::where_now())));
            TAINTMASK.with(|m| m.borrow_mut().push((0..n).filter(|j| set.contains(&(a + j))).fold(0u32, |x, j| x | 1 << j)));
            if let Some(d) = crate::env_var!("TAINTDBG").ok().and_then(|x| u32::from_str_radix(x.trim_start_matches("0x"), 16).ok()) {
                if a <= d && d < a.wrapping_add(n) { eprintln!("TAINTDBG tainted read {d:x} in {:x?}", crate::gen::where_now()); }
            }
            // only a read of stale (copied / uninitialised) bytes may be withdrawn as a copy; other tainted reads count
            LAST_UNINIT_READ.with(|l| if let Some((len, mask, _)) = l.get() { l.set(Some((len, mask, true))); });
        }
    });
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
/// the tilt was written at least once (the list is walked to restore it after the toggle goes off; never walked before)
static HUD_TILTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn dump_at(mem: &mut Mem, f: u32, args: &[u32]) {
    if f == 0x44b370 {
        // in levels only (BBLIT hud_gameplay's 2 < id < 100; the PS1 matrix was read in levels, menus not checked)
        let g = mem.u32(0x52fd00);
        let level = if g != 0 { mem.u32(g.wrapping_add(0x10000)) } else { 0 };
        let on = crate::features::on(crate::features::Feature::Ps1Hud) && level > 2 && level < 100;
        if on || HUD_TILTED.load(std::sync::atomic::Ordering::Relaxed) {
            HUD_TILTED.store(on, std::sync::atomic::Ordering::Relaxed);
            ps1_hud_tilt(mem, args.first().copied().unwrap_or(0), on);
        }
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
            m.regions.push((b, d[i + 8..i + 8 + n].to_vec().into())); i += 8 + n; }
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
        STALE_ORIGIN.with(|o| { let o = o.borrow(); (start..end).filter(|a| o.contains(a)).map(|a| (a, value_bytes[((a - start) % 2) as usize])).collect() })
    } else { TAINT.with(|t| match t.borrow().as_ref() {
        Some(set) => (start..end).filter(|a| set.contains(a)).map(|a| (a, value_bytes[((a - start) % 2) as usize])).collect(),
        None => Vec::new(),
    }) };
    for &(addr, byte_val) in &bytes_to_write {
        mem.set_u8(addr, byte_val);
        if only_stale { STALE_ORIGIN.with(|o| { o.borrow_mut().insert(addr); }); }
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
