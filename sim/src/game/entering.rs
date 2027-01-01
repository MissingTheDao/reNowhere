//! From one level to the next: everything goes back to its start, the picture for the wait is shown, and the level is loaded. And what is done
//! once when the program starts.
use super::loader::{self, level_entry, packs, running, Renderer};
use super::script::fields::{fixed, game};
use super::sound::{music, speech, system};
use super::{floor, pad_port, World};
use crate::gen::Enter;
use crate::mem::Mem;

/// More of the renderer.
#[derive(Clone, Copy)]
pub struct Textures {
    /// Gives the textures of the level back.
    pub free: fn(&mut World),
    /// Takes room for them, once.
    pub take_room: fn(&mut World),
    /// Forgets all of them, without giving anything back.
    pub forget: fn(&mut World),
}

/// Places of the renderer's tables.
mod table {
    /// The textures: 2000 rows of 48 bytes.
    pub const ROWS: u32 = 0x52fd60;
    pub const ROW_SIZE: u32 = 0x30;
    pub const ROW_COUNT: u32 = 2000;
    /// In a row: the next one of its chain, 0 = none; its marks.
    pub const NEXT_OF_CHAIN: u32 = 0x12;
    pub const MARKS: u32 = 0x24;
    /// In a row: where its picture is. Only the first row's is set here.
    pub const PICTURE: u32 = 0x2c;

    /// How many rows of textures there are.
    pub const TEXTURE_COUNT: u32 = 0x4b1c8c;
    /// The textures of a level as they come from its data, and where the next one goes.
    pub const PICTURES: u32 = 0x4b1cb8;
    pub const NEXT_PICTURE: u32 = 0x4b1cbc;
    pub const FIRST_PICTURE: u32 = 0x4b1ca4;

    pub const CORNER_COUNT: u32 = 0x623654;
    pub const SECOND_CORNER_COUNT: u32 = 0x623650;
    /// For each texture its lists of faces.
    pub const FACE_LISTS: (u32, u32) = (0x4e7dc0, 0x7d00);
    /// Which row is shown for a texture; one that nobody looks at; the rows with something to draw, solid and seen through.
    pub const OTHERS: [(u32, u32); 4] = [(0x4e5e80, 4 * 2000), (0x7bd980, 4 * 0x222e), (0x622600, 4000), (0x621620, 4000)];
}

/// Numbers of the running level that begin with 0, by their size. Those without a name are looked at by nobody.
mod number {
    pub const WORDS: [u32; 17] = [
        super::fixed::LEAVE,
        0x4b2368, // which half of a double step it is
        0x4b39b0, // steps since the last picture
        0x4b39dc, // how many rooms are seen
        0x4b3444, // Bugs' last animation
        0x4b3738, // how dark it is
        0x4b39e0, // the first texture of the letters
        0x4b39c0, // steps without a picture, for the frame around the steps
        0x4b24a8,
        0x4b2168,
        0x4b3250,
        0x4b39ce,
        0x4b3642,
        0x4b39d2,
        0x4b2498,
        0x4b344c,
        0x4b344e,
    ];
    /// The clocks a level shows count steps here.
    pub const CLOCKS: [u32; 4] = [0x4b39be, 0x4b3648, 0x4b3168, 0x4b3654];
    pub const BYTES: [u32; 5] = [
        super::fixed::FADE,
        0x4b322a, // the bar for a strong enemy is there
        0x4b39d0, // Bugs' sounds that go on
        0x4b28cd,
        0x4b39d5,
    ];
    pub const LONGS: [u32; 5] = [
        0x4b3fc0, // a page of the pause menu is open
        0x4b324c, // Bugs
        0x4b39b8, // what the camera follows
        0x4b2164, // the things of the counters
        0x4b3248, // the floor Bugs is on
    ];
    /// The numbers the counters show; this one is none, so each comes at once.
    pub const SHOWN: [u32; 11] =
        [0x4b28ce, 0x4b2360, 0x4b3a08, 0x4b39fc, 0x4b39c2, 0x4b214c, 0x4b316c, 0x4b3a9f, 0x4b3730, 0x4b39cc, 0x4b3646];
    pub const NOT_SHOWN: u8 = 0xff;
}

fn clear(m: &mut Mem, at: u32, size: u32) {
    for at in (at..at + size).step_by(4) {
        m.set_u32(at, 0);
    }
}

/// The room Bugs was in last: none.
const LAST_ROOM: u32 = 0x4b3b76;
const NO_ROOM: i16 = -1;
/// How far the stick has to be from its middle to count.
const DEAD_RANGE: u32 = 0x4b3234;
const DEAD: i16 = 0x32;

/// Puts everything of the running level back to its start.
pub fn reset(w: &mut World, textures: &Textures) {
    if w.m.i32(table::TEXTURE_COUNT) > 0 {
        (textures.free)(w);
    }
    let m = &mut *w.m;
    m.set_i32(table::TEXTURE_COUNT, 0);
    let pictures = m.u32(table::PICTURES);
    m.set_u32(table::NEXT_PICTURE, pictures);
    for row in (0..table::ROW_COUNT).map(|i| table::ROWS + table::ROW_SIZE * i) {
        m.set_u16(row + table::NEXT_OF_CHAIN, 0);
        m.set_u32(row + table::MARKS, 0);
    }
    let first = m.u32(table::FIRST_PICTURE);
    m.set_u32(table::ROWS + table::PICTURE, first);
    empty_tables(m);
    clear(m, table::FACE_LISTS.0, table::FACE_LISTS.1);

    pad_port::clear_packets(m);
    for at in number::WORDS.into_iter().chain(number::CLOCKS) {
        m.set_u16(at, 0);
    }
    for at in number::BYTES {
        m.set_u8(at, 0);
    }
    for at in number::LONGS {
        m.set_u32(at, 0);
    }
    for at in number::SHOWN {
        m.set_u8(at, number::NOT_SHOWN);
    }
    m.set_i16(LAST_ROOM, NO_ROOM);
    m.set_i16(DEAD_RANGE, DEAD);
    // Two more that nobody looks at.
    m.set_u16(0x4b3720, 0x80);
    m.set_u32(0x4b216c, 0x1e);
    pad_port::use_layout(m);
    stop_clocks(m);
    const EYE_AND_LOOK: (u32, u32) = (0x4b38c0, 4 * 6);
    clear(m, EYE_AND_LOOK.0, EYE_AND_LOOK.1);
}

fn empty_tables(m: &mut Mem) {
    for (at, size) in table::OTHERS {
        clear(m, at, size);
    }
    m.set_u32(table::CORNER_COUNT, 0);
    m.set_u32(table::SECOND_CORNER_COUNT, 0);
}

/// The times the level's scripts have set for the clocks, and what is left of them.
fn stop_clocks(m: &mut Mem) {
    const TIMES: [u32; 2] = [0x10049, 0x10070];
    let game = game(m);
    for at in TIMES {
        for i in 0..4 {
            m.set_u8(game + at + i, 0);
        }
    }
}

/// The number of a level's loading picture, 0 = it has none. It stands in the list of the levels.
fn picture_of(m: &Mem, level: i32) -> i16 {
    m.i16(level_entry(level) + 4)
}

/// Goes back to the start and shows the picture for the load of a level.
pub fn prepare(w: &mut World, level: i32, renderer: &Renderer, textures: &Textures) {
    /// It has no text, so there is only one pack.
    const WITHOUT_TEXT: i16 = 1;
    let _running = Enter::new(running::PICTURE_OF_LEVEL);
    reset(w, textures);
    w.m.set_u8(packs::MODE, packs::mode::NOTHING);
    let picture = picture_of(w.m, level);
    if picture != 0 {
        w.m.set_u8(packs::MODE, packs::mode::NO_PROGRESS);
        let picture = if level == TIME_MACHINE { picture_of_time_machine(w.m) } else { picture };
        if picture != WITHOUT_TEXT {
            w.m.set_i32(loader::PICTURE_WITH_TEXT, 1);
        }
        if !loader::load(w, picture, renderer) {
            // The mark for a picture with text stays set, but the program ends anyway.
            w.m.set_i32(fixed::RUNNING, 0);
            return;
        }
        w.m.set_i32(loader::PICTURE_WITH_TEXT, 0);
        w.m.set_u8(packs::MODE, packs::mode::LEVEL);
    }
    // Nobody looks at this one.
    w.m.set_u8(0x4b3771, 0);
}

/// The level from which Bugs goes to the five times.
const TIME_MACHINE: i32 = 3;

/// On the way there the picture is the one of the time he comes from.
fn picture_of_time_machine(m: &Mem) -> i16 {
    const TIME: u32 = 0x10065;
    const PLAIN: i16 = 1;
    match m.u8(game(m) + TIME) {
        1 => 104, // stone age
        2 => 95,  // middle ages
        3 => 100, // pirates
        4 => 84,  // the thirties
        5 => 89,  // future
        _ => PLAIN,
    }
}

/// Loads the picture of a level entry to be shown as it is: one of the makers' signs at the start of the program.
pub fn load_logo(w: &mut World, level: i32, renderer: &Renderer) {
    let _running = Enter::new(running::LOGO);
    let picture = picture_of(w.m, level);
    if picture != 0 {
        w.m.set_u8(packs::MODE, packs::mode::NO_PROGRESS);
        if !loader::load(w, picture, renderer) {
            w.m.set_i32(fixed::RUNNING, 0);
        }
    }
}

/// Loads a level and lets everything in it take its place. If that fails the program ends.
pub fn load_level(w: &mut World, level: i32, renderer: &Renderer, textures: &Textures) {
    const FLOORS: u32 = 0x4b2490;
    const THINGS: u32 = 0x4b3740;
    reset(w, textures);
    if !loader::load(w, level as i16, renderer) {
        w.m.set_i32(fixed::RUNNING, 0);
        return;
    }
    let floors = w.m.u32(FLOORS);
    floor::set_up(w.m, floors);
    // Through its entry: the renderer asks which function runs.
    let things = w.m.i32(THINGS);
    crate::gen::f_00447d40(w.m, w.sim, w.out, things);
    speech::open(w, renderer.speech_language);
    speech::step(w, renderer.speech_language);
    music::choose(w);
    music::reset(w.m);
}

/// Takes the memory of the game and starts sound and pads, once.
pub fn set_up(w: &mut World, textures: &Textures) {
    const GAME: u32 = 0x52fd00;
    const GAME_SIZE: u32 = 0x40_0000;
    const WORK: u32 = 0x4efac0;
    const WORK_SIZE: u32 = 0x1000;
    const PICTURES_SIZE: u32 = 0x10_0000;
    const FACES: u32 = 0x4e5e44;
    const FACES_SIZE: u32 = 1_000_000;
    const FACES_WAITING: u32 = 0x4e5e40;

    for (at, size) in [(GAME, GAME_SIZE), (WORK, WORK_SIZE), (table::PICTURES, PICTURES_SIZE)] {
        take_memory(w, at, size);
    }
    let pictures = w.m.u32(table::PICTURES);
    w.m.set_u32(table::NEXT_PICTURE, pictures);
    clear(w.m, table::ROWS, table::ROW_SIZE * table::ROW_COUNT);
    (textures.take_room)(w);
    (textures.forget)(w);
    music::allow_all_tracks(w.m);
    pad_port::choose_key_reader(w, true);
    take_memory(w, FACES, FACES_SIZE);
    w.m.set_i32(FACES_WAITING, 0);
    empty_tables(w.m);
    system::set_up(w);
    pad_port::set_up(w);
}

fn take_memory(w: &mut World, at: u32, size: u32) {
    let memory = w.out.heap_alloc(w.m, size);
    w.m.set_u32(at, memory);
}

/// The camera before there is a level: at the middle, looking nowhere.
pub fn begin_view(w: &mut World) {
    const CAMERA: u32 = 0x4b38c0;
    const CAMERA_SIZE: u32 = 0xe8;
    const FOCAL_LENGTH: i32 = 400;
    clear(w.m, CAMERA, CAMERA_SIZE);
    crate::gen::f_0040ceb0(w.m, w.sim, w.out, CAMERA);
    super::picture::lens::set_focal_length(w, FOCAL_LENGTH);
}
