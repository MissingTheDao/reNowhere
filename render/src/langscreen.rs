//! The language screen of the Europe edition, drawn by the port (2026-12-22). The game's own start without a level number
//! goes to its language level, whose file is on no PC disc; the port shows this screen in its place: after the startup logos,
//! before the title's loading picture, so everything the game loads from then on is in the chosen language.
//! The words use the installed game's own letters (read from its title pack); the turning tunnel is the port's own drawing.
use crate::renderhost::RenderHost;
use retro_gl11::render::{GlRenderer, OverlayVertex};
use sim::mem::Mem;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Mutex;

/// the six languages in the game's own order (config.pc byte 8), in the order of the list: left column down, then the right one
pub const NAMES: [&str; 6] = ["English", "Français", "Deutsch", "Español", "Italiano", "Nederlands"];
/// a word's centre x and top y in the game's 512x240 text units around the screen's centre
fn place(l: u8) -> (f32, f32) { (if l < 3 { -60.0 } else { 60.0 }, -25.0 + 18.0 * (l % 3) as f32) }
/// the selected word is yellow for 11 of 20 game steps (1/30 s), then white
fn yellow(t: f32) -> bool { (t * 30.0) as u32 % 20 < 11 }
/// the tunnel's turn, clockwise, in radians per second (1.6 degrees per game step)
const TURN: f32 = 1.6 * 30.0 * std::f32::consts::PI / 180.0;

/// the game in the folder is the Europe edition: its start without a level number is the language screen
pub static EUROPE: AtomicBool = AtomicBool::new(false);
/// `bin` = the game's bin folder (read once at start)
pub fn detect(bin: &std::path::Path) {
    EUROPE.store(std::fs::read(bin.join("bugs.exe")).ok().and_then(|d| sim::edition::identify(&d)) == Some(sim::edition::Edition::Eu10), Relaxed);
}
pub fn europe() -> bool { EUROPE.load(Relaxed) }

/// a level number on the command line (/Bnn), as the game's own parser takes it
pub fn has_level(cmdline: &str) -> bool { cmdline.split(' ').any(|w| w.len() >= 2 && w.as_bytes()[..2].eq_ignore_ascii_case(b"/b")) }
/// the Europe edition's start without a level: the title's level number is added (the language level's file does not exist), and
/// the screen comes first when `due`. Returns the command line and whether to show the screen; other starts are unchanged
pub fn plain_start(cmdline: &str, europe: bool, due: bool) -> (String, bool) {
    if !europe || has_level(cmdline) { return (cmdline.to_string(), false); }
    (format!("{} /B00", cmdline.trim_end()), due)
}

/// the PS1 disc's own screen takes this start (its file is there): on the Europe edition only a start without a level, and only
/// in builds that can serve the file; elsewhere the level is taken off as before
pub fn ps1_screen(cmdline: &str, europe: bool, due: bool) -> bool {
    due && (!europe || (crate::settings::PS1_EXTRAS && !has_level(cmdline)))
}
/// nobody is there to choose: a scripted run (SECS) or one with recorded input, unless LANGKEYS drives the screen itself
fn unattended(secs: bool, padplay: bool, langkeys: bool) -> bool { (secs || padplay) && !langkeys }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move { Up, Down, Left, Right }
/// the language after a move: up / down walk the one list, left / right change the column; no wrap, and languages that are not
/// installed are passed over (a column move with none in the same row takes the nearest in that column)
pub fn step(sel: u8, m: Move, offered: &[u8]) -> u8 {
    let near = |right: bool| offered.iter().copied().filter(|&l| (l >= 3) == right).min_by_key(|&l| ((l % 3).abs_diff(sel % 3), l));
    match m {
        Move::Up => offered.iter().copied().filter(|&l| l < sel).max(),
        Move::Down => offered.iter().copied().filter(|&l| l > sel).min(),
        Move::Left => if sel >= 3 { near(false) } else { None },
        Move::Right => if sel < 3 { near(true) } else { None },
    }.unwrap_or(sel)
}
/// the language preselected: the saved one, or the first installed one
pub fn preselect(saved: u8, offered: &[u8]) -> Option<u8> { if offered.contains(&saved) { Some(saved) } else { offered.first().copied() } }

/// the installed languages: speeches/speechNN.xa and every loading picture set (bze/<name>_0.bze) in that language, as the
/// launcher counts them. `files` = the names in speeches and bze
pub fn installed(speeches: &[String], packs: &[String]) -> Vec<u8> {
    let lower = |v: &[String]| v.iter().map(|s| s.to_lowercase()).collect::<std::collections::HashSet<_>>();
    let (sp, pk) = (lower(speeches), lower(packs));
    let sets: Vec<&str> = pk.iter().filter_map(|n| n.strip_suffix("_0.bze")).collect();
    (0..6u8).filter(|l| !sets.is_empty() && sp.contains(&format!("speech{l:02}.xa")) && sets.iter().all(|b| pk.contains(&format!("{b}_{l}.bze")))).collect()
}
fn names(dir: &std::path::Path) -> Vec<String> {
    std::fs::read_dir(dir).map(|d| d.flatten().filter(|e| e.metadata().is_ok_and(|m| m.len() > 0)).map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default()
}
fn child(dir: &std::path::Path, name: &str) -> Option<std::path::PathBuf> {
    std::fs::read_dir(dir).ok()?.flatten().find(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case(name)).map(|e| e.path())
}

/// the game's letters: its 256-entry glyph table (0 = none) and advances, and the 16x16 pictures by glyph number
pub struct Font { glyph: Vec<u8>, advance: Vec<u8>, px: std::collections::HashMap<u8, Vec<u8>> }
/// glyph number g (1..) is the pack's texture FIRST_GLYPH + g
const FIRST_GLYPH: u32 = 31;
impl Font {
    /// from the title pack; None when a letter of the six names is missing there
    pub fn read(pack: &[u8], glyph: &[u8], advance: &[u8]) -> Option<Font> {
        use formats::{bze, loadscript, tim};
        let p = bze::read_pack(pack)?;
        let chunk = |kind: u32| p.chunks.iter().find(|c| c.kind == kind).and_then(|c| bze::chunk_bytes(pack, c)).and_then(|b| bze::lz_decode(b).ok()).map(|d| d.0);
        let (script, data) = (chunk(1)?, chunk(3)?);
        let (items, _) = loadscript::parse(&script).ok()?;
        let want: std::collections::HashSet<u8> = NAMES.iter().flat_map(|n| n.chars()).map(|c| glyph[c as usize & 255]).collect();
        let mut px = std::collections::HashMap::new();
        for it in &items {
            let loadscript::Item::Section { code: 0x29, entries } = it else { continue };
            for (op, a) in entries {
                if *op != 0x2a || a.len() != 8 { continue; }
                let u = |i: usize| u32::from_le_bytes(a[i..i + 4].try_into().unwrap());
                let Some(g) = u(4).checked_sub(FIRST_GLYPH).and_then(|g| u8::try_from(g).ok()).filter(|g| *g != 0 && want.contains(g)) else { continue };
                let (w, h, rgba) = tim::to_rgba(&tim::parse(&data, u(0) as usize).ok()?, 0);
                if (w, h) == (16, 16) { px.insert(g, rgba); }
            }
        }
        (!want.contains(&0) && want.iter().all(|g| px.contains_key(g))).then(|| Font { glyph: glyph.to_vec(), advance: advance.to_vec(), px })
    }
    /// a word's letters around its centre `cx`: (glyph number, left edge)
    fn word(&self, word: &str, cx: f32) -> Vec<(u8, f32)> {
        let adv = |c: char| self.advance[c as usize & 255] as f32;
        let mut x = cx - (word.chars().map(adv).sum::<f32>() / 2.0).trunc();
        word.chars().map(|c| { let r = (self.glyph[c as usize & 255], x); x += adv(c); r }).collect()
    }
    fn width(&self, word: &str) -> f32 { word.chars().map(|c| self.advance[c as usize & 255] as f32).sum() }
}

/// what the drawer (the thread that owns the renderer) shows; None = no language screen
struct Scene { start: std::time::Instant, moved: std::time::Instant, sel: u8, letters: Vec<(u8, u32, f32, f32)> }
static SCENE: Mutex<Option<Scene>> = Mutex::new(None);
/// the letters' texture names in menudraw's glyph store, outside the game's own names
const TEX: u32 = 0x7e00_0000;

/// is the language under the pointer? `at` = the pointer in the window (0..1 across and down), `aspect` = its width / height
fn hit(font: &Font, offered: &[u8], at: (f32, f32), aspect: f32) -> Option<u8> {
    let (x, y) = ((at.0 - 0.5) * aspect * 384.0, (at.1 - 0.5) * 240.0);
    offered.iter().copied().find(|&l| { let (cx, ty) = place(l); (x - cx).abs() <= font.width(NAMES[l as usize]) / 2.0 + 4.0 && y >= ty - 4.0 && y < ty + 14.0 })
}

/// the screen is to be shown before the first level of this start (set by the program's start-up)
pub static DUE: AtomicBool = AtomicBool::new(false);

/// at the entry of the game's level loader: the first load after the startup logos waits for the choice
pub fn at_level_entry(h: &mut RenderHost, mem: &mut Mem) {
    if !DUE.load(Relaxed) || sim::gen::CALLS.with(|c| c.borrow().contains(&0x430f30)) { return; }   // 0x430f30: a startup logo
    DUE.store(false, Relaxed);
    if !crate::sdlwin::active() || crate::sdlwin::replaying() { return; }
    if unattended(crate::sdlwin::scripted(), sim::env_var!("PADPLAY").is_ok(), sim::env_var!("LANGKEYS").is_ok()) { return; }
    let root = h.io.game_root();
    let dir = |n: &str| child(&root, n);
    let offered = installed(&dir("speeches").map(|d| names(&d)).unwrap_or_default(), &dir("bze").map(|d| names(&d)).unwrap_or_default());
    let saved = mem.u8(0x9ca828);
    let Some(sel) = preselect(saved, &offered).filter(|_| offered.len() > 1) else { eprintln!("[language] {} language(s) installed: no choice", offered.len()); return };
    let table = |a: u32| (0..256).map(|i| mem.u8(a + i)).collect::<Vec<u8>>();
    let font = dir("bze").and_then(|d| child(&d, "title.bze")).and_then(|p| std::fs::read(p).ok()).and_then(|b| Font::read(&b, &table(0x4ae3a8), &table(0x4ae4a8)));
    let Some(font) = font else { eprintln!("[language] the game's letters could not be read: no choice"); return };
    let t0 = std::time::Instant::now();
    let choice = run(h, &font, &offered, sel);
    *SCENE.lock().unwrap() = None;
    crate::sdlwin::hold_add(t0.elapsed());   // the game's clock never sees the wait
    let Some(l) = choice else { eprintln!("[language] closed without a choice"); return };
    eprintln!("[language] {} chosen (was {saved})", NAMES[l as usize]);
    // where the game keeps it: the setting, and the level variable it copied the setting to just before this load
    mem.set_u8(0x9ca828, l);
    let ram = mem.u32(0x52fd00);
    if ram != 0 { mem.set_u8(ram + 0x10050, l); }
    crate::i18n::set_lang(l);
    if l != saved || !h.io.has_saved_config() { h.io.set_config_language(l); }
}

/// the choice, or None when the player closes the game
fn run(h: &mut RenderHost, font: &Font, offered: &[u8], mut sel: u8) -> Option<u8> {
    for (g, px) in &font.px {
        // bottom row first, as the game uploads its letters
        let rows: Vec<u8> = px.chunks_exact(64).rev().flatten().copied().collect();
        crate::menudraw::offer_glyph(TEX | *g as u32, 16, 16, &rows);
    }
    let letters = offered.iter().flat_map(|&l| { let (cx, y) = place(l); font.word(NAMES[l as usize], cx).into_iter().map(move |(g, x)| (l, TEX | g as u32, x, y)) }).collect();
    let start = std::time::Instant::now();
    *SCENE.lock().unwrap() = Some(Scene { start, moved: start, sel, letters });
    // what was pressed to skip the logos is not a choice: key presses so far are dropped, held buttons count when pressed again
    // (the pump first: a press made while the title's files were loading is still in the system's queue)
    if crate::sdlwin::with(|w| { let q = w.pump(); w.take_keydowns(); w.take_click(); q }).unwrap_or(true) { return None; }
    let mut held = !0u16;
    let mut size = None;
    let mut pointer = crate::sdlwin::with(|w| w.pointer());
    let mut script: Vec<(u8, u64)> = sim::env_var!("LANGKEYS").ok().map(|v| v.split(',').filter_map(|e| { let (k, t) = e.split_once('@')?; Some((u8::from_str_radix(k, 16).ok()?, t.parse().ok()?)) }).collect()).unwrap_or_default();
    loop {
        if crate::sdlwin::with(|w| w.pump()).unwrap_or(true) { return None; }
        let ms = start.elapsed().as_millis() as u64;
        let mut keys = crate::sdlwin::with(|w| w.take_keydowns()).unwrap_or_default();
        script.retain(|&(k, t)| { if t <= ms { keys.push(k); } t > ms });   // LANGKEYS=<vk hex>@<ms>,... (test aid)
        let (b2, b3) = crate::sdlwin::pad_bits();
        let bits = u16::from_le_bytes([b2, b3]);
        let new = bits & !held; held = bits;
        let (mut moves, mut ok) = (Vec::new(), new & 0x4008 != 0);   // Cross, Start
        for (b, m) in [(0x10, Move::Up), (0x20, Move::Right), (0x40, Move::Down), (0x80, Move::Left)] { if new & b != 0 { moves.push(m); } }
        for k in keys { match k {
            0x26 | 0x57 => moves.push(Move::Up), 0x28 | 0x53 => moves.push(Move::Down), 0x25 | 0x41 => moves.push(Move::Left), 0x27 | 0x44 => moves.push(Move::Right),
            0x0d | 0x20 => ok = true,
            0x1b if ms > ESC_AFTER => { crate::sdlwin::with(|w| w.request_quit()); return None; }
            _ => {}
        } }
        let before = sel;
        for m in moves { sel = step(sel, m, offered); }
        // the mouse: moving onto a word selects it, a click on a word takes it
        let (now, click) = (crate::sdlwin::with(|w| w.pointer()), crate::sdlwin::with(|w| w.take_click()).unwrap_or(false));
        if now != pointer || click {
            pointer = now;
            if let Some(l) = now.and_then(|(x, y, a)| hit(font, offered, (x, y), a)) { sel = l; ok |= click; }
        }
        if ok { break; }
        if sel != before { if let Some(s) = SCENE.lock().unwrap().as_mut() { s.sel = sel; s.moved = std::time::Instant::now(); } }
        if let Some(s) = crate::sdlwin::with(|w| w.take_resize()).flatten() {
            size = Some(s);
            if let Some(r) = h.gl.r.as_mut() { r.resize_surface(s.0, s.1); }
            RESIZE.with(|f| if let Some(f) = f.borrow().as_ref() { f(s.0, s.1) });
        }
        h.gl.present_blank();
        crate::sdlwin::swap_pace();
    }
    // the main loop, which starts after this, fits the game's picture to the new size
    if let Some(s) = size { crate::sdlwin::with(|w| if w.take_resize().map(|n| w.keep_resize(n)).is_none() { w.keep_resize(s) }); }
    Some(sel)
}
// tells the thread that owns the renderer about a new window size while the screen is up (set by the program's start-up)
thread_local! { pub static RESIZE: std::cell::RefCell<Option<Box<dyn Fn(u32, u32)>>> = const { std::cell::RefCell::new(None) }; }
/// Escape closes the game from here, but not while a player is still tapping it to skip the logos (ms)
const ESC_AFTER: u64 = 1000;

/// drawn over the (empty) frame; nothing without the screen
pub fn draw(r: &mut GlRenderer) {
    let guard = SCENE.lock().unwrap();
    let Some(s) = guard.as_ref() else { return };
    let (w, h) = r.surface_size(); let (w, h) = (w as f32, h as f32);
    let v = |x0: f32, y0: f32, c: [f32; 4]| OverlayVertex { pos: [x0, y0], color: c, uv: [0.0; 2] };
    let k = [0.0, 0.0, 0.0, 1.0];
    r.overlay(None, &[v(0.0, 0.0, k), v(w, 0.0, k), v(w, h, k), v(0.0, 0.0, k), v(w, h, k), v(0.0, h, k)]);
    r.overlay(None, &tunnel(s.start.elapsed().as_secs_f32(), w / 2.0, h / 2.0, h));
    let on = yellow(s.moved.elapsed().as_secs_f32());
    let gs: Vec<crate::menudraw::GameGlyph> = s.letters.iter().map(|&(l, tex, x, y)|
        crate::menudraw::GameGlyph { tex, x, y, w: 16.0, h: 10.0, col: (l == s.sel && on) as u8, plain: false }).collect();
    crate::menudraw::draw_game_glyphs(r, &gs, h / 384.0, h / 240.0, w / 2.0, h / 2.0);
}

/// the tunnel: a two-armed spiral with ragged edges that turns clockwise and sways a little; green at an arm's edges and grey
/// along its middle, black between the arms above and grey below, fading out before the edge of the screen. Our own drawing
fn tunnel(t: f32, cx: f32, cy: f32, h: f32) -> Vec<OverlayVertex> {
    const N: i32 = 44;             // corners per turn
    const TURNS: i32 = 4;
    const GROW: f32 = 4.4;         // the radius' growth per turn
    const R0: f32 = 0.0035;        // the innermost radius (screen heights)
    let noise = |i: i32, k: u32| { let mut n = (i as u32).wrapping_mul(0x9e37_79b1) ^ k.wrapping_mul(0x85eb_ca77); n ^= n >> 15; n = n.wrapping_mul(0x2c1b_3c6d); n ^= n >> 12; (n & 1023) as f32 / 1023.0 - 0.5 };
    // corner i of an arm's edge (0 = inner, 1 = outer): direction and radius
    let edge = |i: i32, arm: i32, e: u32| {
        let k = (arm as u32) * 2 + e;
        let a = std::f32::consts::TAU * ((i as f32 + noise(i, k + 8) * 0.7) / N as f32 + arm as f32 / 2.0) + t * TURN;
        let sway = 0.03 * (t * 1.7 + i as f32 * 0.9 + k as f32).sin();
        let r = R0 * GROW.powf(i as f32 / N as f32) * (1.0 + noise(i, k) * 0.13 + if i & 1 == 0 { 0.045 } else { -0.045 } + sway) * if e == 0 { 1.0 } else { ARM };
        (a, r)
    };
    const ARM: f32 = 1.62;         // an arm's outer edge / its inner edge; the next arm starts at sqrt(GROW)
    let light = |r: f32| {         // full near the centre, dim outside, nothing at the edge
        let s = |a: f32, b: f32| { let x = ((r - a) / (b - a)).clamp(0.0, 1.0); x * x * (3.0 - 2.0 * x) };
        1.0 - 0.68 * s(0.17, 0.27) - 0.32 * s(0.32, 0.49)
    };
    let (green, grey) = ([0.17f32, 0.33, 0.24], [0.255f32, 0.265, 0.235]);
    let at = |(a, r): (f32, f32), c: [f32; 3], k: f32| { let l = light(r) * k;
        OverlayVertex { pos: [cx + a.cos() * r * h, cy + a.sin() * r * h], color: [c[0] * l, c[1] * l, c[2] * l, 1.0], uv: [0.0; 2] } };
    let mid = |p: (f32, f32), q: (f32, f32), f: f32| (p.0 + (q.0 - p.0) * f, p.1 + (q.1 - p.1) * f);
    let mut out = Vec::with_capacity((N * TURNS * 2 * 3 * 6) as usize);
    let mut quad = |a: OverlayVertex, b: OverlayVertex, c: OverlayVertex, d: OverlayVertex| out.extend_from_slice(&[a, b, c, a, c, d]);
    for i in 0..N * TURNS { for arm in 0..2 {
        let (p0, p1, q0, q1) = (edge(i, arm, 0), edge(i, arm, 1), edge(i + 1, arm, 0), edge(i + 1, arm, 1));
        let (pm, qm) = (mid(p0, p1, 0.5), mid(q0, q1, 0.5));
        quad(at(p0, green, 1.0), at(q0, green, 1.0), at(qm, grey, 1.0), at(pm, grey, 1.0));
        quad(at(pm, grey, 1.0), at(qm, grey, 1.0), at(q1, green, 0.9), at(p1, green, 0.9));
        // the space up to the next arm (the other one, half a turn on): only its lower side catches light
        let (n0, n1) = (edge(i + N / 2, 1 - arm, 0), edge(i + N / 2 + 1, 1 - arm, 0));
        let turn = std::f32::consts::TAU * arm as f32;   // the other arm's angle for the same direction, without the full turn
        let (n0, n1) = ((n0.0 - turn, n0.1), (n1.0 - turn, n1.1));
        let low = |a: f32| 0.55 * a.sin().max(0.0);
        quad(at(p1, grey, low(p1.0)), at(q1, grey, low(q1.0)), at(n1, grey, low(n1.0)), at(n0, grey, low(n0.0)));
    } }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    const ALL: [u8; 6] = [0, 1, 2, 3, 4, 5];

    /// the moves of the original's screen, filmed 2026-12-22: down walks English .. Deutsch, Español ..; no wrap; columns by row
    #[test]
    fn moves_as_the_original() {
        let go = |s: u8, m: &[Move]| m.iter().fold(s, |s, &m| step(s, m, &ALL));
        use Move::*;
        assert_eq!(go(0, &[Up]), 0);
        assert_eq!([go(0, &[Down]), go(0, &[Down; 2]), go(0, &[Down; 3]), go(0, &[Down; 4])], [1, 2, 3, 4]);
        assert_eq!(go(5, &[Down]), 5);
        assert_eq!((go(4, &[Right]), go(4, &[Left]), go(4, &[Left, Left]), go(2, &[Right])), (4, 1, 1, 5));
    }
    /// languages that are not installed are never reached or preselected
    #[test]
    fn only_installed_languages() {
        let some = [0u8, 1, 3];
        for s in some { for m in [Move::Up, Move::Down, Move::Left, Move::Right] { assert!(some.contains(&step(s, m, &some))); } }
        assert_eq!((step(1, Move::Down, &some), step(1, Move::Right, &some), step(3, Move::Left, &some)), (3, 3, 0));
        assert_eq!((preselect(1, &some), preselect(2, &some), preselect(9, &some), preselect(0, &[])), (Some(1), Some(0), Some(0), None));
        let v = |x: &[&str]| x.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let (sp, pk) = (v(&["SPEECH00.XA", "speech01.xa", "speech02.xa"]), v(&["L01a_0.bze", "L01A_1.bze", "l_p_0.bze", "l_p_1.bze", "l_p_2.bze", "title.bze"]));
        assert_eq!(installed(&sp, &pk), [0, 1], "02 lacks a loading picture");
        assert!(installed(&[], &pk).is_empty() && installed(&sp, &[]).is_empty(), "nothing installed offers nothing");
    }
    #[test]
    fn ps1_screen_leaves_a_level_start_alone() {
        let ex = crate::settings::PS1_EXTRAS;
        assert_eq!(ps1_screen("bugs.exe /OPENGL", true, true), ex);
        for c in ["bugs.exe /OPENGL /B15", "bugs.exe /b15 /OPENGL"] { assert!(!ps1_screen(c, true, true)); }
        assert!(ps1_screen("bugs.exe /OPENGL /B04", false, true));   // as before on the other editions
        assert!(!ps1_screen("bugs.exe /OPENGL", true, false) && !ps1_screen("bugs.exe /OPENGL", false, false));
    }
    #[test]
    fn unattended_runs_never_wait_at_the_screen() {
        assert!(unattended(true, false, false) && unattended(false, true, false));
        assert!(!unattended(false, false, false));                             // a player, also one who records
        assert!(!unattended(true, false, true) && !unattended(false, true, true));   // LANGKEYS answers it
    }
    #[test]
    fn plain_start_of_the_europe_edition_only() {
        assert_eq!(plain_start("bugs.exe /OPENGL", true, true), ("bugs.exe /OPENGL /B00".into(), true));
        assert_eq!(plain_start("bugs.exe /OPENGL", true, false), ("bugs.exe /OPENGL /B00".into(), false));
        assert_eq!(plain_start("bugs.exe /OPENGL", false, true), ("bugs.exe /OPENGL".into(), false));
        for c in ["bugs.exe /OPENGL /B00", "bugs.exe /b15 /OPENGL"] { assert_eq!(plain_start(c, true, true), (c.into(), false)); }
    }
    #[test]
    fn blink_is_eleven_of_twenty_steps() {
        assert_eq!((0..40).map(|i| yellow((i as f32 + 0.5) / 30.0) as u8).sum::<u8>(), 22);
        assert!(yellow(10.5 / 30.0) && !yellow(11.5 / 30.0) && yellow(20.5 / 30.0));
    }
    fn font() -> Font { Font { glyph: vec![1; 256], advance: vec![8; 256], px: Default::default() } }
    #[test]
    fn words_are_centred_and_the_pointer_finds_them() {
        let f = font();
        let w = f.word("English", -60.0);
        assert_eq!((w.len(), w[0].1, w[6].1 + 8.0), (7, -88.0, -32.0));
        for l in ALL { let (x, y) = place(l); for a in [4.0 / 3.0, 16.0 / 9.0] {
            assert_eq!(hit(&f, &ALL, (0.5 + x / 384.0 / a, 0.5 + (y + 5.0) / 240.0), a), Some(l));
        } }
        assert_eq!(hit(&f, &ALL, (0.02, 0.02), 1.5), None);
        assert_eq!(hit(&f, &[0], (0.5 + 60.0 / 384.0 / 1.5, 0.5 - 20.0 / 240.0), 1.5), None, "not installed");
    }
    /// the tunnel stays inside the screen's height, is dark at its edge and never changes size with time
    #[test]
    fn tunnel_ends_before_the_screens_edge() {
        for t in [0.0, 1.0, 500.0] {
            let v = tunnel(t, 0.0, 0.0, 1.0);
            assert!(v.len() % 3 == 0 && !v.is_empty());
            for p in &v { let r = p.pos[0].hypot(p.pos[1]); assert!(r.is_finite() && (r < 0.49 || p.color[1] < 0.01), "{r} {:?}", p.color); }
            assert!(v.iter().any(|p| p.color[1] > 0.3));
        }
    }
    #[test]
    fn a_broken_pack_gives_no_letters() {
        assert!(Font::read(&[], &[1; 256], &[8; 256]).is_none() && Font::read(&[0; 4096], &[1; 256], &[8; 256]).is_none());
    }
    /// with an installed Europe edition (RENOWHERE_TEST_EU_GAME = its game folder): all letters found, all six languages offered
    #[test]
    #[ignore]
    fn installed_europe_edition() {
        let g = std::path::PathBuf::from(std::env::var("RENOWHERE_TEST_EU_GAME").expect("RENOWHERE_TEST_EU_GAME"));
        let exe = std::fs::read(g.join("bin/bugs.exe")).unwrap();
        let at = |va: usize| exe[0x5bc00 + va - 0x45e000..][..256].to_vec();
        let pack = std::fs::read(child(&child(&g, "bze").unwrap(), "title.bze").unwrap()).unwrap();
        let f = Font::read(&pack, &at(0x4ae3a8), &at(0x4ae4a8)).expect("letters");
        for n in NAMES { for c in n.chars() { assert!(f.px[&f.glyph[c as usize]].chunks(4).any(|p| p[3] != 0 && p[0] > 100), "{c} has no ink"); } }
        assert_eq!(installed(&names(&child(&g, "speeches").unwrap()), &names(&child(&g, "bze").unwrap())), ALL);
    }
}
