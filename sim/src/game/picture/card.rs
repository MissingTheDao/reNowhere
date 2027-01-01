//! What the graphics cards of 1999 needed: the last step when the window and the renderer are set up. The host answers with the name of a card,
//! and the textures are drawn as they were on that one.
use super::super::World;
use super::screen::{OPENGL, RENDERER};
use crate::mem::Mem;

/// Cards with a rule of their own.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Card {
    Voodoo,
    Rendition,
    Nec,
    Nvidia,
    Ati,
    /// an OpenGL that draws with Direct3D
    OverDirect3d,
    Other,
    /// one of the renderers without OpenGL
    WithoutOpengl,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Name {
    Maker,
    Card,
}

/// Where in the program the words lie that a name is searched for, and what they tell. The last that is found counts.
const WORDS: [(Name, u32, Card); 12] = [
    (Name::Maker, 0x4ac088, Card::Voodoo),
    (Name::Card, 0x4ac088, Card::Voodoo),
    (Name::Maker, 0x4ac084, Card::Nec),
    (Name::Card, 0x4ac084, Card::Nec),
    (Name::Maker, 0x4ac078, Card::Rendition),
    (Name::Card, 0x4ac078, Card::Rendition),
    // ATI, and for the card RAGE PRO
    (Name::Maker, 0x4ac074, Card::Ati),
    (Name::Card, 0x4ac068, Card::Ati),
    // NVIDIA and RIVA
    (Name::Maker, 0x4ac060, Card::Nvidia),
    (Name::Card, 0x4ac058, Card::Nvidia),
    // Real3D has no rule of its own
    (Name::Maker, 0x4ac050, Card::Other),
    (Name::Card, 0x4ac044, Card::OverDirect3d),
];

/// The numbers the drawing and the loading of textures ask.
pub(in crate::game) mod rule {
    pub const LARGEST_TEXTURE: u32 = 0x4ac024;
    pub const ONLY_SQUARE: u32 = 0x4b1ccc;
    /// smaller copies of a texture for the distance; no card gets them
    pub const SMALLER_COPIES: u32 = 0x4b1cc8;
    /// textures keep their list of colours: in use, possible at all, and one list for all
    pub const COLOUR_LISTS: u32 = 0x4b1cc0;
    pub const COLOUR_LISTS_POSSIBLE: u32 = 0x4b1cc4;
    pub const ONE_COLOUR_LIST: u32 = 0x4b1cd0;
    /// the colours go through the table for the brightness
    pub const BRIGHTNESS: u32 = 0x4ac034;
    /// see-through faces are mixed by their colour alone, not by how much of them is left
    pub const BY_COLOUR_ALONE: u32 = 0x4ac030;
    pub const MIX_NEW: u32 = 0x4ac028;
    pub const MIX_OLD: u32 = 0x4ac02c;
    /// how much is left of a face, for its four looks
    pub const LOOKS: u32 = 0x467730;
}

/// A texture is used from the first number to the second, so that its other side does not show at an edge.
type Range = (f32, f32);
const ALL: Range = (0.0, 1.0);
const NEARLY_ALL: Range = (0.01, 0.99);
/// four and a half dots of 256 away from the edge
const INNER: Range = (0.017647, 0.982353);

impl Card {
    /// Across and down.
    fn ranges(self) -> [Range; 2] {
        match self {
            Card::WithoutOpengl => [ALL, ALL],
            Card::Rendition | Card::Nec | Card::OverDirect3d => [NEARLY_ALL, INNER],
            Card::Ati => [INNER, INNER],
            Card::Voodoo | Card::Nvidia | Card::Other => [NEARLY_ALL, NEARLY_ALL],
        }
    }
}

/// Finds out which card it is and sets everything that depends on it.
pub fn set_up(w: &mut World) {
    let renderer = w.m.u32(RENDERER);
    let card = if renderer & OPENGL != 0 {
        for at in [rule::COLOUR_LISTS_POSSIBLE, rule::ONE_COLOUR_LIST] {
            w.m.set_i32(at, 0);
        }
        w.m.set_i32(rule::BRIGHTNESS, 1);
        repeat_and_smooth(w);
        ask_name(w)
    } else if renderer < OPENGL {
        w.m.set_i32(rule::BRIGHTNESS, 1);
        Card::WithoutOpengl
    } else {
        Card::Other
    };

    let lists = card == Card::WithoutOpengl && may_use_colour_lists(w.m);
    let is_voodoo = card == Card::Voodoo;
    let by_colour_alone = card == Card::OverDirect3d;
    for (at, v) in [
        (rule::COLOUR_LISTS, lists as i32),
        (rule::LARGEST_TEXTURE, if is_voodoo { 256 } else { 512 }),
        (rule::ONLY_SQUARE, is_voodoo as i32),
        (rule::SMALLER_COPIES, 0),
        (rule::BY_COLOUR_ALONE, by_colour_alone as i32),
    ] {
        w.m.set_i32(at, v);
    }
    narrow_textures(w.m, card.ranges());
    set_mixing(w.m, by_colour_alone);
}

/// How OpenGL is to use textures: they repeat, and between two dots it goes over smoothly.
pub(in crate::game) fn repeat_and_smooth(w: &mut World) {
    const TEXTURE_PARAMETER: u32 = 0x7c62c0;
    const FLAT_TEXTURE: u32 = 0xde1;
    const REPEAT: f32 = 10497.0;
    const SMOOTH: f32 = 9729.0;
    for (what, how) in [(0x2802, REPEAT), (0x2803, REPEAT), (0x2801, SMOOTH), (0x2800, SMOOTH)] {
        crate::kinds::indirect(w.m, w.sim, w.out, TEXTURE_PARAMETER, &[FLAT_TEXTURE, what, how.to_bits()]);
    }
}

fn ask_name(w: &mut World) -> Card {
    const GET_NAME: u32 = 0x7c6304;
    const MAKER: u32 = 0x1f00;
    const CARD: u32 = 0x1f01;
    let maker = crate::kinds::indirect(w.m, w.sim, w.out, GET_NAME, &[MAKER]);
    let name = crate::kinds::indirect(w.m, w.sim, w.out, GET_NAME, &[CARD]);
    let mut card = Card::Other;
    if maker != 0 && name != 0 {
        for (which, word, told) in WORDS {
            let text = if which == Name::Maker { maker } else { name };
            if w.out.str_str(w.m, text, word) != 0 {
                card = told;
            }
        }
    }
    card
}

/// Without OpenGL: do textures keep their lists of colours? The first renderer always can; for the second it counts what was found out
/// before, and the depth of the screen.
fn may_use_colour_lists(m: &mut Mem) -> bool {
    const CHOSEN_RENDERER: u32 = 0x9ca824;
    const SCREEN_DEPTH: u32 = 0x9ca876;
    if m.i32(CHOSEN_RENDERER) == 0 {
        m.set_i32(rule::COLOUR_LISTS_POSSIBLE, 1);
        m.set_i32(rule::ONE_COLOUR_LIST, 1);
        return true;
    }
    let in_use = m.i32(rule::COLOUR_LISTS) != 0 || m.u8(SCREEN_DEPTH) == 8;
    in_use && m.i32(rule::COLOUR_LISTS_POSSIBLE) != 0
}

/// Cuts the two tables that turn a place in a texture into the drawing's numbers. They only ever get narrower: a second set-up with another
/// card does not give back what the first took.
fn narrow_textures(m: &mut Mem, ranges: [Range; 2]) {
    const ACROSS: u32 = 0x467f50;
    const DOWN: u32 = 0x468350;
    const PLACES: u32 = 256;
    for (table, (first, last)) in [ACROSS, DOWN].into_iter().zip(ranges) {
        for at in (0..PLACES).map(|i| table + 4 * i) {
            let v = m.f32(at);
            m.set_f32(at, v.clamp(first, last));
        }
    }
}

/// How a see-through face goes together with what is behind it.
fn set_mixing(m: &mut Mem, by_colour_alone: bool) {
    const ONE: i32 = 1;
    const COLOUR_OF_NEW: i32 = 0x300;
    const LEFT_OF_NEW: i32 = 0x302;
    const REST: i32 = 0x303;
    let (new, old) = if by_colour_alone { (ONE, COLOUR_OF_NEW) } else { (LEFT_OF_NEW, REST) };
    if by_colour_alone {
        for look in 0..4 {
            m.set_f32(rule::LOOKS + 4 * look, 0.5);
        }
    }
    m.set_i32(rule::MIX_OLD, old);
    m.set_i32(rule::MIX_NEW, new);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_only_gets_narrower() {
        let mut m = Mem::default();
        m.add(0x467000, vec![0; 0x2000]);
        for i in 0..256 {
            for table in [0x467f50, 0x468350] {
                m.set_f32(table + 4 * i, i as f32 / 255.0);
            }
        }
        let ends = |m: &Mem| [0x467f50, 0x46834c, 0x468350, 0x46874c].map(|a| m.f32(a));
        narrow_textures(&mut m, Card::Nec.ranges());
        assert_eq!(ends(&m), [0.01, 0.99, 0.017647, 0.982353]);
        assert_eq!(m.f32(0x467f50 + 4 * 128), 128.0 / 255.0);
        narrow_textures(&mut m, Card::WithoutOpengl.ranges());
        assert_eq!(ends(&m), [0.01, 0.99, 0.017647, 0.982353]);
    }
}
