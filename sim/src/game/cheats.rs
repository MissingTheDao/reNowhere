//! The secret codes: two buttons are held, and others are pressed one after another.
use super::object::view;
use super::script::fields::{fixed, game, saved};
use crate::mem::Mem;

view! {
    /// One code: its number, how much of it is done, and its buttons, 0 behind the last. The table lies in the program's data, because how
    /// far a code is done is noted in it.
    Code {
        number, set_number: i16 at 0x00;
        done, set_done: i16 at 0x02;
    }
}

const FIRST: u32 = 0x4ae130;
const SIZE: u32 = 0x18;
const COUNT: u32 = 7;

const HELD: u16 = 0x30;
/// The other buttons of the last step in which these were held.
const LAST: u32 = 0x4b3b84;

/// Places in the block that begins with the saved game.
const COLLECTED: u32 = 0x10043;
const SECOND_COUNT: u32 = 0x10045;
const TOTAL_LOW: u32 = 0x10047;
const TOTAL_HIGH: u32 = 0x1013c;
const SIGNS: u32 = 0x10048;
/// One bit for each code that was used.
const USED: u32 = 0x10064;

impl Code {
    fn next_button(self, m: &Mem) -> i16 {
        m.i16(self.0.wrapping_add(4).wrapping_add((self.done(m) as i32 as u32).wrapping_mul(2)))
    }
}

/// Follows the buttons; a finished code works at once.
pub fn listen(m: &mut Mem) {
    let pad = m.u16(game(m) + saved::PAD);
    if pad & HELD != HELD {
        return;
    }
    let others = (pad & !HELD) as i32;
    // The last buttons are kept in 16 bits with a sign. With the highest button they never look the same, and every step counts as a press.
    if m.i16(LAST) as i32 == others {
        return;
    }
    m.set_i16(LAST, others as i16);
    if others == 0 {
        return;
    }
    for code in (0..COUNT).map(|i| Code(FIRST + i * SIZE)) {
        if code.next_button(m) as i32 != others {
            // The wrong button is not taken for the first of a new try.
            code.set_done(m, 0);
            continue;
        }
        let done = code.done(m).wrapping_add(1);
        code.set_done(m, done);
        if code.next_button(m) == 0 {
            let number = code.number(m);
            work(m, number);
        }
    }
}

fn work(m: &mut Mem, number: i16) {
    let block = game(m);
    let add = |m: &mut Mem, at: u32, bits: u8| {
        let v = m.u8(block + at) | bits;
        m.set_u8(block + at, v);
    };
    match number {
        0 => add(m, USED, 1),
        1 => {
            m.set_u8(block + COLLECTED, 99);
            add(m, USED, 2);
        }
        2 => {
            add(m, SIGNS, 0x1f);
            add(m, USED, 4);
        }
        3 => {
            m.set_u8(block + saved::HEALTH, 6);
            add(m, USED, 8);
        }
        4 => {
            add(m, SIGNS, 0x80);
            add(m, USED, 0x10);
        }
        5 => {
            // Everything of the game is found: 333 and 124.
            let [low, high] = 333u16.to_le_bytes();
            m.set_u8(block + TOTAL_LOW, low);
            m.set_u8(block + TOTAL_HIGH, high);
            m.set_u8(block + SECOND_COUNT, 124);
            go_to_the_end(m, block);
        }
        6 => go_to_the_end(m, block),
        _ => {}
    }
}

fn go_to_the_end(m: &mut Mem, block: u32) {
    const LEVEL: u32 = 0x47;
    m.set_u32(block + saved::LEVEL, LEVEL);
    m.set_u16(fixed::LEAVE, 1);
}

#[cfg(test)]
mod tests {
    use super::super::script::tests::{memory, BLOCK};
    use super::*;

    fn press(m: &mut Mem, button: u16) {
        for b in [button, 0] {
            m.set_u16(BLOCK + saved::PAD, b | HELD);
            listen(m);
        }
    }

    /// Two codes: 3 with the buttons 0x80, 8, 4 and 5 with 0x80, 0x40.
    fn codes() -> Mem {
        let mut m = memory();
        for (i, number, buttons) in [(0, 3, vec![0x80, 8, 4]), (1, 5, vec![0x80, 0x40])] {
            let code = Code(FIRST + i * SIZE);
            code.set_number(&mut m, number);
            for (k, b) in (0..).zip(buttons) {
                m.set_i16(code.0 + 4 + 2 * k, b);
            }
        }
        m
    }

    #[test]
    fn a_code_works_after_its_last_button() {
        let mut m = codes();
        press(&mut m, 0x80);
        press(&mut m, 8);
        assert_eq!(m.u8(BLOCK + saved::HEALTH), 0);
        press(&mut m, 4);
        assert_eq!((m.u8(BLOCK + saved::HEALTH), m.u8(BLOCK + USED), m.u16(fixed::LEAVE)), (6, 8, 0));
    }

    #[test]
    fn a_wrong_button_ends_the_try() {
        let mut m = codes();
        for b in [0x80, 0x80, 0x40] { press(&mut m, b); }
        assert_eq!(m.u16(fixed::LEAVE), 0);
        for b in [0x80, 0x40] { press(&mut m, b); }
        assert_eq!((m.u16(fixed::LEAVE), m.u32(BLOCK + saved::LEVEL)), (1, 0x47));
        assert_eq!((m.u8(BLOCK + TOTAL_LOW), m.u8(BLOCK + TOTAL_HIGH), m.u8(BLOCK + SECOND_COUNT)), (0x4d, 1, 0x7c));
    }
}
