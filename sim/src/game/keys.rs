//! Names of keys and of a stick's buttons, for the screens where the player chooses them.
use super::object::view;
use super::World;
use crate::helpers::c_sprintf1;
use crate::mem::Mem;

view! {
    /// One key the game has a name for. The name fills the first 32 bytes.
    Key {
        code, set_code: i32 at 0x20;
    }
}

const KEYS: u32 = 0x45e030;
const KEY_SIZE: usize = 0x24;
/// The code behind the last key.
const END: i32 = -1;

/// The entry of a key by its code. None: the game has no name for it.
pub fn find_key(m: &Mem, code: i32) -> Option<Key> {
    (KEYS..).step_by(KEY_SIZE).map(Key).take_while(|key| key.code(m) != END).find(|key| key.code(m) == code)
}

/// What `stick_button` answers without a stick, and with one that has no button pressed.
const NO_STICK: i32 = 0xff;
const NO_BUTTON: i32 = 0xfe;

/// The first button of the stick that is pressed.
pub fn stick_button(w: &mut World) -> i32 {
    const X: u32 = 0x4b1860;
    const Y: u32 = 0x4b1864;
    const BUTTONS: u32 = 0x4b1878;
    if w.out.joy_poll(w.m, X, Y, BUTTONS) == 0 {
        return NO_STICK;
    }
    let buttons = w.m.u32(BUTTONS);
    (0..16).find(|&n| buttons & (1u32 << n) != 0).unwrap_or(NO_BUTTON)
}

/// Writes the name of a button of the stick and gives its place. None: there is no such button. The number after the last button gets a
/// name, too, as in the original.
pub fn name_stick_button(m: &mut Mem, button: i32) -> Option<u32> {
    const NAME: u32 = 0x9ca740;
    /// "BUTTON%i"
    const NUMBERED: u32 = 0x45f26c;
    /// "NULL"
    const WITHOUT_STICK: u32 = 0x45f264;
    /// one space
    const EMPTY: u32 = 0x45f260;
    match button {
        0..=16 => {
            c_sprintf1(m, NAME, NUMBERED, button);
        }
        NO_STICK => m.move_bytes(NAME, WITHOUT_STICK, 5),
        NO_BUTTON => m.move_bytes(NAME, EMPTY, 2),
        _ => return None,
    }
    Some(NAME)
}
