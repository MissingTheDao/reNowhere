//! Pictures and outlines: outlines out of a picture at half cover, and filled or bordered outlines back into one.
use super::num::*;
use std::collections::HashMap;

pub type Line = Vec<P>;

/// twice the cubic weights' usual sharpness (a = -0.5), made wider by a whole factor
fn enlarge(m: &Map, z: usize) -> Map {
    if z == 1 { return m.clone(); }
    let weight = |x: f64| { let x = x.abs(); let a = -0.5; if x < 1.0 { ((a + 2.0) * x - (a + 3.0)) * x * x + 1.0 } else if x < 2.0 { (((x - 5.0) * x + 8.0) * x - 4.0) * a } else { 0.0 } };
    let taps = |n: usize| -> Vec<(usize, Vec<f64>)> {
        (0..n * z).map(|i| {
            let c = (i as f64 + 0.5) / z as f64;
            let lo = ((c - 2.0 + 0.5).max(0.0)) as usize;
            let hi = ((c + 2.0 + 0.5) as usize).min(n);
            let w: Vec<f64> = (lo..hi).map(|x| weight(x as f64 + 0.5 - c)).collect();
            let s: f64 = w.iter().sum();
            (lo, w.into_iter().map(|v| v / s).collect())
        }).collect()
    };
    let (tx, ty) = (taps(m.w), taps(m.h));
    let mut a = Map::new(m.w * z, m.h, 0.0);
    for y in 0..m.h { for (x, (lo, w)) in tx.iter().enumerate() { a.v[y * a.w + x] = w.iter().enumerate().map(|(k, v)| v * m.at(lo + k, y)).sum(); } }
    let mut b = Map::new(a.w, m.h * z, 0.0);
    for (y, (lo, w)) in ty.iter().enumerate() { for (k, v) in w.iter().enumerate() { for x in 0..a.w { b.v[y * a.w + x] += v * a.at(x, lo + k); } } }
    b
}

pub fn area(p: &[P]) -> f64 { 0.5 * (0..p.len()).map(|i| cross(p[i], p[(i + 1) % p.len()])).sum::<f64>() }
pub fn round_length(p: &[P]) -> f64 { (0..p.len()).map(|i| len(sub(p[(i + 1) % p.len()], p[i]))).sum() }

/// the outlines where the picture crosses `lev`, ink on the right hand; looked for on a grid `z` times finer
pub fn contours_at(f: &Map, lev: f64, z: usize, minlen: f64) -> Vec<Line> {
    const PAD: usize = 4;
    let mut m = Map::new(f.w + 2 * PAD, f.h + 2 * PAD, 0.0);
    for y in 0..f.h { for x in 0..f.w { m.v[(y + PAD) * m.w + x + PAD] = f.at(x, y); } }
    let g = enlarge(&m, z);
    let w = g.w;
    let ink = |i: usize| g.v[i] > lev;
    let point = |(a, b): (usize, usize)| {
        let t = (lev - g.v[a]) / (g.v[b] - g.v[a]);
        let (ya, xa, yb, xb) = ((a / w) as f64, (a % w) as f64, (b / w) as f64, (b % w) as f64);
        [(xa + t * (xb - xa) + 0.5) / z as f64 - PAD as f64, (ya + t * (yb - ya) + 0.5) / z as f64 - PAD as f64]
    };
    let (mut order, mut next) = (Vec::new(), HashMap::new());
    for y in 0..g.h - 1 { for x in 0..w - 1 {
        let c = [y * w + x, y * w + x + 1, (y + 1) * w + x + 1, (y + 1) * w + x];
        let v = c.map(ink);
        if v.iter().all(|&i| i == v[0]) { continue; }
        let inn: Vec<usize> = (0..4).filter(|&i| !v[i] && v[(i + 1) % 4]).collect();
        let edge = |k: usize| (c[k].min(c[(k + 1) % 4]), c[k].max(c[(k + 1) % 4]));
        for o in (0..4).filter(|&i| v[i] && !v[(i + 1) % 4]) {
            let i = if inn.len() == 1 { inn[0] } else { *inn.iter().min_by_key(|&&k| (k + 4 - o) % 4).unwrap() };
            order.push(edge(o));
            next.insert(edge(o), edge(i));
        }
    } }
    let mut res = Vec::new();
    for s in order {
        let (mut line, mut k) = (Vec::new(), s);
        while let Some(n) = next.remove(&k) { line.push(point(k)); k = n; }
        if line.len() > 6 && round_length(&line) > minlen { res.push(line); }
    }
    res
}
pub fn contours(f: &Map) -> Vec<Line> { contours_at(f, 0.5, 4, 6.0) }

/// points at even distances, about h apart, and how far apart they came out
pub fn resample(p: &[P], h: f64) -> (Line, f64) {
    let mut s = vec![0.0];
    for i in 0..p.len() { s.push(s[i] + len(sub(p[(i + 1) % p.len()], p[i]))); }
    let all = s[p.len()];
    let n = round(all / h).max(12) as usize;
    let mut k = 0;
    let q = (0..n).map(|i| {
        let t = all * i as f64 / n as f64;
        while k + 1 < p.len() && s[k + 1] < t { k += 1; }
        let d = s[k + 1] - s[k];
        let u = if d > 0.0 { (t - s[k]) / d } else { 0.0 };
        add(mul(p[k], 1.0 - u), mul(p[(k + 1) % p.len()], u))
    }).collect();
    (q, all / n as f64)
}
pub fn even(p: &[P], h: f64) -> Line { resample(p, h).0 }

// ---- exact cover

/// adds the signed cover of the edge a -> b to `acc`, which is one wider than the window; `settle` makes cover of it
pub fn cover_edge(acc: &mut [f64], w: usize, h: usize, a: P, b: P) {
    if a[1] == b[1] || a[1].max(b[1]) <= 0.0 || a[1].min(b[1]) >= h as f64 || a[0].min(b[0]) >= w as f64 { return; }
    let s = if b[1] > a[1] { 1.0 } else { -1.0 };
    let (a, b) = if s > 0.0 { (a, b) } else { (b, a) };
    let slope = (b[0] - a[0]) / (b[1] - a[1]);
    let (y0, y1) = (a[1].max(0.0), b[1].min(h as f64));
    let mut y = y0;
    while y < y1 {
        let row = y.floor();
        let e = (row + 1.0).min(y1);
        let (xa, xb) = (a[0] + (y - a[1]) * slope, a[0] + (e - a[1]) * slope);
        let line = &mut acc[row as usize * (w + 1)..(row as usize + 1) * (w + 1)];
        let (l, r) = (xa.min(xb), xa.max(xb));
        let all = (e - y) * s;
        let mut put = |x: f64, dy: f64| {
            let i = x.floor();
            if i < 0.0 { line[0] += dy; } else if (i as usize) < w { let f = x - i; line[i as usize] += dy * (1.0 - f); line[i as usize + 1] += dy * f; }
        };
        if l.floor() == r.floor() || r - l < 1e-12 { put((l + r) / 2.0, all); } else {
            let mut x = l;
            while x < r { let n = (x.floor() + 1.0).min(r); put((x + n) / 2.0, all * (n - x) / (r - l)); x = n; }
        }
        y = e;
    }
}
pub fn settle(acc: &[f64], w: usize, h: usize) -> Vec<f64> {
    let mut out = Vec::with_capacity(w * h);
    for y in 0..h { let mut s = 0.0; for x in 0..w { s += acc[y * (w + 1) + x]; out.push(-s); } }
    out
}
pub fn cover(lines: &[Line], w: usize, h: usize) -> Map {
    let mut acc = vec![0.0; (w + 1) * h];
    for p in lines { for i in 0..p.len() { cover_edge(&mut acc, w, h, p[i], p[(i + 1) % p.len()]); } }
    Map { w, h, v: settle(&acc, w, h) }
}

/// the picture's own softness: a bell of five pixels both ways
pub fn blur(c: &mut [f64], w: usize, h: usize, s: f64, tmp: &mut Vec<f64>) {
    let k: [f64; 5] = std::array::from_fn(|i| (-((i as f64 - 2.0).powi(2)) / (2.0 * s * s)).exp());
    let all: f64 = k.iter().sum();
    let k = k.map(|v| v / all);
    tmp.clear(); tmp.resize(w * (h + 4), 0.0);
    for y in 0..h {
        let (from, to) = (&c[y * w..(y + 1) * w], &mut tmp[(y + 2) * w..(y + 3) * w]);
        if from.iter().all(|&v| v == 0.0) { continue; }
        for x in 0..w {
            let mut v = k[2] * from[x];
            if x > 0 { v += k[1] * from[x - 1]; } if x > 1 { v += k[0] * from[x - 2]; }
            if x + 1 < w { v += k[3] * from[x + 1]; } if x + 2 < w { v += k[4] * from[x + 2]; }
            to[x] = v;
        }
    }
    for y in 0..h { for x in 0..w { let i = y * w + x; c[i] = k[0] * tmp[i] + k[1] * tmp[i + w] + k[2] * tmp[i + 2 * w] + k[3] * tmp[i + 3 * w] + k[4] * tmp[i + 4 * w]; } }
}

// ---- filled and bordered outlines on a fine grid

struct Bits { w: usize, h: usize, v: Vec<bool> }
impl Bits {
    fn span(&mut self, x0: i64, x1: i64, y: i64, on: bool) {
        if y < 0 || y >= self.h as i64 || x1 < 0 || x0 >= self.w as i64 || x1 < x0 { return; }
        let y = y as usize * self.w;
        self.v[y + x0.max(0) as usize..=y + x1.min(self.w as i64 - 1) as usize].fill(on);
    }
    /// corners on whole points; a row is filled from crossing to crossing, both ends included
    fn polygon(&mut self, p: &[P], on: bool) {
        let q: Vec<(i64, i64)> = p.iter().map(|a| (a[0] as i64, a[1] as i64)).collect();
        let (top, end) = (q.iter().map(|a| a.1).min().unwrap_or(0), q.iter().map(|a| a.1).max().unwrap_or(0));
        let mut rows: Vec<Vec<f64>> = vec![Vec::new(); (end.min(self.h as i64 - 1) - top.max(0) + 1).max(0) as usize];
        let first = top.max(0);
        for i in 0..q.len() {
            let (a, b) = (q[i], q[(i + 1) % q.len()]);
            if a.1 == b.1 { self.span(a.0.min(b.0), a.0.max(b.0), a.1, on); continue; }
            let (a, b) = if a.1 < b.1 { (a, b) } else { (b, a) };
            let d = (b.0 - a.0) as f64 / (b.1 - a.1) as f64;
            for y in a.1.max(first)..=b.1.min(self.h as i64 - 1) {
                let x = a.0 as f64 + (y - a.1) as f64 * d;
                let r = &mut rows[(y - first) as usize];
                r.push(x);
                if y == b.1 && y < end { r.push(x); }
            }
        }
        for (i, mut r) in rows.into_iter().enumerate() {
            r.sort_by(f64::total_cmp);
            for c in r.chunks_exact(2) { self.span((c[0] + 0.5).floor() as i64, (c[1] - 0.5).ceil() as i64, first + i as i64, on); }
        }
    }
    /// every edge as a band w wide on both sides, corners pointed up to the limit, else flat
    fn stroke(&mut self, p: &[P], w: f64, k: f64, miter: f64) {
        let p: Vec<P> = (0..p.len()).filter(|&i| len(sub(p[i], p[(i + p.len() - 1) % p.len()])) > 1e-6).map(|i| p[i]).collect();
        let n = p.len();
        if n < 2 { return; }
        let u: Vec<P> = (0..n).map(|i| { let d = sub(p[(i + 1) % n], p[i]); mul(d, 1.0 / len(d)) }).collect();
        let side = |u: P| [-u[1] * w, u[0] * w];
        for i in 0..n {
            let (a, b, ub, ua) = (p[i], p[(i + 1) % n], u[i], u[(i + n - 1) % n]);
            let (na, nb) = (side(ub), side(ua));
            let e = if dot(ua, ub) > 0.8 { mul(ub, 2.5 / k) } else { [0.0; 2] };
            self.polygon(&[sub(add(a, na), e), add(b, na), sub(b, na), sub(sub(a, na), e)].map(|z| mul(z, k)), true);
            let (cr, co) = (cross(ua, ub), dot(ua, ub));
            let s = if cr > 0.0 { -1.0 } else { 1.0 };
            let half = ((1.0 + co) / 2.0).max(1e-9).sqrt();
            let (q1, q2) = (add(a, mul(nb, s)), add(a, mul(na, s)));
            if cr.abs() > 1e-6 || co < 0.0 {
                if 1.0 / half < miter {
                    let d = add(nb, na);
                    let tip = add(a, mul(d, s * w / half / len(d).max(1e-9)));
                    self.polygon(&[a, q1, tip, q2].map(|z| mul(z, k)), true);
                } else { self.polygon(&[a, q1, q2].map(|z| mul(z, k)), true); }
            }
        }
    }
}

/// how much of each pixel the outlines fill, `k` pixels for one point, with a border of `w` points; `ss` fine points a pixel
pub fn mask(size: P, k: f64, lines: &[Line], w: f64, miter: f64, ss: usize) -> Map {
    let fine = |v: f64| round(v * k * ss as f64) as usize;
    let mut b = Bits { w: fine(size[0]), h: fine(size[1]), v: Vec::new() };
    b.v = vec![false; b.w * b.h];
    let kk = k * ss as f64;
    for on in [true, false] { for p in lines.iter().filter(|p| (area(p) > 0.0) == on) {
        b.polygon(&p.iter().map(|q| [q[0] * kk - 0.5, q[1] * kk - 0.5]).collect::<Line>(), on);
    } }
    if w > 0.0 { for p in lines { b.stroke(&p.iter().map(|q| [q[0] - 0.5 / kk, q[1] - 0.5 / kk]).collect::<Line>(), w, kk, miter); } }
    let mut m = Map::new(b.w / ss, b.h / ss, 0.0);
    for y in 0..m.h * ss { for x in 0..m.w * ss { if b.v[y * b.w + x] { m.v[y / ss * m.w + x / ss] += 1.0; } } }
    for v in &mut m.v { *v = (*v / (ss * ss) as f64 * 255.0).round() / 255.0; }
    m
}
pub fn fill(size: P, lines: &[Line]) -> Map { mask(size, 1.0, lines, 0.0, 4.0, 4) }

/// how far each pixel lies from the points, 1e9 beyond about `reach`
pub fn dist(lines: &[Line], w: usize, h: usize, reach: f64) -> Map {
    let mut d = Map::new(w, h, 1e9);
    for q in lines.iter().flat_map(|p| p.chunks(30)) {
        let (a, b) = bounds(q);
        let (x0, y0) = ((a[0] - reach - 1.0).floor().max(0.0) as usize, (a[1] - reach - 1.0).floor().max(0.0) as usize);
        let (x1, y1) = (((b[0] + reach + 1.0).ceil().max(0.0) as usize).min(w), ((b[1] + reach + 1.0).ceil().max(0.0) as usize).min(h));
        for y in y0..y1 { for x in x0..x1 {
            let c = [x as f64 + 0.5, y as f64 + 0.5];
            let m = q.iter().map(|p| { let e = sub(c, *p); dot(e, e) }).fold(f64::INFINITY, f64::min).sqrt();
            let v = &mut d.v[y * w + x];
            if m < *v { *v = m; }
        } }
    }
    d
}
/// every pixel belongs to the outline it lies next to: 1 there, 0 elsewhere, one picture for each outline
pub fn nearest(lines: &[Line], w: usize, h: usize, reach: f64) -> Vec<Map> {
    let each: Vec<Map> = lines.iter().map(|p| dist(std::slice::from_ref(p), w, h, reach)).collect();
    let mut out: Vec<Map> = lines.iter().map(|_| Map::new(w, h, 0.0)).collect();
    for i in 0..w * h {
        let mut best = (f64::INFINITY, 0);
        for (g, d) in each.iter().enumerate() { if d.v[i] < best.0 { best = (d.v[i], g); } }
        if best.0 < reach { out[best.1].v[i] = 1.0; }
    }
    out
}

/// the connected parts where f holds, as lists of pixels
pub fn parts(w: usize, h: usize, f: impl Fn(usize) -> bool) -> Vec<Vec<usize>> {
    let (mut seen, mut out) = (vec![false; w * h], Vec::new());
    for s in 0..w * h {
        if seen[s] || !f(s) { continue; }
        let (mut stack, mut part) = (vec![s], Vec::new());
        seen[s] = true;
        while let Some(i) = stack.pop() {
            part.push(i);
            let (x, y) = (i % w, i / w);
            let mut go = |ok: bool, j: usize| if ok && !seen[j] && f(j) { seen[j] = true; stack.push(j); };
            go(y + 1 < h, i + w); go(y > 0, i.wrapping_sub(w)); go(x + 1 < w, i + 1); go(x > 0, i.wrapping_sub(1));
        }
        out.push(part);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn square(a: f64, b: f64) -> Line { vec![[a, a], [b, a], [b, b], [a, b]] }
    #[test]
    fn a_square_covers_its_pixels() {
        let c = cover(&[square(1.5, 4.0)], 6, 6);
        assert!((c.v.iter().sum::<f64>().abs() - 6.25).abs() < 1e-9);
        assert!((c.at(1, 1).abs() - 0.25).abs() < 1e-9 && (c.at(2, 2).abs() - 1.0).abs() < 1e-9 && c.at(5, 5).abs() < 1e-9);
        let m = mask([6.0, 6.0], 1.0, &[square(1.0, 4.0)], 0.0, 4.0, 8);
        assert!((m.v.iter().sum::<f64>() - 9.0).abs() < 1.0, "{}", m.v.iter().sum::<f64>());
    }
    #[test]
    fn an_outline_is_found_in_its_picture() {
        let disc: Line = (0..90).map(|i| { let a = i as f64 * std::f64::consts::TAU / 90.0; [12.0 + 7.0 * a.cos(), 12.0 + 7.0 * a.sin()] }).collect();
        let c = contours(&cover(&[disc], 24, 24).map(f64::abs));
        assert_eq!(c.len(), 1);
        for p in &c[0] { assert!((len(sub(*p, [12.0, 12.0])) - 7.0).abs() < 0.15); }
        assert!(contours(&Map::new(24, 24, 0.0)).is_empty());
    }
    #[test]
    fn a_pixel_belongs_to_one_outline() {
        let n = nearest(&[square(2.0, 5.0), square(8.0, 11.0)], 14, 14, 4.0);
        for i in 0..14 * 14 { assert!(n[0].v[i] + n[1].v[i] <= 1.0); }
        assert_eq!((n[0].at(2, 2), n[1].at(2, 2), n[1].at(9, 9)), (1.0, 0.0, 1.0));
        assert_eq!(parts(5, 1, |i| i != 2), vec![vec![0, 1], vec![3, 4]]);
    }
}
