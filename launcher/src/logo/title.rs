//! The title's logo from the game's own texture of it: which pixel belongs to what, every letter traced, widths and colours
//! measured, and the whole drawn again at any size. Nothing of the logo is in here: no shape, no place, no colour.
use super::fit::*;
use super::num::*;
use super::paint::*;
use super::shape::*;

/// a picture as red, green, blue and cover, 0 to 255, top row first
pub struct Pic { pub w: usize, pub h: usize, pub px: Vec<[f64; 4]> }
impl Pic {
    pub fn channel(&self, f: impl Fn(&[f64; 4]) -> f64) -> Map { Map { w: self.w, h: self.h, v: self.px.iter().map(f).collect() } }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind { Red, Big, Sign }

/// one traced outline
#[derive(Clone)]
pub struct Traced { pub kind: Kind, pub s: Shape }

pub struct Title { pub all: Vec<Traced>, red: Map, bright: Map, near: Vec<bool> }
impl Title { pub fn of(&self, k: Kind) -> Vec<&Shape> { self.all.iter().filter(|t| t.kind == k).map(|t| &t.s).collect() } }

/// everything the drawing needs, in points of the texture
#[derive(Clone)]
pub struct Logo {
    pub big: Vec<Line>, pub red: Vec<Line>, pub sign: Vec<Line>,
    /// gaps in the pale border that the picture shows closed, and the narrow ones
    pub patch: Vec<Line>, pub slits: Option<Vec<Line>>,
    pub rim: f64, pub rim_point: f64, pub line: f64, pub line_point: f64, pub dark: f64,
    pub red_ink: [f64; 3], pub pale: [f64; 3], pub sign_ink: [f64; 3],
    /// each big letter's blue from top to bottom, and how its green follows from that
    pub ramp: Vec<Vec<f64>>, pub green: [f64; 2],
}

pub const STARTS: [(f64, f64, f64); 4] = [(1.0, 9.0, 20.0), (1.0, 12.0, 30.0), (1.3, 9.0, 200.0), (1.3, 30.0, 12.0)];
/// the texture's letters are this bright, the dark line round them that
const LETTER: f64 = 200.0;
const DARK: f64 = 48.0;

struct Job { f: usize, w: Map, c: Line, pen: f64, kind: Kind }

/// None: this is not the picture of a logo of this kind
pub fn trace(a: &Pic, threads: usize) -> Option<Title> {
    let (w, h) = (a.w, a.h);
    let on: Vec<bool> = a.px.iter().map(|p| p[3] > 0.0).collect();
    let seen = |v: &Map| -> Vec<f64> { v.v.iter().zip(&on).filter(|x| *x.1).map(|x| *x.0).collect() };
    let diff = a.channel(|p| p[0] - p[1]);
    let most = quantile(&seen(&diff), 0.995);
    if most < 30.0 { return None; }
    let red = diff.map(|v| { let r = unit_step(v / most); if r < 0.06 { 0.0 } else { r } });
    let bright = a.channel(|p| if p[3] > 0.0 { p[0] } else { 0.0 });
    let words = contours(&red);
    if words.is_empty() || words.len() > 60 { return None; }
    let mut jobs: Vec<Job> = nearest(&words, w, h, 4.0).into_iter().zip(&words).map(|(w, c)| Job { f: 0, w, c: c.clone(), pen: 0.006, kind: Kind::Red }).collect();
    // what is bright and not red, and not under the pale border of the red words: the big letters and the sign
    let inside = fill([w as f64, h as f64], &words);
    let near: Vec<bool> = dist(&words, w, h, 7.0).v.iter().zip(&inside.v).map(|(d, i)| *i > 0.5 || *d < 3.0).collect();
    let yellow = Map { w, h, v: bright.v.iter().zip(&on).map(|(v, o)| if *o { unit_step((v - DARK) / (LETTER - DARK)).powf(0.85) } else { 0.0 }).collect() };
    let mut letters = yellow.clone();
    for i in (0..w * h).filter(|&i| near[i]) {
        let (x, y) = ((i % w) as i64, (i / w) as i64);
        // the nearest pixel that can be seen, the first of them by rows
        let mut best = (i64::MAX, i);
        for yy in 0..h as i64 {
            if (yy - y).pow(2) >= best.0 { continue; }
            for xx in 0..w as i64 { let j = (yy * w as i64 + xx) as usize; if near[j] { continue; } let d = (yy - y).pow(2) + (xx - x).pow(2); if d < best.0 { best = (d, j); } }
        }
        letters.v[i] = yellow.v[best.1];
    }
    let vis = Map { w, h, v: near.iter().map(|&n| if n { 0.0 } else { 1.0 }).collect() };
    // a big letter has a dark line round it, the sign has none
    let (mut big, mut sign) = (Vec::new(), Vec::new());
    for c in contours(&letters) {
        let q = even(&c, 1.0);
        let n = q.len();
        let out: Line = (0..n).map(|i| { let z = sub(q[(i + 1) % n], q[(i + n - 1) % n]); add(q[i], mul([z[1], -z[0]], 1.2 / len(z).max(1e-9))) }).collect();
        let r: Vec<f64> = out.iter().filter(|p| vis.near(**p) > 0.0).map(|p| bright.near(*p)).collect();
        if r.is_empty() { continue; }
        let inn = mean(q.iter().map(|p| vis.near(*p)));
        if mean(r.iter().map(|&v| (v > 12.0) as u8 as f64)) > 0.6 && inn > 0.5 { big.push(c); } else if inn > 0.9 { sign.push(c); }
    }
    if big.is_empty() || big.len() > 60 { return None; }
    let top = quantile(&seen(&bright), 0.99);
    let pale = bright.map(|v| unit_step(v / top));
    let mut only = Map::new(w, h, 0.0);
    for c in &sign {
        let (lo, hi) = bounds(c);
        for y in (lo[1].floor() as i64 - 3).max(0) as usize..((hi[1].ceil() as usize) + 3).min(h) { for x in (lo[0].floor() as i64 - 3).max(0) as usize..((hi[0].ceil() as usize) + 3).min(w) { only.v[y * w + x] = pale.at(x, y); } }
    }
    let sign = if sign.is_empty() { Vec::new() } else { contours_at(&only, 0.5, 4, 4.0) };
    jobs.extend(nearest(&big, w, h, 4.0).into_iter().zip(&big).map(|(w, c)| Job { f: 1, w: w.zip(&vis, |a, b| a * b), c: c.clone(), pen: 0.03, kind: Kind::Big }));
    jobs.extend(nearest(&sign, w, h, 2.5).into_iter().zip(&sign).map(|(w, c)| Job { f: 2, w, c: c.clone(), pen: 0.006, kind: Kind::Sign }));
    let inks = [&red, &letters, &pale];
    let taste = |j: &Job| Taste { pen: j.pen, kink: j.pen * 10.0, short: j.pen * 7.0, fine: j.pen * 10.0 < 0.1 };
    let soft = |j: &Job| if j.kind == Kind::Big { 0.35 } else { 0.25 };
    // four first guesses; the outline that costs least goes on
    let mut first: Vec<(usize, usize)> = (0..jobs.len()).flat_map(|k| (0..STARTS.len()).map(move |s| (k, s))).collect();
    first.sort_by_key(|&(k, _)| std::cmp::Reverse(jobs[k].c.len()));
    let got = on_threads(&first, threads, |&(k, n)| {
        let (j, (sig, line, curve)) = (&jobs[k], STARTS[n]);
        let (p, step) = resample(&j.c, 0.5);
        let hid: Vec<bool> = p.iter().map(|q| j.w.near(*q) < 0.5).collect();
        let m = model(&p, step, hid.iter().any(|&h| h).then_some(&hid[..]), Start { sig: (j.pen / 0.006f64).sqrt() * 0.07 * sig, line, curve })?;
        simplify(&m, &[Obs::plain(inks[j.f], &j.w)], soft(j), taste(j), 0, false)
    });
    let mut second = Vec::new();
    for k in 0..jobs.len() {
        let b = first.iter().zip(&got).filter(|(f, _)| f.0 == k).filter_map(|(_, r)| r.as_ref()).min_by(|a, b| a.1.total_cmp(&b.1))?;
        second.push((k, b.0.clone()));
    }
    let all = on_threads(&second, threads, |(k, s)| {
        let j = &jobs[*k];
        let obs = [Obs::plain(inks[j.f], &j.w)];
        let (s, _) = simplify(s, &obs, soft(j), taste(j), 10, true)?;
        Some(Traced { kind: j.kind, s: level(&s, &obs, soft(j), j.pen)? })
    });
    Some(Title { all: all.into_iter().collect::<Option<Vec<_>>>()?, red, bright, near })
}

/// the letter's own run of colour from top to bottom: rows' means of the inside, smoothed, never turning back
fn ramp(blue: &Map, c: &Map) -> Option<Vec<f64>> {
    let rows: Vec<(f64, f64, f64)> = (0..c.h).filter_map(|y| {
        let v: Vec<f64> = (0..c.w).filter(|&x| c.at(x, y) > 0.99).map(|x| blue.at(x, y)).collect();
        (v.len() > 1).then(|| (y as f64, v.len() as f64, mean(v)))
    }).collect();
    let (a, b) = (rows.first()?.0, rows.last()?.0);
    let mut top = 0.0f64;
    Some((0..c.h).map(|y| {
        let t = (y as f64).clamp(a, b);
        let (mut m, mut v) = (vec![1e-6, 0.0, 0.0, 1e-6], vec![0.0; 2]);
        for &(r, n, x) in &rows {
            let w = n * (-((r - t) / 2.5).powi(2) / 2.0).exp();
            m[0] += w; m[1] += w * (r - t); m[2] += w * (r - t); m[3] += w * (r - t) * (r - t); v[0] += w * x; v[1] += w * x * (r - t);
        }
        let _ = solve(&mut m, &mut v);
        top = top.max(v[0].clamp(0.0, 200.0));
        top
    }).collect())
}

/// widths and colours, from the texture again
pub fn finish(t: &Title, a: &Pic) -> Option<Logo> {
    let (w, h) = (a.w, a.h);
    let size = [w as f64, h as f64];
    let flat = |k: Kind| -> Vec<Line> { t.of(k).iter().map(|s| s.flat(0.12)).collect() };
    let (red, big, sign) = (flat(Kind::Red), flat(Kind::Big), flat(Kind::Sign));
    let (by_big, by_red) = (dist(&big, w, h, 6.0), dist(&red, w, h, 4.0));
    let colour = |f: &dyn Fn(usize) -> bool, mid: bool| -> [f64; 3] {
        std::array::from_fn(|c| { let v: Vec<f64> = (0..w * h).filter(|&i| f(i)).map(|i| a.px[i][c]).collect(); if mid { median(&v) } else if v.is_empty() { 0.0 } else { mean(v) } })
    };
    // the pale border: the width that gives the texture's pixels, away from the big letters
    let want: Vec<f64> = (0..w * h).map(|i| if t.red.v[i] > 0.0 { 1.0 } else { unit_step(t.bright.v[i] / LETTER) }).collect();
    let rim = (0..14).map(|i| 1.8 + 0.1 * i as f64).map(|r| {
        let m = mask(size, 1.0, &red, r, 4.0, 8);
        (r, (0..w * h).filter(|&i| by_big.v[i] >= 5.0).map(|i| (want[i] - m.v[i]).powi(2)).sum::<f64>())
    }).min_by(|a, b| a.1.total_cmp(&b.1))?.0;
    // a gap in it that the texture does not have is closed
    const K: usize = 4;
    let m = mask(size, K as f64, &red, rim, 4.0, 4);
    let first = ((bounds(red.iter().flatten()).0[1] as i64 - 5).max(0) as usize) * K;
    let mut patch = Vec::new();
    for p in parts(m.w, m.h, |i| i / m.w >= first && m.v[i] <= 0.5) {
        let lit = mean(p.iter().map(|&i| { let j = (i / m.w / K) * w + i % m.w / K; (t.bright.v[j] > 150.0 || t.red.v[j] > 0.3) as u8 as f64 }));
        if p.len() < 12 * K * K && lit > 0.8 { patch.extend(outlines(&p, m.w, m.h, 1.0 / K as f64, [0.0; 2])); }
    }
    let inner = mask(size, 1.0, &big, 0.0, 4.0, 8);
    // the dark line: width, darkness and how far its corners reach
    let round: Vec<usize> = (0..w * h).filter(|&i| !t.near[i] && inner.v[i] < 0.02 && by_big.v[i] < 5.0).collect();
    let mut best = (f64::INFINITY, 0.0, 0.0, 0.0);
    for i in 0..10 { for point in [2.0, 3.0, 4.0, 6.0, 9.0] {
        let r = 0.8 + 0.1 * i as f64;
        let m = mask(size, 1.0, &big, r, point, 8);
        let d = |i: usize| m.v[i] - inner.v[i];
        let dark = round.iter().map(|&i| d(i) * t.bright.v[i]).sum::<f64>() / round.iter().map(|&i| d(i) * d(i)).sum::<f64>().max(1e-9);
        let e = round.iter().map(|&i| (t.bright.v[i] - dark * d(i)).powi(2)).sum::<f64>();
        if e < best.0 { best = (e, r, dark, point); }
    } }
    let blue = a.channel(|p| p[2]);
    let ramp = big.iter().map(|p| {
        let mut c = mask(size, 1.0, std::slice::from_ref(p), 0.0, 4.0, 8);
        for (v, n) in c.v.iter_mut().zip(&t.near) { if *n { *v = 0.0; } }
        ramp(&blue, &c).unwrap_or_else(|| vec![0.0; h])
    }).collect();
    let full: Vec<usize> = (0..w * h).filter(|&i| inner.v[i] > 0.99 && !t.near[i]).collect();
    let g = polyfit(&full.iter().map(|&i| a.px[i][2]).collect::<Vec<_>>(), &full.iter().map(|&i| a.px[i][1]).collect::<Vec<_>>(), 1);
    let sign_in = mask(size, 1.0, &sign, 0.0, 4.0, 8);
    Some(Logo {
        rim, rim_point: 4.0, line: best.1, dark: best.2, line_point: best.3, patch, slits: None,
        red_ink: colour(&|i| t.red.v[i] > 0.99, false), pale: colour(&|i| t.red.v[i] == 0.0 && t.bright.v[i] > 195.0 && by_red.v[i] < 2.2, true), sign_ink: colour(&|i| sign_in.v[i] > 0.99, true),
        ramp, green: [g[0], g[1]], big, red, sign,
    })
}

/// the outlines of some pixels of a picture, scaled and moved
pub fn outlines(part: &[usize], w: usize, h: usize, k: f64, at: P) -> Vec<Line> {
    let mut m = Map::new(w, h, 0.0);
    for &i in part { m.v[i] = 1.0; }
    contours_at(&m, 0.5, 1, 1.0).into_iter().map(|c| c.into_iter().map(|p| add(mul(p, k), at)).collect()).collect()
}

/// the logo on `size` points, k pixels for each: red, green, blue, cover, top row first
pub fn draw(f: &Logo, k: f64, size: P) -> (usize, usize, Vec<u8>) {
    let (w, h) = (round(size[0] * k) as usize, round(size[1] * k) as usize);
    let mut c = vec![[0.0f64; 4]; w * h];
    let mut put = |m: &Map, ink: &dyn Fn(usize) -> [f64; 3]| {
        for y in 0..h { let q = ink(y); for x in 0..w {
            let v = m.at(x, y);
            if v == 0.0 { continue; }
            let p = &mut c[y * w + x];
            for i in 0..3 { p[i] = p[i] * (1.0 - v) + v * q[i]; }
            p[3] = p[3] * (1.0 - v) + v;
        } }
    };
    put(&mask(size, k, &f.big, f.line, f.line_point, 4), &|_| [f.dark; 3]);
    for (p, r) in f.big.iter().zip(&f.ramp) {
        let ink = |y: usize| {
            let at = ((y as f64 + 0.5) / k - 0.5).clamp(0.0, r.len() as f64 - 1.0);
            let i = at as usize;
            let b = r[i] + (r[(i + 1).min(r.len() - 1)] - r[i]) * (at - i as f64);
            [LETTER, f.green[0] + f.green[1] * b, b]
        };
        put(&mask(size, k, std::slice::from_ref(p), 0.0, 4.0, 4), &ink);
    }
    let mut r = mask(size, k, &f.red, f.rim, f.rim_point, 4);
    let most = |r: &mut Map, m: Map| for (a, b) in r.v.iter_mut().zip(m.v) { *a = a.max(b); };
    if !f.patch.is_empty() { most(&mut r, mask(size, k, &f.patch, 1.0, 1.0, 4)); }
    if let Some(s) = &f.slits {
        if !s.is_empty() { most(&mut r, mask(size, k, s, 0.14, 1.0, 4)); }
        // hair-thin slits between two borders
        let n = (0.3 * k).ceil() as usize;
        r = window(&window(&r, n, f64::max), n, f64::min);
    }
    put(&r, &|_| f.pale);
    put(&mask(size, k, &f.red, 0.0, 4.0, 4), &|_| f.red_ink);
    put(&mask(size, k, &f.sign, 0.0, 4.0, 4), &|_| f.sign_ink);
    let px = c.iter().flat_map(|p| { let a = p[3].max(1e-6); [p[0] / a, p[1] / a, p[2] / a, p[3] * 255.0].map(|v| v.round_ties_even().clamp(0.0, 255.0) as u8) }).collect();
    (w, h, px)
}
/// each pixel becomes the largest (or smallest) of those up to n away
fn window(m: &Map, n: usize, f: fn(f64, f64) -> f64) -> Map {
    let mut a = m.clone();
    for y in 0..m.h { for x in 0..m.w { a.v[y * m.w + x] = (x.saturating_sub(n)..=(x + n).min(m.w - 1)).map(|i| m.at(i, y)).reduce(f).unwrap(); } }
    let mut b = a.clone();
    for y in 0..m.h { for x in 0..m.w { b.v[y * m.w + x] = (y.saturating_sub(n)..=(y + n).min(m.h - 1)).map(|i| a.at(x, i)).reduce(f).unwrap(); } }
    b
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_picture_without_a_logo_is_refused() {
        for px in [[0.0; 4], [90.0, 90.0, 90.0, 255.0], [200.0, 10.0, 10.0, 255.0]] { assert!(trace(&Pic { w: 64, h: 32, px: vec![px; 64 * 32] }, 1).is_none()); }
        assert!(trace(&Pic { w: 0, h: 0, px: vec![] }, 1).is_none());
    }
}
