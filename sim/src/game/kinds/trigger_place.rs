//! A place in the level where something happens: it is not seen, it only goes through its triggers in every step. Most of what a level tells and
//! does is written this way: Bugs comes near and a text is shown, a switch opens a door, a crate gets its carrot, the level is left.
use super::super::maths::{Point, Short, ONE};
use super::super::menus;
use super::super::moving::place_block;
use super::super::object::{point, set_point, set_short, shape, state, Object};
use super::super::pool;
use super::super::pose::Block;
use super::super::sequence::{change_state, make_player, put_player};
use super::super::World;
use super::trigger::{does, distance, is_lucky, thing_with, Trigger};
use super::go;
use crate::helpers::rand;
use crate::mem::Mem;

/// More bits of `Trigger::does`.
mod more {
    /// asks how far Bugs is, or the thing whose number is the second argument. The argument is the distance
    pub const PLAYER_NEAR: u32 = 0x800_0000;
    pub const OTHER_NEAR: u32 = 0x1000_0000;
    /// far away instead of near; and the height counts, too
    pub const FAR: u32 = 0x20_0000;
    pub const WITH_HEIGHT: u32 = 0x1;
    /// the thing with the second argument's number gets the state with the argument's number
    pub const CHANGE_OTHER: u32 = 0x40_0000;
    /// makes a thing after the pattern with the second argument's number
    pub const MAKE: u32 = 0x100;
    /// the same, and it looks anywhere
    pub const MAKE_TURNED: u32 = 0x4_0000;
    /// it hangs on Bugs; and it gets this place's value
    pub const ON_PLAYER: u32 = 0x1000;
    pub const WITH_VALUE: u32 = 0x100_0000;
    /// Bugs is put here and looks where this place looks
    pub const PUT_PLAYER: u32 = 0x800;
}

pub fn step(w: &mut World, o: Object) {
    draw_camera(w.m, o);
    if let Some(goes) = menus::answer_place(w, o) {
        if goes {
            go(w.m, o);
        }
        return;
    }
    let mut next = Trigger::first(w.m, o);
    while let Some(t) = next {
        next = t.next(w.m);
        let what = t.does(w.m);
        // Here only the low halves of the two numbers count.
        let most = [t.argument(w.m) as u16 as u32, t.argument_2(w.m) as u16 as u32];
        if !is_lucky(w.m, what, most) {
            continue;
        }
        if !t.holds(w, o) {
            let otherwise = t.leads_to(w.m);
            if otherwise != 0 {
                next = behind(w.m, t, otherwise);
            }
            continue;
        }
        if !happen(w, o, t, what) {
            continue;
        }
        if what & does::THING_GOES != 0 {
            return go(w.m, o);
        }
        if what & does::GO_ON == 0 {
            return;
        }
    }
}

/// Some places draw the camera to them, always or when Bugs is near.
fn draw_camera(m: &mut Mem, o: Object) {
    /// the thing the camera turns to; it lasts for a step
    const WATCHED: u32 = 0x4b_3950;
    /// bits of `Object::traits_2`
    const ALWAYS: u32 = 0x10;
    const WHEN_NEAR: u32 = 0x4;
    const NEAR: i32 = 2000;
    let traits = o.traits_2(m);
    let is_near = |m: &Mem| Point { y: 0, ..Object::player(m).at(m).minus(o.at(m)) }.rough_length() < NEAR;
    if traits & ALWAYS != 0 || traits & WHEN_NEAR != 0 && is_near(m) {
        m.set_u32(WATCHED, o.0);
    }
}

/// "Otherwise go on with trigger number so and so", which has to stand further behind. If a trigger names itself, the original goes on from
/// wherever an old number in its work space points to; here the list ends. No level does that.
fn behind(m: &Mem, t: Trigger, number: u16) -> Option<Trigger> {
    std::iter::successors(t.next(m), |t| t.next(m)).find(|t| t.number(m) == number)
}

/// Asks the last question, the distance, and does everything the trigger says except for going itself. False: the question's answer is no, or
/// the thing it is about is not there. Then the next trigger has its turn, whatever this one says about that.
fn happen(w: &mut World, o: Object, t: Trigger, what: u32) -> bool {
    let has = |bit: u32| what & bit != 0;
    let other = |m: &Mem| thing_with(m, t.argument_2(m));
    if has(more::CHANGE_OTHER) {
        let Some(other) = other(w.m) else { return false };
        let number = t.argument(w.m) as u16;
        change_state(w.m, other, number);
    } else if has(more::PLAYER_NEAR | more::OTHER_NEAR) {
        let from = if has(more::OTHER_NEAR) {
            let Some(other) = other(w.m) else { return false };
            other.at(w.m)
        } else {
            place_of_player(w.m)
        };
        let far = distance(o.at(w.m), from, has(more::WITH_HEIGHT));
        let limit = t.argument(w.m);
        let is_there = if has(more::FAR) { far >= limit } else { far <= limit };
        if !is_there {
            return false;
        }
    }

    t.run(w, o);
    t.sounds(w, o);
    if has(more::MAKE | more::MAKE_TURNED) && !make(w.m, o, t, what) {
        return false;
    }
    if has(does::REMOVE_OTHER) {
        let Some(other) = other(w.m) else { return false };
        go(w.m, other);
    }
    if has(more::PUT_PLAYER) {
        let player = Object::player(w.m);
        let direction = o.angles(w.m).y;
        let angles = player.angles(w.m);
        player.set_angles(w.m, Short { y: direction, ..angles });
        let here = o.at(w.m);
        put_player(w.m, here);
        player.change_state(w.m, 0, state::WATCHED);
    }
    if has(does::MAKE_PLAYER) {
        let how = t.argument_2(w.m) as u16;
        make_player(w.m, o, how);
    }
    if has(does::LEAVE_LEVEL) {
        t.leave_level(w.m);
    }
    true
}

/// The loader notes where Bugs' place lies.
fn place_of_player(m: &Mem) -> Point {
    const PLACE: u32 = 0x4b_3724;
    point(m, m.u32(PLACE))
}

/// Makes a thing here. False: there is no such pattern, or no room for another thing.
fn make(m: &mut Mem, o: Object, t: Trigger, what: u32) -> bool {
    /// all directions of a full turn
    const ANY_DIRECTION: u32 = 0xfff;
    let (at, angles) = (o.at(m), o.angles(m));
    let pattern = t.argument_2(m) as i16;
    let Some(new) = pool::make(m, pattern, Some(at), Some(angles)) else { return false };
    let room = o.room(m);
    new.set_room(m, room);
    if what & more::ON_PLAYER != 0 {
        hang_on_player(m, new);
    }
    if what & more::MAKE_TURNED != 0 {
        let y = (rand(m) & ANY_DIRECTION) as i16;
        let angles = new.angles(m);
        new.set_angles(m, Short { y, ..angles });
    }
    if what & more::WITH_VALUE != 0 {
        let value = o.value(m);
        new.set_value(m, value);
    }
    true
}

/// In his full size and with his turn, right where he is. It keeps the room of the place that made it, and Bugs himself does not know of it.
fn hang_on_player(m: &mut Mem, new: Object) {
    let full = ONE as i32;
    let player = Object::player(m);
    let held = new.0 + shape::HELD;
    set_point(m, held, Point::new(full, full, full));
    set_short(m, held + 0x10, Short::default());
    set_point(m, held + 0x18, Point::default());
    new.set_shape_parent(m, Block::of(player).0);
    new.set_shape_address(m, held);
    new.set_carried_by_address(m, player.0);
    place_block(m, Block::of(new).0);
}

#[cfg(test)]
mod tests {
    use super::super::super::script::tests::{memory, Nothing, SCRIPT, THING};
    use super::*;
    use crate::Sim;

    /// Three triggers with the numbers 1 to 3. The first never holds, the others count up a variable each.
    fn three(otherwise: u16, does_2: u32) -> (u8, u8) {
        let mut m = memory();
        let all = [0, 1, 2].map(|i| Trigger(SCRIPT.0 + 0x24 * i));
        THING.set_triggers_address(&mut m, all[0].0);
        for (i, t) in all.into_iter().enumerate() {
            t.set_next_address(&mut m, all.get(i + 1).map_or(0, |n| n.0));
            t.set_number(&mut m, i as u16 + 1);
            m.set_u8(t.0 + 0x10, if i == 0 { 0xff } else { 0 });
            m.set_u8(t.0 + 0x13, 3);
            m.set_u16(t.0 + 0x16, 100 + i as u16);
        }
        all[0].set_leads_to(&mut m, otherwise);
        all[1].set_does(&mut m, does_2);
        step(&mut World { m: &mut m, sim: &Sim {}, out: &mut Nothing::default() }, THING);
        (m.u8(0x4b_2260 + 101), m.u8(0x4b_2260 + 102))
    }

    #[test]
    fn one_trigger_after_the_other() {
        assert_eq!(three(0, 0), (1, 0)); // only the first that holds
        assert_eq!(three(0, does::GO_ON), (1, 1));
        assert_eq!(three(3, 0), (0, 1)); // otherwise number 3
        assert_eq!(three(9, 0), (0, 0)); // there is none
    }
}
