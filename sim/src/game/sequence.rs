//! A thing's states and the moves that belong to them, as the level's data lists them.
use super::camera;
use super::maths::Point;
use super::moving::{place_block, put_down};
use super::object::{shape, state, Object};
use crate::mem::Mem;

/// The first record of a list with this number at its fifth byte.
pub(super) fn find(m: &Mem, first: u32, number: u16) -> u32 {
    let mut r = first;
    while r != 0 && m.u16(r + 4) != number {
        r = m.u32(r);
    }
    r
}

/// Changes to another state. The running animation goes on if the new move allows it and shows the same one.
pub fn change_state(m: &mut Mem, o: Object, number: u16) {
    let old = o.sequence_address(m);
    let old_animation = if old == 0 { 0 } else { m.u16(old + 6) };
    let record = find(m, o.states_address(m), number);
    let new = o.moves_address(m) + m.u16(record + 6) as u32;
    o.set_state_record(m, record);
    o.set_sequence_address(m, new);
    o.change_state(m, 0x600_0209, 0);
    let goes_on = m.u8(new + 8) & 0x40 != 0 && m.u16(new + 6) == old_animation;
    if !goes_on {
        m.set_u32(o.0 + 0x158, 0);
        m.set_u16(o.0 + 0x146, 0);
        m.set_u8(o.0 + 0x14c, 0);
        o.set_asked(m, 0);
        m.set_u32(o.0 + 0x15c, 0);
    }
}

/// Lets go what `from` carries. It lands beside `from`, in the room of `room_of` and with the angles of `like`.
pub fn let_go(m: &mut Mem, from: Object, room_of: Object, like: Object) -> Option<Object> {
    const ON_THE_WAY: u32 = 0x800;
    const LET_GO: u32 = 0x1000;
    let carried = Object(from.carries_address(m));
    if carried.0 == 0 {
        return None;
    }
    carried.set_shape_parent(m, 0);
    carried.set_shape_address(m, carried.0 + shape::OWN);
    carried.change_state(m, ON_THE_WAY, LET_GO);
    let (room, angles) = (room_of.room(m), like.angles(m));
    carried.set_room(m, room);
    carried.set_angles(m, angles);
    carried.set_carried_by_address(m, 0);
    from.set_carries_address(m, 0);
    place_block(m, carried.0 + 0x7c);
    put_down(m, from, carried);
    Some(carried)
}

/// Makes Bugs do something because of `by`: state, move and trigger with this number, and he lets go what he carries.
pub fn make_player(m: &mut Mem, by: Object, number: u16) {
    const DOES_NOT_LISTEN: u32 = 0x100_0000;
    const HANGS_ON_HIM: i16 = 0x22;
    let p = Object::player(m);
    if p.is(m, DOES_NOT_LISTEN) {
        return;
    }
    let state_record = find(m, p.states_address(m), number);
    let sequence = find(m, p.moves_address(m), m.u16(state_record + 6));
    let trigger = find(m, p.triggers_address(m), m.u16(sequence + 10));
    p.set_asked(m, number);
    p.set_state_record(m, state_record);
    p.set_sequence_address(m, sequence);
    p.set_trigger_record(m, trigger);
    m.set_u32(p.0 + 0x158, 0);
    p.set_grip_part(m, 0);
    if m.u32(sequence + 0x10) & 0x800 != 0 {
        p.change_state(m, state::JUMPS | 8 | state::FALLS, 0);
    }
    p.set_asked_step(m, 0);
    m.set_i16(p.0 + 0xe0, 0);
    let carried = Object(p.carries_address(m));
    if carried.0 != 0 && carried.kind(m) != HANGS_ON_HIM {
        let_go(m, p, by, p);
    }
    m.set_u16(0x4b3c20, 0xffff);
}

/// Puts Bugs somewhere else, off everything he rode on, with the camera behind him.
pub fn put_player(m: &mut Mem, place: Point) {
    let p = Object::player(m);
    let carrier = Object(p.carried_by_address(m));
    if carrier.0 != 0 {
        p.set_shape_parent(m, 0);
        p.set_shape_address(m, p.0 + shape::OWN);
        carrier.set_carries_address(m, 0);
        p.set_carried_by_address(m, 0);
        p.change_state(m, 0x14, 0);
    }
    p.set_at(m, place);
    let flags = m.u32(0x4b3940);
    if flags & 0x304 == 0 && (m.u8(m.u32(0x52fd00) + 0x10076) as i8) < 1 {
        camera::jump_to(m, place);
    }
    let flags = m.u32(0x4b3940) & !4;
    m.set_u32(0x4b3940, flags);
    let drawing = m.i32(0x4b3748) | 1;
    m.set_i32(0x4b3748, drawing);
    m.set_u16(0x4b3c20, 0xffff);
}
