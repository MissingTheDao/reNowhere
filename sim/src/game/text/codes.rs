//! The codes in the level's texts. A text is letters, one byte each, with codes between them that begin with `>`:
//!
//! | Code   | What it does |
//! |--------|--------------|
//! | `>CL_` | clears the page: the next letter comes to its first place again, and no button counts any more |
//! | `>CXn_` | on from column n; new lines begin there, too |
//! | `>CYn_` | on at height n; a cleared page begins there, too |
//! | `>CCn_` | as `>CX`, and this line has its middle there |
//! | `>CPn_` | letters in colour n |
//! | `>Pb_` | buttons the text can be answered with, a bit for each |
//! | `>Wn_` | the page stays for n steps, then the text goes on behind the code; 0 is no wait, see below |
//! | `>IDb_` | the text's thing gets the number b |
//! | `>BGb_` | the saved variable b as a number |
//! | `>BVb_` | the level's variable b as a number (any letter but G) |
//! | `>Db_`  | the name of the key for button b |
//! | `>DJb_` | the same, and the stick's button behind it if a stick is used |
//! | `>Jb`   | the name of the stick's button for button b |
//!
//! `_` is any letter, a space in the level's data. It ends the code and is not shown. n is a number of digits, with a minus or not; b is one
//! byte, not a number in digits. (Of the buttons' byte the lowest four bits count: `>P8_` is square, `>P4_` cross, `>P2_` circle, `>P1_`
//! triangle.) `>W0_` lets the text go on at once and gives it two steps on the screen; a script that wants more puts it up in every step.
//! Columns and heights are counted from the middle of the picture, down is positive. A code nobody knows is left out.
use crate::mem::Mem;

/// Begins a code.
pub const BEGINS: u8 = b'>';

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Code {
    ClearPage,
    Column(i32),
    Height(i32),
    Middle(i32),
    Colour(i32),
    Buttons(u8),
    Wait(i32),
    Id(u8),
    SavedNumber(u8),
    LevelNumber(u8),
    Key(u8),
    KeyAndStickButton(u8),
    StickButton(u8),
    Unknown,
}

/// Reads the code whose `>` stands before `at`. Also answers where the text goes on.
pub fn read(m: &Mem, at: u32) -> (Code, u32) {
    let mut r = Reader { m, at };
    let code = match r.letter() {
        b'C' => match r.letter() {
            b'L' => Code::ClearPage,
            b'X' => Code::Column(r.number()),
            b'Y' => Code::Height(r.number()),
            b'C' => Code::Middle(r.number()),
            b'P' => Code::Colour(r.number()),
            _ => Code::Unknown,
        },
        b'P' => Code::Buttons(r.letter() & 0xf),
        b'W' => Code::Wait(r.number()),
        b'I' => match r.letter() {
            b'D' => Code::Id(r.letter()),
            _ => Code::Unknown,
        },
        b'B' => match r.letter() {
            b'G' => Code::SavedNumber(r.letter()),
            _ => Code::LevelNumber(r.letter()),
        },
        b'D' => match r.letter() {
            b'J' => Code::KeyAndStickButton(r.letter()),
            button => Code::Key(button),
        },
        // These two have no letter that ends them. So a `>` as the last letter of a text takes the text's end for its code, and what lies
        // behind it is shown as well.
        b'J' => return (Code::StickButton(r.letter()), r.at),
        _ => return (Code::Unknown, r.at),
    };
    (code, r.at + 1)
}

struct Reader<'a> {
    m: &'a Mem,
    at: u32,
}

impl Reader<'_> {
    fn letter(&mut self) -> u8 {
        let c = self.m.u8(self.at);
        self.at += 1;
        c
    }

    fn number(&mut self) -> i32 {
        let is_negative = self.m.u8(self.at) == b'-';
        self.at += is_negative as u32;
        let mut n = 0i32;
        // The six letters behind the 9 count as digits, too: 10 to 15.
        while self.m.u8(self.at) & 0xf0 == b'0' {
            n = n.wrapping_mul(10).wrapping_add((self.letter() & 0xf) as i32);
        }
        if is_negative { n.wrapping_neg() } else { n }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: u32 = 0x10_0000;

    /// The code at the beginning of a text, and what is left of the text behind it.
    fn of(text: &[u8]) -> (Code, &[u8]) {
        assert_eq!(text[0], BEGINS);
        let mut m = Mem::default();
        m.add(TEXT, vec![0; 0x100]);
        for (i, &b) in (0..).zip(text) {
            m.set_u8(TEXT + i, b);
        }
        let (code, next) = read(&m, TEXT + 1);
        (code, &text[(next - TEXT) as usize..])
    }

    #[test]
    fn a_code_takes_the_letter_behind_it_along() {
        assert_eq!(of(b">CL ab"), (Code::ClearPage, &b"ab"[..]));
        assert_eq!(of(b">CX-120 ab"), (Code::Column(-120), &b"ab"[..]));
        assert_eq!(of(b">CC0 >CY-66 "), (Code::Middle(0), &b">CY-66 "[..]));
        assert_eq!(of(b">CP3,a"), (Code::Colour(3), &b"a"[..]));
        assert_eq!(of(b">W1 ab"), (Code::Wait(1), &b"ab"[..]));
        assert_eq!(of(b">P8 a"), (Code::Buttons(8), &b"a"[..]));
        assert_eq!(of(b">ID\x07 a"), (Code::Id(7), &b"a"[..]));
        assert_eq!(of(b">BG\x07 a"), (Code::SavedNumber(7), &b"a"[..]));
        assert_eq!(of(b">BV\x2b a"), (Code::LevelNumber(0x2b), &b"a"[..]));
        assert_eq!(of(b">D\x03 a"), (Code::Key(3), &b"a"[..]));
        assert_eq!(of(b">DJ\x03 a"), (Code::KeyAndStickButton(3), &b"a"[..]));
    }

    #[test]
    fn two_codes_do_not() {
        assert_eq!(of(b">J\x03 a"), (Code::StickButton(3), &b" a"[..]));
        assert_eq!(of(b">? a"), (Code::Unknown, &b" a"[..]));
        assert_eq!(of(b">CZ a"), (Code::Unknown, &b"a"[..]));
    }

    #[test]
    fn numbers() {
        assert_eq!(of(b">CX a").0, Code::Column(0));
        assert_eq!(of(b">CX- a").0, Code::Column(0));
        assert_eq!(of(b">CX1: a").0, Code::Column(20));
    }
}
