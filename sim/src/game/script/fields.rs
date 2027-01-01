//! More views for the scripts: fields of a thing only they ask for, the rows of the game's menus, the picture sizes, and the numbers that
//! lie at a fixed place.
use super::super::object::{view, Object};
use crate::mem::Mem;

/// The block of memory that begins with the saved game.
pub fn game(m: &Mem) -> u32 {
    m.u32(0x52fd00)
}

/// Fields of the block `game`.
pub mod saved {
    pub const LEVEL: u32 = 0x10000;
    /// what the player does in this step, after the button layout
    pub const ACTIONS: u32 = 0x1000a;
    /// the pad as it is, held / pressed in this step
    pub const PAD: u32 = 0x10010;
    pub const PAD_NOW: u32 = 0x1003e;
    pub const STICK_X: u32 = 0x10012;
    pub const HEALTH: u32 = 0x10041;
    pub const HEALTH_MOST: u32 = 0x10042;
    pub const NEXT_LEVEL: u32 = 0x1004e;
    pub const MUSIC_VOLUME: u32 = 0x100e6;
}

/// Numbers at a fixed place that several files need.
pub mod fixed {
    pub const KEYS: u32 = 0x4b18d0;
    pub const SPEECH: u32 = 0x4b2277;
    /// 1 = the level is over, on to the next
    pub const LEAVE: u32 = 0x4b39bc;
    pub const FADE: u32 = 0x4b3232;
    pub const CAMERA_FLAGS: u32 = 0x4b3940;
    /// what the last text was answered with, one bit for a button
    pub const ANSWER: u32 = 0x4b3fc4;
    /// one bit for each saved game that was found
    pub const SAVES: u32 = 0x4b28e4;
    /// the length of a step, 2 is the usual one
    pub const STEP_TIME: u32 = 0x4b2384;
    /// what the game is doing: 0 = it ends, others = start the picture or the program anew
    pub const RUNNING: u32 = 0x45f2b0;
    pub const RAN_BEFORE: u32 = 0x52fb9c;
}

/// `name, set_name: type at place` for more fields of `Object`.
macro_rules! more_fields {
    ($($(#[$doc:meta])* $get:ident, $set:ident: $ty:ident, $write:ident at $at:literal;)*) => {
        impl Object {
            $($(#[$doc])* pub fn $get(self, m: &Mem) -> $ty { m.$ty(self.0 + $at) }
            pub fn $set(self, m: &mut Mem, v: $ty) { m.$write(self.0 + $at, v) })*
        }
    };
}

more_fields! {
    /// hit points, height, strength or speed, whatever its kind makes of it
    value, set_value: i16, set_i16 at 0x1e;
    /// steps since it was last set to 0; 30 are a second
    timer, set_timer: u16, set_u16 at 0x22;
    /// how much nearer than its place it is drawn
    drawn_nearer, set_drawn_nearer: u16, set_u16 at 0x28;
    /// what a hit takes away in the next step
    damage, set_damage: u16, set_u16 at 0x38;
    /// when it takes part in the level
    wake_rules, set_wake_rules: u16, set_u16 at 0x3c;
    animation, set_animation: i32, set_i32 at 0x158;
    animation_marks, set_animation_marks: u32, set_u32 at 0x15c;
    /// how far a turning wheel has turned its thing, and the height it began at
    wheel_way, set_wheel_way: i16, set_i16 at 0x192;
    wheel_start, set_wheel_start: i16, set_i16 at 0x196;
}

view! {
    /// One line of the game's menus that has a choice.
    Row {
        /// number of another row this one needs, 0 = none
        depends_on, set_depends_on: i32 at 0x00;
        /// what the other row has to show
        depends_value, set_depends_value: i32 at 0x04;
        value, set_value: i32 at 0x08;
        count, set_count: i32 at 0x0c;
    }
}

impl Row {
    /// The last number the menu actions accept.
    pub const LAST: u16 = 20;

    pub fn number(number: u32) -> Row {
        Row(0x4b3e80u32.wrapping_add(number.wrapping_mul(0x10)))
    }

    /// The row it needs shows what it should, or it needs none.
    pub fn is_available(self, m: &Mem) -> bool {
        let other = self.depends_on(m);
        other == 0 || Row::number(other as u32).value(m) == self.depends_value(m)
    }
}

view! {
    /// A size of the picture.
    Mode {
        width, set_width: i32 at 0x00;
        height, set_height: i32 at 0x04;
        usable, set_usable: u8 at 0x08;
    }
}

impl Mode {
    pub const COUNT: i32 = 8;

    pub fn number(m: &Mem, number: i32) -> Mode {
        Mode(m.u32(0x7c62a0).wrapping_add(number.wrapping_mul(0xc) as u32))
    }

    pub fn is_usable(self, m: &Mem) -> bool {
        self.usable(m) == 1
    }
}
