//! The samples of a level: files as the Macintosh knows them (AIFF), one behind the other in the level's data. Each becomes ten buffers of the
//! device, so that it can be heard several times at once.
//!
//! A file is a head and then chunks: a name of four letters, a size, and so many bytes. All numbers have their high byte first.
use super::super::World;
use super::bank::{long_number, Sample};
use super::device::{device, duplicate, make_buffer, Buffer, Space, Wish};
use super::system;
use crate::mem::Mem;

/// Loads the sample in the file at `file` and gives its place, 0 = it could not be loaded.
///
/// A file for Windows is refused. That it is an AIFF at all is not asked.
pub fn load(w: &mut World, file: u32) -> u32 {
    if device(w.m).is_none() || w.m.u32(file).to_le_bytes() == *b"RIFF" {
        return 0;
    }
    // The original keeps its numbers in the game's memory. Only the size counts here: it decides where the next space lies, see `Space`.
    let _space = Space::new(w.m, 0x1a0);
    let sound = File::read(w.m, file);
    turn_bytes(w.m, &sound);
    let repeats = sound.repeats();
    make(w, &sound.format, sound.data, sound.size() as u32, repeats).map_or(0, |sample| sample.0)
}

/// How a sample was recorded.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Format {
    pub rate: i32,
    pub channels: i32,
    pub bits: i32,
}

impl Format {
    fn bytes(&self) -> i32 {
        self.bits / 8
    }

    /// The bytes of one sample for all channels.
    fn frame(&self) -> i32 {
        self.channels.wrapping_mul(self.bytes())
    }
}

/// A place in the sample with a number.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Mark {
    number: i32,
    frame: i32,
}

/// What the file says.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
struct File {
    format: Format,
    frames: i32,
    data: u32,
    marks: Vec<Mark>,
    /// the numbers of the marks between which it repeats
    repeats: Option<[i32; 2]>,
}

const NAME_AND_SIZE: i32 = 8;

impl File {
    fn read(m: &Mem, file: u32) -> File {
        const HEAD: i32 = 12;
        let at = |place: i32| file.wrapping_add(place as u32);
        let end = high_first_32(m, at(4)).wrapping_add(NAME_AND_SIZE);
        let mut read = File::default();
        let mut next = HEAD;
        // A fault of the original: a chunk with an odd size has one more byte in such files, which is not passed over. The game has none.
        while next < end {
            let name = m.u32(at(next)).to_le_bytes();
            let size = high_first_32(m, at(next + 4));
            let chunk = next.wrapping_add(NAME_AND_SIZE);
            match &name {
                b"MARK" => read.read_marks(m, file, chunk, chunk.wrapping_add(size)),
                b"COMM" => {
                    read.format = Format { channels: high_first_16(m, at(chunk)), bits: high_first_16(m, at(chunk + 6)), rate: whole(long_number(m, at(chunk + 8))) };
                    read.frames = high_first_32(m, at(chunk + 2));
                }
                b"INST" => read.repeats = Some([10, 12].map(|o| high_first_16(m, at(chunk + o)))),
                // A fault of the original: in front of the samples lie two numbers of four bytes, and it leaves out only two of the eight. So each sound
                // begins with six bytes of silence, and its last six are missing.
                b"SSND" => read.data = at(chunk + 2),
                _ => {}
            }
            next = chunk.wrapping_add(size);
        }
        if read.format == Format::default() {
            // Then the original takes the numbers its work space held.
            super::super::named_difference("a sample does not say how it was recorded");
        }
        read
    }

    /// Their count comes first and is not looked at. Each has its number, its place, and a name with its length in front.
    fn read_marks(&mut self, m: &Mem, file: u32, chunk: i32, end: i32) {
        /// The original has room for so many, and writes over other numbers after that.
        const MOST: usize = 10;
        const COUNT: i32 = 2;
        const NAME: i32 = 6;
        let mut next = chunk + COUNT;
        while next < end {
            let at = file.wrapping_add(next as u32);
            self.marks.push(Mark { number: high_first_16(m, at), frame: high_first_32(m, at + 2) });
            let length = m.u8(at + NAME as u32) as i8 as i32;
            next = next.wrapping_add(NAME + 1 + length);
            // Length and name together have an even number of bytes.
            if (length + 1) % 2 == 1 {
                next += 1;
            }
        }
        if self.marks.len() > MOST {
            super::super::named_difference("a sample has more marks than the original has room for");
        }
    }

    /// The bytes of all samples.
    fn size(&self) -> i32 {
        self.format.channels.wrapping_mul(self.frames).wrapping_mul(self.format.bytes())
    }

    /// From which byte to which it repeats; twice 0 = it does not.
    fn repeats(&self) -> [i32; 2] {
        if self.marks.len() < 2 {
            return [0; 2];
        }
        let numbers = self.repeats.unwrap_or_else(|| {
            super::super::named_difference("a sample has marks but does not say between which it repeats");
            [0; 2]
        });
        numbers.map(|number| self.frame_of(number).wrapping_mul(self.format.frame()))
    }

    fn frame_of(&self, number: i32) -> i32 {
        self.marks.iter().find(|mark| mark.number == number).map_or_else(
            || {
                // The original reads behind its list then.
                super::super::named_difference("a sample repeats from a mark it does not have");
                0
            },
            |mark| mark.frame,
        )
    }
}

fn high_first_16(m: &Mem, at: u32) -> i32 {
    m.u16(at).swap_bytes() as i16 as i32
}

fn high_first_32(m: &Mem, at: u32) -> i32 {
    m.u32(at).swap_bytes() as i32
}

/// The whole part, its lower 32 bits; 0 for what does not fit into 64.
fn whole(n: f64) -> i32 {
    const TOO_LARGE: f64 = 9_223_372_036_854_775_808.0;
    if n.abs() < TOO_LARGE { n as i64 as i32 } else { 0 }
}

/// The device wants the low byte first. The original does this whatever the samples are, so those with 8 bits would change places in pairs; the game
/// has only 16.
fn turn_bytes(m: &mut Mem, sound: &File) {
    if sound.data == 0 {
        super::super::named_difference("a sample has no samples");
        return;
    }
    for at in (0..sound.size().max(0) as u32).step_by(2).map(|i| sound.data + i) {
        let pair = m.u16(at).swap_bytes();
        m.set_u16(at, pair);
    }
}

/// Makes the ten buffers of a sample. The bytes lie at `data`, and `repeats` are the first and the last byte of what repeats.
///
/// A sound that repeats has five pairs of buffers: one with the whole of it, although only its beginning is wanted, and one with what goes round.
pub fn make(w: &mut World, format: &Format, data: u32, size: u32, repeats: [i32; 2]) -> Option<Sample> {
    const ROOM: u32 = 0x38;
    let sample = Some(Sample(w.out.heap_alloc(w.m, ROOM))).filter(|s| s.0 != 0)?;
    let [begins, ends] = repeats;
    sample.set_beginning(w.m, begins as u32);
    sample.set_end(w.m, ends as u32);
    sample.set_rate(w.m, format.rate as u32);
    let place = |i: u32| sample.0 + 4 * i;

    let goes_round = repeats != [0; 2];
    if !fill_buffer(w, format, data, size, place(0)) {
        w.out.heap_free(w.m, sample.0);
        return None;
    }
    sample.set_repeats(w.m, goes_round as u32);
    if !goes_round {
        for i in 1..Sample::BUFFERS {
            let first = sample.buffer(w.m, 0);
            duplicate(w, first, place(i));
        }
        return Some(sample);
    }
    if !fill_buffer(w, format, data.wrapping_add(begins as u32), ends.wrapping_sub(begins) as u32, place(1)) {
        w.out.heap_free(w.m, sample.0);
        return None;
    }
    for i in 2..Sample::BUFFERS {
        let original = sample.buffer(w.m, i % 2);
        duplicate(w, original, place(i));
    }
    Some(sample)
}

/// Makes a buffer and copies the bytes to it; its number goes to `answer`. False: the device has none left. Then all sound ends, for good.
///
/// If only the copying fails the buffer stays, silent.
pub fn fill_buffer(w: &mut World, format: &Format, data: u32, size: u32, answer: u32) -> bool {
    /// Volume, sides and frequency can be changed, and the place that is heard is told exactly.
    const MARKS: u32 = 0x1_00e0;
    /// Places in the work space: the format, the wish, and the four answers with where to write.
    const FORMAT: u32 = 0;
    const WISH: u32 = 0x10;
    const ANSWERS: [u32; 4] = [0x2c, 0x30, 0x34, 0x24];
    let space = Space::new(w.m, 0x40);
    let device = w.m.u32(super::device::DEVICE);
    write_format(w.m, space.at(FORMAT), format);
    w.m.set_u32(answer, 0);
    let wish = Wish { marks: MARKS, size, format: space.at(FORMAT) };
    let Some(buffer) = make_buffer(w, device, &wish, space.at(WISH), answer) else {
        system::give_up(w);
        w.m.set_u32(answer, 0);
        return false;
    };
    if data != 0 {
        copy_to(w, buffer, data, size, ANSWERS.map(|o| space.at(o)));
    }
    true
}

fn copy_to(w: &mut World, buffer: Buffer, data: u32, size: u32, answers: [u32; 4]) {
    let (is_locked, part) = buffer.lock_new(w, size, answers);
    if !is_locked {
        return;
    }
    w.m.move_bytes(part.first, data, part.first_size);
    if part.second != 0 {
        w.m.move_bytes(part.second, data.wrapping_add(part.first_size), part.second_size);
    }
    buffer.unlock(w, &part);
}

/// The format as Windows writes it.
fn write_format(m: &mut Mem, at: u32, format: &Format) {
    /// plain numbers, not packed
    const PLAIN: u16 = 1;
    let &Format { rate, channels, bits } = format;
    let bytes_per_second = bits.wrapping_mul(channels).wrapping_mul(rate) / 8;
    let bytes_per_frame = channels.wrapping_mul(bits & 0xffff) / 8;
    for (o, v) in [(0, PLAIN), (2, channels as u16), (0xc, bytes_per_frame as u16), (0xe, bits as u16)] {
        m.set_u16(at + o, v);
    }
    m.set_i32(at + 4, rate);
    m.set_i32(at + 8, bytes_per_second);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(name: &[u8; 4], bytes: &[u8]) -> Vec<u8> {
        [&name[..], &(bytes.len() as u32).to_be_bytes(), bytes].concat()
    }

    fn file(chunks: &[Vec<u8>]) -> Mem {
        let chunks = chunks.concat();
        let bytes = [&b"FORM"[..], &(4 + chunks.len() as u32).to_be_bytes(), b"AIFF", &chunks].concat();
        let mut m = Mem::default();
        m.add(0x1000, vec![0; 0x1000]);
        for (at, b) in (0x1000..).zip(bytes) {
            m.set_u8(at, b);
        }
        m
    }

    /// 22,050 a second, one channel, 16 bits, 100 frames
    const RECORDED: [u8; 18] = [0, 1, 0, 0, 0, 100, 0, 16, 0x40, 0x0d, 0xac, 0x44, 0, 0, 0, 0, 0, 0];

    #[test]
    fn a_file_with_marks() {
        // The names have an even and an odd number of letters.
        let marks = [&[0, 2][..], &[0, 7, 0, 0, 0, 10, 2, b'a', b'b', 0], &[0, 3, 0, 0, 0, 60, 1, b'c']].concat();
        let tool = [60, 0, 0, 127, 0, 127, 0, 0, 0, 1, 0, 7, 0, 3];
        let m = file(&[chunk(b"COMM", &RECORDED), chunk(b"MARK", &marks), chunk(b"INST", &tool), chunk(b"SSND", &[0; 208])]);
        let read = File::read(&m, 0x1000);
        assert_eq!(read.format, Format { rate: 22050, channels: 1, bits: 16 });
        assert_eq!(read.marks, [Mark { number: 7, frame: 10 }, Mark { number: 3, frame: 60 }]);
        assert_eq!((read.size(), read.repeats()), (200, [20, 120]));
        // 12 + 26 + 28 + 22 bytes before the last chunk, and 8 + 2 in it
        assert_eq!(read.data, 0x1000 + 88 + 10);
    }

    #[test]
    fn one_mark_is_not_enough_to_repeat() {
        let m = file(&[chunk(b"COMM", &RECORDED), chunk(b"MARK", &[0, 1, 0, 7, 0, 0, 0, 10, 1, b'a'])]);
        let read = File::read(&m, 0x1000);
        assert_eq!((read.marks.len(), read.repeats(), read.data), (1, [0, 0], 0));
    }

    #[test]
    fn numbers_too_large_are_none() {
        assert_eq!([whole(22050.9), whole(-3.5), whole(f64::INFINITY), whole(f64::NAN), whole(4_294_967_301.0)], [22050, -3, 0, 0, 5]);
    }
}
