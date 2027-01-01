//! What scripts do with the camera, and with the pad's motors, which mostly go with its shaking.
use super::super::maths::Point;
use super::super::object::{point, Object};
use super::fields::fixed;
use super::Script;
use crate::mem::Mem;

/// Bits of the camera's flags; the camera itself knows more of them.
mod flag {
    /// the game can be paused although the camera stands still
    pub const PAUSE_ALLOWED: u32 = 0x1;
    /// stays where it is when Bugs is put somewhere else
    pub const DOES_NOT_JUMP: u32 = 0x4;
    pub const HELD_BY_SCRIPT: u16 = 0x10;
    pub const WITHOUT_PLAYER: u32 = 0x20;
    pub const STANDS_STILL: u32 = 0x300;
    pub const NO_LOOKING_AROUND: u32 = 0x2000;
    pub const NO_TURNING: u32 = 0x8000;
}

/// How many steps the camera still waits.
const WAITS: u32 = 0x4b3dac;
const FOLLOWED: u32 = 0x4b39b8;
const LOOKS_AT: u32 = 0x4b38cc;
/// Its usual place, seen from Bugs.
const AIM: u32 = 0x4b215c;
const HEIGHT: u32 = 0x4b2150;
const DISTANCE: u32 = 0x4b2154;
const SHAKE_SPEED: u32 = 0x4b3946;
const SHAKE_SIZE: u32 = 0x4b3948;
const SHAKE_ANGLE: u32 = 0x4b394a;
const SMALL_MOTOR_TIME: u32 = 0x4b3241;
const RUMBLE_TIME: u32 = 0x4b3242;
const RUMBLE_STRENGTH: u32 = 0x4b3243;
const RUMBLE_MODE: u32 = 0x4b3246;

/// From here on nothing is felt of a shock.
const FELT_WITHIN: i32 = 0x800;

fn set_flag(m: &mut Mem, bits: u32, on: bool) {
    let flags = m.u32(fixed::CAMERA_FLAGS) & !bits;
    m.set_u32(fixed::CAMERA_FLAGS, if on { flags | bits } else { flags });
}

/// Condition 45
pub fn waits(m: &Mem) -> bool {
    m.i16(WAITS) != 0
}

/// 41
pub fn wait(m: &mut Mem, s: Script) {
    let steps = s.argument(m);
    m.set_u16(WAITS, steps);
}

/// 73 yes, 74 no.
pub fn allow_looking_around(m: &mut Mem, yes: bool) {
    set_flag(m, flag::NO_LOOKING_AROUND, !yes);
}

/// 84 yes, 83 no.
pub fn allow_turning(m: &mut Mem, yes: bool) {
    set_flag(m, flag::NO_TURNING, !yes);
}

/// 85
pub fn follow(m: &mut Mem, o: Object) {
    m.set_u32(FOLLOWED, o.0);
}

/// 90
pub fn end_standstill(m: &mut Mem) {
    set_flag(m, flag::STANDS_STILL, false);
}

/// 94 yes, 95 no: whether the game can be paused while the camera stands still.
pub fn allow_pause(m: &mut Mem, yes: bool) {
    set_flag(m, flag::PAUSE_ALLOWED, yes);
}

/// 96: a script holds the camera. All other flags of the lower half go.
pub fn hold(m: &mut Mem) {
    m.set_u16(fixed::CAMERA_FLAGS, flag::HELD_BY_SCRIPT);
}

/// 98 yes, 99 no: Bugs is left out of the list of things that get a shadow.
pub fn leave_out_player(m: &mut Mem, yes: bool) {
    set_flag(m, flag::WITHOUT_PLAYER, yes);
}

/// 101
pub fn do_not_jump(m: &mut Mem) {
    set_flag(m, flag::DOES_NOT_JUMP, true);
}

/// 77
pub fn usual_view(m: &mut Mem) {
    m.set_i32(AIM, -200);
    m.set_i32(HEIGHT, 600);
    m.set_i32(DISTANCE, 1100);
}

/// The script's argument in hundreds and its target.
fn hundreds(m: &Mem, s: Script) -> i32 {
    s.argument(m) as i32 * 100 + s.target(m) as i32
}

/// 78: the height of the place it looks at.
pub fn set_aim(m: &mut Mem, s: Script) {
    let v = hundreds(m, s);
    m.set_i32(AIM, v);
}

/// 79
pub fn set_height(m: &mut Mem, s: Script) {
    let v = hundreds(m, s);
    m.set_i32(HEIGHT, v);
}

/// 80
pub fn set_distance(m: &mut Mem, s: Script) {
    let v = hundreds(m, s);
    m.set_i32(DISTANCE, v);
}

/// What is left of a shock by `o` at the place the camera looks at; none if it is too far away.
fn left_of(m: &Mem, o: Object, strength: u16) -> Option<i32> {
    let way: Point = o.at(m).minus(point(m, LOOKS_AT));
    let distance = way.rough_length();
    (distance < FELT_WITHIN).then(|| strength as i32 - distance.wrapping_mul(strength as i32) / FELT_WITHIN)
}

fn start_shaking(m: &mut Mem, s: Script, size: u16) {
    let speed = s.argument(m).wrapping_mul(11);
    m.set_u16(SHAKE_SPEED, speed);
    m.set_u16(SHAKE_SIZE, size);
}

/// 59: shakes the camera; the argument is the speed, the target the size. A shaking that runs goes on from where it is.
pub fn shake(m: &mut Mem, s: Script) {
    if m.u16(SHAKE_SIZE) == 0 {
        m.set_u16(SHAKE_ANGLE, 0);
    }
    let size = s.target(m);
    start_shaking(m, s, size);
}

/// 68: the same, but weaker with the distance to the thing, and not while the camera shakes already.
pub fn shake_from(m: &mut Mem, o: Object, s: Script) {
    if m.u16(SHAKE_SIZE) != 0 {
        return;
    }
    if let Some(size) = left_of(m, o, s.target(m)) {
        m.set_u16(SHAKE_ANGLE, 0);
        start_shaking(m, s, size as u16);
    }
}

/// 57: runs the small motor for this many steps.
pub fn rumble(m: &mut Mem, s: Script) {
    let v = s.argument_byte(m);
    m.set_u8(SMALL_MOTOR_TIME, v);
}

fn set_rumble(m: &mut Mem, time: u8, strength: u8) {
    m.set_u8(RUMBLE_TIME, time);
    m.set_u8(RUMBLE_STRENGTH, strength);
}

/// 58: the argument is the time, the target the strength. While Bugs pushes something it is felt only if there is a sound of it.
pub fn rumble_strongly(m: &mut Mem, o: Object, s: Script) {
    const PUSHES: i32 = 0x25;
    const RUNNING_SOUNDS: u32 = 0x4b39d0;
    const OF_PUSHING: u8 = 1;
    if o == Object::player(m) && o.animation(m) == PUSHES && m.u8(RUNNING_SOUNDS) & OF_PUSHING == 0 {
        return;
    }
    let (time, strength) = (s.argument_byte(m), s.target_byte(m));
    set_rumble(m, time, strength);
    m.set_u8(RUMBLE_MODE, 0);
}

/// 66: the target is a pattern instead of a strength.
pub fn rumble_in_mode(m: &mut Mem, s: Script) {
    let (time, mode) = (s.argument_byte(m), s.target_byte(m));
    set_rumble(m, time, 0);
    m.set_u8(RUMBLE_MODE, mode);
}

/// 67: weaker with the distance to the thing. A pattern that was set before stays.
pub fn rumble_from(m: &mut Mem, o: Object, s: Script) {
    if let Some(strength) = left_of(m, o, s.target(m)) {
        let time = s.argument_byte(m);
        set_rumble(m, time, strength as u8);
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{act, ask, memory, BUGS, THING};
    use super::*;

    #[test]
    fn flags_and_their_opposites() {
        for (on, off, bits) in [(74, 73, 0x2000), (83, 84, 0x8000), (94, 95, 1), (98, 99, 0x20)] {
            let mut m = memory();
            m.set_u32(fixed::CAMERA_FLAGS, 0x1_0040);
            act(&mut m, on, 0, 0);
            assert_eq!(m.u32(fixed::CAMERA_FLAGS), 0x1_0040 | bits, "action {on}");
            act(&mut m, off, 0, 0);
            assert_eq!(m.u32(fixed::CAMERA_FLAGS), 0x1_0040, "action {off}");
        }
        let mut m = memory();
        m.set_u32(fixed::CAMERA_FLAGS, 0x1_a3ff);
        act(&mut m, 90, 0, 0);
        assert_eq!(m.u32(fixed::CAMERA_FLAGS), 0x1_a0ff);
        act(&mut m, 96, 0, 0);
        assert_eq!(m.u32(fixed::CAMERA_FLAGS), 0x1_0010);
        act(&mut m, 101, 0, 0);
        assert_eq!(m.u32(fixed::CAMERA_FLAGS), 0x1_0014);
    }

    #[test]
    fn a_shock_gets_weaker() {
        let mut m = memory();
        THING.set_at(&mut m, Point::new(0x400, 0, 0)); // half of the way
        act(&mut m, 68, 10, 40);
        assert_eq!((m.u16(SHAKE_SPEED), m.u16(SHAKE_SIZE)), (110, 20));
        act(&mut m, 68, 10, 80);
        assert_eq!(m.u16(SHAKE_SIZE), 20);
        m.set_u16(SHAKE_ANGLE, 9);
        act(&mut m, 59, 1, 80);
        assert_eq!((m.u16(SHAKE_SPEED), m.u16(SHAKE_SIZE), m.u16(SHAKE_ANGLE)), (11, 80, 9));
        act(&mut m, 67, 3, 40);
        assert_eq!((m.u8(RUMBLE_TIME), m.u8(RUMBLE_STRENGTH)), (3, 20));
        THING.set_at(&mut m, Point::new(-0x800, 0, 0));
        act(&mut m, 67, 9, 40);
        assert_eq!(m.u8(RUMBLE_TIME), 3);
    }

    #[test]
    fn pushing_without_a_sound_is_not_felt() {
        let mut m = memory();
        m.set_u32(0x4b324c, THING.0);
        THING.set_animation(&mut m, 0x25);
        act(&mut m, 58, 5, 6);
        assert_eq!(m.u8(RUMBLE_TIME), 0);
        m.set_u8(0x4b39d0, 1);
        act(&mut m, 58, 5, 6);
        assert_eq!((m.u8(RUMBLE_TIME), m.u8(RUMBLE_STRENGTH)), (5, 6));
        m.set_u32(0x4b324c, BUGS.0);
        m.set_u8(0x4b39d0, 0);
        act(&mut m, 58, 7, 6);
        assert_eq!(m.u8(RUMBLE_TIME), 7);
    }

    #[test]
    fn places_and_waiting() {
        let mut m = memory();
        act(&mut m, 79, 3, 50);
        assert_eq!(m.i32(HEIGHT), 350);
        act(&mut m, 77, 0, 0);
        assert_eq!((m.i32(AIM), m.i32(HEIGHT), m.i32(DISTANCE)), (-200, 600, 1100));
        assert!(!ask(&mut m, 45, 0, 0));
        act(&mut m, 41, 12, 0);
        assert!(ask(&mut m, 45, 0, 0));
    }
}
