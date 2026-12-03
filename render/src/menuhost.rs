//! The port settings menu in the game (PLAN 7d, 2026-11-25): opened from the pause menu's Video / Sound, drawn as port text ids through the game's own text engine (0x44e310), fed by the virtual pad packet. Hand-written glue around crate::portmenu.

use sim::mem::Mem;
use crate::portmenu::{PortMenu, Nav, Act};
use crate::renderhost::RenderHost;

thread_local! {
    static MENU: std::cell::RefCell<PortMenu> = std::cell::RefCell::new(PortMenu::default());
    static PREV: std::cell::Cell<u16> = const { std::cell::Cell::new(0) };
    static QUITTING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// ours was closed by a resume and the game has not left its pause yet (replacing())
    static CLOSING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// packet bits (pressed = 1) held when the menu closed: hidden from the game until released (user 2026-11-25:
    /// "the continue press directly leads to bugs jumping")
    static SWALLOW: std::cell::Cell<u16> = const { std::cell::Cell::new(0) };
}

pub const PORT_ID: i32 = 0x7f00;
pub const SCRATCH: u32 = 0x7ffe_0000;
const SLOT: u32 = 0x80;
const SLOTS: u32 = 64;

/// the port menu is open (shared with the render thread: the title's own frame is hidden under it)
pub static OPEN_FLAG: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn is_open() -> bool {
    MENU.with(|m| m.borrow().open)
}

/// a port text id's string address (0x44e310 via text_ptr), None for game ids
pub fn text_ptr(id: i32) -> Option<u32> {
    if PORT_ID <= id && id < PORT_ID + SLOTS as i32 {
        Some(SCRATCH + (id - PORT_ID) as u32 * SLOT)
    } else {
        None
    }
}

/// the port's pause menu replaces the game's (user 2026-11-25): open it when the game pauses (0x4b226c = 1); not again
/// while a quit to the title is under way
fn open_pause_if_due(mem: &mut Mem) {
    if !is_open() && mem.u8(0x4b226c) == 1 && !QUITTING.with(|q| q.get()) && sim::env_var!("PORTMENU").as_deref() != Ok("0") {
        if !mem.regions.iter().any(|(b, _)| *b == SCRATCH) { mem.regions.push((SCRATCH, sim::pages::Pages::zeroed(0x10000))); }
        let s = crate::settings::saves_dir().map(|d| crate::settings::PortSettings::load(&d)).unwrap_or_else(crate::settings::PortSettings::fresh);
        let full = crate::sdlwin::is_fullscreen();
        let (lay, ont) = layout_state(mem);
        MENU.with(|m| { let mut m = m.borrow_mut(); m.open_pause(s, full); fill_display(&mut m); m.layout = lay; m.on_title = ont; });
        PREV.with(|p| p.set(mem.u16(0x4b31c2)));
        eprintln!("[portmenu] pause menu");
    }
}

/// MENULOG (diagnostics): at the end of each frame's preparation while the game is paused and ours is not open, the
/// number of glyphs the game draws (the original pause menu showing through would be > 0)
pub fn frame_end_log(mem: &Mem) {
    if sim::env_var!("MENULOG").is_ok() && !is_open() && mem.u8(0x4b226c) != 0 {
        eprintln!("[portmenu] paused {}, ours closed, game glyphs {}", mem.u8(0x4b226c), mem.i32(0x4b39a8));
    }
}

/// ours replaces the game's pause menu: true while ours is open, and after ours closed while the game is still paused
/// (user 2026-12-01: closing ours showed the German menu for a frame: Continue / Back set the resume request 0x4b226c = 2
/// at the input poll, the objects (0x447d40) run before 0x4065e0 ends the pause in that step, so the original pause
/// object's script ran once with ours closed)
fn replacing(mem: &Mem) -> bool {
    if is_open() { return true; }
    if mem.u8(0x4b226c) == 0 { CLOSING.with(|c| c.set(false)); }
    CLOSING.with(|c| c.get())
}

/// the script action hook: true = skip the action
pub fn menu_act(h: &mut RenderHost, mem: &mut Mem, id: u8, rec: u32) -> bool {
    let rep = replacing(mem);
    if rep && (id == 49 || id == 51 || id == 52) {
        if sim::env_var!("MENULOG").is_ok() { eprintln!("[portmenu] skipped action {id}"); }
        return true;
    }
    // review fix (MENULOG=3 trace, 2026-11-25): after action 120 the pause object runs action 18 setting its state
    // variable 0x2a to 2 (record +4 value, +6 variable), which starts the original sub-menu; while ours is open it stays
    // in its list state
    if rep && id == 18 && mem.u8(rec + 6) == 0x2a && mem.u8(rec + 4) == 2 {
        return true;
    }
    if id == 120
        && mem.u8(0x4b226c) == 1
        && sim::env_var!("PORTMENU").as_deref() != Ok("0")
    {
        let sub = mem.u8(rec + 1);
        let tab = match sub {
            1 => Some(0usize),
            3 => Some(1usize),
            _ => None,
        };
        if let Some(t) = tab {
            open(h, mem, t);
            return true;
        }
    }
    false
}

/// the script condition hook: while the menu is open condition 55 (text with an answer prompt) answers 0 without drawing
pub fn menu_cond(mem: &Mem, id: u8) -> Option<u32> {
    if replacing(mem) && id == 55 {
        Some(0)
    } else {
        None
    }
}

fn open(h: &mut RenderHost, mem: &mut Mem, tab: usize) {
    // review fix: the selection's records run on consecutive steps while the button is held; open once
    if is_open() { return; }
    if !mem.regions.iter().any(|(b, _)| *b == SCRATCH) {
        mem.regions.push((SCRATCH, sim::pages::Pages::zeroed(0x10000)));
    }
    let s = crate::settings::saves_dir()
        .map(|d| crate::settings::PortSettings::load(&d))
        .unwrap_or_else(crate::settings::PortSettings::fresh);
    let full = crate::sdlwin::is_fullscreen();
    let (lay, ont) = layout_state(mem);
    MENU.with(|m| { let mut m = m.borrow_mut(); m.open_pause(s, full); fill_display(&mut m); m.layout = lay; m.on_title = ont; m.tab = [1, 0, 0][tab.min(2)]; });
    // review fix: a button still held from the selection is not a new press
    PREV.with(|p| p.set(mem.u16(0x4b31c2)));
    eprintln!("[portmenu] open tab {tab}");
    let _ = h;
}

/// once per input poll, after the packet is built: navigation from the packet edges, the menu's effects, its text this step; the packet is then cleared so the game sees no input
pub fn poll(h: &mut RenderHost, mem: &mut Mem) {
    crate::i18n::set_lang(mem.u8(0x9ca828));   // the menu's text follows the game's language (0x9ca828)
    let raw = mem.u16(0x4b31c2);   // this poll's packet as built (active low)
    keep_layout(h, mem);
    OPEN_FLAG.store(is_open(), std::sync::atomic::Ordering::Relaxed);
    if !is_open() { title_input(h, mem); }
    // the whole pause menu is the port's (user 2026-11-25): opened when the game pauses (0x4b226c = 1); not again while
    // a quit to the title is under way
    if mem.u8(0x4b226c) != 1 { QUITTING.with(|q| q.set(false)); }
    open_pause_if_due(mem);
    if !is_open() {
        crate::menudraw::set_view(None);   // closed (also by Esc in key_down): nothing drawn
        // review fix: held bits are judged on the packet as built, not after this poll's own masking
        let held = !raw & SWALLOW.with(|w| w.get());
        if held != 0 { mem.set_u16(0x4b31c2, mem.u16(0x4b31c2) | held); }
        SWALLOW.with(|w| w.set(held));
        // a press the port gives the game (the title's wrap-around), for this one poll
        let inj = INJECT.with(|i| i.replace(0));
        if inj != 0 { mem.set_u16(0x4b31c2, mem.u16(0x4b31c2) & !inj); }
        return;
    }
    let cur = mem.u16(0x4b31c2);
    let prev = PREV.with(|p| p.replace(cur));
    let pressed = |bit: u16| cur & bit == 0 && prev & bit != 0;

    let mut navs = Vec::new();
    if pressed(0x0010) {
        navs.push(Nav::Up);
    }
    if pressed(0x0040) {
        navs.push(Nav::Down);
    }
    if pressed(0x0080) {
        navs.push(Nav::Left);
    }
    if pressed(0x0020) {
        navs.push(Nav::Right);
    }
    if pressed(0x4000) || pressed(0x0008) {
        navs.push(Nav::Confirm);
    }
    if pressed(0x2000) || pressed(0x1000) {
        navs.push(Nav::Back);
    }
    if pressed(0x0400) {
        navs.push(Nav::PrevTab);
    }
    if pressed(0x0800) {
        navs.push(Nav::NextTab);
    }

    for nav in navs {
        let acts = MENU.with(|m| m.borrow_mut().nav(nav));
        apply(h, mem, acts);
    }

    if !is_open() { SWALLOW.with(|w| w.set(!cur)); }   // closed this poll: what is held now stays hidden until released
    mem.set_u16(0x4b31c2, 0xffff);
    mem.set_u16(0x4b18d0, 0);

    // the menu is drawn by the renderer as an overlay (menudraw, user 2026-11-25); closed = nothing drawn
    let view = MENU.with(|m| m.borrow().view(mem.u32(0x9ca854), mem.u32(0x9ca850)));
    crate::menudraw::set_view(view);
    let g = MENU.with(|m| m.borrow().s.glyphs);
    crate::menudraw::GLYPH_STYLE.store(match g { crate::settings::Glyphs::Auto => 0, crate::settings::Glyphs::PlayStation => 1, crate::settings::Glyphs::Xbox => 2, crate::settings::Glyphs::Nintendo => 3, crate::settings::Glyphs::Keyboard => 4 }, std::sync::atomic::Ordering::Relaxed);
}

/// test aid (rplay CLOSEAT): the menu navigation a close makes: Back (Esc, pad B / Start) or Confirm (on Continue)
pub fn test_nav(h: &mut RenderHost, mem: &mut Mem, back: bool) {
    if !is_open() { return; }
    let acts = MENU.with(|m| m.borrow_mut().nav(if back { Nav::Back } else { Nav::Confirm }));
    apply(h, mem, acts);
}

/// a key-down while the menu is open: true = taken (Esc = back, Tab / PageDown = next tab, PageUp = previous tab)
pub fn key_down(h: &mut RenderHost, mem: &mut Mem, vk: u32) -> bool {
    if !is_open() {
        return false;
    }
    let n = match vk {
        0x1b => Nav::Back,
        0x09 | 0x22 => Nav::NextTab,
        0x21 => Nav::PrevTab,
        _ => return false,
    };
    let acts = MENU.with(|m| m.borrow_mut().nav(n));
    apply(h, mem, acts);
    true
}

fn apply(h: &mut RenderHost, mem: &mut Mem, acts: Vec<Act>) {
    for a in acts {
        match a {
            // resolution switch (PLAN 7d, user 2026-11-25: "implement proper res switch"): the window size, or the display
            // mode when fullscreen; the renderer follows the window's size change
            Act::Resolution(w, hh) => { let full = MENU.with(|m| m.borrow().fullscreen); crate::sdlwin::with(|win| win.set_resolution(w, hh, full)); eprintln!("[portmenu] resolution {w}x{hh} fullscreen {full}"); }
            // Continue: as Esc in the pause (0x40e270): pause byte 0x4b226c = 2 (resume request)
            Act::Resume if TITLE_MENU.with(|t| t.replace(false)) => { eprintln!("[portmenu] back to the title"); }
            Act::Resume => {
                mem.set_u8(0x4b226c, 2); CLOSING.with(|c| c.set(true)); eprintln!("[portmenu] resume");
                // review fix 2026-11-25: leaving the pause menu also keeps the settings (port.cfg was only written by Close)
                let s = MENU.with(|m| { let m = m.borrow(); let mut s = m.s; s.fullscreen = m.fullscreen; s.resolution = Some(m.res); s });
                if let Some(d) = crate::settings::saves_dir() { let _ = s.save(&d); }
                for (f, v) in s.features() { if crate::portmenu::PortMenu::live(f) { sim::features::set(f, v); } }
            }
            Act::QuitGame if TITLE_MENU.with(|t| t.replace(false)) => { eprintln!("[portmenu] back to the title"); }
            // Quit Game, Yes: the game's own level-change request (game+0x10000 = level, 0x4b39bc = 1, as 0x42d060 /
            // 0x4384a0 do) to level 0, the title, which 0x4065e0 then loads and leaves the pause with (the original's Yes
            // reaches the same title load; its exact trigger was not found in the 2026-11-25 traces)
            Act::QuitGame => { let g = mem.u32(0x52fd00); mem.set_u32(g + 0x10000, 0); mem.set_u32(0x4b39bc, 1); mem.set_u32(0x4b3fc0, 0); QUITTING.with(|q| q.set(true)); eprintln!("[portmenu] quit to the title"); }
            Act::MusicUp => {
                h.run(mem, 0x42e230, &[]);
            }
            Act::MusicDown => {
                h.run(mem, 0x42e260, &[]);
            }
            Act::FxUp => {
                h.run(mem, 0x42e290, &[]);
            }
            Act::FxDown => {
                h.run(mem, 0x42e2c0, &[]);
            }
            Act::Fullscreen(f) => {
                let res = MENU.with(|m| m.borrow().res);
                crate::sdlwin::with(|win| win.set_resolution(res.0, res.1, f));
                mem.set_u32(0x9ca838, f as u32);
                h.io.save_config(mem);
            }
            // Button layout (Controls tab): the game's own configuration value and remap (0x448fa0: table 0x4ae1f0, the same
            // rows as the PS1's 0x8005ee38); the screen opens from the title
            Act::Layout(n) => { set_layout(h, mem, n); }
            Act::FrameRate(fps, vsync) => { *crate::settings::RATE_REQ.lock().unwrap() = Some((fps, vsync)); eprintln!("[portmenu] frame rate fps {fps} vsync {vsync}"); }
            // Confirm on a value row: keep the settings now and apply the toggles that work without a restart
            Act::Apply => {
                let s = MENU.with(|m| { let m = m.borrow(); let mut s = m.s; s.fullscreen = m.fullscreen; s.resolution = Some(m.res); s });
                if let Some(d) = crate::settings::saves_dir() { let _ = s.save(&d); }
                for (f, v) in s.features() { if crate::portmenu::PortMenu::live(f) { sim::features::set(f, v); } }
                retro_gl11::state::PERSP.store(s.t.effective().perspective, std::sync::atomic::Ordering::Relaxed);
                crate::sdlwin::apply_input(&s);
                eprintln!("[portmenu] applied");
            }
            Act::LayoutScreen => { TITLE_MENU.with(|t| t.set(false)); ctrlcfg_screen(h, mem); }
            Act::Close => {
                let s = MENU.with(|m| { let m = m.borrow(); let mut s = m.s; s.fullscreen = m.fullscreen; s.resolution = Some(m.res); s });
                if let Some(d) = crate::settings::saves_dir() {
                    if let Err(e) = s.save(&d) {
                        eprintln!("[portmenu] port.cfg not written: {e}");
                    }
                }
                retro_gl11::state::PERSP.store(s.t.effective().perspective, std::sync::atomic::Ordering::Relaxed);
                crate::sdlwin::apply_input(&s);
                // the toggles that apply at once (the others take effect after a restart; the menu says so)
                for (f, v) in s.features() { if crate::portmenu::PortMenu::live(f) { sim::features::set(f, v); } }
                eprintln!("[portmenu] closed, {:?}", s);
            }
        }
    }
}

// The title screen's menus restyled (user 2026-11-25: "it should also replace the title screen menu in the same style"):
// on the title level (level word 0) the text engine's final glyph list (0x44cfa0's input, buffer 0x4b373c, count
// 0x4b39a8: glyph record pointer, x i16, y i8, colour u8) is split: letters become words drawn by the overlay at their
// original place and width in the port font, icons (glyph indices 0x67..0x6e: buttons, carrot, clock) and anything not
// ASCII stay with the game's own sprite drawer. The menu logic itself is untouched. TITLESTYLE=0 = off.
thread_local! {
    static FONT_BASE: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    /// the visible words of the strings laid out since the last render (spaces for the restyled words come from here)
    static SOURCES: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}
/// a string the text engine lays out (title only): its visible text, markup removed
pub fn note_source(mem: &Mem, p: u32) {
    if !font_on(true) && !font_on(false) { return; }
    let mut raw = Vec::new(); let mut a = p;
    while raw.len() < 0x100 { let c = mem.u8(a); if c == 0 { break; } raw.push(c); a += 1; }
    let t = String::from_utf8_lossy(&raw).to_string();
    let vis: Vec<&str> = t.split(' ').map(|w| w.split('>').next().unwrap_or("")).filter(|w| !w.is_empty()).collect();
    // a rolling set of the strings seen recently (review fix 2026-11-25: a level title is laid out once and kept, its
    // source was gone from a per-step list and the gap rule split "M OUNTAIN")
    let v = vis.join(" ");
    SOURCES.with(|s| { let mut s = s.borrow_mut(); if let Some(i) = s.iter().position(|x| *x == v) { s.remove(i); } s.push(v); if s.len() > 128 { s.remove(0); } });
}
/// the spaced form of a run of letters, from the source strings (None: not found)
fn spaced(run: &str) -> Option<String> {
    SOURCES.with(|s| s.borrow().iter().rev().find_map(|src| {
        let pos: Vec<(usize, char)> = src.char_indices().filter(|(_, c)| *c != ' ').collect();
        // char positions (review fix 2026-11-26: a byte index from str::find was used as a char index; the configuration
        // screen's "Press the <icon> button" has a non-ASCII icon character and overran the list)
        let d: Vec<char> = pos.iter().map(|(_, c)| c.to_ascii_uppercase()).collect();
        let r: Vec<char> = run.chars().map(|c| c.to_ascii_uppercase()).collect();
        if r.is_empty() || r.len() > d.len() { return None; }
        let k = d.windows(r.len()).position(|w| w == r.as_slice())?;
        let (a, b) = (pos[k].0, pos[k + r.len() - 1].0);
        let e = b + src[b..].chars().next().map_or(1, |c| c.len_utf8());
        Some(src[a..e].to_string())
    }))
}
/// 0x44e310 lays out a text object: its glyph array base (obj+0x164) maps glyph pointers back to characters
pub fn note_text_obj(mem: &Mem, obj: u32) { if obj != 0 { let b = mem.u32(obj + 0x164); if b != 0 { FONT_BASE.with(|f| f.set(b)); } } }
/// the level file last opened is the title's (review fix 2026-11-25, user: "the load takes you to the old ui": the level
/// word already names the save's level while the title's menus are still up)
/// a playable level is loaded (the PS1 preset's gameplay-only brightness; user 2026-11-25: "logos and load screens too bright")
pub static IN_LEVEL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static TITLE_LOADED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// the title scene (title.bze) is the loaded scene
pub fn title_loaded() -> bool { TITLE_LOADED.load(std::sync::atomic::Ordering::Relaxed) }
/// the loading picture of the current load (user 2026-11-27, advisor: hold it ~3 s): None = no picture in this load;
/// Some(None) = its file was opened, Some(Some(t)) = its first frame was presented at t
pub static LOADPIC: std::sync::Mutex<Option<Option<std::time::Instant>>> = std::sync::Mutex::new(None);
/// the last playable level file loaded (a reload of the same level gets no hold)
pub static LAST_LEVEL: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
/// the file of the level load in progress (r_level_load decides the hold after it)
pub static LOADING_FILE: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
pub fn note_level_file(path: &str) {
    let f = path.rsplit(['/', '\\']).next().unwrap_or("").to_ascii_lowercase();
    if f.ends_with(".bze") {
        *LOADING_FILE.lock().unwrap() = f.clone();
    }
    if f.ends_with(".bze") && f != "loading.bze" { TITLE_LOADED.store(f == "title.bze", std::sync::atomic::Ordering::Relaxed); }
    // a playable level is up only after its own file: not the boot screens (Screen*), the title, or the loading screen
    if f.ends_with(".bze") { IN_LEVEL.store(!(f == "title.bze" || f.starts_with("loading") || f.starts_with("l_saload") || f.starts_with("screen")), std::sync::atomic::Ordering::Relaxed); }
}
/// the port font for the game's letters (user 2026-12-01 "font toggles"): on the title its menus (Feature::FontMenus),
/// in every other level its texts (Feature::FontTexts; user 2026-11-25: the in-level texts too). TITLESTYLE=0 (developer
/// override) = the game's own drawing everywhere. The playable build only: the gates keep the game's own text.
fn font_on(title: bool) -> bool {
    sim::env_var!("TITLESTYLE").as_deref() != Ok("0")
        && sim::features::on(if title { sim::features::Feature::FontMenus } else { sim::features::Feature::FontTexts })
}
/// the title's menu layout (Feature::RestyledMenus, "New menus"): the panel around the game's plaque, the Settings row,
/// the selection; independent of the font since 2026-12-01
fn layout_on() -> bool { crate::menudraw::title_new_menus() && sim::env_var!("TITLESTYLE").as_deref() != Ok("0") }
fn title_on(_mem: &Mem) -> bool {
    if sim::env_var!("TITLESTYLE").as_deref() == Ok("0") { return false; }
    TITLE_LOADED.load(std::sync::atomic::Ordering::Relaxed)
}
/// 0x44cfa0(buf) on the title: the letters go to the overlay, the rest is drawn by the game; false = not handled
pub fn title_render_text(h: &mut RenderHost, mem: &mut Mem, buf: u32) -> bool {
    // the widescreen pass prepares the same frame again on a copy: it only filters the letters out; the step's own pass
    // publishes the words (fix 2026-11-25, user: "flickering now")
    let publish = true;
    let base = FONT_BASE.with(|f| f.get());
    // the letters go to the overlay only with the port font; the title's layout (panel, Settings row) also with the
    // game's own letters, which then stay in the game's list
    let font = font_on(title_on(mem));
    let layout = title_on(mem) && layout_on();
    if !(font || layout) || base == 0 { if publish { crate::menudraw::set_title_lines(None); crate::menudraw::set_title_panel(None); } return false; }
    let n = mem.i32(0x4b39a8).max(0) as u32;
    let rev = glyph_chars(mem);
    let mut keep: Vec<[u8; 8]> = Vec::new();
    let mut keep_src: Vec<u32> = Vec::new();   // each kept record's own slot (crate::padglyph::remap)
    let mut letters: Vec<(i32, i32, i32, u8, char)> = Vec::new();   // x, glyph width, y, colour, character
    for k in 0..n {
        let e = buf + 8 * k;
        let raw: [u8; 8] = std::array::from_fn(|i| mem.u8(e + i as u32));
        let p = mem.u32(e);
        let (x, y, col) = (mem.i16(e + 4) as i32, mem.u8(e + 6) as i8 as i32, mem.u8(e + 7));
        let idx = p.wrapping_sub(base) / 0x10 + 1;
        let ch = if p >= base && (p - base) % 0x10 == 0 && idx < 256 && !(0x67..=0x6e).contains(&idx) { rev[idx as usize] } else { 0 };
        if ch == 0 || !font { keep.push(raw); keep_src.push(e); }
        if ch == 0 { continue; }
        letters.push((x, mem.i16(p + 0xc) as i32, y, col, ch as char));
    }
    // words: per line (same y), the gap after a glyph box; the smallest gap of the line is the letter spacing, a gap of
    // 3+ units more is a space (the engine's space is 6), 14+ more starts a new word (the menus' item spacing)
    let mut words: Vec<(i32, i32, i32, u8, String)> = Vec::new();   // x0, x1, y, colour, text
    let gap = |a: &(i32, i32, i32, u8, char), b: &(i32, i32, i32, u8, char)| b.0 - (a.0 + a.1);
    // review fix: the median gap of the line (glyph boxes differ from their advance, the smallest gap was skewed)
    let mut gaps: std::collections::HashMap<i32, Vec<i32>> = std::collections::HashMap::new();
    for w in letters.windows(2) { if w[0].2 == w[1].2 && w[1].0 > w[0].0 { gaps.entry(w[0].2).or_default().push(gap(&w[0], &w[1])); } }
    let min_gap: std::collections::HashMap<i32, i32> = gaps.into_iter().map(|(y, mut v)| { v.sort(); (y, v[v.len() / 2]) }).collect();
    // runs: same line and colour, gaps under 14 units over the median (the menus' item spacing is wider)
    for (i, l) in letters.iter().enumerate() {
        let prev = if i > 0 { Some(&letters[i - 1]) } else { None };
        let join = match (prev, words.last_mut()) {
            (Some(p), Some(_)) if p.2 == l.2 && l.0 > p.0 => { let d = gap(p, l) - min_gap.get(&l.2).copied().unwrap_or(0); if d < 14 { Some(d >= 3) } else { None } }
            _ => None,
        };
        match (join, words.last_mut()) {
            (Some(space), Some(wd)) if wd.3 == l.3 => { if space { wd.4.push('\u{1}'); } wd.4.push(l.4); wd.1 = l.0 + l.1; }
            _ => words.push((l.0, l.0 + l.1, l.2, l.3, l.4.to_string())),
        }
    }
    // spaces: from the source string when the run is found there, else the gap rule (marked \u{1} above)
    for w in words.iter_mut() {
        let plain: String = w.4.chars().filter(|c| *c != '\u{1}').collect();
        w.4 = spaced(&plain).unwrap_or_else(|| w.4.replace('\u{1}', " "));
    }
    // the title's two menus on the pause menu's panel (user 2026-11-27, "Full Settings panel"; advisor: same panel, words
    // and the game's icons moved together by one whole-unit vertical shift, game memory unchanged): recognised by their
    // words; the plaque itself is placed by bbgpu::title_panel_place
    // recognised by their layout, not their words (playtest 2026-12-02: the English names never matched a German, French ...
    // title, so the EU edition and every other language kept the game's own title): see title_roles
    let roles = title_roles(&words);
    let kind: u8 = if !(publish && layout) { 0 } else if roles.contains(&"load") { 1 } else if roles.contains(&"start") { 2 } else { 0 };
    let mut dy = 0;
    if kind != 0 {
        // the selected word blinks (colour 1 / 0 every step): this menu's last lit word stays selected
        TLIT.with(|l| {
            let mut l = l.borrow_mut();
            if l.as_ref().is_some_and(|(k, _)| *k != kind) { *l = None; }
            // Load / New / Quit (user 2026-11-30 "reacting to buttons"; the front end need not match the original): the
            // selection is script variable 0x4b2284 (1 Load, 2 New, 3 Quit; changes on the step of the press, measured with
            // DUMPSTEP); the game only shows it by blinking the word (lit 9 / unlit 11 steps), so following the blink lagged
            // up to 11 steps. Here the selected word is lit at once and the others not.
            if kind == 1 {
                if let Some(name) = match mem.u8(0x4b2284) { 1 => Some("load"), 2 => Some("new"), 3 => Some("quit"), _ => None } {
                    for (w, r) in words.iter_mut().zip(&roles) {
                        if ["load", "new", "quit"].contains(r) { w.3 = if *r == name { 1 } else { 0 }; }
                    }
                }
            }
            let lit = words.iter().find(|w| w.3 == 1).map(|w| w.4.clone());
            if let Some(w) = &lit { *l = Some((kind, w.clone())); }
            else if let Some((_, t)) = l.as_ref() { if let Some(w) = words.iter_mut().find(|w| w.4 == *t) { w.3 = 1; } }
            // TITLELAT=1 (diagnostics, 2026-11-30 "reacting to buttons"): per main-loop call the word the game lights and
            // the one the overlay shows as selected
            if sim::env_var!("TITLELAT").is_ok() {
                eprintln!("TITLELAT call {} lit {:?} shown {:?}", crate::sdlwin::STEP.load(std::sync::atomic::Ordering::Relaxed), lit, l.as_ref().map(|x| x.1.clone()));
            }
        });
        // (user 2026-11-30, "position like original"): the words stay where the game puts them; the frame is placed around
        // the game's own plaque box (menudraw::panel_dy), so no shift (the 11-27 centring in the moved panel is gone)
        let dx = 0;
        for w in words.iter_mut() { w.2 += dy; w.0 += dx; w.1 += dx; }
        for r in keep.iter_mut() {
            r[6] = ((r[6] as i8 as i32 + dy).clamp(-128, 127) as i8) as u8;
            let x = (i16::from_le_bytes([r[4], r[5]]) as i32 + dx).clamp(-32768, 32767) as i16;
            r[4..6].copy_from_slice(&x.to_le_bytes());
        }
    } else { TLIT.with(|l| *l.borrow_mut() = None); }
    // words as overlay lines: left edge, top, colour, the original width (the port font is squeezed to it)
    let mut extra = if publish && layout { title_settings_row(&mut words, &roles, dy) } else { None };
    // the game's own letters (FontMenus off, user 2026-12-01: "i am sure there is a ingame variant"): the port's own
    // words of the panel are laid out in the game's sprite font too, as more glyph records for its drawer: the Settings
    // row (as Start / Go back: lit by the selection, blinking as the game's lit words, lit 9 / unlit 11 steps), the
    // description and the Select / Back labels (their button icons stay the overlay's)
    let game_words = !font && kind != 0;
    crate::menudraw::set_title_game_letters(game_words);
    if !game_words { crate::menudraw::set_title_hint_x(None); }
    if publish {
        if kind == 0 { crate::menudraw::set_title_panel(None); } else {
            // the selected item's line, and its colour as the pause menu's selection (light gold, code 7)
            let sel = if kind == 2 && TROW.with(|t| t.get()) == Some(1) { Some("settings") } else { words.iter().zip(&roles).find(|(w, _)| w.3 == 1).map(|(_, r)| *r) };
            // Quit game on the save-file screen ends the program (to the desktop; run-checked 2026-12-02)
            let desc = crate::i18n::tr(match sel {
                Some("start") => "Play from this save file", Some("settings") => "Video, sound and controls", Some("goback") => "Back to the save files",
                Some("load") => "Load the chosen save file", Some("new") => "Start a new game", Some("quit") => "Quit to the desktop",
                _ => "Choose a save file",
            });
            crate::menudraw::set_title_panel(Some(desc));
            if game_words {
                let blink = |lit: bool| (lit && crate::sdlwin::STEP.load(std::sync::atomic::Ordering::Relaxed) % 20 < 9) as u8;
                if kind == 2 {
                    // Start / Go back in the game's letters follow the port's selection (as the restyled words do)
                    for (w, _) in words.iter().zip(&roles).filter(|(_, r)| **r == "start" || **r == "goback") {
                        for r in keep.iter_mut() {
                            let (x, y) = (i16::from_le_bytes([r[4], r[5]]) as i32, r[6] as i8 as i32);
                            if y == w.2 && x >= w.0 && x < w.1 { r[7] = blink(w.3 == 1); }
                        }
                    }
                    if extra.is_some() {
                        let lit = TROW.with(|t| t.get()) == Some(1);
                        keep.extend(game_glyphs(mem, base, crate::i18n::tr("Settings"), 0, true, -68 + dy, blink(lit)));
                    }
                }
                // the description and the hint labels at the overlay's places (menudraw: description top 29.2 (30.7 in the port font), labels
                // 41.28 panel units below the panel's centre; labels 8.64 right of each group's start at -57.7 / -12.3;
                // a panel unit is panel_scale() game units down and 1.6 x that across), less the glyphs' 2.2 top offset
                let (ps, pdy) = (crate::menudraw::panel_scale(), crate::menudraw::panel_dy());
                let gy = |u: f32| (pdy + u * ps - 2.2).round() as i32;
                keep.extend(game_glyphs(mem, base, desc, 0, true, gy(29.2), 0));   // just under the separator (27.5): the hint row needs the room
                // the hint row centred on the panel: [icon] label   [icon] label, the labels' widths in the game's letters
                // (an icon is 7.2 panel units, its label starts 8.64 after the icon's left edge, 12 units between groups)
                let unit = ps * 1.6;   // game units across per panel unit
                let wid = |t: &str| game_glyphs(mem, base, t, 0, false, 0, 0).last().map_or(0.0, |r| i16::from_le_bytes([r[4], r[5]]) as f32 + 8.0) / unit;
                let (w1, w2) = (8.64 + wid(crate::i18n::tr("Select")), 8.64 + wid(crate::i18n::tr("Back")));
                let x1 = -(w1 + 12.0 + w2) / 2.0;
                let x2 = x1 + w1 + 12.0;
                crate::menudraw::set_title_hint_x(Some([x1, x2]));
                for (gx, label) in [(x1, crate::i18n::tr("Select")), (x2, crate::i18n::tr("Back"))] {
                    // label centred on its icon's centre line (the glyphs' 2.2 top offset + half their 5.3 cap height)
                    let y = (pdy + (43.2 - crate::menudraw::TITLE_HINT_DY) * ps - 4.85).round() as i32;
                    keep.extend(game_glyphs(mem, base, label, ((gx + 8.64) * unit).round() as i32, false, y, 0));
                }
                extra = None;
            }
            for w in words.iter_mut() { if w.3 == 1 { w.3 = 7; } }
            extra = extra.map(|e| e.replace(">CP1 ", ">CP7 "));
        }
    }
    // the game draws only what is not a letter; its list is restored afterwards
    crate::padglyph::remap(mem, &keep_src, buf);   // the controller glyphs follow their records
    // QA G1 (2026-12-02): the records written (the game's and the panel's own) never pass the buffer's capacity
    // (0x4b3640 records, carved from the level arena by 0x42e7a0; 1000 on the title, at most ~96 used), and every byte
    // written is restored
    let cap = mem.i32(0x4b3640).max(0) as usize;
    let (write, dropped) = glyph_write_count(n as usize, keep.len(), cap);
    if dropped > 0 { eprintln!("[portmenu] title glyphs: {} records for a buffer of {cap}; {dropped} not drawn", keep.len()); }
    keep.truncate(write);
    let span = write.max(n as usize) as u32;
    let saved: Vec<u8> = (0..8 * span).map(|i| mem.u8(buf + i)).collect();
    for (k, r) in keep.iter().enumerate() { for i in 0..8 { mem.set_u8(buf + 8 * k as u32 + i, r[i as usize]); } }
    mem.set_i32(0x4b39a8, keep.len() as i32);
    // the icons: their textures are 16x nearest-neighbour upscales (menudraw::replace_texture), sampled linearly
    h.run(mem, 0x44cfa0, &[buf]);
    mem.set_i32(0x4b39a8, n as i32);
    for (i, b) in saved.iter().enumerate() { mem.set_u8(buf + i as u32, *b); }
    // the game's own letters (FontMenus off): only the port's own Settings row is drawn in the port font
    if !font { words.clear(); }
    let mut lines: Vec<String> = words.iter().map(|(x0, x1, y, col, t)| format!(">CX{x0} >CY{y} >CW{} >CP{col} {t} >W1 ", x1 - x0)).collect();
    lines.extend(extra);
    if publish {
        // an empty list while the panel is up (the game's own letters): the overlay still draws the frame's art, the
        // description and the hints (menudraw::draw runs on Some)
        crate::menudraw::set_title_lines(if lines.is_empty() && kind == 0 { None } else { Some(lines) });
    }
    true
}

/// the game's own letters for `text` (glyph records as its text engine 0x44d100 lays them out: pointer, x i16, y i8,
/// colour): a character with a glyph (table 0x4ae3a8, record `base + (g - 1) * 0x10`) is placed at x, then x =
/// how many glyph records title_render_text may write (QA G1): all it has, at most the buffer's capacity (never fewer than
/// the game's own n, which the game itself put there); and how many are dropped
fn glyph_write_count(n: usize, have: usize, cap: usize) -> (usize, usize) {
    let limit = cap.max(n);
    (have.min(limit), have.saturating_sub(limit))
}

/// the roles of the title's menu words, by their layout (playtest 2026-12-02: the words differ per language): a line holding
/// a number is a save slot, not a menu line; one line of three words is Load / New / Quit (left to right); two words on two
/// lines are Start / Go back (top to bottom); anything else has no role
fn title_roles(words: &[(i32, i32, i32, u8, String)]) -> Vec<&'static str> {
    let mut roles = vec![""; words.len()];
    let slot_line = |y: i32| words.iter().any(|w| w.2 == y && w.4.chars().any(|c| c.is_ascii_digit()));
    let menu: Vec<usize> = (0..words.len()).filter(|&i| !slot_line(words[i].2)).collect();
    let mut lines: Vec<i32> = menu.iter().map(|&i| words[i].2).collect();
    lines.sort();
    lines.dedup();
    if let Some(&y) = lines.iter().find(|&&y| menu.iter().filter(|&&i| words[i].2 == y).count() == 3) {
        let mut row: Vec<usize> = menu.iter().copied().filter(|&i| words[i].2 == y).collect();
        row.sort_by_key(|&i| words[i].0);
        for (i, r) in row.into_iter().zip(["load", "new", "quit"]) { roles[i] = r; }
    } else if menu.len() == 2 && lines.len() == 2 {
        let (a, b) = (menu[0], menu[1]);
        let (top, bottom) = if words[a].2 < words[b].2 { (a, b) } else { (b, a) };
        roles[top] = "start";
        roles[bottom] = "goback";
    }
    roles
}

/// the character of each glyph index of the game's font table (0x4ae3a8): every Latin-1 letter the font has (playtest
/// 2026-12-02: "ZURÜCK" - the table stopped at 126, so Ü / glyph 127 and every accented letter stayed with the game while
/// the rest went to the overlay, which split the word); the first character of a shared glyph wins
fn glyph_chars(mem: &Mem) -> [u8; 256] {
    let mut rev = [0u8; 256];
    for c in 33u32..=255 { let g = mem.u8(0x4ae3a8 + c); if g != 0 && rev[g as usize] == 0 { rev[g as usize] = c as u8; } }
    rev
}

/// two panel words alike with their spaces ignored (the game's letters may split a word: "Q uit game")
fn same_word(a: &str, b: &str) -> bool {
    a.chars().filter(|c| *c != ' ').map(|c| c.to_ascii_lowercase()).eq(b.chars().filter(|c| *c != ' ').map(|c| c.to_ascii_lowercase()))
}

/// the plain letter of an accented Latin-1 / Œ letter (None: not an accented letter)
fn plain_letter(c: char) -> Option<char> {
    Some(match c {
        'À'..='Å' => 'A', 'Ç' => 'C', 'È'..='Ë' => 'E', 'Ì'..='Ï' => 'I', 'Ñ' => 'N', 'Ò'..='Ö' | 'Ø' => 'O', 'Ù'..='Ü' => 'U', 'Ý' => 'Y',
        'à'..='å' => 'a', 'ç' => 'c', 'è'..='ë' => 'e', 'ì'..='ï' => 'i', 'ñ' => 'n', 'ò'..='ö' | 'ø' => 'o', 'ù'..='ü' => 'u', 'ý' | 'ÿ' => 'y',
        'ß' => 's', 'Œ' => 'O', 'œ' => 'o', _ => return None,
    })
}

/// trunc(x + advance * scale) with the advance from the table's second half (0x4ae3a8 + 0x100 + char) and the scale
/// the f32 at 0x4efb88 (the engine's own rule, helpers::x87_add_scaled_trunc); a space adds 6; anything without a glyph
/// is skipped. `centre`: x is the run's centre (>CC), else its left edge. Local-model draft, the advance rule from the
/// engine in review (the draft used the glyph box width at +0xc, which spaced the letters too wide).
pub fn game_glyphs(mem: &Mem, base: u32, text: &str, x: i32, centre: bool, y: i32, col: u8) -> Vec<[u8; 8]> {
    let scale = f32::from_bits(mem.u32(0x4efb88)) as f64;
    // a Latin-1 letter through the font's own 256-entry table; one the font lacks as its plain letter (2026-12-02: the
    // translated panel descriptions)
    let one = |c: u32| -> Option<(u32, u32)> {
        if !(33..=255).contains(&c) { return None; }
        let g = mem.u8(0x4ae3a8 + c);
        (g != 0).then(|| (base + (g as u32 - 1) * 0x10, mem.u8(0x4ae3a8 + 0x100 + c) as u32))
    };
    let glyph = |c: char| -> Option<(u32, u32)> { one(c as u32).or_else(|| plain_letter(c).and_then(|p| one(p as u32))) };
    // the run's width: the same steps from 0
    let mut w = 0i32;
    for c in text.chars() { if c == ' ' { w += 6; } else if let Some((_, a)) = glyph(c) { w = (w as f64 + a as f64 * scale).trunc() as i32; } }
    let mut cx = if centre { x - w / 2 } else { x };
    let mut out = Vec::new();
    for c in text.chars() {
        if c == ' ' { cx += 6; continue; }
        let Some((p, a)) = glyph(c) else { continue };
        let mut r = [0u8; 8];
        r[0..4].copy_from_slice(&p.to_le_bytes());
        r[4..6].copy_from_slice(&(cx.clamp(i16::MIN as i32, i16::MAX as i32) as i16).to_le_bytes());
        r[6] = y.clamp(-128, 127) as i8 as u8;
        r[7] = col;
        out.push(r);
        cx = (cx as f64 + a as f64 * scale).trunc() as i32;
    }
    out
}

#[cfg(test)]
mod glyph_tests {
    use super::*;
    /// the game's letters laid out by the engine's rule (local-model draft; expected values recomputed in review)
    #[test]
    fn panel_words_with_a_split_letter() {
        assert!(same_word("Q uit game", "Quit game") && same_word("LOAD GAME", "Load game") && !same_word("New game", "Quit game"));
    }

    #[test]
    fn accented_letters_use_the_font_or_their_plain_letter() {
        let mut m = Mem::default();
        m.add(0x4ae000, vec![0; 0x1000]); m.add(0x4ef000, vec![0; 0x1000]);
        m.set_u32(0x4efb88, 1.0f32.to_bits());
        for (c, g, adv) in [(b'e', 1u8, 5u8), (0xe9u8, 2, 6)] { m.set_u8(0x4ae3a8 + c as u32, g); m.set_u8(0x4ae3a8 + 0x100 + c as u32, adv); }
        m.set_u8(0x4ae3a8 + b'u' as u32, 3); m.set_u8(0x4ae3a8 + 0x100 + b'u' as u32, 4);
        // 'é' has its own glyph (2); 'ü' has none: its plain 'u' (3)
        let r = game_glyphs(&m, 0x100000, "éü", 0, false, 0, 0);
        let p = |r: &[u8; 8]| u32::from_le_bytes([r[0], r[1], r[2], r[3]]);
        assert_eq!(r.iter().map(p).collect::<Vec<_>>(), [0x100010, 0x100020]);
    }

    /// QA G1: never more glyph records than the buffer holds (the title: 1000, ~96 used)
    #[test]
    fn glyph_writes_stay_in_the_buffer() {
        assert_eq!(super::glyph_write_count(65, 96, 1000), (96, 0));
        assert_eq!(super::glyph_write_count(65, 96, 80), (80, 16));
        assert_eq!(super::glyph_write_count(65, 96, 0), (65, 31), "no capacity read: the game's own n");
        assert_eq!(super::glyph_write_count(0, 0, 1000), (0, 0));
    }

    /// playtest 2026-12-02: the title's menus are recognised by their layout in every language
    #[test]
    fn title_roles_by_layout() {
        let w = |x: i32, y: i32, t: &str| (x, x + 20, y, 0u8, t.to_string());
        // Load / New / Quit under the save slots (German), any order in the list
        let main = vec![w(-60, -20, "1."), w(-50, -20, "17"), w(20, -20, "4."), w(30, -20, "LEER"),
                        w(40, 10, "SPIEL BEENDEN"), w(-80, 10, "SPIEL LADEN"), w(-20, 10, "NEUES SPIEL")];
        assert_eq!(super::title_roles(&main), vec!["", "", "", "", "quit", "load", "new"]);
        // Start / Go back (the user's screenshot), and in English
        assert_eq!(super::title_roles(&[w(0, -10, "START"), w(0, 5, "ZURÜCK")]), vec!["start", "goback"]);
        assert_eq!(super::title_roles(&[w(0, 5, "Go back"), w(0, -10, "Start")]), vec!["goback", "start"]);
        // anything else: no roles
        assert!(super::title_roles(&[w(0, 0, "PRESS START")]).iter().all(|r| r.is_empty()));
        assert!(super::title_roles(&[w(0, 0, "A"), w(30, 0, "B")]).iter().all(|r| r.is_empty()), "two words on one line");
    }

    /// playtest 2026-12-02: accented letters of the game's font map back to their characters (ZURÜCK stays one word)
    #[test]
    fn glyph_chars_cover_latin1() {
        let mut m = Mem::default();
        m.add(0x4ae000, vec![0u8; 0x1000]);
        for (c, g) in [(b'Z', 62u8), (b'U', 57), (0xDCu8, 127), (0xFC, 80), (0xDF, 111)] { m.set_u8(0x4ae3a8 + c as u32, g); }
        let r = super::glyph_chars(&m);
        assert_eq!((r[62], r[57], r[127] as char, r[80] as char, r[111] as char), (b'Z', b'U', 'Ü', 'ü', 'ß'));
    }

    #[test]
    fn game_glyphs_layout() {
        let mut m = Mem::default();
        let base = 0x100000u32;
        let mut table = vec![0u8; 0x200];
        table[65] = 1; table[66] = 2;                   // 'A', 'B' glyphs
        table[0x100 + 65] = 8; table[0x100 + 66] = 6;   // their advances
        m.add(0x4ae3a8, table);
        m.add(base, vec![0; 0x40]);
        m.add(0x4efb88, 1.5f32.to_bits().to_le_bytes().to_vec());
        let x = |r: &[u8; 8]| i16::from_le_bytes([r[4], r[5]]) as i32;
        let p = |r: &[u8; 8]| u32::from_le_bytes([r[0], r[1], r[2], r[3]]);
        // 'A' at 10, x = trunc(10 + 8 * 1.5) = 22 for 'B', then trunc(22 + 9) = 31, the space + 6 = 37
        let v = game_glyphs(&m, base, "AB A", 10, false, -5, 1);
        assert_eq!(v.iter().map(x).collect::<Vec<_>>(), vec![10, 22, 37]);
        assert_eq!(v.iter().map(p).collect::<Vec<_>>(), vec![base, base + 0x10, base]);
        assert!(v.iter().all(|r| r[6] == 0xfb && r[7] == 1));
        // centred "AB": width 21, left = -10
        assert_eq!(game_glyphs(&m, base, "AB", 0, true, 0, 0).iter().map(x).collect::<Vec<_>>(), vec![-10, 2]);
        assert_eq!(game_glyphs(&m, base, "A?\u{e9}", 0, false, 0, 0).len(), 1);
    }
}

// The title's Start / Go back list gets a middle row, Settings (user 2026-11-25, as the PS1 had Controller
// Configuration there): the original list keeps its own cursor (Start or Go back, its selected word is yellow); the
// port's row lies between them. While Settings is selected the original cursor stays where it was and the port takes the
// input; moving on lets the press through only when the original has to move too.
thread_local! {
    static TROW: std::cell::Cell<Option<u8>> = const { std::cell::Cell::new(None) };   // 0 Start, 1 Settings, 2 Go back
    // the game's own row (0 Start, 2 Go back) as the port moved it: every Up / Down the port lets through or injects
    // (user 2026-11-30: wrap from last to first, react at once); None until the menu shows
    static GROW: std::cell::Cell<Option<u8>> = const { std::cell::Cell::new(None) };
    // presses the port gives the game this poll (active-low bits cleared in the packet once)
    static INJECT: std::cell::Cell<u16> = const { std::cell::Cell::new(0) };
    static TORIG: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
    static TPREV: std::cell::Cell<u16> = const { std::cell::Cell::new(0xffff) };
    static TITLE_MENU: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// the title menu's last lit word (menu kind 1 save files / 2 Start-Go back, text): the game blinks the selection
    static TLIT: std::cell::RefCell<Option<(u8, String)>> = const { std::cell::RefCell::new(None) };
}
/// the restyled words of this step: the Start / Go back screen gets the Settings row (and loses its selection while it is on it)
fn title_settings_row(words: &mut Vec<(i32, i32, i32, u8, String)>, roles: &[&'static str], dy: i32) -> Option<String> {
    let find = |_w: &Vec<(i32, i32, i32, u8, String)>, t: &str| roles.iter().position(|r| *r == t);
    if sim::env_var!("TITLELOG").is_ok() { thread_local! { static L: std::cell::RefCell<String> = Default::default(); } let k = format!("{:?}", words.iter().map(|w| (&w.4, w.3)).collect::<Vec<_>>()); L.with(|l| if *l.borrow() != k { eprintln!("[titlewords] {k}"); *l.borrow_mut() = k; }); }
    let (Some(st), Some(gb)) = (find(words, "start"), find(words, "goback")) else { TROW.with(|t| t.set(None)); GROW.with(|g| g.set(None)); return None };
    // the selected word blinks (colour 1 / 0 every step): the original row changes only when one of them is lit
    let blink = if words[gb].3 == 1 { 2 } else if words[st].3 == 1 { 0 } else { TORIG.with(|o| o.get()) };
    // the game's row as the port moved it (instant); the blinking word only before the first move
    let orig = GROW.with(|g| { if g.get().is_none() { g.set(Some(blink)); } g.get().unwrap_or(blink) });
    TORIG.with(|o| o.set(orig));
    words[st].3 = (orig == 0) as u8;
    words[gb].3 = (orig == 2) as u8;
    let row = TROW.with(|t| { let r = match t.get() { Some(1) => 1, _ => orig }; t.set(Some(r)); r });
    if row == 1 { words[st].3 = 0; words[gb].3 = 0; }
    Some(format!(">CC0 >CY{} >CP{} {} >W1 ", -68 + dy, if row == 1 { 1 } else { 0 }, crate::i18n::tr("Settings")))
}
/// the title's input for the Settings row (before the game reads the packet); true = the port took it
fn title_input(h: &mut RenderHost, mem: &mut Mem) {
    // back from the original controller-configuration screen (user 2026-11-26: "confirming on the original screen should go
    // back to the last settings page"): it runs while script var 0x1b == 0x12; when the var leaves 0x12 the port menu
    // reopens on Controls / Button layout with the chosen configuration
    if CFG_SCREEN.with(|c| c.get()) {
        if mem.u8(0x4b2260 + 0x1b) != 0x12 {
            CFG_SCREEN.with(|c| c.set(false));
            let s = crate::settings::saves_dir().map(|d| crate::settings::PortSettings::load(&d)).unwrap_or_else(crate::settings::PortSettings::fresh);
            let full = crate::sdlwin::is_fullscreen();
            let (lay, ont) = layout_state(mem);
            MENU.with(|m| { let mut m = m.borrow_mut(); m.open_pause(s, full); fill_display(&mut m); m.layout = lay; m.on_title = ont; m.go_to(crate::portmenu::Item::ButtonLayout); });
            TITLE_MENU.with(|t| t.set(true));
            PREV.with(|p| p.set(mem.u16(0x4b31c2)));
            SWALLOW.with(|w| w.set(w.get() | 0x4008));
            set_layout(h, mem, lay);
            eprintln!("[ctrlcfg] screen closed, configuration {}", lay + 1);
        }
        return;
    }
    // review fix 2026-11-25 (user: after the pause menu inputs were lost and a button reopened a menu): the row state is
    // the title's only; off the title it is cleared and nothing is taken
    if !title_on(mem) { TROW.with(|t| t.set(None)); GROW.with(|g| g.set(None)); }
    let Some(row) = TROW.with(|t| t.get()) else { TPREV.with(|p| p.set(mem.u16(0x4b31c2))); return };
    let cur = mem.u16(0x4b31c2);
    let prev = TPREV.with(|p| p.replace(cur));
    let pressed = |bit: u16| cur & bit == 0 && prev & bit != 0;
    let orig = GROW.with(|g| g.get()).unwrap_or(TORIG.with(|o| o.get()));
    let mut hide = 0u16;
    // (user 2026-11-30) the rows wrap: Down on Go back -> Start, Up on Start -> Go back; the game itself does not wrap,
    // so the port hides that press and gives the game the opposite one (Go back <-> Start is one step for it)
    let set_game = |r: u8| GROW.with(|g| g.set(Some(r)));
    if row == 0 && pressed(0x0040) { TROW.with(|t| t.set(Some(1))); hide |= 0x0040; }
    else if row == 0 && pressed(0x0010) { TROW.with(|t| t.set(Some(2))); hide |= 0x0010; if orig == 0 { INJECT.with(|i| i.set(i.get() | 0x0040)); set_game(2); } }
    else if row == 2 && pressed(0x0010) { TROW.with(|t| t.set(Some(1))); hide |= 0x0010; }
    else if row == 2 && pressed(0x0040) { TROW.with(|t| t.set(Some(0))); hide |= 0x0040; if orig == 2 { INJECT.with(|i| i.set(i.get() | 0x0010)); set_game(0); } }
    else if row == 1 {
        if pressed(0x0010) { TROW.with(|t| t.set(Some(0))); if orig != 2 { hide |= 0x0010; } else { set_game(0); } }
        else if pressed(0x0040) { TROW.with(|t| t.set(Some(2))); if orig != 0 { hide |= 0x0040; } else { set_game(2); } }
        else if pressed(0x4000) || pressed(0x0008) {
            // Settings: the port menu over the title (Video tab first); closing returns here
            let s = crate::settings::saves_dir().map(|d| crate::settings::PortSettings::load(&d)).unwrap_or_else(crate::settings::PortSettings::fresh);
            let full = crate::sdlwin::is_fullscreen();
            let (lay, ont) = layout_state(mem);
            MENU.with(|m| { let mut m = m.borrow_mut(); m.open_pause(s, full); fill_display(&mut m); m.layout = lay; m.on_title = ont; m.tab = 1; });
            TITLE_MENU.with(|t| t.set(true));
            PREV.with(|p| p.set(cur));
            hide |= 0x4008;
            eprintln!("[portmenu] settings from the title");
        }
        hide |= !cur & 0x4008;   // the original's own confirm stays off while Settings is selected
    }
    if hide != 0 { SWALLOW.with(|w| w.set(w.get() | hide)); }
    // Enter also reaches the menus through the key register 0x4b18d0 (bit 0 = confirm in 0x42b4a0): off on Settings
    if TROW.with(|t| t.get()) == Some(1) || hide & 0x4008 != 0 { mem.set_u16(0x4b18d0, 0); }
    let _ = h;
}

thread_local! { static CFG_SCREEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
/// the game's button layout (configuration 0..3 at game+0x10051) and whether the title is on (for the menu's Button layout)
/// the button layout chosen in the port (port.cfg button_layout): stored, saved and applied with the game's own remap
fn set_layout(h: &mut RenderHost, mem: &mut Mem, n: u8) {
    LAYOUT.store(n & 3, std::sync::atomic::Ordering::Relaxed);
    MENU.with(|m| m.borrow_mut().s.button_layout = n & 3);
    if let Some(d) = crate::settings::saves_dir() { let mut s = crate::settings::PortSettings::load(&d); s.button_layout = n & 3; let _ = s.save(&d); }
    let g = mem.u32(0x52fd00); if g != 0 { mem.set_u8(g + 0x10051, n & 3); h.run(mem, 0x448fa0, &[]); }
    eprintln!("[portmenu] button layout {}", (n & 3) + 1);
}
/// the port's layout, kept on the game (a new game resets game+0x10051 to 0 in 0x407190 / 0x406190; a loaded save brings
/// its own): re-applied each poll when they differ; playable build only
pub static LAYOUT: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
fn keep_layout(h: &mut RenderHost, mem: &mut Mem) {
    if !sim::features::on(sim::features::Feature::Port) || CFG_SCREEN.with(|c| c.get()) { return; }
    let g = mem.u32(0x52fd00); if g == 0 { return; }
    let n = LAYOUT.load(std::sync::atomic::Ordering::Relaxed);
    if mem.u8(g + 0x10051) != n { mem.set_u8(g + 0x10051, n); h.run(mem, 0x448fa0, &[]); }
}
fn layout_state(mem: &Mem) -> (u8, bool) { let g = mem.u32(0x52fd00); (if g != 0 { mem.u8(g + 0x10051) & 3 } else { 0 }, title_on(mem)) }
/// The original controller-configuration screen (2026-11-26, user: "squeeze it into our settings menu"): the PC title pack
/// keeps the PS1's screen (its object block waits for script var 0x1b == 0x12) but its new-game dialog lost the entry;
/// this runs what the PS1 title script's confirm rows run (PS1 TITLE chunk 1, cursor var 0x25 == 2): var 0x1b = 0x12;
/// fade colour 00/ff/ff (act 69 x3: 0x4b2190, 0x4b236b, 0x4b236a); start the fade (act 71: 0x44be90(0x41, 0x400));
/// var 0x29 |= 2; var 0x28 = 0; var 0x27 = game[0x10051]. Title only.
fn ctrlcfg_screen(h: &mut RenderHost, mem: &mut Mem) {
    mem.set_u8(0x4b2260 + 0x1b, 0x12);
    mem.set_u8(0x4b2190, 0); mem.set_u8(0x4b236b, 0xff); mem.set_u8(0x4b236a, 0xff);
    h.run(mem, 0x44be90, &[0x41, 0x400]);
    let v = mem.u8(0x4b2260 + 0x29) | 2; mem.set_u8(0x4b2260 + 0x29, v);
    mem.set_u8(0x4b2260 + 0x28, 0);
    let g = mem.u32(0x52fd00); let c = mem.u8(g + 0x10051); mem.set_u8(0x4b2260 + 0x27, c);
    CFG_SCREEN.with(|c| c.set(true));
    eprintln!("[ctrlcfg] the original controller-configuration screen");
}
/// the Resolution row's choices: the display's modes and the window's current size
fn fill_display(m: &mut PortMenu) {
    if let Some((modes, size)) = crate::sdlwin::with(|w| (w.display_modes(), w.size())) {
        m.modes = modes;
        m.res = size;
        if !m.modes.contains(&size) { m.modes.push(size); m.modes.sort_by(|a, b| (b.0 * b.1).cmp(&(a.0 * a.1))); }
    }
}
