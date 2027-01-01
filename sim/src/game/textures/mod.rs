//! The textures of a level. While a level is read, its pictures are put aside (`store`), and its models and animations tell what each is used
//! for (`uses`). At the end every picture becomes one OpenGL texture for each way it is mixed with what lies behind it (`loading`), in the
//! colours of the PC version (`converting`, `brightness`).
//!
//! The original can also draw without OpenGL, in 256 colours or with Direct3D; the port always starts it with OpenGL. What the original does
//! only without OpenGL is left out in this folder, except for a few numbers it sets in any case.
use super::object::view;
use super::picture::screen::{OPENGL, RENDERER};
use crate::mem::Mem;

pub mod brightness;
pub mod converting;
pub mod loading;
pub mod palette_tool;
pub mod picture;
pub mod store;
pub mod uses;
mod wide_floats;

/// How a texture is mixed with what lies behind it: the four ways of the PlayStation, and not at all. The order is that of the numbers in
/// the level's data.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Look {
    /// half of each
    Half,
    /// both together
    Sum,
    /// taken away from what lies behind
    Difference,
    /// a quarter of the texture on top
    Quarter,
    Solid,
}

impl Look {
    const ALL: [Look; 5] = [Look::Half, Look::Sum, Look::Difference, Look::Quarter, Look::Solid];

    fn number(self) -> i16 {
        self as i16
    }

    /// Its place in `Texture::uses`.
    fn bit(self) -> u32 {
        1 << self as u32
    }

    fn from_number(number: i16) -> Option<Look> {
        Look::ALL.into_iter().find(|l| l.number() == number)
    }
}

/// Another bit of `Texture::uses`: the uses of other textures count for this one, too (`uses::share`).
const SHARES: u32 = 0x20;

/// Bits of `Texture::marks`; if there are none, all of the texture is solid and it is sent without its fourth number.
mod mark {
    /// has places that are not drawn at all
    pub const HOLES: u8 = 1;
    /// is mixed with what lies behind it
    pub const MIXED: u8 = 2;
}

view! {
    /// What is known about a texture. Its number is its place in the table and its name for OpenGL.
    Texture {
        /// see `mark`
        marks, set_marks: u8 at 0x09;
        /// see `Look`. Until the textures are made it is something else: the next texture whose uses count for this one, 0 after the last.
        look, set_look: i16 at 0x12;
        /// the ways it is used in, see `Look::bit`
        uses, set_uses: u32 at 0x24;
        /// where it lies without OpenGL
        size, set_size: u32 at 0x28;
        address, set_address: u32 at 0x2c;
    }
}

impl Texture {
    const TABLE: u32 = 0x52fd60;
    const SIZE: u32 = 0x30;
    const COUNT: u32 = 2000;
    /// The textures of the four looks a picture has beside being solid.
    const VARIANTS: u32 = 0x14;
    /// The number of the picture of a loading screen. The numbers below it, downwards, go to the second and further looks; the levels' own
    /// numbers end at 644.
    const LARGE: u32 = 0x7cb;

    fn numbered(number: u32) -> Texture {
        Texture(Texture::TABLE.wrapping_add(number.wrapping_mul(Texture::SIZE)))
    }

    fn all() -> impl Iterator<Item = Texture> {
        (0..Texture::COUNT).map(Texture::numbered)
    }

    fn set_variant(self, m: &mut Mem, look: Look, number: u32) {
        m.set_u32(self.0 + Texture::VARIANTS + 4 * look as u32, number);
    }
}

/// The textures OpenGL has, in the order in which they were made.
const LOADED: u32 = 0x549080;
const LOADED_COUNT: u32 = 0x4b1c8c;
/// The highest number among them; the drawing goes through all textures up to it.
const HIGHEST: u32 = 0x4b1c90;
/// How many have marks, and how many have holes.
const MARKED_COUNT: u32 = 0x4b1c94;
const HOLED_COUNT: u32 = 0x4b1c98;

/// Without OpenGL: the texture that was put into each of the two pools last. The second pool is for the large ones.
const LAST_IN_POOL: u32 = 0x4b1c9c;
const LAST_LARGE: u32 = 0x4b1ca0;
const LARGE_POOL: u32 = 0x4b1cac;

/// The next large texture goes to the beginning of its pool.
fn empty_large_pool(m: &mut Mem) {
    let pool = m.u32(LARGE_POOL);
    let large = Texture::numbered(Texture::LARGE);
    large.set_size(m, 0);
    large.set_address(m, pool);
    m.set_u32(LAST_LARGE, Texture::LARGE);
}

fn needs_opengl(m: &Mem) {
    assert_eq!(m.u32(RENDERER), OPENGL, "textures without OpenGL are not in the port");
}

/// The functions of OpenGL that are called here, by the places where the game keeps their addresses.
mod gl {
    pub const ENABLE: u32 = 0x7c632c;
    pub const BIND_TEXTURE: u32 = 0x7c6368;
    pub const TEXTURE_IMAGE: u32 = 0x7c90cc;
    pub const DELETE_TEXTURES: u32 = 0x7c6574;
    pub const LAST_ERROR: u32 = 0x7c6614;
    pub const FLAT_TEXTURE: u32 = 0xde1;
}
