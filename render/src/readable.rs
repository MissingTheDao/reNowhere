//! The renderer's generated functions that are readable now, under their old names (as `sim/src/game/adapt.rs`; their code is in `sim/src/game`
//! too, this crate only has the twins). `perf/select.rs` puts them in place. This file goes when no generated code is left.
use sim::game::picture::{card, drawing as faces_drawing, letter, screen};
use sim::game::text::drawing;
use sim::game::World;
use sim::gen::Enter;
use sim::mem::{dump_at, Mem};
use sim::phase_b::OutsideB;
use sim::Sim;

/// Is a function's answer a word? For the comparison with the generated twin.
trait Raw {
    fn raw(self) -> u64;
}
impl Raw for () {
    fn raw(self) -> u64 { 0 }
}
impl Raw for u32 {
    fn raw(self) -> u64 { self as u64 }
}
impl Raw for i32 {
    fn raw(self) -> u64 { self as u32 as u64 }
}
impl Raw for u16 {
    fn raw(self) -> u64 { self as u64 }
}
impl Raw for f64 {
    fn raw(self) -> u64 { self.to_bits() }
}

macro_rules! adapters {
    ($($addr:literal $name:ident($($a:ident: $t:ty),*) $(-> $r:ty)? => |$w:ident| $body:expr;)*) => { $(
        #[allow(unused_variables, clippy::unused_unit)]
        pub fn $name(mem: &mut Mem, sim: &Sim, out: &mut dyn OutsideB, $($a: $t),*) $(-> $r)? {
            sim::perf_entry!($addr, mem, out, [$($a),*], |r| Raw::raw(r), crate::gen::generated::$name(mem, sim, out, $($a),*),
                named &[$((stringify!($a), $a as u32)),*],
                check readable(mem, sim, out, $($a),*));
            return readable(mem, sim, out, $($a),*);

            fn readable(mem: &mut Mem, sim: &Sim, out: &mut dyn OutsideB, $($a: $t),*) $(-> $r)? {
                let _call = Enter::new($addr);
                dump_at(mem, $addr, &[$($a as u32),*]);
                let $w = World { m: mem, sim, out };
                $body
            }
        }
    )* };
}

adapters! {
    0x40b130 f_0040b130(at: u32) => |w| letter::draw(w.m, letter::Letter(at));
    0x40cc10 f_0040cc10(red: u8, green: u8, blue: u8) => |w| {
        let mut w = w;
        screen::set_background(&mut w, [red, green, blue])
    };
    0x40d1a0 f_0040d1a0(width: u16, height: u16, flat_width: u16, flat_height: u16) => |w| {
        screen::set_size(w.m, (width, height), (flat_width, flat_height))
    };
    0x4124b0 f_004124b0() -> u32 => |w| {
        let mut w = w;
        let other: Option<fn(&mut World)> = crate::direct::way();
        faces_drawing::finish(&mut w, other);
        // what the port noted about the faces ends with the picture, also when nothing was drawn
        if sim::otlog::enabled() { sim::otlog::clear(); }
        1
    };
    0x422050 f_00422050() -> u32 => |w| { let mut w = w; card::set_up(&mut w); 1 };
    0x44cfa0 f_0044cfa0(letters: u32) => |w| { let mut w = w; drawing::draw(&mut w, letters) };
}

#[path = "readable_sound.rs"]
mod sound;
pub use sound::*;

#[path = "readable_loader.rs"]
mod loader;
pub use loader::*;
#[path = "readable_textures.rs"]
mod textures;
pub use textures::*;
#[path = "readable_host.rs"]
mod host;
pub use host::*;
