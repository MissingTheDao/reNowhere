//! The letters of a level: a sheet of small pictures, and their colours. On the PlayStation a letter is coloured by one of several rows of
//! colours, which the letters' own sheet and those of four more patterns name. The PC tints its white letters instead (`drawing`). All it
//! still needs of the rows is the first one: as long as that is 0, they have not been looked up in this level.
use super::super::animation::find_entry;
use super::super::flat_animation::{OfSheet, Picture, Sheet, SHEET};
use super::super::kinds::{playing, Entry};
use super::super::leaving::take_out;
use super::super::object::Object;
use super::super::{pool, World};
use crate::mem::Mem;

/// The pattern of a text. Its sheet has the letters.
pub const TEXT: i16 = 0x44;
/// The places of the rows in the PlayStation's picture memory.
const ROWS: u32 = 0x4b39e0;
/// Patterns for the letters in the colours 1 to 4.
const TINTED: [(u32, i16); 4] = [(1, 0x303), (2, 0x302), (3, 0x312), (4, 0x301)];
/// Letters that are pictures of buttons, each with colours of its own.
const BUTTONS: [(u8, u8); 8] = [(103, 5), (104, 6), (105, 7), (106, 8), (108, 9), (107, 10), (109, 11), (110, 12)];

/// The picture of a letter. `shape` counts from 1; 0 is no letter, but the original draws it for a digit without a picture: it takes the
/// bytes before the first one.
pub fn picture(first: u32, shape: u8) -> Picture {
    numbered(first, (shape as u32).wrapping_sub(1))
}

fn numbered(first: u32, number: u32) -> Picture {
    const SIZE: u32 = 0x10;
    Picture(number.wrapping_mul(SIZE).wrapping_add(first))
}

/// The colour of a letter that is a button. None: it is a usual one.
pub fn of_button(shape: u8) -> Option<u8> {
    BUTTONS.iter().find(|(button, _)| *button == shape).map(|&(_, colour)| colour)
}

pub fn are_known(m: &Mem) -> bool {
    m.u16(ROWS) != 0
}

/// Looks the rows up. Each pattern is made into a thing for that, which goes again at once.
pub fn look_up(w: &mut World) {
    match pool::make(w.m, TEXT, None, None) {
        Some(o) => {
            let first = take_sheet(w.m, o);
            note(w.m, 0, numbered(first, 0));
            for (shape, colour) in BUTTONS {
                note(w.m, colour as u32, picture(first, shape));
            }
            take_out(w, o);
        }
        // They are looked up again for the next text then.
        None => w.m.set_u16(ROWS, 0),
    }
    for (colour, id) in TINTED {
        match pool::make(w.m, id, None, None) {
            Some(o) => {
                note_of(w.m, o, colour, 0);
                take_out(w, o);
            }
            None => w.m.set_u16(ROWS + 2 * colour, 0),
        }
    }
}

/// Notes the row of one picture of a thing for a colour.
pub fn note_of(m: &mut Mem, o: Object, colour: u32, number: u16) {
    let first = take_sheet(m, o);
    note(m, colour, numbered(first, number as u32));
}

fn note(m: &mut Mem, colour: u32, picture: Picture) {
    let row = picture.colours(m);
    m.set_u16(ROWS + 2 * colour, row);
}

/// Notes in the thing which sheet it has. The answer: where the sheet's first picture is.
pub fn take_sheet(m: &mut Mem, o: Object) -> u32 {
    let entry = find_entry(m, o, SHEET).expect("letters without a sheet");
    let sheet = Sheet(Entry(entry).data(m));
    OfSheet(playing(o).0).set_sheet(m, sheet.0);
    sheet.first(m)
}
