//! The things of a level, the patterns new ones are made after, and the zones. Most of a record goes into the thing as it is; the lists of
//! what a thing does are put into the area for records of many sizes, one after the other, and then numbers become distances.
use super::super::object::{shape, Object};
use super::super::pool::append;
use super::super::World;
use super::stores::{self, list};
use super::Loading;
use crate::mem::Mem;

/// Kinds of things (`Object::kind`) the loader looks at.
mod kind {
    pub const BUGS: i16 = 0x01;
    pub const FLAT_ACTOR: i16 = 0x02;
    pub const ROPE: i16 = 0x08;
    pub const ACTOR: i16 = 0x0e;
    pub const SHOT: i16 = 0x1f;
    pub const HELD: i16 = 0x22;
}

/// Places in a thing that have other names in other files, or none.
mod field {
    pub const TOUCH_SQUARE: u32 = 0x30;
    pub const CASTS_SHADOW: u32 = 0x3a;
    pub const WAKE_DISTANCE: u32 = 0x3e;
    pub const MODELS: u32 = 0x74;
    pub const STATES: u32 = 0xf4;
    pub const MOVES: u32 = 0xf8;
    pub const TRIGGERS: u32 = 0xfc;
    pub const GROUND_SHORT: u32 = 0x100;
    pub const MOVEMENT: u32 = 0x104;
    pub const TEXTURE_CHANGE: u32 = 0x170;
    pub const LIST: u32 = 0x178;
    pub const LIST_LENGTH: u32 = 0x14a;
}

/// Records of a thing.
mod record {
    pub const CHANGING_TEXTURE: u8 = 0x0b;
    pub const CHANGING_TEXTURE_2: u8 = 0x0c;
    pub const MODEL: u8 = 0x0f;
    pub const PLACE: u8 = 0x10;
    pub const ANGLES: u8 = 0x11;
    pub const SCALE: u8 = 0x12;
    pub const KIND: u8 = 0x13;
    pub const PRESENCE: u8 = 0x15;
    pub const TRAITS: u8 = 0x16;
    /// 0x17 to 0x1a and 0x41 are in no pack of either disc
    pub const MOVEMENT: u8 = 0x17;
    pub const FLAT: u8 = 0x18;
    pub const NOTHING: u8 = 0x19;
    pub const GROUND: u8 = 0x1a;
    pub const BOX_LOW: u8 = 0x1b;
    pub const BOX_HIGH: u8 = 0x1c;
    pub const FIRST_MOVE: u8 = 0x1d;
    pub const VALUE: u8 = 0x1e;
    pub const ROOM: u8 = 0x1f;
    pub const ID: u8 = 0x27;
    pub const MOVE: u8 = 0x30;
    pub const TRIGGER: u8 = 0x31;
    pub const STATE: u8 = 0x32;
    pub const EVENT: u8 = 0x33;
    pub const MOVE_OF_BUGS: u8 = 0x34;
    pub const TRIGGER_OF_BUGS: u8 = 0x35;
    pub const MARGIN: u8 = 0x38;
    pub const DRAWN_NEARER: u8 = 0x39;
    pub const WAKE_RULES: u8 = 0x3a;
    pub const LIST: u8 = 0x41;
    pub const BOX_HIGH_ALONE: u8 = 0x42;
    pub const CASTS_SHADOW: u8 = 0x46;
}

/// The area for records of many sizes, and its next free place.
pub struct Area {
    next: u32,
}

impl Area {
    /// Before the stores have their places there is none.
    pub fn none() -> Area {
        Area { next: 0 }
    }

    pub fn begin(m: &Mem) -> Area {
        Area { next: m.u32(stores::AREA) }
    }

    /// The original goes round in circles for ever if the area is full.
    fn take(&mut self, m: &Mem, size: u32) -> u32 {
        let at = self.next;
        self.next += size;
        let used = self.next.wrapping_sub(m.u32(stores::AREA)) as i32;
        assert!(used < m.i32(stores::AREA_SIZE), "the area for a level's records is too small");
        at
    }

    /// Takes room for a record and hangs it at the end of the list whose first address is at `list`.
    fn take_for(&mut self, m: &mut Mem, list: u32, size: u32) -> u32 {
        let new = self.take(m, size);
        append(m, list, 0, new);
        new
    }
}

/// A thing of the level, or a pattern for new ones.
pub fn read_thing(w: &mut World, l: &mut Loading, list: u32) {
    /// What a thing is given before its records.
    const FALL: i16 = 0xa00;
    const NO_ROOM: i16 = -1;

    let o = Object(stores::THINGS.take_for(w.m, list));
    o.set_fall(w.m, FALL);
    o.set_shape_address(w.m, o.0 + shape::OWN);
    o.set_room(w.m, NO_ROOM);
    while let Some(kind) = l.contents.next_record(w.m) {
        if !read_shape(w.m, l, o, kind) && !read_rules(w.m, l, o, kind) && !read_lists(w.m, l, o, kind) {
            read_looks(w, l, o, kind);
        }
    }
    link(w.m, o);
}

/// Where a thing is, how large, and what can be touched of it.
fn read_shape(m: &mut Mem, l: &mut Loading, o: Object, kind: u8) -> bool {
    match kind {
        record::PLACE => {
            let r = l.contents.read(m, 12);
            r.copy(m, 0, 12, o.0 + shape::OWN + 0x18);
            o.set_ground(m, r.i32(4));
        }
        record::ANGLES => l.contents.read(m, 6).copy(m, 0, 6, o.0 + shape::OWN + 0x10),
        record::SCALE => l.contents.read(m, 12).copy(m, 0, 12, o.0 + shape::OWN),
        record::BOX_LOW => l.contents.read(m, 6).copy(m, 0, 6, o.0 + 0x48),
        record::BOX_HIGH_ALONE => l.contents.read(m, 6).copy(m, 0, 6, o.0 + 0x50),
        record::BOX_HIGH => {
            let r = l.contents.read(m, 8);
            r.copy(m, 0, 6, o.0 + 0x50);
            o.set_width(m, r.u16(6));
            m.set_i32(o.0 + field::TOUCH_SQUARE, square(r.i16(6)));
        }
        // It comes after the box and makes its reach larger.
        record::MARGIN => {
            let margin = l.contents.read(m, 2).i16(0);
            o.set_margin(m, margin);
            let reach = m.i32(o.0 + field::TOUCH_SQUARE).wrapping_add(square(margin));
            m.set_i32(o.0 + field::TOUCH_SQUARE, reach);
        }
        record::GROUND => {
            let ground = l.contents.read(m, 4).u16(0);
            m.set_u16(o.0 + field::GROUND_SHORT, ground);
        }
        record::MOVEMENT => l.contents.read(m, 0x24).copy(m, 0, 0x24, o.0 + field::MOVEMENT),
        _ => return false,
    }
    true
}

fn square(n: i16) -> i32 {
    n as i32 * n as i32
}

/// What a thing is and when it takes part in the level.
fn read_rules(m: &mut Mem, l: &mut Loading, o: Object, kind: u8) -> bool {
    /// How much nearer than its place everything is drawn at least.
    const NEARER: u16 = 0x10;
    match kind {
        record::KIND => {
            let kind = l.contents.read(m, 1).u8(0) as i16;
            o.set_kind(m, kind);
            if kind == kind::BUGS {
                begin_bugs(m, o);
            }
        }
        record::PRESENCE => {
            let presence = l.contents.read(m, 1).u8(0);
            o.set_presence(m, presence as i16);
        }
        record::TRAITS => {
            let r = l.contents.read(m, 8);
            let (traits, traits_2) = (r.u32(0), r.u32(4));
            let more = if has_skeleton(m, o) { SKELETON } else { 0 };
            o.set_traits(m, traits | more);
            o.set_traits_2(m, traits_2);
        }
        record::FIRST_MOVE => {
            let number = l.contents.read(m, 4).u16(0);
            m.set_u16(o.0 + place_of_first_move(o.kind(m)), number);
        }
        record::VALUE => {
            let value = l.contents.read(m, 2).i16(0);
            o.set_value(m, value);
        }
        record::ROOM => {
            let room = l.contents.read(m, 1).u8(0);
            o.set_room(m, room as i16);
        }
        record::ID => {
            let id = l.contents.read(m, 4).u16(0);
            o.set_id(m, id);
        }
        record::DRAWN_NEARER => {
            let nearer = l.contents.read(m, 2).u16(0);
            o.set_drawn_nearer(m, nearer.wrapping_add(NEARER));
        }
        // the rules, and the distance some of them need
        record::WAKE_RULES => l.contents.read(m, 4).copy(m, 0, 4, o.0 + 0x3c),
        record::CASTS_SHADOW => l.contents.read(m, 2).copy(m, 0, 2, o.0 + field::CASTS_SHADOW),
        record::NOTHING => {
            l.contents.read(m, 4);
        }
        _ => return false,
    }
    true
}

/// A bit of `Object::traits`: its first model has a skeleton.
const SKELETON: u32 = 0x20_0000;

fn has_skeleton(m: &Mem, o: Object) -> bool {
    const WITH_SKELETON: u16 = 0x180;
    let link = m.u32(o.0 + field::MODELS);
    link != 0 && m.u16(m.u32(link + 8) + 0xa) & WITH_SKELETON != 0
}

fn begin_bugs(m: &mut Mem, o: Object) {
    const BUGS: u32 = 0x4b324c;
    const PLACE_OF_BUGS: u32 = 0x4b3724;
    /// what the camera looks after
    const FOLLOWED: u32 = 0x4b39b8;
    const ALWAYS_AWAKE: u16 = 0x40;
    const FARTHEST: u16 = 0x3fff;
    m.set_u32(PLACE_OF_BUGS, o.0 + shape::OWN + 0x18);
    m.set_u32(BUGS, o.0);
    m.set_u32(FOLLOWED, o.0);
    o.set_wake_rules(m, ALWAYS_AWAKE);
    m.set_u16(o.0 + field::WAKE_DISTANCE, FARTHEST);
}

/// The kinds keep the number of their first move, or of the text for example, at different places.
fn place_of_first_move(kind: i16) -> u32 {
    match kind {
        kind::ACTOR | kind::SHOT => 0x196,
        kind::ROPE => 0x160,
        _ => 0x17c,
    }
}

/// What a thing does: its states, moves and triggers. Bugs has records of his own for them.
fn read_lists(m: &mut Mem, l: &mut Loading, o: Object, kind: u8) -> bool {
    match kind {
        record::STATE => {
            let to = l.area.take_for(m, o.0 + field::STATES, STATE_SIZE);
            l.contents.read(m, 12).copy(m, 0, 12, to + 4);
        }
        record::MOVE => {
            let to = l.area.take_for(m, o.0 + field::MOVES, MOVE_SIZE);
            let r = l.contents.read(m, 0x20);
            r.copy(m, 0, 6, to + 4);
            // The two bytes in between are not used, and the last two are not there.
            r.copy(m, 8, 2, to + 0xa);
            r.copy(m, 0xc, 0x12, to + 0xc);
        }
        record::TRIGGER => {
            let to = l.area.take_for(m, o.0 + field::TRIGGERS, TRIGGER_SIZE);
            l.contents.read(m, 0x20).copy(m, 0, 0x20, to + 4);
        }
        record::MOVE_OF_BUGS => {
            let to = l.area.take_for(m, o.0 + field::MOVES, 0x1c);
            let r = l.contents.read(m, 0x18);
            r.copy(m, 0, 6, to + 4);
            r.copy(m, 0x10, 2, to + 0xa);
            r.copy(m, 8, 8, to + 0xc);
            r.copy(m, 0x12, 6, to + 0x14);
        }
        record::TRIGGER_OF_BUGS => {
            let to = l.area.take_for(m, o.0 + field::TRIGGERS, 0x2c);
            let r = l.contents.read(m, 0x28);
            r.copy(m, 0, 6, to + 4);
            // These two are the other way round in the pack.
            r.copy(m, 8, 2, to + 0xa);
            r.copy(m, 6, 2, to + 0xc);
            r.copy(m, 0xa, 0xc, to + 0xe);
            r.copy(m, 0x18, 0x10, to + 0x1c);
        }
        record::LIST => read_list(m, l, o),
        _ => return false,
    }
    true
}

/// A row of numbers that ends with a zero. The zero is not copied, but there is room for it, and for one more so that the next record begins
/// at an even place.
fn read_list(m: &mut Mem, l: &mut Loading, o: Object) {
    const MOST: usize = 0x14 / 2;
    let r = l.contents.read(m, 2 * MOST).clone();
    let count = (0..MOST).take_while(|i| r.u16(2 * i) != 0).count();
    let at = l.area.take(m, (count as u32 + 1 & !1) * 2);
    r.copy(m, 0, 2 * count, at);
    m.set_u32(o.0 + field::LIST, at);
    m.set_u8(o.0 + field::LIST_LENGTH, count as u8);
}

/// What a thing looks like.
fn read_looks(w: &mut World, l: &mut Loading, o: Object, kind: u8) {
    const TEXTURES: i16 = 0x100;
    match kind {
        record::MODEL => {
            let number = l.contents.read(w.m, 2).u16(0);
            // The original goes round in circles for ever if there is no such model.
            let model = stores::model(w.m, number as u32).expect("a thing of the level has a model that is not there");
            let link = stores::LINKS.take_for(w.m, o.0 + field::MODELS);
            w.m.set_u32(link + 8, model);
            if w.m.i16(model + 0xa) == TEXTURES {
                l.changing_mesh = model;
            }
        }
        // The mesh with changing pictures that was named last gets them from here.
        record::CHANGING_TEXTURE => {
            let r = l.contents.read(w.m, 4).clone();
            let mesh = w.m.u32(l.changing_mesh + 0x54);
            (l.renderer.share_textures)(w, mesh, r.u16(0));
            r.copy(w.m, 0, 4, o.0 + field::TEXTURE_CHANGE);
        }
        record::CHANGING_TEXTURE_2 => l.contents.read(w.m, 4).copy(w.m, 0, 4, o.0 + field::TEXTURE_CHANGE + 4),
        record::FLAT => read_flat(w.m, l, o),
        _ => {}
    }
}

/// A picture for a thing by the numbers of two models. No pack has this record, and it could not work: the original takes four bytes into its
/// record and twelve more from the one before.
fn read_flat(m: &mut Mem, l: &mut Loading, o: Object) {
    const HERE: u32 = 0x128;
    let r = l.contents.read(m, 4).clone();
    l.contents.pass_over(12);
    m.set_u32(o.0 + 0x118, o.0 + HERE);
    r.copy(m, 0, 2, o.0 + HERE);
    r.copy(m, 4, 4, o.0 + HERE + 2);
    let mesh_of = |m: &Mem, at| m.u32(stores::model(m, r.u32(at)).expect("a picture of the level has a model that is not there") + 0x54);
    let first = mesh_of(m, 8);
    m.set_u32(o.0 + 0x130, first);
    let second = mesh_of(m, 12);
    o.set_status(m, 2);
    m.set_u32(o.0 + 0x134, second);
}

const STATE_SIZE: u32 = 0x10;
const MOVE_SIZE: u32 = 0x20;
const TRIGGER_SIZE: u32 = 0x24;

/// In the pack states, moves and triggers name each other by numbers. For three kinds the numbers become distances from the first record of the
/// list, so that nothing has to be searched while the level runs. Bugs' own lists are searched.
///
/// A number that is not found stays as it is and is taken for a distance later on. On each disc four states name a move and two triggers a
/// state that is not there. So do 135 moves with a trigger; they keep the distance 0, which is the first trigger of the list.
pub fn link(m: &mut Mem, o: Object) {
    if !matches!(o.kind(m), kind::FLAT_ACTOR | kind::ACTOR | kind::HELD) {
        return;
    }
    let [states, moves, triggers] = [field::STATES, field::MOVES, field::TRIGGERS].map(|at| m.u32(o.0 + at));
    each(m, states, |m, state| {
        const MOVES_OF_STATE: u32 = 5;
        const NO_MORE: i16 = -16;
        for at in (0..MOVES_OF_STATE).map(|i| state + 6 + 2 * i) {
            if m.i16(at) == NO_MORE {
                break;
            }
            if let Some(distance) = distance(m, moves, m.u16(at) as u32, MOVE_SIZE) {
                m.set_u16(at, distance as u16);
            }
        }
    });
    each(m, moves, |m, a_move| {
        const FIRST_TRIGGER: u32 = 0xa;
        const DISTANCE: u32 = 0x1e;
        let number = m.u16(a_move + FIRST_TRIGGER);
        if number != 0 {
            if let Some(distance) = distance(m, triggers, number as u32, TRIGGER_SIZE) {
                m.set_u16(a_move + DISTANCE, distance as u16);
            }
        }
    });
    each(m, triggers, |m, trigger| {
        const NEXT_STATE: u32 = 6;
        const HOW: u32 = 0x18;
        /// It has two more states to choose from, with whole numbers.
        const CHOOSES: u8 = 0x20;
        const CHOICES: [u32; 2] = [0x1c, 0x20];
        let number = m.u16(trigger + NEXT_STATE);
        if number != 0 {
            if let Some(distance) = distance(m, states, number as u32, STATE_SIZE) {
                m.set_u16(trigger + NEXT_STATE, distance as u16);
            }
        }
        if m.u8(trigger + HOW) & CHOOSES != 0 {
            for at in CHOICES {
                if let Some(distance) = distance(m, states, m.u32(trigger + at), STATE_SIZE) {
                    m.set_u32(trigger + at, distance);
                }
            }
        }
    });
}

fn each(m: &mut Mem, first: u32, mut then: impl FnMut(&mut Mem, u32)) {
    let mut at = first;
    while at != 0 {
        then(m, at);
        at = m.u32(at);
    }
}

/// How far the record with this number is from the first one of its list, in whole records of its size.
fn distance(m: &Mem, first: u32, number: u32, size: u32) -> Option<u32> {
    let mut at = first;
    while at != 0 && m.u16(at + 4) as u32 != number {
        at = m.u32(at);
    }
    (at != 0).then(|| (at - first) / size * size)
}

/// A zone: a box in the level with what happens to a thing in it.
pub fn read_zone(m: &mut Mem, l: &mut Loading) {
    const EVENTS: u32 = 0x30;
    const EVENT_SIZE: u32 = 0x24;
    const ROOM: u32 = 0x34;
    let zone = stores::ZONES.take_for(m, list::ZONES);
    while let Some(kind) = l.contents.next_record(m) {
        match kind {
            record::PLACE => l.contents.read(m, 12).copy(m, 0, 12, zone + 0x10),
            record::ANGLES => l.contents.read(m, 6).copy(m, 0, 6, zone + 0x20),
            record::TRAITS => l.contents.read(m, 8).copy(m, 0, 8, zone + 8),
            record::BOX_HIGH => {
                let r = l.contents.read(m, 8);
                r.copy(m, 0, 6, zone + 0x28);
                r.copy(m, 6, 2, zone + 0x36);
            }
            record::ROOM => {
                let room = l.contents.read(m, 1).u8(0);
                m.set_u16(zone + ROOM, room as u16);
            }
            record::EVENT => {
                let to = l.area.take_for(m, zone + EVENTS, EVENT_SIZE);
                l.contents.read(m, 0x20).copy(m, 0, 0x20, to + 4);
            }
            _ => {}
        }
    }
}
