//! The Settings pages in the game's own style (MENU-HIRES-DESIGN 12.7 / 12.7b; layout, order and names as decided on
//! 2026-12-23): a pure page model over the port menu's items (value changes go back to PortMenu as Change(item, nav)). A page is one
//! list that scrolls; its last line is the way back.
use crate::portmenu::{Item, Tk, Nav};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sub { Video, Controls, Sound, Graphics, GameFixes, Menus, Advanced }

pub const SUBS: [Sub; 7] = [Sub::Video, Sub::Controls, Sub::Sound, Sub::Graphics, Sub::GameFixes, Sub::Menus, Sub::Advanced];

pub fn sub_name(s: Sub) -> &'static str {
    match s {
        Sub::Video => "Video",
        Sub::Controls => "Controls",
        Sub::Sound => "Sound",
        Sub::Graphics => "Graphics",
        Sub::GameFixes => "Game fixes",
        Sub::Menus => "Menus",
        Sub::Advanced => "Advanced",
    }
}

pub struct Build {
    /// the Europe edition: it opens with the language screen
    pub europe: bool,
    pub ps1_extras: bool,
    pub release: bool,
    pub english_game: bool,
}

impl Clone for Build {
    fn clone(&self) -> Self {
        *self
    }
}

impl Copy for Build {}

impl std::fmt::Debug for Build {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Build")
            .field("ps1_extras", &self.ps1_extras)
            .field("release", &self.release)
            .field("europe", &self.europe)
            .field("english_game", &self.english_game)
            .finish()
    }
}

/// a page's rows (list of 2026-12-23): what the game's own Video, Controls and Sound pages had stands with ours, the
/// technical switches on one page at the end
pub fn rows(s: Sub, b: Build) -> Vec<Item> {
    let t = Item::Toggle;
    match s {
        Sub::Video => vec![Item::Resolution, Item::Display, Item::FrameRate, Item::Msaa, t(Tk::Widescreen), t(Tk::HudEdges)],
        // Joystick and Keyboard open the game's own screens (crate::pauseguide); not over the title, where there is no pause menu
        Sub::Controls => vec![Item::Joystick, Item::Keyboard, Item::ButtonLayout, t(Tk::KeepLayout), Item::RightStick, t(Tk::CamSwap), t(Tk::AnalogWalk), Item::Rumble,
            t(Tk::MouseCamera), Item::MouseSens, Item::MouseInvert],
        Sub::Sound => { let mut v = vec![Item::Music, Item::Fx]; if !b.english_game { v.push(t(Tk::EnglishSpeech)); } v }
        // (the Preset stands on the first list, Pages::preset_first; a replay of an older recording has it here)
        Sub::Graphics => vec![Item::Shadows, t(Tk::DrawDistance), t(Tk::Fog), Item::FogDistance, t(Tk::TexturePack)],
        Sub::GameFixes => vec![t(Tk::JumpBuffer), t(Tk::WiderActivation), t(Tk::PartPool), t(Tk::SoundFixes), t(Tk::SoundSides), t(Tk::SoundLevels), t(Tk::MusicPlaysOn), t(Tk::PauseDarkens), t(Tk::NoStrays)],
        Sub::Menus => {
            let mut v = vec![Item::LetterShadow, t(Tk::ButtonIcons), Item::Glyphs, t(Tk::LoadingHold), t(Tk::PauseBg)];
            if b.europe { v.push(Item::LangScreen); }
            v.extend([t(Tk::FontMenus), t(Tk::FontTexts)]);
            v
        }
        Sub::Advanced => {
            let mut v = vec![t(Tk::BblitRenderer), t(Tk::Smooth), t(Tk::HighRes), Item::FadeIn, t(Tk::Haze), t(Tk::Ps1TexColours), t(Tk::Ps1Light), t(Tk::Ps1Blend),
                t(Tk::Ps1Res), t(Tk::Ps1Order), t(Tk::Ps1Hud), t(Tk::ReplacedTextures), t(Tk::GroundDepth), t(Tk::Decals), t(Tk::QuadFix), t(Tk::WholeQuads),
                t(Tk::SkyDome), t(Tk::TitleLogoDepth), t(Tk::Perspective), t(Tk::TransLayers)];
            if b.ps1_extras {
                v.push(Item::Base);
                if !b.europe { v.push(Item::LangScreen); }
                v.extend([t(Tk::Ps1Sounds), t(Tk::Ps1Speech)]);
            }
            v
        }
    }
}

/// lines on screen at once, the way back included, when nothing of the game's stands below
pub const PAGE_LINES: usize = 9;
/// the lines that end above the pause's counters in the middle (golden carrots and clocks, the game's function 0x449d80; `carrots`,
/// `clocks`: how many there are in this level, 0 = the counter is not shown). Two counters stand one above the other, so the upper
/// one is higher than a single one; the heights are the same at every picture width
pub fn lines_above_counters(carrots: u8, clocks: u8) -> usize {
    match (carrots != 0, clocks != 0) { (true, true) => 5, (false, false) => PAGE_LINES, _ => 8 }
}
/// a submenu's rows without those that do nothing now (PortMenu::hidden_rows)
pub fn rows_without(s: Sub, b: Build, hidden: &[Item]) -> Vec<Item> { rows(s, b).into_iter().filter(|i| !hidden.contains(i)).collect() }

/// the settings key of a game-affecting toggle row (settings::GAME_AFFECTING); the other rows change no game state
pub fn affecting_key(it: Item) -> Option<&'static str> {
    Some(match it {
        Item::Toggle(Tk::Widescreen) => "widescreen", Item::Toggle(Tk::JumpBuffer) => "jump_buffer",
        Item::Toggle(Tk::WiderActivation) => "wider_activation", Item::Toggle(Tk::SoundFixes) => "sound_fixes", Item::Toggle(Tk::SoundSides) => "sound_sides", Item::Toggle(Tk::SoundLevels) => "sound_levels", Item::Toggle(Tk::MusicPlaysOn) => "music_plays_on", Item::Toggle(Tk::PauseDarkens) => "pause_darkens", Item::Toggle(Tk::NoStrays) => "no_strays",
        Item::Toggle(Tk::RestyledMenus) => "restyled_menus", Item::Toggle(Tk::Ps1TexColours) => "ps1_tex_colours",
        Item::Toggle(Tk::Fog) => "fog", Item::Toggle(Tk::DrawDistance) => "draw_distance",
        Item::Toggle(Tk::ButtonIcons) => "button_icons", Item::Toggle(Tk::KeepLayout) => "keep_layout",
        Item::Toggle(Tk::Ps1Hud) => "ps1_hud",
        _ => return None,
    })
}
/// locked while a recording runs (12.7b item 1; Coordinator 2026-12-20: every game-affecting row, ChangesGameplay and
/// AltersGameMemory, since both change what a replay of the recording sees)
pub fn locked_while_recording(it: Item) -> bool {
    // the Preset row switches game-affecting keys (restyled_menus, keep_layout, button_icons) at once (review 2026-12-21 finding 6)
    it == Item::Preset || affecting_key(it).and_then(crate::settings::game_effect).is_some()
}

pub fn game_mark(it: Item) -> bool {
    matches!(it, Item::Toggle(Tk::Widescreen) | Item::Toggle(Tk::WiderActivation) | Item::Toggle(Tk::JumpBuffer))
}

/// `row`: the selected line (the last one is the way back), `first`: the topmost line on screen
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Screen {
    Top { row: u8, first: u8 },
    Page { sub: Sub, row: u8, first: u8 },
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum PageAct {
    None,
    Change(Item, Nav),
    Close,
}

#[derive(Clone, Debug)]
pub struct Pages {
    pub screen: Screen,
    pub b: Build,
    pub recording: bool,
    pub locked: fn(Item) -> bool,
    /// rows left out because they do nothing with the settings as they are
    pub hidden: Vec<Item>,
    /// lines on screen at once
    pub lines: usize,
    /// the Preset is the first line of the first list; false = where the recordings made before 0.4.2 have it, first on Graphics
    pub preset_first: bool,
}

impl Pages {
    pub fn new(b: Build, recording: bool, locked: fn(Item) -> bool) -> Pages {
        Pages { screen: Screen::Top { row: 0, first: 0 }, b, recording, locked, hidden: Vec::new(), lines: PAGE_LINES, preset_first: true }
    }
    /// the rows of a page, those left out not included
    pub fn page_rows(&self, sub: Sub) -> Vec<Item> {
        let mut v = rows_without(sub, self.b, &self.hidden);
        if sub == Sub::Graphics && !self.preset_first { v.insert(0, Item::Preset); }
        v
    }
    /// the lines above the pages' names on the first list
    pub fn above(&self) -> usize { self.preset_first as usize }
    fn top_lines(&self) -> usize { self.above() + SUBS.len() + 1 }
    /// the topmost line so that `row` of `n` lines is on screen, moved no more than needed
    fn first(&self, row: u8, first: u8, n: usize) -> u8 {
        let k = self.lines.max(2) as u8;
        let f = if row < first { row } else if row >= first + k { row + 1 - k } else { first };
        f.min((n as u8).saturating_sub(k))
    }
    fn on(&mut self, row: u8) {
        self.screen = match self.screen {
            Screen::Top { first, .. } => Screen::Top { row, first: self.first(row, first, self.top_lines()) },
            Screen::Page { sub, first, .. } => Screen::Page { sub, row, first: self.first(row, first, self.page_rows(sub).len() + 1) },
        };
    }
    fn top_at(&mut self, sub: Sub) { self.screen = Screen::Top { row: 0, first: 0 }; self.on((self.above() + SUBS.iter().position(|&s| s == sub).unwrap_or(0)) as u8); }

    /// opens the page that has `it`, on its row (back from one of the game's own screens)
    pub fn go_to(&mut self, it: Item) {
        if it == Item::Preset && self.preset_first { self.screen = Screen::Top { row: 0, first: 0 }; return; }
        for sub in SUBS {
            if let Some(row) = self.page_rows(sub).iter().position(|x| *x == it) {
                if !matches!(self.screen, Screen::Page { sub: s, .. } if s == sub) { self.screen = Screen::Page { sub, row: 0, first: 0 }; }
                self.on(row as u8);
                return;
            }
        }
    }

    /// leaves `hidden` out from now on; the selection stays on its row (or on the way back), wherever that is now
    pub fn hide(&mut self, hidden: Vec<Item>) {
        if hidden == self.hidden { return; }
        let on = match self.screen { Screen::Page { row, .. } => self.current_items().get(row as usize).copied(), _ => None };
        self.hidden = hidden;
        let Screen::Page { sub, .. } = self.screen else { return };
        let v = self.page_rows(sub);
        self.on(on.and_then(|it| v.iter().position(|x| *x == it)).unwrap_or(v.len()) as u8);
    }

    /// the lines of the open list (the way back included), the selected one, the first on screen and how many are on screen
    pub fn view(&self) -> (usize, usize, usize, usize) {
        let (n, row, first) = match self.screen {
            Screen::Top { row, first } => (self.top_lines(), row, first),
            Screen::Page { row, first, .. } => (self.current_items().len() + 1, row, first),
        };
        (n, row as usize, first as usize, n.min(self.lines.max(2)))
    }

    pub fn nav(&mut self, n: Nav) -> PageAct {
        let (lines, row, _, shown) = self.view();
        match n {
            Nav::Up => { self.on(((row + lines - 1) % lines) as u8); return PageAct::None; }
            Nav::Down => { self.on(((row + 1) % lines) as u8); return PageAct::None; }
            // the page keys (Tab, Page Up / Down, the shoulder buttons): one screenful, no wrap
            Nav::PrevTab => { self.on(row.saturating_sub(shown - 1) as u8); return PageAct::None; }
            Nav::NextTab => { self.on((row + shown - 1).min(lines - 1) as u8); return PageAct::None; }
            _ => {}
        }
        match self.screen {
            Screen::Top { .. } => match n {
                // the Preset: as a row of a page
                Nav::Left | Nav::Right | Nav::Confirm if row < self.above() => if self.recording && (self.locked)(Item::Preset) { PageAct::None } else { PageAct::Change(Item::Preset, n) },
                Nav::Confirm if row < lines - 1 => { self.screen = Screen::Page { sub: SUBS[row - self.above()], row: 0, first: 0 }; PageAct::None }
                Nav::Confirm | Nav::Back => PageAct::Close,
                _ => PageAct::None,
            },
            Screen::Page { sub, .. } => {
                let item = self.current_items().get(row).copied();
                match (n, item) {
                    (Nav::Back, _) | (Nav::Confirm, None) => { self.top_at(sub); PageAct::None }
                    (_, Some(it)) if !(self.recording && (self.locked)(it)) => PageAct::Change(it, n),
                    _ => PageAct::None,
                }
            }
        }
    }

    /// the open page's rows, the way back not included
    pub fn current_items(&self) -> Vec<Item> {
        match self.screen { Screen::Top { .. } => vec![], Screen::Page { sub, .. } => self.page_rows(sub) }
    }
}

/// one line of the open list as the drawing gets it
#[derive(Clone, Debug, PartialEq)]
pub enum Line { /** an entry of the list of pages */ Entry(String), /** a setting on the list of pages */ TopRow(String, String), Row(String, String), /** a volume: its value is a bar */ Bar(String, String), /** the way back */ Return }
/// what is on screen of the open list
#[derive(Clone, Debug, PartialEq)]
pub struct PageText { pub header: String, pub lines: Vec<Line>, /** the selected line, counted from the first on screen */ pub sel: usize, /** there are lines above / below */ pub more: (bool, bool) }

/// the game's own option-screen layout, read from its Video page: header y -66 colour 1 centred; rows from y -53, 12 apart; names
/// left-aligned at x -180, values at x 35; "Return" centred; the selected name colour 0 with its value 2, everything else 3
pub const HEADER_Y: i32 = -66;
pub const ROW0_Y: i32 = -53;
pub const ROW_STEP: i32 = 12;
pub const LABEL_X: i32 = -180;
pub const VALUE_X: i32 = 35;
/// the scroll mark stands left of the names
pub const MARK_X: i32 = LABEL_X - 16;

/// the game's Sound screen bar text for a volume (MENU-HIRES 12.7 open point SP1, settled 2026-12-21): the screen selects a row of its
/// bar menu (action 126, 0x42e2f0: music / 5 - 10; action 127, 0x42e320: fx / 10) and shows that row's string: "Off" for row 0,
/// otherwise one "I" per row (the strings read with TEXTLOG from the running game: row 0 "Off", 1 "I", 10 "IIIIIIIIII")
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Volume { Music, Fx }
pub fn volume_row(kind: Volume, raw: i32) -> i32 { match kind { Volume::Music => raw / 5 - 10, Volume::Fx => raw / 10 } }
pub fn volume_bars(kind: Volume, raw: i32) -> String {
    let n = volume_row(kind, raw);
    if n <= 0 { "Off".into() } else { "I".repeat(n as usize) }
}

use crate::lettering;
/// the open page as the game's glyph records (draw-only: what pause_render_text hands the overlay)
pub fn page_records(mem: &sim::mem::Mem, base: u32, t: &PageText) -> Vec<[u8; 8]> {
    let g = |t: &str, x: i32, centre: bool, y: i32, col: u8| crate::menuhost::game_glyphs(mem, base, t, x, centre, y, col);
    let mut v = g(&t.header, 0, true, HEADER_Y, lettering::HEADING);
    for (i, line) in t.lines.iter().enumerate() {
        let y = ROW0_Y + ROW_STEP * i as i32;
        let on = i == t.sel;
        let col = if on { lettering::CHOSEN } else { lettering::NOT_CHOSEN };
        match line {
            Line::Row(label, val) | Line::TopRow(label, val) | Line::Bar(label, val) => {
                v.extend(g(label, LABEL_X, false, y, col));
                v.extend(g(val, VALUE_X, false, y, lettering::of_value(on, matches!(line, Line::Bar(..)))));
            }
            // the list of pages: left-aligned at the names' x (a centred list ran over the pause's own shield decoration)
            Line::Entry(label) => v.extend(g(label, LABEL_X, false, y, col)),
            Line::Return => v.extend(g(crate::i18n::tr("Return"), 0, true, y, col)),
        }
    }
    v
}
/// the scroll marks: (x, y, points up) beside the first and the last line on screen
pub fn marks(t: &PageText, x: i32, row0: i32, step: i32) -> Vec<(i32, i32, bool)> {
    let mut v = Vec::new();
    if t.more.0 { v.push((x, row0, true)); }
    if t.more.1 { v.push((x, row0 + step * (t.lines.len() as i32 - 1), false)); }
    v
}

// The title's Settings (2026-12-23;
// sketch agreed, with an animation for the size change): the title's own gold frame, taller, with the rows in the
// title's letters and colours (0 white, 1 yellow; the selected row blinks as the title's words do).
pub const TITLE_HEADER_Y: i32 = -85;
pub const TITLE_ROW0_Y: i32 = -68;
/// nine lines, Go back included, end above the copyright lines (their top is 70 units below the middle)
pub const TITLE_ROW_STEP: i32 = 12;
/// labels start and values end here; the frame's inner edge is about 220 units from the middle
pub const TITLE_EDGE_X: i32 = 205;
pub const TITLE_MARK_X: i32 = -TITLE_EDGE_X - 14;
/// the longest bar, ten steps
pub const FULL_BAR: &str = "IIIIIIIIII";
/// where the bars of the title's page start: the full one, `full` wide, ends at the edge
pub fn bar_x(full: i32) -> i32 { TITLE_EDGE_X - full }
/// the frame's bottom edge (units of 240 per picture height, from the middle) around `lines` lines
pub fn title_frame_bottom(lines: usize) -> f32 { (TITLE_ROW0_Y + TITLE_ROW_STEP * (lines as i32 - 1)) as f32 + 20.0 }
/// the open page of the title's Settings as glyph records. `back`: the game's own "Go back" records in its language (any y; empty =
/// the port's word); `lit`: the blink's bright phase
pub fn title_records(mem: &sim::mem::Mem, base: u32, t: &PageText, back: &[[u8; 8]], lit: bool) -> Vec<[u8; 8]> {
    let g = |t: &str, x: i32, centre: bool, y: i32, col: u8| crate::menuhost::game_glyphs(mem, base, t, x, centre, y, col);
    let mut v = g(&t.header, 0, true, TITLE_HEADER_Y, 1);
    for (i, line) in t.lines.iter().enumerate() {
        let y = TITLE_ROW0_Y + TITLE_ROW_STEP * i as i32;
        let col = (i == t.sel && lit) as u8;
        match line {
            Line::Entry(label) => v.extend(g(label, 0, true, y, col)),
            // centred as the names below it
            Line::TopRow(label, val) => v.extend(g(&format!("{label}: {val}"), 0, true, y, col)),
            Line::Row(label, val) => {
                v.extend(g(label, -TITLE_EDGE_X, false, y, col));
                let w = crate::menuhost::game_text_width(mem, val);
                v.extend(g(val, TITLE_EDGE_X - w, false, y, col));
            }
            // a bar (and its "Off") starts where the full bar does and grows to the right, as on the pause page
            Line::Bar(label, val) => {
                v.extend(g(label, -TITLE_EDGE_X, false, y, col));
                v.extend(g(val, bar_x(crate::menuhost::game_text_width(mem, FULL_BAR)), false, y, col));
            }
            Line::Return if back.is_empty() => v.extend(g(crate::i18n::tr("Return"), 0, true, y, col)),
            Line::Return => v.extend(back.iter().map(|r| { let mut r = *r; r[6] = y as i8 as u8; r[7] = col; r })),
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    fn b() -> Build { Build { europe: true, ps1_extras: false, release: true, english_game: false } }
    fn pages(lines: usize) -> Pages { Pages { lines, ..Pages::new(b(), false, locked_while_recording) } }
    /// as in a replay of a recording made before 0.4.2
    fn old(lines: usize) -> Pages { Pages { preset_first: false, ..pages(lines) } }
    #[test]
    fn every_row_once_and_in_order() {
        assert_eq!(SUBS.map(sub_name), ["Video", "Controls", "Sound", "Graphics", "Game fixes", "Menus", "Advanced"]);
        let all: Vec<Item> = SUBS.iter().flat_map(|&s| rows(s, b())).collect();
        for (i, a) in all.iter().enumerate() { assert!(!all[..i].contains(a), "{a:?} twice"); }
        assert!(!all.contains(&Item::Preset), "the Preset is on the first list");
        assert_eq!(old(9).page_rows(Sub::Graphics)[..2], [Item::Preset, Item::Shadows]);
        assert_eq!(old(9).page_rows(Sub::Graphics)[1..], pages(9).page_rows(Sub::Graphics));
        assert_eq!(rows(Sub::Controls, b())[..2], [Item::Joystick, Item::Keyboard]);
        assert_eq!(rows(Sub::Sound, b())[..2], [Item::Music, Item::Fx]);
        assert!(!rows(Sub::Sound, Build { english_game: true, ..b() }).contains(&Item::Toggle(Tk::EnglishSpeech)));
        assert!(!rows(Sub::Menus, Build { europe: false, ..b() }).contains(&Item::LangScreen));
    }
    /// how many lines the counters in the middle leave, and that the lines end above them (the counters' upper edges: perf04-settings-pages-list.md)
    #[test]
    fn lines_by_the_counters() {
        assert_eq!([(0, 0), (22, 0), (0, 9), (22, 9)].map(|(c, k)| lines_above_counters(c, k)), [9, 8, 8, 5]);
    }
    /// every page x every window: the selected line is on screen after every press, a press moves by one, the window by at most one
    /// except where the list wraps, the ends wrap, and the window is always full
    #[test]
    fn the_list_scrolls_with_the_selection() {
        for lines in [5, 8, 9] { for top in [None, Some(0), Some(1), Some(2), Some(3), Some(4), Some(5), Some(6)] { for down in [true, false] { for before in [false, true] {
            let mut p = if before { old(lines) } else { pages(lines) };
            if let Some(s) = top { p.screen = Screen::Page { sub: SUBS[s], row: 0, first: 0 }; }
            let (n, ..) = p.view(); let mut was = p.view();
            assert_eq!((was.1, was.2, was.3), (0, 0, n.min(lines)));
            for _ in 0..2 * n + 3 {
                p.nav(if down { Nav::Down } else { Nav::Up });
                let v = p.view(); let (_, row, first, shown) = v;
                assert_eq!(row, if down { (was.1 + 1) % n } else { (was.1 + n - 1) % n });
                assert!(row >= first && row < first + shown && first + shown <= n, "{v:?}");
                assert!(row.abs_diff(was.1) != 1 || first.abs_diff(was.2) <= 1, "{was:?} -> {v:?}");
                was = v;
            }
        } } } }
    }
    #[test]
    fn back_goes_one_step_to_the_row_it_came_from() {
        for (i, &s) in SUBS.iter().enumerate() { for confirm in [false, true] { for (lines, before) in [(5, false), (9, false), (5, true), (9, true)] {
            let mut p = if before { old(lines) } else { pages(lines) }; let i = i + p.above();
            for _ in 0..i { p.nav(Nav::Down); }
            assert_eq!(p.nav(Nav::Confirm), PageAct::None);
            assert!(matches!(p.screen, Screen::Page { sub, row: 0, first: 0 } if sub == s));
            if confirm { p.nav(Nav::Up); assert_eq!(p.nav(Nav::Confirm), PageAct::None); } else { p.nav(Nav::Down); assert_eq!(p.nav(Nav::Back), PageAct::None); }
            let (_, row, first, shown) = p.view();
            assert!(matches!(p.screen, Screen::Top { .. }) && row == i && row >= first && row < first + shown, "{s:?}: {:?}", p.screen);
            assert_eq!(p.nav(Nav::Back), PageAct::Close);
        } } }
        let mut p = pages(9); p.nav(Nav::Up); assert_eq!(p.nav(Nav::Confirm), PageAct::Close, "Return on the list of pages");
    }
    /// Settings opens on the Preset: Left, Right and Confirm are the row's, Down goes to Video, Back closes; locked while recording
    #[test]
    fn the_preset_is_the_first_line() {
        for lines in [5, 8, 9] {
            let mut p = pages(lines);
            assert_eq!((p.view().0, p.view().1), (9, 0));
            for n in [Nav::Left, Nav::Right, Nav::Confirm] { assert_eq!(p.nav(n), PageAct::Change(Item::Preset, n)); assert_eq!(p.view().1, 0); }
            p.nav(Nav::Down); assert_eq!(p.nav(Nav::Right), PageAct::None); assert_eq!(p.nav(Nav::Confirm), PageAct::None);
            assert!(matches!(p.screen, Screen::Page { sub: Sub::Video, .. }));
            p.go_to(Item::Preset); assert_eq!(p.screen, Screen::Top { row: 0, first: 0 }); assert_eq!(p.nav(Nav::Back), PageAct::Close);
            let mut p = Pages { recording: true, ..pages(lines) };
            for n in [Nav::Left, Nav::Right, Nav::Confirm] { assert_eq!(p.nav(n), PageAct::None); }
            // an older recording's presses find what they found: Video first, the Preset on Graphics
            let mut p = old(lines); assert_eq!(p.view().0, 8);
            for _ in 0..3 { p.nav(Nav::Down); } p.nav(Nav::Confirm);
            assert_eq!(p.nav(Nav::Right), PageAct::Change(Item::Preset, Nav::Right));
        }
        let t = PageText { header: "x".into(), lines: vec![Line::Return; 9], sel: 0, more: (false, false) };
        assert!(title_frame_bottom(t.lines.len()) < 60.0, "the longer list stays clear of the name in the picture");
    }
    #[test]
    fn page_keys_move_a_screenful_and_stop_at_the_ends() {
        let mut p = pages(5); p.screen = Screen::Page { sub: Sub::Advanced, row: 0, first: 0 };
        let n = p.view().0;
        p.nav(Nav::PrevTab); assert_eq!(p.view().1, 0);
        p.nav(Nav::NextTab); assert_eq!((p.view().1, p.view().2), (4, 0));
        p.nav(Nav::NextTab); assert_eq!((p.view().1, p.view().2), (8, 4));
        for _ in 0..20 { p.nav(Nav::NextTab); } assert_eq!(p.view().1, n - 1);
    }
    #[test]
    fn changes_locks_and_hidden_rows() {
        let mut p = pages(5);
        p.go_to(Item::Fx);
        assert_eq!(p.nav(Nav::Right), PageAct::Change(Item::Fx, Nav::Right));
        // a row further down is on screen at once; a row above it goes: the selection stays on its row
        let last = *rows(Sub::Advanced, b()).last().unwrap();
        p.go_to(last);
        let on = |p: &Pages| p.current_items().get(p.view().1).copied();
        assert_eq!(on(&p), Some(last)); assert!(p.view().1 < p.view().2 + p.view().3);
        p.hide(vec![Item::Toggle(Tk::Smooth), Item::Toggle(Tk::HighRes)]);
        assert_eq!(on(&p), Some(last)); assert!(p.view().1 < p.view().2 + p.view().3 && p.view().2 + p.view().3 <= p.view().0);
        p.hide(vec![last]); assert_eq!(on(&p), None, "the row itself goes: the way back"); assert_eq!(p.view().1 + 1, p.view().0);
        // while recording a gameplay row does nothing
        let mut p = Pages { recording: true, ..pages(9) };
        p.go_to(Item::Toggle(Tk::JumpBuffer)); assert_eq!(p.nav(Nav::Right), PageAct::None);
        p.go_to(Item::Fx); assert_ne!(p.nav(Nav::Right), PageAct::None);
    }
    /// the title's volume bars start at one place whatever the volume, and the full one ends at the edge
    #[test]
    fn bars_grow_to_the_right() {
        let mut mem = sim::mem::Mem::default();
        mem.push_region(0x4a0000, vec![0u8; 0x60000].into());
        mem.set_u32(0x4efb88, 1.0f32.to_bits());
        for c in b"IOf" { mem.set_u8(0x4ae3a8 + *c as u32, 1 + c % 7); mem.set_u8(0x4ae3a8 + 0x100 + *c as u32, 8); }
        let x = |raw: i32| { let t = PageText { header: String::new(), lines: vec![Line::Bar(String::new(), volume_bars(Volume::Fx, raw))], sel: 0, more: (false, false) };
            let r = title_records(&mem, 0, &t, &[], false); (r.len(), i16::from_le_bytes([r[0][4], r[0][5]])) };
        let all: Vec<_> = (0..=10).map(|n| x(10 * n)).collect();
        assert_eq!(all.iter().map(|a| a.0).collect::<Vec<_>>(), [3, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10], "Off, then a bar a step");
        assert!(all.iter().all(|a| a.1 == all[0].1), "{all:?}");
        assert_eq!(volume_bars(Volume::Fx, 100), FULL_BAR); assert_eq!(volume_bars(Volume::Music, 100), FULL_BAR);
    }
    #[test]
    fn marks_and_the_title_frame() {
        let t = |n: usize, more| PageText { header: "x".into(), lines: vec![Line::Return; n], sel: 0, more };
        assert_eq!(marks(&t(5, (false, false)), MARK_X, ROW0_Y, ROW_STEP), []);
        assert_eq!(marks(&t(5, (true, true)), MARK_X, ROW0_Y, ROW_STEP), [(-196, -53, true), (-196, -5, false)]);
        assert_eq!(marks(&t(9, (false, true)), TITLE_MARK_X, TITLE_ROW0_Y, TITLE_ROW_STEP), [(TITLE_MARK_X, -68 + 96, false)]);
        assert!(title_frame_bottom(9) < 60.0, "clear of the name in the picture");
    }
}
