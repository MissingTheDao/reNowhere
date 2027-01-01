//! Getting dark and light between scenes, and the bars above and below a scene.
use super::super::World;
use super::things::Pass;
use super::faces::NEXT;
use crate::mem::Mem;

/// What is going on, one bit each; see `what`.
pub const WHAT: u32 = 0x4b3232;
const SPEED: u32 = 0x4b3236;
const LIGHT: u32 = 0x4b2388;
/// 0 = full light, 4096 = dark.
pub const DARKNESS: u32 = 0x4b3738;
const FULL: i16 = 0x1000;

mod what {
    pub const GETS_LIGHT: u8 = 0x01;
    pub const GETS_DARK: u8 = 0x02;
    pub const START_LIGHT: u8 = 0x04;
    pub const START_DARK: u8 = 0x08;
    pub const IS_LIGHT: u8 = 0x10;
    pub const IS_DARK: u8 = 0x20;
    /// only over the picture, and dark again after the light
    pub const OVER_PICTURE: u8 = 0x40;
}

/// The renderer's functions for a dark sheet over the picture: the fade's, the pause's and one of the bars.
const DARKEN: u32 = 0x4b1a5c;
pub const DARKEN_FOR_PAUSE: u32 = 0x4b1a60;
const BAR: u32 = 0x4b1a64;

/// Light is let in from the dark.
pub fn from_dark(m: &mut Mem, kind: u8, speed: u16) {
    begin(m, kind, speed, 0);
}

/// It gets dark from full light.
pub fn from_light(m: &mut Mem, kind: u8, speed: u16) {
    begin(m, kind, speed, FULL);
}

fn begin(m: &mut Mem, kind: u8, speed: u16, light: i16) {
    m.set_u8(WHAT, kind);
    m.set_u16(SPEED, speed);
    m.set_i16(LIGHT, light);
    m.set_i16(DARKNESS, FULL - light);
}

/// One step of a fade, and what it means for the colours.
pub fn step(m: &mut Mem) {
    const USUAL_SPEED: u16 = 0x100;
    const HELD: u32 = 0x4b2279;
    let before = m.i16(DARKNESS);
    let mut kind = m.u8(WHAT);
    if kind & what::START_LIGHT != 0 {
        from_dark(m, what::GETS_LIGHT, USUAL_SPEED);
        kind = what::GETS_LIGHT;
    } else if kind & what::START_DARK != 0 {
        from_light(m, what::GETS_DARK, USUAL_SPEED);
        kind = what::GETS_DARK;
    } else if m.u8(HELD) == 0 && kind & (what::GETS_DARK | what::GETS_LIGHT) != 0 {
        let (light, speed) = (m.i16(LIGHT), m.u16(SPEED) as i16);
        let dark = kind & what::GETS_DARK != 0;
        let end = if dark { 0 } else { FULL };
        if if dark { light < 1 } else { light >= FULL } {
            m.set_i16(LIGHT, end);
            m.set_i16(DARKNESS, FULL - end);
            kind = if dark {
                what::IS_DARK
            } else if kind & what::OVER_PICTURE == 0 {
                what::IS_LIGHT
            } else {
                kind & !what::GETS_LIGHT | what::GETS_DARK
            };
        } else {
            // The picture shows the light of the step before.
            m.set_i16(DARKNESS, FULL.wrapping_sub(light));
            m.set_i16(LIGHT, if dark { light.wrapping_sub(speed) } else { light.wrapping_add(speed) });
        }
    }
    if kind & (what::IS_LIGHT | what::IS_DARK) != 0 {
        kind = 0;
        m.set_i16(DARKNESS, 0);
    }
    m.set_u8(WHAT, kind);

    let darkness = m.i16(DARKNESS);
    if darkness != before {
        let light = 0x1000 - darkness as i32;
        set_light(m, 1, (light as f64 / 4096.0) as f32, (light / 16) as u16);
    }
}

fn set_light(m: &mut Mem, changes: i32, part: f32, byte: u16) {
    m.set_i32(0x4b1c48, changes);
    m.set_f32(0x467740, part);
    m.set_u16(0x467744, byte);
}

/// The dark sheet of a fade over the finished picture. The colours themselves stay as they are.
pub fn draw_darkness(w: &mut World) {
    if w.m.u8(WHAT) & what::OVER_PICTURE == 0 {
        return;
    }
    let light = 0x1000 - w.m.i16(DARKNESS) as i32;
    if light != 0 {
        let at = w.m.u32(NEXT);
        let end = crate::kinds::indirect(w.m, w.sim, w.out, DARKEN, &[at, light as u32]);
        w.m.set_u32(NEXT, end);
    }
    set_light(w.m, 0, 1.0, 0xff);
}

/// The bars of a scene. They come in when a script sets a small number, and go when it makes it negative.
pub fn draw_bars(w: &mut World, p: Pass) {
    const BARS_ARE_IN: u8 = 0x1e;
    let bars = w.m.u32(0x52fd00) + 0x10076;
    let state = w.m.u8(bars);
    if state == 0 {
        return;
    }
    let width = super::sheets::width_of_picture(w.m) as u16;
    let (height, flat_height) = (w.m.u16(0x4efb4e), w.m.u16(0x4efb5a));
    let goes_out = (state as i8) < 1;
    let part = (if goes_out { -(height as i32 * state as i8 as i32 / flat_height as i32) } else { height as i32 * state as i32 / flat_height as i32 }) as i16;
    let (sheet, half) = (p.0 + 0x38, (height >> 1) as i16);
    w.m.set_u32(sheet, 0);
    w.m.set_i16(sheet + 4, (-5i16).wrapping_sub((width >> 1) as i16));
    w.m.set_i16(sheet + 6, (-5i16).wrapping_sub(half));
    w.m.set_u16(sheet + 8, width.wrapping_add(10));
    w.m.set_i16(sheet + 10, part);
    for i in 0..3 {
        w.m.set_u8(sheet + 12 + i, 0);
    }
    for y in [None, Some(half.wrapping_sub(part).wrapping_add(5))] {
        if let Some(y) = y {
            w.m.set_i16(sheet + 6, y);
        }
        let at = w.m.u32(NEXT);
        let end = crate::kinds::indirect(w.m, w.sim, w.out, BAR, &[sheet, at]);
        w.m.set_u32(NEXT, end);
    }
    if goes_out || state < BARS_ARE_IN {
        w.m.set_u8(bars, state.wrapping_add(2));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(kind: u8, steps: usize) -> Vec<(u8, i16)> {
        let mut m = Mem::default();
        m.add(0x4b1000, vec![0; 0x3000]);
        m.add(0x467000, vec![0; 0x1000]);
        m.set_u8(WHAT, kind);
        (0..steps)
            .map(|_| {
                step(&mut m);
                (m.u8(WHAT), m.i16(DARKNESS))
            })
            .collect()
    }

    #[test]
    fn it_gets_light_in_sixteen_steps() {
        let seen = run(4, 19);
        assert_eq!(seen[0], (1, 4096));
        assert_eq!(seen[1], (1, 4096));
        assert_eq!(seen[2], (1, 4096 - 256));
        assert_eq!(seen[16], (1, 256));
        assert_eq!(seen[17], (0, 0));
        assert_eq!(seen[18], (0, 0));
    }

    #[test]
    fn it_is_light_again_for_a_step_when_it_is_dark() {
        // The end of getting dark clears the darkness, too: whoever faded has changed the scene by then.
        let seen = run(8, 18);
        assert_eq!(seen[0], (2, 0));
        assert_eq!(seen[16], (2, 4096 - 256));
        assert_eq!(seen[17], (0, 0));
    }
}
