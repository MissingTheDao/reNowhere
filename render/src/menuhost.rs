//! The port settings menu in the game (PLAN 7d, 2026-11-25): opened from the pause menu's Video / Sound, drawn as port text ids through the game's own text engine (0x44e310), fed by the virtual pad packet. Hand-written glue around crate::portmenu.

use sim::mem::Mem;
use crate::portmenu::{PortMenu, Nav, Act};
use crate::renderhost::RenderHost;

thread_local! {
    static MENU: std::cell::RefCell<PortMenu> = std::cell::RefCell::new(PortMenu::default());
    static PREV: std::cell::Cell<u16> = const { std::cell::Cell::new(0) };
    static QUITTING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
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

/// the script action hook: true = skip the action
pub fn menu_act(h: &mut RenderHost, mem: &mut Mem, id: u8, rec: u32) -> bool {
    if is_open() && (id == 49 || id == 51 || id == 52) {
        return true;
    }
    // review fix (MENULOG=3 trace, 2026-11-25): after action 120 the pause object runs action 18 setting its state
    // variable 0x2a to 2 (record +4 value, +6 variable), which starts the original sub-menu; while ours is open it stays
    // in its list state
    if is_open() && id == 18 && mem.u8(rec + 6) == 0x2a && mem.u8(rec + 4) == 2 {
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
pub fn menu_cond(id: u8) -> Option<u32> {
    if is_open() && id == 55 {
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
        .unwrap_or_default();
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
    let raw = mem.u16(0x4b31c2);   // this poll's packet as built (active low)
    keep_layout(h, mem);
    OPEN_FLAG.store(is_open(), std::sync::atomic::Ordering::Relaxed);
    if !is_open() { title_input(h, mem); }
    // the whole pause menu is the port's (user 2026-11-25): opened when the game pauses (0x4b226c = 1); not again while
    // a quit to the title is under way
    if mem.u8(0x4b226c) != 1 { QUITTING.with(|q| q.set(false)); }
    if !is_open() && mem.u8(0x4b226c) == 1 && !QUITTING.with(|q| q.get()) && sim::env_var!("PORTMENU").as_deref() != Ok("0") {
        if !mem.regions.iter().any(|(b, _)| *b == SCRATCH) { mem.regions.push((SCRATCH, sim::pages::Pages::zeroed(0x10000))); }
        let s = crate::settings::saves_dir().map(|d| crate::settings::PortSettings::load(&d)).unwrap_or_default();
        let full = crate::sdlwin::is_fullscreen();
        let (lay, ont) = layout_state(mem);
        MENU.with(|m| { let mut m = m.borrow_mut(); m.open_pause(s, full); fill_display(&mut m); m.layout = lay; m.on_title = ont; });
        PREV.with(|p| p.set(mem.u16(0x4b31c2)));
        eprintln!("[portmenu] pause menu");
    }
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
                mem.set_u8(0x4b226c, 2); eprintln!("[portmenu] resume");
                // review fix 2026-11-25: leaving the pause menu also keeps the settings (port.cfg was only written by Close)
                let s = MENU.with(|m| { let m = m.borrow(); let mut s = m.s; s.fullscreen = m.fullscreen; s.resolution = Some(m.res); s });
                if let Some(d) = crate::settings::saves_dir() { let _ = s.save(&d); }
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
            Act::LayoutScreen => { TITLE_MENU.with(|t| t.set(false)); ctrlcfg_screen(h, mem); }
            Act::Close => {
                let s = MENU.with(|m| { let m = m.borrow(); let mut s = m.s; s.fullscreen = m.fullscreen; s.resolution = Some(m.res); s });
                if let Some(d) = crate::settings::saves_dir() {
                    if let Err(e) = s.save(&d) {
                        eprintln!("[portmenu] port.cfg not written: {e}");
                    }
                }
                retro_gl11::state::PERSP.store(s.perspective, std::sync::atomic::Ordering::Relaxed);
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
    if !restyle_on() { return; }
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
        if f.starts_with("l_p") && f.ends_with("_0.bze") { *LOADPIC.lock().unwrap() = Some(None); }
        *LOADING_FILE.lock().unwrap() = f.clone();
    }
    if f.ends_with(".bze") && f != "loading.bze" { TITLE_LOADED.store(f == "title.bze", std::sync::atomic::Ordering::Relaxed); }
    // a playable level is up only after its own file: not the boot screens (Screen*), the title, or the loading screen
    if f.ends_with(".bze") { IN_LEVEL.store(!(f == "title.bze" || f.starts_with("loading") || f.starts_with("l_saload") || f.starts_with("screen")), std::sync::atomic::Ordering::Relaxed); }
}
/// the text restyle runs in every level (user 2026-11-25: the in-level texts too); TITLESTYLE=0 = original drawing
fn restyle_on() -> bool { crate::menudraw::ENHANCE.load(std::sync::atomic::Ordering::Relaxed) && sim::env_var!("TITLESTYLE").as_deref() != Ok("0") }   // the playable build only: the gates keep the game's own text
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
    if !restyle_on() || base == 0 { if publish { crate::menudraw::set_title_lines(None); crate::menudraw::set_title_panel(None); } return false; }
    let n = mem.i32(0x4b39a8).max(0) as u32;
    let mut rev = [0u8; 256];
    for c in 33u32..127 { let g = mem.u8(0x4ae3a8 + c); if g != 0 && rev[g as usize] == 0 { rev[g as usize] = c as u8; } }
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
        if ch == 0 { keep.push(raw); keep_src.push(e); continue; }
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
    let has = |w: &Vec<(i32, i32, i32, u8, String)>, t: &str| w.iter().any(|x| x.4.eq_ignore_ascii_case(t));
    let kind: u8 = if !(publish && title_on(mem)) { 0 } else if has(&words, "Load game") && has(&words, "New game") { 1 } else if has(&words, "Start") && has(&words, "Go back") { 2 } else { 0 };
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
                if let Some(name) = match mem.u8(0x4b2284) { 1 => Some("Load game"), 2 => Some("New game"), 3 => Some("Quit game"), _ => None } {
                    for w in words.iter_mut() {
                        if ["Load game", "New game", "Quit game"].iter().any(|n| w.4.eq_ignore_ascii_case(n)) { w.3 = if w.4.eq_ignore_ascii_case(name) { 1 } else { 0 }; }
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
    // the game draws only what is not a letter; its list is restored afterwards
    crate::padglyph::remap(mem, &keep_src, buf);   // the controller glyphs follow their records
    let saved: Vec<u8> = (0..8 * n).map(|i| mem.u8(buf + i)).collect();
    for (k, r) in keep.iter().enumerate() { for i in 0..8 { mem.set_u8(buf + 8 * k as u32 + i, r[i as usize]); } }
    mem.set_i32(0x4b39a8, keep.len() as i32);
    // the icons: their textures are 16x nearest-neighbour upscales (menudraw::replace_texture), sampled linearly
    h.run(mem, 0x44cfa0, &[buf]);
    mem.set_i32(0x4b39a8, n as i32);
    for (i, b) in saved.iter().enumerate() { mem.set_u8(buf + i as u32, *b); }
    // words as overlay lines: left edge, top, colour, the original width (the port font is squeezed to it)
    let mut extra = if publish && title_on(mem) { title_settings_row(&mut words, dy) } else { None };
    if publish {
        if kind == 0 { crate::menudraw::set_title_panel(None); } else {
            // the selected item's line, and its colour as the pause menu's selection (light gold, code 7)
            let sel = if kind == 2 && TROW.with(|t| t.get()) == Some(1) { Some("settings".to_string()) } else { words.iter().find(|w| w.3 == 1).map(|w| w.4.to_ascii_lowercase()) };
            let desc = match sel.as_deref() {
                Some("start") => "Play from this save file", Some("settings") => "Video, sound and controls", Some("go back") => "Back to the save files",
                Some("load game") => "Load the chosen save file", Some("new game") => "Start a new game", Some("quit game") => "Leave the game",
                _ => "Choose a save file",
            };
            crate::menudraw::set_title_panel(Some(desc));
            for w in words.iter_mut() { if w.3 == 1 { w.3 = 7; } }
            extra = extra.map(|e| e.replace(">CP1 ", ">CP7 "));
        }
    }
    let mut lines: Vec<String> = words.iter().map(|(x0, x1, y, col, t)| format!(">CX{x0} >CY{y} >CW{} >CP{col} {t} >W1 ", x1 - x0)).collect();
    lines.extend(extra);
    if publish {
        crate::menudraw::set_title_lines(if lines.is_empty() { None } else { Some(lines) });
    }
    true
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
fn title_settings_row(words: &mut Vec<(i32, i32, i32, u8, String)>, dy: i32) -> Option<String> {
    let find = |w: &Vec<(i32, i32, i32, u8, String)>, t: &str| w.iter().position(|x| x.4.eq_ignore_ascii_case(t));
    if sim::env_var!("TITLELOG").is_ok() { thread_local! { static L: std::cell::RefCell<String> = Default::default(); } let k = format!("{:?}", words.iter().map(|w| (&w.4, w.3)).collect::<Vec<_>>()); L.with(|l| if *l.borrow() != k { eprintln!("[titlewords] {k}"); *l.borrow_mut() = k; }); }
    let (Some(st), Some(gb)) = (find(words, "Start"), find(words, "Go back")) else { TROW.with(|t| t.set(None)); GROW.with(|g| g.set(None)); return None };
    // the selected word blinks (colour 1 / 0 every step): the original row changes only when one of them is lit
    let blink = if words[gb].3 == 1 { 2 } else if words[st].3 == 1 { 0 } else { TORIG.with(|o| o.get()) };
    // the game's row as the port moved it (instant); the blinking word only before the first move
    let orig = GROW.with(|g| { if g.get().is_none() { g.set(Some(blink)); } g.get().unwrap_or(blink) });
    TORIG.with(|o| o.set(orig));
    words[st].3 = (orig == 0) as u8;
    words[gb].3 = (orig == 2) as u8;
    let row = TROW.with(|t| { let r = match t.get() { Some(1) => 1, _ => orig }; t.set(Some(r)); r });
    if row == 1 { words[st].3 = 0; words[gb].3 = 0; }
    Some(format!(">CC0 >CY{} >CP{} Settings >W1 ", -68 + dy, if row == 1 { 1 } else { 0 }))
}
/// the title's input for the Settings row (before the game reads the packet); true = the port took it
fn title_input(h: &mut RenderHost, mem: &mut Mem) {
    // back from the original controller-configuration screen (user 2026-11-26: "confirming on the original screen should go
    // back to the last settings page"): it runs while script var 0x1b == 0x12; when the var leaves 0x12 the port menu
    // reopens on Controls / Button layout with the chosen configuration
    if CFG_SCREEN.with(|c| c.get()) {
        if mem.u8(0x4b2260 + 0x1b) != 0x12 {
            CFG_SCREEN.with(|c| c.set(false));
            let s = crate::settings::saves_dir().map(|d| crate::settings::PortSettings::load(&d)).unwrap_or_default();
            let full = crate::sdlwin::is_fullscreen();
            let (lay, ont) = layout_state(mem);
            MENU.with(|m| { let mut m = m.borrow_mut(); m.open_pause(s, full); fill_display(&mut m); m.layout = lay; m.on_title = ont; m.tab = 2; m.row = 2; });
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
            let s = crate::settings::saves_dir().map(|d| crate::settings::PortSettings::load(&d)).unwrap_or_default();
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
    if !crate::menudraw::ENHANCE.load(std::sync::atomic::Ordering::Relaxed) || CFG_SCREEN.with(|c| c.get()) { return; }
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
