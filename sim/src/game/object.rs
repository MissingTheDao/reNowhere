//! Views of things that still lie in the game's one memory: a view knows where its thing is, and its methods know the
//! places of the fields. When no generated code is left, the views become plain structures and the callers stay as they are.
use super::maths::{Placement, Point, Short, Turn};
use crate::mem::Mem;

pub fn point(m: &Mem, a: u32) -> Point {
    Point::new(m.i32(a), m.i32(a + 4), m.i32(a + 8))
}

pub fn set_point(m: &mut Mem, a: u32, p: Point) {
    m.set_i32(a, p.x);
    m.set_i32(a + 4, p.y);
    m.set_i32(a + 8, p.z);
}

pub fn short(m: &Mem, a: u32) -> Short {
    Short::new(m.i16(a), m.i16(a + 2), m.i16(a + 4))
}

pub fn set_short(m: &mut Mem, a: u32, v: Short) {
    m.set_i16(a, v.x);
    m.set_i16(a + 2, v.y);
    m.set_i16(a + 4, v.z);
}

pub fn turn(m: &Mem, a: u32) -> Turn {
    Turn(std::array::from_fn(|r| std::array::from_fn(|c| m.i16(a + (6 * r + 2 * c) as u32))))
}

pub fn set_turn(m: &mut Mem, a: u32, t: &Turn) {
    for (i, n) in t.0.iter().flatten().enumerate() {
        m.set_i16(a + 2 * i as u32, *n);
    }
}

pub fn placement(m: &Mem, a: u32) -> Placement {
    Placement { turn: turn(m, a), at: point(m, a + 0x14) }
}

pub fn set_placement(m: &mut Mem, a: u32, p: &Placement) {
    set_turn(m, a, &p.turn);
    set_point(m, a + 0x14, p.at);
}

/// Fields of a view: `name, set_name: type at place`. The type is the width and sign the game uses there.
macro_rules! view {
    ($(#[$about:meta])* $name:ident { $($(#[$doc:meta])* $get:ident, $set:ident: $ty:ident at $at:literal;)* }) => {
        $(#[$about])*
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        pub struct $name(pub u32);
        impl $name {
            $($(#[$doc])* pub fn $get(self, m: &$crate::mem::Mem) -> view!(@type $ty) { view!(@read $ty, m, self.0 + $at) }
            pub fn $set(self, m: &mut $crate::mem::Mem, v: view!(@type $ty)) { view!(@write $ty, m, self.0 + $at, v) })*
        }
    };
    (@type Point) => { $crate::game::maths::Point };
    (@type Short) => { $crate::game::maths::Short };
    (@type $ty:ident) => { $ty };
    (@read Point, $m:ident, $a:expr) => { $crate::game::object::point($m, $a) };
    (@read Short, $m:ident, $a:expr) => { $crate::game::object::short($m, $a) };
    (@read i16, $m:ident, $a:expr) => { $m.i16($a) };
    (@read u16, $m:ident, $a:expr) => { $m.u16($a) };
    (@read i32, $m:ident, $a:expr) => { $m.i32($a) };
    (@read u32, $m:ident, $a:expr) => { $m.u32($a) };
    (@read u8, $m:ident, $a:expr) => { $m.u8($a) };
    (@write Point, $m:ident, $a:expr, $v:expr) => { $crate::game::object::set_point($m, $a, $v) };
    (@write Short, $m:ident, $a:expr, $v:expr) => { $crate::game::object::set_short($m, $a, $v) };
    (@write i16, $m:ident, $a:expr, $v:expr) => { $m.set_i16($a, $v) };
    (@write u16, $m:ident, $a:expr, $v:expr) => { $m.set_u16($a, $v) };
    (@write i32, $m:ident, $a:expr, $v:expr) => { $m.set_i32($a, $v) };
    (@write u32, $m:ident, $a:expr, $v:expr) => { $m.set_u32($a, $v) };
    (@write u8, $m:ident, $a:expr, $v:expr) => { $m.set_u8($a, $v) };
}
pub(crate) use view;

view! {
    /// A thing of a level: the player, an enemy, a crate, a carrot. Down is positive in y.
    Object {
        next_active, set_next_active: u32 at 0x00;
        status, set_status: u32 at 0x04;
        traits_2, set_traits_2: u32 at 0x0c;
        id, set_id: u16 at 0x1c;
        /// where its hand or its back is: a carried thing goes there when it is let go
        grip, set_grip: Point at 0x58;
        /// the placement of the part that holds
        grip_part, set_grip_part: u32 at 0x68;
        /// its animations
        models, set_models: u32 at 0x74;
        scale, set_scale: Point at 0xcc;
        states_address, set_states_address: u32 at 0xf4;
        moves_address, set_moves_address: u32 at 0xf8;
        triggers_address, set_triggers_address: u32 at 0xfc;
        /// what the next move is asked for, and how far it is
        asked, set_asked: u16 at 0x17c;
        asked_step, set_asked_step: u16 at 0x17e;
        state_record, set_state_record: u32 at 0x180;
        trigger_record, set_trigger_record: u32 at 0x188;
        /// what it is good for, one bit each; the hit tests pick by them
        traits, set_traits: u32 at 0x08;
        next_address, set_next_address: u32 at 0x10;
        /// see `state`
        state, set_state: u32 at 0x14;
        state_2, set_state_2: u32 at 0x18;
        /// how far its box reaches beyond its sides
        margin, set_margin: i16 at 0x20;
        room, set_room: i16 at 0x26;
        /// 2 = takes part in the level now
        presence, set_presence: i16 at 0x2a;
        kind, set_kind: i16 at 0x2c;
        /// half of its width for the push
        width, set_width: u16 at 0x2e;
        /// square of the distance at which its box can be reached
        reach_square, set_reach_square: u32 at 0x30;
        box_low, set_box_low: Short at 0x48;
        box_high, set_box_high: Short at 0x50;
        /// how long the running animation step lasts
        wait, set_wait: u32 at 0x68;
        carries_address, set_carries_address: u32 at 0x6c;
        carried_by_address, set_carried_by_address: u32 at 0x70;
        parts_address, set_parts_address: u32 at 0x78;
        /// 0 = the placements of the parts are to be worked out again
        placed, set_placed: u32 at 0x7c;
        /// scale, angles and move the placement at 0x80 is made of
        shape_address, set_shape_address: u32 at 0xc0;
        shape_parent, set_shape_parent: u32 at 0xc4;
        angles, set_angles: Short at 0xdc;
        at, set_at: Point at 0xe4;
        /// height of the ground, without the slope
        ground, set_ground: i32 at 0x100;
        /// how far a fall or a jump is, as an angle
        fall, set_fall: i16 at 0x108;
        rise, set_rise: i16 at 0x10a;
        /// what the slope adds to `ground`
        slope, set_slope: i16 at 0x10c;
        ground_surface, set_ground_surface: u16 at 0x10e;
        /// the running sequence of animations
        sequence_address, set_sequence_address: u32 at 0x184;
        push_x, set_push_x: i16 at 0x110;
        push_z, set_push_z: i16 at 0x112;
        last_drop, set_last_drop: i16 at 0x116;
    }
}

/// Bits of `Object::state`.
pub mod state {
    pub const JUMPS: u32 = 1;
    pub const STANDS: u32 = 2;
    /// moves up and down by itself
    pub const FLOATS: u32 = 4;
    pub const FALLS: u32 = 0x200;
    /// the camera looks after it by itself
    pub const WATCHED: u32 = 0x8000_0000;
    pub const FALLS_SLOWLY: u32 = 0x1_0000;
    pub const HIT_A_WALL: u32 = 0x10_0000;
}

/// Where a thing's own shape lies in it, the one it has while Bugs or another carries it, and the one of Bugs himself on a carrier.
pub mod shape {
    pub const OWN: u32 = 0xcc;
    pub const HELD: u32 = 0x11c;
    pub const RIDING: u32 = 0x18c;
}

impl Object {
    fn some(address: u32) -> Option<Object> {
        (address != 0).then_some(Object(address))
    }

    pub fn next(self, m: &Mem) -> Option<Object> {
        Object::some(self.next_address(m))
    }

    pub fn has_box(self, m: &Mem) -> bool {
        self.box_low(m) != Short::default() || self.box_high(m) != Short::default()
    }

    /// The same as the hit tests ask it. The original forgets the depth there: a box that has nothing else counts as none.
    pub fn can_be_touched(self, m: &Mem) -> bool {
        [self.box_low(m), self.box_high(m)].iter().any(|c| c.x != 0 || c.y != 0)
    }

    pub fn is(self, m: &Mem, bits: u32) -> bool {
        self.state(m) & bits != 0
    }

    /// Clears `off`, then sets `on`.
    pub fn change_state(self, m: &mut Mem, off: u32, on: u32) {
        let s = self.state(m) & !off | on;
        self.set_state(m, s);
    }

    /// Bugs himself. Only during a level.
    pub fn player(m: &Mem) -> Object {
        Object(m.u32(0x4b324c))
    }

    /// The things of the level in the order the game goes through them.
    pub fn all(m: &Mem) -> impl Iterator<Item = Object> + '_ {
        std::iter::successors(Object::some(m.u32(0x4b39ac)), move |o| o.next(m))
    }
}
