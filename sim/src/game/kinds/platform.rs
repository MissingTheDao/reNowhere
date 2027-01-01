//! Things Bugs stands on: they tilt under him, sink, go to and fro or up and down, wait as a lift, or carry him along as a belt.
//!
//! The program has six more, which no level of the game uses and which are not here: two that turn, one that rocks, one that rises under
//! Bugs, a belt that can be switched on, and one that goes to and fro on a word of a script.
use super::super::animation::{self, flag};
use super::super::contact::stands_in;
use super::super::hurting::hurt;
use super::super::maths::{sine, Point, Short, FULL_TURN};
use super::super::moving::place;
use super::super::object::{point, set_point, shape, turn, view, Object};
use super::super::pose::Block;
use super::super::script::conditions_player::bits::{DYING, HIT, HURT, RIDES};
use super::super::World;
use super::trigger::{does, Trigger};
use super::{go, playing, set_up, work_space, Platform, RESTS};
use crate::mem::Mem;

view! {
    /// What a platform keeps in its thing.
    Track {
        /// how far it goes, the sign says to which side. Of a belt: its speed. Of one that tilts: see `NEVER`
        travel, set_travel: i16 at 0x17c;
        /// where in its way to and fro it is: a full turn there and back
        phase, set_phase: i16 at 0x17e;
        /// the upper end and the lower one of a way up or down
        top, set_top: i32 at 0x184;
        bottom, set_bottom: i32 at 0x194;
        /// the middle of a way to and fro. Its height lies where others have `bottom`
        middle, set_middle: Point at 0x190;
    }
}

/// Bits of `Object::state` of a platform.
mod is {
    /// the order of a script to a lift; of one that sinks: it is at the upper / the lower end
    pub const UP: u32 = 0x20_0000;
    pub const DOWN: u32 = 0x40_0000;
    /// at an end of its way. The level's triggers ask for it
    pub const AT_AN_END: u32 = 0x2000;
    /// Bugs has to keep away from it
    pub const DANGEROUS: u32 = 0x40;
    /// it has touched Bugs
    pub const TOUCHES: u32 = 0x8000;
    /// what others tell it for one step
    pub const OF_THIS_STEP: u32 = 0x0e98_9080;
}

/// Where a shape has its place.
const PLACE: u32 = 0x18;

pub fn step(w: &mut World, o: Object, does: Platform) {
    if o.parts_address(w.m) == 0 {
        begin(w, o, does);
    }
    match does {
        Platform::Tilts => tilt(w.m, o),
        Platform::Sinks => sink(w.m, o),
        Platform::Lift => lift(w.m, o),
        Platform::ToAndFro => {
            let far = swing(w.m, o, true);
            put_beside_middle(w.m, o, Point::new(0, 0, far));
        }
        Platform::UpAndDown => {
            let far = swing(w.m, o, false);
            put_beside_middle(w.m, o, Point::new(0, far, 0));
        }
        Platform::Belt => take_along(w.m, o),
    }
    if !run_triggers(w, o) {
        return;
    }
    crush(w.m, o);
    place(w.m, o);
    o.change_state(w.m, is::OF_THIS_STEP, 0);
}

fn begin(w: &mut World, o: Object, does: Platform) {
    /// steps of a full way there and back: 256
    const USUAL_SWING: i16 = 0x10;
    const USUAL_LIFT: i16 = 5;
    let work = work_space(w.m);
    animation::play(w, o, playing(o), RESTS, flag::ONCE, work);
    set_up(w.m, o);

    let m = &mut *w.m;
    let track = Track(o.0);
    match does {
        Platform::Tilts => {
            let angles = o.angles(m);
            o.set_angles(m, Short { z: 0, ..angles });
        }
        Platform::ToAndFro | Platform::UpAndDown => {
            // The level gives the whole way and one end of it. From now on it is half of the way, from the middle.
            let half = track.travel(m) >> 1;
            track.set_travel(m, half);
            let middle = if does == Platform::ToAndFro {
                place(m, o);
                o.at(m).plus(turn(m, Block::of(o).placement_address()).point(Point::new(0, 0, half as i32)))
            } else {
                o.at(m).plus(Point::new(0, half as i32, 0))
            };
            track.set_middle(m, middle);
            track.set_phase(m, 0);
            use_if_none(m, o, USUAL_SWING);
        }
        Platform::Sinks | Platform::Lift => {
            use_if_none(m, o, USUAL_LIFT);
            let (y, travel) = (o.at(m).y, track.travel(m) as i32);
            let end = y.wrapping_add(travel);
            let (top, bottom) = if travel >= 0 { (y, end) } else { (end, y) };
            track.set_top(m, top);
            track.set_bottom(m, bottom);
            if does == Platform::Lift {
                o.change_state(m, 0, is::AT_AN_END);
            }
        }
        Platform::Belt => {}
    }
}

/// The value of these things is their speed; the level can leave it out.
fn use_if_none(m: &mut Mem, o: Object, speed: i16) {
    if o.value(m) == 0 {
        o.set_value(m, speed);
    }
}

fn carries_player(m: &Mem, o: Object) -> bool {
    let player = Object::player(m);
    o.carries_address(m) == player.0 && player.carried_by_address(m) == o.0
}

/// Moves Bugs on the platform, in its own directions.
fn slide_player(m: &mut Mem, x: i32, z: i32) {
    let place = Object::player(m).shape_address(m) + PLACE;
    let at = point(m, place).plus(Point::new(x, 0, z));
    set_point(m, place, at);
}

/// Tilts to the side Bugs stands on, the faster the farther out he is, and he slides down. Without him it comes back slowly.
fn tilt(m: &mut Mem, o: Object) {
    const USUAL_SPEED: i32 = 32;
    /// 31 degrees
    const STEEPEST: i16 = 0x164;
    /// bits of `Track::travel`: it does not tilt to its left / its right side
    const NEVER_LEFT: i16 = 1;
    const NEVER_RIGHT: i16 = 2;

    let speed = match o.value(m) {
        0 => USUAL_SPEED,
        speed => speed as i32,
    };
    let player = Object::player(m);
    let aside = point(m, player.0 + shape::RIDING + PLACE).x;
    let left = aside < 0;
    let never = if left { NEVER_LEFT } else { NEVER_RIGHT };
    let mut angles = o.angles(m);
    if !carries_player(m, o) || Track(o.0).travel(m) & never != 0 {
        angles.z = angles.z.wrapping_sub(angles.z >> 4);
        o.set_angles(m, angles);
        return;
    }

    // From the middle to this edge, without a sign: `side` has it.
    let margin = o.margin(m) as i32;
    let (side, edge) = if left { (-1, margin - o.box_low(m).x as i32) } else { (1, margin + o.box_high(m).x as i32) };
    let part_of_edge = |n: i32| speed.wrapping_mul(n) / edge;
    if (angles.z as i32) * side < STEEPEST as i32 {
        angles.z = (angles.z as i32).wrapping_add(part_of_edge(aside)) as i16;
        o.set_angles(m, angles);
    }
    slide_player(m, part_of_edge(angles.z as i32), 0);
}

/// Goes down as long as Bugs stands on it, and up again without him.
fn sink(m: &mut Mem, o: Object) {
    const SPEED: i32 = 5;
    let track = Track(o.0);
    let mut at = o.at(m);
    o.change_state(m, is::UP | is::DOWN, 0);
    let arrives = if carries_player(m, o) {
        let bottom = track.bottom(m);
        if at.y >= bottom {
            return;
        }
        at.y = at.y.wrapping_add(SPEED).min(bottom);
        (at.y == bottom).then_some(is::DOWN)
    } else {
        let top = track.top(m);
        if at.y <= top {
            return;
        }
        at.y = at.y.wrapping_sub(SPEED).max(top);
        (at.y == top).then_some(is::UP)
    };
    o.set_at(m, at);
    o.change_state(m, 0, arrives.unwrap_or(0));
}

/// Goes to the end a script has sent it to. The order counts as done one step after it has arrived.
fn lift(m: &mut Mem, o: Object) {
    let track = Track(o.0);
    let speed = o.value(m) as i32;
    let mut at = o.at(m);
    let (is_there, y) = if o.is(m, is::DOWN) {
        let bottom = track.bottom(m);
        let next = at.y.wrapping_add(speed);
        (at.y >= bottom, if next < bottom { next } else { bottom })
    } else if o.is(m, is::UP) {
        let top = track.top(m);
        let next = at.y.wrapping_sub(speed);
        (at.y <= top, if next > top { next } else { top })
    } else {
        return;
    };
    if is_there {
        return o.change_state(m, is::UP | is::DOWN, is::AT_AN_END);
    }
    // On the way up it is at the end at once, on the way down one step later.
    let at_top = !o.is(m, is::DOWN) && y == track.top(m);
    o.change_state(m, is::AT_AN_END, if at_top { is::AT_AN_END } else { 0 });
    at.y = y;
    o.set_at(m, at);
}

/// How far from the middle it is in this step: slower at the ends. The two kinds that do this notice their ends in a different way:
/// one looks at the next phase after it was cut to a full turn (`cut_first`), the other before. With the speeds of the levels it is the same.
fn swing(m: &mut Mem, o: Object, cut_first: bool) -> i32 {
    /// the phases of the two ends
    const ENDS: [i16; 2] = [0x400, 0xc00];
    let track = Track(o.0);
    let phase = track.phase(m);
    let far = sine(phase as i32).wrapping_mul(track.travel(m) as i32) >> 12;
    let next = phase.wrapping_add(o.value(m));
    let cut = next & (FULL_TURN - 1) as i16;
    let seen = if cut_first { cut } else { next };
    let passes_an_end = ENDS.iter().any(|&end| phase < end && end <= seen);
    o.change_state(m, is::AT_AN_END, if passes_an_end { is::AT_AN_END } else { 0 });
    track.set_phase(m, cut);
    far
}

fn put_beside_middle(m: &mut Mem, o: Object, way: Point) {
    let way = turn(m, Block::of(o).placement_address()).point(way);
    let at = Track(o.0).middle(m).plus(way);
    o.set_at(m, at);
}

fn take_along(m: &mut Mem, o: Object) {
    if carries_player(m, o) {
        slide_player(m, 0, Track(o.0).travel(m) as i32);
    }
}

/// Runs the first trigger that holds, and those behind it if it lets them. False: the platform goes.
fn run_triggers(w: &mut World, o: Object) -> bool {
    let mut next = Trigger::first(w.m, o);
    while let Some(t) = next {
        next = t.next(w.m);
        let needs_2 = t.needs_2(w.m);
        if !t.is_for_state(w.m, o) || needs_2 != 0 && o.state_2(w.m) & needs_2 == 0 || !t.holds(w, o) {
            continue;
        }
        t.run(w, o);
        t.sounds(w, o);
        let what = t.does(w.m);
        if what & does::THING_GOES != 0 {
            go(w.m, o);
            return false;
        }
        if what & does::GO_ON == 0 {
            break;
        }
    }
    true
}

/// Some platforms hurt Bugs when they meet him and he does not stand on them.
fn crush(m: &mut Mem, o: Object) {
    /// bits of `Object::traits`: it hurts him; even while he is hurt
    const HURTS: u32 = 0x2000_0000;
    const HURTS_AGAIN: u32 = 0x4000_0000;
    let player = Object::player(m);
    let traits = o.traits(m);
    if traits & HURTS == 0 || player.is(m, RIDES) {
        return o.change_state(m, is::DANGEROUS, 0);
    }
    o.change_state(m, 0, is::DANGEROUS);
    if player.is(m, DYING | HIT | HURT) && traits & HURTS_AGAIN == 0 {
        return;
    }
    if o.is(m, is::TOUCHES) || stands_in(m, player, o) || stands_in(m, o, player) {
        hurt(m, o, None);
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::script::tests::{memory, BUGS, THING};
    use super::*;

    #[test]
    fn it_tilts_to_his_side_and_he_slides_down() {
        for (aside, angle, slides) in [(50, 20, 8), (-50, -20, -8), (0, 0, 0)] {
            let mut m = memory();
            THING.set_box_low(&mut m, Short::new(-90, 0, 0));
            THING.set_box_high(&mut m, Short::new(90, 0, 0));
            THING.set_margin(&mut m, 10);
            THING.set_value(&mut m, 40);
            let riding = BUGS.0 + shape::RIDING;
            BUGS.set_shape_address(&mut m, riding);
            set_point(&mut m, riding + PLACE, Point::new(aside, 0, 7));
            THING.set_carries_address(&mut m, BUGS.0);
            BUGS.set_carried_by_address(&mut m, THING.0);
            tilt(&mut m, THING);
            assert_eq!(THING.angles(&m).z, angle);
            assert_eq!(point(&m, riding + PLACE), Point::new(aside + slides, 0, 7));
        }
    }

    #[test]
    fn a_lift_says_when_it_is_there() {
        let mut m = memory();
        let track = Track(THING.0);
        track.set_top(&mut m, 0);
        track.set_bottom(&mut m, 10);
        THING.set_value(&mut m, 6);
        THING.set_state(&mut m, is::DOWN | is::AT_AN_END);
        let mut go = |m: &mut Mem| {
            lift(m, THING);
            (THING.at(m).y, THING.state(m))
        };
        assert_eq!([go(&mut m), go(&mut m), go(&mut m)], [(6, is::DOWN), (10, is::DOWN), (10, is::AT_AN_END)]);
        THING.set_state(&mut m, is::UP);
        assert_eq!([go(&mut m), go(&mut m), go(&mut m)], [(4, is::UP), (0, is::UP | is::AT_AN_END), (0, is::AT_AN_END)]);
    }

    #[test]
    fn the_ends_of_a_swing() {
        let mut m = memory();
        let track = Track(THING.0);
        THING.set_value(&mut m, 0x20);
        for (phase, end, next) in [(0x3d0, false, 0x3f0), (0x3f0, true, 0x410), (0x410, false, 0x430), (0xbf0, true, 0xc10), (0xff0, false, 0x10)] {
            for cut_first in [false, true] {
                track.set_phase(&mut m, phase);
                swing(&mut m, THING, cut_first);
                assert_eq!((THING.is(&m, is::AT_AN_END), track.phase(&m)), (end, next));
            }
        }
    }
}
