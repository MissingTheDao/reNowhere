//! The title's logo, sharp and in the game's language. The game has one small texture of it, 512 by 128 points and in English, whatever language is
//! spoken. The launcher traces the letters from the player's own disc; the pictures lie in the player's data folder, `title-logo`, and nowhere else.
//! Without them, and in the Original preset, the title shows its own texture.
//!
//! A picture has the texture's place and size, but it is wider to the right: the French and the Spanish line are longer than the texture. So its
//! quad has to be widened as well (`Span`).
//!
//! On the screen every point of the picture is one pixel: it is made anew from the large one for the size it has there (`Place`, `shrunk`).
use sim::features::{on, Feature};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// The logo as the game uploads it: with the PC's colours, and with the PlayStation's.
const LOGO: [u64; 2] = [0x577e2ba72124cdfd, 0x121e2f5b1e935098];
/// A soft grey shape behind it. It has the outline of the English logo.
const SHAPE: u64 = 0xede588ae6a0bb30d;
const TEXTURE: (u32, u32) = (512, 128);
/// Points of a picture, in points of the texture.
const PICTURE: (u32, u32) = (544, 128);
/// Pixels for four points: for screens as high as 1080 lines, and for higher ones.
const SIZES: [u32; 2] = [9, 12];
const HIGH_SCREEN: u32 = 1200;

/// What a texture is to us.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part {
    Logo,
    Shape,
}

pub fn part(w: u32, h: u32, hash: impl FnOnce() -> u64) -> Option<Part> {
    if (w, h) != TEXTURE {
        return None;
    }
    match hash() {
        SHAPE => Some(Part::Shape),
        k if LOGO.contains(&k) => Some(Part::Logo),
        _ => None,
    }
}

/// The name of the logo's language for a number of the game's. There is no Italian logo: the Italian game shows the English one.
fn language(number: u8) -> &'static str {
    match number {
        1 => "fr",
        2 => "de",
        3 => "es",
        5 => "nl",
        _ => "en",
    }
}

fn size(k: u32) -> (u32, u32) {
    (PICTURE.0 * k / 4, PICTURE.1 * k / 4)
}

/// The picture for this language and screen, bottom row first as the game uploads its textures.
fn load(folder: &Path, number: u8, screen_height: u32) -> Option<(u32, u32, Vec<u8>)> {
    let (w, h) = size(SIZES[(screen_height > HIGH_SCREEN) as usize]);
    let top_first = std::fs::read(folder.join(format!("logo-{}-{w}x{h}.rgba", language(number)))).ok()?;
    if top_first.len() != (w * h * 4) as usize {
        return None;
    }
    let rows: Vec<&[u8]> = top_first.chunks((w * 4) as usize).rev().collect();
    Some((w, h, rows.concat()))
}

fn folder() -> Option<PathBuf> {
    if cfg!(test) {
        return None; // a test must not depend on what is installed here
    }
    Some(crate::settings::saves_dir()?.parent()?.join("title-logo"))
}

/// This upload is one of our pictures of the logo.
pub fn is_picture(w: u32, h: u32) -> bool {
    SIZES.iter().any(|&k| size(k) == (w, h))
}

/// The large picture, from which the one for the screen is made. Bottom row first.
pub struct Master {
    size: (u32, u32),
    rgba: Vec<u8>,
}

static MASTER: Mutex<Option<Arc<Master>>> = Mutex::new(None);

pub fn master() -> Option<Arc<Master>> {
    MASTER.lock().unwrap().clone()
}

/// The picture for `size` pixels: each is the mean of the area it covers in the large one. The colours count as much as they are seen, or the
/// invisible points beside an outline would darken it.
pub fn shrunk(master: &Master, size: (u32, u32)) -> Vec<u8> {
    /// For each pixel the points it covers, each with its share.
    fn shares(from: u32, to: u32) -> Vec<Vec<(usize, f32)>> {
        let step = from as f64 / to as f64;
        let points = |i: u32| {
            let (a, b) = (i as f64 * step, (i + 1) as f64 * step);
            let covered = |k: u32| ((k + 1) as f64).min(b) - (k as f64).max(a);
            (a as u32..(b.ceil() as u32).min(from)).map(|k| (k as usize, (covered(k).max(0.0) / step) as f32)).collect()
        };
        (0..to).map(points).collect()
    }
    let (w, h) = (master.size.0 as usize, master.size.1 as usize);
    let (across, down) = (shares(master.size.0, size.0), shares(master.size.1, size.1));
    let seen: Vec<[f32; 4]> = master.rgba.chunks_exact(4).map(|p| { let a = p[3] as f32 / 255.0; [p[0] as f32 * a, p[1] as f32 * a, p[2] as f32 * a, a] }).collect();
    let mean = |parts: &[(usize, f32)], at: &dyn Fn(usize) -> [f32; 4]| parts.iter().fold([0.0; 4], |sum, &(k, share)| { let p = at(k); std::array::from_fn(|c| sum[c] + share * p[c]) });
    let rows: Vec<Vec<[f32; 4]>> = (0..h).map(|y| across.iter().map(|parts| mean(parts, &|x| seen[y * w + x])).collect()).collect();
    let mut out = Vec::with_capacity((size.0 * size.1 * 4) as usize);
    for parts in &down {
        for x in 0..size.0 as usize {
            let [r, g, b, a] = mean(parts, &|y| rows[y][x]);
            let colour = |v: f32| if a > 0.0 { (v / a).round().min(255.0) as u8 } else { 0 };
            out.extend([colour(r), colour(g), colour(b), (a * 255.0).round() as u8]);
        }
    }
    out
}

/// Where the whole picture lies on the screen, in pixels: the place of its first point and the way to its last one, along each axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    from: [f64; 2],
    way: [f64; 2],
    /// Its edges run along those of the screen. If not, it keeps its place.
    straight: bool,
}

impl Place {
    /// From corners of the logo, each with its place on the screen and in the picture (0 to 1).
    pub fn of(corners: &[([f64; 2], [f32; 2])]) -> Option<Place> {
        let (mut from, mut way) = ([0.0; 2], [0.0; 2]);
        for i in 0..2 {
            let low = corners.iter().min_by(|a, b| a.1[i].total_cmp(&b.1[i]))?;
            let high = corners.iter().max_by(|a, b| a.1[i].total_cmp(&b.1[i]))?;
            let part = (high.1[i] - low.1[i]) as f64;
            if part < 0.5 { return None; }
            way[i] = (high.0[i] - low.0[i]) / part;
            from[i] = low.0[i] - low.1[i] as f64 * way[i];
        }
        let expected = |uv: [f32; 2], i: usize| from[i] + uv[i] as f64 * way[i];
        let straight = corners.iter().all(|(at, uv)| (0..2).all(|i| (at[i] - expected(*uv, i)).abs() < 0.5));
        Some(Place { from, way, straight })
    }

    /// The size of the picture that fits, at most twice the master's.
    pub fn size(&self) -> (u32, u32) {
        let pixels = |i: usize, most: u32| (self.way[i].abs().round() as u32).clamp(1, most);
        (pixels(0, 2 * size(SIZES[1]).0), pixels(1, 2 * size(SIZES[1]).1))
    }

    /// Where a corner goes so that the picture begins on a whole pixel and each of its points is one.
    pub fn on_pixels(&self, uv: [f32; 2]) -> Option<[f64; 2]> {
        let size = self.size();
        let whole = [size.0 as f64, size.1 as f64];
        self.straight.then(|| std::array::from_fn(|i| self.from[i].round() + uv[i] as f64 * whole[i].copysign(self.way[i])))
    }
}

/// What is shown in the place of this texture; None: the texture itself.
pub fn picture(part: Part) -> Option<(u32, u32, Vec<u8>)> {
    if !on(Feature::ReplacedTextures) {
        return None;
    }
    let number = crate::i18n::lang();
    let height = crate::sdlwin::with(|win| win.size().1).unwrap_or(1080) as u32;
    let logo = load(&folder()?, number, height)?;
    match part {
        Part::Logo => {
            // The largest there is, whatever the screen is now: its size can change while the title is shown.
            let largest = load(&folder()?, number, u32::MAX).unwrap_or_else(|| logo.clone());
            eprintln!("[titlelogo] {}, {} x {}, made from {} x {}", language(number), logo.0, logo.1, largest.0, largest.1);
            *MASTER.lock().unwrap() = Some(Arc::new(Master { size: (largest.0, largest.1), rgba: largest.2 }));
            Some(logo)
        }
        // Behind another language it would stick out.
        Part::Shape if language(number) != "en" => Some((1, 1, vec![0; 4])),
        Part::Shape => None,
    }
}

/// The logo in the level: its left edge, and the way from there to the right one.
///
/// The game shows it in pieces side by side. The places in the texture where they meet are rounded, for each piece in its own way, so a piece alone
/// does not say exactly where it belongs; the places in the level do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    left: [f32; 3],
    way: [f32; 3],
    /// where on the texture these two edges are: the game leaves out a few points on both sides
    on_texture: (f32, f32),
}

impl Span {
    /// From the corners of all its pieces, each with its place in the texture.
    pub fn of(corners: impl Iterator<Item = ([f32; 3], [f32; 2])> + Clone) -> Option<Span> {
        let left = corners.clone().min_by(|a, b| a.1[0].total_cmp(&b.1[0]))?;
        let same_row = corners.filter(|c| (c.1[1] - left.1[1]).abs() < 0.1);
        let right = same_row.max_by(|a, b| a.1[0].total_cmp(&b.1[0]))?;
        let way: [f32; 3] = std::array::from_fn(|i| right.0[i] - left.0[i]);
        (right.1[0] - left.1[0] > 0.5 && way.iter().any(|&w| w != 0.0)).then_some(Span { left: left.0, way, on_texture: (left.1[0], right.1[0]) })
    }

    /// Where a corner of a piece goes so that every point of the wider picture lies where the texture had it, and how far across the picture it is.
    pub fn widen(&self, place: [f32; 3]) -> ([f32; 3], f32) {
        const MORE: f32 = (PICTURE.0 - TEXTURE.0) as f32 / TEXTURE.0 as f32;
        let along: f32 = (0..3).map(|i| (place[i] - self.left[i]) * self.way[i]).sum();
        let (from, to) = self.on_texture;
        let across = from + (to - from) * along / self.way.iter().map(|w| w * w).sum::<f32>();
        (std::array::from_fn(|i| place[i] + self.way[i] / (to - from) * across * MORE), across)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two pieces, 400 wide together, and where they meet the texture's places do not: 0.70 and 0.71.
    #[test]
    fn the_pieces_grow_to_the_right_and_still_meet() {
        let at = |x: f32, y: f32| [x, y, -900.0];
        let left = [(at(-200.0, 0.0), [0.01, 0.9]), (at(80.0, 0.0), [0.70, 0.9]), (at(80.0, 100.0), [0.70, 0.1]), (at(-200.0, 100.0), [0.01, 0.1])];
        let right = [(at(80.0, 0.0), [0.71, 0.9]), (at(200.0, 0.0), [0.99, 0.9]), (at(200.0, 100.0), [0.99, 0.1]), (at(80.0, 100.0), [0.71, 0.1])];
        for order in [[left, right], [right, left]] {
            let span = Span::of(order.iter().flatten().copied()).unwrap();
            // A point of the picture has to lie where the same point of the texture was: 0.98 of the texture are 400 wide here.
            let point = |x: f32| -200.0 + (x / 512.0 - 0.01) * 400.0 / 0.98;
            for corner in [at(-200.0, 100.0), at(80.0, 0.0), at(200.0, 0.0)] {
                let (place, across) = span.widen(corner);
                assert!((place[0] - point(across * 544.0)).abs() < 1e-3, "{corner:?}: {place:?} {across}");
            }
            assert_eq!((span.widen(at(-200.0, 0.0)).1, span.widen(at(200.0, 0.0)).1), (0.01, 0.99));
            // the seam: one place and one point of the picture for both, and no corner moves up or down
            assert_eq!(span.widen(left[1].0), span.widen(right[0].0));
            assert_eq!(span.widen(at(80.0, 100.0)).0[1..], [100.0, -900.0]);
        }
        // half of it is no logo, and nothing is none
        assert_eq!((Span::of(right.into_iter()), Span::of(std::iter::empty())), (None, None));
    }

    #[test]
    fn a_pixel_is_the_mean_of_what_it_covers() {
        // three points to two pixels: one and a half each. The invisible point in the middle has a colour, which must not be seen.
        let row = [[200, 0, 0, 255], [0, 255, 0, 0], [0, 0, 100, 255]].concat();
        let two = shrunk(&Master { size: (3, 1), rgba: row.clone() }, (2, 1));
        assert_eq!(two, [[200, 0, 0, 170], [0, 0, 100, 170]].concat());
        // the same size: the same picture, but for the colour nobody sees
        assert_eq!(shrunk(&Master { size: (3, 1), rgba: row }, (3, 1)), [[200, 0, 0, 255], [0, 0, 0, 0], [0, 0, 100, 255]].concat());
        // thin lines keep their share: every third column white, to two thirds of the width. None is lost, as it was when points were left out
        let lines: Vec<u8> = (0..90 * 60).flat_map(|i| if i % 90 % 3 == 0 { [255; 4] } else { [0, 0, 0, 255] }).collect();
        let less = shrunk(&Master { size: (90, 60), rgba: lines }, (60, 40));
        assert_eq!(less.len(), 60 * 40 * 4);
        let mean = less.chunks(4).map(|p| p[0] as f32).sum::<f32>() / 2400.0;
        assert!((mean - 85.0).abs() < 1.0, "{mean}");
        // larger works, too
        assert_eq!(shrunk(&Master { size: (1, 1), rgba: vec![9, 8, 7, 255] }, (2, 2)), [9, 8, 7, 255].repeat(4));
    }

    #[test]
    fn every_point_becomes_one_pixel() {
        // 800.6 pixels wide from 319.7, 188.3 high; the rows of the picture run up, those of the screen down
        let at = |u: f32, v: f32| ([319.7 + 800.6 * u as f64, 400.2 - 188.3 * v as f64], [u, v]);
        let corners = [at(0.01, 0.1), at(0.7, 0.1), at(0.7, 0.9), at(0.01, 0.9), at(0.99, 0.1), at(0.99, 0.9)];
        let place = Place::of(&corners).unwrap();
        assert_eq!(place.size(), (801, 188));
        for (was, uv) in corners {
            let now = place.on_pixels(uv).unwrap();
            assert!((0..2).all(|i| (now[i] - was[i]).abs() < 1.0), "{was:?} {now:?}");
            // the middle of the pixel is the middle of a point
            let point = (now[0] - 320.0) / 801.0;
            assert!((point - uv[0] as f64).abs() < 1e-9);
        }
        assert_eq!((place.on_pixels([0.0, 0.0]), place.on_pixels([1.0, 1.0])), (Some([320.0, 400.0]), Some([1121.0, 212.0])));
        // tilted: it is made for its size, but stays where it is
        let tilted: Vec<_> = corners.iter().map(|&(p, uv)| ([p[0], p[1] + 0.01 * p[0]], uv)).collect();
        let tilted = Place::of(&tilted).unwrap();
        assert_eq!((tilted.size().0, tilted.on_pixels([0.0, 0.0])), (801, None));
        assert_eq!((Place::of(&[]), Place::of(&corners[..2])), (None, None));
    }

    #[test]
    fn a_picture_is_taken_whole_or_not_at_all() {
        let folder = std::env::temp_dir().join(format!("title-logo-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (w, h) = size(9);
        assert_eq!((w, h, size(12)), (1224, 288, (1632, 384)));
        let mut bytes = vec![0; (w * h * 4) as usize];
        bytes[0] = 7; // top left
        std::fs::write(folder.join("logo-fr-1224x288.rgba"), &bytes).unwrap();
        std::fs::write(folder.join("logo-de-1224x288.rgba"), &bytes[4..]).unwrap();
        let (_, _, fr) = load(&folder, 1, 1080).unwrap();
        assert_eq!(fr[(w * (h - 1) * 4) as usize], 7);
        assert!(load(&folder, 2, 1080).is_none() && load(&folder, 3, 1080).is_none() && load(&folder, 1, 1440).is_none());
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!([0, 1, 2, 3, 4, 5, 9].map(language), ["en", "fr", "de", "es", "en", "nl", "en"]);
    }

    #[test]
    fn only_the_logo_and_its_shape_are_known() {
        assert_eq!(part(512, 128, || LOGO[1]), Some(Part::Logo));
        assert_eq!(part(512, 128, || SHAPE), Some(Part::Shape));
        assert_eq!((part(512, 128, || 1), part(512, 64, || unreachable!())), (None, None));
    }
}
