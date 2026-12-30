//! Launcher drawing helpers (SDL3 2D renderer + fontdue). Local-model draft (spec/gfx.md); text, cover, init fixed in review.
use sdl3_sys::everything::*;
use crate::art::Image;
use std::collections::HashMap;

/// the game's menu colours (render/src/menudraw.rs colour(): gold, navy, 7 light gold = selection, 0 / 8 greys)
pub const GOLD: (u8, u8, u8) = (174, 135, 53);
pub const LGOLD: (u8, u8, u8) = (226, 180, 82);
pub const TEXT: (u8, u8, u8) = (200, 192, 192);
pub const NAVY: (u8, u8, u8) = (0, 0, 13);
pub const WHITE: (u8, u8, u8) = (240, 240, 240);
pub const GREY: (u8, u8, u8) = (120, 120, 120);

#[derive(Clone, Copy, PartialEq)]
pub enum FontId { Title, Body }

const TITLE_FONT: &[u8] = include_bytes!("../../render/assets/fonts/BowlbyOneSC-Regular.ttf");
const BODY_FONT: &[u8] = include_bytes!("../../render/assets/fonts/NotoSans-Regular.ttf");

pub struct Gfx {
    pub win: *mut SDL_Window,
    pub ren: *mut SDL_Renderer,
    title: fontdue::Font,
    body: fontdue::Font,
    cache: HashMap<(u8, u32, String), (*mut SDL_Texture, f32, f32)>,
}

impl Gfx {
    pub fn new() -> Result<Gfx, String> {
        unsafe {
            if !SDL_Init(SDL_INIT_VIDEO | SDL_INIT_GAMEPAD) {
                return Err(sdl_error());
            }

            let mut win: *mut SDL_Window = std::ptr::null_mut();
            let mut ren: *mut SDL_Renderer = std::ptr::null_mut();

            if !SDL_CreateWindowAndRenderer(c"reNowhere".as_ptr(), 960, 600,
                SDL_WINDOW_RESIZABLE | SDL_WINDOW_HIGH_PIXEL_DENSITY,
                &mut win, &mut ren) {
                return Err(sdl_error());
            }

            SDL_SetRenderVSync(ren, 1);
            SDL_SetRenderLogicalPresentation(ren, 960, 600, SDL_LOGICAL_PRESENTATION_LETTERBOX);
            SDL_SetRenderDrawBlendMode(ren, SDL_BLENDMODE_BLEND);

            let title = fontdue::Font::from_bytes(TITLE_FONT, fontdue::FontSettings::default())?;
            let body = fontdue::Font::from_bytes(BODY_FONT, fontdue::FontSettings::default())?;

            Ok(Gfx {
                win,
                ren,
                title,
                body,
                cache: HashMap::new(),
            })
        }
    }

    pub fn texture(&self, img: &Image) -> Option<*mut SDL_Texture> {
        unsafe {
            let t = SDL_CreateTexture(self.ren, SDL_PIXELFORMAT_ABGR8888, SDL_TEXTUREACCESS_STATIC, 
                                    img.w as i32, img.h as i32);
            if t.is_null() {
                return None;
            }

            SDL_UpdateTexture(t, std::ptr::null(), img.px.as_ptr() as _, (img.w * 4) as i32);
            SDL_SetTextureBlendMode(t, SDL_BLENDMODE_BLEND);
            SDL_SetTextureScaleMode(t, SDL_SCALEMODE_LINEAR);
            Some(t)
        }
    }

    pub fn clear(&self) {
        unsafe {
            SDL_SetRenderDrawColor(self.ren, 0, 0, 0, 255);
            SDL_RenderClear(self.ren);
        }
    }

    pub fn present(&self) {
        unsafe {
            SDL_RenderPresent(self.ren);
        }
    }

    pub fn fill(&self, x: f32, y: f32, w: f32, h: f32, c: (u8, u8, u8), a: u8) {
        unsafe {
            SDL_SetRenderDrawColor(self.ren, c.0, c.1, c.2, a);
            let rect = SDL_FRect { x, y, w, h };
            SDL_RenderFillRect(self.ren, &rect);
        }
    }

    pub fn outline(&self, x: f32, y: f32, w: f32, h: f32, t: f32, c: (u8, u8, u8)) {
        unsafe {
            let mut rect = SDL_FRect { x, y, w: t, h };
            SDL_SetRenderDrawColor(self.ren, c.0, c.1, c.2, 255);
            SDL_RenderFillRect(self.ren, &rect);

            rect.x = x + w - t;
            SDL_RenderFillRect(self.ren, &rect);

            rect.x = x + t;
            rect.w = w - 2.0 * t;
            rect.h = t;
            SDL_RenderFillRect(self.ren, &rect);

            rect.y = y + h - t;
            rect.h = t;
            SDL_RenderFillRect(self.ren, &rect);
        }
    }

    pub fn image(&self, t: *mut SDL_Texture, x: f32, y: f32, w: f32, h: f32, c: (u8, u8, u8), a: u8) {
        unsafe {
            SDL_SetTextureColorMod(t, c.0, c.1, c.2);
            SDL_SetTextureAlphaMod(t, a);
            let dst = SDL_FRect { x, y, w, h };
            SDL_RenderTexture(self.ren, t, std::ptr::null(), &dst);
        }
    }

    pub fn cover(&self, t: *mut SDL_Texture, tw: f32, th: f32, x: f32, y: f32, w: f32, h: f32, c: (u8, u8, u8)) {
        // review fix (Claude): the source rect is the centred part of the texture with the target's aspect
        let scale = (w / tw).max(h / th);
        let (sw, sh) = (w / scale, h / scale);
        let src = SDL_FRect { x: (tw - sw) / 2.0, y: th - sh, w: sw, h: sh };   // bottom-anchored: the picture's own logo is at its top
        let dst = SDL_FRect { x, y, w, h };
        unsafe {
            SDL_SetTextureColorMod(t, c.0, c.1, c.2);
            SDL_SetTextureAlphaMod(t, 255);
            SDL_RenderTexture(self.ren, t, &src, &dst);
        }
    }

    fn font(&self, f: FontId) -> &fontdue::Font { match f { FontId::Title => &self.title, FontId::Body => &self.body } }

    /// the font has a glyph for `c` (Noto Sans has no CJK: a Japanese folder name is shown with '?')
    pub fn has_glyph(&self, f: FontId, c: char) -> bool { self.font(f).lookup_glyph_index(c) != 0 }
    pub fn measure(&self, f: FontId, px: f32, s: &str) -> f32 {
        let font = self.font(f);
        s.chars().map(|c| font.metrics(c, px).advance_width).sum()
    }

    pub fn wrap(&self, f: FontId, px: f32, s: &str, max_w: f32) -> Vec<String> { wrap_by(s, max_w, &|t| self.measure(f, px, t)) }

    /// review rewrite (Claude): the whole string rasterised once into a white RGBA texture (alpha = coverage), cached
    fn text_texture(&mut self, f: FontId, px: f32, s: &str) -> Option<(*mut SDL_Texture, f32, f32)> {
        let key = (f as u8, px as u32, s.to_string());
        if let Some(v) = self.cache.get(&key) { return Some(*v); }
        let font = self.font(f);
        let lm = font.horizontal_line_metrics(px)?;
        let (w, h) = ((self.measure(f, px, s).ceil() as usize).max(1) + 2, (lm.ascent - lm.descent).ceil() as usize + 2);
        let mut buf = vec![0u8; w * h * 4];
        for i in 0..w * h { buf[i * 4..i * 4 + 3].copy_from_slice(&[255, 255, 255]); }
        let mut pen = 0.0f32;
        for c in s.chars() {
            let (m, cov) = font.rasterize(c, px);
            let gx = (pen + m.xmin as f32).round() as i32 + 1;
            let gy = (lm.ascent - m.height as f32 - m.ymin as f32).round() as i32 + 1;
            for yy in 0..m.height { for xx in 0..m.width {
                let (x, y) = (gx + xx as i32, gy + yy as i32);
                if x < 0 || y < 0 || x as usize >= w || y as usize >= h { continue; }
                let d = (y as usize * w + x as usize) * 4 + 3;
                buf[d] = buf[d].max(cov[yy * m.width + xx]);
            } }
            pen += m.advance_width;
        }
        let t = self.texture(&Image { w: w as u32, h: h as u32, px: buf })?;
        self.cache.insert(key, (t, w as f32, h as f32));
        Some((t, w as f32, h as f32))
    }

    /// text with its top-centre at (cx, y), with the shadow
    pub fn text_centered(&mut self, f: FontId, px: f32, s: &str, cx: f32, y: f32, c: (u8, u8, u8)) {
        if s.is_empty() { return; }
        let Some((t, w, h)) = self.text_texture(f, px, s) else { return };
        let x = (cx - w / 2.0).round();
        self.image(t, x + 2.0, y + 2.0, w, h, (0, 0, 0), 180);
        self.image(t, x, y, w, h, c, 255);
    }

    /// left-aligned text at x
    pub fn text(&mut self, f: FontId, px: f32, s: &str, x: f32, y: f32, c: (u8, u8, u8)) {
        let w = self.measure(f, px, s);
        self.text_centered(f, px, s, x + w / 2.0, y, c);
    }

    /// text height of a font size (for vertical centring)
    pub fn line_h(&self, f: FontId, px: f32) -> f32 { self.font(f).horizontal_line_metrics(px).map_or(px, |m| m.ascent - m.descent) }

    /// a 9-slice of texture `t`: source edges `cols` (6) / `rows` (4) in texels; even spans fixed at `k` screen pixels per
    /// texel, odd spans stretched to fill the rect (as menudraw.rs frame_9slice)
    pub fn nine(&self, t: *mut SDL_Texture, cols: &[f32; 6], rows: &[f32; 4], k: f32, x: f32, y: f32, w: f32, h: f32) {
        fn place(src: &[f32], k: f32, start: f32, len: f32) -> Vec<f32> {
            let n = src.len() - 1;
            let fixed: f32 = (0..n).step_by(2).map(|i| (src[i + 1] - src[i]) * k).sum();
            let stretch: f32 = (1..n).step_by(2).map(|i| src[i + 1] - src[i]).sum();
            let extra = (len - fixed).max(0.0);
            let mut d = vec![start];
            for i in 0..n { let seg = if i % 2 == 0 { (src[i + 1] - src[i]) * k } else { extra * (src[i + 1] - src[i]) / stretch }; d.push(d[i] + seg); }
            d
        }
        let (dc, dr) = (place(cols, k, x, w), place(rows, k, y, h));
        unsafe {
            SDL_SetTextureColorMod(t, 255, 255, 255);
            SDL_SetTextureAlphaMod(t, 255);
            for r in 0..3 { for c in 0..5 {
                let src = SDL_FRect { x: cols[c], y: rows[r], w: cols[c + 1] - cols[c], h: rows[r + 1] - rows[r] };
                let dst = SDL_FRect { x: dc[c], y: dr[r], w: dc[c + 1] - dc[c], h: dr[r + 1] - dr[r] };
                SDL_RenderTexture(self.ren, t, &src, &dst);
            } }
        }
    }

    /// a button in the game's menu style: selected = gold highlight (alpha 70) with a gold edge and light-gold text;
    /// otherwise a thin gold edge and grey text; disabled: dim grey
    pub fn button(&mut self, x: f32, y: f32, w: f32, h: f32, label: &str, selected: bool, enabled: bool) {
        if selected && enabled { self.fill(x, y, w, h, GOLD, 70); }
        self.outline(x, y, w, h, if selected { 2.0 } else { 1.0 }, GOLD);
        let tc = if !enabled { GREY } else if selected { LGOLD } else { TEXT };
        let lh = self.line_h(FontId::Title, 22.0);
        self.text_centered(FontId::Title, 22.0, label, x + w / 2.0, y + (h - lh) / 2.0, tc);
    }

    pub fn bar(&self, x: f32, y: f32, w: f32, h: f32, fraction: f32) {
        self.fill(x, y, w, h, NAVY, 210);
        self.outline(x, y, w, h, 1.0, GOLD);
        self.fill(x + 3.0, y + 3.0, (w - 6.0) * fraction.clamp(0.0, 1.0), h - 6.0, GOLD, 255);
    }

}

impl Drop for Gfx {
    fn drop(&mut self) {
        unsafe {
            for (_, (t, _, _)) in self.cache.drain() {
                SDL_DestroyTexture(t);
            }
            SDL_DestroyRenderer(self.ren);
            SDL_DestroyWindow(self.win);
            SDL_Quit();
        }
    }
}

fn sdl_error() -> String { unsafe { std::ffi::CStr::from_ptr(SDL_GetError()).to_string_lossy().into_owned() } }

/// `s` in lines of at most `max_w`, broken at white space; a word that is wider by itself (a path) is broken after its last
/// '\\', '/', '_', '-' or '.' that fits, else in the middle (0.4.3: a long path ran out of the window at both sides)
pub fn wrap_by(s: &str, max_w: f32, width: &dyn Fn(&str) -> f32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut cur = String::new();
    for word in s.split_whitespace() {
        let cand = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
        if width(&cand) <= max_w { cur = cand; continue; }
        if !cur.is_empty() { lines.push(std::mem::take(&mut cur)); }
        let mut rest = word;
        while width(rest) > max_w {
            let mut fits = rest.chars().next().map_or(0, |c| c.len_utf8());   // at least one character, whatever the width
            let mut nice = 0;
            for (i, c) in rest.char_indices() {
                let end = i + c.len_utf8();
                if width(&rest[..end]) > max_w { break; }
                fits = end;
                if "\\/_-.".contains(c) { nice = end; }
            }
            // a break point near the start would leave a ragged line: only one in the second half counts
            let at = if nice * 2 >= fits { nice } else { fits };
            lines.push(rest[..at].to_string());
            rest = &rest[at..];
        }
        cur = rest.to_string();
    }
    if !cur.is_empty() { lines.push(cur); }
    lines
}

/// `lines`, at most `max`: the last one kept then ends with "…"
pub fn at_most(mut lines: Vec<String>, max: usize) -> Vec<String> {
    if lines.len() > max {
        lines.truncate(max);
        if let Some(l) = lines.last_mut() { l.push('…'); }
    }
    lines
}

#[cfg(test)]
mod wrap_test {
    use super::{at_most, wrap_by};
    #[test]
    fn long_words_are_broken() {
        let w = |s: &str| s.chars().count() as f32;
        assert_eq!(wrap_by("one two three", 7.0, &w), ["one two", "three"]);
        assert!(wrap_by("  ", 7.0, &w).is_empty());
        // an error text with a long path
        let e = "FileNotFoundError: [Errno 2] No such file or directory: 'C:\\\\Users\\\\x\\\\Downloads\\\\renowhere-0.4.2-windows-x64\\\\renowhere-data\\\\build-cache\\\\tools\\\\ghidra\\\\ghidra_12.2_PUBLIC\\\\Ghidra\\\\Debug\\\\Debugger-agent-dbgeng\\\\pypkg'";
        let l = wrap_by(e, 60.0, &w);
        assert!(l.iter().all(|x| w(x) <= 60.0), "{l:?}");
        assert_eq!(l.concat().replace(' ', ""), e.replace(' ', ""), "nothing is lost");
        assert!(l.len() > 3);
        assert_eq!(wrap_by("aa\u{e4}\u{e4}bb", 2.0, &w), ["aa", "\u{e4}\u{e4}", "bb"]);
        assert_eq!(wrap_by("ab", 0.5, &w), ["a", "b"], "narrower than a letter: still ends");
        assert_eq!(at_most(l.clone(), 2)[1], format!("{}…", l[1]));
        assert_eq!(at_most(l.clone(), 99), l);
    }
}
