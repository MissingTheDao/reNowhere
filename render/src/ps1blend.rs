//! The PS1 preset's semi-transparency modes (PLAN 7c, Advisor-approved 2026-11-25; hand-written glue): the TMD walkers
//! report each draw-list node's PS1 blend mode (make_ps1blend.py: HOST_PRIM_VARIANT), the flush reports each node it is
//! about to draw (HOST_NODE_BLEND), and the GL host gets that node's mode as a blend override. Mode 0 (B/2 + F/2) keeps
//! the engine's own blend; 1 additive, 2 subtractive, 3 quarter-additive. On in the PS1 style and, by default, in the
//! playable build (settings ps1_blend, env PS1BLEND; BBLIT-Remaster draws PS1 transparency by default, user 2026-11-26:
//! "if our game looks worse we cannot achieve parity"); otherwise every hook is a no-op.
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::atomic::Ordering;

thread_local! {
    static MODES: RefCell<HashMap<u32, u8>> = RefCell::new(HashMap::new());
    static LAST: Cell<u8> = const { Cell::new(0xff) };
}
/// the PS1 semi-transparency modes are on (the PS1 style, or the playable build unless PS1BLEND=0)
pub fn enabled() -> bool { on() }
fn on() -> bool {
    (crate::glhost::PS1.load(Ordering::Relaxed) || crate::menudraw::ENHANCE.load(Ordering::Relaxed))
        && std::env::var("PS1BLEND").as_deref() != Ok("0")
}

/// a frame starts (the glClear): the draw-list arena is reused, so the map starts empty
pub fn frame_start(gl: &mut crate::glhost::GlHost) {
    if !on() { return; }
    MODES.with(|m| m.borrow_mut().clear());
    LAST.with(|l| l.set(0xff));
    gl.set_blend_mode(0xff);
}

/// a semi-transparent TMD primitive: its node(s) get the mode when the PC draws it semi-transparent (it has a variant
/// texture); without one it stays opaque as on the PC (review fix 2026-11-25, user: rerouting those made the hub's hole
/// fill see-through, "left is correct right is wrong")
pub fn prim_variant(variant: i32, _tex: i32, node: i32, node2: i32, mode: i32) -> i32 {
    if !on() || variant == 0 { return variant; }
    MODES.with(|m| { let mut m = m.borrow_mut(); for n in [node, node2] { if n != 0 { m.insert(n as u32, (mode & 3) as u8); } } });
    variant
}

/// the flush is about to draw `node`: its mode as the GL blend override (none for nodes without one and for mode 0)
pub fn node_blend(gl: &mut crate::glhost::GlHost, node: i32) {
    if !on() { return; }
    let m = MODES.with(|m| m.borrow().get(&(node as u32)).copied()).unwrap_or(0xff);
    let m = if m == 0 { 0xff } else { m };
    if LAST.with(|l| l.replace(m)) != m { gl.set_blend_mode(m); }
}
