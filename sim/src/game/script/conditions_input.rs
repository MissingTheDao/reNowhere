//! Questions about buttons and keys, and about texts that wait for an answer.
use super::actions_text;
use super::fields::{fixed, game, saved};
use super::{Script, World};
use crate::mem::Mem;

/// Bits of `fixed::KEYS`.
mod key {
    pub const ENTER: u16 = 1;
    pub const ESCAPE: u16 = 2;
}

/// Bits of the pad as it is.
mod pad {
    pub const CROSS: u16 = 0x40;
    pub const START: u16 = 0x800;
}

/// The four round buttons in the lower half of a byte and the four directions in the upper one.
fn round_and_directions(pad: u16) -> u8 {
    (pad >> 4 & 0xf | pad >> 8 & 0xf0) as u8
}

/// The four shoulder buttons in the lower half of a byte, and in the upper one those in the middle: select, the two sticks and start.
fn shoulders_and_middle(pad: u16) -> u8 {
    (pad & 0xf | pad >> 4 & 0xf0) as u8
}

/// 49, and 81 for the opposite: the button that acts on what Bugs rides was pressed.
pub fn action_button(m: &Mem) -> bool {
    m.u8(game(m) + saved::ACTIONS) & 8 != 0
}

/// 57, and 69 for the opposite: one of the round buttons or directions of the operand is held. Start and the Enter key count as the
/// cross; while speech runs every key does.
pub fn prompt_button(m: &Mem, s: Script) -> bool {
    is_held(m, s.operand(m))
}

/// One of these round buttons or directions is held.
pub fn is_held(m: &Mem, buttons: u8) -> bool {
    let keys = m.u16(fixed::KEYS);
    let mut pad = m.u16(game(m) + saved::PAD);
    if pad & pad::START != 0 || keys & key::ENTER != 0 || m.u8(fixed::SPEECH) != 0 && keys != 0 {
        pad |= pad::CROSS;
    }
    round_and_directions(pad) & buttons != 0
}

/// 79, and 80 for the opposite: one of the shoulder or middle buttons of the operand is held.
pub fn pad_button(m: &Mem, s: Script) -> bool {
    shoulders_and_middle(m.u16(game(m) + saved::PAD)) & s.operand(m) != 0
}

/// Start is held.
pub fn is_start_held(m: &Mem) -> bool {
    m.u16(game(m) + saved::PAD) & pad::START != 0
}

/// 90, and 91 for the opposite: one of the round buttons or directions of the operand was pressed in this step.
pub fn pad_button_now(m: &Mem, s: Script) -> bool {
    round_and_directions(m.u16(game(m) + saved::PAD_NOW)) & s.operand(m) != 0
}

/// 96
pub fn escape_key(m: &Mem) -> bool {
    m.u16(fixed::KEYS) & key::ESCAPE != 0
}

/// 97: a key has asked for the page of the settings.
pub fn settings_key(m: &Mem) -> bool {
    m.i32(0x4b1a2c) != 0
}

/// 55: shows the text whose number is the script's argument, and asks whether it was answered with one of the buttons of the operand.
/// The argument is shared with the script's action.
pub fn text_answered(w: &mut World, s: Script) -> bool {
    let number = s.argument(w.m);
    actions_text::ask(w, number as i32);
    last_text_answered(w.m, s)
}

/// 56: the same for the text that was shown last.
pub fn last_text_answered(m: &Mem, s: Script) -> bool {
    m.u8(fixed::ANSWER) & s.operand(m) != 0
}

#[cfg(test)]
mod tests {
    use super::super::tests::{ask, memory, BLOCK};
    use super::*;

    #[test]
    fn the_pad_in_two_bytes() {
        for (pad, held, other) in [(0x1000, 0x10, 0), (0x8000, 0x80, 0), (0x40, 4, 0), (0x80, 8, 0), (1, 0, 1), (0x100, 0, 0x10)] {
            assert_eq!((round_and_directions(pad), shoulders_and_middle(pad)), (held, other), "{pad:#x}");
        }
        // start becomes the cross for 57, but stays itself for 79
        let mut m = memory();
        m.set_u16(BLOCK + saved::PAD, 0x800);
        assert!(ask(&mut m, 57, 4, 0) && !ask(&mut m, 69, 4, 0));
        assert!(ask(&mut m, 79, 0x80, 0) && !ask(&mut m, 80, 0x80, 0) && !ask(&mut m, 79, 0x7f, 0));
        m.set_u16(BLOCK + saved::PAD_NOW, 0x800);
        assert!(!ask(&mut m, 90, 0xff, 0) && ask(&mut m, 91, 0xff, 0));
    }

    #[test]
    fn keys() {
        let mut m = memory();
        m.set_u16(fixed::KEYS, 4);
        assert!(!ask(&mut m, 57, 0xff, 0));
        m.set_u8(fixed::SPEECH, 1);
        assert!(ask(&mut m, 57, 4, 0) && !ask(&mut m, 57, 0xfb, 0));
        assert!(!ask(&mut m, 96, 0, 0));
        m.set_u16(fixed::KEYS, 3);
        assert!(ask(&mut m, 96, 0, 0));
        assert!(!ask(&mut m, 49, 0, 0) && ask(&mut m, 81, 0, 0));
        m.set_u16(BLOCK + saved::ACTIONS, 8);
        assert!(ask(&mut m, 49, 0, 0) && !ask(&mut m, 81, 0, 0));
    }
}
