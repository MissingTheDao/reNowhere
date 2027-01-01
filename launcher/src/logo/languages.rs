//! The logo in the other languages. The disc's own start program holds a smaller picture of each; they are traced together, because
//! a letter that several of them show is known better from all its copies. Letters the title has are the title's own outlines.
//! French, Spanish and Dutch have a flatter upper line, one drawing in three pictures.
use super::fit::*;
use super::num::*;
use super::paint::*;
use super::shape::*;
use super::title::*;

/// in the order the start program has them
pub const PICTURES: [&str; 5] = ["en", "es", "fr", "de", "nl"];
const ORDER: [&str; 5] = ["en", "de", "es", "fr", "nl"];
const FLAT: [&str; 3] = ["fr", "es", "nl"];
/// where the one drawing of the upper line lies in those three pictures, against the first
const SHIFT: [P; 3] = [[0.0, 0.0], [1.06, 0.56], [-0.5, -0.43]];
/// size and place of the upper line to begin with: in the three, and in the German picture
const BEGIN: (f64, P) = (0.735, [56.0, 16.0]);
const GERMAN: (f64, P) = (0.7245, [59.6, 15.6]);
/// the red line's black shadow lies up to here over the big letters
const SHADOW: [f64; 2] = [7.0, -5.0];
const SOFT: f64 = 0.38;
pub const SIZE: (usize, usize) = (W, H);
const W: usize = 640;
const H: usize = 160;

/// the start program's pictures, 640 x 480 with 256 colours each, in its order; only the upper part, where the logo is
pub fn pictures(exe: &[u8]) -> Option<Vec<Pic>> {
    let head: Vec<u8> = [40u32, 640, 480, 1 | 8 << 16].iter().flat_map(|v| v.to_le_bytes()).collect();
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(i) = exe.get(at..)?.windows(16).position(|w| w == head).map(|i| i + at) {
        let n = match u32::from_le_bytes(exe.get(i + 32..i + 36)?.try_into().ok()?) { 0 => 256, n if n <= 256 => n as usize, _ => return None };
        let pal = exe.get(i + 40..i + 40 + n * 4)?;
        let px = exe.get(i + 40 + n * 4..i + 40 + n * 4 + 640 * 480)?;
        let mut p = Vec::with_capacity(W * H);
        for y in 0..H { for x in 0..W { let c = pal.get(px[(479 - y) * 640 + x] as usize * 4..)?.get(..3)?; p.push([c[2] as f64, c[1] as f64, c[0] as f64, 255.0]); } }
        out.push(Pic { w: W, h: H, px: p });
        at = i + 40;
    }
    (out.len() == PICTURES.len()).then_some(out)
}

/// finds the nearest of many points
struct Points<'a> { p: &'a [P], lo: P, nx: usize, ny: usize, cell: Vec<Vec<u32>> }
impl<'a> Points<'a> {
    const C: f64 = 4.0;
    fn new(p: &'a [P]) -> Points<'a> {
        let (lo, hi) = bounds(p);
        let (nx, ny) = (((hi[0] - lo[0]) / Self::C) as usize + 1, ((hi[1] - lo[1]) / Self::C) as usize + 1);
        let mut cell = vec![Vec::new(); nx * ny];
        for (i, q) in p.iter().enumerate() { cell[((q[1] - lo[1]) / Self::C) as usize * nx + ((q[0] - lo[0]) / Self::C) as usize].push(i as u32); }
        Points { p, lo, nx, ny, cell }
    }
    /// its distance and its number
    fn nearest(&self, q: P) -> (f64, usize) {
        let c = [((q[0] - self.lo[0]) / Self::C).floor() as i64, ((q[1] - self.lo[1]) / Self::C).floor() as i64];
        let mut best = (f64::INFINITY, 0);
        let (nx, ny) = (self.nx as i64, self.ny as i64);
        let far = [c[0], nx - 1 - c[0], c[1], ny - 1 - c[1]].iter().map(|v| v.abs()).max().unwrap();
        for r in 0..=far {
            if best.0 < ((r - 1).max(0) as f64 * Self::C).powi(2) { break; }
            for y in (c[1] - r).max(0)..=(c[1] + r).min(ny - 1) {
                let edge = (y - c[1]).abs() == r;
                let step = if edge { 1 } else { (2 * r).max(1) };
                let mut x = c[0] - r;
                while x <= c[0] + r {
                    if x >= 0 && x < nx { for &i in &self.cell[(y * nx + x) as usize] {
                        let d = sub(self.p[i as usize], q);
                        let d = dot(d, d);
                        if d < best.0 || d == best.0 && (i as usize) < best.1 { best = (d, i as usize); }
                    } }
                    x += step;
                }
            }
        }
        (best.0.sqrt(), best.1)
    }
    fn all(&self, q: &[P]) -> Vec<(f64, usize)> { q.iter().map(|&q| self.nearest(q)).collect() }
}
fn firsts(d: &[(f64, usize)]) -> Vec<f64> { d.iter().map(|d| d.0).collect() }

/// size and shift of an outline, by x and by y
#[derive(Clone, Copy, Debug)]
struct Place { s: P, t: P }
impl Place {
    fn of(&self, p: P) -> P { [p[0] * self.s[0] + self.t[0], p[1] * self.s[1] + self.t[1]] }
    fn back(&self, p: P) -> P { [(p[0] - self.t[0]) / self.s[0], (p[1] - self.t[1]) / self.s[1]] }
    fn line(&self, p: &[P]) -> Line { p.iter().map(|&q| self.of(q)).collect() }
    fn obs<'a>(&self, f: &'a Map, w: &'a Map) -> Obs<'a> { Obs { f, w, s: self.s, t: self.t } }
}

/// p shifted onto q: the shift, the mean distance both ways, and the one 95 of 100 points keep
fn meet(p: &[P], q: &[P], it: usize) -> (P, f64, f64) {
    let ((a, b), (c, d)) = (bounds(p), bounds(q));
    let mut s = mul(sub(add(c, d), add(a, b)), 0.5);
    let there = Points::new(q);
    let both = |s: P| {
        let m: Line = p.iter().map(|&x| add(x, s)).collect();
        let d = there.all(&m);
        let e = Points::new(&m).all(q);
        (m, d, e)
    };
    let avg = |v: Vec<P>| { let n = v.len() as f64; mul(v.into_iter().fold([0.0; 2], add), 1.0 / n) };
    for _ in 0..it {
        let (m, d, e) = both(s);
        let x = avg(m.iter().zip(&d).map(|(m, d)| sub(q[d.1], *m)).collect());
        let y = avg(q.iter().zip(&e).map(|(q, e)| sub(*q, m[e.1])).collect());
        s = add(s, mul(add(x, y), 0.5));
    }
    let (_, d, e) = both(s);
    let (d, e) = (firsts(&d), firsts(&e));
    (s, (mean(d.iter().copied()) + mean(e.iter().copied())) / 2.0, quantile(&d, 0.95).max(quantile(&e, 0.95)))
}

fn red_of(a: &Pic) -> Map { let d = a.channel(|p| p[0] - p[1]); let m = quantile(&d.v, 0.997).max(1.0); d.map(|v| unit_step(v / m)) }
fn lit_of(a: &Pic) -> Map { a.channel(|p| p[0].min(p[1]) / 255.0) }
fn inside_box(h: &[P], c: &[P]) -> bool { let ((a, b), (d, e)) = (bounds(h), bounds(c)); a[0] > d[0] && a[1] > d[1] && b[0] < e[0] && b[1] < e[1] }

/// the outlines of the red line that are really red inside, holes too
fn red_lines(r: &Map) -> Vec<Line> {
    contours_at(r, 0.5, 4, 8.0).into_iter().filter(|c| area(c) < 0.0 || {
        let m = cover(std::slice::from_ref(c), r.w, r.h);
        let v: Vec<f64> = m.v.iter().zip(&r.v).filter(|x| x.0.abs() > 0.95).map(|x| *x.1).collect();
        v.len() >= 3 && median(&v) > 0.85
    }).collect()
}
/// one outline for each letter: where two touch at half cover, the outlines at a higher one, if they part there
fn red_letters(r: &Map) -> (Vec<Line>, Vec<Line>) {
    let (outer, holes): (Vec<Line>, Vec<Line>) = red_lines(r).into_iter().partition(|c| area(c) > 0.0);
    let high: Vec<Vec<Line>> = [0.65, 0.8].iter().map(|&l| contours_at(r, l, 4, 8.0).into_iter().filter(|c| area(c) > 5.0).collect()).collect();
    let mut out = Vec::new();
    for o in outer {
        let m = cover(std::slice::from_ref(&o), r.w, r.h);
        let mut got = vec![o];
        for h in &high {
            let p: Vec<Line> = h.iter().filter(|c| mean(c.iter().map(|p| (m.near(*p) > 0.3) as u8 as f64)) > 0.8).cloned().collect();
            if p.len() > got.len() { got = p; }
        }
        out.append(&mut got);
    }
    (out, holes)
}

/// the place (and, if asked, the size) of one letter by its drawn pixels against the picture's; and the misfit left
fn settle_place(s: &Shape, f: &Map, we: &Map, at: Place, scale: bool) -> Option<(Place, f64)> {
    let q = s.flat(0.2);
    let (lo, hi) = bounds(&at.line(&q));
    let (x0, y0) = ((lo[0].floor() - 4.0).max(0.0) as usize, (lo[1].floor() - 4.0).max(0.0) as usize);
    let (w, h) = (((hi[0] - lo[0]) as usize + 10).min(f.w.checked_sub(x0)?), ((hi[1] - lo[1]) as usize + 10).min(f.h.checked_sub(y0)?));
    let cut = |m: &Map| -> Vec<f64> { (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| m.at(x + x0, y + y0)).collect() };
    let (want, we) = (cut(f), cut(we));
    let draw = |p: &[f64; 4]| {
        let at = Place { s: [p[0], p[1]], t: [p[2] - x0 as f64, p[3] - y0 as f64] };
        let mut c = cover(&[at.line(&q)], w, h).v;
        blur(&mut c, w, h, SOFT, &mut Vec::new());
        c
    };
    let used: &[usize] = if scale { &[2, 3, 0, 1] } else { &[2, 3] };
    let mut p = [at.s[0], at.s[1], at.t[0], at.t[1]];
    for _ in 0..8 {
        let b = draw(&p);
        let j: Vec<Vec<f64>> = used.iter().map(|&u| {
            let mut z = p;
            let e = if u > 1 { 0.03 } else { 0.002 };
            z[u] += e;
            draw(&z).iter().zip(&b).zip(&we).map(|((a, b), w)| (a - b) / e * w).collect()
        }).collect();
        let n = used.len();
        let mut a: Vec<f64> = (0..n * n).map(|i| j[i / n].iter().zip(&j[i % n]).map(|(x, y)| x * y).sum::<f64>() + if i / n == i % n { 1e-6 } else { 0.0 }).collect();
        let mut g: Vec<f64> = j.iter().map(|r| r.iter().zip(&want).zip(&b).zip(&we).map(|(((r, f), b), w)| r * (f - b) * w).sum()).collect();
        solve(&mut a, &mut g)?;
        for (&u, d) in used.iter().zip(&g) { p[u] += d; }
        if g.iter().all(|d| d.abs() < 1e-3) { break; }
    }
    let e = draw(&p).iter().zip(&want).zip(&we).map(|((a, f), w)| ((f - a) * w).powi(2)).sum();
    Some((Place { s: [p[0], p[1]], t: [p[2], p[3]] }, e))
}

/// a letter of a red line: its outline, its holes, its place in the picture
#[derive(Clone)]
struct Set { s: Shape, holes: Vec<Shape>, at: Place }
impl Set {
    fn lines(&self, step: f64) -> Vec<Line> {
        let mut v = vec![self.at.line(&self.s.flat(step))];
        v.extend(self.holes.iter().map(|h| { let mut l = self.at.line(&h.flat(step)); l.reverse(); l }));
        v
    }
}

/// one letter as a picture shows it
struct Seen { l: usize, c: Line, w: Map, holes: Vec<(Line, Map)>, known: Option<(usize, Place)>, u: f64, at: Place }

/// the red lines of all pictures (in ORDER): letters the title has are placed, new ones traced once from all their copies
fn red_sets(pics: &[&Pic], title: &[&Shape], threads: usize) -> Option<Vec<Vec<Set>>> {
    let known: Vec<Line> = title.iter().map(|s| even(&s.flat(0.3), 0.4)).collect();
    // p brought to c's box: size, shift, mean and large distance; the size must be near the line's
    let same = |p: &[P], c: &[P], u: f64| {
        let ((a, b), (d, e)) = (bounds(p), bounds(c));
        let s = [(e[0] - d[0]) / (b[0] - a[0]), (e[1] - d[1]) / (b[1] - a[1])];
        if s.iter().any(|&s| s <= u * 0.8 || s >= u * 1.3) || !(s[1] / s[0] > 0.75 && s[1] / s[0] < 1.34) { return None; }
        let (t, m, q) = meet(&p.iter().map(|p| [p[0] * s[0], p[1] * s[1]]).collect::<Line>(), c, 12);
        Some((Place { s, t }, m, q))
    };
    let each: Vec<usize> = (0..pics.len()).collect();
    let found = on_threads(&each, threads, |&l| {
        let r = red_of(pics[l]);
        let (letters, holes) = red_letters(&r);
        if letters.is_empty() || letters.len() > 40 { return None; }
        let c: Vec<Line> = letters.iter().map(|c| even(c, 0.4)).collect();
        // the size of this line's letters against the title's
        let half = |p: &[P], k: f64| -> Line { p.iter().step_by(2).map(|p| mul(*p, k)).collect() };
        let u = (0..32).map(|i| 0.46 + 0.01 * i as f64).map(|u| {
            let sum: f64 = c.iter().map(|c| {
                let (a, b) = bounds(c);
                known.iter().filter(|g| { let (d, e) = bounds(*g); (0..2).all(|k| ((e[k] - d[k]) * u - (b[k] - a[k])).abs() < 1.6) })
                    .map(|g| meet(&half(g, u), &half(c, 1.0), 4).1).fold(0.5, f64::min)
            }).sum();
            (u, sum)
        }).min_by(|a, b| a.1.total_cmp(&b.1))?.0;
        let holes: Vec<Line> = holes.into_iter().filter(|h| c.iter().any(|c| inside_box(h, c))).collect();
        let f = r.map(|v| if v < 0.05 { 0.0 } else { v });
        let all: Vec<Line> = letters.iter().chain(&holes).cloned().collect();
        let ws = nearest(&all, W, H, 1.45);
        let seen: Vec<Seen> = letters.iter().enumerate().map(|(i, c)| {
            let best = known.iter().enumerate().filter_map(|(k, g)| same(g, c, u).map(|x| (k, x))).min_by(|a, b| a.1.1.total_cmp(&b.1.1));
            let known = best.filter(|b| b.1.1 < 0.36 && b.1.2 < 0.9).and_then(|(k, x)| {
                let (at, e) = settle_place(title[k], &f, &ws[i], x.0, true)?;
                let (a, b) = bounds(c);
                (e / ((b[0] - a[0] + b[1] - a[1]) * 2.0) <= 0.12).then_some((k, at))
            });
            let mine = (0..holes.len()).filter(|&j| inside_box(&holes[j], c)).map(|j| (holes[j].clone(), ws[letters.len() + j].clone())).collect();
            Seen { l, c: c.clone(), w: ws[i].clone(), holes: mine, known, u, at: Place { s: [u; 2], t: [0.0; 2] } }
        }).collect();
        Some((f, seen))
    });
    let (mut inks, mut seen) = (Vec::new(), Vec::new());
    for f in found { let (f, s) = f?; inks.push(f); seen.extend(s); }
    let holes_of: Vec<Map> = inks.iter().map(|f| f.map(|v| 1.0 - v)).collect();
    // the same new letters together, whatever size each copy has
    let tall = |s: &Seen| { let (a, b) = bounds(&s.c); b[1] - a[1] };
    let mut new: Vec<usize> = (0..seen.len()).filter(|&i| seen[i].known.is_none()).collect();
    new.sort_by(|&a, &b| tall(&seen[b]).total_cmp(&tall(&seen[a])));
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for x in new {
        let mut best: Option<(f64, usize, Place)> = None;
        for (g, k) in groups.iter().enumerate() {
            let y = &seen[k[0]];
            if y.holes.len() != seen[x].holes.len() { continue; }
            if let Some((p, m, q)) = same(&y.c, &seen[x].c, seen[x].u / y.u) { if m < 0.4 && q < 1.1 && best.is_none_or(|b| m < b.0) { best = Some((m, g, p)); } }
        }
        match best {
            Some((_, g, p)) => { let y = seen[groups[g][0]].at; seen[x].at = Place { s: [y.s[0] * p.s[0], y.s[1] * p.s[1]], t: p.of(y.t) }; groups[g].push(x); }
            None => groups.push(vec![x]),
        }
    }
    let observe = |seen: &'_ [Seen], g: usize, q: Option<usize>| -> Vec<(usize, usize, Option<usize>)> { groups[g].iter().map(|&i| (seen[i].l, i, q)).collect() };
    let taste = Taste { pen: 0.04, kink: 0.32, short: 0.2, fine: true };
    let run = |seen: &[Seen], g: usize, q: Option<usize>, s: &Shape, kicks: usize| {
        let obs: Vec<Obs> = observe(seen, g, q).into_iter().map(|(l, i, q)| match q { None => seen[i].at.obs(&inks[l], &seen[i].w), Some(q) => seen[i].at.obs(&holes_of[l], &seen[i].holes[q].1) }).collect();
        simplify(s, &obs, SOFT, taste, kicks, kicks > 0)
    };
    let parts: Vec<(usize, Option<usize>)> = (0..groups.len()).flat_map(|g| std::iter::once((g, None)).chain((0..seen[groups[g][0]].holes.len()).map(move |q| (g, Some(q))))).collect();
    let jobs: Vec<(usize, usize)> = (0..parts.len()).flat_map(|p| (0..STARTS.len()).map(move |s| (p, s))).collect();
    let got = on_threads(&jobs, threads, |&(p, n)| {
        let (g, q) = parts[p];
        let first = &seen[groups[g][0]];
        let c: Line = match q { None => first.c.iter().map(|&x| first.at.back(x)).collect(), Some(q) => first.holes[q].0.iter().rev().map(|&x| first.at.back(x)).collect() };
        let (p, step) = resample(&c, 0.5);
        let (sig, line, curve) = STARTS[n];
        run(&seen, g, q, &model(&p, step, None, Start { sig: 0.16 * sig, line, curve })?, 0)
    });
    let mut firsts = Vec::new();
    for p in 0..parts.len() { firsts.push(jobs.iter().zip(&got).filter(|(j, _)| j.0 == p).filter_map(|(_, r)| r.as_ref()).min_by(|a, b| a.1.total_cmp(&b.1))?.0.clone()); }
    // the copies' places anew, now that the shape is known
    let place = |seen: &mut Vec<Seen>, shapes: &[Shape]| -> Option<()> {
        for (p, s) in parts.iter().zip(shapes).filter(|(p, _)| p.1.is_none()) {
            for (k, &i) in groups[p.0].iter().enumerate() { let x = &seen[i]; let at = settle_place(s, &inks[x.l], &x.w, x.at, k > 0)?.0; seen[i].at = at; }
        }
        Some(())
    };
    place(&mut seen, &firsts)?;
    let order: Vec<usize> = (0..parts.len()).collect();
    let second: Vec<Shape> = on_threads(&order, threads, |&p| {
        let mut s = firsts[p].clone();
        s.raw = s.flat(0.5);
        run(&seen, parts[p].0, parts[p].1, &s, 8).map(|r| r.0)
    }).into_iter().collect::<Option<_>>()?;
    place(&mut seen, &second)?;
    let mut out = vec![Vec::new(); pics.len()];
    for (g, k) in groups.iter().enumerate() {
        let shape = |q: Option<usize>| second[parts.iter().position(|p| *p == (g, q)).unwrap()].clone();
        let holes: Vec<Shape> = (0..seen[k[0]].holes.len()).map(|q| shape(Some(q))).collect();
        for &i in k { out[seen[i].l].push(Set { s: shape(None), holes: holes.clone(), at: seen[i].at }); }
    }
    for x in &seen { if let Some((k, at)) = x.known { out[x.l].push(Set { s: title[k].clone(), holes: Vec::new(), at }); } }
    Some(out)
}

/// x and y of a point made anew from both
type Bend = [P; 3];
fn bent(m: &Bend, p: P) -> P { [p[0] * m[0][0] + p[1] * m[1][0] + m[2][0], p[0] * m[0][1] + p[1] * m[1][1] + m[2][1]] }
/// the one that brings the points p nearest to q
fn bend_onto(p: &[P], q: &[P]) -> Option<Bend> {
    let n = p.len() as f64;
    let c = mul(p.iter().copied().fold([0.0; 2], add), 1.0 / n);
    let mut out = [[0.0; 2]; 3];
    for ax in 0..2 {
        let (mut a, mut b) = ([0.0; 9], [0.0; 3]);
        for (x, y) in p.iter().zip(q) { let v = [x[0] - c[0], x[1] - c[1], 1.0]; for i in 0..3 { for j in 0..3 { a[i * 3 + j] += v[i] * v[j]; } b[i] += v[i] * y[ax]; } }
        solve(&mut a, &mut b)?;
        out[0][ax] = b[0]; out[1][ax] = b[1]; out[2][ax] = b[2] - b[0] * c[0] - b[1] * c[1];
    }
    Some(out)
}
fn bent_shape(s: &Shape, m: &Bend) -> Shape {
    let turn = |v: P| sub(bent(m, v), m[2]);
    let (n, mut t) = (s.n(), s.clone());
    for i in 0..n {
        t.pos[i] = bent(m, s.pos[i]);
        let (o, e) = (turn(s.tout[i]), turn(s.tin[i]));
        t.tout[i] = unit(o); t.hout[i] = s.hout[i] * len(o);
        let p = (i + n - 1) % n;
        t.tin[i] = unit(e); t.hin[p] = s.hin[p] * len(e);
    }
    t
}
fn shifted(s: &Shape, d: P) -> Shape { let mut t = s.clone(); for p in &mut t.pos { *p = add(*p, d); } t.raw = t.dense(8); t }

/// the title's big letters, moved and bent to lie on a picture, one by one
fn big_fit(a: &Pic, big: &[&Shape], threads: usize) -> Option<(Vec<Shape>, Vec<Bend>)> {
    let lit = lit_of(a);
    let red: Vec<Line> = red_lines(&red_of(a)).into_iter().filter(|c| area(c) > 0.0).collect();
    let m = fill([W as f64, H as f64], &red);
    let near: Vec<bool> = dist(&red, W, H, 6.0).v.iter().zip(&m.v).map(|(d, m)| *d < 2.4 * 0.6 + 0.8 || *m > 0.3).collect();
    let lit = Map { w: W, h: H, v: lit.v.iter().zip(&near).map(|(v, n)| if *n { 0.0 } else { *v }).collect() };
    let there: Line = contours_at(&lit, 0.5, 4, 25.0).iter().filter(|c| area(c) > 40.0).flat_map(|c| even(c, 0.4)).collect();
    if there.is_empty() { return None; }
    let pts = Points::new(&there);
    let bends: Vec<Bend> = on_threads(big, threads, |s| {
        let p = s.dense(25);
        let mut best: Option<(f64, Bend)> = None;
        for dx in [-4.0, 0.0, 4.0] { for dy in [-6.0, -3.0, 0.0, 3.0] {
            let mut m: Bend = [[BEGIN.0, 0.0], [0.0, BEGIN.0], [BEGIN.1[0] + dx, BEGIN.1[1] + dy]];
            let on = |m: &Bend| pts.all(&p.iter().map(|&q| bent(m, q)).collect::<Line>());
            for _ in 0..25 {
                let d = on(&m);
                let lim = quantile(&firsts(&d), 0.88);
                let (mut a, mut b) = (Vec::new(), Vec::new());
                for (q, d) in p.iter().zip(&d) { if d.0 <= lim { a.push(*q); b.push(there[d.1]); } }
                match bend_onto(&a, &b) { Some(n) => m = n, None => break }
            }
            let det = m[0][0] * m[1][1] - m[0][1] * m[1][0];
            let e = quantile(&firsts(&on(&m)), 0.88) + if det > 0.4 && det < 1.1 { 0.0 } else { 9.0 };
            if best.as_ref().is_none_or(|b| e < b.0) { best = Some((e, m)); }
        } }
        best.map(|b| b.1)
    }).into_iter().collect::<Option<_>>()?;
    let out: Vec<Shape> = big.iter().zip(&bends).map(|(s, m)| bent_shape(s, m)).collect();
    let ws = nearest(&out.iter().map(|s| s.dense(60)).collect::<Vec<_>>(), W, H, 2.2);
    let res = out.into_iter().zip(ws).map(|(mut s, mut w)| {
        for (v, n) in w.v.iter_mut().zip(&near) { if *n { *v = 0.0; } }
        s.raw = s.dense(8);
        Some(refine(&s, &[Obs::plain(&lit, &w)], 0.25, 15, None, None)?.0)
    }).collect::<Option<_>>()?;
    Some((res, bends))
}

/// how bright a picture is where the big letters are, and where that can be trusted
fn big_field(a: &Pic, sets: &[Set]) -> (Map, Map) {
    let p: Vec<Line> = sets.iter().map(|s| s.at.line(&s.s.flat(0.2))).collect();
    let m = fill([W as f64, H as f64], &p);
    let near: Vec<bool> = dist(&p, W, H, 6.0).v.iter().zip(&m.v).map(|(d, m)| *d < 2.6 || *m > 0.2).collect();
    let mut seen = Map::new(W, H, 1.0);
    for k in 0..=8 {
        let (dx, dy) = (round(SHADOW[0] * k as f64 / 8.0), round(SHADOW[1] * k as f64 / 8.0));
        for y in 0..H as i64 { for x in 0..W as i64 { if near[(y * W as i64 + x) as usize] {
            let (x, y) = ((x + dx).rem_euclid(W as i64) as usize, (y + dy).rem_euclid(H as i64) as usize);
            seen.v[y * W + x] = 0.0;
        } } }
    }
    let lit = lit_of(a);
    let v = (0..W * H).map(|i| {
        let (l, p) = (lit.v[i], a.px[i]);
        // orange things of the picture are no letters
        if near[i] || (l > 0.25 && p[2] < 0.25 * p[0] && p[1] < 0.8 * p[0]) { 0.0 } else { l }
    }).collect();
    (Map { w: W, h: H, v }, seen)
}

/// the upper line of French, Spanish and Dutch: one outline for each letter, from all pictures that show it alike
fn big_sets(pics: [&Pic; 3], sets: [&[Set]; 3], big: &[&Shape], threads: usize) -> Option<[Vec<Shape>; 3]> {
    let n = big.len();
    let (mut own, mut bends) = (Vec::new(), Vec::new());
    for p in pics { let (s, b) = big_fit(p, big, threads)?; own.push(s); bends.push(b); }
    let field: Vec<(Map, Map)> = (0..3).map(|l| big_field(pics[l], sets[l])).collect();
    let warped: Vec<Vec<Shape>> = (0..3).map(|l| (0..n).map(|i| bent_shape(big[i], &bends[l][i])).collect()).collect();
    let times = |a: &Map, b: &Map| a.zip(b, |a, b| a * b);
    let each: Vec<(usize, usize)> = (0..3).flat_map(|l| (0..n).map(move |i| (l, i))).collect();
    for round in 0..2 {
        let lay = if round == 0 { &warped } else { &own };
        let new: Vec<Option<Shape>> = on_threads(&each, threads, |&(l, i)| {
            let (f, v) = &field[l];
            let bodies = |s: &Shape| cover(&[s.flat(0.35)], W, H).map(f64::abs);
            let mut others = Map::new(W, H, 0.0);
            for (j, x) in lay[l].iter().enumerate() { if j != i { others = others.zip(&bodies(x), |a, b| a + b); } }
            let mut best: Option<(f64, Shape)> = None;
            for m in 0..3 { for s in [&warped[m][i], &own[m][i]] {
                let s = shifted(s, sub(SHIFT[l], SHIFT[m]));
                let mut o = vec![s.dense(60)];
                o.extend(lay[l].iter().enumerate().filter(|x| x.0 != i).map(|x| x.1.dense(60)));
                let w = times(&nearest(&o, W, H, 2.2)[0], v);
                let Some((z, _, _)) = refine(&s, &[Obs::plain(f, &w)], SOFT, 15, None, None) else { continue };
                // what the letter covers but the picture does not show, and the other way round
                let (q, near) = (bodies(&z), dist(&o[..1], W, H, 4.0));
                let e: f64 = (0..W * H).filter(|&k| near.v[k] < 3.5).map(|k| (((q.v[k] + others.v[k]).clamp(0.0, 1.5) - f.v[k]) * v.v[k]).powi(2)).sum();
                if best.as_ref().is_none_or(|b| e < b.0) { best = Some((e, z)); }
            } }
            best.map(|b| b.1)
        });
        for (&(l, i), s) in each.iter().zip(new) { own[l][i] = s?; }
    }
    let near: Vec<Vec<Map>> = (0..3).map(|l| nearest(&own[l].iter().map(|s| s.dense(60)).collect::<Vec<_>>(), W, H, 2.4).iter().map(|w| times(w, &field[l].1)).collect()).collect();
    let observe = |i: usize, g: &[usize]| -> Vec<Obs> { g.iter().map(|&m| Obs { f: &field[m].0, w: &near[m][i], s: [1.0; 2], t: SHIFT[m] }).collect() };
    let attempt = |i: usize, g: &[usize]| -> Option<(f64, Shape)> {
        let obs = observe(i, g);
        let mut best: Option<(f64, Shape)> = None;
        for l in 0..3 { for s in [&warped[l][i], &own[l][i]] {
            let Some((z, _, c)) = refine(&shifted(s, mul(SHIFT[l], -1.0)), &obs, SOFT, 15, None, None) else { continue };
            if best.as_ref().is_none_or(|b| c < b.0) { best = Some((c, z)); }
        } }
        best
    };
    // which pictures show a letter alike
    const WAYS: [&[&[usize]]; 5] = [&[&[0, 1, 2]], &[&[0, 1], &[2]], &[&[0, 2], &[1]], &[&[1, 2], &[0]], &[&[0], &[1], &[2]]];
    let who: Vec<usize> = (0..n).collect();
    let mut jobs: Vec<(usize, &[usize], Shape)> = Vec::new();
    for (i, r) in on_threads(&who, threads, |&i| {
        let one: Vec<(f64, Shape)> = (0..3).map(|l| attempt(i, &[l])).collect::<Option<_>>()?;
        let mut best: Option<(f64, usize, Vec<Shape>)> = None;
        for (k, way) in WAYS.iter().enumerate() {
            let r: Vec<(f64, Shape)> = way.iter().map(|g| if g.len() == 1 { Some(one[g[0]].clone()) } else { attempt(i, g) }).collect::<Option<_>>()?;
            let c = r.iter().map(|x| x.0).sum::<f64>() + 2.0 * way.len() as f64;
            if best.as_ref().is_none_or(|b| c < b.0) { best = Some((c, k, r.into_iter().map(|x| x.1).collect())); }
        }
        best
    }).into_iter().enumerate() { let (_, k, s) = r?; for (g, s) in WAYS[k].iter().zip(s) { jobs.push((i, g, s)); } }
    let taste = Taste { pen: 0.04, kink: 0.4, short: 0.25, fine: false };
    let done = on_threads(&jobs, threads, |(i, g, s)| { let s = shifted(s, [0.0; 2]); simplify(&s, &observe(*i, g), SOFT, taste, 8, false).map(|r| r.0) });
    for ((i, g, _), s) in jobs.iter().zip(done) { let s = s?; for &l in g.iter() { own[l][*i] = shifted(&s, SHIFT[l]); } }
    // needles
    let all = |own: &[Vec<Shape>], l: usize| -> Vec<Map> { nearest(&own[l].iter().map(|s| s.dense(60)).collect::<Vec<_>>(), W, H, 2.2).iter().map(|w| times(w, &field[l].1)).collect() };
    for l in 0..3 {
        let w = all(&own, l);
        let out = on_threads(&who, threads, |&i| without_needles(&own[l][i], &[Obs::plain(&field[l].0, &w[i])]));
        for (i, s) in out.into_iter().enumerate() { own[l][i] = s?; }
    }
    // the simplest of the three versions of a letter, where the pixels allow it
    let mut out = own.clone();
    for l in 0..3 {
        let w = all(&own, l);
        for i in 0..n {
            let r: Vec<(f64, Shape)> = (0..3).map(|m| { let s = shifted(&own[m][i], sub(SHIFT[l], SHIFT[m])); Some((refine(&s, &[Obs::plain(&field[l].0, &w[i])], SOFT, 0, None, None)?.2 + s.cost(taste), s)) }).collect::<Option<_>>()?;
            let b = (0..3).min_by(|&a, &b| r[a].0.total_cmp(&r[b].0))?;
            if b != l && r[b].0 < r[l].0 - 0.1 { out[l][i] = r[b].1.clone(); }
        }
    }
    out.try_into().ok()
}

/// a corner that turns nearly all the way back is taken off if the pixels do not mind
fn without_needles(s: &Shape, obs: &[Obs]) -> Option<Shape> {
    let mut s = shifted(s, [0.0; 2]);
    for _ in 0..4 {
        let n = s.n();
        if n < 4 { break; }
        let t: Vec<f64> = (0..n).map(|k| if s.smooth[k] { 0.0 } else { s.turn(k) }).collect();
        let l: Vec<f64> = (0..n).map(|k| s.side(k)).collect();
        let mut k = (0..n).fold(0, |b, i| if t[i] > t[b] { i } else { b });
        if t[k] < 165.0 || l[(k + n - 1) % n].min(l[k]) > 6.0 {
            k = (0..n).fold(0, |b, i| if l[i] < l[b] { i } else { b });
            let m = l[k];
            if t[k] < t[(k + 1) % n] { k = (k + 1) % n; }
            if m > 1.8 || t[k] < 100.0 { break; }
        }
        let c0 = refine(&s, obs, SOFT, 0, None, None)?.2;
        let mut all: Vec<Shape> = [1, 3].iter().map(|&d| s.without(k, d)).collect();
        for next in [(k + n - 2) % (n - 1), k % (n - 1)] { for d in [1, 3] { for e in [1, 3] { all.push(s.without(k, d).without(next, e)); } } }
        let mut best: Option<(f64, Shape)> = None;
        for mut t in all {
            t.tidy();
            t.raw = t.dense(8);
            let Some((z, _, c)) = refine(&t, obs, SOFT, 15, None, None) else { continue };
            let c = c + 0.4 * (0..z.n()).filter(|&q| z.turn(q) > 140.0).count() as f64;
            if best.as_ref().is_none_or(|b| c < b.0) && !z.crosses_itself() { best = Some((c, z)); }
        }
        match best { Some((c, z)) if c <= c0 + 1.2 => s = shifted(&z, [0.0; 2]), _ => break }
    }
    Some(s)
}

/// the pale border's width in a picture, and its gaps that the picture shows closed: whole ones, and narrow slits
fn border(a: &Pic, p: &[Line]) -> Option<(f64, Vec<Line>, Vec<Line>)> {
    let (lo, hi) = bounds(p.iter().flatten());
    let (x0, y0) = ((lo[0] - 6.0).floor().max(0.0) as usize, (lo[1] - 6.0).floor().max(0.0) as usize);
    let (x1, y1) = (((hi[0] + 6.0).ceil() as usize).min(a.w), ((hi[1] + 6.0).ceil() as usize).min(a.h));
    let (w, h) = (x1.checked_sub(x0)?, y1.checked_sub(y0)?);
    let (size, at) = ([w as f64, h as f64], [x0 as f64, y0 as f64]);
    let p: Vec<Line> = p.iter().map(|l| l.iter().map(|&q| sub(q, at)).collect()).collect();
    let pale = |x: usize, y: usize| { let c = a.px[(y + y0) * a.w + x + x0]; c[0].min(c[1]).min(c[2]) / 250.0 };
    let (d, inn) = (dist(&p, w, h, 5.0), fill(size, &p));
    let band: Vec<usize> = (0..w * h).filter(|&i| inn.v[i] <= 0.02 && d.v[i] < 4.0 && d.v[i] > 0.7).collect();
    let rim = (0..28).map(|i| 1.2 + 0.05 * i as f64).map(|r| {
        let m = mask(size, 1.0, &p, r, 4.0, 8);
        let mut e: Vec<f64> = band.iter().map(|&i| (m.v[i] - pale(i % w, i / w).clamp(0.0, 1.0)).abs()).collect();
        e.sort_by(f64::total_cmp);
        (e[..(0.8 * e.len() as f64) as usize].iter().sum::<f64>(), r)
    }).min_by(|a, b| a.0.total_cmp(&b.0))?.1;
    const K: usize = 4;
    let m = mask(size, K as f64, &p, rim, 4.0, 4);
    let mut closed = Vec::new();
    for g in parts(m.w, m.h, |i| m.v[i] <= 0.5) {
        if g.len() >= 12 * K * K { continue; }
        let free = |x: usize, y: usize| m.v[y * m.w + x] <= 0.5;
        let edge = g.iter().filter(|&&i| { let (x, y) = (i % m.w, i / m.w); !(x > 0 && y > 0 && x + 1 < m.w && y + 1 < m.h && free(x - 1, y) && free(x + 1, y) && free(x, y - 1) && free(x, y + 1)) }).count();
        // closed where the picture is pale, or where the gap is a mere slit
        if mean(g.iter().map(|&i| pale(i % m.w / K, i / m.w / K))) > 0.62 || 2.0 * g.len() as f64 / edge.max(1) as f64 / (K as f64) < 0.9 { closed.extend(outlines(&g, m.w, m.h, 1.0 / K as f64, at)); }
    }
    // narrow slits: what closes when the border grows by half a point and shrinks again
    const F: usize = 2 * K;
    let wide = mask(size, F as f64, &p, rim + 0.6, 3.0, 4);
    let now = mask(size, F as f64, &p, rim, 3.0, 4);
    let r = round(0.6 * F as f64) + 1;
    let round_by: Vec<(i64, i64)> = (-r..=r).flat_map(|y| (-r..=r).map(move |x| (x, y))).filter(|(x, y)| x * x + y * y <= r * r).collect();
    let (ww, hh) = (wide.w as i64, wide.h as i64);
    let gap: Vec<bool> = (0..wide.v.len()).map(|i| now.v[i] <= 0.5 && wide.v[i] > 0.5 && {
        let (x, y) = (i as i64 % ww, i as i64 / ww);
        round_by.iter().all(|(dx, dy)| wide.v[((y + dy).rem_euclid(hh) * ww + (x + dx).rem_euclid(ww)) as usize] > 0.5)
    }).collect();
    let mut slits = Vec::new();
    for g in parts(wide.w, wide.h, |i| gap[i]) {
        // thin crumbs along the edge are no gaps
        let core = g.iter().filter(|&&i| { let (x, y) = (i % wide.w, i / wide.w); x > 1 && y > 1 && x + 2 < wide.w && y + 2 < wide.h && gap[i - 2] && gap[i + 2] && gap[i - 2 * wide.w] && gap[i + 2 * wide.w] }).count();
        if core > 4 && g.len() * 4 > F * F && mean(g.iter().map(|&i| pale(i % wide.w / F, i / wide.w / F))) > 0.55 { slits.extend(outlines(&g, wide.w, wide.h, 1.0 / F as f64, at)); }
    }
    Some((rim, closed, slits))
}

/// the other languages' logos at the title's size and in its colours
pub fn trace(pics: &[Pic], title: &Title, en: &Logo, threads: usize) -> Option<Vec<(&'static str, Logo)>> {
    let pic = |l: &str| &pics[PICTURES.iter().position(|p| *p == l).unwrap()];
    let (red, big) = (title.of(Kind::Red), title.of(Kind::Big));
    let sets = red_sets(&ORDER.map(pic), &red, threads)?;
    let of = |l: &str| &sets[ORDER.iter().position(|o| *o == l).unwrap()][..];
    let uppers = big_sets(FLAT.map(pic), FLAT.map(of), &big, threads)?;
    let langs = &ORDER[1..];
    on_threads(langs, threads, |&l| {
        let a = pic(l);
        let lines: Vec<Line> = of(l).iter().flat_map(|s| s.lines(0.1)).collect();
        let (rim, closed, slits) = border(a, &lines)?;
        let (k, t, upper, ramp) = if let Some(f) = FLAT.iter().position(|f| *f == l) {
            let now: Vec<Line> = uppers[f].iter().map(|s| s.flat(0.1)).collect();
            let ((a0, a1), (b0, b1)) = (bounds(now.iter().flatten()), bounds(en.big.iter().flatten()));
            let k = (a1[0] - a0[0]) / (b1[0] - b0[0]);
            let t = [a0[0] - b0[0] * k, a0[1] - b0[1] * k];
            let back: Vec<Line> = now.iter().map(|p| p.iter().map(|&q| mul(sub(q, t), 1.0 / k)).collect()).collect();
            // the title's run of colour, stretched to the letter's own height
            let ramp = back.iter().zip(&en.big).zip(&en.ramp).map(|((p, q), r)| {
                let ((p0, p1), (q0, q1)) = (bounds(p), bounds(q));
                (0..r.len()).map(|y| {
                    let u = ((y as f64 - p0[1]) / (p1[1] - p0[1]) * (q1[1] - q0[1]) + q0[1]).clamp(0.0, r.len() as f64 - 1.0);
                    let i = u as usize;
                    r[i] + (r[(i + 1).min(r.len() - 1)] - r[i]) * (u - i as f64)
                }).collect()
            }).collect();
            (k, t, back, ramp)
        } else {
            let k = GERMAN.0;
            let q: Line = en.big.iter().flat_map(|p| even(p, 0.5)).collect();
            let there: Line = contours_at(&lit_of(a), 0.5, 4, 25.0).iter().filter(|c| area(c) > 40.0).flat_map(|c| even(c, 0.5)).collect();
            if there.is_empty() { return None; }
            let pts = Points::new(&there);
            let mut t = GERMAN.1;
            for _ in 0..12 {
                let now: Line = q.iter().map(|&p| add(mul(p, k), t)).collect();
                let d = pts.all(&now);
                let lim = quantile(&firsts(&d), 0.8);
                let off: Line = now.iter().zip(&d).filter(|(_, d)| d.0 < lim).map(|(p, d)| sub(there[d.1], *p)).collect();
                if off.is_empty() { break; }
                t = add(t, [0, 1].map(|a| median(&off.iter().map(|o| o[a]).collect::<Vec<_>>())));
            }
            (k, t, en.big.clone(), en.ramp.clone())
        };
        let back = |v: Vec<Line>| -> Vec<Line> { v.into_iter().map(|p| p.into_iter().map(|q| mul(sub(q, t), 1.0 / k)).collect()).collect() };
        Some((l, Logo { big: upper, ramp, red: back(lines), rim: rim / k, rim_point: 3.0, patch: back(closed), slits: Some(back(slits)), ..en.clone() }))
    }).into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_grid_finds_what_a_search_finds() {
        let p: Line = (0..300).map(|i| [((i * 37) % 101) as f64 * 0.9, ((i * 53) % 97) as f64 * 0.4]).collect();
        let g = Points::new(&p);
        for i in 0..200 {
            let q = [(i * 29 % 140) as f64 - 20.0, (i * 31 % 90) as f64 - 20.0];
            let want = p.iter().enumerate().map(|(k, x)| (len(sub(*x, q)), k)).fold((f64::INFINITY, 0), |b, x| if x.0 < b.0 { x } else { b });
            assert!((g.nearest(q).0 - want.0).abs() < 1e-9, "{i}");
        }
    }
    #[test]
    fn a_program_without_the_pictures_gives_none() {
        assert!(pictures(&[]).is_none() && pictures(&[0; 100_000]).is_none());
        let mut b: Vec<u8> = [40u32, 640, 480, 1 | 8 << 16].iter().flat_map(|v| v.to_le_bytes()).collect();
        b.resize(1000, 0);
        assert!(pictures(&b).is_none(), "a picture that ends too early");
    }
    #[test]
    fn bending_is_found_again() {
        let p: Line = (0..30).map(|i| [(i * 7 % 30) as f64, (i * 11 % 17) as f64]).collect();
        let m: Bend = [[0.7, 0.1], [-0.05, 0.75], [50.0, 12.0]];
        let b = bend_onto(&p, &p.iter().map(|&q| bent(&m, q)).collect::<Line>()).unwrap();
        for i in 0..3 { for a in 0..2 { assert!((b[i][a] - m[i][a]).abs() < 1e-9); } }
    }
}
