//! What happens to a thing in one of the level's spaces. A space has a list of events, each for one kind of thing: Bugs steps into a pit and is
//! put back, a crate falls into water and is gone, the way out of the level is reached.
use super::camera;
use super::contact::{space_at, Space};
use super::maths::Point;
use super::moving::place_block;
use super::object::{set_point, shape, view, Object};
use super::pose::Block;
use super::script::fields::{fixed, game, saved};
use super::script::{self, Script};
use super::sequence::{change_state, make_player, put_player};
use super::sounds;
use super::World;
use crate::mem::Mem;

view! {
    /// One event of a space. What the argument means depends on `does`.
    Event {
        next_address, set_next_address: u32 at 0x00;
        /// number of the things it is for
        thing, set_thing: u32 at 0x04;
        /// the thing has one of these in its state; 0 = no matter
        needs, set_needs: u32 at 0x08;
        does, set_does: u32 at 0x14;
        argument, set_argument: Point at 0x18;
        number, set_number: u32 at 0x18;
    }
}

impl Event {
    /// All things that may fall into it.
    const ANYTHING_THAT_FALLS: u32 = 6;

    fn all(m: &Mem, space: Space) -> impl Iterator<Item = Event> + '_ {
        const EVENTS: u32 = 0x30;
        let some = |a: u32| (a != 0).then_some(Event(a));
        std::iter::successors(some(m.u32(space.0 + EVENTS)), move |e| some(e.next_address(m)))
    }

    fn script(self) -> Script {
        Script(self.0 + 0x0c)
    }
}

/// Bits of `Event::does`, in the order in which they are done.
mod does {
    pub const MAKE_PLAYER: u32 = 0x8000_0000;
    pub const PUT_PLAYER: u32 = 0x800;
    pub const SET_START: u32 = 0x80_0000;
    pub const PUT_THING: u32 = 0x4000_0000;
    pub const LEAVE_LEVEL: u32 = 0x8_0000;
    pub const KILL_PLAYER: u32 = 0x20_0000;
    pub const SET_WAY_TO_DIE: u32 = 0x40_0000;
    pub const SET_WAY_BACK: u32 = 0x10_0000;
    pub const REMOVE_THING: u32 = 0x1_0000;
    pub const SOUND: u32 = 0x200;
    pub const CHANGE_STATE: u32 = 0x2000;
    pub const PUT_CAMERA: u32 = 0x40;
    /// the events behind this one get their turn, too
    pub const GO_ON: u32 = 0x8000;
}

/// Bit of `Object::state`: it goes at the end of the step.
const GOES: u32 = 0x100;

/// Looks in which space a thing is and runs the event for it.
pub fn run(w: &mut World, o: Object) {
    /// bit of `Object::traits_2`
    const FALLS_INTO_THINGS: u32 = 2;
    if w.m.u16(fixed::LEAVE) != 0 {
        return;
    }
    let place = o.at(w.m).short();
    let Some(space) = space_at(w.m, o, place) else { return };
    let events: Vec<Event> = Event::all(w.m, space).collect();
    for e in events {
        let (id, thing) = (o.id(w.m) as u32, e.thing(w.m));
        if (id == Event::ANYTHING_THAT_FALLS || thing == Event::ANYTHING_THAT_FALLS) && o.traits_2(w.m) & FALLS_INTO_THINGS != 0 {
            return o.change_state(w.m, 0, GOES);
        }
        let needs = e.needs(w.m);
        if id == thing && (needs == 0 || o.is(w.m, needs)) && script::holds(w, o, e.script()) {
            script::run(w, o, e.script());
            if !happen(w, o, e) {
                return;
            }
        }
    }
}

/// Does what an event says. Tells whether the next ones are to be looked at.
fn happen(w: &mut World, o: Object, e: Event) -> bool {
    /// Scripts name a place here where he comes back; events do not.
    const NO_PLACE: u32 = 0;
    let (does, place, number) = (e.does(w.m), e.argument(w.m), e.number(w.m));
    let has = |bit: u32| does & bit != 0;
    if has(does::MAKE_PLAYER) {
        make_player(w.m, o, number as u16);
    }
    if has(does::PUT_PLAYER) {
        put_player(w.m, place);
    }
    if has(does::SET_START) {
        const START: u32 = 0x4b2180;
        set_point(w.m, START, place);
    }
    if has(does::PUT_THING) {
        put_thing(w.m, o, place);
    }
    if has(does::LEAVE_LEVEL) {
        let level = game(w.m) + saved::LEVEL;
        w.m.set_u32(level, number);
        w.m.set_u16(fixed::LEAVE, 1);
    }
    if has(does::KILL_PLAYER) {
        crate::gen::f_00437b90(w.m, w.sim, w.out, number as u16, NO_PLACE);
        let health = game(w.m) + saved::HEALTH;
        w.m.set_u8(health, 0);
    }
    if has(does::SET_WAY_TO_DIE) {
        const WAY_TO_DIE: u32 = 0x4b2370;
        w.m.set_u32(WAY_TO_DIE, number);
    }
    if has(does::SET_WAY_BACK) {
        set_way_back(w.m, place);
    }
    if has(does::REMOVE_THING) {
        o.change_state(w.m, 0, GOES);
        return false;
    }
    if has(does::SOUND) {
        sounds::start(w, None, number as i16);
    }
    if has(does::CHANGE_STATE) {
        change_state(w.m, o, number as u16);
    }
    if has(does::PUT_CAMERA) {
        camera::jump_to(w.m, place);
    }
    has(does::GO_ON)
}

/// Puts a thing somewhere else, off whatever carries it. Only a thing that was carried is placed at once.
fn put_thing(m: &mut Mem, o: Object, place: Point) {
    /// bits of `Object::state` that go and come with it
    const ON_A_CARRIER: u32 = 0x14;
    const STANDS_AND_FALLS: u32 = 0x202;
    o.set_at(m, place);
    let carrier = Object(o.carried_by_address(m));
    if carrier.0 == 0 {
        return;
    }
    if carrier.carries_address(m) == o.0 {
        carrier.set_carries_address(m, 0);
    }
    o.set_shape_parent(m, 0);
    o.set_shape_address(m, o.0 + shape::OWN);
    o.set_carried_by_address(m, 0);
    o.change_state(m, ON_A_CARRIER, STANDS_AND_FALLS);
    place_block(m, Block::of(o).0);
}

/// Remembers a place to come back to from another level, and which way Bugs looks now.
fn set_way_back(m: &mut Mem, place: Point) {
    const PLACE: u32 = 0x4b2460;
    const DIRECTION: u32 = 0x4b246c;
    set_point(m, PLACE, place);
    let player = Object::player(m);
    let direction = if player.0 == 0 { 0 } else { player.angles(m).y as i32 };
    m.set_i32(DIRECTION, direction);
}

#[cfg(test)]
mod tests {
    use super::super::maths::Short;
    use super::super::script::tests::Nothing;
    use super::*;
    use crate::Sim;

    const THING: Object = Object(0x10_0000);
    const PLAYER: Object = Object(0x10_1000);
    const SPACE: Space = Space(0x20_0000);
    const EVENTS: u32 = 0x20_0100;

    /// A thing with the number 9 in a space with two events for it.
    fn memory() -> Mem {
        let mut m = Mem::default();
        for (at, size) in [(0x4b_0000, 0x4000), (0x52_f000, 0x1000), (0x100_0000, 0x2_0000), (THING.0, 0x2000), (SPACE.0, 0x1000)] {
            m.add(at, vec![0; size]);
        }
        m.set_u32(0x52_fd00, 0x100_0000);
        m.set_u32(0x4b_324c, PLAYER.0);
        m.set_u32(0x4b_3238, SPACE.0);
        SPACE.set_flags(&mut m, 3);
        SPACE.set_size(&mut m, Short::new(100, -100, 100));
        m.set_u32(SPACE.0 + 0x30, EVENTS);
        THING.set_id(&mut m, 9);
        THING.set_at(&mut m, Point::new(50, -10, 50));
        for i in 0..2 {
            let e = Event(EVENTS + 0x24 * i);
            e.set_next_address(&mut m, if i == 0 { e.0 + 0x24 } else { 0 });
            e.set_thing(&mut m, 9);
        }
        m
    }

    fn step(m: &mut Mem) {
        run(&mut World { m, sim: &Sim {}, out: &mut Nothing::default() }, THING);
    }

    #[test]
    fn the_second_event_needs_the_first_ones_leave() {
        for (first, state) in [(0, 0), (does::GO_ON, GOES)] {
            let mut m = memory();
            Event(EVENTS).set_does(&mut m, first);
            Event(EVENTS + 0x24).set_does(&mut m, does::REMOVE_THING);
            step(&mut m);
            assert_eq!(THING.state(&m), state);
        }
    }

    #[test]
    fn a_carried_thing_is_put_down_somewhere_else() {
        let mut m = memory();
        THING.set_state(&mut m, 0x14);
        THING.set_carried_by_address(&mut m, PLAYER.0);
        PLAYER.set_carries_address(&mut m, THING.0);
        Event(EVENTS).set_does(&mut m, does::PUT_THING);
        Event(EVENTS).set_argument(&mut m, Point::new(1, 2, 3));
        step(&mut m);
        assert_eq!((THING.state(&m), PLAYER.carries_address(&m), THING.at(&m)), (0x202, 0, Point::new(1, 2, 3)));
    }

    #[test]
    fn nothing_happens_once_the_level_is_over() {
        let mut m = memory();
        Event(EVENTS).set_does(&mut m, does::LEAVE_LEVEL | does::GO_ON);
        Event(EVENTS).set_number(&mut m, 12);
        step(&mut m);
        assert_eq!((m.u32(0x101_0000), m.u16(fixed::LEAVE)), (12, 1));
        Event(EVENTS).set_does(&mut m, does::REMOVE_THING);
        step(&mut m);
        assert_eq!(THING.state(&m), 0);
    }
}
