//! The textures and models of a level under their old names; the code is in `sim/src/game/textures`.
use super::Raw;
use sim::game::textures::brightness::{self, Shade};
use sim::game::textures::converting::{self, step};
use sim::game::textures::picture::{Dots, Picture};
use sim::game::textures::{loading, palette_tool, store, uses};
use sim::game::World;
use sim::gen::Enter;
use sim::mem::{dump_at, Mem};
use sim::phase_b::OutsideB;
use sim::Sim;

/// A description of a picture in the words of the original. Nobody who still calls it reads the answer.
fn describe(m: &mut Mem, picture: Picture, to: u32) {
    let kind = m.u32(picture.0 + 4) & 7;
    m.set_u32(to, kind);
    if picture.has_colours(m) {
        // the place of the list of colours, how many colours in how many rows, and where they begin
        m.move_bytes(to + 0x10, picture.0 + 0xc, 8);
        m.set_u32(to + 0x18, picture.0 + 0x14);
    }
    let ([x, y], width, height, first) = (picture.place(m), picture.stored_width(m), picture.height(m), picture.first_dot(m));
    for (at, v) in [(4, x), (6, y), (8, width), (0xa, height)] {
        m.set_u16(to + at, v);
    }
    m.set_u32(to + 0xc, first);
}

fn dots(number: i32) -> Option<Dots> {
    [Dots::Of16, Dots::Of256, Dots::Colours].get(number as usize).copied()
}

fn has_marks(m: &Mem) -> bool {
    m.u8(0x4a_c041) != 0
}

fn with_fourth(m: &Mem, format: u32) -> bool {
    match m.u8(format + 8) {
        24 => false,
        32 => true,
        bits => panic!("OpenGL gets no textures with {bits} bits"),
    }
}

adapters! {
    // Something of the PlayStation's that is empty on the PC.
    0x408a50 f_00408a50() -> u32 => |w| 0;
    0x40cda0 f_0040cda0(flags: u32, to: u32) => |w| describe(w.m, Picture(flags - 4), to);

    0x420960 f_00420960() => |w| brightness::set_by_settings(w.m);
    0x420b20 f_00420b20(to: u32, colour: u32, format: u32) => |w| {
        let (colour, fourth) = (w.m.u32(colour).to_le_bytes(), with_fourth(w.m, format));
        step::write(w.m, to, colour, fourth)
    };
    0x420d10 f_00420d10(picture: u32, to: u32, number: i32, width: i32, height: i32) -> u32 => |w| {
        let mut w = w;
        converting::convert(&mut w, Picture(picture), number as u32, to, (width, height)) as u32
    };
    0x421c70 f_00421c70(x: i32, y: i32, width: i32, height: i32, at: u32, kind: i32, to: u32) -> u32 => |w| {
        let Some(kind) = dots(kind) else { return 0 };
        let colour = step::middle(w.m, kind, at, (width, height), (x, y), has_marks(w.m));
        w.m.set_u32(to, u32::from_le_bytes(colour));
        1
    };
    0x421f50 f_00421f50(x: u32, y: i32, width: i32, height: u32, at: i32, kind: i32, to: u32) -> u32 => |w| {
        let Some(kind) = dots(kind) else { return 0 };
        let colour = step::dot(w.m, kind, at as u32, (width, height as i32), (x as i32, y));
        w.m.set_u32(to, u32::from_le_bytes(colour));
        1
    };
    0x4229a0 f_004229a0(picture: u32, number: u32) -> u32 => |w| { store::add(w.m, Picture(picture), number); 1 };
    0x422a40 f_00422a40() => |w| { let mut w = w; loading::load_all(&mut w) };
    // `pool`: which memory it goes to without OpenGL
    0x423490 f_00423490(picture: u32, number: u32, pool: i32) -> u32 => |w| { let mut w = w; loading::load(&mut w, Picture(picture), number) };
    0x423a30 f_00423a30() => |w| store::begin(w.m);
    0x423a60 f_00423a60() => |w| { let mut w = w; store::make_room(&mut w) };
    0x423b30 f_00423b30() => |w| { let mut w = w; store::delete_all(&mut w) };
    0x423eb0 f_00423eb0(model: i32) => |w| uses::note(w.m, model as u32);
    0x4247a0 f_004247a0(mesh: i32, sheet: u32) => |w| uses::share(w.m, mesh as u32, sheet);
    0x424c60 f_00424c60(command_line: u32) => |w| { let mut w = w; palette_tool::read_words(&mut w, command_line) };
    0x424ef0 f_00424ef0(offset: f64, factor: f64) => |w| brightness::set_line(w.m, offset, factor);
    0x4250f0 f_004250f0(red: u32, green: u32, blue: u32, hue: f64, strength: f64, light: f64) => |w| {
        for (at, v) in [red, green, blue].into_iter().zip(Shade { hue, strength, light }.colour()) {
            w.m.set_f64(at, v);
        }
    };
    0x4253d0 f_004253d0(red: f64, green: f64, blue: f64, hue: u32, strength: u32, light: u32) => |w| {
        let shade = Shade::of([red, green, blue]);
        for (at, v) in [(hue, shade.hue), (strength, shade.strength), (light, shade.light)] {
            w.m.set_f64(at, v);
        }
    };
}
