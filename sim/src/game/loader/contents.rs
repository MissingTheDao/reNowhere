//! The table of contents of a level: a long row of bytes that tells, in order, what the level is made of.
//!
//! A section begins with `-` and its kind, has any number of records, and ends with a point. A record is its kind and then a fixed number of
//! bytes. Between the sections a comma says that all sizes are known and the data can be read, `K` that the voices can, and `/` ends it all.
//! Kinds that nobody knows are passed over byte by byte.
use crate::mem::Mem;

/// Largest record: an entry for each of six languages.
const LARGEST: usize = 0x30;

/// The bytes of a record. The same place is used for all of them, so behind a short one there is still the end of the one before; one
/// record's reader in the original depends on that (see `things.rs`).
#[derive(Clone)]
pub struct Record([u8; LARGEST]);

impl Record {
    pub fn u8(&self, at: usize) -> u8 {
        self.0[at]
    }

    pub fn u16(&self, at: usize) -> u16 {
        u16::from_le_bytes([self.0[at], self.0[at + 1]])
    }

    pub fn i16(&self, at: usize) -> i16 {
        self.u16(at) as i16
    }

    pub fn i32(&self, at: usize) -> i32 {
        i32::from_le_bytes(std::array::from_fn(|i| self.0[at + i]))
    }

    pub fn u32(&self, at: usize) -> u32 {
        self.i32(at) as u32
    }

    /// Copies `size` bytes from `at` on into the game's memory.
    pub fn copy(&self, m: &mut Mem, at: usize, size: usize, to: u32) {
        for (to, byte) in (to..).zip(&self.0[at..at + size]) {
            m.set_u8(to, *byte);
        }
    }

    /// The record is one entry for each language: place and size of a piece of the level's data.
    pub fn of_language(&self, language: usize) -> (u32, i32) {
        (self.u32(8 * language), self.i32(8 * language + 4))
    }
}

/// Reads the table.
#[derive(Clone)]
pub struct Contents {
    at: u32,
    record: Record,
}

pub const POINT: u8 = b'.';

impl Contents {
    pub fn new(at: u32) -> Contents {
        Contents { at, record: Record([0; LARGEST]) }
    }

    pub fn next(&mut self, m: &Mem) -> u8 {
        self.at += 1;
        m.u8(self.at - 1)
    }

    /// The kind of the next record of a section. None: the section is over.
    pub fn next_record(&mut self, m: &Mem) -> Option<u8> {
        Some(self.next(m)).filter(|kind| *kind != POINT)
    }

    pub fn read(&mut self, m: &Mem, size: usize) -> &Record {
        for i in 0..size {
            self.record.0[i] = m.u8(self.at + i as u32);
        }
        self.at += size as u32;
        &self.record
    }

    /// Where the next record's bytes are.
    pub fn place(&self) -> u32 {
        self.at
    }

    pub fn pass_over(&mut self, size: u32) {
        self.at += size;
    }

    /// Most tables begin with a section of loading pictures. Its first byte is not looked at if the second one is right.
    pub fn begins_with(&mut self, m: &Mem, kind: u8) -> bool {
        if m.u8(self.at + 1) != kind {
            return false;
        }
        let is_section = m.u8(self.at) == b'-';
        self.at += 1;
        is_section
    }
}
