//! The loader, the way from one level to the next, and the keys under their old names; their code is in `sim/src/game`. The renderer's part of
//! the textures comes from here, and the language of speech, which is a setting of the port.
use super::Raw;
use sim::game::entering::{self, Textures};
use sim::game::loader::packs::{self, Chunk};
use sim::game::loader::{models, stores, things, unpacking, Renderer};
use sim::game::object::Object;
use sim::game::picture::lens;
use sim::game::sound::samples;
use sim::game::{keyboard, loader, pad_port, World};
use sim::gen::Enter;
use sim::mem::{dump_at, Mem};
use sim::phase_b::OutsideB;
use sim::Sim;

pub(super) const RENDERER: Renderer = Renderer {
    add_picture: |w, at, number| { crate::gen::f_004229a0(w.m, w.sim, w.out, at, number); },
    make_textures: |w| crate::gen::f_00422a40(w.m, w.sim, w.out),
    note_textures: |w, mesh| crate::gen::f_00423eb0(w.m, w.sim, w.out, mesh as i32),
    share_textures: |w, mesh, texture| crate::gen::f_004247a0(w.m, w.sim, w.out, mesh as i32, texture as u32),
    load_sample: samples::load,
    speech_language: crate::loadio::speech_lang,
};
pub(super) const TEXTURES: Textures = Textures {
    free: |w| crate::gen::f_00423b30(w.m, w.sim, w.out),
    take_room: |w| crate::gen::f_00423a60(w.m, w.sim, w.out),
    forget: |w| crate::gen::f_00423a30(w.m, w.sim, w.out),
};

adapters! {
    0x402290 f_00402290() => |w| { let mut w = w; keyboard::add_to_packet_at_the_end(&mut w) };
    0x4023e0 f_004023e0() => |w| { let mut w = w; keyboard::add_to_packet(&mut w) };
    0x4025b0 f_004025b0(way: i32) -> u32 => |w| { let mut w = w; pad_port::choose_key_reader(&mut w, way == 1); 1 };
    0x4028a0 f_004028a0() => |w| { let mut w = w; keyboard::read(&mut w) };
    // Always the same answer: the pad is ready.
    0x402fe0 f_00402fe0() -> u32 => |w| 6;
    0x402ff0 f_00402ff0(first: u32, second: u32) => |w| pad_port::set_packets(w.m, [first, second]);
    0x403010 f_00403010() => |w| { let mut w = w; pad_port::read_stick(&mut w) };
    // The port's own name for the part of 0x4491c0 that asks for keys and pads.
    0x4491c1 f_004491c1() => |w| { let mut w = w; pad_port::poll(&mut w) };
    0x448eb0 f_00448eb0() => |w| { let mut w = w; pad_port::set_up(&mut w) };
    0x448fa0 f_00448fa0() => |w| pad_port::use_layout(w.m);
    0x449080 f_00449080() => |w| pad_port::stop_motors(w.m);

    0x40cbd0 f_0040cbd0(width: i32, height: i32) => |w| lens::set_window(w.m, width, height);
    0x40cd20 f_0040cd20(length: i32) => |w| { let mut w = w; lens::set_focal_length(&mut w, length) };
    0x40cd60 f_0040cd60(mesh: i32) => |w| models::give_addresses(w.m, mesh as u32);
    0x423bd0 f_00423bd0(done: i32, total: i32) => |w| { let mut w = w; loader::picture::show(&mut w, done, total) };

    0x42e370 f_0042e370() => |w| { let mut w = w; packs::show_progress(&mut w) };
    0x42e3a0 f_0042e3a0(chunks: u32, count: i32, kind: i32) -> i32 => |w| {
        let chunks: Vec<Chunk> = (0..=count.max(0) as u32).map(|i| Chunk::at(w.m, chunks + 12 * i)).collect();
        let found = packs::find(&chunks, kind);
        packs::note_found(w.m, found);
        found.before
    };
    0x42e440 f_0042e440(file: u32, to: i32) -> u32 => |w| { let mut w = w; packs::read(&mut w, file, to as u32); 0 };
    0x42e5d0 f_0042e5d0(file: u32) -> u32 => |w| { let mut w = w; packs::close(&mut w, file); 0 };
    0x42e600 f_0042e600(o: i32) => |w| things::link(w.m, Object(o as u32));
    0x42e7a0 f_0042e7a0(level: i32, unused: u32) -> u32 => |w| { let mut w = w; !loader::load(&mut w, level as i16, &RENDERER) as u32 };
    0x430ff0 f_00430ff0(from: u32, to: u32) => |w| unpacking::unpack(w.m, from, to);

    0x430e60 f_00430e60(level: i32) => |w| { let mut w = w; entering::prepare(&mut w, level, &RENDERER, &TEXTURES) };
    0x430f30 f_00430f30(level: i32) => |w| { let mut w = w; entering::load_logo(&mut w, level, &RENDERER) };
    0x430f80 f_00430f80(level: i32) => |w| { let mut w = w; entering::load_level(&mut w, level, &RENDERER, &TEXTURES) };
    0x4474b0 f_004474b0() => |w| { let mut w = w; entering::reset(&mut w, &TEXTURES) };
    0x4477a0 f_004477a0() => |w| { let mut w = w; entering::set_up(&mut w, &TEXTURES) };
    0x4478b0 f_004478b0() => |w| { let mut w = w; entering::begin_view(&mut w) };

    0x448800 f_00448800(number: i32) -> i32 => |w| stores::model(w.m, number as u32).unwrap_or(0) as i32;
    0x448850 f_00448850(first: u32, size: i32, bytes: i32) -> u32 => |w| stores::take(w.m, first, size as u32, bytes).unwrap_or(0);
    0x448890 f_00448890(first: u32, size: u32, bytes: i32) => |w| stores::clear(w.m, first, size, bytes);
    0x448950 f_00448950(first: u32, new: u32) -> u32 => |w| {
        if first == 0 { return new; }
        stores::append_to(w.m, first, new);
        first
    };
    0x448b20 f_00448b20() => |w| stores::make_room_thing(w.m);
    0x448bd0 f_00448bd0() => |w| stores::make_counter_things(w.m);
    0x448ea0 f_00448ea0() => |w| stores::clear_first_variable(w.m);
}
pub use sim::game::adapt::f_00434c30;
