//! The triggers of an actor's move, one after the other: is it time, is it lucky, does the script's condition hold, is somebody near? The
//! first one that holds happens (see `deeds`) and mostly leads to another state.
use super::super::super::animation::flag;
use super::super::super::object::Object;
use super::super::super::sequence::change_state;
use super::super::super::World;
use super::super::trigger::{distance, does as common, is_lucky, thing_with, Trigger};
use super::deeds::{self, Done};
use super::states::Move;
use super::{playing, Actor};
use crate::mem::Mem;

/// Bits of `Trigger::does` that ask something. What the argument and the second argument mean stands behind them.
pub(super) mod asks {
    /// the height counts for the distance, too
    pub const WITH_HEIGHT: u32 = 0x1;
    /// only at the end of the last picture / of the picture with this number
    pub const AT_LAST_PICTURE: u32 = 0x4;
    pub const AT_PICTURE: u32 = 0x40;
    /// the thing with the second number has touched this one
    pub const IS_TOUCHED: u32 = 0x2000;
    /// how far Bugs is, or the thing with the second number. The argument is the distance
    pub const PLAYER_NEAR: u32 = 0x800_0000;
    pub const OTHER_NEAR: u32 = 0x1000_0000;
    pub const FAR: u32 = 0x20_0000;
    /// the thing with the second number shows the picture with this number
    pub const OTHER_SHOWS: u32 = 0x4000_0000;
    /// asks nothing: the thing with the second number gets the state with this number, if it is there
    pub const CHANGE_OTHER: u32 = 0x40_0000;
}

/// Bit of `Trigger::does`: something happens, but the state stays.
const STATE_STAYS: u32 = 0x10;

/// What the triggers have led to.
pub(super) enum Outcome {
    Stays,
    /// as a distance in the thing's list of states
    NewState(u16),
    Goes,
}

/// Goes through the triggers of the move. They stand one behind the other in the thing's list and have the same number.
pub(super) fn ask(w: &mut World, o: Object, now: Move) -> Outcome {
    let number = now.triggers(w.m);
    if number == 0 {
        return Outcome::Stays;
    }
    let first = o.triggers_address(w.m).wrapping_add(now.first_trigger(w.m) as u32);
    let mut named = Named::default();
    let mut next = (first != 0).then_some(Trigger(first));
    while let Some(t) = next.filter(|t| t.number(w.m) == number) {
        if holds(w, o, t, &mut named) {
            t.run(w, o);
            let what = t.does(w.m);
            match deeds::happen(w, o, t, what) {
                Done::Not => {}
                Done::Goes => return Outcome::Goes,
                Done::LeadsTo(_) if what & common::GO_ON != 0 => {}
                Done::LeadsTo(_) if what & STATE_STAYS != 0 => return Outcome::Stays,
                Done::LeadsTo(state) => return Outcome::NewState(state),
            }
        }
        next = t.next(w.m);
    }
    Outcome::Stays
}

fn holds(w: &mut World, o: Object, t: Trigger, named: &mut Named) -> bool {
    let what = t.does(w.m);
    let needs_2 = t.needs_2(w.m);
    t.is_for_state(w.m, o)
        && (needs_2 == 0 || o.state_2(w.m) & needs_2 != 0)
        && is_time(w.m, o, t, what)
        && is_lucky(w.m, what, [t.argument(w.m), t.argument_2(w.m)])
        && t.holds(w, o)
        && (what & asks::IS_TOUCHED == 0 || Actor(o.0).touched_by(w.m) == t.argument_2(w.m))
        && other_holds(w.m, o, t, what, named)
}

fn is_time(m: &Mem, o: Object, t: Trigger, what: u32) -> bool {
    let p = playing(o);
    if what & asks::AT_PICTURE != 0 {
        t.argument(m) == p.picture(m) as u32 && p.ticks(m) == 0
    } else if what & asks::AT_LAST_PICTURE != 0 {
        p.flags(m) & flag::LAST_PICTURE != 0 && p.ticks(m) == 0
    } else {
        true
    }
}

/// The thing the triggers of this step have asked about last.
///
/// A slip of the original: after a question about Bugs it still knows the number of the thing before, but Bugs is the thing now. If the next
/// question is about that same number, Bugs is asked. No level does that.
#[derive(Default)]
struct Named {
    number: u32,
    thing: Option<Object>,
}

impl Named {
    fn player(&mut self, m: &Mem) -> Option<Object> {
        self.thing = Some(Object::player(m)).filter(|bugs| bugs.0 != 0);
        self.thing
    }

    fn numbered(&mut self, m: &Mem, number: u32) -> Option<Object> {
        if self.number != number {
            *self = Named { number, thing: thing_with(m, number) };
        }
        self.thing
    }
}

/// The question about somebody else, if there is one.
fn other_holds(m: &mut Mem, o: Object, t: Trigger, what: u32, named: &mut Named) -> bool {
    const ANY: u32 = asks::PLAYER_NEAR | asks::OTHER_NEAR | asks::OTHER_SHOWS | asks::CHANGE_OTHER;
    if what & ANY == 0 {
        return true;
    }
    let other = if what & asks::PLAYER_NEAR != 0 { named.player(m) } else { named.numbered(m, t.argument_2(m)) };
    let Some(other) = other else { return false };
    let argument = t.argument(m);
    if what & asks::CHANGE_OTHER != 0 {
        change_state(m, other, argument as u16);
        true
    } else if what & (asks::PLAYER_NEAR | asks::OTHER_NEAR) != 0 {
        let far = distance(o.at(m), other.at(m), what & asks::WITH_HEIGHT != 0);
        if what & asks::FAR != 0 { far >= argument } else { far <= argument }
    } else {
        playing(other).picture(m) as u32 == argument
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::super::leaving::LEVEL_LIST;
    use super::super::super::super::maths::Point;
    use super::super::super::super::script::tests::{memory, Nothing, BUGS, SCRIPT, THING};
    use super::*;
    use crate::Sim;

    const T: Trigger = Trigger(SCRIPT.0 + 0x100);

    /// Bugs has the number 1 and is 100 away, the thing itself has the number 9.
    fn level() -> Mem {
        let mut m = memory();
        THING.set_id(&mut m, 9);
        BUGS.set_id(&mut m, 1);
        m.set_u32(LEVEL_LIST, THING.0);
        THING.set_next_active(&mut m, BUGS.0);
        BUGS.set_at(&mut m, Point::new(60, 0, 80));
        m
    }

    fn does_hold(m: &mut Mem, what: u32, argument: u32, argument_2: u32, named: &mut Named) -> bool {
        T.set_does(m, what);
        T.set_argument(m, argument);
        T.set_argument_2(m, argument_2);
        holds(&mut World { m, sim: &Sim {}, out: &mut Nothing::default() }, THING, T, named)
    }

    #[test]
    fn each_question() {
        let mut m = level();
        playing(THING).set_picture(&mut m, 3);
        playing(THING).set_flags(&mut m, flag::LAST_PICTURE);
        playing(BUGS).set_picture(&mut m, 5);
        Actor(THING.0).set_touched_by(&mut m, 1);
        for (what, argument, argument_2, yes) in [
            (0, 0, 0, true),
            (asks::AT_PICTURE, 3, 0, true),
            (asks::AT_PICTURE, 4, 0, false),
            (asks::AT_LAST_PICTURE, 0, 0, true),
            (asks::IS_TOUCHED, 0, 1, true),
            (asks::IS_TOUCHED, 0, 2, false),
            (asks::PLAYER_NEAR, 100, 0, true),
            (asks::PLAYER_NEAR, 99, 0, false),
            (asks::PLAYER_NEAR | asks::FAR, 100, 0, true),
            (asks::OTHER_NEAR, 100, 1, true),
            (asks::OTHER_NEAR, 100, 2, false),
            (asks::OTHER_SHOWS, 5, 1, true),
            (asks::OTHER_SHOWS, 6, 1, false),
        ] {
            assert_eq!(does_hold(&mut m, what, argument, argument_2, &mut Named::default()), yes, "{what:#x} {argument} {argument_2}");
        }
        playing(THING).set_ticks(&mut m, 1);
        assert!(!does_hold(&mut m, asks::AT_PICTURE, 3, 0, &mut Named::default()));
    }

    #[test]
    fn it_mixes_up_bugs_and_the_thing_before() {
        let mut m = level();
        let mut named = Named::default();
        assert!(does_hold(&mut m, asks::OTHER_NEAR, 0, 9, &mut named)); // itself: no distance at all
        assert!(does_hold(&mut m, asks::PLAYER_NEAR, 100, 0, &mut named));
        assert!(!does_hold(&mut m, asks::OTHER_NEAR, 0, 9, &mut named));
    }
}
