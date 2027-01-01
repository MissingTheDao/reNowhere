//! One step of the game: the pad, all things, the sound, and then what stands above a level: saving, the pause, and the way to the next
//! level. Thirty steps are a second.
use super::main_loop::{self, begin_double_step, count, COUNTERS, HALF, LATE, WITHOUT_PICTURE};
use super::pads::{self, PAUSE};
use super::picture::fade;
use super::saves::{self, Progress};
use super::script::fields::fixed;
use super::{far_things, hands, menus, World};
use crate::mem::Mem;

/// 0 = the picture gets dark or light between two levels. The things go on meanwhile, but nobody saves, pauses or leaves the level.
const LEVEL_RUNS: u32 = 0x45f2ac;

/// The game's clock in half steps, and what it was in the step before.
pub const CLOCK: u32 = 0x4b24a4;
pub const CLOCK_BEFORE: u32 = 0x4b28c4;

/// All things of the level, those that do not take part now as well.
const THINGS: u32 = 0x4b3740;

/// Wishes of the keyboard: the pause menu, and the page of the settings.
const PAUSE_WANTED: u32 = 0x4b1908;
const SETTINGS_WANTED: u32 = 0x4b1a2c;

/// The kinds of a fade and its usual speed.
const GETS_LIGHT: u8 = 1;
const GETS_DARK: u8 = 2;
const FADE_SPEED: u16 = 0x100;

/// Values of `PAUSE`. Every other one is an open menu, too.
mod pause {
    pub const NONE: u8 = 0;
    pub const MENU: u8 = 1;
    /// the menu closes as soon as its last page is gone
    pub const ENDS: u8 = 2;
    pub const SETTINGS: u8 = 3;
}

/// Values of `fixed::LEAVE`.
mod leave {
    pub const NO: i16 = 0;
    pub const TO_NEXT_LEVEL: i16 = 1;
    /// new lives and health in the same level. Nothing in the program asks for it
    pub const FRESH_START: i16 = 2;
}

/// Lets everything happen for one step. False: the game ends.
pub fn step(w: &mut World) -> bool {
    let now = w.m.i32(CLOCK).wrapping_add(2);
    let length = now.wrapping_sub(w.m.i32(CLOCK_BEFORE));
    w.m.set_i32(CLOCK, now);
    w.m.set_i32(fixed::STEP_TIME, length);
    w.m.set_i32(CLOCK_BEFORE, now);

    pads::step(w);
    hands::step(w.m);
    far_things::begin_step(w.m);
    let things = w.m.i32(THINGS);
    crate::gen::f_00447d40(w.m, w.sim, w.out, things);
    far_things::end_step();
    // The original gives a number here that is always 0: nothing in the program sets it to anything else.
    w.out.sound_update(w.m, 0);
    w.out.music_update(w.m);

    if w.m.u8(LEVEL_RUNS) != 0 {
        if w.m.i16(fixed::LEAVE) == leave::NO {
            saves::step(w);
        }
        look_after_pause(w);
        match w.m.i16(fixed::LEAVE) {
            leave::TO_NEXT_LEVEL => return next_level(w),
            leave::FRESH_START => {
                fresh_start(w);
                return true;
            }
            _ => {}
        }
    }
    count_step(w.m);
    true
}

/// Counts the step for the picture: how many there were without one, and which half of a double step the next one is.
fn count_step(m: &mut Mem) {
    for at in [HALF, WITHOUT_PICTURE] {
        let steps = m.u16(at).wrapping_add(1);
        m.set_u16(at, steps);
    }
}

/// The sound system: it is not a part of the game's memory.
mod device {
    use super::World;

    pub fn stop_music(w: &mut World) {
        w.out.sound_call(w.m, 0x41d5c0, &[]);
    }
}

/// Opens and closes the pause menu, as the keyboard and the menu's own script ask for it.
fn look_after_pause(w: &mut World) {
    if !pause_makes_sense(w.m) {
        forget_wishes(w.m);
        w.out.music_select(w.m);
        return;
    }
    match w.m.u8(PAUSE) {
        pause::NONE if w.m.i32(PAUSE_WANTED) != 0 => {
            // The next four variables of the script; the menu begins with these values.
            const FOR_THE_MENU: u32 = PAUSE + 1;
            hide_counters(w);
            crate::gen::f_00449d80(w.m, w.sim, w.out);
            w.m.set_u8(PAUSE, pause::MENU);
            for (i, value) in [0, 1, 0, 1].into_iter().enumerate() {
                w.m.set_u8(FOR_THE_MENU + i as u32, value);
            }
            go_quiet(w);
        }
        pause::NONE if w.m.i32(SETTINGS_WANTED) != 0 => {
            hide_counters(w);
            w.m.set_u8(PAUSE, pause::SETTINGS);
            go_quiet(w);
        }
        pause::NONE => w.out.music_select(w.m),
        pause::ENDS => {
            const PAGE_IS_OPEN: u32 = 0x4b3fc0;
            if w.m.i32(PAGE_IS_OPEN) == 0 {
                end_pause(w);
                forget_wishes(w.m);
                w.out.music_restart(w.m);
                w.out.stream_pause(w.m);
                w.out.music_select(w.m);
            }
        }
        _ => {
            forget_wishes(w.m);
            device::stop_music(w);
        }
    }
}

/// A menu that is open is looked after in any case; a new one can come only in a level that lets itself be paused, and not during a fade,
/// a scene or speech.
fn pause_makes_sense(m: &Mem) -> bool {
    /// the first variable of the level's script; the title for example sets it
    const NO_PAUSE: u32 = 0x4b2260;
    const PAUSE_ALLOWED: u32 = 1;
    const STANDS_STILL: u32 = 0x300;
    if m.u8(NO_PAUSE) != 0 {
        return false;
    }
    let camera = m.u32(fixed::CAMERA_FLAGS);
    let is_scene = camera & STANDS_STILL != 0 && camera & PAUSE_ALLOWED == 0 || Progress::of(m).film_bars(m) != 0;
    m.u8(PAUSE) != pause::NONE || m.u8(fixed::FADE) == 0 && !is_scene && m.u8(fixed::SPEECH) == 0
}

fn forget_wishes(m: &mut Mem) {
    m.set_i32(PAUSE_WANTED, 0);
    m.set_i32(SETTINGS_WANTED, 0);
}

fn go_quiet(w: &mut World) {
    device::stop_music(w);
    w.out.stream_update(w.m);
}

fn hide_counters(w: &mut World) {
    let counters = w.m.u32(COUNTERS);
    crate::gen::f_00449d60(w.m, w.sim, w.out, counters);
}

/// Back to the game. What is still held counts as used up, so the button that closed the menu does nothing in the game.
fn end_pause(w: &mut World) {
    w.m.set_u8(PAUSE, pause::NONE);
    pads::use_up(w.m);
    hide_counters(w);
}

/// Leaves the level: nothing is paused, and no one speaks any more.
fn end_level(w: &mut World) {
    end_pause(w);
    w.m.set_i32(PAUSE_WANTED, 0);
    w.m.set_u8(fixed::SPEECH, 0);
    w.out.music_update(w.m);
}

fn fresh_start(w: &mut World) {
    end_level(w);
    w.m.set_i16(fixed::LEAVE, leave::NO);
    Progress::of(w.m).refill(w.m);
    count_step(w.m);
    begin_counting(w);
}

/// Gets dark, loads the next level and gets light in it. False: the game ends.
fn next_level(w: &mut World) -> bool {
    end_level(w);
    count_step(w.m);
    fade::from_light(w.m, GETS_DARK, FADE_SPEED);
    w.m.set_u8(LEVEL_RUNS, 0);
    main_loop::draw(w);
    run_until_faded(w);
    w.m.set_i16(fixed::LEAVE, leave::NO);
    let progress = Progress::of(w.m);
    progress.set_demo(w.m, 0);
    if progress.level(w.m) < 0 {
        return true;
    }
    if !load(w) {
        return false;
    }
    // `WITHOUT_PICTURE` does not go on with it here.
    let half = w.m.u16(HALF).wrapping_add(1);
    w.m.set_u16(HALF, half);
    fade::from_dark(w.m, GETS_LIGHT, FADE_SPEED);
    w.m.set_u8(LEVEL_RUNS, 0);
    w.m.set_i32(LATE, 0);
    if warm_up(w) {
        main_loop::build(w);
        run_until_faded(w);
    }
    begin_counting(w);
    true
}

/// Steps with pictures until the fade is over. If the player closes the game meanwhile it breaks off, and `LEVEL_RUNS` stays 0.
fn run_until_faded(w: &mut World) {
    while w.m.u8(fixed::FADE) as i8 > 0 {
        if !main_loop::show_and_wait(w) || !main_loop::step(w) {
            return;
        }
        // The fade goes on with each picture that is built. Without one it does so here.
        if !main_loop::draw(w) {
            fade::step(w.m);
        }
    }
    w.out.present(w.m);
    w.m.set_u8(LEVEL_RUNS, 1);
}

/// Loads the level the game goes to. Some levels come with a picture, and that one stays for three seconds at least.
/// False: loading has ended the game.
fn load(w: &mut World) -> bool {
    const LOADED: u32 = 0x4b3650;
    const PICTURE_STAYS: u32 = 3000;
    let progress = Progress::of(w.m);
    let began = w.out.ticks(w.m);
    let level = progress.level(w.m) as u32;
    // Only our own menus ask for it.
    w.m.set_u16(LOADED, level as u16);
    w.out.level_prepare(w.m, level);
    w.out.render_reset(w.m);
    w.m.set_i32(fixed::STEP_TIME, 0);
    w.m.set_i32(CLOCK_BEFORE, 0);
    w.m.set_i32(CLOCK, 1);
    let level = progress.level(w.m) as u16;
    far_things::level_is_loaded();
    menus::level_is_loaded(w);
    w.out.level_load(w.m, level as u32);
    if w.m.i32(fixed::RUNNING) == 0 {
        return false;
    }
    if has_picture_to_look_at(Progress::of(w.m).level(w.m)) {
        let took = w.out.ticks(w.m).wrapping_sub(began);
        if (took as i32) < PICTURE_STAYS as i32 {
            w.out.sleep(w.m, PICTURE_STAYS.wrapping_sub(took));
        }
    }
    true
}

fn has_picture_to_look_at(level: i32) -> bool {
    matches!(level, 0x02 | 0x06 | 0x07 | 0x28 | 0x2c | 0x31 | 0x32 | 0x34..=0x36 | 0x39..=0x43 | 0x45 | 0x46)
}

/// Three steps in the dark, so that everything has found its place when the first picture comes. False: the game ends.
fn warm_up(w: &mut World) -> bool {
    for _ in 0..2 {
        if !main_loop::step(w) {
            return false;
        }
        begin_double_step(w.m);
        main_loop::keep_up(w);
    }
    fade::step(w.m);
    main_loop::step(w)
}

/// The loading has cost time that must not be made up for: the clock for the steps begins anew.
fn begin_counting(w: &mut World) {
    /// steps in a row that were late
    const LATE_IN_A_ROW: u32 = 0x4b1924;
    const NOW: u32 = 0x7c9600;
    const LAST_STEP_AT: u32 = 0x7c95e8;
    for at in [count::STEPS, count::LEFT_OUT, LATE, LATE_IN_A_ROW] {
        w.m.set_i32(at, 0);
    }
    w.out.qpc(w.m);
    w.m.move_bytes(LAST_STEP_AT, NOW, 8);
}

#[cfg(test)]
mod tests {
    use super::super::script::tests::{memory, Nothing, BLOCK};
    use super::*;
    use crate::Sim;

    fn look(m: &mut Mem) -> usize {
        let mut out = Nothing::default();
        look_after_pause(&mut World { m, sim: &Sim {}, out: &mut out });
        out.sounds.len()
    }

    #[test]
    fn no_new_pause_in_a_scene() {
        let mut m = memory();
        m.set_i32(SETTINGS_WANTED, 1);
        m.set_u32(fixed::CAMERA_FLAGS, 0x100);
        assert_eq!((look(&mut m), m.u8(PAUSE), m.i32(SETTINGS_WANTED)), (0, pause::NONE, 0));
        m.set_i32(SETTINGS_WANTED, 1);
        m.set_u32(fixed::CAMERA_FLAGS, 0x101);
        assert_eq!((look(&mut m), m.u8(PAUSE)), (1, pause::SETTINGS));
        // An open menu stays, whatever the camera does.
        m.set_u8(BLOCK + 0x10076, 1);
        assert_eq!((look(&mut m), m.u8(PAUSE)), (1, pause::SETTINGS));
    }

    #[test]
    fn the_pause_waits_for_its_last_page() {
        let mut m = memory();
        m.set_u8(PAUSE, pause::ENDS);
        m.set_i32(0x4b3fc0, 1);
        look(&mut m);
        assert_eq!(m.u8(PAUSE), pause::ENDS);
        m.set_i32(0x4b3fc0, 0);
        look(&mut m);
        assert_eq!(m.u8(PAUSE), pause::NONE);
    }
}
