//! Step-hash record v4 (the parity runner's recorder): unmasked per-step streams. Every region of stephash::regions is translated whole, cut into 4 KiB chunks,
//! and the raw bytes of every chunk whose hash changed since this side's previous record are stored (all chunks of a
//! region whose address, length or readable state changed, and all chunks at a keyframe). The mask table is applied at
//! compare time on both sides by one code path (stepmask::region_mask, stephash::menu_check), so a mask change needs no
//! re-run. Hand-written (local model held off by GPU runs), 2026-12-08.
//!
//! Stream (little endian): header "RNM4", u32 version 4, u32 chunk size, u32 region count, u16 + writer id, u32 layout
//! count + layout root addresses, u64 layout hash. Step record: u8 1, u32 step, u32 capture point, u8 keyframe, 8 x u32
//! root values (raw, not translated), u32 block count + (port, orig, len) per block (the translation the writer applied;
//! the original writes none), per region (u32 addr, u32 len, u8 readable, u64 region hash = fold of its chunk hashes, 0
//! when unreadable), u32 side pair count + (key, value) pairs, u32 chunk count + (u8 region, u32 chunk, u64 FNV-64, raw
//! bytes) per chunk. End record: u8 2, u32 step record count.
use super::stephash as sh;
use super::stepmask as sm;
use std::cell::Cell;
use std::collections::HashMap;
use std::io::{self, Read, Write};

pub const MAGIC: &[u8; 4] = b"RNM4";
pub const VERSION: u32 = 4;
pub const CHUNK: usize = 4096;
pub const KEYFRAME_EVERY: u32 = 1000;
/// Side data keys (opaque to the writer; each side writes only what it observes itself). Keys >= CURSOR_KEYS are a
/// dead row's cursor address, the value its u32 at this step.
pub const K_MENU: u32 = 1;
pub const K_LOADER: u32 = 2;
pub const K_CARRIED: u32 = 3;
pub const K_EMITTED: u32 = 4;
pub const K_GLYPHS: u32 = 5;
pub const CURSOR_KEYS: u32 = 0x1000;
/// the game block pointer (region 27's address; no region covers it, the compare reads it from region 27's address)
const GAME_PTR: u32 = 0x52fd00;
const TAG_STEP: u8 = 1;
const TAG_END: u8 = 2;

pub fn layout_hash(layout: &[u32]) -> u64 { sm::fnv(&layout.iter().flat_map(|a| a.to_le_bytes()).collect::<Vec<_>>()) }
/// A region's hash: FNV-64 over its chunk hashes in order (little endian).
pub fn fold(chunks: &[u64]) -> u64 { sm::fnv(&chunks.iter().flat_map(|h| h.to_le_bytes()).collect::<Vec<_>>()) }
fn chunk_hashes(b: &[u8]) -> Vec<u64> { b.chunks(CHUNK).map(sm::fnv).collect() }
fn nchunks(len: u32) -> usize { (len as usize).div_ceil(CHUNK) }
fn chunk_range(len: u32, c: usize) -> std::ops::Range<usize> { c * CHUNK..((c + 1) * CHUNK).min(len as usize) }

/// One region of a step as the writer stores it: the translated address, the length, the translated bytes (None:
/// unreadable, its own state).
#[derive(Clone, Debug)]
pub struct RegionIn { pub addr: u32, pub len: u32, pub bytes: Option<Vec<u8>> }

/// The regions of stephash::regions with record()'s rules: address 0, length 0 or > 8 MiB unreadable; v3 regions >= 28
/// unreadable -> zeros; every readable region translated whole (sm::translate at its own address), its address through
/// translate_addr.
pub fn side_regions(s: &dyn sh::Side, blocks: &[sm::Block]) -> Vec<RegionIn> {
    sh::regions(s).into_iter().enumerate().map(|(idx, (addr, len))| {
        let b = if addr == 0 || len == 0 || len > 0x800000 { None } else { s.bytes(addr, len) };
        let b = if b.is_none() && idx >= 28 && addr != 0 { Some(vec![0u8; len as usize]) } else { b };
        let b = b.map(|mut v| { assert_eq!(v.len(), len as usize, "Side::bytes length"); sm::translate(&mut v, addr, blocks); v });
        RegionIn { addr: sm::translate_addr(addr, blocks), len, bytes: b }
    }).collect()
}

struct Prev { addr: u32, len: u32, readable: bool, chunks: Vec<u64> }

pub struct Writer4<W: Write> { w: W, prev: Vec<Option<Prev>>, count: u32, every: u32, layout: Vec<u32> }

impl<W: Write> Writer4<W> {
    /// `layout`: the root addresses (layout input, at most stephash::ROOTS) whose raw u32 values each record carries.
    pub fn new(mut w: W, writer_id: &str, layout: &[u32]) -> io::Result<Self> {
        assert!(layout.len() <= sh::ROOTS && writer_id.len() < 0x10000);
        let mut h = MAGIC.to_vec();
        for v in [VERSION, CHUNK as u32, sh::N as u32] { h.extend_from_slice(&v.to_le_bytes()); }
        h.extend_from_slice(&(writer_id.len() as u16).to_le_bytes()); h.extend_from_slice(writer_id.as_bytes());
        h.extend_from_slice(&(layout.len() as u32).to_le_bytes());
        for a in layout { h.extend_from_slice(&a.to_le_bytes()); }
        h.extend_from_slice(&layout_hash(layout).to_le_bytes());
        w.write_all(&h)?;
        Ok(Writer4 { w, prev: Vec::new(), count: 0, every: KEYFRAME_EVERY, layout: layout.to_vec() })
    }
    pub fn keyframe_every(mut self, n: u32) -> Self { self.every = n.max(1); self }
    pub fn get_ref(&self) -> &W { &self.w }

    /// One step from a side's memory: the layout roots' raw values, the regions as side_regions builds them.
    pub fn step(&mut self, s: &dyn sh::Side, step: u32, capture: u32, blocks: &[sm::Block], side: &[(u32, u32)]) -> io::Result<()> {
        let roots: Vec<u32> = self.layout.iter().map(|&a| s.rd32(a)).collect();
        let regs = side_regions(s, blocks);
        self.step_raw(step, capture, &roots, blocks, &regs, side)
    }

    /// One step from prepared regions (already translated).
    pub fn step_raw(&mut self, step: u32, capture: u32, roots: &[u32], blocks: &[sm::Block], regs: &[RegionIn], side: &[(u32, u32)]) -> io::Result<()> {
        assert!(regs.len() == sh::N && roots.len() <= sh::ROOTS);
        let key = self.count % self.every == 0;
        let mut out = vec![TAG_STEP];
        let p32 = |o: &mut Vec<u8>, v: u32| o.extend_from_slice(&v.to_le_bytes());
        p32(&mut out, step); p32(&mut out, capture); out.push(key as u8);
        for i in 0..sh::ROOTS { p32(&mut out, roots.get(i).copied().unwrap_or(0)); }
        p32(&mut out, blocks.len() as u32);
        for b in blocks { p32(&mut out, b.port); p32(&mut out, b.orig); p32(&mut out, b.len); }
        if self.prev.len() < regs.len() { self.prev.resize_with(regs.len(), || None); }
        let (mut chunks, mut n) = (Vec::new(), 0u32);
        for (i, r) in regs.iter().enumerate() {
            let hashes = r.bytes.as_ref().map(|b| { assert_eq!(b.len(), r.len as usize, "region {i} bytes"); chunk_hashes(b) });
            p32(&mut out, r.addr); p32(&mut out, r.len); out.push(r.bytes.is_some() as u8);
            out.extend_from_slice(&hashes.as_ref().map_or(0, |h| fold(h)).to_le_bytes());
            if let (Some(b), Some(h)) = (&r.bytes, &hashes) {
                let same = |p: &Prev| p.addr == r.addr && p.len == r.len && p.readable;
                let old = self.prev[i].as_ref().filter(|p| !key && same(p));
                for (c, &ch) in h.iter().enumerate() {
                    if old.is_some_and(|p| p.chunks[c] == ch) { continue; }
                    chunks.push(i as u8); p32(&mut chunks, c as u32); chunks.extend_from_slice(&ch.to_le_bytes());
                    chunks.extend_from_slice(&b[chunk_range(r.len, c)]);
                    n += 1;
                }
            }
            self.prev[i] = Some(Prev { addr: r.addr, len: r.len, readable: r.bytes.is_some(), chunks: hashes.unwrap_or_default() });
        }
        p32(&mut out, side.len() as u32);
        for &(k, v) in side { p32(&mut out, k); p32(&mut out, v); }
        p32(&mut out, n);
        out.extend_from_slice(&chunks);
        self.w.write_all(&out)?;
        self.count += 1;
        Ok(())
    }

    /// The end record (step count) and flush. A stream without it is truncated.
    pub fn finish(mut self) -> io::Result<W> {
        let mut e = vec![TAG_END]; e.extend_from_slice(&self.count.to_le_bytes());
        self.w.write_all(&e)?; self.w.flush()?;
        Ok(self.w)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rec4Error { Format(String), Truncated(String), Corrupt(String) }
impl std::fmt::Display for Rec4Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self { Rec4Error::Format(s) => write!(f, "FORMAT: {s}"), Rec4Error::Truncated(s) => write!(f, "TRUNCATED: {s}"), Rec4Error::Corrupt(s) => write!(f, "CORRUPT: {s}") }
    }
}

#[derive(Debug, Clone)]
pub struct Header4 { pub writer: String, pub layout: Vec<u32>, pub layout_fnv: u64, pub regions: usize }
impl Header4 {
    /// a NORENDER pass wrote this stream (the word `norender` in the writer id)
    pub fn norender(&self) -> bool { self.writer.split_whitespace().any(|w| w == "norender") }
}
/// The gates a stream may feed (DM 2026-12-09, NORENDER condition 3): `state` (the step hashes) and `video` (rframe renders
/// the saved states offline) take any port stream; `live` (the live frame grabs), `av` and `bless` need a pass with the
/// port's renderer and refuse a NORENDER stream. An unknown gate name is an error.
pub fn gate_allows(h: &Header4, gate: &str) -> Result<(), String> {
    match gate {
        "state" | "video" => Ok(()),
        "live" | "av" | "bless" if h.norender() => Err(format!("the {gate} gate refuses a NORENDER stream (writer '{}'): it needs a pass with the renderer", h.writer)),
        "live" | "av" | "bless" => Ok(()),
        g => Err(format!("unknown gate '{g}' (state, video, live, av, bless)")),
    }
}

/// A region's current state as rebuilt by the reader.
#[derive(Debug, Clone, Default)]
pub struct RegCur { pub addr: u32, pub len: u32, pub readable: bool, pub hash: u64, pub chunks: Vec<u64>, pub bytes: Vec<u8>, have: Vec<bool> }

#[derive(Debug, Clone)]
pub struct Step4 {
    pub step: u32, pub capture: u32, pub keyframe: bool, pub roots: Vec<u32>, pub blocks: Vec<sm::Block>, pub side: Vec<(u32, u32)>,
    /// chunks carried by this record per region
    pub emitted: Vec<u32>,
    /// Some: the rebuilt state of this step cannot be trusted (a gap before it, up to the next keyframe; a stream that
    /// does not start with a keyframe)
    pub invalid: Option<String>,
}
impl Step4 { pub fn get(&self, k: u32) -> Option<u32> { self.side.iter().find(|p| p.0 == k).map(|p| p.1) } }

pub struct Reader4<R: Read> { r: R, pub header: Header4, regs: Vec<RegCur>, last: Option<u32>, count: u32, bad: Option<String>, ended: bool }

impl<R: Read> Reader4<R> {
    fn rd(&mut self, buf: &mut [u8], what: &str) -> Result<(), Rec4Error> {
        self.r.read_exact(buf).map_err(|e| if e.kind() == io::ErrorKind::UnexpectedEof { Rec4Error::Truncated(format!("stream ends inside {what} (after {} step records)", self.count)) } else { Rec4Error::Format(format!("read: {e}")) })
    }
    fn u8(&mut self, w: &str) -> Result<u8, Rec4Error> { let mut b = [0u8; 1]; self.rd(&mut b, w)?; Ok(b[0]) }
    fn u32(&mut self, w: &str) -> Result<u32, Rec4Error> { let mut b = [0u8; 4]; self.rd(&mut b, w)?; Ok(u32::from_le_bytes(b)) }
    fn u64(&mut self, w: &str) -> Result<u64, Rec4Error> { let mut b = [0u8; 8]; self.rd(&mut b, w)?; Ok(u64::from_le_bytes(b)) }

    pub fn new(r: R) -> Result<Self, Rec4Error> {
        let mut s = Reader4 { r, header: Header4 { writer: String::new(), layout: Vec::new(), layout_fnv: 0, regions: 0 }, regs: Vec::new(), last: None, count: 0, bad: None, ended: false };
        let mut m = [0u8; 4]; s.rd(&mut m, "the header")?;
        if &m != MAGIC { return Err(Rec4Error::Format("not a record v4 stream (magic)".into())); }
        let (v, c, n) = (s.u32("the header")?, s.u32("the header")?, s.u32("the header")?);
        if v != VERSION || c as usize != CHUNK || n as usize != sh::N { return Err(Rec4Error::Format(format!("version {v} chunk {c} regions {n} (want {VERSION} {CHUNK} {})", sh::N))); }
        let mut l = [0u8; 2]; s.rd(&mut l, "the header")?;
        let mut id = vec![0u8; u16::from_le_bytes(l) as usize]; s.rd(&mut id, "the header")?;
        let nl = s.u32("the header")?;
        if nl as usize > sh::ROOTS { return Err(Rec4Error::Format(format!("{nl} layout roots"))); }
        let layout = (0..nl).map(|_| s.u32("the header")).collect::<Result<Vec<_>, _>>()?;
        let lf = s.u64("the header")?;
        if lf != layout_hash(&layout) { return Err(Rec4Error::Corrupt("header layout hash does not match its root list".into())); }
        s.header = Header4 { writer: String::from_utf8_lossy(&id).into_owned(), layout, layout_fnv: lf, regions: n as usize };
        s.regs = vec![RegCur::default(); n as usize];
        Ok(s)
    }

    /// The rebuilt regions after the last next().
    pub fn regions(&self) -> &[RegCur] { &self.regs }

    /// The next step (its regions in regions()); Ok(None) after a consistent end record.
    pub fn next(&mut self) -> Result<Option<Step4>, Rec4Error> {
        if self.ended { return Ok(None); }
        let mut t = [0u8; 1];
        match self.r.read(&mut t) {
            Ok(0) => return Err(Rec4Error::Truncated(format!("no end record after {} step records", self.count))),
            Ok(_) => {}
            Err(e) => return Err(Rec4Error::Format(format!("read: {e}"))),
        }
        match t[0] {
            TAG_END => {
                let n = self.u32("the end record")?;
                if n != self.count { return Err(Rec4Error::Truncated(format!("end record counts {n} step records, the stream has {}", self.count))); }
                let mut x = [0u8; 1];
                if self.r.read(&mut x).map_err(|e| Rec4Error::Format(format!("read: {e}")))? != 0 { return Err(Rec4Error::Format("data after the end record".into())); }
                self.ended = true;
                return Ok(None);
            }
            TAG_STEP => {}
            x => return Err(Rec4Error::Format(format!("record tag {x} after {} step records", self.count))),
        }
        let w = "a step record";
        let (step, capture, key) = (self.u32(w)?, self.u32(w)?, self.u8(w)? != 0);
        let gap = match self.last { Some(l) if step != l.wrapping_add(1) => Some(format!("gap: step {step} follows step {l}")), None if !key => Some("the stream starts without a keyframe".into()), _ => None };
        if key { self.bad = None; } else if let Some(g) = &gap { self.bad = Some(g.clone()); }
        let invalid = gap.or_else(|| self.bad.clone());
        self.last = Some(step);
        self.count += 1;
        let roots = (0..sh::ROOTS).map(|_| self.u32(w)).collect::<Result<Vec<_>, _>>()?;
        let nb = self.u32(w)?;
        if nb > 256 { return Err(Rec4Error::Format(format!("step {step}: {nb} blocks"))); }
        let blocks = (0..nb).map(|_| Ok(sm::Block { port: self.u32(w)?, orig: self.u32(w)?, len: self.u32(w)? })).collect::<Result<Vec<_>, Rec4Error>>()?;
        let mut reset = vec![false; self.regs.len()];
        for i in 0..self.regs.len() {
            let (addr, len, readable, hash) = (self.u32(w)?, self.u32(w)?, self.u8(w)? != 0, self.u64(w)?);
            if readable && len > 0x800000 { return Err(Rec4Error::Format(format!("step {step} region {i}: length {len:#x}"))); }
            let r = &mut self.regs[i];
            if key || r.addr != addr || r.len != len || r.readable != readable || (readable && r.have.len() != nchunks(len)) {
                reset[i] = true;
                let n = if readable { nchunks(len) } else { 0 };
                *r = RegCur { addr, len, readable, hash, chunks: vec![0; n], bytes: if readable { vec![0; len as usize] } else { Vec::new() }, have: vec![false; n] };
            }
            r.hash = hash;
        }
        let ns = self.u32(w)?;
        if ns > 0x10000 { return Err(Rec4Error::Format(format!("step {step}: {ns} side pairs"))); }
        let side = (0..ns).map(|_| Ok((self.u32(w)?, self.u32(w)?))).collect::<Result<Vec<_>, Rec4Error>>()?;
        let nc = self.u32(w)?;
        let mut emitted = vec![0u32; self.regs.len()];
        let mut raw = vec![0u8; CHUNK];
        for _ in 0..nc {
            let (ri, c, h) = (self.u8(w)? as usize, self.u32(w)? as usize, self.u64(w)?);
            let Some(r) = self.regs.get(ri) else { return Err(Rec4Error::Format(format!("step {step}: chunk of region {ri}"))) };
            if !r.readable || c >= r.have.len() { return Err(Rec4Error::Format(format!("step {step}: chunk {c} of region {ri} (readable {}, {} chunks)", r.readable, r.have.len()))); }
            let rg = chunk_range(r.len, c);
            let n = rg.len();
            self.rd(&mut raw[..n], w)?;
            if sm::fnv(&raw[..n]) != h { return Err(Rec4Error::Corrupt(format!("step {step} region {ri} chunk {c}: raw bytes do not hash to the chunk hash"))); }
            let r = &mut self.regs[ri];
            r.bytes[rg].copy_from_slice(&raw[..n]); r.chunks[c] = h; r.have[c] = true;
            emitted[ri] += 1;
        }
        // self-check: every rebuilt region hash against the recorded one (skipped only while the state is stale after a
        // gap; a region reset at this step is complete either way)
        for (i, r) in self.regs.iter().enumerate() {
            if !r.readable { if r.hash != 0 { return Err(Rec4Error::Corrupt(format!("step {step} region {i}: unreadable with hash {:#x}", r.hash))); } continue; }
            if invalid.is_some() && !reset[i] { continue; }
            if r.have.iter().any(|h| !h) { return Err(Rec4Error::Corrupt(format!("step {step} region {i}: chunks missing after a reset"))); }
            if fold(&r.chunks) != r.hash { return Err(Rec4Error::Corrupt(format!("step {step} region {i}: rebuilt region hash differs from the recorded one"))); }
        }
        Ok(Some(Step4 { step, capture, keyframe: key, roots, blocks, side, emitted, invalid }))
    }
}

/// A side's rebuilt memory for the mask rows: reads covered by a readable region; the game pointer from region 27's
/// address. Uncovered reads return 0 and are remembered (the verdict is then UNRESOLVED).
struct Snap<'a> { regs: &'a [RegCur], miss: Cell<Option<u32>> }
impl Snap<'_> {
    fn range(&self, a: u32, n: u32) -> Option<&[u8]> {
        self.regs.iter().find(|r| r.readable && a >= r.addr && a as u64 + n as u64 <= r.addr as u64 + r.len as u64).map(|r| { let o = (a - r.addr) as usize; &r.bytes[o..o + n as usize] })
    }
    fn rd32(&self, a: u32) -> u32 {
        if a == GAME_PTR { return self.regs.get(27).map_or(0, |r| r.addr); }
        match self.range(a, 4) { Some(b) => u32::from_le_bytes(b.try_into().unwrap()), None => { if self.miss.get().is_none() { self.miss.set(Some(a)); } 0 } }
    }
    fn rd16(&self, a: u32) -> i16 {
        match self.range(a, 2) { Some(b) => i16::from_le_bytes(b.try_into().unwrap()), None => { if self.miss.get().is_none() { self.miss.set(Some(a)); } 0 } }
    }
}

pub struct Inputs<'a> {
    pub rows: &'a [sm::Row],
    /// FNV of the table file (reported); `expect_table`: the manifest's value, a mismatch refuses
    pub table_fnv: u64, pub expect_table: Option<u64>,
    /// the layout input: root addresses (both streams' headers must carry exactly this list)
    pub layout: &'a [u32],
    /// port.stale.txt (sm::parse_stale): the cond rows' stale source for both sides
    pub stale: Option<&'a HashMap<u32, Vec<(u32, u32, String)>>>,
    /// port.menudraw.txt (sm::parse_menudraw): the port's menu flags and cursors; without it, the port stream's side data
    pub menudraw: Option<&'a sm::MenuDraw>,
    /// the gate this compare feeds (gate_allows; None = `state`)
    pub gate: Option<&'a str>,
    /// the base region (DM 2026-12-10, region 13 rule option c, per byte): after the table's rows, a byte of this region that
    /// differs at the first compared record and holds that same value on BOTH sides later is residue (`base`); any other
    /// unmasked differing byte of the region is a DIFFER. None: the region is judged like every other
    pub base_region: Option<usize>,
    /// the scored step range [from, to] of the base-region judgement (DM 2026-12-10): unexplained bytes outside it are their
    /// own class (`out_bytes`, still DIFFER steps), never dropped or folded into `left_bytes`; None = every step scored
    pub scored: Option<(u32, u32)>,
}

#[derive(Debug, Default)]
pub struct Report {
    pub steps: usize, pub equal: usize, pub masked: usize, pub differ: usize, pub unresolved: usize, pub invalid: usize,
    pub first: Option<String>, pub fatal: Option<String>, pub menu: Option<sh::MenuVerdict>, pub table_fnv: u64,
    /// the count rows' masked bytes and slot-steps on the original side, per level (a level starts at the first step and
    /// at every record whose loader flag is set): (level start step, [(table row index, bytes, slot-steps)])
    pub counts: Vec<(u32, Vec<(usize, u64, u64)>)>,
    /// the base region's judgement (Inputs::base_region): byte counts per class and the captured residue offsets
    pub base: Option<BaseRegion>,
}

/// Inputs::base_region's result: `captured_at` the first compared step (None: no record compared), `offsets` the residue
/// bytes, and the differing bytes per class summed over all steps: masked by a row, base residue, left (DIFFER)
#[derive(Debug, Default, Clone)]
pub struct BaseRegion { pub idx: usize, pub captured_at: Option<u32>, pub offsets: Vec<u32>, pub row_bytes: u64, pub base_bytes: u64, pub left_bytes: u64,
    /// the unexplained bytes per offset: (offset, steps, first step), by offset
    pub left: Vec<(u32, u64, u32)>,
    /// the scored range as given; unexplained bytes outside it per offset (offset, steps, first step) and their sum
    pub scored: Option<(u32, u32)>, pub out_bytes: u64, pub out: Vec<(u32, u64, u32)>,
    /// residue bytes that lie on a cond row's offset whose condition was not met (offset, steps): printed, never silent
    pub row_residue: Vec<(u32, u64)> }
impl std::fmt::Debug for sh::MenuVerdict {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { write!(f, "MenuVerdict {{ fails: {:?}, flagged: {} }}", self.fails, self.flagged) }
}
impl Report {
    pub fn ok(&self) -> bool {
        self.fatal.is_none() && self.differ + self.unresolved + self.invalid == 0 && self.menu.as_ref().is_none_or(|m| m.fails.is_empty())
    }
}

enum Rv { Masked, Differ(u32) }

/// The v3 masked comparison of one region (masked bytes count as 0 on their side, as fnv_masked hashes them). Raw-equal
/// regions are equal without masks (see the module notes on the deviation).
fn region_verdict(p: &RegCur, o: &RegCur, pm: &[bool], om: &[bool]) -> Rv {
    let all = pm != om;
    for c in 0..p.chunks.len() {
        if !all && p.chunks[c] == o.chunks[c] { continue; }
        for j in chunk_range(p.len, c) {
            let (a, b) = (if pm[j] { 0 } else { p.bytes[j] }, if om[j] { 0 } else { o.bytes[j] });
            if a != b { return Rv::Differ(j as u32); }
        }
    }
    Rv::Masked
}

fn caught<T>(f: impl FnOnce() -> T) -> Result<T, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).map_err(|e| e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_else(|| "panic".into()))
}

/// a v3-shaped record holding what menu_check reads: step, slot 17 (0, bits, dead bytes), regions 32 and 33
fn synth(step: u32, bits: u32, dead: u32, r32: (u32, u32, u64), r33: (u32, u32, u64)) -> Vec<u8> {
    let mut v = vec![0u8; sh::RECORD_LEN];
    let put = |v: &mut Vec<u8>, o: usize, b: &[u8]| v[o..o + b.len()].copy_from_slice(b);
    put(&mut v, 0, &step.to_le_bytes()); put(&mut v, 4, &(sh::ROOTS as u32).to_le_bytes()); put(&mut v, 8 + sh::ROOTS * 4, &(sh::N as u32).to_le_bytes());
    let base = 12 + sh::ROOTS * 4;
    put(&mut v, base + 16 * sh::MENU_SLOT + 4, &bits.to_le_bytes()); put(&mut v, base + 16 * sh::MENU_SLOT + 8, &(dead as u64).to_le_bytes());
    for (k, (a, l, h)) in [(32, r32), (33, r33)] { put(&mut v, base + 16 * k, &a.to_le_bytes()); put(&mut v, base + 16 * k + 4, &l.to_le_bytes()); put(&mut v, base + 16 * k + 8, &h.to_le_bytes()); }
    v
}

/// Compare a port stream with an original stream under a mask table. `line` gets one verdict line per step: "step N
/// equal" / "masked-equal" / "DIFFER region r +off (addr) ..." / "UNRESOLVED ..." / "INVALID ...". Stream errors
/// (corrupt, truncated, format) and refused inputs end the compare with `fatal`.
/// rec4raw's raw compare (2026-12-16, moved from the example for tests): per step the region indices whose bytes or
/// readability differ; `last`: compare steps up to and including it (a stream that runs past it ends the compare, the other
/// may end there). Err: layout, region count, step number or step count mismatch (inside the compared range).
#[derive(Debug)]
pub struct RawReport { pub steps: u64, pub per: std::collections::BTreeMap<usize, (u64, u32)>, pub geo: std::collections::BTreeMap<usize, (u32, u32, usize, usize)>, pub shown: Vec<(u32, Vec<usize>)> }
pub fn raw_compare<A: Read, B: Read>(ra: &mut Reader4<A>, rb: &mut Reader4<B>, last: Option<u32>) -> Result<RawReport, String> {
    let mut r = RawReport { steps: 0, per: Default::default(), geo: Default::default(), shown: Vec::new() };
    loop {
        let (sa, sb) = (ra.next().map_err(|e| format!("a: {e}"))?, rb.next().map_err(|e| format!("b: {e}"))?);
        let (sa, sb) = match (sa, sb) {
            (Some(x), Some(y)) => (x, y),
            (None, None) => break,
            (x, y) if last.is_some_and(|l| x.as_ref().or(y.as_ref()).is_some_and(|s| s.step > l)) => break,
            (x, y) => return Err(format!("step count differs (a {:?}, b {:?})", x.map(|s| s.step), y.map(|s| s.step))),
        };
        if sa.step != sb.step { return Err(format!("step numbers differ ({} vs {})", sa.step, sb.step)); }
        if last.is_some_and(|l| sa.step > l) { break; }
        r.steps += 1;
        let (ga, gb) = (ra.regions(), rb.regions());
        if ga.len() != gb.len() { return Err(format!("region count differs at step {}", sa.step)); }
        let mut d = Vec::new();
        for i in 0..ga.len() {
            if ga[i].addr != gb[i].addr || ga[i].len != gb[i].len { return Err(format!("region {i} layout differs at step {}", sa.step)); }
            if ga[i].readable != gb[i].readable || (ga[i].readable && ga[i].bytes != gb[i].bytes) {
                d.push(i); let e = r.per.entry(i).or_insert((0, sa.step)); e.0 += 1;
                let nd = ga[i].bytes.iter().zip(&gb[i].bytes).filter(|(x, y)| x != y).count();
                let fb = ga[i].bytes.iter().zip(&gb[i].bytes).position(|(x, y)| x != y).unwrap_or(0);
                let g = r.geo.entry(i).or_insert((ga[i].addr, ga[i].len, fb, 0)); g.3 = g.3.max(nd);
            }
        }
        if !d.is_empty() && r.shown.len() < 50 { r.shown.push((sa.step, d)); }
    }
    Ok(r)
}

pub fn compare4<P: Read, O: Read>(port: P, orig: O, inp: &Inputs, line: &mut dyn FnMut(&str)) -> Report {
    let mut rep = Report { table_fnv: inp.table_fnv, ..Default::default() };
    let mut bstate: Option<(BaseRegion, HashMap<u32, (u8, u8)>)> = inp.base_region.map(|idx| (BaseRegion { idx, ..Default::default() }, HashMap::new()));
    let mut bleft: HashMap<u32, (u64, u32)> = HashMap::new();
    let mut bout: HashMap<u32, (u64, u32)> = HashMap::new();
    let mut brow: HashMap<u32, u64> = HashMap::new();
    if let Some(t) = inp.expect_table { if t != inp.table_fnv { rep.fatal = Some(format!("table hash {:#x} is not the manifest's {t:#x}", inp.table_fnv)); return rep; } }
    let mut pr = match Reader4::new(port) { Ok(r) => r, Err(e) => { rep.fatal = Some(format!("port stream: {e}")); return rep; } };
    if let Err(e) = gate_allows(&pr.header, inp.gate.unwrap_or("state")) { rep.fatal = Some(e); return rep; }
    let mut or = match Reader4::new(orig) { Ok(r) => r, Err(e) => { rep.fatal = Some(format!("original stream: {e}")); return rep; } };
    let lh = layout_hash(inp.layout);
    for (n, h) in [("port", &pr.header), ("original", &or.header)] {
        if h.layout_fnv != lh { rep.fatal = Some(format!("{n} stream layout hash {:#x} is not the layout input's {lh:#x}", h.layout_fnv)); return rep; }
    }
    let rows = inp.rows;
    let cond = sm::has_cond(rows);
    if cond && inp.stale.is_none() { rep.fatal = Some("the table has cond rows but no stale file was given".into()); return rep; }
    let menu_rows = sm::has_menu(rows) || !sm::dead_cursors(rows).is_empty();
    let (mut psyn, mut osyn) = (Vec::new(), Vec::new());
    let (mut cp, mut co) = (false, false);
    let (mut pn, mut on) = (None::<Step4>, None::<Step4>);
    let (mut pdone, mut odone) = (false, false);
    let mut emit = |rep: &mut Report, step: u32, v: &str, text: String| {
        rep.steps += 1;
        match v { "equal" => rep.equal += 1, "masked" => rep.masked += 1, "differ" => rep.differ += 1, "unresolved" => rep.unresolved += 1, _ => rep.invalid += 1 }
        if v != "equal" && v != "masked" && rep.first.is_none() { rep.first = Some(text.clone()); }
        let _ = step;
        line(&text);
    };
    loop {
        if pn.is_none() && !pdone { match pr.next() { Ok(Some(s)) => pn = Some(s), Ok(None) => pdone = true, Err(e) => { rep.fatal = Some(format!("port stream: {e}")); break; } } }
        if on.is_none() && !odone { match or.next() { Ok(Some(s)) => on = Some(s), Ok(None) => odone = true, Err(e) => { rep.fatal = Some(format!("original stream: {e}")); break; } } }
        let (ps, os) = match (&pn, &on) {
            (None, None) => break,
            (Some(p), o) if o.as_ref().is_none_or(|o| p.step < o.step) => { let s = p.step; emit(&mut rep, s, "invalid", format!("step {s} INVALID: missing on the original side")); pn = None; continue; }
            (p, Some(o)) if p.as_ref().is_none_or(|p| o.step < p.step) => { let s = o.step; emit(&mut rep, s, "invalid", format!("step {s} INVALID: missing on the port side")); on = None; continue; }
            (Some(p), Some(o)) => (p.clone(), o.clone()),
            _ => unreachable!(),
        };
        pn = None; on = None;
        let step = ps.step;
        if let Some(why) = ps.invalid.as_ref().map(|w| format!("port {w}")).or_else(|| os.invalid.as_ref().map(|w| format!("original {w}"))) {
            emit(&mut rep, step, "invalid", format!("step {step} INVALID: {why}")); continue;
        }
        let (preg, oreg) = (pr.regions(), or.regions());
        let (psn, osn) = (Snap { regs: preg, miss: Cell::new(None) }, Snap { regs: oreg, miss: Cell::new(None) });
        // layout: each side's root values against its own raw bytes, and the port's (translated) against the original's.
        // A root address that no readable region covers on a side refuses the compare (advisor CORRECT_COURSE: the root
        // values must be derivable from the raw bytes); the game pointer is region 27's (translated) address
        let mut lay = None;
        let raw_at = |sn: &Snap, regs: &[RegCur], a: u32| if a == GAME_PTR { regs.get(27).map(|r| r.addr) } else { sn.range(a, 4).map(|b| u32::from_le_bytes(b.try_into().unwrap())) };
        let mut uncovered = None;
        for (i, &a) in inp.layout.iter().enumerate() {
            let (pv, ov) = (ps.roots[i], os.roots[i]);
            let pt = sm::translate_addr(pv, &ps.blocks);
            match (raw_at(&psn, preg, a), raw_at(&osn, oreg, a)) {
                (Some(pr), Some(or)) => {
                    if pr != pt { lay = Some(format!("port root {i} ({a:#x}) value {pv:#x} is not its raw bytes")); }
                    if or != ov { lay = Some(format!("original root {i} ({a:#x}) value {ov:#x} is not its raw bytes")); }
                }
                (p, _) => { uncovered = Some(format!("step {step}: layout root {i} ({a:#x}) is not covered by a readable region on the {} side: refused", if p.is_none() { "port" } else { "original" })); break; }
            }
            if pv != 0 && ov != 0 && pt != ov { lay = Some(format!("layout: root {i} ({a:#x}) port {pv:#x} -> {pt:#x}, original {ov:#x}")); }
        }
        if let Some(u) = uncovered { rep.fatal = Some(u); break; }
        if let Some(l) = lay { emit(&mut rep, step, "invalid", format!("step {step} INVALID: {l}")); continue; }
        // side data and the menu flags (the original's carried flag recomputed from its own emissions and the port's flag)
        let flag = match inp.menudraw { Some((f, _)) => Some(f.contains(&step)), None => ps.get(K_MENU).map(|v| v != 0) };
        if sm::has_menu(rows) && flag.is_none() { rep.fatal = Some(format!("step {step}: the table has menu rows but there is no port menu flag (menudraw file or port side data)")); break; }
        let flag = flag.unwrap_or(false);
        let b = |s: &Step4, k: u32| s.get(k).is_some_and(|v| v != 0);
        let (pe, oe) = (b(&ps, K_EMITTED), b(&os, K_EMITTED));
        if pe { cp = flag; }
        if oe { co = flag; }
        let pcar = ps.get(K_CARRIED).map_or(cp, |v| v != 0);
        let runs: &[(u32, u32, String)] = inp.stale.and_then(|m| m.get(&step)).map_or(&[], |v| v.as_slice());
        let stale = |a: u32| sm::run_origin(runs, a);
        let stale_ref: Option<sm::Stale> = if cond { Some(&stale) } else { None };
        let peer = |c: u32| inp.menudraw.and_then(|(_, cur)| cur.get(&(step, c)).copied()).or_else(|| (c >= CURSOR_KEYS).then(|| ps.get(c)).flatten()).or_else(|| psn.range(c, 4).map(|b| u32::from_le_bytes(b.try_into().unwrap())));
        let pctx = sm::Ctx { stale: stale_ref, menu: Some(flag), peer: None, loader: Some(b(&ps, K_LOADER)), carried: Some(pcar), emitted: Some(pe) };
        let octx = sm::Ctx { stale: stale_ref, menu: Some(flag), peer: Some(&peer), loader: Some(b(&os, K_LOADER)), carried: Some(co), emitted: Some(oe) };
        let mask = |sn: &Snap, ctx: &sm::Ctx, idx: usize, r: &RegCur| caught(|| sm::region_mask(rows, idx as u32, r.addr, r.len, &|a| sn.rd32(a), &|a| sn.rd16(a), ctx));
        let mut diffs: Vec<(usize, u32)> = Vec::new();
        let (mut unres, mut masked, mut bad): (Vec<(usize, u32)>, bool, Option<String>) = (Vec::new(), false, None);
        for idx in 0..preg.len() {
            let (p, o) = (&preg[idx], &oreg[idx]);
            if p.readable != o.readable { diffs.push((idx, 0)); continue; }
            if !p.readable { continue; }
            if p.len != o.len { diffs.push((idx, p.len.min(o.len))); continue; }
            if p.hash == o.hash { continue; }
            psn.miss.set(None); osn.miss.set(None);
            let (pm, om) = match (mask(&psn, &pctx, idx, p), mask(&osn, &octx, idx, o)) { (Ok(a), Ok(b)) => (a, b), (Err(e), _) | (_, Err(e)) => { bad = Some(e); break; } };
            if let Some(a) = psn.miss.get().or(osn.miss.get()) { unres.push((idx, a)); continue; }
            if let Some((br, map)) = bstate.as_mut().filter(|(br, _)| br.idx == idx) {
                // the base region, per byte: rows first (their masks incl. conditions), then the first record's residue
                let first = br.captured_at.is_none();
                let mut left = None;
                // cond rows' byte ranges on the port side: a residue byte there is printed as "row offset classed as residue"
                let cr = if cond { sm::cond_ranges(rows, &|a| psn.rd32(a), &|a| psn.rd16(a)) } else { Vec::new() };
                let on_row = |j: usize| { let a = p.addr.wrapping_add(j as u32); cr.iter().any(|&(s, e)| s <= a && a < e) };
                let scored = inp.scored.is_none_or(|(f, t)| f <= step && step <= t);
                for j in 0..p.len as usize {
                    let (a, b) = (p.bytes[j], o.bytes[j]);
                    if a == b { continue; }
                    if pm[j] || om[j] { br.row_bytes += 1; masked = true; continue; }
                    if first || map.get(&(j as u32)) == Some(&(a, b)) {
                        if first { map.insert(j as u32, (a, b)); }
                        br.base_bytes += 1; masked = true;
                        if on_row(j) { *brow.entry(j as u32).or_insert(0) += 1; }
                        continue;
                    }
                    if scored { br.left_bytes += 1; let e = bleft.entry(j as u32).or_insert((0, step)); e.0 += 1; }
                    else { br.out_bytes += 1; let e = bout.entry(j as u32).or_insert((0, step)); e.0 += 1; }
                    if left.is_none() { left = Some(j as u32); }
                }
                if let Some(j) = left { diffs.push((idx, j)); }
                continue;
            }
            match region_verdict(p, o, &pm, &om) { Rv::Masked => masked = true, Rv::Differ(j) => diffs.push((idx, j)) }
        }
        if let Some((br, _)) = bstate.as_mut() { if br.captured_at.is_none() { br.captured_at = Some(step); } }
        // the v3 special slots: 17 (menu bits and dead-row bytes) and 25 (cond fingerprint)
        let regs_of = |r: &[RegCur]| r.iter().map(|x| (x.addr, x.len)).collect::<Vec<_>>();
        let (mut pbits, mut obits, mut pdead, mut odead) = (0, 0, 0, 0);
        if bad.is_none() && menu_rows {
            psn.miss.set(None); osn.miss.set(None);
            let (pg, og) = (psn.rd16(sh::GLYPHS) > 0, osn.rd16(sh::GLYPHS) > 0);
            pbits = flag as u32 | (pg as u32) << 1 | 4 | (b(&ps, K_LOADER) as u32) << 3 | (pcar as u32) << 4 | (pe as u32) << 5;
            obits = flag as u32 | (og as u32) << 1 | 4 | (b(&os, K_LOADER) as u32) << 3 | (co as u32) << 4 | (oe as u32) << 5;
            pdead = sm::dead_masked(rows, &regs_of(preg), &|a| psn.rd32(a), None);
            odead = sm::dead_masked(rows, &regs_of(oreg), &|a| osn.rd32(a), Some(&peer));
            if let Some(a) = psn.miss.get().or(osn.miss.get()) { unres.push((sh::MENU_SLOT, a)); }
            else if (pbits, pdead) != (obits, odead) { diffs.push((sh::MENU_SLOT, 0)); }
        }
        if bad.is_none() && cond {
            match (caught(|| sm::cond_masked(rows, &|a| psn.rd32(a), &|a| psn.rd16(a), &stale)), caught(|| sm::cond_masked(rows, &|a| osn.rd32(a), &|a| osn.rd16(a), &stale))) {
                (Ok(a), Ok(b)) => if a != b { diffs.push((sh::COND_SLOT, 0)); },
                (Err(e), _) | (_, Err(e)) => bad = Some(e),
            }
        }
        // count rows (2026-12-09, ruling on finding 11: counted in every report): per level, original side
        if bad.is_none() && cond && rows.iter().any(|r| r.count) {
            if rep.counts.is_empty() || b(&os, K_LOADER) { rep.counts.push((step, Vec::new())); }
            match caught(|| sm::row_counts(rows, &|a| osn.rd32(a), &|a| osn.rd16(a), &stale)) {
                Ok(v) => { let lv = &mut rep.counts.last_mut().unwrap().1;
                    for (i, bytes, slots) in v { match lv.iter_mut().find(|x| x.0 == i) { Some(x) => { x.1 += bytes as u64; x.2 += slots as u64; } None => lv.push((i, bytes as u64, slots as u64)) } } }
                Err(e) => bad = Some(e),
            }
        }
        if let Some(e) = bad { emit(&mut rep, step, "invalid", format!("step {step} INVALID: {e}")); continue; }
        if menu_rows {
            let v3 = |sn: &Snap, ctx: &sm::Ctx, r: &RegCur, idx: usize| -> (u32, u32, u64) {
                if !r.readable { return (r.addr, 0, 0); }
                let m = sm::region_mask(rows, idx as u32, r.addr, r.len, &|a| sn.rd32(a), &|a| sn.rd16(a), ctx);
                (r.addr, r.len, if m.iter().all(|&x| x) { 0 } else { sm::fnv_masked(&r.bytes, &m) })
            };
            psyn.extend(synth(step, pbits, pdead, v3(&psn, &pctx, &preg[32], 32), v3(&psn, &pctx, &preg[33], 33)));
            osyn.extend(synth(step, obits, odead, v3(&osn, &octx, &oreg[32], 32), v3(&osn, &octx, &oreg[33], 33)));
        }
        if let Some(&(r, j)) = diffs.first() {
            let more = if diffs.len() > 1 { format!(" (+{} more: {:?})", diffs.len() - 1, diffs[1..].iter().map(|d| d.0).collect::<Vec<_>>()) } else { String::new() };
            emit(&mut rep, step, "differ", format!("step {step} DIFFER region {r} +{j:#x} ({:#x}){more}", preg[r].addr.wrapping_add(j)));
        } else if let Some(&(r, a)) = unres.first() {
            emit(&mut rep, step, "unresolved", format!("step {step} UNRESOLVED region {r}: the mask reads {a:#x}, outside every recorded region"));
        } else if masked { emit(&mut rep, step, "masked", format!("step {step} masked-equal")); }
        else { emit(&mut rep, step, "equal", format!("step {step} equal")); }
    }
    if menu_rows && rep.fatal.is_none() { rep.menu = sh::menu_check(&psyn, &osyn); }
    if let Some((mut br, map)) = bstate { let mut o: Vec<u32> = map.into_keys().collect(); o.sort_unstable(); br.offsets = o;
        let mut l: Vec<(u32, u64, u32)> = bleft.into_iter().map(|(k, (n, f))| (k, n, f)).collect(); l.sort_unstable(); br.left = l;
        let mut x: Vec<(u32, u64, u32)> = bout.into_iter().map(|(k, (n, f))| (k, n, f)).collect(); x.sort_unstable(); br.out = x;
        let mut w: Vec<(u32, u64)> = brow.into_iter().collect(); w.sort_unstable(); br.row_residue = w; br.scored = inp.scored; rep.base = Some(br); }
    rep
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blank() -> Vec<RegionIn> { sh::regions(&Z).into_iter().map(|(a, l)| RegionIn { addr: a, len: l, bytes: None }).collect() }
    struct Z;
    impl sh::Side for Z { fn rd32(&self, _: u32) -> u32 { 0 } fn rd16(&self, _: u32) -> i16 { 0 } fn bytes(&self, _: u32, _: u32) -> Option<Vec<u8>> { None } }
    fn set(r: &mut [RegionIn], idx: usize, b: Vec<u8>) { r[idx].len = b.len() as u32; r[idx].bytes = Some(b); }
    /// a base region list: region 1 (4 bytes), region 24 (0x2a160 bytes, a pattern), regions 28..35 zeros
    fn base() -> Vec<RegionIn> {
        let mut r = blank();
        set(&mut r, 1, vec![1, 2, 3, 4]);
        set(&mut r, 24, (0..0x2a160u32).map(|k| (k * 7) as u8).collect());
        for i in 28..36 { let l = r[i].len as usize; set(&mut r, i, vec![0; l]); }
        r
    }
    fn stream(steps: &[(u32, Vec<RegionIn>)], every: u32, side: &[(u32, u32)]) -> (Vec<u8>, Vec<usize>) {
        let mut w = Writer4::new(Vec::new(), "test", &[]).unwrap().keyframe_every(every);
        let mut offs = Vec::new();
        for (s, r) in steps { offs.push(w.get_ref().len()); w.step_raw(*s, 0, &[], &[], r, side).unwrap(); }
        offs.push(w.get_ref().len());
        (w.finish().unwrap(), offs)
    }
    fn cmp(p: &[u8], o: &[u8], rows: &str, layout: &[u32]) -> (Report, Vec<String>) {
        let rows = sm::parse(rows).unwrap();
        let mut lines = Vec::new();
        let r = compare4(p, o, &Inputs { rows: &rows, table_fnv: 1, expect_table: None, layout, stale: None, base_region: None, scored: None, menudraw: None, gate: None }, &mut |l| lines.push(l.to_string()));
        (r, lines)
    }
    fn evolve(n: u32) -> Vec<(u32, Vec<RegionIn>)> {
        (0..n).map(|s| { let mut r = base(); if let Some(b) = r[24].bytes.as_mut() { b[0x5000 + s as usize * 3] ^= 0x55; b[0x100] = s as u8; } (s, r) }).collect()
    }

    // ---- the base-region judge (DM 2026-12-10, region 13 option c; region 1 stands in for the ctx block here) ----
    /// steps 0..3 of base() with region 1's bytes per step given for each side; stale: cond rows' stale runs per step
    fn base_pair(port: &[[u8; 4]], orig: &[[u8; 4]]) -> (Vec<u8>, Vec<u8>) {
        let mk = |v: &[[u8; 4]]| stream(&v.iter().enumerate().map(|(s, b)| { let mut r = base(); set(&mut r, 1, b.to_vec()); (s as u32, r) }).collect::<Vec<_>>(), 2, &[]).0;
        (mk(port), mk(orig))
    }
    fn bcmp(p: &[u8], o: &[u8], rows: &str, stale: Option<&HashMap<u32, Vec<(u32, u32, String)>>>) -> (Report, Vec<String>) {
        let rows = sm::parse(rows).unwrap();
        let mut lines = Vec::new();
        let r = compare4(p, o, &Inputs { rows: &rows, table_fnv: 1, expect_table: None, layout: &[], stale, base_region: Some(1), scored: None, menudraw: None, gate: None }, &mut |l| lines.push(l.to_string()));
        (r, lines)
    }
    fn raw(a: &[u8], b: &[u8], last: Option<u32>) -> Result<RawReport, String> {
        raw_compare(&mut Reader4::new(a).unwrap(), &mut Reader4::new(b).unwrap(), last)
    }
    #[test]
    fn raw_compare_last_step_against_a_longer_stream() {
        // a 3-step canary against the first steps of a 5-step pass (2026-12-16: the step-count check came before the limit)
        let (short, long) = base_pair(&[[1, 2, 3, 4]; 3], &[[1, 2, 3, 4]; 5]);
        let r = raw(&short, &long, Some(2)).unwrap();
        assert_eq!((r.steps, r.per.len()), (3, 0));
        let r = raw(&long, &short, Some(2)).unwrap();
        assert_eq!((r.steps, r.per.len()), (3, 0));
        // without a limit, or with a limit past the shorter stream's end: a step-count mismatch, as before
        assert!(raw(&short, &long, None).unwrap_err().starts_with("step count differs"));
        assert!(raw(&short, &long, Some(3)).unwrap_err().starts_with("step count differs"));
        // a difference inside the limit is found, one past it is not
        let (a, b) = base_pair(&[[1, 2, 3, 4], [1, 2, 3, 4], [1, 2, 3, 4]], &[[1, 2, 3, 4], [1, 9, 3, 4], [1, 2, 3, 4], [7, 7, 7, 7]]);
        let r = raw(&a, &b, Some(2)).unwrap();
        assert_eq!((r.steps, r.per.get(&1).copied(), r.geo.get(&1).map(|g| (g.2, g.3))), (3, Some((1, 1)), Some((1, 1))));
        // equal-length streams without a limit: unchanged behaviour
        let (a, b) = base_pair(&[[1, 2, 3, 4]; 4], &[[1, 2, 3, 4]; 4]);
        let r = raw(&a, &b, None).unwrap(); assert_eq!((r.steps, r.per.len()), (4, 0));
    }
    #[test]
    fn base_region_residue_is_excluded_a_changed_side_fails() {
        // byte 2 differs from the first record on and keeps its value on both sides: residue, every step masked-equal
        let (p, o) = base_pair(&[[1, 2, 3, 4]; 3], &[[1, 2, 9, 4]; 3]);
        let (r, l) = bcmp(&p, &o, "", None);
        assert_eq!(l, vec!["step 0 masked-equal", "step 1 masked-equal", "step 2 masked-equal"]);
        let b = r.base.unwrap();
        assert_eq!((b.captured_at, b.offsets.clone(), b.base_bytes, b.left_bytes, b.row_bytes), (Some(0), vec![2], 3, 0, 0));
        // the original side changes the residue byte at step 2 (the port keeps its): not residue any more, DIFFER
        let (p, o) = base_pair(&[[1, 2, 3, 4]; 3], &[[1, 2, 9, 4], [1, 2, 9, 4], [1, 2, 10, 4]]);
        let (r, l) = bcmp(&p, &o, "", None);
        assert!(l[2].starts_with("step 2 DIFFER region 1 +0x2"), "{l:?}");
        assert_eq!(r.base.unwrap().left_bytes, 1);
        // the port side changes it instead: DIFFER too
        let (p, o) = base_pair(&[[1, 2, 3, 4], [1, 2, 3, 4], [1, 2, 7, 4]], &[[1, 2, 9, 4]; 3]);
        assert!(bcmp(&p, &o, "", None).1[2].starts_with("step 2 DIFFER region 1 +0x2"));
    }
    #[test]
    fn base_region_new_difference_fails() {
        // a byte that was equal at the first record and differs later (the region-only step r13only used to pass) fails
        let (p, o) = base_pair(&[[1, 2, 3, 4]; 3], &[[1, 2, 3, 4], [5, 2, 3, 4], [1, 2, 3, 4]]);
        let (r, l) = bcmp(&p, &o, "", None);
        assert_eq!(l[0], "step 0 equal");
        assert!(l[1].starts_with("step 1 DIFFER region 1 +0x0"), "{l:?}");
        assert_eq!(l[2], "step 2 equal");
        let b = r.base.clone().unwrap();
        assert_eq!((b.offsets.len(), b.left_bytes), (0, 1));
        assert!(!r.ok());
    }
    #[test]
    fn base_region_row_masks_only_inside_its_condition() {
        // a cond row on byte 3: masked at step 1 (stale there), DIFFER at step 2 (not stale: outside its condition)
        let a = base()[1].addr;
        let rows = format!("abs\t{:#x}\t0x1\ts\tcond origins=s:400000:1\n", a + 3);
        let mut st: HashMap<u32, Vec<(u32, u32, String)>> = HashMap::new();
        st.insert(1, vec![(a + 3, a + 4, "s:400000:1".to_string())]);   // runs are [start, end)
        let (p, o) = base_pair(&[[1, 2, 3, 4]; 3], &[[1, 2, 3, 4], [1, 2, 3, 8], [1, 2, 3, 8]]);
        let (r, l) = bcmp(&p, &o, &rows, Some(&st));
        assert_eq!(l[1], "step 1 masked-equal", "{l:?}");
        assert!(l[2].starts_with("step 2 DIFFER region 1 +0x3"), "{l:?}");
        let b = r.base.unwrap();
        assert_eq!((b.row_bytes, b.left_bytes, b.base_bytes), (1, 1, 0));
    }
    #[test]
    fn base_region_out_of_range_is_its_own_class() {
        // a new difference at step 2 with the scored range 0-1: still a DIFFER step, counted out of range, not unexplained
        let (p, o) = base_pair(&[[1, 2, 3, 4]; 3], &[[1, 2, 3, 4], [1, 2, 3, 4], [5, 2, 3, 4]]);
        let rows: Vec<sm::Row> = Vec::new();
        let mut l = Vec::new();
        let r = compare4(&p[..], &o[..], &Inputs { rows: &rows, table_fnv: 1, expect_table: None, layout: &[], stale: None, base_region: Some(1), scored: Some((0, 1)), menudraw: None, gate: None }, &mut |x| l.push(x.to_string()));
        assert!(l[2].starts_with("step 2 DIFFER region 1 +0x0"), "{l:?}");
        let b = r.base.unwrap();
        assert_eq!((b.left_bytes, b.out_bytes, b.out.clone(), b.scored), (0, 1, vec![(0, 1, 2)], Some((0, 1))));
    }
    #[test]
    fn base_region_row_offset_as_residue_is_reported() {
        // a cond row on byte 3 whose condition is never met; byte 3 differs from the first record on: residue, printed
        let a = base()[1].addr;
        let rows = format!("abs\t{:#x}\t0x1\ts\tcond origins=s:400000:1\n", a + 3);
        let st: HashMap<u32, Vec<(u32, u32, String)>> = HashMap::new();
        let (p, o) = base_pair(&[[1, 2, 3, 4]; 3], &[[1, 2, 3, 8]; 3]);
        let (r, l) = bcmp(&p, &o, &rows, Some(&st));
        assert_eq!(l, vec!["step 0 masked-equal", "step 1 masked-equal", "step 2 masked-equal"]);
        assert_eq!(r.base.unwrap().row_residue, vec![(3, 3)]);
    }
    #[test]
    fn base_region_no_record_is_reported() {
        let rows: Vec<sm::Row> = Vec::new();
        let e = stream(&[], 2, &[]).0;
        let r = compare4(&e[..], &e[..], &Inputs { rows: &rows, table_fnv: 1, expect_table: None, layout: &[], stale: None, base_region: Some(1), scored: None, menudraw: None, gate: None }, &mut |_| {});
        assert_eq!(r.base.unwrap().captured_at, None, "no record compared: rec4cmp refuses (FATAL)");
    }

    #[test]
    fn round_trip_through_a_side() {
        // a HashMap side: region 1 and the whole of region 0 readable; regions 28..35 unreadable -> zeros
        struct T(HashMap<u32, u8>);
        impl sh::Side for T {
            fn rd32(&self, a: u32) -> u32 { u32::from_le_bytes(std::array::from_fn(|j| *self.0.get(&(a + j as u32)).unwrap_or(&0))) }
            fn rd16(&self, a: u32) -> i16 { i16::from_le_bytes(std::array::from_fn(|j| *self.0.get(&(a + j as u32)).unwrap_or(&0))) }
            fn bytes(&self, a: u32, n: u32) -> Option<Vec<u8>> { (0..n).map(|j| self.0.get(&(a + j)).copied()).collect() }
        }
        let mk = |s: u32| { let mut t = T(HashMap::new()); for k in 0..0x2800u32 { t.0.insert(0x4b1800 + k, (k ^ s) as u8); } for k in 0..4 { t.0.insert(0x4ae610 + k, k as u8 + s as u8); } t };
        let layout = [0x4b1900];
        let (mut wp, mut wo) = (Writer4::new(Vec::new(), "port", &layout).unwrap(), Writer4::new(Vec::new(), "orig", &layout).unwrap());
        for s in 0..5 { let t = mk(s); wp.step(&t, s, 1, &[], &[(K_EMITTED, 0)]).unwrap(); wo.step(&t, s, 1, &[], &[]).unwrap(); }
        let (p, o) = (wp.finish().unwrap(), wo.finish().unwrap());
        // the reader rebuilds every region byte for byte
        let mut rd = Reader4::new(&p[..]).unwrap();
        assert_eq!(rd.header.writer, "port");
        for s in 0..5 {
            let st = rd.next().unwrap().unwrap();
            assert_eq!((st.step, st.invalid.clone(), st.roots[0]), (s, None, sh::Side::rd32(&mk(s), 0x4b1900)));
            let want = side_regions(&mk(s), &[]);
            for (i, w) in want.iter().enumerate() {
                let r = &rd.regions()[i];
                assert_eq!((r.addr, r.readable), (w.addr, w.bytes.is_some()), "region {i}");
                if let Some(b) = &w.bytes { assert_eq!(&r.bytes, b, "step {s} region {i}"); }
            }
            // region 0 changes every chunk each step; region 1 too; regions 28..35 zeros only at the keyframe
            if s > 0 { assert_eq!(st.emitted[0], 3); assert_eq!(st.emitted[34], 0); } else { assert_eq!(st.emitted[34], nchunks(0x202a0) as u32); }
        }
        assert!(rd.next().unwrap().is_none());
        let (r, lines) = cmp(&p, &o, "", &layout);
        assert!(r.ok() && r.equal == 5 && r.steps == 5, "{r:?} {lines:?}");
    }

    #[test]
    fn masked_and_unmasked_differences() {
        let p = evolve(3);
        let mut o = evolve(3);
        // step 1: region 1 byte 2 differs (abs row 0x4ae612 covers it); step 2: region 24 byte 0x6001 differs
        o[1].1[1].bytes.as_mut().unwrap()[2] = 0x99;
        o[2].1[24].bytes.as_mut().unwrap()[0x6001] ^= 1;
        let (sp, so) = (stream(&p, 1000, &[]).0, stream(&o, 1000, &[]).0);
        let (r, lines) = cmp(&sp, &so, "abs\t0x4ae612\t1\ts\tr\n", &[]);
        assert_eq!(lines, vec!["step 0 equal".to_string(), "step 1 masked-equal".into(), format!("step 2 DIFFER region 24 +0x6001 ({:#x})", 0x4e5ea0 + 0x6001)]);
        assert_eq!((r.equal, r.masked, r.differ), (1, 1, 1));
        assert!(!r.ok());
        // without the row: step 1 differs in region 1 at byte 2
        let (r, lines) = cmp(&sp, &so, "", &[]);
        assert_eq!(lines[1], "step 1 DIFFER region 1 +0x2 (0x4ae612)");
        assert_eq!(r.differ, 2);
        // a row of the same table outside the difference does not mask it
        let (_, lines) = cmp(&sp, &so, "abs\t0x4ae613\t1\ts\tr\n", &[]);
        assert!(lines[1].starts_with("step 1 DIFFER region 1 +0x2"));
    }

    #[test]
    fn region_move_reemits_every_chunk() {
        // region 3 (a pool behind a pointer): 0x2000 bytes at 0x10000, moved to 0x20000 at step 2 (same bytes)
        let steps: Vec<(u32, Vec<RegionIn>)> = (0..4).map(|s| { let mut r = base(); r[3].addr = if s >= 2 { 0x20000 } else { 0x10000 }; set(&mut r, 3, vec![0xab; 0x2000]); (s, r) }).collect();
        let (sp, _) = stream(&steps, 1000, &[]);
        let mut rd = Reader4::new(&sp[..]).unwrap();
        let em: Vec<u32> = (0..4).map(|_| rd.next().unwrap().unwrap().emitted[3]).collect();
        assert_eq!(em, vec![2, 0, 2, 0]);
        assert_eq!(rd.regions()[3].addr, 0x20000);
        // unreadable is its own state: readable -> unreadable -> readable with the same bytes re-emits too
        let steps: Vec<(u32, Vec<RegionIn>)> = (0..3).map(|s| { let mut r = base(); r[3].addr = 0x10000; if s != 1 { set(&mut r, 3, vec![0xab; 0x2000]); } else { r[3].len = 0x2000; } (s, r) }).collect();
        let (sp2, _) = stream(&steps, 1000, &[]);
        let mut rd = Reader4::new(&sp2[..]).unwrap();
        let em: Vec<u32> = (0..3).map(|_| rd.next().unwrap().unwrap().emitted[3]).collect();
        assert_eq!(em, vec![2, 0, 2]);
        let (r, _) = cmp(&sp, &sp, "", &[]);
        assert!(r.ok() && r.equal == 4);
        // the port's region moved but the original's did not: same length and bytes -> equal (addresses are not compared,
        // as in v3); a region readable on one side only differs
        let (r, lines) = cmp(&sp2, &stream(&steps.iter().map(|(s, r)| { let mut r = r.clone(); set(&mut r, 3, vec![0xab; 0x2000]); (*s, r) }).collect::<Vec<_>>(), 1000, &[]).0, "", &[]);
        assert_eq!(lines[1], "step 1 DIFFER region 3 +0x0 (0x10000)");
        assert_eq!(r.differ, 1);
    }

    /// remove step record `k` from a stream (its bytes) and fix the end count when `fix_end`
    fn drop_record(s: &[u8], offs: &[usize], k: usize, fix_end: bool) -> Vec<u8> {
        let mut v = [&s[..offs[k]], &s[offs[k + 1]..]].concat();
        if fix_end { let n = v.len(); let c = u32::from_le_bytes(v[n - 4..].try_into().unwrap()) - 1; v[n - 4..].copy_from_slice(&c.to_le_bytes()); }
        v
    }

    #[test]
    fn gap_and_keyframe_recovery() {
        // keyframes every 3 records: steps 0, 3, 6, 9; the port loses step 4's record (its delta changed region 24)
        let st = evolve(10);
        let (sp, offs) = stream(&st, 3, &[]);
        let so = stream(&st, 3, &[]).0;
        let cut = drop_record(&sp, &offs, 4, true);
        let (r, lines) = cmp(&cut, &so, "", &[]);
        assert_eq!(&lines[3..7], &["step 3 equal", "step 4 INVALID: missing on the port side", "step 5 INVALID: port gap: step 5 follows step 3", "step 6 equal"]);
        assert_eq!((r.invalid, r.equal, r.fatal.clone()), (2, 8, None));
        assert!(!r.ok());
        // the rebuilt state after the keyframe is right again (step 9 bytes)
        let mut rd = Reader4::new(&cut[..]).unwrap();
        while let Some(s) = rd.next().unwrap() { if s.step == 9 { assert_eq!(rd.regions()[24].bytes, *st[9].1[24].bytes.as_ref().unwrap()); } }
        // the same record lost on both sides: never compared, still a failure (gap)
        let both = drop_record(&so, &offs, 4, true);
        let (r, lines) = cmp(&cut, &both, "", &[]);
        assert_eq!(lines[4], "step 5 INVALID: port gap: step 5 follows step 3");
        assert!(!r.ok() && r.invalid == 1);
        // the end count left as written: the stream is truncated
        let (r, _) = cmp(&drop_record(&sp, &offs, 4, false), &so, "", &[]);
        assert!(r.fatal.as_deref().is_some_and(|f| f.contains("end record counts 10 step records, the stream has 9")), "{:?}", r.fatal);
        // without the gap handling the stale state would fail the self-check: a gap that is not a keyframe boundary
        // with keyframes every 1000 makes every later step INVALID
        let (sp, offs) = stream(&st, 1000, &[]);
        let (r, _) = cmp(&drop_record(&sp, &offs, 4, true), &stream(&st, 1000, &[]).0, "", &[]);
        assert_eq!((r.invalid, r.equal), (6, 4));
    }

    #[test]
    fn truncated_streams_fail() {
        let st = evolve(4);
        let (sp, offs) = stream(&st, 1000, &[]);
        // no end record
        let (r, _) = cmp(&sp[..sp.len() - 5], &sp, "", &[]);
        assert!(!r.ok() && r.fatal.as_deref().is_some_and(|f| f.contains("TRUNCATED: no end record after 4")), "{:?}", r.fatal);
        // cut inside a step record
        let (r, _) = cmp(&sp, &sp[..offs[2] + 40], "", &[]);
        assert!(!r.ok() && r.fatal.as_deref().is_some_and(|f| f.starts_with("original stream: TRUNCATED")), "{:?}", r.fatal);
        // data after the end record
        let mut x = sp.clone(); x.push(0);
        assert!(!cmp(&sp, &x, "", &[]).0.ok());
    }

    #[test]
    fn corrupt_chunks_fail() {
        let mut st = evolve(2);
        st[1].1[1].bytes = Some(vec![0xde, 0xad, 0xbe, 0xef]);
        let (sp, _) = stream(&st, 1000, &[]);
        let at = sp.windows(4).position(|w| w == [0xde, 0xad, 0xbe, 0xef]).unwrap();
        // a raw byte flipped: it no longer hashes to its chunk hash
        let mut c = sp.clone(); c[at + 1] ^= 1;
        let (r, _) = cmp(&c, &sp, "", &[]);
        assert!(r.fatal.as_deref().is_some_and(|f| f.contains("CORRUPT: step 1 region 1 chunk 0: raw bytes")), "{:?}", r.fatal);
        // a consistent (hash, bytes) pair that is not the region's: the rebuilt region hash fails the self-check
        let mut c = sp.clone();
        c[at..at + 4].copy_from_slice(&[0, 0, 0, 1]); c[at - 8..at].copy_from_slice(&sm::fnv(&[0, 0, 0, 1]).to_le_bytes());
        let (r, _) = cmp(&sp, &c, "", &[]);
        assert!(r.fatal.as_deref().is_some_and(|f| f.contains("CORRUPT: step 1 region 1: rebuilt region hash")), "{:?}", r.fatal);
        assert!(!r.ok());
    }

    #[test]
    fn wrong_layout_or_table_refuses() {
        // region 0 readable, holding `v` at the root address 0x4b1900 (a root must be covered by a recorded region)
        let rooted = |r: &[RegionIn], v: u32| { let mut r = r.to_vec(); r[0].addr = 0x4b1800; let mut z = vec![0u8; 0x2800]; z[0x100..0x104].copy_from_slice(&v.to_le_bytes()); set(&mut r, 0, z); r };
        let st: Vec<(u32, Vec<RegionIn>)> = evolve(2).into_iter().map(|(s, r)| (s, rooted(&r, 0x30))).collect();
        let mk = |layout: &[u32]| { let mut w = Writer4::new(Vec::new(), "t", layout).unwrap(); for (s, r) in &st { w.step_raw(*s, 0, &[0x30], &[], r, &[]).unwrap(); } w.finish().unwrap() };
        let (a, b) = (mk(&[0x4b1900]), mk(&[0x4b1904]));
        assert!(cmp(&a, &a, "", &[0x4b1900]).0.ok());
        let (r, _) = cmp(&a, &b, "", &[0x4b1900]);
        assert!(!r.ok() && r.fatal.as_deref().is_some_and(|f| f.contains("original stream layout hash")), "{:?}", r.fatal);
        let (r, _) = cmp(&a, &a, "", &[0x4b1904]);
        assert!(!r.ok() && r.fatal.is_some());
        // the manifest's table hash differs from the table given
        let rows = sm::parse("").unwrap();
        let r = compare4(&a[..], &a[..], &Inputs { rows: &rows, table_fnv: 1, expect_table: Some(2), layout: &[0x4b1900], stale: None, base_region: None, scored: None, menudraw: None, gate: None }, &mut |_| {});
        assert!(!r.ok() && r.fatal.as_deref().is_some_and(|f| f.contains("manifest")));
        // a header whose layout hash does not match its own list is corrupt
        let mut c = a.clone(); let o = 4 + 12 + 2 + 1 + 4; c[o] ^= 1;
        assert!(matches!(Reader4::new(&c[..]), Err(Rec4Error::Corrupt(_))));
        // root values: the port's translated value must be the original's
        let blocks = [sm::Block { port: 0x30000000, orig: 0x029e0020, len: 0x100 }];
        // (the port's raw bytes are translated: its region holds the original's address)
        let w = |root: u32, raw: u32, bl: &[sm::Block]| { let mut w = Writer4::new(Vec::new(), "t", &[0x4b1900]).unwrap(); w.step_raw(0, 0, &[root], bl, &rooted(&st[0].1, raw), &[]).unwrap(); w.finish().unwrap() };
        assert!(cmp(&w(0x30000010, 0x029e0030, &blocks), &w(0x029e0030, 0x029e0030, &[]), "", &[0x4b1900]).0.ok());
        let (r, lines) = cmp(&w(0x30000010, 0x029e0030, &blocks), &w(0x029e0034, 0x029e0034, &[]), "", &[0x4b1900]);
        assert!(!r.ok() && lines[0].contains("INVALID: layout: root 0"), "{lines:?}");
        // a recorded root value that is not the side's own raw bytes
        let (r, lines) = cmp(&w(0x30000010, 0x029e0030, &blocks), &w(0x029e0030, 0x029e0038, &[]), "", &[0x4b1900]);
        assert!(!r.ok() && lines[0].contains("INVALID: original root 0 (0x4b1900) value 0x29e0030 is not its raw bytes"), "{lines:?}");
        // an uncovered root address refuses (region 0 unreadable on the original side); the game pointer is covered by
        // region 27's address
        let bare = { let mut w = Writer4::new(Vec::new(), "t", &[0x4b1900]).unwrap(); w.step_raw(0, 0, &[0x30], &[], &evolve(1)[0].1, &[]).unwrap(); w.finish().unwrap() };
        let (r, _) = cmp(&mk(&[0x4b1900]), &bare, "", &[0x4b1900]);
        assert!(!r.ok() && r.fatal.as_deref().is_some_and(|f| f.contains("layout root 0 (0x4b1900) is not covered by a readable region on the original side: refused")), "{:?}", r.fatal);
        let g = |v: u32| { let mut r = evolve(1).remove(0).1; r[27].addr = v; let mut w = Writer4::new(Vec::new(), "t", &[GAME_PTR]).unwrap(); w.step_raw(0, 0, &[v], &[], &r, &[]).unwrap(); w.finish().unwrap() };
        assert!(cmp(&g(0x02b00000), &g(0x02b00000), "", &[GAME_PTR]).0.ok());
        let mut bad = Writer4::new(Vec::new(), "t", &[GAME_PTR]).unwrap(); bad.step_raw(0, 0, &[0x02b00004], &[], &evolve(1)[0].1, &[]).unwrap();
        let (r, lines) = cmp(&g(0x02b00004), &bad.finish().unwrap(), "", &[GAME_PTR]);
        assert!(!r.ok() && lines[0].contains("original root 0 (0x52fd00)"), "{lines:?}");
    }

    #[test]
    fn menu_rows_go_through_menu_check() {
        // region 0 (glyph count i16 at 0x4b39a8), region 32 (the quad cursors) differing on the two sides
        let rows = "menu\t32\t0\ts\tr\n";
        let mk = |glyphs: u8, r32: u8| -> Vec<RegionIn> { let mut r = base(); r[0].addr = 0x4b1800; let mut z = vec![0u8; 0x2800]; z[0x4b39a8 - 0x4b1800] = glyphs; set(&mut r, 0, z); set(&mut r, 32, vec![r32; 0xc]); r };
        let side = |menu: bool| vec![(K_MENU, menu as u32), (K_EMITTED, 1), (K_CARRIED, menu as u32)];
        let one = |r: Vec<RegionIn>, sd: &[(u32, u32)]| { let mut w = Writer4::new(Vec::new(), "t", &[]).unwrap(); w.step_raw(7, 0, &[], &[], &r, sd).unwrap(); w.finish().unwrap() };
        // a real menu step: flag on, both text drawers had glyphs, region 32 masked (carried) -> masked-equal, no FAIL
        let (r, lines) = cmp(&one(mk(12, 1), &side(true)), &one(mk(12, 2), &[(K_EMITTED, 1)]), rows, &[]);
        assert_eq!(lines, vec!["step 7 masked-equal"]);
        assert!(r.ok(), "{r:?}");
        assert_eq!(r.menu.as_ref().unwrap().flagged, 1);
        // mutation: the flag forced on at a step where neither text drawer had glyphs: menu_check fails the pass
        let (r, lines) = cmp(&one(mk(0, 1), &side(true)), &one(mk(0, 2), &[(K_EMITTED, 1)]), rows, &[]);
        assert_eq!(lines, vec!["step 7 masked-equal"]);
        assert!(!r.ok());
        assert_eq!(r.menu.unwrap().fails, vec!["FAIL step 7: port menu flag 1 (port text drawer had none) but the original's text drawer had none".to_string()]);
        // no flag: region 32 differs
        let (r, lines) = cmp(&one(mk(0, 1), &side(false)), &one(mk(0, 2), &[(K_EMITTED, 1)]), rows, &[]);
        assert!(lines[0].starts_with("step 7 DIFFER region 32 +0x0") && !r.ok(), "{lines:?}");
        // menu rows without any port flag source: refused
        let (r, _) = cmp(&one(mk(0, 1), &[]), &one(mk(0, 1), &[]), rows, &[]);
        assert!(r.fatal.as_deref().is_some_and(|f| f.contains("no port menu flag")));
    }

    #[test]
    fn unresolved_and_cond_rows() {
        let p = evolve(3);
        let mut o = evolve(3);
        o[1].1[1].bytes.as_mut().unwrap()[2] = 0x99;
        o[2].1[1].bytes.as_mut().unwrap()[2] = 0x99;
        let (sp, so) = (stream(&p, 1000, &[]).0, stream(&o, 1000, &[]).0);
        // a pool row needs *0x4b24a0, which no recorded region covers (region 0 unreadable here): UNRESOLVED, a failure
        let (r, lines) = cmp(&sp, &so, "pool\t0x7c\t4\ts\tr\n", &[]);
        assert_eq!(lines[1], "step 1 UNRESOLVED region 1: the mask reads 0x4b24a0, outside every recorded region");
        assert!(!r.ok() && r.unresolved == 2);
        // a cond row: masked only where the stale file has an allowed run at that step (1), compared at step 2; a run
        // with another origin is INVALID; a cond table without a stale file is refused
        let rows = sm::parse("abs\t0x4ae612\t1\ts\tcond origins=s:1:2\n").unwrap();
        let run = |o: &str| sm::parse_stale(&format!("1 4ae612 1 {o}\n")).unwrap();
        let go = |st: Option<&HashMap<u32, Vec<(u32, u32, String)>>>| { let mut l = Vec::new(); let r = compare4(&sp[..], &so[..], &Inputs { rows: &rows, table_fnv: 1, expect_table: None, layout: &[], stale: st, base_region: None, scored: None, menudraw: None, gate: None }, &mut |x| l.push(x.to_string())); (r, l) };
        let good = run("s:1:2");
        let (r, l) = go(Some(&good));
        assert_eq!(&l[1..], &["step 1 masked-equal", "step 2 DIFFER region 1 +0x2 (0x4ae612)"]);
        assert_eq!(r.differ, 1);
        let other = run("s:9:9");
        let (r, l) = go(Some(&other));
        assert!(l[1].starts_with("step 1 INVALID: cond row abs 0x4ae612: stale origin s:9:9 not allowed") && r.invalid == 1, "{l:?}");
        assert!(go(None).0.fatal.as_deref().is_some_and(|f| f.contains("no stale file")));
    }
    #[test]
    fn norender_stream_refused_by_render_gates() {
        // NORENDER condition 3 (DM 2026-12-09): the tag in the writer id; state and video take it, live/av/bless refuse it
        let mut buf = Vec::new();
        Writer4::new(&mut buf, "rplay stephash_port norender", &[0x4b1900]).unwrap().finish().unwrap();
        let r = Reader4::new(&buf[..]).unwrap();
        assert!(r.header.norender());
        for g in ["state", "video"] { assert!(gate_allows(&r.header, g).is_ok(), "{g}"); }
        for g in ["live", "av", "bless"] { assert!(gate_allows(&r.header, g).unwrap_err().contains("refuses a NORENDER stream"), "{g}"); }
        assert!(gate_allows(&r.header, "frames").unwrap_err().contains("unknown gate"));
        let plain = Header4 { writer: "rplay stephash_port".into(), layout: vec![], layout_fnv: 0, regions: 0 };
        assert!(!plain.norender() && gate_allows(&plain, "bless").is_ok());
        // compare4 refuses before reading any step
        let rows: Vec<sm::Row> = Vec::new();
        let rep = compare4(&buf[..], &buf[..], &Inputs { rows: &rows, table_fnv: 1, expect_table: None, layout: &[0x4b1900], stale: None, base_region: None, scored: None, menudraw: None, gate: Some("bless") }, &mut |_| {});
        assert!(rep.fatal.as_deref().is_some_and(|f| f.contains("bless gate refuses")), "{:?}", rep.fatal);
    }

}
