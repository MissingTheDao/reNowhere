//! Two small things for texts and counters.
use super::object::Object;
use crate::mem::Mem;

/// A number as it is written, one digit in every four bits: 123 becomes 0x123. More than nine hundreds go on into the next bits.
pub fn digits(number: u16) -> u32 {
    let (hundreds, rest) = (number as u32 / 100, number as u32 % 100);
    hundreds << 8 | (rest / 10) << 4 | rest % 10
}

/// Hides everything of a list, for example all counters when the pause begins.
pub fn hide_all(m: &mut Mem, first: u32) {
    const IN_PICTURE: u32 = 2;
    let mut next = first;
    while next != 0 {
        let o = Object(next);
        let status = o.status(m) & !IN_PICTURE;
        o.set_status(m, status);
        next = o.next_active(m);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digits_stand_beside_each_other() {
        assert_eq!([0, 7, 10, 99, 123, 999, 1000].map(digits), [0, 7, 0x10, 0x99, 0x123, 0x999, 0xa00]);
    }
}
