//! What the player wants: the pad's packet, or a demo's recording in its place, becomes the actions of this step.
use super::object::{view, Object};
use super::script::fields::{fixed, game};
use super::World;
use crate::mem::Mem;

/// The pad's packet as the PlayStation gives it; the host fills it from keys and pads. A button that is held is a cleared bit.
pub(super) mod packet {
    pub const KIND: u32 = 0x4b31c1;
    /// select, start and the directions
    pub const MIDDLE: u32 = 0x4b31c2;
    /// the round buttons and the ones at the shoulders
    pub const RIGHT: u32 = 0x4b31c3;
    pub const STICK_X: u32 = 0x4b31c6;
    pub const STICK_Y: u32 = 0x4b31c7;

    /// values of `KIND`, without its highest bit; everything else is no pad the game knows
    pub const WITHOUT_STICKS: u8 = 0x41;
    pub const WITH_STICKS: u8 = 0x73;
}

/// The buttons that are no action of their own, in the numbers of `Pad`.
pub(super) mod button {
    pub const SELECT: u16 = 0x100;
    pub const START: u16 = 0x800;
    pub const UP: u16 = 0x1000;
    pub const RIGHT: u16 = 0x2000;
    pub const DOWN: u16 = 0x4000;
    pub const LEFT: u16 = 0x8000;
    pub const DIRECTIONS: u16 = UP | RIGHT | DOWN | LEFT;
}

view! {
    /// The pad's part of the game's block. Its lower half are the actions, the upper one directions, start and select.
    Pad {
        /// the actions that count as pressed; other parts of the step take away what they have used
        pressed, set_pressed: u16 at 0x1000a;
        held, set_held: u16 at 0x1000c;
        /// what was held before and does not count as pressed any more
        used_up, set_used_up: u16 at 0x1000e;
        /// everything held, before the player's button layout
        buttons, set_buttons: u16 at 0x10010;
        /// -128 is left, 127 right
        stick_x, set_stick_x: i16 at 0x10012;
        /// -128 is down, 127 up
        stick_y, set_stick_y: i16 at 0x10014;
        /// what the packet has when nobody touches the stick
        middle_x, set_middle_x: i16 at 0x1001a;
        middle_y, set_middle_y: i16 at 0x10020;
        /// the second stick; nothing but 0 is ever written
        second_x, set_second_x: i16 at 0x10022;
        second_y, set_second_y: i16 at 0x10024;
        /// like `pressed`, but nobody takes anything away
        pressed_now, set_pressed_now: u16 at 0x1003e;
        /// not 0 = a demo runs
        demo, set_demo: u8 at 0x1004f;
        /// the kind of the last pad; its highest bit says that it has sticks
        kind, set_kind: u8 at 0x100e7;
    }
}

/// Each button of the packet's right half, and where the player's layout says what it does.
pub(super) const LAYOUT: [(u16, u32); 8] = [
    (0x01, 0x10038), // L2
    (0x02, 0x1003c), // R2
    (0x04, 0x10036), // L1
    (0x08, 0x1003a), // R1
    (0x10, 0x10032), // triangle
    (0x20, 0x10030), // circle
    (0x40, 0x10034), // cross
    (0x80, 0x1002e), // square
];

/// Three actions count as pressed for the first three steps they are held, so that a jump asked for a little early still comes, and then
/// not again until they are let go. The numbers count down the steps. All other actions count as pressed as long as they are held.
const ONCE: [(u16, u32); 3] = [(0x40, 0x4b39b2), (0x80, 0x4b238a), (0x04, 0x4b28cc)];
const STEPS_MORE: u8 = 2;
/// Which of the three have had their steps. Only this file uses it.
const HAD_THEIR_STEPS: u32 = 0x4b3228;

/// not 0 = the game is being set up or ends, the pad is left alone
const IGNORED: u32 = 0x4b3e48;
/// not 0 = the pause menu is open; a script variable of the level
pub const PAUSE: u32 = 0x4b226c;
/// how many steps there has been no pad
const MISSING: u32 = 0x4b316e;

impl Pad {
    pub fn of(m: &Mem) -> Pad {
        Pad(game(m))
    }

    /// Leaves nothing pressed or held.
    pub(super) fn clear(self, m: &mut Mem) {
        self.set_buttons(m, 0);
        self.set_held(m, 0);
        self.set_used_up(m, 0);
        self.set_pressed(m, 0);
    }

    pub(super) fn set_stick(self, m: &mut Mem, (x, y): (i16, i16)) {
        self.set_stick_x(m, x);
        self.set_stick_y(m, y);
    }

    /// A button is held in addition to what the packet's button bytes said.
    pub(super) fn add(self, m: &mut Mem, button: u16) {
        self.add_held(m, button);
        let now = self.pressed_now(m) | button;
        self.set_pressed_now(m, now);
    }

    /// The same, but `pressed_now` does not hear of it.
    fn add_held(self, m: &mut Mem, button: u16) {
        let (pressed, held, buttons) = (self.pressed(m) | button, self.held(m) | button, self.buttons(m) | button);
        self.set_pressed(m, pressed);
        self.set_held(m, held);
        self.set_buttons(m, buttons);
    }
}

/// Asks the host for the packet and works out the step's actions.
pub fn step(w: &mut World) {
    w.out.input_poll(w.m);
    record_or_play(w.m);
    if w.m.u8(IGNORED) != 0 || Object::player(w.m).0 == 0 {
        return;
    }
    let pad = Pad::of(w.m);
    let paused = w.m.u8(PAUSE) != 0;
    if !paused && (w.m.i16(fixed::LEAVE) != 0 || cannot_act(w.m)) {
        pad.clear(w.m);
        pad.set_pressed_now(w.m, 0);
        pad.set_stick(w.m, (0, 0));
        if pad.demo(w.m) != 0 {
            stop_motors(w.m);
        }
        w.out.pad_status(w.m);
        return;
    }

    let held = pad.held(w.m);
    let used_up = if paused { 0 } else { count_down(w.m, held) };
    w.m.set_u16(HAD_THEIR_STEPS, used_up);
    pad.set_used_up(w.m, held & used_up);
    pad.set_held(w.m, 0);
    if pad.demo(w.m) != 0 {
        from_demo(w, pad);
    } else {
        w.out.pad_status(w.m);
        from_packet(w.m, pad, paused);
    }
}

/// Bugs is caught or dies.
fn cannot_act(m: &Mem) -> bool {
    const CAUGHT: u32 = 0x100_0000;
    Object::player(m).is(m, CAUGHT)
}

/// Counts down the steps of the three actions of `ONCE`, and tells which have had theirs.
fn count_down(m: &mut Mem, held: u16) -> u16 {
    let mut over = 0;
    for (action, steps_at) in ONCE {
        match m.u8(steps_at) {
            _ if held & action == 0 => m.set_u8(steps_at, STEPS_MORE),
            0 => over |= action,
            steps => m.set_u8(steps_at, steps - 1),
        }
    }
    over
}

/// What is held of the three actions of `ONCE` does not count as pressed any more, until it is let go.
pub fn use_up(m: &mut Mem) {
    for (_, steps_at) in ONCE {
        m.set_u8(steps_at, 0);
    }
}

fn stop_motors(m: &mut Mem) {
    const RUMBLE_TIME: u32 = 0x4b3242;
    const SMALL_MOTOR_TIME: u32 = 0x4b3241;
    m.set_u8(RUMBLE_TIME, 0);
    m.set_u8(SMALL_MOTOR_TIME, 0);
}

fn kind_of_packet(m: &Mem) -> Option<u8> {
    let kind = m.u8(packet::KIND) & 0x7f;
    matches!(kind, packet::WITHOUT_STICKS | packet::WITH_STICKS).then_some(kind)
}

/// The packet's two button bytes as one number, a held button as a set bit.
fn buttons_of_packet(m: &Mem) -> u16 {
    !u16::from_be_bytes([m.u8(packet::MIDDLE), m.u8(packet::RIGHT)])
}

/// The directions pushed as far as a stick goes. Left and up win over their opposites.
fn stick_of(buttons: u16) -> (i16, i16) {
    const LEAST: i16 = -128;
    const MOST: i16 = 127;
    let held = |button| buttons & button != 0;
    let x = if held(button::LEFT) { LEAST } else if held(button::RIGHT) { MOST } else { 0 };
    let y = if held(button::UP) { MOST } else if held(button::DOWN) { LEAST } else { 0 };
    (x, y)
}

/// A demo of the level's data: four numbers a step. Start on the real pad counts as select, which ends it.
fn from_demo(w: &mut World, pad: Pad) {
    const NEXT: u32 = 0x4b249c;
    /// a value of `fixed::SPEECH`: only the music changes, no one speaks
    const MUSIC_BEGINS: u8 = 4;
    let m = &mut *w.m;
    if !matches!(m.u8(fixed::SPEECH), 0 | MUSIC_BEGINS) {
        // The demo waits for the speech. `pressed_now` and the stick stay as they were.
        pad.clear(m);
        return;
    }
    let at = m.u32(NEXT);
    let [now, used_up, held, buttons] = [0, 2, 4, 6].map(|i| m.u16(at + i));
    pad.set_pressed_now(m, now);
    pad.set_pressed(m, now);
    pad.set_used_up(m, used_up);
    pad.set_held(m, held);
    pad.set_buttons(m, buttons);
    m.set_u32(NEXT, at + 8);
    if kind_of_packet(m).is_some() && buttons_of_packet(m) & button::START != 0 {
        pad.add_held(m, button::SELECT);
    }
    let stick = stick_of(pad.pressed(m));
    pad.set_stick(m, stick);
    stop_motors(m);
    w.out.pad_status(w.m);
}

fn from_packet(m: &mut Mem, pad: Pad, paused: bool) {
    const HAS_STICKS: u8 = 0x80;
    let Some(kind) = kind_of_packet(m) else {
        return without_pad(m, pad, paused);
    };
    let known = pad.kind(m) & !HAS_STICKS;
    pad.set_kind(m, if kind == packet::WITH_STICKS { known | HAS_STICKS } else { known });
    m.set_i16(MISSING, 0);

    let buttons = buttons_of_packet(m);
    pad.set_buttons(m, buttons);
    // The menus go by the buttons themselves, whatever the player's layout is.
    let held = if paused { buttons } else { actions_of(m, pad, buttons) };
    pad.set_held(m, held);
    let now = held & !pad.used_up(m);
    pad.set_pressed_now(m, now);
    pad.set_pressed(m, now);

    // The directions of the cross are stronger than the stick.
    if kind == packet::WITH_STICKS && buttons & button::DIRECTIONS == 0 {
        read_stick(m, pad);
    } else {
        pad.set_stick(m, stick_of(buttons));
        pad.set_second_x(m, 0);
        pad.set_second_y(m, 0);
    }
}

/// What the player's layout makes of the buttons.
fn actions_of(m: &Mem, pad: Pad, buttons: u16) -> u16 {
    LAYOUT.iter().filter(|(button, _)| buttons & button != 0).fold(buttons & 0xff00, |all, (_, action)| all | m.u16(pad.0 + action))
}

/// The left stick counts as directions, too, as soon as it is away from its middle.
fn read_stick(m: &mut Mem, pad: Pad) {
    const DEAD: u32 = 0x4b3234;
    let dead = m.i16(DEAD) as i32;
    let away = |value: u8, middle: i16| Some(value as i32 - middle as i32).filter(|by| *by < -dead || *by > dead);

    let x = away(m.u8(packet::STICK_X), pad.middle_x(m));
    if let Some(by) = x {
        pad.add(m, if by < -dead { button::LEFT } else { button::RIGHT });
    }
    pad.set_stick_x(m, x.unwrap_or(0) as i16);

    // The packet counts downwards. The original takes one more off.
    let y = away(m.u8(packet::STICK_Y), pad.middle_y(m));
    if let Some(by) = y {
        pad.add(m, if by < -dead { button::UP } else { button::DOWN });
    }
    pad.set_stick_y(m, y.map_or(0, |by| (-by - 1) as i16));
}

/// The pad was pulled out. After a few steps start counts as pressed, which asks for the pause, and does so again until the game can be
/// paused.
fn without_pad(m: &mut Mem, pad: Pad, paused: bool) {
    const PATIENCE: i16 = 4;
    let steps = m.i16(MISSING).wrapping_add(1);
    m.set_i16(MISSING, steps);
    if steps == PATIENCE {
        if !paused {
            pad.set_pressed(m, button::START);
        }
    } else if steps > PATIENCE {
        if can_be_paused(m) {
            m.set_i16(MISSING, PATIENCE + 1);
            let pressed = pad.pressed(m) & !button::START;
            pad.set_pressed(m, pressed);
        } else if !paused {
            m.set_i16(MISSING, PATIENCE - 1);
        }
    }
}

/// The level lets itself be paused and no scene runs. `step.rs` asks a little differently.
fn can_be_paused(m: &Mem) -> bool {
    const FIRST_VARIABLE: u32 = 0x4b2260;
    const PAUSE_ALLOWED: u32 = 1;
    const STANDS_STILL: u32 = 0x300;
    const FILM_BARS: u32 = 0x10076;
    m.u8(FIRST_VARIABLE) == 0
        && m.u8(fixed::FADE) == 0
        && m.u32(fixed::CAMERA_FLAGS) & (STANDS_STILL | PAUSE_ALLOWED) == PAUSE_ALLOWED
        && m.u8(game(m) + FILM_BARS) == 0
}

/// The developers' recorder: with an option of the command line it keeps the packet's button bytes of every step, or plays them.
pub mod recorder {
    use super::super::World;
    use crate::mem::Mem;

    pub const STATE: u32 = 0x4b1d04;
    pub const OFF: u32 = 0;
    pub const RECORDS: u32 = 1;
    pub const PLAYS: u32 = 2;
    pub(super) const AT: u32 = 0x4b1d08;
    pub(super) const LENGTH: u32 = 0x4b1d0c;
    /// A recording lies in the memory for the pictures, behind the first megabyte.
    pub(super) const PICTURES: u32 = 0x4b1ca4;
    pub(super) const BEHIND: u32 = 0x10_0000;

    /// An empty recording.
    pub fn begin(m: &mut Mem) {
        m.set_u32(AT, 0);
        m.set_u32(LENGTH, 0);
    }

    /// Reads the recording with this name and begins to play it; an empty one if there is no such file.
    pub fn play(w: &mut World, name: u32) {
        const TO_READ: u32 = 0x45f3b4;
        const START: u32 = 0;
        const END: u32 = 2;
        let file = w.out.file_open(w.m, name, TO_READ);
        let mut length = 0;
        if file != 0 {
            w.out.file_seek(w.m, file, 0, END);
            length = w.out.file_tell(w.m, file);
            w.out.file_seek(w.m, file, 0, START);
            let to = w.m.u32(PICTURES).wrapping_add(BEHIND);
            w.out.file_read(w.m, to, 1, length, file);
            w.out.file_close(w.m, file);
        }
        begin(w.m);
        w.m.set_u32(LENGTH, length);
        w.m.set_u32(STATE, PLAYS);
    }
}

fn record_or_play(m: &mut Mem) {
    use recorder::{AT, BEHIND, LENGTH, OFF, PICTURES, PLAYS, RECORDS, STATE};
    const LONGEST: u32 = 0xffffa;

    let state = m.u32(STATE);
    if state == OFF {
        return;
    }
    let at = m.u32(AT);
    let bytes = m.u32(PICTURES).wrapping_add(BEHIND).wrapping_add(at);
    let is_over = if state == RECORDS {
        m.move_bytes(bytes, packet::MIDDLE, 2);
        let length = m.u32(LENGTH).wrapping_add(2);
        m.set_u32(LENGTH, length);
        length > LONGEST
    } else {
        m.set_u32(STATE, PLAYS);
        m.move_bytes(packet::MIDDLE, bytes, 2);
        at > m.u32(LENGTH)
    };
    if is_over {
        m.set_u32(STATE, OFF);
    }
    m.set_u32(AT, at.wrapping_add(2));
}

#[cfg(test)]
mod tests {
    use super::super::script::tests::{memory, Nothing};
    use super::*;
    use crate::Sim;

    fn step_with(m: &mut Mem, buttons: u16) -> u16 {
        let [middle, right] = (!buttons).to_be_bytes();
        m.set_u8(packet::MIDDLE, middle);
        m.set_u8(packet::RIGHT, right);
        step(&mut World { m, sim: &Sim {}, out: &mut Nothing::default() });
        Pad::of(m).pressed(m)
    }

    fn with_pad(kind: u8) -> Mem {
        let mut m = memory();
        m.set_u8(packet::KIND, kind);
        let pad = Pad::of(&m);
        for (button, action) in LAYOUT {
            m.set_u16(pad.0 + action, button);
        }
        m
    }

    #[test]
    fn a_press_counts_for_three_steps() {
        let mut m = with_pad(packet::WITHOUT_STICKS);
        assert_eq!(step_with(&mut m, 0), 0);
        let seen: Vec<u16> = (0..5).map(|_| step_with(&mut m, 0x40 | 0x20)).collect();
        assert_eq!(seen, [0x60, 0x60, 0x60, 0x20, 0x20]);
        step_with(&mut m, 0);
        assert_eq!(step_with(&mut m, 0x40), 0x40);
    }

    #[test]
    fn the_stick_is_a_direction() {
        let mut m = with_pad(packet::WITH_STICKS);
        let pad = Pad::of(&m);
        m.set_i16(0x4b3234, 0x32);
        pad.set_middle_x(&mut m, 0x7f);
        pad.set_middle_y(&mut m, 0x7f);
        m.set_u8(packet::STICK_X, 0x7f - 0x32);
        m.set_u8(packet::STICK_Y, 0);
        assert_eq!(step_with(&mut m, 0), button::UP);
        assert_eq!((pad.stick_x(&m), pad.stick_y(&m)), (0, 126));
        m.set_u8(packet::STICK_X, 0xff);
        assert_eq!(step_with(&mut m, button::LEFT), button::LEFT);
        assert_eq!((pad.stick_x(&m), pad.stick_y(&m)), (-128, 0));
    }
}
