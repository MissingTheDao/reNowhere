//! The sound system under its old names; its code is in `sim/src/game/sound`. What it cannot do by itself comes from here: the language of speech
//! (a setting of the port).
use super::Raw;
use sim::game::object::Object;
use sim::game::sound::streams::{self, Stream};
use sim::game::sound::{bank, decoding, effects, music, samples, speech, system, voices};
use sim::game::World;
use sim::gen::Enter;
use sim::mem::{dump_at, Mem};
use sim::phase_b::OutsideB;
use sim::Sim;

/// The original's -1 for "as much as fits" and "as always".
fn given(n: i32) -> Option<i32> {
    (n != -1).then_some(n)
}

adapters! {
    0x401000 f_00401000(stream: u32, device: u32, source: u32, format: u32, sizes: u32, packed: u32) -> u32 => |w| {
        let mut w = w;
        streams::set_up(&mut w, Stream(stream), device, source, format, sizes) as u32
    };
    0x401330 f_00401330(stream: u32) => |w| { let mut w = w; if stream != 0 { streams::release(&mut w, Stream(stream)) } };
    0x4013c0 f_004013c0(stream: u32, length: i32, file: u32, repeats: u32) -> u32 => |w| {
        let mut w = w;
        !streams::begin(&mut w, Stream(stream), length as u32, file, repeats != 0) as u32
    };
    0x401490 f_00401490(stream: i32) => |w| { let mut w = w; streams::stop(&mut w, Stream(stream as u32)) };
    0x4014f0 f_004014f0(stream: u32, frames: i32, silence: i32) -> u32 => |w| {
        let mut w = w;
        streams::fill(&mut w, Stream(stream), given(frames).map(|n| n as u32), given(silence)) as u32
    };
    0x4018d0 f_004018d0(stream: i32) => |w| { let mut w = w; streams::play(&mut w, Stream(stream as u32)) };
    0x401910 f_00401910(stream: u32) => |w| { let mut w = w; streams::pause(&mut w, Stream(stream)) };
    0x401930 f_00401930(stream: i32) -> u32 => |w| { let mut w = w; streams::is_over(&mut w, Stream(stream as u32)) as u32 };
    0x4019a0 f_004019a0(stream: i32, stopped: u32) -> u32 => |w| {
        let mut w = w;
        let room = streams::room(&mut w, Stream(stream as u32));
        if let Some(has_stopped) = room.has_stopped {
            w.m.set_u32(stopped, has_stopped as u32);
        }
        room.frames
    };
    0x401af0 f_00401af0(stream: u32, from: u32, to: u32, frames: i32) => |w| decoding::unpack(w.m, Stream(stream), from, to, frames as u32);
    0x401be0 f_00401be0(stream: i32, from: u32, to: u32, frames: i32) => |w| decoding::unpack_stereo(w.m, Stream(stream as u32), from, to, frames as u32);
    0x401e10 f_00401e10(stream: i32, from: u32, to: u32, frames: i32) => |w| decoding::unpack_mono(w.m, Stream(stream as u32), from, to, frames as u32);

    0x41d4b0 f_0041d4b0(at: u32) -> f64 => |w| bank::long_number(w.m, at);
    0x41d5a0 f_0041d5a0() => |w| music::reset(w.m);
    0x41d5c0 f_0041d5c0() => |w| { let mut w = w; music::pause(&mut w) };
    0x41d5e0 f_0041d5e0() => |w| { let mut w = w; music::restart(&mut w) };
    0x41d5f0 f_0041d5f0() => |w| { let mut w = w; music::use_volume(&mut w) };
    0x41d620 f_0041d620() => |w| music::allow_all_tracks(w.m);
    0x41d630 f_0041d630(track: i32) => |w| { let mut w = w; music::start(&mut w, track) };
    0x41d890 f_0041d890() => |w| music::forget_rooms(w.m);
    0x41d8b0 f_0041d8b0(from: u32) => |w| music::add_room(w.m, from);
    0x41d900 f_0041d900() => |w| { let mut w = w; music::choose(&mut w) };
    0x41da00 f_0041da00() => |w| { let mut w = w; system::set_up(&mut w) };
    0x41dd90 f_0041dd90() => |w| bank::forget_sounds(w.m);
    0x41de40 f_0041de40(from: u32) => |w| bank::add_sound(w.m, from);
    0x41e030 f_0041e030(from: u32) => |w| bank::Banks::Game.load(w.m, from);
    0x41e070 f_0041e070(from: u32) => |w| bank::Banks::Level.load(w.m, from);
    0x41e0e0 f_0041e0e0(file: u32, size: u32) => |w| {
        let mut w = w;
        bank::load_samples(&mut w, file, samples::load)
    };
    0x41e1e0 f_0041e1e0() => |w| { let mut w = w; speech::open(&mut w, crate::loadio::speech_lang) };
    0x41e2b0 f_0041e2b0() => |w| { let mut w = w; speech::step(&mut w, crate::loadio::speech_lang) };
    0x41edb0 f_0041edb0(half: u16) => |w| { let mut w = w; voices::step(&mut w, half) };
    0x41f450 f_0041f450() => |w| { let mut w = w; voices::halt(&mut w) };
    0x41f510 f_0041f510() => |w| { let mut w = w; voices::go_on(&mut w) };
    0x41f5d0 f_0041f5d0(thing: i32) => |w| effects::thing_goes(w.m, thing as u32);
    0x41f620 f_0041f620(thing: i32, sound: i32) -> u16 => |w| {
        let sides = effects::arrives(w.m, Object(thing as u32), bank::Sound(sound as u32));
        u16::from_le_bytes([sides.left, sides.right])
    };
    0x41f7f0 f_0041f7f0() => |w| { let mut w = w; speech::stop(&mut w) };
}
