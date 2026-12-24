//! Port side of the parity runner's per-step hash stream.
//! At every main-loop entry (0x4065e0, nested ones included) after the first game swap - where the original's stepcap
//! hook arms itself - one crate::stephash record is written; with STEPHASH_REF (the original's stream) the port's
//! pointers are translated to the original's addresses and every step is compared as it runs.
//! Drafted by the local model; review fixes by Claude: whole reference records parsed (the draft parsed 16 bytes),
//! own record compared (not the region list), raw region bytes dumped, per-step word count, a block kept when only the
//! other one is 0, "reference ended" once, env read once.
use crate::stephash as sh;
use crate::stepmask as sm;
use std::cell::RefCell;
use std::io::{BufWriter, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

impl crate::audiolog::Read for crate::mem::Mem {
    fn u8(&self, a: u32) -> u8 { crate::mem::Mem::u8(self, a) }
    fn u16(&self, a: u32) -> u16 { crate::mem::Mem::u16(self, a) }
    fn u32(&self, a: u32) -> u32 { crate::mem::Mem::u32(self, a) }
}

pub struct PortSide<'a>(pub &'a crate::mem::Mem);

impl sh::Side for PortSide<'_> {
    fn rd32(&self, a: u32) -> u32 { self.0.u32(a) }
    fn rd16(&self, a: u32) -> i16 { self.0.i16(a) }
    /// the bytes may span several Mem regions (region 24 0x4e5ea0..0x510000 does in the port). Pages are created on the
    /// first write, and an unmapped byte reads as 0 in the port (Mem's miss), so gaps are 0; None only when the first
    /// byte is unmapped (a region behind a pointer that is not set up yet, as the hook's unreadable region)
    fn bytes(&self, a: u32, n: u32) -> Option<Vec<u8>> {
        self.0.find(a, 1)?;
        let mut v = Vec::with_capacity(n as usize);
        while (v.len() as u32) < n {
            let at = a + v.len() as u32;
            match self.0.find(at, 1) {
                Some((idx, off)) => {
                    let p = &self.0.regions()[idx].1;
                    if off >= p.len() {
                        // diagnostic (080823 crash at step 193,393): the segment lookup gave an offset outside its region
                        let scan: Vec<(usize, u32, usize)> = self.0.regions().iter().enumerate()
                            .filter(|(_, (b, d))| at >= *b && (at as u64) < *b as u64 + d.len() as u64).map(|(i, (b, d))| (i, *b, d.len())).collect();
                        eprintln!("[stephash] bytes anomaly: a {a:#x} n {n:#x} at {at:#x} -> idx {idx} off {off:#x}, region base {:#x} len {:#x}; regions holding at: {scan:x?}; {} regions",
                            self.0.regions()[idx].0, p.len(), self.0.regions().len());
                    }
                    let take = (p.len() - off).min((n as usize) - v.len());
                    let h0 = p.header();
                    v.extend((0..take).map(|i| p.get(off + i)));
                    // FINDINGS.md P1: the region's header must not change during the read
                    let h1 = p.header();
                    if h0 != h1 { panic!("[P1] region {idx} header changed during a read: {h0:x?} -> {h1:x?}, thread {:?}", std::thread::current().name()); }
                }
                None => v.push(0),
            }
        }
        Some(v)
    }
}

static SWAPPED: AtomicBool = AtomicBool::new(false);
/// the step of the latest record (u32::MAX before the first): rplay's FRAMESTEPS uses it with FRAMESTEPS_STEPHASH=1
pub static CURRENT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(u32::MAX);

thread_local! {
    /// the game heap's live blocks (start -> size), reported by the host's arena (render::loadio) when STEPHASH is on
    static HEAP: RefCell<std::collections::BTreeMap<u32, u32>> = const { RefCell::new(std::collections::BTreeMap::new()) };
}
/// a parity pass (STEPHASH set): the record and the P1 checks run
pub fn active() -> bool { on() }
fn on() -> bool { static ON: OnceLock<bool> = OnceLock::new(); *ON.get_or_init(|| crate::env_var!("STEPHASH").map(|v| v.to_string()).is_ok()) }
/// The game heap allocated / freed a block (the host's arena calls these).
pub fn note_alloc(start: u32, size: u32) { if on() { HEAP.with(|h| { h.borrow_mut().insert(start, size); }); } }
pub fn note_free(start: u32) { if on() { HEAP.with(|h| { h.borrow_mut().remove(&start); }); } }
/// The live heap block holding `a`: (start, size).
fn block_of(a: u32) -> Option<(u32, u32)> {
    HEAP.with(|h| h.borrow().range(..=a).next_back().map(|(&s, &n)| (s, n)).filter(|&(s, n)| (a as u64) < s as u64 + n as u64))
}
/// Called by the GL host at every game wglSwapBuffers: the original's hook arms itself at the first one.
pub fn note_swap() { SWAPPED.store(true, Ordering::Relaxed); }

/// The port's own menu replaced the game's text drawing in the frame just prepared (render menuhost::title_render_text,
/// with glyph records to draw): taken by the next step record (2026-12-07, the menu mask rows)
pub static MENU_DRAW: AtomicBool = AtomicBool::new(false);
pub fn note_menu_draw() { MENU_DRAW.store(true, Ordering::Relaxed); }
thread_local! {
    /// the union of the frame boxes the port's menu drew in the frame just prepared (menuhost; the reduced video gate)
    static MENU_RECT: std::cell::Cell<Option<[i32; 4]>> = const { std::cell::Cell::new(None) };
}
pub fn note_menu_rect(b: [i32; 4]) {
    MENU_RECT.with(|r| r.set(Some(match r.get() { Some(a) => [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])], None => b })));
}
/// entries of 0x447d40 (the glyph-count reset) since the last step record: one per step from 0x4065e0, a second one is the
/// loader 0x430f80 (crate::mem::dump_at counts them)
pub static RESETS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// a 2D quad was emitted since the last record (crate::mem::dump_at: an entry of one of the six emitters, each of which
/// increments 0x623650), and the carried flag: the menu flag of the last record whose frame emitted
pub static EMITTED: AtomicBool = AtomicBool::new(false);
static CARRIED: AtomicBool = AtomicBool::new(false);
/// the part arm, explicit (advisor 2026-12-16, next-binary-change item 3): cond rows on kind part in the run table, the first
/// step whose particle slots they cover (logged once), and the number of steps they covered (logged at finish)
static PART_ROWS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static PART_ACTIVE: AtomicBool = AtomicBool::new(false);
static PART_STEPS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub const EMITTERS: [u32; 6] = [0x40a6c0, 0x40aaf0, 0x40b130, 0x40b550, 0x41f800, 0x41ffc0];

struct State {
    /// STEPHASH_MENUDRAW=<file> (2026-12-07): per record "<step> 1" when the menu flag is set, and with dead rows
    /// "<step> c <cursor addr hex> <value hex>" every step (the original side's peer cursor)
    menudraw: Option<BufWriter<std::fs::File>>,
    out: String,
    writer: BufWriter<std::fs::File>,
    rows: Vec<sm::Row>,
    reference: Option<Vec<u8>>,
    step: u32,
    matching: u32,
    compared: u32,
    first_diff: Option<u32>,
    ended: bool,
    dumps: usize,
    dump_limit: usize,
    /// STEPHASH_DUMPAT=<step>,<step>...: dump the differing regions at these steps too (multiples of 30: the original's full records)
    dump_at: Vec<u32>,
    /// STEPHASH_AUDIO=<file>: the audio state (crate::audiolog::BUGS) per step, one JSON line (the hook's RENOWHERE_AUDIOLOG twin)
    audio: Option<BufWriter<std::fs::File>>,
    /// STEPHASH_CLOCK=<file>: the pacer's skip / late words (0x4b1d00, 0x4b1924) at every main-loop entry, "<step> <skip>
    /// <late>" per line: the schedule the original's pass replays (hook RENOWHERE_SKIPS; DM 2026-12-05: the recording is the truth)
    clock: Option<BufWriter<std::fs::File>>,
    /// STEPHASH_STATES=<dir> (the video gate, DM 2026-12-05): for every STEPHASH_STATESAT step n (default: the DUMPAT list;
    /// long sessions keep states every 30 steps but full dumps every 300), <dir>/s<n>.rnsc holds the port's
    /// state at n-1 and n as two full point-0 records in the stepcap capture format (rframe renders step n-1 from it)
    states: Option<String>,
    states_at: Vec<u32>,
    /// STEPHASH_EXTRA=<hex addr>:<hex len>[,...] (2026-12-06, opt-in): the ranges, <out>.extra (a plain FNV per range per
    /// step) and <out>.extraraw (the ranges' bytes at the DUMPAT steps); see crate::stephash::parse_extra
    extra: Option<(Vec<(u32, u32)>, BufWriter<std::fs::File>, BufWriter<std::fs::File>)>,
    /// RECORD_V=4 (DIAG, 2026-12-08): the record v4 stream (crate::rec4, unmasked, raw chunk deltas) next to the v3 one,
    /// through a `zstd -q -3` child into <STEPHASH minus ".mh">.mh4; v3 is written unchanged
    v4: Option<V4>,
}

struct V4 { w: Option<crate::rec4::Writer4<BufWriter<std::process::ChildStdin>>>, child: std::process::Child, path: String }
impl V4 {
    fn start(out: &str, rows: &[sm::Row]) -> V4 {
        let path = format!("{}.mh4", out.strip_suffix(".mh").unwrap_or(out));
        let mut child = std::process::Command::new("zstd").args(["-q", "-3", "-f", "-o", &path]).stdin(std::process::Stdio::piped()).spawn()
            .unwrap_or_else(|e| { eprintln!("RECORD_V=4: zstd: {e}"); std::process::exit(2) });
        // the layout input: the table's root rows (for now; a separate layout file later, record-v4-design.md)
        let layout: Vec<u32> = rows.iter().filter(|r| r.kind == sm::Kind::Root).map(|r| r.a).take(sh::ROOTS).collect();
        let stdin = BufWriter::with_capacity(4 << 20, child.stdin.take().unwrap());
        // NORENDER=1 tags the stream (DM 2026-12-09 condition 3): the gates that need the port's renderer refuse it (rec4::gate_allows)
        let id = if norender() { "rplay stephash_port norender" } else { "rplay stephash_port" };
        let w = crate::rec4::Writer4::new(stdin, id, &layout).unwrap_or_else(|e| { eprintln!("RECORD_V=4 {path}: {e}"); std::process::exit(2) });
        eprintln!("[stephash] record v4 -> {path} (layout {layout:x?})");
        V4 { w: Some(w), child, path }
    }
    fn step(&mut self, mem: &crate::mem::Mem, step: u32, blocks: &[sm::Block], side: &[(u32, u32)]) {
        let Some(w) = self.w.as_mut() else { return };
        // a broken pipe stops the stream without its end record: the reader then fails it as truncated (never a silent pass)
        if let Err(e) = w.step(&PortSide(mem), step, 0, blocks, side) { eprintln!("[stephash] record v4 {}: step {step}: {e}: stream stopped", self.path); self.w = None; }
    }
}
impl Drop for V4 { fn drop(&mut self) {
    let ended = self.w.take().map(|w| w.finish().map(drop));
    drop(self.child.stdin.take());
    let st = self.child.wait();
    eprintln!("[stephash] record v4 end: {}: end record {:?}, zstd {:?}", self.path, ended.map(|r| r.map_err(|e| e.to_string())), st.map(|s| s.code()));
} }

impl Drop for State {
    fn drop(&mut self) {
        let _ = self.writer.flush();
        if let Some(a) = self.audio.as_mut() { let _ = a.flush(); }
        if let Some(c) = self.clock.as_mut() { let _ = c.flush(); }
        if let Some(c) = self.menudraw.as_mut() { let _ = c.flush(); }
        if let Some((_, x, r)) = self.extra.as_mut() { let _ = x.flush(); let _ = r.flush(); }
        drop(self.v4.take());
        eprintln!("[stephash] end: {} steps written to {}, {}/{} equal, first diff {:?}", self.step, self.out, self.matching, self.compared, self.first_diff);
    }
}

thread_local! { static STATE: RefCell<Option<State>> = const { RefCell::new(None) }; }

fn start() -> State {
    let out = crate::env_var!("STEPHASH").map(|v| v.to_string()).unwrap();
    let table = crate::env_var!("STEPHASH_TABLE").map(|v| v.to_string()).unwrap_or_else(|_| { eprintln!("STEPHASH needs STEPHASH_TABLE"); std::process::exit(2) });
    let (rows, fnv) = sm::load(&table).unwrap_or_else(|e| { eprintln!("STEPHASH_TABLE: {e}"); std::process::exit(2) });
    // cond rows are masked by the taint state: without TAINTCHECK=1 the pass must not run (never a silent compare or mask)
    crate::taint::set_noread(&rows);   // the standing reader check: a noread origin used fails the pass (TAINTCHECK)
    if rows.iter().any(|r| r.noread) && !crate::taint::check_armed() { eprintln!("STEPHASH_TABLE {table} has noread rows: the port pass needs TAINTCHECK=1"); std::process::exit(2); }
    if sm::has_cond(&rows) && !crate::taint::check_armed() { eprintln!("STEPHASH_TABLE {table} has cond rows: the port pass needs TAINTCHECK=1"); std::process::exit(2); }
    // menu rows key on "the port replaced the game's text drawing": outside the title that is the in-level text feature
    // (FontTexts; menuhost::title_render_text), which a parity pass must have off so the key means menus only (DM 2026-12-07)
    if sm::has_menu(&rows) && crate::features::on(crate::features::Feature::FontTexts) { eprintln!("STEPHASH_TABLE {table} has menu rows: the port pass needs font_texts off"); std::process::exit(2); }
    let reference = crate::env_var!("STEPHASH_REF").map(|v| v.to_string()).ok().map(|p| {
        let d = std::fs::read(&p).unwrap_or_else(|e| { eprintln!("STEPHASH_REF {p}: {e}"); std::process::exit(2) });
        if d.len() < 16 || d[..16] != sh::header(fnv)[..] { eprintln!("STEPHASH_REF made with another mask table"); std::process::exit(2); }
        d
    });
    let f = std::fs::File::create(&out).unwrap_or_else(|e| { eprintln!("STEPHASH {out}: {e}"); std::process::exit(2) });
    // the v3 file has a fixed header: a NORENDER pass leaves <out>.norender beside it (the runner's gates read it); a
    // pass with a renderer removes a stale one
    let marker = format!("{out}.norender");
    if norender() { std::fs::write(&marker, "NORENDER=1: no renderer; refused by the live-grab, A/V and bless gates\n").unwrap_or_else(|e| { eprintln!("{marker}: {e}"); std::process::exit(2) }); }
    else { let _ = std::fs::remove_file(&marker); }
    let mut writer = BufWriter::new(f);
    writer.write_all(&sh::header(fnv)).unwrap();
    let dump_limit = crate::env_var!("STEPHASH_DUMPS").map(|v| v.to_string()).ok().and_then(|s| s.parse().ok()).unwrap_or(5);
    eprintln!("[stephash] {out}: table {table} ({} rows, fnv {fnv:#018x}), reference {}", rows.len(), reference.as_ref().map_or(0, |d| (d.len() - 16) / sh::RECORD_LEN));
    // the part-arm marker (DM 2026-12-15 08:40): cond rows on kind part are live in this build
    { let np = rows.iter().filter(|r| r.cond && r.kind == sm::Kind::Part).count(); PART_ROWS.store(np as u32, Ordering::Relaxed); if np > 0 { eprintln!("[stephash] part arm: {np} cond rows on kind part live (noread checked in the run)"); } }
    let dump_at: Vec<u32> = crate::env_var!("STEPHASH_DUMPAT").map(|v| v.to_string()).map(|v| v.split(',').filter_map(|x| x.trim().parse().ok()).collect()).unwrap_or_default();
    let audio = crate::env_var!("STEPHASH_AUDIO").map(|v| v.to_string()).ok().map(|p| BufWriter::new(std::fs::File::create(&p).unwrap_or_else(|e| { eprintln!("STEPHASH_AUDIO {p}: {e}"); std::process::exit(2) })));
    let clock = crate::env_var!("STEPHASH_CLOCK").map(|v| v.to_string()).ok().map(|p| BufWriter::new(std::fs::File::create(&p).unwrap_or_else(|e| { eprintln!("STEPHASH_CLOCK {p}: {e}"); std::process::exit(2) })));
    let states = crate::env_var!("STEPHASH_STATES").map(|v| v.to_string()).ok();
    if let Some(d) = states.as_ref() { let _ = std::fs::create_dir_all(d); }
    let states_at = crate::env_var!("STEPHASH_STATESAT").map(|v| v.to_string()).map(|v| v.split(',').filter_map(|x| x.trim().parse().ok()).collect()).unwrap_or_else(|_| dump_at.clone());
    let extra = crate::env_var!("STEPHASH_EXTRA").map(|v| v.to_string()).ok().map(|v| {
        let r = sh::parse_extra(&v);
        let mk = |suffix: &str| { let p = format!("{out}{suffix}"); BufWriter::new(std::fs::File::create(&p).unwrap_or_else(|e| { eprintln!("STEPHASH_EXTRA {p}: {e}"); std::process::exit(2) })) };
        let mut x = mk(".extra");
        x.write_all(&sh::extra_header(&r)).unwrap();
        eprintln!("[stephash] extra ranges {r:x?} -> {out}.extra");
        (r, x, mk(".extraraw"))
    });
    let menudraw = crate::env_var!("STEPHASH_MENUDRAW").map(|v| v.to_string()).ok().map(|p| BufWriter::new(std::fs::File::create(&p).unwrap_or_else(|e| { eprintln!("STEPHASH_MENUDRAW {p}: {e}"); std::process::exit(2) })));
    let v4 = match crate::env_var!("RECORD_V").map(|v| v.trim()) {
        Ok("4") => Some(V4::start(&out, &rows)),
        Ok("3") | Err(()) => None,
        Ok(v) => { eprintln!("RECORD_V={v}: only 3 (v3 alone) or 4 (v3 + v4)"); std::process::exit(2) }
    };
    State { v4, menudraw, out, writer, rows, reference, step: 0, matching: 0, compared: 0, first_diff: None, ended: false, dumps: 0, dump_limit, dump_at, audio, clock, states, states_at, extra }
}

/// Called at every main-loop entry (crate::mem::dump_at, f == 0x4065e0).
pub fn on_entry(mem: &crate::mem::Mem) {
    if !on() || !SWAPPED.load(Ordering::Relaxed) { return; }
    let _quiet = crate::taint::Quiet::new();   // an observer: its reads are not the game's (TAINTCHECK)
    STATE.with(|cell| {
        let mut g = cell.borrow_mut();
        let st = g.get_or_insert_with(start);
        let step = st.step;
        st.step += 1;
        CURRENT.store(step, Ordering::Relaxed);
        crate::slotwatch::scan(mem);   // SLOTWATCH=1 (finding 11 closure): the object table's live bits per step
        let off = 16 + step as usize * sh::RECORD_LEN;
        let refrec = st.reference.as_ref().and_then(|d| d.get(off..off + sh::RECORD_LEN)).and_then(sh::parse);
        // one block per root row: the port's heap block holding the root's value, placed so that the value maps to the
        // original's value of the same root (a root may point inside its block)
        let mut blocks: Vec<sm::Block> = Vec::new();
        if let Some((_, oroots, _)) = &refrec {
            for (i, r) in st.rows.iter().filter(|r| r.kind == sm::Kind::Root).enumerate().take(sh::ROOTS) {
                let (pv, ov) = (mem.u32(r.a), oroots[i]);
                if pv == 0 || ov == 0 { continue; }
                if let Some((start, size)) = block_of(pv) {
                    if !blocks.iter().any(|b| b.port == start) { blocks.push(sm::Block { port: start, orig: ov.wrapping_sub(pv - start), len: size }); }
                }
            }
        }
        if let Some(dir) = st.states.clone() {
            // n-1 opens the file (header + record), n appends the second record; with n and n+1 both kept, step n does both
            // (2026-12-16: it used to open s<n+1> only, so s<n> lacked its record n and rframe could not render step n-1)
            for (n, first) in state_files(step, &st.states_at) {
                let path = format!("{dir}/s{n}.rnsc");
                let regs = sh::regions(&PortSide(mem));
                let mut rec = Vec::new();
                if first {
                    rec.extend_from_slice(b"RNSC"); rec.extend_from_slice(&2u32.to_le_bytes()); rec.extend_from_slice(&(regs.len() as u32).to_le_bytes());
                }
                rec.extend_from_slice(&0u32.to_le_bytes()); rec.extend_from_slice(&step.to_le_bytes()); rec.extend_from_slice(&(regs.len() as u32).to_le_bytes());
                let data: Vec<Vec<u8>> = regs.iter().map(|&(a, l)| if a == 0 || l == 0 || l > 0x800000 { Vec::new() } else { sh::Side::bytes(&PortSide(mem), a, l).unwrap_or_default() }).collect();
                for (&(a, _), d) in regs.iter().zip(&data) { rec.extend_from_slice(&a.to_le_bytes()); rec.extend_from_slice(&(d.len() as u32).to_le_bytes()); rec.extend_from_slice(&sm::fnv(d).to_le_bytes()); }
                rec.push(1);
                for d in &data { rec.extend_from_slice(d); }
                use std::io::Write as _;
                if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(!first).write(true).truncate(first).open(&path) { let _ = f.write_all(&rec); }
            }
        }
        if let Some(c) = st.clock.as_mut() { let _ = writeln!(c, "{step} {} {}", mem.u32(0x4b1d00), mem.u32(0x4b1924)); }
        if let Some(a) = st.audio.as_mut() { let _ = writeln!(a, "{}", crate::audiolog::record(mem, &crate::audiolog::BUGS, step)); }
        // cond rows: masked where the taint state holds stale bytes now with an origin the row allows (another origin fails
        // here, before this step's record and stale runs are written); STALERANGES=cond writes the same bytes' runs
        if sm::has_cond(&st.rows) { crate::taint::set_cond_ranges(sm::cond_ranges(&st.rows, &|a| mem.u32(a), &|a| mem.i16(a))); }
        if PART_ROWS.load(Ordering::Relaxed) > 0 {
            let n: usize = st.rows.iter().filter(|r| r.cond && r.kind == sm::Kind::Part).map(|r| sm::row_starts(r, &|a| mem.u32(a), &|a| mem.i16(a)).len()).sum();
            if n > 0 {
                PART_STEPS.fetch_add(1, Ordering::Relaxed);
                if !PART_ACTIVE.swap(true, Ordering::Relaxed) { eprintln!("[stephash] part arm active from step {step}: {n} particle row starts checked"); }
            }
        }
        if crate::sitehits::armed() { crate::sitehits::step_entry(&st.rows, &|a| mem.u32(a), &|a| mem.i16(a)); }   // SITEHITS: this step's row bytes
        // the menu flag of this record: the port's own menu replaced the game's text drawing in the frame before it
        let menu = MENU_DRAW.swap(false, Ordering::Relaxed);
        if let Some(m) = st.menudraw.as_mut() {
            if menu { let _ = writeln!(m, "{step} 1"); }
            // "<step> r x0 y0 x1 y1": the port menu's frame box ([x0, x1) x [y0, y1) of the 512 x 384 frame) on a flagged step
            if let (true, Some(b)) = (menu, MENU_RECT.with(|r| r.get())) { let _ = writeln!(m, "{step} r {} {} {} {}", b[0], b[1], b[2], b[3]); }
            for c in sm::dead_cursors(&st.rows) { let _ = writeln!(m, "{step} c {c:x} {:x}", mem.u32(c)); }
        }
        MENU_RECT.with(|r| r.set(None));
        let loader = RESETS.swap(0, Ordering::Relaxed) >= 2;
        let emitted = EMITTED.swap(false, Ordering::Relaxed);
        if emitted { CARRIED.store(menu, Ordering::Relaxed); }
        let carried = CARRIED.load(Ordering::Relaxed);
        let ctx = sm::Ctx { stale: if sm::has_cond(&st.rows) { Some(&crate::taint::stale_key) } else { None }, menu: Some(menu), peer: None, loader: Some(loader), carried: Some(carried), emitted: Some(emitted) };
        raw_delta(mem, step, &blocks);
        let (rec, words) = sh::record(&PortSide(mem), &st.rows, step, &blocks, &ctx);
        st.writer.write_all(&rec).unwrap();
        if let Some(v4) = st.v4.as_mut() {
            // side data: the port's own observations only (record-v4-design.md); the dead rows' cursors keyed by address
            let mut side = vec![(crate::rec4::K_MENU, menu as u32), (crate::rec4::K_LOADER, loader as u32), (crate::rec4::K_CARRIED, carried as u32),
                (crate::rec4::K_EMITTED, emitted as u32), (crate::rec4::K_GLYPHS, mem.i16(sh::GLYPHS) as u16 as u32)];
            side.extend(sm::dead_cursors(&st.rows).into_iter().filter(|&c| c >= crate::rec4::CURSOR_KEYS).map(|c| (c, mem.u32(c))));
            v4.step(mem, step, &blocks, &side);
        }
        if let Some((r, x, raw)) = st.extra.as_mut() {
            let _ = x.write_all(&sh::extra_record(&PortSide(mem), step, r));
            if st.dump_at.contains(&step) { let _ = raw.write_all(&sh::extra_raw(&PortSide(mem), step, r)); }
        }
        match &refrec {
            Some((_, _, rr)) => {
                let own = sh::parse(&rec).unwrap().2;
                let d = sh::diff(rr, &own);
                st.compared += 1;
                if d.is_empty() { st.matching += 1; } else {
                    if st.first_diff.is_none() { st.first_diff = Some(step); eprintln!("[stephash] first diff at step {step}: regions {d:?}"); }
                    let at = st.dump_at.contains(&step);
                    if st.dumps < st.dump_limit || at {
                        if !at { st.dumps += 1; }
                        let dir = format!("{}.d", st.out);
                        let _ = std::fs::create_dir_all(&dir);
                        let regs = sh::regions(&PortSide(mem));
                        let _ = std::fs::write(format!("{dir}/{step}_blocks.txt"), blocks.iter().map(|b| format!("{:#x} {:#x} {:#x}\n", b.port, b.orig, b.len)).collect::<String>());
                        for &k in &d {
                            let (a, n) = regs[k];
                            if let Some(b) = sh::Side::bytes(&PortSide(mem), a, n) { let _ = std::fs::write(format!("{dir}/{step}_{k}_{a:08x}.bin"), b); }
                        }
                    }
                }
            }
            None if st.reference.is_some() && !st.ended => { st.ended = true; eprintln!("[stephash] reference ended at step {step}"); }
            // no reference (the port pass runs before the original's, which replays this pass's clock schedule): every region
            // at the DUMPAT steps, for the classifier against the original's full records
            None if st.reference.is_none() && st.dump_at.contains(&step) => {
                let dir = format!("{}.d", st.out);
                let _ = std::fs::create_dir_all(&dir);
                let regs = sh::regions(&PortSide(mem));
                for (k, &(a, n)) in regs.iter().enumerate() {
                    if a == 0 || n == 0 { continue; }
                    if let Some(b) = sh::Side::bytes(&PortSide(mem), a, n) { let _ = std::fs::write(format!("{dir}/{step}_{k}_{a:08x}.bin"), b); }
                }
            }
            None => {}
        }
        if step % 300 == 0 {
            let _ = st.writer.flush();
            eprintln!("[stephash] step {step}: {}/{} equal, translated words {words}, blocks {}", st.matching, st.compared, blocks.len());
        }
    });
}

/// Flush and close the stream (rplay calls it before it exits).
pub fn finish() {
    if PART_ROWS.load(Ordering::Relaxed) > 0 { eprintln!("[stephash] part arm: active at {} steps{}", PART_STEPS.load(Ordering::Relaxed), if PART_ACTIVE.load(Ordering::Relaxed) { "" } else { " (never active: no particle slots while the rows were live)" }); }
    STATE.with(|c| drop(c.borrow_mut().take())); RAWD.with(|r| drop(r.borrow_mut().take())); }

/// RAWDELTA=<dir> (diagnostic measurement, record v4 step 0, advisor 2026-12-08): per step every region translated as
/// sh::record does, cut into 256 B / 1 KiB / 4 KiB chunks; the bytes of the chunks that changed since the previous step
/// (all chunks of a region whose address or length moved) go to <dir>/raw_<size>.zst through a zstd -3 pipe, with a
/// 16-byte chunk header (step, region, chunk, length). The totals go to stderr at the end. Hand-written.
struct RawD { prev: Vec<Option<(u32, Vec<u8>)>>, pipes: Vec<(usize, std::process::Child, u64, u64)> }
impl Drop for RawD { fn drop(&mut self) {
    for (sz, c, n, b) in self.pipes.iter_mut() { drop(c.stdin.take()); let _ = c.wait(); eprintln!("[rawdelta] {sz} B chunks: {n} changed chunks, {b} raw bytes"); }
} }
thread_local! { static RAWD: std::cell::RefCell<Option<RawD>> = const { std::cell::RefCell::new(None) }; }
fn raw_delta(mem: &crate::mem::Mem, step: u32, blocks: &[sm::Block]) {
    static ON: OnceLock<Option<String>> = OnceLock::new();
    let Some(dir) = ON.get_or_init(|| crate::env_var!("RAWDELTA").ok().map(|v| v.to_string())) else { return };
    RAWD.with(|r| {
        let mut r = r.borrow_mut();
        let rd = r.get_or_insert_with(|| { let _ = std::fs::create_dir_all(dir); RawD { prev: Vec::new(), pipes: [256usize, 1024, 4096].iter().map(|&sz|
            (sz, std::process::Command::new("zstd").args(["-q", "-3", "-f", "-o", &format!("{dir}/raw_{sz}.zst")]).stdin(std::process::Stdio::piped()).spawn().expect("zstd"), 0u64, 0u64)).collect() } });
        let regs = sh::regions(&PortSide(mem));
        if rd.prev.len() < regs.len() { rd.prev.resize(regs.len(), None); }
        for (idx, &(addr, len)) in regs.iter().enumerate() {
            let bytes = if addr == 0 || len == 0 || len > 0x800000 { None } else { sh::Side::bytes(&PortSide(mem), addr, len) };
            let bytes = if bytes.is_none() && idx >= 28 && addr != 0 { Some(vec![0u8; len as usize]) } else { bytes };
            let Some(mut cur) = bytes else { rd.prev[idx] = None; continue };
            sm::translate(&mut cur, addr, blocks);
            let moved = !matches!(&rd.prev[idx], Some((a, p)) if *a == addr && p.len() == cur.len());
            for (sz, child, n, b) in rd.pipes.iter_mut() {
                let stdin = child.stdin.as_mut().unwrap();
                for (ci, ch) in cur.chunks(*sz).enumerate() {
                    let o = ci * *sz;
                    let same = !moved && rd.prev[idx].as_ref().is_some_and(|(_, p)| &p[o..o + ch.len()] == ch);
                    if same { continue; }
                    *n += 1; *b += ch.len() as u64;
                    let mut h = [0u8; 16];
                    h[0..4].copy_from_slice(&step.to_le_bytes()); h[4..8].copy_from_slice(&(idx as u32).to_le_bytes());
                    h[8..12].copy_from_slice(&(ci as u32).to_le_bytes()); h[12..16].copy_from_slice(&(ch.len() as u32).to_le_bytes());
                    let _ = stdin.write_all(&h); let _ = stdin.write_all(ch);
                }
            }
            rd.prev[idx] = Some((addr, cur));
        }
    });
}

/// NORENDER=1 (rplay, DIAG): this pass ran without a renderer (its records are tagged)
pub fn norender() -> bool { crate::env_var!("NORENDER") == Ok("1") }

/// The state files step `step` writes (STEPHASH_STATES): (n, true) opens s<n>.rnsc with its first record (step = n-1),
/// (n, false) appends the second record (step = n). Both when n and n+1 are kept (2026-12-16 fix).
pub fn state_files(step: u32, at: &[u32]) -> Vec<(u32, bool)> {
    let mut v = Vec::new();
    if step > 0 && at.contains(&step) { v.push((step, false)); }
    if at.contains(&(step + 1)) { v.push((step + 1, true)); }
    v
}

#[cfg(test)]
mod state_files_tests {
    use super::state_files;
    #[test]
    fn adjacent_kept_steps_write_both_files() {
        let at = [150330, 150331];
        assert_eq!(state_files(150329, &at), vec![(150330, true)]);
        assert_eq!(state_files(150330, &at), vec![(150330, false), (150331, true)]);
        assert_eq!(state_files(150331, &at), vec![(150331, false)]);
        assert_eq!(state_files(150332, &at), vec![]);
    }
    #[test]
    fn single_and_zero() {
        assert_eq!(state_files(29, &[30]), vec![(30, true)]);
        assert_eq!(state_files(30, &[30]), vec![(30, false)]);
        // step 0 has no n-1 record: s0 is never appended to
        assert_eq!(state_files(0, &[0, 1]), vec![(1, true)]);
    }
}
