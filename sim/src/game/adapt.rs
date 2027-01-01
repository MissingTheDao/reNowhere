//! How generated code calls the readable functions: under the old names, with addresses instead of things. `perf/select.rs` puts a name
//! here in the place of the generated one; this file goes when no generated code is left.
//!
//! The original's functions share work space on the stack with their callers. The readable ones have their own variables; what a caller
//! still reads from that space is written here, and nothing else.
use super::contact;
use super::floor::{self, Found, Ground, Record};
use super::maths::{self, Placement, Turn};
use super::object::{placement, point, set_placement, set_point, set_short, set_turn, short, turn, Object};
use super::picture::{eye, fade, placements, placing, shadows, things, view};
use super::projecting::registers;
use super::{animation, camera, counters, moving, pool, sequence, keys, main_loop, pacing, pads, saves, sizes, step, awake, cheats, hurting, leaving, showing, ways, flat_animation, kinds, pose, thing_scripts, pause_menu, text, player, World};
use crate::gen::Enter;
use crate::mem::{dump_at, Mem};
use crate::phase_b::OutsideB;
use crate::Sim;

/// Is a function's answer a word? For the comparison with the generated twin.
pub(super) trait Raw {
    fn raw(self) -> u64;
}
impl Raw for () {
    fn raw(self) -> u64 { 0 }
}
macro_rules! raw { ($($t:ty)*) => { $(impl Raw for $t { fn raw(self) -> u64 { self as u64 } })* } }
raw!(i32 u32 u8);

/// `-> u32 as u16`: every caller cuts the answer to 16 bits, and above them the original leaves what was in the register.
macro_rules! adapters {
    ($($addr:literal $name:ident($($a:ident: $t:ty),*) $(-> $r:ty $(as $low:ty)?)? => |$w:ident| $body:expr;)*) => { $(
        #[allow(unused_variables, clippy::unused_unit)]
        pub fn $name(mem: &mut Mem, sim: &Sim, out: &mut dyn OutsideB, $($a: $t),*) $(-> $r)? {
            // The twin's own entry counts it when it runs in our place.
            crate::perf_entry!($addr, mem, out, [$($a),*], |r| (Raw::raw(r) $($(as $low)?)?) as u64, crate::gen::fns::$name::$name(mem, sim, out, $($a),*),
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

/// Two turns, each as nine fractions. Nobody in the program ever sets them, so they are 0, and nobody looks at the fractions. The readable drawing
/// leaves this out.
fn turns_nobody_sets(m: &mut Mem, to: [u32; 2]) {
    const TURNS: [u32; 2] = [0x623660, 0x6225e0];
    const TWELVE_BITS: f32 = 0.00024414;
    for (from, to) in TURNS.into_iter().zip(to) {
        for i in 0..9 {
            let part = (m.i16(from + 2 * i) as f64 * TWELVE_BITS as f64) as f32;
            m.set_f32(to + 4 * i, part);
        }
    }
}

const GROUND_FLOOR: u32 = 0x14;

fn ground(m: &Mem, a: u32) -> Ground {
    Ground {
        first: m.i16(a),
        marks: m.u16(a + 2),
        before: m.i16(a + 4),
        slope: m.i16(a + 6),
        surface: m.u16(a + 8),
        room: m.i16(a + 10),
        ceiling: m.i32(a + 0xc),
        height: m.i32(a + 0x10),
        floor: match m.u32(a + GROUND_FLOOR) {
            0 => None,
            r => Some(Found::Record(Record(r))),
        },
    }
}

/// `walk_space`: where the caller's work space for `walk` begins. Its copies of the floors lie there, and the answer can point to one.
fn set_ground(m: &mut Mem, a: u32, g: &Ground, walk_space: u32) {
    m.set_i16(a, g.first);
    m.set_u16(a + 2, g.marks);
    m.set_i16(a + 4, g.before);
    m.set_i16(a + 6, g.slope);
    m.set_u16(a + 8, g.surface);
    m.set_i16(a + 10, g.room);
    m.set_i32(a + 0xc, g.ceiling);
    m.set_i32(a + 0x10, g.height);
    let floor = match g.floor {
        None => 0,
        Some(Found::Record(r)) => r.0,
        Some(Found::Remembered(slot, r)) => {
            let copy = walk_space + 0xd0 + 0x44 * slot as u32;
            m.move_bytes(copy, r.0, 0x1c);
            copy
        }
    };
    m.set_u32(a + GROUND_FLOOR, floor);
}

fn set_turned(m: &mut Mem, a: u32, v: maths::Short) {
    set_short(m, a, v);
    // The original writes two words and has nothing for the last half.
    m.set_i16(a + 6, 0);
}

fn address(o: Option<Object>) -> i32 {
    o.map_or(0, |o| o.0 as i32)
}

fn obj(a: i32) -> Object {
    Object(a as u32)
}

/// Calls `f` with a way, a ground and the thing, and writes the first two back.
fn with_ground(m: &mut Mem, way: u32, g: u32, walk_space: u32, f: impl FnOnce(&mut Mem, &mut maths::Point, &mut Ground)) {
    let (mut w, mut now) = (point(m, way), ground(m, g));
    f(m, &mut w, &mut now);
    set_point(m, way, w);
    set_ground(m, g, &now, walk_space);
}

adapters! {
    0x407890 f_00407890(low: u32, high: u32, answer: u32) => |w| {
        // The third number of each is not in it: see `Object::can_be_touched`.
        let any = [low, high].iter().fold(0, |any, &a| any | w.m.u16(a) | w.m.u16(a + 2));
        w.m.set_u32(answer, any as u32)
    };
    0x407930 f_00407930(from: u32, to: u32) => |w| w.m.move_bytes(to, from, 3 * 6);
    0x407970 f_00407970(p: u32) -> i32 => |w| point(w.m, p).rough_length();
    0x4079e0 f_004079e0(aside: i32, ahead: i32) -> i32 => |w| maths::angle_of(aside, ahead);
    0x407a10 f_00407a10(angle: u32) -> u32 => |w| maths::cosine(angle as i32) as u32;
    0x407af0 f_00407af0(angles: u32, t: u32) -> u32 => |w| { let v = Turn::z_x_y(short(w.m, angles)); set_turn(w.m, t, &v); t };
    0x407c30 f_00407c30(angle: u32, t: i32) => |w| { let v = turn(w.m, t as u32).then_x(angle as i32); set_turn(w.m, t as u32, &v) };
    0x407da0 f_00407da0(angle: u32, t: u32) => |w| { let v = turn(w.m, t).then_y(angle as i32); set_turn(w.m, t, &v) };
    0x407f00 f_00407f00(angle: u32, t: u32) => |w| { let v = turn(w.m, t).then_z(angle as i32); set_turn(w.m, t, &v) };
    0x4081c0 f_004081c0(t: u32, v: u32, answer: u32) => |w| { let p = turn(w.m, t).short(short(w.m, v)); set_turned(w.m, answer, p) };
    0x408260 f_00408260(t: u32, p: u32, answer: u32) => |w| {
        let v = turn(w.m, t).point(point(w.m, p));
        set_point(w.m, answer, v);
        w.m.set_i32(answer + 0xc, 0)
    };
    0x4082f0 f_004082f0(outer: u32, inner: u32, answer: u32) => |w| { let v = turn(w.m, outer).after(&turn(w.m, inner)); set_turn(w.m, answer, &v) };
    0x408640 f_00408640(outer: u32, inner: u32) -> u32 => |w| { let v = turn(w.m, outer).after(&turn(w.m, inner)); set_turn(w.m, inner, &v); inner };
    0x408690 f_00408690(outer: u32, inner: u32, answer: u32) => |w| {
        let v = placement(w.m, outer).of_part(&placement(w.m, inner));
        set_placement(w.m, answer, &v)
    };
    0x4088b0 f_004088b0(outer: u32, inner: u32) -> u32 => |w| {
        let v: Placement = placement(w.m, outer).of_part(&placement(w.m, inner));
        set_placement(w.m, inner, &v);
        inner
    };
    0x408a20 f_00408a20(t: u32) => |w| set_turn(w.m, t, &Turn::NONE);
    0x408b00 f_00408b00(t: u32, v: u32, answer: u32) => |w| { let p = turn(w.m, t).short(short(w.m, v)); set_turned(w.m, answer, p) };
    0x408ba0 f_00408ba0(p: u32, answer: u32) => |w| { let v = point(w.m, p).squares(); set_point(w.m, answer, v) };

    0x436b60 f_00436b60(p: u32, room: i16) -> u32 => |w| floor::find_floor(w.m, point(w.m, p), room).map_or(0, |f| f.record.0);
    0x436c20 f_00436c20(p: u32, g: u32, work: u32) => |w| with_ground(w.m, p, g, 0, |m, p, g| floor::ground_at(m, p, g));
    0x434cd0 f_00434cd0(from: u32, way: u32, g: u32, work: u32) -> i32 => |w| {
        let mut at = point(w.m, from);
        let mut now = ground(w.m, g);
        let mut wish = if way == 0 { maths::Point::default() } else { point(w.m, way) };
        let inside = floor::walk(w.m, &mut at, &mut wish, &mut now);
        w.m.set_i32(from + 4, at.y);
        if way != 0 {
            w.m.set_i32(way, wish.x);
            w.m.set_i32(way + 8, wish.z);
        }
        set_ground(w.m, g, &now, work);
        inside as i32
    };

    0x432fe0 f_00432fe0(o: i32, wanted: u32, work: u32) -> i32 => |w| address(contact::standing_in(w.m, obj(o), wanted));
    0x433190 f_00433190(o: i32, wanted: u32, work: u32) -> i32 => |w| address(contact::standing_in_mine(w.m, obj(o), wanted));
    0x433380 f_00433380(but: i32, p: u32, wanted: u32, unwanted: u32, work: i32) -> i32 => |w| {
        address(contact::holding(w.m, obj(but), point(w.m, p).short(), wanted, unwanted))
    };
    0x433500 f_00433500(o: i32, way: u32, work: i32, wanted: u32) -> i32 => |w| {
        let mut v = short(w.m, way);
        let stopper = contact::push_out(w.m, obj(o), &mut v, wanted);
        set_short(w.m, way, v);
        address(stopper)
    };
    0x434230 f_00434230(a: i32, b: i32, work: i32) -> u32 => |w| contact::corner_in(w.m, obj(a), obj(b)) as u32;
    0x434740 f_00434740(o: i32, work: u32) -> u8 => |w| contact::side_of_player(w.m, obj(o)) as u8;
    0x434840 f_00434840(o: i32, p: u32, work: i32) -> u32 as u16 => |w| contact::holds(w.m, obj(o), point(w.m, p).short()) as u32;
    0x434990 f_00434990(o: i32, other: i32, work: i32) -> u32 as u16 => |w| contact::stands_in(w.m, obj(o), obj(other)) as u32;
    0x434b00 f_00434b00(o: i32, p: u32, work: i32) -> u32 => |w| contact::space_at(w.m, obj(o), point(w.m, p).short()).map_or(0, |s| s.0);
    0x4313a0 f_004313a0(from: u32, way: u32, work: u32, wanted: u32) -> u32 => |w| {
        let mut v = point(w.m, way);
        let hit = contact::keep_out(w.m, point(w.m, from), &mut v, wanted);
        set_point(w.m, way, v);
        address(hit) as u32
    };

    0x436de0 f_00436de0(o: i32, way: i32, g: i32) => |w| with_ground(w.m, way as u32, g as u32, 0, |m, way, g| moving::fall_or_stand(m, obj(o), way, g));
    0x436ff0 f_00436ff0(o: i32, way: u32, g: i32, work: u32) => |w| {
        with_ground(w.m, way, g as u32, work + 0x20, |m, way, g| moving::along_the_floor(m, obj(o), way, g))
    };
    0x4371f0 f_004371f0(o: i32, way: u32, g: i32, work: u32) => |w| with_ground(w.m, way, g as u32, 0, |m, way, g| moving::up_or_down(m, obj(o), way, g));
    0x437390 f_00437390(o: i32, way: u32, g: i32, work: u32) => |w| {
        with_ground(w.m, way, g as u32, work + 0x20, |m, way, g| moving::step(m, obj(o), way, g))
    };
    0x437650 f_00437650(o: i32) => |w| moving::place(w.m, obj(o));
    0x4376b0 f_004376b0(block: u32) => |w| moving::place_block(w.m, block);
    0x4375d0 f_004375d0(work: u32) => |w| {
        // The caller gives the first placement in its work space and reads the place there, short and long.
        let first = w.m.u32(work);
        let p = moving::place_of_part(w.m, first);
        w.m.set_u32(work, 0);
        set_short(w.m, work + 4, p.short());
        if first != 0 {
            set_point(w.m, work + 0xc, p);
        }
    };

    0x4318f0 f_004318f0(o: i32, moved: i32) => |w| {
        camera::step(w.m, obj(o), moved != 0, 0);
    };
    0x4373f0 f_004373f0(p: u32) => |w| { let p = point(w.m, p); camera::jump_to(w.m, p) };
    0x431160 f_00431160() => |w| camera::start(w.m);

    0x40d520 f_0040d520(first: u32, second: u32) => |w| turns_nobody_sets(w.m, [first, second]);
    0x40cc80 f_0040cc80(distance: i32) => |w| eye::distance::set(w.m, distance);
    0x40a050 f_0040a050(block: u32, answer: u32, work: u32) -> u32 => |w| placing::seen_into(w.m, block, answer) as u32;
    0x44be90 f_0044be90(kind: u8, speed: u16) => |w| fade::from_dark(w.m, kind, speed);
    0x44bec0 f_0044bec0(kind: u8, speed: u16) => |w| fade::from_light(w.m, kind, speed);
    0x44bef0 f_0044bef0() => |w| fade::step(w.m);
    0x44c4b0 f_0044c4b0(list: u32) => |w| { let mut w = w; things::draw_level(&mut w, list) };
    // The PlayStation's tilt comes from the hook of `dump_at` as long as that is there.
    0x44b370 f_0044b370(list: i32) => |w| { let mut w = w; things::draw_counters(&mut w, list as u32, false) };
    0x44bb50 f_0044bb50(list: i32) => |w| { let mut w = w; shadows::draw(&mut w) };

    0x44a580 f_0044a580(first: i32) => |w| { let mut w = w; counters::strength_bar(&mut w, first as u32) };
    0x44a710 f_0044a710(first: i32, appear: u32) => |w| { let mut w = w; counters::show_energy(&mut w, first as u32, appear as u16 != 0) };
    0x44a800 f_0044a800(first: i32, left: i32, gone: i32) => |w| { let mut w = w; counters::clock(&mut w, first as u32, (gone == 0).then_some(left)) };
    0x44a9a0 f_0044a9a0(first: i32, number: u16, appear: u32) -> u32 => |w| {
        let mut w = w;
        counters::show_number(&mut w, first as u32, number, appear as u16 != 0) as u32
    };
    0x44ab70 f_0044ab70(first: i32, speed: i32) => |w| counters::move_group(w.m, first as u32, speed);
    0x44acc0 f_0044acc0() => |w| { let mut w = w; counters::step(&mut w) };

    0x4393e0 f_004393e0(o: i32, p: u32, id: u32, asked: u16, work: u32) -> i32 => |w| {
        let mut w = w;
        animation::play(&mut w, obj(o), animation::Playing(p), id, asked as u32, work)
    };
    0x448980 f_00448980() -> u32 => |w| pool::Part::take(w.m).map_or(0, |p| p.0);
    0x4489f0 f_004489f0(o: i32, number: u32) -> u32 => |w| pool::Part::add(w.m, obj(o), number).0;
    0x448aa0 f_00448aa0(o: i32, number: i32) => |w| pool::Part::remove(w.m, obj(o), number as u32);
}

adapters! {
    0x4078d0 f_004078d0(p: u32, answer: u32) => |w| { let v = point(w.m, p).rough_length(); w.m.set_i32(answer, v) };
    0x407a30 f_00407a30(angle: i32) -> u32 => |w| maths::sine(angle) as u32;
    0x407a50 f_00407a50(angles: u32, t: u32) -> u32 => |w| { let v = Turn::z_y_x(short(w.m, angles)); set_turn(w.m, t, &v); t };
    0x407b90 f_00407b90(angles: u32, t: u32) -> u32 => |w| { let v = Turn::x_y_z(short(w.m, angles)); set_turn(w.m, t, &v); t };
    0x408060 f_00408060(t: u32, scale: u32) => |w| { let v = turn(w.m, t).scaled(point(w.m, scale)); set_turn(w.m, t, &v) };
    0x408100 f_00408100(p: i32, at: u32) => |w| { let v = point(w.m, at); set_point(w.m, p as u32 + 0x14, v) };
    0x408120 f_00408120(t: u32, v: u32, answer: u32) => |w| { let p = turn(w.m, t).long(short(w.m, v)); set_point(w.m, answer, p) };
    0x408490 f_00408490(outer: u32, inner: u32) => |w| { let v = turn(w.m, outer).after(&turn(w.m, inner)); set_turn(w.m, inner, &v) };
    0x408a60 f_00408a60(t: u32, v: u32, answer: u32) => |w| { let p = turn(w.m, t).long(short(w.m, v)); set_point(w.m, answer, p) };
    0x4079c0 f_004079c0(n: i32) -> i32 => |w| maths::square_root(n);
    0x437510 f_00437510(o: i32, number: u32, work: u32) => |w| sequence::change_state(w.m, obj(o), number as u16);
    0x4376f0 f_004376f0(from: i32, o: i32, work: u32) => |w| moving::put_down(w.m, obj(from), obj(o));
    0x4377a0 f_004377a0(by: i32, number: u32, work: u32) => |w| sequence::make_player(w.m, obj(by), number as u16);
    0x4379b0 f_004379b0(x: u32, y: u32, z: u32) => |w| sequence::put_player(w.m, maths::Point::new(x as i32, y as i32, z as i32));
    0x448d40 f_00448d40(id: i16, at: u32, angles: u32) -> u32 => |w| {
        let at = (at != 0).then(|| point(w.m, at));
        let angles = (angles != 0).then(|| short(w.m, angles));
        address(pool::make(w.m, id, at, angles)) as u32
    };
}

adapters! {
    0x402250 f_00402250(code: i32) -> i32 => |w| keys::find_key(w.m, code).map_or(0, |key| key.0 as i32);
    0x403210 f_00403210() -> i32 => |w| { let mut w = w; keys::stick_button(&mut w) };
    0x403260 f_00403260(button: i32) -> u32 => |w| keys::name_stick_button(w.m, button).unwrap_or(0);
    0x405950 f_00405950() => |w| { let mut w = w; main_loop::turn(&mut w) };
    0x4065e0 f_004065e0() -> u32 => |w| { let mut w = w; step::step(&mut w) as u32 };
    0x406ee0 f_00406ee0() => |w| { let mut w = w; pacing::wait(&mut w) };
    0x407190 f_00407190() => |w| { let mut w = w; saves::step(&mut w) };
    0x4074f0 f_004074f0() -> i32 => |w| { let mut w = w; saves::save(&mut w) as i32 };
    0x4076f0 f_004076f0() -> i32 => |w| { let mut w = w; saves::read_list(&mut w) as i32 };
    0x409990 f_00409990() => |w| sizes::mark_usable(w.m);
    0x42e5e0 f_0042e5e0(from: u32, count: i32) -> i32 => |w| saves::sum(w.m, from, count);
    0x4491c0 f_004491c0() => |w| { let mut w = w; pads::step(&mut w) };
}

adapters! {
    0x408bd0 f_00408bd0(from: u32) => |w| registers::set_turn(w.m, from);
    0x408cf0 f_00408cf0(from: u32) => |w| registers::set_point(w.m, from);
    0x408d20 f_00408d20(answer: u32) => |w| { let p = registers::turned(w.m); set_short(w.m, answer, p) };
    0x408d50 f_00408d50() => |w| registers::turn_point(w.m);
    0x408df0 f_00408df0(from: u32) => |w| registers::set_move(w.m, from);
    0x408e10 f_00408e10() => |w| registers::project(w.m);
    0x408f40 f_00408f40(answer: u32) => |w| { let seen = registers::seen(w.m); w.m.set_i32(answer, seen.depth) };
    0x408f50 f_00408f50(answer: u32) => |w| {
        let seen = registers::seen(w.m);
        w.m.set_i16(answer, seen.x);
        w.m.set_i16(answer + 2, seen.y)
    };
    0x437ab0 f_00437ab0(now: i16) => |w| { let mut w = w; hurting::keep_sounds(&mut w, now as u16) };
    0x437b90 f_00437b90(how: u16, place: u32) => |w| {
        let mut w = w;
        let place = (place != 0).then(|| point(w.m, place));
        hurting::die(&mut w, how, place)
    };
    0x437d90 f_00437d90(by: i32, blow: i32) -> u32 => |w| hurting::hurt(w.m, obj(by), (blow != 0).then_some(hurting::Blow(blow as u32))) as u32;
    0x437f40 f_00437f40(o: i32, way: u32, does: u32, how: u32, work: u32) => |w| {
        let allowed = ways::Allowed { other_rooms: does & 0x4000_0000 != 0, holes: does & 0x8_0000 != 0, narrow: how & 0x8_0000 != 0 };
        let mut v = point(w.m, way);
        ways::find_way(w.m, obj(o), &mut v, allowed);
        set_point(w.m, way, v)
    };
    0x447a50 f_00447a50(o: u32) => |w| { let mut w = w; leaving::take_out(&mut w, Object(o)) };
    0x447b80 f_00447b80() => |w| cheats::listen(w.m);
    0x447d40 f_00447d40(first: i32) => |w| { let mut w = w; awake::step(&mut w, first as u32) };
    0x4488d0 f_004488d0(first: u32, gone: u32) -> u32 => |w| leaving::unlink(w.m, first, gone);
    0x449b90 f_00449b90(number: u32) -> u32 => |w| showing::digits(number as u16);
    0x449d60 f_00449d60(first: u32) => |w| showing::hide_all(w.m, first);
}

adapters! {
    0x4384a0 f_004384a0(o: i32, work: u32) => |w| { let mut w = w; thing_scripts::run(&mut w, obj(o)) };
    0x438770 f_00438770(o: i32, p: i32, by_row: u32, work: u32) => |w| {
        let p = animation::Playing(p as u32);
        let picture = if by_row & 1 != 0 { flat_animation::Picture::of_row(w.m, p) } else { flat_animation::Picture::of_animation(w.m, p) };
        flat_animation::show(w.m, obj(o), p, picture)
    };
    0x438830 f_00438830(o: i32, p: i32, by_row: u8) => |w| {
        let p = animation::Playing(p as u32);
        let picture = if by_row & 1 != 0 { flat_animation::Picture::of_row(w.m, p) } else { flat_animation::Picture::of_animation(w.m, p) };
        flat_animation::change_texture(w.m, obj(o), p, picture)
    };
    0x438970 f_00438970(o: i32, p: u32, id: u32, asked: u32, work: u32) -> i32 => |w| {
        let mut w = w;
        flat_animation::play(&mut w, obj(o), animation::Playing(p), id, asked)
    };
    0x44e400 f_0044e400(o: u32, p: i32, work: u32) => |w| pose::show(w.m, Object(o), animation::Playing(p as u32));
    0x43eee0 f_0043eee0(o: i32) => |w| { let mut w = w; kinds::scenery(&mut w, obj(o)) };
    0x43efc0 f_0043efc0(o: i32) => |w| { let mut w = w; kinds::rope::step(&mut w, obj(o)) };
    0x43f430 f_0043f430(o: u32) => |w| { let mut w = w; kinds::platform(&mut w, Object(o), kinds::Platform::Tilts) };
    0x43f460 f_0043f460(o: u32) => |w| { let mut w = w; kinds::platform(&mut w, Object(o), kinds::Platform::Sinks) };
    0x43f480 f_0043f480(o: u32) => |w| { let mut w = w; kinds::platform(&mut w, Object(o), kinds::Platform::ToAndFro) };
    0x43f490 f_0043f490(o: u32) => |w| { let mut w = w; kinds::platform(&mut w, Object(o), kinds::Platform::UpAndDown) };
    0x43f4b0 f_0043f4b0(o: u32) => |w| { let mut w = w; kinds::platform(&mut w, Object(o), kinds::Platform::Lift) };
    0x43f4c0 f_0043f4c0(o: u32) => |w| { let mut w = w; kinds::platform(&mut w, Object(o), kinds::Platform::Belt) };
    0x4452a0 f_004452a0(o: i32) => |w| { let mut w = w; kinds::effect::step(&mut w, obj(o)) };
    0x445500 f_00445500(o: i32) => |w| kinds::texture::step(w.m, obj(o));
    0x446d10 f_00446d10(o: i32) => |w| { let mut w = w; kinds::shot::step(&mut w, obj(o)) };
    0x4470e0 f_004470e0(o: i32) => |w| { let mut w = w; kinds::text::step(&mut w, obj(o)) };
    0x4471c0 f_004471c0(o: i32) => |w| { let mut w = w; kinds::backdrop(&mut w, obj(o)) };
    0x447490 f_00447490(o: u32) => |w| { let mut w = w; kinds::counters(&mut w, Object(o)) };
}

adapters! {
    0x40ceb0 f_0040ceb0(places: u32) -> u32 => |w| { view::aim(w.m, places, 1.0); 1 };
    0x40a1f0 f_0040a1f0(list: i32) => |w| { let mut w = w; placements::place_all(&mut w, list as u32) };
    0x40a530 f_0040a530(list: i32) -> u32 => |w| { placements::follow_cameras(w.m, list as u32); 1 };
    0x40ce30 f_0040ce30(hangs_on: u32, block: u32) => |w| placements::clear_block(w.m, pose::Block(block), hangs_on);
}

adapters! {
    0x446990 f_00446990(o: i32) => |w| { let mut w = w; kinds::held::step(&mut w, obj(o)) };
    0x449d80 f_00449d80() => |w| { let mut w = w; pause_menu::show_all(&mut w) };
    0x44cc80 f_0044cc80(colour: i16, number: u32, o: i32) => |w| text::colours::note_of(w.m, obj(o), colour as u32, number as u16);
    0x44ccd0 f_0044ccd0() => |w| { let mut w = w; text::colours::look_up(&mut w) };
    0x44d100 f_0044d100(o: i32, letters: u32, p: i32) -> u32 => |w| { let mut w = w; (text::lay_out(&mut w, obj(o), letters) as u32) << 4 };
    0x44e310 f_0044e310(number: i32, unused: u32, o: i32) -> u32 => |w| {
        let mut w = w;
        (if o == 0 { text::put_up(&mut w, number) } else { text::go_on(&mut w, obj(o)) }) as u32
    };
}

adapters! {
    0x43f520 f_0043f520(o: i32, does: u32) => |w| {
        use kinds::Platform::*;
        let does = match does {
            0x1 => Tilts,
            0x4 => Sinks,
            0x10 => ToAndFro,
            0x20 => UpAndDown,
            0x40 => Lift,
            0x100 => Belt,
            _ => unreachable!("no level has a platform that does {does:#x}"),
        };
        let mut w = w;
        kinds::platform(&mut w, obj(o), does)
    };
    0x4445e0 f_004445e0(o: i32) => |w| { let mut w = w; kinds::trigger_place::step(&mut w, obj(o)) };
    0x444b50 f_00444b50(o: i32) => |w| { let mut w = w; kinds::camera_guide::step(&mut w, obj(o)) };
    0x4455e0 f_004455e0(o: i32) => |w| { let mut w = w; kinds::texture_states::step(&mut w, obj(o)) };
    0x445a60 f_00445a60(o: i32) => |w| { let mut w = w; kinds::pushable::step(&mut w, obj(o)) };
}

adapters! {
    0x43a880 f_0043a880(o: i32) => |w| { let mut w = w; player::step(&mut w, obj(o)) };
    0x43a250 f_0043a250(o: i32) => |w| player::jumping::rise(w.m, obj(o));
    0x43a310 f_0043a310(o: i32, p: u32, work: i32, wanted: u32) -> u32 => |w| {
        let found = work as u32 + 0x48;
        player::ropes::in_reach(w.m, obj(o)).map_or(0, |(rope, height)| {
            w.m.set_u32(found, rope.0);
            w.m.set_i16(found + 0xa, height);
            found
        })
    };
    0x43a7b0 f_0043a7b0(o: i32, way: i32, work: u32) -> u8 => |w| {
        let bugs = obj(o);
        let place = w.m.i32(way as u32 + 4).wrapping_add(player::Body(bugs.0).ride_height(w.m));
        let rope = Object(bugs.carried_by_address(w.m));
        if rope.0 == 0 { 1 } else { player::ropes::hands_on(w.m, rope, place) as u8 }
    };
}

adapters! {
    0x440120 f_00440120(o: i32) => |w| { let mut w = w; kinds::actor::step(&mut w, obj(o)) };
}

/// Its generated twin stands in the loader (`render/src/gen_loader.rs`): put in place with the loader.
#[allow(dead_code)]
pub fn f_00434c30(mem: &mut Mem, _: &Sim, _: &mut dyn OutsideB, pack: u32) {
    let _call = Enter::new(0x434c30);
    dump_at(mem, 0x434c30, &[pack]);
    floor::set_up(mem, pack)
}

adapters! {
    0x41deb0 f_0041deb0(thing: i32, number: i16, what: u16, half: u8) => |w| super::sound::effects::ask(w.m, thing as u32, number, what, half);
}
