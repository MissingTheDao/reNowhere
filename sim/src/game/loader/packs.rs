//! A level's pack: a file with a head and up to ten chunks, most of them packed. While it is read the loading picture is kept up to date.
//!
//! Head (2048 bytes): a version, the number of chunks, and three numbers for each of them; the last four bytes are the sum of all others.
use super::super::World;
use super::picture;
use super::unpacking::unpack;
use crate::mem::Mem;

/// Places the original keeps its numbers at. Some are looked at by nobody else, but the memory is compared as a whole.
const FILE: u32 = 0x4b3e44;
/// how much of the file has been read, and its size
const DONE: u32 = 0x4b3e30;
const TOTAL: u32 = 0x4b3e34;
/// what is left of the piece being read; the loader also notes the size of every piece of the level's data here
const LEFT: u32 = 0x4b3e40;
const AFTER: u32 = 0x4b3e38;
const VERSION: u32 = 0x4b3e3c;

/// What the pictures of a load may do. `NO_PROGRESS`: a loading picture itself is being loaded, there is nothing to show yet.
pub const MODE: u32 = 0x4b3e48;
pub mod mode {
    pub const NOTHING: u8 = 0;
    pub const LEVEL: u8 = 2;
    pub const NO_PROGRESS: u8 = 4;
}

const HEAD: i32 = 0x800;
/// Chunks begin at multiples of this.
const SECTOR: i32 = 0x800;

/// Where a position in a file counts from.
mod from {
    pub const START: u32 = 0;
    pub const HERE: u32 = 1;
    pub const END: u32 = 2;
}

/// What a chunk holds.
pub mod kind {
    /// textures, meshes, floors
    pub const DATA: i32 = 4;
    /// the voices of the level, by language
    pub const VOICES: [i32; 6] = [6, 5, 7, 8, 9, 10];
    pub const FIRST_VOICES: i32 = 6;
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Chunk {
    pub kind: i32,
    pub size: i32,
    pub packed_size: i32,
}

impl Chunk {
    pub fn at(m: &Mem, at: u32) -> Chunk {
        Chunk { kind: m.i32(at), size: m.i32(at + 4), packed_size: m.i32(at + 8) }
    }
}

/// A chunk that was looked for: how many bytes there are before it (from the first voices on), and behind it (up to the data).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Found {
    pub before: i32,
    pub packed_size: i32,
    pub after: i32,
}

/// Finds a chunk by its kind. `chunks` has one more than there are: if nothing is found, the original takes the size from what lies behind
/// the last one. No pack asks for a chunk it does not have.
pub fn find(chunks: &[Chunk], kind: i32) -> Found {
    let count = chunks.len() - 1;
    let place = |kind, from: usize| (from..count).find(|&i| chunks[i].kind == kind).unwrap_or(count.max(from));
    let bytes = |from: usize, to: usize| chunks.get(from..to).unwrap_or(&[]).iter().fold(0i32, |sum, c| sum.wrapping_add(c.packed_size));
    let first = place(kind::FIRST_VOICES, 0);
    let wanted = place(kind, first);
    Found {
        before: bytes(first, wanted),
        packed_size: chunks[place(kind, 0)].packed_size,
        after: bytes(wanted + 1, place(kind::DATA, wanted + 1)),
    }
}

pub fn note_size(m: &mut Mem, size: i32) {
    m.set_i32(LEFT, size);
}

pub fn note_found(m: &mut Mem, found: Found) {
    m.set_i32(AFTER, found.after);
    note_size(m, found.packed_size);
}

/// An open pack.
pub struct Pack {
    chunks: Vec<Chunk>,
}

impl Pack {
    /// Notes that no file is open, or which one is.
    pub fn set_file(m: &mut Mem, file: i32) {
        m.set_i32(FILE, file);
    }

    pub fn nothing_done(m: &mut Mem) {
        m.set_i32(DONE, 0);
    }

    /// Reads the head of the open file to `at`. None: it is damaged, and the file is closed.
    pub fn open(w: &mut World, at: u32) -> Option<Pack> {
        let file = w.m.u32(FILE);
        let total = w.out.fd_seek(w.m, file, 0, from::END);
        w.out.fd_seek(w.m, file, 0, from::START);
        w.m.set_u32(TOTAL, total);
        read_piece(w, at, HEAD);
        let sum = (0..HEAD as u32 - 4).fold(0i32, |sum, i| sum + w.m.u8(at + i) as i8 as i32);
        if sum != w.m.i32(at + HEAD as u32 - 4) {
            close(w, file);
            return None;
        }
        let version = w.m.u32(at);
        w.m.set_u32(VERSION, version);
        let count = w.m.u32(at + 4);
        // One more, see `find`; there the original has its own variables.
        let chunks = (0..count).map(|i| Chunk::at(w.m, at + 8 + 12 * i)).chain([Chunk::default()]).collect();
        Some(Pack { chunks })
    }

    pub fn close(self, w: &mut World) {
        let file = w.m.u32(FILE);
        close(w, file);
    }

    pub fn chunk(&self, i: usize) -> Chunk {
        self.chunks[i]
    }

    /// Reads the next chunk of the file as it is.
    pub fn read(&self, w: &mut World, to: u32, size: i32) {
        read_piece(w, to, size);
    }

    /// Reads the next chunk to `space` and unpacks it to `to`.
    pub fn unpack(&self, w: &mut World, space: u32, to: u32, packed_size: i32) {
        read_piece(w, space, packed_size);
        unpack(w.m, space, to);
    }

    pub fn find(&self, m: &mut Mem, kind: i32) -> Found {
        let found = find(&self.chunks, kind);
        note_found(m, found);
        found
    }

    /// Reads the voices of one language and goes on behind those of the others.
    pub fn unpack_voices(&self, w: &mut World, space: u32, to: u32, language: usize) {
        let found = self.find(w.m, kind::VOICES[language]);
        let file = w.m.u32(FILE);
        w.out.fd_seek(w.m, file, found.before as u32, from::HERE);
        self.unpack(w, space, to, found.packed_size);
        let done = w.m.i32(DONE).wrapping_add(found.before).wrapping_add(found.after);
        w.m.set_i32(DONE, done);
        w.out.fd_seek(w.m, file, found.after as u32, from::HERE);
    }
}

pub fn close(w: &mut World, file: u32) {
    w.out.fd_close(w.m, file);
}

fn read_piece(w: &mut World, to: u32, size: i32) {
    let file = w.m.u32(FILE);
    note_size(w.m, size);
    read(w, file, to);
}

/// Reads as many bytes as were noted, in blocks, and goes on to the next multiple of a sector.
pub fn read(w: &mut World, file: u32, to: u32) {
    const BLOCK: i32 = 0x1000;
    let size = w.m.i32(LEFT);
    let start = w.out.fd_seek(w.m, file, 0, from::HERE);
    for i in 0..(size / BLOCK).max(0) as u32 {
        let done = i * BLOCK as u32;
        read_block(w, file, start.wrapping_add(done), to + done, BLOCK);
        count(w.m, BLOCK);
        show_progress(w);
    }
    let rest = w.m.i32(LEFT) % BLOCK;
    if rest != 0 {
        let read = w.out.fd_read(w.m, file, to.wrapping_add((size - rest) as u32), rest as u32) as i32;
        count(w.m, read);
        show_progress(w);
    }
    let beyond = size % SECTOR;
    if beyond != 0 {
        let gap = SECTOR - beyond;
        w.out.fd_seek(w.m, file, gap as u32, from::HERE);
        let done = w.m.i32(DONE).wrapping_add(gap);
        w.m.set_i32(DONE, done);
    }
}

/// A block that cannot be read is tried again: the pack may come from a disc.
fn read_block(w: &mut World, file: u32, place: u32, to: u32, size: i32) {
    const ERROR: i32 = -1;
    const TRIES: u32 = 20;
    let mut read = w.out.fd_read(w.m, file, to, size as u32) as i32;
    for _ in 0..TRIES {
        if read != ERROR {
            break;
        }
        w.out.fd_seek(w.m, file, place, from::START);
        read = w.out.fd_read(w.m, file, to, size as u32) as i32;
    }
    if read != size {
        close(w, file);
        // The original goes round in circles here for ever, with its window dead.
        panic!("the level's pack ends too early or cannot be read");
    }
}

fn count(m: &mut Mem, read: i32) {
    let (left, done) = (m.i32(LEFT).wrapping_sub(read), m.i32(DONE).wrapping_add(read));
    note_size(m, left);
    m.set_i32(DONE, done);
}

/// Paints the loading picture again, if one is there and enough has been read.
pub fn show_progress(w: &mut World) {
    let (done, total) = (w.m.i32(DONE), w.m.i32(TOTAL));
    if w.m.u8(MODE) & mode::NO_PROGRESS == 0 && total != 0 {
        picture::show(w, done, total);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_voices_of_a_language_lie_between_the_others() {
        let chunk = |kind, packed_size| Chunk { kind, size: 0, packed_size };
        let chunks = [chunk(1, 100), chunk(6, 1), chunk(5, 2), chunk(7, 4), chunk(4, 1000), chunk(3, 500), Chunk::default()];
        assert_eq!(find(&chunks, 5), Found { before: 1, packed_size: 2, after: 4 });
        assert_eq!(find(&chunks, 6), Found { before: 0, packed_size: 1, after: 6 });
        assert_eq!(find(&chunks, 7), Found { before: 3, packed_size: 4, after: 0 });
        assert_eq!(find(&chunks, 4), Found { before: 7, packed_size: 1000, after: 500 });
    }
}
