//! Start and end of the sound system. It is started when the first sound is asked for, and a level load empties it.
use super::super::World;
use super::bank::{free_samples, no_samples};
use super::device::{self, device, Opened, Space};
use super::streams::{self, MUSIC};
use super::voices::{halt, no_loops, nothing_halted};
use super::{music, sleeping};

/// 0 = there shall be no sound, because something went wrong.
const WANTED: u32 = 0x4abf80;
/// 1 = the device and the buffer of the music are there.
const IS_STARTED: u32 = 0x4b1c78;
/// How often in a row a track was asked for without a device.
const TRIES: u32 = 0x4b1c70;
/// How many samples there are when those of the whole game are loaded; those of the level come behind them.
pub const SAMPLES_OF_GAME: u32 = 0x4abf8c;

/// Whether there is a device; if not, tries to get one.
pub fn is_ready(w: &mut World) -> bool {
    if device(w.m).is_some() {
        w.m.set_u8(TRIES, 0);
        return true;
    }
    w.m.set_u8(IS_STARTED, 0);
    set_up(w);
    let tries = w.m.u8(TRIES).wrapping_add(1);
    w.m.set_u8(TRIES, tries);
    device(w.m).is_some()
}

/// Starts the sound system, or empties it for the next level if it runs. After an error it stays off, unless somebody asks again and again.
pub fn set_up(w: &mut World) {
    const PATIENCE: i8 = 4;
    let space = Space::new(w.m, 0x90);
    // In the original the voices of the last level stay in the list and sound in the next one.
    sleeping::forget_all(w.m);
    nothing_halted(w.m);
    if w.m.u32(WANTED) == 0 && w.m.u8(TRIES) as i8 <= PATIENCE {
        return;
    }
    if w.m.u8(IS_STARTED) == 0 {
        begin(w, &space);
    } else {
        empty(w);
    }
}

fn begin(w: &mut World, space: &Space) {
    const SIZES: u32 = 0x45c940;
    if device(w.m).is_some() {
        close(w);
    }
    no_samples(w.m);
    match device::open(w, space) {
        Opened::Yes => {}
        Opened::NoDevice => return give_up(w),
        // The original goes on after this as if nothing had happened.
        Opened::NothingIsHeard => give_up(w),
    }
    streams::open(w, MUSIC, SIZES);
    w.m.set_u8(IS_STARTED, 1);
}

/// The samples of the last level go; device and streams stay.
fn empty(w: &mut World) {
    halt(w);
    music::pause(w);
    free_samples(w, |w, sample| {
        // A fault of the original: of a sound that repeats only the first pair is given back, eight buffers stay for ever.
        let buffers = if sample.is_repeated(w.m) { 2 } else { 10 };
        for i in 0..buffers {
            sample.buffer(w.m, i).release(w);
        }
    });
    no_loops(w.m);
    nothing_halted(w.m);
}

fn close(w: &mut World) {
    music::close(w);
    device::close(w);
    free_samples(w, |_, _| {});
    nothing_halted(w.m);
    no_loops(w.m);
}

/// Something went wrong: everything is closed, and nothing tries again.
pub fn give_up(w: &mut World) {
    close(w);
    w.m.set_u32(WANTED, 0);
}
