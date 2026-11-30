# Task: write `ui.rs`, the setup screens of the reNowhere launcher (Rust 2021; sdl3-sys 0.7)

`use sdl3_sys::everything::*;` gives every SDL3 function/constant (all `unsafe extern "C"`; SDL3 functions return bool
for success). Event access: `let mut ev: SDL_Event = std::mem::zeroed();` then `SDL_EventType(ev.r#type)` compared with
`SDL_EVENT_QUIT`, `SDL_EVENT_WINDOW_CLOSE_REQUESTED`, `SDL_EVENT_MOUSE_MOTION` (ev.motion.x / .y f32),
`SDL_EVENT_MOUSE_BUTTON_DOWN` (ev.button.button == SDL_BUTTON_LEFT as u8, ev.button.x/.y), `SDL_EVENT_KEY_DOWN`
(ev.key.key: SDL_Keycode, compare with SDLK_LEFT, SDLK_RIGHT, SDLK_TAB, SDLK_RETURN, SDLK_KP_ENTER, SDLK_SPACE,
SDLK_ESCAPE), `SDL_EVENT_GAMEPAD_ADDED` (ev.gdevice.which -> SDL_OpenGamepad(which)), `SDL_EVENT_GAMEPAD_BUTTON_DOWN`
(ev.gbutton.button as i32 compared with SDL_GAMEPAD_BUTTON_DPAD_LEFT.0, _DPAD_RIGHT, _SOUTH, _EAST),
`SDL_EVENT_DROP_FILE` (ev.drop.data: *const c_char, may be null). Call `SDL_ConvertEventToRenderCoordinates(renderer,
&mut ev)` on every event before reading mouse coordinates (logical 960 x 600 coordinates).

## Given modules (exist; use exactly these)
```rust
// crate::setup
pub struct Paths { pub root: PathBuf, pub game_bin: PathBuf, pub work: PathBuf, pub profile: PathBuf, pub cfg: PathBuf, pub art: PathBuf, pub texpack: PathBuf, pub saves: PathBuf }   // Clone
pub struct Cfg { .. } impl Cfg { pub fn load(p: &Path) -> Cfg; pub fn save(&self, p: &Path) -> io::Result<()>; pub fn get(&self, k: &str) -> Option<&str>; pub fn set(&mut self, k: &str, v: &str); }
#[derive(Default)] pub struct Progress { pub done: u64, pub total: u64, pub file: String, pub finished: bool, pub error: Option<String> }
pub type Shared = Arc<Mutex<Progress>>;
pub enum Source { Iso(PathBuf), Folder(PathBuf) } impl Source { pub fn from_path(p: &Path) -> Source; }
pub fn identify(src: &Source) -> Result<&'static crate::manifest::Disc, String>;
pub fn extract(src: Source, disc: &'static Disc, paths: &Paths, p: Shared);        // blocking: run on a thread
pub fn read_source_file(src: &Source, rel: &str) -> Option<Vec<u8>>;
pub fn capture_art(paths: &Paths, secs: u32) -> usize;                            // blocking, returns 0..=4
pub fn upscaler_binary() -> Option<PathBuf>;
pub fn texpack_count(paths: &Paths) -> usize;
pub fn game_command(paths: &Paths, cmdline: &str) -> Option<std::process::Command>;
// crate::art
pub struct Image { pub w: u32, pub h: u32, pub px: Vec<u8> }   // RGBA8, rows top-first
pub fn decode_bmp(bytes: &[u8]) -> Result<Image, String>;
pub const LOGO: [u64; 2]; pub const PANEL: [u64; 2];
pub fn load_texture(art: &Path, texpack: &Path, key: u64, w: u32, h: u32) -> Option<Image>;   // LOGO: 512x128, PANEL: 128x128
pub fn compose_panel(a: &Image, b: &Image) -> Option<Image>;   // 4n x n
```

## Given drawing module (crate::gfx, exists, use it; do NOT redefine)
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

## Public API to write
```rust
pub enum Outcome { Play, Quit }
pub fn run(paths: &Paths) -> Outcome;   // creates Gfx::new() (Err -> print it, return Outcome::Quit), runs the screens
```
Structure: an `enum Screen { Choose, Copying, Art, Upscale, Upscaling, Ready, Error(String) }`; a fn
`buttons(screen, ..) -> Vec<(&'static str, bool /*enabled*/)>` for the current screen; a fn `activate(index)` doing the
button's action; one loop: events -> worker polling -> draw. Mouse: a button is under (x, y) if inside its rect.
Selection index resets to 0 on every screen change and skips disabled buttons.
## Layout (logical 960 x 600; use only the Gfx helpers for drawing)
- Background: `bg` (texture + its size) if loaded: g.cover(bg, bw, bh, 0, 0, 960, 600, (120, 120, 120)); else g.fill
  the whole screen NAVY and 40 horizontal bands (15 px each) blending from (10, 14, 60) at the top to NAVY at the bottom.
- Logo: both LOGO textures loaded: g.image(logo0, 160, 20, 320, 80, (255,255,255), 255) and logo1 at x 480; else
  g.text_centered(FontId::Title, 56.0, "reNowhere", 480, 30, GOLD).
- Panel P = (70, 190, 820, 380): g.fill(P inset by 14, NAVY, 184); then g.panel(panel_tex, n, P..., 217) if the composed
  panel exists (n = its height), else g.outline(P, 3, GOLD).
- Heading: g.text_centered(Title, 30, heading, 480, P.y + 45, GOLD). Body: g.wrap(Body, 21, body, P.w - 140) lines
  centred from P.y + 100, 30 px apart.
- Buttons: centred row at y = P.y + P.h - 95, each 230 x 46, 24 px apart: g.button(..., selected == i, enabled).
- Progress (Copying / Upscaling): g.bar(180, P.y + 170, 600, 22, fraction) and under it at P.y + 205 the Body 18 px line.
  Art screen: g.bar with fraction 0 then a GOLD g.fill block 120 x 18 at x = 182 + (476 * tri(t)) where tri goes
  0..1..0 over 2 s.
## Screens and flow (enum Screen)
1. `Choose` — heading "Welcome to reNowhere"; body: "To set up the game, choose the disc image (.iso) of your Bugs
   Bunny: Lost in Time PC CD, or the folder of the inserted disc. The game's files are copied from it once; nothing is
   sent anywhere." Buttons: "Disc image…", "Disc folder…", "Quit". Disc image: SDL_ShowOpenFileDialog(callback,
   null, win, filters [{name: c"Disc image", pattern: c"iso"}], 1, null, false); folder: SDL_ShowOpenFolderDialog(
   callback, null, win, null, false). The callback (extern "C") gets filelist (null = error, *filelist null =
   cancelled, else the first entry a C string) and stores Some(path String) in a `static PICKED: Mutex<Option<String>>`;
   the loop takes it. A dropped file/folder (SDL_EVENT_DROP_FILE) on this screen counts as picked.
   On a pick: source = Source::from_path; identify(&source): Err(m) -> screen `Error(m)`; Ok(disc) -> load the
   background: read_source_file(&source, "ScrnBgEn.bmp") -> decode_bmp -> texture `bg` (ignore failures); spawn a
   thread running extract(source, disc, &paths_clone, shared) and go to `Copying`.
2. `Copying` — heading "Copying the game files"; progress bar from the Progress; no buttons. When finished: error ->
   `Error(msg)`; else spawn a thread running capture_art(&paths, 20) storing its result in an Arc<Mutex<Option<usize>>>,
   go to `Art`.
3. `Art` — heading "Preparing the title"; body "Starting the game once to fetch its title art (a small window may
   appear for a few seconds)."; an indeterminate bar (a GOLD block 120 px wide moving back and forth across the bar).
   When done: (re)load LOGO and PANEL textures (load_texture with paths.art, paths.texpack; panel = compose_panel(p0,
   p1)) whatever the count; go to `Upscale`.
4. `Upscale` — heading "Sharper textures"; body: if texpack_count(&paths) > 0: "A texture pack is already installed
   (<n> textures). Keep it, or play with the original textures?" buttons "Keep" (-> Ready), "Original" (-> rename
   paths.texpack to paths.texpack with suffix ".off" then -> Ready); else if upscaler_binary() is Some: "Upscale the
   game's textures 4x on this computer's graphics card? This takes a while and about 1 GB of disk space. You can
   also do it later with renowhere --setup." buttons "Upscale" (-> `Upscaling`), "Skip" (-> Ready); else: "Upscaling
   on this computer is not available in this build yet. The game runs with its original textures." button
   "Continue" (-> Ready). Write cfg key "upscale" = "kept" / "original" / "skipped" / "done" (Cfg::load, set, save).
5. `Upscaling` — run upscaler_binary() with args [paths.root.join("run/game"), paths.texpack], stdout piped; a reader
   thread parses lines "progress <done> <total>" into a Shared Progress; heading "Upscaling textures"; progress bar
   (show "<done> / <total> textures" instead of MB); button "Cancel" (kills the child, -> `Upscale`). Exit status 0 ->
   cfg upscale=done -> Ready; non-zero -> Error("The upscaler stopped (exit code N).").
6. `Ready` — heading "Ready"; body "Setup is complete. From now on, starting reNowhere goes straight to the game.
   Run renowhere --setup to change these choices."; buttons "Play", "Quit". Play: cfg set "setup" = "done", save,
   return Outcome::Play. Quit: also set setup=done, save, return Outcome::Quit.
7. `Error(String)` — heading "Something went wrong"; body = the message; buttons "Back" (-> Choose), "Quit".
Esc or window close: on Choose/Error/Ready/Upscale -> Outcome::Quit; on Copying/Art ignore Esc (window close still
quits: the worker threads are detached and the process exits). Escape on Upscaling = Cancel.

## Constraints
- `use crate::setup::*; use crate::art; use crate::gfx::{self, Gfx, FontId, GOLD, NAVY, WHITE};` Do not redefine
  anything from setup, art or gfx. Every function fully implemented: no placeholders, no TODO comments.
- Events: SDL_WaitEventTimeout(&mut ev, 33) handles the first event, then drain with SDL_PollEvent; call
  SDL_ConvertEventToRenderCoordinates(g.ren, &mut ev) before using mouse coordinates.
- The upscaler child and its reader thread: std::process::{Command, Stdio, Child}; BufRead lines.
- Output only the Rust source of ui.rs.
