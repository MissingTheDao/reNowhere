//! The colours of the PC version. The PlayStation's pictures look too dark on a computer's screen, so every colour of a list of colours goes through
//! two tables, and after that its shade can be changed by the settings.
use super::super::picture::card::rule;
use super::super::World;
use super::converting::{COLOURS, COLOUR_COUNT, COLOUR_SIZE};
use super::wide_floats::{arc_cosine, ratio_of_cosines};
use crate::mem::Mem;

/// Makes dark colours lighter.
pub const LIGHTER: u32 = 0x4b5b40;
/// A straight line from the settings: times `CONTRAST`, plus `BRIGHTNESS`.
pub const LINE: u32 = 0x4d5d40;
const LEVELS: u32 = 256;

/// In the settings, but no menu changes them. As the original writes them they change nothing: 1 for the factors, else 0.
mod setting {
    pub const CONTRAST: u32 = 0x9ca890;
    pub const BRIGHTNESS: u32 = 0x9ca898;
    /// in degrees
    pub const TURN_HUE: u32 = 0x9ca878;
    pub const STRENGTH: u32 = 0x9ca880;
    pub const LIGHT: u32 = 0x9ca888;
}

/// Do the colours of textures change at all? The port has them as on the PlayStation if the player wants that.
pub fn is_on(w: &mut World) -> bool {
    w.m.i32(rule::BRIGHTNESS) != 0 && w.out.pc_grade(w.m) != 0
}

/// Works out the two tables.
pub fn set_tables(m: &mut Mem) {
    let (offset, factor) = (m.u8(setting::BRIGHTNESS) as i8 as f64, m.f64(setting::CONTRAST));
    set_line(m, offset, factor);
    for level in 0..LEVELS {
        m.set_u8(LIGHTER + level, lighter(level));
    }
}

/// 256 times the power 5/6 of level/256, rounded down. That is the largest number whose sixth power is below 256 times the fifth power of the
/// level. "Below", not "equal": 5/6 as a floating point number is a bit too large, which counts for level 4.
fn lighter(level: u32) -> u8 {
    let limit = (level as u64).pow(5) * 256;
    (0..=255u8).rev().find(|n| (*n as u64).pow(6) < limit).unwrap_or(0)
}

pub fn set_line(m: &mut Mem, offset: f64, factor: f64) {
    for level in 0..LEVELS {
        let v = (level as f64 * factor + offset) as i64 as i32;
        m.set_u8(LINE + level, v.clamp(0, 255) as u8);
    }
}

pub fn through_tables(m: &Mem, level: u8) -> u8 {
    m.u8(LINE + m.u8(LIGHTER + level as u32) as u32)
}

/// Changes the shades of the list of colours by the settings.
pub fn set_by_settings(m: &mut Mem) {
    /// where the original keeps the shades meanwhile
    const SHADES: u32 = 0x547460;
    const SHADE_SIZE: u32 = 0x18;
    for k in 0..m.i32(COLOUR_COUNT).max(0) as u32 {
        let colour = COLOURS + COLOUR_SIZE * k;
        let shade = Shade::of([0, 1, 2].map(|c| m.u8(colour + c) as f64 * (1.0 / 255.0))).by_settings(m);
        for (c, v) in (0..).zip([shade.hue, shade.strength, shade.light]) {
            m.set_f64(SHADES + SHADE_SIZE * k + 8 * c, v);
        }
        // Rounded down, and the numbers for the angles are not exact: even if the settings change nothing, nearly every colour comes out with at
        // least one of its three parts one level darker than it was.
        for (c, v) in (0..).zip(shade.colour()) {
            m.set_u8(colour + c, (v * 255.0) as u8);
        }
    }
}

/// A colour by its hue (red 0, green 120, blue 240 degrees), by how strong it is (0 = grey), and by how light. The last two and the parts of a colour
/// go from 0 to 1.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Shade {
    pub hue: f64,
    pub strength: f64,
    pub light: f64,
}

const THIRD: f64 = 0.3333333333333333;

impl Shade {
    pub fn of([r, g, b]: [f64; 3]) -> Shade {
        const DEGREES: f64 = 57.29577951;
        let sum = b + g + r;
        let light = sum * THIRD;
        if r == g && g == b {
            return Shade { hue: 0.0, strength: 0.0, light };
        }
        let cosine = (r - g * 0.5 - b * 0.5) / ((r - g) * (r - g) + (r - b) * (g - b)).sqrt();
        let from_red = arc_cosine(cosine.clamp(-1.0, 1.0), DEGREES);
        Shade {
            hue: if g < b { 360.0 - from_red } else { from_red },
            strength: (1.0 - 3.0 / sum * r.min(g).min(b)).min(1.0),
            light: light.min(1.0),
        }
    }

    /// Changed by the settings.
    pub fn by_settings(self, m: &Mem) -> Shade {
        let hue = self.hue + m.f64(setting::TURN_HUE);
        Shade {
            hue: if hue > 360.0 { hue - 360.0 } else { hue },
            strength: (self.strength * m.f64(setting::STRENGTH)).min(1.0),
            light: (self.light * m.f64(setting::LIGHT)).min(1.0),
        }
    }

    /// Red, green and blue.
    pub fn colour(self) -> [f64; 3] {
        /// two numbers for the same: the original is less exact between red and green
        const RADIANS_FROM_RED: f64 = 0.01745329238474369;
        const RADIANS: f64 = 0.017453293;
        let Shade { hue, strength, light } = self;
        if light == 0.0 {
            return [0.0; 3];
        }
        if strength == 0.0 {
            return [light; 3];
        }
        let hue = if hue < 0.0 { hue + 360.0 } else { hue };
        let sum = light * 3.0;
        // Of the three colours the one across the circle is the weakest, the one the hue is counted from follows by a formula, and the next one
        // gets the rest.
        let weakest = (1.0 - strength) * THIRD;
        let first = |angle: f64, radians: f64| (ratio_of_cosines(angle * radians, strength, (60.0 - angle) * radians) + 1.0) * THIRD;
        let [r, g, b] = if hue <= 120.0 {
            let red = first(hue, RADIANS_FROM_RED);
            [red, 1.0 - red - weakest, weakest]
        } else if hue <= 240.0 {
            let green = first(hue - 120.0, RADIANS);
            [weakest, green, 1.0 - weakest - green]
        } else {
            let blue = first(hue - 240.0, RADIANS);
            [1.0 - weakest - blue, weakest, blue]
        };
        [r, g, b].map(|part| (part * sum).clamp(0.0, 1.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lighter_levels() {
        assert_eq!([0, 1, 4, 64, 128, 255].map(lighter), [0, 2, 7, 80, 143, 255]);
    }

    #[test]
    fn shades_of_pure_colours() {
        for (colour, hue) in [([1.0, 0.0, 0.0], 0.0), ([0.0, 1.0, 0.0], 120.0), ([0.0, 0.0, 1.0], 240.0)] {
            let shade = Shade::of(colour);
            assert!((shade.hue - hue).abs() < 1e-6 && shade.strength == 1.0, "{shade:?}");
            assert!(shade.colour().iter().zip(colour).all(|(a, b)| (a - b).abs() < 1e-6), "{shade:?}");
        }
        assert_eq!(Shade::of([0.5; 3]).colour(), [0.5; 3]);
    }
}
