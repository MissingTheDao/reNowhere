//! BBLIT-Remaster actor distance (fog.c M5-AR bb_ar_limit, ar_build_begin, dive_cond; parity rows 3, 22, 24): the object
//! pass 0x447d40 keeps a distance-activated actor (+0x3c & 2) on while approx|eye - pos| <= word[+0x3e] (R); here the
//! limit is q x R (actor_dist 400 = 4x) with BBLIT's guards: a new far actor only while the part pool keeps a reserve
//! (AR_RESERVE free after its estimated AR_EST parts), at most AR_NEW_MAX new ones per step (AR_NEW_BURST in the first
//! AR_BURST_TICKS steps after a level load), only over a drawn room; a held one is dropped after its room went undrawn
//! for AR_ROOM_LOST steps, and while fewer than AR_HARD parts are free one part-giving actor per step is dropped. The
//! sleep timer +0x24 = (dist - limit) >> 7 uses the same limit (HOST_ACT_LAST). The dive condition 0x34 is false for an
//! actor held beyond its R this step (the docks burrows: the paired burrow would spawn a second carrier).
//! Live play only (renderhost: between the pad post and the sound update of a main-loop step); the widescreen picture
//! copies repeat the step's decisions read-only. ACTDIST=<percent> (100..400, default 400; 100 = the original).
use sim::mem::Mem;
use std::collections::HashMap;

const AR_NEW_MAX: i32 = 3;
const AR_NEW_BURST: i32 = 64;
const AR_BURST_TICKS: i32 = 45;
const AR_EST: i32 = 32;
const AR_RESERVE: i32 = 200;
const AR_HARD: i32 = 160;
const AR_ROOM_LOST: u32 = 15;

#[derive(Default, Clone, Copy)]
struct Ent { tick: u32, lost: u32, far_tick: u32 }

#[derive(Default)]
struct St { pp_cap: i32, pp_inited: i32, tab: HashMap<u32, Ent>, q8: i64, free: i32, new: i32, drops: i32, burst: i32, tick: u32, loads_seen: u32, last: i32, live: bool }

thread_local! { static S: std::cell::RefCell<St> = std::cell::RefCell::new(St { tick: 2, q8: 256, ..Default::default() }); }
static LOADS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// the percent (100 = off)
pub fn percent() -> i64 {
    static P: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
    *P.get_or_init(|| sim::env_var!("ACTDIST").ok().and_then(|v| v.parse().ok()).filter(|&p| (100..=400).contains(&p)).unwrap_or(100))
}
pub fn on() -> bool { percent() > 100 }
/// a level was loaded (renderhost r_level_load)
pub fn level_loaded() { LOADS.fetch_add(1, std::sync::atomic::Ordering::Relaxed); }

/// free / capacity of the part pool (base [0x4b2240], capacity i16 [0x4b2244], stride 0xb8, free = byte +4 bit 0 set)
pub fn part_pool(m: &Mem) -> (i32, i32) {
    let base = m.u32(0x4b2240);
    let n = m.i16(0x4b2244) as i32;
    if base == 0 || n <= 0 || n > 8192 { return (0, 0); }
    let used = (0..n as u32).filter(|&i| m.u8(base + i * 0xb8 + 4) & 1 == 0).count() as i32;
    (n - used, n)
}

/// the actor's room is drawn in this build (the zone list 0x4b3460, step 0x14, count i16 [0x4b39dc] up to 24: the first
/// entry with the room's id decides, flag byte +2 bit 0 = not drawn); an actor without a room (-1) counts as drawn
fn room_drawn(m: &Mem, actor: u32) -> bool {
    let room = m.i16(actor + 0x26);
    if room < 0 { return true; }
    let n = (m.i16(0x4b39dc) as i32).min(24);
    for i in 0..n.max(0) as u32 { if m.i16(0x4b3460 + 0x14 * i) == room { return m.u8(0x4b3462 + 0x14 * i) & 1 == 0; } }
    false
}

/// once per main-loop step, before the object pass (BBLIT ar_build_begin): the multiplier, free parts, per-step counters
pub fn step_begin(m: &mut Mem) {
    pp_keep(m);
    S.with(|s| {
        let mut s = s.borrow_mut();
        s.q8 = if on() { percent() * 256 / 100 } else { 256 };
        let (free, _) = part_pool(m);
        s.free = free;
        s.new = 0; s.drops = 0;
        let loads = LOADS.load(std::sync::atomic::Ordering::Relaxed);
        if loads != s.loads_seen { s.loads_seen = loads; s.burst = AR_BURST_TICKS; } else if s.burst > 0 { s.burst -= 1; }
        if sim::env_var!("ACTLOG").is_ok() && s.tick % 30 == 0 {
            let held = s.tab.values().filter(|e| e.far_tick == s.tick).count();
            eprintln!("[actdist] tick {} free parts {} held far {} burst {}", s.tick, s.free, held, s.burst);
        }
        s.tick += 1;
        if s.tab.len() > 1536 { s.tab.clear(); }
        s.live = true;
    });
}
/// the step's object pass is over (later passes are picture copies)
pub fn step_end() { S.with(|s| s.borrow_mut().live = false); }

/// HOST_ACT_LIMIT: the activation limit for `actor` at distance `dist` (BBLIT bb_ar_limit)
pub fn limit(m: &Mem, dist: i32, actor: u32) -> i32 {
    let r = m.u16(actor + 0x3e) as i32;
    let out = S.with(|s| {
        let mut s = s.borrow_mut();
        if s.q8 <= 256 { return r; }
        let tick = s.tick;
        let lim = ((r as i64 * s.q8) >> 8) as i32;
        if !s.live {
            // a picture copy: this step's decision, read-only
            let held = s.tab.get(&actor).map_or(false, |e| e.far_tick == tick);
            return if held && dist <= lim { lim } else { r };
        }
        let mut e = s.tab.get(&actor).copied().unwrap_or_default();
        let was = e.tick + 1 >= tick;
        e.far_tick = 0;
        let res = 'd: {
            if dist <= r { e.tick = tick; break 'd r; }
            if dist > lim { break 'd r; }
            e.tick = tick;
            if was {
                if room_drawn(m, actor) { e.lost = 0; } else { e.lost += 1; if e.lost > AR_ROOM_LOST { e.tick = 0; e.lost = 0; break 'd r; } }
                if s.free < AR_HARD {
                    let gives = m.u8(actor + 0x3c) & 0x40 == 0 && m.u32(actor + 8) & 0x1000 != 0 && m.u32(actor + 0x78) != 0
                        && m.u32(actor + 0x70) == 0 && m.u32(actor + 0x15c) & 0x4000 == 0;
                    if !gives || s.drops >= 1 { e.far_tick = tick; break 'd lim; }
                    e.tick = 0;
                    s.drops += 1;
                    let (mut p, mut n) = (m.u32(actor + 0x78), 0);
                    while p != 0 && n < 64 { s.free += 1; p = m.u32(p); n += 1; }
                    break 'd r;
                }
                e.far_tick = tick;
                break 'd lim;
            }
            let est = if m.u32(actor + 0x78) != 0 { 0 } else { AR_EST };
            let poor = if est != 0 { s.free - est < AR_RESERVE } else { s.free < AR_HARD };
            let new_max = if s.burst > 0 { AR_NEW_BURST } else { AR_NEW_MAX };
            if s.new >= new_max || poor || !room_drawn(m, actor) { e.tick = 0; break 'd r; }
            s.new += 1;
            s.free -= est;
            e.far_tick = tick;
            lim
        };
        s.tab.insert(actor, e);
        res
    });
    S.with(|s| s.borrow_mut().last = out);
    out
}
/// HOST_ACT_LAST: the limit the last HOST_ACT_LIMIT answered (the sleep timer uses it, as the engine's edx)
pub fn last() -> i32 { S.with(|s| s.borrow().last) }

/// the dive condition 0x34 of `actor` is gated off: held beyond its stock R in this step (BBLIT dive_cond, dive_gate 1)
pub fn dive_gated(actor: u32) -> bool {
    S.with(|s| { let s = s.borrow(); s.q8 > 256 && s.tab.get(&actor).map_or(false, |e| e.far_tick == s.tick) })
}

// ---- the part pool (BBLIT fog.c on_part_pool / pp_keep, part_extra 1024): far actors need parts; the pool (carved by the
// loader next to other pools) is moved to an own buffer of PP_MAX parts with its capacity raised by PART_EXTRA; levels
// loaded from a menu only rewrite the capacity, pp_keep raises it again (new slots free as 0x448890 leaves them) ----
pub(crate) const PP_MAX: i32 = 8000;
const PART_EXTRA: i32 = 1024;
/// the pool buffer's address in the port's memory (a region of its own)
pub const PP_BASE: u32 = 0x5800_0000;

/// HOST_PART_POOL (before the loader clears the pool): the base and capacity are replaced
pub fn part_pool_extend(m: &mut Mem) {
    if !on() { return; }
    let cap = m.i16(0x4b2244) as i32;
    if cap <= 0 || cap >= PP_MAX { return; }
    if m.find(PP_BASE, 1).is_none() {
        if m.find(PP_BASE + (PP_MAX as u32) * 0xb8 - 1, 1).is_some() { return; }
        m.add(PP_BASE, vec![0u8; (PP_MAX as usize) * 0xb8]);
    }
    let ncap = (cap + PART_EXTRA).min(PP_MAX);
    m.set_u32(0x4b2240, PP_BASE);
    m.set_i16(0x4b2244, ncap as i16);
    S.with(|s| { let mut s = s.borrow_mut(); s.pp_cap = ncap; s.pp_inited = ncap; });   // 0x448890 prepares all ncap slots next
}

fn pp_keep(m: &mut Mem) {
    if m.u32(0x4b2240) != PP_BASE { return; }
    let cap = m.i16(0x4b2244) as i32;
    let (pc, mut pi) = S.with(|s| { let s = s.borrow(); (s.pp_cap, s.pp_inited) });
    if cap <= 0 || cap == pc { return; }
    let ncap = (cap + PART_EXTRA).min(PP_MAX);
    while pi < ncap {
        let a = PP_BASE + pi as u32 * 0xb8;
        for k in 0..0xb8u32 / 4 { m.set_u32(a + 4 * k, 0); }
        m.set_u32(a + 4, 1);
        pi += 1;
    }
    m.set_i16(0x4b2244, ncap as i16);
    S.with(|s| { let mut s = s.borrow_mut(); s.pp_cap = ncap; s.pp_inited = pi; });
}
