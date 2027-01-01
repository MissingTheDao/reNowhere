//! Own-drawn art in the style of an old warehouse: what the launcher shows before a disc is chosen, and when the disc's
//! art cannot be read. Everything is made here by code; nothing is taken or traced from the game.
use crate::art::Image;
use crate::gameart::{Letter, PixFont};
use crate::theme::{Own, Rgb};

const FONT: &[u8] = include_bytes!("../../render/assets/fonts/BowlbyOneSC-Regular.ttf");

/// the characters the launcher's texts use beyond ASCII
const EXTRA: &str = "ÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏÑÒÓÔÕÖÙÚÛÜŸŒßàáâãäåæçèéêëìíîïñòóôõöùúûüÿœ¡¿«»·–—…’“”„°©™";

/// Bowlby One SC (OFL) as a pixel font: capitals 10 rows high, no smoothing, so it scales like the game's own letters
pub fn font() -> PixFont {
    let mut f = PixFont::default();
    let Ok(ttf) = fontdue::Font::from_bytes(FONT, fontdue::FontSettings::default()) else { return f };
    let px = 1000.0 / ttf.metrics('H', 100.0).height as f32;
    for c in (0x21u8..0x7f).map(char::from).chain(EXTRA.chars()) {
        if ttf.lookup_glyph_index(c) == 0 { continue; }
        let (m, cov) = ttf.rasterize(c, px);
        let mut img = Image { w: m.width as u32, h: m.height as u32, px: vec![0; m.width * m.height * 4] };
        for (i, &a) in cov.iter().enumerate() { if a >= 118 { img.px[i * 4..i * 4 + 4].copy_from_slice(&[255; 4]); } }
        f.letters.insert(c, Letter { top: 14 - m.height as i32 - m.ymin, adv: m.advance_width.round().max(m.width as f32 + m.xmin as f32 + 1.0) as i32, img });
    }
    f
}

struct Rng(u32);
impl Rng {
    fn next(&mut self) -> u32 { self.0 ^= self.0 << 13; self.0 ^= self.0 >> 17; self.0 ^= self.0 << 5; self.0 }
    fn below(&mut self, n: u32) -> i32 { (self.next() % n) as i32 }
}

struct Pic { w: i32, h: i32, px: Vec<u8> }
impl Pic {
    fn new(w: i32, h: i32) -> Pic { Pic { w, h, px: vec![0; (w * h * 4) as usize] } }
    fn set(&mut self, x: i32, y: i32, c: Rgb) { if x >= 0 && y >= 0 && x < self.w && y < self.h { let i = ((y * self.w + x) * 4) as usize; self.px[i..i + 4].copy_from_slice(&[c.0, c.1, c.2, 255]); } }
    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: Rgb) { for j in y..y + h { for i in x..x + w { self.set(i, j, c); } } }
    fn image(self) -> Image { Image { w: self.w as u32, h: self.h as u32, px: self.px } }
}

fn shade(c: Rgb, d: i32) -> Rgb { let f = |v: u8| (v as i32 + d).clamp(0, 255) as u8; (f(c.0), f(c.1), f(c.2)) }

/// boards of `step` pixels across the picture (upright or lying), with grain, a dark joint and a light edge
fn boards(p: &mut Pic, r: &mut Rng, area: (i32, i32, i32, i32), step: i32, upright: bool, c: Rgb) {
    let (x0, y0, w, h) = area;
    let (across, along) = if upright { (w, h) } else { (h, w) };
    let mut tone = 0;
    for a in 0..across {
        if a % step == 0 { tone = r.below(17) - 8; }
        let mut g = r.below(9) - 4;
        for l in 0..along {
            if r.below(14) == 0 { g = r.below(13) - 6; }
            let d = tone + g + match a % step { 0 => -34, 1 => 12, _ => 0 };
            let (x, y) = if upright { (a, l) } else { (l, a) };
            p.set(x0 + x, y0 + y, shade(c, d));
        }
    }
}

fn nail(p: &mut Pic, x: i32, y: i32) { p.rect(x, y, 2, 2, (58, 40, 30)); p.set(x, y, (170, 150, 120)); }

fn crate_side(r: &mut Rng, c: Rgb, up: bool) -> Pic {
    let mut p = Pic::new(64, 64);
    boards(&mut p, r, (0, 0, 64, 64), 11, true, shade(c, -26));
    if !up {
        // the brace from corner to corner
        for i in 8..56 { for d in -4i32..=4 { let e = if d.abs() == 4 { -44 } else { r.below(9) - 4 }; p.set(i, 63 - i + d, shade(c, e)); } }
    }
    boards(&mut p, r, (0, 0, 64, 9), 9, false, c);
    boards(&mut p, r, (0, 55, 64, 9), 9, false, c);
    boards(&mut p, r, (0, 9, 9, 46), 9, true, c);
    boards(&mut p, r, (55, 9, 9, 46), 9, true, c);
    for (x, y) in [(3, 3), (59, 3), (3, 59), (59, 59)] { nail(&mut p, x, y); }
    if up {
        // stencil: two arrows for "this side up"
        let ink = shade(c, 78);
        for x0 in [22, 41] {
            for j in 0..9 { p.rect(x0 - j / 2 - 1, 20 + j, 2 * (j / 2) + 2, 1, ink); }
            p.rect(x0 - 2, 29, 4, 12, ink);
        }
        p.rect(16, 44, 32, 2, ink);
    }
    p
}

pub fn texture(o: Own) -> Image {
    let r = &mut Rng(0x9e37_79b9 ^ (o as u32 + 1) * 7919);
    let p = match o {
        Own::Wall => { let mut p = Pic::new(32, 32); boards(&mut p, r, (0, 0, 32, 32), 8, true, (88, 54, 28)); p.rect(0, 30, 32, 2, (74, 58, 48)); p }
        Own::Ceiling => { let mut p = Pic::new(64, 64); boards(&mut p, r, (0, 0, 64, 64), 13, true, (82, 52, 42)); boards(&mut p, r, (0, 0, 64, 7), 7, false, (94, 62, 50)); boards(&mut p, r, (0, 57, 64, 7), 7, false, (94, 62, 50)); p }
        Own::Lid => { let mut p = Pic::new(64, 64); boards(&mut p, r, (0, 0, 64, 64), 16, false, (120, 66, 44)); p }
        Own::Boards => { let mut p = Pic::new(64, 64); boards(&mut p, r, (0, 0, 64, 64), 16, false, (190, 150, 86)); boards(&mut p, r, (0, 0, 7, 64), 7, true, (172, 132, 72)); boards(&mut p, r, (57, 0, 7, 64), 7, true, (172, 132, 72)); for y in (6..64).step_by(16) { nail(&mut p, 2, y); nail(&mut p, 60, y); } p }
        Own::Crate => crate_side(r, (150, 82, 54), false),
        Own::CrateUp => crate_side(r, (150, 82, 54), true),
        Own::Red => { let mut p = Pic::new(32, 32); boards(&mut p, r, (0, 0, 32, 32), 8, true, (150, 14, 14)); boards(&mut p, r, (0, 0, 32, 4), 4, false, (176, 20, 18)); boards(&mut p, r, (0, 28, 32, 4), 4, false, (176, 20, 18)); p }
        Own::Floor => {
            // paving: uneven stones by nearest seed, darker at the joints (the picture repeats without a seam)
            let mut p = Pic::new(64, 64);
            let seeds: Vec<(i32, i32, i32)> = (0..9).map(|i| (i % 3 * 21 + r.below(13), i / 3 * 21 + r.below(13), r.below(15) - 7)).collect();
            for y in 0..64 { for x in 0..64 {
                let d = |a: i32, b: i32| { let v = (a - b).rem_euclid(64); v.min(64 - v) };
                let mut v: Vec<(i32, i32)> = seeds.iter().map(|s| (d(x, s.0).pow(2) + d(y, s.1).pow(2), s.2)).collect();
                v.sort();
                let edge = (v[1].0 as f32).sqrt() - (v[0].0 as f32).sqrt();
                p.set(x, y, shade((86, 78, 66), v[0].1 + r.below(7) - 3 - if edge < 2.2 { 30 } else { 0 }));
            } }
            p
        }
    };
    p.image()
}

/// the progress icon: a carrot, 32 x 16, tip at the lower left
pub fn carrot() -> Image {
    let mut p = Pic::new(32, 16);
    for i in 0..19 {
        let half = i as f32 * 0.2;
        let (cx, cy) = (2.0 + i as f32, 14.0 - i as f32 * 0.5);
        for d in -8..=8 {
            let t = d as f32 / 2.0;
            if t.abs() <= half { p.set((cx + t * 0.45).round() as i32, (cy + t).round() as i32, if t < -half * 0.3 { (255, 178, 60) } else if i % 6 == 3 { (190, 90, 10) } else { (240, 130, 20) }); }
        }
    }
    for (dx, dy) in [(9, -3), (10, 0), (7, -5)] { for s in 0..=10 { p.set(20 + dx * s / 10, 5 + dy * s / 10, (60, (150 + s * 6) as u8, 40)); p.set(20 + dx * s / 10, 6 + dy * s / 10, (40, 110, 30)); } }
    p.image()
}

/// the panel's left and middle piece (128 x 128 each): a gold cord with plain scrolls at the corners and a fan of curls
/// in the middle of the top edge
pub fn panel() -> (Image, Image) {
    const GOLD: Rgb = (190, 142, 52);
    const DARK: Rgb = (98, 66, 18);
    const IN: Rgb = (0, 0, 13);
    fn dot(p: &mut Pic, x: f32, y: f32) {
        let (x, y) = (x.round() as i32, y.round() as i32);
        p.rect(x, y + 1, 2, 1, DARK);
        p.rect(x, y, 2, 1, GOLD);
    }
    /// a scroll: from radius r0 inwards over `turns`, starting at angle `a`, direction `dir`
    fn scroll(p: &mut Pic, cx: f32, cy: f32, r0: f32, a: f32, turns: f32, dir: f32) {
        let n = (turns * 90.0) as i32;
        for i in 0..n { let f = i as f32 / n as f32; let (t, r) = (a + dir * f * turns * std::f32::consts::TAU, r0 * (1.0 - f * 0.8)); dot(p, cx + t.cos() * r, cy + t.sin() * r); }
    }
    let (mut l, mut m) = (Pic::new(128, 128), Pic::new(128, 128));
    l.rect(4, 14, 124, 112, IN);
    m.rect(0, 14, 128, 112, IN);
    // the edges
    l.rect(12, 13, 116, 2, GOLD); l.rect(12, 15, 116, 1, DARK);
    m.rect(0, 13, 128, 2, GOLD); m.rect(0, 15, 128, 1, DARK);
    l.rect(12, 124, 116, 2, GOLD); l.rect(12, 126, 116, 1, DARK);
    m.rect(0, 124, 128, 2, GOLD); m.rect(0, 126, 128, 1, DARK);
    l.rect(3, 22, 2, 96, GOLD); l.rect(5, 22, 1, 96, DARK);
    let pi = std::f32::consts::PI;
    // corners: a quarter bow with a scroll at its end
    for i in 0..=30 { let t = pi + i as f32 / 30.0 * pi / 2.0; dot(&mut l, 12.0 + t.cos() * 9.0, 22.0 + t.sin() * 9.0); let t = pi / 2.0 + i as f32 / 30.0 * pi / 2.0; dot(&mut l, 12.0 + t.cos() * 9.0, 116.0 + t.sin() * 9.0); }
    scroll(&mut l, 14.0, 7.0, 6.0, pi / 2.0, 1.4, -1.0);
    // middle of the left side: two small scrolls back to back
    scroll(&mut l, 6.0, 62.0, 5.0, -pi / 2.0, 1.3, 1.0);
    scroll(&mut l, 6.0, 75.0, 5.0, pi / 2.0, 1.3, -1.0);
    // the crown: a fan of three curls each way
    for (dx, r) in [(9.0, 6.0), (23.0, 5.0), (34.0, 4.0)] {
        scroll(&mut m, 63.0 - dx, 13.0 - r, r, pi / 2.0, 1.4, 1.0);
        scroll(&mut m, 63.0 + dx, 13.0 - r, r, pi / 2.0, 1.4, -1.0);
    }
    for i in 0..=10 { m.rect(63 - i / 3, 1 + i, 2 + 2 * (i / 3), 1, if i > 7 { DARK } else { GOLD }); }
    (l.image(), m.image())
}
