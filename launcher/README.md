# reNowhere launcher (`renowhere`)

The release front door. **First start:** a small window asks for the user's Bugs Bunny: Lost in Time PC CD (an `.iso`
or the folder of the inserted/mounted disc; drag and drop works too), identifies it against `src/manifest.rs` (names,
sizes, FNV-1a 64 of every file; no game data in the repo), copies the files the port needs with a hash check, builds
the game and asks about texture upscaling. **Later starts:** a quick check (sizes and the `bugs.exe` hash), then the game starts
directly. `renowhere --setup` opens the setup again.

Advisor rulings 2026-11-27 (design: side-session notes `launcher-design.md`): own ISO 9660 reader with Joliet
(no dependency), SDL3 2D renderer and fontdue (both already in the tree), upscaler = own wgpu runner later (hook below).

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
| `launcher.cfg` | `disc=` (the base), `setup=done`, `upscale=kept/original/skipped/done`, `built_base=`, `tool.<name>=` own tool folders |
| `saves/`, `texpack/` | as before (the game's own) |

The game is started as `<game> "bugs.exe /OPENGL"` (no recording: it builds its machine profile from this computer,
render/src/profile.rs, main session bd50688) with `GAMEDIR`, `TEXPACK`, `RENOWHERE_SAVES`
set; the user's settings file `saves/renowhere.cfg` (formerly `port.cfg`, still read when the new one is missing) applies as usual. On Linux the launcher `exec`s the game (one process); on Windows it waits
for it and exits with its code.

The title's logo is made sharp beside the setup by a second process of the launcher (`renowhere --title-logo`, lowest priority,
`src/logo`): it traces the letters of the game's own texture, and the other languages from the small pictures in the disc's start
program, which the import keeps in the data folder's `title-logo`. What it did is in `title-logo/log.txt`. Nothing waits for it; without
its pictures the game and the launcher show the game's own logo.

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

## The look
The setup looks like the game's own title menu: the plank
warehouse with its crates, the logo, one gold-framed panel, the menu font, words without button boxes, the chosen word
yellow and blinking, green for what is done. Pixel art is scaled with nearest filtering straight to the window's
resolution; only folder names, error messages and tool versions use a smooth font (Noto Sans).

- **Nothing of the game is in the launcher or the repo.** As soon as a disc is identified, `gameart.rs` reads the textures from
  its `bze/title.bze` and the font's character table from its `bin/bugs.exe`. Before that, or when anything there is not as
  expected, the launcher shows its own art (`own.rs`: planks, paving, crates, frame and carrot drawn by code; Bowlby One SC
  as a pixel font).
- `theme.rs` is the description of one game's launcher: names, colours, which textures are used where, the room, the panel,
  the disc editions. A launcher for another game brings its own `Theme` (and stand-ins in `own.rs`).
- `text.rs`: every text in the game's six languages, named by its English wording; tests keep it complete. The launcher
  speaks the language saved with the game (`saves/config.pc`), else the computer's; the game's own language is chosen in the game. Messages of the build tools stay English.
- `room.rs` draws the room on the CPU, once per window size; `gfx.rs` is the drawing layer: layout units 1280 x 720, any window
  from 640 x 360 up.
- Keyboard (arrows, Tab, Enter/Space, Esc), mouse, and gamepads (D-pad or left stick; confirm and back by the button's label,
  so A is A on a Nintendo pad too). The prompts at the bottom right follow the device used last.
- The window opens as large as it was left (`window` in `launcher.cfg`). A new install asks Modern or Original before the first game (`look.rs`).

## Texture reading and upscaling
`renowhere-texdump` (crate `port4/texdump`, advisor 2026-11-27) reads the textures with the game's own translated code,
headless: per level it boots the level (as `rboot`) without a renderer and runs the original main loop for 14 s
(the dev dump's window), keeping every upload as `<fnv16>_<w>x<h>.rgba` (the pack key). `--all` runs levels 1..62 in
4 processes. Gate 2026-11-27: 4107 keys, identical to `dump.sh` (none missing, none extra), 3 min 34 s on the CPU,
no window, no GPU. Level 0 = the title.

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
- Seeing every screen: `cargo build --release -p launcher --features gallery`, then with a scratch `RENOWHERE_HOME`:
  `LAUNCHER_GALLERY=1 LAUNCHER_SHOTS=shots renowhere --setup` shows each screen with a made-up state, saves a picture of it and
  lists texts that do not fit. `LAUNCHER_LANG=0..5` (en fr de es it nl) and `LAUNCHER_WINDOW=<w>x<h>` pick language and size;
  `LAUNCHER_GALLERY=input` checks keys, mouse and pad handling. Put `run/game/bze/title.bze` and `run/game/bin/bugs.exe` of
  your disc into the scratch home for the original art. The feature is never part of a release.
- Drafts: `spec/*.md` went to the local model; `iso.rs`, `setup.rs`, `ui.rs` were reviewed and partly
  rewritten; the look (`theme.rs`, `gameart.rs`, `own.rs`, `room.rs`, `text.rs`, `gfx.rs`) is hand-written (the local model was off).
