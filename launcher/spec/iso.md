# Task: write `iso.rs`, a minimal read-only ISO 9660 reader in Rust (std only, no crates, edition 2021)

## Public API (exactly this)
```rust
pub struct IsoEntry { pub path: String, pub lba: u32, pub size: u64, pub is_dir: bool }
pub struct Iso { file: std::fs::File, pub volume_id: String, pub entries: Vec<IsoEntry> }
impl Iso {
    /// opens the image, reads the primary volume descriptor, walks the whole directory tree (iteratively, with a
    /// visited-set of directory LBAs so a corrupt image cannot loop), fills `entries` with every file and directory
    pub fn open(path: &std::path::Path) -> std::io::Result<Iso>;
    /// case-insensitive lookup of a file by its path, components separated by '/', e.g. "Datas/bin/bugs.exe"
    pub fn find(&self, path: &str) -> Option<&IsoEntry>;
    /// streams the file's bytes into `out` in 1 MiB chunks; calls `progress(bytes_done)` after every chunk
    pub fn copy_to(&mut self, e: &IsoEntry, out: &mut dyn std::io::Write, progress: &mut dyn FnMut(u64)) -> std::io::Result<()>;
}
```
`path` in entries: names joined with '/', no leading '/', version suffix ";1" removed, a trailing '.' removed
(ISO names like "README." -> "README"). Directory entries have is_dir = true.

## Format (all offsets in bytes; little-endian half of the both-endian fields is used)
- Logical sector = 2048 bytes. Volume descriptors start at sector 16 (byte 32768), one per sector.
- Volume descriptor: byte 0 = type (1 = primary, 255 = terminator), bytes 1..6 = "CD001", byte 6 = version.
  Loop from sector 16 until type 1 is found (error if 255 or "CD001" missing, max 32 descriptors).
- Primary volume descriptor: bytes 40..72 = volume identifier (ASCII, space padded -> trim); bytes 156..190 = the
  root directory record (34 bytes, same layout as below).
- Directory record (at offset o inside a directory's data):
  - [0] u8 length of the record (LEN_DR). 0 = no more records in this sector: skip to the next 2048-byte boundary
    of the directory data (continue while still inside the directory's data size).
  - [1] u8 extended attribute record length (ignore)
  - [2..6] u32 LE extent location (LBA of the data)
  - [10..14] u32 LE data length (bytes)
  - [25] u8 file flags: bit 1 (0x02) = directory
  - [32] u8 length of file identifier (LEN_FI)
  - [33..33+LEN_FI] file identifier bytes. A single byte 0x00 = "." (this directory), 0x01 = ".." (parent): skip both.
- A directory's data = its extent (LBA * 2048) for `data length` bytes; read it whole (directories are small).
- File data = LBA * 2048, `data length` bytes, contiguous.
- Names are ASCII; decode with String::from_utf8_lossy.

## Constraints
- No panics on malformed input: return io::Error (InvalidData) for bad descriptors; skip records whose length runs
  past the directory data.
- `find` compares with `eq_ignore_ascii_case` on the whole path after the same normalisation.
- Use Seek + Read on `file` (std::io::{Read, Seek, SeekFrom}).
- Include unit tests that build a tiny synthetic ISO in memory? NO: tests are written separately. Only the module.
Output only the Rust source of iso.rs.
