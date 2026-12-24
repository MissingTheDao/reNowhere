//! BBLIT-Remaster fade-in of distant objects (render.c fd_scan / fd_fade, M5b, parity row 3): a world object (not the
//! sky) that was not drawn in the previous step and appears with every vertex at view depth 2000 or more, at a spot
//! already on screen from the previous step's camera (not revealed by turning), and not in the first 45 steps of a
//! level, appears by 4x4 ordered dither over 8 steps (shown fraction (steps since + alpha) / 8). Near appearances, a
//! camera cut and the level start show at once.
use std::collections::HashMap;

pub const FADE_TICKS: f64 = 8.0;

/// BBLIT's fade-in is on: FADEIN unset or negative (port.cfg fade_in = -1, the default since 2026-11-26 for parity);
/// FADEIN=<seconds> > 0 = "Soft", our own alpha fade of every new object (tuned 2026-11-24); 0 = off
pub fn on() -> bool {
    sim::env_var!("FADEIN").ok().and_then(|v| v.parse::<f32>().ok()).map_or(true, |s| s < 0.0)
}
const FADE_GRACE: u32 = 45;
const FADE_W: f32 = 2000.0;

#[derive(Default, Clone, Copy)]
struct Obj { first: u32, last: u32, distant: bool, inview: bool }

#[derive(Default)]
pub struct FadeIn { tab: HashMap<u64, Obj>, level: Option<u32>, level_build: u32 }

impl FadeIn {
    /// once per step. `verts`: (object, view z) of the step's world, non-sky vertices in draw order; `in_a(i)`: whether
    /// vertex i lies on screen from the previous step's camera (only asked when `test`: a previous camera, no cut).
    /// `cut`: a camera cut with a previous camera (new objects then show at once).
    pub fn scan(&mut self, build: u32, level: u32, test: bool, cut: bool, verts: &[(u64, f32)], in_a: &mut dyn FnMut(usize) -> bool) {
        if self.level != Some(level) { self.level = Some(level); self.level_build = build; }
        let grace = build < self.level_build + FADE_GRACE;
        if self.tab.len() > 2048 { self.tab.retain(|_, o| o.last + FADE_TICKS as u32 >= build); }
        for (i, &(obj, z)) in verts.iter().enumerate() {
            let o = self.tab.entry(obj).or_default();
            if o.last != build {
                // gone for less than a fade (blinking): no newcomer, as bbgpu.rs
                let blink = o.last != 0 && build - o.last <= FADE_TICKS as u32;
                if o.last + 1 < build && !blink {   // absent in the previous step: it appears now
                    o.first = build;
                    o.distant = !grace && (o.last != 0 || build > 2);
                    o.inview = !test && !cut;   // no previous camera: as before; a cut: at once
                }
                o.last = build;
            }
            if o.first == build && -z < FADE_W { o.distant = false; }   // one vertex nearer: at once
            if o.first == build && o.distant && !o.inview && test && in_a(i) { o.inview = true; }
        }
    }
    /// the shown fraction of `obj` in the step `build` at blend factor `alpha` (1 = whole)
    pub fn shown(&self, obj: u64, build: u32, alpha: f64) -> f64 {
        match self.tab.get(&obj) {
            Some(o) if o.distant && o.inview => (build - o.first) as f64 / FADE_TICKS + alpha / FADE_TICKS,
            _ => 1.0,
        }
    }
    /// sixteenths of the pixels to hide for a shown fraction (BBLIT: drawn where the Bayer rank (k + 0.5) / 16 <= f)
    pub fn hide16(f: f64) -> u8 { 16 - ((16.0 * f + 0.5).floor().clamp(0.0, 16.0) as u8) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn distant_new_object_fades() {
        let mut f = FadeIn::default();
        let far = [(1u64, -5000.0f32), (1, -5100.0)];
        let both = [(1u64, -5000.0f32), (2, -3000.0), (3, -500.0)];
        for b in 1..=50 { f.scan(b, 5, true, false, &far, &mut |_| true); }
        assert_eq!(f.shown(1, 50, 0.0), 1.0);           // there since the level start
        f.scan(51, 5, true, false, &both, &mut |_| true);
        assert_eq!(f.shown(2, 51, 0.0), 0.0);           // new, far, already on screen: fades from 0
        assert!((f.shown(2, 51, 0.5) - 1.0 / 16.0).abs() < 1e-9);
        assert_eq!(f.shown(3, 51, 0.0), 1.0);           // new but near: at once
        assert!((f.shown(2, 55, 0.0) - 0.5).abs() < 1e-9);
        assert_eq!(FadeIn::hide16(0.0), 16);
        assert_eq!(FadeIn::hide16(1.0), 0);
        assert_eq!(FadeIn::hide16(0.5), 8);
        // away for a step: whole at once; away for longer than a fade: it fades in again
        let mut g = FadeIn::default();
        for b in 1..=60 { g.scan(b, 5, true, false, if b == 58 { &[] } else { &far }, &mut |_| true); }
        assert_eq!(g.shown(1, 59, 0.0).min(1.0), 1.0);
        for b in 61..=75 { g.scan(b, 5, true, false, &[], &mut |_| true); }
        g.scan(76, 5, true, false, &far, &mut |_| true);
        assert_eq!(g.shown(1, 76, 0.0), 0.0);
        // revealed by turning (not on screen from the previous camera): at once
        let mut g = FadeIn::default();
        for b in 1..=50 { g.scan(b, 5, true, false, &far, &mut |_| true); }
        g.scan(51, 5, true, false, &both, &mut |_| false);
        assert_eq!(g.shown(2, 51, 0.0), 1.0);
    }
}
