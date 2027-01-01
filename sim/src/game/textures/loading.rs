//! Turns the pictures that were put aside into textures of OpenGL, when a level has been read.
use super::super::picture::card::{self, rule};
use super::super::World;
use super::picture::Picture;
use super::{brightness, converting, empty_large_pool, gl, mark, needs_opengl, store, Look, Texture, SHARES};
use super::{HIGHEST, HOLED_COUNT, LOADED, LOADED_COUNT, MARKED_COUNT};
use crate::mem::Mem;

/// The width and height of a picture that gets the number `Texture::LARGE`. Those of the loading screens are of this size, no other; the
/// screen asks for the texture by that number.
const LARGE: i32 = 512;
/// The texture each number of a texture in the level's data stands for; animated textures change it.
const SHOWN_FOR: u32 = 0x4e5e80;

/// Makes all textures of the level.
///
/// The original has a tool for its artists in here, which works out lists of colours if the command line asks for it. The port does not have
/// it and refuses the words for it.
pub fn load_all(w: &mut World) {
    needs_opengl(w.m);
    brightness::set_tables(w.m);
    add_shared_uses(w.m);
    if w.m.u32(store::CONVERTED) != 0 {
        load_waiting(w);
    }
    store::begin_again(w.m);
}

/// Gives every texture that shares the uses of others those uses, see `uses::share`.
fn add_shared_uses(m: &mut Mem) {
    for texture in Texture::all() {
        if texture.uses(m) & SHARES == 0 {
            continue;
        }
        let mut next = texture.look(m);
        while next != 0 {
            let other = Texture::numbered(next as u32);
            let uses = texture.uses(m) | other.uses(m);
            texture.set_uses(m, uses);
            next = other.look(m);
        }
        let uses = texture.uses(m) & !SHARES;
        texture.set_uses(m, uses);
    }
}

fn load_waiting(w: &mut World) {
    let mut waiting = store::waiting(w.m);
    let mut last_variant = Texture::LARGE;
    let mut width = 0;
    while let Some((number, picture)) = waiting.next(w.m) {
        // For a picture of no kind the original goes on with the width of the one before.
        width = picture.width(w.m).unwrap_or(width);
        let mut uses = Texture::numbered(number).uses(w.m);
        let is_large = [width, picture.height(w.m) as i32].map(|n| power_of_two(w.m, n)) == [LARGE; 2];
        let number = if is_large { Texture::LARGE } else { number };
        let mut own = Some(number);
        while uses != 0 {
            let look = take_look(&mut uses);
            // The first look keeps the picture's number.
            let name = own.take().unwrap_or_else(|| {
                last_variant -= 1;
                last_variant
            });
            let texture = Texture::numbered(name);
            texture.set_look(w.m, look.number());
            if look != Look::Solid {
                Texture::numbered(number).set_variant(w.m, look, name);
                texture.set_variant(w.m, look, name);
            }
            let name = load(w, picture, name);
            w.m.set_u32(SHOWN_FOR.wrapping_add(name.wrapping_mul(4)), name);
        }
    }
}

/// Takes one look out of the uses that are left: the solid one first, then the others in their order.
fn take_look(uses: &mut u32) -> Look {
    let look = [Look::Solid, Look::Half, Look::Sum, Look::Difference, Look::Quarter].into_iter().find(|l| *uses & l.bit() != 0);
    match look {
        Some(look) => {
            *uses &= !look.bit();
            look
        }
        None => {
            *uses = 0;
            Look::Solid
        }
    }
}

/// The width or height of a texture has to be a power of two: the next smaller one, or, as the settings always say, the next larger one.
fn power_of_two(m: &Mem, size: i32) -> i32 {
    /// a byte of the settings that no menu changes; the original's own settings have 1
    const LARGER: u32 = 0x9ca877;
    let digits = (i32::BITS - size.leading_zeros()).min(16);
    let smaller = if digits == 0 { 0 } else { 1 << (digits - 1) };
    if smaller < size && m.u8(LARGER) != 0 { 2 * smaller } else { smaller }
}

/// The size of the texture for a picture on this card.
fn texture_size(m: &Mem, picture: Picture) -> (i32, i32) {
    let largest = m.i32(rule::LARGEST_TEXTURE);
    // For a picture of no kind the original takes its address for its width, which is always too large.
    let width = picture.width(m).map_or(largest, |n| power_of_two(m, n).min(largest));
    let height = power_of_two(m, picture.height(m) as i32).min(largest);
    if m.u32(rule::ONLY_SQUARE) != 0 {
        (width.max(height), width.max(height))
    } else {
        (width, height)
    }
}

/// Makes one texture and gives its number, which is another one than was asked for if it is large. The look has to be set before.
///
/// The original could add smaller copies for the distance, but it switches them off for every card.
pub fn load(w: &mut World, picture: Picture, number: u32) -> u32 {
    let size = texture_size(w.m, picture);
    let number = if size == (LARGE, LARGE) { Texture::LARGE } else { number };
    let is_counted = (number as i32) < Texture::LARGE as i32;
    if number == Texture::LARGE {
        empty_large_pool(w.m);
    }
    if is_counted {
        let highest = w.m.i32(HIGHEST).max(number as i32);
        w.m.set_i32(HIGHEST, highest);
        let place = LOADED.wrapping_add(w.m.u32(LOADED_COUNT).wrapping_mul(4));
        w.m.set_u32(place, number);
    }
    // One that cannot be converted is sent all the same: then the texture shows what was converted before it.
    let to = w.m.u32(store::CONVERTED);
    converting::convert(w, picture, number, to, size);
    send(w, number, size);
    if is_counted {
        let marks = Texture::numbered(number).marks(w.m);
        for (count, counts) in [(LOADED_COUNT, true), (HOLED_COUNT, marks & mark::HOLES != 0), (MARKED_COUNT, marks != 0)] {
            let n = w.m.u32(count).wrapping_add(counts as u32);
            w.m.set_u32(count, n);
        }
    }
    number
}

/// Hands the converted dots over to OpenGL.
fn send(w: &mut World, number: u32, (width, height): (i32, i32)) {
    const COLOURS: (u32, u32) = (0x1907, 3);
    const COLOURS_AND_FOURTH: (u32, u32) = (0x1908, 4);
    const BYTES: u32 = 0x1401;
    let call = |w: &mut World, function, arguments: &[u32]| {
        crate::kinds::indirect(w.m, w.sim, w.out, function, arguments);
    };
    call(w, gl::ENABLE, &[gl::FLAT_TEXTURE]);
    call(w, gl::BIND_TEXTURE, &[gl::FLAT_TEXTURE, number]);
    card::repeat_and_smooth(w);
    call(w, gl::LAST_ERROR, &[]);
    let (format, numbers) = if Texture::numbered(number).marks(w.m) == 0 { COLOURS } else { COLOURS_AND_FOURTH };
    let from = w.m.u32(store::CONVERTED);
    call(w, gl::TEXTURE_IMAGE, &[gl::FLAT_TEXTURE, 0, numbers, width as u32, height as u32, 0, format, BYTES, from]);
    call(w, gl::LAST_ERROR, &[]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_powers_of_two() {
        let mut m = Mem::default();
        m.add(0x9ca000, vec![0; 0x1000]);
        for (size, smaller, larger) in [(0, 0, 0), (1, 1, 1), (3, 2, 4), (64, 64, 64), (408, 256, 512), (512, 512, 512), (0xffff, 0x8000, 0x10000), (0x3fffc, 0x8000, 0x10000)] {
            m.set_u8(0x9ca877, 0);
            assert_eq!(power_of_two(&m, size), smaller, "{size}");
            m.set_u8(0x9ca877, 1);
            assert_eq!(power_of_two(&m, size), larger, "{size}");
        }
    }

    #[test]
    fn looks_in_their_order() {
        let mut uses = 0x5f;
        let taken: Vec<Look> = std::iter::from_fn(|| (uses != 0).then(|| take_look(&mut uses))).collect();
        assert_eq!(taken, [Look::Solid, Look::Half, Look::Sum, Look::Difference, Look::Quarter, Look::Solid]);
    }
}
