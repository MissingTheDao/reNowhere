//! The sound device: a set of buffers in which samples lie and which play by themselves. The original speaks with DirectSound; the port
//! answers the same calls (`render/src/dsound.rs`).
use super::super::World;
use crate::gen::{frame_enter, Frame};
use crate::mem::Mem;

/// The device; 0 = there is no sound.
pub const DEVICE: u32 = 0x4b1c74;

/// Which function of a buffer or of the device is called.
mod call {
    pub const RELEASE: u32 = 0x08;
    pub const MAKE_BUFFER: u32 = 0x0c;
    pub const POSITION: u32 = 0x10;
    /// of the device: one more buffer that plays the samples of another
    pub const DUPLICATE: u32 = 0x14;
    pub const STATUS: u32 = 0x24;
    pub const LOCK: u32 = 0x2c;
    pub const PLAY: u32 = 0x30;
    pub const SET_POSITION: u32 = 0x34;
    pub const SET_VOLUME: u32 = 0x3c;
    pub const SET_PAN: u32 = 0x40;
    pub const SET_FREQUENCY: u32 = 0x44;
    pub const STOP: u32 = 0x48;
    pub const UNLOCK: u32 = 0x4c;
}

/// What a buffer is doing.
pub mod status {
    pub const PLAYS: u32 = 1;
    pub const REPEATS: u32 = 4;
}

/// Room in the game's memory where the device puts its answers. The comparison with the generated code wants the calls with the same addresses,
/// so the sizes and places are those of the original's work space, rounded up to 16. It begins empty.
pub struct Space(Frame);

impl Space {
    pub fn new(m: &mut Mem, size: u32) -> Space {
        let space = Frame::new(size);
        frame_enter(m, space.0, size);
        Space(space)
    }

    pub fn at(&self, offset: u32) -> u32 {
        self.0 .0 + offset
    }
}

/// A buffer of the device, or the device itself.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Buffer(pub u32);

pub fn device(m: &Mem) -> Option<Buffer> {
    Some(Buffer(m.u32(DEVICE))).filter(|d| d.0 != 0)
}

/// A piece of a buffer that may be written. It has two parts if it goes over the end.
#[derive(Clone, Copy, Debug)]
pub struct Locked {
    pub first: u32,
    pub first_size: u32,
    pub second: u32,
    pub second_size: u32,
}

impl Buffer {
    /// Every call begins with whom it is for.
    fn call(self, w: &mut World, function: u32, rest: &[u32]) -> u32 {
        let mut all = [self.0; 8];
        all[1..=rest.len()].copy_from_slice(rest);
        w.out.com_call(w.m, self.0, function, &all[..=rest.len()])
    }

    pub fn release(self, w: &mut World) {
        self.call(w, call::RELEASE, &[]);
    }

    /// The place that is heard now, in bytes; None: the device does not know. The two answers go to the places `at` and `next`.
    pub fn position(self, w: &mut World, at: u32, next: u32) -> Option<u32> {
        let known = self.call(w, call::POSITION, &[at, next]) == 0;
        known.then(|| w.m.u32(at))
    }

    /// See `status`. The device's own word for "it went well" comes with it.
    pub fn status(self, w: &mut World, at: u32) -> (bool, u32) {
        let went_well = self.call(w, call::STATUS, &[at]) == 0;
        (went_well, w.m.u32(at))
    }

    pub fn play(self, w: &mut World, repeat: bool) {
        self.call(w, call::PLAY, &[0, 0, repeat as u32]);
    }

    pub fn stop(self, w: &mut World) {
        self.call(w, call::STOP, &[]);
    }

    pub fn set_position(self, w: &mut World, at: u32) {
        self.call(w, call::SET_POSITION, &[at]);
    }

    pub fn set_volume(self, w: &mut World, volume: i32) {
        self.call(w, call::SET_VOLUME, &[volume as u32]);
    }

    pub fn set_pan(self, w: &mut World, pan: i32) {
        self.call(w, call::SET_PAN, &[pan as u32]);
    }

    pub fn set_frequency(self, w: &mut World, frequency: u32) {
        self.call(w, call::SET_FREQUENCY, &[frequency]);
    }

    /// Asks for `size` bytes from `from` on. The four answers lie from `space` + 8 on, crosswise. False: they are not to be had.
    pub fn lock(self, w: &mut World, from: u32, size: u32, space: &Space) -> (bool, Locked) {
        let [first_size, second_size, first, second] = [8, 0xc, 0x10, 0x14].map(|o| space.at(o));
        self.lock_to(w, from, size, [first, first_size, second, second_size], 0)
    }

    /// The same for a buffer that is still empty: from where the device lets one write, which is its start. The answers go to these four places.
    pub fn lock_new(self, w: &mut World, size: u32, answers: [u32; 4]) -> (bool, Locked) {
        const WHERE_ONE_MAY_WRITE: u32 = 1;
        self.lock_to(w, 0, size, answers, WHERE_ONE_MAY_WRITE)
    }

    fn lock_to(self, w: &mut World, from: u32, size: u32, answers: [u32; 4], how: u32) -> (bool, Locked) {
        let [first, first_size, second, second_size] = answers;
        let went_well = self.call(w, call::LOCK, &[from, size, first, first_size, second, second_size, how]) == 0;
        let [first, first_size, second, second_size] = answers.map(|a| w.m.u32(a));
        (went_well, Locked { first, first_size, second, second_size })
    }

    pub fn unlock(self, w: &mut World, part: &Locked) {
        self.call(w, call::UNLOCK, &[part.first, part.first_size, part.second, part.second_size]);
    }
}

/// What is asked of a new buffer.
pub struct Wish {
    pub marks: u32,
    pub size: u32,
    /// where its sample format lies, 0 = the device's own
    pub format: u32,
}

/// Makes a buffer. The wish is written to `wish_at`, the answer comes to `answer_at`.
pub fn make_buffer(w: &mut World, device: u32, wish: &Wish, wish_at: u32, answer_at: u32) -> Option<Buffer> {
    const SIZE_OF_WISH: u32 = 0x14;
    for (i, v) in (0..).zip([SIZE_OF_WISH, wish.marks, wish.size, 0, wish.format]) {
        w.m.set_u32(wish_at + 4 * i, v);
    }
    let went_well = Buffer(device).call(w, call::MAKE_BUFFER, &[wish_at, answer_at, 0]) == 0;
    went_well.then(|| Buffer(w.m.u32(answer_at)))
}

/// One more buffer with the samples of `original`, which plays by itself. The answer comes to `answer_at`, and stays 0 if the device has none left:
/// the original does not ask whether it went well.
pub fn duplicate(w: &mut World, original: Buffer, answer_at: u32) {
    w.m.set_u32(answer_at, 0);
    if let Some(device) = device(w.m) {
        device.call(w, call::DUPLICATE, &[original.0, answer_at]);
    }
}

/// Opens the device for the game's window and gives it the best format it can have. The original gives the buffer that is heard 44,100 Hz,
/// two channels and 16 bits. False: there is no device.
pub fn open(w: &mut World, space: &Space) -> Opened {
    const WINDOW: u32 = 0x4b1cec;
    const SET_LEVEL: u32 = 0x18;
    /// may set the format of what is heard
    const PRIORITY: u32 = 2;
    const ABILITIES: u32 = 0x10;
    const SET_FORMAT: u32 = 0x38;
    const WHAT_IS_HEARD: u32 = 1;

    if w.out.ds_create(w.m, 0, DEVICE, 0) != 0 {
        return Opened::NoDevice;
    }
    let device = Buffer(w.m.u32(DEVICE));
    let window = w.m.u32(WINDOW);
    device.call(w, SET_LEVEL, &[window, PRIORITY]);
    // What the device can do is asked for and never looked at.
    let abilities = space.at(0x1c);
    w.m.set_u32(abilities, 0x60);
    device.call(w, ABILITIES, &[abilities]);

    // These two lie in front of the rest of the work space.
    let (answer, format) = (space.at(0) - 0xc, space.at(0) - 8);
    let wish = Wish { marks: WHAT_IS_HEARD, size: 0, format: 0 };
    let Some(heard) = make_buffer(w, device.0, &wish, space.at(8), answer) else { return Opened::NothingIsHeard };
    let m = &mut *w.m;
    for (i, v) in (0..).zip([0x2_0001, 44_100, 176_400, 0x10_0004]) {
        m.set_u32(format + 4 * i, v);
    }
    heard.call(w, SET_FORMAT, &[format]);
    Opened::Yes
}

pub enum Opened {
    Yes,
    NoDevice,
    /// the device is there, but not the buffer everything is mixed into
    NothingIsHeard,
}

pub fn close(w: &mut World) {
    if let Some(device) = device(w.m) {
        device.release(w);
        w.m.set_u32(DEVICE, 0);
    }
}

/// Files of samples, read piece by piece.
pub mod files {
    use super::World;

    /// what the original keeps for "no file"
    pub const NONE: u32 = u32::MAX;

    pub fn open(w: &mut World, name: u32) -> u32 {
        const BINARY: u32 = 0x8000;
        w.out.fd_open(w.m, name, BINARY, 0)
    }

    /// Closes the file whose number lies at `at`, if there is one. The number stays.
    pub fn close(w: &mut World, at: u32) {
        let file = w.m.u32(at);
        if file != NONE {
            w.out.fd_close(w.m, file);
        }
    }

    pub mod from {
        pub const START: u32 = 0;
        pub const HERE: u32 = 1;
        pub const END: u32 = 2;
    }

    pub fn length(w: &mut World, file: u32) -> u32 {
        let here = w.out.fd_seek(w.m, file, 0, from::HERE);
        let length = w.out.fd_seek(w.m, file, 0, from::END);
        w.out.fd_seek(w.m, file, here, from::START);
        length
    }
}
