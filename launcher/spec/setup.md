# Task: write `setup.rs` for the reNowhere launcher (Rust 2021, std only; uses the module `crate::iso` below)

## Given module (already written, do not rewrite)
```rust
// crate::iso
pub struct IsoEntry { pub path: String, pub lba: u32, pub size: u64, pub is_dir: bool }
pub struct Iso { pub volume_id: String, pub entries: Vec<IsoEntry>, /* private file */ }
impl Iso {
    pub fn open(path: &std::path::Path) -> std::io::Result<Iso>;
    pub fn find(&self, path: &str) -> Option<&IsoEntry>;   // case-insensitive, '/'-separated
    pub fn copy_to(&mut self, e: &IsoEntry, out: &mut dyn std::io::Write, progress: &mut dyn FnMut(u64)) -> std::io::Result<()>;
}
// crate::manifest (generated table, already exists)
pub struct ManFile { pub path: &'static str, pub size: u64, pub fnv: u64 }   // path relative to the disc's "Datas/" folder, e.g. "bin/bugs.exe"
pub struct Disc { pub name: &'static str, pub files: &'static [ManFile] }
pub static DISCS: &[Disc];
```

## Public API to write (exactly these items)
```rust
pub fn fnv1a64(h: u64, bytes: &[u8]) -> u64;           // FNV-1a 64 continuation; start value FNV_START
pub const FNV_START: u64 = 0xcbf29ce484222325;          // prime 0x100000001b3

/// all launcher paths
pub struct Paths { pub root: PathBuf, pub game_bin: PathBuf, pub work: PathBuf, pub profile: PathBuf,
                   pub cfg: PathBuf, pub art: PathBuf, pub texpack: PathBuf, pub saves: PathBuf }
impl Paths {
    /// root = $RENOWHERE_HOME if set; else on Windows %APPDATA%\renowhere; else $XDG_DATA_HOME/renowhere or
    /// $HOME/.local/share/renowhere. game_bin = root/run/game/bin; work = root/work (an empty folder: the game binary
    /// runs with this cwd so its built-in relative path "../run/game/bin/bugs.exe" resolves); profile = root/profile.rnsc;
    /// cfg = root/launcher.cfg; art = root/art; texpack = root/texpack; saves = root/saves.
    pub fn new() -> Paths;
    pub fn game_root(&self) -> PathBuf;   // root/run/game (parent of game_bin)
}

/// launcher.cfg: plain "key=value" lines; unknown keys kept
pub struct Cfg { pub map: std::collections::BTreeMap<String, String> }
impl Cfg { pub fn load(p: &Path) -> Cfg /* missing file = empty */; pub fn save(&self, p: &Path) -> std::io::Result<()> /* write to p.tmp then rename */;
           pub fn get(&self, k: &str) -> Option<&str>; pub fn set(&mut self, k: &str, v: &str); }
// keys used: "disc" (Disc.name), "setup" ("done"), "upscale" ("skipped" | "done")

/// progress shared between the worker thread and the window
#[derive(Default)] pub struct Progress { pub done: u64, pub total: u64, pub file: String, pub finished: bool, pub error: Option<String> }
pub type Shared = std::sync::Arc<std::sync::Mutex<Progress>>;

pub enum Source { Iso(PathBuf), Folder(PathBuf) }   // an image file, or a mounted disc / copied folder (its root contains "Datas")
impl Source { pub fn from_path(p: &Path) -> Source /* is_dir -> Folder, else Iso */; }

/// Identify the disc: open the source, for every Disc in DISCS check that every manifest file exists with the
/// manifest size (ISO: entry "Datas/<path>"; folder: <root>/Datas/<path>, matched case-insensitively per component
/// by listing directories). Return the matching Disc, or Err(message) naming the first missing/wrong-size file of
/// the closest disc ("This does not look like the Bugs Bunny: Lost in Time PC CD: Datas/bin/bugs.exe is missing").
pub fn identify(src: &Source) -> Result<&'static Disc, String>;

/// Worker (run on a thread): copy every manifest file of `disc` from `src` to paths.game_root()/<path> (create dirs),
/// write each through a ".part" file and rename when complete, hashing while copying (fnv1a64 over the bytes);
/// a hash mismatch is an error naming the file ("Datas/bze/x.bze is damaged (read error or modified disc)").
/// A destination file that already exists with the right size AND hash is skipped (resume). Progress: total = sum
/// of sizes, done advanced per chunk, file = current path. Then write the profile (write_profile), create
/// paths.work, set cfg "disc" and save. On any error set Progress.error and return. Always set finished = true at the end.
pub fn extract(src: Source, disc: &'static Disc, paths: &Paths, p: Shared);

/// fast check for later launches: every manifest file of the cfg's disc exists with the right size, and
/// bin/bugs.exe's fnv matches; profile and work exist. false if cfg has no "disc" or it is unknown.
pub fn installed_ok(paths: &Paths, cfg: &Cfg) -> bool;

/// the machine profile the game binary boots from: a one-record recording file (format below)
pub fn write_profile(path: &Path) -> std::io::Result<()>;

/// the game binary: $RENOWHERE_GAME if set; else next to the current exe "renowhere-game" (".exe" on Windows);
/// else <exe dir>/examples/rplay (a developer build: target/release/renowhere next to target/release/examples/rplay).
pub fn game_binary() -> Option<PathBuf>;

/// a Command for the game: program game_binary, args [profile path, cmdline], cwd paths.work,
/// env GAMEDIR = game_bin (absolute), TEXPACK = paths.texpack, RENOWHERE_SAVES = paths.saves.
pub fn game_command(paths: &Paths, cmdline: &str) -> Option<std::process::Command>;
```

## Profile file format (little-endian u32 everywhere)
File = 12-byte file header (write b"RNSCPROF" + u32 1) then ONE record:
- record header: u32 point = 0, u32 step = 0, u32 n = number of regions
- n region heads of 16 bytes each: u32 address, u32 length, u32 0, u32 0
- one byte 1 (the "full record" flag)
- then the region bytes, in head order.
Regions (address, bytes as hex), exactly these, in this order:
```
0x004b18c8 94b8e100
0x004b1928 643a5c44617461735c000000
0x004b1db0 0200000006000000f0230000ffffff7fffffff7f0000fe7f00108b7d010000000100000001000000010000000100000000000000b701000000000000
0x004b3fc8 400fb400000810000b32d87efffb8b17000000000000000041757468656e746963414d44000000000f00000004000000
0x004b1a50 01000000
0x004b1918 8096980000000000
0x007c95e0 e0010000
0x007c95e4 80020000
0x004ae610 3a87be18
```
Store them as `const PROFILE: &[(u32, &str)]` and decode the hex at runtime (write a small hex decoder).

## Constraints
- No unwrap() on I/O; errors become String messages for the UI.
- Read the source in 1 MiB chunks; update Progress under the mutex at most every chunk.
- Folder source: Datas may be "Datas" or "DATAS" etc.: resolve each path component case-insensitively.
- Output only the Rust source of setup.rs (with `use std::path::{Path, PathBuf};` etc.).
