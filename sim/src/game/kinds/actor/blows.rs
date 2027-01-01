//! Whom an actor hurts with its move: Bugs with its hand or by a mere touch, others with its hand or its body.
use super::super::super::contact::{holding, holds, standing_in_mine};
use super::super::super::hurting::{hurt, Blow};
use super::super::super::object::Object;
use super::super::super::script::conditions_player::bits::DYING;
use super::super::super::sequence::make_player;
use super::states::Move;
use super::{does, mark, note_meeting, HIT, READY_TO_ACT};
use crate::mem::Mem;

/// Trait of what can be hit.
const CAN_BE_HIT: u32 = 0x80;

pub(super) fn strike(m: &mut Mem, o: Object, now: Move) {
    const ANY_BLOW: u32 = does::HAND_HURTS | does::HITS | does::TOUCH_HURTS;
    let what = now.does(m);
    if what & ANY_BLOW == 0 || o.is(m, mark::NO_BLOWS | mark::LET_GO) {
        return o.change_state(m, READY_TO_ACT | mark::TOUCH_HURTS, 0);
    }
    o.change_state(m, 0, READY_TO_ACT);
    let hand = (o.grip_part(m) != 0).then(|| o.grip(m).short());
    if what & does::HAND_HURTS != 0 && hand.is_some_and(|hand| !is_knocked_over(m) && holds(m, Object::player(m), hand)) {
        hurt_bugs(m, o, now);
    }
    if what & does::TOUCH_HURTS != 0 {
        o.change_state(m, 0, mark::TOUCH_HURTS);
        if !is_knocked_over(m) && o.is(m, mark::TOUCHED_BUGS) {
            hurt_bugs(m, o, now);
        }
        if what & does::HITS != 0 {
            if let Some(other) = standing_in_mine(m, o, CAN_BE_HIT) {
                hit_with_body(m, o, now, other);
            }
        }
    } else if what & does::HITS != 0 {
        if let Some(other) = hand.and_then(|hand| holding(m, o, hand, CAN_BE_HIT, 0)) {
            hit_with_hand(m, o, now, other);
        }
    }
}

fn is_knocked_over(m: &Mem) -> bool {
    Object::player(m).is(m, HIT | DYING)
}

pub(super) fn hurt_bugs(m: &mut Mem, o: Object, now: Move) {
    let makes = now.makes_bugs(m);
    if hurt(m, o, Some(Blow(now.0))) && makes != 0 {
        make_player(m, o, makes);
    }
}

/// Bugs carries it and hits with it. None: it is not in his hand, somebody or nobody else moves it.
fn swung_by_bugs(m: &Mem, o: Object) -> Option<bool> {
    let player = Object::player(m);
    (o.carried_by_address(m) == player.0).then(|| player.is(m, READY_TO_ACT) && player.grip_part(m) != 0)
}

/// In Bugs' hand it takes something off the other one, but does not mark it as hit: so nothing comes of it until something else hits it.
fn hit_with_body(m: &mut Mem, o: Object, now: Move, other: Object) {
    match swung_by_bugs(m, o) {
        Some(true) => {}
        None if other != Object::player(m) => {
            other.change_state(m, 0, HIT);
            o.change_state(m, 0, mark::TOUCHED);
        }
        _ => return,
    }
    take_strength(m, o, now, other);
}

fn hit_with_hand(m: &mut Mem, o: Object, now: Move, other: Object) {
    match swung_by_bugs(m, o) {
        Some(true) => other.change_state(m, 0, HIT | mark::HIT_HARD),
        Some(false) => return,
        None => {
            other.change_state(m, 0, HIT);
            o.change_state(m, 0, mark::TOUCHED);
        }
    }
    take_strength(m, o, now, other);
}

fn take_strength(m: &mut Mem, o: Object, now: Move, other: Object) {
    note_meeting(m, o, other);
    let damage = now.target(m) as u16;
    other.set_damage(m, damage);
}

/// What an actor does to a thing it runs into.
pub(super) fn run_into(m: &mut Mem, o: Object, now: Move, other: Object) {
    let what = now.does(m);
    let is_bugs = other == Object::player(m);
    if what & does::HITS != 0 && !is_bugs && !other.is(m, HIT) && !gives_way(m, other) {
        let damage = if what & does::HITS_FOR_ONE != 0 { 1 } else { now.target(m) as u16 };
        other.set_damage(m, damage);
        other.change_state(m, 0, HIT);
        o.change_state(m, 0, mark::HAS_HIT);
    }
    if what & does::TOUCH_HURTS != 0 && is_bugs && !other.is(m, HIT) {
        hurt_bugs(m, o, now);
    }
}

/// The other one's move is one that puts something down. For things that are no actors the original takes the same place for a move, whatever
/// their kind has there.
fn gives_way(m: &Mem, other: Object) -> bool {
    let its_move = Move(other.sequence_address(m));
    its_move.0 != 0 && its_move.does(m) & does::PUTS_DOWN != 0
}

#[cfg(test)]
mod tests {
    use super::super::super::super::script::tests::{memory, BUGS, SCRIPT, THING};
    use super::*;

    const NOW: Move = Move(SCRIPT.0 + 0x100);
    const OTHER: Object = Object(SCRIPT.0 + 0x400);

    #[test]
    fn who_carries_it_decides_what_a_hit_means() {
        for (carrier, bugs, hand, hit) in [
            (0, 0, true, Some(HIT)),
            (BUGS.0, 0, true, None),
            (BUGS.0, READY_TO_ACT, true, Some(HIT | mark::HIT_HARD)),
            (BUGS.0, READY_TO_ACT, false, Some(0)),
        ] {
            let mut m = memory();
            NOW.set_target(&mut m, 7);
            THING.set_carried_by_address(&mut m, carrier);
            BUGS.set_state(&mut m, bugs);
            BUGS.set_grip_part(&mut m, 1);
            (if hand { hit_with_hand } else { hit_with_body })(&mut m, THING, NOW, OTHER);
            assert_eq!((OTHER.damage(&m), OTHER.state(&m)), hit.map_or((0, 0), |state| (7, state)));
        }
    }

    #[test]
    fn running_into_somebody_who_is_hit_already_takes_nothing() {
        for (before, damage) in [(0, 7), (HIT, 0)] {
            let mut m = memory();
            NOW.set_target(&mut m, 7);
            NOW.set_does(&mut m, does::HITS);
            OTHER.set_state(&mut m, before);
            run_into(&mut m, THING, NOW, OTHER);
            assert_eq!(OTHER.damage(&m), damage);
        }
    }
}
