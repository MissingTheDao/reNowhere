//! What was booked as the host's work and is the game's: the start with its files, the samples, and what OpenGL is told besides the faces, under
//! their old names. The code is in `sim/src/game`.
use super::loader::{RENDERER, TEXTURES};
use super::Raw;
use sim::game::picture::{opengl, sheets};
use sim::game::sound::samples::{self, Format};
use sim::game::start::{self, Program};
use sim::game::{command_line, config, World};
use sim::gen::Enter;
use sim::mem::{dump_at, Mem};
use sim::phase_b::OutsideB;
use sim::Sim;

const PROGRAM: Program = Program { renderer: RENDERER, textures: TEXTURES };

adapters! {
    0x406190 f_00406190() => |w| { let mut w = w; start::start(&mut w, &PROGRAM) };
    0x408f70 f_00408f70() => |w| { let mut w = w; command_line::read(&mut w) };
    0x409cc0 f_00409cc0() => |w| { let mut w = w; config::read(&mut w) };
    0x409e30 f_00409e30() -> u32 => |w| { let mut w = w; config::read_first_time(&mut w) as u32 };
    0x409f60 f_00409f60() -> u32 => |w| { let mut w = w; config::write_first_time(&mut w) as u32 };

    0x40b980 f_0040b980(at: u32) -> u32 => |w| { let mut w = w; sheets::draw_fade(&mut w, at) };
    0x40be10 f_0040be10(at: u32) -> u32 => |w| { let mut w = w; sheets::draw_pause(&mut w, at) };
    0x40c5e0 f_0040c5e0(record: u32, at: u32) -> u32 => |w| { let mut w = w; sheets::draw_bar(&mut w, record, at) };
    0x40c850 f_0040c850(points: u32) => |w| sheets::place_energy_bar(w.m, points);

    0x40d440 f_0040d440() -> u32 => |w| { opengl::forget_faces(w.m); 1 };
    0x40d910 f_0040d910(red: u32, green: u8, blue: u8) => |w| { let mut w = w; opengl::set_background(&mut w, [red as u8, green, blue]) };
    0x40daf0 f_0040daf0() => |w| { let mut w = w; opengl::set_up(&mut w) };
    0x413990 f_00413990() => |w| { let mut w = w; opengl::set_projection(&mut w) };
    0x413a20 f_00413a20() => |w| opengl::begin_picture(w.m);
    0x413be0 f_00413be0() => |w| { let mut w = w; crate::direct::whole_picture(); opengl::draw_picture(&mut w) };
    0x413f00 f_00413f00() => |w| { let mut w = w; opengl::wipe(&mut w) };

    0x41e630 f_0041e630(rate: i32, data: i32, size: u32, channels: u32, bits: u32, begins: i32, ends: i32) -> u32 => |w| {
        let mut w = w;
        let format = Format { rate, channels: channels as i32, bits: bits as i32 };
        samples::make(&mut w, &format, data as u32, size, [begins, ends]).map_or(0, |sample| sample.0)
    };
    0x41e750 f_0041e750(rate: u32, data: u32, size: u32, channels: u32, bits: u32, answer: u32) -> u32 => |w| {
        let mut w = w;
        let format = Format { rate: rate as i32, channels: channels as i32, bits: bits as i32 };
        samples::fill_buffer(&mut w, &format, data, size, answer) as u32
    };
    0x41e950 f_0041e950(file: u32) -> u32 => |w| { let mut w = w; samples::load(&mut w, file) };
}
