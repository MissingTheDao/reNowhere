//! The port's pause menu (PLAN 7d, 2026-11-25: pausing opens the options directly, sections as buttons Game / Video / Controls): state, navigation and the text lines (markup of the game's text engine on its 512x240 screen) the overlay draws.

use crate::settings::{PortSettings, Preset, RightStick, Glyphs, Shadows, LangScreen};

/// shown when a preset is chosen that the running game takes on fully only after a restart
pub const RESTART_TO_APPLY: &str = "Restart the game to apply";
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Nav { Up, Down, Left, Right, Confirm, Back, PrevTab, NextTab }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act { MusicUp, MusicDown, FxUp, FxDown, MusicStep(bool), FxStep(bool), Fullscreen(bool), Close, Resume, QuitGame, Resolution(u32, u32), Layout(u8), LayoutScreen, GameScreen(u8), FogDistance(u8), FrameRate(i32, bool), Apply }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Page { Settings, Quit }

/// a row's value as the overlay draws it
#[derive(Clone, Debug, PartialEq)]
pub enum Value { Text(String), Gauge(u8) }   // Gauge: filled steps 0..=10

#[derive(Clone, Debug, PartialEq)]
pub struct RowView { pub label: &'static str, pub value: Option<Value>, pub selected: bool,
    /// the row's setting has no effect with the chosen renderer (pause-menu audit 2026-12-02): drawn grey, not changeable
    pub disabled: bool }

/// what the overlay draws (menudraw::set_view)
#[derive(Clone, Debug, PartialEq)]
pub enum View {
    /// rows = the visible window rows[first .. first + rows.len()] of `total`; desc = one line about the selected row;
    /// restart = the selected setting takes effect after a restart
    Settings { tab: usize, rows: Vec<RowView>, first: usize, total: usize, desc: &'static str, restart: bool,
        /// the tabs shown (PortMenu::tab_count: the technical ones only with "Show advanced")
        tabs: usize },
    /// the quit question; yes = "Yes" selected
    Quit { yes: bool },
}

/// the help line of a row that does nothing with the chosen renderer (PortMenu::inert)
pub const NEEDS_BBLIT: &str = "Needs the BBLIT renderer (Graphics)";
pub const ALWAYS_BBLIT: &str = "Always on with the BBLIT renderer";
/// why the Texture pack row is grey: a pack exists but was made for the other colours (None: no pack, or it matches)
pub fn pack_reason(pack: Option<&str>, ps1_tex_colours: bool) -> Option<&'static str> {
    match pack { Some(c) if c != crate::menudraw::game_colour(ps1_tex_colours) => Some(if c == "pc" { PACK_PC } else { PACK_PS1 }), _ => None }
}
/// the texture pack was made for the other colours (menudraw::texpack_colour; DM + advisor 2026-12-02)
pub const PACK_PC: &str = "The texture pack was made for the PC colours (PS1 colours off)";
pub const PACK_PS1: &str = "The texture pack was made for the PS1 colours (PS1 colours on)";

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
    /// the game's own fog distance (config 0x9ca83c: 0 near, 1 normal, 2 far), once a row of its Video page
    pub fog_distance: u8,
    /// the Settings pages in the game's own style (MENU-HIRES 12.7; phase B, opened from the game's pause menu): while Some, nav goes
    /// through the pages and only a value change reaches the settings (step); None = the old port menu
    pub pages: Option<crate::settingspages::Pages>,
    /// the values the program runs with for the rows that take effect after a restart (kept from the first time the menu opens)
    pub running: Vec<(Item, String)>,
}

impl Default for PortMenu {
    fn default() -> Self {
        Self {
            open: false,
            pages: None,
            running: Vec::new(),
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
            fog_distance: 1,
        }
    }
}

/// the tabs (2026-12-02):
/// five for everyone, then
/// three technical ones shown only with "Show advanced" (Menus), and the PSX one with the ps1-extras build (hidden in release)
pub const TABS: [&str; 9] = ["Game", "Display", "Look", "Menus", "Controls", "Advanced", "Fixes", "More", "PSX"];
/// tabs always shown; ADV_TABS more with "Show advanced"
pub const MAIN_TABS: usize = 5;
pub const ADV_TABS: usize = 3;
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Item { Continue, Music, Fx, Quit, Preset, Base, Resolution, Display, FrameRate, Msaa, FadeIn, Shadows, LangScreen,
    RightStick, Glyphs, ButtonLayout, ShowAdvanced, MouseSens, Rumble, LetterShadow, MouseInvert, Joystick, Keyboard, FogDistance, Toggle(Tk) }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tk { Widescreen, HudEdges, Ps1Res, BblitRenderer, Smooth, HighRes, Perspective, TexturePack, Ps1Light,
    Ps1Blend, Ps1TexColours, Fog, Haze, DrawDistance, WiderActivation, Decals, TransLayers, SkyDome, QuadFix, WholeQuads, TitleLogoDepth, PartPool,
    SoundFixes, SoundSides, SoundLevels, MusicPlaysOn, PauseDarkens, NoStrays, LoadingHold, PauseBg, RestyledMenus, KeepLayout, ReplacedTextures, AnalogWalk, JumpBuffer, CamSwap, ButtonIcons, GroundDepth, Ps1Hud, Ps1Sounds, Ps1Speech, EnglishSpeech, FontMenus, FontTexts, MouseCamera, Ps1Order }
pub const SECTIONS: [&[Item]; 9] = [
  // Game: the volumes, English speech (a voice setting; shown only in another game language), the actions
  &[Item::Music, Item::Fx, Item::Toggle(Tk::EnglishSpeech), Item::Continue, Item::Quit],
  // Display: the window and its output
  &[Item::Resolution, Item::Display, Item::FrameRate, Item::Msaa, Item::Toggle(Tk::Widescreen), Item::Toggle(Tk::HudEdges),
    Item::Toggle(Tk::Ps1Hud)],
  // Look: the preset, the renderer and what players change about the picture (Shadows greys out without the renderer)
  &[Item::Preset, Item::Toggle(Tk::BblitRenderer), Item::Toggle(Tk::Smooth), Item::Toggle(Tk::HighRes), Item::Toggle(Tk::DrawDistance),
    Item::Shadows, Item::Toggle(Tk::TexturePack), Item::Toggle(Tk::Ps1TexColours)],
  // Menus: their look, the loading screens, the hints, and the switch for the technical tabs
  &[Item::Toggle(Tk::RestyledMenus), Item::Toggle(Tk::LoadingHold), Item::Toggle(Tk::PauseBg), Item::Toggle(Tk::ButtonIcons), Item::ShowAdvanced],
  // Controls: the pad, then the keyboard and mouse (player feedback 2026-12-02: WASD keys, a mouse camera)
  &[Item::RightStick, Item::Toggle(Tk::AnalogWalk), Item::ButtonLayout, Item::Toggle(Tk::KeepLayout), Item::Toggle(Tk::MouseCamera),
    Item::MouseSens, Item::MouseInvert],
  // Advanced: picture details (Fog, Haze, Feet on the ground grey without the renderer; Perspective, Glows with it)
  &[Item::Toggle(Tk::Fog), Item::Toggle(Tk::Haze), Item::Toggle(Tk::Ps1Light), Item::Toggle(Tk::Ps1Blend), Item::Toggle(Tk::ReplacedTextures),
    Item::Toggle(Tk::Perspective), Item::Toggle(Tk::TransLayers), Item::Toggle(Tk::GroundDepth)],
  // Fixes: the renderer's technical corrections
  &[Item::Toggle(Tk::Ps1Order), Item::Toggle(Tk::Ps1Res), Item::FadeIn, Item::Toggle(Tk::SkyDome), Item::Toggle(Tk::Decals), Item::Toggle(Tk::QuadFix),
    Item::Toggle(Tk::WholeQuads), Item::Toggle(Tk::PartPool)],
  // More: the rest a player rarely changes
  &[Item::Toggle(Tk::SoundFixes), Item::Toggle(Tk::TitleLogoDepth), Item::Toggle(Tk::FontMenus), Item::Toggle(Tk::FontTexts), Item::Glyphs,
    Item::Toggle(Tk::JumpBuffer), Item::Toggle(Tk::CamSwap), Item::Toggle(Tk::WiderActivation)],
  // PSX: the PS1 extras (ps1-extras builds only)
  &[Item::Base, Item::LangScreen, Item::Toggle(Tk::Ps1Sounds), Item::Toggle(Tk::Ps1Speech)],
];

/// the rows a section shows in this build: the PS1 extras only with the cargo feature ps1-extras (settings::PS1_EXTRAS)
pub fn section(tab: usize) -> Vec<Item> { section_in(tab, crate::langscreen::europe()) }
/// the tabs' columns are narrower than the Settings pages: short values where the page's are too wide beside the label
pub(crate) fn tab_value(it: Item, v: &str) -> &str {
    match (it, v) { (Item::LangScreen, "Every start") => "Always", (Item::LangScreen, "First start") => "Once", _ => v }
}
/// the Europe edition's "Language screen" stands on the Menus tab, as on the new Settings pages (Original has only these tabs)
fn section_in(tab: usize, europe: bool) -> Vec<Item> {
    let mut v = section_of_build(tab);
    v.retain(|it| !(europe && matches!(it, Item::LangScreen)));
    if let (true, Some(i)) = (europe, v.iter().position(|it| matches!(it, Item::ShowAdvanced))) { v.insert(i, Item::LangScreen); }
    v
}
fn section_of_build(tab: usize) -> Vec<Item> {
    SECTIONS[tab].iter().copied()
        .filter(|it| crate::settings::PS1_EXTRAS || !matches!(it, Item::Base | Item::LangScreen | Item::Toggle(Tk::Ps1Sounds | Tk::Ps1Speech)))
        // "English speech": only when the game language is not English (in English the row has nothing to change)
        .filter(|it| !matches!(it, Item::Toggle(Tk::EnglishSpeech)) || crate::i18n::lang() != 0)
        .collect()
}

impl PortMenu {
    pub fn open_pause(&mut self, s: PortSettings, fullscreen: bool) {
        self.open = true;
        self.tab = 0;
        // Continue (the Game section: Music, Sound FX, [English speech,] Continue, Quit Game)
        self.row = section(0).iter().position(|it| *it == Item::Continue).unwrap_or(0);
        self.page = Page::Settings;
        self.s = s;
        self.fullscreen = fullscreen;
        if self.running.is_empty() {
            use crate::settingspages::{rows, Build, SUBS};
            let all = Build { europe: true, ps1_extras: true, release: false, english_game: false };
            self.running = SUBS.iter().flat_map(|s| rows(*s, all)).filter(|i| Self::restart(*i)).map(|i| (i, self.value(i, 0, 0).unwrap_or_default())).collect();
        }
    }

    /// the tab and row of an item (the controller screen returns to Button layout)
    pub fn go_to(&mut self, it: Item) {
        for t in 0..self.tab_count() { if let Some(r) = section(t).iter().position(|&x| x == it) { self.tab = t; self.row = r; return; } }
    }

    /// the tabs shown: the main ones, the technical ones with "Show advanced", the PSX one also with ps1-extras
    pub fn tab_count(&self) -> usize {
        if !self.s.show_advanced { MAIN_TABS } else if crate::settings::PS1_EXTRAS { TABS.len() } else { MAIN_TABS + ADV_TABS }
    }

    pub fn nav(&mut self, n: Nav) -> Vec<Act> {
        if !self.open {
            return vec![];
        }
        // the Settings pages (12.7): the pages move; a value row's Left / Right / Confirm is the old row's step (it applies, persists and
        // skips inert rows); closing the top page closes the menu as Back did
        if let Some(p) = self.pages.as_mut() {
            let r = p.nav(n);
            if sim::env_var!("PAUSELOG").is_ok() { eprintln!("[pages] step {} nav {n:?} -> {r:?}, screen {:?}", crate::sdlwin::STEP.load(std::sync::atomic::Ordering::Relaxed), p.screen); }
            return match r {
                crate::settingspages::PageAct::None => vec![],
                // on the title Confirm on Button layout opens the game's own controller screen, as the tabbed menu does
                crate::settingspages::PageAct::Change(Item::ButtonLayout, Nav::Confirm) if self.on_title => { self.pages = None; self.open = false; vec![Act::LayoutScreen] }
                // Confirm opens the game's own Joystick / Keyboard screen (crate::pauseguide), with what was changed so far kept
                crate::settingspages::PageAct::Change(it @ (Item::Joystick | Item::Keyboard), nv) => {
                    if nv == Nav::Confirm { vec![Act::Apply, Act::GameScreen(if it == Item::Joystick { crate::pauseguide::JOYSTICK } else { crate::pauseguide::KEYBOARD })] } else { vec![] }
                }
                // Confirm changes nothing, it applies (2026-11-30); recordings
                // made before keep the step their inputs were made with
                crate::settingspages::PageAct::Change(_, Nav::Confirm) if !crate::menumode::old_recording() => vec![Act::Apply],
                // the volumes are acts (menuhost applies them to the game), not a step() value (review 2026-12-21 finding 1: the
                // Audio page's Left / Right did nothing through step())
                crate::settingspages::PageAct::Change(Item::Music, nv) => vec![Act::MusicStep(nv != Nav::Left)],   // F7u-2: clamped, no wrap
                crate::settingspages::PageAct::Change(Item::Fx, nv) => vec![Act::FxStep(nv != Nav::Left)],
                crate::settingspages::PageAct::Change(it, nv) => { let a = self.step(it, if nv == Nav::Left { -1 } else { 1 }); self.hide_rows(); a }
                crate::settingspages::PageAct::Close => { self.pages = None; self.open = false; vec![Act::Close] }
            };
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
                    Nav::Up | Nav::Down => {
                        let items = section(self.tab);
                        let p = if n == Nav::Up { (self.row + items.len() - 1) % items.len() } else { (self.row + 1) % items.len() };
                        self.row = p;
                        vec![]
                    }
                    Nav::PrevTab | Nav::NextTab => {
                        let k = self.tab_count();
                        let sec = if n == Nav::PrevTab { (self.tab + k - 1) % k } else { (self.tab + 1) % k };
                        self.tab = sec;
                        self.row = if sec == 0 { 2 } else { 0 };
                        vec![]
                    }
                    Nav::Back => {
                        self.open = false;
                        vec![Act::Resume]
                    }
                    Nav::Confirm => {
                        let item = self.item();
                        match item {
                            Item::Continue => {
                                self.open = false;
                                vec![Act::Resume]
                            }
                            Item::Quit => {
                                self.page = Page::Quit;
                                self.quit_yes = false;
                                vec![]
                            }
                            // on the title: the original controller-configuration screen
                            Item::ButtonLayout if self.on_title => { self.open = false; vec![Act::LayoutScreen] }
                            // a value row: Left / Right change it, Confirm only applies (2026-11-30)
                            // and changes nothing
                            _ => vec![Act::Apply],
                        }
                    }
                    Nav::Left | Nav::Right => {
                        let item = self.item();
                        match item {
                            Item::Continue | Item::Quit => {
                                // the two actions share one line: Left / Right go to the other one
                                let other = if item == Item::Continue { Item::Quit } else { Item::Continue };
                                if let Some(i) = section(0).iter().position(|it| *it == other) { self.row = i; }
                                vec![]
                            }
                            Item::Music => {
                                if n == Nav::Right {
                                    vec![Act::MusicUp]
                                } else {
                                    vec![Act::MusicDown]
                                }
                            }
                            Item::Fx => {
                                if n == Nav::Right {
                                    vec![Act::FxUp]
                                } else {
                                    vec![Act::FxDown]
                                }
                            }
                            _ => self.step(item, if n == Nav::Right { 1 } else { -1 }),
                        }
                    }
                }
            }
        }
    }

    fn item(&self) -> Item {
        section(self.tab)[self.row]
    }

    fn tk_get(&self, k: Tk) -> bool {
        match k {
            Tk::Widescreen => self.s.t.widescreen,
            Tk::HudEdges => self.s.t.hud_edges,
            Tk::Ps1Res => self.s.t.ps1_res,
            Tk::BblitRenderer => self.s.t.bblit_renderer,
            Tk::Smooth => self.s.t.smooth,
            Tk::HighRes => self.s.t.high_res,
            Tk::Perspective => self.s.t.perspective,
            Tk::TexturePack => self.s.t.texture_pack,
            Tk::Ps1Light => self.s.t.ps1_light,
            Tk::Ps1Blend => self.s.t.ps1_blend,
            Tk::Ps1TexColours => self.s.t.ps1_tex_colours,
            Tk::Fog => self.s.t.fog,
            Tk::Haze => self.s.t.haze,
            Tk::DrawDistance => self.s.t.draw_distance,
            Tk::WiderActivation => self.s.t.wider_activation,
            Tk::Decals => self.s.t.decals,
            Tk::TransLayers => self.s.t.trans_layers,
            Tk::SkyDome => self.s.t.sky_dome,
            Tk::QuadFix => self.s.t.quad_fix,
            Tk::WholeQuads => self.s.t.whole_quads,
            Tk::TitleLogoDepth => self.s.t.title_logo_depth,
            Tk::PartPool => self.s.t.part_pool,
            Tk::SoundFixes => self.s.t.sound_fixes,
            Tk::SoundSides => self.s.t.sound_sides,
            Tk::SoundLevels => self.s.t.sound_levels,
            Tk::MusicPlaysOn => self.s.t.music_plays_on,
            Tk::PauseDarkens => self.s.t.pause_darkens,
            Tk::NoStrays => self.s.t.no_strays,
            Tk::LoadingHold => self.s.t.loading_hold,
            Tk::PauseBg => self.s.t.pause_bg,
            Tk::EnglishSpeech => self.s.t.english_speech,
            Tk::FontMenus => self.s.t.font_menus,
            Tk::FontTexts => self.s.t.font_texts,
            Tk::RestyledMenus => self.s.t.restyled_menus,
            Tk::KeepLayout => self.s.t.keep_layout,
            Tk::MouseCamera => self.s.t.mouse_camera,
            Tk::ReplacedTextures => self.s.t.replaced_textures,
            Tk::AnalogWalk => self.s.t.analog_walk,
            Tk::JumpBuffer => self.s.t.jump_buffer,
            Tk::CamSwap => self.s.t.cam_swap,
            Tk::ButtonIcons => self.s.t.button_icons,
            Tk::GroundDepth => self.s.t.ground_depth,
            Tk::Ps1Hud => self.s.t.ps1_hud,
            Tk::Ps1Order => self.s.t.ps1_order,
            Tk::Ps1Sounds => self.s.t.ps1_sounds,
            Tk::Ps1Speech => self.s.t.ps1_speech,
        }
    }

    fn tk_set(&mut self, k: Tk, v: bool) {
        match k {
            Tk::Widescreen => self.s.t.widescreen = v,
            Tk::HudEdges => self.s.t.hud_edges = v,
            Tk::Ps1Res => self.s.t.ps1_res = v,
            Tk::BblitRenderer => self.s.t.bblit_renderer = v,
            Tk::Smooth => self.s.t.smooth = v,
            Tk::HighRes => self.s.t.high_res = v,
            Tk::Perspective => self.s.t.perspective = v,
            Tk::TexturePack => self.s.t.texture_pack = v,
            Tk::Ps1Light => self.s.t.ps1_light = v,
            Tk::Ps1Blend => self.s.t.ps1_blend = v,
            Tk::Ps1TexColours => self.s.t.ps1_tex_colours = v,
            Tk::Fog => self.s.t.fog = v,
            Tk::Haze => self.s.t.haze = v,
            Tk::DrawDistance => self.s.t.draw_distance = v,
            Tk::WiderActivation => self.s.t.wider_activation = v,
            Tk::Decals => self.s.t.decals = v,
            Tk::TransLayers => self.s.t.trans_layers = v,
            Tk::SkyDome => self.s.t.sky_dome = v,
            Tk::QuadFix => self.s.t.quad_fix = v,
            Tk::WholeQuads => self.s.t.whole_quads = v,
            Tk::TitleLogoDepth => self.s.t.title_logo_depth = v,
            Tk::PartPool => self.s.t.part_pool = v,
            Tk::SoundFixes => self.s.t.sound_fixes = v,
            Tk::SoundSides => self.s.t.sound_sides = v,
            Tk::SoundLevels => self.s.t.sound_levels = v,
            Tk::MusicPlaysOn => self.s.t.music_plays_on = v,
            Tk::PauseDarkens => self.s.t.pause_darkens = v,
            Tk::NoStrays => self.s.t.no_strays = v,
            Tk::LoadingHold => self.s.t.loading_hold = v,
            Tk::PauseBg => self.s.t.pause_bg = v,
            Tk::EnglishSpeech => self.s.t.english_speech = v,
            Tk::FontMenus => self.s.t.font_menus = v,
            Tk::FontTexts => self.s.t.font_texts = v,
            Tk::RestyledMenus => { self.s.t.restyled_menus = v; self.s.t.title_input_v2 = v; }   // the look and its input are one switch
            Tk::KeepLayout => self.s.t.keep_layout = v,
            Tk::MouseCamera => self.s.t.mouse_camera = v,
            Tk::ReplacedTextures => self.s.t.replaced_textures = v,
            Tk::AnalogWalk => self.s.t.analog_walk = v,
            Tk::JumpBuffer => self.s.t.jump_buffer = v,
            Tk::CamSwap => self.s.t.cam_swap = v,
            Tk::ButtonIcons => self.s.t.button_icons = v,
            Tk::GroundDepth => self.s.t.ground_depth = v,
            Tk::Ps1Hud => self.s.t.ps1_hud = v,
            Tk::Ps1Order => self.s.t.ps1_order = v,
            Tk::Ps1Sounds => self.s.t.ps1_sounds = v,
            Tk::Ps1Speech => self.s.t.ps1_speech = v,
        }
    }

    /// a cycling choice: the next (dir > 0) or previous entry of `c` after `cur` (the first entry when `cur` is not in it)
    fn cycle<T: PartialEq + Copy>(c: &[T], cur: T, dir: i32) -> T {
        let n = c.len();
        match c.iter().position(|&v| v == cur) {
            Some(i) => c[if dir > 0 { (i + 1) % n } else { (i + n - 1) % n }],
            None => c[0],
        }
    }

    /// a row whose setting does nothing with the chosen renderer (pause-menu audit 2026-12-02):
    /// the reason shown as its help line; the row is grey and cannot be changed, and the
    /// setting is exported as its effective value (settings::Toggles::effective). It follows the renderer row (which itself
    /// takes effect after a restart)
    pub fn inert(&self, it: Item) -> Option<&'static str> {
        let bblit = self.s.t.bblit_renderer;
        match it {
            Item::Shadows | Item::Toggle(Tk::GroundDepth) | Item::Toggle(Tk::Haze) | Item::Toggle(Tk::Fog) | Item::Toggle(Tk::Smooth) | Item::Toggle(Tk::Ps1Hud) if !bblit => Some(NEEDS_BBLIT),
            Item::Toggle(Tk::Perspective) | Item::Toggle(Tk::TransLayers) if bblit => Some(ALWAYS_BBLIT),
            Item::Toggle(Tk::TexturePack) => pack_reason(crate::menudraw::texpack_colour(), self.s.t.effective().ps1_tex_colours),
            _ => None,
        }
    }

    /// the rows the Settings pages leave out: they do nothing with the settings as they are (Coordinator 2026-12-23). The renderer's
    /// (the old tabs grey them), and the port font's where the game's own letters are drawn at output resolution instead
    pub fn hidden_rows(&self, title_letters: bool, level_letters: bool) -> Vec<Item> {
        use crate::settingspages::{rows, Build, SUBS};
        let all = Build { europe: true, ps1_extras: true, release: false, english_game: false };
        let mut v: Vec<Item> = SUBS.iter().flat_map(|s| rows(*s, all)).filter(|i| matches!(self.inert(*i), Some(r) if r == NEEDS_BBLIT || r == ALWAYS_BBLIT)).collect();
        // the shadows' own pass does not run in the PS1's draw order (perf04 2026-12-23): the row is out until it does
        if self.s.t.effective().ps1_order && !v.contains(&Item::Shadows) { v.push(Item::Shadows); }
        // with the renderer's fog off nothing reads the fog distance; the game's two binding screens belong to its pause menu
        if self.s.t.bblit_renderer && !self.s.t.fog { v.push(Item::FogDistance); }
        if self.on_title { v.extend([Item::Joystick, Item::Keyboard]); }
        if title_letters { v.push(Item::Toggle(Tk::FontMenus)); }
        // the port's title menu stands on its own panel, which the logo row does not reach (no difference in any title picture)
        if title_letters && self.s.t.bblit_renderer { v.push(Item::Toggle(Tk::TitleLogoDepth)); }
        if level_letters { v.push(Item::Toggle(Tk::FontTexts)); }
        v
    }
    fn hide_rows(&mut self) {
        use sim::features::{on, Feature};
        let h = self.hidden_rows(on(Feature::TitleInputV2), on(Feature::PauseInputV2) && on(Feature::PortPauseMenu));
        if let Some(p) = self.pages.as_mut() { p.hide(h); }
    }
    /// opens the Settings pages
    pub fn set_pages(&mut self, p: crate::settingspages::Pages) {
        self.pages = Some(p);
        self.hide_rows();
    }
    /// the row shows a value the game takes on only after a restart
    pub fn waits_for_restart(&self, it: Item) -> bool {
        if it == Item::Preset { return self.running.iter().any(|(i, _)| self.waits_for_restart(*i)); }   // a preset sets many of them
        self.running.iter().any(|(i, v)| *i == it && self.value(it, 0, 0).unwrap_or_default() != *v)
    }

    /// change the item: dir +1 (Right, Confirm) or -1 (Left)
    fn step(&mut self, it: Item, dir: i32) -> Vec<Act> {
        if self.inert(it).is_some() { return vec![]; }
        use crate::settings::Base;
        let nav = if dir > 0 { Nav::Right } else { Nav::Left };
        match it {
            // the presets to choose are Original and Modern; Custom is shown by itself once a toggle differs from both
            // (2026-11-30), choosing a preset again resets the toggles
            Item::Preset => {
                let next = match self.s.preset() { Preset::Original => Preset::Modern, Preset::Modern => Preset::Original,
                    Preset::Custom => if dir > 0 { Preset::Original } else { Preset::Modern } };
                self.s.set_preset(next);
                self.s.wasd_layout = crate::wasdkeys::WASD;   // choosing a preset sets the keys back too (Space cannot be chosen on the game's screen)
                vec![]
            }
            Item::Base => { self.s.base = if self.s.base == Base::Pc { Base::Ps1 } else { Base::Pc }; vec![] }
            Item::Resolution => self.next_resolution(nav),
            Item::Display => { self.fullscreen = !self.fullscreen; vec![Act::Fullscreen(self.fullscreen)] }
            Item::ShowAdvanced => { self.s.show_advanced = !self.s.show_advanced; vec![] }   // on the Menus tab, so the selection stays shown
            Item::FrameRate => self.next_rate(nav),
            Item::Msaa => {
                let list = Self::aa_choices();
                let cur = list.iter().position(|a| a.1 == Self::aa_of(&self.s.t));
                let n = list.len();
                let j = match cur { Some(i) => if dir > 0 { (i + 1) % n } else { (i + n - 1) % n }, None => 0 };
                let (_, (msaa, ssaa, smaa, a2c, fsr)) = list[j];
                (self.s.t.msaa, self.s.t.ssaa, self.s.t.smaa, self.s.t.a2c, self.s.t.fsr) = (msaa, ssaa, smaa, a2c, fsr);
                vec![]
            }
            Item::FadeIn => { self.s.t.fade_in = Self::cycle(&[0.0, -1.0, 0.5, 1.0, 2.0], self.s.t.fade_in, dir); vec![] }
            Item::Rumble => { self.s.t.rumble = Self::cycle(&[0, 1, 2], self.s.t.rumble, dir); vec![] }
            Item::LetterShadow => { self.s.t.letter_shadow = Self::cycle(&[0, 1, 2], self.s.t.letter_shadow, dir); crate::lettering::set_shadow(self.s.t.letter_shadow); vec![] }   // seen at once
            Item::LangScreen if crate::langscreen::europe() => {
                self.s.start_language = match self.s.start_language { LangScreen::Never => LangScreen::First, LangScreen::First => LangScreen::Every, LangScreen::Every => LangScreen::Never }; vec![]
            }
            Item::LangScreen => {
                self.s.t.language_screen = match self.s.t.language_screen { LangScreen::Never => LangScreen::First, LangScreen::First => LangScreen::Every, LangScreen::Every => LangScreen::Never }; vec![]
            }
            Item::Shadows => {   // Ray-traced is not offered yet
                self.s.t.shadows = if self.s.t.shadows == Shadows::Drop { Shadows::Original } else { Shadows::Drop }; vec![]
            }
            Item::MouseSens => {
                self.s.mouse_sens = Self::cycle(&[25, 50, 75, 100, 150, 200, 300, 400], self.s.mouse_sens, dir); vec![]
            }
            Item::MouseInvert => { self.s.mouse_invert = !self.s.mouse_invert; vec![] }
            Item::RightStick => {
                self.s.t.right_stick = Self::cycle(&[RightStick::Off, RightStick::Digital, RightStick::Analog], self.s.t.right_stick, dir); vec![]
            }
            Item::Glyphs => {
                self.s.glyphs = Self::cycle(&[Glyphs::Auto, Glyphs::PlayStation, Glyphs::Xbox, Glyphs::Nintendo, Glyphs::Keyboard], self.s.glyphs, dir); vec![]
            }
            Item::ButtonLayout => {
                self.layout = if dir > 0 { (self.layout + 1) % 4 } else { (self.layout + 3) % 4 };
                vec![Act::Layout(self.layout)]
            }
            Item::Toggle(tk) => { let v = self.tk_get(tk); self.tk_set(tk, !v); vec![] }
            Item::FogDistance => { self.fog_distance = if dir > 0 { (self.fog_distance + 1) % 3 } else { (self.fog_distance.min(2) + 2) % 3 }; vec![Act::FogDistance(self.fog_distance)] }
            Item::Music | Item::Fx | Item::Continue | Item::Quit | Item::Joystick | Item::Keyboard => vec![],
        }
    }

    pub(crate) fn label(it: Item) -> &'static str {
        match it {
            Item::Preset => "Preset",
            Item::Base => "Look",
            Item::Resolution => "Resolution",
            Item::Display => "Display",
            Item::ShowAdvanced => "Show advanced",
            Item::FrameRate => "Frame rate",
            Item::Msaa => "Anti-aliasing",
            Item::FadeIn => "Fade-in",
            Item::Shadows => "Shadows",
            Item::LangScreen => "Language screen",
            Item::RightStick => "Right stick camera",
            Item::MouseSens => "Mouse speed",
            Item::Rumble => "Rumble",
            Item::LetterShadow => "Letter shadow",
            Item::MouseInvert => "Invert mouse",
            Item::Glyphs => "Icon style",
            Item::ButtonLayout => "Button layout",
            Item::Music => "Music Volume",
            Item::Fx => "Sound FX",
            Item::Continue => "Continue",
            Item::Quit => "Quit Game",
            Item::Joystick => "Joystick",
            Item::Keyboard => "Keyboard",
            Item::FogDistance => "Fog distance",
            Item::Toggle(tk) => match tk {
                Tk::Widescreen => "Widescreen",
                Tk::HudEdges => "HUD at edges",
                Tk::Ps1Res => "PS1 resolution",
                Tk::BblitRenderer => "BBLIT renderer",
                Tk::Smooth => "Smooth motion",
                Tk::HighRes => "High resolution",
                Tk::Perspective => "Perspective fix",
                Tk::TexturePack => "Texture pack",
                Tk::Ps1Light => "PS1 brightness",
                Tk::Ps1Blend => "PS1 transparency",
                Tk::Ps1TexColours => "PS1 colours",
                Tk::Fog => "Fog",
                Tk::Haze => "Haze",
                Tk::DrawDistance => "Draw distance",
                Tk::WiderActivation => "Wider activation",
                Tk::Decals => "Decals",
                Tk::TransLayers => "Glows on surfaces",
                Tk::SkyDome => "Sky dome",
                Tk::QuadFix => "No pop-in",
                Tk::WholeQuads => "Whole quads",
                Tk::TitleLogoDepth => "Title logo depth",
                Tk::PartPool => "More actors",
                Tk::SoundFixes => "Sound fixes",
                Tk::SoundSides => "Right sound sides",
                Tk::SoundLevels => "PS1 sound levels",
                Tk::MusicPlaysOn => "Music plays on",
                Tk::PauseDarkens => "Darker pause",
                Tk::NoStrays => "Hide stray objects",
                Tk::LoadingHold => "Loading Screens",
                Tk::PauseBg => "Pause in Background",
                Tk::EnglishSpeech => "English speech",
                Tk::FontMenus => "New font: menus",
                Tk::FontTexts => "New font: game texts",
                Tk::RestyledMenus => "New menus",
                Tk::KeepLayout => "Keep my button layout",
                Tk::MouseCamera => "Mouse camera",
                Tk::ReplacedTextures => "New textures",
                Tk::AnalogWalk => "Analog walk",
                Tk::JumpBuffer => "Jump buffer",
                Tk::CamSwap => "Swap camera triggers",
                Tk::ButtonIcons => "Button icons",
                Tk::GroundDepth => "Feet on the ground",
                Tk::Ps1Hud => "Corrected HUD",
                Tk::Ps1Order => "PS1 draw order",
                Tk::Ps1Sounds => "PS1 sounds",
                Tk::Ps1Speech => "PS1 speech",
            }
        }
    }

    pub(crate) fn value(&self, it: Item, music: u32, fx: u32) -> Option<String> {
        match it {
            Item::Continue | Item::Quit | Item::Joystick | Item::Keyboard => None,
            Item::FogDistance => Some(["Near", "Normal", "Far"][self.fog_distance.min(2) as usize].into()),
            Item::Preset => {
                Some(match self.s.preset() {
                    Preset::Original => "Original".into(),
                    Preset::Modern => "Modern".into(),
                    Preset::Custom => "Custom".into(),
                })
            }
            Item::Base => {
                Some(match self.s.base {
                    crate::settings::Base::Pc => "PC".into(),
                    crate::settings::Base::Ps1 => "PS1".into(),
                })
            }
            Item::Resolution => {
                Some(format!("{} x {}", self.res.0, self.res.1))
            }
            Item::Display => {
                Some(if self.fullscreen { "Fullscreen" } else { "Windowed" }.into())
            }
            Item::ShowAdvanced => Some(if self.s.show_advanced { "On" } else { "Off" }.into()),
            Item::FrameRate => {
                Some(Self::rate_text(self.s.fps, self.s.vsync))
            }
            Item::Msaa => Some(Self::AA.iter().find(|a| a.1 == Self::aa_of(&self.s.t)).map_or("Custom", |a| a.0).into()),
            Item::FadeIn => {
                match self.s.t.fade_in {
                    f if f == 0.0 => Some("Off".into()),
                    f if f < 0.0 => Some("On".into()),
                    f if f == 0.5 => Some("Soft fast".into()),
                    f if f == 2.0 => Some("Soft slow".into()),
                    _ => Some("Soft".into()),
                }
            }
            Item::LangScreen => Some(match if crate::langscreen::europe() { self.s.start_language } else { self.s.t.language_screen } { LangScreen::Never => "Never", LangScreen::First => "First start", LangScreen::Every => "Every start" }.into()),
            Item::Shadows => {
                match self.s.t.shadows {
                    crate::settings::Shadows::Original => Some("Original".into()),
                    crate::settings::Shadows::Drop => Some("Drop shadows".into()),
                    crate::settings::Shadows::RayTraced => Some("Ray-traced".into()),
                }
            }
            Item::MouseSens => Some(format!("{} %", self.s.mouse_sens)),
            Item::Rumble => Some(["Off", "Weak", "Normal"][self.s.t.rumble.min(2) as usize].into()),
            Item::LetterShadow => Some(["Off", "On", "Extra"][self.s.t.letter_shadow.min(2) as usize].into()),
            Item::MouseInvert => Some(if self.s.mouse_invert { "On" } else { "Off" }.into()),
            Item::RightStick => {
                match self.s.t.right_stick {
                    RightStick::Off => Some("Off".into()),
                    RightStick::Digital => Some("Digital".into()),
                    RightStick::Analog => Some("Analog".into()),
                }
            }
            Item::Glyphs => {
                Some(match self.s.glyphs {
                    Glyphs::Auto => "Auto".into(),
                    Glyphs::PlayStation => "PlayStation".into(),
                    Glyphs::Xbox => "Xbox".into(),
                    Glyphs::Nintendo => "Nintendo".into(),
                    Glyphs::Keyboard => "Keyboard".into(),
                })
            }
            Item::ButtonLayout => {
                Some(format!("No. {}", self.layout + 1))
            }
            Item::Music => {
                if music < 50 {
                    Some("Off".into())
                } else {
                    Some("I".repeat(((music - 50) / 5).max(1) as usize))
                }
            }
            Item::Fx => {
                if fx == 0 {
                    Some("Off".into())
                } else {
                    Some("I".repeat((fx / 10) as usize))
                }
            }
            Item::Toggle(tk) => {
                Some(if self.tk_get(tk) { "On" } else { "Off" }.into())
            }
        }
    }

    fn desc(it: Item, on_title: bool) -> &'static str {
        match it {
            Item::Joystick => "The game's own screen for the gamepad's buttons",
            Item::Keyboard => "The game's own screen for the keys",
            Item::FogDistance => "How far away the fog begins",
            Item::Continue => "Back to the game",
            Item::Music => "Volume of the music",
            Item::Fx => "Volume of the sound effects",
            Item::Quit => "Leave the level for the title screen",
            Item::Preset => "Original is the lightest; Modern: the enhanced look (needs a stronger graphics card)",
            Item::Base => "The original look of the PC or the PlayStation version",
            Item::Resolution => "Size of the window or the fullscreen mode",
            Item::Display => "Fullscreen or a window",
            Item::ShowAdvanced => "Shows the Advanced, Fixes and More tabs",
            Item::FrameRate => "Frame rate limit; Vsync follows the display",
            Item::Msaa => "MSAA edges, + alpha coverage for cut-outs, SSAA all, SMAA cheap, FSR 1 renders smaller and upscales",
            Item::FadeIn => "Objects fade in instead of popping up",
            Item::Shadows => "The game's own shadows, or soft drop shadows on the ground",
            Item::LangScreen if crate::langscreen::europe() => "The choice of the game's language when the game starts",
            Item::LangScreen => "The PS1's language choice at start; Every start brings it back (needs the PS1 disc imported)",
            Item::RightStick => "Turn the camera with the right stick",
            Item::MouseSens => "How fast the mouse turns the camera",
            Item::Rumble => "The controller shakes as on the PlayStation",
            Item::LetterShadow => "A dark edge on the letters; Extra also shades them from light to dark",
            Item::MouseInvert => "The mouse turns the camera the other way",
            Item::Glyphs => "Which controller's button pictures are shown",
            Item::ButtonLayout => {
                if on_title {
                    "Opens the controller configuration screen"
                } else {
                    "The game's four button configurations"
                }
            }
            Item::Toggle(Tk::Widescreen) => "Shows more of the scene; actors at the sides stay active (changes gameplay)",
            Item::Toggle(Tk::HudEdges) => "Counters at the edges of wide screens",
            Item::Toggle(Tk::Ps1Res) => "Draws at the PlayStation's 512 x 256",
            Item::Toggle(Tk::BblitRenderer) => "BBLIT-Remaster's renderer; off draws as the original",
            Item::Toggle(Tk::Smooth) => "Extra frames between the game's steps",
            Item::Toggle(Tk::HighRes) => "Draws at the window's size, not the game's 512 x 384",
            Item::Toggle(Tk::Perspective) => "Textures without the original's warping",
            Item::Toggle(Tk::TexturePack) => "Upscaled textures, when the pack is installed",
            Item::Toggle(Tk::Ps1Light) => "Brighter world colours, as on the PlayStation",
            Item::Toggle(Tk::Ps1Blend) => "The PlayStation's glows and see-through effects",
            Item::Toggle(Tk::Ps1TexColours) => "The PlayStation's texture colours, without the PC's colour grading",
            Item::Toggle(Tk::Fog) => "Fog fades the far scene, as BBLIT-Remaster",
            Item::Toggle(Tk::Haze) => "Coloured haze in the levels that have it",
            Item::Toggle(Tk::DrawDistance) => "Draws things further away",
            Item::Toggle(Tk::WiderActivation) => "Enemies and objects start moving from farther away (changes gameplay)",
            Item::Toggle(Tk::Decals) => "Holes and flat marks lie cleanly on the ground",
            Item::Toggle(Tk::TransLayers) => "Glows on surfaces without flicker or cut-outs",
            Item::Toggle(Tk::SkyDome) => "The sky is drawn behind everything",
            Item::Toggle(Tk::QuadFix) => "Walls and floors no longer vanish at the edges",
            Item::Toggle(Tk::WholeQuads) => "No split triangles on wide screens",
            Item::Toggle(Tk::TitleLogoDepth) => "The title's logo in front of the time machine",
            Item::Toggle(Tk::PartPool) => "Room for more characters on screen",
            Item::Toggle(Tk::SoundFixes) => "Looping sounds stop when you walk away",
            Item::Toggle(Tk::SoundSides) => "Sounds come from the side their source is on",
            Item::Toggle(Tk::SoundLevels) => "Sounds get softer with distance as on the PlayStation",
            Item::Toggle(Tk::MusicPlaysOn) => "The music does not start again after each death",
            Item::Toggle(Tk::PauseDarkens) => "The pause darkens the picture without a grey veil",
            Item::Toggle(Tk::NoStrays) => "No far objects of rooms that are not in the picture",
            Item::Toggle(Tk::LoadingHold) => "Loading screens stay 3 seconds, as the logos",
            Item::Toggle(Tk::PauseBg) => "The game stops and goes silent while its window is not in front, as the original",
            Item::Toggle(Tk::EnglishSpeech) => "Voices in English, texts in your language (from the next level)",
            Item::Toggle(Tk::FontMenus) => "The title menus in the new font instead of the game's letters",
            Item::Toggle(Tk::FontTexts) => "Texts in the levels in the new font instead of the game's letters",
            Item::Toggle(Tk::RestyledMenus) => "The port's own title and pause menus instead of the game's",
            Item::Toggle(Tk::KeepLayout) => "Keep your button layout when a new game or a save resets it",
            Item::Toggle(Tk::MouseCamera) => "The mouse turns the camera while you play (click into a window first)",
            Item::Toggle(Tk::ReplacedTextures) => "Cleaner icons, copyright line and logo fill",
            Item::Toggle(Tk::AnalogWalk) => "Walk speed follows how far the stick is pushed",
            Item::Toggle(Tk::JumpBuffer) => "A jump pressed just before landing still counts (changes gameplay)",
            Item::Toggle(Tk::CamSwap) => "Swaps the left and right camera triggers",
            Item::Toggle(Tk::ButtonIcons) => "Button pictures in the game's hints",
            Item::Toggle(Tk::GroundDepth) => "Depth as the original: characters stand on the ground, not in it",
            Item::Toggle(Tk::Ps1Hud) => "Counters as on the PS1: tilted, bright, not squeezed in wide screens",
            Item::Toggle(Tk::Ps1Order) => "What covers what decided as on the PS1, in its drawing order",
            Item::Toggle(Tk::Ps1Speech) => "Speech from the PS1 at its own quality (needs the US PS1 disc imported)",
            Item::Toggle(Tk::Ps1Sounds) => "Sound effects from your PS1 disc: the cleaner originals (needs the PS1 disc imported)",
        }
    }

    fn restart(it: Item) -> bool {
        !matches!(it, Item::Joystick | Item::Keyboard | Item::FogDistance | Item::Continue | Item::Music | Item::Fx | Item::Quit |
                    Item::Preset | Item::Resolution | Item::Display | Item::FrameRate | Item::ShowAdvanced |
                    Item::Glyphs | Item::LetterShadow | Item::ButtonLayout | Item::MouseSens | Item::MouseInvert | Item::Toggle(Tk::MouseCamera) | Item::Toggle(Tk::Decals) | Item::Toggle(Tk::GroundDepth) | Item::Toggle(Tk::Ps1Hud) | Item::Toggle(Tk::Ps1Order) | Item::Toggle(Tk::Ps1Sounds) | Item::Toggle(Tk::Ps1Speech) |
                    Item::Toggle(Tk::TransLayers) | Item::Toggle(Tk::TitleLogoDepth) |
                    Item::Toggle(Tk::ButtonIcons) | Item::Toggle(Tk::FontMenus) | Item::Toggle(Tk::FontTexts) | Item::Toggle(Tk::RestyledMenus) | Item::Toggle(Tk::KeepLayout) |
                    Item::Toggle(Tk::ReplacedTextures) | Item::Toggle(Tk::LoadingHold) | Item::Toggle(Tk::PauseBg) | Item::Toggle(Tk::EnglishSpeech))
    }

    pub fn view(&self, music: u32, fx: u32) -> Option<View> {
        if !self.open {
            return None;
        }

        match self.page {
            Page::Quit => Some(View::Quit { yes: self.quit_yes }),
            Page::Settings => {
                let items = section(self.tab);
                let n = items.len();
                let first = 0;
                let mut rows = Vec::new();
                for (i, &item) in items.iter().enumerate() {
                    let label = crate::i18n::tr(Self::label(item));
                    let value = match item {
                        Item::Music => Some(Value::Gauge(if music < 50 { 0 } else { ((music - 50) / 5).max(1).min(10) as u8 })),
                        Item::Fx => Some(Value::Gauge((fx / 10).min(10) as u8)),
                        _ => self.value(item, music, fx).map(|v| Value::Text(crate::i18n::tr_value(tab_value(item, &v)))),
                    };
                    rows.push(RowView {
                        label,
                        value,
                        selected: self.row == i,
                        disabled: self.inert(item).is_some(),
                    });
                }

                let item = items[self.row];
                // the preset just chosen changes the picture fully only at the next start: said here, at the moment of the choice
                let desc = if item == Item::Preset && self.waits_for_restart(item) { crate::i18n::tr(RESTART_TO_APPLY) }
                           else { crate::i18n::tr(self.inert(item).unwrap_or(Self::desc(item, self.on_title))) };

                Some(View::Settings {
                    tab: self.tab,
                    rows,
                    first,
                    total: n,
                    desc,
                    restart: Self::restart(item) && self.inert(item).is_none(),
                    tabs: self.tab_count(),
                })
            }
        }
    }

    /// the anti-aliasing choices (2026-11-30): name, (msaa, ssaa, smaa, a2c, fsr render scale %)
    /// FSR 1 (experiment, 2026-11-30): AMD's quality modes 67 % and 50 %, with MSAA 4x as AMD asks for anti-aliased input
    pub const AA: [(&'static str, (u32, bool, bool, bool, u32)); 9] = [
        ("Off", (1, false, false, false, 0)), ("MSAA 2x", (2, false, false, false, 0)), ("MSAA 4x", (4, false, false, false, 0)),
        ("MSAA 8x", (8, false, false, false, 0)), ("MSAA 4x + coverage", (4, false, false, true, 0)), ("SSAA 2x", (1, true, false, false, 0)),
        ("SMAA", (1, false, true, false, 0)), ("FSR 1 Quality", (4, false, false, false, 67)), ("FSR 1 Performance", (4, false, false, false, 50)),
    ];
    /// the choices this build offers: the experiments (alpha coverage, SSAA 2x, FSR 1) need the local graphics crate
    /// (cargo feature a2c) and are hidden in other builds, so a release offers only what works there
    fn aa_choices() -> Vec<(&'static str, (u32, bool, bool, bool, u32))> {
        Self::AA.iter().copied().filter(|&(_, (_, ssaa, _, a2c, fsr))| cfg!(feature = "a2c") || !(ssaa || a2c || fsr != 0)).collect()
    }
    fn aa_of(t: &crate::settings::Toggles) -> (u32, bool, bool, bool, u32) { (t.msaa, t.ssaa, t.smaa, t.a2c, t.fsr) }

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

    pub fn live(f: sim::features::Feature) -> bool {
        matches!(f, sim::features::Feature::Decals |
                   sim::features::Feature::TransLayers |
                   sim::features::Feature::TitleLogoDepth |
                   sim::features::Feature::ButtonIcons |
                   sim::features::Feature::NoStrays |
                   sim::features::Feature::FontMenus |
                   sim::features::Feature::FontTexts |
                   sim::features::Feature::RestyledMenus |
                   sim::features::Feature::KeepLayout |
                   sim::features::Feature::ReplacedTextures |
                   sim::features::Feature::LoadingHold |
                   sim::features::Feature::PauseInBackground |
                   sim::features::Feature::GroundDepth |
                   sim::features::Feature::Ps1Hud |
                   sim::features::Feature::Ps1Order |
                   sim::features::Feature::RoomDepth |   // part of the draw order: without it the order works by half until a restart (rc5 review)
                   sim::features::Feature::Ps1Sounds |
                   sim::features::Feature::Ps1Speech |
                   sim::features::Feature::EnglishSpeech)
    }
}

#[cfg(test)]
mod tests {
    /// MENU-HIRES 12.7b condition 3 (perf04 2026-12-19, hand-written): every row of the Settings pages changes its value on a
    /// press (or emits the act that changes it: volumes, resolution, layout) and a settings change persists through the
    /// settings file; rows greyed for lack of a prerequisite (inert) are skipped and named
    #[test]
    fn every_settings_page_row_changes_and_persists() {
        use crate::settingspages::{rows, Build, SUBS};
        // an English game: the English speech row (shown only in other languages) is left out, because the game language is a global
        // the parallel tests share; it is a plain Toggle row, the same code path as the toggles tested here
        let b = Build { europe: false, ps1_extras: false, release: true, english_game: true };
        let mut skipped = Vec::new();
        // pass 1 the fresh (Original) settings; pass 2 the rows greyed there, with the renderer they need turned on
        let mut second = Vec::new();
        for pass in 0..2 { for s in SUBS {
            for it in rows(s, b).into_iter().chain((s == SUBS[0]).then_some(Item::Preset)) {
                if pass == 1 && !second.contains(&it) { continue; }
                // the game's own two screens and its fog distance: on the pages only (the old tabs lie over the game's own menu, which has them)
                if matches!(it, Item::Joystick | Item::Keyboard | Item::FogDistance) { continue; }
                // younger than the pages: nobody sees the old tabs with them, only recordings made before still open those
                if matches!(it, Item::Rumble | Item::LetterShadow | Item::Toggle(Tk::SoundSides | Tk::SoundLevels | Tk::MusicPlaysOn | Tk::PauseDarkens | Tk::NoStrays)) { continue; }
                let mut st = PortSettings::fresh();
                st.show_advanced = true;
                if pass == 1 { st.t.bblit_renderer = true; }
                let mut m = PortMenu::default();
                m.open_pause(st, false);
                // the display's modes as fill_display gives them (no SDL window in a unit test)
                m.modes = vec![(1920, 1080), (1280, 720), (640, 480)]; m.res = (1280, 720);
                m.go_to(it);
                assert_eq!(section(m.tab).get(m.row), Some(&it), "{it:?} not reachable");
                if m.inert(it).is_some() { if pass == 0 { second.push(it); } else { skipped.push(it); } continue; }
                let before = m.value(it, 5, 5);
                let acts = m.nav(Nav::Right);
                let after = m.value(it, 5, 5);
                assert!(after != before || !acts.is_empty(), "{s:?} {it:?}: no change, no act");
                if after != before {
                    // saved as Close / Apply save it (menuhost apply: the resolution is the menu's res)
                    m.s.resolution = Some(m.res); m.s.fullscreen = m.fullscreen; m.s.button_layout = m.layout;   // set_layout saves it too
                    let back = PortSettings::parse(&m.s.to_text());
                    let mut m2 = PortMenu::default();
                    m2.open_pause(back, back.fullscreen);   // the window opens in the saved mode
                    m2.modes = m.modes.clone(); m2.res = back.resolution.unwrap_or((1280, 720)); m2.layout = back.button_layout;   // the window size, the game's layout
                    assert_eq!(m2.value(it, 5, 5), after, "{it:?} does not persist through the settings file");
                }
            }
        }
        }   // pass
        assert!(skipped.is_empty(), "rows that never change: {skipped:?}");
        eprintln!("[test] greyed in Original, tested with the renderer on: {second:?}");
    }

    /// the keys of the settings file one row changes on a press (a fresh file with the renderer on or off, some rows need it and some its absence; saved as the program saves it)
    fn keys_of_row(it: Item, europe: bool) -> Vec<String> {
        // which of the two language-screen settings the row stands for is decided by the edition, a global the parallel tests share
        if it == Item::LangScreen { return vec![if europe { "start_language" } else { "language_screen" }.into()]; }
        let lines = |m: &PortMenu| { let mut s = m.s.clone(); s.resolution = Some(m.res); s.fullscreen = m.fullscreen; s.button_layout = m.layout; s.to_text() };
        let mut keys = Vec::new();
        for (right, renderer) in [(true, true), (false, true), (true, false), (false, false)] {
            let mut st = PortSettings::fresh(); st.show_advanced = true; st.t.bblit_renderer = renderer;
            let mut m = PortMenu::default(); m.open_pause(st, false);
            m.modes = vec![(1920, 1080), (1280, 720), (640, 480)]; m.res = (1280, 720);
            let before = lines(&m); m.step(it, if right { 1 } else { -1 });
            for (x, y) in before.lines().zip(lines(&m).lines()) { if x != y { keys.push(x.split('=').next().unwrap().to_string()); } }
        }
        keys.sort(); keys.dedup(); keys.retain(|k| k != "preset"); keys
    }
    /// Every key of the settings file is changed by a row of the older tabs AND by a row of the Settings pages, in both editions,
    /// or it is named here with the reason why it has none (the Europe edition's start_language had no row on the tabs, found by
    /// luck, 2026-12-22: the Original preset has only the tabs)
    #[test]
    fn every_saved_setting_has_a_row_or_a_reason() {
        use crate::settingspages::{rows, Build, SUBS};
        const NO_ROW: &[(&str, &str)] = &[
            ("cfg_version", "the file's version"), ("settings_version", "the file's version"), ("preset", "its own row, Preset"),
            ("base", "PS1 extras, not in this version"), ("language_screen", "PS1 extras, not in this version"),
            ("ps1_sounds", "PS1 extras, not in this version"), ("ps1_speech", "PS1 extras, not in this version"),
            ("port_pause_menu", "follows the preset (replay key)"), ("pause_input_v2", "follows the preset (replay key)"),
            ("wasd_keys", "follows the preset; the keys are on the game's Keyboard screen"), ("wasd_layout", "changed on the game's Keyboard screen"),
            ("ssaa", "anti-aliasing choices offered only by builds with the feature a2c, as in 0.3.1"), ("a2c", "anti-aliasing choices offered only by builds with the feature a2c, as in 0.3.1"), ("fsr", "anti-aliasing choices offered only by builds with the feature a2c, as in 0.3.1"),
        ];
        let all: Vec<String> = PortSettings::fresh().to_text().lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split_once('=')).map(|(k, _)| k.to_string()).collect();
        assert!(all.len() > 60, "the settings file's keys were not read: {}", all.len());
        for (k, _) in NO_ROW { assert!(all.iter().any(|a| a == k), "{k} is no key of the settings file"); }
        for europe in [false, true] {
            // English speech shows in another game language only, a global too: added to the tabs by hand (SECTIONS has the row)
            assert!(SECTIONS[0].contains(&Item::Toggle(Tk::EnglishSpeech)));
            let tabs: Vec<Item> = (0..SECTIONS.len()).flat_map(|t| section_in(t, europe)).chain([Item::Toggle(Tk::EnglishSpeech)]).collect();
            let b = Build { europe, ps1_extras: false, release: true, english_game: false };
            let pages: Vec<Item> = SUBS.iter().flat_map(|&s| rows(s, b)).collect();
            for (name, list, extra) in [("tabs", tabs, &[("sound_sides", "younger than the pages"), ("sound_levels", "younger than the pages"), ("music_plays_on", "younger than the pages"), ("pause_darkens", "younger than the pages"), ("no_strays", "younger than the pages"), ("rumble", "younger than the pages"), ("letter_shadow", "younger than the pages")][..]),
                ("pages", pages, &[("title_input_v2", "goes with restyled_menus"), ("restyled_menus", "the pages belong to the new menus; the preset leaves them (MENU-HIRES-DESIGN 12.7)"), ("show_advanced", "the pages have no advanced tabs")][..])] {
                let have: Vec<String> = list.iter().filter(|i| !matches!(i, Item::Preset | Item::Music | Item::Fx | Item::Continue | Item::Quit)).flat_map(|&i| keys_of_row(i, europe)).collect();
                let us = !europe && !have.iter().any(|h| h == "start_language");   // the US edition has one language and no such screen: no row
                let missing: Vec<_> = all.iter().filter(|k| !have.contains(k) && !(us && *k == "start_language") && !NO_ROW.iter().chain(extra).any(|(n, _)| n == k)).collect();
                assert!(missing.is_empty(), "{name}, Europe {europe}: no row for {missing:?}");
                // a reason that no longer holds is removed
                if !cfg!(feature = "ps1-extras") && !cfg!(feature = "a2c") { for (n, r) in NO_ROW.iter().chain(extra) { assert!(!have.iter().any(|h| h == n), "{name}, Europe {europe}: {n} has a row, but the list says: {r}"); } }
            }
        }
    }

    /// Confirm on a value row of the pages changes nothing, whatever the row (2026-11-30); on the title Button layout opens the
    /// game's controller screen and closes the pages
    #[test]
    fn confirm_changes_no_value_on_the_pages() {
        let _one = crate::menumode::ONE_TEST.lock().unwrap_or_else(|e| e.into_inner());
        use crate::settingspages::{Build, Pages, Screen, SUBS, locked_while_recording, rows};
        let b = Build { europe: true, ps1_extras: false, release: true, english_game: false };
        let mut n = 0;
        for sub in SUBS { for it in rows(sub, b).into_iter().chain((sub == SUBS[0]).then_some(Item::Preset)) {
            let mut m = PortMenu::default(); m.open_pause(crate::settings::PortSettings::fresh(), false);
            let mut p = Pages::new(b, false, locked_while_recording); p.go_to(it);
            assert!(matches!(p.screen, Screen::Page { .. }) != (it == Item::Preset), "{it:?} has a row"); m.pages = Some(p);
            let was = m.value(it, 50, 50);
            let want = match it { Item::Joystick => vec![Act::Apply, Act::GameScreen(5)], Item::Keyboard => vec![Act::Apply, Act::GameScreen(4)], _ => vec![Act::Apply] };
            assert_eq!(m.nav(Nav::Confirm), want, "{it:?}"); assert_eq!(m.value(it, 50, 50), was, "{it:?}"); n += 1;
        } }
        assert!(n > 40, "{n} rows");
        let mut m = PortMenu::default(); m.open_pause(crate::settings::PortSettings::fresh(), false); m.on_title = true;
        let mut p = Pages::new(b, false, locked_while_recording); p.go_to(Item::ButtonLayout); m.pages = Some(p);
        assert_eq!(m.nav(Nav::Confirm), vec![Act::LayoutScreen]); assert!(!m.open && m.pages.is_none());
    }
    /// the pages leave out what does nothing now, keep the selection on its row, and name the values that wait for a restart
    #[test]
    fn pages_hide_dead_rows_and_mark_restart_values() {
        use crate::settingspages::{locked_while_recording, Build, Pages, Screen, Sub};
        let b = Build { europe: true, ps1_extras: false, release: true, english_game: true };
        let mut m = PortMenu::default();
        let mut s = PortSettings::default(); s.set_preset(Preset::Modern);
        m.open_pause(s, false);
        let h = m.hidden_rows(true, true);
        for t in [Tk::Perspective, Tk::TransLayers, Tk::FontMenus, Tk::FontTexts] { assert!(h.contains(&Item::Toggle(t)), "{t:?} does nothing in Modern"); }
        assert!(h.contains(&Item::Shadows), "the shadows' own pass does not run in the PS1's order");
        for t in [Tk::FontMenus, Tk::TitleLogoDepth] { assert!(!m.hidden_rows(false, false).contains(&Item::Toggle(t)), "{t:?} acts on the game's own title menu"); }
        assert!(h.contains(&Item::Toggle(Tk::TitleLogoDepth)), "the logo row does nothing with the port's title menu");
        for t in [Tk::GroundDepth, Tk::Decals, Tk::WholeQuads, Tk::SkyDome, Tk::Haze] { assert!(!h.contains(&Item::Toggle(t)), "{t:?} changes the picture"); }
        m.set_pages(Pages::new(b, false, locked_while_recording));
        let p = m.pages.as_mut().unwrap();
        p.go_to(Item::Toggle(Tk::BblitRenderer));
        assert!(!m.waits_for_restart(Item::Toggle(Tk::BblitRenderer)));
        m.nav(Nav::Right);   // renderer off: its rows go, the original's come back, the selection stays
        assert!(m.waits_for_restart(Item::Toggle(Tk::BblitRenderer)));
        let p = m.pages.as_ref().unwrap();
        let Screen::Page { sub, row, .. } = p.screen else { panic!() };
        assert_eq!((sub, p.current_items()[row as usize]), (Sub::Advanced, Item::Toggle(Tk::BblitRenderer)));
        assert!(p.hidden.contains(&Item::Shadows) && !p.hidden.contains(&Item::Toggle(Tk::Perspective)));
        assert!(m.waits_for_restart(Item::Preset));
        for l in 0..6u8 { let t = crate::i18n::tr_in(l, RESTART_TO_APPLY); assert!(!t.is_empty() && (l == 0 || t != RESTART_TO_APPLY), "language {l}: {t}"); }
        m.nav(Nav::Left);
        assert!(!m.waits_for_restart(Item::Preset));
        assert!(!m.waits_for_restart(Item::Toggle(Tk::BblitRenderer)), "back to the running value: no mark");
        assert!(!m.pages.as_ref().unwrap().hidden.contains(&Item::FogDistance));
        // a row that goes while selected: the selection falls to the way back, inside the page
        let p = m.pages.as_mut().unwrap(); p.go_to(Item::FogDistance); p.hide(vec![Item::FogDistance]);
        let Screen::Page { row, .. } = p.screen else { panic!() };
        assert_eq!(row as usize, p.current_items().len());
    }
    /// review 2026-12-21 finding 1: the same per-row check through the Settings PAGES (PortMenu.pages = Some), the path the player uses
    /// since 12.7: every row's Right changes its value or emits the act that changes it (Music / Fx: the volume acts)
    #[test]
    fn every_settings_page_row_changes_through_the_pages() {
        use crate::settingspages::{Build, Pages, SUBS};
        let b = Build { europe: false, ps1_extras: false, release: true, english_game: true };
        let mut checked = 0; let mut second = Vec::new(); let mut skipped = Vec::new();
        for pass in 0..2 { for s in SUBS { for it in crate::settingspages::rows(s, b).into_iter().chain((s == SUBS[0]).then_some(Item::Preset)) {
            if matches!(it, Item::Joystick | Item::Keyboard) { continue; }   // they open a screen of the game's (confirm_changes_no_value_on_the_pages)
            if pass == 1 && !second.contains(&it) { continue; }
            let mut st = PortSettings::fresh();
            st.show_advanced = true;
            if pass == 1 { st.t.bblit_renderer = true; }
            let mut m = PortMenu::default();
            m.open_pause(st, false);
            m.modes = vec![(1920, 1080), (1280, 720), (640, 480)]; m.res = (1280, 720);
            let mut p = Pages::new(b, false, crate::settingspages::locked_while_recording);
            p.go_to(it);
            m.pages = Some(p);
            if m.inert(it).is_some() { if pass == 0 { second.push(it); } else { skipped.push(it); } continue; }
            let before = m.value(it, 5, 5);
            let acts = m.nav(Nav::Right);
            let after = m.value(it, 5, 5);
            assert!(after != before || !acts.is_empty(), "pages: {s:?} {it:?}: no change, no act");
            // F7u-2 (rc2 7u, 2026-12-22): the pages step the volumes clamped (Act::MusicStep / FxStep), not with the game's
            // wrapping Sound-menu functions (MusicUp at 95 wraps to OFF)
            if it == Item::Music { assert_eq!(acts, vec![Act::MusicStep(true)], "pages: Music Right"); assert_eq!(m.nav(Nav::Left), vec![Act::MusicStep(false)], "pages: Music Left"); }
            if it == Item::Fx { assert_eq!(acts, vec![Act::FxStep(true)], "pages: Fx Right"); assert_eq!(m.nav(Nav::Left), vec![Act::FxStep(false)], "pages: Fx Left"); }
            checked += 1;
        } } }
        assert!(skipped.is_empty(), "pages: rows that never change: {skipped:?}");
        assert!(checked > 20, "pages: only {checked} rows checked");
    }

    use super::*;
    use crate::settings::Toggles;

    fn menu() -> PortMenu { let mut m = PortMenu::default(); m.open_pause(PortSettings::default(), false); m }
    /// select the item in its section
    fn at(m: &mut PortMenu, it: Item) { for (s, items) in (0..SECTIONS.len()).map(section).enumerate() { if let Some(r) = items.iter().position(|&x| x == it) { m.tab = s; m.row = r; return; } } panic!("{it:?}"); }

    /// pause-menu audit 2026-12-02: without the BBLIT renderer the shadow, ground-depth, haze and fog rows are grey,
    /// unchangeable and say why; with it, perspective and translucent layers; the state follows the renderer row
    #[test]
    fn texture_pack_row_grey_for_the_other_colours() {
        use super::{pack_reason, PACK_PC, PACK_PS1};
        assert_eq!(pack_reason(Some("pc"), true), Some(PACK_PC));
        assert_eq!(pack_reason(Some("ps1"), false), Some(PACK_PS1));
        assert_eq!(pack_reason(Some("ps1"), true), None);
        assert_eq!(pack_reason(Some("pc"), false), None);
        assert_eq!(pack_reason(None, true), None);
    }

    #[test]
    fn rows_without_effect_are_grey() {
        crate::i18n::set_lang(0);
        let mut m = PortMenu::default();
        m.open_pause(PortSettings::fresh(), false);   // Original: no BBLIT renderer
        let view_of = |m: &PortMenu, it: Item| -> (bool, &'static str) {
            let Some(View::Settings { rows, desc, .. }) = m.view(80, 100) else { panic!() };
            let r = section(m.tab).iter().position(|&x| x == it).unwrap();
            (rows[r].disabled, desc)
        };
        for it in [Item::Shadows, Item::Toggle(Tk::GroundDepth), Item::Toggle(Tk::Haze), Item::Toggle(Tk::Fog), Item::Toggle(Tk::Smooth), Item::Toggle(Tk::Ps1Hud)] {
            at(&mut m, it);
            let before = m.s.t;
            assert_eq!(m.nav(Nav::Right), vec![], "{it:?} changed");
            assert_eq!(m.s.t, before, "{it:?} changed");
            assert_eq!(view_of(&m, it), (true, NEEDS_BBLIT), "{it:?}");
        }
        for it in [Item::Toggle(Tk::Perspective), Item::Toggle(Tk::TransLayers)] { at(&mut m, it); assert!(!view_of(&m, it).0, "{it:?}"); }
        // the BBLIT renderer on: the other way round
        at(&mut m, Item::Toggle(Tk::BblitRenderer));
        m.nav(Nav::Right);
        assert!(m.s.t.bblit_renderer);
        at(&mut m, Item::Shadows);
        assert!(!view_of(&m, Item::Shadows).0);
        m.nav(Nav::Right);
        assert_eq!(m.s.t.shadows, crate::settings::Shadows::Drop, "changeable again");
        for it in [Item::Toggle(Tk::Perspective), Item::Toggle(Tk::TransLayers)] {
            at(&mut m, it);
            let before = m.s.t;
            m.nav(Nav::Left);
            assert_eq!(m.s.t, before);
            assert_eq!(view_of(&m, it), (true, ALWAYS_BBLIT), "{it:?}");
        }
    }

    /// 2026-12-18 (every fix is a toggle; supersedes 2026-12-03, no menus toggle): the port's menus have a row on the
    /// Menus tab and a cfg's restyled_menus is honoured
    #[test]
    fn menus_toggle() {
        let mut m = PortMenu::default();
        m.open_pause(PortSettings::parse("cfg_version=2\npreset=modern\nrestyled_menus=0\n"), false);
        assert!(SECTIONS[3].contains(&Item::Toggle(Tk::RestyledMenus)));
        assert!(SECTIONS[4].contains(&Item::Toggle(Tk::KeepLayout)));
        let f: std::collections::HashMap<_, _> = m.s.features().into_iter().collect();
        assert_eq!(f.get(&sim::features::Feature::RestyledMenus), Some(&false), "restyled_menus=0 in the cfg is honoured");
    }
    /// N150 2026-12-23 (rc5): Original uses these tabs, and the Europe edition's row was in none of them
    #[test]
    fn language_screen_row_on_the_tabs() {
        let at = |europe: bool| (0..SECTIONS.len()).filter(|&t| section_in(t, europe).contains(&Item::LangScreen)).collect::<Vec<_>>();
        assert_eq!(at(true), vec![3]);
        assert_eq!(at(false), if crate::settings::PS1_EXTRAS { vec![8] } else { vec![] });
        assert!(section_in(3, true).len() <= VISIBLE);
        for t in 0..SECTIONS.len() { assert_eq!(section_in(t, false), section_of_build(t)); }
        let m = section_in(3, true); assert_eq!(m.last(), Some(&Item::ShowAdvanced)); assert_eq!(m.iter().filter(|i| **i == Item::LangScreen).count(), 1);
    }
    #[test]
    fn sections_cycle() {
        let mut m = menu();
        let mut seen = vec![];
        for _ in 0..5 { m.nav(Nav::NextTab); seen.push((m.tab, m.row)); }
        assert_eq!(seen, vec![(1, 0), (2, 0), (3, 0), (4, 0), (0, 2)], "the five main tabs");
        m.nav(Nav::PrevTab); assert_eq!((m.tab, m.row), (4, 0));
        assert!(SECTIONS.iter().all(|s| s.len() <= VISIBLE));
        // "Show advanced" adds the three technical tabs (the PSX one only with ps1-extras)
        m.go_to(Item::ShowAdvanced);
        assert_eq!(m.tab, 3);
        m.nav(Nav::Right);
        assert!(m.s.show_advanced);
        assert_eq!(m.tab_count(), if crate::settings::PS1_EXTRAS { 9 } else { 8 });
        let Some(View::Settings { tabs, .. }) = m.view(80, 100) else { panic!() };
        assert_eq!(tabs, m.tab_count());
        m.go_to(Item::Toggle(Tk::QuadFix));
        assert_eq!(TABS[m.tab], "Fixes");
        // every item has exactly one place
        let all: Vec<Item> = SECTIONS.iter().flat_map(|s| s.iter().copied()).collect();
        for (i, it) in all.iter().enumerate() { assert!(!all[i + 1..].contains(it), "{it:?} twice"); }
    }

    #[test]
    fn toggle_makes_custom_and_presets_reset() {
        let mut m = menu();
        at(&mut m, Item::Toggle(Tk::Decals));
        m.nav(Nav::Right);
        assert!(!m.s.t.decals); assert_eq!(m.s.preset(), Preset::Custom);
        at(&mut m, Item::Preset);
        m.nav(Nav::Right); assert_eq!(m.s.t, Toggles::original()); assert_eq!(m.s.preset(), Preset::Original);
        m.nav(Nav::Right); assert_eq!(m.s.t, Toggles::modern()); assert_eq!(m.s.preset(), Preset::Modern);
        m.nav(Nav::Left); assert_eq!(m.s.preset(), Preset::Original);
    }

    #[test]
    fn cycles_both_ways() {
        let mut m = menu();
        at(&mut m, Item::Msaa);   // MSAA 4x (Modern)
        m.nav(Nav::Right); assert_eq!((m.s.t.msaa, m.s.t.a2c), (8, false));
        if cfg!(feature = "a2c") {
            m.nav(Nav::Right); assert_eq!((m.s.t.msaa, m.s.t.a2c), (4, true));
            m.nav(Nav::Right); assert_eq!((m.s.t.msaa, m.s.t.ssaa), (1, true));
            m.nav(Nav::Right); assert!(m.s.t.smaa && !m.s.t.ssaa);
            m.nav(Nav::Right); assert_eq!((m.s.t.fsr, m.s.t.msaa), (67, 4));
            m.nav(Nav::Right); assert_eq!(m.s.t.fsr, 50);
            m.nav(Nav::Right); assert_eq!((m.s.t.msaa, m.s.t.fsr), (1, 0));   // Off
            m.nav(Nav::Left); assert_eq!(m.s.t.fsr, 50);
        } else {
            // a normal build skips the experiments: MSAA 8x -> SMAA -> Off
            m.nav(Nav::Right); assert!(m.s.t.smaa && !m.s.t.ssaa && !m.s.t.a2c);
            m.nav(Nav::Right); assert_eq!((m.s.t.msaa, m.s.t.smaa), (1, false));   // Off
            m.nav(Nav::Left); assert!(m.s.t.smaa);
        }
        at(&mut m, Item::ButtonLayout); m.layout = 0;
        assert_eq!(m.nav(Nav::Left), vec![Act::Layout(3)]);
        at(&mut m, Item::FrameRate);
        assert_eq!(m.nav(Nav::Right), vec![Act::FrameRate(30, true)]);
        assert_eq!(m.nav(Nav::Left), vec![Act::FrameRate(0, true)]);
        at(&mut m, Item::Display);
        assert_eq!(m.nav(Nav::Right), vec![Act::Fullscreen(true)]);
    }

    #[test]
    fn layout_screen_on_the_title() {
        let mut m = menu(); m.on_title = true; at(&mut m, Item::ButtonLayout);
        assert_eq!(m.nav(Nav::Confirm), vec![Act::LayoutScreen]); assert!(!m.open);
    }

    #[test]
    fn view_and_restart() {
        let m = menu();
        let Some(View::Settings { tab, rows, total, restart, .. }) = m.view(75, 60) else { panic!() };
        assert_eq!((tab, total, restart), (0, 4, false));
        assert_eq!(rows[0].value, Some(Value::Gauge(5)));
        assert_eq!(rows[2], RowView { label: "Continue", value: None, selected: true, disabled: false });
        assert!(PortMenu::restart(Item::Toggle(Tk::Widescreen)));
        assert!(!PortMenu::restart(Item::Toggle(Tk::Decals)));
        // the draw order and its room rules switch together, at once (rc5 review)
        assert!(PortMenu::live(sim::features::Feature::Ps1Order) && PortMenu::live(sim::features::Feature::RoomDepth));
        assert!(!PortMenu::restart(Item::Toggle(Tk::Ps1Order)));
        let mut m = menu(); at(&mut m, Item::Shadows);
        let Some(View::Settings { rows, .. }) = m.view(0, 0) else { panic!() };
        assert_eq!(rows[m.row].value.clone(), Some(Value::Text("Drop shadows".into())));
    }
}

#[cfg(test)]
mod volume_step_tests {
    /// F7u-2: our Settings pages' volume steps: Music OFF (0) or 50..100 by 5, Fx 0..100 by 10, never wrapping (the game's own
    /// Sound menu keeps its own stepping, which wraps at the ends)
    #[test]
    fn the_pages_volume_steps_clamp_and_never_wrap() {
        use super::{music_step, fx_step};
        assert_eq!(music_step(100, true), 100, "Music at full stays full");
        assert_eq!(music_step(95, true), 100);
        assert_eq!(music_step(85, true), 90);
        assert_eq!(music_step(0, true), 50, "from OFF the first audible step");
        assert_eq!(music_step(50, false), 0, "below the lowest step: OFF");
        assert_eq!(music_step(0, false), 0, "OFF stays OFF");
        assert_eq!(music_step(100, false), 95);
        assert_eq!(fx_step(100, true), 100);
        assert_eq!(fx_step(0, false), 0);
        assert_eq!(fx_step(30, true), 40);
        assert_eq!(fx_step(30, false), 20);
    }
}

/// F7u-2: the Settings pages' Music step (true = up): OFF (0) or 50..100 by 5, clamped
pub fn music_step(v: u32, up: bool) -> u32 { if up { if v < 50 { 50 } else { (v + 5).min(100) } } else if v <= 50 { 0 } else { v - 5 } }
/// F7u-2: the Settings pages' Sound FX step (true = up): 0..100 by 10, clamped
pub fn fx_step(v: u32, up: bool) -> u32 { if up { (v + 10).min(100) } else { v.saturating_sub(10) } }
