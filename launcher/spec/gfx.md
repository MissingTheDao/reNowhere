# Task: write `gfx.rs`, the drawing helpers of the reNowhere launcher window (Rust 2021; crates sdl3-sys 0.7, fontdue 0.9)

`use sdl3_sys::everything::*;` gives every SDL3 function/constant (unsafe extern "C"; they return bool for success).
The image type exists in another module: `use crate::art::Image;` (`pub struct Image { pub w: u32, pub h: u32, pub px: Vec<u8> }`,
RGBA8, rows top-first). DO NOT redefine it or any other module. Write ONLY the items below, fully implemented (no
placeholders, no TODOs).

## API to write (exactly)
```rust
pub const GOLD: (u8, u8, u8) = (217, 168, 46);
pub const NAVY: (u8, u8, u8) = (5, 8, 36);
pub const WHITE: (u8, u8, u8) = (240, 240, 240);
pub const GREY: (u8, u8, u8) = (120, 120, 120);
#[derive(Clone, Copy, PartialEq)] pub enum FontId { Title, Body }
pub struct Gfx { pub win: *mut SDL_Window, pub ren: *mut SDL_Renderer, title: fontdue::Font, body: fontdue::Font,
                 cache: std::collections::HashMap<(u8, u32, String), (*mut SDL_Texture, f32, f32)> }
impl Gfx {
    /// SDL_Init(SDL_INIT_VIDEO | SDL_INIT_GAMEPAD), window + renderer as below, fonts loaded. Err(String) with SDL_GetError text.
    pub fn new() -> Result<Gfx, String>;
    /// texture from an image (None on failure)
    pub fn texture(&self, img: &Image) -> Option<*mut SDL_Texture>;
    pub fn clear(&self);                                                     // black clear
    pub fn present(&self);
    pub fn fill(&self, x: f32, y: f32, w: f32, h: f32, c: (u8, u8, u8), a: u8);
    pub fn outline(&self, x: f32, y: f32, w: f32, h: f32, t: f32, c: (u8, u8, u8));   // t px thick, inside the rect (4 fills)
    /// whole texture into the rect; colour mod c, alpha mod a
    pub fn image(&self, t: *mut SDL_Texture, x: f32, y: f32, w: f32, h: f32, c: (u8, u8, u8), a: u8);
    /// texture `t` (tw x th) scaled to cover the rect, centred (cropping the overflow through the source rect)
    pub fn cover(&self, t: *mut SDL_Texture, tw: f32, th: f32, x: f32, y: f32, w: f32, h: f32, c: (u8, u8, u8));
    pub fn measure(&self, f: FontId, px: f32, s: &str) -> f32;
    pub fn wrap(&self, f: FontId, px: f32, s: &str, max_w: f32) -> Vec<String>;
    /// text with its top-centre at (cx, y), with the shadow
    pub fn text_centered(&mut self, f: FontId, px: f32, s: &str, cx: f32, y: f32, c: (u8, u8, u8));
    /// the panel texture (4n x n) as a 9-slice over the rect, alpha mod a
    pub fn panel(&self, t: *mut SDL_Texture, n: f32, x: f32, y: f32, w: f32, h: f32, a: u8);
    /// a button: selected = filled GOLD with NAVY text; else NAVY fill alpha 204 + 2 px GOLD outline + WHITE text;
    /// disabled: text GREY. Label FontId::Title 22 px centred vertically and horizontally.
    pub fn button(&mut self, x: f32, y: f32, w: f32, h: f32, label: &str, selected: bool, enabled: bool);
    /// bar: NAVY fill, 2 px GOLD outline, GOLD fill for fraction (0..1) of the inner width
    pub fn bar(&self, x: f32, y: f32, w: f32, h: f32, fraction: f32);
}
impl Drop for Gfx { /* destroy cached textures, renderer, window; SDL_Quit */ }
```

## Window
SDL_Init(SDL_INIT_VIDEO | SDL_INIT_GAMEPAD); SDL_CreateWindowAndRenderer(c"reNowhere", 960, 600,
SDL_WINDOW_RESIZABLE | SDL_WINDOW_HIGH_PIXEL_DENSITY, &mut win, &mut ren); SDL_SetRenderVSync(ren, 1);
SDL_SetRenderLogicalPresentation(ren, 960, 600, SDL_LOGICAL_PRESENTATION_LETTERBOX); SDL_SetRenderDrawBlendMode(ren,
SDL_BLENDMODE_BLEND). Main loop: SDL_WaitEventTimeout(&mut ev, 33) then drain SDL_PollEvent; handle events; update
state; draw; SDL_RenderPresent. On exit destroy textures, renderer, window, SDL_Quit.

Textures from an Image: SDL_CreateTexture(ren, SDL_PIXELFORMAT_ABGR8888, SDL_TEXTUREACCESS_STATIC, w, h) +
SDL_UpdateTexture(t, null, px.as_ptr() as _, (w * 4) as i32) + SDL_SetTextureBlendMode(t, SDL_BLENDMODE_BLEND) +
SDL_SetTextureScaleMode(t, SDL_SCALEMODE_LINEAR). Draw with SDL_RenderTexture(ren, t, &src_frect or null, &dst_frect).

## Fonts and text
`const TITLE_FONT: &[u8] = include_bytes!("../../render/assets/fonts/BowlbyOneSC-Regular.ttf");`
`const BODY_FONT: &[u8] = include_bytes!("../../render/assets/fonts/NotoSans-Regular.ttf");`
fontdue::Font::from_bytes(bytes, fontdue::FontSettings::default()). A text texture = the string rasterised white
(alpha = coverage) on transparent: line height from font.horizontal_line_metrics(px) (ascent, descent); per char
font.rasterize(c, px) -> (metrics, coverage); glyph top-left at (pen_x + metrics.xmin, ascent - metrics.height - metrics.ymin);
pen_x += metrics.advance_width. Cache textures in a HashMap keyed by (font index, size in px as u32, String).
Drawing text: first a shadow (SDL_SetTextureColorMod(t, 0, 0, 0), SDL_SetTextureAlphaMod(t, 180), offset +2, +2),
then SDL_SetTextureColorMod to the colour and alpha 255. Helper `measure(font, px, s) -> f32` and
`wrap(font, px, s, max_w) -> Vec<String>` (greedy by words).

## Look (the game's own settings menu)
- Colours: GOLD = (217, 168, 46); NAVY = (5, 8, 36); WHITE = (240, 240, 240).
- (for reference) Background: if `bg` (the disc picture) is loaded: draw it covering 960 x 600 (scale to cover, centred) with
  SDL_SetTextureColorMod(bg, 120, 120, 120); else fill NAVY and draw a vertical gradient (40 horizontal bands from
  (10, 14, 60) at the top to NAVY at the bottom).
- Logo: if both LOGO textures loaded: draw them side by side (half 0 left, half 1 right), total 640 x 80, top-left
  (160, 20). Else the text "reNowhere" in TITLE_FONT 56 px, GOLD, centred at y 30.
- Panel rect P = (70, 190, 820, 380) (x, y, w, h). First fill P inset by 14 px with NAVY at alpha 184. Then the frame:
  if the composed panel texture (4n x n) exists, draw it as a 9-slice over P with SDL_SetTextureAlphaMod 217:
  source columns in units of n/128: [0, 96, 192, 320, 416, 512] * n / 128, rows [0, 40, 96, 128] * n / 128;
  k = P.h / 128 / 1.25 (screen pixels per source unit); destination columns: x0, x0 + 96k, x0 + 96k + s, x0 + 224k + s,
  x1 - 96k, x1 where s = ((P.w - 320k) / 2).max(0); destination rows: y0, y0 + 40k, y1 - 32k, y1; draw the 3 x 5 cells.
  Else a 3 px GOLD rectangle outline.
- Inside the panel: heading (TITLE_FONT 30 px, GOLD) centred at P.y + 60; body lines (BODY_FONT 21 px, WHITE) wrapped
  to P.w - 140, centred, from P.y + 105, 30 px apart.
- Buttons in a centred row at y = P.y + P.h - 95, each 230 x 46, 24 px apart. Selected: filled GOLD, text NAVY;
  others: filled NAVY alpha 204, 2 px GOLD outline, text WHITE. Label TITLE_FONT 22 px centred. Disabled buttons:
  text grey (120, 120, 120), not selectable. Mouse hover selects; left click activates; Left / Right / Tab move the
  selection; Return / KP Enter / Space activate; gamepad DPAD left/right move, SOUTH activates, EAST = the screen's
  "back" button if it has one.
- Progress bar (working screens): 600 x 22 at (180, P.y + 170): NAVY fill, 2 px GOLD outline, GOLD fill for the done
  fraction; under it BODY_FONT 18 px WHITE: "<done MB> / <total MB> MB  <file>" (MB with one decimal).


Output only the Rust source of gfx.rs.
