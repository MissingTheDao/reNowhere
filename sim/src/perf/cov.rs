//! Branch coverage of the hand-written replacements (0.4.0 perf groundwork). A replacement marks its branches with
//! `sim::perf_hit!("label")`: test builds always record them (the eq and variant tests then report
//! `cov::report("f_<addr>.rs", include_str!(..))`), dev runs with PERFCOV=1 print each label the first time it is hit
//! ("[perfcov] <file>: <label>"; tools/perfcov.py sums logs against the source). Release builds compile the check out.
//! Drafted by the local model (cov_spec.md), reviewed and fixed (no regex crate, records without PERFCOV, the count).

use std::collections::BTreeSet;
use std::sync::{Mutex, OnceLock};
use std::path::Path;

static HITS: Mutex<BTreeSet<(&'static str, &'static str)>> = Mutex::new(BTreeSet::new());
static LIVE: OnceLock<bool> = OnceLock::new();

pub fn live() -> bool {
    *LIVE.get_or_init(|| crate::env_var!("PERFCOV").is_ok())
}

/// one branch taken: recorded always (callers gate it: test builds or PERFCOV), printed the first time in a live run
pub fn hit(file: &'static str, label: &'static str) {
    let name = Path::new(file).file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(file);
    let mut hits = HITS.lock().unwrap_or_else(|e| e.into_inner());
    if hits.insert((name, label)) && live() {
        eprintln!("[perfcov] {name}: {label}");
    }
}

pub fn hits(file_name: &str) -> BTreeSet<String> {
    let hits = HITS.lock().unwrap_or_else(|e| e.into_inner());
    hits.iter()
        .filter(|(name, _)| *name == file_name)
        .map(|(_, label)| label.to_string())
        .collect()
}

pub fn clear() {
    HITS.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

/// every label of a source: the string literal after each `perf_hit!(` (as written, escapes kept), in order, once
pub fn labels(src: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut rest = src;
    while let Some(i) = rest.find("perf_hit!(") {
        rest = &rest[i + "perf_hit!(".len()..];
        let t = rest.trim_start();
        let Some(body) = t.strip_prefix('"') else { continue };
        let (mut end, mut esc) = (None, false);
        for (k, ch) in body.char_indices() {
            if esc { esc = false; } else if ch == '\\' { esc = true; } else if ch == '"' { end = Some(k); break; }
        }
        if let Some(k) = end {
            let l = body[..k].to_string();
            if !out.contains(&l) { out.push(l); }
        }
    }
    out
}

pub fn missed(file_name: &str, src: &str) -> Vec<String> {
    let all_labels = labels(src);
    let hit_labels = hits(file_name);
    all_labels.into_iter().filter(|l| !hit_labels.contains(l)).collect()
}

pub fn report(file_name: &str, src: &str) -> String {
    let all_labels = labels(src);
    let missed_labels = missed(file_name, src);
    let missed_str = if missed_labels.is_empty() {
        "missed: -".to_string()
    } else {
        format!("missed: {}", missed_labels.join(", "))
    };
    format!("{}: {}/{} branches hit; {}", file_name, all_labels.len() - missed_labels.len(), all_labels.len(), missed_str)
}

#[macro_export]
macro_rules! perf_hit {
    ($label:literal) => {
        if cfg!(test) || $crate::perf::cov::live() {
            $crate::perf::cov::hit(file!(), $label);
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    static TEST_MUTEX: Mutex<()> = Mutex::new(());

    #[test]
    fn labels_reads_the_source() {
        let _guard = TEST_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
        clear();
        let src = "fn f() { perf_hit!(\"a\"); if x { perf_hit!( \"b \\\"q\\\"\" ); } perf_hit!(\"a\"); }\nmacro_rules! perf_hit { ($l:literal) => {} }";
        assert_eq!(labels(src), vec!["a", "b \\\"q\\\""]);
    }

    #[test]
    fn hit_and_missed() {
        let _guard = TEST_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
        clear();
        hit("x/y/f_1.rs", "one");
        assert!(hits("f_1.rs").contains(&"one".to_string()));
        let missed = missed("f_1.rs", "perf_hit!(\"one\"); perf_hit!(\"two\");");
        assert_eq!(missed, vec!["two"]);
        let report_str = report("f_1.rs", "perf_hit!(\"one\"); perf_hit!(\"two\");");
        assert_eq!(report_str, "f_1.rs: 1/2 branches hit; missed: two");
    }

    #[test]
    fn macro_records_in_tests() {
        let _guard = TEST_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
        clear();
        crate::perf_hit!("from the macro");
        assert!(hits("cov.rs").contains(&"from the macro".to_string()));
    }
}
