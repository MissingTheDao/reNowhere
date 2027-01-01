//! Sound that is too long for the memory: music and speech. The device goes round in a buffer of some seconds. Each step the piece that has
//! been heard is filled with the next one from the file. Behind the last filled place lies a little silence, so that nothing old is heard
//! when the file is late.
use super::super::object::view;
use super::super::World;
use super::decoding::unpack;
use super::device::{self, files, Buffer, Space};
use crate::mem::Mem;

pub const SPEECH: Stream = Stream(0x5532a0);
pub const MUSIC: Stream = Stream(0x553320);
/// An unused stream, copied over one that ends.
const UNUSED: u32 = 0x45c000;
const SIZE: u32 = 0x7c;

view! {
    /// Sizes and places are bytes of the buffer, `length` and `read` bytes of the file.
    Stream {
        source_kind, set_source_kind: u16 at 0x00;
        source_channels, set_source_channels: u16 at 0x02;
        source_rate, set_source_rate: u32 at 0x04;
        source_bytes_a_second, set_source_bytes_a_second: i32 at 0x08;
        source_align, set_source_align: u16 at 0x0c;
        source_bits, set_source_bits: u16 at 0x0e;
        /// how much of the file belongs to it, 0 = it has none
        length, set_length: u32 at 0x14;
        file, set_file: u32 at 0x18;
        read, set_read: u32 at 0x1c;
        /// where a piece of the file lies before it is unpacked
        packed, set_packed: u32 at 0x20;
        kind, set_kind: u16 at 0x24;
        channels, set_channels: u16 at 0x26;
        rate, set_rate: u32 at 0x28;
        bytes_a_second, set_bytes_a_second: u32 at 0x2c;
        align, set_align: u16 at 0x30;
        bits, set_bits: u16 at 0x32;
        /// from where on the buffer is filled next
        write_at, set_write_at: u32 at 0x38;
        silent_to, set_silent_to: u32 at 0x3c;
        /// what was heard when it was last filled
        heard_to, set_heard_to: u32 at 0x40;
        /// how often the device has gone round
        rounds, set_rounds: i32 at 0x44;
        /// how much there is to hear, in bytes of the buffer
        total, set_total: u32 at 0x48;
        repeats, set_repeats: u32 at 0x54;
        /// whether `packed` is to be given back
        packed_is_its_own, set_packed_is_its_own: u32 at 0x58;
        size, set_size: u32 at 0x5c;
        first_piece, set_first_piece: u32 at 0x60;
        silence, set_silence: u32 at 0x64;
        least_piece, set_least_piece: u32 at 0x68;
        buffer_address, set_buffer_address: u32 at 0x6c;
        is_over, set_is_over: u32 at 0x70;
        plays, set_plays: u32 at 0x74;
        all_read, set_all_read: u32 at 0x78;
    }
}

impl Stream {
    pub fn buffer(self, m: &Mem) -> Option<Buffer> {
        Some(Buffer(self.buffer_address(m))).filter(|b| b.0 != 0)
    }

    /// Nothing of the last file is left, not even what the channels had arrived at (0x4c to 0x53).
    fn forget(self, m: &mut Mem) {
        for at in [0x14, 0x18, 0x1c, 0x38, 0x3c, 0x40, 0x44, 0x48, 0x4c, 0x50, 0x54, 0x70, 0x78] {
            m.set_u32(self.0 + at, 0);
        }
    }
}

/// Why a stream could not be set up; nobody asks. The numbers are the original's.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SetUp {
    Done = 0,
    Already = 2,
    NoBuffer = 3,
    FormatsDoNotFit = 4,
    SizesDoNotFit = 5,
}

/// The numbers of a sample format in the exe.
struct Format {
    kind: u16,
    channels: u16,
    rate: u32,
    bytes_a_second: u32,
    align: u16,
    bits: u16,
}

impl Format {
    fn at(m: &Mem, a: u32) -> Format {
        Format { kind: m.u16(a), channels: m.u16(a + 2), rate: m.u32(a + 4), bytes_a_second: m.u32(a + 8), align: m.u16(a + 0xc), bits: m.u16(a + 0xe) }
    }

    fn holds_together(&self) -> bool {
        let bits = (self.bits as u32).wrapping_mul(self.channels as u32) as i32;
        self.align as u32 == (bits / 8) as u32 && self.bytes_a_second == self.rate.wrapping_mul(self.align as u32)
    }

    /// Plain samples of 16 bits or the same as in the file, packed ones only from 4 bits.
    fn can_become(&self, to: &Format) -> bool {
        let bits_fit = match self.kind {
            1 => self.bits == to.bits,
            2 => self.bits == 4 && to.bits == 16,
            _ => true,
        };
        to.kind == 1 && self.channels == to.channels && bits_fit && self.rate == to.rate && self.holds_together() && to.holds_together()
    }
}

/// In the exe: how music and speech lie in their files (packed stereo with 44,100 frames and as many bytes a second), and what the device gets.
const OF_FILES: u32 = 0x45c960;
const OF_DEVICE: u32 = 0x45c978;
const FORMAT_SIZE: u32 = 0x12;

/// Bytes of a file for one frame. Lengths are counted in frames.
pub fn file_align(m: &Mem) -> u32 {
    Format::at(m, OF_FILES).align as u32
}

pub fn file_bytes_a_second(m: &Mem) -> u32 {
    Format::at(m, OF_FILES).bytes_a_second
}

const PER_MILLISECOND: f64 = 0.001f32 as f64;

/// Gives a stream its buffer, for the files of the game.
pub fn open(w: &mut World, s: Stream, sizes: u32) {
    let device = device::device(w.m).map_or(0, |d| d.0);
    set_up(w, s, device, OF_FILES, OF_DEVICE, sizes);
}

/// Gives a stream its buffer. `source` and `format` are places of formats, `sizes` that of four times in milliseconds: of the whole buffer, the
/// first piece, the silence, and the least piece worth reading.
pub fn set_up(w: &mut World, s: Stream, device: u32, source: u32, format: u32, sizes: u32) -> SetUp {
    /// The buffer is not in the card, its volume, pan and frequency can be set, and it is heard while another window is in front.
    const MARKS: u32 = 0x1_00e0;
    let space = Space::new(w.m, 0x30);
    if s.buffer_address(w.m) != 0 {
        return SetUp::Already;
    }
    let to = Format::at(w.m, format);
    if !Format::at(w.m, source).can_become(&to) {
        return SetUp::FormatsDoNotFit;
    }
    let times = [0, 4, 8, 0xc].map(|o| w.m.u32(sizes + o));
    if times[0] <= times[1].wrapping_add(times[2]) {
        return SetUp::SizesDoNotFit;
    }
    w.m.move_bytes(s.0, UNUSED, SIZE);
    // The order of the two products is the original's, here and below; it decides the last bit.
    let size = (times[0] as f64 * to.bytes_a_second as i32 as f64 * PER_MILLISECOND) as i64 as u32;
    let wish = device::Wish { marks: MARKS, size, format };
    let answer = space.at(0x20);
    w.m.set_u32(answer, 0);
    let buffer = device::make_buffer(w, device, &wish, space.at(0), answer).map_or(0, |b| b.0);
    s.set_buffer_address(w.m, buffer);
    if buffer == 0 {
        return SetUp::NoBuffer;
    }
    let per_millisecond = to.bytes_a_second as f64 * PER_MILLISECOND;
    let bytes = times.map(|t| (t as f64 * per_millisecond + 0.5) as i64 as u32);
    let packed = w.out.heap_alloc(w.m, bytes[1]);
    let m = &mut *w.m;
    s.set_packed(m, packed);
    s.set_packed_is_its_own(m, 1);
    m.move_bytes(s.0, source, FORMAT_SIZE);
    m.move_bytes(s.0 + 0x24, format, FORMAT_SIZE);
    s.set_size(m, bytes[0]);
    s.set_first_piece(m, bytes[1]);
    s.set_silence(m, bytes[2]);
    s.set_least_piece(m, bytes[3]);
    SetUp::Done
}

pub fn release(w: &mut World, s: Stream) {
    let Some(buffer) = s.buffer(w.m) else { return };
    if s.length(w.m) != 0 {
        stop(w, s);
    }
    buffer.release(w);
    if s.packed_is_its_own(w.m) != 0 {
        let packed = s.packed(w.m);
        w.out.heap_free(w.m, packed);
    }
    w.m.move_bytes(s.0, UNUSED, SIZE);
}

/// Lets go of the file, which stays open, and goes back to the start of the buffer.
pub fn stop(w: &mut World, s: Stream) {
    let Some(buffer) = s.buffer(w.m) else { return };
    pause(w, s);
    buffer.set_position(w, 0);
    s.forget(w.m);
}

/// Takes `length` bytes of a file from where it stands, and fills the buffer. False: the stream has none.
pub fn begin(w: &mut World, s: Stream, length: u32, file: u32, repeats: bool) -> bool {
    let Some(buffer) = s.buffer(w.m) else { return false };
    if s.length(w.m) != 0 {
        stop(w, s);
    }
    let m = &mut *w.m;
    s.set_file(m, file);
    s.set_length(m, length);
    s.set_repeats(m, repeats as u32);
    let total = s.bytes_a_second(m) as f64 * length as i32 as f64 / s.source_bytes_a_second(m) as f64;
    s.set_total(m, total as i64 as u32);
    buffer.set_position(w, 0);
    fill(w, s, None, None);
    true
}

pub fn play(w: &mut World, s: Stream) {
    if s.plays(w.m) == 0 && s.is_over(w.m) == 0 && s.length(w.m) != 0 {
        Buffer(s.buffer_address(w.m)).play(w, true);
        s.set_plays(w.m, 1);
    }
}

/// The device stops where it is.
pub fn pause(w: &mut World, s: Stream) {
    if s.plays(w.m) != 0 {
        Buffer(s.buffer_address(w.m)).stop(w);
        s.set_plays(w.m, 0);
    }
}

/// Whether everything has been heard; then the device stops.
pub fn is_over(w: &mut World, s: Stream) -> bool {
    let space = Space::new(w.m, 0x10);
    let position = position(w, s, space.at(4), space.at(0));
    note_end(w, s, position)
}

/// Where the device is. It always says that. If it did not, the original would take the address of the stream for the place.
fn position(w: &mut World, s: Stream, at: u32, next: u32) -> u32 {
    Buffer(s.buffer_address(w.m)).position(w, at, next);
    w.m.u32(at)
}

fn note_end(w: &mut World, s: Stream, position: u32) -> bool {
    let m = &*w.m;
    let heard = (s.size(m) as i32).wrapping_mul(s.rounds(m)).wrapping_add(position as i32) as u32;
    let is_over = s.repeats(m) == 0 && s.total(m) <= heard;
    if is_over && s.is_over(m) == 0 {
        pause(w, s);
    }
    s.set_is_over(w.m, is_over as u32);
    is_over
}

/// Fills what has been heard with the next frames, or as many as `count` says, and the time behind them with silence (`silence`:
/// milliseconds, None = the stream's own). False: it is over, or the file or the buffer cannot be had.
pub fn fill(w: &mut World, s: Stream, count: Option<u32>, silence: Option<i32>) -> bool {
    let space = Space::new(w.m, 0x30);
    let Some(buffer) = s.buffer(w.m) else { return false };
    let now = position(w, s, space.at(0x18), space.at(4));
    if note_end(w, s, now) {
        return false;
    }
    let silent_bytes = match silence {
        None => s.silence(w.m),
        Some(time) => (s.bytes_a_second(w.m) as i64 * time as i64 / 1000) as u32,
    };
    let mut has_stopped = false;
    let mut frames = count.unwrap_or_else(|| {
        let room = room(w, s);
        has_stopped = room.has_stopped == Some(true);
        room.frames
    });

    // The file's rest is counted in bytes and compared with frames: for packed stereo, all there is, a frame is a byte.
    let rest = s.length(w.m).wrapping_sub(s.read(w.m));
    if s.repeats(w.m) == 0 {
        frames = frames.min(rest);
    } else if rest < frames {
        fill(w, s, Some(rest), Some(0));
        go_back_in_file(w, s);
        return fill(w, s, Some(frames - rest), silence);
    }

    let bytes = frames.wrapping_mul(s.align(w.m) as u32);
    if frames != 0 {
        let Some(part) = lock_for_file(w, s, buffer, bytes, &space, &mut has_stopped) else { return false };
        let is_read = read(w, s, frames);
        if is_read {
            let (align, source_align) = (s.align(w.m) as u32, s.source_align(w.m) as u32);
            let (packed, in_first) = (s.packed(w.m), part.first_size / align);
            unpack(w.m, s, packed, part.first, in_first);
            if part.second_size != 0 {
                unpack(w.m, s, packed + in_first * source_align, part.second, part.second_size / align);
            }
        }
        buffer.unlock(w, &part);
        if !is_read {
            return false;
        }
    }
    let silent_already = move_on(w.m, s, bytes);
    if silent_bytes != silent_already {
        be_silent(w, s, buffer, silent_bytes.wrapping_sub(silent_already), &space);
    }
    if count.is_some() || has_stopped {
        play(w, s);
    }
    true
}

fn go_back_in_file(w: &mut World, s: Stream) {
    for state_of_channels in [0x4c, 0x50] {
        w.m.set_u32(s.0 + state_of_channels, 0);
    }
    let (file, length) = (s.file(w.m), s.length(w.m));
    w.out.fd_seek(w.m, file, length.wrapping_neg(), files::from::HERE);
    s.set_read(w.m, 0);
}

/// The next `bytes` of the buffer. If the device does not give them it is stopped and asked once more.
fn lock_for_file(w: &mut World, s: Stream, buffer: Buffer, bytes: u32, space: &Space, has_stopped: &mut bool) -> Option<device::Locked> {
    let from = s.write_at(w.m);
    for is_last_try in [false, true] {
        let (went_well, part) = buffer.lock(w, from, bytes, space);
        if went_well && part.first_size.wrapping_add(part.second_size) == bytes {
            return Some(part);
        }
        pause(w, s);
        *has_stopped = true;
        buffer.set_position(w, from);
        if is_last_try {
            buffer.unlock(w, &part);
        }
    }
    None
}

/// Reads the packed frames. False: the file is shorter than it should be.
fn read(w: &mut World, s: Stream, frames: u32) -> bool {
    let bytes = frames.wrapping_mul(s.source_align(w.m) as u32);
    let (file, packed) = (s.file(w.m), s.packed(w.m));
    if w.out.fd_read(w.m, file, packed, bytes) != bytes {
        return false;
    }
    let m = &mut *w.m;
    let read = s.read(m).wrapping_add(bytes);
    s.set_read(m, read);
    if s.length(m) <= read && s.repeats(m) == 0 {
        s.set_all_read(m, 1);
    }
    true
}

/// `bytes` have been filled. Returns how much behind them is silent already.
fn move_on(m: &mut Mem, s: Stream, bytes: u32) -> u32 {
    let (end, size, silent_to) = (s.write_at(m).wrapping_add(bytes), s.size(m), s.silent_to(m));
    s.set_write_at(m, if size <= end { end - size } else { end });
    if silent_to < end {
        s.set_silent_to(m, end % size);
        return 0;
    }
    silent_to - end
}

/// If more is silent already than should be, `bytes` is a number below 0 for the original, thus far too large: the device refuses, and nothing happens.
fn be_silent(w: &mut World, s: Stream, buffer: Buffer, bytes: u32, space: &Space) {
    let from = s.silent_to(w.m);
    let (went_well, part) = buffer.lock(w, from, bytes, space);
    if went_well {
        // Samples of eight bits have no sign.
        let nothing = if s.bits(w.m) == 8 { 0x80 } else { 0 };
        for (at, size) in [(part.first, part.first_size), (part.second, part.second_size)] {
            for i in 0..size {
                w.m.set_u8(at + i, nothing);
            }
        }
        let end = part.first_size.wrapping_add(part.second_size).wrapping_add(from);
        s.set_silent_to(w.m, end % s.size(w.m));
    }
    buffer.unlock(w, &part);
}

/// How much is to be filled.
pub struct Room {
    pub frames: u32,
    /// whether the device had to be stopped; None: this was not looked at, because everything has been read
    pub has_stopped: Option<bool>,
}

/// Looks how far the device has come since the buffer was last filled.
pub fn room(w: &mut World, s: Stream) -> Room {
    let space = Space::new(w.m, 0x10);
    let now = position(w, s, space.at(8), space.at(0));
    let m = &mut *w.m;
    let (heard_to, write_at, size) = (s.heard_to(m), s.write_at(m), s.size(m));
    let has_gone_round = now < heard_to;
    if has_gone_round {
        let rounds = s.rounds(m).wrapping_add(1);
        s.set_rounds(m, rounds);
    }
    if s.all_read(m) != 0 {
        // A fault of the original: `heard_to` stays, so from the next round on each step counts as one more. The end of a stream that goes on
        // for more than a round after its last piece comes too early.
        return Room { frames: 0, has_stopped: None };
    }
    // Both places as if the buffer went on behind its end.
    let now_far = if has_gone_round { now.wrapping_add(size) } else { now };
    let mut silent_to = s.silent_to(m);
    if silent_to < write_at {
        silent_to = silent_to.wrapping_add(size);
    }
    let align = s.align(m) as u32;
    let mut has_stopped = false;
    let frames = if now_far < write_at || silent_to < now_far {
        let heard = now_far.wrapping_sub(heard_to);
        if heard < s.least_piece(m) { 0 } else { heard / align }
    } else {
        // The device is in the silence: the file came too late. It waits until there is something again.
        has_stopped = s.plays(m) != 0;
        pause(w, s);
        let stopped_at = position(w, s, space.at(0xc), space.at(4));
        if note_end(w, s, stopped_at) {
            0
        } else {
            Buffer(s.buffer_address(w.m)).set_position(w, write_at);
            if has_gone_round && now < write_at {
                let rounds = s.rounds(w.m).wrapping_sub(1);
                s.set_rounds(w.m, rounds);
            }
            s.first_piece(w.m) / align
        }
    };
    if frames != 0 {
        s.set_heard_to(w.m, now);
    }
    Room { frames, has_stopped: Some(has_stopped) }
}
