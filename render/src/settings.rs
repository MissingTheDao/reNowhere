//! Port settings (PLAN 7d, 2026-11-25): renowhere.cfg (key=value text; port.cfg before 2026-11-27, still read when renowhere.cfg is missing) in the save folder next to config.pc; read at boot, each setting fills its environment variable unless that variable is already set (env vars stay test overrides).

use std::path::{Path, PathBuf};
use std::fs;
use std::io::Write;

/// 2026-12-01: the PS1 extras (language screen, PS1 HUD, PS1 sounds, PS1 speech) need more review and are not
/// released without extensive testing: only a build with the cargo feature ps1-extras offers or uses them; in
/// every other build they stay off whatever the settings file or the PS1 base says
pub const PS1_EXTRAS: bool = cfg!(feature = "ps1-extras");

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Preset {
    Original,
    Modern,
    Custom,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Base {
    Pc,
    Ps1,
}

/// the PS1's language screen at start (2026-11-30):
/// Never (the PC: system language / saved config), at the first start (no saved choice yet), or every start
/// (as the PS1)
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum LangScreen { Never, First, Every }

impl LangScreen {
    pub fn name(self) -> &'static str { match self { LangScreen::Never => "never", LangScreen::First => "first", LangScreen::Every => "every" } }
    pub fn from_name(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() { "never" => Some(LangScreen::Never), "first" => Some(LangScreen::First), "every" => Some(LangScreen::Every), _ => None }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Shadows {
    Original,
    Drop,
    RayTraced,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Toggles {
    pub bblit_renderer: bool,
    pub widescreen: bool,
    pub hud_edges: bool,
    pub smooth: bool,
    pub high_res: bool,
    pub msaa: u32,
    pub perspective: bool,
    pub fade_in: f32,
    pub ps1_light: bool,
    pub ps1_blend: bool,
    /// the PlayStation's texture colours (no PC colour grading of texture uploads; PC data only, hub item 2026-12-02)
    pub ps1_tex_colours: bool,
    pub fog: bool,
    pub haze: bool,
    pub draw_distance: bool,
    /// BBLIT's wider actor activation (M5-AR, 4x the original's range, game logic): its own toggle, so the draw distance
    /// only draws (DM 2026-12-03: a recording made in one preset otherwise left its path in the other)
    pub wider_activation: bool,
    pub decals: bool,
    pub trans_layers: bool,
    pub sky_dome: bool,
    pub quad_fix: bool,
    pub whole_quads: bool,
    pub title_logo_depth: bool,
    pub part_pool: bool,
    pub sound_fixes: bool,
    /// faults of the PC version the PlayStation does not have, see `sim::game::better`
    pub sound_sides: bool,
    pub sound_levels: bool,
    pub music_plays_on: bool,
    pub pause_darkens: bool,
    pub no_strays: bool,
    /// the pad's motors, which the PC version forgot: 0 = off, 1 = weak, 2 = as on the PlayStation
    pub rumble: u8,
    /// the letters of our menus and texts: 0 = no shadow, 1 = a dark edge, 2 = that and shaded from light to dark (`lettering`)
    pub letter_shadow: u8,
    pub analog_walk: bool,
    pub jump_buffer: bool,
    pub right_stick: RightStick,
    pub cam_swap: bool,
    pub shadows: Shadows,
    pub language_screen: LangScreen,
    /// the title menus' letters in the port font (Feature::FontMenus)
    pub font_menus: bool,
    /// the in-level texts in the port font (Feature::FontTexts)
    pub font_texts: bool,
    /// the port's own title and pause menu drawing (Feature::RestyledMenus): Modern on, Original off (2026-12-18;
    /// was forced on in every preset since 12-02)
    pub restyled_menus: bool,
    /// keep the player's button layout when the game resets it at a new game or a load (Feature::KeepLayout; writes game
    /// +0x10051 and runs 0x448fa0): Modern on, Original off (2026-12-18; was on in every preset under Feature::Port)
    pub keep_layout: bool,
    /// the port's own pause menu (Modern); off = the game's own pause menu with the port's Settings hint (Original, 2026-12-18).
    /// Off is the shipped game, as for every flagged key (Coordinator 2026-12-18)
    pub port_pause_menu: bool,
    /// phase A title input (advisor 2026-12-18): on the port's title rows the game gets only the port's decisions (Modern);
    /// off = the title input before phase A, which the recordings up to settings_version 2 were made with. It has an effect
    /// only while restyled_menus is on (the port's title rows); Original has neither, so the shipped game is the same either way
    pub title_input_v2: bool,
    /// phase B (MENU-HIRES-DESIGN 12.2): the pause menu is the game's own with the port's Settings row; the port feeds the game only
    /// its decisions (pausefeed). Off: the old port pause menu input (recordings up to settings_version 3). Like title_input_v2,
    /// only while port_pause_menu is on
    pub pause_input_v2: bool,
    pub button_icons: bool,
    pub replaced_textures: bool,
    pub loading_hold: bool,
    pub texture_pack: bool,
    /// supersampling 2x and SMAA (2026-11-30): off in both presets for now
    pub ssaa: bool,
    pub smaa: bool,
    /// alpha to coverage with MSAA (BBLIT path: replaces the alpha split; anti-aliasing choice "MSAA 4x + alpha coverage")
    pub a2c: bool,
    /// FSR 1 upscaling (anti-aliasing choice "FSR 1 ..."): 0 = off, else the render scale in percent (experiment)
    pub fsr: u32,
    /// depth as the original (linear in view distance across the screen): characters stand on the ground instead of
    /// sinking into it (BBLIT path; 2026-11-30)
    pub ground_depth: bool,
    /// the PS1 HUD (2026-11-30):
    /// the PS1's HUD tilt, its 2x texture brightness on the 3D HUD and edge counters unsqueezed in wide screens
    pub ps1_hud: bool,
    /// the PlayStation's draw order (draw-order work): what covers what decided by the PS1's ordering tables, not a depth
    /// test (Modern on, Original off, every build; the PS1 look turns it on; DM 2026-12-04: no PS1 disc needed)
    pub ps1_order: bool,
    /// the game stops while its window is not in front, as the original (0x405950's foreground test; finding 12,
    /// 2026-12-05); on in both presets (DM: "nobody wants to die while Alt-Tabbed"); never in replays
    pub pause_bg: bool,
    /// the PS1's sound effects (2026-11-30): the level packs with
    /// the PS1 sound tables and samples, converted by the launcher from the player's own PS1 disc (PC sfx measured
    /// 15-25 dB SNR against the PS1 originals, peaks clipped); without imported packs nothing changes
    pub ps1_sounds: bool,
    /// the PS1's speech (decision 2026-11-30): the original XA clips from the player's PS1 disc at their own rate, for
    /// the languages and clips checked to be the same lines; any other clip stays the PC's
    pub ps1_speech: bool,
    /// the speech in English whatever the game language (2026-12-01):
    /// the XA speech, its clip lengths and offsets and the in-level voice banks of language 0;
    /// text and loading screens keep the game language. Off in Original and Modern (on = Custom)
    pub english_speech: bool,
    pub ps1_res: bool,
    /// the keyboard as a modern layout in the game's own key table (crate::wasdkeys), changed on the game's Keyboard screen; off (the
    /// Original preset) = the game's keys. Not a row of its own: the preset decides
    pub wasd_keys: bool,
    /// the mouse turns the camera (through the right stick's camera step), captured while playing
    pub mouse_camera: bool,
}

impl Toggles {
    pub fn original() -> Self {
        Self {
            bblit_renderer: false,
            widescreen: false,
            hud_edges: false,
            smooth: false,
            high_res: false,
            msaa: 1,
            perspective: false,
            fade_in: 0.0,
            ps1_light: false,
            ps1_blend: false,
            ps1_tex_colours: false,
            fog: false,
            haze: false,
            draw_distance: false,
            wider_activation: false,
            decals: false,
            trans_layers: false,
            sky_dome: false,
            quad_fix: false,
            whole_quads: false,
            title_logo_depth: false,
            part_pool: false,
            sound_fixes: false,
            sound_sides: false,
            sound_levels: false,
            music_plays_on: false,
            pause_darkens: false,
            no_strays: false,
            rumble: 0,
            letter_shadow: 2,
            analog_walk: false,
            jump_buffer: false,
            right_stick: RightStick::Off,
            cam_swap: false,
            shadows: Shadows::Original,
            language_screen: LangScreen::Never,
            font_menus: false,   // Original = the base game (2026-12-18): the game's own letters
            font_texts: false,
            restyled_menus: false,
            keep_layout: false,
            port_pause_menu: false,
            title_input_v2: false,
            pause_input_v2: false,
            button_icons: false,
            replaced_textures: false,
            loading_hold: false,
            texture_pack: false,
            ssaa: false,
            smaa: false,
            a2c: false,
            fsr: 0,
            ground_depth: false,
            ps1_hud: false,
            ps1_order: false,
            pause_bg: true,
            ps1_sounds: false,
            ps1_speech: false,
            english_speech: false,
            ps1_res: false,
            wasd_keys: false,
            mouse_camera: false,
        }
    }

    /// the values that take effect with the chosen renderer (pause-menu audit 2026-12-02): without the BBLIT renderer the
    /// drop shadows, "Feet on the ground", haze and its per-pixel fog and Smooth motion do not exist (FOG=1 there would only remove the
    /// game's own vertex fog), so they take the original's values; with it, perspective-correct texturing and the
    /// translucent layers are always on (Modern's values). The menu shows those rows grey (portmenu::PortMenu::inert),
    /// the export and the preset detection use these values, so a stored value can never act where the row is grey
    pub fn effective(&self) -> Toggles {
        let mut t = self.clone();
        if !t.bblit_renderer {
            let o = Toggles::original();
            (t.shadows, t.ground_depth, t.haze, t.fog) = (o.shadows, o.ground_depth, o.haze, o.fog);
            // the corrected HUD's width, place and brightness are drawn by it too: without it the counters would only be tilted
            t.ps1_hud = o.ps1_hud;
            // Smooth motion's in-between frames are drawn from BBLIT's snapshots only: without its renderer the threaded
            // render thread had nothing to draw and the last plain frame (the startup logo) stayed on screen while the game
            // ran behind it (player report P3, 2026-12-05)
            t.smooth = o.smooth;
        } else {
            let m = Toggles::modern();
            (t.perspective, t.trans_layers) = (m.perspective, m.trans_layers);
        }
        t
    }

    pub fn modern() -> Self {
        Self {
            bblit_renderer: true,
            widescreen: true,
            hud_edges: true,
            smooth: true,
            high_res: true,
            msaa: 4,
            perspective: true,
            fade_in: -1.0,
            ps1_light: true,
            ps1_blend: true,
            ps1_tex_colours: true,
            fog: true,
            haze: true,
            draw_distance: true,
            wider_activation: true,
            decals: true,
            trans_layers: true,
            sky_dome: true,
            quad_fix: true,
            whole_quads: true,
            title_logo_depth: true,
            part_pool: true,
            sound_fixes: true,
            sound_sides: true,
            sound_levels: true,
            music_plays_on: true,
            pause_darkens: true,
            no_strays: true,
            rumble: 2,
            letter_shadow: 1,
            analog_walk: true,
            jump_buffer: true,
            right_stick: RightStick::Analog,
            cam_swap: true,
            shadows: Shadows::Drop,
            language_screen: LangScreen::First,
            font_menus: true,
            font_texts: true,
            restyled_menus: true,
            keep_layout: true,
            port_pause_menu: true,
            title_input_v2: true,
            pause_input_v2: true,
            button_icons: true,
            replaced_textures: true,
            loading_hold: true,
            texture_pack: true,
            ssaa: false,
            smaa: false,
            a2c: false,
            fsr: 0,
            ground_depth: true,
            ps1_hud: true,
            ps1_order: true,
            pause_bg: true,
            ps1_sounds: true,
            ps1_speech: true,
            english_speech: false,
            ps1_res: false,
            wasd_keys: true,
            mouse_camera: true,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum RightStick {
    Off,
    Digital,
    Analog,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Glyphs {
    Auto,
    PlayStation,
    Xbox,
    Nintendo,
    Keyboard,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct PortSettings {
    pub base: Base,
    pub t: Toggles,
    // neutral settings (no preset changes them):
    pub glyphs: Glyphs,
    pub resolution: Option<(u32, u32)>,
    pub fullscreen: bool,
    pub button_layout: u8,
    pub fps: i32,
    pub vsync: bool,
    /// the Europe edition's language screen at its start (not part of a preset: a start-up choice, not a look)
    pub start_language: LangScreen,
    /// the pause menu shows its three technical tabs (2026-12-02); a
    /// view choice only, no preset reads it
    pub show_advanced: bool,
    /// the mouse camera's speed in percent (25..=400) and its direction
    pub mouse_sens: u32,
    pub mouse_invert: bool,
    /// the keys of the WASD layout, as the player left them on the Keyboard screen (crate::wasdkeys)
    pub wasd_layout: crate::wasdkeys::Keys,
}

impl Default for PortSettings {
    fn default() -> Self {
        Self {
            base: Base::Pc,
            t: Toggles::modern(),
            glyphs: Glyphs::Auto,
            resolution: None,
            fullscreen: false,
            button_layout: 0,
            fps: 0,
            vsync: true,
            start_language: LangScreen::Every,
            show_advanced: false,
            mouse_sens: 100,
            mouse_invert: false,
            wasd_layout: crate::wasdkeys::WASD,
        }
    }
}

impl Preset {
    pub fn name(self) -> &'static str {
        match self {
            Preset::Original => "original",
            Preset::Modern => "modern",
            Preset::Custom => "custom",
        }
    }

    pub fn from_name(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "original" => Some(Preset::Original),
            "modern" => Some(Preset::Modern),
            "custom" => Some(Preset::Custom),
            _ => None,
        }
    }
}

impl Base {
    pub fn name(self) -> &'static str {
        match self {
            Base::Pc => "pc",
            Base::Ps1 => "ps1",
        }
    }

    pub fn from_name(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "pc" => Some(Base::Pc),
            "ps1" => Some(Base::Ps1),
            _ => None,
        }
    }
}

impl Shadows {
    pub fn name(self) -> &'static str {
        match self {
            Shadows::Original => "original",
            Shadows::Drop => "drop",
            Shadows::RayTraced => "raytraced",
        }
    }

    pub fn from_name(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "original" => Some(Shadows::Original),
            "drop" => Some(Shadows::Drop),
            // ray-traced shadows exist only in the local rt experiment: a release build ignores the value (QA 2026-12-02)
            "raytraced" if cfg!(feature = "rt") => Some(Shadows::RayTraced),
            _ => None,
        }
    }
}

impl RightStick {
    pub fn name(self) -> &'static str {
        match self {
            RightStick::Off => "off",
            RightStick::Digital => "digital",
            RightStick::Analog => "analog",
        }
    }

    pub fn from_name(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "off" => Some(RightStick::Off),
            "digital" => Some(RightStick::Digital),
            "analog" => Some(RightStick::Analog),
            _ => None,
        }
    }
}

impl Glyphs {
    pub fn name(self) -> &'static str {
        match self {
            Glyphs::Auto => "auto",
            Glyphs::PlayStation => "playstation",
            Glyphs::Xbox => "xbox",
            Glyphs::Nintendo => "nintendo",
            Glyphs::Keyboard => "keyboard",
        }
    }

    pub fn from_name(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "auto" => Some(Glyphs::Auto),
            "playstation" => Some(Glyphs::PlayStation),
            "xbox" => Some(Glyphs::Xbox),
            "nintendo" => Some(Glyphs::Nintendo),
            "keyboard" => Some(Glyphs::Keyboard),
            _ => None,
        }
    }
}

pub fn saves_dir() -> Option<PathBuf> {
    if std::env::var("SAVES").as_deref() == Ok("0") {
        return None;
    }
    let d = std::env::var("RENOWHERE_SAVES")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            std::env::var("XDG_DATA_HOME")
                .map(PathBuf::from)
                .ok()
                .filter(|p| p.is_absolute())   // review B7: empty or relative is ignored (XDG spec)
                .unwrap_or_else(|| {
                    PathBuf::from(std::env::var("HOME").unwrap_or(".".into()))
                        .join(".local/share")
                })
                .join("renowhere/saves")
        });
    Some(d)
}

/// the settings file (2026-11-27)
pub const FILE: &str = "renowhere.cfg";
/// the earlier name: read when FILE does not exist yet, never written or deleted
pub const OLD_FILE: &str = "port.cfg";

impl PortSettings {
    pub const CFG_VERSION: u32 = 2;

    pub fn preset(&self) -> Preset {
        // the effective values only: a grey row's stored value does not make a preset Custom
        let e = self.t.effective();
        if e == Toggles::original().effective() {
            Preset::Original
        } else if e == Toggles::modern().effective() {
            Preset::Modern
        } else {
            Preset::Custom
        }
    }

    pub fn set_preset(&mut self, p: Preset) {
        match p {
            Preset::Original => self.t = Toggles::original(),
            Preset::Modern => self.t = Toggles::modern(),
            Preset::Custom => (),
        }
    }

    /// a settings file: `cfg_version` (missing = 1, the files before presets had toggles) decides how `preset` reads.
    /// Version 2: original / modern set the toggles first, then the file's toggle keys apply (custom keeps them).
    /// Version 1: every old preset behaved as Modern; `preset=ps1` meant the PS1 look (base Ps1).
    pub fn parse(text: &str) -> Self {
        let kv: Vec<(String, String)> = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#'))
            .filter_map(|l| l.split_once('=')).map(|(k, v)| (k.trim().to_lowercase(), v.trim().to_string())).collect();
        let get = |k: &str| kv.iter().rev().find(|(kk, _)| kk == k).map(|(_, v)| v.as_str());
        let version = get("cfg_version").and_then(|v| v.parse::<u32>().ok()).unwrap_or(1);
        let mut s = Self::default();
        match (version, get("preset").map(|p| p.to_lowercase())) {
            (2.., Some(p)) => { if let Some(p) = Preset::from_name(&p) { s.set_preset(p); } }
            (1, Some(p)) if p == "ps1" => s.base = Base::Ps1,
            _ => {}
        }
        for (k, v) in &kv { s.set_key(k, v); }
        // 0.3.0 files have no wider_activation key: their draw distance also activated far actors, so it carries over and
        // their gameplay stays as it was (DM 2026-12-03)
        if get("wider_activation").is_none() && get("draw_distance").is_some() { s.t.wider_activation = s.t.draw_distance; }
        s
    }

    /// one key of the file (unknown keys and bad values are ignored)
    fn set_key(&mut self, k: &str, v: &str) {
        let b = Self::parse_bool(v);
        let t = &mut self.t;
        match k {
            "base" => { if let Some(x) = Base::from_name(v) { self.base = x; } }
            "glyphs" => { if let Some(x) = Glyphs::from_name(v) { self.glyphs = x; } }
            "resolution" => {
                if v.eq_ignore_ascii_case("default") { self.resolution = None; }
                else if let Some((a, c)) = v.split_once('x') {
                    if let (Ok(w), Ok(h)) = (a.trim().parse::<u32>(), c.trim().parse::<u32>()) {
                        if (320..=16384).contains(&w) && (200..=16384).contains(&h) { self.resolution = Some((w, h)); }
                    }
                }
            }
            "fullscreen" => { if let Some(x) = b { self.fullscreen = x; } }
            "button_layout" => { if let Ok(n) = v.parse::<u8>() { if (1..=4).contains(&n) { self.button_layout = n - 1; } } }
            "fps" => { if let Ok(n) = v.parse::<i32>() { self.fps = n; } }
            "vsync" => { if let Ok(n) = v.parse::<i32>() { self.vsync = n != 0; } }
            "start_language" => { if let Some(x) = LangScreen::from_name(v) { self.start_language = x; } }
            "show_advanced" => { if let Some(x) = b { self.show_advanced = x; } }
            "mouse_sens" => { if let Ok(n) = v.parse::<u32>() { if (25..=400).contains(&n) { self.mouse_sens = n; } } }
            "mouse_invert" => { if let Some(x) = b { self.mouse_invert = x; } }
            "wasd_layout" => { if let Some(x) = crate::wasdkeys::from_text(v) { self.wasd_layout = x; } }
            "fsr" => { if let Ok(n) = v.parse::<u32>() { if n == 0 || (25..=100).contains(&n) { t.fsr = n; } } }
            "msaa" => { if let Ok(n) = v.parse::<u32>() { if (1..=16).contains(&n) { t.msaa = n; } } }
            "fade_in" => { if let Ok(f) = v.parse::<f32>() { if f.is_finite() && (f == -1.0 || (0.0..=10.0).contains(&f)) { t.fade_in = f; } } }
            "rumble" => { if let Ok(n @ 0..=2) = v.parse::<u8>() { t.rumble = n; } }
            "letter_shadow" => { if let Ok(n @ 0..=2) = v.parse::<u8>() { t.letter_shadow = n; } }
            "right_stick" => { if let Some(x) = RightStick::from_name(v) { t.right_stick = x; } }
            "shadows" => { if let Some(x) = Shadows::from_name(v) { t.shadows = x; } }
            "language_screen" => { if let Some(x) = LangScreen::from_name(v) { t.language_screen = x; } }
            _ => {
                let Some(x) = b else { return };
                let f: &mut bool = match k {
                    "bblit_renderer" => &mut t.bblit_renderer, "widescreen" => &mut t.widescreen,
                    "hud_edges" => &mut t.hud_edges, "smooth" => &mut t.smooth, "high_res" => &mut t.high_res,
                    "perspective" => &mut t.perspective, "ps1_light" => &mut t.ps1_light, "ps1_blend" => &mut t.ps1_blend, "ps1_tex_colours" => &mut t.ps1_tex_colours,
                    "fog" => &mut t.fog, "haze" => &mut t.haze, "draw_distance" => &mut t.draw_distance, "wider_activation" => &mut t.wider_activation,
                    "decals" => &mut t.decals, "trans_layers" => &mut t.trans_layers, "sky_dome" => &mut t.sky_dome,
                    "quad_fix" => &mut t.quad_fix, "whole_quads" => &mut t.whole_quads,
                    "title_logo_depth" => &mut t.title_logo_depth, "part_pool" => &mut t.part_pool,
                    "sound_fixes" => &mut t.sound_fixes, "sound_sides" => &mut t.sound_sides, "sound_levels" => &mut t.sound_levels, "music_plays_on" => &mut t.music_plays_on, "pause_darkens" => &mut t.pause_darkens, "no_strays" => &mut t.no_strays, "analog_walk" => &mut t.analog_walk,
                    "jump_buffer" => &mut t.jump_buffer, "cam_swap" => &mut t.cam_swap,
                    "button_icons" => &mut t.button_icons,
                    "font_menus" => &mut t.font_menus, "font_texts" => &mut t.font_texts, "restyled_menus" => &mut t.restyled_menus, "keep_layout" => &mut t.keep_layout, "port_pause_menu" => &mut t.port_pause_menu, "title_input_v2" => &mut t.title_input_v2, "pause_input_v2" => &mut t.pause_input_v2,
                    "replaced_textures" => &mut t.replaced_textures, "loading_hold" => &mut t.loading_hold,
                    "texture_pack" => &mut t.texture_pack, "ps1_res" => &mut t.ps1_res, "ssaa" => &mut t.ssaa, "smaa" => &mut t.smaa, "a2c" => &mut t.a2c, "ground_depth" => &mut t.ground_depth, "ps1_hud" => &mut t.ps1_hud, "ps1_order" => &mut t.ps1_order, "pause_in_background" => &mut t.pause_bg, "ps1_sounds" => &mut t.ps1_sounds, "ps1_speech" => &mut t.ps1_speech, "english_speech" => &mut t.english_speech, "wasd_keys" => &mut t.wasd_keys, "mouse_camera" => &mut t.mouse_camera,
                    _ => return,
                };
                *f = x;
            }
        }
    }

    fn parse_bool(s: &str) -> Option<bool> {
        match s.to_lowercase().as_str() {
            "1" | "true" | "on" => Some(true),
            "0" | "false" | "off" => Some(false),
            _ => None,
        }
    }

    pub fn to_text(&self) -> String {
        format!(
            "# reNowhere port settings (key=value; unknown keys are ignored)
cfg_version={}
settings_version={}
preset={}
base={}
bblit_renderer={}
widescreen={}
hud_edges={}
smooth={}
high_res={}
msaa={}
perspective={}
fade_in={}
ps1_light={}
ps1_blend={}
ps1_tex_colours={}
fog={}
haze={}
draw_distance={}
wider_activation={}
decals={}
trans_layers={}
sky_dome={}
quad_fix={}
whole_quads={}
title_logo_depth={}
part_pool={}
sound_fixes={}
sound_sides={}
sound_levels={}
music_plays_on={}
pause_darkens={}
no_strays={}
rumble={}
letter_shadow={}
analog_walk={}
jump_buffer={}
right_stick={}
cam_swap={}
shadows={}
language_screen={}
font_menus={}
font_texts={}
restyled_menus={}
keep_layout={}
port_pause_menu={}
title_input_v2={}
pause_input_v2={}
button_icons={}
replaced_textures={}
loading_hold={}
texture_pack={}
ssaa={}
smaa={}
a2c={}
fsr={}
ground_depth={}
ps1_hud={}
ps1_order={}
pause_in_background={}
ps1_sounds={}
ps1_speech={}
english_speech={}
ps1_res={}
glyphs={}
resolution={}
fullscreen={}
button_layout={}
fps={}
vsync={}
start_language={}
show_advanced={}
mouse_sens={}
mouse_invert={}
wasd_keys={}
mouse_camera={}
wasd_layout={}
",
            Self::CFG_VERSION,
            SETTINGS_VERSION,
            self.preset().name(),
            self.base.name(),
            if self.t.bblit_renderer { "1" } else { "0" },
            if self.t.widescreen { "1" } else { "0" },
            if self.t.hud_edges { "1" } else { "0" },
            if self.t.smooth { "1" } else { "0" },
            if self.t.high_res { "1" } else { "0" },
            self.t.msaa,
            if self.t.perspective { "1" } else { "0" },
            format!("{}", self.t.fade_in),
            if self.t.ps1_light { "1" } else { "0" },
            if self.t.ps1_blend { "1" } else { "0" },
            if self.t.ps1_tex_colours { "1" } else { "0" },
            if self.t.fog { "1" } else { "0" },
            if self.t.haze { "1" } else { "0" },
            if self.t.draw_distance { "1" } else { "0" },
            if self.t.wider_activation { "1" } else { "0" },
            if self.t.decals { "1" } else { "0" },
            if self.t.trans_layers { "1" } else { "0" },
            if self.t.sky_dome { "1" } else { "0" },
            if self.t.quad_fix { "1" } else { "0" },
            if self.t.whole_quads { "1" } else { "0" },
            if self.t.title_logo_depth { "1" } else { "0" },
            if self.t.part_pool { "1" } else { "0" },
            if self.t.sound_fixes { "1" } else { "0" },
            if self.t.sound_sides { "1" } else { "0" },
            if self.t.sound_levels { "1" } else { "0" },
            if self.t.music_plays_on { "1" } else { "0" },
            if self.t.pause_darkens { "1" } else { "0" },
            if self.t.no_strays { "1" } else { "0" },
            self.t.rumble,
            self.t.letter_shadow,
            if self.t.analog_walk { "1" } else { "0" },
            if self.t.jump_buffer { "1" } else { "0" },
            self.t.right_stick.name(),
            if self.t.cam_swap { "1" } else { "0" },
            self.t.shadows.name(),
            self.t.language_screen.name(),
            if self.t.font_menus { "1" } else { "0" },
            if self.t.font_texts { "1" } else { "0" },
            if self.t.restyled_menus { "1" } else { "0" },
            if self.t.keep_layout { "1" } else { "0" },
            if self.t.port_pause_menu { "1" } else { "0" },
            if self.t.title_input_v2 { "1" } else { "0" },
            if self.t.pause_input_v2 { "1" } else { "0" },
            if self.t.button_icons { "1" } else { "0" },
            if self.t.replaced_textures { "1" } else { "0" },
            if self.t.loading_hold { "1" } else { "0" },
            if self.t.texture_pack { "1" } else { "0" },
            if self.t.ssaa { "1" } else { "0" },
            if self.t.smaa { "1" } else { "0" },
            if self.t.a2c { "1" } else { "0" },
            self.t.fsr,
            if self.t.ground_depth { "1" } else { "0" },
            if self.t.ps1_hud { "1" } else { "0" },
            if self.t.ps1_order { "1" } else { "0" },
            if self.t.pause_bg { "1" } else { "0" },
            if self.t.ps1_sounds { "1" } else { "0" },
            if self.t.ps1_speech { "1" } else { "0" },
            if self.t.english_speech { "1" } else { "0" },
            if self.t.ps1_res { "1" } else { "0" },
            self.glyphs.name(),
            self.resolution.map_or("default".to_string(), |(w, h)| format!("{w}x{h}")),
            if self.fullscreen { "1" } else { "0" },
            self.button_layout + 1,
            self.fps,
            self.vsync as i32,
            self.start_language.name(),
            self.show_advanced as i32,
            self.mouse_sens,
            self.mouse_invert as i32,
            self.t.wasd_keys as i32,
            self.t.mouse_camera as i32,
            crate::wasdkeys::to_text(self.wasd_layout)
        )
    }

    pub fn load(dir: &Path) -> Self {
        fs::read_to_string(dir.join(FILE))
            .or_else(|_| fs::read_to_string(dir.join(OLD_FILE)))
            .map(|text| Self::parse(&text).with_menu_input())
            .unwrap_or_else(|_| Self::fresh())
    }

    /// a player's settings: the new title look always runs with its own input. A file with the look on and the input off (New menus
    /// turned on in Original, a Custom file of 0.3.x) got the old input, whose marked row can differ from the game's (2026-12-23)
    pub fn with_menu_input(mut self) -> Self { self.t.title_input_v2 = self.t.restyled_menus; self }

    /// a fresh install (no settings file yet) starts with the Original preset, the lightest (2026-12-02);
    /// a file without a preset key still reads as before (Modern-based)
    pub fn fresh() -> Self {
        Self { t: Toggles::original(), ..Self::default() }
    }

    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        fs::create_dir_all(dir)?;
        let tmp_path = dir.join("renowhere.cfg.tmp");
        let mut tmp_file = fs::File::create(&tmp_path)?;
        tmp_file.write_all(self.to_text().as_bytes())?;
        fs::rename(tmp_path, dir.join(FILE))?;
        Ok(())
    }

    /// the game's switches for these settings (read once at start: the toggles that are env switches need a restart).
    /// Every switch is exported explicitly: unset means the original (tests and harnesses; preset step B, 2026-11-30).
    pub fn env_pairs(&self) -> Vec<(&'static str, String)> {
        let t = &self.t.effective();
        let b = |x: bool| if x { "1" } else { "0" }.to_string();
        let mut p = vec![
            ("PRESET", self.base.name().to_string()),
            ("BBGPU", b(t.bblit_renderer)),
            ("HFR2", b(t.smooth)),
            ("HIRES", b(t.high_res)),
            ("MSAA", t.msaa.to_string()),
            ("PERSP", b(t.perspective)),
            ("FADEIN", format!("{}", t.fade_in)),
            ("RUMBLE", t.rumble.to_string()),
            ("PS1BLEND", b(t.ps1_blend)),
            ("PS1LIGHT", b(t.ps1_light)),
            ("FOG", b(t.fog)),
            ("ACTDIST", if t.wider_activation { "400" } else { "100" }.to_string()),
            ("SKYDOME", b(t.sky_dome)),
            ("QUADFIX", b(t.quad_fix)),
            ("QUADSPLIT", if t.whole_quads { "0" } else { "1" }.to_string()),
            ("ANALOG", b(t.analog_walk)),
            ("JUMPBUF", if t.jump_buffer { "4" } else { "0" }.to_string()),
            ("RSTICK", t.right_stick.name().to_string()),
            ("CAMSWAP", b(t.cam_swap)),
            ("SHADOWACT", if t.shadows == Shadows::Original { "0" } else { "25" }.to_string()),
            ("GLYPHS", self.glyphs.name().to_string()),
        ];
        if !t.widescreen { p.push(("WIDE", "0".to_string())); }
        if t.hud_edges { p.push(("HUDEDGES", "1".to_string())); }
        if !t.haze { p.push(("HAZE", "0".to_string())); }
        if t.ps1_res { p.push(("PS1RES", "1".to_string())); }
        // the AA experiments (alpha coverage, SSAA 2x, FSR 1) only in the a2c build, as the menu (review 2026-12-01: a
        // settings file could switch them on in a normal build)
        let exp = cfg!(feature = "a2c");
        if exp && t.ssaa { p.push(("SSAA", "2".to_string())); }
        if t.smaa { p.push(("POSTAA", "smaa".to_string())); }
        if exp && t.a2c { p.push(("A2C", "1".to_string())); }
        if exp && t.fsr > 0 { p.push(("FSR", t.fsr.to_string())); }
        if let Some((w, h)) = self.resolution { p.push(("WIN_W", w.to_string())); p.push(("WIN_H", h.to_string())); }
        if self.fullscreen { p.push(("FULLSCREEN", "1".to_string())); }
        if self.fps != 0 { p.push(("FPS", self.fps.to_string())); }
        if !self.vsync { p.push(("VSYNC", "0".to_string())); }
        p
    }

    /// the language screen is due at this start: the PS1 look always (as the PS1), else per the setting; `saved_choice` =
    /// a choice from an earlier start is kept (the save folder's config.pc, written when the screen ends)
    pub fn language_screen_due(&self, saved_choice: bool) -> bool {
        if crate::langscreen::europe() { return (PS1_EXTRAS && self.base == Base::Ps1) || self.start_language_due(saved_choice); }
        PS1_EXTRAS && (self.base == Base::Ps1 || match self.t.language_screen { LangScreen::Every => true, LangScreen::First => !saved_choice, LangScreen::Never => false })
    }

    /// the Europe edition's language screen at a start without a level (render::langscreen), in every preset
    pub fn start_language_due(&self, saved_choice: bool) -> bool {
        match self.start_language { LangScreen::Every => true, LangScreen::First => !saved_choice, LangScreen::Never => false }
    }

    pub fn features(&self) -> Vec<(sim::features::Feature, bool)> {
        let e = self.t.effective();
        let s = PortSettings { t: e, ..self.clone() };
        let me = &s;
        vec![
            (sim::features::Feature::Port, true),
            (sim::features::Feature::Decals, me.t.decals),
            (sim::features::Feature::TransLayers, me.t.trans_layers),
            (sim::features::Feature::TitleLogoDepth, me.t.title_logo_depth),
            (sim::features::Feature::Ps1Light, me.t.ps1_light),
            (sim::features::Feature::Ps1Blend, me.t.ps1_blend),
            (sim::features::Feature::Ps1TexColours, me.t.ps1_tex_colours),
            (sim::features::Feature::ButtonIcons, me.t.button_icons),
            // our title and pause menus always (2026-12-03: no menus toggle, the pause menu is the port's own);
            // a cfg's restyled_menus is ignored; the gates keep the game's title (ENHANCE=0, or TITLESTYLE=0)
            (sim::features::Feature::RestyledMenus, me.t.restyled_menus),
            (sim::features::Feature::KeepLayout, me.t.keep_layout),
            (sim::features::Feature::PortPauseMenu, me.t.port_pause_menu),
            (sim::features::Feature::TitleInputV2, me.t.title_input_v2),
            (sim::features::Feature::PauseInputV2, me.t.pause_input_v2),
            (sim::features::Feature::FontMenus, me.t.font_menus),
            (sim::features::Feature::FontTexts, me.t.font_texts),
            (sim::features::Feature::ReplacedTextures, me.t.replaced_textures),
            (sim::features::Feature::TexturePack, me.t.texture_pack),
            (sim::features::Feature::PartPool, me.t.part_pool),
            (sim::features::Feature::DrawDistance, me.t.draw_distance),
            (sim::features::Feature::WiderActivation, me.t.wider_activation),
            (sim::features::Feature::SoundFixes, me.t.sound_fixes),
            (sim::features::Feature::SoundSides, me.t.sound_sides),
            (sim::features::Feature::SoundLevels, me.t.sound_levels),
            (sim::features::Feature::MusicPlaysOn, me.t.music_plays_on),
            (sim::features::Feature::PauseDarkens, me.t.pause_darkens),
            (sim::features::Feature::NoStrays, me.t.no_strays),
            (sim::features::Feature::LoadingHold, me.t.loading_hold),
            (sim::features::Feature::ShadowOverBugs, me.t.shadows == Shadows::Drop),
            (sim::features::Feature::GroundDepth, me.t.ground_depth),
            // the PS1 base is the PS1's look, its HUD included (the menu row shows the toggle itself)
            // (not one of the PS1 extras since 2026-12-23: it needs no PS1 disc.) An old recording runs
            // with the counters it was made with: its file may say 1, which did nothing in the releases
            (sim::features::Feature::Ps1Hud, (me.t.ps1_hud || (PS1_EXTRAS && me.base == Base::Ps1)) && !crate::menumode::old_recording()),
            // the PS1 base hears the PS1's sounds as well
            (sim::features::Feature::Ps1Sounds, PS1_EXTRAS && (me.t.ps1_sounds || me.base == Base::Ps1)),
            (sim::features::Feature::Ps1Speech, PS1_EXTRAS && (me.t.ps1_speech || me.base == Base::Ps1)),
            // the PS1 look draws in the PS1's order as well
            (sim::features::Feature::Ps1Order, me.t.ps1_order || (PS1_EXTRAS && me.base == Base::Ps1)),
            // the order with the port's one departure from it; the PS1 look keeps the PS1's own order
            (sim::features::Feature::RoomDepth, me.t.ps1_order && !(PS1_EXTRAS && me.base == Base::Ps1)),
            (sim::features::Feature::EnglishSpeech, me.t.english_speech),
            (sim::features::Feature::PauseInBackground, me.t.pause_bg),
        ]
    }
}

/// What a settings key does to the game itself (finding 2026-12-17, A/B still set bisection). How a key is classified (advisor
/// 2026-12-17), so the next case classifies itself: a key with which the replay of a recorded pad leaves the recorded path is
/// ChangesGameplay; one with which the replay stays in step and only named memory differs is AltersGameMemory; every other key
/// changes only what is drawn or heard. Gates and recordings read this: a gate forces these keys off, a recording stores them
/// (<pad>.cfg). The menu's "(changes gameplay)" suffix is separate (MENU_GAMEPLAY_SUFFIX): only where a player's game is known to
/// differ.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameEffect {
    /// changes the game's behaviour or timing (the menu says "(changes gameplay)")
    ChangesGameplay,
    /// alters data in game memory for a visual effect (texture data); the game's behaviour is unchanged
    AltersGameMemory,
}
/// the game-affecting keys of renowhere.cfg with their effect; every other key changes only what is drawn or heard
pub const GAME_AFFECTING: &[(&str, GameEffect)] = &[
    ("widescreen", GameEffect::ChangesGameplay),
    ("jump_buffer", GameEffect::ChangesGameplay),
    ("wider_activation", GameEffect::ChangesGameplay),
    ("ps1_tex_colours", GameEffect::AltersGameMemory),
    // the replay of L01D1 leaves the recorded path at step 2561 (clock reads: the DS cursor instead of the ticks); clean on LB02;
    // its effect on what a player can do is unknown, so the menu text stays as it is
    ("sound_fixes", GameEffect::ChangesGameplay),
    ("sound_sides", GameEffect::ChangesGameplay),
    ("sound_levels", GameEffect::ChangesGameplay),
    ("music_plays_on", GameEffect::ChangesGameplay),
    ("pause_darkens", GameEffect::ChangesGameplay),
    // fewer faces in the lists of a picture; nothing outlasts it
    ("no_strays", GameEffect::AltersGameMemory),
    // together (not alone) they change the game's drawing state on L01D1 steps 7607-7617 (room table rectangles, draw-list
    // words, vertex pool): r_fog_post writes the engine's fog range, draw_distance doubles it; the replay stays in step. Both are
    // flagged, so gates force both off; identity sets keep one of them on (advisor 2026-12-17)
    ("fog", GameEffect::AltersGameMemory),
    ("draw_distance", GameEffect::AltersGameMemory),
    // padglyph::key_name (HOST_KEYNAME in 0x44d100): with a pad style in use (glyphs = playstation / xbox / nintendo, or auto
    // with a pad connected) it writes the font's icon character 0xAC into the game's key-name buffer, so the laid-out glyph
    // records (and their count) differ from the original's. Off in Original; every identity run so far had no pad
    // (perf04 2026-12-18, until the draw-only prompt glyphs of MENU-HIRES-DESIGN section 10 replace it)
    ("button_icons", GameEffect::AltersGameMemory),
    // ps1_hud: the 3D counters are drawn through tilted part matrices. The matrices are put back right after the drawer, but the
    // vertices computed from them stay in the vertex pool until the next frame (review 2026-12-23). Off in Original
    ("ps1_hud", GameEffect::AltersGameMemory),
    // keep_layout (menuhost::keep_layout): re-applies the player's button layout after a new game or a load reset it, by writing
    // game+0x10051 and running 0x448fa0 (the pad action bits): game memory differs from the original's (perf04 2026-12-18)
    ("keep_layout", GameEffect::AltersGameMemory),
    // port_pause_menu: the pause input goes to the port's pause menu instead of the game's own (recordings made with one leave
    // their path at the first pause in the other)
    ("port_pause_menu", GameEffect::ChangesGameplay),
    // title_input_v2: the port's title rows feed the game only the port's decisions; a recording made with the other input
    // leaves its path at its first title choice (154834 at step 421)
    ("title_input_v2", GameEffect::ChangesGameplay),
    // pause_input_v2: the pause rows feed the game only the port's decisions, and the game's own Video / Controls / Sound screens
    // run (action 120 not intercepted): a recording made with the old pause menu leaves its path at its first pause choice
    ("pause_input_v2", GameEffect::ChangesGameplay),
    // restyled_menus (menuhost): the title restyle runs the game's drawer 0x44cfa0 on its own glyph records (the vertex pool
    // differs in menu frames), and the port menu's input path writes the pad word 0x4b31c2, 0x4b18d0 and the pause byte
    // 0x4b226c; nothing outlasts the menu steps (credited 154834 ran with it on), but menu-step memory differs (perf04 2026-12-18)
    // phase A (advisor 2026-12-18 change 4): the input reaching the game's title walker is the port's decision, not the pad
    ("restyled_menus", GameEffect::ChangesGameplay),
];
/// the keys whose menu help ends in "(changes gameplay)": a player's game is known to differ with them on
pub const MENU_GAMEPLAY_SUFFIX: &[&str] = &["widescreen", "jump_buffer", "wider_activation"];
/// the effect of a settings key on the game (None: drawing or sound only)
pub fn game_effect(key: &str) -> Option<GameEffect> {
    GAME_AFFECTING.iter().find(|(k, _)| *k == key).map(|(_, e)| *e)
}

/// A recording keeps the settings it was made with (DM 2026-12-03): PADREC writes them next to the pad as <pad>.cfg,
/// and PADPLAY replays with <pad>.cfg when it exists. Settings that change the game (the wider actor activation, the
/// jump buffer, ...) otherwise send a replay off its recorded path. Without a .cfg the saves' settings are used, as before.
/// the settings version a file was written with (to_text writes `settings_version`; files without it are version 1, written
/// before 2026-12-18)
/// 5 (2026-12-23): no new key; the menus' inputs follow a preset change in the session (menumode), so a replay of a recording made
/// before keeps the inputs it started with
/// 6 (2026-12-28): the four faults of the PC version the PlayStation does not have; an older recording plays with them
pub const SETTINGS_VERSION: u32 = 6;

/// the keys that changed meaning on 2026-12-18 (Original = the unfixed base game; advisor 2026-12-18): (key, the value it had
/// before, the last settings_version without the key). Recordings made before carry none of them; a replay gives them these
/// values. Only replays are migrated, never a player's own cfg.
pub const MIGRATION: &[(&str, &str, u32)] = &[("restyled_menus", "1", 1), ("keep_layout", "1", 1), ("port_pause_menu", "1", 1), ("title_input_v2", "0", 2), ("pause_input_v2", "0", 3),
    ("sound_sides", "0", 5), ("sound_levels", "0", 5), ("music_plays_on", "0", 5), ("pause_darkens", "0", 5), ("no_strays", "0", 5), ("rumble", "0", 5)];

pub fn file_settings_version(text: &str) -> u32 {
    text.lines().filter_map(|l| l.trim().split_once('=')).find(|(k, _)| k.trim() == "settings_version")
        .and_then(|(_, v)| v.trim().parse().ok()).unwrap_or(1)
}

/// a recording's settings text with the MIGRATION rows it lacks appended; returns the text and the keys added
pub fn migrate_recording_text(text: &str) -> (String, Vec<&'static str>) {
    let v = file_settings_version(text);
    let mut out = text.to_string();
    if !out.is_empty() && !out.ends_with('\n') { out.push('\n'); }
    let mut added = Vec::new();
    for &(key, old, upto) in MIGRATION {
        let has = text.lines().filter_map(|l| l.trim().split_once('=')).any(|(k, _)| k.trim().eq_ignore_ascii_case(key));
        if v <= upto && !has {
            out.push_str(&format!("{key}={old}\n"));
            added.push(key);
        }
    }
    (out, added)
}

/// the settings a run uses, written to <PADREC>.cfg when it records: the saves' settings, or with PADPLAY (a replay, or lane 2:
/// a source replayed on the live clock and recorded anew) the source's settings, so a lane-2 recording names the settings it
/// was really made with (before 2026-12-18 it wrote the saves' settings even when the source's were used)
fn recording_settings(saved: PortSettings) -> PortSettings {
    let used = played_settings(saved);
    if let Ok(p) = crate::env_rec_path("PADREC") {
        match fs::write(format!("{p}.cfg"), recorded_text(&used, crate::menumode::old_recording(), crate::menumode::OLD_TABS.load(std::sync::atomic::Ordering::Relaxed))) {
            Ok(()) => eprintln!("[replay] recording with preset {}: settings saved to {p}.cfg", used.preset().name()),
            Err(e) => eprintln!("[replay] {p}.cfg not written: {e}"),
        }
    }
    used
}

/// a recording's own line, never in a player's file: Original's Settings are the pages and the Preset is their first line (0.4.2). A
/// recording without it was made with Original's tabbed menu and the Preset on the Graphics page, which its replay keeps. (Not a new settings version: that would rewrite every player's file.)
pub const PAGES_MARK: &str = "original_settings_pages=1";
/// an old recording recorded anew keeps an old version, so that its replay keeps the inputs too
fn recorded_text(s: &PortSettings, old: bool, tabs: bool) -> String {
    let t = s.to_text();
    let t = if old { t.replace(&format!("settings_version={SETTINGS_VERSION}\n"), "settings_version=4\n") } else { t };
    if old || tabs { t } else { format!("{t}{PAGES_MARK}\n") }
}
fn has_pages_mark(text: &str) -> bool { text.lines().any(|l| l.trim() == PAGES_MARK) }

fn played_settings(saved: PortSettings) -> PortSettings {
    let Ok(p) = crate::env_rec_path("PADPLAY") else { return saved };
    // the recording's settings: its own cfg, else the saves' file as written (not re-encoded: its version must show), else
    // the saves' settings (a fresh install)
    let (text, from) = match fs::read_to_string(format!("{p}.cfg")) {
        Ok(text) => (text, "the recording's cfg"),
        Err(_) => match saves_dir().map(|d| fs::read_to_string(d.join(FILE))) {
            Some(Ok(text)) => (text, "the saves' cfg (the recording has none)"),
            _ => (saved.to_text(), "fresh settings (no cfg)"),
        },
    };
    let (text, added) = migrate_recording_text(&text);
    if !added.is_empty() {
        eprintln!("[replay] settings migrated for a recording of settings version {}: {}", file_settings_version(&text), added.join(" "));
    }
    crate::menumode::OLD_RECORDING.store(file_settings_version(&text) < 5, std::sync::atomic::Ordering::Relaxed);
    crate::menumode::OLD_TABS.store(!has_pages_mark(&text), std::sync::atomic::Ordering::Relaxed);
    let rec = PortSettings::parse(&text);
    eprintln!("[replay] replaying with {from}, preset {}, menu inputs {}", rec.preset().name(), if crate::menumode::old_recording() { "as recorded" } else { "follow the settings" });
    rec
}

/// a frame-rate change from the pause menu for the render thread: (fps, vsync), applied between frames
pub static RATE_REQ: std::sync::Mutex<Option<(i32, bool)>> = std::sync::Mutex::new(None);

/// a gate run (RENOWHERE_GATE=1; advisor 2026-12-17, next-bin item f; allow-list advisor 2026-12-18): every game-affecting key
/// (GAME_AFFECTING) that is on is forced off unless `allow` lists it (a credited session's registry row: the keys its recording
/// ran with on); returns the settings, the keys forced off and the listed keys left on
pub fn gate_settings(s: PortSettings, allow: &[&str]) -> (PortSettings, Vec<&'static str>, Vec<&'static str>) {
    let (mut forced, mut kept) = (Vec::new(), Vec::new());
    let text: String = s.to_text().lines().map(|l| {
        let k = l.split('=').next().unwrap_or("");
        match GAME_AFFECTING.iter().find(|(g, _)| *g == k) {
            Some((g, _)) if l.split_once('=').is_some_and(|(_, v)| v.trim() != "0") => {
                if allow.contains(g) { kept.push(*g); format!("{l}\n") } else { forced.push(*g); format!("{g}=0\n") }
            }
            _ => format!("{l}\n"),
        }
    }).collect();
    (PortSettings::parse(&text), forced, kept)
}

/// A7, the 0.4.0 slice (Coordinator 2026-12-19): a player's settings file from an older settings version, as this version
/// reads it. A named preset (original / modern; 0.3.x wrote every toggle besides the name, so the stored toggles would
/// override the preset's current table and turn the file into Custom): that preset's current table, the neutral values
/// (resolution, fullscreen, fps, vsync, button layout, mouse, glyphs, base) kept. Custom or no preset: every stored toggle
/// kept, the keys added since get the values of the behaviour the file was written with (MIGRATION, as for replays).
/// None = already current. REAPPLY_NAMED_PRESETS false = option (b): every file as Custom.
pub const REAPPLY_NAMED_PRESETS: bool = true;
pub fn migrate_player_text(text: &str) -> Option<PortSettings> {
    if file_settings_version(text) >= SETTINGS_VERSION { return None; }
    let get = |k: &str| text.lines().filter_map(|l| l.trim().split_once('=')).filter(|(kk, _)| kk.trim().eq_ignore_ascii_case(k))
        .last().map(|(_, v)| v.trim().to_lowercase());
    let cfg2 = get("cfg_version").and_then(|v| v.parse::<u32>().ok()).unwrap_or(1) >= 2;
    let named = match get("preset").as_deref() { Some("original") => Some(Preset::Original), Some("modern") => Some(Preset::Modern), _ => None };
    match named {
        Some(p) if cfg2 && REAPPLY_NAMED_PRESETS => { let mut s = PortSettings::parse(text); s.set_preset(p); Some(s) }
        // ps1_hud was written as 1 by a Custom made from Modern but did nothing in the releases: such a file keeps the counters it had
        _ => { let mut s = PortSettings::parse(&migrate_recording_text(text).0); if file_settings_version(text) < 5 { s.t.ps1_hud = false; } Some(s) }
    }
}

/// A7: once, on a player's start (never in a replay or a gate run): an older settings file is copied to
/// renowhere.cfg.bak-v<its version> (an existing backup is kept), then rewritten in this version. Returns the log line.
pub fn migrate_player_cfg(dir: &Path) -> Option<String> {
    let bytes = fs::read(dir.join(FILE)).ok()?;
    // a damaged file (not text): kept as renowhere.cfg.bak-damaged, the game starts on fresh settings (Coordinator 2026-12-19)
    let Ok(text) = String::from_utf8(bytes.clone()) else {
        let bak = dir.join(format!("{FILE}.bak-damaged"));
        if !bak.exists() {
            if let Err(e) = fs::write(&bak, &bytes) { return Some(format!("[settings] damaged settings file not replaced: backup {} failed ({e})", bak.display())); }
        }
        return Some(match PortSettings::fresh().save(dir) {
            Ok(()) => format!("[settings] the settings file was damaged: fresh settings (Original), the old file is {}", bak.display()),
            Err(e) => format!("[settings] the settings file was damaged and could not be replaced ({e})"),
        });
    };
    let v = file_settings_version(&text);
    let s = migrate_player_text(&text)?;
    let bak = dir.join(format!("{FILE}.bak-v{v}"));
    if !bak.exists() {
        if let Err(e) = fs::write(&bak, &text) { return Some(format!("[settings] not migrated: backup {} failed ({e})", bak.display())); }
    }
    match s.save(dir) {
        Ok(()) => Some(format!("[settings] migrated settings version {v} -> {SETTINGS_VERSION}, preset {} (backup {})", s.preset().name(), bak.display())),
        Err(e) => Some(format!("[settings] migration not written ({e}); the backup is {}", bak.display())),
    }
}

pub fn apply_boot() -> PortSettings {
    // A7: a player's start only (a replay reads its recording's settings, a gate run its own)
    if crate::env_rec_path("PADPLAY").is_err() && sim::env_var!("RENOWHERE_GATE") != Ok("1") {
        if let Some(line) = saves_dir().and_then(|d| migrate_player_cfg(&d)) { eprintln!("{line}"); }
    }
    let saved = saves_dir()
        .map(|d| PortSettings::load(&d))
        .unwrap_or_else(PortSettings::fresh);
    let s = recording_settings(saved);
    let s = if sim::env_var!("RENOWHERE_GATE") == Ok("1") {
        let allow_env = sim::env_var!("GATE_ALLOW").unwrap_or("");
        let allow: Vec<&str> = allow_env.split(',').map(str::trim).filter(|k| !k.is_empty()).collect();
        let (g, forced, kept) = gate_settings(s, &allow);
        let list = |v: &[&str]| if v.is_empty() { "none".to_string() } else { v.join(" ") };
        eprintln!("[settings] gate: forced off: {}; allowed and on: {}", list(&forced), list(&kept));
        g
    } else { s };
    let mut set = Vec::new();
    for (k, v) in s.env_pairs() {
        if std::env::var_os(k).is_none() {
            set.push(format!("{k}={v}"));
            std::env::set_var(k, v);
        }
    }
    eprintln!("[settings] {:?}: applied {}", saves_dir().map(|d| d.join(FILE)), set.join(" "));
    for (feature, value) in s.features() {
        sim::features::set(feature, value);
    }
    // the chosen icon style from the first hint on; an old recording was made without it until its menu opened
    if !crate::menumode::old_recording() { crate::menudraw::set_glyph_style(s.glyphs); }
    crate::menudraw::latch_title_new_menus();   // the first title visit (also latched at every level load)
    crate::sdlwin::apply_input(&s);
    crate::lettering::set_shadow(s.t.letter_shadow);
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    /// recordings: one made before version 5 is told apart, and stays so when it is recorded anew
    /// the keys changed on the Keyboard screen survive the file; a damaged line and an older file give the standard keys
    #[test]
    fn the_key_layout_is_kept() {
        for p in [Preset::Modern, Preset::Custom, Preset::Original] {
            let mut s = PortSettings::default(); s.set_preset(p); s.wasd_layout[10] = 0x25;
            assert_eq!(PortSettings::parse(&s.to_text()).wasd_layout, s.wasd_layout, "{p:?}");
        }
        for t in ["cfg_version=2\npreset=modern\n", "cfg_version=2\npreset=modern\nwasd_layout=11,11\n"] { assert_eq!(PortSettings::parse(t).wasd_layout, crate::wasdkeys::WASD); }
    }
    #[test]
    fn an_old_recording_recorded_anew_stays_old() {
        let m = PortSettings::parse("cfg_version=2\nsettings_version=4\npreset=modern\n");
        assert_eq!(file_settings_version(&recorded_text(&m, true, false)), 4);
        assert_eq!(file_settings_version(&recorded_text(&m, false, false)), SETTINGS_VERSION);
        assert_eq!(PortSettings::parse(&recorded_text(&m, true, false)).t, m.t);
        // the mark of the recordings made with Original's Settings pages: in a recording's file only, changes nothing that is read
        assert!(has_pages_mark(&recorded_text(&m, false, false)) && !has_pages_mark(&recorded_text(&m, false, true)) && !has_pages_mark(&recorded_text(&m, true, false)));
        assert!(!has_pages_mark(&m.to_text()) && !has_pages_mark("") && !has_pages_mark("original_settings_pages=0\n"));
        assert_eq!(PortSettings::parse(&recorded_text(&m, false, false)).to_text(), m.to_text());
        // the files the launcher writes after its first question (launcher/src/look.rs): the presets as the Settings menu sets them
        for (name, p) in [("modern", Preset::Modern), ("original", Preset::Original)] {
            let mut want = PortSettings::fresh(); want.set_preset(p);
            let got = PortSettings::parse(&format!("cfg_version=2\nsettings_version={SETTINGS_VERSION}\npreset={name}\n"));
            assert_eq!((got.preset(), got.to_text()), (p, want.to_text()), "{name}");
        }
    }
    #[test]
    fn a_gate_forces_every_game_affecting_key_off() {
        let all_on: String = GAME_AFFECTING.iter().map(|(k, _)| format!("{k}=1\n")).collect();
        let (g, on, kept) = gate_settings(PortSettings::parse(&format!("cfg_version=2\npreset=custom\n{all_on}")), &[]);
        assert!(kept.is_empty());
        let text = g.to_text();
        for (k, _) in GAME_AFFECTING {
            assert!(text.lines().any(|l| l == format!("{k}=0")), "{k}: not forced off by the gate");
        }
        assert_eq!(on.len(), GAME_AFFECTING.len(), "every key was on: {on:?}");
    }

    #[test]
    fn a_gate_keeps_only_the_allowed_keys_on() {
        let s = PortSettings::parse("cfg_version=2\npreset=custom\nwidescreen=1\njump_buffer=1\nrestyled_menus=1\nfog=0\n");
        let (g, forced, kept) = gate_settings(s, &["restyled_menus", "widescreen", "fog"]);
        // custom starts from the Modern values, so more keys are on than the three in the text
        assert!(forced.contains(&"jump_buffer") && !forced.contains(&"widescreen") && !forced.contains(&"restyled_menus"), "{forced:?}");
        assert!(!forced.contains(&"fog"), "a key that is off is not reported: {forced:?}");
        assert!(kept.contains(&"widescreen") && kept.contains(&"restyled_menus") && !kept.contains(&"fog"), "{kept:?}");
        assert!(g.t.restyled_menus && !g.t.jump_buffer);
        assert!(g.to_text().lines().any(|l| l == "widescreen=1"));
    }

    #[test]
    fn migration_of_an_old_recording() {
        // a cfg written before 2026-12-18: no settings_version, none of the three keys
        let (text, added) = migrate_recording_text("cfg_version=2\npreset=original\n");
        assert_eq!(added, ["restyled_menus", "keep_layout", "port_pause_menu", "title_input_v2", "pause_input_v2", "sound_sides", "sound_levels", "music_plays_on", "pause_darkens", "no_strays", "rumble"]);
        let s = PortSettings::parse(&text);
        assert!(!s.t.sound_sides && !s.t.sound_levels && !s.t.music_plays_on && !s.t.pause_darkens, "the sound it was made with");
        assert!(s.t.restyled_menus && s.t.keep_layout && s.t.port_pause_menu, "the pre-2026-12-18 values");
        assert_eq!(file_settings_version("cfg_version=2\npreset=original"), 1);
        let (text, _) = migrate_recording_text("cfg_version=2\npreset=original");   // no final newline
        assert!(text.lines().any(|l| l == "restyled_menus=1") && text.lines().any(|l| l == "preset=original"));
    }

    #[test]
    fn a_new_recording_keeps_its_values() {
        let mut o = PortSettings::default();
        o.set_preset(Preset::Original);
        let text = o.to_text();
        assert_eq!(file_settings_version(&text), SETTINGS_VERSION);
        let (migrated, added) = migrate_recording_text(&text);
        assert!(added.is_empty(), "{added:?}");
        let s = PortSettings::parse(&migrated);
        assert!(!s.t.restyled_menus && !s.t.keep_layout && !s.t.port_pause_menu, "the unfixed Original");
        let mut m = PortSettings::default();
        m.set_preset(Preset::Modern);
        let s = PortSettings::parse(&migrate_recording_text(&m.to_text()).0);
        assert!(s.t.restyled_menus && s.t.keep_layout && s.t.port_pause_menu, "Modern");
    }

    #[test]
    fn a_file_with_the_key_is_not_migrated() {
        let (text, added) = migrate_recording_text("cfg_version=2\npreset=original\nrestyled_menus=0\n");
        assert_eq!(added, ["keep_layout", "port_pause_menu", "title_input_v2", "pause_input_v2", "sound_sides", "sound_levels", "music_plays_on", "pause_darkens", "no_strays", "rumble"]);
        // a settings_version 2 file (written 2026-12-18 before phase A) gets only the phase-A row: the old title input
        let (text2, added2) = migrate_recording_text("cfg_version=2\nsettings_version=2\npreset=modern\n");
        assert_eq!(added2, ["title_input_v2", "pause_input_v2", "sound_sides", "sound_levels", "music_plays_on", "pause_darkens", "no_strays", "rumble"]);
        let s = PortSettings::parse(&text2);
        assert!(s.t.restyled_menus && !s.t.title_input_v2, "Modern of settings_version 2 replays with the old title input");
        assert!(!PortSettings::parse(&text).t.restyled_menus);
    }

    #[test]
    fn the_bisection_keys_are_all_flagged_and_gated() {
        // the keys the A/B bisections found game-affecting (2026-12-17); a key on this list without the flag fails here
        let keys = ["widescreen", "jump_buffer", "wider_activation", "sound_fixes", "ps1_tex_colours", "fog", "draw_distance"];
        let (g, _, _) = gate_settings(PortSettings::parse("cfg_version=2\npreset=modern\n"), &[]);
        let text = g.to_text();
        for k in keys {
            assert!(game_effect(k).is_some(), "{k} is game-affecting but not flagged");
            assert!(text.lines().any(|l| l == format!("{k}=0")), "{k}: a gate run of the Modern preset leaves it on");
        }
    }

    #[test]
    fn game_affecting_keys_are_flagged_and_marked() {
        // finding 2026-12-17: widescreen, jump_buffer and ps1_tex_colours were unmarked; wider_activation was the only one
        for k in ["widescreen", "jump_buffer", "wider_activation", "ps1_tex_colours", "sound_fixes", "fog", "draw_distance", "button_icons", "keep_layout", "restyled_menus", "port_pause_menu"] {
            assert!(game_effect(k).is_some(), "{k} is not flagged");
            assert!(PortSettings::default().to_text().lines().any(|l| l.starts_with(&format!("{k}="))), "{k} is not a key of the file");
        }
        assert_eq!(game_effect("ps1_tex_colours"), Some(GameEffect::AltersGameMemory));
        assert_eq!(game_effect("sound_fixes"), Some(GameEffect::ChangesGameplay));
        assert_eq!((game_effect("fog"), game_effect("draw_distance")), (Some(GameEffect::AltersGameMemory), Some(GameEffect::AltersGameMemory)));
        assert_eq!(game_effect("keep_layout"), Some(GameEffect::AltersGameMemory));
        assert_eq!(game_effect("restyled_menus"), Some(GameEffect::ChangesGameplay));   // phase A change 4
        for k in MENU_GAMEPLAY_SUFFIX { assert_eq!(game_effect(k), Some(GameEffect::ChangesGameplay), "{k}: a suffixed key must be flagged"); }
        // the menu says "(changes gameplay)" exactly for the MENU_GAMEPLAY_SUFFIX keys
        let menu = include_str!("portmenu.rs");
        for (needle, k) in [("Shows more of the scene; actors at the sides stay active", "widescreen"),
                            ("A jump pressed just before landing still counts", "jump_buffer"),
                            ("Enemies and objects start moving from farther away", "wider_activation"),
                            ("The PlayStation's texture colours, without the PC's colour grading", "ps1_tex_colours")] {
            let marked = menu.contains(&format!("{needle} (changes gameplay)\""));
            assert_eq!(marked, MENU_GAMEPLAY_SUFFIX.contains(&k), "{k}: menu marking does not match MENU_GAMEPLAY_SUFFIX");
        }
    }


    #[test]
    fn test_roundtrip() {
        let original = PortSettings::default();
        let text = original.to_text();
        let parsed = PortSettings::parse(&text);
        assert_eq!(original, parsed);
    }

    /// pause-menu audit 2026-12-02: stored values of grey rows never reach the game, and do not make a preset Custom;
    /// "raytraced" is ignored in a release build
    #[test]
    fn grey_rows_export_their_effective_values() {
        let s = PortSettings::parse("cfg_version=2\npreset=original\nfog=1\nhaze=1\nground_depth=1\nshadows=drop\n");
        assert_eq!(s.preset(), Preset::Original, "only grey rows differ");
        let env = s.env_pairs();
        let get = |k: &str| env.iter().find(|(x, _)| *x == k).map(|(_, v)| v.clone());
        assert_eq!(get("FOG").as_deref(), Some("0"), "FOG=1 would remove the original's vertex fog");
        assert_eq!(get("SHADOWACT").as_deref(), Some("0"));
        assert_eq!(get("HAZE").as_deref(), Some("0"));
        let f = s.features();
        let feat = |x: sim::features::Feature| f.iter().find(|(k, _)| *k == x).map(|(_, v)| *v);
        assert_eq!(feat(sim::features::Feature::GroundDepth), Some(false));
        assert_eq!(feat(sim::features::Feature::ShadowOverBugs), Some(false));
        // Modern with perspective / translucent layers stored off: still Modern, both exported on
        let m = PortSettings::parse("cfg_version=2\npreset=modern\nperspective=0\ntrans_layers=0\n");
        assert_eq!(m.preset(), Preset::Modern);
        assert_eq!(m.env_pairs().iter().find(|(k, _)| *k == "PERSP").map(|(_, v)| v.as_str()), Some("1"));
        assert_eq!(m.features().iter().find(|(k, _)| *k == sim::features::Feature::TransLayers).map(|(_, v)| *v), Some(true));
        // the shadows value of the rt experiment is not taken in a normal build
        if !cfg!(feature = "rt") {
            assert_eq!(PortSettings::parse("cfg_version=2\npreset=modern\nshadows=raytraced\n").t.shadows, Shadows::Drop);
        }
    }

    /// a fresh install starts Original (2026-12-02); settings files that exist read exactly as before
    #[test]
    fn fresh_install_is_original_existing_files_unchanged() {
        let dir = std::env::temp_dir().join(format!("renowhere-fresh-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(PortSettings::load(&dir).preset(), Preset::Original);
        assert_eq!(PortSettings::fresh().t, Toggles::original());
        // a saved Modern file, a version-1 file without a preset key, a Custom file: as before
        assert_eq!(PortSettings::parse("cfg_version=2\npreset=modern\n").preset(), Preset::Modern);
        assert_eq!(PortSettings::parse("msaa=4\n").preset(), Preset::Modern);
        let c = PortSettings::parse("cfg_version=2\npreset=custom\nmsaa=2\n");
        assert_eq!((c.preset(), c.t.msaa, c.t.draw_distance), (Preset::Custom, 2, true));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(FILE), "cfg_version=2\npreset=modern\n").unwrap();
        assert_eq!(PortSettings::load(&dir).preset(), Preset::Modern);
        let _ = std::fs::remove_dir_all(&dir);
        // the preset tables themselves are unchanged
        assert_eq!((Toggles::modern().msaa, Toggles::modern().draw_distance, Toggles::modern().bblit_renderer), (4, true, true));
        assert_eq!((Toggles::original().msaa, Toggles::original().draw_distance, Toggles::original().bblit_renderer), (1, false, false));
    }

    #[test]
    fn ps1_hud_per_preset_and_base() {
        let _one = crate::menumode::ONE_TEST.lock().unwrap_or_else(|e| e.into_inner());
        let was = crate::menumode::OLD_RECORDING.swap(false, std::sync::atomic::Ordering::Relaxed);
        let hud = |s: &PortSettings| s.features().iter().find(|(f, _)| *f == sim::features::Feature::Ps1Hud).map(|x| x.1);
        let mut s = PortSettings::default();
        assert_eq!(hud(&s), Some(true));                  // Modern
        s.set_preset(Preset::Original);
        assert_eq!(hud(&s), Some(false));                 // Original, PC base: the PC's HUD
        s.base = Base::Ps1;
        assert_eq!(hud(&s), Some(PS1_EXTRAS));            // Original, PS1 base: the PS1's HUD
        crate::menumode::OLD_RECORDING.store(true, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(hud(&PortSettings::default()), Some(false), "an old recording: the counters it was made with");
        crate::menumode::OLD_RECORDING.store(was, std::sync::atomic::Ordering::Relaxed);
        // a file of 0.3.1: Modern gets it, Custom (which carried a 1 without effect) does not, Original neither
        let old = |p: Preset, custom: bool| { let mut s = PortSettings::default(); s.set_preset(p); if custom { s.t.fog = !s.t.fog; }
            let t = s.to_text().replace(&format!("settings_version={SETTINGS_VERSION}\n"), "settings_version=4\n"); assert!(p == Preset::Original || t.contains("ps1_hud=1"));
            migrate_player_text(&t).expect("migrated").t.ps1_hud };
        assert_eq!((old(Preset::Modern, false), old(Preset::Modern, true), old(Preset::Original, false)), (true, false, false));
    }

    #[test]
    fn ps1_order_per_preset_and_base() {
        let on = |s: &PortSettings, f| s.features().iter().find(|x| x.0 == f).map(|x| x.1);
        let ord = |s: &PortSettings| on(s, sim::features::Feature::Ps1Order);
        let room = |s: &PortSettings| on(s, sim::features::Feature::RoomDepth);
        let mut s = PortSettings::default();
        assert_eq!((ord(&s), room(&s)), (Some(true), Some(true)));   // Modern
        s.t.ps1_order = false;
        assert_eq!(room(&s), Some(false), "the row switches both");
        s.t.ps1_order = true;
        s.base = Base::Ps1;
        assert_eq!((ord(&s), room(&s)), (Some(true), Some(!PS1_EXTRAS)), "the PS1 base keeps the PS1's own order");
        s.base = Base::Pc;
        s.set_preset(Preset::Original);
        assert_eq!((ord(&s), room(&s)), (Some(false), Some(false)));   // Original, PC base: the PC's depth-tested drawing
        s.base = Base::Ps1;
        assert_eq!(ord(&s), Some(PS1_EXTRAS));            // Original, PS1 base: the PS1's order (the look needs the extras)
        let back = PortSettings::parse(&s.to_text());
        assert_eq!(back.t.ps1_order, s.t.ps1_order);
    }

    #[cfg(feature = "ps1-extras")]
    #[test]
    fn ps1_sounds_per_preset_and_base() {
        let snd = |s: &PortSettings| s.features().iter().find(|(f, _)| *f == sim::features::Feature::Ps1Sounds).map(|x| x.1);
        let mut s = PortSettings::default();
        assert_eq!(snd(&s), Some(true));                  // Modern
        s.set_preset(Preset::Original);
        assert_eq!(snd(&s), Some(false));                 // Original, PC base: the PC's sounds
        s.base = Base::Ps1;
        assert_eq!(snd(&s), Some(true));                  // Original, PS1 base: the PS1's sounds
    }

    #[test]
    fn english_speech_off_in_the_presets() {
        let es = |s: &PortSettings| s.features().iter().find(|(f, _)| *f == sim::features::Feature::EnglishSpeech).map(|x| x.1);
        let mut s = PortSettings::default();
        assert_eq!((s.preset(), es(&s)), (Preset::Modern, Some(false)));
        s.set_preset(Preset::Original);
        assert_eq!((s.preset(), es(&s)), (Preset::Original, Some(false)));
        s.t.english_speech = true;
        assert_eq!((s.preset(), es(&s)), (Preset::Custom, Some(true)));
        assert!(PortSettings::parse(&s.to_text()).t.english_speech, "saved and read back");
        s.set_preset(Preset::Modern);
        assert_eq!(es(&s), Some(false));
    }

    #[cfg(feature = "ps1-extras")]
    #[test]
    fn ps1_speech_per_preset_and_base() {
        let sp = |s: &PortSettings| s.features().iter().find(|(f, _)| *f == sim::features::Feature::Ps1Speech).map(|x| x.1);
        let mut s = PortSettings::default();
        assert_eq!(sp(&s), Some(true));                   // Modern
        s.set_preset(Preset::Original);
        assert_eq!(sp(&s), Some(false));                  // Original, PC base: the PC's speech
        s.base = Base::Ps1;
        assert_eq!(sp(&s), Some(true));                   // Original, PS1 base: the PS1's speech
    }

    #[cfg(feature = "ps1-extras")]
    #[test]
    fn language_screen_per_preset_and_base() {
        let mut s = PortSettings::default();
        assert!(s.language_screen_due(false) && !s.language_screen_due(true));   // Modern: the first start only
        s.set_preset(Preset::Original);
        assert!(!s.language_screen_due(false) && !s.language_screen_due(true));  // Original, PC base: never
        s.base = Base::Ps1;
        assert!(s.language_screen_due(false) && s.language_screen_due(true));    // PS1 base: every start
        let mut c = PortSettings::default();
        c.t.language_screen = LangScreen::Every;
        assert_eq!(PortSettings::parse(&c.to_text()).t.language_screen, LangScreen::Every);
    }

    /// the Europe edition's screen: every start unless changed, whatever the preset; the choice is kept and changes no preset
    #[test]
    fn start_language_in_every_preset() {
        for p in [Preset::Original, Preset::Modern] {
            let mut s = PortSettings::default();
            s.set_preset(p);
            assert!(s.start_language_due(false) && s.start_language_due(true), "{p:?}");
            s.start_language = LangScreen::First;
            assert!(s.start_language_due(false) && !s.start_language_due(true));
            s.start_language = LangScreen::Never;
            assert!(!s.start_language_due(false));
            let back = PortSettings::parse(&s.to_text());
            assert_eq!((back.start_language, back.preset()), (LangScreen::Never, p));
        }
        assert!(PortSettings::fresh().start_language_due(false), "a new install opens with it");
    }

    /// a player's file from before the setting, whatever its preset: the screen appears (with the saved language preselected)
    #[test]
    fn start_language_after_an_update() {
        for p in ["modern", "custom", "original"] {
            let s = migrate_player_text(&format!("cfg_version=2\npreset={p}\nwidescreen=1\n")).expect("an older file");
            assert!(s.start_language_due(true), "{p}");
        }
    }

    #[test]
    fn test_default_is_modern() {
        let settings = PortSettings::default();
        assert_eq!(settings.preset(), Preset::Modern);
    }

    #[test]
    fn test_set_preset_original() {
        let mut settings = PortSettings::default();
        settings.set_preset(Preset::Original);
        assert_eq!(settings.preset(), Preset::Original);
    }

    #[test]
    fn test_custom_preset() {
        let mut settings = PortSettings::default();
        settings.t.widescreen = false;
        assert_eq!(settings.preset(), Preset::Custom);
    }

    #[test]
    fn test_version_1_file() {
        let text = "preset=ps1\nwidescreen=0\n";
        let parsed = PortSettings::parse(text);
        assert_eq!(parsed.base, Base::Ps1);
        assert_eq!(parsed.t.widescreen, false);
        assert_eq!(parsed.t, Toggles { widescreen: false, ..Toggles::modern() }); // all others as Modern
    }

    #[test]
    fn test_version_2_file() {
        let text = "cfg_version=2\nfog=0\npreset=original\n";
        let parsed = PortSettings::parse(text);
        assert_eq!(parsed.preset(), Preset::Original);
        assert_eq!(parsed.t.fog, false);
        assert_eq!(parsed.t, Toggles::original());
    }

    #[test]
    fn test_env_pairs_original() {
        let settings = PortSettings { t: Toggles::original(), ..PortSettings::default() };
        let pairs = settings.env_pairs();
        assert_eq!(pairs.iter().find(|(k, _)| *k == "BBGPU").map(|(_, v)| v.as_str()), Some("0"));
        assert_eq!(pairs.iter().find(|(k, _)| *k == "ACTDIST").map(|(_, v)| v.as_str()), Some("100"));
        assert_eq!(pairs.iter().find(|(k, _)| *k == "QUADSPLIT").map(|(_, v)| v.as_str()), Some("1"));
        assert_eq!(pairs.iter().find(|(k, _)| *k == "SHADOWACT").map(|(_, v)| v.as_str()), Some("0"));
    }

    /// player report P3 (2026-12-05): a Custom file with the BBLIT renderer off and Smooth motion on (Modern's value) started
    /// the threaded render path without BBLIT's snapshots and showed only the startup logo; Smooth follows the renderer
    /// finding 12 (2026-12-05): the background pause is on in both presets (the original's behaviour), can be switched off
    /// (Custom), round-trips through the file, and reaches the feature table
    /// 2026-12-18: Original is the unfixed base game, every fix is a toggle, so the two can be compared;
    /// the Original preset turns none of the port's changes on: no restyled menus, no port letters in the menus,
    /// no kept button layout (Coordinator 2026-12-18); the background pause stays (it is the original's own behaviour)
    #[test]
    fn original_is_the_unfixed_base_game() {
        let mut s = PortSettings::default();
        s.set_preset(Preset::Original);
        assert!(!s.t.restyled_menus && !s.t.font_menus && !s.t.keep_layout && s.t.pause_bg);
        let f: std::collections::HashMap<_, _> = s.features().into_iter().collect();
        for k in [sim::features::Feature::RestyledMenus, sim::features::Feature::FontMenus, sim::features::Feature::KeepLayout] {
            assert_eq!(f.get(&k), Some(&false), "{k:?} on in Original");
        }
        let m = Toggles::modern();
        assert!(m.restyled_menus && m.font_menus && m.keep_layout, "Modern keeps them on");
        // each is its own key: the file round-trips it, and switching one makes the preset Custom
        let c = PortSettings::parse("cfg_version=2\npreset=modern\nrestyled_menus=0\nkeep_layout=0\n");
        assert!(!c.t.restyled_menus && !c.t.keep_layout);
        assert_eq!(c.preset(), Preset::Custom);
        let back = PortSettings::parse(&c.to_text());
        assert!(!back.t.restyled_menus && !back.t.keep_layout, "round trip");
    }
    #[test]
    fn pause_in_background_on_in_both_presets() {
        assert!(Toggles::original().pause_bg && Toggles::modern().pause_bg);
        let off = PortSettings::parse("cfg_version=2\npreset=modern\npause_in_background=0\n");
        assert!(!off.t.pause_bg);
        assert_eq!(off.preset(), Preset::Custom);
        assert!(!PortSettings::parse(&off.to_text()).t.pause_bg, "round trip");
        assert_eq!(off.features().iter().find(|(f, _)| *f == sim::features::Feature::PauseInBackground).map(|x| x.1), Some(false));
        assert!(PortSettings::parse("cfg_version=2\npreset=original\n").t.pause_bg, "a file without the key: the preset's value");
    }

    /// test aid (toggle-flip smoke loop, tools/toggle_smoke.py): the full settings text of each preset, printed between
    /// "== <preset>" lines. `cargo test -p render --lib -- --ignored dump_preset_cfgs --nocapture`
    #[test]
    #[ignore]
    fn dump_preset_cfgs() {
        for p in ["original", "modern"] { println!("== {p}\n{}", PortSettings::parse(&format!("cfg_version=2\npreset={p}\n")).to_text()); }
    }

    #[test]
    fn smooth_needs_the_bblit_renderer() {
        let s = PortSettings::parse("cfg_version=2\npreset=modern\nbblit_renderer=0\n");
        assert!(s.t.smooth, "the stored value is kept");
        let env = s.env_pairs();
        let get = |k: &str| env.iter().find(|(kk, _)| *kk == k).map(|(_, v)| v.clone());
        assert_eq!((get("BBGPU").as_deref(), get("HFR2").as_deref()), (Some("0"), Some("0")));
        assert_eq!(s.preset(), Preset::Custom);
        let m = PortSettings::parse("cfg_version=2\npreset=modern\n").env_pairs();
        assert_eq!(m.iter().find(|(k, _)| *k == "HFR2").map(|(_, v)| v.as_str()), Some("1"));
    }

    #[test]
    fn test_features_original() {
        let settings = PortSettings { t: Toggles::original(), ..PortSettings::default() };
        let features = settings.features();
        let feature_map: std::collections::HashMap<sim::features::Feature, bool> = features.into_iter().collect();
        assert_eq!(feature_map.get(&sim::features::Feature::Port), Some(&true));
        assert_eq!(feature_map.get(&sim::features::Feature::Decals), Some(&false));
        assert_eq!(feature_map.get(&sim::features::Feature::TransLayers), Some(&false));
        assert_eq!(feature_map.get(&sim::features::Feature::TitleLogoDepth), Some(&false));
        assert_eq!(feature_map.get(&sim::features::Feature::Ps1Light), Some(&false));
        assert_eq!(feature_map.get(&sim::features::Feature::Ps1Blend), Some(&false));
        assert_eq!(feature_map.get(&sim::features::Feature::ButtonIcons), Some(&false));
        // Original = the unfixed base game (2026-12-18): the game's menus and letters, the game's layout handling
        assert_eq!(feature_map.get(&sim::features::Feature::RestyledMenus), Some(&false));
        assert_eq!(feature_map.get(&sim::features::Feature::KeepLayout), Some(&false));
        assert_eq!(feature_map.get(&sim::features::Feature::FontMenus), Some(&false));
        assert_eq!(feature_map.get(&sim::features::Feature::ReplacedTextures), Some(&false));
        assert_eq!(feature_map.get(&sim::features::Feature::TexturePack), Some(&false));
        assert_eq!(feature_map.get(&sim::features::Feature::PartPool), Some(&false));
        assert_eq!(feature_map.get(&sim::features::Feature::DrawDistance), Some(&false));
        assert_eq!(feature_map.get(&sim::features::Feature::SoundFixes), Some(&false));
        assert_eq!(feature_map.get(&sim::features::Feature::LoadingHold), Some(&false));
        assert_eq!(feature_map.get(&sim::features::Feature::ShadowOverBugs), Some(&false));
    }

    /// the font toggles (2026-12-01): Original off, Modern on, either one changed = Custom; written, read back and
    /// passed on as their own features, independent of "New menus"
    #[test]
    fn font_toggles() {
        use sim::features::Feature;
        let get = |s: &PortSettings, f: Feature| s.features().iter().find(|(x, _)| *x == f).map(|x| x.1);
        let mut s = PortSettings::default();
        assert!(s.t.font_menus && s.t.font_texts);                                    // Modern
        assert_eq!((get(&s, Feature::FontMenus), get(&s, Feature::FontTexts)), (Some(true), Some(true)));
        s.set_preset(Preset::Original);
        // Original: the game's letters everywhere (2026-12-18)
        assert!(!s.t.font_menus && !s.t.font_texts);
        assert_eq!((get(&s, Feature::FontMenus), get(&s, Feature::FontTexts)), (Some(false), Some(false)));
        s.t.font_texts = true;
        assert_eq!(s.preset(), Preset::Custom);
        assert_eq!((get(&s, Feature::RestyledMenus), get(&s, Feature::FontMenus), get(&s, Feature::FontTexts)), (Some(false), Some(false), Some(true)));
        let back = PortSettings::parse(&s.to_text());
        assert_eq!(back, s);
        assert!(back.t.font_texts && !back.t.font_menus);
        let m = PortSettings::parse("cfg_version=2\npreset=modern\nfont_menus=0\n");
        assert!(!m.t.font_menus && m.t.font_texts);
        assert_eq!(m.preset(), Preset::Custom);
    }

    /// a build without ps1-extras never turns them on, whatever the preset, the base or the file says
    #[cfg(not(feature = "ps1-extras"))]
    #[test]
    fn ps1_extras_off_without_the_feature() {
        let _one = crate::menumode::ONE_TEST.lock().unwrap_or_else(|e| e.into_inner());
        use sim::features::Feature;
        for base in [Base::Pc, Base::Ps1] {
            let mut s = PortSettings::default();
            s.base = base;
            s.t.ps1_hud = true; s.t.ps1_sounds = true; s.t.ps1_speech = true; s.t.language_screen = LangScreen::Every;
            assert!(!s.language_screen_due(false));
            for (f, v) in s.features() {
                if matches!(f, Feature::Ps1Sounds | Feature::Ps1Speech) { assert!(!v, "{f:?} on"); }
                if f == Feature::Ps1Hud { assert!(v, "the corrected HUD is no extra"); }
            }
        }
        assert!((0..crate::portmenu::SECTIONS.len()).all(|t| !crate::portmenu::section(t).iter().any(|i| matches!(i,
            crate::portmenu::Item::LangScreen | crate::portmenu::Item::Toggle(crate::portmenu::Tk::Ps1Sounds | crate::portmenu::Tk::Ps1Speech)))));
    }

}

#[cfg(test)]
mod migration_tests {
    use super::*;
    /// a settings file as the 0.3.0 player wrote it (Custom on the PC base, draw distance on, no wider_activation key)
    const CFG_030: &str = include_str!("../tests-data/renowhere-0.3.0.cfg");

    #[test]
    fn a_030_file_keeps_its_gameplay_and_label() {
        let s = PortSettings::parse(CFG_030);
        assert!(s.t.draw_distance && s.t.wider_activation, "draw distance on in 0.3.0 = wider activation on");
        assert_eq!(s.preset(), Preset::Custom);
        // 0.3.0 Modern / Original files: the full key list without the new key
        for (t, p) in [(Toggles::modern(), Preset::Modern), (Toggles::original(), Preset::Original)] {
            let text = PortSettings { t, ..PortSettings::default() }.to_text().replace("custom", p.name());
            let old: String = text.lines().filter(|l| !l.starts_with("wider_activation=")).map(|l| format!("{l}\n")).collect();
            let back = PortSettings::parse(&old);
            assert_eq!((back.preset(), back.t.wider_activation), (p, p == Preset::Modern), "{}", p.name());
        }
        // an explicit key wins, and a file without draw_distance keeps its preset's value
        assert!(!PortSettings::parse("cfg_version=2\npreset=modern\ndraw_distance=1\nwider_activation=0\n").t.wider_activation);
        assert!(PortSettings::parse("cfg_version=2\npreset=modern\n").t.wider_activation);
        assert!(!PortSettings::parse("cfg_version=2\npreset=original\n").t.wider_activation);
    }
}

/// A7 (0.4.0 slice): 0.3.x settings files as a player has them, migrated on the first start. Fixtures: tests_data/cfg/
/// v031_original.cfg / v031_modern.cfg (written by hotfix-0.3.1's own settings.rs, PortSettings::fresh + set_preset +
/// to_text) and v03x_custom_player.cfg (a real 0.3.x player file, preset=custom). Hand-written (perf04 2026-12-19).
#[cfg(test)]
mod a7_tests {
    use super::*;
    const ORIG: &str = include_str!("../tests_data/cfg/v031_original.cfg");
    const MODERN: &str = include_str!("../tests_data/cfg/v031_modern.cfg");
    const CUSTOM: &str = include_str!("../tests_data/cfg/v03x_custom_player.cfg");

    #[test]
    fn named_presets_take_the_current_tables() {
        assert_eq!(file_settings_version(ORIG), 1);
        let o = migrate_player_text(ORIG).expect("a 0.3.1 file is migrated");
        assert_eq!((o.preset(), &o.t), (Preset::Original, &Toggles::original()));
        // without the migration the same file reads as Custom (the finding this fixes)
        assert_eq!(PortSettings::parse(ORIG).preset(), Preset::Custom);
        let m = migrate_player_text(MODERN).unwrap();
        assert_eq!((m.preset(), &m.t), (Preset::Modern, &Toggles::modern()));
    }

    #[test]
    fn custom_keeps_every_stored_value() {
        let stored = PortSettings::parse(CUSTOM);
        let c = migrate_player_text(CUSTOM).unwrap();
        assert_eq!(c.preset(), Preset::Custom);
        // the file's own toggles and neutral values unchanged
        assert_eq!((c.t.bblit_renderer, c.t.msaa, c.t.font_menus, c.t.ps1_speech), (true, 2, false, true));
        assert_eq!((c.resolution, c.fullscreen), (Some((3440, 1440)), true));
        // the neutral values as the file stores them (button_layout is 1-based in the file, 0-based here)
        assert_eq!((c.mouse_sens, c.button_layout, c.fps, c.vsync, c.show_advanced, c.glyphs), (stored.mouse_sens, stored.button_layout, stored.fps, stored.vsync, stored.show_advanced, stored.glyphs));
        assert_eq!((c.mouse_sens, c.button_layout), (100, 0));
        // the keys added since: the behaviour the file was written with (MIGRATION's values)
        assert_eq!((c.t.restyled_menus, c.t.keep_layout, c.t.port_pause_menu), (true, true, true));
    }

    /// a Custom file of 0.4.x: its counters stay as they are, and it sounds as before
    #[test]
    fn a_file_of_version_5_keeps_what_it_had() {
        let mut old = PortSettings::fresh(); old.set_preset(Preset::Modern); old.t.fog = false;
        let of = |hud: bool| { let mut o = old.clone(); o.t.ps1_hud = hud; o.to_text().replace(&format!("settings_version={SETTINGS_VERSION}\n"), "settings_version=5\n")
            .lines().filter(|l| !["sound_sides", "sound_levels", "music_plays_on", "pause_darkens", "no_strays"].iter().any(|k| l.starts_with(k))).map(|l| format!("{l}\n")).collect::<String>() };
        for hud in [true, false] {
            let new = migrate_player_text(&of(hud)).expect("an older file");
            assert_eq!((new.preset(), new.t.ps1_hud, new.t.fog), (Preset::Custom, hud, false));
            assert!(!new.t.sound_sides && !new.t.sound_levels && !new.t.music_plays_on && !new.t.pause_darkens && !new.t.no_strays);
        }
        assert!(migrate_player_text("cfg_version=2\nsettings_version=5\npreset=modern\n").unwrap().t.sound_sides, "Modern gets what is new");
    }

    #[test]
    fn current_files_are_left_alone() {
        let now = PortSettings::fresh().to_text();
        assert_eq!(file_settings_version(&now), SETTINGS_VERSION);
        assert!(migrate_player_text(&now).is_none());
    }

    #[test]
    fn file_migrated_once_with_a_backup() {
        let dir = std::env::temp_dir().join(format!("renowhere-a7-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // no file: nothing to migrate, nothing written
        assert!(migrate_player_cfg(&dir).is_none());
        assert!(std::fs::read_dir(&dir).unwrap().next().is_none());
        std::fs::write(dir.join(FILE), ORIG).unwrap();
        let line = migrate_player_cfg(&dir).expect("migrated");
        assert!(line.contains("version 1 ->"), "{line}");
        let bak = dir.join(format!("{FILE}.bak-v1"));
        assert_eq!(std::fs::read_to_string(&bak).unwrap(), ORIG, "the backup is the old file byte for byte");
        let new = std::fs::read_to_string(dir.join(FILE)).unwrap();
        assert_eq!(file_settings_version(&new), SETTINGS_VERSION);
        assert_eq!(PortSettings::parse(&new).preset(), Preset::Original);
        // the second start: nothing to do, the file and the backup byte for byte as after the first (idempotent)
        assert!(migrate_player_cfg(&dir).is_none());
        assert_eq!(std::fs::read_to_string(dir.join(FILE)).unwrap(), new);
        assert_eq!(std::fs::read_to_string(&bak).unwrap(), ORIG);
        // an older backup is never overwritten
        std::fs::write(dir.join(FILE), MODERN).unwrap();
        migrate_player_cfg(&dir).unwrap();
        assert_eq!(std::fs::read_to_string(&bak).unwrap(), ORIG);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// a damaged or partial file never crashes: damaged (not text) = backed up, fresh settings; partial text = what it
    /// holds is kept (backed up, migrated); both start the second time without a change
    #[test]
    fn damaged_and_partial_files() {
        let dir = std::env::temp_dir().join(format!("renowhere-a7d-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let junk: Vec<u8> = (0..300u32).map(|i| (i * 151 % 256) as u8).collect();
        assert!(String::from_utf8(junk.clone()).is_err());
        std::fs::write(dir.join(FILE), &junk).unwrap();
        let line = migrate_player_cfg(&dir).unwrap();
        assert!(line.contains("damaged"), "{line}");
        assert_eq!(std::fs::read(dir.join(format!("{FILE}.bak-damaged"))).unwrap(), junk);
        assert_eq!(PortSettings::load(&dir).t, Toggles::original());
        assert!(migrate_player_cfg(&dir).is_none());
        // a file cut off in the middle (0.3.1's Original, first 300 bytes)
        let cut = &ORIG[..300];
        std::fs::write(dir.join(FILE), cut).unwrap();
        let line = migrate_player_cfg(&dir).unwrap();
        assert!(line.contains("migrated"), "{line}");
        assert_eq!(std::fs::read_to_string(dir.join(format!("{FILE}.bak-v1"))).unwrap(), cut);
        let after = std::fs::read_to_string(dir.join(FILE)).unwrap();
        assert_eq!(PortSettings::parse(&after).preset(), Preset::Original, "the name it holds decides");
        assert!(migrate_player_cfg(&dir).is_none());
        assert_eq!(std::fs::read_to_string(dir.join(FILE)).unwrap(), after);
        // junk lines and an empty file: parsed tolerantly, no panic
        for t in ["", "=\n==\nmsaa=lots\npreset=\u{1F600}\n", "cfg_version=999\npreset=modern\n"] {
            std::fs::write(dir.join(FILE), t).unwrap();
            let _ = migrate_player_cfg(&dir);
            let _ = PortSettings::load(&dir);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
