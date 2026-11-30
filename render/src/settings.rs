//! Port settings (PLAN 7d, 2026-11-25): renowhere.cfg (key=value text; port.cfg before 2026-11-27, still read when renowhere.cfg is missing) in the save folder next to config.pc; read at boot, each setting fills its environment variable unless that variable is already set (env vars stay test overrides).

use std::path::{Path, PathBuf};
use std::fs;
use std::io::Write;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Preset {
    Original,
    Modern,
    Ps1,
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
    pub preset: Preset,
    pub widescreen: bool,
    pub smooth: bool,
    pub msaa: u32,
    pub perspective: bool,
    pub fade_in: f32,
    pub hud_edges: bool,
    pub right_stick: RightStick,
    pub glyphs: Glyphs,
    /// the output resolution (window size, or the display mode when fullscreen); None = the default window
    pub resolution: Option<(u32, u32)>,
    pub fullscreen: bool,
    /// the PS1's own 256-line resolution (optional, user 2026-11-25: not part of the PS1 style itself)
    pub ps1_res: bool,
    /// PS1 brightness in gameplay (BBLIT-Remaster's ps1_light=18: world vertex colours x 1.8; sprites and the title's
    /// plaques stay neutral); on by default (user 2026-11-26). The PS1 style keeps its exact x 2.
    pub ps1_light: bool,
    /// PS1 semi-transparency modes (render::ps1blend) outside the PS1 style; on by default (BBLIT parity, 2026-11-26)
    pub ps1_blend: bool,
    /// the game's button layout (PS1 Controller Configuration 1..4 as 0..3; game+0x10051, remap 0x448fa0)
    pub button_layout: u8,
    /// frame rate cap as BBLIT remaster.ini fps (bb_pacer_init): 0 = the display's refresh rate, <0 = that rate rounded
    /// down to a multiple of 30, >0 = that rate (30..500)
    pub fps: i32,
    /// present with vsync (BBLIT remaster.ini vsync; its -1 = leave the engine's swap interval reads as 1 here, the port owns
    /// the swap). Frame rate menu (user 2026-11-27, advisor): Vsync = fps 0 + vsync 1, N = fps N + vsync 1, Unlimited =
    /// fps 0 + vsync 0 (redefined: in BBLIT that pair is a display-rate pacer without vsync)
    pub vsync: bool,
}

impl Default for PortSettings {
    fn default() -> Self {
        Self {
            preset: Preset::Modern,
            widescreen: true,
            smooth: true,
            msaa: 4,
            perspective: true,
            fade_in: -1.0,   // BBLIT's fade-in (parity, advisor 2026-11-26); saved 0.5 / 1 / 2 = Soft
            hud_edges: true,   // BBLIT default (hud_aspect 178)
            right_stick: RightStick::Analog,   // BBLIT cam_stick 1 (parity row 12)
            glyphs: Glyphs::Auto,
            resolution: None,
            fullscreen: false,
            ps1_res: false,
            ps1_light: true,
            ps1_blend: true,
            button_layout: 0,
            fps: 0,
            vsync: true,
        }
    }
}

impl Preset {
    pub fn name(self) -> &'static str {
        match self {
            Preset::Original => "original",
            Preset::Modern => "modern",
            Preset::Ps1 => "ps1",
        }
    }

    pub fn from_name(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "original" => Some(Preset::Original),
            "modern" => Some(Preset::Modern),
            "ps1" => Some(Preset::Ps1),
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
                .unwrap_or_else(|_| {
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
    pub fn parse(text: &str) -> Self {
        let mut settings = Self::default();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((key, value)) = line.split_once('=') {
                let key = key.trim();
                let value = value.trim();
                match key.to_lowercase().as_str() {
                    "preset" => {
                        if let Some(preset) = Preset::from_name(value) {
                            settings.preset = preset;
                        }
                    }
                    "widescreen" => {
                        if let Some(b) = Self::parse_bool(value) {
                            settings.widescreen = b;
                        }
                    }
                    "smooth" => {
                        if let Some(b) = Self::parse_bool(value) {
                            settings.smooth = b;
                        }
                    }
                    "msaa" => {
                        if let Ok(n) = value.parse::<u32>() {
                            if (1..=16).contains(&n) {
                                settings.msaa = n;
                            }
                        }
                    }
                    "perspective" => {
                        if let Some(b) = Self::parse_bool(value) {
                            settings.perspective = b;
                        }
                    }
                    "fade_in" => {
                        if let Ok(f) = value.parse::<f32>() {
                            if f.is_finite() && (f == -1.0 || (0.0..=10.0).contains(&f)) {
                                settings.fade_in = f;
                            }
                        }
                    }
                    "hud_edges" => {
                        if let Some(b) = Self::parse_bool(value) {
                            settings.hud_edges = b;
                        }
                    }
                    "right_stick" => {
                        if let Some(rs) = RightStick::from_name(value) {
                            settings.right_stick = rs;
                        }
                    }
                    "glyphs" => {
                        if let Some(g) = Glyphs::from_name(value) {
                            settings.glyphs = g;
                        }
                    }
                    "resolution" => {
                        if let Some((a, b)) = value.split_once('x') {
                            if let (Ok(w), Ok(h)) = (a.trim().parse::<u32>(), b.trim().parse::<u32>()) {
                                if (320..=16384).contains(&w) && (200..=16384).contains(&h) { settings.resolution = Some((w, h)); }
                            }
                        }
                    }
                    "vsync" => {
                        if let Ok(n) = value.parse::<i32>() { settings.vsync = n != 0; }
                    }
                    "fps" => {
                        if let Ok(n) = value.parse::<i32>() { settings.fps = n; }
                    }
                    "ps1_blend" => {
                        if let Some(b) = Self::parse_bool(value) {
                            settings.ps1_blend = b;
                        }
                    }
                    "ps1_light" => {
                        if let Some(b) = Self::parse_bool(value) {
                            settings.ps1_light = b;
                        }
                    }
                    "ps1_res" => {
                        if let Some(b) = Self::parse_bool(value) {
                            settings.ps1_res = b;
                        }
                    }
                    "button_layout" => {
                        if let Ok(n) = value.parse::<u8>() { if (1..=4).contains(&n) { settings.button_layout = n - 1; } }
                    }
                    "fullscreen" => {
                        if let Some(b) = Self::parse_bool(value) {
                            settings.fullscreen = b;
                        }
                    }
                    _ => {} // ignore unknown keys
                }
            }
        }
        settings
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
preset={}
widescreen={}
smooth={}
msaa={}
perspective={}
fade_in={}
hud_edges={}
right_stick={}
glyphs={}
resolution={}
fullscreen={}
ps1_res={}
ps1_light={}
ps1_blend={}
button_layout={}
fps={}
vsync={}
",
            self.preset.name(),
            if self.widescreen { "1" } else { "0" },
            if self.smooth { "1" } else { "0" },
            self.msaa,
            if self.perspective { "1" } else { "0" },
            format!("{}", self.fade_in),
            if self.hud_edges { "1" } else { "0" },
            self.right_stick.name(),
            self.glyphs.name(),
            self.resolution.map_or("default".to_string(), |(w, h)| format!("{w}x{h}")),
            if self.fullscreen { "1" } else { "0" },
            if self.ps1_res { "1" } else { "0" },
            if self.ps1_light { "1" } else { "0" },
            if self.ps1_blend { "1" } else { "0" },
            self.button_layout + 1,
            self.fps,
            self.vsync as i32
        )
    }

    pub fn load(dir: &Path) -> Self {
        fs::read_to_string(dir.join(FILE))
            .or_else(|_| fs::read_to_string(dir.join(OLD_FILE)))
            .map(|text| Self::parse(&text))
            .unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        fs::create_dir_all(dir)?;
        let tmp_path = dir.join("renowhere.cfg.tmp");
        let mut tmp_file = fs::File::create(&tmp_path)?;
        tmp_file.write_all(self.to_text().as_bytes())?;
        fs::rename(tmp_path, dir.join(FILE))?;
        Ok(())
    }

    pub fn env_pairs(&self) -> Vec<(&'static str, String)> {
        let mut pairs = vec![
            ("PRESET", self.preset.name().to_string()),
        ];
        if !self.widescreen {
            pairs.push(("WIDE", "0".to_string()));
        }
        pairs.push(("HFR2", if self.smooth { "1" } else { "0" }.to_string()));
        pairs.push(("MSAA", self.msaa.to_string()));
        pairs.push(("PERSP", if self.perspective { "1" } else { "0" }.to_string()));
        pairs.push(("FADEIN", format!("{}", self.fade_in)));
        if self.hud_edges {
            pairs.push(("HUDEDGES", "1".to_string()));
        }
        pairs.push(("RSTICK", self.right_stick.name().to_string()));
        pairs.push(("GLYPHS", self.glyphs.name().to_string()));
        if let Some((w, h)) = self.resolution {
            pairs.push(("WIN_W", w.to_string()));
            pairs.push(("WIN_H", h.to_string()));
        }
        if self.fullscreen {
            pairs.push(("FULLSCREEN", "1".to_string()));
        }
        if self.ps1_res {
            pairs.push(("PS1RES", "1".to_string()));
        }
        pairs.push(("PS1BLEND", if self.ps1_blend { "1" } else { "0" }.to_string()));
        if self.fps != 0 {
            pairs.push(("FPS", self.fps.to_string()));
        }
        if !self.vsync {
            pairs.push(("VSYNC", "0".to_string()));
        }
        pairs.push(("PS1LIGHT", if self.ps1_light { "1" } else { "0" }.to_string()));
        pairs
    }
}

/// a frame-rate change from the pause menu for the render thread: (fps, vsync), applied between frames
pub static RATE_REQ: std::sync::Mutex<Option<(i32, bool)>> = std::sync::Mutex::new(None);

pub fn apply_boot() -> PortSettings {
    let s = saves_dir()
        .map(|d| PortSettings::load(&d))
        .unwrap_or_default();
    let mut set = Vec::new();
    for (k, v) in s.env_pairs() {
        if std::env::var_os(k).is_none() {
            set.push(format!("{k}={v}"));
            std::env::set_var(k, v);
        }
    }
    eprintln!("[settings] {:?}: applied {}", saves_dir().map(|d| d.join(FILE)), set.join(" "));
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_roundtrip() {
        let mut original = PortSettings::default();
        original.widescreen = false;
        original.hud_edges = true;
        original.fade_in = 0.25;
        original.right_stick = RightStick::Analog;
        let text = original.to_text();
        let parsed = PortSettings::parse(&text);
        assert_eq!(original, parsed);
    }

    #[test]
    fn test_unknown_key_ignored() {
        let text = "# comment\nunknown_key=123\npreset=ps1\n";
        let parsed = PortSettings::parse(text);
        assert_eq!(parsed.preset, Preset::Ps1);
        assert_eq!(parsed.widescreen, PortSettings::default().widescreen);
    }

    #[test]
    fn test_bad_values_ignored() {
        let text = "msaa=99\nsmooth=maybe\npreset=unknown\n";
        let parsed = PortSettings::parse(text);
        assert_eq!(parsed.msaa, PortSettings::default().msaa);
        assert_eq!(parsed.smooth, PortSettings::default().smooth);
        assert_eq!(parsed.preset, PortSettings::default().preset);
    }

    #[test]
    fn test_frame_rate_round_trip() {
        // the Frame rate menu entries and hand-edited values survive save/parse and map to FPS / VSYNC
        for (fps, vsync) in [(0, true), (30, true), (60, true), (120, true), (144, true), (165, true), (240, true), (320, true), (0, false), (-1, true), (90, false)] {
            let s = PortSettings { fps, vsync, ..PortSettings::default() };
            let back = PortSettings::parse(&s.to_text());
            assert_eq!((back.fps, back.vsync), (fps, vsync));
            let pairs = s.env_pairs();
            assert_eq!(pairs.iter().find(|(k, _)| *k == "FPS").map(|(_, v)| v.as_str()), if fps != 0 { Some(fps.to_string()) } else { None }.as_deref());
            assert_eq!(pairs.iter().any(|(k, v)| *k == "VSYNC" && v == "0"), !vsync);
        }
        // BBLIT's vsync=-1 (leave the swap interval) reads as on; a file without the keys keeps the defaults
        assert!(PortSettings::parse("vsync=-1\n").vsync);
        let d = PortSettings::parse("");
        assert_eq!((d.fps, d.vsync), (0, true));
    }

    #[test]
    fn test_env_pairs() {
        let settings = PortSettings::default();
        let pairs = settings.env_pairs();
        assert!(!pairs.iter().any(|(k, _)| *k == "WIDE"));
        assert!(pairs.iter().any(|(k, _)| *k == "HUDEDGES"));   // on by default (BBLIT parity)

        let mut settings = PortSettings::default();
        settings.widescreen = false;
        settings.hud_edges = true;
        let pairs = settings.env_pairs();
        assert!(pairs.iter().any(|(k, _)| *k == "WIDE"));
        assert!(pairs.iter().any(|(k, _)| *k == "HUDEDGES"));
    }

    #[test]
    fn test_save_load() {
        let dir = std::env::temp_dir().join(format!("settings_test_{}", std::process::id()));
        let settings = PortSettings::default();
        settings.save(&dir).unwrap();
        let loaded = PortSettings::load(&dir);
        assert_eq!(settings, loaded);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn test_old_file_read_not_written() {
        // only port.cfg exists: it is read, the save writes renowhere.cfg and leaves port.cfg as it was
        let dir = std::env::temp_dir().join(format!("settings_old_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(OLD_FILE), "fps=144\nvsync=1\n").unwrap();
        let s = PortSettings::load(&dir);
        assert_eq!(s.fps, 144);
        s.save(&dir).unwrap();
        assert_eq!(fs::read_to_string(dir.join(OLD_FILE)).unwrap(), "fps=144\nvsync=1\n");
        assert_eq!(PortSettings::load(&dir).fps, 144);
        assert!(dir.join(FILE).exists());
        fs::remove_dir_all(&dir).unwrap();
    }
}
