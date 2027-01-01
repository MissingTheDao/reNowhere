//! The camera: it follows Bugs, turns behind him, keeps out of walls and boxes, looks around from his place, shakes, and goes where a
//! script sends it.
use super::contact::keep_out;
use super::floor::{find_floor, ground_at, mark, walk, Found, Ground, Record};
use super::maths::{angle_of, cosine, sine, square_root, Point, Short, Turn};
use super::object::{point, set_point, state, Object};
use crate::mem::Mem;

/// Bits of `Camera::flags`.
pub(super) mod flag {
    /// the player's or a script's direction counts, the camera does not turn behind Bugs
    pub const OWN_DIRECTION: u32 = 0x2;
    /// goes to its place at once
    pub const NEW_PLACE: u32 = 0x40;
    /// turned by hand in this step
    pub const TURNED: u32 = 0x80;
    /// a scene shows the picture, and its lower bit alone: it only shows it
    pub const STANDS_STILL: u32 = 0x300;
    pub const SHOWN_BY_SCENE: u32 = 0x100;
    /// a script moves the eye / the point it looks at
    pub const EYE_BY_SCRIPT: u32 = 0x400;
    pub const LOOK_BY_SCRIPT: u32 = 0x800;
    /// a script gives the distance of the eye
    pub const DISTANCE_BY_SCRIPT: u32 = 0x1000;
    pub const NO_LOOKING_AROUND: u32 = 0x2000;
    /// the camera stays where the script has left it
    pub const STAYS_THERE: u32 = 0x4000;
    pub const NO_TURNING: u32 = 0x8000;
    pub const LAST_STEP_OF_SCRIPT: u32 = 0x8;
    pub const HELD_BY_SCRIPT: u32 = 0x10;
    /// what a script leaves behind and a step takes away
    pub const OF_SCRIPT: u32 = 0x5c18;
}

/// Things that hide what stands behind them, and those that also stop the eye while looking around.
const HIDES: u32 = 0x2_0000;
const HIDES_NEAR: u32 = 0x4000;

/// The eye keeps this far above the feet it looks for.
const ABOVE: i32 = 500;
/// Eight directions around a place, 400 far.
const AROUND: [(i32, i32); 8] = [(0, 400), (400, 400), (400, 0), (400, -400), (0, -400), (-400, -400), (-400, 0), (-400, 400)];

const GAME: u32 = 0x52fd00;
const FLOOR_OF_PLAYER: u32 = 0x4b3248;
const FLOOR_OF_CAMERA: u32 = 0x4b39c8;

/// What the two buttons turn the camera by in one step, a 4096th of a full turn each.
const BY_BUTTON: i32 = 0x26;

/// Everything the camera keeps from step to step.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Camera {
    eye: Point,
    look: Point,
    /// the place behind Bugs the eye is on the way to
    goal: Point,
    flags: u32,
    shake: Shake,
    /// a thing the camera should turn to
    watched: u32,
    /// eye, look and goal without the shaking
    calm_eye: Point,
    calm_look: Point,
    calm_goal: Point,
    script_eye: Point,
    script_look: Point,
    script_distance: i32,
    looks_around: i16,
    distance: i32,
    waits: i16,
    settling: i16,
    last_place: Point,
    turned_by: i32,
    direction: i16,
    /// up or down and aside, while looking around
    tilt: i16,
    aside: i16,
    /// steps until the camera turns behind Bugs again
    patience: i16,
    last_direction: i16,
    wanted_height: i32,
    wanted_distance: i32,
    look_height: i32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Shake {
    speed: i16,
    strength: i16,
    angle: i16,
    x: i16,
    y: i16,
}

macro_rules! kept {
    ($($field:ident $kind:ident $at:literal;)*) => {
        impl Camera {
            fn load(m: &Mem) -> Camera {
                Camera { shake: Shake::load(m), $($field: kept!(@get $kind m $at)),* }
            }
            fn store(&self, m: &mut Mem) {
                self.shake.store(m);
                $(kept!(@set $kind m $at, self.$field);)*
            }
        }
    };
    (@get point $m:ident $at:literal) => { point($m, $at) };
    (@get i32 $m:ident $at:literal) => { $m.i32($at) };
    (@get u32 $m:ident $at:literal) => { $m.u32($at) };
    (@get i16 $m:ident $at:literal) => { $m.i16($at) };
    (@set point $m:ident $at:literal, $v:expr) => { set_point($m, $at, $v) };
    (@set i32 $m:ident $at:literal, $v:expr) => { $m.set_i32($at, $v) };
    (@set u32 $m:ident $at:literal, $v:expr) => { $m.set_u32($at, $v) };
    (@set i16 $m:ident $at:literal, $v:expr) => { $m.set_i16($at, $v) };
}

kept! {
    look_height i32 0x4b215c;
    wanted_height i32 0x4b2150;
    wanted_distance i32 0x4b2154;
    eye point 0x4b38c0;
    look point 0x4b38cc;
    goal point 0x4b3928;
    flags u32 0x4b3940;
    watched u32 0x4b3950;
    calm_eye point 0x4b3954;
    calm_look point 0x4b3964;
    calm_goal point 0x4b3974;
    script_eye point 0x4b3984;
    script_look point 0x4b3994;
    script_distance i32 0x4b39a4;
    looks_around i16 0x4b3da4;
    distance i32 0x4b3da8;
    waits i16 0x4b3dac;
    settling i16 0x4b3df0;
    last_place point 0x4b3e00;
    turned_by i32 0x4b3e10;
    direction i16 0x4b3e1a;
    tilt i16 0x4b3e20;
    aside i16 0x4b3e22;
    patience i16 0x4b3e28;
    last_direction i16 0x4b3e2c;
}

impl Shake {
    const AT: u32 = 0x4b3946;

    fn load(m: &Mem) -> Shake {
        let [speed, strength, angle, x, y] = std::array::from_fn(|i| m.i16(Shake::AT + 2 * i as u32));
        Shake { speed, strength, angle, x, y }
    }

    fn store(&self, m: &mut Mem) {
        for (i, v) in [self.speed, self.strength, self.angle, self.x, self.y].into_iter().enumerate() {
            m.set_i16(Shake::AT + 2 * i as u32, v);
        }
    }
}

/// The way from `now` to `goal`, one of `2^part` parts of it.
fn approach(now: i32, goal: i32, part: u32) -> i32 {
    now.wrapping_add(goal.wrapping_sub(now) >> part)
}

pub(super) fn approach_point(now: Point, goal: Point, part: u32) -> Point {
    Point::new(approach(now.x, goal.x, part), approach(now.y, goal.y, part), approach(now.z, goal.z, part))
}

/// The shorter way around from one direction to another, from -2047 to 2048.
fn turn_between(from: i32, to: i32) -> i32 {
    let d = (to.rem_euclid(0x1000) - from.rem_euclid(0x1000)).rem_euclid(0x1000);
    if d > 0x800 { d - 0x1000 } else { d }
}

/// Length across the ground.
fn across(p: Point) -> i32 {
    square_root(p.x.wrapping_mul(p.x).wrapping_add(p.z.wrapping_mul(p.z)))
}

/// `distance` in a direction.
fn ahead(turn: &Turn, distance: i32) -> Point {
    turn.long(Short::new(0, 0, distance as i16))
}

fn floor_address(g: &Ground) -> u32 {
    match g.floor {
        Some(Found::Record(r)) => r.0,
        _ => 0,
    }
}

/// The height of a ground that nobody has found.
const FAR_BELOW: i32 = 0x1000_0000;

/// How far walls and boxes around a place push the eye away: the sum of what is left of eight ways. In the open it is nothing.
fn pushed_by_surroundings(m: &Mem, x: i32, z: i32, eye_height: i32, floor_height: i32, hides: u32, g: &mut Ground) -> (i32, i32) {
    let mut sum = (0i32, 0i32);
    for (dx, dz) in AROUND {
        let half = Point::new(dx >> 1, 0, dz >> 1);
        let from = Point::new(x, eye_height, z);
        let mut way = half;
        if keep_out(m, from, &mut way, hides).is_none() {
            way = Point::new(dx, 0, dz);
            keep_out(m, from, &mut way, hides);
        }
        let mut at = Point::new(x, floor_height, z);
        g.room = -1;
        walk(m, &mut at, &mut way, g);
        sum = (sum.0.wrapping_add(way.x), sum.1.wrapping_add(way.z));
    }
    sum
}

/// Looks for the direction nearest to `direction` in which the eye can go back the whole distance, and gives the turn to it.
fn free_direction(m: &mut Mem, from: Point, distance: i32, direction: i16) -> (i16, Option<i16>) {
    // Alternately to both sides, a twelfth of a turn further each time.
    const TURNS: [i16; 25] = [
        0, 341, -341, 682, -682, 1023, -1023, 1364, -1364, 1705, -1705, 2046, -2046, 2387, -2387, 2728, -2728, 3069, -3069, 3410, -3410,
        3751, -3751, 4092, 0,
    ];
    /// the original keeps the lengths; nobody else reads them
    const LENGTHS: u32 = 0x4b3dc0;
    let mut one_too_many = None;
    for (i, turn) in TURNS.into_iter().enumerate() {
        let wish = ahead(&Turn::z_y_x(Short::new(0, direction.wrapping_add(turn), 0)), distance);
        let (mut at, mut way, mut g) = (from, wish, Ground::in_room(-1));
        walk(m, &mut at, &mut way, &mut g);
        let length = across(way) as i16;
        if i < 24 {
            m.set_i16(LENGTHS + 2 * i as u32, length);
        } else {
            one_too_many = Some(length);
        }
        if !g.has(mark::BLOCKED) && wish.x.wrapping_add(wish.z) == way.x.wrapping_add(way.z) && i < 24 {
            return (turn, None);
        }
    }
    // The longest way was meant here. But the original forgets the best one with every direction it looks at, so only the last can win;
    // else the direction stays.
    let lengths: [i16; 24] = std::array::from_fn(|i| m.i16(LENGTHS + 2 * i as u32));
    let last_is_longest = lengths[..23].iter().all(|n| *n < lengths[23]) && lengths[23] > 0;
    (TURNS[if last_is_longest { 23 } else { 0 }], one_too_many)
}

impl Camera {
    fn has(&self, flags: u32) -> bool {
        self.flags & flags != 0
    }

    /// Lets the point the camera looks at swing; the swing gets weaker over its second half.
    fn shake(&mut self) {
        let s = &mut self.shake;
        if s.strength == 0 {
            (s.x, s.y) = (0, 0);
            return;
        }
        s.x = (sine(s.angle as i32) * s.strength as i32 >> 11) as i16;
        s.y = (cosine(s.angle as i32) * s.strength as i32 >> 12) as i16;
        self.look.x = self.look.x.wrapping_add(s.x as i32);
        self.look.y = self.look.y.wrapping_add(s.y as i32);
        s.angle = s.angle.wrapping_add(s.speed);
        if s.angle >= 0x800 {
            s.strength = if s.strength < 4 { 0 } else { s.strength - 3 };
        }
    }

    /// Straight behind Bugs, without a way there.
    fn jump_to(&mut self, m: &Mem, place: Point) {
        let angles = Object::player(m).angles(m);
        let behind = Turn::z_y_x(angles).long(Short::new(0, 0, -100));
        let height = place.y.wrapping_sub(400);
        self.look = Point::new(place.x, height, place.z);
        self.calm_look = self.look;
        self.eye = Point::new(place.x.wrapping_add(behind.x), height, place.z.wrapping_add(behind.z));
        (self.goal, self.calm_eye, self.calm_goal) = (self.eye, self.eye, self.eye);
        self.settling = 0;
        self.last_direction = angles.y.wrapping_add(0x800);
        self.direction = self.last_direction;
        self.flags |= flag::NEW_PLACE;
    }

    /// The player looks around from Bugs' place.
    fn look_around(&mut self, m: &Mem, o: Object, moved: bool) {
        let at = o.at(m);
        let height = self.look_height.wrapping_add(at.y);
        let mut g = Ground::in_room(-1);
        let push = pushed_by_surroundings(m, at.x, at.z, height, height, HIDES | HIDES_NEAR, &mut g);
        let push = (push.0.wrapping_mul(3000) >> 12, push.1.wrapping_mul(3000) >> 12);
        let place = Point::new(push.0.wrapping_add(at.x), at.y.wrapping_sub(400), push.1.wrapping_add(at.z));
        if moved || self.looks_around == 0 {
            if moved || push == (0, 0) {
                self.look = approach_point(self.look, place, 2);
            } else {
                self.look = place;
                self.looks_around = 1;
            }
        }
        const FURTHEST: i16 = 0x14a;
        let game = m.u32(GAME);
        let by_stick = |a: u32| (m.i16(game + a) as i32 * 0x28 >> 7) as i16;
        self.tilt = self.tilt.wrapping_add(by_stick(0x10014)).clamp(-FURTHEST, FURTHEST);
        self.aside = self.aside.wrapping_add(by_stick(0x10012)).clamp(-FURTHEST, FURTHEST);
        let turn = Turn::NONE.then_x(self.tilt as i32).then_y(o.angles(m).y as i32 + self.aside as i32);
        let back = ahead(&turn, -150);
        self.eye = approach_point(self.eye, Point::new(self.look.x.wrapping_add(back.x), self.look.y.wrapping_sub(back.y), self.look.z.wrapping_add(back.z)), 1);
    }

    /// A script says where the eye is or where it looks.
    fn follow_script(&mut self, m: &Mem, o: Object) {
        let at = o.at(m);
        let look = if self.has(flag::LOOK_BY_SCRIPT) { self.script_look } else { Point::new(at.x, at.y.wrapping_sub(400), at.z) };
        self.look = self.back_off(self.look, look);
        if self.has(flag::DISTANCE_BY_SCRIPT) {
            let v = self.script_eye.short().minus(self.look.short());
            let squares = v.point().squares();
            let length = square_root(squares.y.wrapping_add(squares.z).wrapping_add(squares.x));
            // below 0 when the squares do not fit in the number: it goes on with that
            let length = if length == 0 { 1 } else { length };
            let far = |n: i16| (((n as i32) << 12) / length).wrapping_mul(self.script_distance) >> 12;
            self.script_eye = Point::new(far(v.x), far(v.y), far(v.z)).plus(self.look);
        }
        if self.has(flag::EYE_BY_SCRIPT) {
            self.eye = self.back_off(self.eye, self.script_eye);
        }
        if self.has(flag::STAYS_THERE) {
            self.calm_look = self.look;
            (self.goal, self.calm_eye, self.calm_goal) = (self.eye, self.eye, self.eye);
        }
        self.flags &= !flag::HELD_BY_SCRIPT;
        if self.has(flag::LAST_STEP_OF_SCRIPT) {
            self.flags &= !flag::OF_SCRIPT;
        }
        let v = self.eye.short().minus(self.look.short());
        self.direction = angle_of(v.x as i32, v.z as i32) as i16;
        self.last_direction = self.direction;
        self.distance = square_root(v.ground_square()).wrapping_add(1);
        self.flags |= flag::NEW_PLACE;
        self.patience = 60;
        self.settling = 0;
    }

    /// A quarter of the way, counted from the goal: on the way down it is cut the other way than in `approach`.
    fn back_off(&self, now: Point, goal: Point) -> Point {
        let part = |a: i32, b: i32| a.wrapping_sub(a.wrapping_sub(b) >> 2);
        Point::new(part(now.x, goal.x), part(now.y, goal.y), part(now.z, goal.z))
    }

    /// Turning by hand or towards a thing. Tells whether the stick was used, and how far away the eye should be.
    fn turn(&mut self, m: &Mem, o: Object, moved: bool, by_hand: i32, wanted_distance: &mut i32) -> bool {
        let before = self.flags;
        self.flags &= !flag::OF_SCRIPT;
        self.turned_by = 0;
        let buttons = m.u16(m.u32(GAME) + 0x1000a);
        if buttons & 4 != 0 || o.is(m, 0x100_0000) || m.i32(0x4b226c) & 0xff != 0 {
            return false;
        }
        if self.watched != 0 {
            let way = o.at(m).minus(Object(self.watched).at(m));
            let turn = turn_between(self.direction as i32, angle_of(way.x, way.z));
            self.direction = self.direction.wrapping_add((turn >> 4) as i16);
            self.flags |= flag::OWN_DIRECTION;
            *wanted_distance = self.wanted_distance.max(1500);
            self.watched = 0;
            return false;
        }
        let may_turn = before & flag::NO_TURNING == 0;
        let stick = by_hand != 0 && may_turn;
        let step = match buttons & 3 {
            _ if stick => by_hand,
            1 if may_turn => BY_BUTTON,
            2 if may_turn => -BY_BUTTON,
            _ => {
                if moved {
                    self.flags &= !flag::OWN_DIRECTION;
                }
                return false;
            }
        };
        self.flags |= flag::TURNED | flag::OWN_DIRECTION;
        self.direction = self.direction.wrapping_add(step as i16);
        self.turned_by = step;
        stick
    }

    /// The usual case: behind Bugs, with a free view of him.
    fn follow(&mut self, m: &mut Mem, o: Object, moved: bool, wanted_distance: i32) {
        self.direction %= 0x1000;
        (self.goal, self.look, self.eye) = (self.calm_goal, self.calm_look, self.calm_eye);
        let place = o.at(m);
        let facing = o.angles(m).y;

        let v = self.goal.short().minus(place.short());
        let (mut distance, mut direction) = match v.ground_square() {
            0 => (100, facing.wrapping_sub(0x800)),
            n => (square_root(n).wrapping_add(1), angle_of(v.x as i32, v.z as i32) as i16),
        };
        if moved {
            self.patience = 60;
        }
        if self.patience > 0 {
            self.patience -= 1;
        }
        if !self.has(flag::OWN_DIRECTION) && (self.patience == 0 || moved) {
            let step = turn_between(direction as i32, facing as i32 + 0x800) * 30 >> 11;
            if step == 0 {
                self.flags |= flag::OWN_DIRECTION;
            } else {
                direction = direction.wrapping_add(step as i16);
            }
        }
        if self.has(flag::OWN_DIRECTION) {
            direction = self.direction;
        } else {
            self.direction = direction;
        }

        // How far can the eye go back over the floor?
        // Stays if there is no floor anywhere under the way, see `rise_or_sink`.
        let mut g = Ground { height: FAR_BELOW, ..Ground::in_room(-1) };
        let height = self.height_to_walk_at(m, o, place, &mut g);
        let mut at = Point::new(place.x, height, place.z);
        let mut way = ahead(&Turn::z_y_x(Short::new(0, direction, 0)), distance);
        g.room = -1;
        walk(m, &mut at, &mut way, &mut g);
        distance = across(way) | 1;
        direction = angle_of(way.x, way.z) as i16;
        if !self.has(flag::OWN_DIRECTION) {
            let (turn, one_too_many) = free_direction(m, Point::new(place.x, self.eye.y, place.z), distance, direction);
            // The original tries one direction more than it has room for and writes its length over the next number.
            if let Some(length) = one_too_many {
                self.settling = length;
            }
            direction = direction.wrapping_add(turn >> 2);
        }
        if distance < wanted_distance - 100 {
            distance = approach(distance, wanted_distance - 100, 3);
        }
        if wanted_distance + 100 < distance {
            distance = approach(distance, wanted_distance + 100, 1);
        }

        // Once more with the better direction, this time also around boxes, in pieces of 200.
        let turn = Turn::x_y_z(Short::new(0, direction, 0));
        let mut way = ahead(&turn, distance);
        let mut at = Point::new(place.x, height, place.z);
        g.room = -1;
        walk(m, &mut at, &mut way, &mut g);
        let gone = self.way_around_boxes(m, place, &turn, across(way));
        (self.goal.x, self.goal.z) = (gone.x.wrapping_add(place.x), gone.z.wrapping_add(place.z));

        let push = pushed_by_surroundings(m, self.goal.x, self.goal.z, place.y.wrapping_sub(200), height, HIDES, &mut g);
        if !moved && push != (0, 0) {
            self.flags |= flag::OWN_DIRECTION;
            if across(Point::new(push.0, 0, push.1)) > 500 {
                self.direction = (self.direction as i32).wrapping_sub(self.turned_by) as i16;
            }
        }
        self.goal.x = self.goal.x.wrapping_add(push.0 >> 2);
        self.goal.z = self.goal.z.wrapping_add(push.1 >> 2);

        let v = self.goal.short().minus(place.short());
        if moved || self.has(flag::NEW_PLACE | flag::TURNED) {
            self.distance = square_root(v.ground_square()).wrapping_add(1);
            self.last_direction = angle_of(v.x as i32, v.z as i32) as i16;
        }
        let turn = Turn::z_y_x(Short::new(0, self.last_direction, 0));
        let way = ahead(&turn, self.distance);
        (self.goal.x, self.goal.z) = (way.x.wrapping_add(place.x), way.z.wrapping_add(place.z));
        let behind = ahead(&turn, self.distance.wrapping_add(400));

        self.look = approach_point(self.look, Point::new(place.x, self.look_height.wrapping_add(place.y), place.z), 2);
        self.eye.x = approach(self.eye.x, behind.x.wrapping_add(place.x), 2);
        self.eye.z = approach(self.eye.z, behind.z.wrapping_add(place.z), 2);
        self.rise_or_sink(m, place, height, &mut g);
    }

    /// The height at which the way back is looked for: high above Bugs' feet, but not on another floor above him.
    fn height_to_walk_at(&self, m: &Mem, o: Object, place: Point, g: &mut Ground) -> i32 {
        let high = place.y.wrapping_sub(ABOVE);
        if o.is(m, state::STANDS | state::FLOATS | 0x10) {
            return high;
        }
        let mut at = place;
        ground_at(m, &mut at, g);
        let below = floor_address(g);
        at.y = high;
        ground_at(m, &mut at, g);
        if below == floor_address(g) || !g.has(mark::FLOOR | mark::BLOCKED) || g.room == -1 {
            return high;
        }
        m.i32(Record(floor_address(g)).0 + 0x14).wrapping_add(ABOVE).min(place.y)
    }

    /// Goes `distance` back from `place`; the first box in the way ends it.
    fn way_around_boxes(&self, m: &Mem, place: Point, turn: &Turn, distance: i32) -> Point {
        const PIECE: i32 = 200;
        let mut gone = Point::default();
        for left in (0..=distance / PIECE).rev() {
            let mut way = ahead(turn, if left == 0 { distance % PIECE } else { PIECE });
            let from = Point::new(place.x.wrapping_add(gone.x), place.y.wrapping_sub(ABOVE), place.z.wrapping_add(gone.z));
            let hit = keep_out(m, from, &mut way, HIDES);
            gone = gone.plus(Point::new(way.x, 0, way.z));
            if hit.is_some() {
                break;
            }
        }
        gone
    }

    /// Brings the eye to its height over the ground, an eighth of the way in a step, and below a floor above it.
    fn rise_or_sink(&mut self, m: &Mem, place: Point, height: i32, g: &mut Ground) {
        let mut at = Point::new(self.goal.x, height, self.goal.z);
        g.room = -1;
        ground_at(m, &mut at, g);
        if g.has(mark::HOLE) && g.height < place.y {
            g.room = -1;
            at.y = at.y.wrapping_add(1);
            ground_at(m, &mut at, g);
        }
        let ground = if !g.has(mark::BLOCKED) && g.room != -1 { g.height.min(place.y) } else { place.y };
        let wanted = ground.wrapping_sub(self.wanted_height);
        if wanted + 100 < self.eye.y {
            self.eye.y = approach(self.eye.y, wanted + 100, 3);
        } else if self.eye.y < wanted - 100 {
            self.eye.y = approach(self.eye.y, wanted - 100, 3);
        }

        self.calm_look = self.look;
        self.calm_eye = self.eye;
        self.goal.y = self.eye.y;
        let mut at = self.eye;
        g.room = -1;
        ground_at(m, &mut at, g);
        let (mut ground, below) = (g.height, floor_address(g));
        at.y = self.eye.y.wrapping_sub(600);
        g.room = -1;
        ground_at(m, &mut at, g);
        if below != floor_address(g) && g.has(mark::FLOOR | mark::BLOCKED) && g.room != -1 {
            if ground == FAR_BELOW {
                // The camera is under a floor and has none below it, as when Bugs falls out of the level. The original asks for the height of
                // the ground all the same and gets what the last function left in its work space: an address, or a 0 of a turn. So its camera
                // goes to one of two heights by chance. Here the ground is far below, and the camera stays under the floor above it.
                match super::leftover("camera without ground") {
                    Some(height) => ground = height,
                    None => super::named_difference("camera without ground"),
                }
            }
            let floor_above = m.i32(floor_address(g) + 0x14);
            let wanted = if floor_above < ground.wrapping_sub(610) { floor_above.wrapping_add(600) } else { ground.wrapping_sub(10) };
            self.eye.y = approach(self.eye.y, wanted, 3);
            self.calm_eye.y = self.eye.y;
            self.goal.y = self.eye.y;
        }
        self.calm_goal = self.goal;
    }
}

/// Notes in which room Bugs and the camera are.
fn find_rooms(m: &mut Mem, o: Object) {
    let floor = find_floor(m, o.at(m), o.room(m));
    if let Some(f) = floor {
        Object::player(m).set_room(m, f.room as i16);
    }
    m.set_u32(FLOOR_OF_PLAYER, floor.map_or(0, |f| f.record.0));
    let floor = find_floor(m, point(m, 0x4b38c0), -1).or(floor);
    m.set_u32(FLOOR_OF_CAMERA, floor.map_or(0, |f| f.record.0));
    if let Some(f) = floor {
        let camera = Object(m.u32(0x4b39b4));
        let room = m.u32(0x4b37a0 + 4 * f.room as u32);
        camera.set_parts_address(m, room);
        let v = m.u16(room.wrapping_add(0xb6));
        m.set_u16(camera.0 + 0x28, v);
        camera.set_room(m, f.room as i16);
    }
}

/// May the player look around from where Bugs is?
fn may_look_around(m: &Mem, o: Object, flags: u32, moved: bool) -> bool {
    const BUSY: u32 = 0x101_5609;
    const ONLY_AT_REST: u32 = 0x1000_0000;
    /// the bars above and below the picture: a scene plays
    const FILM_BARS: u32 = 0x10076;
    let game = m.u32(GAME);
    m.u8(game + 0x1000a) & 0x10 != 0
        && m.i32(0x4b3160) == 0
        && !o.is(m, BUSY)
        && o.state_2(m) & 4 == 0
        && flags & (flag::NO_LOOKING_AROUND | flag::HELD_BY_SCRIPT) == 0
        && m.i32(0x4b226c) as i8 == 0
        && (!o.is(m, ONLY_AT_REST) || !moved)
        && m.u8(game + FILM_BARS) == 0
}

/// Whether Bugs looks out of his own eyes: one bit of the drawing's flags.
fn show_from_inside(m: &mut Mem, on: bool) {
    let f = m.i32(0x4b3748) & !2;
    m.set_i32(0x4b3748, if on { f | 2 } else { f });
}

/// One step of the camera, `o` is the thing it follows. `moved`: count it as moved in any case.
/// `by_hand`: what a stick or the mouse turns it by, before the buttons; 0 without. Tells whether that was used up.
pub fn step(m: &mut Mem, o: Object, moved: bool, by_hand: i32) -> bool {
    if o.0 == 0 {
        return false;
    }
    find_rooms(m, o);
    show_from_inside(m, false);
    if o.parts_address(m) == 0 {
        return false;
    }
    let mut c = Camera::load(m);
    let used = c.step(m, o, moved, by_hand);
    c.store(m);
    used
}

impl Camera {
    fn step(&mut self, m: &mut Mem, mut o: Object, mut moved: bool, by_hand: i32) -> bool {
        // An actor of a scene counts as moving even when it stands.
        const ACTOR: i16 = 0xe;
        moved |= self.last_place != o.at(m) || o.kind(m) == ACTOR;
        self.last_place = o.at(m);
        if self.has(flag::NEW_PLACE) && !self.has(flag::STANDS_STILL) {
            if self.settling < 10 {
                self.settling += 1;
                moved = true;
            } else {
                self.flags &= !flag::NEW_PLACE;
            }
        }

        if self.waits != 0 {
            self.waits -= 1;
            o.change_state(m, 0, state::WATCHED);
            self.watched = 0;
            self.shake();
            return false;
        }
        if self.watched != 0 {
            let w = Object(self.watched);
            let sequence = w.sequence_address(m);
            if sequence != 0 && m.u32(sequence + 0x10) & 0x200 != 0 {
                w.change_state(m, 0, state::WATCHED);
                o = w;
            }
        }
        if self.has(flag::STANDS_STILL) {
            o.change_state(m, 0, state::WATCHED);
            self.flags |= flag::NEW_PLACE;
            self.watched = 0;
            self.settling = 0;
            self.shake();
            return false;
        }

        let mut wanted_distance = if o.is(m, 0x100_0000) { 500 } else { self.wanted_distance };
        if may_look_around(m, o, self.flags, moved) {
            o.change_state(m, 0, state::WATCHED);
            self.look_around(m, o, moved);
            self.shake();
            show_from_inside(m, true);
            return false;
        }
        (self.tilt, self.aside, self.looks_around) = (0, 0, 0);
        if self.has(flag::EYE_BY_SCRIPT | flag::LOOK_BY_SCRIPT) {
            self.follow_script(m, o);
            self.shake();
            return false;
        }
        let used = self.turn(m, o, moved, by_hand, &mut wanted_distance);
        self.follow(m, o, moved, wanted_distance);
        self.shake();
        self.flags &= !flag::TURNED;
        used
    }
}

/// Lets the camera of a scene go; whoever holds it has to say so in every picture.
pub fn release(m: &mut Mem) {
    let flags = m.u32(0x4b3940) & !flag::STANDS_STILL;
    m.set_u32(0x4b3940, flags);
}

/// The camera is where a part of a thing is and looks the way it points. `holds`: nothing else moves it in this picture;
/// `stays`: it goes on from here afterwards.
pub fn look_through(m: &mut Mem, place: &super::maths::Placement, holds: bool, stays: bool) {
    let mut c = Camera::load(m);
    c.flags |= if holds { flag::STANDS_STILL } else { flag::SHOWN_BY_SCENE };
    let ahead = place.turn.point(Point::new(0, 0, 1000));
    c.eye = place.at;
    c.look = ahead.plus(place.at);
    let back = c.eye.minus(c.look);
    c.direction = angle_of(back.x, back.z) as i16;
    c.last_direction = c.direction;
    c.distance = across(back).wrapping_add(1);
    if stays {
        (c.goal, c.calm_eye, c.calm_goal, c.calm_look) = (c.eye, c.eye, c.eye, c.look);
    }
    c.store(m);
}

/// Puts the camera behind Bugs without a way there.
pub fn jump_to(m: &mut Mem, place: Point) {
    let mut c = Camera::load(m);
    c.jump_to(m, place);
    c.store(m);
}

/// The camera at the start of a level. An eye or a look the level itself has set stays.
pub fn start(m: &mut Mem) {
    let mut c = Camera::load(m);
    let (eye, look) = (c.eye, c.look);
    let player = Object::player(m);
    c.jump_to(m, player.at(m));
    if look.x != 0 {
        (c.look, c.calm_look) = (look, look);
    }
    if eye.x != 0 {
        (c.eye, c.goal, c.calm_eye, c.calm_goal) = (eye, eye, eye, eye);
    }
    if player.0 != 0 {
        c.last_place = player.at(m);
    }
    (c.watched, c.waits, c.settling, c.patience, c.last_direction, c.looks_around) = (0, 0, 0, 0, 0, 0);
    c.flags = c.flags & 0xffff_0000 | flag::NEW_PLACE;
    (c.look_height, c.wanted_height, c.wanted_distance, c.distance) = (-200, 600, 1100, 1100);
    c.store(m);
    m.set_u16(0x4b3e2a, 0);
    let game = m.u32(GAME);
    m.set_u8(game + 0x10076, 0);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at_rest() -> Camera {
        let mut m = Mem::default();
        m.add(0x4b2000, vec![0; 0x2000]);
        Camera::load(&m)
    }

    #[test]
    fn nobody_looks_around_in_a_scene() {
        const THING: u32 = 0x4b2100;
        let mut m = Mem::default();
        m.add(0x4b0000, vec![0; 0x5000]);
        m.add(0x52fd00, vec![0; 4]);
        m.add(0x5e90000, vec![0; 0x1_0100]);
        m.set_u32(GAME, 0x5e90000);
        m.set_u8(0x5e90000 + 0x1000a, 0x10);
        let mut may = |only_at_rest: bool, moved: bool, bars: u8| {
            m.set_u8(0x5e90000 + 0x10076, bars);
            m.set_u32(THING + 0x14, (only_at_rest as u32) << 28);
            may_look_around(&m, Object(THING), 0, moved)
        };
        assert_eq!([may(false, false, 0), may(false, true, 0), may(true, false, 0), may(true, true, 0)], [true, true, true, false]);
        assert_eq!([may(false, false, 6), may(false, true, 6), may(true, false, 6), may(true, true, 6)], [false; 4]);
    }

    #[test]
    fn the_shorter_way_around() {
        assert_eq!([turn_between(0, 100), turn_between(100, 0), turn_between(4000, 100), turn_between(-10, 10), turn_between(0, 2048)], [100, -100, 196, 20, 2048]);
    }

    #[test]
    fn the_shaking_dies_down() {
        let mut c = at_rest();
        c.shake = Shake { speed: 0x400, strength: 8, angle: 0x400, x: 0, y: 0 };
        c.shake();
        assert_eq!((c.look.x, c.shake.angle, c.shake.strength), (16, 0x800, 5));
        c.shake();
        c.shake();
        assert_eq!(c.shake.strength, 0);
    }

    #[test]
    fn loading_and_storing_changes_nothing() {
        let mut m = Mem::default();
        m.add(0x4b2000, (0..0x2000u32).map(|i| (i * 7) as u8).collect());
        let before: Vec<u8> = (0x4b2000..0x4b4000).map(|a| m.u8(a)).collect();
        Camera::load(&m).store(&mut m);
        assert_eq!(before, (0x4b2000..0x4b4000).map(|a| m.u8(a)).collect::<Vec<u8>>());
    }

    #[test]
    fn a_way_of_quarters() {
        let c = at_rest();
        assert_eq!(c.back_off(Point::new(0, 10, 0), Point::new(3, 0, 0)), Point::new(1, 8, 0));
        assert_eq!(approach(0, 3, 2), 0);
    }
}
