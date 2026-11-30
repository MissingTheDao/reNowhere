# reNowhere

![reNowhere: a Stone Age level in 21:9, rendered at 3440x1440](docs/dino-21x9.png)

*Somebody took a wrong turn in time. This is the burrow they dug back out of.*

reNowhere is a native port of **Bugs Bunny: Lost in Time** (PC, 1999) for Linux and Windows. It runs without Wine and
without the original executable, in widescreen, at your monitor's refresh rate, with the fixes and options of the
BBLIT-Remaster mod.

## Bring your own carrot

reNowhere contains **no part of the game**: no code, no game files, no sounds. You bring your own copy, and the launcher
builds the port on your computer from it:

- your own `bugs.exe` is decompiled and translated into the game's code, right there on your machine;
- the game's data is copied from your own disc.

Nothing from the game is downloaded, and nothing from the game is in this repository or in the release files.

## What's in the basket

- **Widescreen (Hor+):** more of the world at the sides, the HUD at the screen edges.
- **Smooth frames:** drawn at any refresh rate while the game logic keeps its original 30 Hz step, or at a fixed rate.
- **BBLIT-Remaster's fixes and options:** draw distance with fog and haze, PS1 brightness, PS1 transparency, the
  sound and gameplay fixes, 4x MSAA. One difference is listed under *Known issues*.
- **Controllers:** any controller SDL recognises. The game's hints show that controller's buttons: Xbox, PlayStation,
  Switch, GameCube, Steam Controller, Steam Deck, or a neutral set.
- **Menus:** a pause menu with Game, Display, Graphics and Controls; the title menu in the original's place.
- **Texture upscaling, if you want it:** runs on your own GPU with the 4x-UltraSharp model, which is downloaded only
  if you say yes to its licence.
- **Saves:** in the game's own format.

## What you need in your rabbit hole

- **Bugs Bunny: Lost in Time, PC CD (1999, English / French / Spanish edition)**, or a disc image of it.
- **Linux** (x86-64) with Python 3, or **Windows 10/11** (x64).
- For the first build: about **1 GB** of downloads and about **4 GB** of disk space for the build cache. The cache
  can be deleted afterwards.

## Down the hole in four hops

1. Download the launcher from the [releases](../../releases):
   - Linux: `renowhere-<version>-x86_64.AppImage`. Make it executable and run it.
   - Windows: `renowhere-<version>-windows-x64.zip`. Unpack it and run `renowhere.exe`.
2. Pick your disc, your disc image, or the folder of a mounted disc. The launcher checks it and copies the game's data.
3. The launcher builds the game. The first time, it downloads the pinned build tools (Ghidra, a Java runtime, the
   Rust toolchain, and on Windows Python), checks each one against its SHA-256, decompiles your `bugs.exe`, generates
   the game code and compiles it. Measured: about 4 minutes on a fast desktop PC, about 25 minutes on an Intel N150
   mini PC. After that, starting reNowhere goes straight to the game.
4. Play. The launcher puts reNowhere in your app menu (Linux) or your Start menu (Windows).

## How the trick works

reNowhere's own code (renderer, sound, input, menus, launcher) is in this repository. The game's logic is not. It is
translated on your computer, from your copy, by the tools in `tools/`: decompile, apply this repository's reference
patches, translate to Rust, compile. The result is checked against a fixed list of hashes, so every player gets the
same tested build.

## Where things live

- The port is the repository itself: the host, renderer, sound, input, menus and launcher, with the build tools in
  `tools/`.
- The shared crates it builds against are separate public repositories, pinned by commit in `render/Cargo.toml`:
  [retro-audio](https://github.com/MissingTheDao/retro-audio) 0.2.6,
  [retro-gl11](https://github.com/MissingTheDao/retro-gl11) 0.1.1,
  [retro-sdl](https://github.com/MissingTheDao/retro-sdl) 0.1.0 and
  [retro-wgpu](https://github.com/MissingTheDao/retro-wgpu) 0.4.1 (all MIT OR Apache-2.0).

The release packages carry exactly this tree next to the launcher.

## How it was made

reNowhere was written mostly by AI (Anthropic's Claude and a local language model) under the direction of its
maintainer, who sets the goals, tests every build and decides what ships. Each change is checked against the original
game's behaviour before it lands.

## Known issues

- **Loading pictures** are stretched to the window's width. BBLIT-Remaster shows them in 4:3.

## Credits and licences

- **reNowhere:** MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`, `NOTICE`).
- **BBLIT-Remaster** by InLineR495 (MIT): the fixes and options follow it. <https://github.com/InLineR495/BBLIT-Remaster>
- **Kenney Input Prompts** (CC0): the button icons.
- **Noto Sans** and **Bowlby One SC** (SIL Open Font License 1.1): the fonts.
- **Menu frame:** an ornament from the Cleland Ornaments in American Type Founders' 1923 specimen book (public domain in
  the United States; Wikimedia Commons, `Cleland_frame_9612.svg`).
- **Downloaded by the launcher, not included:** Ghidra (Apache 2.0), Eclipse Temurin (GPLv2 with the Classpath
  Exception), Rust (MIT / Apache 2.0), and on Windows Python (PSF License), llvm-mingw and CMake, and on request the 4x-UltraSharp model by
  Kim2091 (CC BY-NC-SA 4.0).

Bugs Bunny, Looney Tunes and all related characters and names are trademarks of Warner Bros. Bugs Bunny: Lost in Time
was developed by Behaviour Interactive and published by Infogrames. reNowhere is a fan project, not affiliated with or
endorsed by any of them.

*The hole's dug. The carrot is yours to bring.*
