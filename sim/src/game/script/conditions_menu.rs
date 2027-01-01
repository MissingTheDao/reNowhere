//! Questions of the game's menus, and the two screens on which the player gives an action another key or button.
use super::fields::Row;
use super::{Script, World};
use crate::mem::Mem;

/// 92: the row whose number is the second operand is available and shows the first one.
pub fn row_is_chosen(m: &Mem, s: Script) -> bool {
    is_chosen(m, Row::number(s.variable(m) as u32), s.operand(m) as i32)
}

pub fn is_chosen(m: &Mem, row: Row, choice: i32) -> bool {
    row.is_available(m) && row.value(m) == choice
}

/// 93: draws the choices that are not marked. A row that needs no other: it shows something else. For a row that does, the original asks
/// the other way round: it is not available and shows the operand.
pub fn row_is_not_chosen(m: &Mem, s: Script) -> bool {
    is_not_chosen(m, Row::number(s.variable(m) as u32), s.operand(m) as i32)
}

pub fn is_not_chosen(m: &Mem, row: Row, choice: i32) -> bool {
    let shows = row.value(m) == choice;
    if row.depends_on(m) == 0 { !shows } else { !row.is_available(m) && shows }
}

/// 98: with an operand, is a stick used? Without: is none used?
pub fn stick_in_use_is(m: &Mem, s: Script) -> bool {
    stick_in_use(m) == (s.operand(m) != 0)
}

pub fn stick_in_use(m: &Mem) -> bool {
    m.i32(0x9ca858) != 0
}

/// Which key each action has, in the order of the rows on the screen; the second table is the same for the stick's buttons.
const KEYS: [u32; 8] = [0x9ca86e, 0x9ca86f, 0x9ca870, 0x9ca871, 0x9ca86c, 0x9ca86d, 0x9ca86a, 0x9ca86b];
const BUTTONS: [u32; 8] = [0x9ca85c, 0x9ca85d, 0x9ca85e, 0x9ca85f, 0x9ca860, 0x9ca861, 0x9ca863, 0x9ca862];

/// 94: a key was pressed, and the action of the chosen row has it now. Holds in the step in which that happens.
pub fn bind_key(w: &mut World, s: Script) -> bool {
    let row = Row::number(s.variable(w.m) as u32);
    take_key(w, row)
}

pub fn take_key(w: &mut World, row: Row) -> bool {
    match pressed_key(w.m) {
        Some(key) => bind(w, &KEYS, row, key),
        None => false,
    }
}

/// 95: the same for a button of the stick. Without a stick nothing happens. A stick with no button pressed gives the action a button that
/// does not exist, as in the original.
pub fn bind_stick_button(w: &mut World, s: Script) -> bool {
    let row = Row::number(s.variable(w.m) as u32);
    take_stick_button(w, row)
}

pub fn take_stick_button(w: &mut World, row: Row) -> bool {
    const NO_STICK: i32 = 0xff;
    let button = crate::gen::f_00403210(w.m, w.sim, w.out);
    button != NO_STICK && bind(w, &BUTTONS, row, button as u8)
}

/// Gives the chosen action a new key. Another action that has it gets the old one in exchange, so that no key does two things. The original
/// forgets the seventh action when the eighth is changed: it looks at the old key in its place.
fn bind(w: &mut World, table: &[u32; 8], row: Row, new: u8) -> bool {
    const SEVENTH: usize = 6;
    const EIGHTH: usize = 7;
    let chosen = row.value(w.m) as u32 as usize;
    if chosen >= table.len() {
        return false;
    }
    let old = w.m.u8(table[chosen]);
    for (i, &other) in table.iter().enumerate().filter(|(i, _)| *i != chosen) {
        let has = if (chosen, i) == (EIGHTH, SEVENTH) { old } else { w.m.u8(other) };
        if has == new {
            w.m.set_u8(other, old);
        }
    }
    w.m.set_u8(table[chosen], new);
    w.out.save_config(w.m);
    true
}

/// The key that is pressed, by its place on the keyboard. Only a letter makes the game look; then the first key in the keyboard's order
/// counts, even if it is another one that is held as well.
fn pressed_key(m: &Mem) -> Option<u8> {
    const PRESSED: u32 = 0x9ca8c0;
    /// the rows Q to P, A to L and Z to M
    const LETTERS: [std::ops::RangeInclusive<u32>; 3] = [0x10..=0x19, 0x1e..=0x26, 0x2c..=0x32];
    let is_pressed = |key: &u32| m.u8(PRESSED + key) != 0;
    LETTERS.into_iter().flatten().any(|key| is_pressed(&key)).then(|| (1..).find(is_pressed).unwrap_or_default() as u8)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{ask, memory};
    use super::*;

    #[test]
    fn rows_that_need_another() {
        let mut m = memory();
        let (row, other) = (Row::number(3), Row::number(2));
        row.set_value(&mut m, 4);
        assert!(ask(&mut m, 92, 4, 3) && !ask(&mut m, 93, 4, 3));
        assert!(!ask(&mut m, 92, 5, 3) && ask(&mut m, 93, 5, 3));
        row.set_depends_on(&mut m, 2);
        row.set_depends_value(&mut m, 1);
        assert!(!ask(&mut m, 92, 4, 3) && ask(&mut m, 93, 4, 3) && !ask(&mut m, 93, 5, 3));
        other.set_value(&mut m, 1);
        assert!(ask(&mut m, 92, 4, 3) && !ask(&mut m, 93, 4, 3) && !ask(&mut m, 93, 5, 3));
    }

    /// The keys after pressing `key` for the action in the row `chosen`; before, the rows had 0x10 to 0x17.
    fn after(chosen: i32, key: u32) -> [u8; 8] {
        let mut m = memory();
        for (i, place) in KEYS.into_iter().enumerate() {
            m.set_u8(place, 0x10 + i as u8);
        }
        Row::number(5).set_value(&mut m, chosen);
        m.set_u8(0x9ca8c0 + key, 0x80);
        assert!(ask(&mut m, 94, 0, 5));
        KEYS.map(|place| m.u8(place))
    }

    #[test]
    fn keys_are_exchanged() {
        assert_eq!(after(0, 0x13), [0x13, 0x11, 0x12, 0x10, 0x14, 0x15, 0x16, 0x17]);
        assert_eq!(after(0, 0x1e), [0x1e, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17]);
        assert_eq!(after(6, 0x17), [0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x17, 0x16]);
        // The eighth action takes the seventh's key and leaves it there.
        assert_eq!(after(7, 0x16), [0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x16]);
        // Its own key once more: now the seventh gets it too.
        assert_eq!(after(7, 0x17), [0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x17, 0x17]);
    }

    #[test]
    fn only_letters_are_looked_for() {
        let mut m = memory();
        m.set_u8(0x9ca8c0 + 0x1c, 1); // Enter
        assert_eq!(pressed_key(&m), None);
        m.set_u8(0x9ca8c0 + 0x32, 1); // M
        assert_eq!(pressed_key(&m), Some(0x1c));
        Row::number(5).set_value(&mut m, 8);
        assert!(!ask(&mut m, 94, 0, 5));
    }

    #[test]
    fn a_stick() {
        let mut m = memory();
        assert!(ask(&mut m, 98, 0, 0) && !ask(&mut m, 98, 1, 0));
        m.set_i32(0x9ca858, 1);
        assert!(!ask(&mut m, 98, 0, 0) && ask(&mut m, 98, 7, 0));
        assert!(!ask(&mut m, 95, 0, 0)); // the world of the tests has none
    }
}
