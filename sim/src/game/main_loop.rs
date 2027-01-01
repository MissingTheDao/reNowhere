//! The frame around the steps: a step, its picture, and the wait for the next one. Setting up and ending the program is the host's work.
//!
//! The order and the number of the calls to the host are fixed: a recording holds the answers of the clock and of the pad in the order
//! in which they were asked for.
use super::script::fields::fixed;
use super::picture::eye::distance;
use super::picture::{crowding, view};
use super::{awake, better, World};
use crate::mem::Mem;

/// Which half of a double step it is; the first (0) is the one with a picture.
pub const HALF: u32 = 0x4b2368;
/// Steps since the last picture.
pub const WITHOUT_PICTURE: u32 = 0x4b39b0;
/// 1 = the game is late, and this step gets no picture. The wait for the next step decides it.
pub const LATE: u32 = 0x4b1d00;

/// What has been done since the last change of level.
pub mod count {
    pub const STEPS: u32 = 0x4b18f0;
    /// pictures the window was asked to paint
    pub const SHOWN: u32 = 0x4b18f4;
    pub const LEFT_OUT: u32 = 0x4b18f8;
    /// pictures built; never set back
    pub const BUILT: u32 = 0x4b18fc;
}

/// The things of the level that take part in it now.
const ACTIVE: u32 = 0x4b39ac;
/// The things of the counters.
pub const COUNTERS: u32 = 0x4b2164;

/// One round of the loop. The host calls it as long as `fixed::RUNNING` is 1; a round that ends the game sets that to 0.
pub fn turn(w: &mut World) {
    if may_run(w) && !(step(w) && step_was_shown(w)) {
        w.m.set_i32(fixed::RUNNING, 0);
        return;
    }
    // The original does not look at the answer here: only a step and the wait after it can end the game.
    w.out.pump(w.m);
}

/// The game stands still while another window is in front, except while music or speech changes. In Modern the player can let it go on.
fn may_run(w: &mut World) -> bool {
    w.out.foreground(w.m) != 0 || w.m.u8(fixed::SPEECH) != 0
}

/// One step, through its entry: the recordings and the comparison with the original count the steps there, those within a step, too.
pub fn step(w: &mut World) -> bool {
    crate::gen::f_004065e0(w.m, w.sim, w.out) != 0
}

fn step_was_shown(w: &mut World) -> bool {
    draw(w);
    show_and_wait(w)
}

/// Builds the picture of the step that is done. If the game is late, only the placements that depend on it are kept up to date, and the
/// answer is false.
pub fn draw(w: &mut World) -> bool {
    if w.m.i32(LATE) == 0 {
        build(w);
        return true;
    }
    begin_double_step(w.m);
    keep_up(w);
    add_one(w.m, count::LEFT_OUT);
    false
}

/// What a step without a picture needs of one.
pub fn keep_up(w: &mut World) {
    let things = w.m.i32(ACTIVE);
    crate::gen::f_0040a530(w.m, w.sim, w.out, things);
}

/// Builds the picture: the camera, the placements of all parts, and then the lists of faces.
///
/// The makers of the faces are called through their entries, because the renderer tells by the running entry what a face belongs to.
pub fn build(w: &mut World) {
    const CORNERS: u32 = 0x623654;
    const FACES: u32 = 0x623650;
    const EYE: u32 = 0x4b38c0;
    const LISTS: u32 = 0x4e5e44;
    const NEXT_IN_LISTS: u32 = 0x4efb8c;
    const SHADOWS: u32 = 0x4b21a0;
    const LETTERS: u32 = 0x4b373c;
    w.m.set_i32(CORNERS, 0);
    w.m.set_i32(FACES, 0);
    // Four bytes, although the number has two: green and blue of the colour behind everything lie in the others and go to 0 as well.
    w.m.set_i32(HALF, 0);

    w.out.begin_build(w.m);
    crowding::begin_picture();
    awake::begin_picture(w.m);
    let wide = better::now().wide;
    if wide.is_some() {
        distance::forget(w.m);
    }
    view::aim(w.m, EYE, wide.map_or(1.0, |wide| wide.narrower));
    let things = w.m.i32(ACTIVE);
    crate::gen::f_0040a1f0(w.m, w.sim, w.out, things);

    let start = w.m.u32(LISTS);
    w.m.set_u32(NEXT_IN_LISTS, start);
    w.out.arena_reset(w.m);
    let counters = w.m.i32(COUNTERS);
    crate::gen::f_0044b370(w.m, w.sim, w.out, counters);
    let things = w.m.u32(ACTIVE);
    crate::gen::f_0044c4b0(w.m, w.sim, w.out, things);
    crate::gen::f_0044bb50(w.m, w.sim, w.out, SHADOWS as i32);
    let letters = w.m.u32(LETTERS);
    w.out.render_text(w.m, letters);
    add_one(w.m, count::BUILT);
}

/// Brings the picture on the screen and waits for the time of the next step. False: the player closes the game.
pub fn show_and_wait(w: &mut World) -> bool {
    begin_double_step(w.m);
    if w.m.i16(WITHOUT_PICTURE) < 1 {
        w.out.present(w.m);
    } else {
        if w.m.i32(LATE) == 0 {
            show(w);
            if w.out.pump(w.m) != 0 {
                return false;
            }
        }
        w.m.set_i16(WITHOUT_PICTURE, 0);
    }
    crate::gen::f_00406ee0(w.m, w.sim, w.out);
    add_one(w.m, count::STEPS);
    true
}

/// The window is asked to paint a picture with something in it; an empty one is shown directly.
fn show(w: &mut World) {
    const FACES_WAITING: u32 = 0x4e5e40;
    if w.m.i32(FACES_WAITING) < 1 {
        w.out.present(w.m);
    } else {
        w.out.redraw(w.m);
        add_one(w.m, count::SHOWN);
    }
}

pub fn begin_double_step(m: &mut Mem) {
    m.set_u16(HALF, 0);
}

fn add_one(m: &mut Mem, at: u32) {
    let sum = m.i32(at).wrapping_add(1);
    m.set_i32(at, sum);
}
