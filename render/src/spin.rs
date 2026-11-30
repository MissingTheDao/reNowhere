//! BBLIT-Remaster render.c spin_snap (M4, parity row 19): a translucent effect that turns by a large angle in one tick
//! (the vortex over the hub burrows jumps 90..180 degrees now and then) shrinks in the middle of a linear interpolation
//! (vertices along chords). Per object: the mean distance from its centre at both ends against the mean distance of the
//! mid-tick positions; with at least 4 vertices, a mean radius over 4 units and a mid-tick size under 0.85 of the ends
//! (a turn of more than ~63 degrees) the object is drawn at the newest step's pose, as the original's frame change.
use std::collections::{HashMap, HashSet};

/// `verts`: (object, view position in the previous step, view position in the newest step) of every paired vertex of a
/// translucent world primitive (view = BBLIT to_view: x * divisor(z) / focal, y * divisor(z) / focal, z). The objects
/// to draw at the newest pose.
pub fn snap(verts: &[(u64, [f64; 3], [f64; 3])]) -> HashSet<u64> {
    let mut c: HashMap<u64, ([f64; 6], u32)> = HashMap::new();
    for (o, a, b) in verts {
        let e = c.entry(*o).or_insert(([0.0; 6], 0));
        for r in 0..3 { e.0[r] += a[r]; e.0[3 + r] += b[r]; }
        e.1 += 1;
    }
    for e in c.values_mut() { let n = e.1 as f64; for r in 0..6 { e.0[r] /= n; } }
    let mut rad: HashMap<u64, [f64; 3]> = HashMap::new();
    for (o, a, b) in verts {
        let cc = &c[o].0;
        let (mut na, mut nb, mut nm) = (0.0, 0.0, 0.0);
        for r in 0..3 {
            let (ra, rb) = (a[r] - cc[r], b[r] - cc[3 + r]);
            na += ra * ra; nb += rb * rb; nm += 0.25 * (ra + rb) * (ra + rb);
        }
        let e = rad.entry(*o).or_insert([0.0; 3]);
        e[0] += na.sqrt(); e[1] += nb.sqrt(); e[2] += nm.sqrt();
    }
    rad.iter().filter(|(o, r)| {
        let n = c[*o].1 as f64;
        let ends = 0.5 * (r[0] + r[1]);
        c[*o].1 >= 4 && ends > 4.0 * n && r[2] < 0.85 * ends
    }).map(|(o, _)| *o).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ring(o: u64, turn_deg: f64) -> Vec<(u64, [f64; 3], [f64; 3])> {
        (0..8).map(|k| {
            let a = k as f64 * std::f64::consts::PI / 4.0;
            let b = a + turn_deg.to_radians();
            (o, [100.0 * a.cos(), 100.0 * a.sin(), -500.0], [100.0 * b.cos(), 100.0 * b.sin(), -500.0])
        }).collect()
    }
    #[test]
    fn snaps_large_turns_only() {
        // mid-chord size = cos(turn / 2): 24 deg -> 0.98 (smooth), 90 deg -> 0.71, 150 deg -> 0.26 (snap)
        let mut v = ring(1, 24.0); v.extend(ring(2, 90.0)); v.extend(ring(3, 150.0)); v.extend(ring(4, 60.0));
        let s = snap(&v);
        assert!(s.contains(&2) && s.contains(&3));
        assert!(!s.contains(&1) && !s.contains(&4));   // 60 deg: cos 30 = 0.87 >= 0.85
        // fewer than 4 vertices: never
        assert!(snap(&ring(5, 150.0)[..3]).is_empty());
    }
}

// ---- spin_hide (BBLIT render.c M4, hand port: the local model's draft was unusable, see modelqueue spinhide_task.md) ----
// The vortex over the burrows (two layers, ~24 and ~48 degrees per animation step, a step every other tick) turns in
// jerks and sometimes skips several steps; the twisted texture's phase is invisible, only its speed shows. So position,
// size and axis come from the engine, the angle is our own: exactly w each tick, w = the median ordinary engine step over
// ~1 s (steps 0.4..1.8 x the median) x the share of ticks with motion. Without a steady speed (new, slow, a pendulum)
// the engine's motion with the last phase offset. Only rigid translucent world objects; the centre and axis only from a
// whole ring (no gap over 70 degrees around the centre), else the remembered ones; while the ring is cut by the screen
// edge, the engine's phase. The newest step's vertices are turned in place, so the next pair takes them as its A.

/// a recorded step's camera as BBLIT's hr_cam: view = C (world - e), world = C^-1 view + e
pub struct Cam { pub c: [f64; 9], pub ci: [f64; 9], pub e: [f64; 3] }
impl Cam {
    pub fn from_words(w: &[u32; 8]) -> Option<Cam> { crate::hfrcam::decode(w).map(|(c, ci, e)| Cam { c, ci, e }) }
    pub fn world(&self, v: &[f64; 3]) -> [f64; 3] { std::array::from_fn(|r| self.ci[3 * r] * v[0] + self.ci[3 * r + 1] * v[1] + self.ci[3 * r + 2] * v[2] + self.e[r]) }
    pub fn view(&self, w: &[f64; 3]) -> [f64; 3] {
        let d = [w[0] - self.e[0], w[1] - self.e[1], w[2] - self.e[2]];
        std::array::from_fn(|r| self.c[3 * r] * d[0] + self.c[3 * r + 1] * d[1] + self.c[3 * r + 2] * d[2])
    }
}

/// one vertex of a translucent world primitive of the newest step: b = screen x, y and view z (turned in place),
/// a = its partner in the previous step (as shown), obj = its object
pub struct FxVert { pub obj: u64, pub b: [f32; 3], pub a: Option<[f32; 3]> }

const SH_HIST: usize = 32;
const SH_RING: usize = 32;
const PI: f64 = std::f64::consts::PI;

#[derive(Default, Clone)]
struct ShObj { last: u32, n: [f64; 3], c: [f64; 3], rad: f64, corr: f64, inc: [f32; SH_HIST], nfull: u32, k: usize, pos: usize, cvalid: bool }

#[derive(Default)]
struct Acc { n: u32, c: [f64; 3], cov: [f64; 6], acc: [f64; 5], nrm: [f64; 3], ctr: [f64; 3], rot: f64, ang: Vec<f32>, too_many: bool, use_: bool }

#[derive(Default)]
pub struct SpinHide { tab: HashMap<u64, ShObj>, /** objects turned by the last apply (diagnostics) */ pub turned: usize }

fn divisor(z: f64) -> f64 { if z >= 0.0 { z + 1.0 } else { -z } }
fn to_view(p: &[f32; 3], ih: f64) -> [f64; 3] { let d = divisor(p[2] as f64) * ih; [p[0] as f64 * d, p[1] as f64 * d, p[2] as f64] }
fn to_screen(v: &[f64; 3], ih: f64) -> Option<[f32; 3]> { let d = divisor(v[2]) * ih; if d < 1e-6 { None } else { Some([(v[0] / d) as f32, (v[1] / d) as f32, v[2] as f32]) } }
fn dot(a: &[f64; 3], b: &[f64; 3]) -> f64 { a[0] * b[0] + a[1] * b[1] + a[2] * b[2] }
fn cross(a: &[f64; 3], b: &[f64; 3]) -> [f64; 3] { [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]] }
fn sub(a: &[f64; 3], b: &[f64; 3]) -> [f64; 3] { [a[0] - b[0], a[1] - b[1], a[2] - b[2]] }
/// projection onto the plane normal to n
fn plane(n: &[f64; 3], r: &[f64; 3]) -> [f64; 3] { let d = dot(r, n); [r[0] - d * n[0], r[1] - d * n[1], r[2] - d * n[2]] }
/// Rodrigues: r about the unit axis n by ang
fn rot_axis(n: &[f64; 3], ang: f64, r: &[f64; 3]) -> [f64; 3] {
    let (c, s, d, x) = (ang.cos(), ang.sin(), dot(n, r), cross(n, r));
    std::array::from_fn(|k| r[k] * c + x[k] * s + n[k] * d * (1.0 - c))
}
fn wrap_pi(mut x: f64) -> f64 { while x > PI { x -= 2.0 * PI; } while x <= -PI { x += 2.0 * PI; } x }

/// symmetric 3x3 -> diagonal (eigenvalues) and eigenvector columns (Jacobi), as BBLIT eig3
fn eig3(a: &mut [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let mut v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..32 {
        let off = a[0][1].abs() + a[0][2].abs() + a[1][2].abs();
        if off <= 1e-15 * (a[0][0].abs() + a[1][1].abs() + a[2][2].abs()) { break; }
        for p in 0..2 { for q in p + 1..3 {
            if a[p][q] == 0.0 { continue; }
            let th = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
            let t = (if th >= 0.0 { 1.0 } else { -1.0 }) / (th.abs() + (th * th + 1.0).sqrt());
            let c = 1.0 / (t * t + 1.0).sqrt(); let sn = t * c;
            for k in 0..3 { let (kp, kq) = (a[k][p], a[k][q]); a[k][p] = c * kp - sn * kq; a[k][q] = sn * kp + c * kq; }
            for k in 0..3 { let (pk, qk) = (a[p][k], a[q][k]); a[p][k] = c * pk - sn * qk; a[q][k] = sn * pk + c * qk; }
            for k in 0..3 { let (kp, kq) = (v[k][p], v[k][q]); v[k][p] = c * kp - sn * kq; v[k][q] = sn * kp + c * kq; }
        } }
    }
    v
}

/// a steady speed in rad per tick (BBLIT sh_speed)
fn sh_speed(o: &ShObj) -> Option<f64> {
    if o.k < SH_HIST / 2 { return None; }
    let mut v: Vec<f32> = o.inc[..o.k].iter().copied().filter(|x| x.abs() > 0.5 * PI as f32 / 180.0).collect();
    let n = v.len();
    if n < 4 { return None; }
    for i in 1..n { let mut j = i; while j > 0 && v[j - 1] > v[j] { v.swap(j - 1, j); j -= 1; } }
    let med = v[n / 2] as f64;
    let (mut m, mut sum) = (0usize, 0f64);
    for &x in &v { let r = x as f64 / med; if (0.4..=1.8).contains(&r) { m += 1; sum += x as f64; } }
    if (m as f64) < 0.7 * n as f64 || sum.abs() < PI { return None; }
    Some(sum / m as f64 * n as f64 / o.k as f64)
}

impl SpinHide {
    /// once per new recorded step (build = its number), cameras of the previous (ka) and newest (kb) step, ih = 1 / focal
    pub fn apply(&mut self, build: u32, ka: &Cam, kb: &Cam, ih: f64, verts: &mut [FxVert]) {
        if self.tab.len() > 512 { self.tab.retain(|_, o| o.last + 2 >= build); }
        let mut acc: HashMap<u64, Acc> = HashMap::new();
        let wbs: Vec<[f64; 3]> = verts.iter().map(|v| kb.world(&to_view(&v.b, ih))).collect();
        // pass 0: the centre of all newest vertices
        for (v, wb) in verts.iter().zip(&wbs) {
            let e = acc.entry(v.obj).or_default();
            for r in 0..3 { e.c[r] += wb[r]; }
            e.n += 1;
        }
        for e in acc.values_mut() { for r in 0..3 { e.c[r] /= e.n as f64; } }
        // pass 1: covariance -> axis (the smallest), its sign as in the last tick
        for (v, wb) in verts.iter().zip(&wbs) {
            let e = acc.get_mut(&v.obj).unwrap();
            if e.n < 4 { continue; }
            let rb = sub(wb, &e.c);
            e.cov[0] += rb[0] * rb[0]; e.cov[1] += rb[0] * rb[1]; e.cov[2] += rb[0] * rb[2];
            e.cov[3] += rb[1] * rb[1]; e.cov[4] += rb[1] * rb[2]; e.cov[5] += rb[2] * rb[2];
        }
        for (obj, e) in acc.iter_mut() {
            if e.n < 4 { continue; }
            let cv = e.cov;
            let mut m = [[cv[0], cv[1], cv[2]], [cv[1], cv[3], cv[4]], [cv[2], cv[4], cv[5]]];
            let ev = eig3(&mut m);
            let mut k0 = 0;
            for k in 1..3 { if m[k][k] < m[k0][k0] { k0 = k; } }
            let o = self.tab.entry(*obj).or_default();
            let big = m[0][0].max(m[1][1]).max(m[2][2]);
            let mut n = [ev[0][k0], ev[1][k0], ev[2][k0]];
            // the vortex's outer layer is a shallow funnel (~0.06 axial share): over 0.3 there is no clear axis
            if big <= 0.0 || m[k0][k0] > 0.3 * big {
                if !(o.cvalid && o.last + 2 >= build) { e.n = 0; continue; }
                n = o.n;   // a piece at the screen edge: the axis stays
            }
            let sg = if o.last + 2 >= build { dot(&n, &o.n) } else { -n[1] };
            e.nrm = if sg < 0.0 { n.map(|x| -x) } else { n };
        }
        // pass 2: angles around the centre -> a whole ring?, radius
        for (v, wb) in verts.iter().zip(&wbs) {
            let e = acc.get_mut(&v.obj).unwrap();
            if e.n < 4 { continue; }
            let (rb, n) = (sub(wb, &e.c), e.nrm);
            let u = if n[0].abs() > 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
            let ee = plane(&n, &u);
            let el = dot(&ee, &ee).sqrt();
            let p = plane(&n, &rb);
            let pr = dot(&p, &p).sqrt();
            e.acc[4] = e.acc[4].max(pr);
            if pr <= 4.0 {
                // the fan's centre (on the axis): not on the ring
            } else if !e.too_many && e.ang.len() < SH_RING {
                let x = dot(&p, &ee) / el;
                let f = cross(&n, &ee);
                let y = dot(&p, &f) / el;
                e.ang.push(y.atan2(x) as f32);
            } else {
                e.too_many = true;
            }
        }
        for (obj, e) in acc.iter_mut() {
            if e.n < 4 { continue; }
            let o = self.tab.entry(*obj).or_default();
            if o.last + 2 < build { o.corr = 0.0; o.k = 0; o.pos = 0; o.cvalid = false; o.nfull = 0; }
            let mut ring = !e.too_many && e.ang.len() >= 6 && e.ang.len() <= SH_RING;
            if ring {
                let v = &mut e.ang;
                for i in 1..v.len() { let mut k = i; while k > 0 && v[k - 1] > v[k] { v.swap(k - 1, k); k -= 1; } }
                let mut gap = v[0] as f64 + 2.0 * PI - v[v.len() - 1] as f64;
                for i in 1..v.len() { gap = gap.max((v[i] - v[i - 1]) as f64); }
                ring = gap < 70.0 * PI / 180.0;
            }
            if ring { o.nfull = e.n; o.c = e.c; o.n = e.nrm; o.rad = e.acc[4]; o.cvalid = true; }
            o.last = build;
            if !o.cvalid { continue; }
            // what is seen lies within the remembered circle (the object did not move away)
            let p = plane(&o.n, &sub(&e.c, &o.c));
            if dot(&p, &p).sqrt() > 1.05 * o.rad { o.cvalid = false; continue; }
            e.ctr = o.c; e.nrm = o.n; e.use_ = true;
        }
        // pass 3: the angle shown A -> engine B around the centre
        for (v, wb) in verts.iter().zip(&wbs) {
            let e = acc.get_mut(&v.obj).unwrap();
            let Some(a) = v.a else { continue };
            if e.n < 4 || !e.use_ { continue; }
            let (c, n) = (e.ctr, e.nrm);
            let wa = ka.world(&to_view(&a, ih));
            let (a2, b2) = (plane(&n, &sub(&wa, &c)), plane(&n, &sub(wb, &c)));
            e.acc[0] += dot(&a2, &b2);
            e.acc[1] += dot(&n, &cross(&a2, &b2));
            e.acc[2] += dot(&a2, &a2);
            e.acc[3] += dot(&b2, &b2);
        }
        for (obj, e) in acc.iter_mut() {
            if !e.use_ { continue; }
            let o = self.tab.entry(*obj).or_default();
            let sa = e.acc[2];
            let res = sa + e.acc[3] - 2.0 * (e.acc[0] * e.acc[0] + e.acc[1] * e.acc[1]).sqrt();
            let mut c = o.corr;   // by default the engine's motion with the last phase offset
            if sa < 16.0 || res > 0.02 * sa {
                o.k = 0; o.pos = 0;   // a point or not rigid: the history starts again
            } else {
                let th = e.acc[1].atan2(e.acc[0]);   // shown A -> engine B
                o.inc[o.pos] = wrap_pi(th + o.corr) as f32;   // the engine's step A -> B
                o.pos = (o.pos + 1) % SH_HIST;
                if o.k < SH_HIST { o.k += 1; }
                if let Some(w) = sh_speed(o) { c = wrap_pi(w - th); }   // our step: shown A -> shown B = w
            }
            if e.n < o.nfull { c = 0.0; }   // cut by the screen edge: the engine's phase
            o.corr = c;
            e.rot = c;
        }
        if sim::env_var!("SPINLOG").as_deref() == Ok("2") {
            for (o, e) in &acc { let s = &self.tab.get(o); eprintln!("[spin2] obj {o:#x} n {} ang {} many {} use {} sa {:.0} res {:.1} rad {:.0} k {:?} rot {:.3} cvalid {:?}", e.n, e.ang.len(), e.too_many, e.use_, e.acc[2], e.acc[2] + e.acc[3] - 2.0 * (e.acc[0] * e.acc[0] + e.acc[1] * e.acc[1]).sqrt(), e.acc[4], s.map(|s| s.k), e.rot, s.map(|s| s.cvalid)); }
        }
        self.turned = acc.values().filter(|e| e.n >= 4 && e.use_ && e.rot != 0.0).count();
        // pass 4: turn every newest vertex of the object about the centre
        for (v, wb) in verts.iter_mut().zip(&wbs) {
            let e = &acc[&v.obj];
            if e.n < 4 || !e.use_ || e.rot == 0.0 { continue; }
            let q = rot_axis(&e.nrm, e.rot, &sub(wb, &e.ctr));
            let w = [q[0] + e.ctr[0], q[1] + e.ctr[1], q[2] + e.ctr[2]];
            if let Some(f) = to_screen(&kb.view(&w), ih) { v.b = f; }
        }
    }
}

#[cfg(test)]
mod hide_tests {
    use super::*;
    fn ident() -> Cam { Cam { c: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], ci: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], e: [0.0; 3] } }
    fn screen(ang: f64) -> [f32; 3] { let ih = 1.0 / 400.0; to_screen(&[100.0 * ang.cos(), 100.0 * ang.sin(), -500.0], ih).unwrap() }
    fn angle(s: &[f32; 3]) -> f64 { let v = to_view(s, 1.0 / 400.0); v[1].atan2(v[0]) }
    #[test]
    fn steady_spin() {
        let mut sh = SpinHide::default();
        let k = ident();
        let mut prev: Option<Vec<[f32; 3]>> = None;
        let mut engine = 0.0f64;
        let mut shown_inc = Vec::new();
        for t in 1..=80u32 {
            // the engine: 24 degrees every other tick, and once a skip of 6 steps (144 degrees)
            if t % 2 == 0 { engine += if t == 60 { 144f64 } else { 24.0 }.to_radians(); }
            let mut v: Vec<FxVert> = (0..8).map(|i| FxVert { obj: 7, b: screen(engine + i as f64 * PI / 4.0), a: prev.as_ref().map(|p| p[i]) }).collect();
            sh.apply(t, &k, &k, 1.0 / 400.0, &mut v);
            let now: Vec<[f32; 3]> = v.iter().map(|x| x.b).collect();
            if let Some(p) = &prev { shown_inc.push(wrap_pi(angle(&now[0]) - angle(&p[0])).to_degrees()); }
            // the ring keeps its size (rigid turn about the centre)
            let r = to_view(&now[3], 1.0 / 400.0); assert!(((r[0] * r[0] + r[1] * r[1]).sqrt() - 100.0).abs() < 0.5);
            prev = Some(now);
        }
        // after the history is filled, every shown step is the steady speed (12 degrees per tick), also across the skip
        let late = &shown_inc[40..];
        assert!(late.iter().all(|d| (d - 12.0).abs() < 1.5), "{late:?}");
    }
}
