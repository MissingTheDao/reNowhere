//! One step of everything: who takes part, in which order, and then each one's turn.
//!
//! Every thing has rules for when it may sleep: far from the camera, in a room nobody sees, or outside of the picture. A thing that sleeps
//! is not drawn, gives its parts back to the store if it can make new ones, and mostly does nothing until it wakes.
use super::camera;
use super::contact::traits::{FIRST, WALL};
use super::leaving::{take_out, FOLLOWED, STEP_LIST};
use super::maths::{Point, Short};
use super::object::{placement, view, Object};
use super::pool::{free_part_places, free_parts};
use super::projecting::View;
use super::script::fields::fixed;
use super::animation::flag::PARTS_MISSING;
use super::{better, cheats, far_things, hands, World};
use crate::mem::Mem;
use std::cell::Cell;

/// Where `Object::player` looks.
const PLAYER_AT: u32 = 0x4b324c;
const PLAYER_ID: u16 = 1;
/// The thing with this number is always awake.
const ALWAYS_AWAKE_ID: u16 = 5;

mod kind {
    pub const TRIGGER_PLACE: i16 = 0x10;
    pub const CHANGING_TEXTURE: i16 = 0x14;
    pub const DOES_NOTHING: i16 = 0x15;
    pub const TEXT: i16 = 0x20;
    pub const LEADS_CAMERA: i16 = 0x24;
}

/// It goes at the end of the step (`Object::state`).
const GOES: u32 = 0x100;
/// Bits of `Object::status`.
const IN_PICTURE: u32 = 2;
const ALWAYS_AWAKE: u32 = 0x20;
/// Bits of `Object::state_2`.
const ASLEEP: u32 = 0x100;
const IS_SET_UP: u32 = 0x80;
const IS_CAMERA: u32 = 0x1000;
/// Bits of `Object::traits`: it can make its parts anew; it does not mind that its room is hidden.
const PARTS_CAN_GO: u32 = 0x1000;
const AWAKE_IN_HIDDEN_ROOMS: u32 = 0x1_0000;
/// Bits of `Object::traits_2`: it is not asked at all; it goes on in the pause.
const LEFT_OUT: u32 = 0x40;
const GOES_ON_IN_PAUSE: u32 = 0x4000_0000;

/// Bits of `Object::wake_rules`.
mod rule {
    pub const ROOM: u16 = 1;
    pub const DISTANCE: u16 = 2;
    pub const PICTURE: u16 = 0x20;
    /// asleep it is only not drawn: it has its turn as always
    pub const HAS_ITS_TURN_ASLEEP: u16 = 0x40;
    /// the same for the picture rule alone
    pub const HAS_ITS_TURN_UNSEEN: u16 = 0x80;
}

view! {
    /// What a sleeping thing has of its own.
    Sleeper {
        /// Counts down to 0. Nothing in the game asks for it.
        rest, set_rest: i16 at 0x24;
        /// how far away the thing falls asleep
        distance, set_distance: u16 at 0x3e;
    }
}

view! {
    /// A room the camera has met behind the doors of the last picture.
    MetRoom {
        room, set_room: i16 at 0x00;
        /// 1 = hidden; 2 = drawn in Modern only
        marks, set_marks: u8 at 0x02;
    }
}

impl MetRoom {
    const FIRST: u32 = 0x4b3460;
    const COUNT: u32 = 0x4b39dc;
    const SIZE: u32 = 0x14;

    fn all(m: &Mem) -> impl Iterator<Item = MetRoom> + '_ {
        (0..m.i16(MetRoom::COUNT).max(0) as u32).map(|i| MetRoom(MetRoom::FIRST + i * MetRoom::SIZE))
    }
}

/// One step of the level: the camera, the cheats, the order of the things, and the turn of each. `first`: the level's first thing.
pub fn step(w: &mut World, first: u32) {
    const NEXT_LETTER: u32 = 0x4b2170;
    const LETTERS: u32 = 0x4b373c;
    const LETTER_COUNT: u32 = 0x4b39a8;
    const DOOR_COUNT: u32 = 0x4b39de;
    const NEVER_READ: u32 = 0x4b2478;

    let letters = w.m.u32(LETTERS);
    w.m.set_u32(NEXT_LETTER, letters);
    w.m.set_u16(LETTER_COUNT, 0);
    let followed = w.m.u32(FOLLOWED);
    if !is_paused(w.m) && followed != 0 {
        move_camera(w, Object(followed));
    }
    cheats::listen(w.m);
    gather(w, first);
    let player = Object::player(w.m);
    w.m.set_u32(FOLLOWED, player.0);
    w.m.set_u16(DOOR_COUNT, 0);
    w.m.set_u32(NEVER_READ, 0);
    give_turns(w);
}

fn is_paused(m: &Mem) -> bool {
    m.u8(0x4b226c) != 0
}

fn move_camera(w: &mut World, followed: Object) {
    /// not 0 = Bugs asks the camera to go behind him
    const ASKS_CAMERA: u32 = 0x1b4;
    let moved = w.m.u32(Object::player(w.m).0 + ASKS_CAMERA) != 0;
    let by = hands::turn(w.m);
    if camera::step(w.m, followed, moved, by) {
        // A device that counts its way begins anew.
        w.out.cam_take(w.m);
    }
}

/// What the sleep of all things depends on in this step.
struct Watch {
    from: Point,
    view: View,
    /// half of the picture's width, 256 of the original's 4:3 picture
    half_width: i32,
    /// the marks of a room whose things sleep
    hidden: u8,
}

impl Watch {
    fn load(w: &mut World) -> Watch {
        let eye = super::object::point(w.m, 0x4b38c0);
        let player = Object::player(w.m);
        // Before the camera has a place Bugs' own counts. The original asks for the sum: an eye at (5, -5, 0) counts as none, too.
        let no_eye = eye.x.wrapping_add(eye.y).wrapping_add(eye.z) == 0;
        let from = if player.0 != 0 && no_eye { player.at(w.m) } else { eye };
        Watch { from, view: View::load(w.m), half_width: HALF_WIDTH.get(), hidden: hidden_marks() }
    }
}

thread_local! {
    /// Half the width things stay awake in, from the last picture: 256, and as far as it reaches for a wide one.
    static HALF_WIDTH: Cell<i32> = const { Cell::new(ORIGINAL_HALF_WIDTH) };
}
const ORIGINAL_HALF_WIDTH: i32 = 256;

/// Before a picture is built. While parts are scarce, a wide picture wakes no more than the original's.
pub fn begin_picture(m: &Mem) {
    const SCARCE: i32 = 48;
    let half_width = better::now().wide.map_or(ORIGINAL_HALF_WIDTH, |wide| wide.half_width_of_view());
    let is_scarce = || matches!(free_part_places(m), (free, count) if count > 0 && free < SCARCE);
    HALF_WIDTH.set(if half_width != ORIGINAL_HALF_WIDTH && is_scarce() { ORIGINAL_HALF_WIDTH } else { half_width });
}

/// Modern: in the rooms it draws beyond the original's, things sleep as in hidden ones. Original: 1, the hidden ones.
fn hidden_marks() -> u8 {
    if better::now().far_rooms { 3 } else { 1 }
}

/// The things of the step in groups. Each new one goes to the front of its group, so the last of the level has the first turn. The group of
/// all others is the list itself.
#[derive(Default)]
struct Groups {
    walls: u32,
    push_first: u32,
    idle: u32,
}

impl Groups {
    fn add(&mut self, m: &mut Mem, o: Object) {
        let traits = o.traits(m);
        let mut others = m.u32(STEP_LIST);
        let group = if o.kind(m) == kind::DOES_NOTHING {
            &mut self.idle
        } else if traits & WALL != 0 {
            &mut self.walls
        } else if traits & FIRST != 0 {
            &mut self.push_first
        } else if o.id(m) == PLAYER_ID {
            m.set_u32(PLAYER_AT, o.0);
            return;
        } else {
            &mut others
        };
        o.set_next_address(m, *group);
        *group = o.0;
        m.set_u32(STEP_LIST, others);
    }

    /// The order of the step: the idle thing, walls, those that push first, Bugs, all others.
    fn join(self, m: &mut Mem) {
        let player = Object::player(m);
        if player.0 != 0 {
            put_before(m, player, player);
        }
        for first in [self.push_first, self.walls] {
            if first != 0 {
                let mut last = Object(first);
                while let Some(next) = last.next(m) {
                    last = next;
                }
                put_before(m, Object(first), last);
            }
        }
        if self.idle != 0 {
            // Only one of this group stays, the last of the level: the original hangs the list on the first and forgets the others.
            put_before(m, Object(self.idle), Object(self.idle));
        }
    }
}

/// Puts a chain of things before all others.
fn put_before(m: &mut Mem, first: Object, last: Object) {
    let others = m.u32(STEP_LIST);
    last.set_next_address(m, others);
    m.set_u32(STEP_LIST, first.0);
}

/// Goes through the level, wakes things and lets them sleep, and makes the list of the step.
fn gather(w: &mut World, first: u32) {
    let watch = Watch::load(w);
    let mut groups = Groups::default();
    w.m.set_u32(STEP_LIST, 0);
    let mut next = first;
    while next != 0 {
        let mut o = Object(next);
        if o.is(w.m, GOES) {
            let after = o.next_active(w.m);
            take_out(w, o);
            if after == 0 {
                break;
            }
            // The one behind it is not asked whether it goes, too. It does at the end of the step.
            o = Object(after);
        }
        let rest = Sleeper(o.0).rest(w.m);
        if rest != 0 {
            Sleeper(o.0).set_rest(w.m, rest.wrapping_sub(1));
        }
        if o.traits_2(w.m) & LEFT_OUT == 0 {
            wake(w.m, o);
            if has_turn(w, &watch, o) {
                if [kind::TRIGGER_PLACE, kind::LEADS_CAMERA].contains(&o.kind(w.m)) {
                    // There is nothing of them to draw.
                    fall_asleep(w.m, o);
                }
                groups.add(w.m, o);
            }
        }
        next = o.next_active(w.m);
    }
    groups.join(w.m);
}

fn wake(m: &mut Mem, o: Object) {
    let (status, state) = (o.status(m) | IN_PICTURE, o.state_2(m) & !ASLEEP);
    o.set_status(m, status);
    o.set_state_2(m, state);
}

fn fall_asleep(m: &mut Mem, o: Object) {
    let (status, state) = (o.status(m) & !IN_PICTURE, o.state_2(m) | ASLEEP);
    o.set_status(m, status);
    o.set_state_2(m, state);
}

/// A thing that sleeps without a turn needs no parts, if it can make them again and nothing carries it.
fn save_parts(m: &mut Mem, o: Object) {
    if has_parts_to_spare(m, o) {
        let marks = o.animation_marks(m) | PARTS_MISSING;
        o.set_animation_marks(m, marks);
        o.set_animation(m, 0);
        free_parts(m, o);
    }
}

fn has_parts_to_spare(m: &Mem, o: Object) -> bool {
    let is_missing = o.animation_marks(m) & PARTS_MISSING != 0;
    o.traits(m) & PARTS_CAN_GO != 0 && !is_missing && o.parts_address(m) != 0 && o.carried_by_address(m) == 0
}

/// If it fell asleep by its distance now, its parts would be free.
pub fn could_give_parts(m: &Mem, o: Object) -> bool {
    o.wake_rules(m) & rule::HAS_ITS_TURN_ASLEEP == 0 && has_parts_to_spare(m, o)
}

/// Its room was drawn in the last picture. A thing without a room counts as drawn.
pub fn is_drawn(m: &Mem, o: Object) -> bool {
    o.room(m) < 0 || room_of(m, o).is_some_and(|(_, met)| met.marks(m) & 1 == 0)
}

/// `rest` as the original makes it from a small number instead of a distance.
fn rest_after(number: i32) -> i16 {
    (0x400i32.wrapping_sub(number) >> 7) as i16
}

/// Lets a thing sleep or not, by its rules. False: it sleeps and has no turn.
fn has_turn(w: &mut World, watch: &Watch, o: Object) -> bool {
    let rules = o.wake_rules(w.m);
    if rules == 0 || is_always_awake(w.m, o) {
        return true;
    }
    let has_turn_asleep = rules & rule::HAS_ITS_TURN_ASLEEP != 0;

    if rules & rule::DISTANCE != 0 {
        let distance = watch.from.minus(o.at(w.m)).rough_length();
        // Things that may be farther away join a few at a time, so this is asked once for each thing and step.
        let sleeps_from = far_things::sleeping_distance(w.m, o, Sleeper(o.0).distance(w.m) as i32, distance);
        if distance > sleeps_from {
            if !has_turn_asleep {
                let rest = distance.wrapping_sub(sleeps_from) >> 7;
                Sleeper(o.0).set_rest(w.m, rest as i16);
            }
            fall_asleep(w.m, o);
            if !has_turn_asleep {
                save_parts(w.m, o);
                return false;
            }
        }
    }

    let is_awake = |m: &Mem| o.status(m) & IN_PICTURE != 0;
    let asks_room = rules & rule::ROOM != 0 && is_awake(w.m);
    let room = if asks_room { room_of(w.m, o) } else { None };
    if asks_room && !is_room_shown(w.m, o, room, watch.hidden) {
        fall_asleep(w.m, o);
        if !has_turn_asleep {
            save_parts(w.m, o);
            return false;
        }
    }

    if rules & rule::PICTURE != 0 && is_awake(w.m) {
        let has_box = o.parts_address(w.m) != 0 || o.state_2(w.m) & IS_SET_UP != 0;
        let seen = if has_box { is_box_seen(w.m, watch, o) } else { is_place_seen(w.m, watch, o) };
        if !seen {
            fall_asleep(w.m, o);
            if rules & (rule::HAS_ITS_TURN_ASLEEP | rule::HAS_ITS_TURN_UNSEEN) == 0 {
                // The original counts from a number of its work space: the corners it has tried, or the room's place in the list. If it
                // asked for neither, that number is a leftover of something else; here it is 0, which gives 8.
                let rest = if has_box { rest_after(CORNERS as i32) } else { rest_after(room.map_or(0, |(place, _)| place)) };
                Sleeper(o.0).set_rest(w.m, rest);
                save_parts(w.m, o);
                return false;
            }
        }
    }
    true
}

/// What Bugs carries or rides on never sleeps. While there is no Bugs yet, that is everything nothing carries.
fn is_always_awake(m: &Mem, o: Object) -> bool {
    let player = Object::player(m).0;
    o.status(m) & ALWAYS_AWAKE != 0
        || o.id(m) == ALWAYS_AWAKE_ID
        || o.kind(m) == kind::CHANGING_TEXTURE
        || o.carried_by_address(m) == player
        || o.carries_address(m) == player
}

/// The thing's room among those the camera has met, and its place in their list.
fn room_of(m: &Mem, o: Object) -> Option<(i32, MetRoom)> {
    let room = o.room(m);
    (0..).zip(MetRoom::all(m)).find(|(_, met)| met.room(m) == room)
}

fn is_room_shown(m: &Mem, o: Object, room: Option<(i32, MetRoom)>, hidden: u8) -> bool {
    // A thing that stays awake in hidden rooms sleeps nevertheless in one the camera has not met at all.
    room.is_some_and(|(_, met)| met.marks(m) & hidden == 0 || o.traits(m) & AWAKE_IN_HIDDEN_ROOMS != 0)
}

const HALF_HEIGHT: i32 = 120;

/// For a thing that has no parts and was never set up: its place, with its width and its height around it.
fn is_place_seen(m: &Mem, watch: &Watch, o: Object) -> bool {
    let seen = watch.view.of(o.at(m).short());
    let (x, y, width, height) = (seen.x as i32, seen.y as i32, o.width(m) as i32, o.box_high(m).y as i32);
    // The sizes are those of the level, not smaller for a thing far away.
    seen.depth >= 0 && x + width >= -watch.half_width && x - width <= watch.half_width && y >= -HALF_HEIGHT && y + height <= HALF_HEIGHT
}

const CORNERS: usize = 8;

/// Is one of the corners of its box in the picture? A thing so near that all of them lie outside counts as not seen.
fn is_box_seen(m: &Mem, watch: &Watch, o: Object) -> bool {
    let (low, high) = (o.box_low(m), o.box_high(m));
    let corner = |i: usize| {
        let side = |bit: usize, low: i16, high: i16| if i & bit != 0 { high } else { low };
        Short::new(side(1, low.x, high.x), side(2, low.y, high.y), side(4, low.z, high.z))
    };
    (0..CORNERS).any(|i| {
        let seen = watch.view.of(in_level(m, o, corner(i)));
        seen.depth >= 0 && (seen.x as i32).abs() <= watch.half_width && (seen.y as i32).abs() <= HALF_HEIGHT
    })
}

/// A point of a thing in the level's directions, through everything the thing hangs on.
fn in_level(m: &Mem, o: Object, mut p: Short) -> Short {
    let mut block = o.0 + 0x7c;
    while block != 0 {
        let outer = placement(m, block + 4);
        p = outer.turn.long(p).plus(outer.at).short();
        block = m.u32(block + 0x48);
    }
    p
}

/// Every thing of the list does what its kind does. What is made meanwhile comes to the end of the list and has its turn in the same step.
fn give_turns(w: &mut World) {
    let mut next = Object::all(w.m).next();
    while let Some(o) = next {
        let goes = o.is(w.m, GOES);
        if !is_paused(w.m) {
            if !goes {
                have_turn(w, o);
            }
            if counts_time(w.m, o) {
                count_time(w.m, o);
            }
        } else if !goes && o.traits_2(w.m) & GOES_ON_IN_PAUSE != 0 {
            have_turn(w, o);
            count_time(w.m, o);
        }
        // The next one is read before this one goes: if it went along, it has its turn nevertheless.
        next = o.next(w.m);
        if o.is(w.m, GOES) {
            take_out(w, o);
        }
    }
}

fn have_turn(w: &mut World, o: Object) {
    let kind = o.kind(w.m) as u16;
    crate::kinds::dispatch(w.m, w.out, w.sim, kind as u32, o.0);
}

/// In a scene time stands still, except for texts and for the thing the scene is seen from, and it goes on in scenes with danger.
fn counts_time(m: &Mem, o: Object) -> bool {
    const SCENE: u32 = 0x100;
    const SCENE_WITH_DANGER: u32 = 0x200;
    m.u32(fixed::CAMERA_FLAGS) & (SCENE | SCENE_WITH_DANGER) != SCENE || o.kind(m) == kind::TEXT || o.state_2(m) & IS_CAMERA != 0
}

fn count_time(m: &mut Mem, o: Object) {
    let timer = o.timer(m).wrapping_add(1);
    o.set_timer(m, timer);
}

#[cfg(test)]
mod tests {
    use super::super::script::tests::{memory, Nothing, BUGS, THING};
    use super::*;
    use crate::Sim;

    const NOTHING_DONE: u32 = 0x417010;

    fn thing(i: u32) -> Object {
        Object(THING.0 + 0x200 * i)
    }

    /// Bugs and `count` things that do nothing in a row; the camera looks along z from the middle.
    fn level(count: u32) -> Mem {
        let mut m = memory();
        m.add(0x4e_f000, vec![0; 0x1000]);
        m.set_i32(0x4e_fb30, 400);
        for i in [0, 4] { m.set_i16(0x52_fce0 + 2 * i, 0x1000); }
        m.set_i16(0x52_fce0 + 16, 0x1000);
        m.set_u32(0x4b_324c, 0);
        m.set_i32(0x4b_38c0, 1);
        for kind in 0..0x25 { m.set_u32(0x4a_e098 + 4 * kind, NOTHING_DONE); }
        BUGS.set_id(&mut m, 1);
        BUGS.set_next_active(&mut m, thing(0).0);
        m.set_u32(super::super::leaving::LEVEL_LIST, BUGS.0);
        for i in 0..count {
            thing(i).set_id(&mut m, 100);
            thing(i).set_next_active(&mut m, if i + 1 < count { thing(i + 1).0 } else { 0 });
        }
        m
    }

    fn run(m: &mut Mem) -> Vec<u32> {
        step(&mut World { m, sim: &Sim {}, out: &mut Nothing::default() }, BUGS.0);
        Object::all(m).map(|o| o.0).collect()
    }

    fn sleeps(m: &Mem, o: Object) -> bool {
        o.status(m) & IN_PICTURE == 0 && o.state_2(m) & ASLEEP != 0
    }

    #[test]
    fn the_order_of_the_groups() {
        let mut m = level(8);
        for (i, traits) in [(1, WALL), (2, WALL), (3, FIRST), (4, FIRST)] { thing(i).set_traits(&mut m, traits); }
        for i in [5, 6] { thing(i).set_kind(&mut m, kind::DOES_NOTHING); }
        // the idle one that came last, walls, those that push first, Bugs, the others; each group backwards
        assert_eq!(run(&mut m), [thing(6), thing(2), thing(1), thing(4), thing(3), BUGS, thing(7), thing(0)].map(|o| o.0));
        assert_eq!((m.u32(FOLLOWED), BUGS.timer(&m), thing(5).timer(&m)), (BUGS.0, 1, 0));
    }

    #[test]
    fn far_things_sleep_without_a_turn() {
        let mut m = level(2);
        for i in 0..2 {
            thing(i).set_at(&mut m, Point::new(0, 0, 1000 + 256));
            thing(i).set_wake_rules(&mut m, rule::DISTANCE | if i == 1 { rule::HAS_ITS_TURN_ASLEEP } else { 0 });
            Sleeper(thing(i).0).set_distance(&mut m, 1000);
        }
        assert_eq!(run(&mut m), [BUGS.0, thing(1).0]);
        assert!(sleeps(&m, thing(0)) && sleeps(&m, thing(1)));
        assert_eq!([0, 1].map(|i| Sleeper(thing(i).0).rest(&m)), [2, 0]);
    }

    #[test]
    fn things_sleep_in_hidden_rooms() {
        let mut m = level(4);
        for (i, room, traits) in [(0, 7, 0), (1, 8, 0), (2, 8, AWAKE_IN_HIDDEN_ROOMS), (3, 9, AWAKE_IN_HIDDEN_ROOMS)] {
            thing(i).set_room(&mut m, room);
            thing(i).set_traits(&mut m, traits);
            thing(i).set_wake_rules(&mut m, rule::ROOM);
        }
        m.set_i16(MetRoom::COUNT, 2);
        MetRoom(MetRoom::FIRST).set_room(&mut m, 7);
        MetRoom(MetRoom::FIRST + MetRoom::SIZE).set_room(&mut m, 8);
        MetRoom(MetRoom::FIRST + MetRoom::SIZE).set_marks(&mut m, 1);
        assert_eq!(run(&mut m), [BUGS.0, thing(2).0, thing(0).0]);
    }

    #[test]
    fn things_beside_the_picture_sleep() {
        let mut m = level(3);
        // at a depth of 399 a place is as far from the middle as in the level
        for (i, x) in [(0, 250), (1, 260), (2, 300)] {
            thing(i).set_at(&mut m, Point::new(x, 0, 399));
            thing(i).set_width(&mut m, 10);
            thing(i).set_wake_rules(&mut m, rule::PICTURE | if i == 2 { rule::HAS_ITS_TURN_UNSEEN } else { 0 });
        }
        assert_eq!(run(&mut m), [BUGS.0, thing(2).0, thing(1).0, thing(0).0]);
        assert_eq!([0, 1, 2].map(|i| sleeps(&m, thing(i))), [false, false, true]);
    }

    #[test]
    fn what_goes_is_gone_after_the_step() {
        let mut m = level(3);
        for i in [0, 1] { thing(i).set_state(&mut m, GOES); }
        assert_eq!(run(&mut m), [BUGS.0, thing(2).0]);
        assert_eq!([0, 1, 2].map(|i| thing(i).status(&m) & 1), [1, 1, 0]);
    }
}
