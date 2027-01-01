//! The start of the game: the makers' signs, the numbers of a new game, and the first level. The window and the renderer are there already.
use super::entering::{self, Textures};
use super::loader::{self, packs, Renderer};
use super::main_loop::HALF;
use super::pads::recorder;
use super::picture::screen;
use super::saves::Progress;
use super::script::fields::fixed;
use super::sound::{music, speech};
use super::step::{CLOCK, CLOCK_BEFORE};
use super::{command_line, config, floor, pacing, pad_port, World};
use crate::mem::Mem;

/// What the start needs from outside of this folder.
#[derive(Clone, Copy)]
pub struct Program {
    pub renderer: Renderer,
    pub textures: Textures,
}

/// Prepares everything and loads the first level. If that fails, or the player closes the window meanwhile, `fixed::RUNNING` or the host tells it.
pub fn start(w: &mut World, program: &Program) {
    entering::set_up(w, &program.textures);
    entering::begin_view(w);
    if w.m.i32(command_line::set::SHOW_SIGNS) != 0 && !show_signs(w, &program.renderer) {
        return;
    }
    w.m.set_u8(config::FIRST_TIME, 0);
    config::write_first_time(w);

    let level = first_level(w);
    let progress = Progress::of(w.m);
    progress.set_level(w.m, level);
    if level == 0 {
        screen::use_letters_of_level_0(w.m);
    }
    pad_port::use_layout(w.m);
    progress.empty(w.m);
    progress.use_language_of_settings(w.m);
    prepare_recorder(w, level);

    w.m.set_i32(fixed::RUNNING, 1);
    load(w, level, program);
}

/// The signs of the three makers. False: the player closed the window.
fn show_signs(w: &mut World, renderer: &Renderer) -> bool {
    /// Their numbers in the list of the levels.
    const SIGNS: [i32; 3] = [0x4e, 0x4f, 0x50];
    SIGNS.into_iter().all(|sign| show_sign(w, sign, renderer))
}

/// Shows a sign for three seconds, or until a key is pressed; when the game runs for the first time a key does not count.
///
/// The picture is painted as often as the computer can. In the port the host lets it wait for the screen.
fn show_sign(w: &mut World, sign: i32, renderer: &Renderer) -> bool {
    const MILLISECONDS: u32 = 3000;
    /// 1 = a key was pressed; the window sets it
    const KEY: u32 = 0x7c95f8;
    /// the renderer's function that wipes the picture
    const WIPE: u32 = 0x4b1a80;
    w.m.set_i32(KEY, 0);
    entering::load_logo(w, sign, renderer);
    let end = w.out.ticks(w.m).wrapping_add(MILLISECONDS);
    crate::kinds::indirect(w.m, w.sim, w.out, WIPE, &[]);
    while w.out.ticks(w.m) < end {
        packs::show_progress(w);
        if w.out.pump(w.m) != 0 {
            return false;
        }
        if w.m.i32(KEY) != 0 && w.m.u8(config::FIRST_TIME) == 0 {
            break;
        }
    }
    true
}

/// The level of the command line, else the one with the choice of the language.
fn first_level(w: &mut World) -> i32 {
    const LANGUAGE: i32 = 2;
    if w.m.u8(command_line::set::LEVEL) == 0 {
        LANGUAGE
    } else {
        w.out.str_atoi(w.m, command_line::set::LEVEL) as i32
    }
}

/// The developers' recorder plays in level 0 only, but records everywhere.
fn prepare_recorder(w: &mut World, level: i32) {
    if level == 0 && w.m.u32(recorder::STATE) == recorder::PLAYS {
        recorder::play(w, command_line::set::RECORDING);
    }
    if w.m.u32(recorder::STATE) == recorder::RECORDS {
        recorder::begin(w.m);
    }
}

fn load(w: &mut World, level: i32, program: &Program) {
    const LOADED: u32 = 0x4b3650;
    const FLOORS: u32 = 0x4b2490;
    const THINGS: u32 = 0x4b3740;
    const DICE: u32 = 0x4ae610;

    const WITH_A_BAR: u8 = 1;
    // A bar with the progress is asked for, but the next call takes that back.
    w.m.set_u8(packs::MODE, WITH_A_BAR);
    w.m.set_u16(LOADED, level as u16);
    entering::prepare(w, level, &program.renderer, &program.textures);
    if !loader::load(w, level as i16, &program.renderer) {
        w.m.set_i32(fixed::RUNNING, 0);
        return;
    }
    let floors = w.m.u32(FLOORS);
    floor::set_up(w.m, floors);
    // Every game begins with the same dice.
    w.m.set_u32(DICE, 1);
    // Through its entry: the host counts these calls.
    let things = w.m.i32(THINGS);
    crate::gen::f_00447d40(w.m, w.sim, w.out, things);
    music::allow_all_tracks(w.m);
    music::use_volume(w);
    music::choose(w);
    speech::open(w, program.renderer.speech_language);
    begin_clocks(w.m);
    pacing::set_up(w);
}

fn begin_clocks(m: &mut Mem) {
    let half = m.i16(HALF).wrapping_add(1);
    m.set_i16(HALF, half);
    for (at, v) in [(fixed::STEP_TIME, 0), (CLOCK_BEFORE, 0), (CLOCK, 1)] {
        m.set_i32(at, v);
    }
}
