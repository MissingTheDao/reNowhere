//! Things that take part from farther away than in the original, and more room for their parts.
//!
//! The original lets a thing sleep beyond a distance of its own. Modern multiplies that distance, but every thing that is awake takes parts from a
//! store of fixed size. So only a few new far ones join in each step, only while parts enough are free, and only in rooms that are drawn. One
//! that takes part goes on until it is too far even so, until its room has not been drawn for a while, or until parts are scarce.
//!
//! What this module remembers lies beside the game's memory: it is no part of a saved or recorded game.
use super::awake::{could_give_parts, is_drawn};
use super::loader::stores::PARTS;
use super::object::Object;
use super::{better, pool};
use crate::mem::Mem;
use std::cell::RefCell;
use std::collections::HashMap;

/// New far things in one step, and in each of the first steps of a level.
const NEW_MOST: i32 = 3;
const NEW_MOST_AT_START: i32 = 64;
const START_STEPS: i32 = 45;
/// What a thing without parts will take, more or less.
const PARTS_OF_ONE: i32 = 32;
/// So many have to be left after that.
const KEPT_FREE: i32 = 200;
/// With fewer free ones the far things give theirs back, one thing in each step.
const SCARCE: i32 = 160;
/// Steps a far thing goes on in a room that is not drawn.
const UNSEEN_MOST: u32 = 15;

/// What is known about one thing, by the numbers of the steps.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Known {
    /// last step it was awake in; 0 = it has to join anew
    awake: u32,
    /// last step it was awake in only because it may be farther away
    far: u32,
    /// steps its room has not been drawn, one after the other
    unseen: u32,
}

#[derive(Default)]
struct Far {
    step: u32,
    /// The things are asked for their step. At other times the answers of the last step count, and nothing is noted.
    asking: bool,
    known: HashMap<u32, Known>,
    free_parts: i32,
    joined: i32,
    dropped: i32,
    /// so many of the first steps of the level are left
    start: i32,
    level_is_new: bool,
}

/// What decides about a thing beyond its own distance.
struct Asked {
    own: i32,
    distance: i32,
    is_drawn: bool,
    has_parts: bool,
    /// how many parts it would give back; none: it cannot
    gives: Option<i32>,
}

impl Far {
    fn begin_step(&mut self, free_parts: i32) {
        self.start = if std::mem::take(&mut self.level_is_new) { START_STEPS } else { (self.start - 1).max(0) };
        self.free_parts = free_parts;
        (self.joined, self.dropped) = (0, 0);
        // The numbers begin where 0 is long ago.
        self.step = if self.step == 0 { 3 } else { self.step.wrapping_add(1) };
        /// More than all things of a level: it holds things that are long gone.
        const KNOWN_MOST: usize = 1536;
        if self.known.len() > KNOWN_MOST {
            self.known.clear();
        }
        self.asking = true;
    }

    fn is_far(&self, thing: u32) -> bool {
        self.known.get(&thing).is_some_and(|k| k.far == self.step)
    }

    /// May the thing be awake at up to `farthest`, not only at its own distance?
    fn may_be_far(&mut self, thing: u32, farthest: i32, asked: &Asked) -> bool {
        if !self.asking {
            return self.is_far(thing) && asked.distance <= farthest;
        }
        let mut k = self.known.get(&thing).copied().unwrap_or_default();
        k.far = 0;
        let was_awake = k.awake + 1 >= self.step;
        let mut may = false;
        if asked.distance <= asked.own {
            k.awake = self.step;
        } else if asked.distance <= farthest {
            may = if was_awake { self.goes_on(&mut k, asked) } else { self.joins(asked) };
            k.awake = if may { self.step } else { 0 };
            if may {
                k.far = self.step;
            }
        }
        self.known.insert(thing, k);
        may
    }

    fn goes_on(&mut self, k: &mut Known, asked: &Asked) -> bool {
        k.unseen = if asked.is_drawn { 0 } else { k.unseen + 1 };
        if k.unseen > UNSEEN_MOST {
            k.unseen = 0;
            return false;
        }
        match asked.gives {
            Some(parts) if self.free_parts < SCARCE && self.dropped == 0 => {
                self.dropped = 1;
                self.free_parts += parts;
                false
            }
            _ => true,
        }
    }

    fn joins(&mut self, asked: &Asked) -> bool {
        let takes = if asked.has_parts { 0 } else { PARTS_OF_ONE };
        let is_enough = if asked.has_parts { self.free_parts >= SCARCE } else { self.free_parts - takes >= KEPT_FREE };
        let most = if self.start > 0 { NEW_MOST_AT_START } else { NEW_MOST };
        let joins = self.joined < most && is_enough && asked.is_drawn;
        if joins {
            self.joined += 1;
            self.free_parts -= takes;
        }
        joins
    }
}

thread_local! { static FAR: RefCell<Far> = RefCell::default(); }

/// Before the things are asked who takes part in the step.
pub fn begin_step(m: &mut Mem) {
    if better::now().things_from > 100 {
        keep_more_parts(m);
        let (free, _) = pool::free_part_places(m);
        FAR.with_borrow_mut(|f| f.begin_step(free));
    }
}

/// All things have had their turn.
pub fn end_step() {
    FAR.with_borrow_mut(|f| f.asking = false);
}

pub fn level_is_loaded() {
    FAR.with_borrow_mut(|f| f.level_is_new = true);
}

/// How far away the thing falls asleep, if it is at `distance` now. `own`: the distance the level gives it.
pub fn sleeping_distance(m: &Mem, o: Object, own: i32, distance: i32) -> i32 {
    let from = better::now().things_from;
    if from <= 100 {
        return own;
    }
    let farthest = ((own as i64 * (from as i64 * 256 / 100)) >> 8) as i32;
    /// A list of parts that goes round in a circle ends here.
    const PARTS_MOST: usize = 64;
    let asked = Asked {
        own,
        distance,
        is_drawn: is_drawn(m, o),
        has_parts: o.parts_address(m) != 0,
        gives: could_give_parts(m, o).then(|| pool::parts_of(m, o).take(PARTS_MOST).count() as i32),
    };
    if FAR.with_borrow_mut(|f| f.may_be_far(o.0, farthest, &asked)) { farthest } else { own }
}

/// It takes part in this step only because it may be farther away.
pub fn is_far(o: Object) -> bool {
    better::now().things_from > 100 && FAR.with_borrow(|f| f.is_far(o.0))
}

/// Beside the game's memory there is room for this many parts.
pub const STORE: u32 = 0x5800_0000;
pub const STORE_PLACES: i16 = 8000;
const MORE: i16 = 1024;

thread_local! {
    /// How many places the store had when it was last looked at, and how many have been emptied.
    static STORE_HAS: std::cell::Cell<(i16, i16)> = const { std::cell::Cell::new((0, 0)) };
}

/// Gives the parts of a level a store of their own with more places. While the stores are emptied, which then empties this one.
pub fn make_room(m: &mut Mem) {
    let places = PARTS.count(m);
    if !better::now().more_parts || !(1..STORE_PLACES).contains(&places) {
        return;
    }
    if m.find(STORE, 1).is_none() {
        m.add(STORE, vec![0; STORE_PLACES as usize * PARTS.size as usize]);
    }
    let more = (places + MORE).min(STORE_PLACES);
    PARTS.move_to(m, STORE);
    PARTS.set_count(m, more);
    STORE_HAS.set((more, more));
}

/// A level that begins anew from a menu only sets the number of places back.
fn keep_more_parts(m: &mut Mem) {
    let (had, emptied) = STORE_HAS.get();
    let places = PARTS.count(m);
    if PARTS.first(m) != STORE || places <= 0 || places == had {
        return;
    }
    let more = places.saturating_add(MORE).min(STORE_PLACES);
    for i in emptied..more {
        pool::empty_part(m, STORE + i as u32 * PARTS.size);
    }
    PARTS.set_count(m, more);
    STORE_HAS.set((more, emptied.max(more)));
}

#[cfg(test)]
mod tests {
    use super::*;

    const THING: u32 = 0x1000;

    fn far_away() -> Asked {
        Asked { own: 100, distance: 300, is_drawn: true, has_parts: false, gives: None }
    }

    /// In a step long after the level began.
    fn in_a_step(free_parts: i32) -> Far {
        let mut f = Far::default();
        f.begin_step(free_parts);
        f
    }

    #[test]
    fn only_three_new_ones_join_in_a_step() {
        let mut f = in_a_step(5000);
        let join = |f: &mut Far, from: u32| (from..from + 100).filter(|&t| f.may_be_far(t, 400, &far_away())).count();
        assert_eq!(join(&mut f, 0), 3);
        f.begin_step(5000);
        // The three go on, and three others come.
        assert_eq!(join(&mut f, 0), 6);
        f.level_is_new = true;
        f.begin_step(50_000);
        assert_eq!(join(&mut f, 1000), 64);
    }

    #[test]
    fn nobody_joins_beyond_the_last_distance_or_unseen_or_without_parts() {
        let mut f = in_a_step(5000);
        assert!(!f.may_be_far(1, 299, &far_away()));
        assert!(!f.may_be_far(2, 400, &Asked { is_drawn: false, ..far_away() }));
        // 32 parts for it and 200 that stay
        assert!(!in_a_step(231).may_be_far(3, 400, &far_away()));
        assert!(in_a_step(232).may_be_far(3, 400, &far_away()));
        assert!(!in_a_step(159).may_be_far(4, 400, &Asked { has_parts: true, ..far_away() }));
        assert!(in_a_step(160).may_be_far(4, 400, &Asked { has_parts: true, ..far_away() }));
    }

    #[test]
    fn one_that_was_near_goes_on_when_it_is_far() {
        let mut f = in_a_step(0);
        assert!(!f.may_be_far(THING, 400, &Asked { distance: 100, ..far_away() }));
        assert!(!f.is_far(THING));
        f.begin_step(0);
        assert!(f.may_be_far(THING, 400, &far_away()));
        assert!(f.is_far(THING));
        // A step in which nobody asked for it: it has to join anew, and there are no parts.
        f.begin_step(0);
        f.begin_step(0);
        assert!(!f.may_be_far(THING, 400, &far_away()));
    }

    #[test]
    fn a_far_one_stays_for_fifteen_steps_in_a_room_that_is_not_drawn() {
        let mut f = in_a_step(5000);
        assert!(f.may_be_far(THING, 400, &far_away()));
        let unseen = Asked { is_drawn: false, ..far_away() };
        for _ in 0..15 {
            f.begin_step(5000);
            assert!(f.may_be_far(THING, 400, &unseen));
        }
        f.begin_step(5000);
        assert!(!f.may_be_far(THING, 400, &unseen));
    }

    #[test]
    fn while_parts_are_scarce_one_thing_in_each_step_gives_its_own_back() {
        let mut f = in_a_step(5000);
        let gives = Asked { has_parts: true, gives: Some(5), ..far_away() };
        for t in [1, 2, 3] {
            assert!(f.may_be_far(t, 400, &gives));
        }
        f.begin_step(159);
        // The first has none to give; the second gives five, which is enough for the moment.
        assert!(f.may_be_far(1, 400, &far_away()));
        assert!(!f.may_be_far(2, 400, &gives));
        assert_eq!(f.free_parts, 164);
        assert!(f.may_be_far(3, 400, &gives));
    }

    #[test]
    fn between_the_steps_the_last_answers_count_and_nothing_is_noted() {
        let mut f = in_a_step(5000);
        assert!(f.may_be_far(THING, 400, &far_away()));
        f.asking = false;
        assert!(f.may_be_far(THING, 400, &Asked { is_drawn: false, ..far_away() }));
        assert!(!f.may_be_far(THING, 299, &far_away()));
        assert!(!f.may_be_far(THING + 1, 400, &far_away()));
        assert_eq!(f.known.len(), 1);
    }
}
