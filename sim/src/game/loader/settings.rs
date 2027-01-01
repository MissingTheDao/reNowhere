//! What a level says about itself: where the camera begins, fog and shadows, how large the stores have to be, and where its texts, its floors
//! and the recording of a demo are. And its sounds.
use super::super::object::set_point;
use super::super::maths::Point;
use super::super::sound::{bank, bank::Banks, music, system};
use super::super::World;
use super::packs::note_size;
use super::stores::Sizes;
use super::{Loading, Piece};
use crate::mem::Mem;

mod record {
    pub const EYE: u8 = 0x2b;
    pub const LIGHT: u8 = 0x3c;
    pub const FOG: u8 = 0x3d;
    pub const SIZES: u8 = 0x3e;

    pub const FLOORS: u8 = 0x37;
    pub const DEMO: u8 = 0x48;
    pub const TEXTS: u8 = 0x4a;

    pub const BANKS_OF_GAME: u8 = 0x01;
    pub const SAMPLES_OF_GAME: u8 = 0x02;
    pub const SOUND: u8 = 0x04;
    pub const NOTHING: u8 = 0x44;
    pub const BANKS_OF_LEVEL: u8 = 0x4c;
    pub const SAMPLES_OF_LEVEL: u8 = 0x4d;

    pub const MUSIC_OF_ROOM: u8 = 0x06;
}

pub fn read_settings(w: &mut World, l: &mut Loading) {
    const EYE: u32 = 0x4b38c0;
    const LOWEST_SHADOW: u32 = 0x4b2378;
    while let Some(kind) = l.contents.next_record(w.m) {
        match kind {
            record::EYE => {
                let r = l.contents.read(w.m, 12);
                set_point(w.m, EYE, Point::new(r.i32(0), r.i32(4), r.i32(8)));
            }
            record::LIGHT => {
                let r = l.contents.read(w.m, 4);
                w.m.set_i32(LOWEST_SHADOW, r.i16(0) as i32);
                // Two numbers nobody looks at.
                w.m.set_u16(0x4b3170, r.u8(2) as u16);
                w.m.set_u16(0x4b28ca, r.u8(3) as u16);
            }
            record::FOG => {
                let r = l.contents.read(w.m, 6);
                let distances = [r.i16(0), r.i16(2), r.i16(4)];
                set_fog(w, distances);
            }
            record::SIZES => {
                let r = l.contents.read(w.m, 0x1c);
                let sizes = Sizes {
                    animations: r.i16(0),
                    parts: r.i16(2),
                    models: r.i16(4),
                    things: r.i16(6),
                    links: r.i16(8),
                    zones: r.i16(10),
                    area: r.i32(0xc),
                    faces: r.u32(0x10),
                    letters: r.i16(0x14),
                    unused: r.u32(0x18),
                };
                sizes.note(w.m);
                l.sizes_known = true;
            }
            _ => {}
        }
    }
}

/// The distances fog and drawing go by. The pack has them four times as large.
fn set_fog(w: &mut World, [farthest, second, third]: [i16; 3]) {
    const FARTHEST: u32 = 0x4b38a0;
    const FOG_BEGINS: u32 = 0x4b3728;
    const SECOND: u32 = 0x4b237c;
    const THIRD: u32 = 0x4b3a9c;
    const BEFORE: i16 = 0x80;
    w.m.set_i16(SECOND, second / 4);
    w.m.set_i16(THIRD, third / 4);
    w.m.set_i16(FARTHEST, farthest / 4);
    w.m.set_i16(FOG_BEGINS, (farthest / 4).wrapping_sub(BEFORE));
    // Through its entry: the port asks the player's settings there. A negative distance becomes a very large one.
    crate::gen::f_0040cc80(w.m, w.sim, w.out, (farthest / 4) as u16 as i32 * 4);
}

pub fn read_floors(m: &mut Mem, l: &mut Loading) {
    const FLOORS: u32 = 0x4b2490;
    read_place(m, l, record::FLOORS, FLOORS);
}

/// The buttons of a demo. A level that has them is one.
pub fn read_demo(m: &mut Mem, l: &mut Loading) {
    const NEXT_BUTTONS: u32 = 0x4b249c;
    const IS_DEMO: u32 = 0x1004f;
    if read_place(m, l, record::DEMO, NEXT_BUTTONS) {
        let at = m.u32(super::GAME) + IS_DEMO;
        m.set_u8(at, 1);
    }
}

/// Notes at `to` where a piece of the level's data is.
fn read_place(m: &mut Mem, l: &mut Loading, wanted: u8, to: u32) -> bool {
    let mut found = false;
    while let Some(kind) = l.contents.next_record(m) {
        if kind == wanted {
            let piece = l.next_piece(m);
            let place = l.place(m, piece);
            m.set_u32(to, place);
            found = true;
        }
    }
    found
}

/// The texts in the game's language. They lie where everything else goes later, so they are moved once that place is known.
pub fn read_texts(m: &mut Mem, l: &mut Loading) {
    while let Some(kind) = l.contents.next_record(m) {
        if kind == record::TEXTS {
            let (offset, size) = l.contents.read(m, 0x30).of_language(super::language(m) as usize);
            l.texts = Some(Piece { offset: l.data.wrapping_add(offset), size });
        }
    }
}

pub fn read_sounds(w: &mut World, l: &mut Loading) {
    /// where the samples would lie in the PlayStation's memory for sound
    const SAMPLES_AT: u32 = 0x4b2380;
    const FIRST_SAMPLE: i32 = 0x1010;
    /// how many samples come before those of the level
    const SAMPLES_BEFORE: u32 = 0x4b1c80;
    while let Some(kind) = l.contents.next_record(w.m) {
        match kind {
            // They stay at the end of the data, behind room of their own.
            record::BANKS_OF_GAME => {
                let banks = l.next_piece(w.m);
                note_size(w.m, banks.size);
                l.end = l.end.wrapping_add(banks.size as u32);
                l.banks = Some(banks.offset);
                l.has_banks = true;
            }
            record::SAMPLES_OF_GAME => {
                let samples = l.next_piece(w.m);
                let at = l.place(w.m, samples);
                bank::load_samples(w, at, l.renderer.load_sample);
                w.m.set_i32(SAMPLES_AT, FIRST_SAMPLE.wrapping_add(samples.size));
            }
            record::SOUND => {
                // The bytes are used where they are.
                let at = l.contents.place();
                l.contents.read(w.m, 8);
                bank::add_sound(w.m, at);
            }
            record::NOTHING => {
                l.contents.read(w.m, 12);
            }
            record::BANKS_OF_LEVEL => {
                let banks = piece_of_speech(w.m, l);
                let at = l.place(w.m, banks);
                // Three copies of the address that nobody looks at.
                for (copy, address) in [(0x4b236c, at), (0x4b3440, at.wrapping_add(8)), (0x4b3750, at)] {
                    w.m.set_u32(copy, address);
                }
                Banks::Level.load(w.m, at);
                l.end = l.end.wrapping_add(banks.size as u32);
            }
            record::SAMPLES_OF_LEVEL => {
                let samples = piece_of_speech(w.m, l);
                let at = l.place(w.m, samples);
                let place = w.m.u32(SAMPLES_AT);
                w.m.set_u32(0x4b238c, place);
                let before = w.m.u32(system::SAMPLES_OF_GAME);
                w.m.set_u32(SAMPLES_BEFORE, before);
                bank::load_samples(w, at, l.renderer.load_sample);
            }
            _ => {}
        }
    }
}

/// The record's piece for the language that is spoken.
fn piece_of_speech(m: &Mem, l: &mut Loading) -> Piece {
    let (offset, size) = l.contents.read(m, 0x30).of_language((l.renderer.speech_language)(m) as usize);
    Piece { offset, size }
}

/// Which track of the music belongs to which room.
pub fn read_music(m: &mut Mem, l: &mut Loading) {
    music::forget_rooms(m);
    while let Some(kind) = l.contents.next_record(m) {
        if kind == record::MUSIC_OF_ROOM {
            let at = l.contents.place();
            l.contents.read(m, 3);
            music::add_room(m, at);
        }
    }
}
