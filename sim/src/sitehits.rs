//! sitehits (parity diagnostic, opt-in SITEHITS=<out file> with SITEHITS_SITES=<sites tsv>; advisor 2026-12-16 15:00, the
//! next-binary-change item 1, FINDINGS P15/P16): a per-site hit counter for the open sites of the RT rows. Same layer as the
//! stamp watch: no game code and no generated code changes; off unless SITEHITS is set.
//! Sites file: one line per site, `<row name> TAB <reader function hex>` (row names as stepmask::row_name prints them, e.g.
//! `ctx+0x6`, `pool 0x4e`, `part 0xa6`; a row with a type= suffix matches its plain name too); `#` lines are comments.
//! At each step entry (stephash_port, before the step's record) the listed rows' byte ranges are resolved on the port side
//! (stepmask::row_starts, as the step hash's cond rows). Every hooked game read (not under crate::taint::Quiet) that touches
//! one of those bytes, made while the innermost generated function is a listed reader of that row, is counted for that site:
//! an execution; and, when the taint layer is armed, stale (some byte read holds stale-origin data now: taint::stale_key)
//! or live. Unlisted readers are not counted. finish() writes one line per listed site (zeros included):
//! `site <row> <fn> exec N stale S live L`, and a header line saying whether the stale split was available.
//! Hand-written 2026-12-16 (local model down; it may not start beside a running harness replay).
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};

#[derive(Default)]
struct State {
    path: String,
    /// listed sites: (row name, function) -> (exec, stale, live), in file order for the report
    sites: Vec<(String, u32)>,
    counts: HashMap<(usize, u32), [u64; 3]>,
    /// row name -> index into the names list
    names: BTreeMap<String, usize>,
    /// readers per row index
    readers: HashMap<usize, Vec<u32>>,
    /// this step's watched bytes: address -> row indexes
    bytes: HashMap<u32, Vec<usize>>,
    rows_seen: Vec<bool>,
    steps: u64,
}

thread_local! { static ST: RefCell<Option<State>> = const { RefCell::new(None) }; }
static ARMED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[inline] pub fn armed() -> bool { ARMED.load(std::sync::atomic::Ordering::Relaxed) }

/// Parse a sites file text: [(row name, function)].
pub fn parse_sites(text: &str) -> Result<Vec<(String, u32)>, String> {
    let mut v = Vec::new();
    for (i, l) in text.lines().enumerate() {
        let l = l.trim_end();
        if l.is_empty() || l.starts_with('#') { continue; }
        let mut c = l.split('\t');
        let (Some(r), Some(f)) = (c.next(), c.next()) else { return Err(format!("sitehits: line {}: want `row TAB function`", i + 1)) };
        let f = u32::from_str_radix(f.trim().trim_start_matches("0x"), 16).map_err(|_| format!("sitehits: line {}: bad function {f:?}", i + 1))?;
        v.push((r.trim().to_string(), f));
    }
    if v.is_empty() { return Err("sitehits: no sites".into()); }
    Ok(v)
}

/// Arm from explicit values (tests) or from the environment (rplay: SITEHITS, SITEHITS_SITES).
pub fn arm_with(path: &str, sites: Vec<(String, u32)>) {
    let mut st = State { path: path.to_string(), ..Default::default() };
    for (r, f) in &sites {
        let n = st.names.len();
        let k = *st.names.entry(r.clone()).or_insert(n);
        st.readers.entry(k).or_default().push(*f);
    }
    st.rows_seen = vec![false; st.names.len()];
    st.sites = sites;
    ST.with(|s| *s.borrow_mut() = Some(st));
    ARMED.store(true, std::sync::atomic::Ordering::Relaxed);
}

pub fn arm() {
    let Ok(path) = crate::env_var!("SITEHITS") else { return };
    let file = crate::env_var!("SITEHITS_SITES").unwrap_or_else(|_| panic!("sitehits: SITEHITS needs SITEHITS_SITES=<sites tsv>"));
    let text = std::fs::read_to_string(&file).unwrap_or_else(|e| panic!("sitehits: {file}: {e}"));
    arm_with(&path, parse_sites(&text).unwrap_or_else(|e| panic!("{e}")));
}

fn plain(name: &str) -> &str { name.split(" type").next().unwrap_or(name) }

/// Step entry (stephash_port): this step's byte ranges of the listed rows.
pub fn step_entry(rows: &[crate::stepmask::Row], rd32: &dyn Fn(u32) -> u32, rd16: &dyn Fn(u32) -> i16) {
    ST.with(|s| {
        let mut s = s.borrow_mut();
        let Some(st) = s.as_mut() else { return };
        st.bytes.clear(); st.steps += 1;
        for r in rows {
            let n = crate::stepmask::row_name(r);
            let Some(&k) = st.names.get(&n).or_else(|| st.names.get(plain(&n))) else { continue };
            st.rows_seen[k] = true;
            for s0 in crate::stepmask::row_starts(r, rd32, rd16) {
                for b in 0..r.len { let e = st.bytes.entry(s0.wrapping_add(b)).or_default(); if !e.contains(&k) { e.push(k); } }
            }
        }
    });
}

/// The read hook (mem.rs, beside the stamp watch).
pub fn on_read(a: u32, n: u32, _v: u64) {
    if crate::taint::quiet() { return; }
    let rows: Vec<usize> = ST.with(|s| {
        let s = s.borrow();
        let Some(st) = s.as_ref() else { return Vec::new() };
        let mut v: Vec<usize> = Vec::new();
        for k in 0..n { if let Some(r) = st.bytes.get(&a.wrapping_add(k)) { for &x in r { if !v.contains(&x) { v.push(x); } } } }
        v
    });
    if rows.is_empty() { return; }
    let f = crate::gen::current_fn();
    let check = crate::taint::check_armed();
    let stale = check && (0..n).any(|k| crate::taint::stale_key(a.wrapping_add(k)).is_some());
    ST.with(|s| {
        let mut s = s.borrow_mut();
        let st = s.as_mut().unwrap();
        for k in rows {
            if !st.readers.get(&k).is_some_and(|v| v.contains(&f)) { continue; }
            let c = st.counts.entry((k, f)).or_insert([0; 3]);
            c[0] += 1;
            if check { if stale { c[1] += 1 } else { c[2] += 1 } }
        }
    });
}

/// The report lines (also used by the tests).
pub fn report() -> Vec<String> {
    ST.with(|s| {
        let s = s.borrow();
        let Some(st) = s.as_ref() else { return Vec::new() };
        let check = crate::taint::check_armed();
        let mut out = vec![format!("SITEHITS: {} sites, {} steps, stale split {}", st.sites.len(), st.steps,
            if check { "on (TAINTCHECK armed)" } else { "OFF (TAINTCHECK not armed: stale and live not counted)" })];
        for (r, f) in &st.sites {
            let k = st.names[r];
            let c = st.counts.get(&(k, *f)).copied().unwrap_or([0; 3]);
            out.push(format!("site {r} {f:#x} exec {} stale {} live {}{}", c[0], c[1], c[2], if st.rows_seen[k] { "" } else { " (row not in the run table)" }));
        }
        out
    })
}

/// Write the report; true when written.
pub fn finish() -> bool {
    if !armed() { return false; }
    let lines = report();
    let path = ST.with(|s| s.borrow().as_ref().map(|st| st.path.clone())).unwrap_or_default();
    std::fs::write(&path, lines.join("\n") + "\n").is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn listed_site_counts_unlisted_does_not_appear() {
        let rows = crate::stepmask::parse("abs\t0x500000\t0x2\ts\tcond origins=\n").unwrap();
        arm_with("/dev/null", parse_sites("abs 0x500000\t401000\n").unwrap());
        step_entry(&rows, &|_| 0, &|_| 0);
        // a listed reader reads the row's bytes: counted (taint not armed: exec only)
        crate::gen::CALLS.with(|c| c.borrow_mut().push(0x401000));
        on_read(0x500000, 2, 0);
        on_read(0x500001, 1, 0);
        on_read(0x500002, 4, 0);   // past the row: not counted
        crate::gen::CALLS.with(|c| { c.borrow_mut().pop(); c.borrow_mut().push(0x402000); });
        on_read(0x500000, 2, 0);   // an unlisted reader: not counted, not reported
        crate::gen::CALLS.with(|c| c.borrow_mut().pop());
        let r = report();
        assert_eq!(r.len(), 2, "{r:?}");
        assert!(r[1].starts_with("site abs 0x500000 0x401000 exec 2 stale 0 live 0"), "{r:?}");
        assert!(!r.iter().any(|l| l.contains("0x402000")), "{r:?}");
        ST.with(|s| *s.borrow_mut() = None);
    }
    #[test]
    fn sites_file_errors() {
        assert!(parse_sites("# only a comment\n").is_err());
        assert!(parse_sites("ctx+0x6 0x444b50\n").is_err());
        assert_eq!(parse_sites("ctx+0x6\t0x444b50\npool 0x4e\t445a60\n").unwrap(), vec![("ctx+0x6".to_string(), 0x444b50), ("pool 0x4e".to_string(), 0x445a60)]);
    }
}
