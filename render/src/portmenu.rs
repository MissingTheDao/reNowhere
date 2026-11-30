//! The port's pause menu (PLAN 7d, user 2026-11-25: pausing opens the options directly, sections as buttons Game / Video / Controls): state, navigation and the text lines (markup of the game's text engine on its 512x240 screen) the overlay draws.

use crate::settings::{PortSettings, Preset, RightStick, Glyphs};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Nav { Up, Down, Left, Right, Confirm, Back, PrevTab, NextTab }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act { MusicUp, MusicDown, FxUp, FxDown, Fullscreen(bool), Close, Resume, QuitGame, Resolution(u32, u32), Layout(u8), LayoutScreen, FrameRate(i32, bool) }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Page { Settings, Quit }

/// a row's value as the overlay draws it
#[derive(Clone, Debug, PartialEq)]
pub enum Value { Text(String), Gauge(u8) }   // Gauge: filled steps 0..=10

#[derive(Clone, Debug, PartialEq)]
pub struct RowView { pub label: &'static str, pub value: Option<Value>, pub selected: bool }

/// what the overlay draws (menudraw::set_view)
#[derive(Clone, Debug, PartialEq)]
pub enum View {
    /// rows = the visible window rows[first .. first + rows.len()] of `total`; desc = one line about the selected row;
    /// restart = the selected setting takes effect after a restart
    Settings { tab: usize, rows: Vec<RowView>, first: usize, total: usize, desc: &'static str, restart: bool },
    /// the quit question; yes = "Yes" selected
    Quit { yes: bool },
}

/// rows shown at once (the Video tab scrolls)
pub const VISIBLE: usize = 8;

#[derive(Clone, Debug)]
pub struct PortMenu {
    pub open: bool,
    pub tab: usize,
    pub row: usize,
    pub s: PortSettings,
    pub fullscreen: bool,
    pub page: Page,
    pub quit_yes: bool,
    /// the display's modes (largest first) and the current output size, for the Resolution row
    pub modes: Vec<(u32, u32)>,
    pub res: (u32, u32),
    /// the game's button layout (configuration 0..3, game+0x10051) and whether the menu is open over the title (there
    /// Confirm on Button layout opens the original controller-configuration screen)
    pub layout: u8,
    pub on_title: bool,
}

impl Default for PortMenu {
    fn default() -> Self {
        Self {
            open: false,
            tab: 0,
            row: 0,
            s: PortSettings::default(),
            fullscreen: false,
            page: Page::Settings,
            quit_yes: false,
            modes: Vec::new(),
            res: (1280, 720),
            layout: 0,
            on_title: false,
        }
    }
}

/// the pause menu's sections (user 2026-11-30, layout A: Video split into Display and Graphics, no scrolling): the name,
/// the settings tab its rows belong to (0 Game, 1 Video, 2 Controls; the row logic keeps those numbers) and the rows in
/// the order they are drawn and walked (two columns, top to bottom then the second column; Game: the volumes, then the
/// action row Continue / Quit Game)
pub const TABS: [&str; 4] = ["Game", "Display", "Graphics", "Controls"];
pub const SECTIONS: [(usize, &[usize]); 4] = [(0, &[1, 2, 0, 3]), (1, &[0, 2, 3, 1, 12, 8]), (1, &[4, 5, 6, 7, 9, 10, 11]), (2, &[0, 1, 2])];

impl PortMenu {
    /// the section showing (tab, row) and the row's place in it
    pub fn section(&self) -> (usize, usize) {
        SECTIONS.iter().enumerate().find_map(|(i, (t, rows))| (*t == self.tab).then(|| rows.iter().position(|&r| r == self.row).map(|p| (i, p))).flatten()).unwrap_or((0, 0))
    }
    /// the first row selected when a section opens (Game: Continue)
    fn section_start(sec: usize) -> usize { if sec == 0 { 0 } else { SECTIONS[sec].1[0] } }

    pub fn open_pause(&mut self, s: PortSettings, fullscreen: bool) {
        self.open = true;
        self.tab = 0;
        self.row = 0;
        self.page = Page::Settings;
        self.s = s;
        self.fullscreen = fullscreen;
    }

    pub fn nav(&mut self, n: Nav) -> Vec<Act> {
        if !self.open {
            return vec![];
        }

        match self.page {
            Page::Quit => {
                match n {
                    Nav::Left | Nav::Right => {
                        self.quit_yes = !self.quit_yes;
                        vec![]
                    }
                    Nav::Confirm if self.quit_yes => {
                        self.open = false;
                        vec![Act::QuitGame]
                    }
                    Nav::Confirm | Nav::Back => {
                        self.page = Page::Settings;
                        vec![]
                    }
                    _ => vec![],
                }
            }
            Page::Settings => {
                match n {
                    // walk the section's rows in drawing order; sections in the tab row
                    Nav::Up | Nav::Down => {
                        let (sec, p) = self.section();
                        let rows = SECTIONS[sec].1;
                        let p = if n == Nav::Up { (p + rows.len() - 1) % rows.len() } else { (p + 1) % rows.len() };
                        self.row = rows[p];
                        vec![]
                    }
                    Nav::PrevTab | Nav::NextTab => {
                        let (sec, _) = self.section();
                        let sec = if n == Nav::PrevTab { (sec + TABS.len() - 1) % TABS.len() } else { (sec + 1) % TABS.len() };
                        self.tab = SECTIONS[sec].0;
                        self.row = Self::section_start(sec);
                        vec![]
                    }
                    Nav::Back => {
                        self.open = false;
                        vec![Act::Resume]
                    }
                    Nav::Confirm => {
                        match self.tab {
                            0 => match self.row {
                                0 => { // Continue
                                    self.open = false;
                                    vec![Act::Resume]
                                }
                                3 => { // Quit Game
                                    self.page = Page::Quit;
                                    self.quit_yes = false;
                                    vec![]
                                }
                                _ => {
                                    self.nav(Nav::Right)
                                }
                            }
                            1 if self.row == 3 => self.next_resolution(Nav::Right),
                            1 if self.row == 12 => self.next_rate(Nav::Right),
                            1 if self.row == 9 => { self.s.ps1_res = !self.s.ps1_res; vec![] }
                            1 if self.row == 10 => { self.s.ps1_light = !self.s.ps1_light; vec![] }
                            1 if self.row == 11 => { self.s.ps1_blend = !self.s.ps1_blend; vec![] }
                            1 => {
                                // rows past the Resolution row (3) keep their old numbers here
                                match if self.row > 3 { self.row - 1 } else { self.row } {
                                    0 => { // Style
                                        self.s.preset = match self.s.preset {
                                            Preset::Original => Preset::Modern,
                                            Preset::Modern => Preset::Ps1,
                                            Preset::Ps1 => Preset::Original,
                                        };
                                        vec![]
                                    }
                                    1 => { // Widescreen
                                        self.s.widescreen = !self.s.widescreen;
                                        vec![]
                                    }
                                    2 => { // Display
                                        self.fullscreen = !self.fullscreen;
                                        vec![Act::Fullscreen(self.fullscreen)]
                                    }
                                    3 => { // Smooth motion
                                        self.s.smooth = !self.s.smooth;
                                        vec![]
                                    }
                                    4 => { // Anti-aliasing
                                        const C: [u32; 4] = [1, 2, 4, 8];
                                        let i = C.iter().position(|&v| v == self.s.msaa).unwrap_or(2);
                                        self.s.msaa = C[(i + 1) % 4];
                                        vec![]
                                    }
                                    5 => { // Perspective fix
                                        self.s.perspective = !self.s.perspective;
                                        vec![]
                                    }
                                    6 => { // Fade-in
                                        const C: [f32; 5] = [0.0, -1.0, 0.5, 1.0, 2.0];
                                        let i = C.iter().position(|&v| v == self.s.fade_in).unwrap_or(1);
                                        self.s.fade_in = C[(i + 1) % 5];
                                        vec![]
                                    }
                                    7 => { // HUD at edges
                                        self.s.hud_edges = !self.s.hud_edges;
                                        vec![]
                                    }
                                    _ => vec![],
                                }
                            }
                            2 => {
                                match self.row {
                                    0 => { // Right stick camera
                                        self.s.right_stick = match self.s.right_stick {
                                            RightStick::Off => RightStick::Digital,
                                            RightStick::Digital => RightStick::Analog,
                                            RightStick::Analog => RightStick::Off,
                                        };
                                        vec![]
                                    }
                                    1 => { // Button icons
                                        self.s.glyphs = match self.s.glyphs {
                                            Glyphs::Auto => Glyphs::PlayStation,
                                            Glyphs::PlayStation => Glyphs::Xbox,
                                            Glyphs::Xbox => Glyphs::Nintendo,
                                            Glyphs::Nintendo => Glyphs::Keyboard,
                                            Glyphs::Keyboard => Glyphs::Auto,
                                        };
                                        vec![]
                                    }
                                    2 => { // Button layout: on the title the original controller-configuration screen, else the next configuration
                                        if self.on_title { self.open = false; vec![Act::LayoutScreen] }
                                        else { self.layout = (self.layout + 1) % 4; vec![Act::Layout(self.layout)] }
                                    }
                                    _ => vec![],
                                }
                            }
                            _ => vec![],
                        }
                    }
                    Nav::Left | Nav::Right => {
                        match self.tab {
                            0 => match self.row {
                                // the action row: Continue <-> Quit Game (layout A, 2026-11-30)
                                0 | 3 => { self.row = 3 - self.row; vec![] }
                                1 => { // Music Volume
                                    if n == Nav::Right {
                                        vec![Act::MusicUp]
                                    } else {
                                        vec![Act::MusicDown]
                                    }
                                }
                                2 => { // Sound FX
                                    if n == Nav::Right {
                                        vec![Act::FxUp]
                                    } else {
                                        vec![Act::FxDown]
                                    }
                                }
                                _ => vec![],
                            },
                            1 if self.row == 3 => self.next_resolution(n),
                            1 if self.row == 12 => self.next_rate(n),
                            1 if self.row == 9 => { self.s.ps1_res = !self.s.ps1_res; vec![] }
                            1 if self.row == 10 => { self.s.ps1_light = !self.s.ps1_light; vec![] }
                            1 if self.row == 11 => { self.s.ps1_blend = !self.s.ps1_blend; vec![] }
                            1 => match if self.row > 3 { self.row - 1 } else { self.row } {
                                0 => { // Style
                                    if n == Nav::Right {
                                        self.s.preset = match self.s.preset {
                                            Preset::Original => Preset::Modern,
                                            Preset::Modern => Preset::Ps1,
                                            Preset::Ps1 => Preset::Original,
                                        };
                                    } else {
                                        self.s.preset = match self.s.preset {
                                            Preset::Original => Preset::Ps1,
                                            Preset::Modern => Preset::Original,
                                            Preset::Ps1 => Preset::Modern,
                                        };
                                    }
                                    vec![]
                                }
                                1 => { // Widescreen
                                    self.s.widescreen = !self.s.widescreen;
                                    vec![]
                                }
                                2 => { // Display
                                    self.fullscreen = !self.fullscreen;
                                    vec![Act::Fullscreen(self.fullscreen)]
                                }
                                3 => { // Smooth motion
                                    self.s.smooth = !self.s.smooth;
                                    vec![]
                                }
                                4 => { // Anti-aliasing
                                    const C: [u32; 4] = [1, 2, 4, 8];
                                    let i = C.iter().position(|&v| v == self.s.msaa).unwrap_or(2);
                                    if n == Nav::Right {
                                        self.s.msaa = C[(i + 1) % 4];
                                    } else {
                                        self.s.msaa = C[(i + 3) % 4];
                                    }
                                    vec![]
                                }
                                5 => { // Perspective fix
                                    self.s.perspective = !self.s.perspective;
                                    vec![]
                                }
                                6 => { // Fade-in
                                    const C: [f32; 5] = [0.0, -1.0, 0.5, 1.0, 2.0];
                                    let i = C.iter().position(|&v| v == self.s.fade_in).unwrap_or(1);
                                    if n == Nav::Right {
                                        self.s.fade_in = C[(i + 1) % 5];
                                    } else {
                                        self.s.fade_in = C[(i + 4) % 5];
                                    }
                                    vec![]
                                }
                                7 => { // HUD at edges
                                    self.s.hud_edges = !self.s.hud_edges;
                                    vec![]
                                }
                                _ => vec![],
                            },
                            2 => match self.row {
                                0 => { // Right stick camera
                                    if n == Nav::Right {
                                        self.s.right_stick = match self.s.right_stick {
                                            RightStick::Off => RightStick::Digital,
                                            RightStick::Digital => RightStick::Analog,
                                            RightStick::Analog => RightStick::Off,
                                        };
                                    } else {
                                        self.s.right_stick = match self.s.right_stick {
                                            RightStick::Off => RightStick::Analog,
                                            RightStick::Digital => RightStick::Off,
                                            RightStick::Analog => RightStick::Digital,
                                        };
                                    }
                                    vec![]
                                }
                                1 => { // Button icons
                                    if n == Nav::Right {
                                        self.s.glyphs = match self.s.glyphs {
                                            Glyphs::Auto => Glyphs::PlayStation,
                                            Glyphs::PlayStation => Glyphs::Xbox,
                                            Glyphs::Xbox => Glyphs::Nintendo,
                                            Glyphs::Nintendo => Glyphs::Keyboard,
                                            Glyphs::Keyboard => Glyphs::Auto,
                                        };
                                    } else {
                                        self.s.glyphs = match self.s.glyphs {
                                            Glyphs::Auto => Glyphs::Keyboard,
                                            Glyphs::PlayStation => Glyphs::Auto,
                                            Glyphs::Xbox => Glyphs::PlayStation,
                                            Glyphs::Nintendo => Glyphs::Xbox,
                                            Glyphs::Keyboard => Glyphs::Nintendo,
                                        };
                                    }
                                    vec![]
                                }
                                2 => { // Button layout: the game's configuration 1..4 (its own remap 0x448fa0 applies it)
                                    self.layout = if n == Nav::Right { (self.layout + 1) % 4 } else { (self.layout + 3) % 4 };
                                    vec![Act::Layout(self.layout)]
                                }
                                _ => vec![],
                            },
                            _ => vec![],
                        }
                    }
                }
            }
        }
    }

    /// the rows' labels per tab; the row count is their number
    const LABELS: [&'static [&'static str]; 3] = [
            &["Continue", "Music Volume", "Sound FX", "Quit Game"],
            &["Style", "Widescreen", "Display", "Resolution", "Smooth motion", "Anti-aliasing", "Perspective fix", "Fade-in", "HUD at edges", "PS1 resolution", "PS1 brightness", "PS1 transparency", "Frame rate"],
            &["Right stick camera", "Button icons", "Button layout"],
        ];
    fn label_count(tab: usize) -> usize { Self::LABELS.get(tab).map_or(0, |l| l.len()) }

    fn label(tab: usize, r: usize) -> &'static str {
        Self::LABELS[tab][r]
    }

    /// the value text of a row; None for an action row (Continue, Quit Game)
    fn value(&self, r: usize, music: u32, fx: u32) -> Option<String> {
        let on = |b: bool| if b { "On" } else { "Off" }.to_string();
        Some(match (self.tab, r) {
            (0, 1) => if music < 50 { "Off".into() } else { "I".repeat(((music - 50) / 5).max(1) as usize) },
            (0, 2) => if fx == 0 { "Off".into() } else { "I".repeat((fx / 10) as usize) },
            (0, _) => return None,
            (2, 2) => format!("Configuration {}", self.layout + 1),
            (1, 0) => match self.s.preset { Preset::Original => "Original", Preset::Modern => "Modern", Preset::Ps1 => "PS1" }.into(),
            (1, 1) => on(self.s.widescreen),
            (1, 2) => if self.fullscreen { "Fullscreen" } else { "Windowed" }.into(),
            (1, 3) => format!("{} x {}", self.res.0, self.res.1),
            (1, 4) => on(self.s.smooth),
            (1, 5) => if self.s.msaa == 1 { "Off".into() } else { format!("{}x", self.s.msaa) },
            (1, 6) => on(self.s.perspective),
            (1, 7) => match self.s.fade_in { f if f == 0.0 => "Off", f if f < 0.0 => "On", f if f == 0.5 => "Soft fast", f if f == 2.0 => "Soft slow", _ => "Soft" }.into(),
            (1, 8) => on(self.s.hud_edges),
            (1, 9) => on(self.s.ps1_res),
            (1, 10) => on(self.s.ps1_light),
            (1, 12) => Self::rate_text(self.s.fps, self.s.vsync),
            (1, _) => on(self.s.ps1_blend),
            (_, 0) => match self.s.right_stick { RightStick::Off => "Off", RightStick::Digital => "Digital", RightStick::Analog => "Analog" }.into(),
            _ => match self.s.glyphs { Glyphs::Auto => "Auto", Glyphs::PlayStation => "PlayStation", Glyphs::Xbox => "Xbox", Glyphs::Nintendo => "Nintendo", Glyphs::Keyboard => "Keyboard" }.into(),
        })
    }

    /// Frame rate row (user 2026-11-27: "the 6 most used fps, unlimited, vsync"; advisor): Vsync, 30..240, 320 (user: "my framerate"), Unlimited
    const RATES: [(i32, bool); 9] = [(0, true), (30, true), (60, true), (120, true), (144, true), (165, true), (240, true), (320, true), (0, false)];
    fn rate_text(fps: i32, vsync: bool) -> String {
        match (fps, vsync) { (0, true) => match crate::sdlwin::with(|w| w.display_hz()).unwrap_or(0) { 0 => "Vsync".into(), hz => format!("Vsync ({hz} fps)") }, (0, false) => "Unlimited".into(), (n, true) => format!("{n} fps"), (n, false) => format!("{n} fps, no vsync") }
    }
    fn next_rate(&mut self, n: Nav) -> Vec<Act> {
        let len = Self::RATES.len();
        let j = match Self::RATES.iter().position(|&r| r == (self.s.fps, self.s.vsync)) {
            Some(i) => if n == Nav::Left { (i + len - 1) % len } else { (i + 1) % len },
            None => if n == Nav::Left { len - 1 } else { 0 },
        };
        (self.s.fps, self.s.vsync) = Self::RATES[j];
        vec![Act::FrameRate(self.s.fps, self.s.vsync)]
    }

    /// Resolution row: the next larger (Right) / smaller (Left) display mode
    fn next_resolution(&mut self, n: Nav) -> Vec<Act> {
        if self.modes.is_empty() { return vec![]; }
        let len = self.modes.len();
        let i = self.modes.iter().position(|&m| m == self.res).unwrap_or(0);
        let j = if n == Nav::Right { (i + len - 1) % len } else { (i + 1) % len };
        self.res = self.modes[j];
        self.s.resolution = Some(self.res);
        vec![Act::Resolution(self.res.0, self.res.1)]
    }

    pub fn restart_needed(&self) -> bool {
        self.page == Page::Settings && (self.tab == 1 && (self.row == 0 || self.row == 1 || self.row == 5 || self.row == 9 || self.row == 10 || self.row == 11))
    }

    const DESCS: [&'static [&'static str]; 3] = [
        &["Back to the game", "Volume of the music", "Volume of the sound effects", "Leave the level for the title screen"],
        &["Original PC look, Modern, or the PlayStation look", "Shows more of the scene on wide screens", "Fullscreen or a window",
          "Size of the window or the fullscreen mode", "Extra frames between the game's steps", "Smooths jagged edges",
          "Textures without the original's warping", "Objects fade in instead of popping up", "Counters at the edges of wide screens",
          "Draws at the PlayStation's 512 x 256", "Brighter world colours, as on the PlayStation", "The PlayStation's glows and see-through effects",
          "Frame rate limit; Vsync follows the display"],
        &["Turn the camera with the right stick", "Which controller's button pictures are shown", "The game's four button configurations"],
    ];

    /// what the overlay draws (replaces the earlier text lines, 2026-11-27 layout "side sections + description")
    pub fn view(&self, music: u32, fx: u32) -> Option<View> {
        if !self.open {
            return None;
        }

        match self.page {
            Page::Quit => Some(View::Quit { yes: self.quit_yes }),
            Page::Settings => {
                // layout A (2026-11-30): the whole section, in its drawing order; no scrolling
                let (sec, _) = self.section();
                let order = SECTIONS[sec].1;
                let n = order.len();
                let first = 0;
                let mut rows = Vec::new();
                for &r in order {
                    let label = Self::label(self.tab, r);
                    let value = match (self.tab, r) {
                        (0, 1) => Some(Value::Gauge(if music < 50 { 0 } else { ((music - 50) / 5).max(1).min(10) as u8 })),
                        (0, 2) => Some(Value::Gauge((fx / 10).min(10) as u8)),
                        _ => self.value(r, music, fx).map(Value::Text),
                    };
                    rows.push(RowView {
                        label,
                        value,
                        selected: self.row == r,
                    });
                }

                let mut desc = Self::DESCS[self.tab][self.row];
                if self.tab == 2 && self.row == 2 && self.on_title {
                    desc = "Opens the controller configuration screen";
                }

                Some(View::Settings {
                    tab: sec,
                    rows,
                    first,
                    total: n,
                    desc,
                    restart: self.restart_needed(),
                })
            }
        }
    }

    /// rows per tab = labels per tab (2026-11-27: a hard-coded 12 hid the new Frame rate row)
    fn rows(tab: usize) -> usize { Self::label_count(tab) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_confirm_continue() {
        let mut menu = PortMenu::default();
        menu.open_pause(PortSettings::default(), false);
        let acts = menu.nav(Nav::Confirm);
        assert_eq!(acts, vec![Act::Resume]);
        assert_eq!(menu.open, false);
    }

    #[test]
    fn test_back_gives_resume() {
        let mut menu = PortMenu::default();
        menu.open_pause(PortSettings::default(), false);
        let acts = menu.nav(Nav::Back);
        assert_eq!(acts, vec![Act::Resume]);
        assert_eq!(menu.open, false);
    }

    #[test]
    fn test_quit_flow() {
        let mut menu = PortMenu::default();
        menu.open_pause(PortSettings::default(), false);
        menu.nav(Nav::Down); // Continue -> Quit Game (the action row, layout A)
        let acts = menu.nav(Nav::Confirm);
        assert_eq!(menu.page, Page::Quit);
        assert_eq!(acts, vec![]);
        let acts = menu.nav(Nav::Confirm);
        assert_eq!(menu.page, Page::Settings);
        assert_eq!(acts, vec![]);
        menu.nav(Nav::Confirm); menu.nav(Nav::Left);
        assert_eq!(menu.nav(Nav::Confirm), vec![Act::QuitGame]);
        assert_eq!(menu.open, false);
    }

    #[test]
    fn test_nexttab_wraps() {
        let mut menu = PortMenu::default();
        menu.open_pause(PortSettings::default(), false);
        menu.tab = 2;
        menu.nav(Nav::NextTab);
        assert_eq!(menu.tab, 0);
        assert_eq!(menu.row, 0);
    }

    #[test]
    fn test_preset_cycle() {
        let mut menu = PortMenu::default();
        menu.open_pause(PortSettings::default(), false);
        menu.tab = 1;
        menu.row = 0;
        menu.nav(Nav::Right);
        assert_eq!(menu.s.preset, Preset::Ps1);
        menu.nav(Nav::Right);
        assert_eq!(menu.s.preset, Preset::Original);
        menu.nav(Nav::Right);
        assert_eq!(menu.s.preset, Preset::Modern);
        menu.nav(Nav::Left);
        assert_eq!(menu.s.preset, Preset::Original);
    }

    #[test]
    fn test_msaa_left_cycle() {
        let mut menu = PortMenu::default();
        menu.open_pause(PortSettings::default(), false);
        menu.tab = 1;
        menu.row = 5;
        menu.s.msaa = 1;
        menu.nav(Nav::Left);
        assert_eq!(menu.s.msaa, 8);
        menu.nav(Nav::Left);
        assert_eq!(menu.s.msaa, 4);
        menu.nav(Nav::Left);
        assert_eq!(menu.s.msaa, 2);
        menu.nav(Nav::Left);
        assert_eq!(menu.s.msaa, 1);
    }

    #[test]
    fn test_display_fullscreen_toggle() {
        let mut menu = PortMenu::default();
        menu.open_pause(PortSettings::default(), false);
        menu.tab = 1;
        menu.row = 2;
        let acts = menu.nav(Nav::Right);
        assert_eq!(acts, [Act::Fullscreen(true)]);
        assert_eq!(menu.fullscreen, true);
    }

    #[test]
    fn test_frame_rate_row_reachable() {
        let mut menu = PortMenu::default();
        menu.open_pause(PortSettings::default(), false);
        menu.tab = 1;
        // Display section order: Style, Display, Resolution, Widescreen, Frame rate, HUD at edges
        for _ in 0..4 { menu.nav(Nav::Down); }
        assert_eq!(menu.row, 12);
        assert_eq!(PortMenu::label(1, 12), "Frame rate");
        assert_eq!(menu.nav(Nav::Right), vec![Act::FrameRate(30, true)]);
        assert_eq!(menu.nav(Nav::Left), vec![Act::FrameRate(0, true)]);
        assert_eq!(menu.nav(Nav::Left), vec![Act::FrameRate(0, false)]);
        // every tab's row count matches its labels
        for t in 0..3 { assert_eq!(PortMenu::rows(t), PortMenu::label_count(t)); }
    }

    #[test]
    fn test_view_first_row() {
        let mut m = PortMenu::default(); m.open_pause(PortSettings::default(), false);
        let Some(View::Settings { tab, rows, first, total, desc, restart }) = m.view(0, 0) else { panic!() };
        assert_eq!((tab, first, total, restart), (0, 0, 4, false));
        // drawing order: the volumes, then the action row Continue / Quit Game
        assert_eq!(rows[0].label, "Music Volume");
        assert_eq!(rows[2], RowView { label: "Continue", value: None, selected: true });
        assert_eq!(desc, "Back to the game");
    }

    #[test]
    fn test_view_gauges() {
        let mut m = PortMenu::default(); m.open_pause(PortSettings::default(), false);
        let Some(View::Settings { rows, .. }) = m.view(75, 60) else { panic!() };
        assert_eq!(rows[0].value, Some(Value::Gauge(5)));
        assert_eq!(rows[1].value, Some(Value::Gauge(6)));
        let Some(View::Settings { rows, .. }) = m.view(40, 0) else { panic!() };
        assert_eq!(rows[0].value, Some(Value::Gauge(0)));
    }

    #[test]
    fn test_view_sections_and_restart() {
        let mut m = PortMenu::default(); m.open_pause(PortSettings::default(), false);
        m.tab = 1; m.row = 12;
        let Some(View::Settings { tab, rows, first, total, restart, .. }) = m.view(0, 0) else { panic!() };
        assert_eq!((tab, first, total, rows.len(), restart), (1, 0, 6, 6, false));
        assert_eq!(rows[4].label, "Frame rate"); assert!(rows[4].selected);
        m.row = 1;
        let Some(View::Settings { restart, desc, .. }) = m.view(0, 0) else { panic!() };
        assert_eq!((restart, desc), (true, "Shows more of the scene on wide screens"));
        m.row = 6;
        let Some(View::Settings { tab, rows, .. }) = m.view(0, 0) else { panic!() };
        assert_eq!((tab, rows.len(), rows[2].label), (2, 7, "Perspective fix"));
    }

    #[test]
    fn test_sections_cycle_and_actions() {
        let mut m = PortMenu::default(); m.open_pause(PortSettings::default(), false);
        let mut seen = vec![];
        for _ in 0..4 { m.nav(Nav::NextTab); seen.push((m.tab, m.row)); }
        assert_eq!(seen, vec![(1, 0), (1, 4), (2, 0), (0, 0)]);
        m.nav(Nav::PrevTab); assert_eq!((m.tab, m.row), (2, 0));
        // every row of every section is one of its tab's rows, each exactly once
        for t in 0..3 {
            let mut all: Vec<usize> = SECTIONS.iter().filter(|(tt, _)| *tt == t).flat_map(|(_, r)| r.iter().copied()).collect();
            all.sort();
            assert_eq!(all, (0..PortMenu::label_count(t)).collect::<Vec<_>>());
        }
        // the Game section's action row: Continue <-> Quit Game with Left / Right
        let mut m = PortMenu::default(); m.open_pause(PortSettings::default(), false);
        assert_eq!(m.nav(Nav::Right), vec![]); assert_eq!(m.row, 3);
        m.nav(Nav::Left); assert_eq!(m.row, 0);
        m.nav(Nav::Up); assert_eq!(m.row, 2);
    }

    #[test]
    fn test_view_quit_and_closed() {
        let mut m = PortMenu::default(); assert_eq!(m.view(0, 0), None);
        m.open_pause(PortSettings::default(), false); m.row = 3; m.nav(Nav::Confirm);
        assert_eq!(m.view(0, 0), Some(View::Quit { yes: false }));
    }

    #[test]
    fn test_descs_match_labels() { for t in 0..3 { assert_eq!(PortMenu::DESCS[t].len(), PortMenu::LABELS[t].len()); } }
}
