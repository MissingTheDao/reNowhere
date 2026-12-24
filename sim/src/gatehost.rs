//! Gate host (moved from examples/freerun.rs, 2026-11-23, module 4; hand-written harness code, behaviour-identical):
//! the OutsideB host of the free-running gate, the recording reader and the memory seeding. Used by freerun and by
//! render/examples/rframe (the module-4 frame gate).
#![allow(dead_code)]
use crate::mem::Mem; use crate::pass::Outside; use crate::phase_b::OutsideB; use crate::Sim;
use std::cell::RefCell; use std::collections::{BTreeMap, HashMap, HashSet}; use std::rc::Rc;
use std::io::{Read, Seek, SeekFrom};


/// Host input bytes (step4/PLAN.md "Host interface input list"): written by the host in the original, not carried game state.
pub const HOST_INPUTS: &[(u32, u32)] = &[(0x4b1908, 0x4b190c), (0x4b1a2c, 0x4b1a30), (0x4b226c, 0x4b2270), (0x9ca824, 0x9ca858),
    (0x45f2b0, 0x45f2b4), (0x4b18f0, 0x4b18fc), (0x4b1924, 0x4b1928), (0x4b1d00, 0x4b1d04), (0x7c95e8, 0x7c95f0),
    (0x4b1878, 0x4b187c), (0x4b18d0, 0x4b18d4), (0x4b2277, 0x4b2278), (0x4b3248, 0x4b324c)];
/// Readers whose ctx-block leftover reads are allowed after the per-level poke proof (run/levelgate.sh; PLAN 2026-11-18)
pub const LEFTOVER_READERS: &[u32] = &[0x434cd0, 0x433500, 0x408b00];
/// Per-step values the host hooks hand out, set by `Run` at the start of each step (shared with `Host`).
pub struct HostStep { pub step: usize, pub ticks: u32, pub music: Option<(u8, u32)>, pub load: Option<(u32, Mem)>, pub voices: Option<Vec<u8>> }
pub struct Host { pub pad: Vec<u8>, pub log: BTreeMap<String, usize>, pub hs: Rc<RefCell<HostStep>> }
impl Host { pub fn note(&mut self, s: &str) { *self.log.entry(s.to_string()).or_insert(0) += 1; } }
impl Outside for Host {
    fn carried_released(&mut self, _m: &mut Mem, _o: u32) { self.note("carried_released"); }
    fn stop_voices(&mut self, _m: &mut Mem, _o: u32) { self.note("stop_voices"); }
    fn after_remove(&mut self, _m: &mut Mem, _o: u32) { self.note("after_remove"); }
}
impl OutsideB for Host {
    // the original's GetTickCount of this frame (0x7c6248 in its next point-0 record, region 23; 0 when not captured)
    fn ticks(&mut self, _mem: &mut Mem) -> u32 { self.note("ticks"); self.hs.borrow().ticks }
    /// 0x41e2b0 music/speech state machine (host audio): the gate supplies its state words as recorded at the
    /// end of the step (PLAN host input list: 0x4b2277 speech state, 0x4b1c60) (hand-written)
    fn music_update(&mut self, m: &mut Mem) { let mu = self.hs.borrow().music; if let Some((s, t)) = mu { m.set_u8(0x4b2277, s); m.set_u32(0x4b1c60, t); } if let Some(v) = self.hs.borrow().voices.as_ref() { for (j, b) in v.iter().enumerate() { m.set_u8(0x4b3260 + j as u32, *b); } } self.note("music_update"); }
    fn handler_missing(&mut self, _m: &mut Mem, k: u16, _o: u32) { self.note(&format!("handler_missing {k:#x}")); }
    fn anim_start(&mut self, _m: &mut Mem, _o: u32, _a: u32, _b: u32, _c: u32, _d: u32) { self.note("anim_start (host)"); }
    fn cond_missing(&mut self, _m: &mut Mem, id: u8, _o: u32, _r: u32) -> u32 { self.note(&format!("cond_missing {id}")); 0 }
    fn act_missing(&mut self, _m: &mut Mem, id: u8, _o: u32, _r: u32) { self.note(&format!("act_missing {id}")); }
    fn player_cam(&mut self, _m: &mut Mem, _x: i32, _y: i32, _z: i32) { self.note("player_cam (host)"); }
    fn input_poll(&mut self, m: &mut Mem) {
        // the same 14 bytes the recording's DLL injected at 0x44923d in this step
        let n = self.hs.borrow().step;
        if 14 * n + 14 <= self.pad.len() {
            let r = self.pad[14 * n..14 * n + 14].to_vec();
            for j in 0..8 { m.set_u8(0x4b31c0 + j, r[j as usize]); }
            for j in 0..2 { m.set_u8(0x4b18d0 + j, r[8 + j as usize]); }
            for j in 0..4 { m.set_u8(0x7c95f8 + j, r[10 + j as usize]); }
        }
        self.note("input_poll");
    }
    fn level_prepare(&mut self, _m: &mut Mem, _l: u32) { self.note("level_prepare (host, writes game state)"); }
    /// the gate records the port's load request (level argument, memory at that moment); Run::handle_load checks it
    fn level_load(&mut self, m: &mut Mem, l: u32) { self.hs.borrow_mut().load = Some((l, m.clone())); self.note("level_load (host, writes game state)"); }
    fn file_open(&mut self, _m: &mut Mem, _p: u32, _md: u32) -> u32 { self.note("file_open"); 0 }
    /// Ideal clock: every QueryPerformanceCounter reads the pacer's current deadline (0x7c95e8, 8 bytes). The pacer's
    /// first read in a frame then sees the previous deadline (a full period left: no render skip) and its wait loop
    /// sees the new deadline (on time: the loop ends). Every recorded step has 0x4b1d00 = 0, 0x4b1924 = 0.
    fn qpc_at(&mut self, m: &mut Mem, addr: u32) {
        let (lo, hi) = (m.u32(0x7c95e8), m.u32(0x7c95ec));
        m.set_u32(addr, lo); m.set_u32(addr + 4, hi);
        self.note("qpc");
    }
}

pub struct Rec { pub step: u32, pub regs: Vec<(u32, Vec<u8>)> }

/// Next full point-0 record of the capture (streaming).
pub fn next_point0(f: &mut std::io::BufReader<std::fs::File>) -> Option<Rec> {
    loop {
        let mut h = [0u8; 12];
        f.read_exact(&mut h).ok()?;
        let u = |b: &[u8], i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
        let (pt, step, n) = (u(&h, 0), u(&h, 4), u(&h, 8) as usize);
        let mut heads = Vec::new();
        for _ in 0..n { let mut r = [0u8; 16]; f.read_exact(&mut r).ok()?; heads.push((u(&r, 0), u(&r, 4) as usize)); }
        let mut full = [0u8; 1]; f.read_exact(&mut full).ok()?;
        if full[0] == 0 { continue; }
        let total: usize = heads.iter().map(|x| x.1).sum();
        if pt != 0 { f.seek(SeekFrom::Current(total as i64)).ok()?; continue; }
        let mut regs = Vec::new();
        for (a, l) in heads { let mut v = vec![0u8; l]; f.read_exact(&mut v).ok()?; regs.push((a, v)); }
        crate::edition::recording_to_us(&mut regs);   // another edition's recording: its code pointers -> the US ones
        return Some(Rec { step, regs });
    }
}

pub fn exe_data() -> Vec<(u32, Vec<u8>)> {
    // GAMEDIR (as the hosts' LoadIo; the release launcher sets it), else the dev layout
    let dir = std::env::var("GAMEDIR").unwrap_or_else(|_| "../run/game/bin".into());
    // an error here ends the program with one clear line (review 2026-12-01: no panic for the player)
    let fail = |e: String| -> ! { eprintln!("reNowhere: {e}"); std::process::exit(3) };
    let d = std::fs::read(std::path::Path::new(&dir).join("bugs.exe")).unwrap_or_else(|e| fail(format!("cannot read {dir}/bugs.exe: {e}")));
    let mut v = vec![(0x45c000, d[0x5a800..0x5a800 + 0x12e7].to_vec()), (0x45e000, d[0x5bc00..0x5bc00 + 0x53a00].to_vec())];
    // another edition than US v1.6 (sim::edition): its code pointers -> the US addresses the port uses
    if crate::edition::identify(&d) == Some(crate::edition::Edition::Eu10) {
        if let Err(e) = crate::edition::to_us(&mut v, &d, &crate::edition::CodeMap::parse(crate::edition::EU10_MAP)) { fail(e); }
    }
    v
}

/// Bytes excluded from the comparison (STATE_CAPTURE.md / tools/detcheck.py), by address, for this record's layout.
pub fn excluded(r: &Rec, mem: &Mem) -> HashSet<u32> {
    let mut x = HashSet::new();
    for a in [0x4b18c0u32, 0x4b18c8, 0x4b1ac4, 0x4b1c2c, 0x4b1c74, 0x4b1cec, 0x4b1dc8, 0x4b1de4, 0x4b1dec, 0x4b1df0, 0x4b1e3c] {
        for j in 0..4 { x.insert(a + j); }
    }
    for j in 0..24 * 0x14 { x.insert(0x4b3260 + j); }                      // voice table (audio-owned)
    // the original copies its stack garbage into the camera matrices (step4/STATE_CAPTURE.md, stale-stack rules)
    for a in [0x4efaf2u32, 0x4efb12, 0x52fcf2] { x.insert(a); x.insert(a + 1); }
    if let Some((b, v)) = r.regs.get(9) { for j in 0..v.len() as u32 { x.insert(b + j); } }   // pacer words
    let ctx = mem.u32(0x4efac0);
    for o in [0xacu32, 0xad, 0xae, 0xaf, 0x6, 0x7, 0x156, 0x157, 0x176, 0x177, 0x196, 0x197, 0x1b6, 0x1b7, 0x24, 0x25, 0x26, 0x27] { x.insert(ctx + o); }
    let (pool, cnt) = (mem.u32(0x4b24a0), mem.i16(0x4b28c0).max(0) as u32);
    for k in 0..cnt { for j in 0x7c..0x80 { x.insert(pool + 500 * k + j); } }  // object frame stamp
    let (parts, pn) = (mem.u32(0x4b2240), mem.i16(0x4b2244).max(0) as u32);
    for k in 0..pn { for j in [0x1cu32, 0x1d, 0x1e, 0x1f, 0xa6, 0xa7] { x.insert(parts + 0xb8 * k + j); } }
    x
}

pub fn seed(r: &Rec, exe: &[(u32, Vec<u8>)]) -> Mem {
    let mut mem = Mem::default();
    // the last region of a STEPGAME point-0 record is the whole game block; regions inside it are not added again
    let (gb, g) = r.regs.last().cloned().unwrap();
    let has_game = g.len() > 0x1000;
    if has_game { mem.add(gb, g.clone()); }
    for (k, (b, v)) in r.regs.iter().enumerate() {
        if *b == 0 || v.is_empty() || (has_game && k == r.regs.len() - 1) { continue; }
        if has_game && *b >= gb && b + v.len() as u32 <= gb + g.len() as u32 { continue; }
        mem.add(*b, v.clone());
    }
    if let Some((gb2, _)) = r.regs.get(2) { if *gb2 != 0 { mem.add(0x52fd00, (gb2 - 0x10000).to_le_bytes().to_vec()); } }
    if let Some((cb, _)) = r.regs.get(13) { mem.add(0x4efac0, cb.to_le_bytes().to_vec()); }
    mem.add(crate::anim::SCRATCH, vec![0; 0x10000]);
    for (b, v) in exe { mem.add(*b, v.clone()); }
    // renderer BSS 0x5f0000..0x7c7000 (camera floats, clip/portal buffers, vertex buffer): written by simulation
    // functions (0x40efb0 family, 0x411350, 0x411b10) before they read it within a frame; a recording without
    // RENOWHERE_CALLBSS has no such region, so the port's writes were dropped and reads returned 0 (hand-written fix)
    if !mem.regions().iter().any(|(b, v)| *b <= 0x6ac220 && 0x6ac224 <= b + v.len() as u32) { mem.add(0x5f0000, vec![0; 0x1d7000]); }
    mem
}

