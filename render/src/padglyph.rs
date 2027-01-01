//! Controller glyphs in the game's text (2026-11-30).
//! The text engine 0x44d100 names the key of action n for ">D n" / ">J n"; with a pad in use the playable build
//! lays out the font's button-icon character (0xAC) there instead (HOST_KEYNAME) and remembers which button that glyph
//! record stands for; when 0x44cfa0 draws that record (HOST_GLYPH) the port draws the pad type's icon in its box in the
//! overlay pass. The game's strings are never copied or rewritten (a string copy kept hint objects alive: the level 0x33
//! freeze, 2026-11-30). With the keyboard in use the key's name becomes a key cap the same way (2026-12-22). Icons: our
//! own pixel art in the size of the game's letters, in the real controllers' colours (tools/make_button_icons.py). Gates and
//! Feature::ButtonIcons off keep the original names. Draft by the local model; review fixes: statics, the quad.
use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};
use std::ffi::c_void;

use sim::mem::Mem;
use retro_gl11::render::GlRenderer;
use crate::menudraw::{GLYPH_STYLE, glyph_style};
use crate::sdlwin::{no_device_yet, pad_present};

/// the icon set of the pad in use: 0 Xbox, 1 PlayStation, 2 Switch, 3 GameCube, 4 Steam Controller, 5 Steam Deck, 6 generic
pub static PAD_SET: AtomicU8 = AtomicU8::new(6);

/// the icon set in use (ICONSET=<n>, test aid: that set, for stills of controllers that are not here)
/// A style chosen in Settings names its set, as in the menus; Auto and Keyboard = the connected pad's
pub fn pad_set() -> u8 {
    sim::env_var!("ICONSET").ok().and_then(|v| v.parse().ok()).unwrap_or_else(|| match GLYPH_STYLE.load(Relaxed) { 1 => 1, 2 => 0, 3 => 2, _ => PAD_SET.load(Relaxed) })
}

/// the menus' icons ("confirm", "back", "prev", "next") for the pads whose buttons are not coloured as the Xbox set's: Steam
/// Controller, Steam Deck and other pads; None = the menus' own set. 64x64 RGBA.
pub fn menu_icon(role: &str) -> Option<&'static [u8]> {
    let set = pad_set();
    if GLYPH_STYLE.load(Relaxed) != 0 || !(4..=6).contains(&set) { return None; }
    let b = match role { "confirm" => 3, "back" => 1, "prev" => 4, "next" => 6, _ => return None };
    Some(ICONS[set as usize][b])
}

/// the icon set of the first gamepad SDL lists (type, and Valve vendor / product for the Steam Deck and controllers)
pub fn detect_set() -> u8 {
    let mut count = 0;
    let list = unsafe { sdl3_sys::gamepad::SDL_GetGamepads(&mut count) };
    
    if list.is_null() || count == 0 {
        unsafe { sdl3_sys::stdinc::SDL_free(list as *mut c_void) };
        return 6;
    }
    
    let first_id = unsafe { *list };
    unsafe { sdl3_sys::stdinc::SDL_free(list as *mut c_void) };
    
    let vendor = unsafe { sdl3_sys::gamepad::SDL_GetGamepadVendorForID(first_id) };
    let product = unsafe { sdl3_sys::gamepad::SDL_GetGamepadProductForID(first_id) };
    let typ = unsafe { sdl3_sys::gamepad::SDL_GetGamepadTypeForID(first_id).0 };
    
    // Steam Input shows every pad it handles as a virtual pad with Valve's vendor id and product 0x11ff: its type says
    // what the pad is, and on a Steam Deck (Steam sets SteamDeck=1) it is the Deck's own controls (review 2026-11-30 C2)
    let deck = std::env::var("SteamDeck").as_deref() == Ok("1");
    match (vendor, product, typ) {
        (0x28de, 0x1205, _) => 5,
        (0x28de, 0x11ff, _) if deck => 5,
        (0x28de, 0x11ff, _) => match typ { 2 | 3 => 0, 4..=6 => 1, 7..=10 => 2, 11 => 3, 12 => 4, _ => 0 },
        (0x28de, 0x1100..=0x11fe, _) => 0,   // the Steam Controller of 2015: coloured letters, LB / RB, as on an Xbox pad
        (0x28de, _, _) => 4,
        (_, _, 2 | 3) => 0,
        (_, _, 4..=6) => 1,
        (_, _, 7..=10) => 2,
        (_, _, 11) => 3,
        (_, _, 12) => 4,
        _ => 6,
    }
}

fn active() -> bool { sim::features::on(sim::features::Feature::ButtonIcons) && pad_in_use() }
/// The prompts speak to a controller: one was used last, or one is connected and nothing was used yet. A style chosen in the settings decides by itself.
pub fn pad_in_use() -> bool { glyph_style() != 4 || (GLYPH_STYLE.load(Relaxed) == 0 && no_device_yet() && pad_present()) }

/// the icons laid out for key names: (glyph record address, button, glyph entry or 0, ms). The text restyle (menuhost::
/// title_render_text) hands 0x44cfa0 only the non-letter records, moved down the buffer: remap() carries the marks along
/// (with the record's glyph entry, checked at the draw). Marks live 250 ms (the text is laid out again every step).
static MARKS: Mutex<Vec<(u32, u8, u32, u32)>> = Mutex::new(Vec::new());
/// milliseconds since the first mark (the marks' age); with a counted clock that one, read without moving it on: a mark's age is part of what
/// the game lays out, and by the real clock two runs of the same inputs differed for a few steps
fn now_ms() -> u32 {
    if crate::sdlwin::vclock() { return crate::sdlwin::vclock_add(0).as_millis() as u32; }
    static T0: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new(); T0.get_or_init(std::time::Instant::now).elapsed().as_millis() as u32
}
/// icons of the text pass being drawn (QUEUE) and of the last finished one (SHOWN, drawn every frame until the next pass:
/// the game lays its text out once per step, the window shows many frames per step): (set, button, x0, y0, x1, y1) in
/// game units
static QUEUE: Mutex<Vec<(u8, u8, i16, i16, i16, i16)>> = Mutex::new(Vec::new());
static SHOWN: Mutex<Vec<(u8, u8, i16, i16, i16, i16)>> = Mutex::new(Vec::new());

/// renderhost::r_render_text, after the step's text pass: its icons become the ones shown
pub fn end_text() {
    let q = std::mem::take(&mut *QUEUE.lock().unwrap_or_else(|e| e.into_inner()));
    show(q, crate::menuhost::page_over_text());
}
/// text hidden under one of our pages has no icons either (going back from the Keyboard screen its icons stood on our page)
fn show(q: Vec<(u8, u8, i16, i16, i16, i16)>, hidden: bool) {
    *SHOWN.lock().unwrap_or_else(|e| e.into_inner()) = if hidden { Vec::new() } else { q };
}

/// HOST_KEYNAME: the key-name buffer `buf` of the code at text pointer `p` (site 0: >J n, p at n; 1, 2: >D n, p after n)
pub fn key_name(mem: &mut Mem, site: i32, buf: u32, p: u32, x: i32) {
    // the Keyboard screen lists the keys, whatever is in use
    if !active() || site != 0 && crate::pauseguide::keyboard_screen(mem) {
        key_cap(mem, buf, site, x);
        return;
    }
    
    let n = if site == 0 {
        mem.u8(p)
    } else {
        mem.u8(p.wrapping_sub(1))
    };
    
    if n >= 8 {
        return;
    }
    let n = n as u32;
    
    let g = mem.u32(0x52fd00);
    let cfg = if g != 0 {
        (mem.u8(g + 0x10051) & 3) as u32
    } else {
        0
    };
    
    let bit = |row: u32, k: u32| mem.u16(0x4ae1f0 + row * 16 + k * 2);
    let want = bit(0, n);
    let b = (0..8).find(|&k| bit(cfg, k) == want).unwrap_or(n);
    
    mem.set_u8(buf, 0xAC);
    mem.set_u8(buf + 1, 0);
    mark(mem.u32(0x4b2170), b as u8);
    if sim::env_var!("GLYPHDBG").is_ok() { eprintln!("GLYPHDBG key site {site} n {n} button {b} x {x}"); }
}

/// remembers that the glyph record `addr` about to be laid out stands for icon `b` (a pad button, or KEY0 + a key cap)
fn mark(addr: u32, b: u8) {
    let g = now_ms();
    let mut marks = MARKS.lock().unwrap_or_else(|e| e.into_inner());
    marks.retain(|m| g.wrapping_sub(m.3) < 250 && m.0 != addr);
    if marks.len() >= 512 { marks.clear(); }
    marks.push((addr, b, 0, g));
}

/// the keyboard in use: the key's name in the buffer (the game's key table, "A", "KEY_SPACE") becomes the
/// icon character; a name without a cap stays
fn key_cap(mem: &mut Mem, buf: u32, site: i32, x: i32) {
    if !sim::features::on(sim::features::Feature::ButtonIcons) { return; }
    let name: String = (0..20).map(|i| mem.u8(buf + i)).take_while(|&c| c != 0).map(|c| c.to_ascii_lowercase() as char).collect();
    let Some(k) = KEYS.iter().position(|(n, _)| *n == name.strip_prefix("key_").unwrap_or(&name)) else { return };
    let w = KEYS[k].1.len() / 64;
    let addr = mem.u32(0x4b2170);
    mem.set_u8(buf, 0xAC);
    mem.set_u8(buf + 1, 0);
    mark(addr, KEY0 + k as u8);
    if w > 18 {
        // the room a wide cap needs beside the icon character's own: the letter whose advance fits best, never drawn
        // (a blank has no advance inside a name)
        let need = (w - 16) as f32 * 0.9;
        let adv = |c: u8| mem.u8(0x4ae3a8 + 0x100 + c as u32) as f32;
        let c = (b'A'..=b'Z').min_by_key(|&c| ((adv(c) - need).abs() * 10.0) as u32 + if adv(c) < need { 5 } else { 0 }).unwrap_or(b'A');
        mem.set_u8(buf + 1, c);
        mem.set_u8(buf + 2, 0);
        mark(addr + 8, ROOM);
    }
    if sim::env_var!("GLYPHDBG").is_ok() { eprintln!("GLYPHDBG key site {site} name {name} cap {k} width {w} x {x}"); }
}

/// whether the glyph record at `rec` is a key icon this module replaces (glyph() would return 1 for it), without queueing anything:
/// the overlay's glyph drawing (menuhost level / pause text) skips these, or the old key icon was drawn under the controller
/// icon (review 2026-12-21 finding 5)
pub fn marked(mem: &Mem, rec: u32) -> bool {
    if !sim::features::on(sim::features::Feature::ButtonIcons) { return false; }
    let g = now_ms();
    let ent = mem.u32(rec);
    let marks = MARKS.lock().unwrap_or_else(|e| e.into_inner());
    marks.iter().rev().any(|m| m.0 == rec && (m.2 == 0 || m.2 == ent) && g.wrapping_sub(m.3) < 250)
}

/// HOST_GLYPH: a glyph record `rec` about to draw as sprite `prim`; 1 = an icon of ours (queued), skip the game's draw
pub fn glyph(mem: &mut Mem, rec: u32, prim: u32) -> i32 {
    if !sim::features::on(sim::features::Feature::ButtonIcons) {
        return 0;
    }
    
    let x = mem.u16(rec + 4) as i16;   // (diagnostics only)
    if sim::env_var!("GLYPHDBG").as_deref() == Ok("2") { let e = mem.u32(rec); let w = mem.u16(e.wrapping_add(0xc)); let m = MARKS.lock().unwrap_or_else(|e| e.into_inner()); if crate::menuhost::IN_LEVEL.load(Relaxed) { thread_local! { static K: std::cell::Cell<u32> = const { std::cell::Cell::new(0) }; } if K.with(|k| { k.set(k.get() + 1); k.get() < 80 }) { eprintln!("GLYPHDBG call rec {rec:#x} x {x} w {w} now {} marks {:?}", now_ms(), m.iter().take(6).collect::<Vec<_>>()); } } }
    let g = now_ms();
    let ent = mem.u32(rec);
    let b = {
        let marks = MARKS.lock().unwrap_or_else(|e| e.into_inner());
        match marks.iter().rev().find(|m| m.0 == rec && (m.2 == 0 || m.2 == ent) && g.wrapping_sub(m.3) < 250) { Some(m) => m.1, None => return 0 }
    };

    if sim::env_var!("GLYPHDBG").is_ok() { eprintln!("GLYPHDBG draw rec {rec:#x} x {x} button {b}"); }
    if b == ROOM { return 1; }
    let x0 = mem.u16(prim) as i16;
    let y0 = mem.u16(prim + 2) as i16;
    let w = mem.u8(prim + 4) as i16 + 1;
    let h = mem.u8(prim + 5) as i16 + 1;
    
    let mut queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    if queue.len() < 256 {
        queue.push((pad_set(), b, x0, y0, x0 + w, y0 + h));
    }
    
    1
}

/// the overlay pass: the shown icons, a square of 9 units (1.5x the capitals' height, menudraw GAME_TEXT) centred on the
/// capitals of the glyph's line (row y + 2.2 + 2.9 units) and on the icon character's advance (19 units)
pub fn draw(r: &mut GlRenderer) {
    let shown = SHOWN.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if shown.is_empty() { return; }
    let (w, h) = r.surface_size();
    let (w, h) = (w as f32, h as f32);
    let (sx, sy) = (h / 384.0, h / 240.0);
    for (set, button, x0, y0, _x1, _y1) in shown {
        if button >= KEY0 {
            // a key cap: its left edge where a pad icon's is, as wide as its name needs
            let Some((_, px)) = KEYS.get((button - KEY0) as usize) else { continue };
            let w16 = px.len() as f32 / 64.0 / 16.0;
            let (x, cy) = (w / 2.0 + (x0 as f32 + 9.5) * sx - 4.5 * sy, h / 2.0 + (y0 as f32 + 5.1) * sy);
            crate::menudraw::draw_icon(r, px, 16, x + 4.5 * sy * w16, cy, 9.0 * sy);
            continue;
        }
        let Some(row) = ICONS.get(set as usize) else { continue };
        let Some(px) = row.get(button as usize) else { continue };
        let (cx, cy) = (w / 2.0 + (x0 as f32 + 9.5) * sx, h / 2.0 + (y0 as f32 + 5.1) * sy);
        crate::menudraw::draw_icon(r, px, 64, cx, cy, 9.0 * sy);
    }
}

/// the first icon number of the key caps
const KEY0: u8 = 8;
/// the mark of a letter that only keeps room for a wide key cap
const ROOM: u8 = 255;
macro_rules! keys { ($($n:literal),* $(,)?) => { [$(($n, include_bytes!(concat!("../assets/keyglyphs/", $n, ".rgba")) as &[u8])),*] } }
/// the key caps by the names of the game's key table (without KEY_), 16 pixels high
static KEYS: [(&str, &[u8]); 103] = keys![
    "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "a", "apostrophe",
    "b", "backslash", "backspace", "c", "capslock", "comma", "d", "delete", "downarrow", "e", "end", "enter",
    "equal", "esc", "f", "f1", "f10", "f11", "f12", "f2", "f3", "f4", "f5", "f6",
    "f7", "f8", "f9", "g", "h", "home", "i", "insert", "j", "k", "keyboardmouse", "l",
    "leftalt", "leftarrow", "leftbracket", "leftctrl", "leftshift", "leftwindow", "m", "minus", "n", "numlock", "o", "p",
    "pad0", "pad1", "pad2", "pad3", "pad4", "pad5", "pad6", "pad7", "pad8", "pad9", "padenter", "padminus",
    "padperiod", "padplus", "padslash", "padstar", "pagedown", "pageup", "period", "q", "r", "rightalt", "rightarrow", "rightbracket",
    "rightctrl", "rightshift", "rightwindow", "s", "scrolllock", "semicolon", "slash", "space", "sysrq", "t", "tab", "tick",
    "u", "uparrow", "v", "w", "x", "y", "z",
];

static ICONS: [[&[u8]; 8]; 7] = [
    [
        include_bytes!("../assets/padglyphs/xbox_0.rgba"),
        include_bytes!("../assets/padglyphs/xbox_1.rgba"),
        include_bytes!("../assets/padglyphs/xbox_2.rgba"),
        include_bytes!("../assets/padglyphs/xbox_3.rgba"),
        include_bytes!("../assets/padglyphs/xbox_4.rgba"),
        include_bytes!("../assets/padglyphs/xbox_5.rgba"),
        include_bytes!("../assets/padglyphs/xbox_6.rgba"),
        include_bytes!("../assets/padglyphs/xbox_7.rgba"),
    ],
    [
        include_bytes!("../assets/padglyphs/ps_0.rgba"),
        include_bytes!("../assets/padglyphs/ps_1.rgba"),
        include_bytes!("../assets/padglyphs/ps_2.rgba"),
        include_bytes!("../assets/padglyphs/ps_3.rgba"),
        include_bytes!("../assets/padglyphs/ps_4.rgba"),
        include_bytes!("../assets/padglyphs/ps_5.rgba"),
        include_bytes!("../assets/padglyphs/ps_6.rgba"),
        include_bytes!("../assets/padglyphs/ps_7.rgba"),
    ],
    [
        include_bytes!("../assets/padglyphs/switch_0.rgba"),
        include_bytes!("../assets/padglyphs/switch_1.rgba"),
        include_bytes!("../assets/padglyphs/switch_2.rgba"),
        include_bytes!("../assets/padglyphs/switch_3.rgba"),
        include_bytes!("../assets/padglyphs/switch_4.rgba"),
        include_bytes!("../assets/padglyphs/switch_5.rgba"),
        include_bytes!("../assets/padglyphs/switch_6.rgba"),
        include_bytes!("../assets/padglyphs/switch_7.rgba"),
    ],
    [
        include_bytes!("../assets/padglyphs/gamecube_0.rgba"),
        include_bytes!("../assets/padglyphs/gamecube_1.rgba"),
        include_bytes!("../assets/padglyphs/gamecube_2.rgba"),
        include_bytes!("../assets/padglyphs/gamecube_3.rgba"),
        include_bytes!("../assets/padglyphs/gamecube_4.rgba"),
        include_bytes!("../assets/padglyphs/gamecube_5.rgba"),
        include_bytes!("../assets/padglyphs/gamecube_6.rgba"),
        include_bytes!("../assets/padglyphs/gamecube_7.rgba"),
    ],
    [
        include_bytes!("../assets/padglyphs/steam_0.rgba"),
        include_bytes!("../assets/padglyphs/steam_1.rgba"),
        include_bytes!("../assets/padglyphs/steam_2.rgba"),
        include_bytes!("../assets/padglyphs/steam_3.rgba"),
        include_bytes!("../assets/padglyphs/steam_4.rgba"),
        include_bytes!("../assets/padglyphs/steam_5.rgba"),
        include_bytes!("../assets/padglyphs/steam_6.rgba"),
        include_bytes!("../assets/padglyphs/steam_7.rgba"),
    ],
    [
        include_bytes!("../assets/padglyphs/deck_0.rgba"),
        include_bytes!("../assets/padglyphs/deck_1.rgba"),
        include_bytes!("../assets/padglyphs/deck_2.rgba"),
        include_bytes!("../assets/padglyphs/deck_3.rgba"),
        include_bytes!("../assets/padglyphs/deck_4.rgba"),
        include_bytes!("../assets/padglyphs/deck_5.rgba"),
        include_bytes!("../assets/padglyphs/deck_6.rgba"),
        include_bytes!("../assets/padglyphs/deck_7.rgba"),
    ],
    [
        include_bytes!("../assets/padglyphs/generic_0.rgba"),
        include_bytes!("../assets/padglyphs/generic_1.rgba"),
        include_bytes!("../assets/padglyphs/generic_2.rgba"),
        include_bytes!("../assets/padglyphs/generic_3.rgba"),
        include_bytes!("../assets/padglyphs/generic_4.rgba"),
        include_bytes!("../assets/padglyphs/generic_5.rgba"),
        include_bytes!("../assets/padglyphs/generic_6.rgba"),
        include_bytes!("../assets/padglyphs/generic_7.rgba"),
    ],
];

/// menuhost::title_render_text, before it moves the kept (non-letter) records `src` to buf + 8 * j: the marks follow them
pub fn remap(mem: &Mem, src: &[u32], buf: u32) {
    let g = now_ms();
    let mut marks = MARKS.lock().unwrap_or_else(|e| e.into_inner());
    let mut add = Vec::new();
    for (j, &s) in src.iter().enumerate() {
        if let Some(m) = marks.iter().rev().find(|m| m.0 == s && m.2 == 0 && g.wrapping_sub(m.3) < 250) { add.push((buf + 8 * j as u32, m.1, mem.u32(s), g)); }
    }
    let moved: Vec<u32> = add.iter().map(|a| a.0).collect();
    marks.retain(|m| !moved.contains(&m.0) || m.2 == 0 && !src.contains(&m.0));
    marks.extend(add);
}

#[cfg(test)]
mod gate_tests {
    use super::*;
    /// the feature switches and the marks are shared by all threads: one test at a time
    use crate::menumode::ONE_TEST as ONE;
    /// a gate run with a pad style in use (Coordinator 2026-12-18): button_icons is forced off, so the key-name buffer in game
    /// memory keeps the game's own name; the control without the gate shows the hook does write (the test is not vacuous)
    #[test]
    fn gate_leaves_key_names_in_game_memory_with_a_pad_style() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let s = crate::settings::PortSettings::parse("cfg_version=2\npreset=custom\nbutton_icons=1\nglyphs=xbox\n");
        let (g, on, _) = crate::settings::gate_settings(s, &[]);
        assert!(on.contains(&"button_icons"), "the gate did not force button_icons off: {on:?}");
        let run = |st: &crate::settings::PortSettings| -> (u8, u8) {
            for (f, v) in st.features() { sim::features::set(f, v); }
            crate::menudraw::set_glyph_style(crate::settings::Glyphs::Xbox);   // a pad style in use, as chosen in Settings
            assert_eq!(glyph_style(), 2);
            assert_eq!(pad_set(), 0, "the chosen style's pictures, not the connected pad's");
            let mut mem = Mem::default();
            mem.add(0x9c_a000, vec![0u8; 0x1000]);
            let (buf, p) = (0x9c_a740u32, 0x9c_a800u32);
            for (i, c) in b"BUTTON 3\0".iter().enumerate() { mem.set_u8(buf + i as u32, *c); }
            mem.set_u8(p, 3);   // ">J 3": action 3
            key_name(&mut mem, 0, buf, p, 0);
            (mem.u8(buf), mem.u8(buf + 1))
        };
        assert_eq!(run(&s), (0xAC, 0), "control: without the gate the hook writes the icon character");
        assert_eq!(run(&g), (b'B', b'U'), "gate: the game's own key name stays in game memory");
        GLYPH_STYLE.store(0, Relaxed);
        sim::features::set(sim::features::Feature::ButtonIcons, false);
    }

    /// a pad in use: a key's name (">D n") becomes the pad's button, but on the Keyboard screen the key's own cap
    #[test]
    fn the_keyboard_screen_shows_keys_with_a_pad_in_use() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        sim::features::set(sim::features::Feature::ButtonIcons, true);
        crate::menudraw::set_glyph_style(crate::settings::Glyphs::Xbox);
        let run = |open: i32, screen: u8| {
            let mut mem = Mem::default();
            for a in [0x4a_e000, 0x4b_2000, 0x4b_3000, 0x9c_a000] { mem.add(a, vec![0u8; 0x1000]); }
            let (buf, p, rec) = (0x9c_a740u32, 0x9c_a800u32, 0x9c_a900u32);
            mem.set_u32(0x4b_2170, rec); mem.set_i32(crate::pausefeed::SUBSCREEN, open); mem.set_u8(crate::pauseguide::SCREEN_VAR, screen);
            for (i, c) in b"KEY_A\0".iter().enumerate() { mem.set_u8(buf + i as u32, *c); }
            mem.set_u8(p - 1, 3);
            key_name(&mut mem, 1, buf, p, 0);
            MARKS.lock().unwrap().drain(..).filter(|m| m.0 == rec).map(|m| m.1).collect::<Vec<_>>()
        };
        let a = KEY0 + KEYS.iter().position(|k| k.0 == "a").unwrap() as u8;
        let got = [run(1, crate::pauseguide::KEYBOARD), run(1, crate::pauseguide::JOYSTICK), run(0, crate::pauseguide::KEYBOARD), run(0, 0)];
        GLYPH_STYLE.store(0, Relaxed);
        sim::features::set(sim::features::Feature::ButtonIcons, false);
        assert_eq!(got[0], [a]);
        for g in &got[1..] { assert!(g.len() == 1 && g[0] < KEY0, "{got:?}"); }
    }

    /// the key's name becomes the icon character and its cap; a wide cap gets a hidden letter of the missing width; a name
    /// without a cap stays, and so does every name with button icons off (Original)
    #[test]
    fn key_names_become_key_caps() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let run = |name: &str, on: bool| {
            sim::features::set(sim::features::Feature::ButtonIcons, on);
            let mut mem = Mem::default();
            mem.add(0x4b_2000, vec![0u8; 0x1000]);
            mem.add(0x4a_e000, vec![0u8; 0x1000]);
            mem.add(0x9c_a000, vec![0u8; 0x1000]);
            let (buf, rec) = (0x9c_a740u32, 0x9c_a900u32);
            mem.set_u32(0x4b_2170, rec);
            for c in b'A'..=b'Z' { mem.set_u8(0x4a_e3a8 + 0x100 + c as u32, c - b'A' + 5); }   // advances 5 to 30
            for (i, c) in name.bytes().chain([0]).enumerate() { mem.set_u8(buf + i as u32, c); }
            key_cap(&mut mem, buf, 1, 0);
            let text: Vec<u8> = (0..20).map(|i| mem.u8(buf + i)).take_while(|&c| c != 0).collect();
            let marks: Vec<(u32, u8)> = MARKS.lock().unwrap().drain(..).filter(|m| m.0 == rec || m.0 == rec + 8).map(|m| (m.0 - rec, m.1)).collect();
            sim::features::set(sim::features::Feature::ButtonIcons, false);
            (text, marks)
        };
        let cap = |n: &str| KEY0 + KEYS.iter().position(|k| k.0 == n).unwrap() as u8;
        assert_eq!(run("A", true), (vec![0xAC], vec![(0, cap("a"))]));
        assert_eq!(run("KEY_F1", true), (vec![0xAC, b'A'], vec![(0, cap("f1")), (8, ROOM)]), "19 pixels: 2.7 units more");
        // 37 pixels: 21 * 0.9 = 18.9 units more than a square cap: the letter with an advance of 19
        assert_eq!(run("KEY_SPACE", true), (vec![0xAC, b'O'], vec![(0, cap("space")), (8, ROOM)]));
        assert_eq!(run("KEY_NOSUCH", true), (b"KEY_NOSUCH".to_vec(), vec![]));
        assert_eq!(run("KEY_SPACE", false), (b"KEY_SPACE".to_vec(), vec![]), "button icons off: the game's own text");
    }

    #[test]
    fn hidden_text_shows_no_icons() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let n = |hidden| { show(vec![(0, 3, 0, 0, 16, 16)], hidden); SHOWN.lock().unwrap().len() };
        assert_eq!((n(false), n(true)), (1, 0));
    }

    /// every icon is there in its size, no two keys share an icon number with a pad button or the room mark
    #[test]
    fn icon_sizes() {
        for row in ICONS { for i in row { assert_eq!(i.len(), 64 * 64 * 4); } }
        for (n, i) in KEYS { assert!(i.len() % 64 == 0 && (16..=37).contains(&(i.len() / 64)), "{n}: {} bytes", i.len()); }
        assert!(KEY0 as usize + KEYS.len() < ROOM as usize);
    }
}
