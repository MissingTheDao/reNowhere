//! Leads the camera: a thing nobody sees that says where the eye is or where it looks, as long as its triggers hold. "While Bugs is on the bridge
//! the eye stands here", "look at the boss", "back to following Bugs".
use super::super::camera::{approach_point, flag};
use super::super::maths::{square_root, Point, Short, Turn, ONE};
use super::super::object::{view, Object};
use super::super::World;
use super::go;
use super::trigger::{distance, thing_with, Trigger};
use crate::mem::Mem;

/// Bits of `Trigger::does`. Most have another meaning than with other kinds.
mod does {
    pub const LEAD_EYE: u32 = 0x1;
    pub const LEAD_LOOK: u32 = 0x2;
    /// it is the camera's own again
    pub const FREE_EYE: u32 = 0x4;
    pub const FREE_LOOK: u32 = 0x8;
    /// asks for the distance of a thing: at least, or at most, the argument
    pub const IF_FAR: u32 = 0x10;
    pub const IF_NEAR: u32 = 0x8000;
    pub const WITH_HEIGHT: u32 = 0x100;
    /// which thing: Bugs, the one with the second argument's number, this one
    pub const OF_PLAYER: u32 = 0x20;
    pub const OF_OTHER: u32 = 0x40;
    pub const OF_ITSELF: u32 = 0x80;
    /// the eye goes along beside the thing, on a level with Bugs
    pub const BESIDE_PLAYER: u32 = 0x2_0000;
    /// the eye does not go to its place, only near it
    pub const ONLY_NEAR: u32 = 0x4_0000;
    /// the eye stays behind Bugs, wherever he turns
    pub const BEHIND_PLAYER: u32 = 0x8_0000;
    /// everything stays as it is in this moment
    pub const AS_IT_IS: u32 = 0x10_0000;
    pub const SET_DISTANCE: u32 = 0x400;
    pub const FREE_DISTANCE: u32 = 0x800;
    /// for the last time
    pub const LAST_STEP: u32 = 0x4000;
    pub const STAY_THERE: u32 = 0x1_0000;
    pub const THING_GOES: u32 = 0x200;
    /// the triggers behind this one get their turn, too
    pub const GO_ON: u32 = 0x1000;
}

view! {
    /// Where the camera is and where it is wanted; see `camera::Camera`.
    Camera {
        eye, set_eye: Point at 0x00;
        look, set_look: Point at 0x0c;
        goal, set_goal: Point at 0x68;
        flags, set_flags: u32 at 0x80;
        calm_eye, set_calm_eye: Point at 0x94;
        calm_look, set_calm_look: Point at 0xa4;
        calm_goal, set_calm_goal: Point at 0xb4;
        script_eye, set_script_eye: Point at 0xc4;
        script_look, set_script_look: Point at 0xd4;
        script_distance, set_script_distance: i32 at 0xe4;
    }
}

const CAMERA: Camera = Camera(0x4b_38c0);

impl Camera {
    fn change_flags(self, m: &mut Mem, off: u32, on: u32) {
        let f = self.flags(m) & !off | on;
        self.set_flags(m, f);
    }
}

pub fn step(w: &mut World, o: Object) {
    // The thing the last question or deed was about. A question for a distance that names no thing is about this one, so it lasts from trigger
    // to trigger. As the first of all such a question would ask an old number in the original's work space: it was the height of this thing
    // over the eye, taken for the address of a thing. Here there is none then, and the next trigger has its turn. No level asks that way.
    let mut last: Option<Object> = None;
    let mut next = Trigger::first(w.m, o);
    while let Some(t) = next {
        next = t.next(w.m);
        if !t.holds(w, o) {
            continue;
        }
        let what = t.does(w.m);
        let has = |bit: u32| what & bit != 0;
        if has(does::LAST_STEP) {
            CAMERA.change_flags(w.m, 0, flag::LAST_STEP_OF_SCRIPT);
        }
        if has(does::IF_FAR | does::IF_NEAR) {
            if has(does::OF_PLAYER) {
                last = Some(Object::player(w.m));
            } else if has(does::OF_OTHER) {
                last = thing_with(w.m, t.argument_2(w.m));
            }
            let Some(thing) = last else { continue };
            let far = distance(o.at(w.m), thing.at(w.m), has(does::WITH_HEIGHT));
            let limit = t.argument(w.m);
            let is_there = if has(does::IF_FAR) { far >= limit } else { far <= limit };
            if !is_there {
                continue;
            }
        }
        t.run(w, o);

        let m = &mut *w.m;
        if has(does::LEAD_EYE) {
            // With both, the other thing is the one to look at.
            last = if has(does::OF_OTHER) && !has(does::LEAD_LOOK) {
                thing_with(m, t.argument_2(m))
            } else {
                has(does::OF_ITSELF).then_some(o)
            };
            lead_eye(m, t, last);
        } else if has(does::FREE_EYE) {
            CAMERA.change_flags(m, flag::EYE_BY_SCRIPT | flag::STAYS_THERE, 0);
        }
        if has(does::LEAD_LOOK) {
            if has(does::OF_OTHER) {
                last = thing_with(m, t.argument_2(m));
            }
            lead_look(m, o, t, last);
        } else if has(does::FREE_LOOK) {
            CAMERA.change_flags(m, flag::LOOK_BY_SCRIPT | flag::STAYS_THERE, 0);
        }
        if has(does::SET_DISTANCE) {
            let distance = t.argument(m) as i32;
            CAMERA.set_script_distance(m, distance);
            CAMERA.change_flags(m, 0, flag::DISTANCE_BY_SCRIPT);
        } else if has(does::FREE_DISTANCE) {
            CAMERA.change_flags(m, flag::DISTANCE_BY_SCRIPT, 0);
        }
        if has(does::STAY_THERE) {
            return stay_there(m);
        }
        if has(does::THING_GOES) {
            return go(m, o);
        }
        if !has(does::GO_ON) {
            return;
        }
    }
}

/// A place that stands in the trigger itself. There is only half a number for z, so it can not be negative.
fn named_place(m: &Mem, t: Trigger) -> Point {
    Point::new(t.argument(m) as i32, t.argument_2(m) as i32, t.leads_to(m) as i32)
}

fn lead_eye(m: &mut Mem, t: Trigger, thing: Option<Object>) {
    let what = t.does(m);
    if let Some(thing) = thing {
        let eye = if what & does::BESIDE_PLAYER != 0 { beside(m, thing) } else { thing.at(m) };
        CAMERA.set_script_eye(m, eye);
    } else if what & does::BEHIND_PLAYER != 0 {
        go_behind_player(m, t);
    } else {
        let eye = if what & does::AS_IT_IS != 0 { CAMERA.eye(m) } else { named_place(m, t) };
        CAMERA.set_script_eye(m, eye);
    }
    if what & does::ONLY_NEAR != 0 {
        stop_before(m);
    }
    CAMERA.change_flags(m, 0, flag::EYE_BY_SCRIPT);
}

/// The place on the line through the thing, from its left to its right, that is nearest to Bugs.
fn beside(m: &Mem, thing: Object) -> Point {
    let (player, at, angles) = (Object::player(m).at(m).short(), thing.at(m), thing.angles(m));
    let way = Short { y: 0, ..player.minus(at.short()) };
    let own = Turn::z_y_x(Short::new(0, ONE.wrapping_sub(angles.y), 0)).short(way);
    let along = Turn::z_y_x(angles).short(Short { z: 0, ..own });
    at.plus(along.point())
}

/// Behind Bugs at the distance of the argument and as high as the second one says, a quarter of the way in each step. The point the camera looks
/// at comes nearer to him in the same way.
fn go_behind_player(m: &mut Mem, t: Trigger) {
    const HALF_A_TURN: i32 = 0x800;
    const QUARTER: u32 = 2;
    let player = Object::player(m);
    let at = player.at(m);
    let behind = Short::new(0, (t.argument_2(m) as i16).wrapping_neg(), t.argument(m) as i16);
    let goal = Turn::NONE.then_y(player.angles(m).y as i32 + HALF_A_TURN).long(behind).plus(at);
    let eye = approach_point(CAMERA.script_eye(m), goal, QUARTER);
    CAMERA.set_script_eye(m, eye);
    let look = approach_point(CAMERA.script_look(m), at, QUARTER);
    CAMERA.set_script_look(m, look);
}

/// Moves the wished place of the eye back towards where the eye is now, 500 less than all the way. Near the place it is an eighth of the way.
fn stop_before(m: &mut Mem) {
    const DISTANCE: i32 = 500;
    let place = CAMERA.script_eye(m);
    let way = CAMERA.eye(m).minus(place);
    let s = way.squares();
    // Never 0, because it divides.
    let length = square_root(s.x.wrapping_add(s.y).wrapping_add(s.z)) | 1;
    let rest = length.wrapping_sub(DISTANCE);
    let far = if rest < DISTANCE { length >> 3 } else { rest };
    if far > 0 {
        let part = |n: i32| (n.wrapping_shl(12) / length).wrapping_mul(far) >> 12;
        CAMERA.set_script_eye(m, place.plus(Point::new(part(way.x), part(way.y), part(way.z))));
    }
}

fn lead_look(m: &mut Mem, o: Object, t: Trigger, other: Option<Object>) {
    let what = t.does(m);
    let look = if what & does::OF_OTHER != 0 {
        // If it is not there the camera looks where it was to look before.
        other.map(|other| other.at(m))
    } else if what & does::OF_ITSELF != 0 {
        Some(o.at(m))
    } else if what & does::AS_IT_IS != 0 {
        Some(CAMERA.look(m))
    } else {
        Some(named_place(m, t))
    };
    if let Some(look) = look {
        CAMERA.set_script_look(m, look);
    }
    CAMERA.change_flags(m, 0, flag::LOOK_BY_SCRIPT);
}

/// The camera is not to go back to its place behind Bugs: where it is now counts as its own place.
fn stay_there(m: &mut Mem) {
    let (eye, look) = (CAMERA.eye(m), CAMERA.look(m));
    CAMERA.set_goal(m, eye);
    CAMERA.set_calm_eye(m, eye);
    CAMERA.set_calm_goal(m, eye);
    CAMERA.set_calm_look(m, look);
    CAMERA.change_flags(m, 0, flag::STAYS_THERE);
}

#[cfg(test)]
mod tests {
    use super::super::super::script::tests::{memory, Nothing, BUGS, SCRIPT, THING};
    use super::*;
    use crate::Sim;

    const TRIGGER: Trigger = Trigger(SCRIPT.0);

    fn lead(m: &mut Mem, does: u32) {
        THING.set_triggers_address(m, TRIGGER.0);
        TRIGGER.set_does(m, does);
        step(&mut World { m, sim: &Sim {}, out: &mut Nothing::default() }, THING);
    }

    #[test]
    fn a_question_without_a_thing_is_answered_no() {
        let mut m = memory();
        for near_or_far in [does::IF_FAR, does::IF_NEAR] {
            lead(&mut m, does::LEAD_EYE | near_or_far);
            assert_eq!(CAMERA.flags(&m), 0);
        }
        lead(&mut m, does::LEAD_EYE | does::IF_NEAR | does::OF_PLAYER);
        assert_eq!(CAMERA.flags(&m), flag::EYE_BY_SCRIPT);
    }

    #[test]
    fn the_eye_stands_beside_the_thing() {
        let mut m = memory();
        THING.set_at(&mut m, Point::new(1000, 70, 1000));
        BUGS.set_at(&mut m, Point::new(1200, 0, 1600));
        lead(&mut m, does::LEAD_EYE | does::OF_ITSELF | does::BESIDE_PLAYER);
        assert_eq!(CAMERA.script_eye(&m), Point::new(1200, 70, 1000));
        THING.set_angles(&mut m, Short::new(0, 0x400, 0));
        lead(&mut m, does::LEAD_EYE | does::OF_ITSELF | does::BESIDE_PLAYER);
        assert_eq!(CAMERA.script_eye(&m), Point::new(1000, 70, 1600));
    }

    #[test]
    fn the_eye_stops_500_before_its_place() {
        let mut m = memory();
        for (eye, wanted) in [(3001, 2501), (800, 99)] {
            CAMERA.set_eye(&mut m, Point::new(eye, 0, 0));
            CAMERA.set_script_eye(&mut m, Point::default());
            stop_before(&mut m);
            assert_eq!(CAMERA.script_eye(&m).x, wanted);
        }
    }
}
