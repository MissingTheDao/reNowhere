//! A thing's triggers: the level's list of "if this, then that". Each kind of thing goes through its list in its own way and has its own
//! meanings for the bits of `does`; what more than one kind does the same way is here.
use super::super::leaving::LEVEL_LIST;
use super::super::maths::{square_root, Point};
use super::super::object::{view, Object};
use super::super::script::fields::{fixed, game, saved};
use super::super::script::{self, Script};
use super::super::{sounds, World};
use super::GOES;
use crate::helpers::rand;
use crate::mem::Mem;

view! {
    /// One of a thing's triggers.
    Trigger {
        next_address, set_next_address: u32 at 0x00;
        number, set_number: u16 at 0x04;
        /// another state, another trigger or a z, whatever its kind makes of it
        leads_to, set_leads_to: u16 at 0x06;
        /// the thing has one of these in its state / in its second state; 0 = no matter
        needs, set_needs: u32 at 0x08;
        needs_2, set_needs_2: u32 at 0x0c;
        does, set_does: u32 at 0x18;
        /// what these mean depends on `does`
        argument, set_argument: u32 at 0x1c;
        argument_2, set_argument_2: u32 at 0x20;
    }
}

/// Bits of `Trigger::does` that mean the same to several kinds.
pub mod does {
    /// only sometimes: the argument, or the second one, of 32768 says how often not
    pub const SOMETIMES: u32 = 0x2;
    pub const SOMETIMES_2: u32 = 0x2_0000;
    pub const SOUND_STARTS: u32 = 0x200;
    pub const SOUND_STOPS: u32 = 0x400;
    /// the triggers behind this one get their turn, too
    pub const GO_ON: u32 = 0x8000;
    pub const THING_GOES: u32 = 0x1_0000;
    pub const LEAVE_LEVEL: u32 = 0x8_0000;
    pub const REMOVE_OTHER: u32 = 0x400_0000;
    pub const MAKE_PLAYER: u32 = 0x8000_0000;
}

impl Trigger {
    fn some(address: u32) -> Option<Trigger> {
        (address != 0).then_some(Trigger(address))
    }

    pub fn first(m: &Mem, o: Object) -> Option<Trigger> {
        Trigger::some(o.triggers_address(m))
    }

    pub fn next(self, m: &Mem) -> Option<Trigger> {
        Trigger::some(self.next_address(m))
    }

    pub fn script(self) -> Script {
        Script(self.0 + 0x10)
    }

    /// The thing's state is one this trigger is for.
    pub fn is_for_state(self, m: &Mem, o: Object) -> bool {
        let needs = self.needs(m);
        needs == 0 || o.is(m, needs)
    }

    pub fn holds(self, w: &mut World, o: Object) -> bool {
        script::holds(w, o, self.script())
    }

    pub fn run(self, w: &mut World, o: Object) {
        script::run(w, o, self.script());
    }

    /// Starts and stops the sound it names, if it says so.
    pub fn sounds(self, w: &mut World, o: Object) {
        let (does, sound) = (self.does(w.m), self.argument(w.m) as i16);
        if does & does::SOUND_STARTS != 0 {
            sounds::start(w, Some(o), sound);
        }
        if does & does::SOUND_STOPS != 0 {
            sounds::stop(w, o, sound);
        }
    }

    pub fn leave_level(self, m: &mut Mem) {
        let next_level = self.argument(m);
        let level = game(m) + saved::LEVEL;
        m.set_u32(level, next_level);
        m.set_u16(fixed::LEAVE, 1);
    }
}

/// Draws lots if `does` asks for it. `most` are the two arguments: the lot has to be higher.
pub fn is_lucky(m: &mut Mem, does: u32, most: [u32; 2]) -> bool {
    if does & does::SOMETIMES != 0 {
        most[0] < rand(m)
    } else if does & does::SOMETIMES_2 != 0 {
        most[1] < rand(m)
    } else {
        true
    }
}

/// The first thing of the level with this number that does not go already.
pub fn thing_with(m: &Mem, number: u32) -> Option<Object> {
    let some = |a: u32| (a != 0).then_some(Object(a));
    std::iter::successors(some(m.u32(LEVEL_LIST)), |o| some(o.next_active(m))).find(|o| o.id(m) as u32 == number && !o.is(m, GOES))
}

/// How far two places are apart, across the ground or with the height as well.
pub fn distance(from: Point, to: Point, with_height: bool) -> u32 {
    let way = to.minus(from);
    let squares = Point { y: if with_height { way.y } else { 0 }, ..way }.squares();
    square_root(squares.x.wrapping_add(squares.y).wrapping_add(squares.z)) as u32
}

#[cfg(test)]
mod tests {
    use super::super::super::script::tests::{memory, BUGS, THING};
    use super::*;

    #[test]
    fn a_thing_that_goes_is_not_found() {
        let mut m = memory();
        m.set_u32(LEVEL_LIST, THING.0);
        THING.set_next_active(&mut m, BUGS.0);
        THING.set_id(&mut m, 7);
        BUGS.set_id(&mut m, 7);
        assert_eq!(thing_with(&m, 7), Some(THING));
        THING.set_state(&mut m, GOES);
        assert_eq!(thing_with(&m, 7), Some(BUGS));
        assert_eq!(thing_with(&m, 0x1_0007), None);
    }

    #[test]
    fn the_height_counts_if_asked_for() {
        let to = Point::new(3, 12, -4);
        assert_eq!((distance(Point::default(), to, false), distance(Point::default(), to, true)), (5, 13));
    }
}
