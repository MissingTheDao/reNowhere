//! reNowhere step 4: the 30 Hz simulation. Modules are model-drafted from modelqueue/ specs.
/// A process environment variable, read once per call site and cached (plan item 8: the debug switches on the hot paths
/// were read with std::env::var on every call, per vertex or per clock read). Result<&'static str, ()> like the
/// std::env::var call it replaces.
#[macro_export]
macro_rules! env_var {
    ($n:literal) => {{
        const OFF: bool = $crate::RELEASE && $crate::is_diag($n);   // compile time: a release build drops the branch
        if OFF { Err(()) } else {
            static V: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new(); V.get_or_init(|| std::env::var($n).ok()).as_deref().ok_or(())
        }
    }};
}
/// a release build (feature "release", set by tools/build_game.py for the player's build): the diagnostic switches in DIAG
/// are never read (the release plan's "debug env hooks off", 2026-11-30)
pub const RELEASE: bool = cfg!(feature = "release");
/// the diagnostic environment switches: logs, dumps, traces, recorders and test aids. Settings (renowhere.cfg, the
/// launcher's art step: TEXDUMP, SECS, MUTE; the freeze watchdog: WATCHDOG, DUMPDIR) are not in it.
pub const DIAG: &[&str] = &[
    "MENUORDER", "SHRINKLOG", "LEAVEROW", "NOSURFACE",
    // export clean-up 2026-12-19: the parity harness (gate run, site hits, stamp watch, record v4 test tables, entry counts) and
    // diagnostics (memfast off switch, plaque/z probes); a release build never honours them
    "NOPICTURE",   // the card gives no picture for some seconds
    "RENOWHERE_GATE", "GATE_ALLOW", "SITEHITS", "SITEHITS_SITES", "STAMPWATCH", "STAMPWATCH_COLLECT", "MUT_TABLE", "MUT_JUDGE", "ENTRIESALL",
    "MEMFAST", "PLAQUELOG", "ZPROBE",
    "MENUSCRIPT", "TITLEPOLL", "STRAYLOG",   // the menu matrix (2026-12-23): presses made by a script, the title rows at every poll
    "STEPHASH", "STEPHASH_TABLE", "STEPHASH_REF", "STEPHASH_DUMPS", "STEPHASH_DUMPAT", "STEPHASH_AUDIO", "STEPHASH_CLOCK", "STEPHASH_DSCLOCK", "STEPHASH_STATES", "STEPHASH_STATESAT", "STEPHASH_MENU", "STEPHASH_KEYS", "STOP_ON_DIVERGE", "STEPHASH_CAP", "DSSTATUSLOG", "PADSYNC", "POOLWRITES", "SLOTWATCH", "DSPOSLOG", "SLOTWATCH_MARK", "SLOTWATCH_WIN", "SLOTWATCH_SLOTS", "KEYPOLLS", "STEPHASH_WINKEYS", "PARITY_PLACE", "ALLOCLOG", "PTRSAT", "FRAMESTEPS_STEPHASH", "STEPHASH_EXTRA", "STEPHASH_MENUDRAW", "SETTINGSCHECK",   // parity runner (2026-12-05)
    "TAINTCHECK", "TAINTOUT", "STALEOUT", "STALERANGES", "TAINTALLOW", "FRAMEFILL", "FASTREPLAY", "RAWDELTA", "RECORD_V", "NORENDER",   // parity runner taint check (2026-12-07)
    "BBSTEPLOCK", "BBSHOT", "ABS_WINPOS",   // the A/B still set's BBLIT-path test modes (next-bin item c, 2026-12-17)
    "TITLEDRAW",   // the title's restyled drawing off, its input path kept (parity test aid, next-bin item g)
    "ACTLOG", "ALPHAHIST", "ALPHASTAT", "ARGG", "ARGHEAD", "ARGLOG", "ARGMEM", "ARGMEMFILE", "AUDIODUMP", "BBBENCH",
    "BBGPULOG", "BBSNAPLOG", "BBSNAPREC", "BIGLOOP", "CAMLOG", "CLKTRACE", "CLOSEAT", "DDLOG", "DECALHITS", "DSEVLOG", "DSLOG",
    "DSSTAT", "DUMPSTEP", "FADELOG", "FDLOG", "FNDUMP", "FNSTEP", "FORCELEVEL", "FRAMELAT", "FARLOG", "FOCUSTEST", "FRAMECSV", "FRAMELOG", "FRAMESHOT", "STEPSHOT", "FRAMESTEPS", "LANGKEYS",
    "G4LOG", "GLLOG", "GLPROG", "GLREC", "GLYPHDBG", "GLYPHLOG", "HFRLOG2", "HIDETEX", "HINTTEST", "HOLDLOG", "ICONSET",
    "HUDLOG", "JBLOG", "JOYLOG", "KEYDOWNS", "KEYHOLD", "KEYLOG", "KEYSTAT", "KEYSTEPS", "KINDDBG", "KINDLOG",
    "AUDIOLOG", "STACKLOW", "GAMEPROF", "LEVELGEN", "PERFORIG", "PERFCHECK", "PERFPLANT", "NAMEDLOG", "LEFTOVERS", "PERFCOV", "LOADLOG", "LOADPROF", "LOGSEC", "MEMHOOKS", "MEMHOOKS_AT", "MEMREGIONS", "PS1RANGEOFF", "MEMWATCH", "MEMWATCHPATH", "MENULOG", "MENUOBJ",
    "MIPLOG", "MISSFULL", "MUSLOG", "NEWFN", "NODEPTH", "PS1ORDER", "PS1ORDER_EXACT", "PS1ORDER_STATS", "ROOMDEPTH", "NOHZREAD", "OBJTRACE", "PACESTAT", "PADLOG", "PADPLAY",
    "PADREC", "PANELLOG", "PANICAT", "PANICNOWAIT", "ORIGNEAREST", "PAUSEAT", "PORTLANG", "PAUSEDRAW", "PAUSEHINT", "LEVELGLYPHS", "LIST0LOG", "TITLENEAREST", "PAUSELOG", "TEXTDRAWN", "OVLGLYPHS", "PAUSEMUT", "PLAYLOG", "POKERANGE", "POKESTALE", "POSEALL", "POSELOG", "PREPLOG", "PRESENTALL", "PRESENTLOG", "NOWGPULOG",
    "PRIMLOG", "PROFILEHOST", "PROFILELOG", "PUSHR", "RATESEQ", "RTDUMP", "RTLOG", "SAVELOG", "SCRVARS", "SEEDRAND",
    "SHOTSTEPS", "SLOTDBG", "SLOTLOG", "SNAPSUM", "SPEECHTRACE", "SPINLOG", "SPLASHFILL", "SPLASHLOG", "STATUSLOG",
    "DRAWWHO", "ORDERLOG", "MODECOUNT", "STEPLOG", "STEPSTAT", "SWAPLOG", "TAINTDBG", "TAINTBREAK", "TEXCOUNT", "TEXPACKLOG", "TEXTLOG", "TEXWHO", "WINTITLE", "TITLELAT", "TITLELOG",
    "TRANSDBG", "VOICELOG", "VPAD", "VPADSEQ", "VPADSTART", "VTXLOG", "VTXWHO",
    // review 2026-11-30 (D1): dumps, pokes and comparison aids that were read past the gate
    "BBNODEPTH", "HAZEDIR", "HAZEMIP", "HEAPLOG", "PARTLOG", "POKEFILE", "PS1NEAREST", "PS1SCALE", "PS1SNAP", "TAGSAT", "VARDUMP", "WORLDV",
    // export lint 2026-12-06 (env-unlisted): logs, dumps, capture and test aids that were read past the gate
    "A2CLOG", "CUTMARK", "DSNOFREE", "DSFULL", "FNCAP", "HEAPSTAT", "HEAPWHO", "MEMDUMP", "UPLOADVAR",
    "DRAWCHECK", "LISTS", "PIECELOG", "PIECES_EVERY", "PIECES_AT", "BBSNAPREC_BUILDS", "VCLOCK",   // the list of drawn pieces (render/src/piecelog.rs)
];
/// `n` is a diagnostic switch (const: the check folds away in a release build)
pub const fn is_diag(n: &str) -> bool {
    let n = n.as_bytes();
    let mut i = 0;
    while i < DIAG.len() {
        let d = DIAG[i].as_bytes();
        if d.len() == n.len() {
            let mut j = 0;
            while j < d.len() && d[j] == n[j] { j += 1; }
            if j == d.len() { return true; }
        }
        i += 1;
    }
    false
}
pub mod anim;
pub mod audiolog;
pub mod features;
pub mod pages;
pub mod gatehost;
pub mod edition;
pub mod game;
pub mod gen;
pub mod helpers;
pub mod kinds;
pub mod mem;
pub mod otlog;   // per-frame part and depth log of the PS1 ordered drawing (render/src/perf/ot.rs)
pub mod pass;
pub mod perf;   // 0.4.0 hand-written replacements of generated functions (release/0.4.0-PERF-MECHANISM.md)
pub mod phase_b;
pub mod script;
pub mod stepmask;   // parity runner: masked per-step region hashes (playrec/parity/mask)
pub mod stephash;   // parity runner: per-step masked hash records (shared with the gltrace hook)
pub mod rec4;   // parity runner: record v4 (unmasked streams with raw chunk deltas, masks at compare time), 2026-12-08
pub mod dsmodel;   // the versioned DirectSound buffer rules (port + the original's double), 2026-12-06
pub mod slotwatch;   // parity diagnostic: object-table slot words read before written (finding 11), opt-in SLOTWATCH
pub mod stephash_port;   // parity runner: the port side of the per-step stream (STEPHASH=...)
pub mod stampwatch;   // parity diagnostic: transform-cache stamp readers (STAMPWATCH=<file>), 2026-12-15
pub mod sitehits;   // parity diagnostic: per-site hit counter of the RT rows' open sites (SITEHITS=<file>), 2026-12-16
pub mod taint;   // parity runner: stale-byte origins and the reader check (TAINTCHECK=1), 2026-12-07

/// Shared simulation context passed to every generated function (no state: the trig tables are read from the exe image).
pub struct Sim {}

#[cfg(test)]
mod diag_tests {
    /// NORENDER condition 5 (DM 2026-12-09): the switch is a diagnostic, so a release build never reads it. The release
    /// half runs with `cargo test -p sim --features release norender_switch`.
    #[test]
    fn norender_switch_is_diag_and_dropped_in_release() {
        assert!(crate::is_diag("NORENDER"));
        unsafe { std::env::set_var("NORENDER", "1"); }
        let seen = crate::env_var!("NORENDER") == Ok("1");
        assert_eq!(seen, !crate::RELEASE, "release build: the switch must not be read");
    }
    /// phase B's broken-feed test aid (the failing controls) is a diagnostic: a player's build never reads it
    #[test]
    fn orignearest_check_aid_is_diag_and_dropped_in_release() {
        assert!(crate::is_diag("ORIGNEAREST"));
        assert!(crate::is_diag("PORTLANG"));
        unsafe { std::env::set_var("ORIGNEAREST", "1"); }
        assert_eq!(crate::env_var!("ORIGNEAREST") == Ok("1"), !crate::RELEASE, "release build: ORIGNEAREST must not be read");
    }
    #[test]
    fn pausemut_test_aid_is_diag_and_dropped_in_release() {
        assert!(crate::is_diag("PAUSEMUT") && crate::is_diag("MENUSCRIPT") && crate::is_diag("TITLEPOLL"));
        unsafe { std::env::set_var("PAUSEMUT", "late"); }
        assert_eq!(crate::env_var!("PAUSEMUT") == Ok("late"), !crate::RELEASE, "release build: PAUSEMUT must not be read");
    }
}
