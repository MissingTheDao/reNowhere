//! From the pixels of a letter to its outline: a first guess by dynamic programming, nodes and handles moved until the drawn
//! letter gives the picture's own pixels, and every simpler and richer outline tried and judged by those pixels.
use super::num::*;
use super::paint::*;
use super::shape::*;
use std::collections::HashMap;

/// one picture of a letter: how much ink each pixel has, which pixels count, and where the letter lies in it
#[derive(Clone)]
pub struct Obs<'a> { pub f: &'a Map, pub w: &'a Map, pub s: P, pub t: P }
impl<'a> Obs<'a> { pub fn plain(f: &'a Map, w: &'a Map) -> Obs<'a> { Obs { f, w, s: [1.0; 2], t: [0.0; 2] } } }

/// the numbers the first guess is made with: how far a contour point may lie off, what a line and what a curve costs
#[derive(Clone, Copy)]
pub struct Start { pub sig: f64, pub line: f64, pub curve: f64 }

/// the fewest lines and curves that lie on the contour, over all places to break it
fn segments(p: &[P], h: f64, s: Start, hid: Option<&[bool]>) -> Option<(Line, Vec<(usize, usize, usize)>, Vec<f64>)> {
    let n = p.len();
    let k = round(1.5 / h) as usize;
    let turn: Vec<f64> = (0..n).map(|i| angle(sub(p[i], p[(i + n - k % n) % n]), sub(p[(i + k) % n], p[i]))).collect();
    let st = (0..n).fold(0, |b, i| if turn[i] > turn[b] { i } else { b });
    let q: Line = (0..=n).map(|i| p[(st + i) % n]).collect();
    let w: Vec<f64> = (0..=n).map(|i| if hid.is_some_and(|h| h[(st + i) % n]) { 0.0 } else { 1.0 }).collect();
    let all = n + 1;
    let (mi, least) = (round(1.0 / h) as usize, round(2.0 / h) as usize);
    let mut cost = vec![1e18; all];
    let mut back = vec![None; all];
    cost[0] = 0.0;
    let mut m = vec![[0.0f64; 7]; all + 1];
    let mut xy = vec![[[0.0f64; 4]; 2]; all + 1];
    let mut ss = vec![0.0f64; all + 1];
    for i in 0..n {
        if cost[i] > 1e17 || i + least >= all { continue; }
        // sums from i on; entry c holds everything before point i + c
        for c in 0..all - i {
            let (t, d, ww) = (c as f64 * h, sub(q[i + c], q[i]), w[i + c]);
            let mut e = ww;
            for o in 0..7 { m[c + 1][o] = m[c][o] + e; if o < 4 { for a in 0..2 { xy[c + 1][a][o] = xy[c][a][o] + e * d[a]; } } e *= t; }
            ss[c + 1] = ss[c] + ww * dot(d, d);
        }
        for j in i + least..all {
            let l = j - i;
            let a = mi.min((l as f64 * 0.3) as usize);
            let (lo, hi) = (a, l - a + 1);
            let t = l as f64 * h;
            for (deg, pen) in [(1usize, s.line), (3, s.curve)] {
                let k = deg + 1;
                let (mut left, mut b) = (ss[hi] - ss[lo], [[0.0; 4]; 2]);
                let mut ok = true;
                for ax in 0..2 {
                    let (mut am, mut bm) = ([0.0; 16], [0.0; 4]);
                    let mut tp = [1.0; 7];
                    for e in 1..7 { tp[e] = tp[e - 1] * t; }
                    for r in 0..k { for c in 0..k { am[r * k + c] = (m[hi][r + c] - m[lo][r + c]) / tp[r + c] + if r == c { 1e-7 } else { 0.0 }; } }
                    for r in 0..k { b[ax][r] = (xy[hi][ax][r] - xy[lo][ax][r]) / tp[r]; bm[r] = b[ax][r]; }
                    ok &= solve(&mut am[..k * k], &mut bm[..k]).is_some();
                    for r in 0..k { left -= bm[r] * b[ax][r]; }
                }
                if !ok { continue; }
                let c = cost[i] + left.max(0.0) * h / (s.sig * s.sig) + pen;
                if c < cost[j] { cost[j] = c; back[j] = Some((i, deg)); }
            }
        }
    }
    let (mut seg, mut j) = (Vec::new(), n);
    while j > 0 { let (i, deg) = back[j]?; seg.push((i, j, deg)); j = i; }
    seg.reverse();
    Some((q, seg, w))
}

/// the first guess of a letter's outline; `hid`: contour points the picture does not really show
pub fn model(p: &[P], h: f64, hid: Option<&[bool]>, s: Start) -> Option<Shape> {
    let (q, seg, w) = segments(p, h, s, hid)?;
    let n = seg.len();
    let fits: Vec<([Vec<f64>; 2], f64)> = seg.iter().map(|&(i, j, deg)| {
        let a = (round(1.0 / h) as usize).min(((j - i) as f64 * 0.3) as usize);
        let all: Vec<usize> = (i + a..=j - a).collect();
        let seen: Vec<usize> = all.iter().copied().filter(|&r| w[r] > 0.5).collect();
        let r = if seen.len() > deg + 1 { seen } else { all };
        let t: Vec<f64> = r.iter().map(|&r| (r - i) as f64 / (j - i) as f64).collect();
        let c = [0, 1].map(|ax| polyfit(&t, &r.iter().map(|&r| q[r][ax]).collect::<Vec<_>>(), deg));
        (c, a as f64 / (j - i) as f64)
    }).collect();
    let state = |f: &[Vec<f64>; 2], t: f64| {
        let v = [0, 1].map(|a| f[a].iter().rev().fold(0.0, |s, c| s * t + c));
        let d = [0, 1].map(|a| f[a].iter().enumerate().skip(1).rev().fold(0.0, |s, (e, c)| s * t + e as f64 * c));
        (v, unit(d))
    };
    let mut s = Shape { deg: seg.iter().map(|s| s.2 as u8).collect(), raw: p.to_vec(), ..Default::default() };
    for i in 0..n {
        let o = (i + n - 1) % n;
        let (a, b) = (&fits[o], &fits[i]);
        let ((pa, mut ta), (pb, mut tb)) = (state(&a.0, 1.0 - a.1), state(&b.0, b.1));
        let c = q[seg[i].0];
        let smooth = n == 1 || (angle(ta, tb).to_degrees() < 22.0 && !(s.deg[o] == 1 && s.deg[i] == 1));
        let mut at = c;
        if smooth {
            let m = mul(add(state(&a.0, 1.0).0, state(&b.0, 0.0).0), 0.5);
            if len(sub(m, c)) < 0.6 { at = m; }
            let t = if s.deg[o] == 1 { ta } else if s.deg[i] == 1 { tb } else { unit(add(ta, tb)) };
            ta = t; tb = t;
        } else {
            // where the two pieces, drawn on straight, meet
            let d = -cross(ta, tb);
            if d.abs() > 0.15 {
                at = add(pa, mul(ta, -cross(sub(pb, pa), tb) / d));
                let off = sub(at, c);
                if len(off) > 2.5 { at = add(c, mul(off, 2.5 / len(off))); }
            }
        }
        s.pos.push(at); s.smooth.push(smooth); s.tin.push(ta); s.tout.push(tb);
    }
    for i in 0..n { let l = if n > 1 { s.side(i) } else { 1.0 }; s.hout.push(l / 3.0); s.hin.push(l / 3.0); }
    Some(s)
}

/// the part of one picture that is looked at
struct Window<'a> { o: &'a Obs<'a>, x0: usize, y0: usize, w: usize, h: usize, from: usize }

struct Draw<'a> { win: Vec<Window<'a>>, size: usize, sig: f64, acc: Vec<f64>, tmp: Vec<f64> }
impl Draw<'_> {
    /// the softened cover of some edges; `out` is whole, only the rows they touch are written. The rows as places in `out`
    fn lines(&mut self, edges: &[(P, P)], out: &mut [f64]) -> Vec<(usize, usize)> {
        let mut used = Vec::new();
        let (lo, hi) = edges.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), e| (a.min(e.0[1]).min(e.1[1]), b.max(e.0[1]).max(e.1[1])));
        for v in &self.win {
            let (s, t) = (v.o.s, [v.o.t[0] - v.x0 as f64, v.o.t[1] - v.y0 as f64]);
            let r0 = ((lo * s[1] + t[1]).floor() - 2.0).clamp(0.0, v.h as f64) as usize;
            let r1 = ((hi * s[1] + t[1]).ceil() + 2.0).clamp(0.0, v.h as f64) as usize;
            if r1 <= r0 { used.push((v.from, v.from)); continue; }
            let rows = r1 - r0;
            self.acc.clear(); self.acc.resize((v.w + 1) * rows, 0.0);
            let put = |p: P| [p[0] * s[0] + t[0], p[1] * s[1] + t[1] - r0 as f64];
            for &(a, b) in edges { cover_edge(&mut self.acc, v.w, rows, put(a), put(b)); }
            let c = &mut out[v.from + r0 * v.w..v.from + r1 * v.w];
            for y in 0..rows { let mut sum = 0.0; for x in 0..v.w { sum += self.acc[y * (v.w + 1) + x]; c[y * v.w + x] = if sum.abs() < 1e-13 { 0.0 } else { -sum }; } }
            if self.sig > 0.0 { blur(c, v.w, rows, self.sig, &mut self.tmp); }
            used.push((v.from + r0 * v.w, v.from + r1 * v.w));
        }
        used
    }
    fn whole(&mut self, s: &Shape) -> Vec<f64> {
        let mut out = vec![0.0; self.size];
        let e: Vec<(P, P)> = (0..s.n()).flat_map(|i| edges(s, i)).collect();
        self.lines(&e, &mut out);
        out
    }
}
fn edges(s: &Shape, i: usize) -> Vec<(P, P)> { s.piece(i).windows(2).map(|w| (w[0], w[1])).collect() }

/// the outline moved until it gives the pixels of all pictures; `free`: only these nodes move, `win`: only this part is
/// looked at. The outline, its misfit before and after
pub fn refine(s: &Shape, obs: &[Obs], sig: f64, it: usize, free: Option<&[usize]>, win: Option<(P, P)>) -> Option<(Shape, f64, f64)> {
    const WISH: f64 = 0.02;   // weak: handles a third of the span
    let (lo, hi) = win.unwrap_or_else(|| bounds(&s.raw));
    let mut from = 0;
    let wins: Vec<Window> = obs.iter().map(|o| {
        let low = |k: usize| ((lo[k] * o.s[k] + o.t[k]).floor() - 4.0).max(0.0) as usize;
        let high = |k: usize, n: usize| (((hi[k] * o.s[k] + o.t[k]).ceil() + 4.0).max(0.0) as usize).min(n);
        let (x0, y0) = (low(0), low(1));
        let (w, h) = (high(0, o.f.w).saturating_sub(x0), high(1, o.f.h).saturating_sub(y0));
        let v = Window { o, x0, y0, w, h, from };
        from += w * h;
        v
    }).collect();
    if from == 0 { return None; }
    let (mut t, mut we) = (Vec::with_capacity(from), Vec::with_capacity(from));
    for v in &wins { for y in v.y0..v.y0 + v.h { for x in v.x0..v.x0 + v.w { t.push(v.o.f.at(x, y)); we.push(v.o.w.at(x, y)); } } }
    let mut d = Draw { win: wins, size: from, sig, acc: Vec::new(), tmp: Vec::new() };
    let handles = |s: &Shape| -> Vec<f64> {
        (0..s.n()).filter(|&i| s.deg[i] == 3).flat_map(|i| { let l = if s.n() > 1 { s.side(i) } else { s.hout[i] * 3.0 }; [(s.hout[i] - l * 0.36) * WISH, (s.hin[i] - l * 0.36) * WISH] }).collect()
    };
    let misfit = |img: &[f64], s: &Shape| img.iter().zip(&t).zip(&we).map(|((a, b), w)| ((a - b) * w).powi(2)).sum::<f64>() + handles(s).iter().map(|v| v * v).sum::<f64>();
    let mut s = s.clone();
    s.tie();
    let mut img = d.whole(&s);
    let mut c0 = misfit(&img, &s);
    let first = c0;
    let mut lam = 1e-2;
    const E: f64 = 0.04;
    let mut scratch = vec![0.0; from];
    for _ in 0..it {
        let n = s.n();
        let vs: Vec<(Par, usize)> = s.params().into_iter().filter(|u| free.is_none_or(|f| f.contains(&u.1) || (u.0 == Par::HandleIn && f.contains(&((u.1 + 1) % n))))).collect();
        let hs = handles(&s);
        let k = vs.len();
        // what each number changes: runs of pixels, and the handles' wishes
        let rows: Vec<(Vec<(usize, Vec<f64>)>, Vec<f64>)> = vs.iter().map(|u| {
            let m = s.moved(&[*u], &[E]);
            let mut idx: Vec<usize> = (0..5).map(|j| (u.1 + n * 2 + j - 2) % n).collect();
            idx.sort(); idx.dedup();
            let mut e: Vec<(P, P)> = idx.iter().flat_map(|&i| edges(&m, i)).collect();
            e.extend(idx.iter().flat_map(|&i| edges(&s, i)).map(|(a, b)| (b, a)));
            let used = d.lines(&e, &mut scratch);
            let runs = used.into_iter().map(|(a, b)| (a, (a..b).map(|i| scratch[i] / E * we[i]).collect())).collect();
            (runs, handles(&m).iter().zip(&hs).map(|(a, b)| (a - b) / E).collect())
        }).collect();
        let r: Vec<f64> = t.iter().zip(&img).zip(&we).map(|((a, b), w)| (a - b) * w).collect();
        let mut a = vec![0.0; k * k];
        let mut g = vec![0.0; k];
        for i in 0..k {
            let (p, q) = &rows[i];
            g[i] = p.iter().map(|(at, v)| v.iter().zip(&r[*at..]).map(|(x, y)| x * y).sum::<f64>()).sum::<f64>() - q.iter().zip(&hs).map(|(x, y)| x * y).sum::<f64>();
            for j in i..k {
                let (p2, q2) = &rows[j];
                let mut v: f64 = q.iter().zip(q2).map(|(x, y)| x * y).sum();
                for ((a0, x), (b0, y)) in p.iter().zip(p2) {
                    let (lo, hi) = ((*a0).max(*b0), (a0 + x.len()).min(b0 + y.len()));
                    if lo < hi { v += x[lo - a0..hi - a0].iter().zip(&y[lo - b0..hi - b0]).map(|(x, y)| x * y).sum::<f64>(); }
                }
                a[i * k + j] = v; a[j * k + i] = v;
            }
        }
        let (mut better, mut done) = (false, false);
        for _ in 0..6 {
            let (mut m, mut x) = (a.clone(), g.clone());
            for i in 0..k { m[i * k + i] += lam; }
            solve(&mut m, &mut x)?;
            for v in &mut x { *v = v.clamp(-0.5, 0.5); }
            let new = s.moved(&vs, &x);
            let im = d.whole(&new);
            let c = misfit(&im, &new);
            if c < c0 { done = c0 - c < 1e-4 * c0; s = new; img = im; c0 = c; lam = (lam * 0.3f64).max(1e-4); better = true; break; }
            lam *= 5.0;
        }
        if !better || done { break; }
    }
    Some((s, first, c0))
}

type Key = (usize, u8, usize, Vec<i64>);
struct Search<'a> { obs: &'a [Obs<'a>], sig: f64, taste: Taste, memo: HashMap<Key, f64> }

#[derive(Clone, Copy)]
enum Change { Out(u8), Two, Three, TipBoth, Blunt, Tip, Smooth, Type, Round, Fillet, Split }
impl Change {
    fn of(self, s: &Shape, i: usize) -> Shape {
        match self {
            Change::Out(d) => s.without(i, d), Change::Two => s.several(i, 2), Change::Three => s.several(i, 3),
            Change::TipBoth => s.tip(i, true), Change::Tip => s.tip(i, false), Change::Blunt => s.blunt(i, 0.7),
            Change::Smooth => s.toggled(i, !s.smooth[i]), Change::Type => s.retyped(i, 4 - s.deg[i]),
            Change::Round => s.rounded(i), Change::Fillet => s.fillet(i, 1.6), Change::Split => s.split(i),
        }
    }
    fn id(self) -> u8 { match self { Change::Out(d) => d, Change::Two => 4, Change::Three => 5, Change::TipBoth => 6, Change::Blunt => 7, Change::Tip => 8, Change::Smooth => 9, Change::Type => 10, Change::Round => 11, Change::Fillet => 12, Change::Split => 13 } }
}
/// a change, the node it is made at, and the node round which everything may settle again
type Move = (Change, usize, usize);

impl Search<'_> {
    fn whole(&self, s: &Shape, it: usize) -> Option<(Shape, f64)> { let (z, _, c) = refine(s, self.obs, self.sig, it, None, None)?; let c = c + z.cost(self.taste); Some((z, c)) }
    fn local(&self, s: &Shape, mut t: Shape, i: usize, it: usize) -> Option<(Shape, f64)> {
        t.tidy();
        let n = t.n();
        let mut near: Vec<usize> = (0..6).map(|j| (i + 2 * n + j - 2) % n).collect();
        near.sort(); near.dedup();
        let (mut lo, mut hi) = bounds(&near.iter().flat_map(|&j| [(j + n - 1) % n, j]).flat_map(|j| t.some(j, 7)).collect::<Line>());
        for k in 0..2 { lo[k] -= 0.5; hi[k] += 0.5; }
        let before = refine(s, self.obs, self.sig, 0, None, Some((lo, hi)))?.2;
        let (z, _, after) = refine(&t, self.obs, self.sig, it, (near.len() < n).then_some(&near[..]), Some((lo, hi)))?;
        if z.n() < 2 || z.shortest_side() < 0.35 || z.crosses_itself() { return None; }
        let g = after - before + z.cost(self.taste) - s.cost(self.taste);
        Some((z, g))
    }
    fn moves(s: &Shape) -> Vec<Move> {
        let (n, mut c) = (s.n(), Vec::new());
        for i in 0..n {
            let p = (i + n - 1) % n;
            if n > 2 { c.extend([(Change::Out(1), i, p), (Change::Out(3), i, p)]); }
            if n > 3 { c.push((Change::Two, i, p)); }
            if n > 5 { c.extend([(Change::Three, i, i), (Change::TipBoth, i, i)]); }
            if n > 3 && !s.smooth[i] && s.turn(i) > 110.0 { c.push((Change::Blunt, i, i)); }
            if n > 3 && s.deg[p] + s.deg[i] > 2 { c.push((Change::Tip, i, i)); }
            if (s.deg[i] == 3 || s.deg[p] == 3) && n > 1 { c.push((Change::Smooth, i, i)); }
            if n > 2 || s.deg[i] == 1 { c.push((Change::Type, i, i)); }
            if n > 2 && !(s.smooth[i] && s.smooth[(i + 1) % n]) { c.push((Change::Round, i, i)); }
            if n > 2 && !s.smooth[i] { c.push((Change::Fillet, i, i)); }
            c.push((Change::Split, i, i));
        }
        c
    }
    /// what a change gives. It depends only on the neighbourhood, so it is remembered
    fn look(&mut self, s: &Shape, m: &Move, it: usize) -> f64 {
        let n = s.n();
        let who: Vec<usize> = if n > 10 { (0..10).map(|j| (m.2 + n + j - 4) % n).collect() } else { (0..n).collect() };
        let fine = |v: f64| (v * 1000.0).round() as i64;
        let key = (it, m.0.id(), if n <= 10 { m.2 } else { n }, who.iter().flat_map(|&j| {
            [s.pos[j][0], s.pos[j][1], s.tin[j][0], s.tin[j][1], s.tout[j][0], s.tout[j][1], s.hin[j], s.hout[j], s.smooth[j] as u8 as f64, s.deg[j] as f64].map(fine)
        }).collect());
        if let Some(v) = self.memo.get(&key) { return *v; }
        let v = self.local(s, m.0.of(s, m.1), m.2, it).map_or(1e9, |r| r.1);
        self.memo.insert(key, v);
        v
    }
    /// the changes, all of them by a quick look and the best eight by a longer one
    fn best(&mut self, s: &Shape, only: Option<usize>) -> (Vec<Move>, Vec<(f64, usize)>, Vec<(f64, usize)>) {
        let mut c = Self::moves(s);
        let n = s.n();
        if let Some(o) = only { let o = o % n; c.retain(|m| ((m.2 + n - o) % n).min((o + n - m.2) % n) <= 4); }
        let sorted = |mut v: Vec<(f64, usize)>| { v.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1))); v };
        let quick = sorted(c.iter().enumerate().map(|(u, m)| (self.look(s, m, 2), u)).collect());
        let full = sorted(quick.iter().take(8).filter(|q| q.0 < 0.15).map(|q| (self.look(s, &c[q.1], 6), q.1)).collect());
        (c, quick, full)
    }
    fn down(&mut self, mut s: Shape, mut c: f64, rounds: usize, mut only: Option<usize>) -> (Shape, f64) {
        for _ in 0..rounds {
            let (m, _, full) = self.best(&s, only);
            let Some(&(g, u)) = full.first() else { break };
            if g > -2e-3 { break; }
            let Some((z, g)) = self.local(&s, m[u].0.of(&s, m[u].1), m[u].2, 6) else { break };
            s = z; c += g;
            only = only.map(|_| m[u].2);
        }
        (s, c)
    }
}

/// as few pieces as the pixels allow. `kicks`: so many steps uphill are tried when nothing gets better any more, to get out of
/// small dead ends; 0: none. `keep`: the outline that comes in is good, and stays when moving it makes it dearer. The outline and
/// what it costs
pub fn simplify(s: &Shape, obs: &[Obs], sig: f64, taste: Taste, kicks: usize, keep: bool) -> Option<(Shape, f64)> {
    let mut q = Search { obs, sig, taste, memo: HashMap::new() };
    let (mut s, mut c) = {
        let new = q.whole(s, 12)?;
        match (s.n() > 1 && keep).then(|| q.whole(s, 0)).flatten() { Some(old) if old.1 <= new.1 => old, _ => new }
    };
    for _ in 0..8 {
        (s, c) = q.down(s, c, 150, None);
        if let Some((z, e)) = q.whole(&s, 12) { if e < c - 1e-4 && !z.crosses_itself() { s = z; c = e; } }
        if kicks == 0 { break; }
        let (m, quick, _) = q.best(&s, None);
        let mut won: Option<(Shape, f64)> = None;
        for &(e, u) in quick.iter().take(kicks) {
            if e > 4.0 * taste.kink { break; }
            let Some((z, g)) = q.local(&s, m[u].0.of(&s, m[u].1), m[u].2, 6) else { continue };
            let (z, e) = q.down(z, c + g, 4, Some(m[u].2));
            if e < c - 3e-3 && won.as_ref().is_none_or(|w| e < w.1) { won = Some((z, e)); }
        }
        match won { Some(w) => (s, c) = w, None => break }
    }
    Some((s, c))
}

/// lines that are all but level or upright are made so, if the pixels do not object
pub fn level(s: &Shape, obs: &[Obs], sig: f64, pen: f64) -> Option<Shape> {
    let (mut s, _, mut c) = refine(s, obs, sig, 0, None, None)?;
    for i in 0..s.n() {
        let j = (i + 1) % s.n();
        let d = sub(s.pos[j], s.pos[i]).map(f64::abs);
        if s.deg[i] != 1 || len(d) < 3.0 { continue; }
        for ax in 0..2 {
            if d[ax] > 0.0 && d[ax] < 2f64.to_radians().tan() * d[1 - ax] {
                let mut t = s.clone();
                let m = (s.pos[i][ax] + s.pos[j][ax]) / 2.0;
                t.pos[i][ax] = m; t.pos[j][ax] = m;
                t.tie();
                let e = refine(&t, obs, sig, 0, None, None)?.2;
                if e < c + pen * 3.0 { s = t; c = e; }
            }
        }
    }
    Some(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    /// a letter that is none: a bar with a round end, drawn and found again
    #[test]
    fn an_outline_is_found_again_from_its_pixels() {
        let mut want: Line = vec![[5.3, 6.2], [24.0, 6.2]];
        want.extend((0..=40).map(|i| { let a = (i as f64 / 40.0 - 0.5) * std::f64::consts::PI; [24.0 + 7.0 * a.cos(), 13.2 + 7.0 * a.sin()] }));
        want.extend([[24.0, 20.2], [5.3, 20.2]]);
        let (w, h) = (38, 28);
        let mut px = settle_of(&want, w, h);
        blur(&mut px.v, w, h, 0.3, &mut Vec::new());
        let all = Map::new(w, h, 1.0);
        let obs = [Obs::plain(&px, &all)];
        let (p, step) = resample(&contours(&px)[0], 0.5);
        let m = model(&p, step, None, Start { sig: 0.07, line: 9.0, curve: 20.0 }).unwrap();
        let (s, _) = simplify(&m, &obs, 0.3, Taste { pen: 0.006, kink: 0.06, short: 0.04, fine: true }, 0, false).unwrap();
        assert!(s.n() <= 6, "{} pieces", s.n());
        let (got, want) = (s.flat(0.1), even(&want, 0.1));
        for g in &got { let d = want.iter().map(|q| len(sub(*g, *q))).fold(9.0, f64::min); assert!(d < 0.12, "{g:?} lies {d} off"); }
        assert!(refine(&s, &[], 0.3, 1, None, None).is_none());
    }
    fn settle_of(p: &Line, w: usize, h: usize) -> Map { cover(std::slice::from_ref(p), w, h).map(f64::abs) }
}
