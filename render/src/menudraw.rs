//! The port settings menu drawn as an overlay (PLAN 7d, 2026-11-25,
//! crisp look-alike font Bowlby One SC, SIL OFL 1.1):
//! the menu's lines (markup of the game's text engine, positions on its 512x240 screen) laid out at the output size.
//! Structure from a local-model draft; rewritten by Claude in review (the draft's quads, colour runs and atlas lifetime
//! were wrong).

use std::collections::HashMap;
use std::sync::Mutex;
use std::cell::RefCell;
use retro_gl11::render::{GlRenderer, OverlayVertex};

const FONT: &[u8] = include_bytes!("../assets/fonts/BowlbyOneSC-Regular.ttf");

/// the title screen's own strings this step (text only: the game draws its own panel there)
static TITLE: Mutex<Option<Vec<String>>> = Mutex::new(None);
pub fn set_title_lines(v: Option<Vec<String>>) { *TITLE.lock().unwrap() = v; }
/// phase A's title words in the game's own letters (Coordinator 2026-12-18: the original menus, nearest-scaled): one quad per
/// glyph, (the glyph's GL texture name, x, y, width, height in the game's text units, the game's colour 0..4), drawn from the
/// game's own 16x16 glyph textures, nearest-scaled at the output resolution; never through the game's drawer
#[derive(Clone, Copy, Debug)]
pub struct GameGlyph { pub tex: u32, pub x: f32, pub y: f32, pub w: f32, pub h: f32, pub col: u8,
    /// as the game draws its own letters: no shading and nothing behind (a row of ours among the game's, in Original)
    pub plain: bool }
static TITLE_GLYPHS: Mutex<Option<Vec<GameGlyph>>> = Mutex::new(None);
pub fn set_title_glyphs(v: Option<Vec<GameGlyph>>) { *TITLE_GLYPHS.lock().unwrap() = v; }
#[cfg(test)]
pub fn title_glyphs() -> Option<Vec<GameGlyph>> { TITLE_GLYPHS.lock().unwrap().clone() }
/// Original's hint under the game's own pause menu (menuhost::pause_hint), in the game's letters. Its own place: the title's lines are
/// cleared by every text pass that has nothing to draw, and the hint that was put there never came on screen (0.4.0, 0.4.1)
static PAUSE_HINT: Mutex<Option<Vec<GameGlyph>>> = Mutex::new(None);
pub fn set_pause_hint(v: Option<Vec<GameGlyph>>) { *PAUSE_HINT.lock().unwrap() = v; }
/// the game's 16x16 uploads by GL texture name (its font: one texture per glyph), kept for the drawer above
/// (each upload numbered: the drawer's cache, on the render thread, compares numbers; F7u-1 2026-12-22: the old per-thread
/// removal ran on the game thread, which uploads, and never reached the render thread's cache, so a name the next level
/// re-uploaded with another letter kept the title's letter)
/// (width, height, pixels) of a letter or an in-text icon
type GlyphPx = (u32, u32, Vec<u8>);
static GAME_GLYPH_PX: Mutex<Option<HashMap<u32, (u64, GlyphPx)>>> = Mutex::new(None);
static GAME_GLYPH_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub fn offer_glyph(name: u32, w: u32, h: u32, rgba: &[u8]) {
    // the letters are 16x16, the icons in the texts (button, golden carrot, clock) 32x16 and 64x32; until 2026-12-23 only the letters
    // were kept, so the drawer left the icons out
    if !matches!((w, h), (16, 16) | (32, 16) | (64, 32)) || rgba.len() != (w * h * 4) as usize { return; }
    let px = confirm_glyph(w, h, rgba).map_or_else(|| (w, h, rgba.to_vec()), |(w, h, px, _)| (w, h, px));   // the button as the game's own upload gets it
    let gen = GAME_GLYPH_GEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
    GAME_GLYPH_PX.lock().unwrap().get_or_insert_with(HashMap::new).insert(name, (gen, px));
}
/// the scroll mark of the Settings pages: a triangle of our own, 7 x 4 font pixels in a cell of a letter's height, under two names no GL
/// texture has. White: the drawer gives it the text colour
pub const MARK_W: u32 = 16;
pub const MARK_H: u32 = 16;
pub fn scroll_mark(up: bool) -> u32 {
    let name = u32::MAX - 16 - up as u32;
    let mut g = GAME_GLYPH_PX.lock().unwrap();
    g.get_or_insert_with(HashMap::new).entry(name).or_insert_with(|| {
        let mut px = vec![0u8; (MARK_W * MARK_H * 4) as usize];
        for r in 0..4usize { for x in 3 - r..=3 + r {
            let y = if up { 4 + r } else { 7 - r };   // from the cell's top
            let d = ((15 - y) * 16 + x + 4) * 4;      // stored bottom-up, as the game uploads its letters
            px[d..d + 4].copy_from_slice(&[255; 4]);
        } }
        (0, (MARK_W, MARK_H, px))
    });
    name
}
/// the drawer's textures by glyph name with the upload number they were built from (render thread)
thread_local! { static GAME_GLYPH_TEX: RefCell<HashMap<(u32, bool), (u64, retro_wgpu::TextureId, [f32; 3], bool)>> = RefCell::new(HashMap::new()); }
/// the pixels the drawer's cache must (re)build a texture from for glyph `name`, or None (cached and current, or no glyph)
fn glyph_update(name: u32, cached: Option<u64>) -> Option<(u64, GlyphPx)> {
    let g = GAME_GLYPH_PX.lock().unwrap();
    let (gen, px) = g.as_ref()?.get(&name)?;
    if cached == Some(*gen) { None } else { Some((*gen, px.clone())) }
}
#[cfg(test)]
mod glyph_cache_tests {
    /// an icon's colour number (9 and 10 in the levels' texts) is none of the five text colours: drawn as it is, not tinted
    #[test]
    fn a_colour_number_above_the_text_colours_is_white() {
        for c in [0, 5, 9, 10] { assert_eq!(super::game_text_colour(c), [1.0; 4], "{c}"); }
        assert_eq!(super::game_text_colour(4), [1.0, 0.0, 0.0, 1.0]);
    }
    /// the icons inside the game's texts reach the drawer too ("Press <X> to enter" lost its button under the overlay's letters)
    #[test]
    fn the_icons_in_the_texts_are_kept_for_the_drawer() {
        for (name, w, h) in [(0x7f11u32, 32u32, 16u32), (0x7f12, 64, 32)] {
            let px = vec![7u8; (w * h * 4) as usize];
            super::offer_glyph(name, w, h, &px);
            assert_eq!(super::glyph_update(name, None).expect("kept").1, (w, h, px));
        }
        super::offer_glyph(0x7f13, 128, 128, &vec![0u8; 128 * 128 * 4]);
        assert!(super::glyph_update(0x7f13, None).is_none(), "the levels' textures are not kept");
    }
    /// F7u-1 (rc2 7u, 2026-12-22): the game re-uploads its font glyphs under the same GL texture names with different letters
    /// when the next level loads (title -> hub); offer_glyph runs on the game thread, the drawer on the render thread. The drawer's
    /// cached texture for a name must be rebuilt from the new pixels, or the pause text shows the title's letters ("NA3E WABSED").
    #[test]
    fn a_glyph_reuploaded_on_another_thread_is_redrawn_with_its_new_pixels() {
        let a = vec![1u8; 16 * 16 * 4]; let b = vec![2u8; 16 * 16 * 4];
        let (a2, b2) = (a.clone(), b.clone());
        std::thread::spawn(move || super::offer_glyph(0x7f01, 16, 16, &a2)).join().unwrap();
        let (gen, px) = super::glyph_update(0x7f01, None).expect("first draw builds the texture");
        assert_eq!(px, (16, 16, a));
        assert!(super::glyph_update(0x7f01, Some(gen)).is_none(), "an unchanged glyph keeps its texture");
        std::thread::spawn(move || super::offer_glyph(0x7f01, 16, 16, &b2)).join().unwrap();
        let (_, px) = super::glyph_update(0x7f01, Some(gen)).expect("the re-upload must rebuild the drawer's texture");
        assert_eq!(px, (16, 16, b), "the drawer must use the re-uploaded letter");
    }
}
/// the game's text colours as its drawer 0x44cfa0 sets them (record byte 7: 0 white, 1 yellow, ...; the vertex words read as B, G,
/// R, A), as RGBA
fn game_text_colour(c: u8) -> [f32; 4] {
    let (w0, w1): (u16, u16) = match c { 0 => (0xffff, 0xffff), 1 => (0xff00, 0xffff), 2 => (0xff00, 0xff00), 3 => (0x00ff, 0xff00), 4 => (0x0000, 0xffff), _ => (0xffff, 0xffff) };   // above 4 the game sets no colour (word 0), which its GL submit draws as white: the icons keep their own colours
    let (b, g, r, a) = ((w0 & 0xff) as f32, (w0 >> 8) as f32, (w1 & 0xff) as f32, (w1 >> 8) as f32);
    [r / 255.0, g / 255.0, b / 255.0, a / 255.0]
}
pub(crate) fn draw_game_glyphs(r: &mut GlRenderer, gs: &[GameGlyph], sx: f32, sy: f32, tcx: f32, tcy: f32) {
    const K: usize = 16;   // nearest upscale, so the overlay's sampling keeps the texels sharp
    // (texture, ink, whether it is a letter); a letter has two textures: plain for the copy behind, and shaded
    let mut texture = |r: &mut GlRenderer, name: u32, shaded: bool| GAME_GLYPH_TEX.with(|t| {
        let mut t = t.borrow_mut();
        let key = (name, shaded);
        let Some((gen, px)) = glyph_update(name, t.get(&key).map(|c| c.0)) else { return t.get(&key).map(|c| (c.1, c.2, c.3)) };
        if let Some((_, old, ..)) = t.remove(&key) { r.overlay_texture_free(old); }   // re-uploaded: the old letter goes
        let (w, h) = (px.0 as usize, px.1 as usize);
        let (ink, letter) = (crate::lettering::ink(&px.2), crate::lettering::is_letter(px.0, px.1));
        let px = if letter && shaded { crate::lettering::shaded(&px.2) } else { px.2 };
        let k = if w > 64 { 1 } else { K };   // our own button icons are large already
        let (ow, oh) = (w * k, h * k);
        let mut out = vec![0u8; ow * oh * 4];
        for y in 0..oh { for x in 0..ow { let s = ((y / k) * w + x / k) * 4; let d = (y * ow + x) * 4; out[d..d + 4].copy_from_slice(&px[s..s + 4]); } }
        let id = r.overlay_texture(ow as u32, oh as u32, &out).ok()?;
        t.insert(key, (gen, id, ink, letter)); Some((id, ink, letter))
    });
    let tint = |g: &GameGlyph, ink: [f32; 3]| match crate::lettering::colour_of(g.col) {
        Some(c) => [c[0] / ink[0], c[1] / ink[1], c[2] / ink[2], 1.0], None => game_text_colour(g.col) };
    // all copies behind first, then all letters: none lies on a neighbour
    let copy = crate::lettering::behind();
    let (shift, dark) = copy.unwrap_or_default();
    let off = (sx * shift).round().max(1.0);   // sx = output pixels per pixel of the game, across and down
    for (behind, shaded) in [(true, false), (false, crate::lettering::is_shaded())] {
        for g in gs {
            if behind && (g.plain || copy.is_none()) { continue; }
            let Some((id, ink, letter)) = texture(r, g.tex, shaded && !g.plain) else { continue };
            if behind && !letter { continue; }
            let c = if letter && !g.plain { tint(g, ink) } else { game_text_colour(g.col) };
            let (d, k) = if behind { (off, dark) } else { (0.0, 1.0) };
            let mut v = Vec::new();
            quad(&mut v, tcx + g.x * sx + d, tcy + g.y * sy + d, tcx + (g.x + g.w) * sx + d, tcy + (g.y + g.h) * sy + d, [0.0, 1.0, 1.0, 0.0], [c[0] * k, c[1] * k, c[2] * k, c[3]]);   // v flipped: the game uploads bottom-up (GL)
            r.overlay(Some(id), &v);
        }
    }
}
/// the title's menu in the pause menu's panel (2026-11-27): Some(description of the selected
/// item) while one of the title's two menus (save files, Start / Go back) is up; set by menuhost every step
static TITLE_PANEL: Mutex<Option<&'static str>> = Mutex::new(None);
pub fn set_title_panel(v: Option<&'static str>) { *TITLE_PANEL.lock().unwrap() = v; }
/// the title's panel words are the game's own letters (menuhost: FontMenus off): the overlay draws no description or
/// hint labels then (they are glyph records of the game's drawer), only the frame, the bar and the button icons
static TITLE_GAME_LETTERS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn set_title_game_letters(v: bool) { TITLE_GAME_LETTERS.store(v, std::sync::atomic::Ordering::Relaxed); }
/// with the game's letters: the Select / Back icons' left edges in panel units (menuhost lays the row out around the
/// labels' widths in the game's letters, which are wider than the port font's)
static TITLE_HINT_X: Mutex<Option<[f32; 2]>> = Mutex::new(None);
pub fn set_title_hint_x(v: Option<[f32; 2]>) { *TITLE_HINT_X.lock().unwrap() = v; }
/// how far the hint row moves up with the game's letters, panel units (menuhost places their labels by the same value)
pub const TITLE_HINT_DY: f32 = 1.5;
pub fn title_panel_on() -> bool { TITLE_PANEL.lock().unwrap().is_some() }
/// one of our time-animated overlays is up (the title menu's strings and selection, the pause menu)
pub fn overlay_animating() -> bool { TITLE.lock().unwrap().is_some() || VIEW.lock().unwrap().is_some() }
/// the title's plaque was in the last built frame (bbgpu::title_panel_place): the overlay draws the frame's art over it
pub static PLAQUE_DRAWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// the pause menu as the overlay draws it (set by the game thread every poll; None = closed)
static VIEW: Mutex<Option<crate::portmenu::View>> = Mutex::new(None);
pub fn set_view(v: Option<crate::portmenu::View>) { *VIEW.lock().unwrap() = v; }

// The title menu's panel (2026-11-25): two
// 128x128 textures the title level uploads at boot, recognised by content hash (FNV-1a 64 of the RGBA as uploaded; game
// data stays the user's, only these hashes are in the repo). Composed as [left | middle | middle mirrored | left
// mirrored] -> since 2026-11-27 [left | middle | left mirrored] as the title, rows flipped: a 384x128 panel.
const PANEL_HASH: [u64; 2] = [0x04538e2fd1cd4183, 0x34ccd01f97bc1bd8];
// The same textures uploaded without the PC's colour grade ("PS1 colours", Ps1TexColours / pc_grade 0; since 7b41bb2):
// different bytes, so every hash-recognised texture is listed in both forms (TEXDUMP of the title in both presets, the
// textures matched by GL name; the same on two boots). Without them Modern recognised none of them (2026-12-02).
const PANEL_HASH_PS1: [u64; 2] = [0x4ac104b3f388a1ed, 0xb12dddea0fd86085];
/// the panel piece (0 left, 1 middle) this texture is, graded or not
fn panel_index(k: u64) -> Option<usize> { PANEL_HASH.iter().position(|&p| p == k).or_else(|| PANEL_HASH_PS1.iter().position(|&p| p == k)) }
/// Modern draws the game's own frame, enlarged, whatever a texture pack holds (replace_texture)
pub fn frame_is_the_games() -> bool { sim::features::on(sim::features::Feature::TitleInputV2) }
/// the panel piece (0 left, 1 middle) an upload is
pub fn panel_piece(w: u32, h: u32, rgba: &[u8]) -> Option<usize> { if (w, h) == (128, 128) { panel_index(fnv(rgba)) } else { None } }
// The title's Settings frame (2026-12-23: the title's own frame taller, its size change animated): drawn by
// the overlay from the game's two frame pieces as last uploaded, while the game's own is hidden under the open menu.
struct PanelArt { gen: u64, w: u32, h: u32, px: Vec<u8> }
static PANEL_ART: Mutex<[Option<PanelArt>; 2]> = Mutex::new([None, None]);
pub fn offer_panel_art(i: usize, w: u32, h: u32, rgba: &[u8]) {
    let mut a = PANEL_ART.lock().unwrap();
    let gen = a[i].as_ref().map_or(1, |p| p.gen + 1);
    a[i] = Some(PanelArt { gen, w, h, px: rgba.to_vec() });
}
/// the game's own frame on the title: top and bottom edge and half width in units (240 per picture height), from the middle
/// (at first its place as measured in both editions: Original's Settings opens on the title's first screen too, before the game draws its frame)
static PLAQUE_BOX: Mutex<Option<[f32; 3]>> = Mutex::new(Some([-97.62, -15.13, 145.02]));
pub fn set_plaque_box(top: f32, bottom: f32, half_w: f32) { *PLAQUE_BOX.lock().unwrap() = Some([top, bottom, half_w]); }
/// the bottom edge the title's Settings wants (None = closed: back to the game's own height)
static TITLE_FRAME: Mutex<Option<f32>> = Mutex::new(None);
pub fn set_title_frame(bottom: Option<f32>) { *TITLE_FRAME.lock().unwrap() = bottom; }
/// the frame's size change: from, to, start (seconds)
type FrameAnim = Option<(f32, f32, f64)>;
const FRAME_SECS: f64 = 0.25;
/// the frame's bottom edge at `now`: it runs to `want` (closed: to `rest`, the game's own edge) in FRAME_SECS, slow at both ends; a
/// new target starts from where the edge is. None = closed and at rest: the game's own frame shows
fn frame_step(st: &mut FrameAnim, want: Option<f32>, rest: f32, now: f64) -> Option<f32> {
    if want.is_none() && st.is_none() { return None; }
    let to = want.unwrap_or(rest);
    let at = |s: &(f32, f32, f64)| { let t = ((now - s.2) / FRAME_SECS).clamp(0.0, 1.0) as f32; s.0 + (s.1 - s.0) * t * t * (3.0 - 2.0 * t) };
    let cur = st.as_ref().map_or(rest, at);
    if st.is_none_or(|s| s.1 != to) { *st = Some((cur, to, now)); return Some(cur); }
    if want.is_none() && now - st.unwrap().2 >= FRAME_SECS { *st = None; return None; }
    Some(cur)
}
/// not drawn for a while: an open frame stands at its size (a switch of the resolution made it grow again), otherwise nothing to go on from
fn after_a_gap(st: FrameAnim, want: Option<f32>, now: f64) -> FrameAnim {
    st.filter(|s| want == Some(s.1)).map(|s| (s.1, s.1, now - FRAME_SECS))
}
/// the frame as rows of its art: (y from, y to, v from, v to) of the piece's 0..1 height, for a frame from `y0` to `y1` whose art is
/// `h0` tall. The corners and the side ornaments keep their size, the plain lines between them get longer (one art row each)
fn frame_rows(y0: f32, y1: f32, h0: f32) -> [(f32, f32, f32, f32); 5] {
    const A: f32 = 26.5 / 128.0; const B: f32 = 103.5 / 128.0;   // the middles of two art rows where the sides are plain lines
    let more = (y1 - y0 - h0).max(0.0) / 2.0;
    let (a, b) = (y0 + A * h0, y0 + B * h0 + 2.0 * more);
    [(y0, a, 0.0, A), (a, a + more, A, A), (a + more, b - more, A, B), (b - more, b, B, B), (b, y1, B, 1.0)]
}
thread_local! {
    static FRAME_ANIM: RefCell<(FrameAnim, f64)> = const { RefCell::new((None, 0.0)) };
    static TFRAME_TEX: RefCell<[Option<(u64, retro_wgpu::TextureId)>; 2]> = const { RefCell::new([None, None]) };
}
/// draws the title's Settings frame; the bottom edge as drawn, None = nothing drawn (the game's own frame shows)
fn draw_title_frame(r: &mut GlRenderer) -> Option<f32> {
    static T0: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let now = T0.get_or_init(std::time::Instant::now).elapsed().as_secs_f64();
    let [top, rest, hw] = (*PLAQUE_BOX.lock().unwrap())?;
    let want = *TITLE_FRAME.lock().unwrap();
    let bottom = FRAME_ANIM.with(|a| { let mut a = a.borrow_mut();
        if now - a.1 > 0.5 { a.0 = after_a_gap(a.0, want, now); }
        let gap = now - a.1;
        a.1 = now; let e = frame_step(&mut a.0, want, rest, now);
        if e.is_some() && sim::env_var!("TEXTLOG").is_ok() { eprintln!("TITLEFRAME {now:.4} gap {gap:.4} edge {:.2} to {:.2} box {top:.1} {rest:.1} {hw:.1}", e.unwrap(), want.unwrap_or(rest)); }
        e })?;
    let ids: Vec<retro_wgpu::TextureId> = TFRAME_TEX.with(|t| { let mut t = t.borrow_mut(); let art = PANEL_ART.lock().unwrap();
        (0..2).filter_map(|i| { let p = art[i].as_ref()?;
            let lit = crate::lettering::as_on_playstation() && (p.w == 128 || frame_is_the_games());   // a texture pack's own picture stays as it is
            let made = p.gen * 2 + lit as u64;
            if t[i].is_none_or(|c| c.0 != made) {
                if let Some((_, old)) = t[i].take() { r.overlay_texture_free(old); }
                // nearest upscale as the glyphs (the overlay samples smoothly)
                let k = (1024 / p.w.max(p.h)).max(1) as usize; let (w, h) = (p.w as usize, p.h as usize);
                let mut out = vec![0u8; w * k * h * k * 4];
                for y in 0..h * k { for x in 0..w * k { let s = ((y / k) * w + x / k) * 4; let d = (y * w * k + x) * 4; out[d..d + 4].copy_from_slice(&p.px[s..s + 4]); } }
                if lit { out = crate::lettering::lit(&out); }
                t[i] = r.overlay_texture((w * k) as u32, (h * k) as u32, &out).ok().map(|id| (made, id));
            }
            t[i].map(|c| c.1) }).collect() });
    let [left, middle] = ids[..] else { return None };
    let (w, h) = r.surface_size(); let (w, h) = (w as f32, h as f32); let s = h / 240.0;
    let (u0, u1) = PLAQUE_UV;
    let vv = |v: f32| u1 - v * (u1 - u0);   // the rows are uploaded bottom-up
    let third = 2.0 * hw / 3.0;
    for (id, x, ua, ub) in [(left, -hw, u0, u1), (middle, -hw + third, u0, u1), (left, -hw + 2.0 * third, u1, u0)] {
        let mut q = Vec::new();
        for (ya, yb, va, vb) in frame_rows(top, bottom, rest - top) {
            if yb > ya { quad(&mut q, w / 2.0 + x * s, h / 2.0 + ya * s, w / 2.0 + (x + third) * s, h / 2.0 + yb * s, [ua, vv(va), ub, vv(vb)], [1.0; 4]); }
        }
        r.overlay(Some(id), &q);
    }
    Some(bottom)
}
#[cfg(test)]
mod title_frame_tests {
    use super::*;
    #[test]
    fn the_frame_grows_turns_round_and_ends_at_the_games_own_size() {
        let mut st = None;
        assert_eq!(frame_step(&mut st, None, -14.0, 0.0), None, "closed: the game's own frame");
        assert_eq!(frame_step(&mut st, Some(60.0), -14.0, 1.0), Some(-14.0), "opens from the game's size");
        let mut last = -14.0;
        for i in 1..=10 { let b = frame_step(&mut st, Some(60.0), -14.0, 1.0 + 0.02 * i as f64).unwrap(); assert!(b > last && b < 60.0, "grows: {b}"); last = b; }
        // closed on the way: back from where it is, no jump
        assert_eq!(frame_step(&mut st, None, -14.0, 1.2).unwrap(), last);
        let b = frame_step(&mut st, None, -14.0, 1.3).unwrap(); assert!(b < last && b > -14.0);
        assert_eq!(frame_step(&mut st, None, -14.0, 1.5), None, "at rest the game's own frame shows again");
        assert_eq!(frame_step(&mut st, Some(40.0), -14.0, 2.0), Some(-14.0));
        let mut g = after_a_gap(st, Some(40.0), 5.0);
        assert_eq!(frame_step(&mut g, Some(40.0), -14.0, 5.0), Some(40.0), "open over a gap: at its size at once");
        assert_eq!(after_a_gap(st, None, 5.0), None); assert_eq!(after_a_gap(st, Some(60.0), 5.0), None);
        assert_eq!(frame_step(&mut st, Some(40.0), -14.0, 9.0), Some(40.0), "stays while open");
    }
    #[test]
    fn only_the_plain_lines_get_longer() {
        let whole = frame_rows(-100.0, -14.0, 86.0);
        assert!((whole[1].1 - whole[1].0).abs() < 1e-3 && (whole[3].1 - whole[3].0).abs() < 1e-3, "the game's size: its art unchanged");
        let tall = frame_rows(-100.0, 60.0, 86.0);
        for i in [0, 2, 4] { assert!(((tall[i].1 - tall[i].0) - (whole[i].1 - whole[i].0)).abs() < 1e-3, "part {i} keeps its size"); }
        for i in 0..4 { assert!((tall[i].1 - tall[i + 1].0).abs() < 1e-3 && tall[i].3 == tall[i + 1].2, "no gap after part {i}"); }
        assert_eq!((tall[0].0, tall[4].1), (-100.0, 60.0));
    }
}
static PANEL_SRC: Mutex<[Option<Vec<u8>>; 2]> = Mutex::new([None, None]);
fn fnv(b: &[u8]) -> u64 { b.iter().fold(0xcbf29ce484222325u64, |h, &x| (h ^ x as u64).wrapping_mul(0x100000001b3)) }
/// every texture upload of the game passes here: the two panel pieces are kept (game thread)
pub fn offer_texture(w: u32, h: u32, rgba: &[u8]) {
    if (w, h) != (128, 128) { return; }
    let k = fnv(rgba);
    if let Some(i) = panel_index(k) {
        let mut src = PANEL_SRC.lock().unwrap();
        if src[i].is_none() {
            src[i] = Some(rgba.to_vec()); eprintln!("[menudraw] title panel piece {i} captured");
            // no copy on disk any more (2026-12-03): nothing reads it at run time since the pause panel stopped composing
            // the game's pieces (2026-11-27), and a process without RENOWHERE_SAVES (the launcher's texdump) wrote it into
            // the default data folder, whatever data folder the install uses
        }
    }
}
/// The title's plaques (the logo halves 512x128 and the menu panel pieces 128x128) are flat quads in the 3D scene at
/// z -2160..-2000; the time machine pierces the logo and scene geometry hides the panel's left side (as on the PC; the PS1
/// has no depth buffer). The playable build moves them closer (z x 0.85, BBLIT-Remaster's title_logo: in front of the
/// machine, still behind Bugs's ears). True for such an upload (by content hash).
pub fn is_plaque(w: u32, h: u32, rgba: &[u8]) -> bool {
    const LOGO_HASH: [u64; 3] = [0x577e2ba72124cdfd, 0xede588ae6a0bb30d, /* PS1 colours (the right half is ungraded alike) */ 0x121e2f5b1e935098];
    match (w, h) { (512, 128) => LOGO_HASH.contains(&fnv(rgba)), (128, 128) => panel_index(fnv(rgba)).is_some(), _ => false }
}
pub const PLAQUE_DEPTH: f32 = 0.85;
/// phase A, the title menu panel as the PS1 layers it (2026-12-18, checked against the PS1 frame: the whole frame shows,
/// Bugs' ears go over it): the panel at half its depth (-2000 -> -1000), depth test on: in front of the stage set and props
/// (their nearest vertices over the panel at -1075 .. -1250, ZPROBE 2026-12-18), behind Bugs (-760 .. -800)
pub const PANEL_PS1_DEPTH: f32 = 0.65;
// The title's copyright notice is a 512x64 texture (white on black); the playable build replaces it at upload with the
// same three lines rendered at 4x so they are crisp (2026-11-25), laid out like the
// original (2026-12-22): its face is Arial Bold stretched
// sideways by 1.22 to 1.24, so Liberation Sans Bold (Arial's widths; SIL OFL 1.1, assets/fonts/OFL-LiberationSans.txt)
// with every line stretched to the original's own extent. Recognised by content hash; the text is the notice's own wording.
// The button icons (title menu hints and text prompts): the two D-pad textures (128x128) and the four PlayStation
// buttons (32x32) are replaced at upload by 16x nearest-neighbour upscales, then sampled linearly: crisp pixels with
// smooth edges at any window size (2026-11-25).
// Also the eight in-text icon sprites (32x16 / 64x32: small buttons, golden carrot, clock; ).
//
const ICON_HASH: [u64; 28] = [0xcc81d2a399d47c4a, 0xd00979a94e95b96f, 0xa3eaba889afb9200, 0x253064b831491703, 0xe46fe2f183f00a6d, 0xe9689f2fe1a0dc57,
    0xd007506aab7e108c, 0xa36c6cf281cceefe, 0xa64ab9bfa2aaec10, 0x3e0bf43ab6fae1a, 0xb1ff620d63667333, 0xc8d16412882cb62d, 0x92aebd122c56d287, 0x5dd4d381c930e56c,
    // PS1 colours (ungraded), the same 14 in order
    0xacd7c000e17d4cfd, 0xac29dbb0626ce58d, 0x68bbea53f3ae3785, 0x3b7bec27f0aa3add, 0xcb861175fa8a5d75, 0x9deacb3df03025c5,
    0x12c1c970700e51e5, 0xead59010af385da5, 0x16e5d96478a00760, 0x05f2703285accf55, 0xd988661e1084b1bd, 0x52510bcdea03bb4d, 0x809f049dbfe38dad, 0xfe7eb198784486ed];
const COPYRIGHT_HASH: [u64; 2] = [0x8cfa2ac93dcb32c1, /* PS1 colours */ 0x72081d392cb99965];
const NOTICE_FONT: &[u8] = include_bytes!("../assets/fonts/LiberationSans-Bold.ttf");
/// In-text button icons per controller (PLAN 7b, 2026-11-26): the only button icon game text uses is Cross (icon character
/// 0xAC, "Press <X> to enter", "Press the <X> button to select"; the PS1 data has no ">D" markup in its strings either), the
/// in-text sprite (32x16; the 32x32 Cross is the DualShock model's button and stays). With Xbox / Nintendo / keyboard glyphs active they become our confirm
/// glyph of that style: square glyph centred in the sprite's 2:1 box, rows flipped to the upload's order.
/// The style is taken when the texture is uploaded (a level load). PlayStation: the original Cross.
fn confirm_glyph(w: u32, h: u32, rgba: &[u8]) -> Option<(u32, u32, Vec<u8>, &'static str)> {
    const CROSS_SMALL: [u64; 2] = [0xd007506aab7e108c, /* PS1 colours */ 0x12c1c970700e51e5];
    if !sim::features::on(sim::features::Feature::ButtonIcons) || (w, h) != (32, 16) { return None; }
    let k = fnv(rgba);
    // only the in-text sprite: the 32x32 Cross is also the DualShock model's button on the configuration screen
    // (2026-11-26 screenshot: an A on the PlayStation pad), so it stays
    if !CROSS_SMALL.contains(&k) { return None; }
    let auto_unused = GLYPH_STYLE.load(std::sync::atomic::Ordering::Relaxed) == 0 && crate::sdlwin::no_device_yet();
    let fam = crate::sdlwin::PAD_FAMILY.load(std::sync::atomic::Ordering::Relaxed);
    let style = if auto_unused && crate::sdlwin::pad_present() { if fam == 0 { 1 } else { fam } } else { glyph_style() };
    let name = match style { 2 => "xbox_confirm", 3 => "switch_confirm", 4 => "key_confirm", _ => return None };
    let px = GLYPHS.iter().find(|(n, _)| *n == name)?.1.to_vec();
    let px = if style == 2 { crate::padglyph::menu_icon("confirm").map(|i| scale_nearest(i, (64, 64), (128, 128))) } else { None }.unwrap_or(px);
    let (ow, oh) = (256usize, 128usize);
    let x0 = (ow - 128) / 2;
    let mut out = vec![0u8; ow * oh * 4];
    for y in 0..128 { let d = ((oh - 1 - y) * ow + x0) * 4; out[d..d + 512].copy_from_slice(&px[y * 512..(y + 1) * 512]); }
    Some((ow as u32, oh as u32, out, name))
}
/// The local texture pack (2026-11-25): files
/// <hash16>_<W>x<H>.rgba (FNV-1a 64 of the texture as uploaded, hex; RGBA in the upload's row order) in
/// $TEXPACK or <data dir>/renowhere/texpack replace that texture at upload. The files are made locally from the user's own
/// game (e.g. RealESRGAN x4 of the title frame) and never ship. Playable build only.
/// the texture pack's time and calls since the last pacer exit (advisor 2026-11-27: kept synchronous, measured per load;
/// renderhost stall_check reports and resets them)
pub static TP_NS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub static TP_N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// the texture pack's reads since the start (ns, calls), never reset: the level-entry summary takes differences
pub static TP_TOTAL: (std::sync::atomic::AtomicU64, std::sync::atomic::AtomicU64) = (std::sync::atomic::AtomicU64::new(0), std::sync::atomic::AtomicU64::new(0));
/// the texture pack's folder: TEXPACK, else <data>/texpack next to the saves folder
fn texpack_dir() -> Option<std::path::PathBuf> {
    sim::env_var!("TEXPACK").map(std::path::PathBuf::from).ok().or_else(|| crate::settings::saves_dir().and_then(|s| s.parent().map(|p| p.join("texpack"))))
}
/// the pack's colour tag (DM + advisor 2026-12-02): "ps1" (made from uploads without the PC colour grade, as "PS1
/// colours" uploads them) or "pc" (graded); <texpack>/colour.txt, missing = "pc" (every pack made before the tag).
/// None: no pack. The pack is keyed by the hash of the upload, so only a pack of the game's colours can match.
pub fn texpack_colour() -> Option<&'static str> {
    static C: std::sync::OnceLock<Option<&'static str>> = std::sync::OnceLock::new();
    *C.get_or_init(|| {
        if cfg!(test) { return None; } let d = texpack_dir()?;   // a test must not depend on what is installed here
        let any = std::fs::read_dir(&d).ok()?.flatten().any(|e| e.file_name().to_string_lossy().ends_with(".rgba"));
        if !any { return None; }
        Some(if std::fs::read_to_string(d.join("colour.txt")).map(|t| t.trim() == "ps1").unwrap_or(false) { "ps1" } else { "pc" })
    })
}
/// the colours the game uploads now
pub fn game_colour(ps1_tex_colours: bool) -> &'static str { if ps1_tex_colours { "ps1" } else { "pc" } }
fn pack_applies(see_through: bool) -> bool { !see_through }
#[cfg(test)]
#[test]
fn see_through_textures_are_not_taken_from_the_pack() { assert!(pack_applies(false)); assert!(!pack_applies(true)); }
#[cfg(test)]
#[test]
fn our_own_pictures_come_before_the_packs() {
    let s = include_str!("menudraw.rs"); let f = &s[s.find(concat!("pub fn replace_", "texture(")).unwrap()..];
    let at = |t: &str| f.find(t).unwrap_or_else(|| panic!("{t} is gone"));
    let pack = at("pack_applies(see_through) {");
    assert!(at("= confirm_glyph(") < pack && at("if is_notice(") < pack);
}
fn texpack(rgba: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    if !sim::features::on(sim::features::Feature::TexturePack) { return None; }
    // a pack of the other colours never matches: not looked up at all (the menu shows why, portmenu::inert)
    let want = game_colour(sim::features::on(sim::features::Feature::Ps1TexColours));
    if texpack_colour() != Some(want) {
        static SAID: std::sync::Once = std::sync::Once::new();
        if let Some(c) = texpack_colour() { SAID.call_once(|| eprintln!("[texpack] the pack is for the {c} colours, the game uses the {want} colours: not used")); }
        return None;
    }
    let t0 = std::time::Instant::now();
    let r = texpack_inner(rgba);
    let ns = t0.elapsed().as_nanos() as u64;
    TP_NS.fetch_add(ns, std::sync::atomic::Ordering::Relaxed); TP_N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    TP_TOTAL.0.fetch_add(ns, std::sync::atomic::Ordering::Relaxed); TP_TOTAL.1.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    r
}
fn texpack_inner(rgba: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    static DIR: std::sync::OnceLock<std::collections::HashMap<u64, (u32, u32, std::path::PathBuf)>> = std::sync::OnceLock::new();
    let list = DIR.get_or_init(|| {
        let d = texpack_dir();
        let mut v = std::collections::HashMap::new();
        if let Some(rd) = d.and_then(|d| std::fs::read_dir(d).ok()) { for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            let Some(stem) = n.strip_suffix(".rgba") else { continue };
            let Some((hx, wh)) = stem.split_once('_') else { continue };
            let Some((ws, hs)) = wh.split_once('x') else { continue };
            if let (Ok(hh), Ok(ww), Ok(hh2)) = (u64::from_str_radix(hx, 16), ws.parse::<u32>(), hs.parse::<u32>()) { v.insert(hh, (ww, hh2, e.path())); }
        } }
        if !v.is_empty() { eprintln!("[texpack] {} replacement(s), {} colours", v.len(), texpack_colour().unwrap_or("?")); }
        v
    });
    if list.is_empty() { return None; }
    let k = fnv(rgba);
    // TEXPACKLOG (diagnostic, 2026-12-02): every 50 lookups the pack's hits and misses so far (does the pack match the
    // uploads of this preset's colour handling?)
    if sim::env_var!("TEXPACKLOG").is_ok() {
        static HM: [std::sync::atomic::AtomicU32; 2] = [const { std::sync::atomic::AtomicU32::new(0) }; 2];
        let hit = list.contains_key(&k) as usize;
        let n = HM[1 - hit].fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        let (h, m) = (HM[0].load(std::sync::atomic::Ordering::Relaxed), HM[1].load(std::sync::atomic::Ordering::Relaxed));
        if (h + m) % 50 == 0 || (hit == 0 && n <= 3) { eprintln!("[texpacklog] hits {h} misses {m}{}", if hit == 0 { format!(" (miss {k:016x})") } else { String::new() }); }
    }
    let (w, h, p) = list.get(&k)?;
    let px = std::fs::read(p).ok().filter(|b| b.len() == (*w * *h * 4) as usize)?;
    // the title frame pieces at about their on-screen size (2026-11-26): the renderer
    // has no mipmaps, so a 2048 master minified to ~400 px flickers and looks soft; it is box-filtered (premultiplied)
    // down to the next power of two above the piece's size on screen (about 0.36 x the output height), at least 512
    if panel_index(k).is_some() && *w == *h && w.is_power_of_two() {
        let out_h = crate::sdlwin::with(|win| win.size().1).unwrap_or(1080) as f32;
        let target = ((out_h * 0.36) as u32).next_power_of_two().clamp(512, *w);
        if target < *w { let (nw, npx) = box_down(&px, *w as usize, (*w / target) as usize); eprintln!("[texpack] frame piece {k:016x}: {w} -> {nw} for output height {out_h}"); return Some((nw as u32, nw as u32, npx)); }
    }
    Some((*w, *h, px))
}
/// a square RGBA image box-filtered by an integer factor, colours averaged premultiplied (no dark fringe at alpha edges)
fn box_down(px: &[u8], n: usize, f: usize) -> (usize, Vec<u8>) {
    let m = n / f; let mut out = vec![0u8; m * m * 4];
    for y in 0..m { for x in 0..m {
        let (mut r, mut g, mut b, mut a) = (0u32, 0u32, 0u32, 0u32);
        for dy in 0..f { for dx in 0..f { let i = ((y * f + dy) * n + x * f + dx) * 4; let al = px[i + 3] as u32;
            r += px[i] as u32 * al; g += px[i + 1] as u32 * al; b += px[i + 2] as u32 * al; a += al; } }
        let o = (y * m + x) * 4;
        if a > 0 { out[o] = (r / a) as u8; out[o + 1] = (g / a) as u8; out[o + 2] = (b / a) as u8; }
        out[o + 3] = (a / (f * f) as u32) as u8;
    } }
    (m, out)
}
/// a texture upload of the game: a replacement (w, h, RGBA in the upload's row order) or None. A see-through texture (PS1
/// mode 0..3) is never taken from the texture pack: its transparency stays at the original's resolution there (the PS1's
/// codes), which made glows, stars and smoke blocky, and its invisible texels carry colour, which the PS1 blending takes
/// as covered (dark gaps in railings)
pub fn replace_texture(w: u32, h: u32, rgba: &[u8], see_through: bool) -> Option<(u32, u32, Vec<u8>)> {
    // the title's panel pieces as the Cleland frame (2026-11-27, advisor: playable build only; before the texture pack)
    if sim::env_var!("TITLELOG").is_ok() && (w, h) == (128, 128) && panel_index(fnv(rgba)).is_some() {
        eprintln!("[titlelog] panel piece uploaded, title_new_menus {} (feature {}): {}", title_new_menus(), new_menus(), if title_new_menus() { "swapped" } else { "kept" });
    }
    // phase A (title_input_v2): the original style keeps the game's own panel art (2026-12-18)
    // phase A: the game's own panel pieces, nearest-upscaled 4x (sampled linearly they stay sharp at the output resolution)
    if sim::features::on(sim::features::Feature::TitleInputV2) && (w, h) == (128, 128) && panel_index(fnv(rgba)).is_some() {
        const K: u32 = 4;
        let n = 128 * K;
        let mut out = vec![0u8; (n * n * 4) as usize];
        for y in 0..n { for x in 0..n { let s = (((y / K) * 128 + x / K) * 4) as usize; let d = ((y * n + x) * 4) as usize; out[d..d + 4].copy_from_slice(&rgba[s..s + 4]); } }
        return Some((n, n, out));
    }
    if title_new_menus() && !sim::features::on(sim::features::Feature::TitleInputV2) && (w, h) == (128, 128) {
        if let Some(i) = panel_index(fnv(rgba)) { return Some((512, 512, cleland_piece(i).to_vec())); }
    }
    // our own pictures before the pack's (2026-12-24): the notice's quad is made wide for our own picture, and the pack's one was
    // blurred and cut off on it; the pack's Cross hid the button icon of the player's controller
    if let Some((w, h, px, name)) = confirm_glyph(w, h, rgba) { eprintln!("[menudraw] in-text Cross icon as {name}"); return Some((w, h, px)); }
    if is_notice(w, h, rgba) { if let Some(n) = notice_picture() { return Some(n); } }
    if let Some(p) = crate::titlelogo::part(w, h, || fnv(rgba)).and_then(crate::titlelogo::picture) { return Some(p); }
    if pack_applies(see_through) { if let Some(t) = texpack(rgba) { return Some(t); } }
    if sim::features::on(sim::features::Feature::ReplacedTextures) && w <= 128 && h <= 128 && ICON_HASH.contains(&fnv(rgba)) {
        const K: u32 = 16;
        let (ow, oh) = (w * K, h * K);
        let mut out = vec![0u8; (ow * oh * 4) as usize];
        for y in 0..oh { for x in 0..ow {
            let s = (((y / K) * w + x / K) * 4) as usize; let d = ((y * ow + x) * 4) as usize;
            out[d..d + 4].copy_from_slice(&rgba[s..s + 4]);
        } }
        return Some((ow, oh, out));
    }
    None
}
fn notice_picture() -> Option<(u32, u32, Vec<u8>)> {
    let (ow, oh, out) = notice_upload()?;
    eprintln!("[menudraw] copyright notice replaced ({ow}x{oh}, Liberation Sans Bold)");
    Some((ow as u32, oh as u32, out))
}

/// the title's copyright notice, to be drawn crisp ("New textures" on)
pub fn is_notice(w: u32, h: u32, rgba: &[u8]) -> bool {
    sim::features::on(sim::features::Feature::ReplacedTextures) && (w, h) == (512, 64) && COPYRIGHT_HASH.contains(&fnv(rgba))
}

/// the crisp notice's picture and quad are this much wider than the game's, black at the sides: past both edges of a 32:9
/// output (4:3 x 2.67); what lies outside the picture is clipped
const NOTICE_WIDE: usize = 3;
/// a corner of the notice's quad moved out from the other end of its horizontal edge, so the quad is NOTICE_WIDE as wide about
/// its own centre: the text stays where it was
pub fn notice_corner(v: [f32; 3], other: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| v[i] + (v[i] - other[i]) * (NOTICE_WIDE - 1) as f32 / 2.0)
}
/// the notice as uploaded: in the middle of the black bar, bottom row first
fn notice_upload() -> Option<(usize, usize, Vec<u8>)> {
    let (w, h, img) = notice_image()?;
    let ow = w * NOTICE_WIDE;
    let mut out: Vec<u8> = [0, 0, 0, 255].repeat(ow * h);
    for y in 0..h {
        let d = (y * ow + (ow - w) / 2) * 4;
        out[d..d + w * 4].copy_from_slice(&img[(h - 1 - y) * w * 4..(h - y) * w * 4]);
    }
    Some((ow, h, out))
}

/// the notice's lines on its 512x64 texture, measured there: text, first and last + 1 ink column, baseline row
const NOTICE_LINES: [(&str, usize, usize, usize); 3] = [("LOONEY TUNES, characters, names and all related indicia", 11, 500, 18),
    ("are trademarks of Warner Bros. \u{a9} 1999.", 88, 423, 36), ("\u{a9} Infogrames 1999", 174, 334, 54)];
/// the original's capitals are 10 texels high, its white is 222
const NOTICE_CAP: usize = 10;

/// the notice at 4x, top row first: each line is drawn large, then averaged down to the original's height and line extent
fn notice_image() -> Option<(usize, usize, Vec<u8>)> {
    const K: usize = 4;
    const SS: usize = 4;   // the large drawing, per output pixel
    let white = crate::lettering::notice_white();
    let font = fontdue::Font::from_bytes(NOTICE_FONT, fontdue::FontSettings::default()).ok()?;
    let (ow, oh) = (512 * K, 64 * K);
    let mut img = vec![0u8; ow * oh * 4];
    for px in img.chunks_mut(4) { px[3] = 255; }
    let size = 1000.0 * (NOTICE_CAP * K * SS) as f32 / font.metrics('H', 1000.0).height as f32;
    for (text, x0, x1, base) in NOTICE_LINES {
        // the line's glyphs: (left, top against the baseline, metrics, coverage)
        let (mut pen, mut glyphs) = (0f32, Vec::new());
        for c in text.chars() {
            let (m, bm) = font.rasterize(c, size);
            if m.width > 0 { glyphs.push(((pen + m.xmin as f32).round() as i32, -(m.ymin + m.height as i32), m, bm)); }
            pen += m.advance_width;
        }
        let left = glyphs.iter().map(|g| g.0).min()?;
        let right = glyphs.iter().map(|g| g.0 + g.2.width as i32).max()?;
        let up = (-glyphs.iter().map(|g| g.1).min()?).max(0) as usize;
        let down = glyphs.iter().map(|g| g.1 + g.2.height as i32).max()?.max(0) as usize;
        let (up, down) = (up.div_ceil(SS), down.div_ceil(SS));   // output rows above and below the baseline
        let (lw, lh) = ((right - left) as usize, (up + down) * SS);
        let mut line = vec![0u8; lw * lh];
        for (x, y, m, bm) in &glyphs {
            for r in 0..m.height { for c in 0..m.width {
                let d = (y + (up * SS) as i32) as usize * lw + r * lw + (x - left) as usize + c;
                line[d] = line[d].max(bm[r * m.width + c]);
            } }
        }
        let tw = (x1 - x0) * K;
        let step = lw as f32 / tw as f32;
        for r in 0..up + down {
            let Some(oy) = (base * K + r).checked_sub(up).filter(|&y| y < oh) else { continue };
            for c in 0..tw {
                // the average over the source columns this pixel covers, the edge columns by their part
                let (a, b) = (c as f32 * step, ((c + 1) as f32 * step).min(lw as f32));
                let mut sum = 0f32;
                for sx in a as usize..(b.ceil() as usize).min(lw) {
                    let part = (b.min((sx + 1) as f32) - a.max(sx as f32)).max(0.0);
                    for sy in 0..SS { sum += part * line[(r * SS + sy) * lw + sx] as f32; }
                }
                let v = (sum / ((b - a) * SS as f32) * white / 255.0).round() as u8;
                let d = (oy * ow + x0 * K + c) * 4;
                img[d..d + 3].fill(v);
            }
        }
    }
    Some((ow, oh, img))
}

#[cfg(test)]
mod notice_tests {
    use super::*;
    /// every line starts, ends and stands where the original's does (within a texel), as white, and inside the texture
    #[test]
    fn the_notice_is_laid_out_like_the_original() {
        let _one = crate::menumode::ONE_TEST.lock().unwrap_or_else(|e| e.into_inner());
        let restyled = |on| sim::features::set(sim::features::Feature::RestyledMenus, on);
        restyled(true);
        assert_eq!(notice_image().unwrap().2.chunks(4).map(|p| p[0]).max(), Some(255), "Modern: the PlayStation's full white");
        restyled(false);
        let (w, h, img) = notice_image().unwrap();
        assert_eq!((w, h), (2048, 256));
        let lit = |x: usize, y: usize| img[(y * w + x) * 4] > 60;
        for (text, x0, x1, base) in NOTICE_LINES {
            let rows = (base - NOTICE_CAP) * 4..base * 4;
            let cols: Vec<usize> = (0..w).filter(|&x| rows.clone().any(|y| lit(x, y))).collect();
            assert!(cols[0].abs_diff(x0 * 4) <= 4 && (cols[cols.len() - 1] + 1).abs_diff(x1 * 4) <= 4, "{text}: {}..{}", cols[0], cols[cols.len() - 1]);
        }
        // the L: the capitals' height and a solid stem
        let stem: Vec<usize> = (0..h / 3).filter(|&y| lit(11 * 4 + 8, y)).collect();
        assert!(stem[0].abs_diff(8 * 4) <= 1 && (stem[stem.len() - 1] + 1).abs_diff(18 * 4) <= 1, "{}..{}", stem[0], stem[stem.len() - 1]);
        assert_eq!(img.chunks(4).map(|p| p[0]).max(), Some(222));
        assert!((0..w).all(|x| !lit(x, 0) && !lit(x, h - 1)));
    }
    /// the bar is wider, the text stays: a point of the text is drawn at the same place with the wide picture on the wide quad
    #[test]
    fn the_bar_is_wider_and_the_text_stays() {
        let _one = crate::menumode::ONE_TEST.lock().unwrap_or_else(|e| e.into_inner());
        let ((w, h, img), (ow, oh, out)) = (notice_image().unwrap(), notice_upload().unwrap());
        assert_eq!((ow, oh), (3 * w, h));
        for y in 0..h {
            let row = &out[y * ow * 4..(y + 1) * ow * 4];
            assert_eq!(row[w * 4..2 * w * 4], img[(h - 1 - y) * w * 4..(h - y) * w * 4]);
            assert!(row[..w * 4].iter().chain(&row[2 * w * 4..]).enumerate().all(|(i, &v)| v == if i % 4 == 3 { 255 } else { 0 }));
        }
        let (l, r) = ([-161.6, -113.4, -871.0], [160.7, -113.4, -871.0]);
        let (wl, wr) = (notice_corner(l, r), notice_corner(r, l));
        assert_eq!((wl[1], wl[2], wr[1], wr[2]), (l[1], l[2], r[1], r[2]));
        // the game's uv ends, 4.5 / 255 and 250.5 / 255: texel column 11 (the first of the text) in both
        let (u0, u1) = (4.5f32 / 255.0, 250.5f32 / 255.0);
        let at = |a: f32, b: f32, u: f32| a + (b - a) * (u - u0) / (u1 - u0);
        let (narrow, wide) = (at(l[0], r[0], 11.0 / 512.0), at(wl[0], wr[0], (512.0 + 11.0) / 1536.0));
        assert!((narrow - wide).abs() < 0.01, "{narrow} {wide}");
        assert!(wl[0] < -430.0 && wr[0] > 430.0);   // past a 32:9 output's edges (4:3's are at the narrow quad's ends)
    }
}

// Button hints (PLAN 7b, 2026-11-25): our own icons, the menu's 15 glyphs as raw 128x128 RGBA (tools/make_button_icons.py).
macro_rules! glyph { ($n:literal) => { include_bytes!(concat!("../assets/glyphs/", $n, ".rgba")) } }
const GLYPHS: [(&str, &[u8]); 15] = [
    ("ps_confirm", glyph!("ps_confirm")), ("ps_back", glyph!("ps_back")), ("ps_prev", glyph!("ps_prev")), ("ps_next", glyph!("ps_next")),
    ("xbox_confirm", glyph!("xbox_confirm")), ("xbox_back", glyph!("xbox_back")), ("xbox_prev", glyph!("xbox_prev")), ("xbox_next", glyph!("xbox_next")),
    ("switch_confirm", glyph!("switch_confirm")), ("switch_back", glyph!("switch_back")), ("switch_prev", glyph!("switch_prev")), ("switch_next", glyph!("switch_next")),
    ("key_confirm", glyph!("key_confirm")), ("key_back", glyph!("key_back")), ("key_next", glyph!("key_next")),
];
/// the Button icons setting (0 auto: the device used last, 1 PlayStation, 2 Xbox, 3 Nintendo, 4 keyboard), set by the menu
pub static GLYPH_STYLE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
/// the Icon style row: set at the start of the program (settings::apply_boot) and while a menu runs. Before 2026-12-23 only the open
/// menu set it, so a fixed style did nothing until Settings had been opened once
pub fn set_glyph_style(g: crate::settings::Glyphs) {
    use crate::settings::Glyphs::*;
    GLYPH_STYLE.store(match g { Auto => 0, PlayStation => 1, Xbox => 2, Nintendo => 3, Keyboard => 4 }, std::sync::atomic::Ordering::Relaxed);
}
thread_local! { static ICON_TEX: RefCell<HashMap<(usize, usize), retro_wgpu::TextureId>> = RefCell::new(HashMap::new()); }
/// draws a button icon (`n` x `n` RGBA, pixel art) with its middle at (cx, cy), `size` output pixels wide: enlarged or reduced
/// here with nearest sampling and set on whole pixels, as the overlay's own sampling is smooth
pub fn draw_icon(r: &mut GlRenderer, px: &'static [u8], n: usize, cx: f32, cy: f32, size: f32) {
    let nw = px.len() / (n * 4);   // (key caps are wider than high)
    let m = (size.round() as usize).clamp(8, 512);
    let mw = (size * nw as f32 / n as f32).round() as usize;
    let id = ICON_TEX.with(|t| {
        let mut t = t.borrow_mut();
        if let Some(id) = t.get(&(px.as_ptr() as usize, m)) { return Some(*id); }
        // a window being resized leaves sizes behind
        if t.len() >= 96 { for (_, id) in t.drain() { r.overlay_texture_free(id); } }
        let id = r.overlay_texture(mw as u32, m as u32, &scale_nearest(px, (nw, n), (mw, m))).ok()?;
        t.insert((px.as_ptr() as usize, m), id);
        Some(id)
    });
    let Some(id) = id else { return };
    let (x, y, mw, m) = ((cx - mw as f32 / 2.0).round(), (cy - m as f32 / 2.0).round(), mw as f32, m as f32);
    let mut v = Vec::new();
    quad(&mut v, x, y, x + mw, y + m, [0.0, 0.0, 1.0, 1.0], [1.0; 4]);
    r.overlay(Some(id), &v);
}
/// an RGBA picture of `from` (width, height) at `to`, each output pixel from the source pixel under its middle
fn scale_nearest(px: &[u8], from: (usize, usize), to: (usize, usize)) -> Vec<u8> {
    let at = |n: usize, m: usize| (0..m).map(move |i| (2 * i + 1) * n / (2 * m));
    let mut out = Vec::with_capacity(to.0 * to.1 * 4);
    for y in at(from.1, to.1) { for x in at(from.0, to.0) { out.extend_from_slice(&px[(y * from.0 + x) * 4..][..4]); } }
    out
}
/// the glyph style in use: 1 PlayStation, 2 Xbox, 3 Nintendo, 4 keyboard (Auto = the device used last, keyboard at first)
pub fn glyph_style() -> u8 { match GLYPH_STYLE.load(std::sync::atomic::Ordering::Relaxed) { 0 => match crate::sdlwin::last_device() { 0 => 4, d => d }, v => v } }
#[derive(Clone, Copy)]
struct Glyph { uv: [f32; 4], xmin: f32, ymin: f32, w: f32, h: f32, adv: f32 }
struct Atlas { px: f32, tex: retro_wgpu::TextureId, glyphs: HashMap<char, Glyph>, cap: f32 }

thread_local! {
    /// one atlas per text size in use (the pause menu draws three sizes per frame), most recent last
    static ATLAS: RefCell<Vec<Atlas>> = const { RefCell::new(Vec::new()) };
    static FONTOBJ: fontdue::Font = fontdue::Font::from_bytes(FONT, fontdue::FontSettings::default()).expect("menu font");
}

/// the characters the menu atlas holds: ASCII 32..126 and Latin-1's letters and signs (the menu's six languages,
/// 2026-12-01: translations; before, an accented letter had no glyph and was left out)
pub fn atlas_chars() -> impl Iterator<Item = char> {
    (' '..='~').chain('\u{a1}'..='\u{ff}').chain(['Œ', 'œ'])
}

/// the glyph atlas at `px` (atlas_chars, white with coverage alpha); up to four sizes are kept, the oldest freed
fn with_atlas<R>(r: &mut GlRenderer, px: f32, f: impl FnOnce(&Atlas) -> R) -> Option<R> {
    ATLAS.with(|cache| {
        let mut cache = cache.borrow_mut();
        let mut slot: Option<Atlas> = cache.iter().position(|a| (a.px - px).abs() <= 0.5).map(|i| cache.remove(i));
        if slot.is_none() && cache.len() >= 4 { let old = cache.remove(0); r.overlay_texture_free(old.tex); }
        if slot.is_none() {
            let (glyphs_px, cap) = FONTOBJ.with(|font| {
                let g: Vec<(char, fontdue::Metrics, Vec<u8>)> = atlas_chars().map(|c| { let (m, b) = font.rasterize(c, px); (c, m, b) }).collect();
                (g, font.metrics('H', px).height as f32)
            });
            const W: usize = 1024;
            // shelf packing with 1 px padding
            let (mut x, mut y, mut shelf) = (1usize, 1usize, 0usize);
            let mut place = Vec::new();
            for (_, m, _) in &glyphs_px {
                if x + m.width + 1 > W { x = 1; y += shelf + 1; shelf = 0; }
                place.push((x, y)); x += m.width + 1; shelf = shelf.max(m.height);
            }
            let h = (y + shelf + 1).next_power_of_two().max(64);
            let mut buf = vec![0u8; W * h * 4];
            let mut glyphs = HashMap::new();
            for ((c, m, cov), (gx, gy)) in glyphs_px.iter().zip(place) {
                for row in 0..m.height { for col in 0..m.width {
                    let d = ((gy + row) * W + gx + col) * 4;
                    buf[d] = 255; buf[d + 1] = 255; buf[d + 2] = 255; buf[d + 3] = cov[row * m.width + col];
                } }
                glyphs.insert(*c, Glyph {
                    uv: [gx as f32 / W as f32, gy as f32 / h as f32, (gx + m.width) as f32 / W as f32, (gy + m.height) as f32 / h as f32],
                    xmin: m.xmin as f32, ymin: m.ymin as f32, w: m.width as f32, h: m.height as f32, adv: m.advance_width,
                });
            }
            match r.overlay_texture(W as u32, h as u32, &buf) {
                Ok(tex) => slot = Some(Atlas { px, tex, glyphs, cap }),
                Err(e) => { eprintln!("[menudraw] atlas upload failed: {e}"); return None; }
            }
        }
        let a = slot?; let out = f(&a); cache.push(a);
        Some(out)
    })
}

/// >CPn colours as the PS1 draws them (2026-11-25, PS1 decompile, USA SLUS_008.38): its text sprite 0x80045150 uses vertex
/// colour 0x80 (the texture as is) and picks the font's CLUT by the colour code (table 0x8006d018, filled by 0x80044f20
/// from font objects 0x44 / 0x303 / 0x302 / 0x312 / 0x301); the glyphs are one-colour (CLUT index 0): 0 light grey
/// 200,192,192, 1 yellow 248,240,0, 2 green 32,216,0, 3 grey-blue 128,128,160 (TITLE.BZZ CLUTs at 144,497 and
/// 16/48/64,498; the PC's 0x44cfa0 tints a white font at 255 instead). 4 stays the port menu's dark text.
/// the launcher's colours (from the user's frame retraces): gold, the dark fill, the black edge
const GOLD: [f32; 4] = [174.0 / 255.0, 135.0 / 255.0, 53.0 / 255.0, 1.0];
const NAVY: [f32; 4] = [0.0, 0.0, 13.0 / 255.0, 1.0];
fn colour(n: usize) -> [f32; 4] {
    let c = |r: f32, g: f32, b: f32| [r / 255.0, g / 255.0, b / 255.0, 1.0];
    // 4 / 5 / 6: the launcher's navy, white, gold; 7 / 8: the pause menu's selection light gold and its dim grey (2026-11-27;
    // 0 is the grey of its rows)
    match n { 1 => c(248.0, 240.0, 0.0), 2 => c(32.0, 216.0, 0.0), 3 => c(128.0, 128.0, 160.0), 4 => NAVY, 5 => [1.0, 1.0, 1.0, 1.0], 6 => GOLD,
        7 => c(226.0, 180.0, 82.0), 8 => c(150.0, 145.0, 145.0), _ => c(200.0, 192.0, 192.0) }
}

/// one line of the game's text markup: (>CX, >CC, >CY, runs of (text, colour)); words joined by one space
pub fn parse(line: &str) -> (Option<i32>, Option<i32>, i32, Vec<(String, usize)>) {
    let (mut cx, mut cc, mut cy, mut col) = (None, None, 0, 0usize);
    let mut runs: Vec<(String, usize)> = Vec::new();
    let mut words = 0;
    for t in line.split_whitespace() {
        let num = |t: &str| t[3..].parse::<i32>().ok();
        if t.starts_with(">CX") { cx = num(t); }
        else if t.starts_with(">CC") { cc = num(t); }
        else if t.starts_with(">CY") { cy = num(t).unwrap_or(0); }
        else if t.starts_with(">CP") { col = num(t).unwrap_or(0).max(0) as usize; }
        else if t.starts_with('>') { }
        else {
            let sep = if words > 0 { " " } else { "" };
            match runs.last_mut() { Some((s, c)) if *c == col => { s.push_str(sep); s.push_str(t); } _ => runs.push((format!("{sep}{t}"), col)) }
            words += 1;
        }
    }
    (cx, cc, cy, runs)
}

/// the overlay's brightness (1 = as drawn): the title's fade (bbgpu::title_panel_place reads it from the plaques' vertex
/// colour), so the menu fades with the scene
static OVL_LIGHT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3f80_0000);
pub fn set_overlay_light(k: f32) { OVL_LIGHT.store(k.clamp(0.0, 1.0).to_bits(), std::sync::atomic::Ordering::Relaxed); }
fn quad(v: &mut Vec<OverlayVertex>, x0: f32, y0: f32, x1: f32, y1: f32, uv: [f32; 4], color: [f32; 4]) {
    let k = f32::from_bits(OVL_LIGHT.load(std::sync::atomic::Ordering::Relaxed));
    let color = [color[0] * k, color[1] * k, color[2] * k, color[3]];
    let p = |x, y, u, w| OverlayVertex { pos: [x, y], color, uv: [u, w] };
    let (a, b, c, d) = (p(x0, y0, uv[0], uv[1]), p(x1, y0, uv[2], uv[1]), p(x0, y1, uv[0], uv[3]), p(x1, y1, uv[2], uv[3]));
    v.extend_from_slice(&[a, b, c, b, d, c]);
}
// The frame of the pause menu and the title (2026-11-27 for both; advisor: playable build only (Feature::RestyledMenus), off
// keeps the game's own panel, no toggle): a public-domain ornament (assets/frame/README.txt), gold with dark lines, navy
// interior at alpha 210. Structure from a local-model draft; rewritten by Claude in review (the draft's slice edges
// ignored the scale for the fixed spans, mixed float and integer maths and left the title pieces unresampled).
const CLELAND: &[u8] = include_bytes!("../assets/frame/cleland_768x446.rgba");
const CL_W: usize = 768; const CL_H: usize = 446;
/// slice edges in source pixels: odd spans stretch. Only the art's plain strips stretch (2026-11-27:
/// the earlier 200..265 / 134..312 spans held ornament ovals that smeared): columns 205..209 and 551..554 are plain
/// in both bands, rows 156..159 and 266..269 on both sides (measured on the asset); every ornament keeps its shape
const CL_COLS: [f32; 6] = [0.0, 205.0, 209.0, 551.0, 554.0, 768.0];
const CL_ROWS: [f32; 6] = [0.0, 156.0, 159.0, 266.0, 269.0, 446.0];
/// the frame in two layers (2026-11-27: the title's frame looked different from Settings; advisor option D): FRAME =
/// the art with its see-through interior cut out, drawn by the same overlay 9-slice on the title and in Settings; FILL =
/// navy at alpha 210 under the art's silhouette, 3 px inside its outline and left-right symmetric (the title's right third
/// is its left one mirrored): the overlay draws it in Settings, the game's plaque carries it on the title (under its icons)
const CL_NAVY: [u8; 4] = [0, 0, 10, 210];
fn frame_layers() -> &'static (Vec<u8>, Vec<u8>) {
    static L: std::sync::OnceLock<(Vec<u8>, Vec<u8>)> = std::sync::OnceLock::new();
    L.get_or_init(|| {
        let (w, h) = (CL_W, CL_H);
        let mut frame = CLELAND.to_vec();
        for px in frame.chunks_mut(4) { if px[..] == CL_NAVY { px[3] = 0; } }
        let solid: Vec<bool> = CLELAND.chunks(4).map(|p| p[3] > 0).collect();
        // erosion by 3 (separable): the fill ends under opaque art, never at the antialiased outline
        let r = 3i32;
        let a: Vec<bool> = (0..w * h).map(|i| { let (x, y) = ((i % w) as i32, i / w); (-r..=r).all(|d| { let xx = x + d; xx >= 0 && (xx as usize) < w && solid[y * w + xx as usize] }) }).collect();
        let e: Vec<bool> = (0..w * h).map(|i| { let (x, y) = (i % w, (i / w) as i32); (-r..=r).all(|d| { let yy = y + d; yy >= 0 && (yy as usize) < h && a[yy as usize * w + x] }) }).collect();
        let mut fill = vec![0u8; w * h * 4];
        for y in 0..h { for x in 0..w { if e[y * w + x] && e[y * w + (w - 1 - x)] { fill[(y * w + x) * 4..][..4].copy_from_slice(&CL_NAVY); } } }
        (frame, fill)
    })
}
thread_local! { static FRAME_TEX: RefCell<Option<(retro_wgpu::TextureId, retro_wgpu::TextureId)>> = const { RefCell::new(None) }; }
/// the frame over (x0, y0)-(x1, y1) as overlay quads, k pixels per source pixel; `fill` = also the navy layer under it
fn draw_frame(r: &mut GlRenderer, x0: f32, y0: f32, x1: f32, y1: f32, k: f32, fill: bool) {
    let tex = FRAME_TEX.with(|t| {
        let mut t = t.borrow_mut();
        if t.is_none() { let (f, n) = frame_layers(); if let (Ok(a), Ok(b)) = (r.overlay_texture(CL_W as u32, CL_H as u32, f), r.overlay_texture(CL_W as u32, CL_H as u32, n)) { *t = Some((a, b)); } }
        *t
    });
    let Some((frame, navy)) = tex else { return };
    let mut v = Vec::new();
    frame_9slice(&mut v, x0, y0, x1, y1, k);
    if fill { r.overlay(Some(navy), &v); }
    r.overlay(Some(frame), &v);
}

/// destination edges of a 9-slice axis starting at `start` over `len`: even spans fixed at `k` per source pixel, the
/// odd (stretch) spans share the rest equally
fn slice_edges(src: &[f32], start: f32, len: f32, k: f32) -> Vec<f32> {
    let fixed: f32 = (0..src.len() - 1).step_by(2).map(|i| (src[i + 1] - src[i]) * k).sum();
    let st = (len - fixed).max(0.0) / ((src.len() - 1) / 2) as f32;
    let mut e = vec![start];
    for i in 0..src.len() - 1 { let d = if i % 2 == 0 { (src[i + 1] - src[i]) * k } else { st }; e.push(e[i] + d); }
    e
}
/// the frame as GPU quads over (x0, y0)-(x1, y1), `k` screen pixels per source pixel for the fixed spans
fn frame_9slice(v: &mut Vec<OverlayVertex>, x0: f32, y0: f32, x1: f32, y1: f32, k: f32) {
    let (xs, ys) = (slice_edges(&CL_COLS, x0, x1 - x0, k), slice_edges(&CL_ROWS, y0, y1 - y0, k));
    for r in 0..CL_ROWS.len() - 1 { for c in 0..CL_COLS.len() - 1 {
        let uv = [CL_COLS[c] / CL_W as f32, CL_ROWS[r] / CL_H as f32, CL_COLS[c + 1] / CL_W as f32, CL_ROWS[r + 1] / CL_H as f32];
        quad(v, xs[c], ys[r], xs[c + 1], ys[r + 1], uv, [1.0; 4]);
    } }
}
/// bilinear sample of straight-alpha RGBA (w x h, top row first) at pixel coordinates (x, y), averaged premultiplied
fn sample(src: &[u8], w: usize, h: usize, x: f32, y: f32) -> [u8; 4] {
    let (x, y) = (x.clamp(0.0, (w - 1) as f32), y.clamp(0.0, (h - 1) as f32));
    let (x0, y0) = (x.floor() as usize, y.floor() as usize);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let mut acc = [0f32; 4];
    for (xx, yy, wt) in [(x0, y0, (1.0 - fx) * (1.0 - fy)), (x1, y0, fx * (1.0 - fy)), (x0, y1, (1.0 - fx) * fy), (x1, y1, fx * fy)] {
        let i = (yy * w + xx) * 4; let a = src[i + 3] as f32 * wt;
        for c in 0..3 { acc[c] += src[i + c] as f32 * a; }
        acc[3] += a;
    }
    if acc[3] <= 0.0 { return [0; 4]; }
    [(acc[0] / acc[3]).round() as u8, (acc[1] / acc[3]).round() as u8, (acc[2] / acc[3]).round() as u8, acc[3].round().min(255.0) as u8]
}
/// a destination coordinate of a slice axis (edges `e`) -> the source pixel coordinate (edges `s`), for bilinear sampling
fn slice_map(p: f32, e: &[f32], s: &[f32]) -> f32 {
    let i = (0..e.len() - 1).find(|&i| p < e[i + 1]).unwrap_or(e.len() - 2);
    s[i] + (p - e[i]) / (e[i + 1] - e[i]).max(1e-3) * (s[i + 1] - s[i]) - 0.5
}
/// the frame's 9-slice rendered on the CPU into dw x dh RGBA (top row first; tests: the slice maths against the asset)
#[cfg(test)]
fn nine_slice_cpu(dw: usize, dh: usize, k: f32) -> Vec<u8> {
    let (xs, ys) = (slice_edges(&CL_COLS, 0.0, dw as f32, k), slice_edges(&CL_ROWS, 0.0, dh as f32, k));
    let map = slice_map;
    let sx: Vec<f32> = (0..dw).map(|x| map(x as f32 + 0.5, &xs, &CL_COLS)).collect();
    let mut out = vec![0u8; dw * dh * 4];
    for y in 0..dh {
        let sy = map(y as f32 + 0.5, &ys, &CL_ROWS);
        for x in 0..dw { out[(y * dw + x) * 4..][..4].copy_from_slice(&sample(CLELAND, CL_W, CL_H, sx[x], sy)); }
    }
    out
}
/// the plaque's own texture coordinates: every quad samples 0.017647 .. 0.982353 of its piece (measured 2026-11-27)
const PLAQUE_UV: (f32, f32) = (0.017647, 0.982353);
/// the title's two 128x128 panel pieces replaced (playable build) by the frame's navy FILL layer only (advisor option D):
/// the art itself is the overlay's (draw_frame), the plaque carries the fill under the game's icons. The title composes
/// [left | middle | left mirrored] on the pause panel's rectangle (bbgpu::title_panel_place), so a piece texel maps to its
/// third of a 1536 x 617 panel (k 0.575 = the overlay's band) through the plaque's sampled range PLAQUE_UV (its margins
/// continue the neighbouring third); 512 x 512, rows flipped to the upload's order
fn cleland_piece(i: usize) -> &'static [u8] {
    static PIECES: std::sync::OnceLock<[Vec<u8>; 2]> = std::sync::OnceLock::new();
    &PIECES.get_or_init(|| {
        let (pw, ph, k) = (1536f32, 617f32, 0.575f32);
        let (xs, ys) = (slice_edges(&CL_COLS, 0.0, pw, k), slice_edges(&CL_ROWS, 0.0, ph, k));
        let fill = &frame_layers().1;
        let (u0, u1) = PLAQUE_UV;
        let piece = |n: usize| {
            let mut out = vec![0u8; 512 * 512 * 4];
            for y in 0..512 {
                let py = ((y as f32 + 0.5) / 512.0 - u0) / (u1 - u0) * ph;
                for x in 0..512 {
                    let px = n as f32 * pw / 3.0 + ((x as f32 + 0.5) / 512.0 - u0) / (u1 - u0) * pw / 3.0;
                    if px < 0.0 || px >= pw || py < 0.0 || py >= ph { continue; }
                    let mut c = sample(fill, CL_W, CL_H, slice_map(px, &xs, &CL_COLS), slice_map(py, &ys, &CL_ROWS));
                    // opaque on the title (2026-11-30): the panel covers the logo as the
                    // original's does; the fill's 210 becomes 255, its anti-aliased edge scaled alike
                    c[3] = ((c[3] as f32 * 255.0 / 210.0).round()).min(255.0) as u8;
                    out[((511 - y) * 512 + x) * 4..][..4].copy_from_slice(&c);
                }
            }
            out
        };
        [piece(0), piece(1)]
    })[i]
}

/// the title plaque's own box as the game places it (top edge and half-width in units, measured each frame by
/// bbgpu::title_panel_place before it moves the plaque; NaN = not seen yet)
static TITLE_TOP: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x7fc0_0000);
static TITLE_HW: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x7fc0_0000);
pub fn set_title_box(top: f32, half_w: f32) {
    TITLE_TOP.store(top.to_bits(), std::sync::atomic::Ordering::Relaxed);
    TITLE_HW.store(half_w.to_bits(), std::sync::atomic::Ordering::Relaxed);
}
fn title_box() -> Option<(f32, f32)> {
    if !crate::menuhost::title_loaded() { return None; }
    let (t, w) = (f32::from_bits(TITLE_TOP.load(std::sync::atomic::Ordering::Relaxed)), f32::from_bits(TITLE_HW.load(std::sync::atomic::Ordering::Relaxed)));
    (t.is_finite() && w.is_finite() && w > 10.0).then_some((t, w))
}
/// The title's frame (2026-11-30): its top edge and width are
/// the game's own plaque box (the original's place, covering the logo as there), its height the pause panel's proportion
/// (115.2 of 286.8): the part under the plaque's own bottom holds the description and the hints. The title menu and
/// Settings opened from it use this one rectangle. panel_dy: the panel centre's offset in s0 units; panel_scale: its scale.
/// In levels the panel is centred at scale 1. (Replaces the 11-27 placement 10.8 units under the logo at 0.875.)
/// The frame's top lies TITLE_BAND units (x scale) above the plaque's top: the game's words sit just under its plaque's thin
/// edge, the Cleland border (14.4 units at scale 1, plus its ornament) must clear them.
const TITLE_BAND: f32 = 10.0;
pub fn panel_dy() -> f32 { match title_box() { Some((top, hw)) => { let k = hw / 143.4; top - TITLE_BAND * k + 57.6 * k } None => 0.0 } }
pub fn panel_scale() -> f32 { match title_box() { Some((_, hw)) => hw / 143.4, None => 1.0 } }
/// Selection animation (2026-11-30: glide + pulse). Per slot (0 sections, 1 rows, 2 actions, 3 title words): the box glides to a new
/// target in 0.2 s (linear); a menu that was not drawn for 0.3 s starts in place. The pulse:
/// a light copy of the box behind it, scaled about its centre while it fades, 5 keyframes 0.2 s apart,
/// looping every 0.8 s from the last move, in 30 Hz steps. Returns the box to draw and the pulse box with its alpha.
type Anim = Option<([f32; 4], [f32; 4], std::time::Instant, std::time::Instant)>;
thread_local! { static SEL_ANIM: RefCell<[Anim; 4]> = const { RefCell::new([None; 4]) }; }
fn sel_anim(slot: usize, target: [f32; 4]) -> ([f32; 4], [f32; 4], f32) {
    const KEY: [[f32; 3]; 5] = [[0.900, 0.900, 0.500], [0.940, 0.928, 0.430], [0.996, 0.968, 0.336], [1.069, 1.019, 0.211], [1.157, 1.081, 0.059]];
    let now = std::time::Instant::now();
    let lerp = |a: [f32; 4], b: [f32; 4], f: f32| std::array::from_fn::<f32, 4, _>(|i| a[i] + (b[i] - a[i]) * f);
    SEL_ANIM.with(|an| {
        let mut an = an.borrow_mut();
        let e = &mut an[slot.min(3)];
        // (from, to, glide start, last drawn)
        let cur = |st: &([f32; 4], [f32; 4], std::time::Instant, std::time::Instant)| lerp(st.0, st.1, ((now - st.2).as_secs_f32() / 0.2).min(1.0));
        match e {
            Some(st) if (now - st.3).as_secs_f32() < 0.3 => {
                if (0..4).any(|i| (st.1[i] - target[i]).abs() > 0.01) { let c = cur(st); *st = (c, target, now, now); } else { st.3 = now; }
            }
            _ => *e = Some((target, target, now - std::time::Duration::from_secs(1), now)),
        }
        // one animated thing at a time (2026-11-30): only the slot
        // that moved last glides and pulses; the others show a still box. Moves within 50 ms of each other (a new section
        // moves the row box too) go to the lower slot (the section).
        let me = e.unwrap();
        let newest = an.iter().enumerate().filter(|(i, o)| *i != slot.min(3) && o.is_some_and(|o| (now - o.3).as_secs_f32() < 0.3))
            .all(|(i, o)| { let o = o.unwrap(); if o.2 > me.2 + std::time::Duration::from_millis(50) { false } else if me.2 > o.2 + std::time::Duration::from_millis(50) { true } else { slot.min(3) < i } });
        let e = &mut an[slot.min(3)];
        if !newest { let st = e.as_mut().unwrap(); st.0 = st.1; return (target, target, 0.0); }
        let st = e.unwrap();
        let bx = cur(&st);
        // the pulse from the last move (the glide's start), 30 Hz steps
        let t = (((now - st.2).as_millis() % 800) as f32 * 3.0 / 100.0).floor() / 30.0;
        let k = ((t / 0.2) as usize).min(3);
        let f = ((t - k as f32 * 0.2) / 0.2).min(1.0);
        let (sx, sy, a) = (KEY[k][0] + (KEY[k + 1][0] - KEY[k][0]) * f, KEY[k][1] + (KEY[k + 1][1] - KEY[k][1]) * f, KEY[k][2] + (KEY[k + 1][2] - KEY[k][2]) * f);
        let (cx, cy, hw, hh) = ((bx[0] + bx[2]) / 2.0, (bx[1] + bx[3]) / 2.0, (bx[2] - bx[0]) / 2.0 * sx, (bx[3] - bx[1]) / 2.0 * sy);
        (bx, [cx - hw, cy - hh, cx + hw, cy + hh], a)
    })
}

/// "New menus" for the title, taken when a level (the title among them) loads (renderhost::r_level_entry): the title's frame
/// art (its textures, swapped at upload) and its layout (menuhost) follow one value per title visit, so a change in between
/// never mixes the gold frame with the game's layout (playtest 2026-12-02); the pause menu follows the toggle at once
static TITLE_NEW_MENUS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn latch_title_new_menus() { TITLE_NEW_MENUS.store(new_menus(), std::sync::atomic::Ordering::Relaxed); }
pub fn title_new_menus() -> bool { TITLE_NEW_MENUS.load(std::sync::atomic::Ordering::Relaxed) }

/// "New menus" (Feature::RestyledMenus) read live, at every drawn frame of the pause menu
pub fn new_menus() -> bool { sim::features::on(sim::features::Feature::RestyledMenus) }

/// the pause menu (2026-11-27, layout "side sections + description"): sections stacked left, a gold divider, the
/// rows right, one line about the selected row, the button hints. Units: s pixels per unit, origin at the screen centre;
/// the panel is 286.8 x 115.2 units (1.195 x 0.48 of the height, as wide as the title's frame).
fn draw_view(r: &mut GlRenderer, view: &crate::portmenu::View) {
    use crate::portmenu::{View, Value, TABS};
    let (w, h) = r.surface_size(); let (w, h) = (w as f32, h as f32);
    let s0 = (h / 240.0).min(w * 0.94 / 286.8);
    let s = s0 * panel_scale();
    let (cx, cy) = (w / 2.0, h / 2.0 + panel_dy() * s0);
    let (px, py) = (|x: f32| cx + x * s, |y: f32| cy + y * s);
    let lgold = colour(7); let grey = colour(0);
    let alpha = |c: [f32; 4], a: f32| [c[0], c[1], c[2], a];
    // untextured shapes in units
    let mut v: Vec<OverlayVertex> = Vec::new();
    let rect = |v: &mut Vec<OverlayVertex>, x0: f32, y0: f32, x1: f32, y1: f32, c: [f32; 4]| quad(v, px(x0), py(y0), px(x1), py(y1), [0.0; 4], c);
    // frame: the navy fill and the gold Cleland art (border bands 0.06 of the height, the approved mock); always since
    // the menus toggle went (2026-12-03)
    draw_frame(r, px(-143.4), py(-57.6), px(143.4), py(57.6), 14.4 * s / 134.0, true);
    let tri = |v: &mut Vec<OverlayVertex>, p: [(f32, f32); 3], c: [f32; 4]| for (x, y) in p { v.push(OverlayVertex { pos: [px(x), py(y)], color: c, uv: [0.0, 0.0] }); };
    // text lines per cap size, positions in deci-units (the markup's >CX / >CY are integers)
    let (mut big, mut mid, mut small, mut row_l) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    // the section tabs: their own list, drawn at the size that fits the frame (seven sections, 2026-11-30)
    let (mut tabl, mut tab_cap) = (Vec::new(), 4.92f32);
    let d = |u: f32| (u * 10.0).round() as i32;
    let mut sections = true;
    match view {
        // layout A (2026-11-30, the approved mock-up; like the title menu): the sections as a centred tab row under the
        // frame's top ornament, a gold divider, then Game: the volumes and the action row Continue / Quit Game; Display /
        // Graphics: two columns as the save slots (labels left, values right-aligned); Controls: one column. Selection as
        // the title's: a gold box and light-gold text. Units as above; text tops (the markup's >CY), cap heights per list.
        View::Settings { tab, rows, desc, restart, .. } => {
            let (tcap, rcap, acap) = (4.92f32, 4.3f32, 5.3f32);
            let sel_box = alpha(GOLD, 70.0 / 255.0);
            // the selection: pulse behind, then the gliding box (sel_anim)
            let sel = |v: &mut Vec<OverlayVertex>, slot: usize, x0: f32, y0: f32, x1: f32, y1: f32| {
                let (b, p, a) = sel_anim(slot, [x0, y0, x1, y1]);
                rect(v, p[0], p[1], p[2], p[3], [1.0, 0.93, 0.75, a * 0.55]);
                rect(v, b[0], b[1], b[2], b[3], sel_box);
            };
            // six sections (presets work, 2026-11-30): the tab row shrinks to the frame's inner width (about 236 units)
            let tabs_shown = match view { View::Settings { tabs, .. } => &TABS[..(*tabs).min(TABS.len())], _ => &TABS[..] };
            let (tcap, gap) = {
                let w0: f32 = tabs_shown.iter().map(|t| text_w(crate::i18n::tr(t), tcap)).sum::<f32>() + 14.7 * (tabs_shown.len() - 1) as f32;
                let k = (236.0 / w0).min(1.0);
                (tcap * k, 14.7 * k)
            };
            tab_cap = tcap;
            let tw: Vec<f32> = tabs_shown.iter().map(|t| text_w(crate::i18n::tr(t), tcap)).collect();
            let mut x = -(tw.iter().sum::<f32>() + gap * (tabs_shown.len() - 1) as f32) / 2.0;
            let ttop = -35.7 - tcap / 2.0;
            for (i, name) in tabs_shown.iter().enumerate() {
                if i == *tab { sel(&mut v, 0, x - 3.6, ttop - 3.3, x + tw[i] + 3.6, ttop + tcap + 3.3); }
                tabl.push(format!(">CX{} >CY{} >CP{} {} >W1 ", d(x), d(ttop), if i == *tab { 7 } else { 0 }, crate::i18n::tr(name)));
                x += tw[i] + gap;
            }
            rect(&mut v, -96.0, -27.3, 96.0, -26.94, alpha(GOLD, 160.0 / 255.0));
            // a grey row (portmenu::PortMenu::inert): colour 8, also when selected
            let code = |r: &crate::portmenu::RowView| if r.disabled { 8 } else if r.selected { 7 } else { 0 };
            let arrows = |v: &mut Vec<OverlayVertex>, x0: f32, x1: f32, c: f32| {
                tri(v, [(x0, c), (x0 + 2.9, c - 2.2), (x0 + 2.9, c + 2.2)], lgold);
                tri(v, [(x1, c), (x1 - 2.9, c - 2.2), (x1 - 2.9, c + 2.2)], lgold);
            };
            if *tab == 0 {
                // the volumes (rows with a gauge), English speech when shown (a value row), then the actions in one
                // centred row; with the value row the three rows close up (pitch 10, else 13.2 as before)
                let mut acts = Vec::new();
                let with_value = rows.iter().any(|r| matches!(r.value, Some(Value::Text(_))));
                let (mut yc, pitch) = if with_value { (-14.5f32, 10.0f32) } else { (-12.3f32, 13.2f32) };
                for row in rows.iter() {
                    let (lx, gx) = (-91.4f32, 10.0f32);
                    if let Some(Value::Text(t)) = &row.value {
                        let val = t.clone();
                        let (rx, vw) = (gx + 47.0, text_w(&val, rcap));
                        if row.selected { sel(&mut v, 1, lx - 4.0, yc - 4.8, rx + 7.2, yc + 4.8); arrows(&mut v, rx - vw - 6.2, rx + 5.8, yc); }
                        row_l.push(format!(">CX{} >CY{} >CP{} {} >W1 ", d(lx), d(yc - rcap / 2.0), code(row), row.label));
                        row_l.push(format!(">CX{} >CY{} >CP{} {val} >W1 ", d(rx - vw), d(yc - rcap / 2.0), code(row)));
                        yc += pitch;
                        continue;
                    }
                    let Some(Value::Gauge(n)) = row.value else { acts.push(row); continue };
                    if row.selected { sel(&mut v, 1, lx - 4.0, yc - 4.8, gx + 48.0, yc + 4.8); arrows(&mut v, gx - 5.0, gx + 47.0, yc); }
                    row_l.push(format!(">CX{} >CY{} >CP{} {} >W1 ", d(lx), d(yc - rcap / 2.0), code(row), row.label));
                    for i in 0..10u8 {
                        let bx = gx + 4.32 * i as f32;
                        let c = if i < n { if row.selected { lgold } else { grey } } else { [60.0 / 255.0, 60.0 / 255.0, 70.0 / 255.0, 1.0] };
                        rect(&mut v, bx, yc - 2.46, bx + 2.88, yc + 2.46, c);
                    }
                    yc += pitch;
                }
                let aw: Vec<f32> = acts.iter().map(|r| text_w(r.label, acap)).collect();
                let agap = 22.8;
                let mut x = -(aw.iter().sum::<f32>() + agap * (acts.len().max(1) - 1) as f32) / 2.0;
                let atop = 16.6 - acap / 2.0;
                for (i, row) in acts.iter().enumerate() {
                    if row.selected { sel(&mut v, 1, x - 3.0, atop - 3.3, x + aw[i] + 3.0, atop + acap + 3.3); }
                    big.push(format!(">CX{} >CY{} >CP{} {} >W1 ", d(x), d(atop), code(row), row.label));
                    x += aw[i] + agap;
                }
            } else {
                // two columns (one for up to three rows): label at lx, value right-aligned at rx
                let n = rows.len();
                let per = if n <= 3 { n } else { n.div_ceil(2) };
                let cols: &[(f32, f32)] = if n <= 3 { &[(-80.0, 80.0)] } else { &[(-121.3, -7.1), (8.9, 123.1)] };
                let (y0, pitch) = if per <= 3 { (-12.3, 12.7) } else { (-13.6, 10.8) };
                for (i, row) in rows.iter().enumerate() {
                    let (lx, rx) = cols[(i / per).min(cols.len() - 1)];
                    let yc = y0 + pitch * (i % per) as f32;
                    let top = yc - rcap / 2.0;
                    let val = match &row.value { Some(Value::Text(t)) => t.clone(), Some(Value::Gauge(g)) => format!("{g}"), None => String::new() };
                    let vw = text_w(&val, rcap);
                    if row.selected {
                        sel(&mut v, 1, lx - 4.0, yc - 4.8, rx + 7.2, yc + 4.8);
                        if !val.is_empty() && !row.disabled { arrows(&mut v, rx - vw - 6.2, rx + 5.8, yc); }
                    }
                    row_l.push(format!(">CX{} >CY{} >CP{} {} >W1 ", d(lx), d(top), code(row), row.label));
                    if !val.is_empty() { row_l.push(format!(">CX{} >CY{} >CP{} {val} >W1 ", d(rx - vw), d(top), code(row))); }
                }
            }
            rect(&mut v, -96.0, 27.12, 96.0, 27.48, alpha(GOLD, 160.0 / 255.0));
            // the help line; one that does not fit the panel (translations, and the longest English ones) goes on two
            // lines split at the word nearest the middle, each squeezed to the panel if still wider (>CW)
            let tag = if *restart { format!(" >CP2 {}", crate::i18n::tr("restart")) } else { String::new() };
            let tag_w = if *restart { text_w(&format!(" {}", crate::i18n::tr("restart")), 3.84) } else { 0.0 };
            const HELP_W: f32 = 240.0;
            if text_w(desc, 3.84) + tag_w <= HELP_W {
                small.push(format!(">CC0 >CY{} >CW{} >CP0 {desc}{tag} >W1 ", d(30.7), d(HELP_W)));
            } else {
                let words: Vec<&str> = desc.split(' ').collect();
                let half = (text_w(desc, 3.84) + tag_w) / 2.0;
                let k = (1..words.len()).min_by(|&a, &b| {
                    let wa = (text_w(&words[..a].join(" "), 3.84) - half).abs();
                    let wb = (text_w(&words[..b].join(" "), 3.84) - half).abs();
                    wa.partial_cmp(&wb).unwrap()
                }).unwrap_or(1);
                small.push(format!(">CC0 >CY{} >CW{} >CP0 {} >W1 ", d(28.4), d(HELP_W), words[..k].join(" ")));
                small.push(format!(">CC0 >CY{} >CW{} >CP0 {}{tag} >W1 ", d(33.6), d(HELP_W), words[k..].join(" ")));
            }
        }
        View::Quit { yes } => {
            sections = false;
            big.push(format!(">CC0 >CY{} >CP0 {} >W1 ", d(-20.0), crate::i18n::tr("Do you really want to quit?")));
            big.push(format!(">CC{} >CY{} >CP{} {} >W1 ", d(-20.0), d(-4.0), if *yes { 7 } else { 0 }, crate::i18n::tr("Yes")));
            big.push(format!(">CC{} >CY{} >CP{} {} >W1 ", d(20.0), d(-4.0), if *yes { 0 } else { 7 }, crate::i18n::tr("No")));
        }
    }
    r.overlay(None, &v);
    draw_hints(r, s, cx, cy, sections, &mut small);
    for (lines, cap) in [(big, 5.3f32), (mid, 4.92), (tabl, tab_cap), (row_l, 4.3), (small, 3.84)] {
        draw_text(r, &lines, s / 10.0, s / 10.0, cx, cy, (cap * 10.0, 0.0));
    }
}

/// the button hints under the panel: [confirm] Select  [back] Back  [prev][next] Section (the last only with sections);
/// glyphs drawn here, the labels pushed to `small` (deci-unit markup, cap 3.84)
fn draw_hints(r: &mut GlRenderer, s: f32, cx: f32, cy: f32, sections: bool, small: &mut Vec<String>) {
    let (px, py) = (|x: f32| cx + x * s, |y: f32| cy + y * s);
    let d = |u: f32| (u * 10.0).round() as i32;
    let pre = match glyph_style() { 1 => "ps", 2 => "xbox", 3 => "switch", _ => "key" };
    let find = |n: String| GLYPHS.iter().find(|(g, _)| *g == n).map(|g| g.0);
    let hx = if sections { None } else { *TITLE_HINT_X.lock().unwrap() };
    // the row's centre line; with the game's taller letters it moves up off the frame's bottom band (TITLE_HINT_DY)
    let hy = 43.2 - if hx.is_some() { TITLE_HINT_DY } else { 0.0 };
    let mut groups: Vec<(f32, Vec<&'static str>, &str)> = vec![
        (hx.map_or(-57.7, |h| h[0]), find(format!("{pre}_confirm")).into_iter().collect(), crate::i18n::tr("Select")),
        (hx.map_or(-12.3, |h| h[1]), find(format!("{pre}_back")).into_iter().collect(), crate::i18n::tr("Back")),
    ];
    if sections { groups.push((27.1, [find(format!("{pre}_prev")), find(format!("{pre}_next"))].into_iter().flatten().collect(), crate::i18n::tr("Section"))); }
    // each group at its place, or after the previous group's label when that one is longer (translations)
    let mut end = f32::MIN;
    for (x, glyphs, label) in groups {
        let mut gx = x.max(end + 6.0);
        for name in glyphs {
            let own = name.strip_prefix("xbox_").and_then(crate::padglyph::menu_icon).map(|i| (i, 64));
            if let Some((icon, n)) = own.or_else(|| GLYPHS.iter().find(|(n, _)| *n == name).map(|g| (g.1, 128))) { draw_icon(r, icon, n, px(gx + 3.6), py(hy), 7.2 * s); }
            gx += 8.16;
        }
        small.push(format!(">CX{} >CY{} >CP8 {label} >W1 ", d(gx - 0.96 + 1.44), d(hy - 1.92)));
        end = gx - 0.96 + 1.44 + text_w(label, 3.84);
    }
}

/// draws the menu over this frame (call before present); nothing when it is closed
pub fn draw(r: &mut GlRenderer) {
    crate::langscreen::draw(r);
    // the title's strings at the game's own 4:3 scale (its panel and icons are drawn by the game)
    if let (Some(t), true) = (TITLE.lock().unwrap().clone(), VIEW.lock().unwrap().is_none()) {
        let (w, h) = r.surface_size(); let (w, h) = (w as f32, h as f32);
        let (sx, sy, tcx, tcy) = (h / 384.0, h / 240.0, w / 2.0, h / 2.0);
        // the title's menu on the pause panel (its frame is the game's plaque, placed by bbgpu): the selection's bar, the
        // description and the hints as in the pause menu
        if let Some(desc) = *TITLE_PANEL.lock().unwrap() {
            let s0 = (h / 240.0).min(w * 0.94 / 286.8);
            let s = s0 * panel_scale();
            let mut v = Vec::new();
            for line in &t {
                let (lx, lc, ly, runs) = parse(line);
                if !runs.iter().any(|(_, c)| *c == 7) { continue; }
                let cw = line.split_whitespace().find_map(|k| k.strip_prefix(">CW").and_then(|v| v.parse::<f32>().ok()));
                // the word's drawn width in pixels, as draw_text (GAME_TEXT cap at sy, squeezed to >CW)
                let word: String = runs.iter().map(|(t, _)| t.as_str()).collect();
                let tw = text_w(word.trim(), GAME_TEXT.0) * sy;
                let tw = match cw { Some(m) if tw > m * sx => m * sx, _ => tw };
                let px0 = match (lx, lc) { (Some(x), _) => tcx + x as f32 * sx, (None, Some(c)) => tcx + c as f32 * sx - tw / 2.0, _ => continue };
                // the selection: pulse behind, then the gliding box (sel_anim, slot 3; pixels)
                let (b, p, a) = sel_anim(3, [px0 - 4.0 * sx, tcy + (ly as f32 + 0.7) * sy, px0 + tw + 4.0 * sx, tcy + (ly as f32 + 9.5) * sy]);
                quad(&mut v, p[0], p[1], p[2], p[3], [0.0; 4], [1.0, 0.93, 0.75, a * 0.55]);
                quad(&mut v, b[0], b[1], b[2], b[3], [0.0; 4], [1.0, 1.0, 1.0, 22.0 / 255.0]);
            }
            let (cx, cy) = (w / 2.0, h / 2.0 + panel_dy() * s0);
            // the frame's art over the plaque's fill, by the same code and rectangle as Settings
            if PLAQUE_DRAWN.load(std::sync::atomic::Ordering::Relaxed) {
                draw_frame(r, cx - 143.4 * s, cy - 57.6 * s, cx + 143.4 * s, cy + 57.6 * s, 14.4 * s / 134.0, false);
            }
            quad(&mut v, cx - 96.0 * s, cy + 27.12 * s, cx + 96.0 * s, cy + 27.48 * s, [0.0; 4], [GOLD[0], GOLD[1], GOLD[2], 160.0 / 255.0]);
            r.overlay(None, &v);
            let mut small = vec![format!(">CC0 >CY307 >CP0 {desc} >W1 ")];
            draw_hints(r, s, cx, cy, false, &mut small);
            if !TITLE_GAME_LETTERS.load(std::sync::atomic::Ordering::Relaxed) { draw_text(r, &small, s / 10.0, s / 10.0, cx, cy, (38.4, 0.0)); }
        }
        draw_text(r, &t, sx, sy, tcx, tcy, GAME_TEXT);
        let frame = draw_title_frame(r);
        if let Some(mut gs) = TITLE_GLYPHS.lock().unwrap().clone() {
            // the page's rows show as the growing frame reaches them
            if let (Some(b), true) = (frame, TITLE_FRAME.lock().unwrap().is_some()) { gs.retain(|g| g.y + g.h < b - 6.0); }
            // PAUSELOG (diagnostic): how many game glyphs the overlay draws, once per change
            if sim::env_var!("PAUSELOG").is_ok() { thread_local! { static N: std::cell::Cell<usize> = const { std::cell::Cell::new(usize::MAX) }; } if N.with(|n| n.replace(gs.len())) != gs.len() { eprintln!("[pausedraw] overlay draws {} game glyphs", gs.len()); } }
            // OVLGLYPHS=0 (diagnostic): our letters left out; any letter still in the picture is the game's own
            if sim::env_var!("OVLGLYPHS").as_deref() != Ok("0") { draw_game_glyphs(r, &gs, sx, sy, tcx, tcy); }
        }
    }
    let Some(view) = VIEW.lock().unwrap().clone() else {
        if let Some(gs) = PAUSE_HINT.lock().unwrap().clone() {
            let (w, h) = r.surface_size(); let (w, h) = (w as f32, h as f32);
            draw_game_glyphs(r, &gs, h / 384.0, h / 240.0, w / 2.0, h / 2.0);
        }
        return;
    };
    draw_view(r, &view);
}

/// text lines of the game's markup at layout scale `s` around (cx, cy), in the port font with a shadow
/// sx / sy: units to pixels across / down (the game's 512x240 screen on a 4:3 area is not square: h/384 by h/240)
/// the game's own texts restyled: cap height and top offset in units, measured against the original font (2026-11-25:
/// its capitals are 24 px at 1080 = 5.3 units, their top 2.2 units below the glyph row's y)
const GAME_TEXT: (f32, f32) = (5.8, 2.2);   // 5.8: capitals 24 px, small capitals 19 px at 1080 as the original (W measured)
/// `cap_top`: (cap height, top offset) in units
/// the width in units of a line drawn by draw_text at cap height `cap` units (the same advances and tracking)
fn text_w(t: &str, cap: f32) -> f32 {
    FONTOBJ.with(|f| {
        let ratio = (f.metrics('H', 100.0).height as f32 / 100.0).max(0.1);
        let adv: f32 = t.chars().map(|c| f.metrics(c, 100.0).advance_width).sum();
        adv / 100.0 * cap / ratio + 0.2037 * cap * (t.chars().count().max(1) - 1) as f32
    })
}

fn draw_text(r: &mut GlRenderer, lines: &[String], sx: f32, s: f32, cx: f32, cy: f32, cap_top: (f32, f32)) {
    // text: cap height 7 virtual units; the font size from the font's own cap ratio
    let c = cap_top.0 * s;
    let cap_ratio = FONTOBJ.with(|f| f.metrics('H', 100.0).height as f32 / 100.0).max(0.1);
    let px = c / cap_ratio;
    let track = 0.2037 * c;
    let sh = (0.6 * s).max(1.0);
    let Some((tex, v)) = with_atlas(r, px, |a| {
        let mut out = Vec::new();
        for line in lines {
            let (lx, lc, ly, runs) = parse(line);
            let mut width: f32 = runs.iter().flat_map(|(t, _)| t.chars()).map(|ch| a.glyphs.get(&ch).map_or(0.0, |g| g.adv) + track).sum::<f32>() - track;
            // >CWn: the original's width in units; a wider word is squeezed to it (the title's restyled words)
            let max_w = line.split_whitespace().find_map(|t| t.strip_prefix(">CW").and_then(|v| v.parse::<f32>().ok())).map(|v| v * sx);
            let squeeze = match max_w { Some(m) if width > m && width > 0.0 => m / width, _ => 1.0 };
            width *= squeeze;
            let start = match (lx, lc) { (Some(x), _) => cx + x as f32 * sx, (None, Some(k)) => cx + k as f32 * sx - width / 2.0, _ => cx - width / 2.0 };
            let base = cy + (ly as f32 + cap_top.1) * s + a.cap.max(c * 0.9);
            let mut glyphs = Vec::new();
            let mut pen = start;
            for (t, col) in &runs { for ch in t.chars() { if let Some(g) = a.glyphs.get(&ch) {
                if g.w > 0.0 { glyphs.push((pen + g.xmin * squeeze, base - (g.ymin + g.h), *g, colour(*col), squeeze)); }
                pen += (g.adv + track) * squeeze;
            } } }
            for (gx, gy, g, _, q) in &glyphs { quad(&mut out, gx + sh, gy + sh, gx + sh + g.w * q, gy + sh + g.h, g.uv, [0.0, 0.0, 0.0, 0.7]); }
            for (gx, gy, g, col, q) in &glyphs { quad(&mut out, *gx, *gy, gx + g.w * q, gy + g.h, g.uv, *col); }
        }
        (a.tex, out)
    }) else { return };
    r.overlay(Some(tex), &v);
}

#[cfg(test)]
mod tests {
    /// playtest 2026-12-02: the title follows "New menus" as taken at the title's load, a later change waits for the next one
    #[test]
    fn title_new_menus_latched_per_visit() {
        use sim::features::{set, Feature};
        let _one = crate::menumode::ONE_TEST.lock().unwrap_or_else(|e| e.into_inner());
        set(Feature::RestyledMenus, true);
        super::latch_title_new_menus();
        assert!(super::title_new_menus());
        set(Feature::RestyledMenus, false);
        assert!(super::title_new_menus(), "unchanged until the next load");
        assert!(!super::new_menus(), "the pause menu follows at once");
        super::latch_title_new_menus();
        assert!(!super::title_new_menus());
        set(Feature::RestyledMenus, true);
        super::latch_title_new_menus();
    }


    use super::*;

    /// width report (cargo test -- --ignored --nocapture width_report): the widest help line and label per language
    #[test]
    #[ignore]
    fn width_report() {
        let descs: Vec<&str> = crate::i18n::TABLE.iter().map(|(k, _)| *k).filter(|k| k.len() > 30).collect();
        for lang in 0..6u8 {
            let w = |s: &'static str| crate::i18n::tr_in(lang, s);
            let mut d: Vec<(f32, &str)> = descs.iter().map(|k| (text_w(w(k), 3.84) + text_w(w("restart"), 3.84), w(k))).collect();
            d.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());
            let mut l: Vec<(f32, &str)> = crate::i18n::TABLE.iter().filter(|(k, _)| k.len() <= 30).map(|(k, _)| (text_w(w(k), 4.3), w(k))).collect();
            l.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());
            println!("lang {lang}: desc+restart {:.1} {:?} | {:.1} {:?} || label {:.1} {:?} | {:.1} {:?}", d[0].0, d[0].1, d[1].0, d[1].1, l[0].0, l[0].1, l[1].0, l[1].1);
        }
        let en = |s: &'static str| text_w(s, 3.84);
        println!("en reference: {:.1}", en("MSAA edges, + alpha coverage for cut-outs, SSAA all, SMAA cheap, FSR 1 renders smaller and upscales"));
    }

    /// every settings row in every language with every value it can take fits its column (label, gap, the value with
    /// its arrows; the layout of draw's two-column rows)
    #[test]
    fn title_panel_descriptions_fit() {
        // centred under the separator (-96..96 at the panel's scale), cap 3.84; 180 leaves the edge room
        let mut bad = Vec::new();
        for d in ["Play from this save file", "Video, sound and controls", "Back to the save files", "Load the chosen save file",
                  "Start a new game", "Quit to the desktop", "Choose a save file"] {
            for lang in 0..6u8 {
                let t = crate::i18n::tr_in(lang, d);
                if lang != 0 && t == d { bad.push(format!("lang {lang}: {d:?} not translated")); }
                let w = text_w(t, 3.84);
                if w > 180.0 { bad.push(format!("lang {lang}: {t:?} = {w:.1}")); }
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    #[test]
    fn rows_fit_in_every_language() {
        use crate::portmenu::{Nav, PortMenu, View, Value};
        let mut bad = Vec::new();
        for tab in 1..crate::portmenu::TABS.len() {
            let n = crate::portmenu::section(tab).len();
            // the column (rx - lx) plus 1.8: the estimate of gap and arrows is a little wide (English "Right stick camera" + "Analog" = 115.1 fits on screen)
            let width = if n <= 3 { 161.8 } else { 116.0 };
            for row in 0..n {
                let mut m = PortMenu::default();
                // every tab, the technical ones included ("Show advanced" on)
                m.open_pause(crate::settings::PortSettings { show_advanced: true, ..Default::default() }, true);
                if tab >= m.tab_count() { continue; }
                for _ in 0..tab { m.nav(Nav::NextTab); }
                for _ in 0..row { m.nav(Nav::Down); }
                let mut seen: Vec<(&'static str, String)> = Vec::new();
                for _ in 0..10 {
                    if let Some(View::Settings { rows, .. }) = m.view(80, 100) {
                        let r = &rows[row];
                        let v = match &r.value { Some(Value::Text(t)) => t.clone(), _ => String::new() };
                        if !seen.iter().any(|(_, x)| *x == v) { seen.push((r.label, v)); }
                    }
                    m.nav(Nav::Right);
                    if !m.open { break; }
                }
                for lang in 0..6u8 {
                    for (label, v) in &seen {
                        let (l, val) = (crate::i18n::tr_in(lang, label), crate::i18n::tr_value_in(lang, v));
                        let w = text_w(l, 4.3) + 4.0 + if val.is_empty() { 0.0 } else { text_w(&val, 4.3) + 6.2 };
                        if w > width { bad.push(format!("lang {lang} tab {tab}: {l:?} + {val:?} = {w:.1} > {width}")); }
                    }
                }
            }
        }
        // the Europe edition's row (the loop above sees the US tabs): a two-column tab
        for lang in 0..6u8 { for v in ["Never", "First start", "Every start"] {
            let (l, val) = (crate::i18n::tr_in(lang, "Language screen"), crate::i18n::tr_value_in(lang, crate::portmenu::tab_value(crate::portmenu::Item::LangScreen, v)));
            let w = text_w(l, 4.3) + 4.0 + text_w(&val, 4.3) + 6.2;
            if w > 116.0 { bad.push(format!("lang {lang} tab 3: {l:?} + {val:?} = {w:.1} > 116")); }
        } }
        // the Game tab: the volume labels before their gauges (lx -91.4 .. gauge at 10 - 5), the actions in one row
        for lang in 0..6u8 {
            for k in ["Music Volume", "Sound FX"] {
                let w = text_w(crate::i18n::tr_in(lang, k), 4.3);
                if w > 91.4 + 5.0 - 3.0 { bad.push(format!("lang {lang} tab 0: {:?} = {w:.1}", crate::i18n::tr_in(lang, k))); }
            }
            // English speech (another game language only): label at lx -91.4, value right-aligned at 57 with its arrows
            if lang != 0 {
                for v in ["On", "Off"] {
                    let w = text_w(crate::i18n::tr_in(lang, "English speech"), 4.3) + 4.0 + text_w(&crate::i18n::tr_value_in(lang, v), 4.3) + 6.2;
                    if w > 57.0 + 91.4 { bad.push(format!("lang {lang} tab 0: English speech + {v} = {w:.1}")); }
                }
            }
            let acts = text_w(crate::i18n::tr_in(lang, "Continue"), 5.3) + 22.8 + text_w(crate::i18n::tr_in(lang, "Quit Game"), 5.3);
            if acts > 180.0 { bad.push(format!("lang {lang} tab 0: actions {acts:.1}")); }
        }
        assert!(bad.is_empty(), "rows too wide:\n{}", bad.join("\n"));
    }

    #[test]
    fn every_translated_letter_in_the_atlas() {
        let have: std::collections::HashSet<char> = atlas_chars().collect();
        for (k, t) in crate::i18n::TABLE {
            for s in std::iter::once(k).chain(t.iter()) {
                for c in s.chars() { assert!(have.contains(&c), "{c:?} of {s:?} not in the menu atlas"); }
            }
        }
        FONTOBJ.with(|f| for c in atlas_chars().filter(|c| c.is_alphabetic()) { assert!(f.lookup_glyph_index(c) != 0, "menu font lacks {c:?}"); });
    }
    #[test]
    fn cleland_asset_size() { assert_eq!(CLELAND.len(), CL_W * CL_H * 4); }
    #[test]
    fn slice_edges_fixed_and_stretch() {
        // fixed spans at k, the two stretch spans share the rest; the last edge is the far side
        let e = slice_edges(&CL_COLS, 10.0, 1000.0, 0.5);
        assert_eq!(e.len(), 6);
        assert!((e[1] - (10.0 + 102.5)).abs() < 1e-3 && (e[5] - 1010.0).abs() < 1e-3);
        assert!(((e[2] - e[1]) - (e[4] - e[3])).abs() < 1e-3);
        assert!(((e[3] - e[2]) - 342.0 * 0.5).abs() < 1e-3);
    }
    #[test]
    fn nine_slice_cpu_matches_the_asset_at_scale_one() {
        // at the asset's own size and k = 1 the outer spans map 1:1: there the output is the asset (up to rounding)
        let out = nine_slice_cpu(CL_W, CL_H, 1.0);
        assert_eq!(out.len(), CLELAND.len());
        // the outer fixed columns map 1:1 (the two stretch strips are 4 and 3 px wide, so the middle moves by half a pixel)
        let worst = out.chunks(4).zip(CLELAND.chunks(4)).enumerate().filter(|(i, (_, b))| { let x = i % CL_W; b[3] == 255 && (x < 205 || x >= 554) })
            .map(|(_, (a, b))| (0..4).map(|c| (a[c] as i32 - b[c] as i32).abs()).max().unwrap()).max().unwrap();
        assert!(worst <= 1, "worst {worst}");
    }
    #[test]
    fn cleland_pieces() {
        for i in 0..2 { assert_eq!(cleland_piece(i).len(), 512 * 512 * 4); }
        // the middle piece's centre is the navy fill; the left piece's outer column at the sampled range's start is the
        // panel's edge, which the eroded fill does not reach (the overlay's art is there)
        let p = cleland_piece(1); let c = (256 * 512 + 256) * 4;
        // opaque on the title (2026-11-30, covers the logo as the original's panel): the navy at alpha 255
        assert_eq!(&p[c..c + 4], &[CL_NAVY[0], CL_NAVY[1], CL_NAVY[2], 255]);
        let p0 = cleland_piece(0); let x = (PLAQUE_UV.0 * 512.0) as usize; let c = (256 * 512 + x) * 4;
        assert_eq!(p0[c + 3], 0);
        // the fill layer never covers art-free pixels; the frame layer has no interior left
        let (frame, fill) = frame_layers();
        assert!(fill.chunks(4).zip(CLELAND.chunks(4)).all(|(f, a)| f[3] == 0 || a[3] > 0));
        assert!(frame.chunks(4).all(|p| p[..] != CL_NAVY));
    }

    #[test]
    fn parse_header() {
        let (x, c, y, runs) = parse(">CC0 >CY-70 >CP1 Video    >CP3 Sound    >CP3 Controls >W1 ");
        assert_eq!((x, c, y), (None, Some(0), -70));
        assert_eq!(runs, vec![("Video".to_string(), 1), (" Sound Controls".to_string(), 3)]);
    }
    #[test]
    fn parse_rows() {
        assert_eq!(parse(">CX-180 >CY-38 >CP3 Widescreen >W1 "), (Some(-180), None, -38, vec![("Widescreen".to_string(), 3)]));
        assert_eq!(parse(">CX35 >CY-50 >CP2 IIIII >W1 "), (Some(35), None, -50, vec![("IIIII".to_string(), 2)]));
        assert_eq!(parse(">CC0 >CY46 Return >W1 "), (None, Some(0), 46, vec![("Return".to_string(), 0)]));
    }
}
