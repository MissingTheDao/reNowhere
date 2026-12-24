//! How the game's letters look when the port draws them (pause, title, save screens, texts in the levels): the look chosen for the
//! port. Shaded from top to bottom, a darker copy behind, headers and the selected row in the frame's
//! gold-brown, the other text colours of the PlayStation version. The recipe is here alone;
//! menudraw::draw_game_glyphs only places the pictures.
//! The Original preset is not touched: the game draws its own letters there.

/// the colour's factor in a letter's row 2 (and above) and in row 13 (and below)
const SHADE: (f32, f32) = (1.25, 0.6);
/// the copy behind: how far right and down, in the game's pixels, and its share of the letter's colour
pub const BEHIND: (f32, f32) = (1.0, 0.3);

/// headers and the selected row: the gold-brown of the title's frame
pub const GOLD: [f32; 3] = [160.0, 120.0, 40.0];
/// the colour a letter is to have on screen: 1 the frame's, 2 and 3 sampled from the PS1 disc (None: white and the rest, the same in
/// both versions)
pub fn colour_of(c: u8) -> Option<[f32; 3]> {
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
        assert!(colour_of(0).is_none() && is_letter(16, 16) && !is_letter(32, 16));
    }
}
