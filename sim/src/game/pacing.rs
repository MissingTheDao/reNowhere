//! The time between two steps: 30 of them in a second. Whoever is early waits; whoever is late leaves pictures out until the time is caught up.
//!
//! All times are ticks of the computer's fine clock, as whole numbers of 64 bits. Every question for the time counts, with its order: a recording
//! holds the answers.
use super::main_loop::{count, LATE};
use super::script::fields::fixed;
use super::World;
use crate::mem::Mem;

/// Ticks in a second, as the clock says it, and rounded to 32 bits.
const RATE: u32 = 0x4b1918;
const RATE_ROUNDED: u32 = 0x7c95b0;
/// How many thousandths of a second a tick is; speech counts by it.
const MILLISECONDS_PER_TICK: u32 = 0x7c95c0;

/// The clock when it was asked last, and when the step that begins now is due.
const NOW: u32 = 0x7c95d8;
const DUE: u32 = 0x7c95e8;
/// Lengths: one step, half of one, and how far behind time is late and is hopeless. The last two are negative.
const STEP: u32 = 0x7c95c8;
const HALF_STEP: u32 = 0x7c95b8;
const IS_LATE: u32 = 0x7c95f0;
const IS_HOPELESS: u32 = 0x7c95d0;

/// Settings of the command line: 0 = never wait, and 1 = never leave a picture out.
pub const WAITS: u32 = 0x45f2a4;
pub const EVERY_PICTURE: u32 = 0x4b1900;

/// How many pictures in a row were left out.
const LEFT_OUT_IN_A_ROW: u32 = 0x4b1924;

fn time(m: &Mem, at: u32) -> i64 {
    m.u64(at) as i64
}

fn set_time(m: &mut Mem, at: u32, t: i64) {
    m.set_u64(at, t as u64);
}

fn ask(w: &mut World) -> i64 {
    w.out.qpc_at(w.m, NOW);
    time(w.m, NOW)
}

/// Asks once how fast the clock runs and works out the lengths.
pub fn set_up(w: &mut World) {
    const STEPS_PER_SECOND: f32 = 30.0;
    const PATIENCE: i64 = 30;
    w.out.qpf_at(w.m, RATE);
    let m = &mut *w.m;
    let rate = time(m, RATE) as f32;
    let step = rate as f64 * (1.0 / STEPS_PER_SECOND) as f64;
    m.set_f32(RATE_ROUNDED, rate);
    m.set_f32(MILLISECONDS_PER_TICK, (1000.0 / rate as f64) as f32);
    // Nobody looks at this one, nor at the last in the list.
    m.set_f32(0x7c95a0, step as f32);
    // The original cuts the product itself. Rounded to 32 bits first it would be another number for a fast clock (1,000,000,000 ticks: one more).
    let step = step as i64;
    for (at, t) in [(STEP, step), (HALF_STEP, step / 2), (IS_LATE, -step), (IS_HOPELESS, -step * PATIENCE), (0x7c95a8, -step)] {
        set_time(m, at, t);
    }
}

/// Waits for the time of the next step, or decides that it gets no picture.
pub fn wait(w: &mut World) {
    /// This many pictures in a row at most are left out; more while somebody speaks.
    const MOST: i32 = 2;
    const MOST_IN_SPEECH: i32 = 4;

    let now = ask(w);
    let due = time(w.m, DUE).wrapping_add(time(w.m, STEP));
    set_time(w.m, DUE, due);
    let ahead = due.wrapping_sub(now);
    let in_speech = w.m.u8(fixed::SPEECH) != 0;
    let left_out = w.m.i32(LEFT_OUT_IN_A_ROW);
    let may_leave_out = left_out < if in_speech { MOST_IN_SPEECH } else { MOST };

    if may_leave_out && ahead < time(w.m, IS_LATE) && w.m.i32(EVERY_PICTURE) == 0 {
        w.m.set_i32(LATE, 1);
        w.m.set_i32(LEFT_OUT_IN_A_ROW, left_out.wrapping_add(1));
        return;
    }
    w.m.set_i32(LATE, 0);
    w.m.set_i32(LEFT_OUT_IN_A_ROW, 0);

    if !may_leave_out && !in_speech && ahead < time(w.m, IS_HOPELESS) {
        // A second behind (after a load, for example): the time is not caught up any more, it begins anew.
        set_time(w.m, DUE, now);
        for at in [count::STEPS, count::SHOWN, count::LEFT_OUT] {
            w.m.set_i32(at, 0);
        }
        return;
    }
    // Less than half a step is not waited for: it stays in `DUE` and comes on top of the next wait.
    if ahead > time(w.m, HALF_STEP) && w.m.i32(WAITS) != 0 {
        let mut now = now;
        while now < due {
            now = ask(w);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::phase_b::OutsideB;
    use crate::Sim;

    /// A clock that goes on by `by` with every question.
    struct Clock { now: u64, by: u64, asked: u32 }
    impl crate::pass::Outside for Clock {
        fn carried_released(&mut self, _: &mut Mem, _: u32) {}
        fn stop_voices(&mut self, _: &mut Mem, _: u32) {}
        fn after_remove(&mut self, _: &mut Mem, _: u32) {}
    }
    impl OutsideB for Clock {
        fn handler_missing(&mut self, _: &mut Mem, _: u16, _: u32) {}
        fn anim_start(&mut self, _: &mut Mem, _: u32, _: u32, _: u32, _: u32, _: u32) {}
        fn cond_missing(&mut self, _: &mut Mem, _: u8, _: u32, _: u32) -> u32 { 0 }
        fn act_missing(&mut self, _: &mut Mem, _: u8, _: u32, _: u32) {}
        fn player_cam(&mut self, _: &mut Mem, _: i32, _: i32, _: i32) {}
        fn qpf_at(&mut self, m: &mut Mem, at: u32) { m.set_u64(at, 10_000_000) }
        fn qpc_at(&mut self, m: &mut Mem, at: u32) {
            self.asked += 1;
            assert!(self.asked < 1000, "waits for ever");
            self.now += self.by;
            m.set_u64(at, self.now);
        }
    }

    fn started() -> (Mem, Clock) {
        let mut m = Mem::default();
        for (at, size) in [(0x45f000, 0x1000), (0x4b1000, 0x2000), (0x7c9000, 0x1000)] {
            m.add(at, vec![0; size]);
        }
        let mut clock = Clock { now: 5_000_000, by: 0, asked: 0 };
        set_up(&mut World { m: &mut m, sim: &Sim {}, out: &mut clock });
        m.set_i32(WAITS, 1);
        set_time(&mut m, DUE, 5_000_000);
        (m, clock)
    }

    fn wait_once(m: &mut Mem, clock: &mut Clock) -> i32 {
        wait(&mut World { m: &mut *m, sim: &Sim {}, out: clock });
        m.i32(LATE)
    }

    #[test]
    fn a_step_is_a_thirtieth_of_a_second() {
        let (m, _) = started();
        assert_eq!([STEP, HALF_STEP, IS_LATE, IS_HOPELESS].map(|at| time(&m, at)), [333_333, 166_666, -333_333, -9_999_990]);
        assert_eq!(m.f32(MILLISECONDS_PER_TICK), 0.0001);
    }

    #[test]
    fn it_waits_until_the_step_is_due() {
        let (mut m, mut clock) = started();
        clock.by = 10_000;
        assert_eq!(wait_once(&mut m, &mut clock), 0);
        assert_eq!((clock.now, clock.asked), (5_340_000, 34));
    }

    #[test]
    fn two_pictures_are_left_out_and_then_one_is_shown() {
        let (mut m, mut clock) = started();
        clock.now += 1_500_000;
        let late: [i32; 4] = std::array::from_fn(|_| wait_once(&mut m, &mut clock));
        assert_eq!(late, [1, 1, 0, 0]);
        // Much too late: the third call lets the time begin anew.
        let (mut m, mut clock) = started();
        clock.now += 60_000_000;
        let late: [i32; 3] = std::array::from_fn(|_| wait_once(&mut m, &mut clock));
        assert_eq!(late, [1, 1, 0]);
        assert_eq!(time(&m, DUE), clock.now as i64);
    }
}
