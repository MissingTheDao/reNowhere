//! Things that would hang in the dark far away. Most things sleep while their room is not seen or while they are far; a few have neither rule,
//! and the original draws them wherever it can see that far, although nothing of their room is there. Modern shows them only as far as the level
//! itself is made for, and in its fog, so they go and come softly.
use super::super::awake::is_drawn;
use super::super::object::Object;
use super::super::script::fields::fixed;
use super::super::better;
use crate::mem::Mem;

const ROOM_PARTS: u32 = 0x4b37a0;
const BACKDROP: i16 = 9;
/// Bits of `Object::wake_rules`: it sleeps with its room, or by its distance.
const HAS_A_RULE: u16 = 1 | 2;
/// Bits of `Object::traits_2`: far scenery; without fog, that is, never too far.
const ENDLESS: u32 = 0x200_0000 | 0x2000_0000;

/// Does this thing show although nothing of its room does?
pub fn is_stray(m: &Mem, o: Object) -> bool {
    let is_stray = better::now().no_strays && shows_through_nothing(m, o);
    if crate::env_var!("STRAYLOG").is_ok() {
        note(m, o, is_stray);
    }
    is_stray
}

/// STRAYLOG (a check of ours): says when a thing becomes a stray and when it is none any more.
fn note(m: &Mem, o: Object, is_stray: bool) {
    thread_local! { static WAS: std::cell::RefCell<std::collections::HashMap<u32, bool>> = Default::default(); }
    if WAS.with_borrow_mut(|was| was.insert(o.0, is_stray)).unwrap_or(false) == is_stray {
        return;
    }
    let step = crate::stephash_port::CURRENT.load(std::sync::atomic::Ordering::Relaxed);
    let far = o.at(m).minus(super::super::object::point(m, 0x4b_38c0)).rough_length();
    eprintln!("[stray] step {step} thing {:#x} room {} far {far} {}", o.0, o.room(m), if is_stray { "is a stray" } else { "is none" });
}

fn shows_through_nothing(m: &Mem, o: Object) -> bool {
    /// The camera of a scene goes where it likes, and those who play in it may be far from the room they began in.
    const SCENE: u32 = 0x300;
    let endless = o.kind(m) == BACKDROP || o.traits_2(m) & ENDLESS == ENDLESS;
    if endless || o.wake_rules(m) & HAS_A_RULE != 0 || m.u32(fixed::CAMERA_FLAGS) & SCENE != 0 {
        return false;
    }
    // What hangs on another thing is where that one is.
    let carrier = |o: &Object| Some(Object(o.carried_by_address(m))).filter(|c| c.0 != 0);
    const LONGEST_CHAIN: usize = 8;
    let whole = std::iter::successors(Some(o), carrier).take(LONGEST_CHAIN).last().unwrap_or(o);
    let player = Object::player(m);
    if whole == player || o.carries_address(m) == player.0 && player.0 != 0 {
        return false;
    }
    has_a_room(m, whole) && !is_drawn(m, whole)
}

/// Some scenery names a room its level does not have. It belongs to all of them.
fn has_a_room(m: &Mem, o: Object) -> bool {
    /// A level's list of rooms; the numbers of the things are never larger.
    const ROOMS_MOST: i16 = 0x40;
    let room = o.room(m);
    (0..ROOMS_MOST).contains(&room) && m.u32(ROOM_PARTS + 4 * room as u32) != 0
}

#[cfg(test)]
mod tests {
    use super::super::super::better::Better;
    use super::super::super::script::tests::{memory, BUGS, THING};
    use super::*;

    const ROOM: i16 = 5;
    /// not in the picture; the level has it
    const OTHER_ROOM: i16 = 6;

    /// Only room 5 is drawn.
    fn picture(room: i16) -> Mem {
        let mut m = memory();
        for r in [ROOM, OTHER_ROOM] { m.set_u32(ROOM_PARTS + 4 * r as u32, 0x10_0000); }
        m.set_i16(0x4b_39dc, 1);
        m.set_i16(0x4b_3460, ROOM);
        THING.set_room(&mut m, room);
        THING.set_kind(&mut m, 0xe);
        THING.set_wake_rules(&mut m, 0x40);
        THING.set_carried_by_address(&mut m, 0);
        m
    }

    fn strays(m: &Mem) -> bool {
        better::set(Better { no_strays: true, ..Better::ORIGINAL });
        let answer = is_stray(m, THING);
        better::set(Better::ORIGINAL);
        answer
    }

    #[test]
    fn a_thing_without_its_room_is_a_stray() {
        assert!(strays(&picture(OTHER_ROOM)));
        assert!(!strays(&picture(ROOM)), "its room is there");
        assert!(!is_stray(&picture(OTHER_ROOM), THING), "Original draws it");
    }

    #[test]
    fn scenery_of_no_room_stays() {
        assert!(!strays(&picture(-1)));
        assert!(!strays(&picture(30)), "a room the level does not have");
        let of = |change: fn(&mut Mem)| { let mut m = picture(OTHER_ROOM); change(&mut m); strays(&m) };
        assert!(of(|_| ()));
        assert!(!of(|m| THING.set_kind(m, BACKDROP)));
        assert!(!of(|m| THING.set_traits_2(m, ENDLESS)));
        assert!(of(|m| THING.set_traits_2(m, 0x200_0000)), "far scenery in fog, as the round door is");
        assert!(!of(|m| THING.set_wake_rules(m, 1)), "it sleeps by itself");
        assert!(!of(|m| m.set_u32(fixed::CAMERA_FLAGS, 0x100)), "a scene");
    }

    #[test]
    fn what_hangs_on_a_thing_goes_with_it() {
        let hangs = |carrier: Object, room: i16| {
            let mut m = picture(ROOM);
            THING.set_carried_by_address(&mut m, carrier.0);
            carrier.set_room(&mut m, room);
            strays(&m)
        };
        let other = Object(THING.0 + 0x400);
        assert!(hangs(other, OTHER_ROOM) && !hangs(other, ROOM));
        assert!(!hangs(BUGS, OTHER_ROOM), "Bugs has it with him");
    }
}
