//! The look of one launcher build as data: names, colours, which of the player's own game textures are used where, the
//! room behind the menus and the layout. One launcher code base serves several games, so a build for
//! another game brings its own `Theme` and own-drawn stand-ins (own.rs), not changed screens.
//! Units: the layout is 1280 x 720 and scales with the window (gfx.rs); the room is in metres.

pub type Rgb = (u8, u8, u8);

/// an own-drawn stand-in for a game texture: what the launcher shows before a disc is chosen (own.rs)
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Own { Wall, Floor, Boards, Ceiling, Crate, CrateUp, Lid, Red }

/// a texture of the game's title pack: its place in the pack's texture list (from 1), its size as a check
pub struct Tim { pub at: usize, pub w: u32, pub h: u32 }
pub struct RoomTex { pub tim: Tim, pub own: Own }

/// a crate: left / bottom / near corner and edge length; the texture of its sides
pub struct Crate { pub x: f32, pub y: f32, pub z: f32, pub s: f32, pub tex: usize }
/// a shaft of light: a convex quad in layout units (from far above, for windows taller than 16:9)
pub type Beam = [(f32, f32); 4];

pub struct Room {
    pub half_w: f32, pub height: f32, pub back: f32,
    /// the eye: height above the floor and distance before z = 0
    pub eye: (f32, f32),
    /// focal length and horizon in layout units
    pub focal: f32, pub horizon: f32,
    pub tex: &'static [RoomTex],
    /// indices into `tex`
    pub floor: usize, pub wall: usize, pub ceiling: usize, pub lid: usize,
    pub crates: &'static [Crate],
    pub beams: &'static [Beam],
    pub beam: (Rgb, f32),
}

/// the menu panel: the pack's left and middle piece (the right one is the left mirrored); `open_w` / `open_h` = columns
/// and rows added in the plain spans at `col` / `row`
pub struct Panel { pub left: Tim, pub middle: Tim, pub open_w: usize, pub open_h: usize, pub col: usize, pub row: usize, pub k: f32, pub x: f32, pub y: f32, pub alpha: u8, pub fill: Rgb }

/// the game's font: the first of its letter textures (one per glyph, in order)
pub struct GameFont { pub first: usize, pub glyphs: usize }

/// a disc edition: the store id (manifest.rs), its short name and its languages
pub struct Edition { pub id: &'static str, pub short: &'static str, pub languages: &'static str }

pub struct Colours { pub text: Rgb, pub sel: Rgb, pub done: Rgb, pub dim: Rgb, pub bad: Rgb, pub small: Rgb, pub warn: Rgb }

pub struct Theme {
    pub app: &'static str,
    /// how the player opens these screens again
    pub setup: &'static str,
    /// the game's title in texts ({game})
    pub game: &'static str,
    pub pack: &'static str,
    pub exe: &'static str,
    pub logo: (Tim, Tim),
    /// the progress icon
    pub icon: Tim,
    pub font: GameFont,
    pub panel: Panel,
    pub room: Room,
    pub colours: Colours,
    pub editions: &'static [Edition],
    /// the selected word blinks as in the game: lit and unlit time in seconds
    pub blink: (f32, f32),
}

const fn t(at: usize, w: u32, h: u32) -> Tim { Tim { at, w, h } }
const fn rt(at: usize, s: u32, own: Own) -> RoomTex { RoomTex { tim: t(at, s, s), own } }
const fn c(x: f32, y: f32, z: f32, s: f32, tex: usize) -> Crate { Crate { x, y, z, s, tex } }

/// Bugs Bunny: Lost in Time: the warehouse of its title screen and the plaque of its title menu
pub static THEME: Theme = Theme {
    app: "reNowhere",
    setup: "renowhere --setup",
    game: "Bugs Bunny: Lost in Time",
    pack: "bze/title.bze",
    exe: "bin/bugs.exe",
    logo: (t(14, 512, 128), t(15, 512, 128)),
    icon: t(140, 32, 16),
    font: GameFont { first: 32, glyphs: 130 },
    panel: Panel { left: t(16, 128, 128), middle: t(17, 128, 128), open_w: 16, open_h: 32, col: 60, row: 104, k: 2.5, x: 120.0, y: 204.0, alpha: 228, fill: (0, 0, 13) },
    room: Room {
        half_w: 4.9, height: 5.2, back: 8.5, eye: (1.75, 1.2), focal: 700.0, horizon: 330.0,
        tex: &[rt(1, 64, Own::Floor), rt(2, 32, Own::Wall), rt(3, 64, Own::Lid), rt(6, 64, Own::Ceiling), rt(7, 64, Own::Boards), rt(8, 64, Own::Boards),
               rt(9, 64, Own::CrateUp), rt(10, 64, Own::Boards), rt(11, 64, Own::Crate), rt(20, 32, Own::Red)],
        floor: 0, wall: 1, ceiling: 3, lid: 2,
        crates: &[c(-4.7, 0.0, 5.6, 1.9, 3), c(-4.5, 1.9, 5.8, 1.5, 8), c(-2.6, 0.0, 6.6, 1.25, 7), c(-2.5, 1.25, 6.7, 0.95, 5), c(3.0, 0.0, 5.4, 1.6, 6),
                  c(3.2, 1.6, 5.6, 1.35, 8), c(1.6, 0.0, 6.6, 1.2, 4), c(-3.9, 0.0, 3.6, 0.62, 9), c(3.45, 0.0, 3.5, 0.62, 9)],
        beams: &[[(182.0, -400.0), (301.0, -400.0), (560.0, 470.0), (330.0, 470.0)], [(1130.0, -400.0), (1222.0, -400.0), (1020.0, 480.0), (800.0, 480.0)],
                 [(1247.0, -400.0), (1268.0, -400.0), (1190.0, 420.0), (1110.0, 420.0)]],
        beam: ((200, 180, 20), 0.18),
    },
    colours: Colours { text: (255, 255, 255), sel: (255, 255, 0), done: (0, 255, 0), dim: (135, 135, 150), bad: (255, 80, 60), small: (205, 197, 197), warn: (226, 180, 82) },
    editions: &[Edition { id: "us16", short: "PC CD 1999, US 1.6", languages: "English, Français, Español" },
                Edition { id: "eu10", short: "PC CD 1999, EU 1.0", languages: "English, Français, Deutsch, Español, Italiano, Nederlands" }],
    // the title script shows the lit word 9 steps and the unlit one 11, at 30 steps per second
    blink: (0.3, 0.367),
};
