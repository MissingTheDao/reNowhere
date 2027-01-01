//! Where the pictures of a level wait until the whole level is read, and what is kept from one level to the next.
use super::super::World;
use super::picture::Picture;
use super::{empty_large_pool, gl, needs_opengl, Texture, HIGHEST, HOLED_COUNT, LARGE_POOL, LAST_IN_POOL, LAST_LARGE, LOADED, LOADED_COUNT, MARKED_COUNT};
use crate::mem::Mem;

/// The waiting pictures: first, end, and how many bytes they take. Each has its number in front, which is not counted.
const FIRST: u32 = 0x4b1cb8;
const END: u32 = 0x4b1cbc;
const SIZE: u32 = 0x4b1cd4;
pub(super) const NUMBER_SIZE: u32 = 4;

/// Room for one texture on its way to OpenGL, enough for the largest.
pub(super) const CONVERTED: u32 = 0x4b1ca4;
const CONVERTED_SIZE: u32 = 512 * 512 * 4;

/// Puts a picture aside. Nobody checks whether there is still room for it.
pub fn add(m: &mut Mem, picture: Picture, number: u32) {
    let at = m.u32(END);
    if at == m.u32(FIRST) {
        m.set_u32(SIZE, 0);
    }
    let size = picture.kept_size(m);
    m.set_u32(at, number);
    m.move_bytes(at + NUMBER_SIZE, picture.0, size);
    m.set_u32(END, at.wrapping_add(NUMBER_SIZE).wrapping_add(size));
    let all = m.u32(SIZE).wrapping_add(size);
    m.set_u32(SIZE, all);
}

/// The waiting pictures with their numbers.
pub(super) fn waiting(m: &Mem) -> Waiting {
    Waiting { at: m.u32(FIRST), left: m.u32(SIZE) }
}

pub(super) struct Waiting {
    at: u32,
    left: u32,
}

impl Waiting {
    pub fn next(&mut self, m: &Mem) -> Option<(u32, Picture)> {
        if self.left == 0 {
            return None;
        }
        let picture = Picture(self.at + NUMBER_SIZE);
        let number = m.u32(self.at);
        let size = picture.kept_size(m);
        self.at = picture.0.wrapping_add(size);
        self.left = self.left.wrapping_sub(size);
        Some((number, picture))
    }
}

/// The next picture is the first one again.
pub(super) fn begin_again(m: &mut Mem) {
    let first = m.u32(FIRST);
    m.set_u32(END, first);
}

/// Once, when the game starts.
pub fn make_room(w: &mut World) {
    needs_opengl(w.m);
    let room = w.out.heap_alloc(w.m, CONVERTED_SIZE);
    w.m.set_u32(CONVERTED, room);
    w.m.set_u32(LARGE_POOL, 0);
}

/// There are no textures yet.
pub fn begin(m: &mut Mem) {
    for at in [LOADED_COUNT, LAST_IN_POOL] {
        m.set_u32(at, 0);
    }
    let first = Texture::numbered(0);
    first.set_size(m, 0);
    first.set_address(m, 0);
    empty_large_pool(m);
}

/// Gives the textures of a level back.
pub fn delete_all(w: &mut World) {
    needs_opengl(w.m);
    let count = w.m.u32(LOADED_COUNT);
    for (function, arguments) in [(gl::ENABLE, &[gl::FLAT_TEXTURE][..]), (gl::DELETE_TEXTURES, &[count, LOADED]), (gl::LAST_ERROR, &[])] {
        crate::kinds::indirect(w.m, w.sim, w.out, function, arguments);
    }
    for at in [LOADED_COUNT, HIGHEST, LAST_LARGE, MARKED_COUNT, HOLED_COUNT] {
        w.m.set_u32(at, 0);
    }
}
