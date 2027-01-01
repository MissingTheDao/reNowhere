//! An outline of few lines and curves, and the changes that are tried on it.
use super::num::*;
use super::paint::Line;

/// a closed row of nodes; piece i runs from node i to the next: a line (1) or a cubic (3). A smooth node has one direction.
/// `tin`, `tout`: the direction a node is reached and left with; `hout[i]`, `hin[i]`: the two handles of piece i
#[derive(Clone, Debug, Default)]
pub struct Shape { pub deg: Vec<u8>, pub pos: Vec<P>, pub smooth: Vec<bool>, pub tin: Vec<P>, pub tout: Vec<P>, pub hin: Vec<f64>, pub hout: Vec<f64>, pub raw: Line }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Par { X, Y, Both, In, Out, HandleOut, HandleIn }

/// what the weights of an outline are: for each number in it, for a corner that hardly turns, for a very short piece;
/// `fine`: small letters with clean pixels, where short edges are real and round things must be evenly round
#[derive(Clone, Copy)]
pub struct Taste { pub pen: f64, pub kink: f64, pub short: f64, pub fine: bool }

impl Shape {
    pub fn n(&self) -> usize { self.pos.len() }
    fn next(&self, i: usize) -> usize { (i + 1) % self.n() }
    fn prev(&self, i: usize) -> usize { (i + self.n() - 1) % self.n() }
    fn span(&self, i: usize) -> f64 { len(sub(self.pos[self.next(i)], self.pos[i])) }
    fn corners(&self, i: usize) -> [P; 4] {
        let j = self.next(i);
        let (a, b) = (self.pos[i], self.pos[j]);
        [a, add(a, mul(self.tout[i], self.hout[i])), sub(b, mul(self.tin[j], self.hin[i])), b]
    }
    pub fn at(&self, i: usize, t: f64) -> P {
        if self.deg[i] == 1 { let (a, b) = (self.pos[i], self.pos[self.next(i)]); return add(a, mul(sub(b, a), t)); }
        let [a, c, d, b] = self.corners(i);
        let u = 1.0 - t;
        let w = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
        [w[0] * a[0] + w[1] * c[0] + w[2] * d[0] + w[3] * b[0], w[0] * a[1] + w[1] * c[1] + w[2] * d[1] + w[3] * b[1]]
    }
    pub fn some(&self, i: usize, n: usize) -> Line { (0..n).map(|k| self.at(i, k as f64 / (n - 1) as f64)).collect() }
    fn steps(&self, i: usize, step: f64) -> usize { (((self.span(i) + self.hout[i] + self.hin[i]) / 2.0 / step) as usize).max(4) }
    /// the points of one piece, both ends included
    pub fn piece(&self, i: usize) -> Line { if self.deg[i] == 1 { vec![self.pos[i], self.pos[self.next(i)]] } else { self.some(i, self.steps(i, 0.35) + 1) } }
    /// the whole outline in short straight steps
    pub fn flat(&self, step: f64) -> Line {
        let mut out = Vec::new();
        for i in 0..self.n() {
            if self.deg[i] == 1 { out.push(self.pos[i]); continue; }
            let k = self.steps(i, step);
            out.extend((0..k).map(|q| self.at(i, q as f64 / k as f64)));
        }
        out
    }
    /// n points on every piece
    pub fn dense(&self, n: usize) -> Line { (0..self.n()).flat_map(|i| (0..n).map(move |k| self.at(i, k as f64 / n as f64))).collect() }

    // ---- what can be moved
    pub fn params(&self) -> Vec<(Par, usize)> {
        let mut v = Vec::new();
        for i in 0..self.n() {
            v.extend([(Par::X, i), (Par::Y, i)]);
            let (ci, co) = (self.deg[self.prev(i)] == 3, self.deg[i] == 3);
            if self.smooth[i] { if ci && co { v.push((Par::Both, i)); } } else { if ci { v.push((Par::In, i)); } if co { v.push((Par::Out, i)); } }
            if co { v.extend([(Par::HandleOut, i), (Par::HandleIn, i)]); }
        }
        v
    }
    /// a smooth node beside a line takes the line's direction
    pub fn tie(&mut self) {
        let n = self.n();
        if n < 2 { return; }
        for i in 0..n { if self.smooth[i] {
            let p = self.prev(i);
            let d = if self.deg[p] == 1 { sub(self.pos[i], self.pos[p]) } else if self.deg[i] == 1 { sub(self.pos[self.next(i)], self.pos[i]) } else { continue };
            let d = unit(d);
            self.tin[i] = d; self.tout[i] = d;
        } }
    }
    pub fn moved(&self, v: &[(Par, usize)], d: &[f64]) -> Shape {
        let rot = |t: P, a: f64| { let (s, c) = a.sin_cos(); [t[0] * c - t[1] * s, t[0] * s + t[1] * c] };
        let mut t = self.clone();
        for (&(k, i), &e) in v.iter().zip(d) {
            if e == 0.0 { continue; }
            match k {
                Par::X => t.pos[i][0] += e,
                Par::Y => t.pos[i][1] += e,
                Par::Both => { let u = rot(t.tin[i], e / 4.0); t.tin[i] = u; t.tout[i] = u; }
                Par::In => t.tin[i] = rot(t.tin[i], e / 4.0),
                Par::Out => t.tout[i] = rot(t.tout[i], e / 4.0),
                Par::HandleOut => t.hout[i] = (t.hout[i] + e).max(0.15),
                Par::HandleIn => t.hin[i] = (t.hin[i] + e).max(0.15),
            }
        }
        t.tie();
        t
    }

    // ---- simpler and richer outlines
    /// the directions a piece begins and ends with
    pub fn ends(&self, i: usize) -> (P, P) { (unit(sub(self.at(i, 0.02), self.at(i, 0.0))), unit(sub(self.at(i, 1.0), self.at(i, 0.98)))) }
    fn remove(&mut self, i: usize) {
        self.pos.remove(i); self.deg.remove(i); self.smooth.remove(i); self.tin.remove(i); self.tout.remove(i); self.hin.remove(i); self.hout.remove(i);
    }
    /// node i taken out, its two pieces become one
    pub fn without(&self, i: usize, deg: u8) -> Shape {
        let (a, j) = (self.prev(i), self.next(i));
        let (t0, t1) = (self.ends(a).0, self.ends(i).1);
        let mut p = self.some(a, 9);
        p.extend(self.some(i, 9).into_iter().skip(1));
        let l: f64 = p.windows(2).map(|w| len(sub(w[1], w[0]))).sum();
        let mut t = self.clone();
        if !self.smooth[j] { t.tin[j] = t1; }
        if !self.smooth[a] { t.tout[a] = t0; }
        t.deg[a] = deg; t.hout[a] = l * 0.36; t.hin[a] = l * 0.36;
        t.remove(i);
        t
    }
    pub fn toggled(&self, i: usize, smooth: bool) -> Shape {
        let mut t = self.clone();
        t.smooth[i] = smooth;
        let (mut a, mut b) = (self.ends(self.prev(i)).1, self.ends(i).0);
        if smooth { a = unit(add(a, b)); b = a; }
        t.tin[i] = a; t.tout[i] = b;
        t
    }
    pub fn retyped(&self, i: usize, deg: u8) -> Shape {
        let (mut t, j, l) = (self.clone(), self.next(i), self.span(i));
        t.deg[i] = deg;
        if deg == 3 {
            let u = unit(sub(self.pos[j], self.pos[i]));
            t.hout[i] = l * 0.36; t.hin[i] = l * 0.36;
            if !self.smooth[i] { t.tout[i] = u; }
            if !self.smooth[j] { t.tin[j] = u; }
        }
        t
    }
    pub fn split(&self, i: usize) -> Shape {
        let u = unit(sub(self.at(i, 0.52), self.at(i, 0.48)));
        let l = if self.n() > 1 { self.span(i) } else { self.hout[i] * 3.0 };
        let mut t = self.clone();
        t.pos.insert(i + 1, self.at(i, 0.5)); t.deg.insert(i + 1, self.deg[i]); t.smooth.insert(i + 1, self.deg[i] == 3); t.tin.insert(i + 1, u); t.tout.insert(i + 1, u);
        let h = t.hin[i] / 2.0;
        t.hout[i] /= 2.0; t.hin[i] = l / 6.0; t.hout.insert(i + 1, l / 6.0); t.hin.insert(i + 1, h);
        t
    }
    /// a node between two lines is a corner
    pub fn tidy(&mut self) { for i in 0..self.n() { if self.deg[self.prev(i)] == 1 && self.deg[i] == 1 { self.smooth[i] = false; } } }
    /// k nodes from i on taken out at once
    pub fn several(&self, mut i: usize, k: usize) -> Shape { let mut s = self.clone(); for _ in 0..k { i %= s.n(); s = s.without(i, 3); } s }
    /// a point between two straight sides, instead of whatever small pieces are there
    pub fn tip(&self, mut i: usize, both: bool) -> Shape {
        let n = self.n();
        let mut t = self.clone();
        if both {
            let j = (i + 1) % n;
            let (a, b) = (self.pos[self.prev(i)], self.pos[(j + 1) % n]);
            let (u, v) = (sub(self.pos[i], a), sub(self.pos[j], b));
            let mut m = mul(add(self.pos[i], self.pos[j]), 0.5);
            // a + u s = b + v r
            let d = -cross(u, v);
            if d.abs() > 1e-3 * len(u) * len(v) { let x = add(a, mul(u, -cross(sub(b, a), v) / d)); if len(sub(x, m)) < 4.0 { m = x; } }
            t.pos[i] = m;
            t = t.without(j, 1);
            if j == 0 { i -= 1; }
        }
        let p = t.prev(i);
        t.deg[i] = 1; t.deg[p] = 1; t.smooth[i] = false;
        t
    }
    /// two straight sides and a short flat end between them
    pub fn blunt(&self, i: usize, r: f64) -> Shape {
        let mut t = self.tip(i, false);
        let p = t.pos[i];
        let (a, b) = (sub(t.pos[t.prev(i)], p), sub(t.pos[t.next(i)], p));
        t.pos.insert(i + 1, add(p, mul(b, r * 2.0 / len(b).max(1e-9)))); t.pos[i] = add(p, mul(a, r * 2.0 / len(a).max(1e-9)));
        t.deg.insert(i + 1, 1); t.smooth.insert(i + 1, false);
        let (x, y) = (t.tin[i], t.tout[i]);
        t.tin.insert(i + 1, x); t.tout.insert(i + 1, y); t.hin.insert(i + 1, 1.0); t.hout.insert(i + 1, 1.0);
        t
    }
    pub fn rounded(&self, i: usize) -> Shape { let t = if self.deg[i] == 1 { self.retyped(i, 3) } else { self.clone() }; t.toggled(i, true).toggled(self.next(i), true) }
    /// corner i becomes a small curve
    pub fn fillet(&self, i: usize, r: f64) -> Shape {
        let (p, a, b) = (self.pos[i], self.ends(self.prev(i)).1, self.ends(i).0);
        let mut t = self.clone();
        t.pos[i] = sub(p, mul(a, r)); t.pos.insert(i + 1, add(p, mul(b, r)));
        t.tin[i] = a; t.tout[i] = a; t.smooth[i] = true;
        t.smooth.insert(i + 1, true); t.tin.insert(i + 1, b); t.tout.insert(i + 1, b); t.deg.insert(i, 3);
        t.hout.insert(i, r * 0.8); t.hin.insert(i, r * 0.8);
        t
    }

    // ---- how good an outline is without its pixels
    pub fn crosses_itself(&self) -> bool {
        let p = self.flat(1.2);
        let n = p.len();
        let c = |a: P, b: P, z: P| cross(sub(b, a), sub(z, a));
        for i in 0..n { let (a, b) = (p[i], p[(i + 1) % n]); for j in i + 1..n {
            let (e, f) = (p[j], p[(j + 1) % n]);
            if c(a, b, e) * c(a, b, f) < -1e-9 && c(e, f, a) * c(e, f, b) < -1e-9 { return true; }
        } }
        false
    }
    pub fn shortest_side(&self) -> f64 { (0..self.n()).map(|i| self.span(i)).fold(f64::INFINITY, f64::min) }
    pub fn side(&self, i: usize) -> f64 { self.span(i) }
    /// how far a node turns, in degrees
    pub fn turn(&self, i: usize) -> f64 { angle(self.ends(self.prev(i)).1, self.ends(i).0).to_degrees() }
    /// the smallest radius along a curve: a very tight one is a corner in disguise
    fn tight(&self, i: usize) -> f64 {
        let slope = |q: &[P]| -> Line { let n = q.len(); (0..n).map(|k| if k == 0 { sub(q[1], q[0]) } else if k == n - 1 { sub(q[n - 1], q[n - 2]) } else { mul(sub(q[k + 1], q[k - 1]), 0.5) }).collect() };
        let d = slope(&self.some(i, 25));
        let e = slope(&d);
        1.0 / (1..24).map(|k| cross(d[k], e[k]).abs() / len(d[k]).max(1e-6).powi(3)).fold(1e-6, f64::max)
    }
    /// how strongly a curve bends at one end (1 / radius, with its sign)
    fn bend(&self, i: usize, end: bool) -> f64 {
        let [a, c, d, b] = self.corners(i);
        let (p, q, r) = if end { (b, d, c) } else { (a, c, d) };
        let (u, v) = (sub(q, p), sub(r, q));
        cross(u, v) * (2.0 / 3.0) / len(u).max(0.2).powi(3) * if end { -1.0 } else { 1.0 }
    }
    fn long(&self, i: usize, n: usize) -> f64 { self.some(i, n).windows(2).map(|w| len(sub(w[1], w[0]))).sum() }
    /// what an outline costs besides its pixels
    pub fn cost(&self, w: Taste) -> f64 {
        let (kink, fine, s) = (w.kink, w.fine, unit_step);
        let turn: Vec<f64> = (0..self.n()).map(|i| self.turn(i)).collect();
        let mut c = w.pen * self.params().len() as f64;
        for i in 0..self.n() {
            let (p, j) = (self.prev(i), self.next(i));
            let lines = self.deg[p] == 1 && self.deg[i] == 1;
            if !self.smooth[i] {
                c += kink * s(if lines { (60.0 - turn[i]) / 30.0 } else { (45.0 - turn[i]) / 25.0 });
                if lines { c += kink * s((16.0 - turn[i]) / 6.0); }   // a line broken for nothing
            }
            let flat_end = self.deg[i] == 1 && !self.smooth[i] && !self.smooth[j];
            // a short flat piece across a corner is a curve that was cut off
            if flat_end && self.n() > 3 {
                let (long, wide) = if fine { (8.0, 3.0) } else { (10.0, 4.0) };
                c += kink * s((80.0 - turn[i].max(turn[j])) / 20.0) * s((long - self.span(i)) / wide);
            }
            if self.deg[i] == 3 {
                // a curve that hardly bends is a line; one that bends all at once near an end is a line with a hook
                let (a, b) = self.ends(i);
                let (u, r) = (angle(a, b), self.tight(i));
                c += 0.5 * kink * s((30.0 - u.to_degrees()) / 15.0);
                if u < 0.9 { c += if fine { 2.0 } else { 3.0 } * kink * s((0.55 - r * u / self.long(i, 9).max(1e-9)) / 0.3) * s((0.9 - u) / 0.3); }
                if fine && self.smooth[i] && self.deg[p] == 3 { c += 0.5 * kink * s((self.bend(p, true) - self.bend(i, false)).abs() * 5.0 - 0.2); }
                c += kink * s((1.1 - r) / 0.6);
            }
            if flat_end && turn[i].min(turn[j]) > 60.0 { continue; }   // the blunt end of a notch may be short
            c += w.short * (1.0 - self.long(i, 5) / 3.0).max(0.0);
        }
        c
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    pub fn square() -> Shape {
        let pos = vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
        let d = [[1.0, 0.0], [0.0, 1.0], [-1.0, 0.0], [0.0, -1.0]];
        Shape { deg: vec![1; 4], smooth: vec![false; 4], tin: (0..4).map(|i| d[(i + 3) % 4]).collect(), tout: d.to_vec(), hin: vec![3.0; 4], hout: vec![3.0; 4], raw: pos.clone(), pos }
    }
    #[test]
    fn changes_keep_every_list_as_long() {
        let s = square();
        let all = [s.without(1, 3), s.without(0, 1), s.toggled(2, true), s.retyped(3, 3), s.split(3), s.several(3, 2), s.tip(3, true), s.tip(0, true), s.tip(1, false), s.blunt(3, 0.7), s.rounded(3), s.fillet(0, 1.6)];
        for (k, t) in all.iter().enumerate() {
            let n = t.n();
            assert!([t.deg.len(), t.smooth.len(), t.tin.len(), t.tout.len(), t.hin.len(), t.hout.len()].iter().all(|&l| l == n), "{k}");
            assert!(t.cost(Taste { pen: 0.01, kink: 0.1, short: 0.04, fine: false }).is_finite(), "{k}");
        }
        assert_eq!(all.iter().map(|t| t.n()).collect::<Vec<_>>(), [3, 3, 4, 4, 5, 2, 3, 3, 4, 5, 4, 5]);
    }
    #[test]
    fn a_square_turns_four_times_and_does_not_cross_itself() {
        let s = square();
        assert!((0..4).all(|i| (s.turn(i) - 90.0).abs() < 1e-6) && !s.crosses_itself());
        let mut t = s.clone(); t.pos.swap(1, 2);
        assert!(t.crosses_itself());
    }
}
