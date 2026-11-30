# Task: write `ui.rs`, the setup window of the reNowhere launcher (Rust 2021; crates sdl3-sys 0.7 and fontdue 0.9)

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

## Public API to write
```rust
/// What the window ended with
pub enum Outcome { Play, Quit }
/// opens the window, runs the setup screens, returns when the user chose Play (setup complete) or quit
pub fn run(paths: &Paths) -> Outcome;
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
- Background: if `bg` (the disc picture) is loaded: draw it covering 960 x 600 (scale to cover, centred) with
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
- All SDL calls inside `unsafe` blocks; check pointers for null; no panics on missing art.
- Keep it one file, plain structs and functions; no other crates. Output only the Rust source of ui.rs.
