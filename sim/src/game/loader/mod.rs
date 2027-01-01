//! Loads a level: opens its pack (`packs`), and does what the table of contents in it says (`contents`), section by section. `stores` lays out
//! the memory, `things` and `models` fill it, `settings` has everything else, and `picture` is what the player sees meanwhile.
//!
//! The level's memory, from the middle of the game's block on: the table of contents, then the voices' and the textures' data, which is
//! overwritten once it was used; then room for the faces of a picture, the stores, the texts, the data that stays, and the banks of the sounds.
pub mod contents;
pub mod models;
pub mod packs;
pub mod picture;
pub mod settings;
pub mod stores;
pub mod things;
pub mod unpacking;

use super::script::fields::fixed;
use super::sound::device::Space;
use super::sound::{bank, speech, system};
use super::{far_things, World};
use crate::gen::Enter;
use crate::mem::Mem;
use contents::{Contents, POINT};
use packs::{kind, Pack};
use stores::{list, put_all, put_faces, Store};

/// Address of the game's block.
const GAME: u32 = 0x52fd00;
/// In it: the table of contents and, behind that, the level's data as long as nobody knows where it goes.
const CONTENTS: u32 = 0x18_0000;
const DATA: u32 = 0x1a_d000;

/// What a load needs of the renderer and of the program. They come from the renderer's crate as long as the port's own code is called there.
#[derive(Clone, Copy)]
pub struct Renderer {
    /// Puts the picture of a texture, by place and number, aside until all are there.
    pub add_picture: fn(&mut World, u32, u32),
    /// Makes the textures of the level.
    pub make_textures: fn(&mut World),
    /// Notes how the faces of a mesh use the textures; that decides how each is made.
    pub note_textures: fn(&mut World, u32),
    /// The pictures of a mesh change, and come from the textures from this number on: what is noted for them counts for the mesh's, too.
    pub share_textures: fn(&mut World, u32, u16),
    /// Makes the buffers of a sample.
    pub load_sample: fn(&mut World, u32) -> u32,
    pub speech_language: speech::Language,
}

/// A piece of the level's data.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Piece {
    pub offset: u32,
    pub size: i32,
}

/// A load that goes on.
pub struct Loading<'a> {
    pack: Pack,
    contents: Contents,
    renderer: &'a Renderer,
    /// room for a chunk before it is unpacked
    space: u32,
    /// where the data is that the table of contents speaks of
    data: u32,
    /// the first place behind everything that stays
    end: u32,
    area: things::Area,
    sizes_known: bool,
    /// the voices were read, and the room for the faces has its place already
    has_voices: bool,
    /// where in the data the banks of the whole game are, until they have their place
    banks: Option<u32>,
    has_banks: bool,
    /// the texts at the place they were unpacked to, until they are moved
    texts: Option<Piece>,
    /// the last mesh a thing got whose textures can change
    changing_mesh: u32,
    /// the room that is being made
    room: super::pose::Limb,
}

mod section {
    pub const SOUNDS: u8 = 0;
    pub const MUSIC: u8 = 5;
    pub const THING: u8 = 7;
    pub const PATTERN: u8 = 8;
    pub const ZONE: u8 = 9;
    pub const THING_2: u8 = 10;
    pub const ROOM: u8 = 0x20;
    pub const MODEL: u8 = 0x22;
    pub const PICTURES: u8 = 0x29;
    pub const FLOORS: u8 = 0x36;
    pub const SETTINGS: u8 = 0x3b;
    pub const LOADING_PICTURE: u8 = b'E';
    pub const DEMO: u8 = 0x47;
    pub const TEXTS: u8 = 0x49;
}

/// The host asks which of these are running: whether a load goes on, and whether it is a level or a picture that is loaded. So they stay in the
/// list of running functions under the original's numbers.
pub mod running {
    pub const LOAD: u32 = 0x42e7a0;
    pub const PICTURE_OF_LEVEL: u32 = 0x430e60;
    pub const LOGO: u32 = 0x430f30;
}

/// The languages of the game are numbers from 0 on, English first.
const LANGUAGE: u32 = 0x10050;

fn language(m: &Mem) -> u8 {
    m.u8(m.u32(GAME) + LANGUAGE)
}

/// Loads the level with this number. False: there is no such pack, the player gave up, or it is damaged.
///
/// In these cases the original does not give the room for the chunks back; three megabytes stay taken.
pub fn load(w: &mut World, level: i16, renderer: &Renderer) -> bool {
    const SPACE: u32 = 3_000_000;
    let _running = Enter::new(running::LOAD);
    let work = Space::new(w.m, WORK_SIZE);
    w.out.level_entry(w.m);
    let space = w.out.heap_alloc(w.m, SPACE);
    empty_level(w);
    if !names::open(w, &work, level) {
        return false;
    }
    let game = w.m.u32(GAME);
    let Some(pack) = Pack::open(w, game + CONTENTS) else { return false };
    let mut l = Loading {
        pack,
        contents: Contents::new(game + CONTENTS),
        renderer,
        space,
        data: game + DATA,
        end: game + CONTENTS,
        area: things::Area::none(),
        sizes_known: false,
        has_voices: false,
        banks: None,
        has_banks: false,
        texts: None,
        changing_mesh: 0,
        room: super::pose::Limb(0),
    };
    l.read_first_chunks(w);
    l.follow_contents(w);
    l.finish(w, level);
    true
}

/// The place of a level's entry in the list of all: its file's name, the picture for its load, and whether it was loaded before.
pub fn level_entry(level: i32) -> u32 {
    const LEVELS: u32 = 0x4ad380;
    const SIZE: i32 = 0x10;
    LEVELS.wrapping_add(level.wrapping_mul(SIZE) as u32)
}

/// Forgets the level before.
fn empty_level(w: &mut World) {
    const HEALTH: u32 = 0x10041;
    const HEALTH_AT_START: u8 = 6;
    const LAST_LANGUAGE: u8 = 5;
    const VARIABLES: u32 = 0x4b2260;
    const EYE: u32 = 0x4b38c0;
    const TEXTS: u32 = 0x4b3a04;
    /// the volume of the music, saved with the game, and the one the level before wanted
    const MUSIC_VOLUME: u32 = 0x100e6;
    const OF_LEVEL: u32 = 0x4b2374;

    w.m.set_u32(system::SAMPLES_OF_GAME, 1);
    // Nobody looks at this one.
    w.m.set_u16(0x4b3170, 1);
    for i in 0..0x100 {
        w.m.set_u8(VARIABLES + i, 0);
    }
    for i in 0..3 {
        w.m.set_u32(EYE + 4 * i, 0);
    }
    for first in [list::THINGS, list::PATTERNS, list::MODELS, list::ZONES, TEXTS] {
        w.m.set_u32(first, 0);
    }
    system::set_up(w);
    bank::forget_sounds(w.m);

    let game = w.m.u32(GAME);
    if (w.m.u8(game + HEALTH) as i8) < 1 {
        w.m.set_u8(game + HEALTH, HEALTH_AT_START);
    }
    if language(w.m) > LAST_LANGUAGE {
        w.m.set_u8(game + LANGUAGE, 0);
    }
    let of_level = w.m.u8(OF_LEVEL);
    w.m.set_u8(game + MUSIC_VOLUME, of_level);
    Pack::nothing_done(w.m);
    // Nor at this one.
    w.m.set_u32(0x4b3e4c, 0);
}

/// Work space of the original where the host reads a file's name and writes a text; the comparison with the generated code wants the host's calls
/// with the same addresses.
const WORK_SIZE: u32 = 0x360;

/// The name of a level's file.
mod names {
    use super::*;

    const NAME: u32 = 0x138;
    const MESSAGE: u32 = 0x258;
    const MESSAGE_SIZE: u32 = 0x104;

    /// 1 = a loading picture is loaded, and it has a text: each language has a pack of its own
    pub const PICTURE_WITH_TEXT: u32 = 0x4b1dfc;

    /// The name in the list, without the number at its end that a file has on a disc.
    fn of(m: &Mem, level: i16) -> Vec<u8> {
        const DISC_NUMBER: usize = 2;
        let at = m.u32(level_entry(level as i32));
        let mut name: Vec<u8> = (at..).map(|at| m.u8(at)).take_while(|byte| *byte != 0).collect();
        // Without OpenGL some levels would have packs with fewer colours, "_8"; the port has OpenGL only.
        if m.i32(PICTURE_WITH_TEXT) != 0 {
            let point = name.iter().rposition(|byte| *byte == b'.').expect("a level's file has an ending");
            name.splice(point..point, [b'_', b'0' + language(m)]);
        }
        name.truncate(name.len() - DISC_NUMBER);
        name
    }

    /// Opens the level's file. If it is not there the player is asked for the disc until it is, or until he gives up; then the game ends.
    pub fn open(w: &mut World, work: &Space, level: i16) -> bool {
        const PROGRAM: u32 = 0x4b1ce8;
        /// numbers of the program's texts
        const TEXTS: u32 = 0x45f344;
        const INSERT_DISC: u32 = 0xc;
        /// "%s: %s"
        const QUESTION: u32 = 0x4adaa0;
        const GIVE_UP: u32 = 2;
        const NO_FILE: i32 = -1;
        const FROM_START: u32 = 0;

        mark_as_loaded(w.m, level);
        let name = work.at(NAME);
        for (at, byte) in (name..).zip(of(w.m, level).into_iter().chain([0])) {
            w.m.set_u8(at, byte);
        }
        let mut file = open_file(w, name);
        if file < 0 {
            let (program, number) = (w.m.u32(PROGRAM), w.m.u32(w.m.u32(TEXTS) + INSERT_DISC));
            w.out.load_string(w.m, program, number, work.at(MESSAGE), MESSAGE_SIZE);
            while file < 0 {
                if w.out.ui_message(w.m, QUESTION, &[work.at(MESSAGE), name]) == GIVE_UP {
                    w.m.set_i32(fixed::RUNNING, 0);
                    Pack::set_file(w.m, NO_FILE);
                    return false;
                }
                w.out.cd_find(w.m);
                file = open_file(w, name);
            }
        }
        w.out.fd_seek(w.m, file as u32, 0, FROM_START);
        Pack::set_file(w.m, file);
        true
    }

    fn open_file(w: &mut World, name: u32) -> i32 {
        const READ_BYTES: u32 = 0x8000;
        w.out.fd_open(w.m, name, READ_BYTES, 0) as i32
    }

    /// Nobody asks for it.
    fn mark_as_loaded(m: &mut Mem, level: i16) {
        m.set_u16(level_entry(level as i32) + 6, 1);
    }
}
pub use names::PICTURE_WITH_TEXT;

impl Loading<'_> {
    /// The table of contents, pictures of the PlayStation if there are some, and the first half of the data: the textures and the texts.
    fn read_first_chunks(&mut self, w: &mut World) {
        let to = self.end;
        self.pack.unpack(w, self.space, to, self.pack.chunk(0).packed_size);
        let mut next = 1;
        if self.contents.begins_with(w.m, section::LOADING_PICTURE) {
            while let Some(kind) = self.contents.next_record(w.m) {
                if kind == section::LOADING_PICTURE {
                    self.contents.read(w.m, 1);
                    self.read_loading_picture(w, next);
                    next += 1;
                }
            }
        }
        self.pack.unpack(w, self.space, self.data, self.pack.chunk(next).packed_size);
    }

    /// The PlayStation's picture for this load. The PC has packs of their own for these and puts the first texture over it.
    fn read_loading_picture(&self, w: &mut World, chunk: usize) {
        const TEXTURES: u32 = 0x4b1cb8;
        /// an address of the PlayStation's program; its head goes there
        const HEAD: u32 = 0x4b3b00;
        let to = w.m.u32(TEXTURES);
        self.pack.read(w, to, self.pack.chunk(chunk).size);
        w.m.set_u32(to, HEAD);
    }

    fn follow_contents(&mut self, w: &mut World) {
        loop {
            match self.contents.next(w.m) {
                b'/' => break,
                b'-' => self.read_section(w),
                b'K' => self.read_voices(w),
                b',' => self.read_data(w),
                _ => {}
            }
        }
    }

    fn read_section(&mut self, w: &mut World) {
        loop {
            match self.contents.next(w.m) {
                POINT => {}
                section::SOUNDS => settings::read_sounds(w, self),
                section::MUSIC => settings::read_music(w.m, self),
                section::THING | section::THING_2 => things::read_thing(w, self, list::THINGS),
                section::PATTERN => things::read_thing(w, self, list::PATTERNS),
                section::ZONE => things::read_zone(w.m, self),
                section::ROOM => models::read_room(w, self),
                section::MODEL => models::read_model(w, self),
                section::PICTURES => models::read_pictures(w, self),
                section::FLOORS => settings::read_floors(w.m, self),
                section::SETTINGS => settings::read_settings(w, self),
                section::DEMO => settings::read_demo(w.m, self),
                section::TEXTS => settings::read_texts(w.m, self),
                // Nothing is known of it, not even its length: the next byte is taken for a kind.
                _ => continue,
            }
            return;
        }
    }

    /// The voices of the level in the language that is spoken. The room for faces comes before them, so it gets its place now.
    fn read_voices(&mut self, w: &mut World) {
        self.has_voices = true;
        self.end = put_faces(w.m, self.end);
        self.move_texts(w.m);
        self.data = self.end;
        let language = (self.renderer.speech_language)(w.m) as usize;
        self.pack.unpack_voices(w, self.space, self.data, language);
    }

    /// All sizes are known: gives every store its place and reads the second half of the data behind them.
    fn read_data(&mut self, w: &mut World) {
        // The original goes round in circles for ever here.
        assert!(self.sizes_known, "a level has to say how large its stores are before its data comes");
        if !self.has_voices {
            self.end = put_faces(w.m, self.end);
        }
        self.end = put_all(w.m, self.end);
        self.area = things::Area::begin(w.m);
        self.move_texts(w.m);
        empty_stores(w);

        let found = self.pack.find(w.m, kind::DATA);
        self.data = self.end;
        if let Some(offset) = self.banks.take() {
            put_banks(w.m, self.data.wrapping_add(offset));
        }
        stores::make_room_thing(w.m);
        stores::make_counter_things(w.m);
        self.pack.unpack(w, self.space, self.data, found.packed_size);
    }

    /// Moves the texts to the end of what stays. The two places may cover each other.
    fn move_texts(&mut self, m: &mut Mem) {
        const TEXTS: u32 = 0x4b3a04;
        if let Some(texts) = self.texts.take_if(|texts| texts.size != 0) {
            m.move_bytes(self.end, texts.offset, texts.size as u32);
            m.set_u32(TEXTS, self.end);
            self.end = self.end.wrapping_add(texts.size as u32);
        }
    }

    fn finish(self, w: &mut World, level: i16) {
        const NAME_OF_LEVEL: u32 = 0x52fbc0;
        const MOTORS_READY: u32 = 0x4b3240;
        let mut to = NAME_OF_LEVEL;
        let mut from = w.m.u32(level_entry(level as i32));
        loop {
            let byte = w.m.u8(from);
            w.m.set_u8(to, byte);
            if byte == 0 {
                break;
            }
            (to, from) = (to + 1, from + 1);
        }
        (self.renderer.make_textures)(w);
        if self.space != 0 {
            w.out.heap_free(w.m, self.space);
        }
        self.pack.close(w);
        if self.has_banks {
            let banks = w.m.u32(BANKS);
            bank::Banks::Game.load(w.m, banks);
        }
        w.m.set_u8(packs::MODE, packs::mode::NOTHING);
        // Nobody looks at this one.
        w.m.set_u8(0x4b3a9e, 0);
        w.m.set_u8(MOTORS_READY, 0);
    }
}

/// Where the banks of the whole game are.
const BANKS: u32 = 0x4b364c;

fn put_banks(m: &mut Mem, at: u32) {
    // Two more places nobody looks at.
    for (place, address) in [(BANKS, at), (0x4b2494, at), (0x4b2470, at.wrapping_add(8))] {
        m.set_u32(place, address);
    }
}

/// Everything in the stores is free. The player can ask for more parts than the level has; then their store is another one.
fn empty_stores(w: &mut World) {
    stores::THINGS.clear(w.m);
    far_things::make_room(w.m);
    let others: [Store; 5] = [stores::PARTS, stores::ANIMATIONS, stores::MODELS, stores::LINKS, stores::ZONES];
    for store in others {
        store.clear(w.m);
    }
    stores::clear_area(w.m);
}
