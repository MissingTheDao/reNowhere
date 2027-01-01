//! The motors of the pad. The scripts of the levels ask for them, as on the PlayStation, but the PC's program throws every wish away. Here they are
//! counted down as the PlayStation does it, once a step; the host tells the device.
//!
//! Only called when the player wants it: counting down changes the numbers the scripts have written, which nobody else reads.
use super::script::fields::fixed;
use crate::mem::Mem;

/// Steps each motor runs on.
const SMALL_TIME: u32 = 0x4b3241;
const LARGE_TIME: u32 = 0x4b3242;
/// How strong the large one is, 0 to 255 ...
const STRENGTH: u32 = 0x4b3243;
/// ... unless this is the number of a variable of the level's script that says it.
const STRENGTH_FROM: u32 = 0x4b3246;
const VARIABLES: u32 = 0x4b2260;
const PAUSE: u32 = 0x4b226c;

/// What the motors do in one step.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Motors {
    /// it knows only on and off
    pub small: bool,
    /// 0 to 1
    pub large: f32,
}

impl Motors {
    pub const STILL: Motors = Motors { small: false, large: 0.0 };
}

pub fn step(m: &mut Mem) -> Motors {
    if m.u8(PAUSE) != 0 || m.i16(fixed::LEAVE) != 0 {
        for at in [SMALL_TIME, LARGE_TIME, STRENGTH_FROM] {
            m.set_u8(at, 0);
        }
        return Motors::STILL;
    }
    let small = runs(m, SMALL_TIME);
    let large = if runs(m, LARGE_TIME) {
        let from = m.u8(STRENGTH_FROM) as u32;
        m.u8(if from == 0 { STRENGTH } else { VARIABLES + from }) as f32 / 255.0
    } else {
        0.0
    };
    Motors { small, large }
}

fn runs(m: &mut Mem, time: u32) -> bool {
    let left = m.u8(time);
    m.set_u8(time, left.saturating_sub(1));
    left != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn memory() -> Mem {
        let mut m = Mem::default();
        m.add(0x4b_1000, vec![0; 0x3000]);
        m
    }

    #[test]
    fn each_motor_runs_as_many_steps_as_asked_for() {
        let mut m = memory();
        m.set_u8(SMALL_TIME, 2);
        m.set_u8(LARGE_TIME, 3);
        m.set_u8(STRENGTH, 255);
        let steps: Vec<_> = (0..4).map(|_| step(&mut m)).map(|s| (s.small, s.large)).collect();
        assert_eq!(steps, [(true, 1.0), (true, 1.0), (false, 1.0), (false, 0.0)]);
    }

    #[test]
    fn a_variable_of_the_level_can_say_how_strong() {
        let mut m = memory();
        m.set_u8(LARGE_TIME, 9);
        m.set_u8(STRENGTH, 255);
        m.set_u8(STRENGTH_FROM, 0x30);
        assert_eq!(step(&mut m).large, 0.0);
        m.set_u8(VARIABLES + 0x30, 51);
        assert_eq!(step(&mut m).large, 0.2);
    }

    #[test]
    fn the_pause_and_the_way_to_the_next_level_end_it() {
        for (at, value) in [(PAUSE, 1), (fixed::LEAVE, 1)] {
            let mut m = memory();
            for time in [SMALL_TIME, LARGE_TIME] {
                m.set_u8(time, 100);
            }
            m.set_u8(STRENGTH, 255);
            m.set_u8(at, value);
            assert_eq!(step(&mut m), Motors::STILL);
            m.set_u8(at, 0);
            assert_eq!(step(&mut m), Motors::STILL, "and it does not go on after that");
        }
    }
}
