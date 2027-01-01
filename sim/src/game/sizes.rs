//! The sizes the picture can have.
use super::script::fields::Mode;
use crate::mem::Mem;

/// The settings: what kind of card there is, and whether the picture fills the screen.
const CARD: u32 = 0x9ca82c;
const FULLSCREEN: u32 = 0x9ca838;
const ONLY_FULLSCREEN: i32 = 2;

/// The three lists of sizes, eight in each. The one for a card without windows ends earlier.
const FOR_SCREEN: u32 = 0x467410;
const FOR_WINDOW: u32 = 0x467470;
const FOR_CARD_WITHOUT_WINDOWS: u32 = 0x4674d0;
/// Which of them the menu uses.
const LIST: u32 = 0x7c62a0;

/// Chooses the list for the settings and marks the sizes in it that the screen can show with 16 bits a dot. A mark is never taken back.
pub fn mark_usable(m: &mut Mem) {
    /// What the screen can do, as the host has found out: widths, heights and bits a dot. The original looks at the first 64 only.
    const WIDTHS: u32 = 0x7c6890;
    const HEIGHTS: u32 = 0x7c6a90;
    const BITS: u32 = 0x7c6c90;
    const LOOKED_AT: u32 = 64;

    let list = if m.i32(CARD) == ONLY_FULLSCREEN {
        FOR_CARD_WITHOUT_WINDOWS
    } else if m.i32(FULLSCREEN) != 0 {
        FOR_SCREEN
    } else {
        FOR_WINDOW
    };
    m.set_u32(LIST, list);
    for at in (0..LOOKED_AT).map(|i| 4 * i) {
        if m.i32(BITS + at) != 16 {
            continue;
        }
        let (width, height) = (m.i32(WIDTHS + at), m.i32(HEIGHTS + at));
        for n in 0..Mode::COUNT {
            let mode = Mode::number(m, n);
            if mode.width(m) == width && mode.height(m) == height {
                mode.set_usable(m, 1);
            }
        }
    }
}
