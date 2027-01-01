//! Unpacks one chunk of a pack. Plain bytes and copies of what is there already take turns; a bit for each says which it is.
use crate::mem::Mem;

/// How a copy's two bytes are divided, from the first byte of a chunk.
struct Format {
    /// The high bits are the distance back,
    distance_shift: u32,
    /// the low ones choose a length from this table.
    lengths: Vec<u16>,
}

impl Format {
    fn new(byte: u8) -> Format {
        /// Up to here every length is there, above it only every second, fourth or eighth.
        const ALL_UP_TO: u16 = 19;
        const SHORTEST: u16 = 3;
        let last = 0x7fu16 >> (byte & 7);
        let step = byte >> 3 & 3;
        let all_up_to = if last < 0x1f { last >> 1 } else { ALL_UP_TO };
        let length = |i: u16| SHORTEST + if i > all_up_to { ((i - all_up_to) << step) + all_up_to } else { i };
        Format { distance_shift: 7 - (byte & 7) as u32, lengths: (0..=last).map(length).collect() }
    }

    /// Distance and length of a copy.
    fn copy(&self, word: u16) -> (u32, u16) {
        let last = self.lengths.len() as u16 - 1;
        ((word >> self.distance_shift) as u32, self.lengths[(word & last) as usize])
    }
}

/// Unpacks the chunk at `from` to `to`. Its head says how many pieces, plain bytes and copies, there are, less one.
pub fn unpack(m: &mut Mem, from: u32, to: u32) {
    let head = m.u32(from).to_le_bytes();
    let format = Format::new(head[0]);
    let pieces = u32::from_be_bytes([0, head[1], head[2], head[3]]) + 1;
    let (mut from, mut to) = (from + 4, to);
    let mut next = |m: &Mem| {
        from += 1;
        m.u8(from - 1)
    };
    let mut is_plain = 0;
    for piece in 0..pieces {
        if piece % 8 == 0 {
            is_plain = next(m);
        }
        if is_plain >> (piece % 8) & 1 != 0 {
            let byte = next(m);
            m.set_u8(to, byte);
            to += 1;
        } else {
            let word = u16::from_be_bytes([next(m), next(m)]);
            let (distance, length) = format.copy(word);
            // Byte by byte: a copy may go over its own beginning and so repeat it.
            for _ in 0..length {
                let byte = m.u8(to.wrapping_sub(distance));
                m.set_u8(to, byte);
                to += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_repeats_its_own_beginning() {
        let mut m = Mem::default();
        m.add(0x1000, vec![0; 0x100]);
        // three pieces: "a", "b", and a copy from two bytes back, seven long (3 + 4)
        for (at, byte) in (0x1000..).zip([0u8, 0, 0, 2, 0b011, b'a', b'b', 1, 4]) {
            m.set_u8(at, byte);
        }
        unpack(&mut m, 0x1000, 0x1080);
        let text: Vec<u8> = (0x1080..0x108a).map(|at| m.u8(at)).collect();
        assert_eq!(&text, b"ababababa\0");
    }

    #[test]
    fn long_lengths_have_steps() {
        let format = Format::new(1 << 3);
        assert_eq!(format.copy(19), (0, 22));
        assert_eq!(format.copy(20), (0, 24));
        assert_eq!(format.copy(0x7f), (0, 3 + 19 + 2 * 108));
        assert_eq!(Format::new(3).copy(0xffff), (0xfff, 3 + 15));
    }
}
