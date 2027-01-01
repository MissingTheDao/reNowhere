//! The picture that is shown while a level is loaded.
//!
//! The original can also draw a bar for the progress. The program asks for it once and takes that back before the first byte is read, so it
//! never appears; it is left out here.
use super::super::World;
use crate::mem::Mem;

const RENDERER: u32 = 0x4ac094;
mod renderer {
    /// two ways to draw without a card
    pub const SOFTWARE: [i32; 2] = [0, 1];
    pub const NOTHING: i32 = 0x10;
}

/// Functions of the renderer that is in use, by the places of their addresses.
mod slot {
    pub const DRAW_PICTURE: u32 = 0x4b1a7c;
    pub const EMPTY_PICTURE: u32 = 0x4b1a80;
    pub const BEGIN: u32 = 0x4b1a8c;
}

/// What `slot::DRAW_PICTURE` draws: a texture, a rectangle, the depth of the four corners and their places in the texture.
mod order {
    pub const TEXTURE: u32 = 0x6235ac;
    pub const LEFT: u32 = 0x6235b0;
    pub const TOP: u32 = 0x6235b4;
    pub const RIGHT: u32 = 0x6235b8;
    pub const BOTTOM: u32 = 0x6235bc;
    pub const DEPTHS: u32 = 0x6235c0;
    pub const CORNERS: u32 = 0x6235d0;
}

fn call(w: &mut World, slot: u32) {
    crate::kinds::indirect(w.m, w.sim, w.out, slot, &[]);
}

/// Paints the picture if this is the first call of a load, a good part has been read since the last time, or all of it.
pub fn show(w: &mut World, done: i32, total: i32) {
    /// The head of the pack has been read, nothing else.
    const FIRST: i32 = 0x800;
    const ENOUGH: i32 = 0x1_9000;
    const PAINTED_AT: u32 = 0x4b1cdc;
    /// the colours of the screen have changed
    const NEW_COLOURS: u32 = 0x4b1c48;

    let renderer = w.m.i32(RENDERER);
    if renderer == renderer::NOTHING {
        return;
    }
    let software = renderer::SOFTWARE.contains(&renderer);
    if software {
        set_busy(w.m, false);
    }
    if done == FIRST {
        call(w, slot::EMPTY_PICTURE);
        set_busy(w.m, false);
        w.m.set_i32(NEW_COLOURS, 1);
        w.m.set_i32(PAINTED_AT, 0);
    } else {
        if done.wrapping_sub(w.m.i32(PAINTED_AT)) < ENOUGH && done != total {
            return;
        }
        w.m.set_i32(PAINTED_AT, done);
    }
    call(w, slot::BEGIN);
    order_picture(w.m);
    call(w, slot::DRAW_PICTURE);
    w.out.redraw(w.m);
    w.out.pump(w.m);
    if software {
        set_busy(w.m, true);
    }
}

/// Nobody looks at this one.
fn set_busy(m: &mut Mem, yes: bool) {
    m.set_i32(0x4b1c4c, if yes { 0xff } else { 0 });
}

/// The whole screen, 640 x 480, whatever its real size is. The picture is 240 lines of a texture with 256, so the first ones are left out.
fn order_picture(m: &mut Mem) {
    /// the texture that always is the loading picture
    const PICTURE: u32 = 0x7cb;
    const NEAREST: u32 = 0x4efb3c;
    const BEHIND_NEAREST: i32 = 6;
    const TEXTURE_TOP: f32 = 16.0 / 256.0;
    // The numbers for the left, right and lower edge of a texture. A card that mixes neighbours gets others at the start of the program.
    let [left, right, bottom] = [0x467f50, 0x46834c, 0x46874c].map(|at| m.f32(at));
    m.set_u32(order::TEXTURE, PICTURE);
    for (at, edge) in [(order::LEFT, 0.0), (order::TOP, 0.0), (order::RIGHT, 639.0), (order::BOTTOM, 479.0)] {
        m.set_f32(at, edge);
    }
    let depth = (-BEHIND_NEAREST).wrapping_sub(m.i32(NEAREST)) as f32;
    let corners = [(left, bottom), (right, bottom), (left, TEXTURE_TOP), (right, TEXTURE_TOP)];
    for (i, (across, down)) in (0..).zip(corners) {
        m.set_f32(order::DEPTHS + 4 * i, depth);
        m.set_f32(order::CORNERS + 8 * i, across);
        m.set_f32(order::CORNERS + 8 * i + 4, down);
    }
}
