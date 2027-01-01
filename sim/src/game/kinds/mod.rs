//! The kinds of things and what one of them does in a step. The small ones are here, the others have a file each.
pub mod actor;
pub mod camera_guide;
pub mod platform;
pub mod pushable;
pub mod texture_states;
pub mod trigger;
pub mod trigger_place;
pub mod held;
pub mod effect;
pub mod rope;
pub mod shot;
pub mod text;
pub mod texture;

use super::animation::{self, flag, Playing};
use super::moving::place;
use super::object::{shape, view, Object};
use super::pose::{kind, Block, Limb};
use super::World;
use super::{counters, pool};
use crate::mem::Mem;

/// Bit of `Object::state_2`: the first step is done.
const IS_SET_UP: u32 = 0x80;
/// Bit of `Object::state`: it goes at the end of the step.
const GOES: u32 = 0x100;
/// The animation of a thing that does nothing.
const RESTS: u32 = 5;

/// Where most kinds have their running animation.
pub(super) fn playing(o: Object) -> Playing {
    Playing(o.0 + 0x144)
}

fn set_up(m: &mut Mem, o: Object) {
    let state = o.state_2(m) | IS_SET_UP;
    o.set_state_2(m, state);
}

fn go(m: &mut Mem, o: Object) {
    o.change_state(m, 0, GOES);
}

/// The space that functions of the original pass on to each other.
fn work_space(m: &Mem) -> u32 {
    m.u32(0x4e_fac0)
}

fn take_only_part(m: &mut Mem, o: Object) -> Limb {
    let part = Limb(pool::Part::take(m).expect("no part is left in the store").0);
    o.set_parts_address(m, part.0);
    part
}

view! {
    /// An entry of a thing's model: a shape, an animation or a sheet.
    Entry {
        what, set_what: u8 at 0x0a;
        data, set_data: u32 at 0x54;
    }
}

/// Gives a thing its one part. If the first entry of the model is a single shape, without a skeleton, the part shows it.
fn build_from_one_shape(w: &mut World, o: Object) -> Limb {
    const IS_SHAPE: u8 = 2;
    let part = take_only_part(w.m, o);
    let entry = Entry(w.m.u32(o.models(w.m) + 8));
    if entry.what(w.m) & IS_SHAPE != 0 {
        let k = part.kind(w.m) | kind::SOLID;
        part.set_kind(w.m, k);
        let block = part.block(w.m);
        crate::gen::f_0040ce30(w.m, w.sim, w.out, 0, block.0);
        block.set_hangs_on(w.m, Block::of(o).0);
        o.set_shape_address(w.m, o.0 + shape::OWN);
        let shape = entry.data(w.m);
        part.set_mesh(w.m, shape);
    }
    part
}

/// Scenery that does not move by itself. Scripts and platforms can move it, so its placement is worked out in every step.
pub fn scenery(w: &mut World, o: Object) {
    if o.parts_address(w.m) == 0 {
        set_up(w.m, o);
        if o.models(w.m) == 0 {
            return go(w.m, o);
        }
        build_from_one_shape(w, o);
    }
    place(w.m, o);
}

/// Sky and far hills: they go along with the eye, so nobody comes closer to them. Its value says how much lower they are.
pub fn backdrop(w: &mut World, o: Object) {
    const EYE: u32 = 0x4b_38c0;
    if o.parts_address(w.m) == 0 {
        if o.models(w.m) == 0 {
            return go(w.m, o);
        }
        let work = work_space(w.m);
        animation::play(w, o, playing(o), RESTS, flag::ONCE, work);
    }
    let mut at = super::object::point(w.m, EYE);
    at.y = at.y.wrapping_add(o.value(w.m) as i32);
    o.set_at(w.m, at);
    place(w.m, o);
}

/// The thing that stands for everything in front of the picture: energy, carrots, the clock.
pub fn counters(w: &mut World, _: Object) {
    counters::step(w);
}

/// What a platform does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u32)]
pub enum Platform {
    /// tilts to the side on which Bugs stands, and he slides down
    Tilts = 0x1,
    /// goes down while he stands on it, and up again
    Sinks = 0x4,
    /// to and fro, slower at the ends
    ToAndFro = 0x10,
    /// up and down, slower at the ends
    UpAndDown = 0x20,
    /// up or down when a script says so
    Lift = 0x40,
    /// stands still, but what is on it goes along
    Belt = 0x100,
}

pub fn platform(w: &mut World, o: Object, does: Platform) {
    platform::step(w, o, does);
}

#[cfg(test)]
mod tests {
    use super::super::maths::Point;
    use super::super::script::tests::Nothing;
    use super::*;
    use crate::Sim;

    #[test]
    fn the_sky_goes_along_with_the_eye() {
        let o = Object(0x10_0000);
        let mut m = Mem::default();
        m.add(0x4b_0000, vec![0; 0x4000]);
        m.add(o.0, vec![0; 0x1000]);
        super::super::object::set_point(&mut m, 0x4b_38c0, Point::new(10, 20, 30));
        o.set_parts_address(&mut m, 0x10_0800);
        o.set_shape_address(&mut m, o.0 + shape::OWN);
        o.set_value(&mut m, -5);
        backdrop(&mut World { m: &mut m, sim: &Sim {}, out: &mut Nothing::default() }, o);
        assert_eq!(o.at(&m), Point::new(10, 15, 30));
        assert_eq!(super::super::object::point(&m, o.0 + 0x94), Point::new(10, 15, 30));
    }
}
