# reNowhere launcher (`renowhere`)

The release front door. **First start:** a small window asks for the user's Bugs Bunny: Lost in Time PC CD (an `.iso`
or the folder of the inserted/mounted disc; drag and drop works too), identifies it against `src/manifest.rs` (names,
sizes, FNV-1a 64 of every file; no game data in the repo), copies the files the port needs with a hash check, starts
the game once briefly to fetch its title art (the logo and the settings-menu frame, kept by content hash), and asks
about texture upscaling. **Later starts:** a quick check (sizes and the `bugs.exe` hash), then the game starts
directly. `renowhere --setup` opens the setup again.

Advisor rulings 2026-11-27 (design: side-session notes `launcher-design.md`): own ISO 9660 reader with Joliet
(no dependency), SDL3 2D renderer and fontdue (both already in the tree), the disc's `ScrnBgEn.bmp` as background
as soon as the disc is identified, title capture never blocks setup, upscaler = own wgpu runner later (hook below).

## What goes where
Data root: `$RENOWHERE_HOME`, else `$XDG_DATA_HOME/renowhere` (`~/.local/share/renowhere`) on Linux,
`%APPDATA%\renowhere` on Windows. The same root the game already uses for `saves/` and `texpack/`.

| Path | Content |
|---|---|
| `run/discs/<id>/` (`us16`, `eu10`) | each imported PC disc's files from its `Datas/`, hash-checked, read-only |
| `run/game/{bin,bze,data,speeches,track}`, `run/game/ScrnBgEn.bmp` | the game folder, assembled from the discs (below) |
| `discs.tsv` | the install record: the imported discs, their files, the base disc |
| `view.tsv` | what the last assembly of `run/game` placed (crash recovery) |
| `work/` | empty; the game runs with this as its folder so its built-in `../run/game/bin/bugs.exe` resolves |
| `art/<hash>.rgba` | the four title textures from the capture run |
| `launcher.cfg` | `disc=` (the base), `setup=done`, `upscale=kept/original/skipped/done`, `built_base=`, `tool.<name>=` own tool folders |
| `saves/`, `texpack/` | as before (the game's own) |

The game is started as `<game> "bugs.exe /OPENGL"` (no recording: it builds its machine profile from this computer,
render/src/profile.rs, main session bd50688) with `GAMEDIR`, `TEXPACK`, `RENOWHERE_SAVES`
set; the user's settings file `saves/renowhere.cfg` (formerly `port.cfg`, still read when the new one is missing) applies as usual. On Linux the launcher `exec`s the game (one process); on Windows it waits
for it and exits with its code.

## Several discs (US 1.6 and Europe 1.0)
The first imported PC disc is the base: the game code is built from its `bugs.exe`, and its files win where both discs
have a file. "Discs…" on the last setup screen adds the other disc (its languages and loading screens join; no
rebuild), switches the base ("Play as …", the game is built again) or removes the non-base disc. Every disc's files
stay in `run/discs/<id>`; `run/game` holds hard links to them (copies where the file system has no hard links, e.g.
FAT/exFAT: then the game files take twice the space). `bin/config.pc` is always a copy.

- The game folder's files are read-only links into the discs' files: do not edit them. Settings the game writes
  (`config.pc`, saves) are in `saves/`; edit `saves/config.pc`, not `run/game/bin/config.pc`.
- First start after updating from a one-disc install (before the stores): the launcher moves that disc's files into
  `run/discs/<id>` once, checking each file's hash (a minute or two). A file that no longer matches the disc stops
  this with a message to import the disc again; a changed `bin/config.pc` is kept as `saves/config.pc` first.
- Files in `run/game` that no disc installed (other tools' output) are never touched.

## Game program
`$RENOWHERE_GAME`, else `renowhere-game` next to the launcher, else `examples/rplay` next to it (a developer build:
`target/release/renowhere` + `target/release/examples/rplay`).

"Building the game" for a release = preparing the data from the disc (above); the program itself comes prebuilt or
from `cargo build --release -p launcher --example rplay`. Whether a binary containing the translated code may be
distributed at all is the user's open decision (see the release questions); nothing here is public.

## Own tools and offline builds (0.2.5)
The game is built on this computer by `tools/build_game.py`, which downloads pinned tools from their official sites
(`tools/build_tools.json`, sha256 checked). Two ways around a failing download or a stale link:

- **Own tools.** Setup → *Own tools…* (also offered when a build fails): per tool a switch, a folder button, the
  version found and *Test*. Linux: Ghidra (the install folder with `Ghidra/application.properties`), Java (a JDK
  folder with `bin/java`, Java 25 or newer), Rust (a toolchain folder with `bin/rustc` and `bin/cargo`, host
  `x86_64-unknown-linux-gnu`, e.g. `~/.rustup/toolchains/<name>`); Windows also Python (the folder with
  `python.exe`), llvm-mingw and CMake (their install folders); on Linux also `linker`: a Zig
  folder, or a folder with a C compiler (`/usr` for the system's cc). Kept in `launcher.cfg` as `tool.<name>=<folder>` and
  `tool.<name>.use=yes|no`. A version other than the pinned one is used with a warning: a different Ghidra or Java
  can decompile differently, which the build detects by comparing the decompile with the release's manifest
  (`tools/ghidra/decomp.sha256`). The driver alone: `build_game.py ... --tool ghidra=<dir>` or
  `RENOWHERE_TOOL_GHIDRA=<dir>` (also `JAVA`, `RUST`, `PYTHON`, `LLVM_MINGW`, `CMAKE`); `build_game.py --check-tools
  --tool ...` only checks. The own folders are never changed or deleted.
- **Offline files.** A pinned archive put into `<data root>/build-cache/downloads` is used without downloading when its
  sha256 matches. When a download fails, the error screen lists the missing files and *Open folder* opens that folder;
  `MISSING.txt` there names each file with its sha256 and official link. The same works while the setup downloads: it goes
  on with a file as soon as it lies in that folder (a slow download shows *Open folder* by itself).
- **Broken downloads** go on where they stopped, also after the launcher was closed.

## Frame and colours
The launcher draws the same frame as the game's title and pause menus (2026-11-27): the
public-domain Cleland ornament `port4/render/assets/frame/cleland_768x446.rgba` (provenance and the release caveat in
its README.txt), 9-slice with the game's proportions (border band 1/8 of the panel height), and the game's menu colours
(gold 174,135,53; selection light gold 226,180,82; text grey 200,192,192; navy 0,0,13). Earlier frame retraces
are no longer used (they stay in git history); the launcher writes nothing into the texture pack.

## Texture reading and upscaling
`renowhere-texdump` (crate `port4/texdump`, advisor 2026-11-27) reads the textures with the game's own translated code,
headless: per level it boots the level (as `rboot`) without a renderer and runs the original main loop for 14 s
(the dev dump's window), keeping every upload as `<fnv16>_<w>x<h>.rgba` (the pack key). `--all` runs levels 1..62 in
4 processes. Gate 2026-11-27: 4107 keys, identical to `dump.sh` (none missing, none extra), 3 min 34 s on the CPU,
no window, no GPU. Level 0 = the title: the launcher's title capture uses it (the 4 logo/frame textures), with the
game window as fallback.

Upscale step = `renowhere-texdump --all` into `<root>/texdump`, then `renowhere-upscale <texture dir> <texpack>
<model>` (crate `port4/upscale`, game-agnostic library + this binary): 4x-UltraSharp (ESRGAN layout, 351 convs) in fp32
on wgpu, no ComfyUI/Python. Only RGB goes through the model (transparent texels' colour bled first, pad 8 edge, as the
dev script upscale2.py); alpha = the source alpha nearest x4 (PS1 semi-transparency codes exact). Textures up to 160 px
whole, larger ones in tiles of 112 + 32 context. Resumable (existing outputs skipped, .part + rename); stdout
`progress <done> <total>`; exit 3 = no usable GPU (the launcher says so and offers Skip).
Gates (advisor 2026-11-27, a frozen local reference of 30 textures + MANIFEST): RGB max abs <= 1 vs
upscale2.py on 30 textures incl. 4 x 512x512 tiled (seam band max abs 1; 128 + 16 tiles failed with 8..14), alpha
byte-exact; the full 4107 in 7 min 48 s on an RX 9070 XT; vs the user's pack (3844 newer entries) RGB max abs <= 2.

The model: 4x-UltraSharp by Kim2091, CC BY-NC-SA 4.0 (non-commercial, credit the author). Not bundled. When the user
chooses Upscale and `<root>/models/4x-UltraSharp.safetensors` is missing, a screen names model, author, source and
licence and offers Download (curl / curl.exe by argv, `--proto =https`, pinned commit URL in setup.rs MODEL_URL, .part,
sha256 `36a340b5…bcbc` checked, then renamed), Choose file (same check) or Skip. Public release: licence question open
(NEEDS USER).

## Windows notes (tested on Windows 11 and stock Wine, 0.4.0)
- The release package is built on Linux by `tools/release_windows.sh` (x86_64-pc-windows-gnu with mingw; SDL3 built from
  source and linked into the exe, so there is no SDL3.dll; no Visual C++ runtime needed). Only `renowhere.exe` ships; the
  game itself is built on the player's machine (`renowhere-game.exe`).
- **"Windows protected your PC" (SmartScreen):** the launcher is not code-signed, so Windows may warn the first time you start
  a downloaded copy. Choose "More info", then "Run anyway". Check the file first if you like: right-click, Properties,
  Details shows "reNowhere launcher" and the version; the release notes list each file's SHA-256.
- No console window: the launcher and the game are Windows GUI programs. Their messages go to `launcher.log` in the data
  folder (the previous run's in `launcher.prev.log`); started from a terminal, they print there instead.
- Downloads go through Windows' own `curl.exe` (Windows 10 1803 and later) or, where there is none, WinHTTP. One that is slow
  (under 3 MB/s) tries the other way for a few seconds and goes on with the faster one; `downloads.log` in the downloads folder
  names both speeds. Unpacking is built in. So it also runs under stock Wine, which has neither `curl.exe` nor `tar.exe`.
- Nothing is created directly under `C:\`: a data folder whose path the build tools cannot use (non-ASCII letters, or more
  than 86 characters: Windows' limit is 259 for the longest file of the build) gets its build files under
  `%LOCALAPPDATA%\reNowhere\build-<hash>` (or `%ProgramData%` when the user name itself is not plain). The game, saves and
  settings stay in the data folder. The Ready page names the folder; it can be deleted when reNowhere is no longer used.
- A mounted ISO (double-click in Explorer) is a drive letter: "Disc folder…" on `E:\` works as well as the image.

## Development
- `renowhere --make-manifest <iso> "<name>"` prints a `Disc` entry for `src/manifest.rs`.
- Tests (need the user's ISO, local): `cargo test --release -p launcher` (ISO listing, extraction into
  a scratch home given by `RENOWHERE_TEST_HOME`).
- Drafts: `spec/*.md` went to the local model; `iso.rs`, `setup.rs`, `art.rs`, `gfx.rs`, `ui.rs` were reviewed and
  partly rewritten (marked in each file's header).
