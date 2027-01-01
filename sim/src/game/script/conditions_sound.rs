//! Questions about what is to be heard.
use super::super::object::Object;
use super::Script;
use crate::mem::Mem;

/// 85 with any owner, 87 for sounds of the thing itself: with a 1 as the second operand, does the sound with the number of the first play
/// now? With anything else: is it silent?
pub fn plays(m: &Mem, of: Option<Object>, s: Script) -> bool {
    const VOICES: u32 = 0x4b3260;
    const SIZE: u32 = 0x14;
    const TAKEN: u16 = 0x8000;
    const STARTS_OR_RUNS: u16 = 5;
    let sound = s.operand(m) as u16;
    let plays = (0..24).map(|i| VOICES + i * SIZE).any(|v| {
        let state = m.u16(v);
        state & TAKEN != 0 && state & STARTS_OR_RUNS != 0 && m.u16(m.u32(v + 8)) == sound && of.is_none_or(|o| m.u32(v + 4) == o.0)
    });
    plays == (s.variable(m) == 1)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{ask, memory, BUGS, THING};

    #[test]
    fn a_running_sound() {
        let mut m = memory();
        let voice = 0x4b3260 + 23 * 0x14;
        m.set_u32(voice + 8, 0x20_0100);
        m.set_u16(0x20_0100, 7);
        m.set_u32(voice + 4, BUGS.0);
        m.set_u16(voice, 0x8002); // it is being stopped
        assert!(!ask(&mut m, 85, 7, 1) && ask(&mut m, 85, 7, 0));
        m.set_u16(voice, 0x8004);
        assert!(ask(&mut m, 85, 7, 1) && !ask(&mut m, 85, 7, 0) && !ask(&mut m, 85, 8, 1));
        assert!(!ask(&mut m, 87, 7, 1) && ask(&mut m, 87, 7, 0));
        m.set_u32(voice + 4, THING.0);
        assert!(ask(&mut m, 87, 7, 1));
    }
}
