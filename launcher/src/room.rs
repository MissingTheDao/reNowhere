//! The room behind the menus, ray-cast on the CPU into one picture at the window's own resolution: every texel stays a
//! sharp square at any size (nearest filtering), and it needs nothing of the graphics card.
use crate::art::Image;
use crate::theme::{Crate, Room};

/// a textured rectangle on the plane `axis` = `pos`: texture axes (u along `ua`, v down along `va`), texel repeat in
/// metres, its extent along both axes, a shade
struct Quad<'a> { axis: usize, pos: f32, tex: &'a Image, ua: usize, va: usize, su: f32, sv: f32, u: (f32, f32), v: (f32, f32), shade: f32 }

fn quads<'a>(r: &Room, tex: &'a [Image]) -> Vec<Quad<'a>> {
    let (w, h, b) = (r.half_w, r.height, r.back);
    let near = -r.eye.1;
    let mut q = vec![
        Quad { axis: 1, pos: 0.0, tex: &tex[r.floor], ua: 0, va: 2, su: 1.6, sv: 1.6, u: (-w, w), v: (near, b), shade: 1.15 },
        Quad { axis: 1, pos: h, tex: &tex[r.ceiling], ua: 0, va: 2, su: 1.6, sv: 1.6, u: (-w, w), v: (near, b), shade: 0.5 },
        Quad { axis: 0, pos: -w, tex: &tex[r.wall], ua: 2, va: 1, su: 1.1, sv: h, u: (near, b), v: (0.0, h), shade: 1.0 },
        Quad { axis: 0, pos: w, tex: &tex[r.wall], ua: 2, va: 1, su: 1.1, sv: h, u: (near, b), v: (0.0, h), shade: 1.0 },
        Quad { axis: 2, pos: b, tex: &tex[r.wall], ua: 0, va: 1, su: 1.1, sv: h, u: (-w, w), v: (0.0, h), shade: 1.05 },
    ];
    for &Crate { x, y, z, s, tex: t } in r.crates {
        q.push(Quad { axis: 2, pos: z, tex: &tex[t], ua: 0, va: 1, su: s, sv: s, u: (x, x + s), v: (y, y + s), shade: 1.0 });
        q.push(Quad { axis: 0, pos: if x > 0.0 { x } else { x + s }, tex: &tex[t], ua: 2, va: 1, su: s, sv: s, u: (z, z + s), v: (y, y + s), shade: 0.6 });
        if y + s < r.eye.0 { q.push(Quad { axis: 1, pos: y + s, tex: &tex[r.lid], ua: 0, va: 2, su: s, sv: s, u: (x, x + s), v: (z, z + s), shade: 0.9 }); }
    }
    q
}

fn inside(b: &[(f32, f32); 4], x: f32, y: f32) -> bool {
    let side = |i: usize| { let (p, q) = (b[i], b[(i + 1) % 4]); (q.0 - p.0) * (y - p.1) - (q.1 - p.1) * (x - p.0) >= 0.0 };
    let s = side(0);
    (1..4).all(|i| side(i) == s)
}

/// the picture for a window of w x h pixels whose layout square (1280 x 720 units) has scale `s` and origin `o`
pub fn render(r: &Room, tex: &[Image], w: usize, h: usize, s: f32, o: (f32, f32)) -> Image {
    let q = quads(r, tex);
    let mut px = vec![0u8; w * h * 4];
    let n = std::thread::available_parallelism().map_or(1, |n| n.get()).min(h.max(1));
    let rows = h.div_ceil(n).max(1);
    std::thread::scope(|sc| for (part, out) in px.chunks_mut((rows * w * 4).max(1)).enumerate() {
        let q = &q;
        sc.spawn(move || for (i, d) in out.chunks_exact_mut(4).enumerate() {
            let ux = ((i % w) as f32 + 0.5 - o.0) / s;
            let uy = ((part * rows + i / w) as f32 + 0.5 - o.1) / s;
            let dir = [(ux - 640.0) / r.focal, (r.horizon - uy) / r.focal, 1.0f32];
            let org = [0.0, r.eye.0, -r.eye.1];
            let (mut best, mut hit) = (f32::MAX, None);
            for q in q {
                let t = (q.pos - org[q.axis]) / dir[q.axis];
                if !(t > 0.0 && t < best) { continue; }
                let (u, v) = (org[q.ua] + dir[q.ua] * t, org[q.va] + dir[q.va] * t);
                if u < q.u.0 || u > q.u.1 || v < q.v.0 || v > q.v.1 { continue; }
                best = t;
                hit = Some((q, u, v));
            }
            let mut c = [0.0f32; 3];
            if let Some((q, u, v)) = hit {
                let (tw, th) = (q.tex.w as i32, q.tex.h as i32);
                let tx = (((u - q.u.0) / q.su * tw as f32).floor() as i32).rem_euclid(tw);
                let ty = (((q.v.1 - v) / q.sv * th as f32).floor() as i32).rem_euclid(th);
                let p = &q.tex.px[((ty * tw + tx) * 4) as usize..][..3];
                let at = |a: usize| org[a] + dir[a] * best;
                // darker with the distance, a lamp's glow on the middle of the floor
                let fog = (1.15 - at(2) * 0.055).clamp(0.35, 1.0);
                let d2 = at(0).powi(2) * 0.9 + (at(2) - 5.5).powi(2) * 0.6 + (at(1) - 0.5).powi(2) * 0.35;
                let l = fog * (0.5 + 0.95 * (-d2 / 14.0).exp()) * q.shade;
                for k in 0..3 { c[k] = p[k] as f32 * l; }
            }
            for b in r.beams { if inside(b, ux, uy) { let (col, a) = r.beam; for (k, v) in [col.0, col.1, col.2].into_iter().enumerate() { c[k] += (v as f32 - c[k]) * a; } } }
            for k in 0..3 { d[k] = c[k].clamp(0.0, 255.0) as u8; }
            d[3] = 255;
        });
    });
    Image { w: w as u32, h: h as u32, px }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{gameart::ArtSet, theme::THEME};

    #[test]
    fn the_room_fills_every_window() {
        let a = ArtSet::own(&THEME);
        for (w, h) in [(640, 360), (400, 640), (1720, 720), (1, 1)] {
            let s = (w as f32 / 1280.0).min(h as f32 / 720.0);
            let im = render(&THEME.room, &a.room, w, h, s, ((w as f32 - 1280.0 * s) / 2.0, (h as f32 - 720.0 * s) / 2.0));
            assert_eq!(im.px.len(), w * h * 4);
            assert!(im.px.chunks(4).all(|p| p[3] == 255));
        }
    }
}
