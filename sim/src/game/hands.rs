//! What the player's hands do that the PlayStation's pad cannot tell: how far the left stick is pushed, how fast the camera is turned by a stick
//! or a mouse, and a jump asked for a little too early.
//!
//! The host says it with every packet of the pad (`set`). Without it nothing here changes anything.
use super::better;
use super::object::Object;
use super::pads::{button, Pad};
use super::script::fields::fixed;
use crate::mem::Mem;
use std::cell::Cell;

/// Of the devices, for one step.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hands {
    /// The left stick, from -1 to 1 each: to the right and up. None: only the packet counts.
    pub walk: Option<(f64, f64)>,
    /// What the camera turns by, a 4096th of a full turn each, to the right.
    pub turn: i32,
}

/// The last jump he asked for.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Jump {
    /// steps it still counts
    counts: i32,
    /// the move Bugs was asked for and who he was, in the step before
    movement: u16,
    player: u32,
    /// the button was held in the step before
    was_held: bool,
}

thread_local! {
    static HANDS: Cell<Hands> = const { Cell::new(Hands { walk: None, turn: 0 }) };
    static JUMP: Cell<Jump> = const { Cell::new(Jump { counts: 0, movement: 0, player: 0, was_held: false }) };
}

/// With each packet of the pad.
pub fn set(hands: Hands) {
    HANDS.set(hands);
}

/// The player moves Bugs: no pause, no menu, no loading, no demo, and Bugs is not caught.
pub fn move_bugs(m: &Mem) -> bool {
    const IS_LEFT_ALONE: u32 = 0x4b3e48;
    const IS_PAUSED: u32 = 0x4b226c;
    const GAME: u32 = 0x52fd00;
    const CAUGHT: u32 = 0x100_0000;
    let bugs = Object::player(m);
    m.u32(GAME) != 0
        && m.u8(IS_LEFT_ALONE) == 0
        && bugs.0 != 0
        && m.u16(fixed::LEAVE) == 0
        && !bugs.is(m, CAUGHT)
        && m.u8(IS_PAUSED) == 0
        && Pad::of(m).demo(m) == 0
}

/// How far the camera is to be turned in this step.
pub fn turn(m: &Mem) -> i32 {
    if move_bugs(m) { HANDS.get().turn } else { 0 }
}

/// After the packet has become the actions of the step.
pub fn step(m: &mut Mem) {
    let (waits, stick) = (better::now().jump_waits, HANDS.get().walk);
    if waits == 0 && stick.is_none() {
        return;
    }
    if !move_bugs(m) {
        let is_held = m.u32(0x52fd00) != 0 && holds_jump(m);
        JUMP.set(Jump { counts: 0, was_held: is_held, ..JUMP.get() });
        return;
    }
    let is_held = holds_jump(m);
    if let Some(stick) = stick {
        walk(m, stick);
    }
    let bugs = Object::player(m);
    let (jump, counts_now) = JUMP.get().after(waits, bugs.0, bugs.asked(m), is_held);
    JUMP.set(jump);
    if counts_now {
        let pad = Pad::of(m);
        let (pressed, now) = (pad.pressed(m) | JUMPS, pad.pressed_now(m) | JUMPS);
        pad.set_pressed(m, pressed);
        pad.set_pressed_now(m, now);
    }
}

/// The action, whatever button the player's layout has for it.
const JUMPS: u16 = 0x40;

fn holds_jump(m: &Mem) -> bool {
    Pad::of(m).held(m) & JUMPS != 0
}

impl Jump {
    /// One step on. `waits`: how many steps a jump counts in all, 0 = as the original. Tells whether it has to be asked for again now.
    fn after(self, waits: i32, player: u32, movement: u16, is_held: bool) -> (Jump, bool) {
        /// the moves of a jump
        const JUMPING: [u16; 6] = [7, 8, 9, 26, 72, 78];
        let before = if player == self.player { self } else { Jump { counts: 0, movement, ..self } };
        let is_new = is_held && !self.was_held && waits > 0;
        let has_jumped = movement != before.movement && JUMPING.contains(&movement);
        let counts = match before.counts {
            // The first step is the button's own.
            _ if is_new => waits + 1,
            counts if counts > 0 && !has_jumped => counts - 1,
            _ => 0,
        };
        (Jump { counts, movement, player, was_held: is_held }, !is_new && counts > 0)
    }
}

/// He walks as fast as the stick is pushed, and one of eight directions counts as pressed. The cross and the keys are stronger.
fn walk(m: &mut Mem, stick: (f64, f64)) {
    /// in eighths of a turn, from straight ahead to the right
    const EIGHTHS: [u16; 8] = [
        button::UP,
        button::UP | button::RIGHT,
        button::RIGHT,
        button::RIGHT | button::DOWN,
        button::DOWN,
        button::DOWN | button::LEFT,
        button::LEFT,
        button::LEFT | button::UP,
    ];
    let pad = Pad::of(m);
    if pad.buttons(m) & button::DIRECTIONS != 0 {
        return;
    }
    let Some((x, y)) = pushed(stick) else { return };
    pad.set_stick(m, (x, y));
    // The angle is that of the stick itself, not of the whole numbers.
    let eighth = (stick.0.atan2(stick.1).to_degrees() / 45.0).round() as i32;
    pad.add(m, EIGHTHS[(eighth & 7) as usize]);
}

/// The stick in the game's numbers. It asks for more than 50 before he moves at all, and with 110 he runs.
fn pushed(stick: (f64, f64)) -> Option<(i16, i16)> {
    const SLOWEST: i32 = 51;
    const FASTEST: i32 = 114;
    /// parts of the way to the edge where nothing happens yet, and where he runs already
    const BEGINS: f64 = 0.12;
    const ENDS: f64 = 0.90;
    let far = (stick.0 * stick.0 + stick.1 * stick.1).sqrt();
    if far <= BEGINS {
        return None;
    }
    let part = ((far - BEGINS) / (ENDS - BEGINS)).min(1.0);
    let (x, y) = (stick.0 / far, stick.1 / far);
    let whole = |speed: i32| ((speed as f64 * x).round() as i32, (speed as f64 * y).round() as i32);
    let is_enough = |(x, y): (i32, i32)| ((x * x + y * y) as f64).sqrt().round() as i32 >= SLOWEST;
    let speed = SLOWEST + ((FASTEST - SLOWEST) as f64 * part).round() as i32;
    // Rounding may take a little too much of a slow one.
    let (x, y) = (speed..FASTEST).map(whole).find(|&p| is_enough(p)).unwrap_or_else(|| whole(FASTEST));
    Some((x as i16, y as i16))
}

#[cfg(test)]
mod tests {
    use super::*;

    const BUGS: u32 = 0x1000;
    const STANDS: u16 = 0;
    const JUMPS_NOW: u16 = 7;

    /// The steps in which the jump is asked for again, for a button that is held in the steps of `held`.
    fn asked_again(waits: i32, moves: &[u16], held: &[bool]) -> Vec<usize> {
        let mut j = Jump { player: BUGS, ..Jump::default() };
        let mut steps = vec![];
        for (i, (&movement, &is_held)) in moves.iter().zip(held).enumerate() {
            let (next, again) = j.after(waits, BUGS, movement, is_held);
            j = next;
            if again {
                steps.push(i);
            }
        }
        steps
    }

    #[test]
    fn a_jump_asked_for_early_counts_for_some_steps_more() {
        let held = [true, false, false, false, false, false, false];
        assert_eq!(asked_again(4, &[STANDS; 7], &held), [1, 2, 3, 4]);
        assert!(asked_again(0, &[STANDS; 7], &held).is_empty());
    }

    #[test]
    fn it_counts_until_he_jumps_and_not_again_for_the_same_button() {
        let moves = [STANDS, STANDS, JUMPS_NOW, JUMPS_NOW, JUMPS_NOW, JUMPS_NOW];
        assert_eq!(asked_again(4, &moves, &[true; 6]), [1]);
    }

    #[test]
    fn another_bugs_begins_anew() {
        let asked = Jump { counts: 5, player: BUGS, ..Jump::default() };
        let (next, again) = asked.after(4, BUGS + 1, STANDS, false);
        assert!(!again);
        assert_eq!(next, Jump { counts: 0, movement: STANDS, player: BUGS + 1, was_held: false });
    }

    #[test]
    fn the_stick_in_the_games_numbers() {
        let at = |x: i32, y: i32| pushed((x as f64 / 32767.0, y as f64 / 32767.0));
        assert_eq!(at(0, 32767), Some((0, 114)));
        assert_eq!(at(23170, 23170), Some((81, 81)));
        assert_eq!(at(0, -4000), Some((0, -51)));
        assert_eq!(at(-32767, 0), Some((-114, 0)));
        assert_eq!(at(0, 3000), None);
    }
}
