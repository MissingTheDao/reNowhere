//! The PS1 preset's semi-transparency modes (PLAN 7c, Advisor-approved 2026-11-25; hand-written glue): the TMD walkers
//! report each draw-list node's PS1 blend mode (make_ps1blend.py: HOST_PRIM_VARIANT), the flush reports each node it is
//! about to draw (HOST_NODE_BLEND), and the GL host gets that node's mode as a blend override. Mode 0 (B/2 + F/2) keeps
//! the engine's own blend; 1 additive, 2 subtractive, 3 quarter-additive. On in the PS1 style and, by default, in the
//! playable build (settings ps1_blend, env PS1BLEND; BBLIT-Remaster draws PS1 transparency by default, 2026-11-26);
//! otherwise every hook is a no-op.
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::atomic::Ordering;

thread_local! {
    /// each draw-list node's PS1 mode, valid until the draw-list arena is reset (HOST_ARENA_RESET, 0x4efb8c = 0x4e5e44 in
    /// the main loop): the frame build records them and the flush reads them after the frame's glClear, and a frame
    /// flushed without a rebuild (pause) still finds them (2026-12-02: the map was cleared at glClear, between the build
    /// and the flush, so Modern got no mode; c8d1760)
    static MODES: RefCell<HashMap<u32, u8>> = RefCell::new(HashMap::new());
    /// MODECOUNT (diagnostics): this arena cycle's nodes recorded with a mode 1..3 and those the flush found
    static CYCLE: RefCell<(std::collections::HashSet<u32>, std::collections::HashSet<u32>, HashMap<u32, (i32, i32)>)> = RefCell::new(Default::default());
    static LAST: Cell<u8> = const { Cell::new(0xff) };
}
/// the PS1 semi-transparency modes are on (the PS1 style, or the playable build unless PS1BLEND=0)
pub fn enabled() -> bool { on() }
fn on() -> bool {
    (crate::glhost::PS1.load(Ordering::Relaxed) || sim::features::on(sim::features::Feature::Ps1Blend))
        && std::env::var("PS1BLEND").as_deref() != Ok("0")
}

/// the draw-list arena was reset (HOST_ARENA_RESET): the nodes are rebuilt from here, so their modes start empty
pub fn arena_reset() {
    MODES.with(|m| m.borrow_mut().clear());
    // MODECOUNT=1 (diagnostics, 2026-12-02): per arena cycle, distinct nodes recorded with mode 1..3 vs found by the flush
    if sim::env_var!("MODECOUNT").is_ok() { CYCLE.with(|c| { let mut c = c.borrow_mut();
        if !c.0.is_empty() { let miss: Vec<_> = c.0.difference(&c.1).take(4).map(|n| (format!("{n:#x}"), c.2.get(n).copied())).collect();
            eprintln!("MODECOUNT recorded {} applied {} missing {} first {:?}", c.0.len(), c.1.len(), c.0.difference(&c.1).count(), miss); }
        c.0.clear(); c.1.clear(); c.2.clear(); }); }
}

/// a frame starts (the glClear): the blend override starts at none (the modes live until the arena reset)
pub fn frame_start(gl: &mut crate::glhost::GlHost) {
    if !on() { return; }
    LAST.with(|l| l.set(0xff));
    gl.set_blend_mode(0xff);
}

/// a semi-transparent TMD primitive: its node(s) get the mode when the PC draws it semi-transparent (it has a variant
/// texture); without one it stays opaque as on the PC (review fix 2026-11-25: rerouting those made the hub's hole
/// fill see-through, "left is correct right is wrong")
pub fn prim_variant(variant: i32, _tex: i32, node: i32, node2: i32, mode: i32) -> i32 {
    if !on() || variant == 0 { return variant; }
    MODES.with(|m| { let mut m = m.borrow_mut(); for n in [node, node2] { if n != 0 { m.insert(n as u32, (mode & 3) as u8); } } });
    if mode & 3 != 0 && sim::env_var!("MODECOUNT").is_ok() { CYCLE.with(|c| { let mut c = c.borrow_mut(); for n in [node, node2] { if n != 0 { c.0.insert(n as u32); c.2.insert(n as u32, (_tex, variant)); } } }); }
    variant
}

/// the flush is about to draw `node`: its mode as the GL blend override (none for nodes without one and for mode 0)
/// The mode `node_blend` sets for a face; 0xff: none.
pub fn mode_of(node: u32) -> u8 {
    if !on() { return 0xff; }
    MODES.with(|m| m.borrow().get(&node).copied()).filter(|&m| m != 0).unwrap_or(0xff)
}

pub fn node_blend(gl: &mut crate::glhost::GlHost, node: i32) {
    if !on() { return; }
    let m = MODES.with(|m| m.borrow().get(&(node as u32)).copied()).unwrap_or(0xff);
    if (1..=3).contains(&m) && sim::env_var!("MODECOUNT").is_ok() { CYCLE.with(|c| { c.borrow_mut().1.insert(node as u32); }); }
    let m = if m == 0 { 0xff } else { m };
    if LAST.with(|l| l.replace(m)) != m { gl.set_blend_mode(m); }
}
