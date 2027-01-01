//! The original look from the player's own disc: the title pack's textures and the game's own menu font, read at run time
//! (nothing of the game is in the launcher). Every texture is checked for its expected size; anything unexpected and the
//! launcher keeps its own-drawn art (own.rs).
use crate::art::Image;
use crate::own;
use crate::theme::{Theme, Tim};
use formats::{bze, bzz2bze, tim};
use std::collections::HashMap;

/// one letter: its picture, the row of the picture's top in the 16-row line cell, and the advance (all in texels)
pub struct Letter { pub img: Image, pub top: i32, pub adv: i32 }
/// a pixel font: capitals 10 rows high on baseline row 14, small capitals for the lower case
#[derive(Default)]
pub struct PixFont { pub letters: HashMap<char, Letter> }

impl PixFont {
    /// the space is 6 texels wide, as in the game's text layout
    pub fn adv(&self, c: char) -> i32 { if c == ' ' || c == '\u{a0}' { 6 } else { self.letters.get(&c).or_else(|| self.letters.get(&'?')).map_or(6, |l| l.adv) } }
    pub fn width(&self, s: &str) -> i32 { s.chars().map(|c| self.adv(c)).sum() }
}

/// everything the screens draw with, from the game or own-drawn
pub struct ArtSet {
    pub font: PixFont,
    /// in the order of Theme.room.tex
    pub room: Vec<Image>,
    /// left, middle and mirrored left piece side by side
    pub panel: Image,
    pub icon: Image,
    /// the game's logo and its shadow; None: the launcher's name in letters
    pub logo: Option<(Image, Image)>,
}

/// the pack's textures in list order (rows top-first)
fn textures(pack: &[u8]) -> Option<Vec<Image>> {
    // the reader makes room for as many chunks as the header names: a damaged header must not ask for gigabytes
    if u32::from_le_bytes(pack.get(4..8)?.try_into().ok()?) > 64 { return None; }
    let p = bze::read_pack(pack)?;
    let chunk = |k: u32| p.chunks.iter().find(|c| c.kind == k).and_then(|c| bze::chunk_bytes(pack, c)).and_then(|b| bze::lz_decode(b).ok()).map(|r| r.0);
    let (script, data) = (chunk(1)?, chunk(3)?);
    let mut out = Vec::new();
    for (_, _, at, n) in bzz2bze::script_entries(&script).ok()?.into_iter().filter(|e| (e.0, e.1) == (0x29, 0x2a)) {
        if n < 4 { return None; }
        let off = u32::from_le_bytes(script.get(at..at + 4)?.try_into().ok()?) as usize;
        let (w, h, px) = tim::to_rgba(&tim::parse(&data, off).ok()?, 0);
        out.push(Image { w: w as u32, h: h as u32, px });
    }
    Some(out)
}

/// the title's logo as the game has it
pub fn logo_texture(pack: &[u8], th: &Theme) -> Option<Image> {
    let t = &th.logo.0;
    let i = textures(pack)?.into_iter().nth(t.at - 1)?;
    ((i.w, i.h) == (t.w, t.h)).then_some(i)
}

/// the character table of the game program (256 glyph numbers, then 256 advances), found by its digits and letters
fn char_table(exe: &[u8]) -> Option<&[u8]> {
    let run = |b: &[u8], from: u8| b.iter().enumerate().all(|(i, &v)| v == from + i as u8);
    exe.windows(512).find(|t| t[0x30] == 1 && run(&t[0x30..0x3a], 1) && run(&t[0x61..0x7b], 11) && run(&t[0x41..0x5b], 37))
}

fn game_font(tex: &[Image], exe: &[u8], th: &Theme) -> Option<PixFont> {
    let t = char_table(exe)?;
    let mut f = own::font();   // letters the game's font lacks come from the launcher's own
    for code in 0x21..=0xffusize {
        let g = t[code] as usize;
        if g == 0 || g > th.font.glyphs { continue; }
        let img = tex.get(th.font.first - 1 + g - 1)?;
        // the icons among the glyphs (buttons, heads) are no letters
        if (img.w, img.h) != (16, 16) { continue; }
        // the table has the inverted question mark one place early
        let c = if code == 0xbe { '¿' } else { char::from_u32(code as u32)? };
        f.letters.insert(c, Letter { img: Image { w: 16, h: 16, px: img.px.clone() }, top: 0, adv: t[256 + code] as i32 });
    }
    f.letters.contains_key(&'A').then_some(f)
}

/// left + middle + mirrored left, the dark inside in the panel colour
pub fn join_panel(l: &Image, m: &Image, th: &Theme) -> Image {
    let (w, h) = (l.w as usize, l.h as usize);
    let mw = m.w as usize;
    let tw = 2 * w + mw;
    let mut px = vec![0u8; tw * h * 4];
    for y in 0..h { for x in 0..tw {
        let s = if x < w { &l.px[(y * w + x) * 4..][..4] } else if x < w + mw { &m.px[(y * mw + x - w) * 4..][..4] } else { &l.px[(y * w + tw - 1 - x) * 4..][..4] };
        let inside = s[3] > 0 && s[..3].iter().map(|&v| v as u32).sum::<u32>() < 60;
        let f = th.panel.fill;
        px[(y * tw + x) * 4..][..4].copy_from_slice(&if inside { [f.0, f.1, f.2, th.panel.alpha] } else { [s[0], s[1], s[2], s[3]] });
    } }
    Image { w: tw as u32, h: h as u32, px }
}

/// the panel with its plain columns (`col` from each side) and row repeated, so the ornaments keep their size
pub fn open_panel(p: &Image, cols: usize, rows: usize, col: usize, row: usize) -> Image {
    let (w, h) = (p.w as usize, p.h as usize);
    let xs: Vec<usize> = (0..w).flat_map(|x| std::iter::repeat(x).take(if x == col || x == w - 1 - col { 1 + cols } else { 1 })).collect();
    let ys: Vec<usize> = (0..h).flat_map(|y| std::iter::repeat(y).take(if y == row { 1 + rows } else { 1 })).collect();
    let mut px = Vec::with_capacity(xs.len() * ys.len() * 4);
    for &y in &ys { for &x in &xs { px.extend_from_slice(&p.px[(y * w + x) * 4..][..4]); } }
    Image { w: xs.len() as u32, h: ys.len() as u32, px }
}

impl ArtSet {
    pub fn own(th: &Theme) -> ArtSet {
        let (l, m) = own::panel();
        ArtSet { font: own::font(), room: th.room.tex.iter().map(|t| own::texture(t.own)).collect(), panel: join_panel(&l, &m, th), icon: own::carrot(), logo: None }
    }

    /// None: not the pack or program this launcher knows
    pub fn from_game(pack: &[u8], exe: &[u8], th: &Theme) -> Option<ArtSet> {
        let tex = textures(pack)?;
        let get = |t: &Tim| tex.get(t.at - 1).filter(|i| (i.w, i.h) == (t.w, t.h)).map(|i| Image { w: i.w, h: i.h, px: i.px.clone() });
        Some(ArtSet {
            font: game_font(&tex, exe, th)?,
            room: th.room.tex.iter().map(|t| get(&t.tim)).collect::<Option<_>>()?,
            panel: join_panel(&get(&th.panel.left)?, &get(&th.panel.middle)?, th),
            icon: get(&th.icon)?,
            logo: Some((get(&th.logo.0)?, get(&th.logo.1)?)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::THEME;

    #[test]
    fn a_broken_pack_keeps_the_own_art() {
        assert!(ArtSet::from_game(&[], &[], &THEME).is_none());
        assert!(ArtSet::from_game(&[0xff; 0x1000], &[0; 1024], &THEME).is_none());
        assert!(ArtSet::from_game(&[0; 0x1000], &[0; 1024], &THEME).is_none());
    }

    #[test]
    fn char_table_by_pattern() {
        let mut exe = vec![0u8; 2000];
        for i in 0..10 { exe[700 + 0x30 + i] = 1 + i as u8; }
        for i in 0..26 { exe[700 + 0x61 + i] = 11 + i as u8; exe[700 + 0x41 + i] = 37 + i as u8; }
        assert_eq!(char_table(&exe).map(|t| t.as_ptr()), Some(exe[700..].as_ptr()));
        exe[700 + 0x45] = 0;
        assert!(char_table(&exe).is_none());
    }

    #[test]
    fn panel_opens_in_its_plain_spans() {
        let a = ArtSet::own(&THEME);
        assert_eq!((a.panel.w, a.panel.h), (384, 128));
        let p = open_panel(&a.panel, 16, 32, 60, 104);
        assert_eq!((p.w, p.h), (416, 160));
        assert_eq!(p.px.len(), 416 * 160 * 4);
        assert_eq!(a.room.len(), THEME.room.tex.len());
        assert!(THEME.room.crates.iter().all(|c| c.tex < a.room.len()));
    }

    /// LOCAL: RENOWHERE_TEST_GAME = a disc store (e.g. run/discs/us16) of the player's own disc
    #[test]
    #[ignore]
    fn the_original_art_loads() {
        for d in std::env::var("RENOWHERE_TEST_GAME").expect("RENOWHERE_TEST_GAME").split(',') {
            let d = std::path::Path::new(d);
            let a = ArtSet::from_game(&std::fs::read(d.join(THEME.pack)).unwrap(), &std::fs::read(d.join(THEME.exe)).unwrap(), &THEME).expect("art");
            assert_eq!((a.font.adv('A'), a.font.adv('a'), a.font.adv('W')), (13, 11, 17));
            assert!(a.font.letters[&'ü'].img.px.iter().any(|&v| v > 0));
        }
    }
}
