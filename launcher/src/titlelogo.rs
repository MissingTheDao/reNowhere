//! The logo traced from the player's own disc, one picture for each language and screen, in the data folder's `title-logo`. The game reads the
//! same files (render/src/titlelogo.rs); without them both show the game's own texture. They are made by crate::logo.
use crate::art::Image;
use std::path::Path;

/// a picture's size in points of the game's texture (512 x 128): the French and the Spanish line are longer than it
pub const POINTS: (u32, u32) = (544, 128);

pub const LANGUAGES: [&str; 5] = ["en", "de", "fr", "es", "nl"];
pub fn file(language: &str, w: u32, h: u32) -> String { format!("logo-{language}-{w}x{h}.rgba") }

/// there is no Italian logo: the Italian game shows the English one
fn language(number: u8) -> &'static str { match number { 1 => "fr", 2 => "de", 3 => "es", 5 => "nl", _ => "en" } }

/// rows top-first; `high`: for screens higher than 1200 lines
pub fn load(root: &Path, number: u8, high: bool) -> Option<Image> {
    let k = if high { 12 } else { 9 };   // pixels for four points
    let (w, h) = (POINTS.0 * k / 4, POINTS.1 * k / 4);
    let px = std::fs::read(root.join("title-logo").join(file(language(number), w, h))).ok()?;
    (px.len() == (w * h * 4) as usize).then_some(Image { w, h, px })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_whole_picture_or_none() {
        let root = std::env::temp_dir().join(format!("launcher-logo-{}", std::process::id()));
        std::fs::create_dir_all(root.join("title-logo")).unwrap();
        std::fs::write(root.join("title-logo/logo-de-1224x288.rgba"), vec![1; 1224 * 288 * 4]).unwrap();
        std::fs::write(root.join("title-logo/logo-fr-1224x288.rgba"), [1; 40]).unwrap();
        assert_eq!(load(&root, 2, false).map(|i| (i.w, i.h)), Some((1224, 288)));
        assert!(load(&root, 1, false).is_none() && load(&root, 2, true).is_none() && load(&root, 0, false).is_none());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
