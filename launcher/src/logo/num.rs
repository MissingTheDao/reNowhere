//! Small mathematics for the tracer: points, straight-line systems, single-channel pictures.
pub type P = [f64; 2];

pub fn add(a: P, b: P) -> P { [a[0] + b[0], a[1] + b[1]] }
pub fn sub(a: P, b: P) -> P { [a[0] - b[0], a[1] - b[1]] }
pub fn mul(a: P, k: f64) -> P { [a[0] * k, a[1] * k] }
pub fn len(a: P) -> f64 { a[0].hypot(a[1]) }
pub fn dot(a: P, b: P) -> f64 { a[0] * b[0] + a[1] * b[1] }
pub fn cross(a: P, b: P) -> f64 { a[0] * b[1] - a[1] * b[0] }
pub fn unit(a: P) -> P { mul(a, 1.0 / len(a).max(1e-9)) }
/// the angle from a to b, without its sign
pub fn angle(a: P, b: P) -> f64 { cross(a, b).atan2(dot(a, b)).abs() }
pub fn unit_step(v: f64) -> f64 { v.clamp(0.0, 1.0) }

/// half to even, as the weights below were found with
pub fn round(v: f64) -> i64 { v.round_ties_even() as i64 }

/// the system a x = b (row after row); None: it has no single answer
pub fn solve(a: &mut [f64], b: &mut [f64]) -> Option<()> {
    let n = b.len();
    for c in 0..n {
        let p = (c..n).max_by(|&i, &j| a[i * n + c].abs().total_cmp(&a[j * n + c].abs()))?;
        if a[p * n + c] == 0.0 || !a[p * n + c].is_finite() { return None; }
        if p != c { for k in 0..n { a.swap(p * n + k, c * n + k); } b.swap(p, c); }
        let d = 1.0 / a[c * n + c];
        for r in c + 1..n {
            let f = a[r * n + c] * d;
            if f == 0.0 { continue; }
            let (top, low) = a.split_at_mut(r * n);
            for (x, y) in low[c..n].iter_mut().zip(&top[c * n + c..c * n + n]) { *x -= f * y; }
            b[r] -= f * b[c];
        }
    }
    for c in (0..n).rev() {
        let mut v = b[c];
        for k in c + 1..n { v -= a[c * n + k] * b[k]; }
        b[c] = v / a[c * n + c];
    }
    b.iter().all(|v| v.is_finite()).then_some(())
}

/// the polynomial of this degree nearest to the points, the constant first; too few points give the smallest one
pub fn polyfit(t: &[f64], v: &[f64], deg: usize) -> Vec<f64> {
    let k = deg + 1;
    let pow: Vec<Vec<f64>> = (0..k).map(|e| t.iter().map(|x| x.powi(e as i32)).collect()).collect();
    let size: Vec<f64> = pow.iter().map(|c| c.iter().map(|x| x * x).sum::<f64>().sqrt().max(1e-12)).collect();
    let mut a = vec![0.0; k * k];
    for i in 0..k { for j in 0..k { a[i * k + j] = pow[i].iter().zip(&pow[j]).map(|(x, y)| x * y).sum::<f64>() / size[i] / size[j] + if i == j { 1e-11 } else { 0.0 }; } }
    let mut b: Vec<f64> = (0..k).map(|i| pow[i].iter().zip(v).map(|(x, y)| x * y).sum::<f64>() / size[i]).collect();
    if solve(&mut a, &mut b).is_none() { return vec![0.0; k]; }
    b.iter().zip(&size).map(|(x, s)| x / s).collect()
}

/// what share `q` of the values lies under, between two values by their distance
pub fn quantile(v: &[f64], q: f64) -> f64 {
    let mut s = v.to_vec();
    if s.is_empty() { return 0.0; }
    s.sort_by(f64::total_cmp);
    let at = q * (s.len() - 1) as f64;
    let i = at.floor() as usize;
    s[i] + (s[(i + 1).min(s.len() - 1)] - s[i]) * (at - i as f64)
}
pub fn median(v: &[f64]) -> f64 { quantile(v, 0.5) }
pub fn mean(v: impl IntoIterator<Item = f64>) -> f64 { let (mut s, mut n) = (0.0, 0.0); for x in v { s += x; n += 1.0; } if n > 0.0 { s / n } else { f64::NAN } }

/// one value for every pixel, top row first
#[derive(Clone, Debug)]
pub struct Map { pub w: usize, pub h: usize, pub v: Vec<f64> }
impl Map {
    pub fn new(w: usize, h: usize, v: f64) -> Map { Map { w, h, v: vec![v; w * h] } }
    pub fn at(&self, x: usize, y: usize) -> f64 { self.v[y * self.w + x] }
    /// the pixel a point lies in, or the nearest one of the picture
    pub fn near(&self, p: P) -> f64 { self.at((p[0].floor().max(0.0) as usize).min(self.w - 1), (p[1].floor().max(0.0) as usize).min(self.h - 1)) }
    pub fn map(&self, f: impl Fn(f64) -> f64) -> Map { Map { w: self.w, h: self.h, v: self.v.iter().map(|&x| f(x)).collect() } }
    pub fn zip(&self, o: &Map, f: impl Fn(f64, f64) -> f64) -> Map { Map { w: self.w, h: self.h, v: self.v.iter().zip(&o.v).map(|(&a, &b)| f(a, b)).collect() } }
}

pub fn bounds<'a>(p: impl IntoIterator<Item = &'a P>) -> (P, P) {
    let (mut a, mut b) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for q in p { for k in 0..2 { a[k] = a[k].min(q[k]); b[k] = b[k].max(q[k]); } }
    (a, b)
}

/// a list of jobs on a few threads; the answers in the order of the jobs
pub fn on_threads<J: Sync, R: Send>(jobs: &[J], threads: usize, f: impl Fn(&J) -> R + Sync) -> Vec<R> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let out: Vec<std::sync::Mutex<Option<R>>> = jobs.iter().map(|_| std::sync::Mutex::new(None)).collect();
    std::thread::scope(|s| {
        for _ in 0..threads.clamp(1, jobs.len().max(1)) {
            s.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(j) = jobs.get(i) else { break };
                let r = f(j);
                *out[i].lock().unwrap() = Some(r);
            });
        }
    });
    out.into_iter().map(|m| m.into_inner().unwrap().unwrap()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_system_is_solved_or_refused() {
        let (mut a, mut b) = (vec![0.0, 2.0, 1.0, 3.0], vec![4.0, 7.0]);
        solve(&mut a, &mut b).unwrap();
        assert!((b[0] - 1.0).abs() < 1e-12 && (b[1] - 2.0).abs() < 1e-12);
        assert!(solve(&mut [1.0, 1.0, 1.0, 1.0], &mut [1.0, 2.0]).is_none());
    }
    #[test]
    fn a_cubic_is_found_again() {
        let t: Vec<f64> = (0..20).map(|i| i as f64 / 19.0).collect();
        let v: Vec<f64> = t.iter().map(|x| 1.0 - 2.0 * x + 3.0 * x * x - 4.0 * x * x * x).collect();
        for (a, b) in polyfit(&t, &v, 3).iter().zip([1.0, -2.0, 3.0, -4.0]) { assert!((a - b).abs() < 1e-3, "{a} {b}"); }
        assert_eq!((quantile(&[3.0, 1.0, 2.0], 0.5), quantile(&[0.0, 10.0], 0.25)), (2.0, 2.5));
    }
}
