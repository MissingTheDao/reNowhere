//! Trigger-script condition/action dispatch, the ids kind 0x10 uses (Q22a, model-drafted; reviewed, 0x4b18d0 is u16).
use crate::mem::Mem;
use crate::phase_b::OutsideB;


/// Run path (Advisor decision 2026-11-18, rule (b)): every id goes to the generated table entry; a missing one to the
/// host. Hand-written by Claude (dispatch only).
pub fn cond(mem: &mut Mem, out: &mut dyn OutsideB, obj: u32, rec: u32) -> u32 {
    let id = mem.u8(rec);
    if id >= 99 { return 0; }
    count(COND_COUNTS, id);
    if menu_watch(obj) { let v = match crate::gen::script::script_cond(mem, out, id, obj, rec) { Some(v) => v, None => out.cond_missing(mem, id, obj, rec) }; eprintln!("[mtrace] obj {obj:#x} cond {id} rec {rec:#x} {:02x?} -> {v} cur {:#06x}", (0..8).map(|k| mem.u8(rec + k)).collect::<Vec<_>>(), mem.u16(0x4b31c2)); return v; }
    let v = answer(mem, out, id, obj, rec);
    if speech_all() && FIRST.with(|f| f.borrow_mut().insert((obj, rec))) { eprintln!("[scr1] obj {obj:#x} cond {id} rec {rec:#x} {:02x?}", (0..8).map(|k| mem.u8(rec + k)).collect::<Vec<_>>()); }
    if speech_trace() && WATCH.with(|w| w.borrow().contains(&obj)) { eprintln!("[scr] obj {obj:#x} cond {id} rec {rec:#x} {:02x?} -> {v}", (0..8).map(|k| mem.u8(rec + k)).collect::<Vec<_>>()); }
    v
}

/// The readable scripts (`game/script/`), or the generated ones for PERFORIG, FNCAP and PERFCHECK. Every number counts as a function of its
/// own there: 0xc00000xx a condition, 0xa00000xx an action.
fn answer(mem: &mut Mem, out: &mut dyn OutsideB, id: u8, obj: u32, rec: u32) -> u32 {
    #[cfg(feature = "gen-only")]
    return generated_answer(mem, out, id, obj, rec);
    #[cfg(not(feature = "gen-only"))]
    {
        // the callers test the lower 16 bits; above them the original leaves what was in the register
        crate::perf_entry!(COND_COUNTS + id as u32, mem, out, [obj, rec], |v: u32| v as u16 as u64, generated_answer(mem, out, id, obj, rec),
            check readable_answer(mem, out, obj, rec));
        readable_answer(mem, out, obj, rec)
    }
}

pub(crate) fn generated_answer(mem: &mut Mem, out: &mut dyn OutsideB, id: u8, obj: u32, rec: u32) -> u32 {
    if let Some(v) = out.menu_cond(mem, id) { return v; }   // the port settings menu (PLAN 7d)
    let v = match crate::gen::script::script_cond(mem, out, id, obj, rec) { Some(v) => v, None => out.cond_missing(mem, id, obj, rec) };
    out.cond_gate(mem, id, obj, v)
}

#[cfg(not(feature = "gen-only"))]
pub(crate) fn readable_answer(mem: &mut Mem, out: &mut dyn OutsideB, obj: u32, rec: u32) -> u32 {
    use crate::game::{object::Object, script, World};
    script::holds(&mut World { m: mem, sim: &crate::Sim {}, out }, Object(obj), script::Script(rec)) as u32
}

fn perform(mem: &mut Mem, out: &mut dyn OutsideB, id: u8, obj: u32, rec: u32) {
    #[cfg(feature = "gen-only")]
    generated_deed(mem, out, id, obj, rec);
    #[cfg(not(feature = "gen-only"))]
    {
        crate::perf_entry!(ACT_COUNTS + id as u32, mem, out, [obj, rec], |_: ()| 0, generated_deed(mem, out, id, obj, rec),
            check readable_deed(mem, out, obj, rec));
        readable_deed(mem, out, obj, rec)
    }
}

pub(crate) fn generated_deed(mem: &mut Mem, out: &mut dyn OutsideB, id: u8, obj: u32, rec: u32) {
    if out.menu_act(mem, id, rec) { return; }   // the port settings menu (PLAN 7d) takes some actions over
    if !crate::gen::script::script_act(mem, out, id, obj, rec) { out.act_missing(mem, id, obj, rec) }
}

#[cfg(not(feature = "gen-only"))]
pub(crate) fn readable_deed(mem: &mut Mem, out: &mut dyn OutsideB, obj: u32, rec: u32) {
    use crate::game::{object::Object, script, World};
    script::run(&mut World { m: mem, sim: &crate::Sim {}, out }, Object(obj), script::Script(rec))
}

/// The keys of the entry counts (ENTRIESALL): a condition or action has its number here, no address. Their functions enter as 0 all
/// together, so the counts by number are kept beside that sum.
pub const COND_COUNTS: u32 = 0xc000_0000;
pub const ACT_COUNTS: u32 = 0xa000_0000;

fn count(kind: u32, id: u8) {
    if crate::mem::MEM_HOOKS.load(std::sync::atomic::Ordering::Relaxed) {
        crate::gen::ENTRIES.with(|e| if let Some(m) = e.borrow_mut().as_mut() { *m.entry(kind + id as u32).or_insert(0) += 1; });
    }
}

// SPEECHTRACE=1 (module 7 diagnostics, hand-written 2026-11-24): the objects whose script runs action 81 (0x42d750, the
// speech / cutscene-silence state 0x4b2277) are watched; their later conditions and actions are logged with results
fn speech_trace() -> bool { static T: std::sync::OnceLock<bool> = std::sync::OnceLock::new(); *T.get_or_init(|| crate::env_var!("SPEECHTRACE").is_ok()) }
fn speech_all() -> bool { static T: std::sync::OnceLock<bool> = std::sync::OnceLock::new(); *T.get_or_init(|| crate::env_var!("SPEECHTRACE").as_deref() == Ok("2")) }
thread_local! { static FIRST: std::cell::RefCell<std::collections::BTreeSet<(u32, u32)>> = const { std::cell::RefCell::new(std::collections::BTreeSet::new()) }; }
thread_local! { static WATCH: std::cell::RefCell<std::collections::BTreeSet<u32>> = const { std::cell::RefCell::new(std::collections::BTreeSet::new()) }; }

pub fn act(mem: &mut Mem, out: &mut dyn OutsideB, obj: u32, rec: u32) {
    let id = mem.u8(rec.wrapping_add(3));
    if id >= 0x81 { return; }
    count(ACT_COUNTS, id);
    // MENULOG=1 (PLAN 7d diagnostics, 2026-11-25): the menu-related actions (text 49/51/52, slot list 93, display 118,
    // sub-menu flag 120/121, volumes 122-127) with their record bytes
    if matches!(id, 49 | 51 | 52 | 93 | 118 | 120..=127) && crate::env_var!("MENULOG").is_ok() {
        eprintln!("[menu] obj {obj:#x} act {id} rec {:02x?} 4b226c {} 4b3fc0 {}", (0..8).map(|k| mem.u8(rec + k)).collect::<Vec<_>>(), mem.u8(0x4b226c), mem.u8(0x4b3fc0));
        // MENULOG=2: the shown string of the text actions (id at record +4, string table 0x4b3a04), once per id
        if matches!(id, 49 | 51 | 52) && crate::env_var!("MENULOG").as_deref() == Ok("2") {
            thread_local! { static SEEN: std::cell::RefCell<std::collections::HashSet<u16>> = Default::default(); }
            let sid = mem.u16(rec + 4); let t = mem.u32(0x4b3a04);
            if t != 0 && SEEN.with(|s| s.borrow_mut().insert(sid)) {
                let mut p = t + mem.u16(t + sid as u32 * 2) as u32; let mut v = Vec::new();
                while v.len() < 400 { let c = mem.u8(p); if c == 0 { break; } v.push(c); p += 1; }
                eprintln!("[menustr] id {sid} {:?}", String::from_utf8_lossy(&v));
            }
        }
    }
    if speech_trace() {
        // SPEECHTRACE=2: also the first run of every (object, action record) pair, to count objects per script
        if speech_all() && FIRST.with(|f| f.borrow_mut().insert((obj, rec))) { eprintln!("[scr1] obj {obj:#x} act {id} rec {rec:#x} {:02x?}", (0..8).map(|k| mem.u8(rec + k)).collect::<Vec<_>>()); }
        if id == 81 { WATCH.with(|w| w.borrow_mut().insert(obj)); }
        if WATCH.with(|w| w.borrow().contains(&obj)) { eprintln!("[scr] obj {obj:#x} act {id} rec {rec:#x} {:02x?} speech {}", (0..8).map(|k| mem.u8(rec + k)).collect::<Vec<_>>(), mem.u8(0x4b2277)); }
    }
    if menu_watch(obj) { eprintln!("[mtrace] obj {obj:#x} act {id} rec {rec:#x} {:02x?}", (0..8).map(|k| mem.u8(rec + k)).collect::<Vec<_>>()); }
    if crate::env_var!("MENULOG").as_deref() == Ok("4") && !matches!(id, 49 | 105 | 102 | 103) { eprintln!("[actall] obj {obj:#x} act {id} rec {:02x?} 4b226c {} 2a {} 4b3fc0 {}", (0..8).map(|k| mem.u8(rec + k)).collect::<Vec<_>>(), mem.u8(0x4b226c), mem.u8(0x4b228a), mem.u8(0x4b3fc0)); }
    // SCRVARS=<hex>,<hex>... (default 18): log every action that changes one of these script variables (0x4b2260 + n)
    fn vars() -> &'static [u32] { static V: std::sync::OnceLock<Vec<u32>> = std::sync::OnceLock::new(); V.get_or_init(|| crate::env_var!("SCRVARS").unwrap_or("18".into()).split(',').filter_map(|t| u32::from_str_radix(t.trim(), 16).ok()).collect()) }
    let before: Vec<u8> = if speech_trace() { vars().iter().map(|&v| mem.u8(0x4b2260 + v)).collect() } else { Vec::new() };
    perform(mem, out, id, obj, rec);
    if speech_trace() { for (k, &v) in vars().iter().enumerate() { let now = mem.u8(0x4b2260 + v); if now != before[k] {
        eprintln!("[scrv] obj {obj:#x} act {id} rec {rec:#x} {:02x?} var{v:x} {:#x} -> {now:#x} kind {:#x}", (0..8).map(|k| mem.u8(rec + k)).collect::<Vec<_>>(), before[k], mem.u8(obj + 0x2c)); } } }
}

/// MENULOG=3 (PLAN 7d diagnostics): every condition / action of the object at MENUOBJ (hex)
fn menu_watch(obj: u32) -> bool {
    static O: std::sync::OnceLock<Option<u32>> = std::sync::OnceLock::new();
    *O.get_or_init(|| crate::env_var!("MENUOBJ").ok().and_then(|v| u32::from_str_radix(v.trim_start_matches("0x"), 16).ok())) == Some(obj)
}

#[cfg(test)]
mod count_tests {
    use super::*;

    #[test]
    fn numbers_are_counted_apart() {
        let hooks = crate::mem::MEM_HOOKS.swap(true, std::sync::atomic::Ordering::Relaxed);
        crate::gen::ENTRIES.with(|e| *e.borrow_mut() = Some(Default::default()));
        for (kind, id) in [(COND_COUNTS, 7), (ACT_COUNTS, 7), (COND_COUNTS, 7), (ACT_COUNTS, 128)] { count(kind, id); }
        let seen = crate::gen::ENTRIES.with(|e| e.borrow_mut().take()).unwrap();
        crate::mem::MEM_HOOKS.store(hooks, std::sync::atomic::Ordering::Relaxed);
        assert_eq!((seen[&(COND_COUNTS + 7)], seen[&(ACT_COUNTS + 7)], seen[&(ACT_COUNTS + 128)], seen.len()), (2, 1, 1, 3));
    }
}
