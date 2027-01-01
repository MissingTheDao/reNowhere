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
    /// packet bits (pressed = 1) held when the menu closed: hidden from the game until released (2026-11-25)
    ///
    static SWALLOW: std::cell::Cell<u16> = const { std::cell::Cell::new(0) };
    /// the Original preset's Settings entry (2026-12-18;
    /// side-session-notes perf04-original-settings-design.md, option B): the overlay was opened from the hint
    static SETTINGS_ONLY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// keys held when Original's Settings page closed: the game sees them once they are released and pressed again
    static ORIGINAL_OPEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };   // Settings was opened over a menu of Original's
    static KEYS_SWALLOW: std::cell::Cell<u16> = const { std::cell::Cell::new(0) };
    /// settings acts that call game functions, kept until the game's pause has ended
    static PENDING: std::cell::RefCell<Vec<Act>> = const { std::cell::RefCell::new(Vec::new()) };
    static PREV_SEL: std::cell::Cell<u16> = const { std::cell::Cell::new(0xffff) };
}

pub const PORT_ID: i32 = 0x7f00;
/// the port text slots (text_ptr): a port-owned region out of the game stack's reach (2026-12-03: at 0x7ffe0000 it lay
/// inside the scratch stack's deepest frames: 0x4124b0's 0x232d0-byte frame reaches 0x7ffdcd30 and zeroed it every call)
pub const SCRATCH: u32 = 0x5f00_0000;
const SLOT: u32 = 0x80;
const SLOTS: u32 = 64;

/// the game's own menu text is hidden (glhost drops its glyph vertices): set at every poll while the port menu replaces the
/// game's (finding 11: the game's pause object runs its text actions unchanged, so its state is the original's)
thread_local! {
    /// the parity runner's record of what this poll's menu actions did to the game (finding 10, DM 2026-12-05): (op, a, b):
    /// 'q' quit to the title, 'c' call the game function a, 'b' byte game + a = b, 'w' word a = b; renderhost logs them
    pub static EXTRA: std::cell::RefCell<Vec<(char, u32, u32)>> = const { std::cell::RefCell::new(Vec::new()) };
}
fn extra(op: char, a: u32, b: u32) { if sim::env_var!("STEPHASH_MENU").is_ok() { EXTRA.with(|e| e.borrow_mut().push((op, a, b))); } }
pub static HIDE_TEXT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
thread_local! { static OPENED_THIS_POLL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
/// the game's glyph vertices are not drawn while the overlay draws the frame's letters (title, pause menu, level texts; render only,
/// game memory untouched): set or cleared on every text pass, and held for the whole frame. 0x44cfa0 only queues the vertices, they
/// are drawn after it: the title had a switch of its own that was cleared right after that call and hid nothing, so the game's
/// letters stood under ours and showed at their edges, yellow under the gold selected word (2026-12-24)
pub static PAUSE_HIDE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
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

/// the port's pause menu replaces the game's (2026-11-25): open it when the game pauses (0x4b226c = 1); not again
/// while a quit to the title is under way
fn open_pause_if_due(mem: &mut Mem) {
    if original_settings_mode() { return; }   // Original: the game's own pause menu (with the port's Settings hint)
    if pause_v2() { return; }   // phase B: the game's own pause menu; the port's rows ride on it (pause_input)
    if !is_open() && mem.u8(0x4b226c) == 1 && !QUITTING.with(|q| q.get()) && sim::env_var!("PORTMENU").as_deref() != Ok("0") {
        if !mem.regions().iter().any(|(b, _)| *b == SCRATCH) { mem.push_region(SCRATCH, sim::pages::Pages::zeroed(0x10000)); }
        let s = crate::settings::saves_dir().map(|d| crate::settings::PortSettings::load(&d)).unwrap_or_else(crate::settings::PortSettings::fresh);
        let full = crate::sdlwin::is_fullscreen();
        let (lay, ont) = layout_state(mem);
        MENU.with(|m| { let mut m = m.borrow_mut(); m.open_pause(s, full); fill_display(&mut m); m.layout = lay; m.on_title = ont; m.fog_distance = mem.u32(0x9ca83c).min(2) as u8; });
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
/// (2026-12-01: closing ours showed the German menu for a frame: Continue / Back set the resume request 0x4b226c = 2
/// at the input poll, the objects (0x447d40) run before 0x4065e0 ends the pause in that step, so the original pause
/// object's script ran once with ours closed)
fn replacing(mem: &Mem) -> bool {
    if is_open() { return true; }
    if mem.u8(0x4b226c) == 0 { CLOSING.with(|c| c.set(false)); }
    CLOSING.with(|c| c.get())
}

/// the script action hook: true = skip the action
pub fn menu_act(h: &mut RenderHost, mem: &mut Mem, id: u8, rec: u32) -> bool {
    // finding 11 (DM 2026-12-05): the text actions 49 / 51 / 52 and action 18 run as in the original while ours replaces the
    // game's menu (they were skipped: the freed text objects then left the original's data behind in the pool); their text
    // is hidden in the drawing (HIDE_TEXT), the input the game sees is ours (poll clears the packet)
    if id == 120
        && mem.u8(0x4b226c) == 1
        && sim::env_var!("PORTMENU").as_deref() != Ok("0")
        // per preset (perf04 2026-12-19, the action-120 finding): only the legacy port pause menu takes the game's Video / Sound
        // rows; Original (port_pause_menu off) and phase B (pause_input_v2) run the game's own screens
        && crate::pausefeed::act120_port_menu(sim::features::on(sim::features::Feature::PortPauseMenu), sim::features::on(sim::features::Feature::PauseInputV2))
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

thread_local! {
    // the way to the game's own Joystick / Keyboard screen and back (crate::pauseguide), started from the Controls page
    static GUIDE: std::cell::Cell<Option<crate::pauseguide::Guide>> = const { std::cell::Cell::new(None) };
    /// the step in which a binding screen last asked for its button or key (conditions 0x5e / 0x5f)
    static CAPTURE: std::cell::Cell<u32> = const { std::cell::Cell::new(u32::MAX) };
    /// Enter / Escape held since before the hand-over: hidden from the game and from our page until released
    static HELD_KEYS: std::cell::Cell<u16> = const { std::cell::Cell::new(0) };
    /// what the "a joystick is there" word was before the Joystick screen
    static JOYSTICK_WAS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}
/// the game's "a joystick is there" word (config block 0x9ca820). The port reads its gamepads itself and leaves the word alone; it is 1
/// for certain only while the player is on the Joystick screen, which the game otherwise leaves at once. Never saved so (config_byte)
const JOYSTICK_THERE: u32 = 0x9ca858;
/// (test aid, MENUSCRIPT vars) the open Settings page and its lines: selected, first on screen, on screen
pub fn page_now() -> Option<(String, usize, usize, usize)> {
    MENU.with(|m| { let m = m.borrow(); if !m.open { return None; } m.pages.as_ref().map(|p| { let v = p.view(); (format!("{:?}", p.screen), v.1, v.2, v.3) }) })
}
/// the player is on the game's Joystick screen, opened from our page
pub fn joystick_screen() -> bool { GUIDE.get().is_some_and(|g| g.target == crate::pauseguide::JOYSTICK) }
/// a byte of the config block as it is saved
pub fn config_byte(mem: &Mem, a: u32, v: u8) -> u8 {
    if joystick_screen() && (JOYSTICK_THERE..JOYSTICK_THERE + 4).contains(&a) { return JOYSTICK_WAS.get().to_le_bytes()[(a - JOYSTICK_THERE) as usize]; }
    crate::renderhost::picture_size_byte(mem, a, crate::wasdkeys::own_byte(a).unwrap_or(v))
}
/// the game's Joystick or Keyboard screen waits for the button or key to bind
pub fn waits_for_key() -> bool { crate::sdlwin::STEP.load(std::sync::atomic::Ordering::Relaxed).wrapping_sub(CAPTURE.get()) <= 1 }
/// a key changed on the Keyboard screen: into the settings file, and into the open menu's copy, which writes the file again later
pub fn keep_key_layout(l: crate::wasdkeys::Keys) {
    MENU.with(|m| m.borrow_mut().s.wasd_layout = l);
    let Some(d) = crate::settings::saves_dir() else { return };
    let mut s = crate::settings::PortSettings::load(&d);
    s.wasd_layout = l;
    if let Err(e) = s.save(&d) { eprintln!("[portmenu] renowhere.cfg not written: {e}"); }
}
/// the game's text of this step is hidden under our page (the icons in it are drawn apart, crate::padglyph::end_text)
pub fn page_over_text() -> bool { HIDE_TEXT.load(std::sync::atomic::Ordering::Relaxed) || MENU.with(|m| { let m = m.borrow(); m.open && m.pages.is_some() }) }
/// the game's joystick read (0x402180) for the Joystick screen; 0 = no joystick, as everywhere else
pub fn joy_poll(mem: &mut Mem, buttons: u32) -> u32 {
    if !joystick_screen() { return 0; }
    let b = crate::pauseguide::joystick_buttons(mem.u16(0x4b31c2), &|k| mem.u8(0x9ca85c + k), sim::env_var!("CAMSWAP").as_deref() == Ok("1"));
    thread_local! { static WAIT: std::cell::Cell<crate::pauseguide::Wait> = const { std::cell::Cell::new(crate::pauseguide::Wait { last: 0, released: false }) }; }
    if waits_for_key() {
        let mut w = WAIT.get();
        let there = w.there(crate::sdlwin::STEP.load(std::sync::atomic::Ordering::Relaxed), b);
        WAIT.set(w);
        if !there { return 0; }
    }
    mem.set_u32(buttons, b);
    1
}
/// the game works the draw distance out anew (0x40cc80) only when the zone's own value differs from the last one (0x4b1ab0): forgotten
/// here, so the change shows at once, as the display rebuild after the Video page's Apply does it (rplay, run state 0x13)
fn set_fog_distance(mem: &mut Mem, n: u32) { mem.set_u32(0x9ca83c, n); mem.set_u16(0x4b1ab0, 0xffff); }
fn guide_start(mem: &mut Mem, target: u8) {
    let row = crate::pausefeed::pause_rows_up(&|a| mem.u8(a), &|a| mem.u32(a)).unwrap_or(0);
    GUIDE.set(Some(crate::pauseguide::Guide::new(target, row)));
    if target == crate::pauseguide::JOYSTICK { JOYSTICK_WAS.set(mem.u32(JOYSTICK_THERE)); mem.set_u32(JOYSTICK_THERE, 1); }
    eprintln!("[pauseguide] to the game's screen {target}");
}
/// one poll on the way there, on the screen, or on the way back; true = the poll is done
fn guide_poll(mem: &mut Mem, raw: u16) -> bool {
    use crate::pauseguide::{End, Phase, Seen, SCREEN_VAR};
    let Some(mut g) = GUIDE.get() else { return false };
    let step = crate::sdlwin::STEP.load(std::sync::atomic::Ordering::Relaxed);
    let end = |mem: &mut Mem| { if joystick_screen() { mem.set_u32(JOYSTICK_THERE, JOYSTICK_WAS.get()); } GUIDE.set(None); };
    if mem.u8(0x4b226c) != 1 {   // the pause ended meanwhile
        end(mem);
        MENU.with(|m| { let mut m = m.borrow_mut(); m.open = false; m.pages = None; });
        TITLE_MENU.with(|t| t.set(false));   // nothing is left to return to
        return false;
    }
    let raw_keys = mem.u16(0x4b18d0);
    let keys = raw_keys & !HELD_KEYS.get();
    HELD_KEYS.set(HELD_KEYS.get() & raw_keys);
    let held = SWALLOW.with(|w| { let h = w.get() & !raw; w.set(h); h });
    let seen = Seen { rows: crate::pausefeed::pause_rows_up(&|a| mem.u8(a), &|a| mem.u32(a)).is_some(), screen: mem.u8(SCREEN_VAR), open: mem.u32(crate::pausefeed::SUBSCREEN) != 0,
        capture: waits_for_key(), cur: raw | held, prev: PREV.get(), keys };
    let was = g.phase;
    let mut t = g.poll(seen);
    PREV.set(raw | held);
    if sim::env_var!("PAUSELOG").is_ok() && (was != g.phase || t.end != End::No || t.pad.is_some_and(|p| p != 0)) { eprintln!("[pauseguide] step {step} {:?} -> {:?}: {seen:?} {t:?}", was, g.phase); }
    if was == Phase::Open && g.phase == Phase::Guest {
        // what is held from the way here is not a press on the screen
        SWALLOW.with(|w| w.set(!raw)); HELD_KEYS.set(raw_keys);
        t.pad = Some(0); t.keys = 0;
    }
    GUIDE.set(Some(g));
    if let Some((m, r)) = t.row { mem.set_u32(crate::pausefeed::SEL_TABLE + 16 * m + 8, r); }
    mem.set_u16(0x4b31c2, t.pad.map_or(raw | held, |p| 0xffff & !p));
    mem.set_u16(0x4b18d0, t.keys);
    // our page stays on screen until the game's is there, and is back as soon as it is left
    let ours = g.phase != Phase::Guest && t.end != End::GiveUp;
    MENU.with(|m| { let mut m = m.borrow_mut(); m.open = ours; if t.end == End::GiveUp { m.pages = None; } });
    OPEN_FLAG.store(ours, std::sync::atomic::Ordering::Relaxed);
    HIDE_TEXT.store(ours, std::sync::atomic::Ordering::Relaxed);
    if t.end != End::No {
        end(mem);
        // (Original has no row of the port's)
        if pause_v2() { PROW.set(Some(crate::pausefeed::SETTINGS)); PGROW.set(Some(g.row)); }
        if t.end == End::GiveUp { PROW.set(None); PGROW.set(None); TITLE_MENU.with(|t| t.set(false)); }
        PREV.set(raw); PPREV.set(raw); PKEYS.set(raw_keys); HELD_KEYS.set(raw_keys);
        eprintln!("[pauseguide] back: {:?}", t.end);
    }
    true
}

/// the script condition hook: while the menu is open condition 55 (text with an answer prompt) answers 0 without drawing
pub fn menu_cond(mem: &Mem, id: u8) -> Option<u32> {
    if id == 0x5e || id == 0x5f { CAPTURE.set(crate::sdlwin::STEP.load(std::sync::atomic::Ordering::Relaxed)); }
    // finding 11: condition 55 (text with an answer prompt) runs as in the original; its text is hidden (HIDE_TEXT)
    let _ = (mem, id);
    None
}

fn open(h: &mut RenderHost, mem: &mut Mem, tab: usize) {
    // review fix: the selection's records run on consecutive steps while the button is held; open once
    if is_open() { return; }
    if !mem.regions().iter().any(|(b, _)| *b == SCRATCH) {
        mem.push_region(SCRATCH, sim::pages::Pages::zeroed(0x10000));
    }
    let s = crate::settings::saves_dir()
        .map(|d| crate::settings::PortSettings::load(&d))
        .unwrap_or_else(crate::settings::PortSettings::fresh);
    let full = crate::sdlwin::is_fullscreen();
    let (lay, ont) = layout_state(mem);
    MENU.with(|m| { let mut m = m.borrow_mut(); m.open_pause(s, full); fill_display(&mut m); m.layout = lay; m.on_title = ont; m.fog_distance = mem.u32(0x9ca83c).min(2) as u8; m.tab = [1, 0, 0][tab.min(2)]; });
    // review fix: a button still held from the selection is not a new press
    PREV.with(|p| p.set(mem.u16(0x4b31c2)));
    eprintln!("[portmenu] open tab {tab}");
    let _ = h;
}

/// once per input poll, after the packet is built: navigation from the packet edges, the menu's effects, its text this step; the packet is then cleared so the game sees no input
/// the input polls since the start (the pad file's index): the unit of the title's events and fed-input stream. Steps do not
/// do: the game polls the pad during a load without a step (a choice's load showed 17 polls at one step, 2026-12-18)
pub static POLLS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
fn poll_no() -> u64 { POLLS.load(std::sync::atomic::Ordering::Relaxed) }
/// the game's language, for our own texts and pictures
pub fn language(mem: &Mem) -> u8 { sim::env_var!("PORTLANG").ok().and_then(|v| v.parse::<u8>().ok()).unwrap_or_else(|| mem.u8(0x9ca828)) }
pub fn poll(h: &mut RenderHost, mem: &mut Mem) {
    POLLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    // the menu's text follows the game's language (0x9ca828); PORTLANG=<0..5> (DIAG, 12.7b item 6 per-language stills): the
    // port's menu text only, the game's memory untouched (the font table is the same in the US and EU exes, accents included)
    crate::i18n::set_lang(language(mem));
    let raw = mem.u16(0x4b31c2);   // this poll's packet as built (active low)
    // a changed pause menu style starts between two pauses, never in one
    // first what waited for the pause to end (volumes, display, layout), whatever the menus' style is now
    if mem.u8(0x4b226c) == 0 && !PENDING.with(|p| p.borrow().is_empty()) {
        let pending: Vec<Act> = PENDING.with(|p| p.borrow_mut().drain(..).collect());
        apply(h, mem, pending);
    }
    if mem.u8(0x4b226c) == 0 && !is_open() && crate::menumode::pause_input_due() {
        PROW.set(None); PGROW.set(None);   // no row of the last style's menu is kept
    }
    keep_layout(h, mem);
    // the wheel moves the pages' rows and the pause rows, nothing else; a recording holds no wheel, so none counts in one
    let wheel_for = MENU.with(|m| { let m = m.borrow(); m.open && m.pages.is_some() }) || PROW.get().is_some();
    if !wheel_for || GUIDE.get().is_some() || crate::env_rec_path("PADREC").is_ok() || crate::env_rec_path("PADPLAY").is_ok() { crate::sdlwin::wheel_clear(); }
    if guide_poll(mem, raw) { crate::menudraw::set_view(None); crate::menudraw::set_pause_hint(None); return; }
    HELD_KEYS.set(HELD_KEYS.get() & mem.u16(0x4b18d0));
    OPEN_FLAG.store(is_open(), std::sync::atomic::Ordering::Relaxed);
    let before = (TROW.get(), GROW.get(), TORIG.get());
    if !is_open() { title_input(h, mem); }
    title_poll_log(mem, raw, before);
    if !is_open() && pause_v2() { pause_input(mem); }
    // review 2026-12-21 finding 3 (rule 4, no double input): while the port menu is open the pause rows' previous words follow the
    // pad, so a press that closes the menu (Cross on Return) is not a new press for the pause rows on the next poll
    if pause_v2() { let (p, k) = pause_prev_update(is_open(), raw, mem.u16(0x4b18d0), (PPREV.get(), PKEYS.get())); PPREV.set(p); PKEYS.set(k); }
    // the title's rows alike: Settings opened with one button and closed with another opened again (review 2026-12-23)
    if title_v2() && is_open() && !crate::menumode::old_recording() { TPREV.set(raw); TKEYS.set(mem.u16(0x4b18d0)); }
    // the whole pause menu is the port's (2026-11-25): opened when the game pauses (0x4b226c = 1); not again while
    // a quit to the title is under way
    if mem.u8(0x4b226c) != 1 { QUITTING.with(|q| q.set(false)); }
    if pause_v2() && !crate::menumode::old_recording() && sim::env_var!("LEAVEROW").as_deref() != Ok("game") { question_stands_on_no(mem); }
    open_pause_if_due(mem);
    HIDE_TEXT.store(replacing(mem), std::sync::atomic::Ordering::Relaxed);
    original_settings(h, mem, raw);
    let row = pause_settings_row(h, mem);
    crate::menudraw::set_pause_hint(match row {
        Some(stands_there) => bottom_line(mem, "Settings", if stands_there { ROW_COL } else { BESIDE_COL })
            .map(|letters| letters.into_iter().map(|g| crate::menudraw::GameGlyph { plain: true, ..g }).collect()),
        None if settings_offered(mem) => pause_hint(mem),
        None => None,
    });
    if !is_open() {
        let held = mem.u16(0x4b18d0) & KEYS_SWALLOW.get();
        KEYS_SWALLOW.set(held);
        if held != 0 { mem.set_u16(0x4b18d0, mem.u16(0x4b18d0) & !held); }
        crate::menudraw::set_view(None);   // closed (also by Esc in key_down): nothing drawn
        // review fix: held bits are judged on the packet as built, not after this poll's own masking
        let held = !raw & SWALLOW.with(|w| w.get());
        if held != 0 { mem.set_u16(0x4b31c2, mem.u16(0x4b31c2) | held); }
        SWALLOW.with(|w| w.set(held));
        // a press the port gives the game (the legacy title input's wrap-around), for this one poll
        let inj = INJECT.with(|i| i.replace(0));
        if inj != 0 { mem.set_u16(0x4b31c2, mem.u16(0x4b31c2) & !inj); }
        return;
    }
    // no double input at the hand-over (menu_edges; rollout condition): on the opening poll only the raw word is kept
    let just_opened = OPENED_THIS_POLL.with(|o| o.replace(false));
    let cur = mem.u16(0x4b31c2);
    let (newprev, edges) = menu_edges(just_opened, raw, cur, PREV.with(|p| p.get()));
    PREV.with(|p| p.set(newprev));
    if just_opened { mem.set_u16(0x4b31c2, 0xffff); mem.set_u16(0x4b18d0, 0); return; }
    let pressed = |bit: u16| edges & bit != 0;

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
    // the old tabs (Original's F10 overlay) take no wheel
    if MENU.with(|m| m.borrow().pages.is_some()) { loop { match crate::sdlwin::wheel_take() { 0 => break, d => navs.push(if d > 0 { Nav::Up } else { Nav::Down }) } } }

    for nav in navs {
        let acts = MENU.with(|m| m.borrow_mut().nav(nav));
        apply(h, mem, acts);
    }

    if !is_open() && ORIGINAL_OPEN.replace(false) { KEYS_SWALLOW.set(mem.u16(0x4b18d0)); }
    if !is_open() { SWALLOW.with(|w| w.set(!cur)); }   // closed this poll: what is held now stays hidden until released
    mem.set_u16(0x4b31c2, 0xffff);
    mem.set_u16(0x4b18d0, 0);

    // the menu is drawn by the renderer as an overlay (menudraw, 2026-11-25); closed = nothing drawn
    let view = MENU.with(|m| { let m = m.borrow(); if m.pages.is_some() { None } else { m.view(mem.u32(0x9ca854), mem.u32(0x9ca850)) } });
    crate::menudraw::set_view(view);
    let g = MENU.with(|m| m.borrow().s.glyphs);
    crate::menudraw::set_glyph_style(g);
}

/// test aid (rplay CLOSEAT): the menu navigation a close makes: Back (Esc, pad B / Start) or Confirm (on Continue)
pub fn test_nav(h: &mut RenderHost, mem: &mut Mem, back: bool) {
    if !is_open() { return; }
    let acts = MENU.with(|m| m.borrow_mut().nav(if back { Nav::Back } else { Nav::Confirm }));
    apply(h, mem, acts);
}

/// a key-down while the menu is open: true = taken (Esc = back, Tab / PageDown = next tab, PageUp = previous tab)
pub fn key_down(h: &mut RenderHost, mem: &mut Mem, vk: u32) -> bool {
    // Original preset: F10 opens the Settings overlay over the game's own pause menu (the key never reaches the game)
    if vk == 0x79 && settings_offered(mem) { open_settings_only(h, mem); return true; }
    if !is_open() {
        return false;
    }
    // on the way to a binding screen and back: no key means anything; an Escape still held from that screen is not ours
    if GUIDE.get().is_some() { return true; }
    if vk == 0x1b && HELD_KEYS.get() & crate::pauseguide::KEY_CANCEL != 0 { return true; }
    let n = match vk {
        0x1b => Nav::Back,
        0x09 | 0x22 => Nav::NextTab,
        0x21 => Nav::PrevTab,
        _ => return false,
    };
    let acts = MENU.with(|m| m.borrow_mut().nav(n));
    apply(h, mem, acts);
    if vk == 0x1b && !is_open() { ESC_TAKEN.set(2); if ORIGINAL_OPEN.replace(false) { KEYS_SWALLOW.set(0xffff); } }
    true
}

/// the ways out of the menu over the title: no game to resume or quit, but the settings are kept as on leaving the pause
/// (until 0.4.0 a value changed there with Left / Right was lost unless Confirm was pressed on its row)
fn leave_to_title(acts: Vec<Act>) -> Vec<Act> {
    acts.into_iter().flat_map(|a| match a {
        Act::Resume | Act::QuitGame => vec![Act::Close],
        Act::LayoutScreen => vec![Act::Close, Act::LayoutScreen],
        other => vec![other],
    }).collect()
}
#[cfg(test)]
mod leave_title_tests {
    use super::*;
    /// a change with Left / Right, then Back, Continue or Quit > Yes over the title: every way out saves, none reaches the game
    #[test]
    fn leaving_the_title_settings_saves() {
        use crate::portmenu::{Item, PortMenu, Tk};
        let mut m = PortMenu::default(); m.open_pause(crate::settings::PortSettings::fresh(), false);
        m.go_to(Item::Toggle(Tk::Widescreen)); let was = m.s.t.widescreen;
        assert!(!m.nav(Nav::Right).contains(&Act::Apply), "Right alone saves nothing, so leaving has to");
        assert_ne!(m.s.t.widescreen, was);
        assert_eq!(leave_to_title(m.nav(Nav::Back)), vec![Act::Close]);
        assert_eq!(leave_to_title(vec![Act::QuitGame]), vec![Act::Close]);
        assert_eq!(leave_to_title(vec![Act::LayoutScreen]), vec![Act::Close, Act::LayoutScreen]);
        assert_eq!(leave_to_title(vec![Act::Apply]), vec![Act::Apply]);
    }
}
fn apply(h: &mut RenderHost, mem: &mut Mem, acts: Vec<Act>) {
    // Settings opened from the Original pause hint: closing writes no game state (no resume, no quit), game-function acts wait
    let acts: Vec<Act> = if SETTINGS_ONLY.with(|s| s.get()) {
        acts.into_iter().filter_map(|a| match a {
            Act::Resume | Act::QuitGame => { SETTINGS_ONLY.with(|s| s.set(false)); Some(Act::Close) }
            Act::MusicUp | Act::MusicDown | Act::FxUp | Act::FxDown | Act::MusicStep(_) | Act::FxStep(_) | Act::Fullscreen(_) | Act::Layout(_) | Act::LayoutScreen => {
                PENDING.with(|p| p.borrow_mut().push(a)); None }
            other => Some(other),
        }).collect()
    } else { acts };
    let acts = if TITLE_MENU.with(|t| t.get()) && acts.iter().any(|a| matches!(a, Act::Resume | Act::QuitGame | Act::LayoutScreen)) {
        TITLE_MENU.with(|t| t.set(false)); eprintln!("[portmenu] back to the title");
        leave_to_title(acts)
    } else { acts };
    // the Settings pages close with Close alone: nothing is left to return to (a 0.3.x Custom file with New menus kept the flag, so its next
    // Continue closed the pause menu without resuming the game; review 2026-12-23)
    if acts.contains(&Act::Close) { TITLE_MENU.with(|t| t.set(false)); }
    for a in acts {
        match a {
            // resolution switch (PLAN 7d, 2026-11-25): the window size, or the display
            // mode when fullscreen; the renderer follows the window's size change
            Act::Resolution(w, hh) => { let full = MENU.with(|m| m.borrow().fullscreen); crate::sdlwin::with(|win| win.set_resolution(w, hh, full)); eprintln!("[portmenu] resolution {w}x{hh} fullscreen {full}"); }
            // Continue: as Esc in the pause (0x40e270): pause byte 0x4b226c = 2 (resume request)
            Act::Resume => {
                mem.set_u8(0x4b226c, 2); CLOSING.with(|c| c.set(true)); eprintln!("[portmenu] resume");
                // review fix 2026-11-25: leaving the pause menu also keeps the settings (port.cfg was only written by Close)
                let s = MENU.with(|m| { let m = m.borrow(); let mut s = m.s; s.fullscreen = m.fullscreen; s.resolution = Some(m.res); s });
                if let Some(d) = crate::settings::saves_dir() { let _ = s.save(&d); }
                crate::menumode::apply_live(&s);
            }
            // Quit Game, Yes: the game's own level-change request (game+0x10000 = level, 0x4b39bc = 1, as 0x42d060 /
            // 0x4384a0 do) to level 0, the title, which 0x4065e0 then loads and leaves the pause with (the original's Yes
            // reaches the same title load; its exact trigger was not found in the 2026-11-25 traces)
            Act::QuitGame => { let g = mem.u32(0x52fd00); mem.set_u32(g + 0x10000, 0); mem.set_u32(0x4b39bc, 1); mem.set_u32(0x4b3fc0, 0); QUITTING.with(|q| q.set(true)); extra('q', 0, 0); eprintln!("[portmenu] quit to the title"); }
            Act::MusicUp => {
                h.run(mem, 0x42e230, &[]); extra('c', 0x42e230, 0);
            }
            Act::MusicDown => {
                h.run(mem, 0x42e260, &[]); extra('c', 0x42e260, 0);
            }
            Act::FxUp => {
                h.run(mem, 0x42e290, &[]); extra('c', 0x42e290, 0);
            }
            Act::FxDown => {
                h.run(mem, 0x42e2c0, &[]); extra('c', 0x42e2c0, 0);
            }
            // F7u-2 (rc2 7u, 2026-12-22): the Settings pages step the volumes clamped (portmenu::music_step / fx_step), then as
            // the game's own step functions end: the music volume applied (0x41d5f0) and the settings block saved (0x409a10)
            Act::MusicStep(up) => {
                let v = crate::portmenu::music_step(mem.u32(0x9ca854), up);
                mem.set_u32(0x9ca854, v); extra('w', 0x9ca854, v);
                h.run(mem, 0x41d5f0, &[]); extra('c', 0x41d5f0, 0);
                h.io.save_config(mem);
            }
            Act::FxStep(up) => {
                let v = crate::portmenu::fx_step(mem.u32(0x9ca850), up);
                mem.set_u32(0x9ca850, v); extra('w', 0x9ca850, v);
                h.io.save_config(mem);
            }
            Act::Fullscreen(f) => {
                let res = MENU.with(|m| m.borrow().res);
                crate::sdlwin::with(|win| win.set_resolution(res.0, res.1, f));
                mem.set_u32(0x9ca838, f as u32); extra('w', 0x9ca838, f as u32);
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
                crate::menumode::apply_live(&s);
                retro_gl11::state::PERSP.store(s.t.effective().perspective, std::sync::atomic::Ordering::Relaxed);
                crate::sdlwin::apply_input(&s);
                eprintln!("[portmenu] applied");
            }
            Act::LayoutScreen => ctrlcfg_screen(h, mem),
            Act::GameScreen(n) => guide_start(mem, n),
            // the word the game's Video page wrote on Apply
            Act::FogDistance(n) => { set_fog_distance(mem, n as u32); extra('w', 0x9ca83c, n as u32); h.io.save_config(mem); }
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
                crate::menumode::apply_live(&s);
                eprintln!("[portmenu] closed, {:?}", s);
            }
        }
    }
}

// The title screen's menus restyled (2026-11-25):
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
/// the level file last opened is the title's (review fix 2026-11-25: the level
/// word already names the save's level while the title's menus are still up)
/// a playable level is loaded (the PS1 preset's gameplay-only brightness; 2026-11-25)
pub static IN_LEVEL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static TITLE_LOADED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// the title scene (title.bze) is the loaded scene
pub fn title_loaded() -> bool { TITLE_LOADED.load(std::sync::atomic::Ordering::Relaxed) }
/// the loading picture of the current load (2026-11-27, advisor: hold it ~3 s): None = no picture in this load;
/// Some(None) = its file was opened, Some(Some(t)) = its first frame was presented at t
pub static LOADPIC: std::sync::Mutex<Option<Option<std::time::Instant>>> = std::sync::Mutex::new(None);
/// the last playable level file loaded (a reload of the same level gets no hold)
pub static LAST_LEVEL: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
/// the file of the level load in progress (r_level_load decides the hold after it)
pub static LOADING_FILE: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
pub fn note_level_file(path: &str) {
    let f = path.rsplit(['/', '\\']).next().unwrap_or("").to_ascii_lowercase();
    if f.ends_with(".bze") { if sim::env_var!("TEXTLOG").is_ok() { eprintln!("TEXTFILE {f} step {}", crate::sdlwin::STEP.load(std::sync::atomic::Ordering::Relaxed)); }
        *LOADING_FILE.lock().unwrap() = f.clone();
    }
    if f.ends_with(".bze") && f != "loading.bze" { TITLE_LOADED.store(f == "title.bze", std::sync::atomic::Ordering::Relaxed); }
    // a playable level is up only after its own file: not the boot screens (Screen*), the title, or the loading screen
    if f.ends_with(".bze") { IN_LEVEL.store(!(f == "title.bze" || f.starts_with("loading") || f.starts_with("l_saload") || f.starts_with("screen")), std::sync::atomic::Ordering::Relaxed); }
}
/// the port font for the game's letters (2026-12-01): on the title its menus (Feature::FontMenus),
/// in every other level its texts (Feature::FontTexts; 2026-11-25: the in-level texts too). TITLESTYLE=0 (developer
/// override) = the game's own drawing everywhere. The playable build only: the gates keep the game's own text.
fn font_on(title: bool) -> bool {
    title_switches(sim::env_var!("TITLESTYLE").ok(), sim::env_var!("TITLEDRAW").ok()).0
        && sim::features::on(if title { sim::features::Feature::FontMenus } else { sim::features::Feature::FontTexts })
}
/// the title's menu layout (Feature::RestyledMenus, "New menus"): the panel around the game's plaque, the Settings row,
/// the selection; independent of the font since 2026-12-01
fn layout_on() -> bool { crate::menudraw::title_new_menus() && title_switches(sim::env_var!("TITLESTYLE").ok(), sim::env_var!("TITLEDRAW").ok()).0 }
/// the title's two switches (draw, input) (next-bin item g, FINDINGS P13): TITLESTYLE=0 = both off (as before); TITLEDRAW=0 (parity
/// test aid) = the restyled drawing off (port font, layout overlay) and the input path on (title_on: rows, Settings, layout state),
/// so a parity run keeps the port's input path while the game draws its own menus; neither = both on
pub fn title_switches(titlestyle: Option<&str>, titledraw: Option<&str>) -> (bool, bool) {
    let style = titlestyle != Some("0");
    (style && titledraw != Some("0"), style)
}
fn title_on(_mem: &Mem) -> bool {
    if sim::env_var!("TITLESTYLE").as_deref() == Ok("0") { return false; }
    TITLE_LOADED.load(std::sync::atomic::Ordering::Relaxed)
}
/// phase B drawing (MENU-HIRES-DESIGN 12.8; perf04 2026-12-19, hand-written): while
/// Modern's game is paused (pause_input_v2: the game's own pause menu), every letter of the frame's text pass (the pause rows,
/// their header, the game's Video / Controls / Sound screens, the quit confirmation) is drawn by the overlay from the game's
/// glyph textures at the output resolution, nearest; the game's own glyph vertices are hidden (PAUSE_HIDE, render only; the
/// game's drawer still runs, so its memory is as in Original). While the pause rows are up the port's Settings row is drawn
/// between Sound and Quit Game: Quit Game one line (13 units) lower, Settings in the freed line; on the port's Settings row the
/// game's selected word (Sound) shows unselected and Settings takes its colour, so the blink is the game's own phase.
/// PAUSEDRAW=0 (DIAG) turns the drawing off for the render-only proof. Some(false) = handled (the game's drawer runs).
/// TEXTDRAWN diagnostic: how many vertices of the game's own letters were drawn, per main-loop step with any
pub fn text_drawn() {
    thread_local! { static C: std::cell::Cell<(u32, u32)> = const { std::cell::Cell::new((u32::MAX, 0)) }; }
    let step = crate::sdlwin::STEP.load(std::sync::atomic::Ordering::Relaxed);
    let (s, n) = C.with(|c| c.get());
    if s != step { if n > 0 { eprintln!("[textdrawn] step {s}: {n} vertices, level {} hide {}", IN_LEVEL.load(std::sync::atomic::Ordering::Relaxed), PAUSE_HIDE.load(std::sync::atomic::Ordering::Relaxed)); } C.with(|c| c.set((step, 1))); } else { C.with(|c| c.set((s, n + 1))); }
}
/// PAUSELOG diagnostic: the vertices glhost saw while a hide flag was set, by pool tag (None = outside the pool), printed per frame
/// when the counts change
pub fn hide_seen(tag: Option<u8>) {
    thread_local! { static C: std::cell::RefCell<(u32, std::collections::BTreeMap<String, u32>, String)> = std::cell::RefCell::new((u32::MAX, Default::default(), String::new())); }
    let step = crate::sdlwin::STEP.load(std::sync::atomic::Ordering::Relaxed);
    C.with(|c| { let mut c = c.borrow_mut();
        if c.0 != step { let s = format!("{:?}", c.1); if s != c.2 && !c.1.is_empty() { eprintln!("[pausedraw] hide pass at step {}: vertices by tag {s}", c.0); c.2 = s; } c.1.clear(); c.0 = step; }
        *c.1.entry(format!("{tag:?}")).or_default() += 1; });
}
/// a glyph record's quad exactly as the game's GL text submit (0x40b130) places it, in game units for the overlay: each corner is
/// truncated toward zero in the game's scaled space (__ftol, 0x44fd40): x0 = trunc(x * sxg), y0 = trunc(-y * syg) (y up),
/// x1 = trunc(x0 + w * sk), y1 = trunc(y0 - h * sk). Without it the header (y -66, 105.6 -> 105) sat a pixel high at k = 1
/// (Xvfb 512x384 compare, 2026-12-20). Returns (x, y, w, h) for menudraw::GameGlyph.
pub(crate) fn game_quad(x: i32, y: i32, w: i32, h: i32, sxg: f32, syg: f32, sk: f32) -> (f32, f32, f32, f32) {
    let x0 = (x as f32 * sxg).trunc();
    let y0 = (-y as f32 * syg).trunc();
    let x1 = (x0 + w as f32 * sk).trunc();
    let y1 = (y0 - h as f32 * sk).trunc();
    (x0 / sxg, -y0 / syg, (x1 - x0) / sxg, (y0 - y1) / syg)
}

#[cfg(test)]
mod pause_rows_arrange_tests {
    // the game's five rows at y -45, -30, -15, 0, 15; colour 1 = selected (blinking), 3 = unselected
    fn recs(selected: usize) -> Vec<[u8; 8]> {
        [-45i32, -30, -15, 0, 15].iter().enumerate().map(|(i, &y)| [0, 0, 0, 0, 0, 0, (y as i8) as u8, if i == selected { 1 } else { 3 }]).collect()
    }
    const L: [i32; 5] = [-45, -30, -15, 0, 15];
    fn ys(r: &[[u8; 8]]) -> Vec<(i32, u8)> { r.iter().map(|r| (r[6] as i8 as i32, r[7])).collect() }
    #[test]
    fn three_rows_are_left() {
        for (sel, on, game, col, want) in [(0, false, 0, 3, [(-45, 1), (-15, 3)]), (4, false, 4, 3, [(-45, 3), (-15, 1)]), (0, true, 0, 1, [(-45, 3), (-15, 3)]), (4, true, 4, 1, [(-45, 3), (-15, 3)])] {
            let mut r = recs(sel);
            assert_eq!(super::pause_rows_arrange(&mut r, &L, on, game, &mut on.clone()), col, "row {sel}, on Settings {on}");
            assert_eq!(ys(&r), want, "row {sel}, on Settings {on}");
        }
        // back from the game's Joystick or Keyboard screen its cursor shows on Controls for a step: that light is Settings'
        let mut r = recs(2);
        assert_eq!(super::pause_rows_arrange(&mut r, &L, false, 2, &mut false), 1);
        assert_eq!(ys(&r), [(-45, 3), (-15, 3)]);
    }
    /// 2026-12-23: Settings blinked on Up and Down. In the step of a move the game's cursor (memory) is already on the
    /// new row while the letters of that step still show the old one: every move, that step and the next: one row lit, the old or the new
    #[test]
    fn every_move_lights_exactly_one_row_in_every_step() {
        let mut bad = Vec::new(); let mut n = 0;
        for from in 0..3u8 { for up in [false, true] {
            let to = if up { (from + 2) % 3 } else { (from + 1) % 3 };
            for g0 in match from { 0 => vec![0u8], 1 => vec![0, 4], _ => vec![4] } {   // on Settings the game rests on Continue or Quit
                let g1 = match to { 0 => 0, 1 => g0, _ => 4 };
                let mut was = from == 1;
                for (k, letters) in [(0, g0), (1, g1)] {
                    let mut r = recs(letters as usize);
                    let c = super::pause_rows_arrange(&mut r, &L, to == 1, g1, &mut was);
                    let mut lit: Vec<u8> = r.iter().filter(|x| x[7] == 1).map(|x| if x[6] as i8 == -45 { 0 } else { 2 }).collect();
                    if c == 1 { lit.push(1); }
                    n += 1;
                    if !(lit.len() == 1 && (lit[0] == to || (k == 0 && lit[0] == from))) { bad.push(format!("{from} -> {to} (game {g0} -> {g1}) step {k}: lit {lit:?}")); }
                }
            }
        } }
        assert_eq!(n, 16); assert!(bad.is_empty(), "{}", bad.join("\n"));
    }
}

#[cfg(test)]
mod game_quad_tests {
    #[test]
    fn corners_truncate_like_the_game() {
        // the header: y -66 at syg 1.6 -> 105.6 -> 105 (not 105.6): the top at -105 / 1.6 = -65.625 units
        let (_, y, _, _) = super::game_quad(0, -66, 8, 8, 1.0, 1.6, 1.6);
        assert!((y - (-105.0 / 1.6)).abs() < 1e-4, "{y}");
        // a row on a whole pixel (-45 * 1.6 = -72) is unchanged
        let (_, y, _, _) = super::game_quad(0, -45, 8, 8, 1.0, 1.6, 1.6);
        assert!((y - (-45.0)).abs() < 1e-4, "{y}");
        // below the centre: 14 * 1.6 = 22.4 -> -22 (toward zero), the top at 22 / 1.6
        let (_, y, _, _) = super::game_quad(0, 14, 8, 8, 1.0, 1.6, 1.6);
        assert!((y - 22.0 / 1.6).abs() < 1e-4, "{y}");
        // width: x0 = trunc(-31 * 1) = -31, x1 = trunc(-31 + 7 * 1.6) = trunc(-19.8) = -19: 12 units
        let (x, _, w, _) = super::game_quad(-31, 0, 7, 8, 1.0, 1.6, 1.6);
        assert_eq!((x, w), (-31.0, 12.0));
    }
}

/// the scroll marks as glyphs of the overlay: a small triangle of our own in the size of the font's pixels (the game's font has none)
fn scroll_marks(v: &[(i32, i32, bool)], sxg: f32, syg: f32, sk: f32) -> Vec<crate::menudraw::GameGlyph> {
    v.iter().map(|&(x, y, up)| {
        let (x, y, w, h) = game_quad(x, y, crate::menudraw::MARK_W as i32 - 1, crate::menudraw::MARK_H as i32 - 1, sxg, syg, sk);
        crate::menudraw::GameGlyph { tex: crate::menudraw::scroll_mark(up), x, y, w, h, col: 1, plain: false }
    }).collect()
}
/// Whether the letters of this frame are the pause's. They are built before the game ends the pause, in the same step: so while it closes, and for the one
/// frame after, its rows are still there. Drawn as a level's text they were the game's own five rows for a moment (31 December).
fn letters_are_the_pauses(mem: &Mem) -> bool {
    thread_local! { static LAST: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) }; }
    let step = crate::sdlwin::STEP.load(std::sync::atomic::Ordering::Relaxed);
    match mem.u8(0x4b226c) {
        1 | 2 => { LAST.set(Some(step)); true }
        0 => LAST.get().is_some_and(|last| step.wrapping_sub(last) <= 1),
        _ => false,
    }
}
fn pause_render_text(mem: &Mem, buf: u32) -> Option<bool> {
    let base = FONT_BASE.with(|f| f.get());
    let n = mem.i32(0x4b39a8).max(0) as u32;
    let (sxg, syg, sk) = (f32::from_bits(mem.u32(0x4efb7c)), f32::from_bits(mem.u32(0x4efb80)), f32::from_bits(mem.u32(0x4efb84)));
    // PAUSELOG (diagnostic): which way this frame decided, once per change
    if sim::env_var!("PAUSELOG").is_ok() {
        thread_local! { static LAST: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) }; }
        let s = format!("v2 {} paused {} hide_text {} base {base:#x} n {n} sxg {sxg} syg {syg}", pause_v2(), mem.u8(0x4b226c), HIDE_TEXT.load(std::sync::atomic::Ordering::Relaxed));
        LAST.with(|l| if *l.borrow() != s { eprintln!("[pausedraw] step {} {s}", crate::sdlwin::STEP.load(std::sync::atomic::Ordering::Relaxed)); *l.borrow_mut() = s; });
    }
    PAUSE_HIDE.store(false, std::sync::atomic::Ordering::Relaxed);
    let pages_open = MENU.with(|m| { let m = m.borrow(); m.open && m.pages.is_some() });
    // (not HIDE_TEXT: it was set before our page closed in this step, and the pause's rows were missing for that step)
    if !((pause_v2() || (pages_open && original_settings_mode())) && letters_are_the_pauses(mem)) || (replacing(mem) && !pages_open) || sim::env_var!("PAUSEDRAW").as_deref() == Ok("0") { return None; }
    if base == 0 || sxg == 0.0 || syg == 0.0 || (n == 0 && !pages_open) { return None; }
    // the Settings pages (12.7): only the page is drawn (the game's pause text under it hidden), in the game's letters
    if pages_open {
        let Some(page) = MENU.with(|m| settings_page_text(&m.borrow(), mem)) else { return None };
        let recs = crate::settingspages::page_records(mem, base, &page);
        let to_glyph = |r: &[u8; 8]| { let p = u32::from_le_bytes([r[0], r[1], r[2], r[3]]);
            let (qx, qy, qw, qh) = game_quad(i16::from_le_bytes([r[4], r[5]]) as i32, r[6] as i8 as i32, mem.i16(p + 0xc) as i32, mem.i16(p + 0xe) as i32, sxg, syg, sk);   // as the game places them (12.8)
            crate::menudraw::GameGlyph { tex: mem.u16(p + 10) as u32, x: qx, y: qy,
                w: qw, h: qh, col: r[7], plain: false } };
        crate::menudraw::set_title_panel(None);
        crate::menudraw::set_title_hint_x(None);
        crate::menudraw::set_title_lines(Some(Vec::new()));
        let marks = crate::settingspages::marks(&page, crate::settingspages::MARK_X, crate::settingspages::ROW0_Y, crate::settingspages::ROW_STEP);
        crate::menudraw::set_title_glyphs(Some(recs.iter().map(to_glyph).chain(scroll_marks(&marks, sxg, syg, sk)).collect()));
        PAUSE_HIDE.store(true, std::sync::atomic::Ordering::Relaxed);
        return Some(false);
    }
    // the key icons padglyph replaces stay out of the overlay (review 2026-12-21 finding 5)
    let recs: Vec<[u8; 8]> = overlay_records(n, buf, &|k| crate::padglyph::marked(mem, buf + 8 * k)).into_iter().map(|k| std::array::from_fn(|i| mem.u8(buf + 8 * k + i as u32))).collect();
    let mut recs: Vec<[u8; 8]> = recs.into_iter().filter(|r| u32::from_le_bytes([r[0], r[1], r[2], r[3]]) != 0).collect();
    if sim::env_var!("PAUSELOG").is_ok() {
        thread_local! { static L: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) }; }
        // per run of the same y and colour: (y, colour, glyphs, x first, x last) (the layout, read from the running level)
        let mut ys: Vec<(i32, u8, usize, i32, i32, i64)> = Vec::new();   // + the first record's glyph index ((p - base) / 0x10)
        for r in &recs { let (y, x) = (r[6] as i8 as i32, i16::from_le_bytes([r[4], r[5]]) as i32);
            let gi = (u32::from_le_bytes([r[0], r[1], r[2], r[3]]) as i64 - base as i64) / 0x10;
            match ys.iter_mut().find(|e| e.0 == y && e.1 == r[7] && x - e.4 < 40) { Some(e) => { e.2 += 1; e.4 = x; } None => ys.push((y, r[7], 1, x, x, gi)) } }
        let s = format!("{ys:?}");
        L.with(|l| if *l.borrow() != s { eprintln!("[pausedraw] step {} lines (y, colour, glyphs, x0, x1, first glyph index): {s}; rows found {:?}", crate::sdlwin::STEP.load(std::sync::atomic::Ordering::Relaxed), pause_row_lines(&recs)); *l.borrow_mut() = s; });
    }
    // the pause object draws its rows for a step or two after a confirm, when the rows no longer count as up: arranged as well. Not on
    // the game's own screens (Controls and its two), whose last lines would pass for the pause rows
    if !(2..=6).contains(&mem.u8(crate::pauseguide::SCREEN_VAR)) {
        let game_row = mem.u32(crate::pausefeed::SEL_TABLE + 16 * crate::pausefeed::PAUSE_MENU + 8) as u8;
        // no row is up any more while the pause closes: the light stays where it was
        thread_local! { static ON_SETTINGS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
        if mem.u8(0x4b226c) == 1 { ON_SETTINGS.set(PROW.get() == Some(crate::pausefeed::SETTINGS)); }
        pause_three_rows(mem, base, &mut recs, ON_SETTINGS.get(), game_row);
    }
    let gq: Vec<crate::menudraw::GameGlyph> = recs.iter().map(|r| {
        let p = u32::from_le_bytes([r[0], r[1], r[2], r[3]]);
        let (qx, qy, qw, qh) = game_quad(i16::from_le_bytes([r[4], r[5]]) as i32, r[6] as i8 as i32, mem.i16(p + 0xc) as i32, mem.i16(p + 0xe) as i32, sxg, syg, sk);
        crate::menudraw::GameGlyph { tex: mem.u16(p + 10) as u32, x: qx, y: qy,
            w: qw, h: qh, col: r[7], plain: false }
    }).collect();
    crate::menudraw::set_title_panel(None);
    crate::menudraw::set_title_hint_x(None);
    crate::menudraw::set_title_lines(Some(Vec::new()));   // keeps the overlay's text pass running for the glyphs
    crate::menudraw::set_title_glyphs(Some(gq));
    PAUSE_HIDE.store(true, std::sync::atomic::Ordering::Relaxed);
    Some(false)
}

/// the text records (indices 0..n into the frame's glyph buffer) the overlay draws: all but the key icons padglyph replaces
/// (review 2026-12-21 finding 5). Pure, tested
pub(crate) fn overlay_records(n: u32, _buf: u32, marked: &dyn Fn(u32) -> bool) -> Vec<u32> {
    (0..n).filter(|&k| !marked(k)).collect()
}

#[cfg(test)]
mod overlay_records_tests {
    #[test]
    fn key_icons_replaced_by_padglyph_are_not_drawn_by_the_overlay() {
        // records 3 and 5 are key icons padglyph draws as controller icons
        let keep = super::overlay_records(8, 0x1000, &|k| k == 3 || k == 5);
        assert_eq!(keep, vec![0, 1, 2, 4, 6, 7]);
    }
}

/// whether title_render_text would draw a level's texts in the port font
fn port_font_texts() -> bool { sim::features::on(sim::features::Feature::FontTexts) && crate::menumode::old_recording() }
#[cfg(test)]
mod level_text_tests {
    /// the Modern preset itself gets the in-level text at output resolution (its font_texts=1 kept it off until 2026-12-23; the check of
    /// the drawing had a Custom file with font_texts=0)
    #[test]
    fn modern_draws_the_level_text_itself() {
        let _one = crate::menumode::ONE_TEST.lock().unwrap_or_else(|e| e.into_inner());
        let was = crate::menumode::OLD_RECORDING.load(std::sync::atomic::Ordering::Relaxed);
        crate::menumode::OLD_RECORDING.store(false, std::sync::atomic::Ordering::Relaxed);
        assert!(crate::settings::Toggles::modern().font_texts, "the setting this is about");
        let font = sim::features::on(sim::features::Feature::FontTexts);
        sim::features::set(sim::features::Feature::FontTexts, true);
        let new = super::port_font_texts();
        crate::menumode::OLD_RECORDING.store(true, std::sync::atomic::Ordering::Relaxed);
        let old = super::port_font_texts();
        sim::features::set(sim::features::Feature::FontTexts, font);
        assert_eq!((new, old), (false, true), "an old recording keeps the port font");
        crate::menumode::OLD_RECORDING.store(was, std::sync::atomic::Ordering::Relaxed);
    }
}
/// 9.7 (perf04 2026-12-21, hand-written: the local model is off next to the proof run): the in-level text at the output resolution.
/// In a level, unpaused, under Modern's menus (pause_v2: the same switch as the pause drawing), every letter of the frame's text pass (text boxes, prompts, level names, the HUD's glyph text) is
/// drawn by the overlay from the game's glyph textures, nearest, at the place and size the game's GL text submit gives it
/// (game_quad, as the pause drawing: k = 1 equals the game's frame); the game's own glyph vertices are hidden (PAUSE_HIDE, render
/// only: the game's drawer 0x44cfa0 still runs, so its memory is as in Original). Text the port replaces (HIDE_TEXT, finding 11)
/// stays hidden. LEVELGLYPHS=0 (DIAG) turns it off for the render-only proof. Some(false) = handled (the game's drawer runs).
fn level_render_text(mem: &Mem, buf: u32) -> Option<bool> {
    if !IN_LEVEL.load(std::sync::atomic::Ordering::Relaxed) || mem.u8(0x4b226c) == 1 || !pause_v2() { return None; }
    // (the port font for texts is never drawn under pause_v2, title_render_text's own_letters, but for old recordings; the setting is on in
    // Modern and kept this drawing off there until 2026-12-23)
    if HIDE_TEXT.load(std::sync::atomic::Ordering::Relaxed) || port_font_texts() { return None; }
    if sim::env_var!("LEVELGLYPHS").as_deref() == Ok("0") { return None; }
    let base = FONT_BASE.with(|f| f.get());
    let n = mem.i32(0x4b39a8).max(0) as u32;
    let (sxg, syg, sk) = (f32::from_bits(mem.u32(0x4efb7c)), f32::from_bits(mem.u32(0x4efb80)), f32::from_bits(mem.u32(0x4efb84)));
    if base == 0 || sxg == 0.0 || syg == 0.0 || n == 0 { return None; }
    let keep = overlay_records(n, buf, &|k| crate::padglyph::marked(mem, buf + 8 * k));
    let gq: Vec<crate::menudraw::GameGlyph> = keep.into_iter().filter_map(|k| {
        let r: [u8; 8] = std::array::from_fn(|i| mem.u8(buf + 8 * k + i as u32));
        let p = u32::from_le_bytes([r[0], r[1], r[2], r[3]]);
        if p == 0 { return None; }
        if mem.i16(p + 0xc) > 16 && sim::env_var!("TEXTLOG").is_ok() { eprintln!("TEXTICON step {} tex {} {}x{} at {} {} col {}", crate::sdlwin::STEP.load(std::sync::atomic::Ordering::Relaxed), mem.u16(p + 10), mem.i16(p + 0xc), mem.i16(p + 0xe), i16::from_le_bytes([r[4], r[5]]), r[6] as i8, r[7]); }
        let (qx, qy, qw, qh) = game_quad(i16::from_le_bytes([r[4], r[5]]) as i32, r[6] as i8 as i32, mem.i16(p + 0xc) as i32, mem.i16(p + 0xe) as i32, sxg, syg, sk);
        Some(crate::menudraw::GameGlyph { tex: mem.u16(p + 10) as u32, x: qx, y: qy, w: qw, h: qh, col: r[7], plain: false })
    }).collect();
    crate::menudraw::set_title_panel(None);
    crate::menudraw::set_title_hint_x(None);
    crate::menudraw::set_title_lines(Some(Vec::new()));   // keeps the overlay's text pass running for the glyphs
    crate::menudraw::set_title_glyphs(Some(gq));
    PAUSE_HIDE.store(true, std::sync::atomic::Ordering::Relaxed);
    Some(false)
}

/// what is on screen of the open Settings page: names (crate::pagenames) and values (PortMenu's own), "(game)" after a value that
/// changes gameplay (12.7b item 4), "locked while recording" instead of a locked row's value
fn settings_page_text(m: &crate::portmenu::PortMenu, mem: &Mem) -> Option<crate::settingspages::PageText> {
    use crate::settingspages::{game_mark, sub_name, volume_bars, Line, PageText, Screen, Volume, SUBS};
    use crate::portmenu::{Item, PortMenu};
    let p = m.pages.as_ref()?;
    let (n, row, first, shown) = p.view();
    let mut header;
    let mut all: Vec<Line> = match p.screen {
        Screen::Top { .. } => {
            header = crate::i18n::tr("Settings").to_string();
            let mut v = Vec::new();
            if p.above() > 0 {
                if row == 0 && m.waits_for_restart(Item::Preset) { header = crate::i18n::tr(crate::portmenu::RESTART_TO_APPLY).to_string(); }
                let value = if p.recording && (p.locked)(Item::Preset) { crate::i18n::tr("locked while recording").to_string() } else { crate::i18n::tr_value(&m.value(Item::Preset, 0, 0).unwrap_or_default()) };
                v.push(Line::TopRow(crate::pagenames::row(PortMenu::label(Item::Preset)).to_string(), value));
            }
            v.extend(SUBS.iter().map(|s| Line::Entry(crate::pagenames::page(sub_name(*s)).to_string())));
            v
        }
        Screen::Page { sub, .. } => {
            header = crate::pagenames::page(sub_name(sub)).to_string();
            let items = p.current_items();
            // the selected row's value takes effect after a restart (in the header: on the row 18 of the longer values leave the screen)
            if items.get(row) == Some(&Item::Preset) && m.waits_for_restart(Item::Preset) { header = crate::i18n::tr(crate::portmenu::RESTART_TO_APPLY).to_string(); }
            else if items.get(row).is_some_and(|it| m.waits_for_restart(*it)) { header = format!("{header} ({})", crate::i18n::tr("restart")); }
            let (music, fx) = (mem.u32(0x9ca854), mem.u32(0x9ca850));
            items.iter().map(|it| {
                let locked = p.recording && (p.locked)(*it);
                let value = match it {
                    _ if locked => crate::i18n::tr("locked while recording").to_string(),
                    // the volumes as the game's own Sound screen shows them (SP1: its bar strings by its own row formula)
                    Item::Music => volume_bars(Volume::Music, music as i32),
                    Item::Fx => volume_bars(Volume::Fx, fx as i32),
                    _ => m.value(*it, music, fx).unwrap_or_default(),
                };
                let mut value = crate::i18n::tr_value(&value);   // On / Off / the bars' "Off" in the game's language
                // after the value: after the label it ran into the value column (layout decision 2026-12-21)
                if game_mark(*it) && !locked { value.push(' '); value.push_str(crate::i18n::tr("(game)")); }
                let label = crate::pagenames::row(PortMenu::label(*it)).to_string();
                if !locked && matches!(it, Item::Music | Item::Fx) { Line::Bar(label, value) } else { Line::Row(label, value) }
            }).collect()
        }
    };
    all.push(Line::Return);
    Some(PageText { header, lines: all[first..first + shown].to_vec(), sel: row - first, more: (first > 0, first + shown < n) })
}
/// how many lines of a Settings page stand clear of the counters in the middle of this pause
fn pause_page_lines(mem: &Mem) -> usize {
    let g = mem.u32(0x52fd00);
    if g == 0 { return crate::settingspages::PAGE_LINES; }
    crate::settingspages::lines_above_counters(mem.u8(g + 0x100f7), mem.u8(g + 0x100f9))
}

/// the pause rows' lines among the frame's glyph records: five neighbouring lines about equally apart (12-18; Continue, Video,
/// Controls, Sound, Quit Game, the header above them). Another text of the game's may stand below or above (a level's name, a
/// question), so any five neighbours count, the topmost first; None when the frame has no such lines
pub(crate) fn pause_row_lines(recs: &[[u8; 8]]) -> Option<[i32; 5]> {
    let mut ys: Vec<i32> = recs.iter().map(|r| r[6] as i8 as i32).collect();
    ys.sort(); ys.dedup();
    ys.windows(5).find_map(|l| {
        // near-equal spacing (the level's pause rows, logged 2026-12-19: -45 -30 -15 0 14, gaps 15 15 15 14)
        let g: Vec<i32> = l.windows(2).map(|w| w[1] - w[0]).collect();
        let ok = g.iter().all(|d| (12..=18).contains(d)) && g.iter().max()? - g.iter().min()? <= 2;
        if ok { l.try_into().ok() } else { None }
    })
}

/// the pause menu's rows as the port shows them (2026-12-23): Continue, Settings in the game's letters on the next line, Quit Game on
/// the one after; the game's Video, Controls and Sound are not shown (they stand under Settings)
pub(crate) fn pause_three_rows(mem: &Mem, base: u32, recs: &mut Vec<[u8; 8]>, on_settings: bool, game_row: u8) {
    let Some(l) = pause_row_lines(recs) else { return };
    thread_local! { static WAS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
    let mut was = WAS.get();
    let col = pause_rows_arrange(recs, &l, on_settings, game_row, &mut was);
    WAS.set(was);
    recs.extend(game_glyphs(mem, base, crate::i18n::tr("Settings"), 0, true, l[1], col));
}

/// pause_three_rows' records part (pure, tested). On Settings the row the letters show selected takes an unselected row's colour. Which
/// row that is comes from the letters, not from the game's cursor: the step of a move draws the letters of before the move with the
/// cursor already on the new row (the game builds its text before its cursor moves), and a colour taken by the cursor lit Settings for
/// that step (2026-12-23). `was`: Settings was lit in the last drawn step; it stays so
/// until the letters show the game's new row. Returns the Settings row's colour
pub(crate) fn pause_rows_arrange(recs: &mut Vec<[u8; 8]>, l: &[i32; 5], on_settings: bool, game_row: u8, was: &mut bool) -> u8 {
    let y = |r: &[u8; 8]| r[6] as i8 as i32;
    let c: Vec<u8> = l.iter().map(|&at| recs.iter().find(|r| y(r) == at).map_or(0, |r| r[7])).collect();
    let lit = (0..5).find(|&i| c.iter().filter(|&&x| x == c[i]).count() == 1);
    let sel = lit.map_or(0, |i| c[i]);
    let plain = lit.map_or(c[0], |i| c[(i + 1) % 5]);
    // a row that is not shown has the light (the game's cursor on its way back from Controls): it is Settings'
    let show = on_settings || lit.is_some_and(|i| (1..4).contains(&i)) || (*was && lit.is_some_and(|i| i != game_row as usize));
    *was = show;
    recs.retain(|r| !l[1..4].contains(&y(r)));
    for r in recs.iter_mut() {
        let at = y(r);
        if show && lit.is_some_and(|i| at == l[i]) { r[7] = plain; }
        if at == l[4] { r[6] = (l[2] as i8) as u8; }
    }
    if show { sel } else { plain }
}

/// TEXTLOG=1 (diagnostic): who draws the letters of the text pass, per scene file, once per change
fn text_log(mem: &Mem, who: &'static str) {
    if sim::env_var!("TEXTLOG").is_err() || mem.i32(0x4b39a8) <= 0 { return; }
    thread_local! { static LAST: std::cell::RefCell<(String, &'static str)> = const { std::cell::RefCell::new((String::new(), "")) }; }
    let now = (LOADING_FILE.lock().unwrap().clone(), who);
    LAST.with(|l| if *l.borrow() != now {
        eprintln!("TEXTPASS {} {} by {who}, step {}, in a load {}", now.0, mem.i32(0x4b39a8), crate::sdlwin::STEP.load(std::sync::atomic::Ordering::Relaxed), sim::gen::CALLS.with(|c| c.borrow().contains(&0x42e7a0)));
        *l.borrow_mut() = now;
    });
}

/// 0x44cfa0(buf) on the title: the letters go to the overlay, the rest is drawn by the game; false = not handled
/// The title looks at the PlayStation's memory card before it shows the saved games. The PC answers at once, but the page with its one row, "Continue",
/// stands there for as long as the button is held, and "Accessing memory card" for a step after: Modern shows neither. Every other page about the card
/// has something to say and stays.
fn looks_at_card(mem: &Mem) -> bool {
    const PAGE: u32 = 0x4b227b;
    const CARD: u8 = 1;
    /// waits for the button to be let go of; the card is asked and answers within one step, so that CARD itself may never be seen here
    const GREETING: u8 = 21;
    // its letters are built before it gives way to the next page in the same step, so they are there for one frame more
    thread_local! { static LAST: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) }; }
    let step = crate::sdlwin::STEP.load(std::sync::atomic::Ordering::Relaxed);
    if title_on(mem) && matches!(mem.u8(PAGE), CARD | GREETING) { LAST.set(Some(step)); }
    title_on(mem) && LAST.get().is_some_and(|last| step.wrapping_sub(last) <= 1)
}
#[cfg(test)]
#[test]
fn the_page_about_the_card_is_not_shown() {
    use std::sync::atomic::Ordering::Relaxed;
    let _one = crate::menumode::ONE_TEST.lock().unwrap_or_else(|e| e.into_inner());
    let (step, loaded) = (crate::sdlwin::STEP.load(Relaxed), TITLE_LOADED.swap(true, Relaxed));
    let mut m = Mem::default(); m.add(0x4b2200, vec![0; 0x100]);
    let mut at = |page: u8, n: u32| { m.set_u8(0x4b227b, page); crate::sdlwin::STEP.store(n, Relaxed); looks_at_card(&m) };
    // Start is not pressed yet; the button is held, held, the card has answered in the step of letting go (its letters are up), the saved games
    let at_once = [at(0, 500), at(21, 501), at(21, 502), at(14, 503), at(14, 504)];
    // the card takes a step to answer; then a page with a message
    let later = [at(21, 600), at(1, 601), at(14, 602), at(14, 603), at(4, 604)];
    crate::sdlwin::STEP.store(step, Relaxed); TITLE_LOADED.store(loaded, Relaxed);
    assert_eq!(at_once, [false, true, true, true, false], "the card answers at once");
    assert_eq!(later, [true, true, true, false, false], "no card is a message and stays");
}
/// Modern's title asks for Start instead of Enter while a controller is in use: the letters to draw in place of the game's `letters`, on their line and in
/// their colour. None: the game's own stay.
fn press_start(mem: &Mem, base: u32, letters: &[[u8; 8]]) -> Option<Vec<[u8; 8]>> {
    const PAGE: u32 = 0x4b227b;
    // going back to this page the letters of the page before are there for one frame more
    thread_local! { static SINCE: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) }; }
    let step = crate::sdlwin::STEP.load(std::sync::atomic::Ordering::Relaxed);
    if !(title_on(mem) && mem.u8(PAGE) == 0) { SINCE.set(None); return None; }
    if SINCE.get().is_none() { SINCE.set(Some(step)); }
    let first = letters.first()?;
    if SINCE.get() == Some(step) || letters.iter().any(|l| l[6] != first[6]) || !crate::padglyph::pad_in_use() { return None; }
    let word = game_glyphs(mem, base, crate::i18n::tr("PRESS START"), 0, true, first[6] as i8 as i32, first[7]);
    (!word.is_empty()).then_some(word)
}
#[cfg(test)]
#[test]
fn the_title_asks_a_controller_for_start() {
    use std::sync::atomic::Ordering::Relaxed;
    let _one = crate::menumode::ONE_TEST.lock().unwrap_or_else(|e| e.into_inner());
    let (step, loaded, device, lang) = (crate::sdlwin::STEP.load(Relaxed), TITLE_LOADED.swap(true, Relaxed), crate::sdlwin::last_device(), crate::i18n::lang());
    let base = 0x100000u32;
    let mut m = Mem::default(); m.add(0x4b2200, vec![0; 0x100]); m.add(0x4efb00, vec![0; 0x100]); m.set_f32(0x4efb88, 1.0);
    // a font with every letter: glyph and advance
    let mut table = vec![0u8; 0x200];
    for c in b'A'..=b'Z' { table[c as usize] = c - b'A' + 1; table[0x100 + c as usize] = 6; }
    m.add(0x4ae3a8, table);
    let enter = game_glyphs(&m, base, "PRESS ENTER", 0, true, 40, 1);
    let two_lines = [enter.clone(), game_glyphs(&m, base, "BACK", 0, true, 60, 1)].concat();
    let mut at = |page: u8, n: u32, pad: u8, letters: &[[u8; 8]]| { m.set_u8(0x4b227b, page); crate::sdlwin::STEP.store(n, Relaxed); crate::sdlwin::LAST_DEVICE.store(pad, Relaxed); press_start(&m, base, letters) };
    crate::i18n::set_lang(0);
    // another page; its letters are still there in the step that comes back; then the word, dark for a moment, with the keyboard, a page of two lines
    let seen = [at(14, 10, 2, &enter), at(0, 11, 2, &enter), at(0, 12, 2, &enter), at(0, 13, 2, &[]), at(0, 14, 0, &enter), at(0, 15, 2, &two_lines), at(0, 16, 1, &enter)];
    let in_all: Vec<usize> = (0..6).map(|l| { crate::i18n::set_lang(l); at(0, 17, 2, &enter).map_or(0, |w| w.len()) }).collect();
    crate::sdlwin::STEP.store(step, Relaxed); TITLE_LOADED.store(loaded, Relaxed); crate::sdlwin::LAST_DEVICE.store(device, Relaxed); crate::i18n::set_lang(lang);
    let start = game_glyphs(&m, base, "PRESS START", 0, true, 40, 1);
    assert_eq!(start.len(), 10);
    assert_eq!(seen, [None, None, Some(start.clone()), None, None, None, Some(start)]);
    assert!(in_all.iter().all(|&n| n >= 10), "a word in every language: {in_all:?}");
}
pub fn title_render_text(h: &mut RenderHost, mem: &mut Mem, buf: u32) -> bool {
    if let Some(r) = pause_render_text(mem, buf) { text_log(mem, "pause"); return r; }
    if let Some(r) = level_render_text(mem, buf) { text_log(mem, "ours"); return r; }
    text_log(mem, if title_on(mem) { "title" } else { "GAME" });
    if title_on(mem) && mem.i32(0x4b39a8) > 0 { TITLE_TEXT.set(Some(crate::sdlwin::STEP.load(std::sync::atomic::Ordering::Relaxed))); }
    // Original's title under the open Settings: the page is drawn as on Modern's title, the closed one is the game's own
    let ours = title_on(mem) && original_title() && is_open();
    let v2 = title_v2() || ours;
    // the widescreen pass prepares the same frame again on a copy: it only filters the letters out; the step's own pass
    // publishes the words (fix 2026-11-25: they flickered)
    let publish = true;
    let base = FONT_BASE.with(|f| f.get());
    // the letters go to the overlay only with the port font; the title's layout (panel, Settings row) also with the
    // game's own letters, which then stay in the game's list
    // phase A: Modern's title is the game's own letters, nearest-scaled (Coordinator 2026-12-18), whatever font_menus says
    // (in a level the pause menu's style decides: a Custom file of 0.3.x keeps the port font for its texts)
    // (a change from Original to Modern waits for the end of this pause: until then the game's own letters)
    let own_letters = if title_on(mem) || crate::menumode::old_recording() { v2 || (title_on(mem) && crate::menumode::title_change_waits()) } else { pause_v2() || crate::menumode::pause_change_waits() };
    let font = font_on(title_on(mem)) && !own_letters;
    let layout = (title_on(mem) && layout_on()) || ours;
    if !(font || layout) || base == 0 { if publish { if original_title() { crate::menudraw::set_title_frame(None); } crate::menudraw::set_title_lines(None); crate::menudraw::set_title_panel(None); crate::menudraw::set_title_glyphs(None); } return false; }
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
        let ch = title_letter(crate::padglyph::marked(mem, e), p, base, idx, &rev);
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
    // the title's two menus on the pause menu's panel (2026-11-27; advisor: same panel, words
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
            // Load / New / Quit (2026-11-30; the front end need not match the original): the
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
            // TITLELAT=1 (diagnostics, 2026-11-30: when the words answer a press): per main-loop call the word the game lights and
            // the one the overlay shows as selected
            if sim::env_var!("TITLELAT").is_ok() {
                eprintln!("TITLELAT call {} lit {:?} shown {:?}", crate::sdlwin::STEP.load(std::sync::atomic::Ordering::Relaxed), lit, l.as_ref().map(|x| x.1.clone()));
            }
        });
        // (2026-11-30): the words stay where the game puts them; the frame is placed around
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
    // (not on Original's title: its rows and its input stay the game's, also after the page over them has closed)
    let mut extra = if publish && layout && !ours { title_settings_row(&mut words, &roles, dy) } else { None };
    // the game's own letters (FontMenus off, 2026-12-01): the port's own
    // words of the panel are laid out in the game's sprite font too, as more glyph records for its drawer: the Settings
    // row (as Start / Go back: lit by the selection, blinking as the game's lit words, lit 9 / unlit 11 steps), the
    // description and the Select / Back labels (their button icons stay the overlay's)
    let game_words = !font && kind != 0;
    crate::menudraw::set_title_game_letters(game_words);
    if !game_words { crate::menudraw::set_title_hint_x(None); }
    if publish {
        // not under the title's own style: the overlay runs on another thread and drew the panel's line and icons when it caught the
        // moment between this and the reset below (2026-12-23)
        if kind == 0 || v2 { crate::menudraw::set_title_panel(None); } else {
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
    // phase A (title_input_v2, draw-only; Coordinator (A) 2026-12-18): the game's drawer never runs on the port's records, the
    // game draws its own text as in Original (memory equal by construction), its glyphs are not drawn (PAUSE_HIDE, render
    // only) and the overlay draws the port's rows
    if v2 {
        // TITLELOG: the glyph entries the title's words use (the game-font drawer's source: +6/+10 texture, +8/+9 u/v, +0xc/+0xe size)
        if sim::env_var!("TITLELOG").is_ok() && n > 0 {
            thread_local! { static ONCE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
            if !ONCE.with(|o| o.replace(true)) {
                for k in 0..n.min(6) { let p = mem.u32(buf + 8 * k); if p != 0 {
                    eprintln!("[titleglyph] entry {p:#x}: +6 {:#x} +8 u {} +9 v {} +a {:#x} +c w {} +e h {}", mem.u16(p + 6), mem.u8(p + 8), mem.u8(p + 9), mem.u16(p + 10), mem.i16(p + 0xc), mem.i16(p + 0xe)); } }
            }
        }
        // the original style (2026-12-18;
        // the restyle's frame, description and hint row dropped): the game's own records at their
        // own places and colours, plus the port's Settings row between Start and Go back, drawn by the overlay from the game's glyph
        // textures; the game's panel stays the game's (no restyle panel); nothing written to game memory
        let (sxg, syg, sk) = (f32::from_bits(mem.u32(0x4efb7c)), f32::from_bits(mem.u32(0x4efb80)), f32::from_bits(mem.u32(0x4efb84)));
        let to_glyph = |rec: &[u8; 8], col: u8| -> Option<crate::menudraw::GameGlyph> {
            let p = u32::from_le_bytes([rec[0], rec[1], rec[2], rec[3]]);
            if p == 0 || sxg == 0.0 || syg == 0.0 { return None; }
            // placed as the game's GL text submit does (game_quad: corners truncated toward zero; the phase A title had the same
            // float placement, 12.8 k = 1 check 2026-12-20)
            let (qx, qy, qw, qh) = game_quad(i16::from_le_bytes([rec[4], rec[5]]) as i32, rec[6] as i8 as i32, mem.i16(p + 0xc) as i32, mem.i16(p + 0xe) as i32, sxg, syg, sk);
            Some(crate::menudraw::GameGlyph { tex: mem.u16(p + 10) as u32, x: qx, y: qy,
                w: qw, h: qh, col, plain: false })
        };
        let on_settings = TROW.with(|t| t.get()) == Some(1);
        // the Settings row blinks in the game's own phase (var 0x25 alternates the selected row with 4, the dark phase)
        let blink = (mem.u8(0x4b2260 + 0x25) != 4) as u8;
        // the open Settings (2026-12-23): the page instead of the game's words, in the frame the overlay draws taller
        let page = MENU.with(|m| { let m = m.borrow(); if !m.open { return None; }
            let page = settings_page_text(&m, mem)?;
            // the game's own Go back records, which carry its word in the game's language
            let back: Vec<[u8; 8]> = roles.iter().position(|x| *x == "goback").map_or(Vec::new(), |gb| (0..n)
                .map(|k| std::array::from_fn(|i| mem.u8(buf + 8 * k + i as u32)))
                .filter(|r: &[u8; 8]| { let x = i16::from_le_bytes([r[4], r[5]]) as i32; u32::from_le_bytes([r[0], r[1], r[2], r[3]]) != 0 && r[6] as i8 as i32 == words[gb].2 && x >= words[gb].0 && x < words[gb].1 }).collect());
            Some((crate::settingspages::title_records(mem, base, &page, &back, blink != 0), crate::settingspages::title_frame_bottom(page.lines.len()),
                crate::settingspages::marks(&page, crate::settingspages::TITLE_MARK_X, crate::settingspages::TITLE_ROW0_Y, crate::settingspages::TITLE_ROW_STEP)))
        });
        if publish { crate::menudraw::set_title_frame(page.as_ref().map(|p| p.1)); }
        let n = if page.is_some() || looks_at_card(mem) { 0 } else { n };
        let mut gq = Vec::new();
        if let Some((recs, _, marks)) = &page { for rec in recs { gq.extend(to_glyph(rec, rec[7])); } if sxg != 0.0 && syg != 0.0 { gq.extend(scroll_marks(marks, sxg, syg, sk)); } }
        let mut recs: Vec<[u8; 8]> = (0..n).map(|k| std::array::from_fn(|i| mem.u8(buf + 8 * k + i as u32))).collect();
        if let (false, Some(word)) = (ours, press_start(mem, base, &recs)) { recs = word; }
        for rec in recs {
            // on Settings the game's own selection (its blinking word) shows unlit, as the port's row has the selection
            let col = if on_settings && rec[7] == 1 { 0 } else { rec[7] };
            gq.extend(to_glyph(&rec, col));
        }
        let pos = |r: &str| roles.iter().position(|x| *x == r);
        if let (true, Some(st), Some(gb)) = (page.is_none() && TROW.with(|t| t.get()).is_some(), pos("start"), pos("goback")) {
            let y = (words[st].2 + words[gb].2) / 2;
            for rec in game_glyphs(mem, base, crate::i18n::tr("Settings"), 0, true, y, if on_settings { blink } else { 0 }) { gq.extend(to_glyph(&rec, rec[7])); }
        }
        // the plaque is the game's own, in the scene (glhost / bbgpu keep its depth under phase A; its uv shows the whole art)
        if publish {
            crate::menudraw::set_title_panel(None);
            crate::menudraw::set_title_hint_x(None);
            // an empty line list keeps the overlay's title pass running (it draws the plaque and the glyphs)
            crate::menudraw::set_title_lines(if gq.is_empty() && kind == 0 { None } else { Some(Vec::new()) });
            crate::menudraw::set_title_glyphs(if gq.is_empty() { None } else { Some(gq) });
        }
        PAUSE_HIDE.store(true, std::sync::atomic::Ordering::Relaxed);
        return false;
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
    // the parity runner's menu flag (2026-12-07): the game's text drawing was replaced in this frame (whatever the overlay's
    // alpha: the game memory differs from here on), taken by the next step record (sim::stephash_port)
    if n > 0 && sim::stephash_port::active() {   // the parity runner only (advisor 2026-12-09: no per-frame work in a player build)
        sim::stephash_port::note_menu_draw();
        // the reduced video gate's port box (DM 2026-12-07): the frame box (sim::stephash::frame_box, the original's chain)
        // of the game's own records and of those drawn here instead, in the frame rframe renders from this state
        let f = |a: u32| f32::from_bits(mem.u32(a)) as f64;
        let recs: Vec<(f64, f64, f64, f64)> = saved.chunks(8).take(n as usize).map(|r| r.to_vec()).chain(keep.iter().map(|r| r.to_vec()))
            .filter_map(|r| { let p = u32::from_le_bytes([r[0], r[1], r[2], r[3]]); (p != 0).then(|| (i16::from_le_bytes([r[4], r[5]]) as f64, r[6] as i8 as f64, mem.i16(p + 0xc) as f64, mem.i16(p + 0xe) as f64)) })
            .collect();
        if let Some(b) = sim::stephash::frame_box(&recs, (f(0x4efb7c), f(0x4efb80), f(0x4efb84)), (mem.i32(0x467748) as f64, mem.i32(0x46774c) as f64)) { sim::stephash_port::note_menu_rect(b); }
    }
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

/// the character of a title text record, 0 = not a letter: a record outside the font, a controller glyph, or one the button icons
/// replace (their wide key caps hide a spacing letter; rc5 review)
fn title_letter(marked: bool, p: u32, base: u32, idx: u32, rev: &[u8; 256]) -> u8 {
    if marked || p < base || (p - base) % 0x10 != 0 || idx >= 256 || (0x67..=0x6e).contains(&idx) { 0 } else { rev[idx as usize] }
}
#[test]
fn title_letter_skips_marked_records() {
    let mut rev = [0u8; 256]; rev[3] = b'W'; rev[0x68] = b'x';
    assert_eq!(title_letter(false, 0x1020, 0x1000, 3, &rev), b'W');
    assert_eq!(title_letter(true, 0x1020, 0x1000, 3, &rev), 0);
    assert_eq!(title_letter(false, 0x1021, 0x1000, 3, &rev), 0);
    assert_eq!(title_letter(false, 0xff0, 0x1000, 3, &rev), 0);
    assert_eq!(title_letter(false, 0x1670, 0x1000, 0x68, &rev), 0);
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
pub fn game_text_width(mem: &Mem, text: &str) -> i32 {
    let scale = f32::from_bits(mem.u32(0x4efb88)) as f64;
    let adv = |c: u32| ((33..=255).contains(&c) && mem.u8(0x4ae3a8 + c) != 0).then(|| mem.u8(0x4ae3a8 + 0x100 + c) as f64);
    text.chars().fold(0i32, |w, c| if c == ' ' { w + 6 } else {
        adv(c as u32).or_else(|| plain_letter(c).and_then(|p| adv(p as u32))).map_or(w, |a| (w as f64 + a * scale).trunc() as i32) })
}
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
    let mut cx = if centre { x - game_text_width(mem, text) / 2 } else { x };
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
    /// port-owned Mem regions stay out of the game stack's reach (2026-12-03: the text slots at 0x7ffe0000 lay inside
    /// 0x4124b0's frame). Measured over the reference replays (LS01, L01A, Original + Modern) and the demos D74-D77
    /// (STACKLOW): the deepest stack byte is 0x7ffdcd30 (0x4124b0, 0x232d0 bytes below SP 0x80000000); reserved here
    /// with a wide margin: [0x7f000000, 0x80000000). The other port regions: the loader heap loadio::HEAP_BASE +
    /// HEAP_SIZE (128 MB since 2026-12-04), the DirectSound memory loadio::DS_BASE + DS_SIZE, the actor pool and these text slots; they must not overlap each other either.
    #[test]
    fn port_regions_clear_of_the_stack() {
        const STACK: std::ops::Range<u64> = 0x7f00_0000..0x8000_0000;
        let regions: [(&str, u64, u64); 4] = [
            ("text slots", super::SCRATCH as u64, 0x10000),
            ("actor pool", sim::game::far_things::STORE as u64, sim::game::far_things::STORE_PLACES as u64 * 0xb8),
            ("loader heap", crate::loadio::HEAP_BASE as u64, crate::loadio::HEAP_SIZE as u64),
            ("DirectSound memory", crate::loadio::DS_BASE as u64, crate::loadio::DS_SIZE as u64),
        ];
        for (name, base, len) in regions {
            assert!(base + len <= STACK.start || base >= STACK.end, "{name} {base:#x}..{:#x} overlaps the stack reserve", base + len);
        }
        for (i, &(n1, b1, l1)) in regions.iter().enumerate() {
            for &(n2, b2, l2) in &regions[i + 1..] { assert!(b1 + l1 <= b2 || b2 + l2 <= b1, "{n1} and {n2} overlap"); }
        }
        assert!(super::SLOTS * super::SLOT <= 0x10000);
    }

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
        // Start / Go back and in English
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
    fn pause_rows_and_the_settings_row() {
        // a glyph table with 'S' 'e' 't' 'i' 'n' 'g' 's' (all glyph 1, advance 6) and the font scale
        let mut m = Mem::default();
        let base = 0x100000u32;
        let mut table = vec![0u8; 0x200];
        for c in "Setings".bytes() { table[c as usize] = 1; table[0x100 + c as usize] = 6; }
        m.add(0x4ae3a8, table);
        m.add(base, vec![0; 0x40]);
        m.add(0x4efb88, 1.0f32.to_bits().to_le_bytes().to_vec());
        let rec = |y: i32, col: u8| -> [u8; 8] { let mut r = [0u8; 8]; r[..4].copy_from_slice(&(base + 0x10).to_le_bytes()); r[6] = (y as i8) as u8; r[7] = col; r };
        // header at -40 (yellow 1), rows -20 .. 32 thirteen apart: Continue, Video, Controls, Sound (selected, white 0), Quit (blue 3)
        let mk = || vec![rec(-40, 1), rec(-20, 3), rec(-7, 3), rec(6, 3), rec(19, 0), rec(19, 0), rec(32, 3)];
        assert_eq!(pause_row_lines(&mk()), Some([-20, -7, 6, 19, 32]));
        assert_eq!(pause_row_lines(&[rec(-20, 3), rec(-7, 3), rec(10, 3), rec(19, 0), rec(32, 3)]), None, "uneven spacing: another screen");
        // the level's real layout (logged 2026-12-19): header -66, rows -45 -30 -15 0 14; Quit moves down 15, Settings at 14
        let real = || vec![rec(-66, 1), rec(-45, 3), rec(-30, 3), rec(-15, 3), rec(0, 0), rec(14, 3)];
        assert_eq!(pause_row_lines(&real()), Some([-45, -30, -15, 0, 14]));
        // a level's name below the rows, or a line far above: the same rows
        for y in [70, 45, -100] { let mut v = real(); v.push(rec(y, 0)); assert_eq!(pause_row_lines(&v), Some([-45, -30, -15, 0, 14]), "a text at {y}"); }
        assert_eq!(pause_row_lines(&[rec(-20, 3), rec(-7, 3)]), None, "too few lines");
        // three rows: Continue stays, Settings in the game's letters on the second line, Quit Game on the third; header and other texts as they are
        let mut v = real(); v[4][7] = 3; v[1][7] = 0; v.push(rec(70, 2)); pause_three_rows(&m, base, &mut v, true, 0);
        let y = |r: &[u8; 8]| r[6] as i8 as i32;
        assert_eq!(v[..4].iter().map(|r| (y(r), r[7])).collect::<Vec<_>>(), [(-66, 1), (-45, 3), (-15, 3), (70, 2)]);
        assert_eq!(v.len(), 12, "Settings: 8 glyphs");
        assert!(v[4..].iter().all(|r| y(r) == -30 && r[7] == 0), "Settings selected in the game's phase");
        // another screen (no row layout): nothing changes
        let mut w = vec![rec(-20, 3), rec(0, 3)]; pause_three_rows(&m, base, &mut w, true, 3);
        assert_eq!(w, vec![rec(-20, 3), rec(0, 3)]);
    }
    #[test]
    fn the_pause_keeps_its_three_rows_while_it_closes() {
        use sim::features::{on, set, Feature};
        let _one = crate::menumode::ONE_TEST.lock().unwrap_or_else(|e| e.into_inner());
        let was = [Feature::PauseInputV2, Feature::PortPauseMenu].map(|f| (f, on(f)));
        was.iter().for_each(|&(f, _)| set(f, true));
        let (base, buf) = (0x100000u32, 0x110000u32);
        let mut m = Mem::default();
        let mut table = vec![0u8; 0x200];
        for c in "Setings".bytes() { table[c as usize] = 1; table[0x100 + c as usize] = 6; }
        m.add(0x4ae3a8, table); m.add(base, vec![0; 0x40]); m.add(buf, vec![0; 0x100]); m.add(0x4b1800, vec![0; 0x2800]); m.add(0x4efb00, vec![0; 0x100]); m.add(0x9ca800, vec![0; 0x100]);
        for a in [0x4efb7c, 0x4efb80, 0x4efb84, 0x4efb88] { m.set_f32(a, 1.0); }
        // the game's five rows, Continue chosen
        for (k, y) in [-45i32, -30, -15, 0, 14].into_iter().enumerate() {
            let e = buf + 8 * k as u32;
            m.set_u32(e, base + 0x10); m.set_u8(e + 6, y as i8 as u8); m.set_u8(e + 7, if k == 0 { 0 } else { 3 });
        }
        m.set_i32(0x4b39a8, 5);
        super::FONT_BASE.with(|f| f.set(base)); super::HIDE_TEXT.store(false, std::sync::atomic::Ordering::Relaxed);
        let step = &crate::sdlwin::STEP; let began = step.load(std::sync::atomic::Ordering::Relaxed);
        // Continue, the word Settings, Quit; another number: the game's five rows, as a level's text is drawn
        let mut drawn = |state: u8, at: u32| { m.set_u8(0x4b226c, state); step.store(at, std::sync::atomic::Ordering::Relaxed);
            super::pause_render_text(&m, buf).map(|_| crate::menudraw::title_glyphs().map_or(0, |g| g.len())) };
        let seen = [drawn(1, 100), drawn(2, 101), drawn(2, 102), drawn(0, 102), drawn(0, 103), drawn(0, 104)];
        // our page has closed in this step: the flag still says that the text is hidden, the rows are there all the same
        super::HIDE_TEXT.store(true, std::sync::atomic::Ordering::Relaxed);
        let back = drawn(1, 200);
        super::HIDE_TEXT.store(false, std::sync::atomic::Ordering::Relaxed);
        step.store(began, std::sync::atomic::Ordering::Relaxed); crate::menudraw::set_title_glyphs(None); crate::menudraw::set_title_lines(None);
        super::FONT_BASE.with(|f| f.set(0)); was.iter().for_each(|&(f, v)| set(f, v));
        assert_eq!(seen, [Some(10), Some(10), Some(10), Some(10), Some(10), None], "open, closing, closing, closed in this step, the step after, a level again");
        assert_eq!(back, Some(10), "back from our page");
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

// The title's Start / Go back list gets a middle row, Settings (2026-11-25, as the PS1 had Controller
// Configuration there): the original list keeps its own cursor (Start or Go back, its selected word is yellow); the
// port's row lies between them. While Settings is selected the original cursor stays where it was and the port takes the
// input; moving on lets the press through only when the original has to move too.
thread_local! {
    static TROW: std::cell::Cell<Option<u8>> = const { std::cell::Cell::new(None) };   // 0 Start, 1 Settings, 2 Go back
    // the game's own row (0 Start, 2 Go back) as the port moved it: every Up / Down the port lets through or injects
    // (2026-11-30: wrap from last to first, react at once); None until the menu shows
    static GROW: std::cell::Cell<Option<u8>> = const { std::cell::Cell::new(None) };
    // presses the port gives the game this poll (legacy title input: active-low bits cleared in the packet once)
    static INJECT: std::cell::Cell<u16> = const { std::cell::Cell::new(0) };
    static TORIG: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
    static TSTEP: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };   // the step of the last poll with the rows up
    static TPREV: std::cell::Cell<u16> = const { std::cell::Cell::new(0xffff) };
    static TKEYS: std::cell::Cell<u16> = const { std::cell::Cell::new(0) };
    static THELD: std::cell::Cell<u16> = const { std::cell::Cell::new(0) };   // passed-through bits still held (active high)
    static TFED: std::cell::Cell<(u16, u16)> = const { std::cell::Cell::new((0, 0)) };   // (the raw press, the bits fed for it)
    static TITLE_MENU: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// the title menu's last lit word (menu kind 1 save files / 2 Start-Go back, text): the game blinks the selection
    static TLIT: std::cell::RefCell<Option<(u8, String)>> = const { std::cell::RefCell::new(None) };
}
/// the restyled words of this step: the Start / Go back screen gets the Settings row (and loses its selection while it is on it)
fn title_settings_row(words: &mut Vec<(i32, i32, i32, u8, String)>, roles: &[&'static str], dy: i32) -> Option<String> {
    let find = |_w: &Vec<(i32, i32, i32, u8, String)>, t: &str| roles.iter().position(|r| *r == t);
    if sim::env_var!("TITLELOG").is_ok() { thread_local! { static L: std::cell::RefCell<String> = Default::default(); } let k = format!("{:?}", words.iter().map(|w| (&w.4, w.3)).collect::<Vec<_>>()); L.with(|l| if *l.borrow() != k { eprintln!("[titlewords] {k}"); *l.borrow_mut() = k; }); }
    let (Some(st), Some(gb)) = (find(words, "start"), find(words, "goback")) else {
        if !title_v2() { TROW.with(|t| t.set(None)); GROW.with(|g| g.set(None)); }
        return None
    };
    // phase A: the rows are up when the step path says so (title_rows_up); the drawing only reads the state. Before phase A
    // (title_input_v2 off: recordings up to settings_version 2) the drawer set them
    let v2_row = TROW.with(|t| t.get());
    if title_v2() && v2_row.is_none() { return None; }
    // the selected word blinks (colour 1 / 0 every step): the original row changes only when one of them is lit
    let blink = if words[gb].3 == 1 { 2 } else if words[st].3 == 1 { 0 } else { TORIG.with(|o| o.get()) };
    // the game's row as the port moved it (instant); the blinking word only before the first move
    let orig = if title_v2() { GROW.with(|g| g.get()).unwrap_or(blink) } else {
        let o = GROW.with(|g| { if g.get().is_none() { g.set(Some(blink)); } g.get().unwrap_or(blink) });
        TORIG.with(|x| x.set(o));
        o
    };
    words[st].3 = (orig == 0) as u8;
    words[gb].3 = (orig == 2) as u8;
    let row = match v2_row { Some(r) if title_v2() => r, _ => TROW.with(|t| { let r = match t.get() { Some(1) => 1, _ => orig }; t.set(Some(r)); r }) };
    if row == 1 { words[st].3 = 0; words[gb].3 = 0; }
    Some(format!(">CC0 >CY{} >CP{} {} >W1 ", -68 + dy, if row == 1 { 1 } else { 0 }, crate::i18n::tr("Settings")))
}
/// no title row, no held or fed press
pub fn title_rows_clear() { TROW.set(None); GROW.set(None); TORIG.set(0); THELD.set(0); TFED.set((0, 0)); INJECT.set(0); }
/// the bits held since before the rows came up; a press new on that poll is decided by the port's rows (it reached the game as well: two
/// rows for one press; review 2026-12-23). Recordings made before keep it
fn held_before(down: u16, prev: u16, old: bool) -> u16 { if old { down } else { down & !prev } }
/// one poll, before title_decide: the port's row and the game row it expects, tied to the game's own row `game` (None = the rows are
/// not up). As they come up the port takes the game's row, never one it remembers; after that the pause rows' rule holds: the
/// game's cursor is where the port's moves put it, or the port goes to it. A fed move shows in the game's row at the next poll
/// (trace 2026-12-23); polls of a load run no step and tell nothing. `held` = the bits down on this poll (active high). `old` = a replay of a recording
/// made before the rule (menumode::old_recording): its row is taken at the opening only, as when it was recorded
fn title_follow(game: Option<u8>, step: u32, held: u16, old: bool) {
    let stepped = TSTEP.replace(step) != step;
    let Some(g) = game else { TROW.set(None); GROW.set(None); return };
    TORIG.set(g);
    if let (Some(row), Some(exp)) = (TROW.get(), GROW.get()) {
        if stepped && !old { let (row, exp) = crate::pausefeed::follow(row, exp, g, |g| g); TROW.set(Some(row)); GROW.set(Some(exp)); }
    } else {
        TROW.set(Some(g)); GROW.set(Some(g));
        // what is held as the rows come up keeps reaching the game until released (the game's own edge logic keeps it
        // from choosing; cutting it showed the game a release four polls early, t2 runs 2026-12-18)
        THELD.set(held);
    }
}
/// the Settings pages of this build (12.7), opened on their list
fn settings_pages() -> crate::settingspages::Pages {
    let b = crate::settingspages::Build { europe: crate::langscreen::europe(), ps1_extras: cfg!(feature = "ps1-extras"), release: sim::RELEASE, english_game: crate::i18n::lang() == 0 };
    // a recording made before 0.4.2 has the Preset on the Graphics page, as its presses were made
    crate::settingspages::Pages { preset_first: original_pages(), ..crate::settingspages::Pages::new(b, crate::env_rec_path("PADREC").is_ok(), crate::settingspages::locked_while_recording) }
}
/// the title's Settings as pages in the title's own frame (2026-12-23); a recording made before them keeps the tabbed menu its
/// inputs were made for
fn title_pages_on() -> bool { (title_v2() && !crate::menumode::old_recording()) || original_title() }
/// Settings over the title; closing returns there
fn open_settings_on_title(mem: &mut Mem) {
    let cur = mem.u16(0x4b31c2);
    let st = crate::settings::saves_dir().map(|d| crate::settings::PortSettings::load(&d)).unwrap_or_else(crate::settings::PortSettings::fresh);
    let full = crate::sdlwin::is_fullscreen();
    let (lay, ont) = layout_state(mem);
    MENU.with(|m| { let mut m = m.borrow_mut(); m.open_pause(st, full); fill_display(&mut m); m.layout = lay; m.on_title = ont; m.fog_distance = mem.u32(0x9ca83c).min(2) as u8; m.tab = 1; if title_pages_on() { m.set_pages(settings_pages()); } });
    TITLE_MENU.with(|t| t.set(true));
    PREV.with(|p| p.set(cur));
    SWALLOW.with(|w| w.set(w.get() | 0x4008));
    OPENED_THIS_POLL.with(|o| o.set(true));   // review 2026-12-21 finding 4: a held Cross confirmed row 0 of the Video tab
    eprintln!("[portmenu] settings from the title");
}
/// With menus of our own the row stands in the menu itself (sim's menus::title): it is offered here while the page is up, the drawing learns
/// which row the menu stands on, and the page opens when it was chosen. The game's own words are left alone
fn title_row_of_ours(h: &mut RenderHost, mem: &mut Mem) {
    let game = title_rows_up(mem);
    let Some(settings) = h.menus.as_mut().map(|m| &mut m.title_settings) else { return };
    settings.offer(game.is_some());
    let (row, chosen) = (if settings.row() == Some(true) { Some(1) } else { game }, settings.take());
    TROW.set(row); GROW.set(game); THELD.set(0); TFED.set((0, 0));
    TPREV.set(mem.u16(0x4b31c2)); TKEYS.set(mem.u16(0x4b18d0));
    if chosen { open_settings_on_title(mem); }
}
/// the title's input for the Settings row (before the game reads the packet); true = the port took it
fn title_input(h: &mut RenderHost, mem: &mut Mem) {
    // back from the original controller-configuration screen (2026-11-26):
    // it runs while script var 0x1b == 0x12; when the var leaves 0x12 the port menu
    // reopens on Controls / Button layout with the chosen configuration
    if CFG_SCREEN.with(|c| c.get()) {
        if mem.u8(0x4b2260 + 0x1b) != 0x12 {
            CFG_SCREEN.with(|c| c.set(false));
            let s = crate::settings::saves_dir().map(|d| crate::settings::PortSettings::load(&d)).unwrap_or_else(crate::settings::PortSettings::fresh);
            let full = crate::sdlwin::is_fullscreen();
            let (lay, ont) = layout_state(mem);
            MENU.with(|m| { let mut m = m.borrow_mut(); m.open_pause(s, full); fill_display(&mut m); m.layout = lay; m.on_title = ont; m.fog_distance = mem.u32(0x9ca83c).min(2) as u8; m.go_to(crate::portmenu::Item::ButtonLayout);
                if title_pages_on() { let mut p = settings_pages(); p.go_to(crate::portmenu::Item::ButtonLayout); m.set_pages(p); } });
            TITLE_MENU.with(|t| t.set(true));
            PREV.with(|p| p.set(mem.u16(0x4b31c2)));
            SWALLOW.with(|w| w.set(w.get() | 0x4008));
            OPENED_THIS_POLL.with(|o| o.set(true));   // review 2026-12-21 finding 4: no press held through the opening
            set_layout(h, mem, lay);
            eprintln!("[ctrlcfg] screen closed, configuration {}", lay + 1);
        }
        return;
    }
    // review fix 2026-11-25 (after the pause menu inputs were lost and a button reopened a menu): the row state is
    // the title's only; off the title it is cleared and nothing is taken
    if !title_v2() {
        // the pause rows' fed stream ends with the pause, also when the title has the old input
        if pause_v2() && !crate::menumode::old_recording() && crate::pausefeed::pause_rows_up(&|x| mem.u8(x), &|x| mem.u32(x)).is_none() { title_feed(None); }
        return title_input_legacy(h, mem);
    }
    if h.menus.is_some() && sim::env_var!("MENUORDER").as_deref() != Ok("level") { return title_row_of_ours(h, mem); }
    title_follow(title_rows_up(mem), crate::sdlwin::STEP.load(std::sync::atomic::Ordering::Relaxed), held_before(!mem.u16(0x4b31c2), TPREV.get(), crate::menumode::old_recording()), crate::menumode::old_recording());
    let cur = mem.u16(0x4b31c2);
    let keys = mem.u16(0x4b18d0);
    // the last poll's words are kept while the rows are not up, so a press still held from the previous screen has no edge
    // here and fires nothing (advisor change 2, 2026-12-18)
    let Some(row) = TROW.with(|t| t.get()) else { TPREV.with(|p| p.set(cur)); TKEYS.with(|k| k.set(keys)); THELD.with(|h| h.set(0)); TFED.with(|f| f.set((0, 0))); if !(pause_v2() && crate::pausefeed::pause_rows_up(&|x| mem.u8(x), &|x| mem.u32(x)).is_some()) { title_feed(None); } return };
    let prev = TPREV.with(|p| p.replace(cur));
    let kprev = TKEYS.with(|k| k.replace(keys));
    let orig = GROW.with(|g| g.get()).unwrap_or(TORIG.with(|o| o.get()));
    let s = title_decide(row, orig, cur, prev, keys & 1 != 0 && kprev & 1 == 0);
    if sim::env_var!("TITLELOG").is_ok() && (s.act != TitleAct::None || cur != prev) { eprintln!("[titlerows] step {} row {row} game {orig} cur {cur:#06x} prev {prev:#06x} -> {s:?} var25 {}", crate::sdlwin::STEP.load(std::sync::atomic::Ordering::Relaxed), mem.u8(0x4b2285)); }
    TROW.with(|t| t.set(Some(s.row)));
    if s.game_row != orig { GROW.with(|g| g.set(Some(s.game_row))); }
    // phase A (advisor GO 2026-12-18, MENU-HIRES-DESIGN 11.2d): while the port's rows are up the game sees only the port's
    // decision: the pad word holds just the fed bits, the keys word (0x4b18d0, Enter = confirm in 0x42b4a0) nothing
    // a press the port passed through stays fed while the player holds it, so the game sees the hold it would see in Original
    // (the title's confirm conditions read the held word: a one-poll feed ran its record four times more, t2 runs
    // 2026-12-18); a press the port turned into another bit (the wrap) is fed for one poll
    let still = THELD.with(|h| h.get()) & !cur;
    // a decided press is fed for as long as the player holds the press it came from, also when the port feeds another bit (the
    // wrap: Up on Start is Down for the game): the game reads the hold (endstate test 'wrap', 2026-12-18)
    let (raw_bits, fed_bits) = TFED.with(|f| f.get());
    let feed = s.feed | still | if raw_bits & !cur != 0 { fed_bits } else { 0 };
    if s.feed != 0 { TFED.with(|f| f.set((!cur & prev & (PAD_UP | PAD_DOWN | PAD_CROSS | PAD_START), s.feed))); }
    else if raw_bits & !cur == 0 { TFED.with(|f| f.set((0, 0))); }
    THELD.with(|h| h.set(still));
    // the fed-input stream (advisor 2026-12-18, the replay source before any rollout beyond the title): a recording writes what
    // the game was fed each poll; a replay with a stream feeds the stream and checks it against this poll's decision from the
    // raw pad (MISMATCH otherwise)
    let feed = title_feed(Some(feed as u32)).map_or(feed, |v| v as u16);
    mem.set_u16(0x4b31c2, 0xffff & !feed);
    mem.set_u16(0x4b18d0, 0);
    match s.act {
        TitleAct::Settings => {
            open_settings_on_title(mem);
        }
        TitleAct::Move(r) => title_event(TitleAct::Move(r)),
        TitleAct::Select(r) => title_event(TitleAct::Select(r)),
        TitleAct::None => {}
    }
    let _ = h;
}

thread_local! {
    // phase B (MENU-HIRES-DESIGN 12.2; DRAFT, held unmerged): the pause rows' state, as the title's TROW / GROW / TPREV / TKEYS /
    // THELD / TFED
    static PROW: std::cell::Cell<Option<u8>> = const { std::cell::Cell::new(None) };
    static PGROW: std::cell::Cell<Option<u8>> = const { std::cell::Cell::new(None) };
    static PPREV: std::cell::Cell<u16> = const { std::cell::Cell::new(0xffff) };
    static PKEYS: std::cell::Cell<u16> = const { std::cell::Cell::new(0) };
    static PHELD: std::cell::Cell<u16> = const { std::cell::Cell::new(0) };
    static PFED: std::cell::Cell<(u16, u16)> = const { std::cell::Cell::new((0, 0)) };
}
/// the open menu's press edges for one poll (active-low words): the new previous word and the newly pressed bits.
/// On the poll whose press opened the menu from the pause rows the word here is already the fed one (all released), so taking it
/// as the previous word made the press still held on the next poll look new (found 2026-12-20: the Settings pages got a Confirm
/// at step 1811): on that poll the raw word is the previous one and nothing is pressed.
pub(crate) fn menu_edges(just_opened: bool, raw: u16, cur: u16, prev: u16) -> (u16, u16) {
    if just_opened { (raw, 0) } else { (cur, !cur & prev) }
}

#[cfg(test)]
mod handover_tests {
    /// rollout condition "no double input at each hand-over" (Coordinator 2026-12-20, after the Settings pages found it): a Cross
    /// held through the poll that opens the menu from the pause rows must not be a press on the next poll
    #[test]
    fn a_press_held_through_the_opening_poll_is_not_a_new_press() {
        const CROSS: u16 = 0x4000;
        let raw = 0xffff & !CROSS;          // the opening poll: Cross down on the pad
        let fed = 0xffff;                    // pause_input already wrote the fed word (all released)
        let (prev, p0) = super::menu_edges(true, raw, fed, 0xffff);
        assert_eq!(p0, 0, "nothing is pressed on the opening poll itself");
        let (_, p1) = super::menu_edges(false, raw, raw, prev);   // the next poll: Cross still held
        assert_eq!(p1 & CROSS, 0, "the held Cross must not be a new press after the hand-over");
        let (prev2, _) = super::menu_edges(false, 0xffff, 0xffff, prev);   // released ...
        let (_, p3) = super::menu_edges(false, raw, raw, prev2);            // ... and pressed again: a real press
        assert_eq!(p3 & CROSS, CROSS, "a fresh press after the release counts");
    }

    /// review 2026-12-21 finding 4 (rule 4): every place that opens the port menu over a game menu by a press (the pause rows'
    /// Settings, the title's Settings in phase A and in the legacy input, the controls screen's close) marks the opening poll, so
    /// menu_edges keeps the raw word and a press held through the opening is not a press in the menu (a held Cross confirmed row 0 of
    /// the Video tab). Source check: each such block (ending in its "[portmenu] settings from" / "[ctrlcfg] screen closed" line)
    /// sets OPENED_THIS_POLL
    #[test]
    fn every_menu_opening_by_a_press_marks_the_opening_poll() {
        let src = include_str!("menuhost.rs");
        let mut n = 0;
        for (i, _) in src.match_indices("m.open_pause(") {
            let block_end = src[i..].find("eprintln!(\"[").map(|e| i + e).unwrap_or(i);
            let line_end = src[block_end..].find('\n').map(|e| block_end + e).unwrap_or(src.len());
            let tag = &src[block_end..line_end];
            if !(tag.contains("settings from") || tag.contains("[ctrlcfg] screen closed")) { continue; }
            n += 1;
            assert!(src[i..block_end].contains("OPENED_THIS_POLL.with(|o| o.set(true))"), "opening without the opening-poll mark: {tag}");
        }
        assert!(n >= 4, "only {n} openings found");
        // Original's pause menu opens them the same way
        let f = &src[src.find("\nfn open_settings_only(").unwrap()..];
        assert!(f[..f.find("\n}").unwrap()].contains("if original_pages() { let cur = mem.u16(0x4b31c2); open_pages_over_pause(mem, cur);"));
    }

    /// review 2026-12-21 finding 3: the Settings pages opened (from the keyboard or the pad), closed with the pad's Cross on Return:
    /// on the next poll the pause rows (PROW 4 = the Settings row) must not see that held Cross as a new press (it reopened Settings)
    #[test]
    fn a_cross_that_closes_the_settings_menu_is_not_a_press_for_the_pause_rows() {
        use crate::pausefeed::{pause_decide, PauseAct};
        const CROSS: u16 = 0x4000;
        let (rel, held) = (0xffffu16, 0xffffu16 & !CROSS);
        // the pause rows saw everything released before the menu opened
        let mut prev = (rel, 0u16);
        // the menu is open for a few polls; on the last one Cross goes down and closes it (the menu's own nav)
        for raw in [rel, rel, held] { prev = super::pause_prev_update(true, raw, 0, prev); }
        // next poll: the menu is closed, Cross still held
        let s = pause_decide(4, 3, held, prev.0, false);
        assert_eq!(s.act, PauseAct::None, "the closing Cross reopened Settings: {s:?}");
    }
}

/// the pause rows' previous pad / key words (PPREV, PKEYS) for one poll: while the port menu is open they follow this poll's words
/// (pause_input does not run then); closed, pause_input keeps them. Pure, tested (handover_tests)
pub(crate) fn pause_prev_update(menu_open: bool, raw: u16, keys: u16, prev: (u16, u16)) -> (u16, u16) {
    if menu_open { (raw, keys) } else { prev }
}

/// phase B: the game's own pause menu with the port's Settings row (pause_input_v2, only with port_pause_menu)
fn pause_v2() -> bool { sim::features::on(sim::features::Feature::PauseInputV2) && sim::features::on(sim::features::Feature::PortPauseMenu) }
/// phase B (DRAFT; drafted by the local model from title_input, reviewed: paths, constants): the pause menu's input as the title's:
/// the port's rows over the game's (pausefeed::pause_rows_up / pause_decide), the game fed only the port's decisions
const PAD_CIRCLE: u16 = 0x2000;
/// the game's own conditions for Escape in a pause (its key handler, renderhost)
fn escape_allowed(mem: &Mem) -> bool { mem.i32(0x4b3fc0) == 0 && mem.u8(0x4b2277) == 0 && { let g = mem.u32(0x52fd00); g == 0 || mem.u8(g + 0x10076) == 0 } }
/// the pad's B: the cancel bit the poll sets for it in a pause (renderhost r_input_poll), in the keys word, which a recording holds too.
/// Not Circle in the pad word: the keyboard's crouch key gives that as well (review 2026-12-24). Escape sets the same bit and closes the
/// pause the same way by itself. Recordings from before the Settings pages replay without it
fn closes_pause(keys: u16, kprev: u16, old_recording: bool) -> bool { !old_recording && keys & crate::pauseguide::KEY_CANCEL != 0 && kprev & crate::pauseguide::KEY_CANCEL == 0 }
thread_local! {
    /// polls on which the pause menu takes no new Escape: the one that closed the Settings reaches the keys word on the same poll or the
    /// next, and one press must not close the pause as well
    static ESC_TAKEN: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
}
thread_local! { static WHEEL_WAS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
/// this and the last poll's pad words with one notch of the wheel as a press of Up or Down: only with neither held, and not on the poll
/// after another one
fn wheel_press(cur: u16, prev: u16, was: bool, take: &mut dyn FnMut() -> i32) -> (u16, u16) {
    use crate::pausefeed::{PAD_DOWN, PAD_UP};
    if was || !cur & (PAD_UP | PAD_DOWN) != 0 { return (cur, prev); }
    match take() { 0 => (cur, prev), d => (cur & !if d > 0 { PAD_UP } else { PAD_DOWN }, prev | PAD_UP | PAD_DOWN) }
}
/// opens the Settings pages over the game's pause menu; `cur` = this poll's pad word
fn open_pages_over_pause(mem: &mut Mem, cur: u16) {
    let st = crate::settings::saves_dir().map(|d| crate::settings::PortSettings::load(&d)).unwrap_or_else(crate::settings::PortSettings::fresh);
    let full = crate::sdlwin::is_fullscreen();
    let (lay, ont) = layout_state(mem);
    MENU.with(|m| {
        let mut m = m.borrow_mut();
        m.open_pause(st, full);
        fill_display(&mut m);
        m.layout = lay;
        m.on_title = ont;
        m.fog_distance = mem.u32(0x9ca83c).min(2) as u8;
        m.tab = 1;
        // the Settings pages in the game's own style (12.7): navigation through the pages, drawn by pause_render_text
        m.set_pages(if ont { settings_pages() } else { crate::settingspages::Pages { lines: pause_page_lines(mem), ..settings_pages() } });
    });
    // closing returns to the caller without the port menu's resume: here the game's own pause menu, still paused
    TITLE_MENU.with(|t| t.set(true));
    PREV.with(|p| p.set(cur));
    SWALLOW.with(|w| w.set(w.get() | 0x4008));
    OPENED_THIS_POLL.with(|o| o.set(true));
    eprintln!("[portmenu] settings from {}", if ont { "Original's title" } else { "the pause menu" });
}
fn pause_input(mem: &mut Mem) {
    let rows = crate::pausefeed::pause_rows_up(&|a| mem.u8(a), &|a| mem.u32(a));
    if let Some(g) = rows {
        if PROW.get().is_none() {
            PROW.set(Some(crate::pausefeed::port_row_of(g)));
            PGROW.set(Some(g));
            PHELD.set(!mem.u16(0x4b31c2) & !PPREV.get());   // held since before the rows; a new press on this poll is decided below
        } else if let (Some(row), Some(exp)) = (PROW.get(), PGROW.get()) {
            let (row, exp) = crate::pausefeed::follow_game(row, exp, g);
            PROW.set(Some(row));
            PGROW.set(Some(exp));
        }
    } else {
        PROW.set(None);
        PGROW.set(None);
    }
    if sim::env_var!("PAUSELOG").is_ok() {
        thread_local! { static G: std::cell::Cell<Option<u8>> = const { std::cell::Cell::new(None) }; }
        if G.replace(rows) != rows { eprintln!("[pauserows] step {} the game's row is {rows:?} (port {:?}, expected game {:?})", crate::sdlwin::STEP.load(std::sync::atomic::Ordering::Relaxed), PROW.get(), PGROW.get()); }
    }
    let cur = mem.u16(0x4b31c2);
    let keys = mem.u16(0x4b18d0);
    let esc_taken = ESC_TAKEN.replace(ESC_TAKEN.get().saturating_sub(1)) != 0;
    if PROW.get().is_none() {
        PPREV.set(cur);
        PKEYS.set(keys);
        PHELD.set(0);
        PFED.set((0, 0));
        return;
    }
    let prev = PPREV.replace(cur);
    let kprev = PKEYS.replace(keys) | if esc_taken { crate::pauseguide::KEY_CANCEL } else { 0 };
    // a notch of the wheel is a press of one poll; the game sees its press on one poll and none on the next
    let (cur, prev) = wheel_press(cur, prev, WHEEL_WAS.get(), &mut crate::sdlwin::wheel_take);
    WHEEL_WAS.set(cur != PPREV.get());
    // B / Circle on the pause menu's first page closes it (2026-12-23), the way the game's Escape
    // does: the pause state 2, which the game ends itself. The press stays hidden from the game until it is released
    if closes_pause(keys, kprev, crate::menumode::old_recording()) && escape_allowed(mem) {
        mem.set_u8(0x4b226c, 2);
        mem.set_u32(0x4b1a2c, 0);
        SWALLOW.with(|w| w.set(w.get() | PAD_CIRCLE));
        PHELD.set(0); PFED.set((0, 0));
        mem.set_u16(0x4b31c2, 0xffff); mem.set_u16(0x4b18d0, 0);
        return;
    }
    let game = PGROW.get().unwrap_or(rows.unwrap_or(0));
    let s = crate::pausefeed::pause_decide(PROW.get().unwrap_or(0), game, cur, prev, keys & 1 != 0 && kprev & 1 == 0);
    if sim::env_var!("PAUSELOG").is_ok() && (s.act != crate::pausefeed::PauseAct::None || cur != prev) {
        eprintln!("[pauserows] step {} row {} game {} cur {:#06x} prev {:#06x} -> {:?}", crate::sdlwin::STEP.load(std::sync::atomic::Ordering::Relaxed), s.row, game, cur, prev, s);
    }
    PROW.set(Some(s.row));
    if s.game_row != game { PGROW.set(Some(s.game_row)); }
    let still = PHELD.get() & !cur;
    let (raw_bits, fed_bits) = PFED.get();
    let feed = s.feed | still | if raw_bits & !cur != 0 { fed_bits } else { 0 };
    if s.feed != 0 {
        PFED.set((!cur & prev & (PAD_UP | PAD_DOWN | PAD_CROSS | PAD_START), s.feed));
    } else if raw_bits & !cur == 0 {
        PFED.set((0, 0));
    }
    PHELD.set(still);
    let feed = title_feed(Some(feed as u32)).map_or(feed, |v| v as u16);
    // PAUSEMUT (test aid, the phase B failing controls, 2026-12-19): a broken feed the per-choice comparison must reject.
    // late = every game move fed one poll later; drop = the first game move not fed at all. Never in a player build's runs.
    let feed = match sim::env_var!("PAUSEMUT").as_deref() {
        Ok("late") => { thread_local! { static L: std::cell::Cell<u16> = const { std::cell::Cell::new(0) }; } L.with(|l| l.replace(feed & (PAD_UP | PAD_DOWN))) | (feed & !(PAD_UP | PAD_DOWN)) }
        Ok("drop") => { thread_local! { static D: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; } if feed & (PAD_UP | PAD_DOWN) != 0 && !D.with(|d| d.replace(true)) { feed & !(PAD_UP | PAD_DOWN) } else { feed } }
        _ => feed,
    };
    mem.set_u16(0x4b31c2, 0xffff & !feed);
    mem.set_u16(0x4b18d0, 0);
    match s.act {
        crate::pausefeed::PauseAct::Settings => {
            open_pages_over_pause(mem, cur);
        }
        crate::pausefeed::PauseAct::Move(r) => title_event(TitleAct::Move(r)),
        crate::pausefeed::PauseAct::Select(r) => title_event(TitleAct::Select(r)),
        crate::pausefeed::PauseAct::None => {}
    }
}

#[cfg(test)]
mod pause_input_tests {
    use super::*;
    use crate::pausefeed::{port_row_of, PAUSE_MENU, PORT_ROWS, QUIT_CONFIRM, SEL_TABLE, SETTINGS, SUBSCREEN};
    const DOWN: u16 = 0x0040;
    const UP: u16 = 0x0010;
    const RIGHT: u16 = 0x0020;
    const CROSS: u16 = 0x4000;
    const START: u16 = 0x0008;
    const ENTER: u16 = 1;   // the keys word 0x4b18d0
    const ROW: u32 = SEL_TABLE + 16 * PAUSE_MENU + 8;
    const QUIT: u32 = SEL_TABLE + 16 * QUIT_CONFIRM;
    /// the game's side of its pause menu, as the traces of 2026-12-23 show it: in the pause's first step the cursor goes to Continue
    /// and presses do nothing; after that a new press moves it in the same step (five rows, wrapping); Cross or Enter on Quit Game
    /// puts the question up (menu 0x13 under row 4), Yes / No
    struct Game { mem: Mem, fed: u16, first: bool, no: bool, chosen: Option<u8> }
    impl Game {
        fn new() -> Game {
            for c in [&PROW, &PGROW] { c.set(None); }
            PPREV.set(0xffff); PKEYS.set(0); PHELD.set(0); PFED.set((0, 0));
            let mut mem = Mem::default();
            mem.add(0x4b1800, vec![0; 0x2800]);
            mem.add(0x52fd00, vec![0; 4]);
            Game { mem, fed: 0, first: false, no: false, chosen: None }
        }
        fn row(&self) -> u8 { self.mem.u32(ROW) as u8 }
        fn question(&self) -> bool { self.mem.u32(QUIT) == PAUSE_MENU }
        fn poll(&mut self, pad: u16, keys: u16) {
            self.mem.set_u16(0x4b31c2, !pad);
            self.mem.set_u16(0x4b18d0, keys);
            pause_input(&mut self.mem);
            let fed = !self.mem.u16(0x4b31c2) | if self.mem.u16(0x4b18d0) & ENTER != 0 { CROSS } else { 0 };
            let new = fed & !self.fed;
            self.fed = fed;
            if self.mem.u8(0x4b226c) != 1 || self.mem.u32(SUBSCREEN) != 0 { return; }
            if std::mem::take(&mut self.first) { self.mem.set_u32(ROW, 0); return; }
            if self.question() {
                if new & RIGHT != 0 { self.no = !self.no; }
                if new & CROSS != 0 && self.no { self.mem.set_u32(QUIT, 0); }
                return;
            }
            let r = self.row() as u32;
            if new & DOWN != 0 { self.mem.set_u32(ROW, (r + 1) % 5); }
            if new & UP != 0 { self.mem.set_u32(ROW, (r + 4) % 5); }
            if new & CROSS != 0 {
                self.chosen = Some(r as u8);
                if r == 4 { self.mem.set_u32(QUIT, PAUSE_MENU); self.mem.set_u32(QUIT + 4, 4); self.no = false; }
            }
        }
        fn idle(&mut self, n: u32) { for _ in 0..n { self.poll(0, 0); } }
        fn press(&mut self, pad: u16) { for _ in 0..3 { self.poll(pad, 0); } self.idle(2); }
        /// the confirm: the pad's Cross, or Enter (the keys word, and Start in the pad word with the default keys)
        fn confirm(&mut self, keyboard: bool) { for _ in 0..3 { if keyboard { self.poll(START, ENTER); } else { self.poll(CROSS, 0); } } self.idle(2); }
        fn open(&mut self) { self.mem.set_u8(0x4b226c, 1); self.first = true; }
        fn close(&mut self) { self.mem.set_u8(0x4b226c, 0); self.idle(3); }
        /// the port's row is `port`, and the game stands on the same one (on Settings: on Continue or Quit Game)
        fn agree(&self, port: u8, what: &str) {
            assert_eq!(PROW.get(), Some(port), "{what}: the port's row");
            if port == SETTINGS { assert!(matches!(self.row(), 0 | 4), "{what}: the game's row"); } else { assert_eq!(port_row_of(self.row()), port, "{what}: the game's row"); }
        }
        fn go(&mut self, row: u8) { for _ in 0..row { self.press(DOWN); } self.agree(row, "on the way"); }
    }
    /// the pause ends on the way to a binding screen, or the way leads nowhere: nothing keeps "opened from the title's or pause's Settings"
    #[test]
    fn no_way_out_of_the_guide_leaves_the_menu_flag() {
        let _one = crate::menumode::ONE_TEST.lock().unwrap_or_else(|e| e.into_inner());
        let setup = |paused: u8| { let mut g = Game::new(); g.mem.set_u8(0x4b226c, paused); TITLE_MENU.with(|t| t.set(true));
            GUIDE.set(Some(crate::pauseguide::Guide::new(crate::pauseguide::KEYBOARD, 0))); g };
        let mut g = setup(0);
        assert!(!guide_poll(&mut g.mem, 0xffff));
        assert!(GUIDE.get().is_none() && !TITLE_MENU.with(|t| t.get()), "the pause ended");
        let mut g = setup(1);
        g.mem.set_u32(SUBSCREEN, 1); g.mem.set_u8(crate::pauseguide::SCREEN_VAR, 9);   // a screen it does not know and that never closes
        let mut n = 0;
        while GUIDE.get().is_some() { assert!(TITLE_MENU.with(|t| t.get()), "on the way: kept"); guide_poll(&mut g.mem, 0xffff); n += 1; assert!(n < 1000); }
        assert!(!TITLE_MENU.with(|t| t.get()), "gave up after {n} polls");
        MENU.with(|m| m.borrow_mut().open = false);
        for f in [&OPEN_FLAG, &HIDE_TEXT] { f.store(false, std::sync::atomic::Ordering::Relaxed); }
        PROW.set(None); PGROW.set(None);
    }
    #[test]
    fn a_new_fog_distance_forgets_the_last_zone_value() {
        let mut mem = Mem::default();
        mem.add(0x4b1800, vec![0; 0x400]); mem.add(0x9ca800, vec![0; 0x100]);
        mem.set_u16(0x4b1ab0, 0x120);
        set_fog_distance(&mut mem, 2);
        assert_eq!((mem.u32(0x9ca83c), mem.u16(0x4b1ab0)), (2, 0xffff));
    }
    /// the Escape that closed the Settings: the pause stays, whether the keys word has it on the same poll or the next; the next one closes
    #[test]
    fn the_escape_that_closed_settings_leaves_the_pause() {
        const ESC: u16 = crate::pauseguide::KEY_CANCEL;
        if crate::menumode::old_recording() { return; }
        for late in [false, true] {
            let mut g = Game::new();
            g.open(); g.idle(4);
            ESC_TAKEN.set(2);
            if late { g.poll(0, 0); }
            for _ in 0..5 { g.poll(0, ESC); }
            assert_eq!(g.mem.u8(0x4b226c), 1, "late {late}: the pause stays");
            g.idle(1); g.poll(0, ESC);
            assert_eq!(g.mem.u8(0x4b226c), 2, "late {late}: a new press closes it");
            SWALLOW.with(|w| w.set(0));
        }
    }
    /// B / Circle: every row, the pause goes to the game's closing state, the game sees no press; held from before the pause: nothing
    #[test]
    fn circle_closes_the_pause_from_every_row() {
        const CIRCLE: u16 = super::PAD_CIRCLE;
        const B: u16 = crate::pauseguide::KEY_CANCEL;
        assert!(closes_pause(B, 0, false) && !closes_pause(B, B, false) && !closes_pause(0, 0, false) && !closes_pause(1, 0, false));
        assert!(!closes_pause(B, 0, true), "old recordings");
        if crate::menumode::old_recording() { return; }
        for row in 0..PORT_ROWS {
            let mut g = Game::new();
            g.open(); g.idle(4); g.go(row); SWALLOW.with(|w| w.set(0));
            for _ in 0..3 { g.poll(CIRCLE, 0); } g.idle(2);
            assert_eq!(g.mem.u8(0x4b226c), 1, "row {row}: the crouch key alone (Circle without the cancel bit) keeps the pause");
            g.poll(CIRCLE, B);
            assert_eq!(g.mem.u8(0x4b226c), 2, "row {row}: closing");
            assert_eq!((g.fed, g.chosen), (0, None), "row {row}: the game sees no press");
            assert_eq!(SWALLOW.with(|w| w.replace(0)) & CIRCLE, CIRCLE, "row {row}: hidden until released");
        }
        let mut g = Game::new();
        g.poll(CIRCLE, B); g.open(); for _ in 0..4 { g.poll(CIRCLE, B); }
        assert_eq!(g.mem.u8(0x4b226c), 1, "held since before the pause: stays open");
    }
    /// every row x every way out (Escape; Continue; No in the quit question, then Escape) x Down and Up x pad and keyboard: the next pause starts on
    /// Continue, every press moves the marked row by one, and the confirmed row is the marked one
    #[test]
    fn every_later_pause_starts_on_continue_and_acts_on_the_marked_row() {
        for last in 0..PORT_ROWS { for way in 0..3 { for dir in [DOWN, UP] { for keyboard in [false, true] {
            let what = format!("last row {last}, way out {way}, direction {dir:#x}, keyboard {keyboard}");
            let mut g = Game::new();
            g.open(); g.idle(4); g.go(last);
            if way == 1 { for _ in 0..(3 - last) % 3 { g.press(DOWN); } g.agree(0, &what); g.confirm(keyboard); assert_eq!(g.chosen, Some(0), "{what}"); }
            if way == 2 {
                for _ in 0..(5 - last) % 3 { g.press(DOWN); }
                g.confirm(keyboard); assert!(g.question(), "{what}: the question is up"); assert_eq!(PROW.get(), None);
                g.press(RIGHT); g.confirm(keyboard); assert!(!g.question());
                g.agree(2, &format!("{what}: back from No"));
            }
            g.close(); g.open(); g.idle(4); g.chosen = None;
            g.agree(0, &what);
            let mut row = 0;
            for n in 1..=7 { g.press(dir); row = if dir == DOWN { (row + 1) % 3 } else { (row + 2) % 3 }; g.agree(row, &format!("{what}, press {n}")); }
            if row == SETTINGS { continue; }
            g.confirm(keyboard);
            assert_eq!(g.chosen.map(port_row_of), Some(row), "{what}: the marked row is the chosen one");
        } } } }
    }
    /// two notches up, one down: one row each, the game's cursor along; nothing while a direction is held
    #[test]
    fn a_notch_of_the_wheel_is_one_row() {
        let mut q = vec![-1, 1, 1];
        assert_eq!(super::wheel_press(!DOWN, !DOWN, false, &mut || 1), (!DOWN, !DOWN), "held: the wheel waits");
        assert_eq!(super::wheel_press(0xffff, 0xffff, true, &mut || 1), (0xffff, 0xffff), "one poll between two notches");
        let (mut port, mut game, mut table) = (0u8, 0u8, 0u8); let mut was = false; let mut rows = vec![]; let mut fed_was = 0;
        for _ in 0..8 {
            let (c, p) = super::wheel_press(0xffff, 0xffff, was, &mut || q.pop().unwrap_or(0));
            was = c != 0xffff;
            let s = crate::pausefeed::pause_decide(port, game, c, p, false);
            let new = s.feed & !fed_was; fed_was = s.feed;
            if new & DOWN != 0 { table = (table + 1) % 5; } if new & UP != 0 { table = (table + 4) % 5; }
            (port, game) = (s.row, s.game_row); assert_eq!(table, game);
            if was { rows.push(port); }
        }
        assert_eq!(rows, [2, 1, 2]);
    }
    /// a press on the poll the pause opens on: the game resets its cursor in that step and takes no press, so one poll later the rows
    /// are on Continue (or on Settings, the port's own row), nothing was chosen or opened, and the next press counts, with the first one held or let go
    #[test]
    fn a_press_on_the_opening_poll_leaves_the_rows_on_continue() {
        for last in 1..PORT_ROWS { for (pad, keys) in [(DOWN, 0), (UP, 0), (CROSS, 0), (START, ENTER)] { for held in [0, 1, 5] {
            let mut g = Game::new();
            g.open(); g.idle(4); g.go(last); g.close(); g.open(); g.chosen = None;
            g.poll(pad, keys);
            assert!(MENU.with(|m| !m.borrow().open), "Settings opened");
            for _ in 0..held { g.poll(pad, keys); }
            g.idle(1);
            // Down with the game already on Continue: no move of the game's is needed for Settings, so the port's row takes the press
            let at = if last == SETTINGS && pad == DOWN { SETTINGS } else { 0 };
            g.agree(at, "after the opening press"); assert_eq!(g.chosen, None);
            g.press(DOWN); g.agree(at + 1, "the press after it");
        } } }
    }
    /// the rows come back from the quit question (No) with its cursor where it was; a direction pressed on
    /// that very poll moves by one row, Settings included
    #[test]
    fn the_rows_come_back_on_the_row_they_left() {
        for (row, dir, to) in [(2u8, UP, SETTINGS), (2, DOWN, 0)] { for now in [false, true] {
            let mut g = Game::new();
            g.open(); g.idle(4); g.go(row);
            let (at, up) = (QUIT, PAUSE_MENU);
            g.mem.set_u32(QUIT + 4, 4); g.mem.set_u32(at, up); g.idle(3);
            assert_eq!(PROW.get(), None);
            g.mem.set_u32(at, 0);
            if !now { g.idle(1); g.agree(row, "back"); }
            g.press(dir); g.agree(to, if now { "pressed on the poll they come back" } else { "pressed after it" });
        } }
    }
}

/// the title input before phase A (until settings_version 2): raw input passes with the port's masks and injected presses,
/// the rows set by the text drawer; kept for the recordings made with it (MIGRATION title_input_v2 = 0; 154834 leaves its
/// recording at step 421 under phase A's input)
fn title_input_legacy(h: &mut RenderHost, mem: &mut Mem) {
    // review fix 2026-11-25 (after the pause menu inputs were lost and a button reopened a menu): the row state is
    // the title's only; off the title it is cleared and nothing is taken
    if !title_on(mem) { TROW.with(|t| t.set(None)); GROW.with(|g| g.set(None)); }
    let Some(row) = TROW.with(|t| t.get()) else { TPREV.with(|p| p.set(mem.u16(0x4b31c2))); return };
    let cur = mem.u16(0x4b31c2);
    let prev = TPREV.with(|p| p.replace(cur));
    let pressed = |bit: u16| cur & bit == 0 && prev & bit != 0;
    let orig = GROW.with(|g| g.get()).unwrap_or(TORIG.with(|o| o.get()));
    let mut hide = 0u16;
    // (2026-11-30) the rows wrap: Down on Go back -> Start, Up on Start -> Go back; the game itself does not wrap,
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
            MENU.with(|m| { let mut m = m.borrow_mut(); m.open_pause(s, full); fill_display(&mut m); m.layout = lay; m.on_title = ont; m.fog_distance = mem.u32(0x9ca83c).min(2) as u8; m.tab = 1; });
            TITLE_MENU.with(|t| t.set(true));
            PREV.with(|p| p.set(cur));
            hide |= 0x4008;
            OPENED_THIS_POLL.with(|o| o.set(true));   // review 2026-12-21 finding 4 (the legacy title input)
            eprintln!("[portmenu] settings from the title");
        }
        hide |= !cur & 0x4008;   // the original's own confirm stays off while Settings is selected
    }
    if hide != 0 { SWALLOW.with(|w| w.set(w.get() | hide)); }
    // Enter also reaches the menus through the key register 0x4b18d0 (bit 0 = confirm in 0x42b4a0): off on Settings
    if TROW.with(|t| t.get()) == Some(1) || hide & 0x4008 != 0 { mem.set_u16(0x4b18d0, 0); }
    let _ = h;
}

/// phase A (MENU-HIRES-DESIGN 11.2d): the Start / Go back screen is up when the title runs with the port's title layout and the
/// game's mode (script var 0x1b) is 0x10, which 0x407190 sets when it enters that screen; its row is script var 0x25 (1 Start,
/// 2 Go back) as the game's lit/unlit records read it (conditions 0x01 / 0x25), alternating with 4 in the blink's dark phase:
/// the last value other than 4. Step path only, never from drawing, so a headless replay sees the same rows. Read only.
/// for menuscript: the title runs; the marked and the game's own rows of the title (Start / Settings / Go back) and of the pause menu
pub fn on_title_now() -> bool { TITLE_LOADED.load(std::sync::atomic::Ordering::Relaxed) }
pub fn rows_now(mem: &Mem) -> String {
    let title = on_title_now() && mem.u8(0x4b227b) == 0x10;
    let pause = crate::pausefeed::pause_rows_up(&|a| mem.u8(a), &|a| mem.u32(a));
    if title { format!("title marked {:?} game {} open {}", TROW.get(), if mem.u8(0x4b2285) == 2 { 2 } else { 0 }, is_open()) }
    else if let Some(g) = pause { format!("pause marked {:?} game {}", PROW.get(), crate::pausefeed::port_row_of(g)) }
    else { format!("none title {} mode {:#x} choice {} paused {} volumes {} {}", on_title_now(), mem.u8(0x4b227b), mem.u8(0x4b2284), mem.u8(0x4b226c), mem.u32(0x9ca854), mem.u32(0x9ca850)) }
}
/// TITLEPOLL (diagnostic): the title rows at every poll from the opening on: the port's row, the game row the port expects, the
/// remembered row, before and after this poll's input, and the game's own row (script var 0x25: 1 Start, 2 Go back, 4 dark)
fn title_poll_log(mem: &Mem, raw: u16, before: (Option<u8>, Option<u8>, u8)) {
    if sim::env_var!("TITLEPOLL").is_err() || !title_on(mem) { return; }
    thread_local! { static L: std::cell::RefCell<String> = Default::default(); }
    let (mode, var) = (mem.u8(0x4b2260 + 0x1b), mem.u8(0x4b2260 + 0x25));
    let k = format!("mode {mode:#x} game {var} | before port {:?} expects {:?} remembered {} | after port {:?} expects {:?} remembered {} | raw {raw:#06x} game gets {:#06x} v2 {} open {}",
        before.0, before.1, before.2, TROW.get(), GROW.get(), TORIG.get(), mem.u16(0x4b31c2), title_v2(), is_open());
    L.with(|l| if *l.borrow() != k { eprintln!("[titlepoll] poll {} step {} {k}", poll_no(), crate::sdlwin::STEP.load(std::sync::atomic::Ordering::Relaxed)); *l.borrow_mut() = k; });
}
fn title_v2() -> bool { sim::features::on(sim::features::Feature::TitleInputV2) }
fn title_rows_up(mem: &Mem) -> Option<u8> {
    thread_local! { static LAST: std::cell::Cell<u8> = const { std::cell::Cell::new(0) }; }
    if !(title_on(mem) && layout_on() && mem.u8(0x4b2260 + 0x1b) == 0x10) { LAST.with(|l| l.set(0)); return None; }
    let v = mem.u8(0x4b2260 + 0x25);
    if v == 1 || v == 2 { LAST.with(|l| l.set(if v == 1 { 0 } else { 2 })); }
    Some(LAST.with(|l| l.get()))
}

/// one poll of the port's title rows (phase A, advisor GO 2026-12-18; hand-written). Port rows 0 Start, 1 Settings (the port's), 2 Go back; the game has rows 0 and 2, one step
/// apart for it. From the port's row, the game's row, this and the last poll's pad word (active low) and the keyboard confirm
/// edge: the new rows, the bits the game gets this poll (active high, one poll per decision) and what was decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TitleAct { None, Move(u8), Select(u8), Settings }
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TitleStep { pub row: u8, pub game_row: u8, pub feed: u16, pub act: TitleAct }
pub(crate) const PAD_UP: u16 = 0x0010;
pub(crate) const PAD_DOWN: u16 = 0x0040;
pub(crate) const PAD_START: u16 = 0x0008;
pub(crate) const PAD_CROSS: u16 = 0x4000;
pub(crate) fn title_decide(row: u8, game_row: u8, cur: u16, prev: u16, key_confirm: bool) -> TitleStep {
    let pressed = |bit: u16| cur & bit == 0 && prev & bit != 0;
    let row = row.min(2);
    // the port's rows wrap (2026-11-30): Start -> Settings -> Go back -> Start; the game does not wrap, so a wrap is one
    // step the other way for it
    let to = if pressed(PAD_UP) { [2u8, 0, 1][row as usize] } else if pressed(PAD_DOWN) { [1u8, 2, 0][row as usize] } else { row };
    if to != row {
        let want = if to == 1 { game_row } else { to };   // on Settings the game's cursor stays where it was
        let feed = if want == game_row { 0 } else if want > game_row { PAD_DOWN } else { PAD_UP };
        return TitleStep { row: to, game_row: want, feed, act: TitleAct::Move(to) };
    }
    if pressed(PAD_CROSS) || pressed(PAD_START) || key_confirm {
        if row == 1 { return TitleStep { row, game_row, feed: 0, act: TitleAct::Settings }; }
        // the game gets the confirm the player used (Start or Cross; a keyboard confirm as Cross)
        let feed = if pressed(PAD_START) && !pressed(PAD_CROSS) { PAD_START } else { PAD_CROSS };
        return TitleStep { row, game_row, feed, act: TitleAct::Select(row) };
    }
    TitleStep { row, game_row, feed: 0, act: TitleAct::None }
}

/// the title's executor-level events (advisor change 3; retro-menu text form, screen 0 = the title's Start / Go back rows):
/// a recording (PADREC) writes them to <pad>.menu; a replay (PADPLAY with a <pad>.menu) checks that it makes the same decisions
/// at the same steps ("[titleev] MISMATCH" otherwise). The raw pad stays the input of a replay: the game reads how long a press
/// is held, which an event does not carry (MENU-HIRES-DESIGN 11.3)
thread_local! {
    static REC: std::cell::RefCell<Vec<retro_menu::events::Stamped>> = const { std::cell::RefCell::new(Vec::new()) };
    static EXP: std::cell::RefCell<Option<(Option<Vec<retro_menu::events::Stamped>>, usize)>> = const { std::cell::RefCell::new(None) };
    static TEV_BAD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
thread_local! {
    static FEEDREC: std::cell::RefCell<Vec<(u64, Option<u32>)>> = const { std::cell::RefCell::new(Vec::new()) };
    /// a replay's stream: the fed value per covered step (None = the recording has no stream), and how many were used
    static FEEDPLAY: std::cell::RefCell<Option<(Option<std::collections::HashMap<u64, u32>>, usize)>> = const { std::cell::RefCell::new(None) };
}
/// one poll of the title's fed input (value = the keys word << 16 | the fed pad bits, active high; None = the rows are not up
/// and the raw input reaches the game). Recording: kept for <pad>.menu. Replay with a stream: returns the stream's value for this
/// poll (the caller feeds it) after checking it against `decided`; a poll the stream covers while the rows are not up, or one it
/// does not cover while they are, is a mismatch
fn title_feed(decided: Option<u32>) -> Option<u32> {
    let step = poll_no();
    if crate::env_rec_path("PADREC").is_ok() {
        FEEDREC.with(|f| { let mut f = f.borrow_mut(); if decided.is_some() || f.last().is_some_and(|l| l.1.is_some()) { f.push((step, decided)); } });
        return None;
    }
    let Ok(p) = crate::env_rec_path("PADPLAY") else { return None };
    FEEDPLAY.with(|fp| {
        let mut fp = fp.borrow_mut();
        let (m, used) = fp.get_or_insert_with(|| {
            let evs = std::fs::read_to_string(format!("{p}.menu")).ok().and_then(|s| retro_menu::read_events(&s).ok()).unwrap_or_default();
            let mut m = std::collections::HashMap::new();
            for e in &evs { if let retro_menu::MenuEvent::Feed { value, polls } = e.ev { for k in 0..polls as u64 { m.insert(e.step + k, value); } } }
            (if m.is_empty() { None } else { Some(m) }, 0)
        });
        let m = m.as_ref()?;
        match (m.get(&step), decided) {
            (Some(&v), Some(d)) => { *used += 1; if v != d { eprintln!("[titlefeed] MISMATCH at step {step}: stream {v:#x}, decided {d:#x}"); TEV_BAD.with(|b| b.set(true)); } Some(v) }
            (Some(&v), None) => { eprintln!("[titlefeed] MISMATCH at step {step}: the stream feeds {v:#x}, the rows are not up"); TEV_BAD.with(|b| b.set(true)); None }
            (None, Some(d)) => { eprintln!("[titlefeed] MISMATCH at step {step}: the rows are up (decided {d:#x}), the stream has no value"); TEV_BAD.with(|b| b.set(true)); None }
            (None, None) => None,
        }
    })
}
/// a recording's <pad>.menu: the decisions and the fed-input stream (retro-menu 0.2 text form), written at every decision and at
/// the end of the run
pub fn title_menu_write() {
    let Ok(p) = crate::env_rec_path("PADREC") else { return };
    let mut all: Vec<retro_menu::Stamped> = REC.with(|r| r.borrow().clone());
    all.extend(FEEDREC.with(|f| retro_menu::feed_runs(f.borrow().iter().copied())));
    if all.is_empty() { return; }
    all.sort_by_key(|s| (s.step, !matches!(s.ev, retro_menu::MenuEvent::Feed { .. })));
    let _ = std::fs::write(format!("{p}.menu"), retro_menu::write_events(&all));
}

/// the end of a replay (advisor 2026-12-18, condition 1 on the 11.3 deviation): a decision that did not match the recording's
/// <pad>.menu, or recorded decisions the replay never made, fail the replay loudly; false = failed (rplay exits 6)
pub fn title_events_ok() -> bool {
    let Ok(p) = crate::env_rec_path("PADPLAY") else { return true };
    if crate::env_rec_path("PADREC").is_ok() { return true; }
    let rec: Vec<_> = std::fs::read_to_string(format!("{p}.menu")).ok().and_then(|s| retro_menu::events::read_events(&s).ok()).unwrap_or_default().into_iter().filter(|x| !matches!(x.ev, retro_menu::MenuEvent::Feed { .. })).collect();
    let done = EXP.with(|e| e.borrow().as_ref().map_or(0, |(_, i)| *i));
    if TEV_BAD.with(|b| b.get()) { eprintln!("[titleev] FAILED: a decision differs from {p}.menu"); return false; }
    if done < rec.len() { eprintln!("[titleev] FAILED: {} of {} recorded decisions not made (first missing {:?})", rec.len() - done, rec.len(), rec.get(done)); return false; }
    let (cov, used) = FEEDPLAY.with(|fp| fp.borrow().as_ref().map_or((0, 0), |(m, u)| (m.as_ref().map_or(0, |m| m.len()), *u)));
    if used < cov { eprintln!("[titlefeed] FAILED: {} of {cov} stream polls not fed", cov - used); return false; }
    if cov > 0 { eprintln!("[titlefeed] all {cov} stream polls fed and checked"); }
    if !rec.is_empty() { eprintln!("[titleev] all {} recorded decisions made", rec.len()); }
    true
}
fn title_event(a: TitleAct) {
    use retro_menu::events::{MenuEvent, Stamped};
    let step = poll_no();   // the poll, not the step (see POLLS)
    let ev = match a { TitleAct::Move(r) => MenuEvent::Move { screen: 0, to: r as u32 }, TitleAct::Select(r) => MenuEvent::Select { screen: 0, item: r as u32 }, _ => return };
    let st = Stamped { step, ev };
    eprintln!("[titleev] {}", retro_menu::events::write_events(std::slice::from_ref(&st)).trim_end());
    if let Ok(p) = crate::env_rec_path("PADREC") {
        let _ = p; REC.with(|r| r.borrow_mut().push(st.clone())); title_menu_write();
    } else if let Ok(p) = crate::env_rec_path("PADPLAY") {
        EXP.with(|e| { let mut e = e.borrow_mut();
            // a recording without <pad>.menu (made before 2026-12-18) has nothing to check; one with the file must match it,
            // an empty file included (a decision it does not list is a mismatch)
            let (v, i) = e.get_or_insert_with(|| (std::fs::read_to_string(format!("{p}.menu")).ok().map(|s| retro_menu::events::read_events(&s).unwrap_or_default().into_iter().filter(|x| !matches!(x.ev, retro_menu::MenuEvent::Feed { .. })).collect()), 0));
            if let Some(v) = v.as_ref() {
                if *i < v.len() && v[*i] == st { *i += 1; }
                else { eprintln!("[titleev] MISMATCH at step {step}: recorded {:?}, replayed {:?}", v.get(*i), st); TEV_BAD.with(|b| b.set(true)); }
            }
        });
    }
}

thread_local! { static CFG_SCREEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
/// the game's button layout (configuration 0..3 at game+0x10051) and whether the title is on (for the menu's Button layout)
/// the button layout chosen in the port (port.cfg button_layout): stored, saved and applied with the game's own remap
fn set_layout(h: &mut RenderHost, mem: &mut Mem, n: u8) {
    LAYOUT.store(n & 3, std::sync::atomic::Ordering::Relaxed);
    MENU.with(|m| m.borrow_mut().s.button_layout = n & 3);
    if let Some(d) = crate::settings::saves_dir() { let mut s = crate::settings::PortSettings::load(&d); s.button_layout = n & 3; let _ = s.save(&d); }
    let g = mem.u32(0x52fd00); if g != 0 { mem.set_u8(g + 0x10051, n & 3); h.run(mem, 0x448fa0, &[]); extra('b', 0x10051, (n & 3) as u32); extra('c', 0x448fa0, 0); }
    eprintln!("[portmenu] button layout {}", (n & 3) + 1);
}
/// the port's layout, kept on the game (a new game resets game+0x10051 to 0 in 0x407190 / 0x406190; a loaded save brings
/// its own): re-applied each poll when they differ; playable build only
pub static LAYOUT: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
fn keep_layout(h: &mut RenderHost, mem: &mut Mem) {
    if !sim::features::on(sim::features::Feature::Port) || !sim::features::on(sim::features::Feature::KeepLayout) || CFG_SCREEN.with(|c| c.get()) { return; }
    let g = mem.u32(0x52fd00); if g == 0 { return; }
    let n = LAYOUT.load(std::sync::atomic::Ordering::Relaxed);
    if mem.u8(g + 0x10051) != n { mem.set_u8(g + 0x10051, n); h.run(mem, 0x448fa0, &[]); }
}
fn layout_state(mem: &Mem) -> (u8, bool) { let g = mem.u32(0x52fd00); (if g != 0 { mem.u8(g + 0x10051) & 3 } else { 0 }, title_on(mem)) }
/// The original controller-configuration screen (2026-11-26): the PC title pack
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

#[cfg(test)]
mod title_switch_tests {
    #[test]
    fn titledraw_turns_off_the_drawing_only() {
        use super::title_switches as s;
        assert_eq!(s(None, None), (true, true));
        assert_eq!(s(Some("0"), None), (false, false));
        assert_eq!(s(None, Some("0")), (false, true));
        assert_eq!(s(Some("0"), Some("0")), (false, false));
        assert_eq!(s(Some("1"), Some("1")), (true, true));
    }
}

/// the Original preset's Settings entry, each poll (2026-12-18): while the game's own pause menu is up, Select opens Settings; the press
/// is given to the game as released. Writes no game memory other than the input word (the Select bit released)
fn original_settings(h: &mut RenderHost, mem: &mut Mem, raw: u16) {
    let prev = PREV_SEL.with(|p| p.replace(raw));
    if settings_offered(mem) && raw & 0x0001 == 0 && prev & 0x0001 != 0 {
        open_settings_only(h, mem);
        mem.set_u16(0x4b31c2, raw | 0x0001);
    }
}
/// With menus of our own the pause has a row for the settings (sim's menus::pause::Settings), in the place of the hint: offered here, and opened when
/// it was chosen. None: it is not to be seen
fn pause_settings_row(h: &mut RenderHost, mem: &mut Mem) -> Option<bool> {
    h.menus.as_ref()?;
    if sim::env_var!("MENUORDER").as_deref() == Ok("level") { return None; }   // the run is compared with the level's own menu, which has no such row
    let offered = !title_loaded() && settings_offered(mem);
    let pause = &mut h.menus.as_mut()?.pause;
    pause.offer_settings(offered || original_settings_mode() && !title_loaded());
    let (row, chosen) = (pause.settings_row(), offered && pause.take_settings());
    if chosen { open_settings_only(h, mem); }
    row.filter(|_| offered && !chosen)
}
/// Modern: "leave the level?" stands on no from the first time on. The game means it to: it chooses no, but before the row knows that it has two
/// choices, so the first time the row stays on yes, and two quick presses leave the level. Told in time, the game does it itself.
fn question_stands_on_no(mem: &mut Mem) {
    const CHOICES_OF_THE_QUESTION: u32 = 0x4b3e80 + 19 * 0x10 + 0xc;
    if mem.u8(0x4b226c) == 1 && mem.u32(CHOICES_OF_THE_QUESTION) == 0 { mem.set_u32(CHOICES_OF_THE_QUESTION, 2); }
}
#[cfg(test)]
#[test]
fn the_question_stands_on_no_the_first_time() {
    use sim::game::script::fields::Row;
    let asked = |told: bool| {
        let mut m = Mem::default(); m.add(0x4b2000, vec![0; 0x3000]); m.set_u8(0x4b226c, 1);
        if told { question_stands_on_no(&mut m); }
        let row = Row::number(19);
        row.choose(&mut m, 1); row.use_count(&mut m, 2);   // what the page does when it opens
        let first = row.value(&m);
        row.set_value(&mut m, 0); if told { question_stands_on_no(&mut m); } row.choose(&mut m, 1);
        (first, row.value(&m))
    };
    assert_eq!((asked(false), asked(true)), ((0, 1), (1, 1)));
    let mut m = Mem::default(); m.add(0x4b2000, vec![0; 0x3000]); question_stands_on_no(&mut m);
    assert_eq!(Row::number(19).count(&m), 0, "nothing is touched while the game is not paused");
}
/// Select and F10 open Settings now, and the hint says so: only where the menu on screen is the game's own, which has no Settings of the
/// port's; Modern's menus have a row for it. In a level on the pause menu itself, not over the game's Video, Controls and Sound screens or
/// its question before quitting (the tabbed menu of the older recordings opened over those too); on the title see title_offered
fn settings_offered(mem: &Mem) -> bool {
    if is_open() || GUIDE.get().is_some() { return false; }
    if title_offered(mem) { return true; }
    original_settings_mode() && mem.u8(0x4b226c) == 1 && !QUITTING.with(|q| q.get())
        && (!original_pages() || crate::pausefeed::pause_rows_up(&|a| mem.u8(a), &|a| mem.u32(a)).is_some())
}
/// the title on screen is the game's own (its style is taken when the title loads) and may have the hint
pub fn original_title() -> bool {
    title_loaded() && original_pages() && !title_v2() && !crate::menudraw::title_new_menus() && sim::env_var!("PORTMENU").as_deref() != Ok("0") && title_switches(sim::env_var!("TITLESTYLE").ok(), None).1
}
/// the title's three screens (script var 0x1b: 0 Press Enter, 0xe the save files, 0x10 Start / Go back) while their text is up: not before
/// the title has faded in, not over its messages, the controller screen, the language screen or a load
fn title_offered(mem: &Mem) -> bool {
    let step = crate::sdlwin::STEP.load(std::sync::atomic::Ordering::Relaxed);
    original_title() && matches!(mem.u8(0x4b2260 + 0x1b), 0 | 0xe | 0x10) && !CFG_SCREEN.with(|c| c.get())
        && TITLE_TEXT.get().is_some_and(|t| step.wrapping_sub(t) < TITLE_TEXT_STEPS) && !sim::gen::CALLS.with(|c| c.borrow().contains(&0x42e7a0))
}
/// the game's words on the title blink (dark for 11 steps): text drawn within so many steps counts as on screen
const TITLE_TEXT_STEPS: u32 = 30;
thread_local! { static TITLE_TEXT: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) }; }
/// Original's Settings are Modern's pages (0.4.2); a recording made with the tabbed menu keeps it
fn original_pages() -> bool { !crate::menumode::old_recording() && !crate::menumode::OLD_TABS.load(std::sync::atomic::Ordering::Relaxed) }
fn open_settings_only(h: &mut RenderHost, mem: &mut Mem) {
    if original_pages() { let cur = mem.u16(0x4b31c2); open_pages_over_pause(mem, cur); ORIGINAL_OPEN.set(true); return; }
    open(h, mem, 0);
    SETTINGS_ONLY.with(|s| s.set(true));
}
/// the hint's line (game units from the middle, down): under the pause's counters; on the title above the copyright lines
const HINT_Y: i32 = 101;
const TITLE_HINT_Y: i32 = 58;
const HINT_COL: u8 = 2;
/// the hint in the game's letters, centred; None while the game has laid out no text yet
fn pause_hint(mem: &Mem) -> Option<Vec<crate::menudraw::GameGlyph>> { bottom_line(mem, "Select / F10: Settings", HINT_COL) }
/// the pause's rows: the one the menu stands on, and the others
const ROW_COL: u8 = 0;
const BESIDE_COL: u8 = 3;
/// a text in the middle of the hint's line, in the game's letters
fn bottom_line(mem: &Mem, text: &'static str, colour: u8) -> Option<Vec<crate::menudraw::GameGlyph>> {
    let base = FONT_BASE.with(|f| f.get());
    let (sxg, syg, sk) = (f32::from_bits(mem.u32(0x4efb7c)), f32::from_bits(mem.u32(0x4efb80)), f32::from_bits(mem.u32(0x4efb84)));
    // PAUSEHINT=0 (test aid): the same picture without the hint, for tools/pause_hint_check.py
    if base == 0 || sxg == 0.0 || syg == 0.0 || sim::env_var!("PAUSEHINT").as_deref() == Ok("0") { return None; }
    Some(game_glyphs(mem, base, crate::i18n::tr(text), 0, true, if title_loaded() { TITLE_HINT_Y } else { HINT_Y }, colour).iter().map(|r| {
        let p = u32::from_le_bytes([r[0], r[1], r[2], r[3]]);
        let (x, y, w, h) = game_quad(i16::from_le_bytes([r[4], r[5]]) as i32, r[6] as i8 as i32, mem.i16(p + 0xc) as i32, mem.i16(p + 0xe) as i32, sxg, syg, sk);
        crate::menudraw::GameGlyph { tex: mem.u16(p + 10) as u32, x, y, w, h, col: r[7], plain: false }
    }).collect())
}
/// Original preset (RestyledMenus off): the game's own pause menu, with the port's Settings hint
fn original_settings_mode() -> bool {
    !sim::features::on(sim::features::Feature::PortPauseMenu) && sim::env_var!("PORTMENU").as_deref() != Ok("0")
}

#[cfg(test)]
mod title_tests {
    use super::*;
    #[test]
    fn a_press_on_the_opening_poll_is_the_ports_alone() {
        const DOWN: u16 = PAD_DOWN;
        assert_eq!(held_before(DOWN, 0xffff, false), 0, "new on this poll");
        assert_eq!(held_before(DOWN, !DOWN, false), DOWN, "held from before");
        assert_eq!(held_before(DOWN, 0xffff, true), DOWN, "an old recording");
    }
    #[test]
    fn the_style_change_leaves_no_row() {
        TROW.set(Some(2)); GROW.set(Some(2)); TORIG.set(2); THELD.set(1); TFED.set((1, 1)); INJECT.set(1);
        title_rows_clear();
        assert_eq!((TROW.get(), GROW.get(), TORIG.get(), THELD.get(), TFED.get(), INJECT.get()), (None, None, 0, 0, (0, 0), 0));
    }
    /// what the fault of 2026-12-23 broke (Go back marked while the game was on Start; the old input's row), for the input that is used now
    #[test]
    fn the_title_rows_open_on_the_games_row_and_stay_with_it() {
        for left_on in [0u8, 1, 2] { for game in [0u8, 2] {
            title_follow(None, 1, 0, false); TROW.set(None); TORIG.set(left_on);
            title_follow(Some(game), 2, 0, false);
            assert_eq!((TROW.get(), GROW.get()), (Some(game), Some(game)), "opened after a visit left on {left_on}");
        } }
        // a move the game made: nothing changes; on Settings the game keeps its row
        TROW.set(Some(2)); GROW.set(Some(2)); title_follow(Some(2), 3, 0, false); assert_eq!(TROW.get(), Some(2));
        TROW.set(Some(1)); GROW.set(Some(2)); title_follow(Some(2), 4, 0, false); assert_eq!(TROW.get(), Some(1));
        // a poll without a step (a load) says nothing yet; with the step the port goes to the game's row
        TROW.set(Some(2)); GROW.set(Some(2)); title_follow(Some(0), 4, 0, false); assert_eq!(TROW.get(), Some(2));
        title_follow(Some(0), 5, 0, false); assert_eq!((TROW.get(), GROW.get()), (Some(0), Some(0)));
        // an old recording: the row is taken at the opening and not moved afterwards
        title_follow(None, 90, 0, true); title_follow(Some(0), 91, 0, true);
        assert_eq!(TROW.get(), Some(0));
        title_follow(Some(2), 92, 0, true);
        assert_eq!(TROW.get(), Some(0), "kept as recorded");
        title_follow(None, 93, 0, false);
    }
    const N: u16 = 0xffff;   // nothing pressed (active low)
    fn down(b: u16) -> u16 { N & !b }
    #[test]
    fn a_confirm_held_from_the_previous_screen_fires_nothing() {
        // the press began before the rows came up: this poll and the last both hold it, no edge
        let s = title_decide(0, 0, down(PAD_CROSS), down(PAD_CROSS), false);
        assert_eq!(s, TitleStep { row: 0, game_row: 0, feed: 0, act: TitleAct::None });
        let s = title_decide(0, 0, down(PAD_START), down(PAD_START), false);
        assert_eq!(s.act, TitleAct::None);
        // released and pressed again: now it is a choice, fed to the game for this poll
        let s = title_decide(0, 0, down(PAD_CROSS), N, false);
        assert_eq!(s, TitleStep { row: 0, game_row: 0, feed: PAD_CROSS, act: TitleAct::Select(0) });
    }
    #[test]
    fn the_rows_wrap_and_the_game_moves_only_between_its_own_rows() {
        let up = |row, g| title_decide(row, g, down(PAD_UP), N, false);
        let dn = |row, g| title_decide(row, g, down(PAD_DOWN), N, false);
        assert_eq!(dn(0, 0), TitleStep { row: 1, game_row: 0, feed: 0, act: TitleAct::Move(1) });          // onto Settings
        assert_eq!(dn(1, 0), TitleStep { row: 2, game_row: 2, feed: PAD_DOWN, act: TitleAct::Move(2) });   // Go back
        assert_eq!(dn(2, 2), TitleStep { row: 0, game_row: 0, feed: PAD_UP, act: TitleAct::Move(0) });     // wrap
        assert_eq!(up(0, 0), TitleStep { row: 2, game_row: 2, feed: PAD_DOWN, act: TitleAct::Move(2) });   // wrap
        assert_eq!(up(2, 2), TitleStep { row: 1, game_row: 2, feed: 0, act: TitleAct::Move(1) });
        assert_eq!(up(1, 2), TitleStep { row: 0, game_row: 0, feed: PAD_UP, act: TitleAct::Move(0) });
    }
    #[test]
    fn settings_is_the_ports_and_feeds_the_game_nothing() {
        let s = title_decide(1, 0, down(PAD_CROSS), N, false);
        assert_eq!(s, TitleStep { row: 1, game_row: 0, feed: 0, act: TitleAct::Settings });
        let s = title_decide(1, 2, N, N, true);
        assert_eq!(s.act, TitleAct::Settings);
    }
    #[test]
    fn a_keyboard_confirm_reaches_the_game_as_cross_and_start_as_start() {
        assert_eq!(title_decide(2, 2, N, N, true), TitleStep { row: 2, game_row: 2, feed: PAD_CROSS, act: TitleAct::Select(2) });
        assert_eq!(title_decide(0, 0, down(PAD_START), N, false).feed, PAD_START);
        assert_eq!(title_decide(0, 0, N, N, false).act, TitleAct::None, "nothing pressed: nothing fed");
    }
}
