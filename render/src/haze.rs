//! BBLIT-Remaster ground haze (render.c haze_setup M5b, parity row 5), host side: per presented frame the camera
//! interpolated between the two steps (C by alpha, clamped to 0..1.3), the layer top (Bugs' feet - haze_depth,
//! smoothed tau 1.5 s, reset on a level change) and the haze colour (mean of the backdrop's horizon band at mip 6,
//! smoothed tau 0.7 s), for retro_gl11 GlRenderer::haze. On, as BBLIT's dist/remaster.ini, in levels 4, 5, 7 and 8
//! (Wabbit on the run, Magic Hare Blower) at haze=100; HAZE=0 = off, HAZE=<percent> = that strength in every level.
//! BBLIT's constants: haze_depth -800, haze_thick 1200, haze_near 1800, haze_far 7500, haze_max 100, haze_a0 0,
//! haze_a1 5 degrees. The heights come from each vertex's (blended) view position through this camera and its
//! interpolated eye (BBLIT computes them per vertex on the CPU from the two steps' cameras).

pub const LEVELS: [u32; 4] = [4, 5, 7, 8];
const DEPTH: f64 = -800.0;
const THICK: f32 = 1200.0;
const NEAR: f32 = 1800.0;
const FAR: f32 = 7500.0;
const MAX: f32 = 1.0;
const A0_DEG: f64 = 0.0;
const A1_DEG: f64 = 5.0;
const ALPHA_MAX: f64 = 1.3;

#[derive(Default)]
pub struct HazeHost { top: f64, col: Option<[f64; 3]>, level: Option<u32>, t: Option<std::time::Instant> }

/// the haze strength (0..1) for this level: BBLIT's per-level ini, or HAZE=<percent>
pub fn strength(level: u32) -> f32 {
    match sim::env_var!("HAZE").ok().and_then(|v| v.parse::<f32>().ok()) {
        Some(p) => (p / 100.0).clamp(0.0, 1.0),
        None => if LEVELS.contains(&level) { 1.0 } else { 0.0 },
    }
}

/// the 3x3 inverse of row-major `c`; None when singular
pub fn inverse(c: &[f64; 9]) -> Option<[f64; 9]> {
    let d = c[0] * (c[4] * c[8] - c[5] * c[7]) - c[1] * (c[3] * c[8] - c[5] * c[6]) + c[2] * (c[3] * c[7] - c[4] * c[6]);
    if d.abs() < 1e-9 { return None; }
    Some([(c[4] * c[8] - c[5] * c[7]) / d, (c[2] * c[7] - c[1] * c[8]) / d, (c[1] * c[5] - c[2] * c[4]) / d,
          (c[5] * c[6] - c[3] * c[8]) / d, (c[0] * c[8] - c[2] * c[6]) / d, (c[2] * c[3] - c[0] * c[5]) / d,
          (c[3] * c[7] - c[4] * c[6]) / d, (c[1] * c[6] - c[0] * c[7]) / d, (c[0] * c[4] - c[1] * c[3]) / d])
}

impl HazeHost {
    /// sets `gl.haze` for the frame about to be drawn (None = no haze). `ca` / `cb`: the previous / newest step's camera
    /// words (crate::hfrcam), `ply_y`: Bugs' position y of the newest step, `xscale`: the world's Hor+ x factor.
    pub fn frame(&mut self, gl: &mut retro_gl11::render::GlRenderer, level: u32, gen: u32, ply_y: i32, ca: Option<[u32; 8]>, cb: Option<[u32; 8]>, alpha: f64, xscale: f32) {
        gl.haze = None;
        let hz = strength(level);
        if hz <= 0.0 || sim::env_var!("FOG").as_deref() != Ok("1") { return; }
        let Some(kb) = cb.and_then(|w| crate::hfrcam::decode(&w)) else { return };
        let ka = ca.and_then(|w| crate::hfrcam::decode(&w)).unwrap_or(kb);
        let t = alpha.clamp(0.0, ALPHA_MAX);
        let c: [f64; 9] = std::array::from_fn(|i| ka.0[i] + (kb.0[i] - ka.0[i]) * t);
        let e: [f64; 3] = std::array::from_fn(|i| ka.2[i] + (kb.2[i] - ka.2[i]) * t);
        let Some(ci) = inverse(&c) else { return };
        let now = std::time::Instant::now();
        let dt = tick_dt(self.t, now);
        self.t = Some(now);
        // top of the layer: Bugs' feet (up = -y) - haze_depth, smoothed; set at once on a new level
        // load (BBLIT hz_level = level_gen: the level-load counter, also on a reload of the same level; audit M11)
        let target = -(ply_y as f64) - DEPTH;
        if self.level != Some(gen) { self.level = Some(gen); self.top = target; } else { self.top += (target - self.top) * (dt / 1.5).min(1.0); }
        // colour: the backdrop's horizon band (screen y of the horizon at x = 0: the "up" row of C^-1)
        let (ry, rz) = (-ci[4], -ci[5]);
        let yh = if ry.abs() > 1e-6 { rz * 400.0 / ry } else { 0.0 };
        if let Some(cc) = gl.haze_band_mean(yh as f32) {
            let k = if self.col.is_none() { 1.0 } else { (dt / 0.7).min(1.0) };
            let mut col = self.col.unwrap_or([0.0; 3]);
            for i in 0..3 { col[i] += (cc[i] as f64 - col[i]) * k; }
            self.col = Some(col);
        }
        let col = self.col.unwrap_or([0.0; 3]);
        gl.haze = Some(retro_wgpu::Haze {
            inv_cam: [[ci[0] as f32, ci[1] as f32, ci[2] as f32], [ci[3] as f32, ci[4] as f32, ci[5] as f32], [ci[6] as f32, ci[7] as f32, ci[8] as f32]],
            eye: [e[0] as f32, e[1] as f32, e[2] as f32], xscale, focal: 400.0,
            top: self.top as f32, thick: THICK, near: NEAR, far: FAR, strength: hz * MAX, bg_strength: hz,
            sin_a0: A0_DEG.to_radians().sin() as f32, sin_a1: A1_DEG.to_radians().sin() as f32,
            color: [col[0] as f32, col[1] as f32, col[2] as f32], viewport: [0.0; 4],
        });
    }
}

/// Step-locked test mode (BBSTEPLOCK, the A/B still set's BBLIT path, perf04 2026-12-17): the smoothings advance one tick
/// (1/30 s) per call instead of the wall-clock time since the last call, so a frame sequence is reproducible. Off: as before.
pub static FIXED_DT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
fn tick_dt(last: Option<std::time::Instant>, now: std::time::Instant) -> f64 {
    if FIXED_DT.load(std::sync::atomic::Ordering::Relaxed) { return if last.is_some() { 1.0 / 30.0 } else { 1.0 }; }
    last.map_or(1.0, |p| now.duration_since(p).as_secs_f64())
}

/// BBLIT haze_setup's smoothed state for the GPU path (BBGPU=1): the layer top (tau 1.5 s, set at once on a new level_gen)
/// and the colour (tau 0.7 s, per frame)
#[derive(Default)]
pub struct HazeTop { top: f64, level: Option<u32>, t: Option<std::time::Instant>, col: Option<[f64; 3]>, tc: Option<std::time::Instant> }
impl HazeTop {
    pub fn top(&mut self, level_gen: u32, target: f64) -> f64 {
        let now = std::time::Instant::now();
        let dt = tick_dt(self.t, now);
        self.t = Some(now);
        if self.level != Some(level_gen) { self.level = Some(level_gen); self.top = target; } else { self.top += (target - self.top) * (dt / 1.5).min(1.0); }
        self.top
    }
    /// the frame's sample (the horizon row's mean, None = no sample) smoothed; the colour so far
    pub fn colour(&mut self, sample: Option<[f32; 3]>) -> [f32; 3] {
        let now = std::time::Instant::now();
        let dt = tick_dt(self.tc, now);
        self.tc = Some(now);
        if let Some(cc) = sample {
            let k = if self.col.is_none() { 1.0 } else { (dt / 0.7).min(1.0) };
            let mut c = self.col.unwrap_or([0.0; 3]);
            for i in 0..3 { c[i] += (cc[i] as f64 - c[i]) * k; }
            self.col = Some(c);
        }
        let c = self.col.unwrap_or([0.0; 3]);
        [c[0] as f32, c[1] as f32, c[2] as f32]
    }
}
