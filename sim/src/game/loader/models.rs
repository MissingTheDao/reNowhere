//! What things look like: meshes, flat pictures, animations and textures of the level's data. The rooms are read here, too; a room becomes a
//! part of the thing with the rooms, not a model.
use super::super::maths::Turn;
use super::super::object::{point, set_turn, short, turn, view};
use super::super::pool::Part;
use super::super::pose::{kind as look, Block, Limb};
use super::super::{leaving, World};
use super::packs::note_size;
use super::stores::{self, list};
use super::{Loading, Piece};
use crate::mem::Mem;

view! {
    /// One of the shapes things have, or one movement of a skeleton.
    Model {
        /// not known
        number_2, set_number_2: u16 at 0x08;
        /// see `sort`
        sort, set_sort: u16 at 0x0a;
        number, set_number: u32 at 0x0c;
        sound_count, set_sound_count: u16 at 0x10;
        event_count, set_event_count: u16 at 0x12;
        /// which animation of its thing it is, or what it is good for
        role, set_role: u16 at 0x4e;
        word_50, set_word_50: u16 at 0x50;
        /// where it lies in the level's data; for a flat picture its record in the store of animations
        data, set_data: u32 at 0x54;
    }
}

/// Values of `Model::sort`.
mod sort {
    pub const ANIMATION: u16 = 1;
    pub const MESH: u16 = 2;
    pub const FLAT: u16 = 4;
    pub const SKELETON: u16 = 0x100;
}

mod record {
    pub const EVENT: u8 = 0x0d;
    pub const PLACE: u8 = 0x10;
    pub const ANGLES: u8 = 0x11;
    pub const SCALE: u8 = 0x12;
    pub const ROOM_NUMBER: u8 = 0x21;
    pub const MESH: u8 = 0x24;
    pub const FLAT: u8 = 0x25;
    /// in no pack of either disc
    pub const NUMBER_2: u8 = 0x26;
    pub const NUMBER: u8 = 0x27;
    pub const SOUND: u8 = 0x28;
    pub const PICTURE: u8 = 0x2a;
    pub const DRAWN_NEARER: u8 = 0x39;
    pub const ANIMATION: u8 = 0x3f;
    pub const SKELETON: u8 = 0x40;
    pub const ROOM_BYTE: u8 = 0x43;
}

pub fn read_model(w: &mut World, l: &mut Loading) {
    let model = Model(stores::MODELS.take_for(w.m, list::MODELS));
    model.set_sound_count(w.m, 0);
    model.set_event_count(w.m, 0);
    while let Some(kind) = l.contents.next_record(w.m) {
        match kind {
            record::MESH => read_mesh(w, l, model, sort::MESH),
            record::SKELETON => read_mesh(w, l, model, sort::SKELETON),
            record::FLAT => read_flat(w.m, l, model),
            record::ANIMATION => {
                let r = l.contents.read(w.m, 12);
                let (word, piece) = (r.u16(0), Piece { offset: r.u32(4), size: r.i32(8) });
                let data = l.place(w.m, piece);
                model.set_data(w.m, data);
                model.set_sort(w.m, sort::ANIMATION);
                model.set_word_50(w.m, word);
            }
            record::NUMBER => {
                let r = l.contents.read(w.m, 4);
                let (role, number) = (r.u16(0), r.u16(2));
                model.set_number(w.m, number as u32);
                model.set_role(w.m, role);
            }
            record::NUMBER_2 => {
                let number = l.contents.read(w.m, 4).u16(0);
                model.set_number_2(w.m, number);
            }
            record::SOUND => add_sound(w.m, l, model),
            record::EVENT => add_event(w.m, l, model),
            _ => {}
        }
    }
}

/// A sound that is heard at a picture of the animation. There is room for four, and no model of the game has more; nothing looks after that.
fn add_sound(m: &mut Mem, l: &mut Loading, model: Model) {
    const SOUNDS: u32 = 0x14;
    const SIZE: u32 = 4;
    let count = model.sound_count(m);
    let to = model.0 + SOUNDS + SIZE * count as u32;
    l.contents.read(m, 3).copy(m, 0, 3, to);
    m.set_u8(to + 3, 0);
    model.set_sound_count(m, count.wrapping_add(1));
}

/// What else happens at a picture of the animation. There is room for three; nothing looks after that either.
fn add_event(m: &mut Mem, l: &mut Loading, model: Model) {
    const EVENTS: u32 = 0x24;
    const SIZE: u32 = 14;
    let count = model.event_count(m);
    let to = model.0 + EVENTS + SIZE * count as u32;
    let r = l.contents.read(m, 12).clone();
    r.copy(m, 0, 10, to);
    // Two bytes become whole numbers.
    m.set_u16(to + 10, r.u8(10) as u16);
    m.set_u16(to + 12, r.u8(11) as u16);
    model.set_event_count(m, count.wrapping_add(1));
}

/// A mesh with its textures.
fn read_mesh(w: &mut World, l: &mut Loading, model: Model, sort: u16) {
    let piece = l.next_piece(w.m);
    let mesh = l.place(w.m, piece);
    model.set_sort(w.m, sort);
    give_addresses(w.m, mesh + 4);
    model.set_data(w.m, mesh + 12);
    (l.renderer.note_textures)(w, mesh);
}

/// Each object of a mesh says where its corners, normals and faces are, counted from the first object. Here these become addresses.
pub fn give_addresses(m: &mut Mem, mesh: u32) {
    const COUNT: u32 = 4;
    const FIRST: u32 = 8;
    const SIZE: u32 = 0x1c;
    const PLACES: [u32; 3] = [0, 8, 0x10];
    let first = mesh + FIRST;
    for i in 0..m.i16(mesh + COUNT).max(0) as u32 {
        for at in PLACES.map(|place| first + SIZE * i + place) {
            let address = m.u32(at).wrapping_add(first);
            m.set_u32(at, address);
        }
    }
}

view! {
    /// An animation of flat pictures.
    Flat {
        /// where the pictures begin
        pictures, set_pictures: u32 at 0x08;
        count, set_count: u16 at 0x0e;
        /// not known
        word_10, set_word_10: u16 at 0x10;
        steps_per_picture, set_steps_per_picture: u16 at 0x12;
    }
}

fn read_flat(m: &mut Mem, l: &mut Loading, model: Model) {
    let piece = l.next_piece(m);
    let flat = Flat(stores::ANIMATIONS.take(m));
    let data = l.place(m, piece);
    model.set_data(m, flat.0);
    model.set_sort(m, sort::FLAT);
    let (half_steps, count, word) = (m.u16(data + 2), m.u16(data + 4), m.u16(data + 0xc));
    flat.set_steps_per_picture(m, half_steps >> 1);
    flat.set_count(m, count);
    flat.set_word_10(m, word);
    flat.set_pictures(m, data + 8);
}

/// A room: it borrows a model until its place is known, the last thing that is told of its shape. Then the model goes back to the store.
pub fn read_room(w: &mut World, l: &mut Loading) {
    const ROOMS: u32 = 0x4b37a0;
    let model = Model(stores::MODELS.take_for(w.m, list::MODELS));
    model.set_sound_count(w.m, 0);
    while let Some(kind) = l.contents.next_record(w.m) {
        match kind {
            record::ROOM_NUMBER => {
                let number = l.contents.read(w.m, 4).u16(0);
                model.set_role(w.m, 0);
                model.set_number(w.m, number as u32);
            }
            record::MESH => read_mesh(w, l, model, sort::MESH),
            record::ANGLES => {
                let r = l.contents.read(w.m, 6).clone();
                l.room = make_room(w.m, model.data(w.m));
                let shape = l.room.block(w.m).shape_address(w.m);
                r.copy(w.m, 0, 6, shape + shape::ANGLES);
                let turned = Turn::z_y_x(short(w.m, shape + shape::ANGLES));
                set_turn(w.m, l.room.block(w.m).placement_address(), &turned);
            }
            record::SCALE => {
                // The original takes the width for all three. In both discs the three numbers of a room are the same.
                let scale = l.contents.read(w.m, 12).i32(0);
                let block = l.room.block(w.m);
                let shape = block.shape_address(w.m);
                for at in [0, 4, 8] {
                    w.m.set_i32(shape + at, scale);
                }
                let scaled = turn(w.m, block.placement_address()).scaled(point(w.m, shape));
                set_turn(w.m, block.placement_address(), &scaled);
            }
            record::PLACE => {
                let r = l.contents.read(w.m, 12).clone();
                let block = l.room.block(w.m);
                let place = block.shape_address(w.m) + shape::PLACE;
                r.copy(w.m, 0, 12, place);
                block.set_place(w.m, point(w.m, place));
                let number = model.number(w.m);
                w.m.set_u32(ROOMS.wrapping_add(number.wrapping_mul(4)), l.room.0);
                let first = w.m.u32(list::MODELS);
                let first = leaving::unlink(w.m, first, model.0);
                w.m.set_u32(list::MODELS, first);
            }
            record::DRAWN_NEARER => l.contents.read(w.m, 2).copy(w.m, 0, 2, l.room.0 + 0xb6),
            record::ROOM_BYTE => l.contents.read(w.m, 1).copy(w.m, 0, 1, l.room.0 + 0xb5),
            _ => {}
        }
    }
}

/// Places in the numbers a placement is made of; the scale comes first.
mod shape {
    pub const ANGLES: u32 = 0x10;
    pub const PLACE: u32 = 0x18;
}

fn make_room(m: &mut Mem, mesh: u32) -> Limb {
    const NO_NUMBER: u32 = u32::MAX;
    // The original goes round in circles for ever if there is none.
    let room = Limb(Part::take(m).expect("no part is left for a room").0);
    // A part begins without any kind, but only the lower byte is touched.
    let kind = room.kind(m) | look::SOLID;
    room.set_kind(m, kind);
    room.set_look(m, 0);
    room.set_number(m, NO_NUMBER);
    room.set_mesh(m, mesh);
    let block: Block = room.block(m);
    block.set_last(m, 0);
    block.set_hangs_on(m, 0);
    block.set_stamp(m, 0);
    room
}

/// The textures of the level: each picture is put aside with its number, and at the end the renderer makes all of them. The number stands where
/// other records have a size, and the original notes it as one.
pub fn read_pictures(w: &mut World, l: &mut Loading) {
    while let Some(kind) = l.contents.next_record(w.m) {
        if kind == record::PICTURE {
            let r = l.contents.read(w.m, 8);
            let (offset, number) = (r.u32(0), r.i32(4));
            let picture = l.place(w.m, Piece { offset, size: number });
            (l.renderer.add_picture)(w, picture, number as u32);
        }
    }
}

impl Loading<'_> {
    /// Reads the place and the size of a piece of the level's data.
    pub fn next_piece(&mut self, m: &Mem) -> Piece {
        let r = self.contents.read(m, 8);
        Piece { offset: r.u32(0), size: r.i32(4) }
    }

    pub fn place(&self, m: &mut Mem, piece: Piece) -> u32 {
        note_size(m, piece.size);
        self.data.wrapping_add(piece.offset)
    }
}
