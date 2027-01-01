//! The equality harness of the 0.4.0 performance rewrites (release/0.4.0-PERF-MECHANISM.md, advisor conditions):
//! capture (FNCAP=<hex addr>:<n>[:<every k>], into case_dir(): FNCAP_DIR or the user cache folder; game memory, never part of the repository)
//! saves a generated function's entry state (Mem, SP, CALLS, the host thread-locals dump_at uses) and the original's
//! host-call record (RecOut: every OutsideB call with its arguments, return value and game-memory writes); `check` runs
//! the original and the replacement on that state against the record (ReplayOut: a different call fails hard) and
//! compares the return value, every Mem byte except the dead stack below the exit SP, SP, CALLS and the host
//! thread-locals. Run the eq tests with --features gen-only, so the callees on both sides are the originals.
//! Drafted by the local model (spec_harness.md, spec_harness2.md); review: the FNCAP Result, MEM_HOOKS restored after
//! check, the region load.
use std::cell::{Cell, RefCell};
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::OnceLock;

use crate::mem::{Mem, MEM_HOOKS, PART_CTX, PART_ENDS, PART_KINDS, PART_STARTS};
use crate::gen::{CALLS, Frame};
use crate::phase_b::OutsideB;
use crate::Sim;
use crate::anim::SCRATCH;
use super::proxy::{RecOut, ReplayOut, METHODS};

thread_local! {
    pub static WRITE_LOG: RefCell<Option<Vec<(u32, u8)>>> = const { RefCell::new(None) };
    /// set while PERFCHECK runs a replacement against the original's record (its own entry then skips the check)
    static IN_CHECK: Cell<bool> = const { Cell::new(false) };
}

#[derive(Clone, Debug, PartialEq)]
pub struct HostCall {
    pub method: u16,
    pub args: Vec<u32>,
    pub ret: u64,
    pub writes: Vec<(u32, u8)>,
}

pub fn rec_begin() -> bool {
    WRITE_LOG.with(|log| {
        if log.borrow().is_none() {
            *log.borrow_mut() = Some(Vec::new());
            true
        } else {
            false
        }
    })
}

pub fn rec_end(outer: bool) -> Vec<(u32, u8)> {
    if outer {
        WRITE_LOG.with(|log| log.borrow_mut().take().unwrap_or_default())
    } else {
        Vec::new()
    }
}

pub fn log_write(addr: u32, size: u32, val: i64) {
    WRITE_LOG.with(|log| {
        if let Some(log) = log.borrow_mut().as_mut() {
            for i in 0..size {
                log.push((addr + i, (val >> (8 * i)) as u8));
            }
        }
    });
}

impl ReplayOut {
    pub fn new(log: Vec<HostCall>) -> Self {
        Self { log, pos: 0, readable: false }
    }

    /// for a replacement that keeps to the rules of `QUESTIONS` and `MARKS` and not to every single call
    fn readable(log: Vec<HostCall>) -> Self {
        Self { log, pos: 0, readable: true }
    }

    /// `asked`: what the replacement asks for now, None at the end
    fn pass_over(&mut self, asked: Option<&str>) {
        let free = |c: &HostCall| {
            let name = METHODS[c.method as usize];
            QUESTIONS.contains(&name) || LIBRARY.contains(&name) && asked != Some(name) || MARKS.contains(&name) || name == "indirect" && c.args.first().is_some_and(|p| TAKEN_IN.contains(p))
        };
        while self.readable && self.log.get(self.pos).is_some_and(free) { self.pos += 1; }
    }

    pub fn next(&mut self, mem: &mut Mem, method: u16, args: &[u32]) -> u64 {
        if self.readable {
            let name = METHODS[method as usize];
            if name == "corners_made" { return 0; }
            if QUESTIONS.contains(&name) {
                let asked = self.log.iter().find(|c| c.method == method && c.args == args);
                return asked.map_or_else(|| not_in_record(name, args), |c| { assert!(c.writes.is_empty(), "{name} has an effect"); c.ret });
            }
            self.pass_over(Some(name));
        }
        if self.pos >= self.log.len() {
            panic!(
                "Method {} at pos {} not found in log (len {})",
                METHODS[method as usize],
                self.pos,
                self.log.len()
            );
        }
        let record = &self.log[self.pos];
        if record.method != method || record.args != *args {
            panic!(
                "Expected method {} with args {:?} at pos {}, got method {} with args {:?}",
                METHODS[method as usize],
                args,
                self.pos,
                METHODS[record.method as usize],
                record.args
            );
        }
        for &(addr, val) in &record.writes {
            mem.set_u8(addr, val);
        }
        self.pos += 1;
        record.ret
    }

    pub fn done(&mut self) -> bool {
        self.pass_over(None);
        self.pos == self.log.len()
    }
}

#[derive(Clone)]
pub struct State {
    pub mem: Mem,
    pub sp: u32,
    pub calls: Vec<u32>,
    pub part_kinds: Vec<u8>,
    pub part_starts: Vec<(u32, u32)>,
    pub part_ends: Vec<u32>,
    pub part_ctx: (u32, u32),
}

impl State {
    pub fn sp() -> u32 {
        let f = Frame::new(0);
        let v = f.0;
        drop(f);
        v
    }

    pub fn set_sp(v: u32) {
        std::mem::forget(Frame::new(State::sp().wrapping_sub(v)));
    }

    pub fn grab(mem: &Mem) -> State {
        // Shares the pages with the game's memory until one of the two writes.
        let mut mem_clone = mem.clone();
        mem_clone.set_tracked(false);
        let sp = State::sp();
        let calls = CALLS.with(|c| c.borrow().clone());
        let part_kinds = PART_KINDS.with(|c| c.borrow().clone());
        let part_starts = PART_STARTS.with(|c| c.borrow().clone());
        let part_ends = PART_ENDS.with(|c| c.borrow().clone());
        let part_ctx = PART_CTX.with(|c| c.get());
        State {
            mem: mem_clone,
            sp,
            calls,
            part_kinds,
            part_starts,
            part_ends,
            part_ctx,
        }
    }

    pub fn put(s: &State) -> Mem {
        State::set_sp(s.sp);
        CALLS.with(|c| *c.borrow_mut() = s.calls.clone());
        PART_KINDS.with(|c| *c.borrow_mut() = s.part_kinds.clone());
        PART_STARTS.with(|c| *c.borrow_mut() = s.part_starts.clone());
        PART_ENDS.with(|c| *c.borrow_mut() = s.part_ends.clone());
        PART_CTX.with(|c| c.set(s.part_ctx));
        s.mem.clone()
    }
}

pub struct Case {
    pub addr: u32,
    pub args: Vec<u32>,
    pub before: State,
    pub log: Vec<HostCall>,
    pub ret: u64,
}

impl Case {
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let file = File::create(path)?;
        let mut writer = BufWriter::new(file);
        writer.write_all(b"RNPC1")?;
        writer.write_all(&(self.addr as u32).to_le_bytes())?;
        writer.write_all(&(self.args.len() as u32).to_le_bytes())?;
        for &arg in &self.args {
            writer.write_all(&arg.to_le_bytes())?;
        }
        writer.write_all(&(self.log.len() as u32).to_le_bytes())?;
        for call in &self.log {
            writer.write_all(&(call.method as u16).to_le_bytes())?;
            writer.write_all(&(call.args.len() as u32).to_le_bytes())?;
            for &arg in &call.args {
                writer.write_all(&arg.to_le_bytes())?;
            }
            writer.write_all(&call.ret.to_le_bytes())?;
            writer.write_all(&(call.writes.len() as u32).to_le_bytes())?;
            for &(addr, val) in &call.writes {
                writer.write_all(&addr.to_le_bytes())?;
                writer.write_all(&[val])?;
            }
        }
        writer.write_all(&self.ret.to_le_bytes())?;
        // Write State fields
        writer.write_all(&self.before.sp.to_le_bytes())?;
        writer.write_all(&(self.before.calls.len() as u32).to_le_bytes())?;
        for &call in &self.before.calls {
            writer.write_all(&call.to_le_bytes())?;
        }
        writer.write_all(&(self.before.part_kinds.len() as u32).to_le_bytes())?;
        for &kind in &self.before.part_kinds {
            writer.write_all(&[kind])?;
        }
        writer.write_all(&(self.before.part_starts.len() as u32).to_le_bytes())?;
        for &(start, end) in &self.before.part_starts {
            writer.write_all(&start.to_le_bytes())?;
            writer.write_all(&end.to_le_bytes())?;
        }
        writer.write_all(&(self.before.part_ends.len() as u32).to_le_bytes())?;
        for &end in &self.before.part_ends {
            writer.write_all(&end.to_le_bytes())?;
        }
        writer.write_all(&self.before.part_ctx.0.to_le_bytes())?;
        writer.write_all(&self.before.part_ctx.1.to_le_bytes())?;
        // Write Mem regions
        let regions = self.before.mem.regions();
        writer.write_all(&(regions.len() as u32).to_le_bytes())?;
        for &(base, ref pages) in regions {
            writer.write_all(&base.to_le_bytes())?;
            let data = pages.to_vec();
            writer.write_all(&(data.len() as u32).to_le_bytes())?;
            writer.write_all(&data)?;
        }
        Ok(())
    }

    pub fn load(path: &Path) -> std::io::Result<Case> {
        let file = File::open(path)?;
        let mut reader = BufReader::new(file);
        let mut magic = [0u8; 5];
        reader.read_exact(&mut magic)?;
        if &magic != b"RNPC1" {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "Invalid magic",
            ));
        }
        let mut addr_bytes = [0u8; 4];
        reader.read_exact(&mut addr_bytes)?;
        let addr = u32::from_le_bytes(addr_bytes);
        let mut args_len_bytes = [0u8; 4];
        reader.read_exact(&mut args_len_bytes)?;
        let args_len = u32::from_le_bytes(args_len_bytes) as usize;
        let mut args = Vec::with_capacity(args_len);
        for _ in 0..args_len {
            let mut arg_bytes = [0u8; 4];
            reader.read_exact(&mut arg_bytes)?;
            args.push(u32::from_le_bytes(arg_bytes));
        }
        let mut log_len_bytes = [0u8; 4];
        reader.read_exact(&mut log_len_bytes)?;
        let log_len = u32::from_le_bytes(log_len_bytes) as usize;
        let mut log = Vec::with_capacity(log_len);
        for _ in 0..log_len {
            let mut method_bytes = [0u8; 2];
            reader.read_exact(&mut method_bytes)?;
            let method = u16::from_le_bytes(method_bytes);
            let mut args_len_bytes = [0u8; 4];
            reader.read_exact(&mut args_len_bytes)?;
            let args_len = u32::from_le_bytes(args_len_bytes) as usize;
            let mut args = Vec::with_capacity(args_len);
            for _ in 0..args_len {
                let mut arg_bytes = [0u8; 4];
                reader.read_exact(&mut arg_bytes)?;
                args.push(u32::from_le_bytes(arg_bytes));
            }
            let mut ret_bytes = [0u8; 8];
            reader.read_exact(&mut ret_bytes)?;
            let ret = u64::from_le_bytes(ret_bytes);
            let mut writes_len_bytes = [0u8; 4];
            reader.read_exact(&mut writes_len_bytes)?;
            let writes_len = u32::from_le_bytes(writes_len_bytes) as usize;
            let mut writes = Vec::with_capacity(writes_len);
            for _ in 0..writes_len {
                let mut addr_bytes = [0u8; 4];
                reader.read_exact(&mut addr_bytes)?;
                let mut val_bytes = [0u8; 1];
                reader.read_exact(&mut val_bytes)?;
                writes.push((u32::from_le_bytes(addr_bytes), val_bytes[0]));
            }
            log.push(HostCall {
                method,
                args,
                ret,
                writes,
            });
        }
        let mut ret_bytes = [0u8; 8];
        reader.read_exact(&mut ret_bytes)?;
        let ret = u64::from_le_bytes(ret_bytes);
        // Read State fields
        let mut sp_bytes = [0u8; 4];
        reader.read_exact(&mut sp_bytes)?;
        let sp = u32::from_le_bytes(sp_bytes);
        let mut calls_len_bytes = [0u8; 4];
        reader.read_exact(&mut calls_len_bytes)?;
        let calls_len = u32::from_le_bytes(calls_len_bytes) as usize;
        let mut calls = Vec::with_capacity(calls_len);
        for _ in 0..calls_len {
            let mut call_bytes = [0u8; 4];
            reader.read_exact(&mut call_bytes)?;
            calls.push(u32::from_le_bytes(call_bytes));
        }
        let mut part_kinds_len_bytes = [0u8; 4];
        reader.read_exact(&mut part_kinds_len_bytes)?;
        let part_kinds_len = u32::from_le_bytes(part_kinds_len_bytes) as usize;
        let mut part_kinds = Vec::with_capacity(part_kinds_len);
        for _ in 0..part_kinds_len {
            let mut kind_bytes = [0u8; 1];
            reader.read_exact(&mut kind_bytes)?;
            part_kinds.push(kind_bytes[0]);
        }
        let mut part_starts_len_bytes = [0u8; 4];
        reader.read_exact(&mut part_starts_len_bytes)?;
        let part_starts_len = u32::from_le_bytes(part_starts_len_bytes) as usize;
        let mut part_starts = Vec::with_capacity(part_starts_len);
        for _ in 0..part_starts_len {
            let mut start_bytes = [0u8; 4];
            reader.read_exact(&mut start_bytes)?;
            let mut end_bytes = [0u8; 4];
            reader.read_exact(&mut end_bytes)?;
            part_starts.push((u32::from_le_bytes(start_bytes), u32::from_le_bytes(end_bytes)));
        }
        let mut part_ends_len_bytes = [0u8; 4];
        reader.read_exact(&mut part_ends_len_bytes)?;
        let part_ends_len = u32::from_le_bytes(part_ends_len_bytes) as usize;
        let mut part_ends = Vec::with_capacity(part_ends_len);
        for _ in 0..part_ends_len {
            let mut end_bytes = [0u8; 4];
            reader.read_exact(&mut end_bytes)?;
            part_ends.push(u32::from_le_bytes(end_bytes));
        }
        let mut part_ctx_0_bytes = [0u8; 4];
        reader.read_exact(&mut part_ctx_0_bytes)?;
        let part_ctx_0 = u32::from_le_bytes(part_ctx_0_bytes);
        let mut part_ctx_1_bytes = [0u8; 4];
        reader.read_exact(&mut part_ctx_1_bytes)?;
        let part_ctx_1 = u32::from_le_bytes(part_ctx_1_bytes);
        let part_ctx = (part_ctx_0, part_ctx_1);
        // Read Mem regions
        let mut regions_len_bytes = [0u8; 4];
        reader.read_exact(&mut regions_len_bytes)?;
        let regions_len = u32::from_le_bytes(regions_len_bytes) as usize;
        let mut regions = Vec::with_capacity(regions_len);
        for _ in 0..regions_len {
            let mut base_bytes = [0u8; 4];
            reader.read_exact(&mut base_bytes)?;
            let base = u32::from_le_bytes(base_bytes);
            let mut len_bytes = [0u8; 4];
            reader.read_exact(&mut len_bytes)?;
            let len = u32::from_le_bytes(len_bytes) as usize;
            let mut data = vec![0u8; len];
            reader.read_exact(&mut data)?;
            regions.push((base, data));
        }
        let mut mem = Mem::default();
        for (base, data) in regions { mem.add(base, data); }
        let before = State {
            mem,
            sp,
            calls,
            part_kinds,
            part_starts,
            part_ends,
            part_ctx,
        };
        Ok(Case {
            addr,
            args,
            before,
            log,
            ret,
        })
    }
}

static FNCAP: OnceLock<Option<(u32, u32, u32)>> = OnceLock::new();
static CALLS_SEEN: AtomicU32 = AtomicU32::new(0);
static TAKEN: AtomicU32 = AtomicU32::new(0);

/// the folder of `addr`'s captured cases: <FNCAP_DIR>/<addr as 8 hex>, else <$XDG_CACHE_HOME or ~/.cache>/renowhere/
/// perfcases/<addr> (game memory: the cases stay on the machine that captured them)
pub fn case_dir(addr: u32) -> PathBuf {
    let base = std::env::var_os("FNCAP_DIR").map(PathBuf::from).unwrap_or_else(|| {
        std::env::var_os("XDG_CACHE_HOME").filter(|v| !v.is_empty()).map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_else(|| ".".into())).join(".cache"))
            .join("renowhere").join("perfcases")
    });
    base.join(format!("{:08x}", addr))
}

pub fn capture_on(addr: u32) -> bool {
    let fn_cap = FNCAP.get_or_init(|| {
        let var = crate::env_var!("FNCAP").ok();
        if let Some(s) = var {
            let parts: Vec<&str> = s.split(':').collect();
            if parts.len() >= 2 {
                let addr = u32::from_str_radix(parts[0].strip_prefix("0x").unwrap_or(parts[0]), 16).ok()?;
                let n = parts[1].parse::<u32>().ok()?;
                let k = if parts.len() >= 3 {
                    parts[2].parse::<u32>().ok().unwrap_or(1)
                } else {
                    1
                };
                Some((addr, n, k))
            } else {
                None
            }
        } else {
            None
        }
    });

    if let Some((cap_addr, n, k)) = *fn_cap {
        if cap_addr == addr {
            let i = CALLS_SEEN.fetch_add(1, Ordering::Relaxed);
            if TAKEN.load(Ordering::Relaxed) < n && (i + 1) % k == 0 {
                TAKEN.fetch_add(1, Ordering::Relaxed);
                return true;
            }
        }
    }
    false
}

pub fn capture<R: Copy>(
    addr: u32,
    args: &[u32],
    mem: &mut Mem,
    out: &mut dyn OutsideB,
    raw: fn(R) -> u64,
    run: impl FnOnce(&mut Mem, &mut dyn OutsideB) -> R,
) -> R {
    let before = State::grab(mem);
    let mut rec = RecOut {
        inner: out,
        log: vec![],
    };
    let old_hooks = MEM_HOOKS.load(Ordering::Relaxed);
    MEM_HOOKS.store(true, Ordering::Relaxed);
    let r = run(mem, &mut rec);
    MEM_HOOKS.store(old_hooks, Ordering::Relaxed);
    let log = rec.log;
    let ret = raw(r);
    let case = Case {
        addr,
        args: args.to_vec(),
        before,
        log,
        ret,
    };

    let addr_dir = case_dir(addr).to_string_lossy().into_owned();
    let _ = std::fs::create_dir_all(&addr_dir);

    let index = TAKEN.load(Ordering::Relaxed).saturating_sub(1);
    let path = format!("{}/{:04}.case", addr_dir, index);

    let result = case.save(&PathBuf::from(&path));
    if let Err(e) = result {
        eprintln!("Failed to save case to {}: {}", path, e);
    }

    r
}

/// the first difference between the original's and the replacement's state after a call (the dead stack [low, exit
/// SP) excluded): the comparison of check_cases and of PERFCHECK
pub fn diff(a: &State, b: &State, low: u32) -> Option<String> {
    let min_sp = a.sp.min(b.sp);   // the exit SP (equal on both sides, compared below)
    let dead = |x: u32| x >= low && x < min_sp;
    // regions by base: one that exists on one side only (a demand page the original's frames mapped below the stack
    // region, which a replacement keeping its locals in Rust never touches) must hold only zeros outside the dead stack,
    // the value the other side reads there
    for (x, y, side) in [(a, b, "original's"), (b, a, "replacement's")] {
        for (base, p) in x.mem.regions() {
            if !y.mem.regions().iter().any(|(other_base, _)| other_base == base) {
                let data = p.to_vec();
                if let Some(j) = (0..data.len()).find(|&j| data[j] != 0 && !dead(*base + j as u32)) {
                    return Some(format!("region {:08x}+{:x} only in the {} memory: byte {:08x} = {:02x} outside the dead stack [{:08x}, {:08x})",
                        base, p.len(), side, *base + j as u32, data[j], low, min_sp));
                }
            }
        }
    }
    // every place that differs, as ranges; the first with its two values
    let mut first = None;
    let mut ranges: Vec<(u32, u32)> = vec![];
    for (i, (a_base, a_pages)) in a.mem.regions().iter().enumerate() {
        let Some((_, b_pages)) = b.mem.regions().iter().find(|(other_base, _)| other_base == a_base) else { continue };
        if a_pages.len() != b_pages.len() {
            return Some(format!("region {} ({:08x}) length mismatch: {:x} vs {:x}", i, a_base, a_pages.len(), b_pages.len()));
        }
        for k in 0..a_pages.header().1 {
            let (x, y) = (a_pages.page_bytes(k), b_pages.page_bytes(k));
            if std::ptr::eq(x, y) || x == y { continue; }
            for j in (0..x.len()).take_while(|j| k * x.len() + j < a_pages.len()) {
                let addr = *a_base + (k * x.len() + j) as u32;
                if !dead(addr) && x[j] != y[j] {
                    first.get_or_insert_with(|| format!("region {} byte {:08x} mismatch: a={:02x} vs b={:02x}", i, addr, x[j], y[j]));
                    match ranges.last_mut() {
                        Some((_, end)) if addr - *end <= 8 => *end = addr,
                        _ => ranges.push((addr, addr)),
                    }
                }
            }
        }
    }

    if let Some(first) = first {
        let list: String = ranges.iter().take(24).map(|(a, b)| format!(" {a:x}-{b:x}")).collect();
        let words = |m: &Mem, from: u32, to: u32| (from / 4..=to / 4).take(8).map(|w| format!("{:x}", m.u32(4 * w))).collect::<Vec<_>>().join(" ");
        let values: String = ranges.iter().take(8).map(|&(x, y)| format!("; {x:x}: {} / {}", words(&a.mem, x, y), words(&b.mem, x, y))).collect();
        return Some(format!("{first}; {} places:{list}{values}", ranges.len()));
    }

    // Compare SP
    if a.sp != b.sp {
        return Some(format!("SP mismatch: {:#x} vs {:#x}", a.sp, b.sp));
    }

    // Compare calls
    if a.calls != b.calls {
        return Some(format!("calls mismatch: {:?} vs {:?}", a.calls, b.calls));
    }

    // Compare part_kinds
    if a.part_kinds != b.part_kinds {
        return Some(format!("part_kinds mismatch: {:?} vs {:?}", a.part_kinds, b.part_kinds));
    }

    // Compare part_starts
    if a.part_starts != b.part_starts {
        return Some(format!("part_starts mismatch: {:?} vs {:?}", a.part_starts, b.part_starts));
    }

    // Compare part_ends
    if a.part_ends != b.part_ends {
        return Some(format!("part_ends mismatch: {:?} vs {:?}", a.part_ends, b.part_ends));
    }

    // part_ctx is not compared: the hook of 0x411b10 sets it and nothing reads it.

    None
}

/// PERFCHECK=all|<hex addr>,...[:<every k>[:<at most n>]] (dev switch; a check copies the whole Mem several times, so pick them to taste):
/// every k-th call of each named replacement runs the original for real and the replacement against the original's record
/// (check_live), at most n times a function; not while a check runs. k = 0: thinner and thinner (1, 2, 3, 4, 6, 8, 11 ... call), so that a
/// few checks reach over a whole recording whether a function is called once a step or a thousand times
pub fn perfcheck_on(addr: u32) -> bool {
    static WHICH: OnceLock<Option<(Option<Vec<u32>>, u32, u32)>> = OnceLock::new();
    let which = WHICH.get_or_init(|| crate::env_var!("PERFCHECK").ok().and_then(|s| parse_check(&s)));
    let Some((list, k, n)) = which else { return false };
    if IN_CHECK.with(|c| c.get()) || generated_only() || list.as_ref().is_some_and(|l| !l.contains(&addr)) {
        return false;
    }
    TALLY.with(|t| {
        let mut t = t.borrow_mut();
        let t = t.entry(addr).or_default();
        t.seen += 1;
        let due = if *k == 0 { t.seen > t.last + t.last / 4 } else { t.seen % k == 0 };
        if due { t.last = t.seen; }
        due && t.done < *n
    })
}

/// None = nothing to check: a list without an address must not look like a check that found nothing
fn parse_check(s: &str) -> Option<(Option<Vec<u32>>, u32, u32)> {
    let mut parts = s.split(':');
    let names = parts.next()?.trim();
    let list = if names == "all" { None } else {
        let hex = |a: &str| u32::from_str_radix(a.trim().trim_start_matches("0x"), 16);
        Some(names.split(',').map(hex).collect::<Result<Vec<_>, _>>().unwrap_or_else(|_| panic!("PERFCHECK: bad address in '{s}'")))
    };
    let mut number = |or: u32| parts.next().map_or(or, |v| v.trim().parse().unwrap_or_else(|_| panic!("PERFCHECK: bad number in '{s}'")));
    let k = number(1);
    Some((list, k, number(u32::MAX)))
}

#[derive(Default)]
struct Tally { seen: u32, last: u32, done: u32, bad: u32, left: std::collections::BTreeSet<(char, u32)> }

impl Tally {
    /// the work space passed over, as ranges
    fn left(&self) -> String {
        let mut ranges: Vec<(char, u32, u32)> = vec![];
        for &(which, x) in &self.left {
            match ranges.last_mut() {
                Some((w, _, end)) if *w == which && *end + 1 == x => *end = x,
                _ => ranges.push((which, x, x)),
            }
        }
        ranges.iter().map(|(w, a, b)| format!(" {w}+{a:x}-{b:x}")).collect()
    }
}

thread_local! {
    static TALLY: RefCell<std::collections::BTreeMap<u32, Tally>> = const { RefCell::new(std::collections::BTreeMap::new()) };
    static GENERATED_ONLY: Cell<bool> = const { Cell::new(false) };
}

/// the generated side of a comparison runs: every replacement below it hands over to its generated twin
pub fn generated_only() -> bool {
    GENERATED_ONLY.with(|g| g.get())
}

fn with_generated_only<R>(f: impl FnOnce() -> R) -> R {
    struct Back(bool);
    impl Drop for Back { fn drop(&mut self) { GENERATED_ONLY.with(|g| g.set(self.0)) } }
    let _back = Back(GENERATED_ONLY.with(|g| g.replace(true)));
    f()
}

/// The bytes the original wrote, with every value they had: sorted, each once.
#[derive(Default)]
struct Written(Vec<(u32, u8)>);

impl Written {
    fn new(mut all: Vec<(u32, u8)>) -> Written {
        all.sort_unstable();
        all.dedup();
        Written(all)
    }

    fn contains(&self, x: u32) -> bool {
        let i = self.0.partition_point(|w| w.0 < x);
        self.0.get(i).is_some_and(|w| w.0 == x)
    }

    fn had(&self, x: u32, value: u8) -> bool {
        self.0.binary_search(&(x, value)).is_ok()
    }

    fn places(&self) -> impl Iterator<Item = u32> + '_ {
        self.0.chunk_by(|a, b| a.0 == b.0).map(|c| c[0].0)
    }
}

/// The work space the game's functions hand to each other: the working memory at *0x4efac0, and what a caller gives as `work`.
/// The readable functions have variables of their own. So a byte there may differ if the original wrote it, and the replacement left it as
/// it was or wrote a value the original had there at some moment; any other value counts.
const WORKING_MEMORY: u32 = 0x4efac0;
const WORK_SIZE: u32 = 0x600;
/// A turn, a place, a product and a projected point the original's fixed-point helpers (0x408bd0 to 0x408f50) hand to each other. Every function that reads
/// them has set them itself.
const REGISTERS: u32 = 0x7c94a0;
const REGISTERS_SIZE: u32 = 0xdc;
/// Numbers of its own that only 0x433500 uses (0x4b3d74 among them is not its own, and it does not write there).
const CONTACT: u32 = 0x4b3d60;
const CONTACT_SIZE: u32 = 0x40;
/// Of the makers of faces: the node being filled (two), and the list of runs of one mesh. Of the drawing: the see-through faces it sorts, how many.
const FACE_MAKERS: [(u32, u32); 6] = [(0x621608, 4), (0x52fba0, 4), (0x52fcc0, 4), (0x604140, 0x1_d4c0), (0x5f8540, 0xbb80), (0x604130, 4)];

/// Questions to the host without an effect: a readable function may ask them once where the original asks three times, and may ask when the
/// answer is not needed after all.
const QUESTIONS: [&str; 26] = ["voice_off", "voice_idle", "sfx_init", "pad_post", "act_limit", "act_last", "part_pool", "draw_dist", "fog_post", "end_build", "text_fix", "screen_x", "menu_cond", "menu_act", "cond_gate", "prim_variant", "cull_guard", "hud_view", "bar_width", "cam_turn", "cam_step", "quad_cull", "quad_split", "room_depth", "room_mask", "pc_grade"];
/// Functions of the C library that only work on the game's memory: a readable function does that by itself. What it leaves there is compared.
const LIBRARY: [&str; 4] = ["str_rchr", "str_cmp", "mem_move", "itoa"];
/// The two ways to tell the renderer whose corners were made: the hook around the generated writer (its writes to the game's memory are
/// compared with those of the replacement as any other), and the call of the readable makers. What they tell is compared with the list
/// of drawn pieces, not here.
const MARKS: [&str; 2] = ["part_slot", "corners_made"];
/// Backend slots whose functions the readable code has taken in: in the record each is one call to the host with all it wrote. The
/// replacement writes the same itself, or the comparison of the memory finds it.
const TAKEN_IN: [u32; 5] = [0x4b1a74, 0x4b1a78, 0x4b1a9c, 0x4b1aa4, 0x7c624c];
/// The answer to a question the original did not ask: it must not count for anything.
const NOT_ASKED: u64 = 0x5a5a_5a5a;

/// The answer to a question that is not in the record. The scripts' questions go to the port's own menus and get their usual answer. The two that are asked inside `TAKEN_IN` have Original's answer; so a check of a
/// function that draws is only good with Original's settings.
fn not_in_record(name: &str, args: &[u32]) -> u64 {
    match name {
        "prim_variant" => args[0] as u64,
        "cull_guard" => args[1] as u64,
        "cond_gate" => args[2] as u64,
        "menu_cond" | "menu_act" => 0,
        _ => NOT_ASKED,
    }
}

/// The spaces of `args` and the fixed ones: a letter for the report, where and how large.
fn work_spaces(before: &State, args: &[(&str, u32)]) -> Vec<(char, u32, u32)> {
    let mut starts: Vec<(char, u32, u32)> = args.iter().filter(|(name, at)| *name == "work" && *at != 0).map(|&(_, at)| ('w', at, WORK_SIZE)).collect();
    starts.push(('r', REGISTERS, REGISTERS_SIZE));
    starts.push(('c', CONTACT, CONTACT_SIZE));
    starts.extend(FACE_MAKERS.map(|(at, size)| ('f', at, size)));
    if before.mem.regions().iter().any(|(base, p)| (*base..*base + p.len() as u32).contains(&WORKING_MEMORY)) {
        starts.push(('m', before.mem.u32(WORKING_MEMORY), WORK_SIZE));
    }
    starts.retain(|(_, at, _)| *at != 0);
    starts
}

/// The store of the things.
struct Things { first: u32, count: u32 }

impl Things {
    const SIZE: u32 = 500;

    fn of(m: &Mem) -> Option<Things> {
        const FIRST: u32 = 0x4b24a0;
        const COUNT: u32 = 0x4b28c0;
        let there = |a: u32| m.regions().iter().any(|(base, p)| a.wrapping_sub(*base) < p.len() as u32);
        let things = (there(FIRST) && there(COUNT)).then(|| Things { first: m.u32(FIRST), count: m.i16(COUNT).max(0) as u32 })?;
        (things.first != 0 && things.count != 0).then_some(things)
    }

    /// The place of the number at +0x24 if `x` is one of its bytes.
    fn rest_at(&self, x: u32) -> Option<u32> {
        let at = x.wrapping_sub(self.first);
        (at < self.count * Things::SIZE && matches!(at % Things::SIZE, 0x24 | 0x25)).then(|| x - (at % Things::SIZE - 0x24))
    }
}

fn planting() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::env_var!("PERFPLANT").is_ok())
}

/// What was passed over is noted (which space, offset) and printed with the result. The places the other arguments point to are answers,
/// not work space: they always count.
fn work_left_alone(addr: u32, before: &State, a: &mut State, b: &State, args: &[(&str, u32)], written: &Written) {
    const ANSWER: u32 = 0x20;
    let starts = work_spaces(before, args);
    let mut left = vec![];
    // The one named difference: how long a thing rests that 0x447d40 judged by its picture alone. The original counts from a leftover there,
    // `awake.rs` from 0, which gives 8. Any other value of ours counts.
    if let Some(things) = Things::of(&before.mem) {
        for x in written.places() {
            if let Some(rest) = things.rest_at(x) {
                if a.mem.u8(x) != b.mem.u8(x) && b.mem.i16(rest) == 8 {
                    a.mem.set_u8(x, b.mem.u8(x));
                    left.push(('n', 0x24 + x - rest));
                }
            }
        }
    }
    for x in written.places() {
        let Some(&(which, start, _)) = starts.iter().find(|(_, w, size)| *w != 0 && x.wrapping_sub(*w) < *size) else { continue };
        let answer = args.iter().any(|(name, at)| !["work", "list"].contains(name) && x.wrapping_sub(*at) < ANSWER);
        // a page nobody has written to is not there yet and reads as zero
        let byte = |m: &Mem| if m.regions().iter().any(|(base, p)| x.wrapping_sub(*base) < p.len() as u32) { m.u8(x) } else { 0 };
        if !answer && byte(&a.mem) != byte(&b.mem) && (byte(&b.mem) == byte(&before.mem) || written.had(x, byte(&b.mem))) {
            a.mem.set_u8(x, byte(&b.mem));
            left.push((which, x - start));
        }
    }
    TALLY.with(|t| t.borrow_mut().entry(addr).or_default().left.extend(left));
}

/// For tests: one comparison at a time in the whole program. `check_live` switches the memory hooks for every thread, so two at once
/// take each other's (a lock for each file of tests was not enough, 2026-12-30).
/// Taking it twice in one test would wait for ever, so that is an error at once.
pub struct Alone(#[allow(dead_code)] std::sync::MutexGuard<'static, ()>);
static ALONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
thread_local! { static HAS_IT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
pub fn alone() -> Alone {
    assert!(!HAS_IT.get(), "this test already holds the lock for comparisons");
    let lock = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    HAS_IT.set(true);
    Alone(lock)
}
impl Drop for Alone {
    fn drop(&mut self) { HAS_IT.set(false); }
}

/// PERFCHECK's check of one call: the original runs on the real state through the recording proxy (the game goes on
/// with its result), the replacement on a copy of the entry state against that record; returns the original's result
/// and the first difference. Drafted by the local model (perfcheck_spec.md), reviewed.
pub fn check_live<R: Copy>(
    addr: u32,
    args: &[(&str, u32)],
    mem: &mut Mem,
    out: &mut dyn OutsideB,
    raw: fn(R) -> u64,
    orig: impl Fn(&mut Mem, &mut dyn OutsideB) -> R,
    new: impl FnOnce(&mut Mem, &mut dyn OutsideB) -> R,
) -> (R, Option<String>) {
    let _ = addr;
    let before = State::grab(mem);
    let old_hooks = MEM_HOOKS.load(Ordering::Relaxed);
    MEM_HOOKS.store(true, Ordering::Relaxed);
    // the original for real, under the recording proxy (no write log of our own: it would hide the host calls' writes
    // from the record)
    let mut rec = RecOut { inner: out, log: vec![] };
    let ra = with_generated_only(|| orig(mem, &mut rec));
    let log = rec.log;
    // The renderer empties its lists of parts when a picture begins or is shown. A copy that only reads the record cannot do that.
    let host_empties_lists = log.iter().any(|c| ["begin_build", "end_build", "present", "redraw"].contains(&METHODS[c.method as usize]));
    let mut a_after = State::grab(mem);
    IN_CHECK.with(|c| c.set(true));
    // the side runs below work on copies of the memory: the taint tracking (keyed by address) sits them out
    let suspended = crate::taint::suspend();
    // the dead stack's bottom: the original once more on a copy against its record, its writes logged (as check_cases)
    let mut mem_o = State::put(&before);
    let mut rep_o = ReplayOut::new(log.clone());
    let outer = rec_begin();
    let ro = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| with_generated_only(|| orig(&mut mem_o, &mut rep_o))));
    let written = Written::new(rec_end(outer));
    let mut low = before.sp;
    while low > 0 && written.contains(low - 1) { low -= 1; }
    // the replacement on a copy against the record
    let mut mem_b = State::put(&before);
    let mut rep = ReplayOut::readable(log);
    let rb = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| new(&mut mem_b, &mut rep)));
    IN_CHECK.with(|c| c.set(false));
    drop(suspended);
    MEM_HOOKS.store(old_hooks, Ordering::Relaxed);
    let mut b_after = if rb.is_ok() { Some(State::grab(&mem_b)) } else { None };
    // PERFPLANT=1: an error in one byte (or in the answer, for a function that writes nothing): every function has to be found different
    let mut wrong = 0;
    if let (true, Some(b)) = (host_empties_lists, &mut b_after) {
        (b.part_kinds, b.part_starts, b.part_ends) = (a_after.part_kinds.clone(), a_after.part_starts.clone(), a_after.part_ends.clone());
    }
    if let (true, Some(b)) = (planting(), &mut b_after) {
        let starts = work_spaces(&before, args);
        let free = |x: u32| x >= low && x < before.sp || starts.iter().any(|(_, w, size)| x.wrapping_sub(*w) < *size);
        let places: Vec<u32> = written.places().filter(|&x| !free(x)).collect();
        match places.get(places.len() / 2) {
            Some(&x) => { let v = b.mem.u8(x); b.mem.set_u8(x, !v) }
            None => wrong = 1,
        }
    }
    let _ = State::put(&a_after);   // the host state of the original's real run (the real mem already holds its result)
    let diff_result = match rb {
        _ if ro.is_err() => Some("the original does not replay against its own record (harness)".to_string()),
        Err(_) => Some("replacement panicked (a host call differs from the original's)".to_string()),
        Ok(_) if !rep.done() => {
            let left: Vec<String> = rep.log[rep.pos..].iter().take(6).map(|c| format!("{}{:x?}", METHODS[c.method as usize], c.args)).collect();
            Some(format!("replacement made fewer host calls: from {} of {}: {}", rep.pos, rep.log.len(), left.join(" ")))
        }
        Ok(rb) if raw(ra) != raw(rb) ^ wrong => Some(format!("return {:#x} vs {:#x}", raw(ra), raw(rb) ^ wrong)),
        Ok(_) => {
            work_left_alone(addr, &before, &mut a_after, b_after.as_ref().unwrap(), args, &written);
            diff(&a_after, b_after.as_ref().unwrap(), low)
        }
    };
    (ra, diff_result)
}

pub fn perfcheck<R: Copy>(
    addr: u32,
    args: &[(&str, u32)],
    mem: &mut Mem,
    out: &mut dyn OutsideB,
    raw: fn(R) -> u64,
    orig: impl Fn(&mut Mem, &mut dyn OutsideB) -> R,
    new: impl FnOnce(&mut Mem, &mut dyn OutsideB) -> R,
) -> R {
    let (r, d) = check_live(addr, args, mem, out, raw, orig, new);
    TALLY.with(|t| {
        let mut t = t.borrow_mut();
        let t = t.entry(addr).or_default();
        t.done += 1;
        if let Some(diff) = d {
            t.bad += 1;
            if t.bad <= 3 { eprintln!("[perfcheck] {:#x} check {} (call {}): {}", addr, t.done, t.seen, diff); }
        }
        // the last line of a function is its result
        { eprintln!("[perfcheck] {:#x} {} checks, {} with a difference; work space not compared:{}", addr, t.done, t.bad, t.left()); }
    });
    r
}

/// the eq test of a replacement: check_cases under --features gen-only (both sides' callees are the originals)
pub fn check<R: Copy>(
    addr: u32,
    raw: fn(R) -> u64,
    orig: impl Fn(&mut Mem, &Sim, &mut dyn OutsideB, &[u32]) -> R,
    new: impl Fn(&mut Mem, &Sim, &mut dyn OutsideB, &[u32]) -> R,
) -> usize {
    if !cfg!(feature = "gen-only") {
        println!("eq: run with --features gen-only (callees must be the originals)");
        return 0;
    }
    check_cases(addr, raw, orig, new)
}

/// every captured case of `addr`: original and replacement against the record, compared (see the module notes)
pub fn check_cases<R: Copy>(
    addr: u32,
    raw: fn(R) -> u64,
    orig: impl Fn(&mut Mem, &Sim, &mut dyn OutsideB, &[u32]) -> R,
    new: impl Fn(&mut Mem, &Sim, &mut dyn OutsideB, &[u32]) -> R,
) -> usize {

    let addr_dir = case_dir(addr).to_string_lossy().into_owned();

    let paths = std::fs::read_dir(&addr_dir)
        .map(|entries| {
            entries
                .filter_map(|entry| entry.ok().map(|e| e.path()))
                .filter(|path| path.extension().map_or(false, |ext| ext == "case"))
                .collect::<Vec<_>>()
        })
        .unwrap_or_else(|_| Vec::new());

    if paths.is_empty() {
        println!("Skipping test for addr {:08x}: no cases found", addr);
        return 0;
    }

    let mut sorted_paths = paths;
    sorted_paths.sort();

    let hooks = MEM_HOOKS.load(Ordering::Relaxed);
    let _suspended = crate::taint::suspend();   // every run here is on a copy (see check_live)
    let mut count = 0;
    for path in sorted_paths {
        MEM_HOOKS.store(true, Ordering::Relaxed);
        let case = Case::load(&path).unwrap();

        // Run original
        let mut mem_a = State::put(&case.before);
        let mut rep_a = ReplayOut::new(case.log.clone());
        let sim = Sim {};
        // the original's lowest stack byte: its frames are zeroed on entry (frame_enter), so the lowest write below the
        // entry SP is the bottom of its deepest frame; the dead stack is [that, exit SP), wherever it lies (a frame larger
        // than the scratch stack reaches below SCRATCH: 0x4124b0, 0x232d0 bytes; perf-4124b0 2026-12-03)
        let outer = rec_begin();
        let ra = orig(&mut mem_a, &sim, &mut rep_a, &case.args);
        // the contiguous run of written bytes directly below the entry SP: nested frames are contiguous and fully zeroed,
        // so its bottom is the original's lowest SP (other writes below the SP, e.g. game data, are not part of it)
        let written: std::collections::HashSet<u32> = rec_end(outer).iter().map(|(a, _)| *a).collect();
        let mut low = case.before.sp;
        while low > 0 && written.contains(&(low - 1)) { low -= 1; }
        assert!(rep_a.done());
        assert_eq!(raw(ra), case.ret);
        let a_after = State::grab(&mem_a);

        // Run new
        let mut mem_b = State::put(&case.before);
        let mut rep_b = ReplayOut::new(case.log.clone());
        let rb = new(&mut mem_b, &sim, &mut rep_b, &case.args);
        assert!(rep_b.done());
        assert_eq!(raw(rb), case.ret);
        let b_after = State::grab(&mem_b);

        assert_eq!(raw(ra), raw(rb));
        if let Some(d) = diff(&a_after, &b_after, low) { panic!("{}: {}", path.display(), d); }

        count += 1;
    }
    MEM_HOOKS.store(hooks, Ordering::Relaxed);
    count
}

// Tests drafted by the local model (spec_harness_test.md); review: bad_call kept the original call order, the round
// trip used a wrong API.
#[cfg(test)]
mod tests {
    use super::*;
    use std::env;
    use std::fs;
    use std::sync::Mutex;

    static TEST_MUTEX: Mutex<()> = Mutex::new(());

    #[test]
    fn the_lock_for_comparisons_is_not_taken_twice() {
        for _ in 0..2 {
            let held = alone();
            assert!(std::panic::catch_unwind(|| alone()).is_err());
            drop(held);
        }
        // given back also when the test that holds it fails
        assert!(std::panic::catch_unwind(|| { let _held = alone(); panic!("planted"); }).is_err());
        drop(alone());
    }

    fn host() -> crate::gatehost::Host {
        crate::gatehost::Host {
            pad: vec![],
            log: Default::default(),
            hs: std::rc::Rc::new(std::cell::RefCell::new(crate::gatehost::HostStep {
                step: 0,
                ticks: 77,
                music: Some((5, 1234)),
                load: None,
                voices: None,
            })),
        }
    }

    fn mem() -> Mem {
        let mut mem = Mem::default();
        mem.add(0x4b0000, vec![0; 0x10000]);
        mem.add(crate::anim::SCRATCH, vec![0; 0x10000]);
        mem
    }

    fn orig(
        mem: &mut Mem,
        _sim: &Sim,
        out: &mut dyn OutsideB,
        args: &[u32],
    ) -> u32 {
        let _g = crate::gen::Enter::new(0x123450);
        mem.set_u32(0x4b0100, args[0]);
        let t = out.ticks(mem);
        out.music_update(mem);
        mem.set_u32(0x4b0104, t + mem.u8(0x4b2277) as u32);
        let f = crate::gen::Frame::new(0x10);
        crate::gen::frame_enter(mem, f.0, 0x10);   // as every generated function's frame
        mem.set_u32(f.0, 0xdead);
        drop(f);
        t + args[0]
    }

    fn same(
        mem: &mut Mem,
        _sim: &Sim,
        out: &mut dyn OutsideB,
        args: &[u32],
    ) -> u32 {
        let _g = crate::gen::Enter::new(0x123450);
        let t = out.ticks(mem);
        out.music_update(mem);
        mem.set_u32(0x4b0100, args[0]);
        mem.set_u32(0x4b0104, t + mem.u8(0x4b2277) as u32);
        t + args[0]
    }

    fn bad_mem(
        mem: &mut Mem,
        _sim: &Sim,
        out: &mut dyn OutsideB,
        args: &[u32],
    ) -> u32 {
        let _g = crate::gen::Enter::new(0x123450);
        mem.set_u32(0x4b0100, args[0]);
        let t = out.ticks(mem);
        out.music_update(mem);
        mem.set_u32(0x4b0104, t + mem.u8(0x4b2277) as u32 + 1);
        let f = crate::gen::Frame::new(0x10);
        crate::gen::frame_enter(mem, f.0, 0x10);   // as every generated function's frame
        mem.set_u32(f.0, 0xdead);
        drop(f);
        t + args[0]
    }

    fn bad_call(
        mem: &mut Mem,
        _sim: &Sim,
        out: &mut dyn OutsideB,
        args: &[u32],
    ) -> u32 {
        let _g = crate::gen::Enter::new(0x123450);
        mem.set_u32(0x4b0100, args[0]);
        out.music_update(mem);   // review: the draft kept the original order; the point is the other order
        let t = out.ticks(mem);
        mem.set_u32(0x4b0104, t + mem.u8(0x4b2277) as u32);
        t + args[0]
    }

    fn run_test<F>(name: &str, test_fn: F) -> std::io::Result<()>
    where
        F: FnOnce() -> std::io::Result<()>,
    {
        let _guard = TEST_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
        let dir = env::temp_dir().join(format!("perfcase-test-{}-{}", std::process::id(), name));
        env::set_var("FNCAP_DIR", &dir);
        let result = test_fn();
        if let Ok(_) = fs::remove_dir_all(&dir) {
            // ignore error
        }
        result
    }

    #[test]
    fn harness_accepts_an_equal_replacement() -> std::io::Result<()> {
        run_test("harness_accepts_an_equal_replacement", || {
            let mut mem = mem();
            let mut h = host();
            capture(
                0x123450,
                &[7],
                &mut mem,
                &mut h,
                |r: u32| r as u64,
                |m, o| orig(m, &Sim {}, o, &[7]),
            );
            let result = check_cases(0x123450, |r: u32| r as u64, orig, same);
            assert_eq!(result, 1);
            Ok(())
        })
    }

    #[test]
    fn harness_finds_a_memory_difference() -> std::io::Result<()> {
        run_test("harness_finds_a_memory_difference", || {
            let mut mem = mem();
            let mut h = host();
            capture(
                0x123450,
                &[7],
                &mut mem,
                &mut h,
                |r: u32| r as u64,
                |m, o| orig(m, &Sim {}, o, &[7]),
            );
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                check_cases(0x123450, |r: u32| r as u64, orig, bad_mem)
            }));
            assert!(result.is_err());
            Ok(())
        })
    }

    #[test]
    fn harness_finds_a_host_call_difference() -> std::io::Result<()> {
        run_test("harness_finds_a_host_call_difference", || {
            let mut mem = mem();
            let mut h = host();
            capture(
                0x123450,
                &[7],
                &mut mem,
                &mut h,
                |r: u32| r as u64,
                |m, o| orig(m, &Sim {}, o, &[7]),
            );
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                check_cases(0x123450, |r: u32| r as u64, orig, bad_call)
            }));
            assert!(result.is_err());
            Ok(())
        })
    }

    /// a replacement's entry through perf_entry! (no PERFORIG / FNCAP set for 0x123451: runs the new body)
    fn wrapped(mem: &mut Mem, sim: &Sim, out: &mut dyn OutsideB, args: &[u32]) -> u32 {
        crate::perf_entry!(0x123451, mem, out, [args[0]], |r: u32| r as u64, orig(mem, sim, out, args));
        same(mem, sim, out, args)
    }

    #[test]
    fn perf_entry_runs_the_replacement() {
        let _guard = TEST_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
        let (mut m, mut h) = (mem(), host());
        assert_eq!(wrapped(&mut m, &Sim {}, &mut h, &[7]), 84);
        assert_eq!(m.u32(0x4b0104), 77 + 5);
    }

    /// a frame larger than the scratch stack: its locals lie below SCRATCH (dead stack all the same)
    fn orig_big(mem: &mut Mem, sim: &Sim, out: &mut dyn OutsideB, args: &[u32]) -> u32 {
        let f = crate::gen::Frame::new(0x18000);
        crate::gen::frame_enter(mem, f.0, 0x18000);
        mem.set_u32(f.0, 0xbeef);
        drop(f);
        orig(mem, sim, out, args)
    }

    #[test]
    fn harness_exempts_a_frame_below_scratch() {
        run_test("harness_exempts_a_frame_below_scratch", || {
            let mut mem = mem();
            mem.add(crate::anim::SCRATCH - 0x10000, vec![0; 0x10000]);   // below the scratch stack (demand-zero in the game)
            let mut h = host();
            capture(0x123450, &[7], &mut mem, &mut h, |r: u32| r as u64, |m, o| orig_big(m, &Sim {}, o, &[7]));
            assert_eq!(check_cases(0x123450, |r: u32| r as u64, orig_big, same), 1);
            // a replacement that writes below the original's lowest stack byte is still a difference
            let low_writer = |m: &mut Mem, s: &Sim, o: &mut dyn OutsideB, a: &[u32]| { m.set_u8(crate::anim::SCRATCH - 0x10000, 1); same(m, s, o, a) };
            assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| check_cases(0x123450, |r: u32| r as u64, orig_big, low_writer))).is_err());
            Ok(())
        }).unwrap();
    }

    #[test]
    fn case_file_round_trip() -> std::io::Result<()> {
        run_test("case_file_round_trip", || {
            let mut mem = mem();
            let mut h = host();
            capture(
                0x123450,
                &[7],
                &mut mem,
                &mut h,
                |r: u32| r as u64,
                |m, o| orig(m, &Sim {}, o, &[7]),
            );
            let dir = env::temp_dir().join(format!("perfcase-test-{}-{}", std::process::id(), "case_file_round_trip"));
            let case = Case::load(&dir.join("00123450").join("0000.case")).unwrap();
            assert_eq!(case.addr, 0x123450);
            assert_eq!(case.args, vec![7]);
            let idx = |n: &str| super::super::proxy::METHODS.iter().position(|m| *m == n).unwrap() as u16;
            let methods: Vec<u16> = case.log.iter().map(|c| c.method).collect();
            assert_eq!(methods, vec![idx("ticks"), idx("music_update")]);
            let music_update_record = case.log.iter().find(|r| r.method == idx("music_update")).unwrap();
            assert!(music_update_record.writes.contains(&(0x4b2277, 5)));
            assert_eq!(case.ret, 84);
            Ok(())
        })
    }

    #[test]
    fn work_space_may_stay_but_a_wrong_byte_or_a_missing_answer_counts() {
        let _l = TEST_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
        let state = |bytes: &[(u32, u8)]| {
            let mut m = Mem::default();
            m.add(0x5000, vec![0; 0x100]);
            for &(a, v) in bytes { m.set_u8(a, v); }
            State::grab(&m)
        };
        let args = [("work", 0x5000), ("answer", 0x5080)];
        let written = Written::new(vec![(0x5010, 7), (0x5010, 6), (0x5080, 9)]);
        let before = state(&[]);
        let equal = |original: &[(u32, u8)], new: &[(u32, u8)]| {
            let (mut a, b) = (state(original), state(new));
            work_left_alone(1, &before, &mut a, &b, &args, &written);
            diff(&a, &b, u32::MAX).is_none()
        };
        assert!(!equal(&[(0x5010, 7), (0x5080, 9)], &[(0x5080, 8)]), "a wrong answer");
        assert!(equal(&[(0x5010, 7), (0x5080, 9)], &[(0x5080, 9)]));
        assert!(equal(&[(0x5010, 7), (0x5080, 9)], &[(0x5010, 6), (0x5080, 9)]), "a value from in between");
        assert!(!equal(&[(0x5010, 7), (0x5080, 9)], &[(0x5010, 8), (0x5080, 9)]), "a wrong byte in the work space");
        assert!(!equal(&[(0x5010, 7), (0x5080, 9)], &[]), "an answer that is missing");
    }

    #[test]
    fn a_readable_function_may_ask_once_but_must_do_everything() {
        let _l = TEST_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
        let number = |name: &str| METHODS.iter().position(|m| *m == name).unwrap() as u16;
        let call = |name: &str, ret: u64| HostCall { method: number(name), args: vec![], ret, writes: vec![] };
        let log = || vec![call("bar_width", 7), call("bar_width", 7), call("present", 0), call("part_slot", 0), call("render_reset", 0), call("bar_width", 7)];
        let mut m = Mem::default();
        let mut r = ReplayOut::readable(log());
        assert_eq!(r.next(&mut m, number("hud_view"), &[]), NOT_ASKED);
        assert_eq!(r.next(&mut m, number("bar_width"), &[]), 7);
        r.next(&mut m, number("present"), &[]);
        assert!(!r.done(), "render_reset is missing");
        r.next(&mut m, number("render_reset"), &[]);
        assert!(r.done());
        let mut m = Mem::default();
        let mut r = ReplayOut::readable(log());
        let wrong_order = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| r.next(&mut m, number("render_reset"), &[])));
        assert!(wrong_order.is_err());
    }

    #[test]
    fn a_check_names_its_functions() {
        assert_eq!(parse_check("all:7:3"), Some((None, 7, 3)));
        assert_eq!(parse_check("0x411350,4082f0"), Some((Some(vec![0x411350, 0x4082f0]), 1, u32::MAX)));
        assert!(std::panic::catch_unwind(|| parse_check("")).is_err(), "nothing to compare is no check");
    }

    #[test]
    fn check_live_accepts_an_equal_replacement() -> std::io::Result<()> {
        let _guard = TEST_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
        let mut m = mem();
        let mut h = host();
        let (r, d) = check_live(0x123452, &[], &mut m, &mut h, |r: u32| r as u64, |m, o| orig(m, &Sim {}, o, &[7]), |m, o| same(m, &Sim {}, o, &[7]));
        assert!(d.is_none(), "{:?}", d);
        assert_eq!(r, 84);
        assert_eq!(m.u32(0x4b0100), 7);
        Ok(())
    }

    #[test]
    fn check_live_finds_a_memory_difference() -> std::io::Result<()> {
        let _guard = TEST_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
        let mut m = mem();
        let mut h = host();
        let (_, d) = check_live(0x123452, &[], &mut m, &mut h, |r: u32| r as u64, |m, o| orig(m, &Sim {}, o, &[7]), |m, o| bad_mem(m, &Sim {}, o, &[7]));
        assert!(d.is_some());
        assert!(d.unwrap().contains("4b0104"));
        Ok(())
    }

    #[test]
    fn check_live_finds_a_host_call_difference() -> std::io::Result<()> {
        let _guard = TEST_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
        let mut m = mem();
        let mut h = host();
        let (r, d) = check_live(0x123452, &[], &mut m, &mut h, |r: u32| r as u64, |m, o| orig(m, &Sim {}, o, &[7]), |m, o| bad_call(m, &Sim {}, o, &[7]));
        assert!(d.is_some());
        assert!(d.unwrap().contains("panicked"));
        assert_eq!(r, 84);
        Ok(())
    }

    #[test]
    fn check_live_exempts_demand_pages_of_the_dead_stack() {
        let _guard = TEST_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
        crate::mem::DEMAND_ZERO.with(|d| d.set(true));
        // the original's frame reaches below SCRATCH, where nothing is mapped: frame_enter maps a demand page there
        let (mut m, mut h) = (mem(), host());
        let (r, d) = check_live(0x123453, &[], &mut m, &mut h, |r: u32| r as u64, |m, o| orig_big(m, &Sim {}, o, &[7]), |m, o| same(m, &Sim {}, o, &[7]));
        assert!(m.regions().len() > mem().regions().len(), "the original mapped a demand page");
        assert_eq!((r, d), (84, None));
        // a page mapped outside the dead stack is still a difference
        let (mut m, mut h) = (mem(), host());
        let mapper = |m: &mut Mem, s: &Sim, o: &mut dyn OutsideB, a: &[u32]| { m.set_u8(0x00900000, 1); same(m, s, o, a) };
        let (_, d) = check_live(0x123453, &[], &mut m, &mut h, |r: u32| r as u64, |m, o| orig_big(m, &Sim {}, o, &[7]), |m, o| mapper(m, &Sim {}, o, &[7]));
        crate::mem::DEMAND_ZERO.with(|d| d.set(false));
        assert!(d.as_deref().unwrap_or("").contains("00900000"), "{:?}", d);
    }
}
