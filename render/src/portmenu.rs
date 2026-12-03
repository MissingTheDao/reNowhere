//! The port's pause menu (PLAN 7d, user 2026-11-25: pausing opens the options directly, sections as buttons Game / Video / Controls): state, navigation and the text lines (markup of the game's text engine on its 512x240 screen) the overlay draws.

use crate::settings::{PortSettings, Preset, RightStick, Glyphs, Shadows, LangScreen};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Nav { Up, Down, Left, Right, Confirm, Back, PrevTab, NextTab }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act { MusicUp, MusicDown, FxUp, FxDown, Fullscreen(bool), Close, Resume, QuitGame, Resolution(u32, u32), Layout(u8), LayoutScreen, FrameRate(i32, bool), Apply }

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

/// the tabs (user 2026-12-02: "rearrange the layout ... grouping items and maybe hiding items that the user would never
/// change", "hide advanced from normal view with a toggle", "the menu is getting way to crowded"): five for everyone, then
/// three technical ones shown only with "Show advanced" (Menus), and the PSX one with the ps1-extras build (hidden in release)
pub const TABS: [&str; 9] = ["Game", "Display", "Look", "Menus", "Controls", "Advanced", "Fixes", "More", "PSX"];
/// tabs always shown; ADV_TABS more with "Show advanced"
pub const MAIN_TABS: usize = 5;
pub const ADV_TABS: usize = 3;
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Item { Continue, Music, Fx, Quit, Preset, Base, Resolution, Display, FrameRate, Msaa, FadeIn, Shadows, LangScreen,
    RightStick, Glyphs, ButtonLayout, ShowAdvanced, MouseSens, MouseInvert, Toggle(Tk) }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tk { Widescreen, HudEdges, Ps1Res, BblitRenderer, Smooth, HighRes, Perspective, TexturePack, Ps1Light,
    Ps1Blend, Ps1TexColours, Fog, Haze, DrawDistance, Decals, TransLayers, SkyDome, QuadFix, WholeQuads, TitleLogoDepth, PartPool,
    SoundFixes, LoadingHold, ReplacedTextures, AnalogWalk, JumpBuffer, CamSwap, ButtonIcons, GroundDepth, Ps1Hud, Ps1Sounds, Ps1Speech, EnglishSpeech, FontMenus, FontTexts, WasdKeys, MouseCamera }
pub const SECTIONS: [&[Item]; 9] = [
  // Game: the volumes, English speech (a voice setting; shown only in another game language), the actions
  &[Item::Music, Item::Fx, Item::Toggle(Tk::EnglishSpeech), Item::Continue, Item::Quit],
  // Display: the window and its output
  &[Item::Resolution, Item::Display, Item::FrameRate, Item::Msaa, Item::Toggle(Tk::Widescreen)],
  // Look: the preset, the renderer and what players change about the picture (Shadows greys out without the renderer)
  &[Item::Preset, Item::Toggle(Tk::BblitRenderer), Item::Toggle(Tk::Smooth), Item::Toggle(Tk::HighRes), Item::Toggle(Tk::DrawDistance),
    Item::Shadows, Item::Toggle(Tk::TexturePack), Item::Toggle(Tk::Ps1TexColours)],
  // Menus: their look, the loading screens, the hints, and the switch for the technical tabs
  &[Item::Toggle(Tk::LoadingHold), Item::Toggle(Tk::ButtonIcons), Item::ShowAdvanced],
  // Controls: the pad, then the keyboard and mouse (player feedback 2026-12-02: WASD keys, a mouse camera)
  &[Item::RightStick, Item::Toggle(Tk::AnalogWalk), Item::ButtonLayout, Item::Toggle(Tk::WasdKeys), Item::Toggle(Tk::MouseCamera),
    Item::MouseSens, Item::MouseInvert],
  // Advanced: picture details (Fog, Haze, Feet on the ground grey without the renderer; Perspective, Glows with it)
  &[Item::Toggle(Tk::Fog), Item::Toggle(Tk::Haze), Item::Toggle(Tk::Ps1Light), Item::Toggle(Tk::Ps1Blend), Item::Toggle(Tk::ReplacedTextures),
    Item::Toggle(Tk::Perspective), Item::Toggle(Tk::TransLayers), Item::Toggle(Tk::GroundDepth)],
  // Fixes: the renderer's technical corrections
  &[Item::Toggle(Tk::HudEdges), Item::Toggle(Tk::Ps1Res), Item::FadeIn, Item::Toggle(Tk::SkyDome), Item::Toggle(Tk::Decals), Item::Toggle(Tk::QuadFix),
    Item::Toggle(Tk::WholeQuads), Item::Toggle(Tk::PartPool)],
  // More: the rest a player rarely changes
  &[Item::Toggle(Tk::SoundFixes), Item::Toggle(Tk::TitleLogoDepth), Item::Toggle(Tk::FontMenus), Item::Toggle(Tk::FontTexts), Item::Glyphs,
    Item::Toggle(Tk::JumpBuffer), Item::Toggle(Tk::CamSwap)],
  // PSX: the PS1 extras (ps1-extras builds only)
  &[Item::Base, Item::LangScreen, Item::Toggle(Tk::Ps1Hud), Item::Toggle(Tk::Ps1Sounds), Item::Toggle(Tk::Ps1Speech)],
];

/// the rows a section shows in this build: the PS1 extras only with the cargo feature ps1-extras (settings::PS1_EXTRAS)
pub fn section(tab: usize) -> Vec<Item> {
    SECTIONS[tab].iter().copied()
        .filter(|it| crate::settings::PS1_EXTRAS || !matches!(it, Item::Base | Item::LangScreen | Item::Toggle(Tk::Ps1Hud | Tk::Ps1Sounds | Tk::Ps1Speech)))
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
                            // a value row: Left / Right change it, Confirm only applies (user 2026-11-30: "I don't like
                            // that confirm changes the volume make it only left right and confirm just apply it")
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
            Tk::Decals => self.s.t.decals,
            Tk::TransLayers => self.s.t.trans_layers,
            Tk::SkyDome => self.s.t.sky_dome,
            Tk::QuadFix => self.s.t.quad_fix,
            Tk::WholeQuads => self.s.t.whole_quads,
            Tk::TitleLogoDepth => self.s.t.title_logo_depth,
            Tk::PartPool => self.s.t.part_pool,
            Tk::SoundFixes => self.s.t.sound_fixes,
            Tk::LoadingHold => self.s.t.loading_hold,
            Tk::EnglishSpeech => self.s.t.english_speech,
            Tk::FontMenus => self.s.t.font_menus,
            Tk::FontTexts => self.s.t.font_texts,
            Tk::WasdKeys => self.s.t.wasd_keys,
            Tk::MouseCamera => self.s.t.mouse_camera,
            Tk::ReplacedTextures => self.s.t.replaced_textures,
            Tk::AnalogWalk => self.s.t.analog_walk,
            Tk::JumpBuffer => self.s.t.jump_buffer,
            Tk::CamSwap => self.s.t.cam_swap,
            Tk::ButtonIcons => self.s.t.button_icons,
            Tk::GroundDepth => self.s.t.ground_depth,
            Tk::Ps1Hud => self.s.t.ps1_hud,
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
            Tk::Decals => self.s.t.decals = v,
            Tk::TransLayers => self.s.t.trans_layers = v,
            Tk::SkyDome => self.s.t.sky_dome = v,
            Tk::QuadFix => self.s.t.quad_fix = v,
            Tk::WholeQuads => self.s.t.whole_quads = v,
            Tk::TitleLogoDepth => self.s.t.title_logo_depth = v,
            Tk::PartPool => self.s.t.part_pool = v,
            Tk::SoundFixes => self.s.t.sound_fixes = v,
            Tk::LoadingHold => self.s.t.loading_hold = v,
            Tk::EnglishSpeech => self.s.t.english_speech = v,
            Tk::FontMenus => self.s.t.font_menus = v,
            Tk::FontTexts => self.s.t.font_texts = v,
            Tk::WasdKeys => self.s.t.wasd_keys = v,
            Tk::MouseCamera => self.s.t.mouse_camera = v,
            Tk::ReplacedTextures => self.s.t.replaced_textures = v,
            Tk::AnalogWalk => self.s.t.analog_walk = v,
            Tk::JumpBuffer => self.s.t.jump_buffer = v,
            Tk::CamSwap => self.s.t.cam_swap = v,
            Tk::ButtonIcons => self.s.t.button_icons = v,
            Tk::GroundDepth => self.s.t.ground_depth = v,
            Tk::Ps1Hud => self.s.t.ps1_hud = v,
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

    /// a row whose setting does nothing with the chosen renderer (pause-menu audit 2026-12-02, user: "a shadow toggle that
    /// really doesnt do anything"): the reason shown as its help line; the row is grey and cannot be changed, and the
    /// setting is exported as its effective value (settings::Toggles::effective). It follows the renderer row (which itself
    /// takes effect after a restart)
    pub fn inert(&self, it: Item) -> Option<&'static str> {
        let bblit = self.s.t.bblit_renderer;
        match it {
            Item::Shadows | Item::Toggle(Tk::GroundDepth) | Item::Toggle(Tk::Haze) | Item::Toggle(Tk::Fog) if !bblit => Some(NEEDS_BBLIT),
            Item::Toggle(Tk::Perspective) | Item::Toggle(Tk::TransLayers) if bblit => Some(ALWAYS_BBLIT),
            Item::Toggle(Tk::TexturePack) => pack_reason(crate::menudraw::texpack_colour(), self.s.t.effective().ps1_tex_colours),
            _ => None,
        }
    }

    /// change the item: dir +1 (Right, Confirm) or -1 (Left)
    fn step(&mut self, it: Item, dir: i32) -> Vec<Act> {
        if self.inert(it).is_some() { return vec![]; }
        use crate::settings::Base;
        let nav = if dir > 0 { Nav::Right } else { Nav::Left };
        match it {
            // the presets to choose are Original and Modern; Custom is shown by itself once a toggle differs from both
            // (user 2026-11-30: "custom would be the third preset"), choosing a preset again resets the toggles
            Item::Preset => {
                let next = match self.s.preset() { Preset::Original => Preset::Modern, Preset::Modern => Preset::Original,
                    Preset::Custom => if dir > 0 { Preset::Original } else { Preset::Modern } };
                self.s.set_preset(next);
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
            Item::Music | Item::Fx | Item::Continue | Item::Quit => vec![],
        }
    }

    fn label(it: Item) -> &'static str {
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
            Item::MouseInvert => "Invert mouse",
            Item::Glyphs => "Icon style",
            Item::ButtonLayout => "Button layout",
            Item::Music => "Music Volume",
            Item::Fx => "Sound FX",
            Item::Continue => "Continue",
            Item::Quit => "Quit Game",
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
                Tk::Decals => "Decals",
                Tk::TransLayers => "Glows on surfaces",
                Tk::SkyDome => "Sky dome",
                Tk::QuadFix => "No pop-in",
                Tk::WholeQuads => "Whole quads",
                Tk::TitleLogoDepth => "Title logo depth",
                Tk::PartPool => "More actors",
                Tk::SoundFixes => "Sound fixes",
                Tk::LoadingHold => "Loading Screens",
                Tk::EnglishSpeech => "English speech",
                Tk::FontMenus => "New font: menus",
                Tk::FontTexts => "New font: game texts",
                Tk::WasdKeys => "WASD keys",
                Tk::MouseCamera => "Mouse camera",
                Tk::ReplacedTextures => "New textures",
                Tk::AnalogWalk => "Analog walk",
                Tk::JumpBuffer => "Jump buffer",
                Tk::CamSwap => "Swap camera triggers",
                Tk::ButtonIcons => "Button icons",
                Tk::GroundDepth => "Feet on the ground",
                Tk::Ps1Hud => "PS1 HUD",
                Tk::Ps1Sounds => "PS1 sounds",
                Tk::Ps1Speech => "PS1 speech",
            }
        }
    }

    fn value(&self, it: Item, music: u32, fx: u32) -> Option<String> {
        match it {
            Item::Continue | Item::Quit => None,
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
            Item::LangScreen => Some(match self.s.t.language_screen { LangScreen::Never => "Never", LangScreen::First => "First start", LangScreen::Every => "Every start" }.into()),
            Item::Shadows => {
                match self.s.t.shadows {
                    crate::settings::Shadows::Original => Some("Original".into()),
                    crate::settings::Shadows::Drop => Some("Drop shadows".into()),
                    crate::settings::Shadows::RayTraced => Some("Ray-traced".into()),
                }
            }
            Item::MouseSens => Some(format!("{} %", self.s.mouse_sens)),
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
            Item::LangScreen => "The PS1's language choice at start; Every start brings it back (needs the PS1 disc imported)",
            Item::RightStick => "Turn the camera with the right stick",
            Item::MouseSens => "How fast the mouse turns the camera",
            Item::MouseInvert => "The mouse turns the camera the other way",
            Item::Glyphs => "Which controller's button pictures are shown",
            Item::ButtonLayout => {
                if on_title {
                    "Opens the controller configuration screen"
                } else {
                    "The game's four button configurations"
                }
            }
            Item::Toggle(Tk::Widescreen) => "Shows more of the scene on wide screens",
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
            Item::Toggle(Tk::DrawDistance) => "Draws and activates things further away",
            Item::Toggle(Tk::Decals) => "Holes and flat marks lie cleanly on the ground",
            Item::Toggle(Tk::TransLayers) => "Glows on surfaces without flicker or cut-outs",
            Item::Toggle(Tk::SkyDome) => "The sky is drawn behind everything",
            Item::Toggle(Tk::QuadFix) => "Walls and floors no longer vanish at the edges",
            Item::Toggle(Tk::WholeQuads) => "No split triangles on wide screens",
            Item::Toggle(Tk::TitleLogoDepth) => "The title's logo in front of the time machine",
            Item::Toggle(Tk::PartPool) => "Room for more characters on screen",
            Item::Toggle(Tk::SoundFixes) => "Looping sounds stop when you walk away",
            Item::Toggle(Tk::LoadingHold) => "Loading screens stay 3 seconds, as the logos",
            Item::Toggle(Tk::EnglishSpeech) => "Voices in English, texts in your language (from the next level)",
            Item::Toggle(Tk::FontMenus) => "The title menus in the new font instead of the game's letters",
            Item::Toggle(Tk::FontTexts) => "Texts in the levels in the new font instead of the game's letters",
            Item::Toggle(Tk::WasdKeys) => "WASD move, Space jump, Shift roll, Ctrl crouch, F action, R look, J or mouse kick, Q / E camera",
            Item::Toggle(Tk::MouseCamera) => "The mouse turns the camera while you play (click into a window first)",
            Item::Toggle(Tk::ReplacedTextures) => "Cleaner icons, copyright line and logo fill",
            Item::Toggle(Tk::AnalogWalk) => "Walk speed follows how far the stick is pushed",
            Item::Toggle(Tk::JumpBuffer) => "A jump pressed just before landing still counts",
            Item::Toggle(Tk::CamSwap) => "Swaps the left and right camera triggers",
            Item::Toggle(Tk::ButtonIcons) => "Button pictures in the game's hints",
            Item::Toggle(Tk::GroundDepth) => "Depth as the original: characters stand on the ground, not in it",
            Item::Toggle(Tk::Ps1Hud) => "Counters as on the PS1: tilted, bright, not squeezed in wide screens",
            Item::Toggle(Tk::Ps1Speech) => "Speech from the PS1 at its own quality (needs the US PS1 disc imported)",
            Item::Toggle(Tk::Ps1Sounds) => "Sound effects from your PS1 disc: the cleaner originals (needs the PS1 disc imported)",
        }
    }

    fn restart(it: Item) -> bool {
        !matches!(it, Item::Continue | Item::Music | Item::Fx | Item::Quit |
                    Item::Preset | Item::Resolution | Item::Display | Item::FrameRate | Item::ShowAdvanced |
                    Item::Glyphs | Item::ButtonLayout | Item::MouseSens | Item::MouseInvert | Item::Toggle(Tk::WasdKeys) | Item::Toggle(Tk::MouseCamera) | Item::Toggle(Tk::Decals) | Item::Toggle(Tk::GroundDepth) | Item::Toggle(Tk::Ps1Hud) | Item::Toggle(Tk::Ps1Sounds) | Item::Toggle(Tk::Ps1Speech) |
                    Item::Toggle(Tk::TransLayers) | Item::Toggle(Tk::TitleLogoDepth) |
                    Item::Toggle(Tk::ButtonIcons) | Item::Toggle(Tk::FontMenus) | Item::Toggle(Tk::FontTexts) |
                    Item::Toggle(Tk::ReplacedTextures) | Item::Toggle(Tk::LoadingHold) | Item::Toggle(Tk::EnglishSpeech))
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
                        _ => self.value(item, music, fx).map(|v| Value::Text(crate::i18n::tr_value(&v))),
                    };
                    rows.push(RowView {
                        label,
                        value,
                        selected: self.row == i,
                        disabled: self.inert(item).is_some(),
                    });
                }

                let item = items[self.row];
                let desc = crate::i18n::tr(self.inert(item).unwrap_or(Self::desc(item, self.on_title)));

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

    /// the anti-aliasing choices (user 2026-11-30: "just put it as option in aa"): name, (msaa, ssaa, smaa, a2c, fsr render scale %)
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
                   sim::features::Feature::FontMenus |
                   sim::features::Feature::FontTexts |
                   sim::features::Feature::ReplacedTextures |
                   sim::features::Feature::LoadingHold |
                   sim::features::Feature::GroundDepth |
                   sim::features::Feature::Ps1Hud |
                   sim::features::Feature::Ps1Sounds |
                   sim::features::Feature::Ps1Speech |
                   sim::features::Feature::EnglishSpeech)
    }
}

#[cfg(test)]
mod tests {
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
        for it in [Item::Shadows, Item::Toggle(Tk::GroundDepth), Item::Toggle(Tk::Haze), Item::Toggle(Tk::Fog)] {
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

    /// user 2026-12-03: no menus toggle any more ("the pause menu is our own one anyway"): no row for it in any tab, and
    /// our menus are on whatever an older cfg says
    #[test]
    fn no_menus_toggle() {
        let mut m = PortMenu::default();
        m.open_pause(PortSettings::parse("cfg_version=2\npreset=modern\nrestyled_menus=0\n"), false);
        assert!(SECTIONS.iter().flat_map(|s| s.iter()).all(|it| !format!("{it:?}").contains("Restyled")));
        let f: std::collections::HashMap<_, _> = m.s.features().into_iter().collect();
        assert_eq!(f.get(&sim::features::Feature::RestyledMenus), Some(&true), "restyled_menus=0 in the cfg is ignored");
    }

    #[test]
    fn confirm_applies_and_changes_nothing() {
        let mut m = menu(); m.row = 0;   // Music Volume
        assert_eq!(m.nav(Nav::Confirm), vec![Act::Apply]);
        at(&mut m, Item::Toggle(Tk::Decals)); assert_eq!(m.nav(Nav::Confirm), vec![Act::Apply]); assert!(m.s.t.decals);
        assert_eq!(m.nav(Nav::Right), vec![]); assert!(!m.s.t.decals);
    }

    #[test]
    fn continue_and_back_resume() {
        let mut m = menu(); assert_eq!(m.nav(Nav::Confirm), vec![Act::Resume]); assert!(!m.open);
        let mut m = menu(); assert_eq!(m.nav(Nav::Back), vec![Act::Resume]); assert!(!m.open);
    }

    #[test]
    fn quit_page() {
        let mut m = menu(); m.nav(Nav::Right); assert_eq!(m.row, 3);
        m.nav(Nav::Confirm); assert_eq!(m.page, Page::Quit);
        m.nav(Nav::Right); assert_eq!(m.nav(Nav::Confirm), vec![Act::QuitGame]);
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
        let mut m = menu(); at(&mut m, Item::Shadows);
        let Some(View::Settings { rows, .. }) = m.view(0, 0) else { panic!() };
        assert_eq!(rows[m.row].value.clone(), Some(Value::Text("Drop shadows".into())));
    }
}
