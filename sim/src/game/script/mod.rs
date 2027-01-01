//! The scripts of a level. A thing's triggers, a space and a picture of an animation can each carry a script: one question and one deed,
//! eight bytes together. The game asks `holds` and, if the answer is yes, calls `run`.
//!
//! Most of a level's play is written this way: a switch sets a variable, a door asks for it, a text is shown while Bugs stands near.
//! A question and a deed are numbers; the two tables below say which is which.
pub mod actions_camera;
pub mod actions_level;
pub mod actions_menu;
pub mod actions_objects;
pub mod actions_player;
pub mod actions_sound;
pub mod actions_text;
pub mod actions_variables;
pub mod conditions_input;
pub mod conditions_menu;
pub mod conditions_objects;
pub mod conditions_player;
pub mod conditions_sound;
pub mod conditions_variables;
pub mod fields;
pub mod variables;

use super::object::{view, Object};
use super::{far_things, World};
use crate::mem::Mem;
use actions_camera as camera;
use actions_level as level;
use actions_menu as menu;
use actions_objects as thing;
use actions_player as player;
use actions_sound as sound;
use actions_text as text;
use actions_variables as change;
use conditions_objects::Side;
use conditions_variables::{number, two, Test};
use variables::Store::{Level, Saved};

view! {
    /// One script. What the operands mean depends on the number of the condition or of the action.
    Script {
        condition, set_condition: u8 at 0x00;
        operand, set_operand: u8 at 0x01;
        /// mostly the number of a variable
        variable, set_variable: u8 at 0x02;
        action, set_action: u8 at 0x03;
        argument, set_argument: u16 at 0x04;
        /// mostly the number of a variable
        target, set_target: u16 at 0x06;
    }
}

impl Script {
    /// Operand and variable together as one number, for times.
    pub fn long_operand(self, m: &Mem) -> u16 {
        u16::from_le_bytes([self.operand(m), self.variable(m)])
    }

    pub fn argument_byte(self, m: &Mem) -> u8 {
        self.argument(m) as u8
    }

    pub fn target_byte(self, m: &Mem) -> u8 {
        self.target(m) as u8
    }
}

/// Does the condition of the script `s` of the thing `o` hold? A number the game does not know never does.
pub fn holds(w: &mut World, o: Object, s: Script) -> bool {
    use conditions_input as input;
    use conditions_menu as rows;
    use conditions_objects as thing;
    use conditions_player as player;
    use conditions_sound as sound;
    match s.condition(w.m) {
        0 => true,

        // a variable and a number
        1 | 46 => number(w.m, s, Level, Test::Equal),
        37 => number(w.m, s, Level, Test::NotEqual),
        3 => number(w.m, s, Level, Test::More),
        5 => number(w.m, s, Level, Test::AtLeast),
        7 => number(w.m, s, Level, Test::Less),
        9 => number(w.m, s, Level, Test::AtMost),
        70 => number(w.m, s, Level, Test::MoreSigned),
        71 => number(w.m, s, Level, Test::LessSigned),
        30 => number(w.m, s, Level, Test::SomeBit),
        34 | 39 => number(w.m, s, Level, Test::NoBit),
        2 | 47 => number(w.m, s, Saved, Test::Equal),
        38 => number(w.m, s, Saved, Test::NotEqual),
        4 => number(w.m, s, Saved, Test::More),
        6 => number(w.m, s, Saved, Test::AtLeast),
        8 => number(w.m, s, Saved, Test::Less),
        10 => number(w.m, s, Saved, Test::AtMost),
        88 => number(w.m, s, Saved, Test::MoreSigned),
        89 => number(w.m, s, Saved, Test::LessSigned),
        31 => number(w.m, s, Saved, Test::SomeBit),
        35 | 40 => number(w.m, s, Saved, Test::NoBit),

        // two variables
        15 | 61 => two(w.m, s, Level, Test::Equal),
        63 => two(w.m, s, Level, Test::NotEqual),
        65 => two(w.m, s, Level, Test::More),
        67 => two(w.m, s, Level, Test::Less),
        72 => two(w.m, s, Level, Test::MoreSigned),
        73 => two(w.m, s, Level, Test::LessSigned),
        16 | 62 => two(w.m, s, Saved, Test::Equal),
        64 => two(w.m, s, Saved, Test::NotEqual),
        66 => two(w.m, s, Saved, Test::More),
        68 => two(w.m, s, Saved, Test::Less),

        // Bugs
        11 => player::is_unhurt(w.m),
        32 => !player::is_unhurt(w.m),
        36 => player::is_dying(w.m),
        48 => !player::is_dying(w.m),
        41 => player::is_ready_to_act(w.m),
        42 => !player::is_ready_to_act(w.m),
        33 | 76 => player::rides(w.m),
        77 => !player::rides(w.m),
        51 => player::is_in_first_way(w.m),
        53 => !player::is_in_first_way(w.m),
        52 => player::is_in_second_way(w.m) && !far_things::is_far(o),
        54 => !player::is_in_second_way(w.m),
        86 => player::carries_something(w.m),
        12 => player::is_asked_for(w.m, s),
        78 => player::step_shows(w.m, s),
        14 => player::is_in_room(w.m, s),
        44 => !player::is_in_room(w.m, s),
        84 => player::is_at_height(w.m, s),
        82 => player::has_some_state(w.m, s),
        83 => !player::has_some_state(w.m, s),

        // the thing itself
        13 => !thing::carries_something(w.m, o),
        43 => thing::carries_something(w.m, o),
        58 => thing::value_is(w.m, o, s),
        59 => thing::value_is_more(w.m, o, s),
        60 => thing::value_is_less(w.m, o, s),
        74 => thing::is_in_room(w.m, o, s),
        75 => !thing::is_in_room(w.m, o, s),
        50 => thing::looks_between(w.m, o, s),
        17 => !thing::player_has_his_back_to(w.m, o) && Side::of_player_view(w.m, o).allowed(w.m, s),
        18 => thing::player_has_his_back_to(w.m, o) && Side::of_player_view(w.m, o).allowed(w.m, s),
        19 => thing::faces_player(w.m, o) && Side::of_thing_view(w.m, o).allowed(w.m, s),
        20 => !thing::faces_player(w.m, o) && Side::of_thing_view(w.m, o).allowed(w.m, s),

        // its timer
        21 => o.timer(w.m) < s.long_operand(w.m),
        22 => o.timer(w.m) > s.long_operand(w.m),
        23 => o.timer(w.m) == s.long_operand(w.m),
        24 => thing::seconds(w.m, o) < s.long_operand(w.m),
        25 => thing::seconds(w.m, o) > s.long_operand(w.m),
        26 => thing::a_second_begins(w.m, o) && thing::seconds(w.m, o) == s.long_operand(w.m),
        27 => thing::minutes(w.m, o) < s.long_operand(w.m),
        28 => thing::minutes(w.m, o) > s.long_operand(w.m),
        29 => thing::minutes(w.m, o) == s.long_operand(w.m),

        // sound and camera
        85 => sound::plays(w.m, None, s),
        87 => sound::plays(w.m, Some(o), s),
        45 => camera::waits(w.m),

        // buttons, keys and texts
        49 => input::action_button(w.m),
        81 => !input::action_button(w.m),
        55 => input::text_answered(w, s),
        56 => input::last_text_answered(w.m, s),
        57 => input::prompt_button(w.m, s),
        69 => !input::prompt_button(w.m, s),
        79 => input::pad_button(w.m, s),
        80 => !input::pad_button(w.m, s),
        90 => input::pad_button_now(w.m, s),
        91 => !input::pad_button_now(w.m, s),
        96 => input::escape_key(w.m),
        97 => input::settings_key(w.m),

        // menus
        92 => rows::row_is_chosen(w.m, s),
        93 => rows::row_is_not_chosen(w.m, s),
        94 => {
            screen_waits_for_input(w, 94);
            rows::bind_key(w, s)
        }
        95 => {
            screen_waits_for_input(w, 95);
            rows::bind_stick_button(w, s)
        }
        98 => rows::stick_in_use_is(w.m, s),

        _ => false,
    }
}

/// Runs the action of the script `s` of the thing `o`. A number the game does not know does nothing.
pub fn run(w: &mut World, o: Object, s: Script) {
    match s.action(w.m) {
        0 | 61 | 62 | 65 => {}

        // variables
        3 => change::count_up(w.m, s, Level),
        4 => change::count_up(w.m, s, Saved),
        5 => change::count_down(w.m, s, Level),
        6 => change::count_down(w.m, s, Saved),
        7 => change::clear(w.m, s, Level),
        8 => change::clear(w.m, s, Saved),
        9 => change::negate(w.m, s, Level),
        10 => change::negate(w.m, s, Saved),
        11 => change::set_bits(w.m, s, Level),
        12 => change::set_bits(w.m, s, Saved),
        13 => change::keep_bits(w.m, s, Level),
        14 => change::keep_bits(w.m, s, Saved),
        15 => change::draw_lots(w.m, s, Level),
        16 => change::draw_lots(w.m, s, Saved),
        18 => change::set(w.m, s, Level),
        19 => change::set(w.m, s, Saved),
        20 => change::copy(w.m, s, Level, Level),
        21 => change::copy(w.m, s, Saved, Saved),
        27 => change::copy(w.m, s, Level, Saved),
        28 => change::copy(w.m, s, Saved, Level),
        22 => change::count_up_two(w.m, s, Level),
        23 => change::count_up_two(w.m, s, Saved),
        36 => change::add(w.m, s, Level),
        37 => change::add(w.m, s, Saved),
        39 => change::subtract(w.m, s, Level),
        40 => change::subtract(w.m, s, Saved),
        60 => change::count_missing_bits(w.m, s),

        // the thing itself
        1 => thing::remove(w.m, o),
        2 => {
            change::count_up(w.m, s, Level);
            thing::remove(w.m, o)
        }
        24 => {
            change::count_up_two(w.m, s, Level);
            thing::remove(w.m, o)
        }
        50 => thing::remove_others(w.m, s),
        25 => o.set_timer(w.m, 0),
        29 => thing::count_down_every_two_seconds(w.m, o, s),
        30 => thing::carries_player_along(w.m, o, true),
        31 => thing::carries_player_along(w.m, o, false),
        32 => thing::stay_awake(w.m, o, false),
        64 => thing::stay_awake(w.m, o, true),
        33 => thing::let_go(w.m, o),
        63 => thing::use_up_carried(w.m, o),
        38 => thing::turn(w.m, o, s),
        53 => thing::turn_by_variable(w.m, o, s),
        75 => thing::turn_with_stick(w.m, o, s),
        76 => thing::turn_by_variable_with_stick(w.m, o, s),
        45 => thing::value_to_variable(w.m, o, s),
        46 => thing::value_from_variable(w.m, o, s),
        54 => thing::stop_animation(w.m, o, true),
        55 => thing::stop_animation(w.m, o, false),
        56 => thing::stop_wheel(w.m, o),
        87 => thing::stay_without_carrier(w.m, o),
        89 => thing::direction_to_variable(w.m, o, s),

        // Bugs
        26 => player::knock_over(w.m, o, s),
        35 => player::die(w),
        43 => player::face(w.m, s),
        44 => player::draw_nearer(w.m, s),
        47 => player::set_first_mark(w.m),
        48 => player::heal(w.m, s),
        72 => player::hurt(w.m, o, s),
        86 => player::keep_still(w.m),
        97 => player::end_jump(w.m),
        92 => player::die_this_way_now(w.m, s),

        // the camera and what is felt with it
        41 => camera::wait(w.m, s),
        73 => camera::allow_looking_around(w.m, true),
        74 => camera::allow_looking_around(w.m, false),
        83 => camera::allow_turning(w.m, false),
        84 => camera::allow_turning(w.m, true),
        85 => camera::follow(w.m, o),
        90 => camera::end_standstill(w.m),
        94 => camera::allow_pause(w.m, true),
        95 => camera::allow_pause(w.m, false),
        96 => camera::hold(w.m),
        98 => camera::leave_out_player(w.m, true),
        99 => camera::leave_out_player(w.m, false),
        101 => camera::do_not_jump(w.m),
        77 => camera::usual_view(w.m),
        78 => camera::set_aim(w.m, s),
        79 => camera::set_height(w.m, s),
        80 => camera::set_distance(w.m, s),
        59 => camera::shake(w.m, s),
        68 => camera::shake_from(w.m, o, s),
        57 => camera::rumble(w.m, s),
        58 => camera::rumble_strongly(w.m, o, s),
        66 => camera::rumble_in_mode(w.m, s),
        67 => camera::rumble_from(w.m, o, s),

        // the level and its picture
        17 => level::open_door(w.m, s),
        42 => level::leave(w.m),
        69 => level::set_background(w.m, s),
        70 => level::fade(w, s),
        71 => level::fade_to_white(w),
        88 => level::set_lowest_shadow_in_hundreds(w.m, s),
        91 => level::set_lowest_shadow(w.m, s),
        128 => level::end_run(w.m),

        // sound
        34 => sound::start(w, o, s),
        82 => sound::stop(w, o, s),
        81 => sound::speak(w, s),

        // texts
        49 => text::show(w, s),
        51 => text::show_by_variable(w, s, Level),
        52 => text::show_by_variable(w, s, Saved),
        93 => text::show_save_slots(w, s),
        100 => text::next_save_slot(w.m, s),

        // menus and settings
        102 => menu::next(w.m, s),
        103 => menu::previous(w.m, s),
        104 => menu::choose(w.m, s),
        105 => menu::set_count(w.m, s),
        109 => menu::set_depends_on(w.m, s),
        110 => menu::set_depends_value(w.m, s),
        106 => menu::smaller_picture(w.m, s),
        107 => menu::larger_picture(w.m, s),
        108 => menu::read_picture_size(w.m, s),
        111 => menu::read_fullscreen(w.m, s),
        112 => menu::read_view_distance(w.m, s),
        113 => menu::read_renderer(w.m, s),
        114 => menu::take_picture_size(w.m, s),
        115 => menu::take_view_distance(w.m, s),
        116 => menu::take_fullscreen(w.m, s),
        117 => menu::take_renderer(w.m, s),
        118 => menu::apply_display(w, s),
        119 => menu::limit_picture_size(w.m, s),
        120 => {
            if !port_opens_screen(w, s) {
                menu::set_submenu(w.m, true)
            }
        }
        121 => menu::set_submenu(w.m, false),
        122 => menu::music_louder(w),
        123 => menu::music_softer(w),
        124 => menu::effects_louder(w),
        125 => menu::effects_softer(w),
        126 => menu::read_music(w.m, s),
        127 => menu::read_effects(w.m, s),

        _ => {}
    }
}

/// Tells the settings pages of the port that the game's screen for keys or buttons waits for one. Changes nothing in the game.
pub(super) fn screen_waits_for_input(w: &mut World, condition: u8) {
    let answer = w.out.menu_cond(w.m, condition);
    debug_assert!(answer.is_none(), "the pages only listen here");
}

/// Modern, only with the port's older pause menu: it opens its own page in the place of the game's screen. Original: never.
fn port_opens_screen(w: &mut World, s: Script) -> bool {
    w.out.menu_act(w.m, 120, s.0)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::pass::Outside;
    use crate::phase_b::OutsideB;
    use crate::Sim;

    pub const THING: Object = Object(0x10_0000);
    pub const BUGS: Object = Object(0x10_1000);
    pub const SCRIPT: Script = Script(0x20_0000);
    pub const MODES: u32 = 0x20_1000;
    pub const BLOCK: u32 = 0x100_0000;

    /// The world outside: nothing happens there, but it is written down.
    #[derive(Default)]
    pub struct Nothing {
        pub saved: usize,
        pub sounds: Vec<u32>,
    }

    impl Outside for Nothing {
        fn carried_released(&mut self, _: &mut Mem, _: u32) {}
        fn stop_voices(&mut self, _: &mut Mem, _: u32) {}
        fn after_remove(&mut self, _: &mut Mem, _: u32) {}
    }

    impl OutsideB for Nothing {
        fn handler_missing(&mut self, _: &mut Mem, _: u16, _: u32) {}
        fn anim_start(&mut self, _: &mut Mem, _: u32, _: u32, _: u32, _: u32, _: u32) {}
        fn cond_missing(&mut self, _: &mut Mem, _: u8, _: u32, _: u32) -> u32 {
            0
        }
        fn act_missing(&mut self, _: &mut Mem, _: u8, _: u32, _: u32) {}
        fn player_cam(&mut self, _: &mut Mem, _: i32, _: i32, _: i32) {}
        fn save_config(&mut self, _: &mut Mem) {
            self.saved += 1;
        }
        fn sound_call(&mut self, _: &mut Mem, f: u32, _: &[u32]) -> u32 {
            self.sounds.push(f);
            0
        }
    }

    /// Bugs, one thing, the saved numbers and everything the scripts reach by a fixed place, all zero.
    pub fn memory() -> Mem {
        let mut m = Mem::default();
        for (at, size) in [(0x45_f000, 0x1000), (0x4a_c000, 0x8000), (0x52_f000, 0x1000), (0x7c_6000, 0x1000), (0x7c_9000, 0x1000), (0x9c_a000, 0x1000)] {
            m.add(at, vec![0; size]);
        }
        m.add(THING.0, vec![0; 0x2000]);
        m.add(SCRIPT.0, vec![0; 0x2000]);
        m.add(BLOCK + 0x1_0000, vec![0; 0x1000]);
        m.set_u32(0x52_fd00, BLOCK);
        m.set_u32(0x4b_324c, BUGS.0);
        m.set_u32(0x4b_3724, BUGS.0 + 0xe4);
        m.set_u32(0x7c_62a0, MODES);
        for o in [THING, BUGS] {
            o.set_shape_address(&mut m, o.0 + 0xcc);
        }
        m
    }

    pub fn ask(m: &mut Mem, condition: u8, operand: u8, variable: u8) -> bool {
        SCRIPT.set_condition(m, condition);
        SCRIPT.set_operand(m, operand);
        SCRIPT.set_variable(m, variable);
        holds(&mut World { m, sim: &Sim {}, out: &mut Nothing::default() }, THING, SCRIPT)
    }

    pub fn act(m: &mut Mem, action: u8, argument: u16, target: u16) -> Nothing {
        SCRIPT.set_action(m, action);
        SCRIPT.set_argument(m, argument);
        SCRIPT.set_target(m, target);
        let mut out = Nothing::default();
        run(&mut World { m, sim: &Sim {}, out: &mut out }, THING, SCRIPT);
        out
    }

    #[test]
    fn unknown_numbers_do_nothing() {
        let mut m = memory();
        assert!(ask(&mut m, 0, 0, 0));
        assert!(!ask(&mut m, 99, 0, 0));
        assert!(!ask(&mut m, 255, 0, 0));
        act(&mut m, 129, 1, 1);
        act(&mut m, 255, 1, 1);
        assert_eq!(m.u32(0x4b_2260), 0);
    }

    #[test]
    fn a_long_operand_has_its_low_half_first() {
        let mut m = memory();
        SCRIPT.set_operand(&mut m, 0x34);
        SCRIPT.set_variable(&mut m, 0x12);
        assert_eq!(SCRIPT.long_operand(&m), 0x1234);
    }
}
