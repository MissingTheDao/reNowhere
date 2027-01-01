//! The numbers scripts count and remember with: 256 of the level, gone with it, and those that go into a saved game.
//! Some of them have a meaning for the game as well: a script pauses the game or empties Bugs' health by writing to one.
use super::fields::game;
use crate::mem::Mem;

const OF_LEVEL: u32 = 0x4b2260;
const SAVED: u32 = 0x10040;
/// The saved number that can pass 255: its upper half lies apart from the others.
pub const TOTAL: u16 = 7;
const TOTAL_HIGH: u32 = 0x1013c;

/// Where a variable lies. The game does not check the numbers; one that is too large reaches what lies behind.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Store {
    Level,
    Saved,
}

impl Store {
    fn place(self, m: &Mem, number: u16) -> u32 {
        match self {
            Store::Level => OF_LEVEL + number as u32,
            Store::Saved => game(m).wrapping_add(SAVED + number as u32),
        }
    }

    pub fn get(self, m: &Mem, number: u16) -> u8 {
        m.u8(self.place(m, number))
    }

    /// The same byte as a number from -128 to 127. Which of the two is meant is up to the one who asks.
    pub fn get_signed(self, m: &Mem, number: u16) -> i8 {
        self.get(m, number) as i8
    }

    pub fn set(self, m: &mut Mem, number: u16, value: u8) {
        let place = self.place(m, number);
        m.set_u8(place, value);
    }

    pub fn change(self, m: &mut Mem, number: u16, new: impl FnOnce(u8) -> u8) {
        let value = new(self.get(m, number));
        self.set(m, number, value);
    }

    /// Adds to a variable. It starts again at 0 after 255, but the saved total carries on in its upper half.
    pub fn add(self, m: &mut Mem, number: u16, by: u8) {
        if self == Store::Saved && number == TOTAL {
            let new = total(m).wrapping_add(by as u16);
            set_total(m, new);
        } else {
            self.change(m, number, |v| v.wrapping_add(by));
        }
    }

    pub fn subtract(self, m: &mut Mem, number: u16, by: u8) {
        if self == Store::Saved && number == TOTAL {
            let new = total(m).wrapping_sub(by as u16);
            set_total(m, new);
        } else {
            self.change(m, number, |v| v.wrapping_sub(by));
        }
    }
}

pub fn total(m: &Mem) -> u16 {
    u16::from_le_bytes([Store::Saved.get(m, TOTAL), m.u8(game(m) + TOTAL_HIGH)])
}

pub fn set_total(m: &mut Mem, new: u16) {
    let [low, high] = new.to_le_bytes();
    Store::Saved.set(m, TOTAL, low);
    let place = game(m) + TOTAL_HIGH;
    m.set_u8(place, high);
}

#[cfg(test)]
mod tests {
    use super::super::tests::memory;
    use super::*;

    #[test]
    fn the_total_has_two_halves() {
        let mut m = memory();
        set_total(&mut m, 0x01ff);
        Store::Saved.add(&mut m, TOTAL, 1);
        assert_eq!((total(&m), Store::Saved.get(&m, TOTAL)), (0x0200, 0));
        Store::Saved.subtract(&mut m, TOTAL, 0xff);
        assert_eq!(total(&m), 0x0101);
        // The level's variable with the same number has only one.
        Store::Level.set(&mut m, TOTAL, 0xff);
        Store::Level.add(&mut m, TOTAL, 1);
        assert_eq!((Store::Level.get(&m, TOTAL), total(&m)), (0, 0x0101));
    }
}
