//! Turns what lies in a file into what the device plays. Music and speech are packed to four bits a sample (IMA ADPCM): each half byte says
//! how far the sample is from the one before, in steps that grow when the changes are large.
use super::streams::Stream;
use crate::mem::Mem;

/// 89 step sizes, and by how much a half byte moves on in that list. In the exe.
const STEPS: u32 = 0x45c0c0;
const LAST_STEP: i32 = 88;
const MOVES: u32 = 0x45c080;

/// Sample formats, as WAVE files number them.
mod format {
    pub const PLAIN: u16 = 1;
    pub const PACKED: u16 = 2;
}

/// One channel: its last sample and the step size it has arrived at.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Channel {
    sample: i32,
    step: i32,
}

impl Channel {
    fn load(m: &Mem, sample_at: u32, step_at: u32) -> Channel {
        Channel { sample: m.i16(sample_at) as i32, step: m.i16(step_at) as i32 }
    }

    fn keep(self, m: &mut Mem, sample_at: u32, step_at: u32) {
        m.set_i16(sample_at, self.sample as i16);
        m.set_i16(step_at, self.step as i16);
    }

    /// The next sample, from the lower four bits of `code`.
    fn next(&mut self, m: &Mem, code: u8) -> i16 {
        let size = m.i32(STEPS + 4 * self.step as u32);
        self.step = (self.step + m.i32(MOVES + 4 * (code & 15) as u32)).clamp(0, LAST_STEP);
        let mut change = size >> 3;
        for (bit, part) in [(4, size), (2, size >> 1), (1, size >> 2)] {
            if code & bit != 0 {
                change += part;
            }
        }
        self.sample = (self.sample + if code & 8 != 0 { -change } else { change }).clamp(-0x8000, 0x7fff);
        self.sample as i16
    }
}

/// Brings `count` frames of a stream's file from `from` to `to`. A pair of formats that is not known here writes nothing.
pub fn unpack(m: &mut Mem, s: Stream, from: u32, to: u32, count: u32) {
    let same_rate = s.source_rate(m) == s.rate(m);
    let same_channels = s.source_channels(m) == s.channels(m);
    let same_kind = s.source_kind(m) == s.kind(m) && s.source_bits(m) == s.bits(m);
    if same_rate && same_channels && same_kind {
        m.move_bytes(to, from, (s.source_align(m) as u32).wrapping_mul(count));
        return;
    }
    let is_packed = s.source_kind(m) == format::PACKED && s.source_bits(m) == 4;
    let becomes_plain = s.kind(m) == format::PLAIN && s.bits(m) == 16;
    if !(same_rate && is_packed && becomes_plain && s.channels(m) == 2) {
        return;
    }
    match s.source_channels(m) {
        2 => unpack_stereo(m, s, from, to, count),
        1 => unpack_mono(m, s, from, to, count),
        _ => {}
    }
}

/// A byte is one frame: left below, right above.
pub fn unpack_stereo(m: &mut Mem, s: Stream, from: u32, to: u32, count: u32) {
    let (left_sample, right_sample, left_step, right_step) = (s.0 + 0x4c, s.0 + 0x4e, s.0 + 0x50, s.0 + 0x52);
    let mut left = Channel::load(m, left_sample, left_step);
    let mut right = Channel::load(m, right_sample, right_step);
    for i in 0..count {
        let code = m.u8(from + i);
        let (l, r) = (left.next(m, code), right.next(m, code >> 4));
        m.set_i16(to + 4 * i, l);
        m.set_i16(to + 4 * i + 2, r);
    }
    left.keep(m, left_sample, left_step);
    right.keep(m, right_sample, right_step);
}

/// A byte is two samples, one after the other. No file of the game is like this. It is only asked for with a device of two channels, and there
/// the samples would lie side by side instead: twice as fast. A fault of the original that nobody hears.
pub fn unpack_mono(m: &mut Mem, s: Stream, from: u32, to: u32, count: u32) {
    let (sample, step) = (s.0 + 0x4c, s.0 + 0x4e);
    let mut only = Channel::load(m, sample, step);
    for i in 0..count {
        let code = m.u8(from + i);
        for (k, code) in [(0, code), (2, code >> 4)] {
            let v = only.next(m, code);
            m.set_i16(to + 4 * i + k, v);
        }
    }
    only.keep(m, sample, step);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_grows_and_the_sample_stops_at_its_limit() {
        let mut m = Mem::default();
        m.add(0x45_c000, vec![0; 0x1000]);
        for i in 0..89 { m.set_i32(STEPS + 4 * i, 7 + 370 * i as i32); }
        for i in 0..16 { m.set_i32(MOVES + 4 * i, if i & 4 == 0 { -1 } else { (i as i32 & 3) * 2 + 2 }); }
        let mut c = Channel { sample: 0, step: 0 };
        assert_eq!((c.next(&m, 7), c.step), (7 + 3 + 1, 8));
        for _ in 0..20 { c.next(&m, 7); }
        assert_eq!((c.sample, c.step), (0x7fff, 88));
        c.next(&m, 8);
        assert_eq!((c.sample, c.step), (0x7fff - (32567 >> 3), 87));
    }
}
