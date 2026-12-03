//! Port settings (PLAN 7d, 2026-11-25): renowhere.cfg (key=value text; port.cfg before 2026-11-27, still read when renowhere.cfg is missing) in the save folder next to config.pc; read at boot, each setting fills its environment variable unless that variable is already set (env vars stay test overrides).

use std::path::{Path, PathBuf};
use std::fs;
use std::io::Write;

/// user 2026-12-01: the PS1 extras (language screen, PS1 HUD, PS1 sounds, PS1 speech) "need more review and should not
/// be released yet without extensive testing": only a build with the cargo feature ps1-extras offers or uses them; in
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

/// the PS1's language screen at start (user 2026-11-30: "implement the languages like the psx does, with a start screen
/// selection"): Never (the PC: system language / saved config), at the first start (no saved choice yet), or every start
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
    pub decals: bool,
    pub trans_layers: bool,
    pub sky_dome: bool,
    pub quad_fix: bool,
    pub whole_quads: bool,
    pub title_logo_depth: bool,
    pub part_pool: bool,
    pub sound_fixes: bool,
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
    pub button_icons: bool,
    pub replaced_textures: bool,
    pub loading_hold: bool,
    pub texture_pack: bool,
    /// supersampling 2x and SMAA (user 2026-11-30: "put them in as toggles for now to check"): off in both presets for now
    pub ssaa: bool,
    pub smaa: bool,
    /// alpha to coverage with MSAA (BBLIT path: replaces the alpha split; anti-aliasing choice "MSAA 4x + alpha coverage")
    pub a2c: bool,
    /// FSR 1 upscaling (anti-aliasing choice "FSR 1 ..."): 0 = off, else the render scale in percent (experiment)
    pub fsr: u32,
    /// depth as the original (linear in view distance across the screen): characters stand on the ground instead of
    /// sinking into it (BBLIT path; user 2026-11-30: "if it's parity it needs to go to fixes", "or just fix it")
    pub ground_depth: bool,
    /// the PS1 HUD (user 2026-11-30: "compare to psx one and take that as a template.. the bblit hud is stretched and
    /// dull"): the PS1's HUD tilt, its 2x texture brightness on the 3D HUD and edge counters unsqueezed in wide screens
    pub ps1_hud: bool,
    /// the PS1's sound effects (user 2026-11-30: "some audio files are worse on the pc versions"): the level packs with
    /// the PS1 sound tables and samples, converted by the launcher from the player's own PS1 disc (PC sfx measured
    /// 15-25 dB SNR against the PS1 originals, peaks clipped); without imported packs nothing changes
    pub ps1_sounds: bool,
    /// the PS1's speech (decision 2026-11-30): the original XA clips from the player's PS1 disc at their own rate, for
    /// the languages and clips checked to be the same lines; any other clip stays the PC's
    pub ps1_speech: bool,
    /// the speech in English whatever the game language (user 2026-12-01: "give a menu option to keep the speech english
    /// for people that like that"): the XA speech, its clip lengths and offsets and the in-level voice banks of language 0;
    /// text and loading screens keep the game language. Off in Original and Modern (on = Custom)
    pub english_speech: bool,
    pub ps1_res: bool,
    /// WASD keys (player feedback 2026-12-02, "a quick wasd and mouse camera"): the keyboard as a modern layout, put onto the
    /// game's own key table (sdlwin::wasd_keys); off = the game's keys as set in its Controls screen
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
            decals: false,
            trans_layers: false,
            sky_dome: false,
            quad_fix: false,
            whole_quads: false,
            title_logo_depth: false,
            part_pool: false,
            sound_fixes: false,
            analog_walk: false,
            jump_buffer: false,
            right_stick: RightStick::Off,
            cam_swap: false,
            shadows: Shadows::Original,
            language_screen: LangScreen::Never,
            font_menus: true,   // with them their letters from our atlas (umlauts included)
            font_texts: false,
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
            ps1_sounds: false,
            ps1_speech: false,
            english_speech: false,
            ps1_res: false,
            wasd_keys: false,
            mouse_camera: false,
        }
    }

    /// the values that take effect with the chosen renderer (pause-menu audit 2026-12-02): without the BBLIT renderer the
    /// drop shadows, "Feet on the ground", haze and its per-pixel fog do not exist (FOG=1 there would only remove the
    /// game's own vertex fog), so they take the original's values; with it, perspective-correct texturing and the
    /// translucent layers are always on (Modern's values). The menu shows those rows grey (portmenu::PortMenu::inert),
    /// the export and the preset detection use these values, so a stored value can never act where the row is grey
    pub fn effective(&self) -> Toggles {
        let mut t = self.clone();
        if !t.bblit_renderer {
            let o = Toggles::original();
            (t.shadows, t.ground_depth, t.haze, t.fog) = (o.shadows, o.ground_depth, o.haze, o.fog);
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
            decals: true,
            trans_layers: true,
            sky_dome: true,
            quad_fix: true,
            whole_quads: true,
            title_logo_depth: true,
            part_pool: true,
            sound_fixes: true,
            analog_walk: true,
            jump_buffer: true,
            right_stick: RightStick::Analog,
            cam_swap: true,
            shadows: Shadows::Drop,
            language_screen: LangScreen::First,
            font_menus: true,
            font_texts: true,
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
    /// the pause menu shows its three technical tabs (user 2026-12-02: "hide advanced from normal view with a toggle"); a
    /// view choice only, no preset reads it
    pub show_advanced: bool,
    /// the mouse camera's speed in percent (25..=400) and its direction
    pub mouse_sens: u32,
    pub mouse_invert: bool,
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
            show_advanced: false,
            mouse_sens: 100,
            mouse_invert: false,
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

/// the settings file (user 2026-11-27: "rename that config to renowhere.cfg in release")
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
            "show_advanced" => { if let Some(x) = b { self.show_advanced = x; } }
            "mouse_sens" => { if let Ok(n) = v.parse::<u32>() { if (25..=400).contains(&n) { self.mouse_sens = n; } } }
            "mouse_invert" => { if let Some(x) = b { self.mouse_invert = x; } }
            "fsr" => { if let Ok(n) = v.parse::<u32>() { if n == 0 || (25..=100).contains(&n) { t.fsr = n; } } }
            "msaa" => { if let Ok(n) = v.parse::<u32>() { if (1..=16).contains(&n) { t.msaa = n; } } }
            "fade_in" => { if let Ok(f) = v.parse::<f32>() { if f.is_finite() && (f == -1.0 || (0.0..=10.0).contains(&f)) { t.fade_in = f; } } }
            "right_stick" => { if let Some(x) = RightStick::from_name(v) { t.right_stick = x; } }
            "shadows" => { if let Some(x) = Shadows::from_name(v) { t.shadows = x; } }
            "language_screen" => { if let Some(x) = LangScreen::from_name(v) { t.language_screen = x; } }
            _ => {
                let Some(x) = b else { return };
                let f: &mut bool = match k {
                    "bblit_renderer" => &mut t.bblit_renderer, "widescreen" => &mut t.widescreen,
                    "hud_edges" => &mut t.hud_edges, "smooth" => &mut t.smooth, "high_res" => &mut t.high_res,
                    "perspective" => &mut t.perspective, "ps1_light" => &mut t.ps1_light, "ps1_blend" => &mut t.ps1_blend, "ps1_tex_colours" => &mut t.ps1_tex_colours,
                    "fog" => &mut t.fog, "haze" => &mut t.haze, "draw_distance" => &mut t.draw_distance,
                    "decals" => &mut t.decals, "trans_layers" => &mut t.trans_layers, "sky_dome" => &mut t.sky_dome,
                    "quad_fix" => &mut t.quad_fix, "whole_quads" => &mut t.whole_quads,
                    "title_logo_depth" => &mut t.title_logo_depth, "part_pool" => &mut t.part_pool,
                    "sound_fixes" => &mut t.sound_fixes, "analog_walk" => &mut t.analog_walk,
                    "jump_buffer" => &mut t.jump_buffer, "cam_swap" => &mut t.cam_swap,
                    "button_icons" => &mut t.button_icons,
                    "font_menus" => &mut t.font_menus, "font_texts" => &mut t.font_texts,
                    "replaced_textures" => &mut t.replaced_textures, "loading_hold" => &mut t.loading_hold,
                    "texture_pack" => &mut t.texture_pack, "ps1_res" => &mut t.ps1_res, "ssaa" => &mut t.ssaa, "smaa" => &mut t.smaa, "a2c" => &mut t.a2c, "ground_depth" => &mut t.ground_depth, "ps1_hud" => &mut t.ps1_hud, "ps1_sounds" => &mut t.ps1_sounds, "ps1_speech" => &mut t.ps1_speech, "english_speech" => &mut t.english_speech, "wasd_keys" => &mut t.wasd_keys, "mouse_camera" => &mut t.mouse_camera,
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
decals={}
trans_layers={}
sky_dome={}
quad_fix={}
whole_quads={}
title_logo_depth={}
part_pool={}
sound_fixes={}
analog_walk={}
jump_buffer={}
right_stick={}
cam_swap={}
shadows={}
language_screen={}
font_menus={}
font_texts={}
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
show_advanced={}
mouse_sens={}
mouse_invert={}
wasd_keys={}
mouse_camera={}
",
            Self::CFG_VERSION,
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
            if self.t.decals { "1" } else { "0" },
            if self.t.trans_layers { "1" } else { "0" },
            if self.t.sky_dome { "1" } else { "0" },
            if self.t.quad_fix { "1" } else { "0" },
            if self.t.whole_quads { "1" } else { "0" },
            if self.t.title_logo_depth { "1" } else { "0" },
            if self.t.part_pool { "1" } else { "0" },
            if self.t.sound_fixes { "1" } else { "0" },
            if self.t.analog_walk { "1" } else { "0" },
            if self.t.jump_buffer { "1" } else { "0" },
            self.t.right_stick.name(),
            if self.t.cam_swap { "1" } else { "0" },
            self.t.shadows.name(),
            self.t.language_screen.name(),
            if self.t.font_menus { "1" } else { "0" },
            if self.t.font_texts { "1" } else { "0" },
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
            self.show_advanced as i32,
            self.mouse_sens,
            self.mouse_invert as i32,
            self.t.wasd_keys as i32,
            self.t.mouse_camera as i32
        )
    }

    pub fn load(dir: &Path) -> Self {
        fs::read_to_string(dir.join(FILE))
            .or_else(|_| fs::read_to_string(dir.join(OLD_FILE)))
            .map(|text| Self::parse(&text))
            .unwrap_or_else(|_| Self::fresh())
    }

    /// a fresh install (no settings file yet) starts with the Original preset, the lightest (user 2026-12-02: "or just
    /// make the original settings the default"); a file without a preset key still reads as before (Modern-based)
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
            ("PS1BLEND", b(t.ps1_blend)),
            ("PS1LIGHT", b(t.ps1_light)),
            ("FOG", b(t.fog)),
            ("ACTDIST", if t.draw_distance { "400" } else { "100" }.to_string()),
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
        PS1_EXTRAS && (self.base == Base::Ps1 || match self.t.language_screen { LangScreen::Every => true, LangScreen::First => !saved_choice, LangScreen::Never => false })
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
            // our title and pause menus always (user 2026-12-03: no menus toggle, "the pause menu is our own one anyway");
            // a cfg's restyled_menus is ignored; the gates keep the game's title (ENHANCE=0, or TITLESTYLE=0)
            (sim::features::Feature::RestyledMenus, true),
            (sim::features::Feature::FontMenus, me.t.font_menus),
            (sim::features::Feature::FontTexts, me.t.font_texts),
            (sim::features::Feature::ReplacedTextures, me.t.replaced_textures),
            (sim::features::Feature::TexturePack, me.t.texture_pack),
            (sim::features::Feature::PartPool, me.t.part_pool),
            (sim::features::Feature::DrawDistance, me.t.draw_distance),
            (sim::features::Feature::SoundFixes, me.t.sound_fixes),
            (sim::features::Feature::LoadingHold, me.t.loading_hold),
            (sim::features::Feature::ShadowOverBugs, me.t.shadows == Shadows::Drop),
            (sim::features::Feature::GroundDepth, me.t.ground_depth),
            // the PS1 base is the PS1's look, its HUD included (the menu row shows the toggle itself)
            (sim::features::Feature::Ps1Hud, PS1_EXTRAS && (me.t.ps1_hud || me.base == Base::Ps1)),
            // the PS1 base hears the PS1's sounds as well
            (sim::features::Feature::Ps1Sounds, PS1_EXTRAS && (me.t.ps1_sounds || me.base == Base::Ps1)),
            (sim::features::Feature::Ps1Speech, PS1_EXTRAS && (me.t.ps1_speech || me.base == Base::Ps1)),
            (sim::features::Feature::EnglishSpeech, me.t.english_speech),
        ]
    }
}

/// a frame-rate change from the pause menu for the render thread: (fps, vsync), applied between frames
pub static RATE_REQ: std::sync::Mutex<Option<(i32, bool)>> = std::sync::Mutex::new(None);

pub fn apply_boot() -> PortSettings {
    let s = saves_dir()
        .map(|d| PortSettings::load(&d))
        .unwrap_or_else(PortSettings::fresh);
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
    crate::menudraw::latch_title_new_menus();   // the first title visit (also latched at every level load)
    crate::sdlwin::apply_input(&s);
    s
}

#[cfg(test)]
mod tests {
    use super::*;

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

    /// a fresh install starts Original (user 2026-12-02); settings files that exist read exactly as before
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

    #[cfg(feature = "ps1-extras")]
    #[test]
    fn ps1_hud_per_preset_and_base() {
        let hud = |s: &PortSettings| s.features().iter().find(|(f, _)| *f == sim::features::Feature::Ps1Hud).map(|x| x.1);
        let mut s = PortSettings::default();
        assert_eq!(hud(&s), Some(true));                  // Modern
        s.set_preset(Preset::Original);
        assert_eq!(hud(&s), Some(false));                 // Original, PC base: the PC's HUD
        s.base = Base::Ps1;
        assert_eq!(hud(&s), Some(true));                  // Original, PS1 base: the PS1's HUD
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
        assert_eq!(feature_map.get(&sim::features::Feature::RestyledMenus), Some(&true));   // our menus in every preset (user 2026-12-02)
        assert_eq!(feature_map.get(&sim::features::Feature::ReplacedTextures), Some(&false));
        assert_eq!(feature_map.get(&sim::features::Feature::TexturePack), Some(&false));
        assert_eq!(feature_map.get(&sim::features::Feature::PartPool), Some(&false));
        assert_eq!(feature_map.get(&sim::features::Feature::DrawDistance), Some(&false));
        assert_eq!(feature_map.get(&sim::features::Feature::SoundFixes), Some(&false));
        assert_eq!(feature_map.get(&sim::features::Feature::LoadingHold), Some(&false));
        assert_eq!(feature_map.get(&sim::features::Feature::ShadowOverBugs), Some(&false));
    }

    /// the font toggles (user 2026-12-01): Original off, Modern on, either one changed = Custom; written, read back and
    /// passed on as their own features, independent of "New menus"
    #[test]
    fn font_toggles() {
        use sim::features::Feature;
        let get = |s: &PortSettings, f: Feature| s.features().iter().find(|(x, _)| *x == f).map(|x| x.1);
        let mut s = PortSettings::default();
        assert!(s.t.font_menus && s.t.font_texts);                                    // Modern
        assert_eq!((get(&s, Feature::FontMenus), get(&s, Feature::FontTexts)), (Some(true), Some(true)));
        s.set_preset(Preset::Original);
        // Original: our menus with our letters (user 2026-12-02), the game's letters in the levels
        assert!(s.t.font_menus && !s.t.font_texts);
        assert_eq!((get(&s, Feature::FontMenus), get(&s, Feature::FontTexts)), (Some(true), Some(false)));
        s.t.font_texts = true;
        assert_eq!(s.preset(), Preset::Custom);
        assert_eq!((get(&s, Feature::RestyledMenus), get(&s, Feature::FontMenus), get(&s, Feature::FontTexts)), (Some(true), Some(true), Some(true)));
        let back = PortSettings::parse(&s.to_text());
        assert_eq!(back, s);
        assert!(back.t.font_texts && back.t.font_menus);
        let m = PortSettings::parse("cfg_version=2\npreset=modern\nfont_menus=0\n");
        assert!(!m.t.font_menus && m.t.font_texts);
        assert_eq!(m.preset(), Preset::Custom);
    }

    /// a build without ps1-extras never turns them on, whatever the preset, the base or the file says
    #[cfg(not(feature = "ps1-extras"))]
    #[test]
    fn ps1_extras_off_without_the_feature() {
        use sim::features::Feature;
        for base in [Base::Pc, Base::Ps1] {
            let mut s = PortSettings::default();
            s.base = base;
            s.t.ps1_hud = true; s.t.ps1_sounds = true; s.t.ps1_speech = true; s.t.language_screen = LangScreen::Every;
            assert!(!s.language_screen_due(false));
            for (f, v) in s.features() {
                if matches!(f, Feature::Ps1Hud | Feature::Ps1Sounds | Feature::Ps1Speech) { assert!(!v, "{f:?} on"); }
            }
        }
        assert!((0..crate::portmenu::SECTIONS.len()).all(|t| !crate::portmenu::section(t).iter().any(|i| matches!(i,
            crate::portmenu::Item::LangScreen | crate::portmenu::Item::Toggle(crate::portmenu::Tk::Ps1Hud | crate::portmenu::Tk::Ps1Sounds | crate::portmenu::Tk::Ps1Speech)))));
    }

}
