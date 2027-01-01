//! Launcher drawing (SDL3 2D renderer): the game's pixel art and letters scaled with nearest filtering straight to the
//! window's resolution, folder names and error details in a smooth font (fontdue). All positions are layout units
//! (1280 x 720, centred in the window); `s` output pixels per unit.
use sdl3_sys::everything::*;
use crate::art::{box_down, Image};
use crate::gameart::{open_panel, ArtSet, PixFont};
use crate::theme::{Rgb, Theme};
use std::collections::HashMap;

pub const W: f32 = 1280.0;
pub const H: f32 = 720.0;

const BODY_FONT: &[u8] = include_bytes!("../../render/assets/fonts/NotoSans-Regular.ttf");

/// the button prompts (Kenney Input Prompts, CC0; render/assets/glyphs): confirm and back per device
macro_rules! prompt { ($n:literal) => { include_bytes!(concat!("../../render/assets/glyphs/", $n, ".rgba")) } }
const PROMPTS: [[&[u8]; 2]; 4] = [[prompt!("key_confirm"), prompt!("key_back")], [prompt!("xbox_confirm"), prompt!("xbox_back")],
                                  [prompt!("ps_confirm"), prompt!("ps_back")], [prompt!("switch_confirm"), prompt!("switch_back")]];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Device { Keys = 0, Xbox = 1, PlayStation = 2, Nintendo = 3 }

#[derive(Clone, Copy, PartialEq)]
pub enum Al { Left, Centre, Right }

type Tex = *mut SDL_Texture;

pub struct Gfx {
    pub win: *mut SDL_Window,
    pub ren: *mut SDL_Renderer,
    th: &'static Theme,
    body: fontdue::Font,
    font: PixFont,
    letters: HashMap<char, (Tex, f32, f32)>,
    lines: HashMap<(u32, String), (Tex, f32, f32)>,
    panel: Option<(Tex, f32, f32)>,
    icon: Option<(Tex, f32, f32)>,
    logo: Option<[(Tex, f32, f32); 2]>,
    sharp_logo: Option<(Tex, f32, f32)>,
    prompts: HashMap<(u8, u8, u32), Tex>,
    room_tex: Vec<Image>,
    room: Option<(Tex, (i32, i32))>,
    /// the window size last seen and since when (the room is drawn again once a resize has settled)
    seen: ((i32, i32), std::time::Instant),
    pub s: f32,
    o: (f32, f32),
    size: (i32, i32),
    /// test builds: every text that is wider than its place, or (gallery) lies outside the window
    pub clipped: Vec<String>,
}

impl Gfx {
    pub fn new(th: &'static Theme, kept: Option<Kept>) -> Result<Gfx, String> {
        unsafe {
            if !SDL_Init(SDL_INIT_VIDEO | SDL_INIT_GAMEPAD) { return Err(sdl_error()); }
            let (mut win, mut ren) = (std::ptr::null_mut(), std::ptr::null_mut());
            let title = std::ffi::CString::new(th.app).unwrap_or_default();
            // test aid: LAUNCHER_WINDOW=<w>x<h>
            let size = std::env::var("LAUNCHER_WINDOW").ok().and_then(|v| Kept::read(&v)).or(kept).unwrap_or(Kept { w: W as i32, h: H as i32, whole: false });
            let whole = if size.whole { SDL_WINDOW_MAXIMIZED } else { SDL_WindowFlags(0) };
            if !SDL_CreateWindowAndRenderer(title.as_ptr(), size.w, size.h, SDL_WINDOW_RESIZABLE | SDL_WINDOW_HIGH_PIXEL_DENSITY | whole, &mut win, &mut ren) { return Err(sdl_error()); }
            SDL_SetWindowMinimumSize(win, 640, 360);
            SDL_SetRenderVSync(ren, 1);
            SDL_SetRenderDrawBlendMode(ren, SDL_BLENDMODE_BLEND);
            let mut g = Gfx { win, ren, th, body: fontdue::Font::from_bytes(BODY_FONT, fontdue::FontSettings::default())?, font: PixFont::default(),
                letters: HashMap::new(), lines: HashMap::new(), panel: None, icon: None, logo: None, sharp_logo: None, prompts: HashMap::new(), room_tex: Vec::new(), room: None,
                seen: ((0, 0), std::time::Instant::now()), s: 1.0, o: (0.0, 0.0), size: (0, 0), clipped: Vec::new() };
            g.set_art(ArtSet::own(th));
            g.resize();
            Ok(g)
        }
    }

    /// other art (the disc's, once it is there): the textures made from the last set are dropped
    pub fn set_art(&mut self, a: ArtSet) {
        let old = self.letters.drain().map(|(_, l)| l.0).chain(self.panel.take().map(|p| p.0)).chain(self.icon.take().map(|p| p.0))
            .chain(self.logo.take().into_iter().flatten().map(|p| p.0)).chain(self.room.take().map(|r| r.0)).collect::<Vec<_>>();
        for t in old { unsafe { SDL_DestroyTexture(t); } }
        let tex = |g: &Gfx, i: &Image| g.texture(i, false).map(|t| (t, i.w as f32, i.h as f32));
        let p = &self.th.panel;
        self.panel = tex(self, &open_panel(&a.panel, p.open_w, p.open_h, p.col, p.row));
        self.icon = tex(self, &a.icon);
        self.logo = a.logo.as_ref().and_then(|(l, s)| Some([tex(self, s)?, tex(self, l)?]));
        self.font = a.font;
        self.room_tex = a.room;
    }

    fn texture(&self, img: &Image, smooth: bool) -> Option<Tex> {
        unsafe {
            let t = SDL_CreateTexture(self.ren, SDL_PIXELFORMAT_ABGR8888, SDL_TEXTUREACCESS_STATIC, img.w as i32, img.h as i32);
            if t.is_null() { return None; }
            SDL_UpdateTexture(t, std::ptr::null(), img.px.as_ptr() as _, (img.w * 4) as i32);
            SDL_SetTextureBlendMode(t, SDL_BLENDMODE_BLEND);
            SDL_SetTextureScaleMode(t, if smooth { SDL_SCALEMODE_LINEAR } else { SDL_SCALEMODE_NEAREST });
            Some(t)
        }
    }

    fn resize(&mut self) {
        let (mut w, mut h) = (0, 0);
        unsafe { SDL_GetCurrentRenderOutputSize(self.ren, &mut w, &mut h); }
        let (w, h) = (w.max(1), h.max(1));
        self.s = (w as f32 / W).min(h as f32 / H);
        self.o = ((w as f32 - W * self.s) / 2.0, (h as f32 - H * self.s) / 2.0);
        self.size = (w, h);
        if self.seen.0 != (w, h) { self.seen = ((w, h), std::time::Instant::now()); }
    }

    /// a window position (output pixels) in layout units
    pub fn unit(&self, x: f32, y: f32) -> (f32, f32) { ((x - self.o.0) / self.s, (y - self.o.1) / self.s) }

    /// starts a frame: the window's size, then the room
    pub fn begin(&mut self) {
        self.resize();
        let stale = self.room.is_none_or(|r| r.1 != self.size);
        if stale && (self.room.is_none() || self.seen.1.elapsed().as_millis() > 150) {
            let (w, h) = self.size;
            let img = crate::room::render(&self.th.room, &self.room_tex, w as usize, h as usize, self.s, self.o);
            if let Some(t) = self.texture(&img, false) {
                if let Some((old, _)) = self.room.replace((t, self.size)) { unsafe { SDL_DestroyTexture(old); } }
            }
        }
        unsafe {
            SDL_SetRenderDrawColor(self.ren, 0, 0, 0, 255);
            SDL_RenderClear(self.ren);
            if let Some((t, _)) = self.room { SDL_RenderTexture(self.ren, t, std::ptr::null(), std::ptr::null()); }
        }
    }

    pub fn present(&self) { unsafe { SDL_RenderPresent(self.ren); } }

    /// `t` with its left top at (x, y) and size (w, h) in units: whole output pixels, so equal pictures stay equal
    fn blit(&self, t: Tex, x: f32, y: f32, w: f32, h: f32, c: Rgb, a: u8) {
        let dst = SDL_FRect { x: (self.o.0 + x * self.s).round(), y: (self.o.1 + y * self.s).round(), w: (w * self.s).round().max(1.0), h: (h * self.s).round().max(1.0) };
        unsafe {
            SDL_SetTextureColorMod(t, c.0, c.1, c.2);
            SDL_SetTextureAlphaMod(t, a);
            SDL_RenderTexture(self.ren, t, std::ptr::null(), &dst);
        }
    }

    pub fn panel(&self) { if let Some((t, w, h)) = self.panel { let p = &self.th.panel; self.blit(t, p.x, p.y, w * p.k, h * p.k, (255, 255, 255), 255); } }

    /// the window's height in pixels
    pub fn lines(&self) -> i32 { self.size.1 }

    /// the logo traced from the player's own disc in the language of the game (crate::titlelogo); None: the game's own again
    pub fn set_sharp_logo(&mut self, i: Option<&Image>) {
        let new = i.and_then(|i| Some((self.texture(i, true)?, i.w as f32, i.h as f32)));
        if let Some(old) = std::mem::replace(&mut self.sharp_logo, new) { unsafe { SDL_DestroyTexture(old.0); } }
    }

    /// the game's logo, or the launcher's name before there is one
    pub fn logo(&mut self) {
        // it lies on the texture's points, 1.5 units each, and is wider to the right; its shadow has its own outline
        if let Some(l) = self.sharp_logo {
            let (w, h) = (crate::titlelogo::POINTS.0 as f32 * 1.5, crate::titlelogo::POINTS.1 as f32 * 1.5);
            self.blit(l.0, 262.0, 18.0, w, h, (0, 0, 0), 110);
            self.blit(l.0, 256.0, 10.0, w, h, (255, 255, 255), 255);
            return;
        }
        match self.logo {
            Some([sh, l]) => { self.blit(sh.0, 262.0, 18.0, sh.1 * 1.5, sh.2 * 1.5, (255, 255, 255), 230); self.blit(l.0, 256.0, 10.0, l.1 * 1.5, l.2 * 1.5, (255, 255, 255), 255); }
            None => { let k = 7.0; self.text(self.th.app, W / 2.0, 34.0, k, self.th.colours.sel, Al::Centre); }
        }
    }

    /// the progress icon, `light` 0..1
    pub fn icon(&self, x: f32, y: f32, k: f32, light: f32) {
        if let Some((t, w, h)) = self.icon { let v = (light.clamp(0.0, 1.0) * 255.0) as u8; self.blit(t, x, y, w * k, h * k, (v, v, v), 255); }
    }

    /// `text` with what the pixel font draws differently: three dots, plain dashes
    fn plain(s: &str) -> String { s.replace('…', "...").replace(['–', '—'], "-").replace('’', "'") }
    pub fn width(&self, s: &str, k: f32) -> f32 { self.font.width(&Self::plain(s)) as f32 * k }

    /// one line in the game's letters: k units per texel, `y` = the top of the 16-row line cell (capitals: rows 4 to 13)
    pub fn text(&mut self, s: &str, x: f32, y: f32, k: f32, c: Rgb, al: Al) {
        let s = &Self::plain(s);
        let w = self.font.width(s) as f32 * k;
        let mut x = match al { Al::Left => x, Al::Centre => x - w / 2.0, Al::Right => x - w };
        self.check(s, x, w);
        for ch in s.chars() {
            if let Some((t, tw, th, top)) = self.letter(ch) {
                self.blit(t, x + k, y + (top + 1.0) * k, tw * k, th * k, (0, 0, 0), 190);
                self.blit(t, x, y + top * k, tw * k, th * k, c, 255);
            }
            x += self.font.adv(ch) as f32 * k;
        }
    }

    fn letter(&mut self, ch: char) -> Option<(Tex, f32, f32, f32)> {
        let ch = if self.font.letters.contains_key(&ch) { ch } else if ch == ' ' || ch == '\u{a0}' { return None } else { '?' };
        let l = self.font.letters.get(&ch)?;
        let (top, w, h) = (l.top as f32, l.img.w as f32, l.img.h as f32);
        if let Some(t) = self.letters.get(&ch) { return Some((t.0, w, h, top)); }
        if l.img.w == 0 || l.img.h == 0 { return None; }
        let t = self.texture(&l.img, false)?;
        self.letters.insert(ch, (t, w, h));
        Some((t, w, h, top))
    }

    fn check(&mut self, s: &str, x: f32, w: f32) { if cfg!(feature = "gallery") && (x < 20.0 || x + w > W - 20.0) { self.clipped.push(format!("outside the window: {s}")); } }

    /// the largest of the sizes `ks` at which `s` fits `w` (the smallest if none does)
    pub fn fit_k(&mut self, s: &str, w: f32, ks: &[f32]) -> f32 {
        ks.iter().copied().find(|&k| self.width(s, k) <= w).unwrap_or_else(|| {
            if cfg!(feature = "gallery") { self.clipped.push(format!("too wide: {s}")); }
            ks.last().copied().unwrap_or(1.5)
        })
    }

    /// `s` broken into lines for a place of w x h, in the largest of the sizes that fits
    pub fn fit(&mut self, s: &str, w: f32, h: f32, ks: &[f32]) -> (f32, Vec<String>) {
        let mut last = (1.5, Vec::new());
        for &k in ks {
            let l = wrap(s, w, |s| self.width(s, k));
            let ok = l.len() as f32 * LINE * k <= h;
            // the lines are centred: as narrow as they can be without another line, so none is left with one word
            let (mut l, mut v) = (l, w);
            while v > w * 0.5 { v -= w * 0.02; let n = wrap(s, v, |s| self.width(s, k)); if n.len() > l.len() || n.iter().any(|x| self.width(x, k) > w) { break; } l = n; }
            last = (k, l);
            if ok { return last; }
        }
        if cfg!(feature = "gallery") { self.clipped.push(format!("too tall: {s}")); }
        last
    }

    // --- the smooth font (folder names, error details)
    pub fn small_width(&self, px: f32, s: &str) -> f32 { s.chars().map(|c| self.body.metrics(c, px).advance_width).sum() }
    /// characters the font lacks (it has no CJK) are shown as '?'
    pub fn known(&self, s: &str) -> String { s.chars().map(|c| if c == ' ' || self.body.lookup_glyph_index(c) != 0 { c } else { '?' }).collect() }

    pub fn small(&mut self, s: &str, x: f32, y: f32, px: f32, c: Rgb, al: Al) {
        if s.is_empty() { return; }
        let w = self.small_width(px, s);
        let x = match al { Al::Left => x, Al::Centre => x - w / 2.0, Al::Right => x - w };
        self.check(s, x, w);
        let Some((t, tw, th)) = self.line(px, s) else { return };
        let (tw, th) = (tw / self.s, th / self.s);
        self.blit(t, x + 1.5, y + 1.5, tw, th, (0, 0, 0), 200);
        self.blit(t, x, y, tw, th, c, 255);
    }

    /// a line drawn once at the window's resolution (white, coverage as alpha), then kept
    fn line(&mut self, px: f32, s: &str) -> Option<(Tex, f32, f32)> {
        let out = px * self.s;
        let key = ((out * 8.0) as u32, s.to_string());
        if let Some(v) = self.lines.get(&key) { return Some(*v); }
        // progress lines change all the time: do not keep every one of them
        if self.lines.len() > 200 { for (_, (t, _, _)) in self.lines.drain() { unsafe { SDL_DestroyTexture(t); } } }
        let lm = self.body.horizontal_line_metrics(out)?;
        let (w, h) = ((self.small_width(out, s).ceil() as usize).max(1) + 2, (lm.ascent - lm.descent).ceil() as usize + 2);
        let mut buf = vec![255u8; w * h * 4];
        for p in buf.chunks_exact_mut(4) { p[3] = 0; }
        let mut pen = 0.0f32;
        for c in s.chars() {
            let (m, cov) = self.body.rasterize(c, out);
            let gx = (pen + m.xmin as f32).round() as i32 + 1;
            let gy = (lm.ascent - m.height as f32 - m.ymin as f32).round() as i32 + 1;
            for (i, &a) in cov.iter().enumerate() {
                let (x, y) = (gx + (i % m.width) as i32, gy + (i / m.width) as i32);
                if x < 0 || y < 0 || x as usize >= w || y as usize >= h { continue; }
                let d = (y as usize * w + x as usize) * 4 + 3;
                buf[d] = buf[d].max(a);
            }
            pen += m.advance_width;
        }
        let t = self.texture(&Image { w: w as u32, h: h as u32, px: buf }, true)?;
        self.lines.insert(key, (t, w as f32, h as f32));
        Some((t, w as f32, h as f32))
    }

    /// a button prompt: confirm (0) or back (1) as the device in use labels it
    pub fn prompt(&mut self, d: Device, which: u8, x: f32, y: f32, size: f32) {
        // reduced by whole steps first: a 128-pixel picture drawn at 32 would lose lines
        let f = ((128.0 / (size * self.s)) as u32).clamp(1, 4);
        let f = if f == 3 { 2 } else { f };
        let key = (d as u8, which, f);
        if !self.prompts.contains_key(&key) {
            let px = box_down(PROMPTS[d as usize][which as usize], 128, 128, f as usize);
            let Some(t) = self.texture(&Image { w: 128 / f, h: 128 / f, px }, true) else { return };
            self.prompts.insert(key, t);
        }
        self.blit(self.prompts[&key], x, y, size, size, (255, 255, 255), 255);
    }
}

/// texel rows from one line to the next (the game: 13; one more leaves room for accents over capitals)
pub const LINE: f32 = 14.0;

pub fn wrap(s: &str, max: f32, width: impl Fn(&str) -> f32) -> Vec<String> { wrap_by(s, max, &width) }
fn wrap_by(s: &str, max: f32, width: &dyn Fn(&str) -> f32) -> Vec<String> {
    // paragraphs begin on a line of their own
    if s.contains('\n') { return s.split('\n').flat_map(|p| wrap_by(p, max, width)).collect(); }
    let mut lines = Vec::new();
    let mut cur = String::new();
    for word in s.split(' ').filter(|w| !w.is_empty()) {
        let cand = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
        if !cur.is_empty() && width(&cand) > max { lines.push(std::mem::take(&mut cur)); cur = word.to_string(); } else { cur = cand; }
        // a word longer than the line (a path in an error): broken after its last \\ / _ - . that fits, else where the line ends
        while width(&cur) > max && cur.chars().count() > 1 {
            let mut fits = cur.chars().next().map_or(0, |c| c.len_utf8());   // at least one character, whatever the width
            let mut nice = 0;
            for (i, c) in cur.char_indices() {
                let end = i + c.len_utf8();
                if width(&cur[..end]) > max { break; }
                fits = end;
                if "\\/_-.".contains(c) { nice = end; }
            }
            // a break near the start would leave a ragged line: only one in the second half counts
            let rest = cur.split_off(if nice * 2 >= fits { nice } else { fits });
            lines.push(std::mem::replace(&mut cur, rest));
        }
    }
    if !cur.is_empty() { lines.push(cur); }
    lines
}

impl Drop for Gfx {
    fn drop(&mut self) {
        // the textures go with their renderer
        unsafe { SDL_DestroyRenderer(self.ren); SDL_DestroyWindow(self.win); SDL_Quit(); }
    }
}

fn sdl_error() -> String { unsafe { std::ffi::CStr::from_ptr(SDL_GetError()).to_string_lossy().into_owned() } }

/// The window as it was left: its size, and whether it filled the screen. launcher.cfg keeps it as `1280x720` or `1280x720 whole`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Kept { pub w: i32, pub h: i32, pub whole: bool }

impl Kept {
    pub fn read(s: &str) -> Option<Kept> {
        let (size, whole) = match s.trim().split_once(' ') { Some((a, b)) => (a, b == "whole"), None => (s.trim(), false) };
        let (w, h) = size.split_once('x')?;
        let k = Kept { w: w.parse().ok()?, h: h.parse().ok()?, whole };
        // smaller than the layout can be read, or larger than any screen: somebody's typing error
        ((640..=16384).contains(&k.w) && (360..=16384).contains(&k.h)).then_some(k)
    }
    pub fn write(&self) -> String { format!("{}x{}{}", self.w, self.h, if self.whole { " whole" } else { "" }) }
}

impl Gfx {
    /// how the window is now; a window that fills the screen keeps the size it had before, `before`
    pub fn kept(&self, before: Option<Kept>) -> Option<Kept> {
        let (mut w, mut h) = (0, 0);
        let whole = unsafe { SDL_GetWindowFlags(self.win) & SDL_WINDOW_MAXIMIZED != SDL_WindowFlags(0) };
        if whole { return Some(Kept { whole, ..before.unwrap_or(Kept { w: W as i32, h: H as i32, whole }) }); }
        unsafe { SDL_GetWindowSize(self.win, &mut w, &mut h) }.then_some(Kept { w, h, whole })
    }
}

#[cfg(test)]
mod tests {
    use super::Kept;

    #[test]
    fn the_window_is_read_as_it_was_written() {
        for k in [Kept { w: 1280, h: 720, whole: false }, Kept { w: 900, h: 600, whole: true }] { assert_eq!(Kept::read(&k.write()), Some(k)); }
        for s in ["", "x", "1280", "1280x", "10x10", "99999x720", "-5x400"] { assert_eq!(Kept::read(s), None, "{s}"); }
    }
    use super::wrap;
    #[test]
    fn wrap_breaks_long_words() {
        let w = |s: &str| s.chars().count() as f32;
        assert_eq!(wrap("one two three", 7.0, w), ["one two", "three"]);
        assert_eq!(wrap("C:\\aaaaaaaaaaaa end", 8.0, w), ["C:\\aaaaa", "aaaaaaa", "end"]);
        assert!(wrap("", 8.0, w).is_empty());
        assert_eq!(wrap("ab", 0.0, w), ["a", "b"]);
        assert_eq!(wrap("one\ntwo three", 9.0, w), ["one", "two three"]);
        // an error with a long path (0.4.3: it ran out of the window at both sides)
        let e = "No such file: 'C:\\Users\\x\\Downloads\\renowhere-0.4.2-windows-x64\\renowhere-data\\build-cache\\tools\\ghidra\\ghidra_12.2_PUBLIC\\Debug'";
        let l = wrap(e, 40.0, w);
        assert!(l.iter().all(|x| w(x) <= 40.0), "{l:?}");
        assert_eq!(l.concat().replace(' ', ""), e.replace(' ', ""), "nothing is lost");
        assert!(l[1].ends_with(['\\', '-', '_', '.']), "{l:?}");
        assert_eq!(wrap("aa\u{e4}\u{e4}bb", 2.0, w), ["aa", "\u{e4}\u{e4}", "bb"]);
    }
}
