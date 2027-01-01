//! Sets the letters of a text, one after the other, into the store of this step's letters. From there they are drawn (`drawing`).
use super::super::kinds::playing;
use super::super::kinds::text::Text;
use super::super::object::{view, Object};
use super::super::script::fields::{game, saved};
use super::super::script::variables::{total, Store, TOTAL};
use super::super::showing::digits;
use super::super::{pool, World};
use super::codes::{self, Code};
use super::names::{self, Asked};
use super::colours;
use crate::helpers::x87_add_scaled_trunc;
use crate::mem::Mem;

/// The store of this step's letters: where it begins, how many there are, and where the next one goes.
const LETTERS: u32 = 0x4b373c;
pub(super) const COUNT: u32 = 0x4b39a8;
const NEXT: u32 = 0x4b2170;

view! {
    /// A letter that is set.
    Letter {
        picture, set_picture: u32 at 0x00;
        x, set_x: i16 at 0x04;
        y, set_y: u8 at 0x06;
        colour, set_colour: u8 at 0x07;
    }
}

impl Letter {
    pub const SIZE: u32 = 8;

    /// Letter -1 is asked for as well, see `Layout::centre`.
    fn numbered(m: &Mem, i: i16) -> Letter {
        Letter(m.u32(LETTERS).wrapping_add((i as i32 * Letter::SIZE as i32) as u32))
    }
}

/// The tables of the 256 letters: which picture, and how far on the next letter is.
const SHAPES: u32 = 0x4ae3a8;
const WIDTHS: u32 = 0x4ae4a8;
const SPACE: i16 = 6;
const TAB: i16 = 24;
const LINE_HEIGHT: i32 = 13;
/// Where a text begins if it does not say so.
const LEFT: i16 = -200;
const TOP: i32 = -60;

/// The picture of a letter, counted from 1. 0: it has none.
fn shape(m: &Mem, c: u8) -> u8 {
    m.u8(SHAPES + c as u32)
}

/// No letter of the line is set yet.
const NONE: i16 = -1;

struct Layout {
    /// the picture of the first letter
    pictures: u32,
    /// where the next letter comes
    x: i32,
    y: i32,
    /// where a line and a page begin
    left: i16,
    top: i32,
    /// the line until now: its width, its first letter in the store, and whether it is to be moved so that `left` is in its middle
    width: i16,
    first: i16,
    is_centred: bool,
    /// the chosen colour, and the one of the last letter of the text itself
    colour: u8,
    last_colour: u8,
    /// what the text can be answered with
    buttons: u8,
    /// the last name of a key or button
    name: Vec<u8>,
}

/// Sets a text for the thing it belongs to, up to the end or to a wait. The answer has a bit for each button the text can be answered with:
/// 1 triangle, 2 circle, 4 cross, 8 square.
pub fn lay_out(w: &mut World, o: Object, text: u32) -> u8 {
    if !colours::are_known(w.m) {
        colours::look_up(w);
    }
    let pictures = playing(o).skeleton(w.m);
    let mut l = Layout {
        pictures,
        x: LEFT as i32,
        y: TOP,
        left: LEFT,
        top: TOP,
        width: 0,
        first: NONE,
        is_centred: false,
        colour: 0,
        last_colour: 0,
        buttons: 0,
        name: Vec::new(),
    };
    let mut at = text;
    loop {
        let c = w.m.u8(at);
        at += 1;
        match c {
            0 => break,
            c if shape(w.m, c) != 0 => l.set_letter(w.m, c),
            b'\n' => l.new_line(w.m),
            b' ' => l.skip(SPACE),
            b'\t' => l.skip(TAB),
            codes::BEGINS => {
                let (code, next) = codes::read(w.m, at);
                at = next;
                match code {
                    Code::Wait(0) => l.stay_for_now(w.m, o),
                    Code::Wait(steps) => {
                        wait(w.m, o, steps as i16, next);
                        l.finish_line(w.m);
                        return 0;
                    }
                    code => l.follow(w, o, code, next - 1),
                }
            }
            _ => {}
        }
    }
    l.finish_line(w.m);
    l.buttons
}

/// The page stays for some steps. If there is more behind `next`, the text goes on with the letter before it, the one that ends the code: so
/// a page after the first begins with a space.
fn wait(m: &mut Mem, o: Object, steps: i16, next: u32) {
    let shown = Text(o.0);
    o.set_timer(m, 0);
    shown.set_time(m, steps);
    if m.u8(next) != 0 {
        shown.set_rest(m, next - 1);
    }
}

impl Layout {
    fn skip(&mut self, width: i16) {
        self.width = self.width.wrapping_add(width);
        self.x = self.x.wrapping_add(width as i32);
    }

    /// `last`: the last letter that belongs to the code.
    fn follow(&mut self, w: &mut World, o: Object, code: Code, last: u32) {
        match code {
            Code::ClearPage => {
                // Only the text's own parts go. Letters that are set already stay, and so does what is known of the line.
                self.buttons = 0;
                (self.x, self.y) = (self.left as i32, self.top);
                pool::free_parts(w.m, o);
            }
            Code::Column(n) => self.begin_at(n),
            Code::Middle(n) => {
                self.is_centred = true;
                self.begin_at(n);
            }
            Code::Height(n) => (self.y, self.top) = (n, n),
            Code::Colour(n) => self.colour = n as u8,
            Code::Buttons(bits) => self.buttons |= bits,
            Code::Id(id) => o.set_id(w.m, id as u16),
            Code::SavedNumber(variable) => {
                let n = saved_number(w.m, variable as u16);
                self.set_number(w.m, n);
            }
            Code::LevelNumber(variable) => {
                let n = level_number(w.m, variable as u16);
                self.set_number(w.m, n);
            }
            Code::StickButton(button) => self.set_name(w, Asked::StickButton, button, last),
            Code::KeyAndStickButton(button) => self.set_name(w, Asked::KeyAndStickButton, button, last),
            Code::Key(button) => self.set_name(w, Asked::Key, button, last),
            Code::Wait(_) | Code::Unknown => {}
        }
    }

    fn begin_at(&mut self, column: i32) {
        self.left = column as i16;
        self.x = self.left as i32;
    }

    /// A text that does not say what it can be answered with is answered with the cross.
    fn stay_for_now(&mut self, m: &mut Mem, o: Object) {
        const CROSS: u8 = 4;
        const STEPS: i16 = 2;
        if self.buttons == 0 {
            self.buttons = CROSS;
        }
        Text(o.0).set_time(m, STEPS);
    }

    fn new_line(&mut self, m: &mut Mem) {
        self.finish_line(m);
        self.width = 0;
        self.first = NONE;
        self.is_centred = false;
        self.x = self.left as i32;
        self.y = self.y.wrapping_add(LINE_HEIGHT);
    }

    /// Moves a line that is to be centred by half of its width. The original does not look whether the line has a letter: if it has only
    /// spaces, all letters of the step until now are moved, those of other texts, too, and the two bytes in front of the store's first.
    fn finish_line(&self, m: &mut Mem) {
        if !self.is_centred {
            return;
        }
        for i in self.first..m.i16(COUNT) {
            let letter = Letter::numbered(m, i);
            let x = letter.x(m).wrapping_sub(self.width >> 1);
            letter.set_x(m, x);
        }
    }

    fn set_letter(&mut self, m: &mut Mem, c: u8) {
        self.last_colour = colours::of_button(shape(m, c)).unwrap_or(self.colour);
        self.set(m, c, self.last_colour);
    }

    fn set(&mut self, m: &mut Mem, c: u8, colour: u8) {
        let count = m.i16(COUNT);
        if self.first < 0 {
            self.first = count;
        }
        let letter = Letter(m.u32(NEXT));
        let picture = colours::picture(self.pictures, shape(m, c));
        letter.set_picture(m, picture.0);
        letter.set_x(m, self.x as i16);
        letter.set_y(m, self.y as u8);
        letter.set_colour(m, colour);
        m.set_u32(NEXT, letter.0 + Letter::SIZE);
        m.set_i16(COUNT, count.wrapping_add(1));
        // Letters come closer or farther apart with the size of the picture.
        let width = m.u8(WIDTHS + c as u32) as u32;
        self.width = x87_add_scaled_trunc(m, self.width as i32, width) as i16;
        self.x = x87_add_scaled_trunc(m, self.x, width);
    }

    /// Without zeros in front of it. Its colour is the chosen one, but it is not remembered as that of the last letter.
    fn set_number(&mut self, m: &mut Mem, n: u16) {
        let digits = digits(n);
        let digit = |place: u32| (digits >> (4 * place) & 0xf) as u8;
        let highest = (0..8).rev().find(|&place| digit(place) != 0).unwrap_or(0);
        for place in (0..=highest).rev() {
            self.set(m, b'0' + digit(place), self.colour);
        }
    }

    /// Sets the name of a key or of a button of the stick. For a button that does not exist it is the last name of this text once more, or
    /// none; the original shows what is left in its work space. Letters without a picture, like the space and the `_` of "KEY_SPACE", leave no
    /// gap in a name.
    fn set_name(&mut self, w: &mut World, asked: Asked, button: u8, last: u32) {
        // The stick's button alone does not take the chosen colour, but the one of the last letter: a button's own, for example.
        if asked != Asked::StickButton {
            self.last_colour = self.colour;
        }
        if let Some(name) = names::of_button(w.m, asked, button) {
            self.name = name;
        }
        self.name = names::or_picture(w, asked, &self.name, last, self.x as i16 as i32);
        for c in self.name.clone() {
            if shape(w.m, c) != 0 {
                self.set(w.m, c, self.last_colour);
            }
        }
        self.skip(SPACE);
    }
}

fn saved_number(m: &Mem, variable: u16) -> u16 {
    if variable == TOTAL { total(m) } else { Store::Saved.get(m, variable) as u16 }
}

/// In the title the golden carrots of the six saved games stand in the variables, in two bytes each.
fn level_number(m: &Mem, variable: u16) -> u16 {
    const TITLE: u32 = 0;
    const CARROTS: std::ops::RangeInclusive<u16> = 43..=53;
    let get = |variable| Store::Level.get(m, variable);
    if m.u32(game(m) + saved::LEVEL) == TITLE && CARROTS.contains(&variable) {
        u16::from_le_bytes([get(variable), get(variable + 1)])
    } else {
        get(variable) as u16
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::script::tests::{memory, Nothing, THING};
    use super::*;
    use crate::Sim;

    const STORE: u32 = 0x30_0000;
    const PICTURES: u32 = 0x31_0000;
    const TEXT: u32 = 0x32_0000;

    /// A thing with a font: capitals and digits have a picture and are 10 wide, letter 103 is a button.
    fn desk() -> Mem {
        let mut m = memory();
        for (at, size) in [(STORE, 0x1000), (TEXT, 0x1000), (0x45_e000, 0x1000), (0x4e_f000, 0x1000), (crate::anim::SCRATCH, 0x1_0000)] {
            m.add(at, vec![0; size]);
        }
        for c in (b'0'..=b'9').chain(b'A'..=b'Z') {
            m.set_u8(SHAPES + c as u32, c);
            m.set_u8(WIDTHS + c as u32, 10);
        }
        m.set_u8(SHAPES + 0xac, 103);
        m.set_u8(WIDTHS + 0xac, 10);
        m.set_f32(0x4e_fb88, 1.0);
        m.set_u16(0x4b_39e0, 1); // the colours are known
        m.set_u32(LETTERS, STORE + 8);
        m.set_u32(NEXT, STORE + 8);
        playing(THING).set_skeleton(&mut m, PICTURES);
        m
    }

    /// Sets a text. The answer, and each letter with its place and colour.
    fn set(m: &mut Mem, text: &[u8]) -> (u8, Vec<(char, i16, i8, u8)>) {
        for (i, &c) in (0..).zip(text.iter().chain(&[0, 0])) {
            m.set_u8(TEXT + i, c);
        }
        let answer = lay_out(&mut World { m, sim: &Sim {}, out: &mut Nothing::default() }, THING, TEXT);
        let m = &*m;
        let letters = (0..m.i16(COUNT)).map(|i| Letter::numbered(m, i)).map(|l| {
            let c = ((l.picture(m) - PICTURES) / 0x10 + 1) as u8;
            (c as char, l.x(m), l.y(m) as i8, l.colour(m))
        });
        (answer, letters.collect())
    }

    #[test]
    fn letters_lines_and_colours() {
        let (answer, letters) = set(&mut desk(), b"A B\n>CP2 C\xac>P8 >P1 ");
        assert_eq!(letters, [('A', -200, -60, 0), ('B', -184, -60, 0), ('C', -200, -47, 2), ('g', -190, -47, 5)]);
        assert_eq!(answer, 9);
    }

    #[test]
    fn a_centred_line() {
        let (_, letters) = set(&mut desk(), b">CC100 >CY-10 AB\nC");
        assert_eq!(letters, [('A', 90, -10, 0), ('B', 100, -10, 0), ('C', 100, 3, 0)]);
    }

    #[test]
    fn numbers_have_no_zeros_in_front() {
        let mut m = desk();
        Store::Saved.set(&mut m, 5, 120);
        Store::Level.set(&mut m, 43, 0x2c);
        Store::Level.set(&mut m, 44, 0x01);
        let digits = |m: &mut Mem, text: &[u8]| -> String {
            m.set_i16(COUNT, 0);
            m.set_u32(NEXT, STORE + 8);
            set(m, text).1.iter().map(|l| l.0).collect()
        };
        assert_eq!(digits(&mut m, b">BG\x05 >BG\x06 "), "1200");
        assert_eq!(digits(&mut m, b">BV\x2b "), "300");
        let level = game(&m) + saved::LEVEL;
        m.set_u32(level, 7);
        assert_eq!(digits(&mut m, b">BV\x2b "), "44");
    }

    #[test]
    fn a_page_waits_and_goes_on() {
        let mut m = desk();
        let (answer, letters) = set(&mut m, b"A>P4 >W1 >CL B");
        assert_eq!((answer, letters.len()), (0, 1));
        assert_eq!((Text(THING.0).time(&m), Text(THING.0).rest(&m)), (1, TEXT + 8));
        // nothing behind it: it does not go on
        let mut m = desk();
        set(&mut m, b"A>W30 ");
        assert_eq!((Text(THING.0).time(&m), Text(THING.0).rest(&m)), (30, 0));
        assert_eq!(set(&mut desk(), b"A>W0 B").0, 4);
        assert_eq!(set(&mut desk(), b"A>P1 >W0 B").0, 1);
    }
}
