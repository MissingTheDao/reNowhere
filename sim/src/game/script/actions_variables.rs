//! What scripts do with variables. The number of the variable is the script's target, the other operand its argument.
use super::variables::{self, Store};
use super::Script;
use crate::helpers::rand;
use crate::mem::Mem;

/// 3 level, 4 saved.
pub fn count_up(m: &mut Mem, s: Script, store: Store) {
    let variable = s.target(m);
    store.add(m, variable, 1);
}

/// 5 level, 6 saved.
pub fn count_down(m: &mut Mem, s: Script, store: Store) {
    let variable = s.target(m);
    store.subtract(m, variable, 1);
}

/// 22 level, 23 saved: two variables, the argument is the number of the second.
pub fn count_up_two(m: &mut Mem, s: Script, store: Store) {
    let (first, second) = (s.target(m), s.argument(m));
    store.add(m, first, 1);
    store.add(m, second, 1);
}

/// 7 level, 8 saved. The saved total keeps its upper half, here and with everything below that does not add or subtract.
pub fn clear(m: &mut Mem, s: Script, store: Store) {
    let variable = s.target(m);
    store.set(m, variable, 0);
}

/// 18 level, 19 saved.
pub fn set(m: &mut Mem, s: Script, store: Store) {
    let (variable, value) = (s.target(m), s.argument_byte(m));
    store.set(m, variable, value);
}

/// 9 level, 10 saved.
pub fn negate(m: &mut Mem, s: Script, store: Store) {
    let variable = s.target(m);
    store.change(m, variable, u8::wrapping_neg);
}

/// 11 level, 12 saved.
pub fn set_bits(m: &mut Mem, s: Script, store: Store) {
    let (variable, bits) = (s.target(m), s.argument_byte(m));
    store.change(m, variable, |v| v | bits);
}

/// 13 level, 14 saved.
pub fn keep_bits(m: &mut Mem, s: Script, store: Store) {
    let (variable, bits) = (s.target(m), s.argument_byte(m));
    store.change(m, variable, |v| v & bits);
}

/// 36 level, 37 saved.
pub fn add(m: &mut Mem, s: Script, store: Store) {
    let (variable, value) = (s.target(m), s.argument_byte(m));
    store.add(m, variable, value);
}

/// 39 level, 40 saved.
pub fn subtract(m: &mut Mem, s: Script, store: Store) {
    let (variable, value) = (s.target(m), s.argument_byte(m));
    store.subtract(m, variable, value);
}

/// 20 level to level, 21 saved to saved, 27 level to saved, 28 saved to level.
pub fn copy(m: &mut Mem, s: Script, from: Store, to: Store) {
    let (value, variable) = (from.get(m, s.argument(m)), s.target(m));
    to.set(m, variable, value);
}

/// 15 level, 16 saved: a number by chance, from 0 up to the argument, which is excluded. Only its lower byte is kept. An argument of 0
/// ends the original as well.
pub fn draw_lots(m: &mut Mem, s: Script, store: Store) {
    let (variable, ends) = (s.target(m), s.argument(m) as u32);
    let number = rand(m) % ends;
    store.set(m, variable, number as u8);
}

/// 60: adds one to the saved total for each of the lowest bits a saved variable does not have. The argument is how many are looked at.
pub fn count_missing_bits(m: &mut Mem, s: Script) {
    let bits = Store::Saved.get(m, s.target(m)) as u32;
    let looked_at = (s.argument(m) as i16).max(0) as u32;
    let missing = (0..looked_at).filter(|&i| i > 7 || bits >> i & 1 == 0).count();
    let new = variables::total(m).wrapping_add(missing as u16);
    variables::set_total(m, new);
}

#[cfg(test)]
mod tests {
    use super::super::tests::{act, memory, THING};
    use super::super::variables::{set_total, total, Store::*, TOTAL};

    #[test]
    fn one_variable() {
        for (level, saved, before, argument, after) in [(3, 4, 255, 0, 0), (5, 6, 0, 0, 255), (7, 8, 9, 0, 0), (9, 10, 3, 0, 253), (11, 12, 5, 0x102, 7), (13, 14, 7, 0x102, 2), (18, 19, 5, 0x1ff, 255), (36, 37, 250, 10, 4), (39, 40, 4, 10, 250)] {
            for (store, action) in [(Level, level), (Saved, saved)] {
                let mut m = memory();
                store.set(&mut m, 30, before);
                act(&mut m, action, argument, 30);
                assert_eq!(store.get(&m, 30), after, "action {action}");
            }
        }
    }

    #[test]
    fn copies_go_from_argument_to_target() {
        for (action, from, to) in [(20, Level, Level), (21, Saved, Saved), (27, Level, Saved), (28, Saved, Level)] {
            let mut m = memory();
            from.set(&mut m, 40, 77);
            act(&mut m, action, 40, 41);
            assert_eq!((from.get(&m, 40), to.get(&m, 41)), (77, 77), "action {action}");
        }
    }

    #[test]
    fn the_total_carries_on() {
        let mut m = memory();
        set_total(&mut m, 0x00ff);
        act(&mut m, 4, 0, TOTAL);
        assert_eq!(total(&m), 0x0100);
        act(&mut m, 6, 0, TOTAL);
        assert_eq!(total(&m), 0x00ff);
        act(&mut m, 37, 0xff03, TOTAL); // only the lower byte of the argument counts, and it has no sign
        assert_eq!(total(&m), 0x0102);
        act(&mut m, 23, TOTAL, TOTAL);
        assert_eq!(total(&m), 0x0104);
        act(&mut m, 8, 0, TOTAL);
        assert_eq!(total(&m), 0x0100);
        // 0b1011 has one gap in its lowest four bits, and the total goes up by it.
        Saved.set(&mut m, 30, 0b1011);
        act(&mut m, 60, 4, 30);
        assert_eq!(total(&m), 0x0101);
        act(&mut m, 60, -4i16 as u16, 30);
        assert_eq!(total(&m), 0x0101);
    }

    #[test]
    fn chance_stays_below_its_end() {
        let mut m = memory();
        // The first number after a state of 0 is the upper half of 0x269ec3.
        act(&mut m, 15, 7, 30);
        assert_eq!(Level.get(&m, 30), (0x26 % 7) as u8);
    }

    #[test]
    fn some_count_and_go() {
        let mut m = memory();
        act(&mut m, 24, 31, 30);
        assert_eq!((Level.get(&m, 30), Level.get(&m, 31), THING.state(&m)), (1, 1, 0x100));
    }
}
