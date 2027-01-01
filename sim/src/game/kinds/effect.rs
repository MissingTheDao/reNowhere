//! A short effect drawn as a flat picture: smoke, a splash, stars. It goes through the pictures of its sheet, and its triggers say what happens
//! meanwhile, mostly that it goes after the last one.
use super::super::flat_animation::{begin_row, lower_by_half, next_in_row, show, Picture, PLACED_BY_MIDDLE};
use super::super::maths::Short;
use super::super::moving::place_block;
use super::super::object::{shape, view, Object};
use super::super::pose::{kind, Block};
use super::super::script::{self, Script};
use super::super::{sounds, World};
use super::{go, playing, set_up, take_only_part};
use crate::mem::Mem;

/// Steps a picture stays.
const PACE: u8 = 2;

view! {
    /// One of a thing's triggers.
    Trigger {
        next_address, set_next_address: u32 at 0x00;
        does, set_does: u32 at 0x18;
        sound, set_sound: i16 at 0x1c;
    }
}

impl Trigger {
    /// Bits of `does`.
    const SOUND_AT_FIRST: u32 = 0x200;
    const SOUND_STOPS: u32 = 0x400;
    const GOES_AT_LAST: u32 = 0x1_0000;

    fn all(m: &Mem, o: Object) -> impl Iterator<Item = Trigger> + '_ {
        let some = |a: u32| (a != 0).then_some(Trigger(a));
        std::iter::successors(some(o.triggers_address(m)), move |t| some(t.next_address(m)))
    }

    fn script(self) -> Script {
        Script(self.0 + 0x10)
    }
}

pub fn step(w: &mut World, o: Object) {
    let p = playing(o);
    if o.parts_address(w.m) == 0 {
        begin(w.m, o);
        show_now(w.m, o);
    }
    if next_in_row(w.m, p) {
        let first = p.skeleton(w.m);
        if p.picture(w.m) == 0 {
            p.set_stream(w.m, first);
        }
        show_now(w.m, o);
    }
    let ticks = p.ticks(w.m).wrapping_sub(1);
    p.set_ticks(w.m, ticks);

    // Only the first trigger whose condition holds counts.
    let triggers: Vec<Trigger> = Trigger::all(w.m, o).collect();
    let Some(t) = triggers.into_iter().find(|t| script::holds(w, o, t.script())) else { return };
    script::run(w, o, t.script());
    let (does, sound) = (t.does(w.m), t.sound(w.m));
    if does & Trigger::SOUND_AT_FIRST != 0 && p.ticks(w.m) == 0 && p.picture(w.m) == 0 {
        sounds::start(w, Some(o), sound);
    }
    if does & Trigger::SOUND_STOPS != 0 {
        sounds::stop(w, o, sound);
    }
    if does & Trigger::GOES_AT_LAST != 0 && p.ticks(w.m) == 0 && p.picture(w.m) >= p.last(w.m) {
        go(w.m, o);
    }
}

fn show_now(m: &mut Mem, o: Object) {
    let picture = Picture::of_row(m, playing(o));
    show(m, o, playing(o), picture);
}

fn begin(m: &mut Mem, o: Object) {
    let p = playing(o);
    set_up(m, o);
    take_only_part(m, o).set_kind(m, kind::FLAT_PICTURE);
    let block = Block::of(o);
    block.set_shape_address(m, o.0 + shape::OWN);
    block.set_hangs_on(m, 0);
    block.set_last(m, 0);
    begin_row(m, o, p);
    p.set_picture(m, 0);
    p.set_pace(m, PACE);
    p.set_ticks(m, PACE);
    let first = Picture::of_row(m, p);
    fit_box(m, o, first);
    place_block(m, block.0);
}

/// A box around the picture. Unlike that of an animated picture it does not go by the size of the thing.
fn fit_box(m: &mut Mem, o: Object, picture: Picture) {
    let (half, height) = ((picture.width(m) >> 1) as i16, picture.height(m) as i16);
    o.set_box_low(m, Short::new(-half, 0, -half));
    o.set_box_high(m, Short::new(half, height.wrapping_neg(), half));
    if o.traits_2(m) & PLACED_BY_MIDDLE != 0 {
        lower_by_half(m, o, picture);
    }
    o.set_width(m, half as u16);
    let margin = o.margin(m) as i32;
    o.set_reach_square(m, (half as i32 * half as i32 + margin * margin) as u32);
}
