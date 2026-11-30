//! Startup-logo fill (BBLIT-Remaster splash.c / splash_policy.h, parity row 21): a pillarboxed logo picture whose corners
//! share one plain colour gets its side bars (and the thin dark raster border at its edges) filled with that colour
//! instead of black. Local-model draft (modelqueue/splash.md) rewritten in review: sample rows, border direction.

/// all four corner samples within 8 levels per channel: their mean colour (0..1)
pub fn uniform_color(corners: &[[u8; 4]; 4]) -> Option<[f32; 3]> {
    let mut rgb = [0f32; 3];
    for c in 0..3 {
        let (lo, hi) = corners.iter().fold((255u8, 0u8), |(lo, hi), p| (lo.min(p[c]), hi.max(p[c])));
        if hi - lo > 8 { return None; }
        rgb[c] = corners.iter().map(|p| p[c] as f32).sum::<f32>() / (4.0 * 255.0);
    }
    Some(rgb)
}

/// pixels from the edge inwards: how many come before the first one within 24 levels of the background; None = none matches
pub fn border(px: &[[u8; 4]], rgb: [f32; 3]) -> Option<usize> {
    px.iter().position(|p| (0..3).all(|c| (p[c] as i32 - (rgb[c] * 255.0 + 0.5) as i32).abs() <= 24))
}

/// `img` (w x h RGBA8, row 0 = top) holds a picture at x0..x1 (full height): Some((colour, left fill end, right fill start,
/// top fill end, bottom fill start)); the fills cover the bars and the measured border on each of the four edges
pub fn analyse(img: &[u8], w: u32, h: u32, x0: u32, x1: u32) -> Option<([f32; 3], u32, u32, u32, u32)> {
    if x0 == 0 || x1 <= x0 + 40 || x1 > w || h < 40 || img.len() < (w * h * 4) as usize { return None; }
    let px = |x: u32, y: u32| { let i = ((y * w + x) * 4) as usize; [img[i], img[i + 1], img[i + 2], img[i + 3]] };
    let pw = x1 - x0;
    let (xl, xr, yt, yb) = (x0 + pw / 20, x1 - 1 - pw / 20, h / 20, h - 1 - h / 20);
    let rgb = uniform_color(&[px(xl, yt), px(xr, yt), px(xl, yb), px(xr, yb)])?;
    let m = (pw / 64).clamp(4, 32);
    let side = |left: bool| -> u32 {
        [h / 4, h / 2, 3 * h / 4].iter().filter_map(|&y| {
            let row: Vec<[u8; 4]> = (0..m).map(|i| if left { px(x0 + i, y) } else { px(x1 - 1 - i, y) }).collect();
            border(&row, rgb)
        }).min().unwrap_or(0) as u32
    };
    let mv = (h / 64).clamp(4, 32);
    let vert = |top: bool| -> u32 {
        [x0 + pw / 4, x0 + pw / 2, x0 + 3 * pw / 4].iter().filter_map(|&x| {
            let col: Vec<[u8; 4]> = (0..mv).map(|i| if top { px(x, i) } else { px(x, h - 1 - i) }).collect();
            border(&col, rgb)
        }).min().unwrap_or(0) as u32
    };
    Some((rgb, x0 + side(true), x1 - side(false), vert(true), h - vert(false)))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn img(border_px: u32, odd_corner: bool) -> Vec<u8> {
        let (w, h) = (80u32, 60u32);
        let mut v = vec![0u8; (w * h * 4) as usize];
        for y in 0..h { for x in 10..70 {
            let dark = x < 10 + border_px;
            let c = if dark { [20, 20, 20, 255] } else if odd_corner && x > 60 && y < 10 { [200, 0, 0, 255] } else { [250, 250, 250, 255] };
            v[((y * w + x) * 4) as usize..][..4].copy_from_slice(&c);
        } }
        v
    }
    #[test]
    fn fills() {
        let (rgb, l, r, _, _) = analyse(&img(0, false), 80, 60, 10, 70).unwrap();
        assert!((rgb[0] - 250.0 / 255.0).abs() < 1e-3);
        assert_eq!((l, r), (10, 70));
        let (_, l, _, _, _) = analyse(&img(2, false), 80, 60, 10, 70).unwrap();
        assert_eq!(l, 12);
        assert!(analyse(&img(0, true), 80, 60, 10, 70).is_none());
    }
}
