//! The port's feature toggles (docs PRESETS-DESIGN.md, user 2026-11-30: presets Original / Modern / Custom, every feature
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
    /// the title menus' letters in the port font (BowlbyOne SC) instead of the game's sprite font (user 2026-12-01)
    FontMenus,
    /// the texts in the levels in the port font (user 2026-11-25 restyle, own toggle 2026-12-01)
    FontTexts,
    /// the PlayStation's texture colours: no PC colour grading of texture uploads (0x420960, OpenGL path only; hub item 2026-12-02)
    Ps1TexColours,
}

pub const ALL: [Feature; 23] = [
    Feature::Port, Feature::Decals, Feature::TransLayers, Feature::TitleLogoDepth, Feature::Ps1Light,
    Feature::Ps1Blend, Feature::ButtonIcons, Feature::RestyledMenus, Feature::ReplacedTextures,
    Feature::TexturePack, Feature::PartPool, Feature::DrawDistance, Feature::SoundFixes,
    Feature::LoadingHold, Feature::ShadowOverBugs, Feature::GroundDepth, Feature::Ps1Hud, Feature::Ps1Sounds, Feature::Ps1Speech, Feature::EnglishSpeech,
    Feature::FontMenus, Feature::FontTexts, Feature::Ps1TexColours,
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
    // extras are never on by default, whatever `player` says (user 2026-12-01: not released without extensive testing)
    let mut defaults = [player; ALL.len()];
    defaults[Feature::LoadingHold as usize] = true;
    defaults[Feature::ShadowOverBugs as usize] = true;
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
