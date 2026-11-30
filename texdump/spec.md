# Task: write `src/main.rs` of `renowhere-texdump` (Rust 2021), modelled on the attached rboot.rs

Purpose: dump every texture the game uploads while it boots straight into one level, WITHOUT a window or GPU renderer.

## Usage
`renowhere-texdump <profile.rnsc> <game bin dir> <out dir> <level>` (level 1..=62) — one level per process.
`renowhere-texdump --all <profile.rnsc> <game bin dir> <out dir> [jobs]` — runs levels 1..=62 by spawning itself
(std::env::current_exe()) with the single-level form, at most `jobs` (default: available_parallelism / 2, at least 1)
children at a time; current dir of the children = the current dir of this process; prints one line per finished
level to stdout: "progress <levels done> 62" and at the end the number of unique textures ("textures <n>").
Exit code 1 if any child failed (print its level and exit status to stderr), else 0.

## Single level (as rboot.rs, with these differences)
- Recording: the profile file (arg 1) through `next_point0` exactly as rboot.rs does (the profile has one point-0 record).
- No pad file: `pad = vec![]`.
- No renderer: `GlHost::new(SLOTS, None)` where `const SLOTS: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../tools/c2rs_in/glslots.tsv"));`
  and leave `gl.capture` at its default (do not set it).
- GAMEDIR: arg 2 instead of the env var. Before anything else: `std::env::set_var("TEXDUMP", <tmp dir>)` where
  tmp dir = `<out dir>/tmp_L<level as 2 digits>` (create it; remove it first if it exists). The game host writes every
  uploaded texture there as `<name>_<w>x<h>.rgba`.
- cmdline = format!("bugs.exe /B{:02} /OPENGL /no_skip", level).
- After `host.boot(...)`: move the dumped textures into `<out dir>` named `<fnv16>_<w>x<h>.rgba` where fnv16 = the
  16 lowercase hex digits of FNV-1a 64 of the file's bytes (start 0xcbf29ce484222325, prime 0x100000001b3) and w x h
  are parsed from the dumped name's suffix; if the target exists, skip it. Then remove the tmp dir. Print
  "L<level>: <n> textures" to stderr. No memory dump (rboot's mem.dump is NOT done).
- `sim::mem::DEMAND_ZERO.with(|d| d.set(true));` before the boot as in rboot; `host.io.log = false`.
Output only the Rust source of main.rs.
