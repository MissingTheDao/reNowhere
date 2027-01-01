//! Playing the animations of a thing's model: the pictures, the sounds that belong to them, and what the level's data lets happen at
//! a certain picture: a script, something thrown, Bugs taken along or let off.
use super::contact::holds;
use super::maths::{Point, Short, Turn};
use super::moving::{place, place_block, place_of_part, put_down};
use super::object::{point, set_placement, set_turn, shape, short, state, turn, view, Object};
use super::pool;
use super::sequence::let_go;
use super::World;
use crate::mem::Mem;

view! {
    /// What a thing remembers of its running animation.
    Playing {
        last, set_last: u16 at 0x00;
        picture, set_picture: u16 at 0x02;
        /// pictures to go through at once
        skip, set_skip: u8 at 0x04;
        /// steps a picture stays, and how many are left
        pace, set_pace: u8 at 0x05;
        sound_count, set_sound_count: u8 at 0x07;
        ticks, set_ticks: u8 at 0x08;
        event_count, set_event_count: u8 at 0x09;
        sounds, set_sounds: u32 at 0x0c;
        events, set_events: u32 at 0x10;
        id, set_id: u32 at 0x14;
        flags, set_flags: u32 at 0x18;
        /// the animation's data, the model's skeleton and the next picture in the data
        data, set_data: u32 at 0x1c;
        skeleton, set_skeleton: u32 at 0x20;
        stream, set_stream: u32 at 0x24;
    }
}

/// What the caller asks for, and the state of an animation: the same bits.
pub mod flag {
    pub const AGAIN: u32 = 0x1;
    /// once, then it has ended
    pub const ONCE: u32 = 0x2;
    pub const GO_ON: u32 = 0x4;
    /// from the start, but with the data it has
    pub const SAME_DATA: u32 = 0x8;
    pub const HOLD: u32 = 0x10;
    pub const STOP: u32 = 0x20;
    pub const REPEATED: u32 = 0x80;
    pub const ENDED: u32 = 0x100;
    pub const RUNS: u32 = 0x200;
    pub const END_COUNTS_AS_RUNNING: u32 = 0x800;
    pub const BEGINS: u32 = 0x1000;
    pub const LAST_PICTURE: u32 = 0x2000;
    pub const PARTS_MISSING: u32 = 0x4000;
}

/// Answers of `play`.
pub mod answer {
    pub const STOPPED: i32 = 0x20;
    pub const ENDED: i32 = 0x100;
    pub const RUNS: i32 = 0x200;
    pub const UNKNOWN: i32 = 0x400;
}

/// What happens at a picture. The first two are asked in the order of these bits, not all exclude each other.
pub(super) mod event {
    pub const INTO_THE_HAND: u16 = 0x0001;
    pub const AT_THE_HAND: u16 = 0x0002;
    pub const TAKE_PLAYER: u16 = 0x0004;
    pub const LEAVE_PLAYER: u16 = 0x0008;
    pub const LET_GO: u16 = 0x0020;
    pub const REMOVE_CARRIED: u16 = 0x0040;
    pub const PLAYER_TO_THE_GRIP: u16 = 0x0080;
    pub const HIT_PLAYER: u16 = 0x0100;
    pub const THROW_TILTED: u16 = 0x0200;
    pub const THROW_ASIDE: u16 = 0x0400;
    pub const AT_EVERY_PICTURE: u16 = 0x0800;
    pub const TAKE_FROM_ANYWHERE: u16 = 0x1000;
    pub const WITH_THE_HANDS_TURN: u16 = 0x2000;
    pub const WITHOUT_A_HAND: u16 = 0x4000;
    pub const NOT_CARRIED: u16 = 0x8000;
}

/// Bits of `Object::traits_2`.
const MADE_BY_PLAYER: u32 = 0x2_0000;
const HAS_OWN_TURN: u32 = 0x20;

const SPRITES: u32 = 0x20_0000;
const FULL: Point = Point::new(0x1000, 0x1000, 0x1000);

/// The model's entry for an animation, a skeleton (7) or the pose without one (4).
pub(super) fn find_entry(m: &Mem, o: Object, id: u32) -> Option<u32> {
    let mut link = o.models(m);
    while link != 0 {
        let entry = m.u32(link + 8);
        if m.u16(entry + 0x4e) as u32 == id {
            return Some(entry);
        }
        link = m.u32(link);
    }
    None
}

impl Playing {
    pub(super) fn add_flags(self, m: &mut Mem, f: u32) {
        let f = self.flags(m) | f;
        self.set_flags(m, f);
    }

    pub(super) fn remove_flags(self, m: &mut Mem, f: u32) {
        let f = self.flags(m) & !f;
        self.set_flags(m, f);
    }

    fn answer_at_end(self, m: &Mem) -> i32 {
        if self.flags(m) & flag::END_COUNTS_AS_RUNNING != 0 { answer::RUNS } else { answer::ENDED }
    }

    fn rewind(self, m: &mut Mem) {
        let data = self.data(m);
        let (stream, last) = (m.u32(data + 8), m.u16(data + 0xe).wrapping_sub(1));
        self.set_stream(m, stream);
        self.set_last(m, last);
        self.set_picture(m, 0);
        self.set_ticks(m, 0);
    }

    /// Takes over an entry of the model from its first picture.
    fn begin(self, m: &mut Mem, id: u32, entry: u32, data: u32, asked: u32) {
        self.set_id(m, id);
        self.set_sounds(m, entry + 0x14);
        self.set_events(m, entry + 0x24);
        let (sounds, events, pace) = (m.u8(entry + 0x10), m.u8(entry + 0x12), m.u8(data + 0x12));
        self.set_sound_count(m, sounds);
        self.set_event_count(m, events);
        self.set_data(m, data);
        self.set_skip(m, 0);
        self.set_pace(m, pace);
        self.set_flags(m, asked | flag::BEGINS | flag::RUNS);
        self.rewind(m);
    }
}

/// Goes one step on with an animation, or begins `id` if `asked` says so. `work` is the space the pose still needs from its caller.
pub fn play(w: &mut World, o: Object, p: Playing, id: u32, asked: u32, work: u32) -> i32 {
    if o.traits(w.m) & SPRITES != 0 {
        return super::flat_animation::play(w, o, p, id, asked);
    }
    let flags = p.flags(w.m);
    if asked == 0 {
        if flags & flag::HOLD != 0 {
            return answer::RUNS;
        }
        if flags & flag::ENDED != 0 {
            return p.answer_at_end(w.m);
        }
    } else if asked & flag::STOP != 0 {
        p.set_flags(w.m, flag::ENDED);
        return answer::STOPPED;
    } else if asked & flag::GO_ON != 0 && flags & flag::HOLD != 0 {
        p.remove_flags(w.m, flag::HOLD);
    } else if asked & flag::HOLD != 0 {
        p.add_flags(w.m, flag::HOLD);
        return answer::RUNS;
    }
    p.remove_flags(w.m, flag::BEGINS | flag::LAST_PICTURE);

    let first_time = o.parts_address(w.m) == 0;
    if first_time {
        build_body(w, o, p, work);
    }
    if asked & (flag::AGAIN | flag::ONCE | flag::SAME_DATA) != 0 {
        if asked & flag::SAME_DATA != 0 {
            // The original takes the sounds and events from whatever its register points to here.
            let entry = if first_time { find_entry(w.m, o, 4).unwrap_or(0) } else { w.m.u32(work + 8) };
            let data = p.data(w.m);
            p.begin(w.m, id, entry, data, asked);
        } else {
            let Some(entry) = find_entry(w.m, o, id) else {
                p.set_flags(w.m, flag::ENDED);
                return answer::UNKNOWN;
            };
            let data = w.m.u32(entry + 0x54);
            p.begin(w.m, id, entry, data, asked);
        }
    }

    if p.ticks(w.m) == 0 {
        if !next_picture(w, o, p, work) {
            return end(w.m, p);
        }
        if p.ticks(w.m) == 0 {
            sounds(w, o, p);
            events(w, o, p);
        }
        if p.ticks(w.m) == 0 {
            let (picture, pace) = (p.picture(w.m).wrapping_add(1), p.pace(w.m));
            p.set_picture(w.m, picture);
            p.set_ticks(w.m, pace);
        }
    }
    let ticks = p.ticks(w.m).wrapping_sub(1);
    p.set_ticks(w.m, ticks);
    let (picture, last) = (p.picture(w.m), p.last(w.m));
    if picture as i32 == last as i32 - 1 {
        p.add_flags(w.m, flag::LAST_PICTURE);
    }
    if ticks == 0 && picture == last && p.flags(w.m) & flag::ONCE != 0 { end(w.m, p) } else { answer::RUNS }
}

pub(super) fn end(m: &mut Mem, p: Playing) -> i32 {
    p.remove_flags(m, flag::RUNS);
    p.add_flags(m, flag::ENDED);
    p.answer_at_end(m)
}

fn pose(w: &mut World, o: Object, p: Playing, _: u32) {
    super::pose::show(w.m, o, p);
}

/// The first time a thing is seen: gives it its parts.
fn build_body(w: &mut World, o: Object, p: Playing, work: u32) {
    let skeleton = w.m.u32(find_entry(w.m, o, 7).expect("a model without a skeleton") + 0x54);
    let rest = w.m.u32(find_entry(w.m, o, 4).expect("a model without a pose") + 0x54);
    p.set_skeleton(w.m, skeleton);
    let stream = w.m.u32(rest + 8);
    p.set_stream(w.m, stream);
    p.set_picture(w.m, 0);
    pose(w, o, p, work);
    let first_part = o.parts_address(w.m);
    w.m.set_u32(first_part + 0x64, o.0 + 0x7c);
    if o.carried_by_address(w.m) == 0 {
        o.set_shape_parent(w.m, 0);
        o.set_shape_address(w.m, o.0 + shape::OWN);
    }
    p.remove_flags(w.m, flag::PARTS_MISSING);
    place(w.m, o);
}

/// Shows the next picture, or the first one again. False: the animation has ended.
fn next_picture(w: &mut World, o: Object, p: Playing, work: u32) -> bool {
    let (picture, last, skip) = (p.picture(w.m), p.last(w.m), p.skip(w.m));
    if picture == last {
        o.change_state(w.m, 0x8_1000, 0);
        let flags = p.flags(w.m);
        if flags & flag::ONCE != 0 {
            return false;
        }
        p.rewind(w.m);
        p.add_flags(w.m, flag::BEGINS | if flags & flag::AGAIN != 0 { flag::REPEATED } else { 0 });
        pose(w, o, p, work);
    } else if skip == 0 {
        pose(w, o, p, work);
    } else if picture as u32 + (skip as u32) < last as u32 {
        p.set_picture(w.m, picture.wrapping_sub(1).wrapping_add(skip as u16));
        loop {
            pose(w, o, p, work);
            let left = p.skip(w.m).wrapping_sub(1);
            p.set_skip(w.m, left);
            if left == 0 {
                break;
            }
        }
    } else {
        p.set_picture(w.m, last.wrapping_sub(1));
        let pace = p.pace(w.m);
        p.set_ticks(w.m, pace);
    }
    true
}

/// Sounds at this picture: each at every n-th time only.
fn sounds(w: &mut World, o: Object, p: Playing) {
    let mut i = 0;
    while i < p.sound_count(w.m) as u32 {
        let s = p.sounds(w.m) + 4 * i;
        if w.m.u8(s + 1) as u16 == p.picture(w.m) {
            let left = w.m.u8(s + 3);
            if left == 0 {
                let (sound, every) = (w.m.u8(s), w.m.u8(s + 2));
                w.m.set_u8(s + 3, every);
                super::sounds::start(w, Some(o), sound as i16);
            } else {
                w.m.set_u8(s + 3, left - 1);
            }
        }
        i += 1;
    }
}

fn events(w: &mut World, o: Object, p: Playing) {
    let mut i = 0;
    while i < p.event_count(w.m) as u32 {
        let e = p.events(w.m) + 14 * i;
        i += 1;
        let what = w.m.u16(e + 2);
        let now = p.picture(w.m) == w.m.u16(e + 4) || what & event::AT_EVERY_PICTURE != 0;
        if !now || o.grip_part(w.m) == 0 && what & event::WITHOUT_A_HAND == 0 {
            continue;
        }
        if crate::script::cond(w.m, w.out, o.0, e + 6) as u16 == 0 {
            continue;
        }
        crate::script::act(w.m, w.out, o.0, e + 6);
        happen(w, o, w.m.i16(e), what);
    }
}

/// One event. `id` is the number of a pattern for a new thing, or of what Bugs is to do.
fn happen(w: &mut World, o: Object, id: i16, what: u16) {
    let has = |bit: u16| what & bit != 0;
    if has(event::REMOVE_CARRIED) {
        remove_carried(w, o);
    }
    if has(event::INTO_THE_HAND) {
        into_the_hand(w, o, id, has(event::NOT_CARRIED));
    }
    let m = &mut *w.m;
    let by_player = o == Object::player(m);
    let make = |m: &mut Mem| {
        let (at, angles) = (o.grip(m), o.angles(m));
        pool::make(m, id, Some(at), Some(angles))
    };
    let mark = |m: &mut Mem, new: Object| {
        let room = o.room(m);
        new.set_room(m, room);
        if by_player {
            add_trait(m, new, MADE_BY_PLAYER);
        }
    };
    // The shape of the part that holds.
    let hand = |m: &Mem| m.u32(o.grip_part(m) + 0x44);
    if has(event::AT_THE_HAND) {
        if let Some(new) = make(m) {
            mark(m, new);
            if has(event::WITH_THE_HANDS_TURN) {
                m.set_u32(new.0 + 0x7c, 0);
                let mut whole = Turn::NONE;
                let mut part = o.grip_part(m);
                while part != 0 {
                    whole = turn(m, part + 4).after(&whole);
                    part = m.u32(part + 0x48);
                }
                set_placement(m, new.0 + 0x80, &super::maths::Placement { turn: Turn::NONE, at: Point::default() });
                set_turn(m, new.0 + 0x80, &whole);
                add_trait(m, new, HAS_OWN_TURN);
            } else {
                let scale = point(m, hand(m));
                new.set_scale(m, scale);
            }
        }
    }
    if has(event::LET_GO) {
        let at = o.grip(m);
        let carried = Object(o.carries_address(m));
        if carried.0 != 0 {
            carried.set_at(m, at);
            let_go(m, o, o, o);
            if by_player {
                add_trait(m, carried, MADE_BY_PLAYER);
            }
        }
    }
    for (bit, aside) in [(event::THROW_ASIDE, true), (event::THROW_TILTED, false)] {
        if !has(bit) {
            continue;
        }
        if let Some(new) = make(m) {
            put_down(m, o, new);
            let by_hand = short(m, hand(m) + 0x10);
            let mut angles = new.angles(m);
            if aside {
                angles.y = angles.y.wrapping_add(by_hand.y);
            } else {
                angles.x = angles.x.wrapping_add(by_hand.x);
            }
            new.set_angles(m, angles);
            mark(m, new);
        }
    }
    with_player(m, o, id as u16, what);
}

fn add_trait(m: &mut Mem, o: Object, bit: u32) {
    let t = o.traits_2(m) | bit;
    o.set_traits_2(m, t);
}

pub(super) fn remove_carried(w: &mut World, o: Object) {
    let carried = o.carries_address(w.m);
    if carried != 0 {
        crate::gen::f_00447a50(w.m, w.sim, w.out, carried);
    }
}

/// A new thing that goes along with the hand.
pub(super) fn into_the_hand(w: &mut World, o: Object, id: i16, not_carried: bool) {
    // The original forgets to say where it stands and gives what lies on its stack; zero has been ours since the beginning.
    let Some(new) = pool::make(w.m, id, Some(Point::default()), Some(Short::default())) else { return };
    let state_2 = o.state_2(w.m) | 0x800;
    o.set_state_2(w.m, state_2);
    set_shape(w.m, new.0 + shape::HELD);
    if new.id(w.m) == 1 {
        let drawing = w.m.i32(0x4b3748) | 1;
        w.m.set_i32(0x4b3748, drawing);
    }
    let old = Object(new.carried_by_address(w.m));
    if old.0 != 0 && old.carries_address(w.m) == new.0 {
        old.set_carries_address(w.m, 0);
    }
    let (hand, room) = (o.grip_part(w.m), o.room(w.m));
    new.set_shape_parent(w.m, hand);
    new.set_shape_address(w.m, new.0 + shape::HELD);
    new.set_room(w.m, room);
    new.set_carried_by_address(w.m, o.0);
    if !not_carried {
        remove_carried(w, o);
        o.set_carries_address(w.m, new.0);
    }
    place_block(w.m, new.0 + 0x7c);
    let at = place_of_part(w.m, new.0 + 0x7c);
    new.set_at(w.m, at);
}

/// Full size, no turn, no move.
pub(super) fn set_shape(m: &mut Mem, a: u32) {
    super::object::set_point(m, a, FULL);
    super::object::set_short(m, a + 0x10, Short::default());
    super::object::set_point(m, a + 0x18, Point::default());
}

/// What an event does with Bugs: takes him along, lets him off or hits him.
fn with_player(m: &mut Mem, o: Object, number: u16, what: u16) {
    /// caught by something, or hurt
    const CAUGHT: u32 = 0x300_0000;
    const HIT: u32 = 0x200_0000;
    let has = |bit: u16| what & bit != 0;
    let player = Object::player(m);
    let grip = o.grip(m);
    let ask = |m: &mut Mem| {
        player.set_asked_step(m, 0);
        player.set_asked(m, number);
    };
    if has(event::TAKE_PLAYER) && !player.is(m, CAUGHT) && (has(event::TAKE_FROM_ANYWHERE) || holds(m, player, grip.short())) {
        let carrier = Object(player.carried_by_address(m));
        if carrier.0 != 0 {
            player.set_shape_parent(m, 0);
            player.set_shape_address(m, player.0 + shape::OWN);
            carrier.set_carries_address(m, 0);
            player.set_carried_by_address(m, 0);
            player.change_state(m, 0x14, 0);
        }
        let_go(m, player, o, player);
        // He keeps his place beside the grip, or goes to it.
        let apart = if has(event::PLAYER_TO_THE_GRIP) { Point::default() } else { player.at(m).minus(grip) };
        set_shape(m, player.0 + shape::RIDING);
        super::object::set_point(m, player.0 + shape::RIDING + 0x18, apart);
        player.set_at(m, grip);
        player.set_shape_address(m, player.0 + shape::RIDING);
        let hand = o.grip_part(m);
        player.set_shape_parent(m, hand);
        ask(m);
        player.set_state(m, state::FLOATS);
        o.set_carries_address(m, player.0);
        player.set_carried_by_address(m, o.0);
        place_block(m, player.0 + 0x7c);
    }
    if has(event::LEAVE_PLAYER) && player.carried_by_address(m) == o.0 && o.carries_address(m) != 0 {
        if has(event::PLAYER_TO_THE_GRIP) {
            player.set_at(m, grip);
        }
        face(m, player, o, true);
        player.set_shape_address(m, player.0 + shape::OWN);
        player.set_shape_parent(m, 0);
        player.set_carried_by_address(m, 0);
        o.set_carries_address(m, 0);
        ask(m);
        put_down(m, o, player);
        let sequence = o.sequence_address(m);
        if sequence != 0 {
            let health = m.u32(0x52fd00) + 0x10041;
            let left = m.u8(health).wrapping_sub(m.u8(sequence + 0x16));
            m.set_u8(health, left);
        }
        player.change_state(m, HIT | 0x24, 0);
    }
    if has(event::HIT_PLAYER) && !player.is(m, CAUGHT | 0x20) && player.carried_by_address(m) == 0 && holds(m, player, grip.short()) {
        face(m, player, o, false);
        ask(m);
        player.set_state(m, HIT);
    }
}

/// Turns Bugs towards a thing; the tilts are taken over only if `all`.
pub(super) fn face(m: &mut Mem, player: Object, o: Object, all: bool) {
    let theirs = o.angles(m);
    let mine = if all { theirs } else { player.angles(m) };
    player.set_angles(m, Short { y: theirs.y.wrapping_add(0x800), ..mine });
}
