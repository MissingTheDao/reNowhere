//! The things in a picture: the models part by part, flat pictures that stand for things, and the counters in front of everything.
use super::super::camera;
use super::super::maths::Point;
use super::super::moving::place_of_part;
use super::super::object::{view, Object};
use super::super::{better, World};
use super::eye::{self, distance, Eye};
use super::faces::{format, make, Window, LEVEL, NEXT};
use super::owner::{self, Maker};
use super::placing::in_level;
use super::rooms::{draw_rooms, reset_colours, How};
use super::{fade, flat, shadows, strays};
use crate::mem::Mem;
use crate::otlog::Source;

view! {
    /// The space the passes of a picture share: the thing being drawn and how.
    Pass {
        begin, set_begin: u32 at 0x18;
        middle, set_middle: u32 at 0x1c;
        end, set_end: u32 at 0x20;
        counts, set_counts: u32 at 0x24;
        counts_2, set_counts_2: u32 at 0x28;
        first_face, set_first_face: u32 at 0x2c;
        last_face, set_last_face: u32 at 0x30;
        object, set_object: u32 at 0x34;
    }
}

view! {
    /// A part of a thing's body.
    Part {
        next_address, set_next_address: u32 at 0x00;
        kind, set_kind: u16 at 0x08;
        look, set_look: u32 at 0x0c;
        block, set_block: u32 at 0x10;
        is_shown, set_is_shown: u8 at 0xb4;
    }
}

/// Bits of `Part::kind`.
mod kind {
    pub const MODEL: u16 = 0x06;
    pub const PICTURE: u16 = 0x11;
    pub const IN_FRONT: u16 = 0x10;
    pub const TEXTURE_CHANGE: u16 = 0x20;
    pub const CAMERA: u16 = 0x40;
    pub const NOT_A_PICTURE: u16 = 0x8000;
}

impl Part {
    /// Where the current placement of a part lies in it.
    pub const SEEN: u32 = 0x94;

    fn all(m: &Mem, first: u32) -> impl Iterator<Item = Part> + '_ {
        let some = |a: u32| (a != 0).then_some(Part(a));
        std::iter::successors(some(first), move |p| some(p.next_address(m)))
    }

    fn list(m: &Mem, o: Object) -> Vec<Part> {
        Part::all(m, o.parts_address(m)).collect()
    }

    fn is_model(self, m: &Mem) -> bool {
        self.kind(m) & kind::MODEL != 0
    }
}

const PASS: u32 = 0x4efac0;
/// Bits of `Object::status`.
const IN_PICTURE: u32 = 2;
/// Bits of `Object::traits` and `traits_2` the drawing asks.
const LIT_ALL_OVER: u32 = 0x40;
const FAR_THING: u32 = 0x200_0000;
const WITHOUT_FOG: u32 = 0x2000_0000;

const DISPLAY: i16 = 7;
const BACKDROP: i16 = 9;
const PLAYER: i16 = 1;

/// The distance that is never reached.
const ENDLESS: u16 = 0x3fff;

pub fn pass(m: &Mem) -> Pass {
    Pass(m.u32(PASS))
}

pub fn how(p: Pass) -> How {
    How(p.0 + 4)
}

impl Pass {
    /// Takes over the lists of this half of a double step.
    pub fn load_lists(self, m: &mut Mem) {
        let half = m.i16(0x4b2368) as i32 as u32;
        for (at, list) in [(0x18, 0x4b3664u32), (0x1c, 0x4b36a4), (0x20, 0x4b36e4)] {
            let v = m.u32(list.wrapping_add(half.wrapping_mul(20)));
            m.set_u32(self.0 + at, v);
        }
    }
}

/// Makes the faces of one part of a model. Its corners are done, its placement is the current one. `offset`: how much nearer it counts in
/// the PlayStation's order; `farthest`: by its farthest corner. Gives the end of the faces, 0 for unknown data.
pub fn draw_part(w: &mut World, part: Part, at: u32, how: How, offset: i32, farthest: bool) -> u32 {
    let fours = how.distance(w.m);
    distance::change_to(w.m, fours);
    owner::faces(at, Source::Mesh, offset, farthest);
    Eye::of_current(w.m);
    let window = Window::load(w.m);
    let second = how.second_offset(w.m) as i32 * 4;
    window.store(w.m, second as f32);
    let mesh = w.m.u32(part.0 + 0x14);
    if mesh == 0 {
        return at;
    }
    let mut next = at;
    let (mut run, mut left) = (w.m.u32(mesh + 0x10), w.m.i32(mesh + 0x14));
    while left != 0 {
        let count = w.m.u16(run);
        let kind = w.m.u8(run + 3);
        let size = if kind == 0x64 {
            assert!(count != 0, "an empty entry in a part's data has no end");
            8
        } else {
            let Some(f) = format(kind) else { return 0 };
            next = make(w, &window, run, count, &f, next);
            f.size
        };
        run += 2 * size * count as u32;
        left -= count as i32;
    }
    next
}

/// Makes the faces of all shown parts of a thing.
pub fn draw_model(w: &mut World, o: Object, first: u32, how: How) {
    const OWN_DISTANCE: u8 = 2;
    let usual = w.m.u16(0x4b38a0);
    let nearest = w.m.u16(0x4b3728);
    how.set_own_distance(w.m, nearest);
    let own = if w.m.u8(o.0 + 0x3c) & OWN_DISTANCE == 0 { usual } else { w.m.u16(o.0 + 0x3e) };
    how.set_distance(w.m, own);
    let is_far = o.traits_2(w.m) & FAR_THING != 0;
    if is_far {
        let offset = w.m.i16(o.0 + 0x28);
        how.set_offset(w.m, offset);
        how.set_distance(w.m, own.min(usual));
        if o.kind(w.m) == BACKDROP || o.traits_2(w.m) & WITHOUT_FOG != 0 {
            w.m.set_u8(0x4b3448, 1);
            how.set_own_distance(w.m, ENDLESS);
            how.set_distance(w.m, ENDLESS);
        }
    }
    let offset = if is_far { how.offset(w.m) } else { how.second_offset(w.m) } as i32 - owner::PLAYSTATION_OFFSET;
    let parts: Vec<Part> = Part::all(w.m, first).collect();
    for part in parts {
        if !part.is_model(w.m) || part.is_shown(w.m) == 0 {
            continue;
        }
        light(w.m, o, part);
        if is_far {
            reset_colours(w.m);
        }
        let at = w.m.u32(NEXT);
        let end = draw_part(w, part, at, how, offset, is_far);
        w.m.set_u32(NEXT, end);
    }
}

fn light(m: &mut Mem, o: Object, part: Part) {
    let look = if o.traits(m) & LIT_ALL_OVER == 0 { 0 } else { 0x4000_0000 };
    part.set_look(m, look);
}

/// The place of a thing in the PlayStation's order: its own offset, half of it for what hangs on another thing or is in another room.
fn offset_of(m: &Mem, o: Object) -> i16 {
    const HANGS: u32 = 0x10;
    let own = m.i16(o.0 + 0x28);
    let player = Object::player(m);
    if player.0 != 0 && o.room(m) != player.room(m) || m.i32(0x4b2474) != 0 {
        own >> 1
    } else if o.is(m, HANGS) {
        m.i16(o.carried_by_address(m) + 0x28).wrapping_add(own >> 1)
    } else {
        own
    }
}

/// Draws the level: the bars and the darkness of a scene, all things of the list and, at its place in it, the rooms.
pub fn draw_level(w: &mut World, list: u32) {
    let p = pass(w.m);
    let how = how(p);
    w.m.set_i32(0x7bd96c, 0);
    w.m.set_i32(LEVEL, 1);
    fade::step(w.m);
    w.m.set_u16(0x4b2158, 0);
    w.m.set_u16(0x4b3230, 0);
    w.m.set_u8(0x4b3448, 0);
    w.m.set_i16(shadows::COUNT, 0);
    eye::set_shift(w.m, 0.0, 0.0, 0.0);
    let (first, last) = (w.m.u32(0x4b3450), w.m.u32(0x4b372c));
    p.set_first_face(w.m, first);
    p.set_last_face(w.m, last);
    p.set_counts(w.m, 0x4b2158);
    p.set_counts_2(w.m, 0x4b3230);
    p.load_lists(w.m);
    p.set_object(w.m, list);
    camera::release(w.m);
    fade::draw_bars(w, p);
    fade::draw_darkness(w);
    if w.m.u8(0x4b226c) == 0 {
        let darkness = w.m.i16(fade::DARKNESS);
        how.set_fade(w.m, darkness);
    } else {
        // The pause: the picture behind the menu is darker.
        let at = w.m.u32(NEXT);
        let end = crate::kinds::indirect(w.m, w.sim, w.out, fade::DARKEN_FOR_PAUSE, &[at]);
        w.m.set_u32(NEXT, end);
    }

    let mut next = (list != 0).then_some(Object(list));
    while let Some(o) = next {
        p.set_object(w.m, o.0);
        if o.status(w.m) & IN_PICTURE != 0 {
            if o.kind(w.m) == DISPLAY {
                for (at, from) in [(0x10, 0x4b3728), (0x12, 0x4b38a0), (0x14, 0x4b237c), (0x16, 0x4b3a9c)] {
                    let v = w.m.u16(from);
                    w.m.set_u16(p.0 + at, v);
                }
                how.set_offset(w.m, 0);
                let offset = w.m.i16(o.0 + 0x28);
                how.set_second_offset(w.m, offset);
                let camera_part = o.parts_address(w.m);
                draw_rooms(w, camera_part, how, o);
            } else {
                draw_thing(w, p, o);
            }
        }
        next = o.next(w.m);
    }
    p.set_object(w.m, 0);
    w.m.set_i32(0x7bd96c, 0);
}

/// One thing of the level: its model, its pictures, and what its parts do to the camera and to textures.
fn draw_thing(w: &mut World, p: Pass, o: Object) {
    let how = how(p);
    let offset = offset_of(w.m, o);
    how.set_second_offset(w.m, offset);
    if w.m.u16(o.0 + 0x3a) != 0 {
        shadows::note(w.m, o);
    }
    eye::begin_part(w.m);
    let mut has_corners = false;
    for part in Part::list(w.m, o) {
        let k = part.kind(w.m);
        if k & kind::MODEL != 0 {
            if part.is_shown(w.m) == 0 {
                eye::skip_part_corners(w.m, part.0);
                continue;
            }
            light(w.m, o, part);
            reset_colours(w.m);
            // Bugs' see-through faces come after those of the level.
            let level = if o.kind(w.m) == PLAYER { 2 } else { 1 };
            w.m.set_i32(LEVEL, level);
            eye::set_current(w.m, part.0 + Part::SEEN);
            let count = owner::corners(w.m, w.out, Maker::Thing(o), part.0, |m| eye::part_corners(m, part.0));
            // The original keeps the number in a byte: a part of 256 corners counts as none.
            has_corners = count as u8 != 0;
        } else if k & kind::PICTURE != 0 && k & kind::NOT_A_PICTURE == 0 {
            draw_picture_of(w, p, o, part);
        } else if k & kind::TEXTURE_CHANGE != 0 {
            const ROW_OF: u32 = 0x4e5e80;
            let (number, row) = (w.m.i16(part.0 + 0x14), w.m.u16(part.0 + 0x12));
            w.m.set_u32(ROW_OF.wrapping_add((number as i32 as u32).wrapping_mul(4)), row as u32);
        } else if k & kind::CAMERA != 0 && o.has_box(w.m) {
            look_from(w.m, o, part);
        }
    }
    if has_corners {
        how.set_step(w.m, 1);
        how.set_most(w.m, 1);
        how.set_level(w.m, 0);
        let first = o.parts_address(w.m);
        let is_stray = strays::is_stray(w.m, o);
        if is_stray {
            distance::begin_plain(w.m);
        }
        draw_model(w, o, first, how);
        if is_stray {
            distance::end_plain(w.m);
        }
    }
}

/// A part that is the camera: a scene shows what it sees.
fn look_from(m: &mut Mem, o: Object, part: Part) {
    const LEADS_CAMERA: u32 = 0x1000;
    const HOLDS_CAMERA: u32 = 0x100;
    const CAMERA_STAYS: u32 = 0x1000_0000;
    let s = o.state_2(m) | LEADS_CAMERA;
    o.set_state_2(m, s);
    let block = part.block(m);
    let place = in_level(m, block);
    camera::look_through(m, &place, o.traits_2(m) & HOLDS_CAMERA != 0, o.traits_2(m) & CAMERA_STAYS != 0);
}

/// A thing that is only a flat picture, turned to the camera.
fn draw_picture_of(w: &mut World, p: Pass, o: Object, part: Part) {
    const GREY: u32 = 0x80_8080;
    let how = how(p);
    let in_front = part.kind(w.m) & kind::IN_FRONT != 0;
    let colour = if in_front {
        how.set_offset(w.m, 0);
        if w.m.u8(fade::WHAT) == 0 {
            GREY
        } else {
            (0x80 - (w.m.i16(0x4b3446) as i32 >> 5)).wrapping_mul(0x1_0101) as u32
        }
    } else {
        if o.shape_parent(w.m) != 0 {
            let at = place_of_part(w.m, o.0 + 0x7c);
            o.set_at(w.m, at);
        }
        place_picture(w.m, o);
        let key = (o.scale(w.m).z >> 2) as i16;
        let key = key.wrapping_sub(how.second_offset(w.m));
        how.set_offset(w.m, key);
        GREY
    };
    if o.status(w.m) & IN_PICTURE != 0 && colour != 0 {
        let key = if in_front { 0 } else { how.offset(w.m) as i32 + owner::PLAYSTATION_OFFSET };
        let at = w.m.u32(NEXT);
        owner::flat_face(at, key);
        // Water and the like: drawn after everything else that is see-through.
        let last = o.kind(w.m) == 0x15;
        let depth = if in_front { -2 - w.m.i32(0x4efb3c) } else { o.scale(w.m).z.wrapping_neg() };
        draw_flat(w, o, part, depth, last);
    }
}

fn draw_flat(w: &mut World, o: Object, part: Part, depth: i32, last: bool) {
    let first = w.m.u32(owner::CORNER_COUNT);
    flat::draw(w, part.0 + 0x0c, depth, last);
    let end = w.m.u32(owner::CORNER_COUNT);
    owner::tell(w.m, w.out, Maker::Sprite(o), part.0, first, end);
}

/// Works out where the picture of a thing lies on the screen and how large it is. A thing too near leaves the picture.
fn place_picture(m: &mut Mem, o: Object) {
    const LEVEL_TURN: u32 = 0x52fce0;
    const NEAREST_PICTURE: i32 = 150;
    const NEARER: i32 = 50;
    const MIDDLE_AT_PLACE: u32 = 0x800_0000;
    let turn = super::super::object::turn(m, LEVEL_TURN);
    let from = super::super::object::point(m, LEVEL_TURN + 0x14);
    let seen = turn.long(o.at(m).short()).plus(from);
    if seen.z < NEAREST_PICTURE {
        let s = o.state_2(m) | 0x100;
        o.set_state_2(m, s);
        let s = o.status(m) & !IN_PICTURE;
        o.set_status(m, s);
        return;
    }
    let on_screen = screen_place(m, seen);
    let large = (0x19_0000 / (seen.z | 1) as i64) as i32;
    let scaled = |n: i16, scale: i32| ((n as i32 * 2).wrapping_mul(large) >> 12).wrapping_mul(scale) >> 12;
    let scale = o.scale(m);
    let (low, high) = (o.box_low(m), o.box_high(m));
    let right = (scaled(high.x, scale.x) as i16).wrapping_add(on_screen.0);
    let left = (scaled(low.x, scale.x) as i16).wrapping_add(on_screen.0);
    let squeeze = m.i16(0x4efb5c) as f64 * (1.0 / 4096.0);
    let height = (scaled(high.y, scale.y) as f64 * squeeze).trunc() as i64 as i16;
    let (top, bottom) = if o.traits_2(m) & MIDDLE_AT_PLACE == 0 {
        (on_screen.1.wrapping_add(height), on_screen.1)
    } else {
        let half = height >> 1;
        (half.wrapping_add(on_screen.1), on_screen.1.wrapping_sub(height.wrapping_sub(half)))
    };
    // Always the first part of the thing, whichever part is being drawn.
    let a = o.parts_address(m) + 0x0c;
    for (at, v) in [(0x00, left), (0x02, top), (0x08, right), (0x0a, top), (0x10, left), (0x12, bottom), (0x18, right), (0x1a, bottom)] {
        m.set_i16(a + at, v);
    }
    let depth = (seen.z - NEARER).max(0);
    m.set_i32(o.0 + 0xd4, depth);
    let s = o.status(m) | IN_PICTURE;
    o.set_status(m, s);
}

/// The place on the 4:3 screen of the flat pictures.
fn screen_place(m: &Mem, seen: Point) -> (i16, i16) {
    let z = if seen.z < 0 { seen.z.wrapping_neg() } else { seen.z.wrapping_add(1) };
    let part = |n: i32| (n.wrapping_mul(m.i32(0x4efb30)) / z).clamp(i16::MIN as i32, i16::MAX as i32) as i16;
    (part(seen.x), part(seen.y))
}

/// Draws the counters: things with models that stand still in front of the picture.
pub fn draw_counters(w: &mut World, list: u32, tilted: bool) {
    /// turn on their own axis at a fixed distance
    const FIXED_DISTANCE: u16 = 0x1ee;
    const ENERGY_BAR: u16 = 0x1ec;
    const NEARER_THAN_OTHERS: u16 = 0x1ed;
    if tilted {
        // Modern: as on the PlayStation, where they do not face the player quite straight.
        crate::mem::ps1_hud_tilt(w.m, list, true);
    }
    let p = pass(w.m);
    let how = how(p);
    p.load_lists(w.m);
    how.set_fade(w.m, 0);
    how.set_distance(w.m, ENDLESS);
    let mut at = list;
    while at != 0 {
        let o = Object(at);
        p.set_object(w.m, at);
        if o.status(w.m) & IN_PICTURE != 0 {
            let mut has_model = false;
            eye::begin_part(w.m);
            w.m.set_f32(0x4efb74, 0.0);
            w.m.set_u8(0x4efb78, 1);
            how.set_second_offset(w.m, 0);
            for part in Part::list(w.m, o) {
                if !part.is_model(w.m) {
                    continue;
                }
                has_model = true;
                let id = o.id(w.m);
                if id == ENERGY_BAR {
                    crate::kinds::indirect(w.m, w.sim, w.out, 0x4b1a68, &[0x4ae368]);
                    break;
                }
                let fixed = id == FIXED_DISTANCE;
                if fixed {
                    w.m.set_f32(0x4efb74, -3.0);
                }
                let size = w.m.u32(eye::PICTURE_SIZE);
                let size = (size & 0xffff, size >> 16);
                let size = better::now().wide.map_or(size, |wide| wide.counters_in(w.m, size));
                eye::set_current_flat(w.m, part.0 + Part::SEEN, size);
                owner::corners(w.m, w.out, Maker::Counter, part.0, |m| eye::part_corners(m, part.0));
                if fixed {
                    w.m.set_f32(0x4efb74, 0.0);
                    w.m.set_u8(0x4efb78, 0);
                }
            }
            if has_model {
                let offset = if o.id(w.m) == NEARER_THAN_OTHERS { 500 } else { 0x118 };
                for part in Part::list(w.m, o) {
                    if part.is_model(w.m) {
                        let at = w.m.u32(NEXT);
                        let end = draw_part(w, part, at, how, offset, false);
                        w.m.set_u32(NEXT, end);
                    }
                }
            }
        }
        at = w.m.u32(at);
    }
    p.set_object(w.m, 0);
    w.m.set_u8(0x4efb78, 0);
    if tilted {
        crate::mem::ps1_hud_tilt(w.m, list, false);
    }
}
