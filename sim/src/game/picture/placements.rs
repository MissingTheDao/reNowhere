//! Before a picture its things are gone through once: every part gets its place in front of the camera, and the parts that are lights
//! point the light. A step without a picture only needs the parts that are the camera.
use super::super::maths::{Placement, Point, Short, Turn, ONE};
use super::super::object::{point, set_placement, set_point, set_short, short, view, Object};
use super::super::pose::{kind, Block, Limb};
use super::super::World;
use super::placing::{in_level, seen_into};
use super::things::Part;
use crate::mem::Mem;

/// The number of this picture. A block that carries it is done, and one that has moved carries 0.
const STAMP: u32 = 0x7c6248;
/// The thing the rooms belong to.
const ROOMS: u32 = 0x4b39b4;
/// The directions of the three lights, three short numbers each.
const LIGHTS: u32 = 0x52fd20;
const DIRECTION_SIZE: u32 = 6;

view! {
    /// The lights of one room. The thing with the rooms has them where other things have their states.
    RoomLights {
        next_address, set_next_address: u32 at 0x00;
        room, set_room: i32 at 0x04;
    }
}

impl RoomLights {
    const DIRECTIONS: u32 = 0x20;

    fn of(m: &Mem, room: i16) -> Option<RoomLights> {
        let some = |a: u32| (a != 0).then_some(RoomLights(a));
        let first = some(Object(m.u32(ROOMS)).states_address(m));
        std::iter::successors(first, |l| some(l.next_address(m))).find(|l| l.room(m) == room as i32)
    }
}

/// Makes a block that turns and moves nothing. `hangs_on`: 0 for the level itself.
pub fn clear_block(m: &mut Mem, block: Block, hangs_on: u32) {
    let nothing = Placement { turn: Turn::NONE, at: Point::default() };
    block.set_stamp(m, 0);
    set_placement(m, block.placement_address(), &nothing);
    set_placement(m, block.0 + 0x24, &nothing);
    block.set_hangs_on(m, hangs_on);
    block.set_last(m, 0);
}

/// Places all parts of the things in the list.
///
/// The clock gives the picture its number. Two pictures within one of its ticks have the same number, and then a part that hangs on one that has
/// moved stays where it was, as in the original.
pub fn place_all(w: &mut World, list: u32) {
    const NO_ROOM: i16 = -1;
    let number = w.out.ticks(w.m);
    w.m.set_u32(STAMP, number);
    let mut lit_for = NO_ROOM;
    let mut next = (list != 0).then_some(Object(list));
    while let Some(o) = next {
        let room = o.room(w.m);
        if room != lit_for {
            lit_for = room;
            // A room without lights of its own keeps those of the last one.
            if let Some(lights) = RoomLights::of(w.m, room) {
                w.m.move_bytes(LIGHTS, lights.0 + RoomLights::DIRECTIONS, 3 * DIRECTION_SIZE);
            }
        }
        for limb in limbs(w.m, o) {
            let k = limb.kind(w.m);
            if k & (kind::SOLID | kind::SHAPE) != 0 {
                place(w.m, limb, k & kind::HIDDEN != 0);
            } else if let Some(light) = kind::LIGHTS.iter().position(|bit| k & bit != 0) {
                point_light(w.m, limb, light as u32);
                if light == 2 {
                    // Only the last of the three makes the next thing ask for the lights of its room again.
                    lit_for = NO_ROOM;
                }
            }
        }
        next = o.next(w.m);
    }
}

fn limbs(m: &Mem, o: Object) -> Vec<Limb> {
    Limb::all(m, o).collect()
}

/// Works out where the camera sees a part. One that has shrunk to nothing is not shown either.
fn place(m: &mut Mem, limb: Limb, is_hidden: bool) {
    let block = limb.block_address(m);
    let is_shown = if is_hidden {
        // Others can hang on it.
        in_level(m, block);
        false
    } else {
        seen_into(m, block, limb.0 + Part::SEEN)
    };
    if is_shown {
        // Two bytes nobody uses: here the original leaves what was on its stack, and the port 0 since its first version.
        m.set_u16(limb.0 + Part::SEEN + 0x12, 0);
    }
    Part(limb.0).set_is_shown(m, is_shown as u8);
}

/// Turns one of the lights the way the part points. What the part hangs on does not count.
fn point_light(m: &mut Mem, limb: Limb, light: u32) {
    const ANGLES: u32 = 0x10;
    let shape = limb.block(m).shape_address(m);
    let turn = Turn::z_y_x(short(m, shape + ANGLES));
    set_short(m, LIGHTS + DIRECTION_SIZE * light, turn.short(Short::new(0, 0, -ONE)));
}

/// A step without a picture: if a part of a thing is the camera, the eye and the place it looks at go along with it, because the step
/// asks them, too. The number of the last picture still counts here.
pub fn follow_cameras(m: &mut Mem, list: u32) {
    const IS_CAMERA: u16 = 0x40;
    /// the second byte of the camera's marks: a scene holds the camera
    const HELD: u32 = 0x4b3941;
    const EYE: u32 = 0x4b38c0;
    const LOOK: u32 = 0x4b38cc;
    const AHEAD: Point = Point::new(0, 0, 1000);
    let mut next = (list != 0).then_some(Object(list));
    while let Some(o) = next {
        for limb in limbs(m, o) {
            if limb.kind(m) & (kind::HIDDEN | IS_CAMERA) != IS_CAMERA {
                continue;
            }
            let held = m.u8(HELD) | 1;
            m.set_u8(HELD, held);
            let block = limb.block_address(m);
            let place = in_level(m, block);
            set_point(m, EYE, place.at);
            set_point(m, LOOK, place.turn.point(AHEAD).plus(place.at));
        }
        next = o.next(m);
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::script::tests::Nothing;
    use super::*;
    use crate::Sim;

    const THING: Object = Object(0x10_0000);
    const PART: Limb = Limb(0x10_0200);
    const BLOCK: Block = Block(0x10_0300);
    const SHAPE: u32 = 0x10_0400;

    /// A thing in room 5 with one part of the given kind, 200 to the right of the level's middle.
    fn memory(kind: u16) -> Mem {
        let mut m = Mem::default();
        for a in [0x4b2000, 0x4b3000, 0x4ef000, 0x52f000, 0x7c6000, THING.0] {
            m.add(a, vec![0; 0x1000]);
        }
        m.set_u32(ROOMS, THING.0);
        THING.set_room(&mut m, 5);
        THING.set_parts_address(&mut m, PART.0);
        PART.set_kind(&mut m, kind);
        PART.set_block_address(&mut m, BLOCK.0);
        clear_block(&mut m, BLOCK, 0);
        BLOCK.set_place(&mut m, Point::new(200, 0, 0));
        BLOCK.set_shape_address(&mut m, SHAPE);
        for i in 0..3 {
            m.set_i16(0x4efae0 + 8 * i, ONE);
        }
        // The next picture is number 0; a block that is to be done must not carry it.
        BLOCK.set_stamp(&mut m, 1);
        m
    }

    fn placed(m: &mut Mem) {
        place_all(&mut World { m, sim: &Sim {}, out: &mut Nothing::default() }, THING.0);
    }

    #[test]
    fn a_hidden_part_is_placed_but_not_shown() {
        for hidden in [false, true] {
            let mut m = memory(kind::SHAPE | if hidden { kind::HIDDEN } else { 0 });
            placed(&mut m);
            assert_eq!(Part(PART.0).is_shown(&m) == 0, hidden);
            assert_eq!(point(&m, BLOCK.0 + 0x24 + 0x14).x, 200);
            assert_eq!(point(&m, PART.0 + Part::SEEN + 0x14).x, if hidden { 0 } else { 200 });
        }
    }

    #[test]
    fn a_room_brings_its_lights_and_a_part_can_turn_one() {
        let mut m = memory(kind::LIGHTS[1]);
        let lights = RoomLights(0x10_0500);
        THING.set_states_address(&mut m, lights.0);
        lights.set_room(&mut m, 5);
        for i in 0..9u32 {
            m.set_i16(lights.0 + RoomLights::DIRECTIONS + 2 * i, 7);
        }
        placed(&mut m);
        let light = |i: u32| short(&m, LIGHTS + 6 * i);
        assert_eq!([light(0), light(1), light(2)], [Short::new(7, 7, 7), Short::new(0, 0, -ONE), Short::new(7, 7, 7)]);
    }

    #[test]
    fn a_part_can_be_the_camera() {
        for (kind, eye) in [(0x40, 200), (0x40 | kind::HIDDEN, 0), (kind::SHAPE, 0)] {
            let mut m = memory(kind);
            follow_cameras(&mut m, THING.0);
            assert_eq!((point(&m, 0x4b38c0).x, point(&m, 0x4b38cc).z), (eye, 5 * eye));
            assert_eq!(m.u8(0x4b3941), (eye != 0) as u8);
        }
    }
}
