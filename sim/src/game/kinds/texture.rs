//! A texture of the level that changes: water, lights, a screen. The thing itself is not seen; it only goes through the pictures of its sheet and
//! puts each in the place of the texture.
use super::super::flat_animation::{begin_row, change_texture, next_in_row, Picture};
use super::super::object::Object;
use super::super::pose::kind;
use super::{playing, set_up, take_only_part};
use crate::mem::Mem;

pub fn step(m: &mut Mem, o: Object) {
    /// bit of `Object::status`
    const IN_LEVEL: u32 = 2;
    let p = playing(o);
    if o.parts_address(m) == 0 {
        begin(m, o);
        show_now(m, o);
    }
    if next_in_row(m, p) {
        show_now(m, o);
    }
    let ticks = p.ticks(m).wrapping_sub(1);
    p.set_ticks(m, ticks);
    let status = o.status(m) | IN_LEVEL;
    o.set_status(m, status);
}

/// It needs no box, so the level's data has its first picture and the time of each there.
fn begin(m: &mut Mem, o: Object) {
    /// whatever else the level says it is good for does not count
    const ONLY_TRAIT: u32 = 1;
    let p = playing(o);
    set_up(m, o);
    take_only_part(m, o).set_kind(m, kind::TEXTURE_CHANGE);
    o.set_traits(m, ONLY_TRAIT);
    begin_row(m, o, p);
    let (first, time) = (o.box_high(m).x as u16, o.box_high(m).z as u8);
    p.set_picture(m, first);
    p.set_pace(m, time);
    p.set_ticks(m, time);
}

fn show_now(m: &mut Mem, o: Object) {
    let picture = Picture::of_row(m, playing(o));
    change_texture(m, o, playing(o), picture);
}
