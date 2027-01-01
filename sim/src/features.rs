//! The port's feature toggles (docs PRESETS-DESIGN.md, 2026-11-30: presets Original / Modern / Custom, every feature
//! its own toggle above the original). Each site that does something the original does not reads `on(Feature::X)`.
//! The state is filled at boot: the playable build from its settings, harnesses and gates with the original. Drafted by
//! the local model from a spec; reviewed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum Feature {
    Port, Decals, TransLayers, TitleLogoDepth, Ps1Light, Ps1Blend, ButtonIcons, RestyledMenus, ReplacedTextures,
    TexturePack, PartPool, DrawDistance, SoundFixes, LoadingHold, ShadowOverBugs, GroundDepth, Ps1Hud, Ps1Sounds, Ps1Speech,
    /// voices in English, texts and loading screens in the game language (eu10-gating step 3)
    EnglishSpeech,
    /// the title menus' letters in the port font (BowlbyOne SC) instead of the game's sprite font (2026-12-01)
    FontMenus,
    /// the texts in the levels in the port font (2026-11-25 restyle, own toggle 2026-12-01)
    FontTexts,
    KeepLayout,
    /// the port's own pause menu (Modern); off = the game's own pause menu with the port's Settings hint (Original, 2026-12-18)
    PortPauseMenu,
    /// phase A title input (2026-12-18): the game gets only the port's decisions on the port's title rows; off = the input before
    TitleInputV2,
    PauseInputV2,
    /// the PlayStation's texture colours: no PC colour grading of texture uploads (0x420960, OpenGL path only; hub item 2026-12-02)
    Ps1TexColours,
    /// BBLIT's wider actor activation (M5-AR): far actors run their logic up to 4x the original range (game state)
    WiderActivation,
    /// the PlayStation's draw order (ordering tables, no depth test) for the frame's primitives (draw-order work,
    /// sim::otlog / render perf::ot; Modern's GPU path draws in the same stream order)
    Ps1Order,
    /// with the PlayStation's draw order: an opaque room polygon does not cover a nearer opaque room polygon (sim::otlog::room_depth)
    RoomDepth,
    /// the original's background pause: no game step and no present while the window is not the foreground window
    /// (0x405950: GetForegroundWindow() == its window, or a music change in progress [0x4b2277]; finding 12, 2026-12-05)
    PauseInBackground,
    /// no more than 40 shadows in a picture: with the 41st the original stops for ever
    ShadowLimit,
    /// every sound from its own side, also while its thing moves (the original has left and right the wrong way around)
    SoundSides,
    /// loudness by distance as on the PlayStation
    SoundLevels,
    /// the music does not begin anew after each death
    MusicPlaysOn,
    /// the pause without a veil of grey
    PauseDarkens,
    /// no far things hanging in the dark while their room is not drawn
    NoStrays,
}

pub const ALL: [Feature; 37] = [
    Feature::Port, Feature::Decals, Feature::TransLayers, Feature::TitleLogoDepth, Feature::Ps1Light,
    Feature::Ps1Blend, Feature::ButtonIcons, Feature::RestyledMenus, Feature::ReplacedTextures,
    Feature::TexturePack, Feature::PartPool, Feature::DrawDistance, Feature::SoundFixes,
    Feature::LoadingHold, Feature::ShadowOverBugs, Feature::GroundDepth, Feature::Ps1Hud, Feature::Ps1Sounds, Feature::Ps1Speech, Feature::EnglishSpeech,
    Feature::FontMenus, Feature::FontTexts, Feature::KeepLayout, Feature::PortPauseMenu, Feature::TitleInputV2, Feature::PauseInputV2, Feature::Ps1TexColours, Feature::WiderActivation, Feature::Ps1Order, Feature::RoomDepth, Feature::PauseInBackground, Feature::ShadowLimit,
    Feature::SoundSides, Feature::SoundLevels, Feature::MusicPlaysOn, Feature::PauseDarkens, Feature::NoStrays,
];

impl Feature {
    /// the cfg key: lower snake case of the variant name
    pub fn key(self) -> &'static str {
        match self {
            Feature::Port => "port",
            Feature::Decals => "decals",
            Feature::TransLayers => "trans_layers",
            Feature::TitleLogoDepth => "title_logo_depth",
            Feature::Ps1Light => "ps1_light",
            Feature::Ps1Blend => "ps1_blend",
            Feature::Ps1TexColours => "ps1_tex_colours",
            Feature::ButtonIcons => "button_icons",
            Feature::RestyledMenus => "restyled_menus",
            Feature::ReplacedTextures => "replaced_textures",
            Feature::TexturePack => "texture_pack",
            Feature::PartPool => "part_pool",
            Feature::DrawDistance => "draw_distance",
            Feature::WiderActivation => "wider_activation",
            Feature::SoundFixes => "sound_fixes",
            Feature::LoadingHold => "loading_hold",
            Feature::ShadowOverBugs => "shadow_over_bugs",
            Feature::GroundDepth => "ground_depth",
            Feature::Ps1Hud => "ps1_hud",
            Feature::Ps1Sounds => "ps1_sounds",
            Feature::Ps1Speech => "ps1_speech",
            Feature::EnglishSpeech => "english_speech",
            Feature::FontMenus => "font_menus",
            Feature::FontTexts => "font_texts",
            Feature::KeepLayout => "keep_layout",
            Feature::PortPauseMenu => "port_pause_menu",
            Feature::TitleInputV2 => "title_input_v2",
            Feature::PauseInputV2 => "pause_input_v2",
            Feature::Ps1Order => "ps1_order",
            Feature::RoomDepth => "room_depth",
            Feature::PauseInBackground => "pause_in_background",
            Feature::ShadowLimit => "shadow_limit",
            Feature::SoundSides => "sound_sides",
            Feature::SoundLevels => "sound_levels",
            Feature::MusicPlaysOn => "music_plays_on",
            Feature::PauseDarkens => "pause_darkens",
            Feature::NoStrays => "no_strays",
        }
    }

    pub fn from_key(k: &str) -> Option<Feature> {
        match k {
            "port" => Some(Feature::Port),
            "decals" => Some(Feature::Decals),
            "trans_layers" => Some(Feature::TransLayers),
            "title_logo_depth" => Some(Feature::TitleLogoDepth),
            "ps1_light" => Some(Feature::Ps1Light),
            "ps1_blend" => Some(Feature::Ps1Blend),
            "ps1_tex_colours" => Some(Feature::Ps1TexColours),
            "button_icons" => Some(Feature::ButtonIcons),
            "restyled_menus" => Some(Feature::RestyledMenus),
            "replaced_textures" => Some(Feature::ReplacedTextures),
            "texture_pack" => Some(Feature::TexturePack),
            "part_pool" => Some(Feature::PartPool),
            "draw_distance" => Some(Feature::DrawDistance),
            "wider_activation" => Some(Feature::WiderActivation),
            "sound_fixes" => Some(Feature::SoundFixes),
            "loading_hold" => Some(Feature::LoadingHold),
            "shadow_over_bugs" => Some(Feature::ShadowOverBugs),
            "ground_depth" => Some(Feature::GroundDepth),
            "ps1_hud" => Some(Feature::Ps1Hud),
            "ps1_sounds" => Some(Feature::Ps1Sounds),
            "ps1_speech" => Some(Feature::Ps1Speech),
            "english_speech" => Some(Feature::EnglishSpeech),
            "font_menus" => Some(Feature::FontMenus),
            "font_texts" => Some(Feature::FontTexts),
            "keep_layout" => Some(Feature::KeepLayout),
            "port_pause_menu" => Some(Feature::PortPauseMenu),
            "title_input_v2" => Some(Feature::TitleInputV2),
            "pause_input_v2" => Some(Feature::PauseInputV2),
            "ps1_order" => Some(Feature::Ps1Order),
            "room_depth" => Some(Feature::RoomDepth),
            "pause_in_background" => Some(Feature::PauseInBackground),
            "shadow_limit" => Some(Feature::ShadowLimit),
            "sound_sides" => Some(Feature::SoundSides),
            "sound_levels" => Some(Feature::SoundLevels),
            "music_plays_on" => Some(Feature::MusicPlaysOn),
            "pause_darkens" => Some(Feature::PauseDarkens),
            "no_strays" => Some(Feature::NoStrays),
            _ => None,
        }
    }
}

use std::sync::{atomic::{AtomicBool, Ordering::Relaxed}, Once};

// sized from ALL (2026-12-02: a new feature no longer needs a hand-counted line here)
static STATE: [AtomicBool; ALL.len()] = [const { AtomicBool::new(false) }; ALL.len()];

static INIT: Once = Once::new();

fn ensure_init() {
    INIT.call_once(|| {
        let defaults = defaults_legacy(false);
        for (i, &value) in defaults.iter().enumerate() {
            STATE[i].store(value, Relaxed);
        }
    });
}

pub fn on(f: Feature) -> bool {
    ensure_init();
    STATE[f as usize].load(Relaxed)
}

pub fn set(f: Feature, v: bool) {
    ensure_init();
    STATE[f as usize].store(v, Relaxed)
}

pub fn defaults_legacy(player: bool) -> [bool; ALL.len()] {
    // review 2026-12-01: sized from ALL (was 17 for 19 features, so boot() left the last two as they were); the PS1
    // extras are never on by default, whatever `player` says (2026-12-01: not released without extensive testing)
    let mut defaults = [player; ALL.len()];
    defaults[Feature::LoadingHold as usize] = true;
    defaults[Feature::PauseInBackground as usize] = true;   // the original's behaviour
    defaults[Feature::ShadowOverBugs as usize] = true;
    defaults[Feature::ShadowLimit as usize] = true;   // until the settings page has its row: off in Original, on in Modern
    for f in [Feature::Ps1Hud, Feature::Ps1Sounds, Feature::Ps1Speech, Feature::EnglishSpeech] { defaults[f as usize] = false; }
    defaults
}

pub fn boot(player: bool) {
    ensure_init();
    let defaults = defaults_legacy(player);
    for (i, &value) in defaults.iter().enumerate() {
        STATE[i].store(value, Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_defaults() {
        let off = defaults_legacy(false);
        assert!(!off[Feature::Decals as usize] && !off[Feature::Port as usize]);
        assert!(off[Feature::LoadingHold as usize] && off[Feature::ShadowOverBugs as usize]);
        assert!(ALL.iter().all(|&f| defaults_legacy(true)[f as usize] != matches!(f, Feature::Ps1Hud | Feature::Ps1Sounds | Feature::Ps1Speech | Feature::EnglishSpeech)));
    }

    #[test]
    fn boot_applies_the_player_defaults() {
        boot(true);
        assert!(on(Feature::Decals) && on(Feature::LoadingHold));
    }

    #[test]
    fn test_key_from_key_roundtrip() {
        for &feature in &ALL {
            let key = feature.key();
            let from_key = Feature::from_key(key);
            assert_eq!(from_key, Some(feature));
        }
    }
}
