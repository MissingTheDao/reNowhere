//! The stores of a level: one for each sort of record, with a fixed number of places. The table of contents says how many. They lie one behind
//! the other behind the room for the picture's faces, and behind them come the texts and the level's data.
use super::super::object::Object;
use super::super::pool::{append, last};
use crate::mem::Mem;

const FREE: u32 = 1;

/// A store: where its address and its number of places are kept, and the size of a record.
#[derive(Clone, Copy)]
pub struct Store {
    first: u32,
    count: u32,
    pub size: u32,
}

pub const THINGS: Store = Store { first: 0x4b24a0, count: 0x4b28c0, size: 500 };
pub const ANIMATIONS: Store = Store { first: 0x4b3164, count: 0x4b3774, size: 0x14 };
pub const PARTS: Store = Store { first: 0x4b2240, count: 0x4b2244, size: 0xb8 };
pub const MODELS: Store = Store { first: 0x4b3b70, count: 0x4b3644, size: 0x58 };
/// What a thing can look like: links to models.
pub const LINKS: Store = Store { first: 0x4b3a98, count: 0x4b2376, size: 0xc };
pub const ZONES: Store = Store { first: 0x4b374c, count: 0x4b322c, size: 0x3c };

/// Room for records of many sizes, and for the letters of a picture.
pub const AREA: u32 = 0x4b3a00;
pub const AREA_SIZE: u32 = 0x4b247c;
pub const LETTERS: u32 = 0x4b373c;
pub const LETTER_COUNT: u32 = 0x4b3640;
const LETTER_SIZE: i32 = 8;

/// Lists of the level.
pub mod list {
    /// everything that is there
    pub const THINGS: u32 = 0x4b3740;
    /// what new things are copied from
    pub const PATTERNS: u32 = 0x4b2390;
    pub const MODELS: u32 = 0x4b371c;
    pub const ZONES: u32 = 0x4b3238;
    pub const COUNTERS: u32 = 0x4b2164;
}

impl Store {
    pub fn first(self, m: &Mem) -> u32 {
        m.u32(self.first)
    }

    pub fn count(self, m: &Mem) -> i16 {
        m.i16(self.count)
    }

    pub fn move_to(self, m: &mut Mem, first: u32) {
        m.set_u32(self.first, first);
    }

    pub fn set_count(self, m: &mut Mem, count: i16) {
        m.set_i16(self.count, count);
    }

    fn bytes(self, m: &Mem) -> i32 {
        (m.i16(self.count) as i32).wrapping_mul(self.size as i32)
    }

    /// Gives the store its place and answers with the one behind it.
    fn put(self, m: &mut Mem, at: u32) -> u32 {
        m.set_u32(self.first, at);
        at.wrapping_add(self.bytes(m) as u32)
    }

    pub fn clear(self, m: &mut Mem) {
        let (first, bytes) = (self.first(m), self.bytes(m));
        clear(m, first, self.size, bytes);
    }

    /// Takes the first free place. The original goes round in circles for ever if there is none.
    pub fn take(self, m: &mut Mem) -> u32 {
        let (first, bytes) = (self.first(m), self.bytes(m));
        take(m, first, self.size, bytes).expect("a store of the level is too small")
    }

    /// Takes a place and hangs it at the end of a list.
    pub fn take_for(self, m: &mut Mem, list: u32) -> u32 {
        let new = self.take(m);
        append(m, list, 0, new);
        new
    }

    /// The first record that is in use and fits.
    fn find(self, m: &Mem, fits: impl Fn(u32) -> bool) -> Option<u32> {
        let first = self.first(m);
        (0..m.i16(self.count).max(0) as u32).map(|i| first + i * self.size).find(|&at| m.u32(at + 4) & FREE == 0 && fits(at))
    }
}

/// Empties all places and marks them as free.
pub fn clear(m: &mut Mem, first: u32, size: u32, bytes: i32) {
    for place in places(first, size, bytes) {
        for i in 0..size {
            m.set_u8(place + i, 0);
        }
        m.set_u32(place + 4, FREE);
    }
}

/// Takes the first free place. Only its two first numbers are emptied.
pub fn take(m: &mut Mem, first: u32, size: u32, bytes: i32) -> Option<u32> {
    let place = places(first, size, bytes).find(|&at| m.u32(at + 4) & FREE != 0)?;
    m.set_u32(place + 4, 0);
    m.set_u32(place, 0);
    Some(place)
}

/// Hangs a record behind the last one of a list that has at least one.
pub fn append_to(m: &mut Mem, first: u32, new: u32) {
    let before = last(m, first);
    m.set_u32(before, new);
    m.set_u32(new, 0);
}

fn places(first: u32, size: u32, bytes: i32) -> impl Iterator<Item = u32> {
    let end = first.wrapping_add(bytes as u32);
    std::iter::successors(Some(first), move |at| Some(at + size)).take_while(move |at| *at < end)
}

/// A model of the level by its number.
pub fn model(m: &Mem, number: u32) -> Option<u32> {
    const NUMBER: u32 = 0xc;
    MODELS.find(m, |at| m.u32(at + NUMBER) == number)
}

/// How many places there are, as the table of contents says it.
pub struct Sizes {
    pub animations: i16,
    pub parts: i16,
    pub models: i16,
    pub things: i16,
    pub links: i16,
    pub zones: i16,
    pub area: i32,
    /// in bytes
    pub faces: u32,
    /// in bytes; a store the PC does not use
    pub unused: u32,
    pub letters: i16,
}

/// Room for the faces of a picture, its beginning and its end as the drawing sees it.
const FACES_SIZE: u32 = 0x4b38a4;
const FACES: u32 = 0x4b2364;
const FACES_FIRST: u32 = 0x4b3450;
const FACES_LAST: u32 = 0x4b372c;
/// Where the next face goes.
const NEXT_FACE: u32 = 0x4efb8c;
const UNUSED: u32 = 0x4b3734;
const UNUSED_SIZE: u32 = 0x4b3744;

impl Sizes {
    /// Notes the sizes, with more places than the level asks for: things and their parts come and go while it is played.
    pub fn note(&self, m: &mut Mem) {
        const MORE: i16 = 100;
        const MORE_LETTERS: i16 = 500;
        const LEAST_LETTERS: i16 = 300;
        const MORE_AREA: i32 = 20_000;
        ANIMATIONS.set_count(m, self.animations);
        PARTS.set_count(m, self.parts.wrapping_add(MORE));
        THINGS.set_count(m, self.things.wrapping_add(MORE));
        LINKS.set_count(m, self.links.wrapping_add(MORE));
        MODELS.set_count(m, self.models.wrapping_add(MORE));
        ZONES.set_count(m, self.zones);
        m.set_i16(LETTER_COUNT, self.letters.wrapping_add(MORE_LETTERS).max(LEAST_LETTERS));
        m.set_i32(AREA_SIZE, self.area.wrapping_add(MORE_AREA));
        m.set_u32(FACES_SIZE, self.faces & !7);
        m.set_u32(UNUSED_SIZE, self.unused);
    }
}

/// Puts the room for the faces at `at` and answers with the place behind it.
pub fn put_faces(m: &mut Mem, at: u32) -> u32 {
    m.set_u32(FACES, at);
    at.wrapping_add(m.u32(FACES_SIZE))
}

/// Gives everything its place from `at` on, and answers with the one behind all.
pub fn put_all(m: &mut Mem, at: u32) -> u32 {
    /// What the drawing leaves free at the end of the room for faces.
    const KEPT_FREE: u32 = 0x400;
    let faces = m.u32(FACES);
    let last = faces.wrapping_add(m.u32(FACES_SIZE)).wrapping_sub(KEPT_FREE);
    for (place, address) in [(FACES_FIRST, faces), (NEXT_FACE, faces), (FACES_LAST, last)] {
        m.set_u32(place, address);
    }
    // Two copies that nobody looks at.
    m.set_u32(0x4b2a50, last);
    m.set_u32(0x4b2a54, last);

    let mut at = put_drawing_order(m, at);
    for store in [THINGS, ANIMATIONS, PARTS, MODELS, LINKS, ZONES] {
        at = store.put(m, at);
    }
    m.set_u32(AREA, at);
    at = at.wrapping_add(m.u32(AREA_SIZE));
    m.set_u32(LETTERS, at);
    at = at.wrapping_add((m.i16(LETTER_COUNT) as i32).wrapping_mul(LETTER_SIZE) as u32);
    let unused = m.u32(UNUSED_SIZE);
    m.set_u32(UNUSED, if unused == 0 { 0 } else { at });
    at.wrapping_add(unused)
}

/// The lists by distance the PlayStation draws from: for the picture, the counters and the shadows, three of each. The PC sorts otherwise and
/// only takes their addresses along.
fn put_drawing_order(m: &mut Mem, at: u32) -> u32 {
    const COPIES: u32 = 3;
    const NEXT: u32 = 0x14;
    const BYTES: u32 = 0x1400;
    /// where the entry is, how many bits a distance has, and where its lists begin
    const LISTS: [(u32, u32, u32); 3] = [(0x4b3660, 9, 0), (0x4b36a0, 8, 0x800), (0x4b36e0, 9, 0xc00)];
    for i in 0..COPIES {
        for (entry, bits, begin) in LISTS {
            m.set_u32(entry + NEXT * i, bits);
            m.set_u32(entry + NEXT * i + 4, at.wrapping_add(BYTES * i + begin));
        }
    }
    at.wrapping_add(COPIES * BYTES)
}

pub fn clear_area(m: &mut Mem) {
    let (area, size) = (m.u32(AREA), m.u32(AREA_SIZE));
    for i in 0..size {
        m.set_u8(area + i, 0);
    }
}

const IN_LEVEL: u32 = 2;

fn add_flag(m: &mut Mem, o: Object) {
    let status = o.status(m) | IN_LEVEL;
    o.set_status(m, status);
}

/// The thing whose parts are the rooms of the level. It is there before all others.
pub fn make_room_thing(m: &mut Mem) {
    const ROOMS: u32 = 0x4b39b4;
    const ID: u16 = 5;
    const KIND: i16 = 7;
    let o = Object(THINGS.take_for(m, list::THINGS));
    m.set_u32(ROOMS, o.0);
    o.set_id(m, ID);
    o.set_presence(m, 0);
    o.set_kind(m, KIND);
    add_flag(m, o);
}

/// The thing that has the counters done, and the 47 things they are made of.
pub fn make_counter_things(m: &mut Mem) {
    const COUNTERS: u32 = 0x4b39c4;
    const PRESENCE: i16 = 5;
    const KIND: i16 = 6;
    /// Rules for being awake: always, for a thing of the display.
    const ALWAYS: u16 = 0x40;
    const PLACES: u32 = 0x4b23a0;
    const PLACE_COUNT: u32 = 47;
    const NO_ROOM: i16 = -1;

    let o = Object(THINGS.take_for(m, list::THINGS));
    m.set_u32(COUNTERS, o.0);
    o.set_id(m, 0);
    o.set_presence(m, PRESENCE);
    o.set_kind(m, KIND);
    add_flag(m, o);
    o.set_traits(m, 0);
    o.set_traits_2(m, 0);
    o.set_wake_rules(m, ALWAYS);
    o.set_parts_address(m, 0);

    m.set_u32(list::COUNTERS, 0);
    for i in 0..PLACE_COUNT {
        let part = Object(THINGS.take_for(m, list::COUNTERS));
        m.set_u32(PLACES + 4 * i, part.0);
        part.set_wake_rules(m, 1);
        part.set_room(m, NO_ROOM);
        part.set_parts_address(m, 0);
    }
}

/// The first script variable of the level goes to 0. The loader has emptied all of them just before.
pub fn clear_first_variable(m: &mut Mem) {
    m.set_u8(0x4b2260, 0);
}
