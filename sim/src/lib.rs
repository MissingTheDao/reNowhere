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
/// are never read (the release plan's "debug env hooks off", user 2026-11-30: "remove anything that would stall release")
pub const RELEASE: bool = cfg!(feature = "release");
/// the diagnostic environment switches: logs, dumps, traces, recorders and test aids. Settings (renowhere.cfg, the
/// launcher's art step: TEXDUMP, SECS, MUTE; the freeze watchdog: WATCHDOG, DUMPDIR) are not in it.
pub const DIAG: &[&str] = &[
    "ACTLOG", "ALPHAHIST", "ALPHASTAT", "ARGG", "ARGHEAD", "ARGLOG", "ARGMEM", "ARGMEMFILE", "AUDIODUMP", "BBBENCH",
    "BBGPULOG", "BBSNAPLOG", "BBSNAPREC", "BIGLOOP", "CAMLOG", "CLKTRACE", "CLOSEAT", "DDLOG", "DECALHITS", "DSEVLOG", "DSLOG",
    "DSSTAT", "DUMPSTEP", "FADELOG", "FDLOG", "FNDUMP", "FNSTEP", "FORCELEVEL", "FRAMELAT", "FRAMELOG", "FRAMESHOT", "FRAMESTEPS",
    "G4LOG", "GLLOG", "GLPROG", "GLREC", "GLYPHDBG", "GLYPHLOG", "HFRLOG2", "HIDETEX", "HINTTEST", "HOLDLOG",
    "HUDLOG", "JBLOG", "JOYLOG", "KEYDOWNS", "KEYHOLD", "KEYLOG", "KEYSTAT", "KEYSTEPS", "KINDDBG", "KINDLOG",
    "LEVELGEN", "LOADLOG", "LOADPROF", "LOGSEC", "MEMHOOKS", "MEMHOOKS_AT", "PS1RANGEOFF", "MEMWATCH", "MEMWATCHPATH", "MENULOG", "MENUOBJ",
    "MIPLOG", "MISSFULL", "MUSLOG", "NEWFN", "NODEPTH", "NOHZREAD", "OBJTRACE", "PACESTAT", "PADLOG", "PADPLAY",
    "PADREC", "PANELLOG", "PAUSEAT", "PAUSELOG", "PLAYLOG", "POKERANGE", "POKESTALE", "POSEALL", "POSELOG", "PREPLOG", "PRESENTALL", "PRESENTLOG",
    "PRIMLOG", "PROFILEHOST", "PROFILELOG", "PUSHR", "RATESEQ", "RTDUMP", "RTLOG", "SAVELOG", "SCRVARS", "SEEDRAND",
    "SHOTSTEPS", "SLOTDBG", "SLOTLOG", "SNAPSUM", "SPEECHTRACE", "SPINLOG", "SPLASHFILL", "SPLASHLOG", "STATUSLOG",
    "DRAWWHO", "ORDERLOG", "MODECOUNT", "STEPLOG", "STEPSTAT", "SWAPLOG", "TAINTDBG", "TEXCOUNT", "TEXPACKLOG", "TEXTLOG", "TEXWHO", "WINTITLE", "TITLELAT", "TITLELOG",
    "TRANSDBG", "VOICELOG", "VPAD", "VPADSEQ", "VPADSTART", "VTXLOG", "VTXWHO",
    // review 2026-11-30 (D1): dumps, pokes and comparison aids that were read past the gate
    "BBNODEPTH", "HAZEDIR", "HAZEMIP", "HEAPLOG", "PARTLOG", "POKEFILE", "PS1NEAREST", "PS1SCALE", "PS1SNAP", "TAGSAT", "VARDUMP", "WORLDV",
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
pub mod features;
pub mod pages;
pub mod gatehost;
pub mod edition;
pub mod gen;
pub mod helpers;
pub mod kinds;
pub mod mem;
pub mod pass;
pub mod phase_b;
pub mod script;

/// Shared simulation context passed to every generated function (no state: the trig tables are read from the exe image).
pub struct Sim {}
