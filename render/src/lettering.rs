//! How the game's letters and the title's menu frame look when the port draws them (pause, title, save screens, texts in the levels).
//!
//! In Modern as on the PlayStation. There a letter has one flat colour, no shading and nothing behind it: its picture has a palette for each of the
//! five text colours and is drawn as bright as it is. The frame of the title's menu has the same picture on both discs, but its surfaces are fully
//! lit, and the PlayStation shows full light twice as bright as the PC: dull brown gold here, bright yellow gold there.
//! In Original the pages of our own keep the shaded letters they have had; the game's own letters and its frame are not touched there.
//! What the colours mean is the same everywhere, ours included: `CHOSEN`, `HEADING` and so on.

/// a letter of the game has one of these numbers
pub const CHOSEN: u8 = 0;
pub const HEADING: u8 = 1;
pub const VALUE: u8 = 2;
pub const NOT_CHOSEN: u8 = 3;
/// red, green, blue by that number, measured in the PlayStation's own pictures of its menus; the last one is a warning's
const PLAYSTATION: [[f32; 3]; 5] = [[200.0, 192.0, 192.0], [248.0, 240.0, 0.0], [32.0, 216.0, 0.0], [128.0, 128.0, 160.0], [136.0, 8.0, 32.0]];
/// how much brighter the PlayStation shows a fully lit surface: it multiplies by light / 128, the PC by light / 255
pub const FULL_LIGHT: f32 = 255.0 / 128.0;

/// The value beside a row. On the PlayStation's options page a chosen word ("Stereo", "On") is white like its row, and only the bars of the
/// volumes are green; the PC's pages have both green.
pub fn of_value(chosen: bool, bar: bool) -> u8 {
    match chosen { false => NOT_CHOSEN, true if as_on_playstation() && !bar => CHOSEN, true => VALUE }
}

pub fn as_on_playstation() -> bool { sim::features::on(sim::features::Feature::RestyledMenus) }

/// How bright the world is drawn, against the PC's: `light` as set (1.8 in the levels, 0 = the setting is off). The title's room and all in it
/// have the PlayStation's full factor; measured beside its picture, 1.8 left everything there a tenth too dark.
pub fn scene_light(level: Option<u32>, light: f32) -> f32 {
    if light > 0.0 && level == Some(0) && as_on_playstation() { FULL_LIGHT } else { light }
}
/// the white of the copyright lines: the PC's picture has 222, the PlayStation shows it at full white
pub fn notice_white() -> f32 { if as_on_playstation() { 255.0 } else { 222.0 } }

/// the frame's picture as bright as the PlayStation shows it
pub fn lit(px: &[u8]) -> Vec<u8> {
    px.chunks_exact(4).flat_map(|p| { let l = |v: u8| (v as f32 * FULL_LIGHT).round().min(255.0) as u8; [l(p[0]), l(p[1]), l(p[2]), p[3]] }).collect()
}

/// Original's own pages: the colour's factor in a letter's row 2 (and above) and in row 13 (and below)
const SHADE: (f32, f32) = (1.25, 0.6);
/// the copy behind: how far right and down, in the game's pixels, and its share of the letter's colour
const BEHIND: (f32, f32) = (1.0, 0.3);
/// The PlayStation's letters have one colour, and nothing is drawn behind them. But on a screen both originals show a darker edge of the same colour at
/// the right and below, up to two of the game's pixels wide: it comes from the smoothing. Modern's letters are not smoothed; they get that edge as a copy
/// behind, as strong as the smoothed one is on average, with sharp borders.
const EDGE: (f32, f32) = (1.0, 0.4);
/// The setting "Letter shadow": 0 = off, 1 = the edge, 2 = extra: letters shaded from light to dark, and the darker copy
static SHADOW: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(2);
pub fn set_shadow(v: u8) { SHADOW.store(v, std::sync::atomic::Ordering::Relaxed); }
fn shadow() -> u8 { SHADOW.load(std::sync::atomic::Ordering::Relaxed) }
pub fn is_shaded() -> bool { shadow() >= 2 }
pub fn behind() -> Option<(f32, f32)> { match shadow() { 0 => None, 1 => Some(EDGE), _ => Some(BEHIND) } }

/// headers and the selected row: the gold-brown of the title's frame
pub const GOLD: [f32; 3] = [160.0, 120.0, 40.0];
/// the colour a letter is to have on screen: 1 the frame's, 2 and 3 sampled from the PS1 disc (None: white and the rest, the same in
/// both versions)
pub fn colour_of(c: u8) -> Option<[f32; 3]> {
    if as_on_playstation() { return PLAYSTATION.get(c as usize).copied(); }
    match c { 1 => Some(GOLD), 2 => Some([32.0, 222.0, 0.0]), 3 => Some([131.0, 131.0, 164.0]), _ => None }
}
/// the brightest colour of a letter's pixels: what a text colour is multiplied with
pub fn ink(px: &[u8]) -> [f32; 3] { let mut m = [0u8; 3]; for p in px.chunks_exact(4).filter(|p| p[3] > 127) { for i in 0..3 { m[i] = m[i].max(p[i]); } } m.map(|v| (v as f32).max(1.0)) }
/// a letter is 16 x 16; the button, carrot and clock pictures in the texts are not, and keep their own look
pub fn is_letter(w: u32, h: u32) -> bool { (w, h) == (16, 16) }
/// a letter's pixels (bottom row first, as the game uploads them), shaded
pub fn shaded(px: &[u8]) -> Vec<u8> {
    let mut out = px.to_vec();
    for (y, line) in out.chunks_exact_mut(16 * 4).enumerate() {
        let f = SHADE.0 + (SHADE.1 - SHADE.0) * ((15.0 - y as f32 - 2.0) / 11.0).clamp(0.0, 1.0);
        for p in line.chunks_exact_mut(4) { for v in &mut p[..3] { *v = (*v as f32 * f).round().min(255.0) as u8; } }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lighter_above_darker_below() {
        let px: Vec<u8> = (0..256).flat_map(|_| [200u8, 100, 250, 77]).collect();
        let v = shaded(&px);
        let row = |r: usize| [0, 1, 2, 3].map(|c| v[(15 - r) * 64 + c]);
        assert_eq!([0, 2, 13, 15].map(row), [[250, 125, 255, 77], [250, 125, 255, 77], [120, 60, 150, 77], [120, 60, 150, 77]]);
        for r in 3..14 { assert!(row(r)[0] < row(r - 1)[0], "row {r}"); }
        assert_eq!(ink(&px), [1.0; 3], "see-through pixels are no ink");
        let _one = crate::menumode::ONE_TEST.lock().unwrap_or_else(|e| e.into_inner());
        sim::features::set(sim::features::Feature::RestyledMenus, false);
        assert!(colour_of(0).is_none() && is_letter(16, 16) && !is_letter(32, 16));
    }
    #[test]
    fn the_shadow_as_set() {
        let _one = crate::menumode::ONE_TEST.lock().unwrap_or_else(|e| e.into_inner());
        let at = |v| { set_shadow(v); (is_shaded(), behind()) };
        assert_eq!([0, 1, 2].map(at), [(false, None), (false, Some((1.0, 0.4))), (true, Some((1.0, 0.3)))]);
        let (o, m) = (crate::settings::Toggles::original(), crate::settings::Toggles::modern());
        assert_eq!((o.letter_shadow, m.letter_shadow), (2, 1), "Original's own pages stay as they were");
    }
    #[test]
    fn modern_has_the_playstations_colours() {
        let _one = crate::menumode::ONE_TEST.lock().unwrap_or_else(|e| e.into_inner());
        sim::features::set(sim::features::Feature::RestyledMenus, true);
        assert_eq!([CHOSEN, HEADING, VALUE, NOT_CHOSEN, 4, 5].map(colour_of),
                   [Some([200.0, 192.0, 192.0]), Some([248.0, 240.0, 0.0]), Some([32.0, 216.0, 0.0]), Some([128.0, 128.0, 160.0]), Some([136.0, 8.0, 32.0]), None]);
        assert_eq!([scene_light(Some(0), 1.8), scene_light(Some(3), 1.8), scene_light(None, 1.8), scene_light(Some(0), 0.0)], [FULL_LIGHT, 1.8, 1.8, 0.0]);
        assert_eq!(notice_white(), 255.0);
        let values = || [(true, false), (true, true), (false, false), (false, true)].map(|(chosen, bar)| of_value(chosen, bar));
        assert_eq!(values(), [CHOSEN, VALUE, NOT_CHOSEN, NOT_CHOSEN]);
        sim::features::set(sim::features::Feature::RestyledMenus, false);
        assert_eq!((scene_light(Some(0), 1.8), notice_white()), (1.8, 222.0));
        assert_eq!(values(), [VALUE, VALUE, NOT_CHOSEN, NOT_CHOSEN]);
        assert_eq!(colour_of(HEADING), Some(GOLD), "Original's pages stay");
        // the frame's gold: 160 120 40 becomes 255 239 80, the see-through part stays see-through
        assert_eq!(lit(&[160, 120, 40, 255, 0, 0, 8, 0]), [255, 239, 80, 255, 0, 0, 16, 0]);
    }
}
