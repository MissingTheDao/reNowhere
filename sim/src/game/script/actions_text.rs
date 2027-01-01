//! Texts, and the page with the six saved games.
use super::fields::{fixed, game, saved};
use super::variables::Store;
use super::{Script, World};
use crate::mem::Mem;

/// Puts the text with this number on the screen for this step. The answer has a bit for each button it was answered with.
fn put_up(w: &mut World, number: i32) -> u32 {
    crate::gen::f_0044e310(w.m, w.sim, w.out, number, 0, 0)
}

/// The same, and keeps the answer for the conditions that ask for it.
pub fn ask(w: &mut World, number: i32) {
    let answer = put_up(w, number);
    w.m.set_u32(fixed::ANSWER, answer);
}

/// 49
pub fn show(w: &mut World, s: Script) {
    let number = s.argument(w.m);
    ask(w, number as i32);
}

/// 51 level, 52 saved: the number of the text is in a variable.
pub fn show_by_variable(w: &mut World, s: Script, store: Store) {
    let number = store.get(w.m, s.target(w.m));
    ask(w, number as i32);
}

/// How many saved games there can be: two columns of three.
const SLOTS: i32 = 6;

/// The saved game with this number exists. Counted from 1; 0 asks for the highest bit.
fn is_found(m: &Mem, slot: i32) -> bool {
    m.u32(fixed::SAVES) & 1u32.wrapping_shl(slot.wrapping_sub(1) as u32) != 0
}

/// 93: shows the six places for a saved game. The one whose number is in the saved variable of the argument is marked.
pub fn show_save_slots(w: &mut World, s: Script) {
    let variable = s.argument(w.m);
    show_slots(w, variable);
}

pub fn show_slots(w: &mut World, variable: u16) {
    /// numbers of the first place's text; those of the others follow it
    const FULL: i32 = 0x2e;
    const FULL_MARKED: i32 = 0x36;
    const EMPTY: i32 = 0x3e;
    const EMPTY_MARKED: i32 = 0x46;
    let marked = Store::Saved.get(w.m, variable) as i32;
    for slot in 1..=SLOTS {
        let first = match (is_found(w.m, slot), slot == marked) {
            (true, false) => FULL,
            (true, true) => FULL_MARKED,
            (false, false) => EMPTY,
            (false, true) => EMPTY_MARKED,
        };
        put_up(w, first + slot - 1);
    }
}

/// 100: if the place the saved variable of the argument stands on is empty, moves on to one that is not, in the direction the player
/// presses. Past the end, left and right go to the other column instead, whatever is there; up and down begin again at the other end.
pub fn next_save_slot(m: &mut Mem, s: Script) {
    let variable = s.argument(m);
    choose_found_slot(m, variable);
}

pub fn choose_found_slot(m: &mut Mem, variable: u16) {
    const RIGHT: u16 = 0x2000;
    const DOWN: u16 = 0x4000;
    const LEFT: u16 = 0x8000;
    const ROWS: i32 = 3;
    let slot = Store::Saved.get(m, variable) as i32;
    if is_found(m, slot) {
        return;
    }
    let pad = m.u16(game(m) + saved::PAD);
    let new = if pad & (RIGHT | DOWN) != 0 {
        match (slot..=SLOTS).find(|&n| is_found(m, n)) {
            Some(n) => n,
            None if pad & RIGHT != 0 => slot - ROWS,
            // Nothing is found at all: 0.
            None => (1..=SLOTS).rev().find(|&n| is_found(m, n)).unwrap_or(0),
        }
    } else {
        match (1..=slot).rev().find(|&n| is_found(m, n)) {
            Some(n) => n,
            None if pad & LEFT != 0 => slot + ROWS,
            // Nothing is found at all: one past the end.
            None => (1..=SLOTS).find(|&n| is_found(m, n)).unwrap_or(SLOTS + 1),
        }
    };
    Store::Saved.set(m, variable, new as u8);
}

#[cfg(test)]
mod tests {
    use super::super::tests::{act, memory, BLOCK};
    use super::*;

    /// Where the mark goes from `slot` when only the places of `found` hold a game, one bit each.
    fn next(found: u32, slot: u8, pad: u16) -> u8 {
        let mut m = memory();
        m.set_u32(fixed::SAVES, found);
        m.set_u16(BLOCK + saved::PAD, pad);
        Store::Saved.set(&mut m, 30, slot);
        act(&mut m, 100, 30, 0);
        Store::Saved.get(&m, 30)
    }

    #[test]
    fn the_mark_skips_empty_places() {
        assert_eq!(next(0b10010, 2, 0x4000), 2); // it stands on a game
        assert_eq!(next(0b10010, 3, 0x4000), 5); // down
        assert_eq!(next(0b10010, 3, 0x1000), 2); // up
        assert_eq!(next(0b10010, 6, 0x4000), 5); // down past the end: the last one there is
        assert_eq!(next(0b10010, 6, 0x2000), 3); // right past the end: the other column, though it is empty
        assert_eq!(next(0b10010, 1, 0x1000), 2);
        assert_eq!(next(0b10010, 1, 0x8000), 4);
        assert_eq!(next(0, 3, 0x4000), 0);
        assert_eq!(next(0, 3, 0x1000), 7);
    }
}
