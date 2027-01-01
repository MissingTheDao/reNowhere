//! How an actor goes. Its move gives it a wish, in its own directions: ahead, up, to the side. The wish is turned into the level's directions,
//! then other things, a jump, walls and edges have their say, and what is left is its way in this step.
use super::super::super::floor::{find_floor, ground_at, mark as floor_mark, walk, Ground};
use super::super::super::maths::{angle_of, sine, Point, Short, Turn};
use super::super::super::moving::{self, place, place_block, place_of_part, put_down};
use super::super::super::object::{point, set_point, shape, short, state, Object};
use super::super::super::pose::Block;
use super::super::super::ways::{find_way, Allowed};
use super::super::super::{named_difference, World};
use super::riding::stand_alone;
use super::states::Move;
use super::{does, facing, how, jumping, led, mark, meeting, turn_wheel, Actor, EYE};
use crate::helpers::rand;
use crate::mem::Mem;

/// What the parts of a step's way hand on to each other.
pub(super) struct Going {
    /// in the thing's own directions: x to the side, y down, z ahead
    pub wish: Short,
    /// in the level's
    pub way: Point,
    /// what is known of the ground. What a question does not answer keeps its number from the question before
    pub ground: Ground,
    /// it has just got on something: no jump in this step
    pub got_on: bool,
}

/// The way of this step. A thing that stands or is carried along has none.
pub(super) fn go_on(w: &mut World, o: Object, now: Move) -> Point {
    let mut going = Going { wish: Short::default(), way: Point::default(), ground: Ground::in_room(o.room(w.m)), got_on: false };
    let m = &mut *w.m;
    let (what, manner) = (now.does(m), now.how(m));
    if manner & how::WHEEL != 0 {
        turn_wheel(m, o);
    }
    if what & does::STANDS != 0 || o.is(m, mark::ON_THE_WAY) {
        return going.way;
    }
    if what & does::PUTS_DOWN != 0 {
        put_down_carried(m, o);
    }
    if what & does::HOVERS != 0 {
        hover(m, o, now, &mut going.ground);
    }
    if what & does::SLIDES != 0 {
        slide(m, o, now, &mut going);
    }
    wish(m, o, now, &mut going.wish);
    facing::turn_to_somebody(m, o, now, &mut going.wish);
    going.way = in_level(m, o, going.wish);

    if what & does::THROUGH_THINGS == 0 {
        meeting::meet_things(m, o, now, &mut going);
    }
    if what & does::JUMPS != 0 && !going.got_on {
        jumping::jump(w, o, now, &mut going.ground);
    }
    let m = &mut *w.m;
    if going.way != Point::default() {
        look_for_way(m, o, now, &mut going);
    }
    let has_floor = what & does::WITHOUT_FLOOR == 0;
    if has_floor || manner & how::KEEPS_HEIGHT != 0 || o.shape_parent(m) != 0 {
        keep_to_floor(m, o, &mut going, !has_floor || manner & how::KEEPS_HEIGHT != 0);
    }
    going.way
}

/// Turns a wish as the thing itself is turned.
pub(super) fn in_level(m: &Mem, o: Object, wish: Short) -> Point {
    Turn::z_y_x(o.angles(m)).long(wish)
}

/// What the move alone says about the way.
fn wish(m: &mut Mem, o: Object, now: Move, wish: &mut Short) {
    let (what, manner) = (now.does(m), now.how(m));
    if manner & how::LED_BY_STICK != 0 {
        led::go_by_stick(m, o, now, wish);
    } else if what & does::GOES_AHEAD != 0 {
        wish.z = wish.z.wrapping_add(speed(m, now) as i16);
    }
    if what & does::GOES_UP != 0 {
        wish.y = wish.y.wrapping_sub(now.height(m));
    }
    if what & does::GOES_DOWN != 0 {
        wish.y = wish.y.wrapping_add(now.height(m));
    }
    if what & does::GOES_ABOUT != 0 {
        go_about(m, o);
    }
    if manner & how::GOES_ASIDE != 0 {
        // Here, and only here, a variable is not counted twice.
        let aside = if manner & how::SPEED_IN_VARIABLE != 0 { variable(m, now) as i16 } else { now.speed(m) };
        wish.x = wish.x.wrapping_add(aside);
    }
    if manner & how::FACES_EYE != 0 {
        let to_eye = point(m, EYE).minus(o.at(m));
        look(m, o, angle_of(to_eye.x, to_eye.z));
    }
}

/// How far the move goes in a step.
pub(super) fn speed(m: &Mem, now: Move) -> i32 {
    if now.how(m) & how::SPEED_IN_VARIABLE != 0 { 2 * variable(m, now) } else { now.speed(m) as i32 }
}

fn variable(m: &Mem, now: Move) -> i32 {
    const VARIABLES: u32 = 0x4b_2260;
    m.u8(VARIABLES.wrapping_add_signed(now.speed(m) as i32)) as i8 as i32
}

fn look(m: &mut Mem, o: Object, direction: i32) {
    let angles = o.angles(m);
    o.set_angles(m, Short { y: direction as i16, ..angles });
}

pub(super) fn turn_by(m: &mut Mem, o: Object, by: i16) {
    let angles = o.angles(m);
    o.set_angles(m, Short { y: angles.y.wrapping_add(by), ..angles });
}

/// Turns a little to one side for up to 17 seconds, then draws lots again.
fn go_about(m: &mut Mem, o: Object) {
    const LONGEST: u32 = 0x1ff;
    const TURN: i16 = 10;
    let actor = Actor(o.0);
    let left = actor.turn_time(m);
    if left != 0 {
        actor.set_turn_time(m, left.wrapping_sub(1));
        let by = if actor.turns_right(m) != 0 { TURN } else { -TURN };
        return turn_by(m, o, by);
    }
    let time = (rand(m) & LONGEST) as i16;
    actor.set_turn_time(m, time);
    let side = (rand(m) & 1) as i16;
    actor.set_turns_right(m, side);
}

/// Puts what it carries down where its hand is, or nearer if a wall lies between.
fn put_down_carried(m: &mut Mem, o: Object) {
    let carried = Object(o.carries_address(m));
    if o.grip_part(m) == 0 || carried.0 == 0 {
        return;
    }
    carried.change_state(m, mark::ON_THE_WAY | state::STANDS, mark::LET_GO);
    let (room, at, angles) = (o.room(m), o.grip(m), o.angles(m));
    carried.set_room(m, room);
    carried.set_at(m, at);
    carried.set_angles(m, angles);
    o.set_carries_address(m, 0);
    stand_alone(m, carried);
    put_down(m, o, carried);
}

/// Goes up and down like a buoy, and wanders between two heights over the ground.
fn hover(m: &mut Mem, o: Object, now: Move, g: &mut Ground) {
    const LONGEST: u32 = 0xff;
    const DRIFT: i32 = 4;
    const THREE_QUARTERS: i16 = 0xc00;
    const FULL_TURN: i16 = 0x1000;
    let actor = Actor(o.0);
    o.change_state(m, 0, state::FLOATS);
    if !o.is(m, state::JUMPS) {
        o.set_rise(m, 0);
        o.set_fall(m, THREE_QUARTERS);
        let (pace, height) = (now.pace(m), now.height(m));
        actor.set_pace(m, pace);
        actor.set_height(m, height);
        o.change_state(m, 0, state::JUMPS);
    }
    let angle = o.fall(m);
    let mut at = o.at(m);
    at.y = at.y.wrapping_add(sine(angle as i32).wrapping_mul(actor.height(m) as i32) >> 12);
    o.set_at(m, at);
    let angle = angle.wrapping_add(actor.pace(m));
    o.set_fall(m, if angle >= FULL_TURN { angle - FULL_TURN } else { angle });

    if find_floor(m, at, o.room(m)).is_none() {
        return;
    }
    let (highest, lowest) = hover_between(m, o, now, g);
    if at.y > lowest {
        actor.set_count(m, 0);
    } else if at.y < highest {
        actor.set_count(m, 1);
    }
    let left = actor.slide(m);
    if left > 0 {
        actor.set_slide(m, left - 1);
        at.y = at.y.wrapping_add(if actor.count(m) == 0 { -DRIFT } else { DRIFT });
        o.set_at(m, at);
    } else {
        let time = (rand(m) & LONGEST) as i16;
        actor.set_slide(m, time);
        let way = (rand(m) & 1) as i16;
        actor.set_count(m, way);
    }
}

/// The highest and the lowest place. One that hurts comes down to Bugs, any other stays out of his reach.
fn hover_between(m: &Mem, o: Object, now: Move, g: &mut Ground) -> (i32, i32) {
    const BETWEEN: i32 = 200;
    let mut below = o.at(m);
    g.room = o.room(m);
    ground_at(m, &mut below, g);
    let ground = below.y.wrapping_add(g.before as i32);
    let player = Object::player(m);
    let bugs = player.at(m).y;
    let lowest = if g.has(floor_mark::HOLE) {
        bugs.wrapping_sub(200)
    } else if now.does(m) & (does::HAND_HURTS | does::TOUCH_HURTS) != 0 && o.room(m) == player.room(m) {
        if bugs > ground { ground.wrapping_sub(200) } else { bugs.wrapping_sub(100) }
    } else {
        ground.wrapping_sub(400)
    };
    (lowest.wrapping_sub(BETWEEN), lowest)
}

/// A slope or no ground at all: neither tells how steep it is.
fn is_no_slope(g: &Ground) -> bool {
    g.has(floor_mark::HOLE | floor_mark::BLOCKED)
}

/// A sledge: the ground ahead makes it faster or slower, and the ground at its sides turns it downhill.
fn slide(m: &mut Mem, o: Object, now: Move, going: &mut Going) {
    const AHEAD: Short = Short::new(0, 0, 100);
    const FASTEST: i16 = 0x1000;
    const QUARTER: i16 = 0x400;
    let actor = Actor(o.0);
    let direction = short(m, o.shape_address(m) + 0x10).y;
    let towards = |angle: i16| Turn::z_y_x(Short::new(0, angle, 0)).long(AHEAD);
    let g = &mut going.ground;
    let mut slope_at = |m: &Mem, mut p: Point, stays_on_floor: bool| {
        g.room = o.room(m);
        if stays_on_floor {
            walk(m, &mut p, &mut Point::default(), g);
        } else {
            ground_at(m, &mut p, g);
        }
        (!is_no_slope(g)).then_some(g.slope as i32)
    };

    let at = o.at(m);
    if let Some(ahead) = slope_at(m, at.plus(towards(direction)), false) {
        if let Some(here) = slope_at(m, at, false) {
            let faster = angle_of(ahead.wrapping_sub(here), AHEAD.z as i32) as i16;
            let speed = actor.slide(m).wrapping_add(faster).clamp(-FASTEST, FASTEST);
            actor.set_slide(m, speed);
        }
    }
    let part = (actor.slide(m) as i32).wrapping_mul(now.speed(m) as i32) >> 12;
    going.wish.z = going.wish.z.wrapping_add(part as i16);

    let aside = towards(if going.wish.z < 0 { direction.wrapping_sub(QUARTER) } else { direction.wrapping_add(QUARTER) });
    let Some(one) = slope_at(m, at.plus(aside), true) else { return };
    let Some(other) = slope_at(m, at.plus(Point::new(-aside.x, aside.y, -aside.z)), true) else { return };
    let steep = one.wrapping_sub(other);
    if steep != 0 {
        turn_by(m, o, angle_of(steep >> 1, 200) as i16);
    }
}

/// Around what is in the way, unless its move does not care. Such a one still learns in which room it is, if it may leave its own.
fn look_for_way(m: &mut Mem, o: Object, now: Move, going: &mut Going) {
    let (what, manner) = (now.does(m), now.how(m));
    let other_rooms = what & does::OTHER_ROOMS != 0;
    let looks = what & does::WITHOUT_FLOOR == 0 && manner & how::STRAIGHT_ON == 0 && o.carried_by_address(m) == 0;
    if looks {
        let allowed = Allowed { other_rooms, holes: what & does::HOLES != 0, narrow: manner & how::NARROW != 0 };
        find_way(m, o, &mut going.way, allowed);
    } else if other_rooms {
        let g = &mut going.ground;
        g.room = o.room(m);
        ground_at(m, &mut o.at(m).plus(going.way), g);
        o.set_room(m, g.room);
    }
}

/// Cuts the way at walls and edges, and lets it fall. One that keeps its height has only its own way up or down afterwards.
fn keep_to_floor(m: &mut Mem, o: Object, going: &mut Going, keeps_height: bool) {
    /// bit of `Object::state_2`
    const SAW_A_HOLE: u32 = 0x20;
    let wanted = going.way;
    if needs_unknown_ceiling(m, o, &going.ground) {
        named_difference("an actor jumps where there is no floor and nobody has told the ceiling: it is at 0");
    }
    let (way, g) = (&mut going.way, &mut going.ground);
    moving::step(m, o, way, g);
    way.y = if keeps_height { wanted.y } else { way.y.wrapping_add(wanted.y) };
    if g.has(floor_mark::HOLE) {
        let state = o.state_2(m) | SAW_A_HOLE;
        o.set_state_2(m, state);
    }
    // Only the sum of both sides is compared.
    if wanted.x.wrapping_add(wanted.z) != way.x.wrapping_add(way.z) {
        o.change_state(m, 0, state::HIT_A_WALL);
    }
}

/// On the way up a jump asks for the ceiling. Where there is no floor nobody tells it, and the original takes the number of the question
/// before, in most cases that of another thing.
fn needs_unknown_ceiling(m: &Mem, o: Object, g: &Ground) -> bool {
    const TURNS_DOWN: i16 = 0x800;
    if g.ceiling != 0 || !o.is(m, state::JUMPS) || o.fall(m) > TURNS_DOWN {
        return false;
    }
    let at = o.at(m);
    let feet = Point { y: at.y.wrapping_add((o.rise(m) as i32).min(0)), ..at };
    find_floor(m, feet, o.room(m)).is_none()
}

/// Goes its way. What hangs on something moves on that, and its place in the level follows from it.
pub(super) fn take_way(m: &mut Mem, o: Object, now: Move, way: Point) {
    let hangs = o.shape_parent(m) != 0;
    if now.does(m) & does::STANDS != 0 && now.how(m) & how::KEEPS_HEIGHT == 0 && !hangs {
        return;
    }
    if !hangs {
        let at = o.at(m).plus(way);
        o.set_at(m, at);
        return place(m, o);
    }
    const HELD_PLACE: u32 = shape::HELD + 0x18;
    let back = Object(o.carried_by_address(m)).angles(m).y.wrapping_neg();
    let on_it = point(m, o.0 + HELD_PLACE).plus(Turn::z_y_x(Short::new(0, back, 0)).point(way));
    set_point(m, o.0 + HELD_PLACE, on_it);
    let block = Block::of(o).0;
    place_block(m, block);
    let at = place_of_part(m, block);
    o.set_at(m, at);
    // Once more for a thing that hangs on something but has kept the shape of its own.
    place_block(m, block);
}

#[cfg(test)]
mod tests {
    use super::super::super::super::script::tests::{memory, BUGS, SCRIPT, THING};
    use super::*;

    const NOW: Move = Move(SCRIPT.0 + 0x100);

    #[test]
    fn the_wish_of_a_move() {
        let mut m = memory();
        m.set_u8(0x4b_2260 + 7, -3i8 as u8);
        for (what, manner, speed, wanted) in [
            (does::GOES_AHEAD, 0, 20, (0, 0, 20)),
            (does::GOES_AHEAD, how::SPEED_IN_VARIABLE, 7, (0, 0, -6)),
            (0, how::GOES_ASIDE | how::SPEED_IN_VARIABLE, 7, (-3, 0, 0)),
            (does::GOES_UP, 0, 20, (0, -5, 0)),
            (does::GOES_DOWN | does::GOES_AHEAD, how::GOES_ASIDE, 20, (20, 5, 20)),
        ] {
            NOW.set_does(&mut m, what);
            NOW.set_how(&mut m, manner);
            NOW.set_speed(&mut m, speed);
            NOW.set_height(&mut m, 5);
            let mut wanted_now = Short::default();
            wish(&mut m, THING, NOW, &mut wanted_now);
            assert_eq!((wanted_now.x, wanted_now.y, wanted_now.z), wanted);
        }
    }

    #[test]
    fn it_turns_to_one_side_as_long_as_the_lot_says() {
        let mut m = memory();
        let actor = Actor(THING.0);
        actor.set_turn_time(&mut m, 2);
        actor.set_turns_right(&mut m, 1);
        for (angle, left) in [(10, 1), (20, 0)] {
            go_about(&mut m, THING);
            assert_eq!((THING.angles(&m).y, actor.turn_time(&m)), (angle, left));
        }
        go_about(&mut m, THING);
        assert_eq!(THING.angles(&m).y, 20);
    }

    #[test]
    fn what_rides_moves_on_its_carrier() {
        let mut m = memory();
        THING.set_carried_by_address(&mut m, BUGS.0);
        THING.set_shape_parent(&mut m, BUGS.0 + 0x7c);
        THING.set_shape_address(&mut m, THING.0 + shape::HELD);
        for o in [THING.0 + shape::HELD, BUGS.0 + shape::OWN] {
            set_point(&mut m, o, Point::new(0x1000, 0x1000, 0x1000));
        }
        BUGS.set_at(&mut m, Point::new(100, 0, 0));
        place_block(&mut m, BUGS.0 + 0x7c);
        take_way(&mut m, THING, NOW, Point::new(1, 2, 3));
        assert_eq!((point(&m, THING.0 + shape::HELD + 0x18), THING.at(&m)), (Point::new(1, 2, 3), Point::new(101, 2, 3)));
    }
}
