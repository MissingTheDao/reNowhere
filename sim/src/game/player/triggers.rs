//! The triggers of his moves: which state comes next, and what the thing in his hand does about it.
use super::super::object::{view, Object};
use super::super::script::fields::game;
use super::super::script::{self, Script};
use super::super::World;
use super::moves::{self, Move};
use super::{carrier_of, held_by, mark, mark_2, move_of, own, Step, ACTOR};
use crate::mem::Mem;

view! {
    /// If all this holds, he goes on to another state. The triggers of a move stand one behind the other and have its trigger number.
    Trigger {
        next_address, set_next_address: u32 at 0x00;
        number, set_number: u16 at 0x04;
        /// buttons that have to be pressed all together, or `ANY_BUTTON`
        all_buttons, set_all_buttons: u16 at 0x06;
        /// buttons of which one has to be pressed, 0 = no matter
        one_button, set_one_button: u16 at 0x08;
        /// the state he goes on to, or `STAYS`
        leads_to, set_leads_to: u16 at 0x0a;
        /// the state for what he holds, 0 = as before, or `LETS_GO`
        for_held, set_for_held: u16 at 0x0c;
        /// see `negated`
        negated, set_negated: u8 at 0x18;
        /// traits of what he holds, and of what carries him; 0 = no matter in these four
        held_is, set_held_is: u32 at 0x1c;
        carrier_is, set_carrier_is: u32 at 0x20;
        /// bits of his two states, one of which has to be there
        state_is, set_state_is: u32 at 0x24;
        state_2_is, set_state_2_is: u32 at 0x28;
    }
}

const ANY_BUTTON: u16 = 0xfff1;
const STAYS: u16 = 0xfff3;
const LETS_GO: u16 = 0xd3;

/// Bits of `Trigger::negated`: none of the bits may be there. No level uses them.
mod negated {
    pub const STATE_2: u8 = 1;
    pub const STATE: u8 = 2;
}

impl Trigger {
    fn some(address: u32) -> Option<Trigger> {
        (address != 0).then_some(Trigger(address))
    }

    fn script(self) -> Script {
        Script(self.0 + 0x0e)
    }

    /// Everything but the script.
    fn fits(self, m: &Mem, bugs: Object) -> bool {
        self.fits_held(m, bugs) && self.fits_carrier(m, bugs) && self.fits_states(m, bugs) && self.fits_buttons(m)
    }

    fn fits_held(self, m: &Mem, bugs: Object) -> bool {
        let wanted = self.held_is(m);
        wanted == 0 || held_by(m, bugs).is_some_and(|o| o.traits(m) & wanted != 0)
    }

    /// Asked for a springy carrier, an enemy whose move throws him up counts as well, and so does one he has just landed on.
    fn fits_carrier(self, m: &Mem, bugs: Object) -> bool {
        const SPRINGY: u32 = super::kind_of::SPRINGY;
        let (wanted, carrier) = (self.carrier_is(m), carrier_of(m, bugs));
        if wanted == 0 || carrier.is_some_and(|o| o.traits(m) & wanted != 0) {
            return true;
        }
        if wanted & SPRINGY == 0 {
            return false;
        }
        match carrier.filter(|o| o.kind(m) == ACTOR).and_then(|o| move_of(m, o)) {
            Some(its_move) => its_move.how(m) & Move::THROWS_UP != 0,
            None => bugs.state_2(m) & mark_2::BOUNCES != 0,
        }
    }

    fn fits_states(self, m: &Mem, bugs: Object) -> bool {
        let negated = self.negated(m);
        let fits = |wanted: u32, state: u32, bit: u8| wanted == 0 || (state & wanted != 0) != (negated & bit != 0);
        fits(self.state_is(m), bugs.state(m), negated::STATE) && fits(self.state_2_is(m), bugs.state_2(m), negated::STATE_2)
    }

    fn fits_buttons(self, m: &Mem) -> bool {
        const PRESSED: u32 = 0x1_000a;
        let pressed = m.u16(game(m) + PRESSED);
        let (one, all) = (self.one_button(m), self.all_buttons(m));
        (one == 0 || pressed & one != 0) && (pressed & all == all || all == ANY_BUTTON)
    }
}

/// Goes through the triggers of his move. The first one that fits counts, and after it no other is looked at.
pub fn run(w: &mut World, s: &mut Step) {
    note_begin_of_fall(w.m, s.bugs);
    if s.trigger == 0 || s.now.triggers(w.m) == 0 {
        return;
    }
    let (last, leads_to) = find(w, s);
    if let Some(last) = last {
        let state = last.for_held(w.m);
        tell_held_thing(w.m, s.bugs, state);
    }
    if leads_to != STAYS {
        go_on_to(w.m, s, leads_to);
    }
}

/// He stood or rode at the beginning of the step and falls now.
fn note_begin_of_fall(m: &mut Mem, bugs: Object) {
    let before = m.u32(own::STATE_BEFORE);
    if before & mark::FALLS == 0 && before & (mark::STANDS | mark::RIDES) != 0 && bugs.is(m, mark::FALLS) {
        let state_2 = bugs.state_2(m) | mark_2::BEGINS_TO_FALL;
        bugs.set_state_2(m, state_2);
    }
}

/// The trigger that fits, its script run, and where it leads.
/// If none fits the original stops at the first trigger that belongs to the next move in the list, and takes that one for the thing in his
/// hand. So it does here: in most levels the one behind those of his usual jumps lets go of it.
fn find(w: &mut World, s: &Step) -> (Option<Trigger>, u16) {
    let number = s.now.triggers(w.m);
    let mut next = Trigger::some(s.now.first_trigger(w.m, s.bugs));
    while let Some(t) = next.filter(|t| t.number(w.m) == number) {
        if t.fits(w.m, s.bugs) && script::holds(w, s.bugs, t.script()) {
            script::run(w, s.bugs, t.script());
            return (next, t.leads_to(w.m));
        }
        next = Trigger::some(t.next_address(w.m));
    }
    (next, STAYS)
}

fn tell_held_thing(m: &mut Mem, bugs: Object, state: u16) {
    if state == 0 {
        return;
    }
    let Some(held) = held_by(m, bugs) else { return };
    if state == LETS_GO {
        held.change_state(m, 0, mark::GOES);
        held.set_carried_by_address(m, 0);
        bugs.set_carries_address(m, 0);
    } else {
        // It keeps its state where Bugs has the step of his, and its step where Bugs has his state.
        held.set_asked_step(m, state);
        held.set_asked(m, 0);
        held.set_animation(m, 0);
    }
}

fn go_on_to(m: &mut Mem, s: &mut Step, mut number: u16) {
    /// Two states in which he goes on the ground. If he falls in them he falls the usual way, whatever the trigger says.
    const GOES: [u16; 2] = [5, 0x12];
    const FALLS: u16 = 7;
    let bugs = s.bugs;
    if GOES.contains(&s.state.number(m)) && bugs.is(m, mark::FALLS) {
        bugs.change_state(m, mark::FALLS, 0);
        number = FALLS;
    }
    moves::change(m, s, number);
    bugs.set_grip_part(m, 0);
    if s.now.how(m) & Move::ENDS_FLIGHT != 0 {
        bugs.change_state(m, mark::IN_THE_AIR, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::script::tests::{memory, BLOCK, BUGS, SCRIPT, THING};
    use super::*;

    const T: Trigger = Trigger(SCRIPT.0);

    #[test]
    fn buttons() {
        let mut m = memory();
        m.set_u16(BLOCK + 0x1_000a, 0x48);
        for (all, one, fits) in [
            (0x40, 0, true),
            (0x48, 0, true),
            (0x60, 0, false),
            (ANY_BUTTON, 0, true),
            (0, 0xf000, false),
            (ANY_BUTTON, 0xf008, true),
        ] {
            T.set_all_buttons(&mut m, all);
            T.set_one_button(&mut m, one);
            assert_eq!(T.fits_buttons(&m), fits, "{all:#x} {one:#x}");
        }
    }

    #[test]
    fn states_and_their_opposites() {
        let mut m = memory();
        BUGS.set_state(&mut m, 0x12);
        for (wanted, negated, fits) in [(0, 2, true), (2, 0, true), (0x200, 0, false), (2, 2, false), (0x200, 2, true), (2, 1, true)] {
            T.set_state_is(&mut m, wanted);
            T.set_negated(&mut m, negated);
            assert_eq!(T.fits_states(&m, BUGS), fits, "{wanted:#x} {negated}");
        }
    }

    #[test]
    fn springy_carriers() {
        let mut m = memory();
        T.set_carrier_is(&mut m, 0x8000);
        assert!(!T.fits_carrier(&m, BUGS));
        BUGS.set_state_2(&mut m, mark_2::BOUNCES);
        assert!(T.fits_carrier(&m, BUGS));
        let its_move = Move(SCRIPT.0 + 0x100);
        BUGS.set_carried_by_address(&mut m, THING.0);
        THING.set_kind(&mut m, ACTOR);
        THING.set_sequence_address(&mut m, its_move.0);
        assert!(!T.fits_carrier(&m, BUGS));
        its_move.set_how(&mut m, Move::THROWS_UP);
        assert!(T.fits_carrier(&m, BUGS));
    }
}
