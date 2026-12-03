//! Controller glyphs in the game's text (user 2026-11-30: "i asked for glyphs", "glyphs for every controller sdl can
//! identify"). The text engine 0x44d100 names the key of action n for ">D n" / ">J n"; with a pad in use the playable build
//! lays out the font's button-icon character (0xAC) there instead (HOST_KEYNAME) and remembers which button that glyph
//! record stands for; when 0x44cfa0 draws that record (HOST_GLYPH) the port draws the pad type's icon in its box in the
//! overlay pass. The game's strings are never copied or rewritten (a string copy kept hint objects alive: the level 0x33
//! freeze, 2026-11-30). Icons: Kenney Input Prompts (CC0, assets/padglyphs/License-kenney.txt). Keyboard play, gates and
//! Feature::ButtonIcons off keeps the original names. Draft by the local model; review fixes: statics, the quad, the texture cache.
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};
use std::cell::RefCell;
use std::ffi::c_void;

use sim::mem::Mem;
use retro_gl11::render::{GlRenderer, OverlayVertex};
use crate::menudraw::{GLYPH_STYLE, glyph_style};
use crate::sdlwin::{last_device, pad_present};

/// the icon set of the pad in use: 0 Xbox, 1 PlayStation, 2 Switch, 3 GameCube, 4 Steam Controller, 5 Steam Deck, 6 generic
pub static PAD_SET: AtomicU8 = AtomicU8::new(6);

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
        (0x28de, _, _) => 4,
        (_, _, 2 | 3) => 0,
        (_, _, 4..=6) => 1,
        (_, _, 7..=10) => 2,
        (_, _, 11) => 3,
        (_, _, 12) => 4,
        _ => 6,
    }
}

fn active() -> bool {
    sim::features::on(sim::features::Feature::ButtonIcons)
        && (glyph_style() != 4 
            || (GLYPH_STYLE.load(Relaxed) == 0 
                && last_device() == 0 
                && pad_present()))
}

/// the icons laid out for key names: (glyph record address, button, glyph entry or 0, ms). The text restyle (menuhost::
/// title_render_text) hands 0x44cfa0 only the non-letter records, moved down the buffer: remap() carries the marks along
/// (with the record's glyph entry, checked at the draw). Marks live 250 ms (the text is laid out again every step).
static MARKS: Mutex<Vec<(u32, u8, u32, u32)>> = Mutex::new(Vec::new());
/// milliseconds since the first mark (the marks' age)
fn now_ms() -> u32 { static T0: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new(); T0.get_or_init(std::time::Instant::now).elapsed().as_millis() as u32 }
/// icons of the text pass being drawn (QUEUE) and of the last finished one (SHOWN, drawn every frame until the next pass:
/// the game lays its text out once per step, the window shows many frames per step): (set, button, x0, y0, x1, y1) in
/// game units
static QUEUE: Mutex<Vec<(u8, u8, i16, i16, i16, i16)>> = Mutex::new(Vec::new());
static SHOWN: Mutex<Vec<(u8, u8, i16, i16, i16, i16)>> = Mutex::new(Vec::new());

/// renderhost::r_render_text, after the step's text pass: its icons become the ones shown
pub fn end_text() {
    let q = std::mem::take(&mut *QUEUE.lock().unwrap_or_else(|e| e.into_inner()));
    *SHOWN.lock().unwrap_or_else(|e| e.into_inner()) = q;
}

/// HOST_KEYNAME: the key-name buffer `buf` of the code at text pointer `p` (site 0: >J n, p at n; 1, 2: >D n, p after n)
pub fn key_name(mem: &mut Mem, site: i32, buf: u32, p: u32, x: i32) {
    if !active() {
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
    
    let addr = mem.u32(0x4b2170);
    let g = now_ms();
    let mut marks = MARKS.lock().unwrap_or_else(|e| e.into_inner());
    marks.retain(|m| g.wrapping_sub(m.3) < 250 && m.0 != addr);
    if marks.len() >= 512 { marks.clear(); }
    marks.push((addr, b as u8, 0, g));
    if sim::env_var!("GLYPHDBG").is_ok() { eprintln!("GLYPHDBG key site {site} n {n} button {b} rec {addr:#x} x {x}"); }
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
    let x0 = mem.u16(prim) as i16;
    let y0 = mem.u16(prim + 2) as i16;
    let w = mem.u8(prim + 4) as i16 + 1;
    let h = mem.u8(prim + 5) as i16 + 1;
    
    let mut queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    if queue.len() < 256 {
        queue.push((PAD_SET.load(Relaxed), b, x0, y0, x0 + w, y0 + h));
    }
    
    1
}

thread_local! {
    static TEXTURES: RefCell<HashMap<(u8, u8), retro_wgpu::TextureId>> = RefCell::new(HashMap::new());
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
        let Some(row) = ICONS.get(set as usize) else { continue };
        let Some(px) = row.get(button as usize) else { continue };
        let tex = TEXTURES.with(|t| {
            let mut t = t.borrow_mut();
            if let Some(id) = t.get(&(set, button)) { return Some(*id); }
            let id = r.overlay_texture(64, 64, px).ok()?;
            t.insert((set, button), id);
            Some(id)
        });
        let Some(tex) = tex else { continue };
        let (cx, cy) = (w / 2.0 + (x0 as f32 + 9.5) * sx, h / 2.0 + (y0 as f32 + 5.1) * sy);
        let s = 9.0 * sy;
        let (l, t, rr, b) = (cx - s / 2.0, cy - s / 2.0, cx + s / 2.0, cy + s / 2.0);
        let v = |x, y, u, w| OverlayVertex { pos: [x, y], color: [1.0; 4], uv: [u, w] };
        let q = [v(l, t, 0.0, 0.0), v(rr, t, 1.0, 0.0), v(l, b, 0.0, 1.0), v(rr, t, 1.0, 0.0), v(rr, b, 1.0, 1.0), v(l, b, 0.0, 1.0)];
        r.overlay(Some(tex), &q);
    }
}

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
