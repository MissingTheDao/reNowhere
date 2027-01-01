//! Questions about variables. A variable is compared with a number or with a second variable of the same store.
use super::variables::Store;
use super::Script;
use crate::mem::Mem;

/// How two numbers are compared: is the first one ... the second? Without `Signed` both run from 0 to 255.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Test {
    Equal,
    NotEqual,
    More,
    AtLeast,
    Less,
    AtMost,
    /// both from -128 to 127
    MoreSigned,
    LessSigned,
    /// they have a bit in common
    SomeBit,
    NoBit,
}

impl Test {
    pub fn passes(self, value: u8, other: u8) -> bool {
        match self {
            Test::Equal => value == other,
            Test::NotEqual => value != other,
            Test::More => value > other,
            Test::AtLeast => value >= other,
            Test::Less => value < other,
            Test::AtMost => value <= other,
            Test::MoreSigned => value as i8 > other as i8,
            Test::LessSigned => (value as i8) < other as i8,
            Test::SomeBit => value & other != 0,
            Test::NoBit => value & other == 0,
        }
    }
}

/// Is the variable ... the operand?
///
/// | | `Equal` | `NotEqual` | `More` | `AtLeast` | `Less` | `AtMost` | `MoreSigned` | `LessSigned` | `SomeBit` | `NoBit` |
/// |---|---|---|---|---|---|---|---|---|---|---|
/// | level | 1, 46 | 37 | 3 | 5 | 7 | 9 | 70 | 71 | 30 | 34, 39 |
/// | saved | 2, 47 | 38 | 4 | 6 | 8 | 10 | 88 | 89 | 31 | 35, 40 |
pub fn number(m: &Mem, s: Script, store: Store, test: Test) -> bool {
    test.passes(store.get(m, s.variable(m) as u16), s.operand(m))
}

/// Is the variable ... the one whose number is the operand?
///
/// | | `Equal` | `NotEqual` | `More` | `Less` | `MoreSigned` | `LessSigned` |
/// |---|---|---|---|---|---|---|
/// | level | 15, 61 | 63 | 65 | 67 | 72 | 73 |
/// | saved | 16, 62 | 64 | 66 | 68 | | |
pub fn two(m: &Mem, s: Script, store: Store, test: Test) -> bool {
    test.passes(store.get(m, s.variable(m) as u16), store.get(m, s.operand(m) as u16))
}

#[cfg(test)]
mod tests {
    use super::super::tests::{ask, memory};
    use super::Store::{Level, Saved};

    /// The answers of these conditions with the operand 5, for a variable of 4, 5, 6 and 200 (which is also -56).
    fn answers(store: super::Store, condition: u8) -> [bool; 4] {
        [4, 5, 6, 200].map(|value| {
            let mut m = memory();
            store.set(&mut m, 9, value);
            ask(&mut m, condition, 5, 9)
        })
    }

    #[test]
    fn with_a_number() {
        const Y: bool = true;
        const N: bool = false;
        for (level, saved, expected) in [
            (1, 2, [N, Y, N, N]),
            (46, 47, [N, Y, N, N]),
            (37, 38, [Y, N, Y, Y]),
            (3, 4, [N, N, Y, Y]),
            (5, 6, [N, Y, Y, Y]),
            (7, 8, [Y, N, N, N]),
            (9, 10, [Y, Y, N, N]),
            (70, 88, [N, N, Y, N]),
            (71, 89, [Y, N, N, Y]),
            (30, 31, [Y, Y, Y, N]),
            (34, 35, [N, N, N, Y]),
            (39, 40, [N, N, N, Y]),
        ] {
            assert_eq!(answers(Level, level), expected, "condition {level}");
            assert_eq!(answers(Saved, saved), expected, "condition {saved}");
        }
    }

    #[test]
    fn with_a_second_variable() {
        // variable 1 is 200 (or -56), variable 2 is 5; the script asks: is variable 1 ... variable 2?
        for (condition, store, expected) in [
            (15, Level, false),
            (63, Level, true),
            (65, Level, true),
            (67, Level, false),
            (72, Level, false),
            (73, Level, true),
            (16, Saved, false),
            (62, Saved, false),
            (64, Saved, true),
            (66, Saved, true),
            (68, Saved, false),
        ] {
            let mut m = memory();
            store.set(&mut m, 1, 200);
            store.set(&mut m, 2, 5);
            assert_eq!(ask(&mut m, condition, 2, 1), expected, "condition {condition}");
        }
    }
}
