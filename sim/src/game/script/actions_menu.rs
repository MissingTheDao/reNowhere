//! The rows of the game's menus and what they set: picture, sound, and the way it is drawn.
//!
//! A menu works on its rows only. The page of the picture first copies them to a set of its own, and `apply_display` hands that set over.
use super::actions_sound::use_music_volume;
use super::fields::{fixed, Mode, Row};
use super::{Script, World};
use crate::mem::Mem;

/// The settings the game saves.
mod setting {
    pub const RENDERER: u32 = 0x9ca824;
    /// what was found out about the graphics card; see `NONE` and `ONLY_FULLSCREEN`
    pub const CARD: u32 = 0x9ca82c;
    pub const WIDTH: u32 = 0x9ca830;
    pub const HEIGHT: u32 = 0x9ca834;
    pub const FULLSCREEN: u32 = 0x9ca838;
    pub const VIEW_DISTANCE: u32 = 0x9ca83c;
    pub const EFFECTS: u32 = 0x9ca850;
    pub const MUSIC: u32 = 0x9ca854;

    /// values of `CARD`
    pub const NONE: i32 = 0;
    pub const ONLY_FULLSCREEN: i32 = 2;
}

/// What the page of the picture has chosen but not yet applied.
mod wish {
    pub const WIDTH: u32 = 0x4b3e60;
    pub const HEIGHT: u32 = 0x4b3e64;
    pub const VIEW_DISTANCE: u32 = 0x4b3e68;
    pub const FULLSCREEN: u32 = 0x4b3e6c;
    pub const RENDERER: u32 = 0x4b3e70;
}

const SCREEN_WIDTH: u32 = 0x7c95e4;
const SCREEN_HEIGHT: u32 = 0x7c95e0;

fn row(m: &Mem, s: Script) -> Row {
    Row::number(s.target(m) as u32)
}

/// The script's row, if it is one of those the game has. Only the actions that move the choice look.
fn known_row(m: &Mem, s: Script) -> Option<Row> {
    (s.target(m) <= Row::LAST).then(|| row(m, s))
}

impl Row {
    /// The next choice; after the last comes the first.
    pub fn go_on(self, m: &mut Mem) {
        let value = self.value(m);
        let last = self.count(m).wrapping_sub(1);
        self.set_value(m, if value < last { value + 1 } else { 0 });
    }

    pub fn go_back(self, m: &mut Mem) {
        let value = self.value(m);
        let from = if value > 0 { value } else { self.count(m) };
        self.set_value(m, from.wrapping_sub(1));
    }

    /// Another choice, but only if the row shows one of its choices now.
    pub fn choose(self, m: &mut Mem, new: i32) {
        let value = self.value(m);
        if value >= 0 && value <= self.count(m).wrapping_sub(1) {
            self.set_value(m, new);
        }
    }

    /// How many choices the row has. 20 and more count as none.
    pub fn use_count(self, m: &mut Mem, count: i32) {
        self.set_count(m, if count < 20 { count } else { 0 });
    }
}

/// 102: the next choice; after the last comes the first.
pub fn next(m: &mut Mem, s: Script) {
    if let Some(row) = known_row(m, s) {
        row.go_on(m);
    }
}

/// 103
pub fn previous(m: &mut Mem, s: Script) {
    if let Some(row) = known_row(m, s) {
        row.go_back(m);
    }
}

/// 104: the choice of the argument, but only if the row shows one of its choices now.
pub fn choose(m: &mut Mem, s: Script) {
    if let Some(row) = known_row(m, s) {
        let new = s.argument(m) as i32;
        row.choose(m, new);
    }
}

/// 105: how many choices the row has. 20 and more count as none.
pub fn set_count(m: &mut Mem, s: Script) {
    if let Some(row) = known_row(m, s) {
        let count = s.argument(m) as i32;
        row.use_count(m, count);
    }
}

/// 109: the row is available only while another one, the argument, shows a value of its own ...
pub fn set_depends_on(m: &mut Mem, s: Script) {
    let (row, other) = (row(m, s), s.argument(m) as i32);
    row.set_depends_on(m, other);
}

/// 110: ... and this is the value.
pub fn set_depends_value(m: &mut Mem, s: Script) {
    let (row, value) = (row(m, s), s.argument(m) as i32);
    row.set_depends_value(m, value);
}

/// One size down, and on down to one that is usable. Without any the row is left below 0.
fn go_down(m: &mut Mem, row: Row) {
    loop {
        let size = row.value(m);
        row.set_value(m, size.wrapping_sub(1));
        // The original looks at the usable mark of the number -1, too.
        if size < 0 || Mode::number(m, size.wrapping_sub(1)).is_usable(m) {
            return;
        }
    }
}

/// 106: the next smaller size of the picture that is usable. If there is none the row stays as it is.
pub fn smaller_picture(m: &mut Mem, s: Script) {
    let row = row(m, s);
    take_smaller(m, row);
}

pub fn take_smaller(m: &mut Mem, row: Row) {
    let old = row.value(m);
    if old <= 0 {
        return;
    }
    go_down(m, row);
    if row.value(m) < 0 {
        row.set_value(m, old);
    }
}

/// 107: the next larger size. In a window also one that is not marked as usable will do if it does not fit on the screen; the original
/// compares both sides of it with the screen's width.
pub fn larger_picture(m: &mut Mem, s: Script) {
    let row = row(m, s);
    take_larger(m, row);
}

pub fn take_larger(m: &mut Mem, row: Row) {
    let old = row.value(m);
    if old >= Mode::COUNT - 1 {
        return;
    }
    let in_window = m.u8(wish::FULLSCREEN) == 0;
    let screen = m.i32(SCREEN_WIDTH);
    let mut size = old.wrapping_add(1);
    while size < Mode::COUNT + 1 {
        let mode = Mode::number(m, size);
        if mode.is_usable(m) || in_window && (mode.width(m) >= screen || mode.height(m) >= screen) {
            break;
        }
        size = size.wrapping_add(1);
    }
    row.set_value(m, if size < Mode::COUNT { size } else { old });
}

/// 108: the row shows the size in the settings; if that is none of the list it stays as it is.
pub fn read_picture_size(m: &mut Mem, s: Script) {
    let row = row(m, s);
    show_picture_size(m, row);
}

pub fn show_picture_size(m: &mut Mem, row: Row) {
    let (width, height) = (m.i32(setting::WIDTH), m.i32(setting::HEIGHT));
    let found = (0..Mode::COUNT).find(|&i| {
        let mode = Mode::number(m, i);
        mode.width(m) == width && mode.height(m) == height
    });
    if let Some(size) = found {
        row.set_value(m, size);
    }
}

/// 111
pub fn read_fullscreen(m: &mut Mem, s: Script) {
    let row = row(m, s);
    show_fullscreen(m, row);
}

pub fn show_fullscreen(m: &mut Mem, row: Row) {
    let on = m.i32(setting::FULLSCREEN) != 0;
    row.set_value(m, on as i32);
}

/// 112
pub fn read_view_distance(m: &mut Mem, s: Script) {
    let row = row(m, s);
    show_view_distance(m, row);
}

pub fn show_view_distance(m: &mut Mem, row: Row) {
    let distance = m.i32(setting::VIEW_DISTANCE);
    row.set_value(m, distance);
}

/// 113: the row shows the way of drawing that is used now, in another order than the game's own numbers.
pub fn read_renderer(m: &mut Mem, s: Script) {
    let row = row(m, s);
    show_renderer(m, row);
}

pub fn show_renderer(m: &mut Mem, row: Row) {
    const IN_USE: u32 = 0x4ac094;
    let choice = match m.i32(IN_USE) {
        2 => 0,
        0 => 1,
        1 => 2,
        _ => return,
    };
    row.set_value(m, choice);
}

/// Notes the size with this number for `apply_display`.
fn wish_for_size(m: &mut Mem, size: i32) {
    let mode = Mode::number(m, size);
    let (width, height) = (mode.width(m), mode.height(m));
    m.set_i32(wish::WIDTH, width);
    m.set_i32(wish::HEIGHT, height);
}

/// 114
pub fn take_picture_size(m: &mut Mem, s: Script) {
    let row = row(m, s);
    wish_for_picture_size(m, row);
}

pub fn wish_for_picture_size(m: &mut Mem, row: Row) {
    let size = row.value(m);
    wish_for_size(m, size);
}

/// 115
pub fn take_view_distance(m: &mut Mem, s: Script) {
    let row = row(m, s);
    wish_for_view_distance(m, row);
}

pub fn wish_for_view_distance(m: &mut Mem, row: Row) {
    let distance = row.value(m);
    m.set_i32(wish::VIEW_DISTANCE, distance);
}

/// 116: a card that knows no window decides for itself.
pub fn take_fullscreen(m: &mut Mem, s: Script) {
    let row = row(m, s);
    wish_for_fullscreen(m, row);
}

pub fn wish_for_fullscreen(m: &mut Mem, row: Row) {
    if m.i32(setting::CARD) == setting::ONLY_FULLSCREEN {
        m.set_u8(wish::FULLSCREEN, 1);
        row.set_value(m, 1);
    } else {
        let on = row.value(m) as u8;
        m.set_u8(wish::FULLSCREEN, on);
    }
}

/// 117
pub fn take_renderer(m: &mut Mem, s: Script) {
    let row = row(m, s);
    wish_for_renderer(m, row);
}

pub fn wish_for_renderer(m: &mut Mem, row: Row) {
    let renderer = row.value(m);
    m.set_i32(wish::RENDERER, renderer);
}

/// 118: takes over what the page of the picture has chosen, saves it, and ends the run so that the picture is set up anew. A window has to
/// be smaller than the screen in at least one direction; if it is not, the row goes down to a size that is.
pub fn apply_display(w: &mut World, s: Script) {
    let row = row(w.m, s);
    apply_display_from(w, row);
}

pub fn apply_display_from(w: &mut World, row: Row) {
    const NEW_PICTURE: i32 = 0x13;
    let m = &mut *w.m;
    if m.u8(wish::FULLSCREEN) == 0 {
        while m.i32(wish::WIDTH) >= m.i32(SCREEN_WIDTH) && m.i32(wish::HEIGHT) >= m.i32(SCREEN_HEIGHT) {
            go_down(m, row);
            let size = row.value(m);
            wish_for_size(m, size);
        }
    }
    let (width, height, distance) = (m.i32(wish::WIDTH), m.i32(wish::HEIGHT), m.i32(wish::VIEW_DISTANCE));
    let fullscreen = m.u8(wish::FULLSCREEN) as i8;
    m.set_i32(setting::HEIGHT, height);
    m.set_i32(setting::FULLSCREEN, fullscreen as i32);
    m.set_i32(setting::WIDTH, width);
    m.set_i32(setting::VIEW_DISTANCE, distance);
    mark_usable_sizes(w);

    let m = &mut *w.m;
    if m.i32(setting::CARD) == setting::NONE && m.i32(wish::RENDERER) == 2 {
        // Without a card its way of drawing cannot be chosen.
        let now = m.i32(setting::RENDERER);
        m.set_i32(wish::RENDERER, now);
    }
    let renderer = match m.i32(wish::RENDERER) {
        0 => Some(2),
        1 => Some(0),
        2 => Some(1),
        _ => None,
    };
    if let Some(renderer) = renderer {
        m.set_i32(setting::RENDERER, renderer);
    }
    w.out.save_config(w.m);
    stop_running(w.m, NEW_PICTURE);
}

/// Works out the list of sizes for the card and for a window or the whole screen.
fn mark_usable_sizes(w: &mut World) {
    crate::gen::f_00409990(w.m, w.sim, w.out);
}

/// Ends the game's run with a reason and remembers what it did before.
pub fn stop_running(m: &mut Mem, reason: i32) {
    let before = m.i32(fixed::RUNNING);
    m.set_i32(fixed::RAN_BEFORE, before);
    m.set_i32(fixed::RUNNING, reason);
}

/// 119: while the row of the target shows anything but 0, the row of the argument goes no higher than the sixth size.
pub fn limit_picture_size(m: &mut Mem, s: Script) {
    let sizes = Row::number(s.argument(m) as u32);
    let row = row(m, s);
    limit_size(m, row, sizes);
}

pub fn limit_size(m: &mut Mem, row: Row, sizes: Row) {
    const HIGHEST: i32 = 5;
    if row.value(m) != 0 && sizes.value(m) > HIGHEST {
        sizes.set_value(m, HIGHEST);
    }
}

/// 120 yes, 121 no: one of the menu's own screens is open.
pub fn set_submenu(m: &mut Mem, open: bool) {
    m.set_i32(0x4b3fc0, open as i32);
}

/// 122: the music has steps of 5 and is meant to be between 50 and 100. After 95 comes 0 in the original, not 50.
pub fn music_louder(w: &mut World) {
    let v = w.m.i32(setting::MUSIC);
    set_music(w, if v < 95 { v.wrapping_add(5) } else { 0 });
}

/// 123: after 50 comes 100.
pub fn music_softer(w: &mut World) {
    let v = w.m.i32(setting::MUSIC);
    set_music(w, if v > 50 { v - 5 } else { 100 });
}

fn set_music(w: &mut World, volume: i32) {
    w.m.set_i32(setting::MUSIC, volume);
    use_music_volume(w);
    w.out.save_config(w.m);
}

/// 124: the effects have steps of 10; after 100 comes 0.
pub fn effects_louder(w: &mut World) {
    let v = w.m.i32(setting::EFFECTS);
    set_effects(w, if v < 100 { v.wrapping_add(10) } else { 0 });
}

/// 125
pub fn effects_softer(w: &mut World) {
    let v = w.m.i32(setting::EFFECTS);
    set_effects(w, if v > 0 { v - 10 } else { 100 });
}

fn set_effects(w: &mut World, volume: i32) {
    w.m.set_i32(setting::EFFECTS, volume);
    w.out.save_config(w.m);
}

/// 126: 50 to 100 are shown as 0 to 10, less than that as a negative number.
pub fn read_music(m: &mut Mem, s: Script) {
    let row = row(m, s);
    show_music(m, row);
}

pub fn show_music(m: &mut Mem, row: Row) {
    let volume = m.i32(setting::MUSIC);
    row.set_value(m, volume / 5 - 10);
}

/// 127: 0 to 100 are shown as 0 to 10.
pub fn read_effects(m: &mut Mem, s: Script) {
    let row = row(m, s);
    show_effects(m, row);
}

pub fn show_effects(m: &mut Mem, row: Row) {
    let volume = m.i32(setting::EFFECTS);
    row.set_value(m, volume / 10);
}

#[cfg(test)]
mod tests {
    use super::super::tests::{act, memory};
    use super::*;

    const ROW: Row = Row(0x4b3e80 + 0x30);

    /// The eight sizes with these marks; the screen has 800 by 600.
    fn sizes(usable: [u8; 8]) -> Mem {
        let mut m = memory();
        for (i, (width, height)) in [(320, 200), (320, 240), (400, 300), (512, 384), (640, 480), (800, 600), (1024, 768), (1280, 1024)].into_iter().enumerate() {
            let mode = Mode::number(&m, i as i32);
            mode.set_width(&mut m, width);
            mode.set_height(&mut m, height);
            mode.set_usable(&mut m, usable[i]);
        }
        m.set_i32(SCREEN_WIDTH, 800);
        m.set_i32(SCREEN_HEIGHT, 600);
        m
    }

    #[test]
    fn choices_go_round() {
        let mut m = memory();
        act(&mut m, 105, 3, 3);
        for expected in [1, 2, 0] {
            act(&mut m, 102, 0, 3);
            assert_eq!(ROW.value(&m), expected);
        }
        act(&mut m, 103, 0, 3);
        assert_eq!(ROW.value(&m), 2);
        act(&mut m, 104, 1, 3);
        assert_eq!(ROW.value(&m), 1);
        ROW.set_value(&mut m, 3);
        act(&mut m, 104, 1, 3);
        assert_eq!(ROW.value(&m), 3);
        act(&mut m, 105, 20, 3);
        assert_eq!(ROW.count(&m), 0);
        act(&mut m, 105, 7, 21); // no such row
        assert_eq!(Row::number(21).count(&m), 0);
    }

    #[test]
    fn sizes_that_do_not_work_are_left_out() {
        let mut m = sizes([0, 1, 0, 0, 1, 0, 0, 0]);
        ROW.set_value(&mut m, 4);
        act(&mut m, 106, 0, 3);
        assert_eq!(ROW.value(&m), 1);
        act(&mut m, 106, 0, 3); // nothing below
        assert_eq!(ROW.value(&m), 1);
        m.set_u8(wish::FULLSCREEN, 1);
        act(&mut m, 107, 0, 3);
        assert_eq!(ROW.value(&m), 4);
        act(&mut m, 107, 0, 3); // nothing above
        assert_eq!(ROW.value(&m), 4);
        m.set_u8(wish::FULLSCREEN, 0);
        act(&mut m, 107, 0, 3); // in a window the first that fills the screen
        assert_eq!(ROW.value(&m), 5);
    }

    #[test]
    fn settings_and_rows() {
        let mut m = sizes([1; 8]);
        m.set_i32(setting::WIDTH, 640);
        m.set_i32(setting::HEIGHT, 480);
        act(&mut m, 108, 0, 3);
        assert_eq!(ROW.value(&m), 4);
        act(&mut m, 114, 0, 3);
        assert_eq!((m.i32(wish::WIDTH), m.i32(wish::HEIGHT)), (640, 480));
        for (in_use, choice) in [(2, 0), (0, 1), (1, 2), (0x10, 2)] {
            m.set_i32(0x4ac094, in_use);
            act(&mut m, 113, 0, 3);
            assert_eq!(ROW.value(&m), choice);
        }
        m.set_i32(setting::CARD, setting::ONLY_FULLSCREEN);
        ROW.set_value(&mut m, 0);
        act(&mut m, 116, 0, 3);
        assert_eq!((ROW.value(&m), m.u8(wish::FULLSCREEN)), (1, 1));
    }

    #[test]
    fn volumes() {
        for (action, place, before, after) in [(122, setting::MUSIC, 90, 95), (122, setting::MUSIC, 95, 0), (123, setting::MUSIC, 55, 50), (123, setting::MUSIC, 50, 100), (124, setting::EFFECTS, 90, 100), (124, setting::EFFECTS, 100, 0), (125, setting::EFFECTS, 10, 0), (125, setting::EFFECTS, 0, 100)] {
            let mut m = memory();
            m.set_i32(place, before);
            let out = act(&mut m, action, 0, 0);
            assert_eq!((m.i32(place), out.saved, out.sounds.len()), (after, 1, (place == setting::MUSIC) as usize), "action {action}");
        }
        let mut m = memory();
        m.set_i32(setting::MUSIC, 75);
        m.set_i32(setting::EFFECTS, 70);
        act(&mut m, 126, 0, 3);
        assert_eq!(ROW.value(&m), 5);
        act(&mut m, 127, 0, 3);
        assert_eq!(ROW.value(&m), 7);
    }
}
