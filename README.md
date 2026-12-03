# reNowhere

![reNowhere: a Stone Age level in 21:9, rendered at 3440x1440](docs/dino-21x9.png)

*Somebody took a wrong turn in time. This is the burrow they dug back out of.*

reNowhere is a native port of **Bugs Bunny: Lost in Time** (PC, 1999) for Linux and Windows. It runs without Wine and
without the original executable. Play it as the original was, or in widescreen at your monitor's refresh rate with the
fixes and options of the BBLIT-Remaster mod and more.

## Bring your own carrot

reNowhere contains **no part of the game**: no code, no game files, no sounds. You bring your own copy, and the launcher
builds the port on your computer from it:

- your own `bugs.exe` is decompiled and translated into the game's code, right there on your machine;
- the game's data is copied from your own disc.

Nothing from the game is downloaded, and nothing from the game is in this repository or in the release files.

## What's in the basket

- **Two presets:** **Original** plays and looks like the original PC game (an even 30 frames per second, each game
  frame shown once, as the original draws them); it is what a new install starts with, and the lightest on older
  hardware. **Modern** turns on everything below.
  Every improvement is also its own setting in the pause menu (any change makes the preset "Custom").
- **Widescreen (Hor+):** more of the world at the sides, the HUD at the screen edges.
- **Smooth frames:** drawn at any refresh rate while the game logic keeps its original 30 Hz step, or at a fixed rate.
- **BBLIT-Remaster's fixes and options:** draw distance with fog and haze, PS1 brightness, PS1 transparency, the
  sound and gameplay fixes, anti-aliasing (MSAA 2x / 4x / 8x or SMAA).
- **Fixes of the PC version's own bugs**, in every preset: for example the hub floor's dark shapes (the PC version's
  depth test cut the floor's glow layers) are gone.
- **Renderer:** Vulkan on Linux; DirectX 12 by default on Windows (Vulkan and OpenGL as fallbacks).
- **Controllers:** any controller SDL recognises. The game's hints show that controller's buttons: Xbox, PlayStation,
  Switch, GameCube, Steam Controller, Steam Deck, or a neutral set.
- **Keyboard and mouse:** WASD keys (by position, so ZQSD on AZERTY) and a mouse camera with its own speed and invert
  setting; on in Modern. The mouse is taken only while you play and let go in menus and when the window loses focus.
- **Menus:** our gold-framed title and pause menus in every preset, in the game's language (English, French, German,
  Spanish, Italian, Dutch). The pause menu has five tabs; "Show advanced" adds three tabs with the technical settings.
  A setting that has no effect with the chosen renderer is grey and says why.
- **Both PC editions:** the US 1.6 and the European 1.0 release, each checked against its own original game. With both
  discs imported you get the languages of both; "Discs…" in the launcher adds or removes a disc and chooses which
  release you play ("Play as US 1.6 / Europe 1.0", one rebuild). A language is offered only when its speech and its
  loading screens are on one of your discs.
- **Language and English speech:** pick the game's language in the launcher (for discs whose installer offered a
  choice); "English speech" in the pause menu keeps the English voices with the text in your language.
- **Loading screens** shown 4:3 at full height instead of stretched, each for 3 seconds as the logos (Modern).
- **Fonts:** a new lettering for the menus and the game's texts, or the game's own letters, chosen separately.
- **Texture upscaling, if you want it:** runs on your own GPU with the 4x-UltraSharp model, which is downloaded only
  if you say yes to its licence. A pack is made for the colours it is shown with; a pack from 0.2.x (PC colours) is
  offered for an "Upscale again" for Modern, and the old one stays in use until the new one is done.
- **Saves:** in the game's own format.
- **Portable:** the download keeps the build, the game, saves and settings in a `renowhere-data` folder next to the
  launcher (delete `portable.txt` for the per-user folder instead). If you used an earlier reNowhere without portable
  mode, the launcher keeps using that data folder (`%APPDATA%\renowhere` or `~/.local/share/renowhere`), so your saves
  stay; to start fresh next to the launcher, create an empty `renowhere-data` folder there first. The launcher shows
  the data folder it uses, and the build folder when the build has to live elsewhere (see *Known issues*).
- **Your own tools, if you like:** "Own tools…" lets the build use your own Ghidra, Java and Rust (on Windows also Python,
  llvm-mingw and CMake) instead of downloading them, so a build still works when a download does not.

## What you need in your rabbit hole

- **Bugs Bunny: Lost in Time, PC CD (1999)**, the US edition (English / French / Spanish) or the European edition
  (English, French, German, Italian, Spanish, Dutch), or a disc image of it (`.iso`, `.bin` / `.cue`).
  The tested disc is the US release, version 1.6, serial 47031-301BUG, verified against
  [Redump entry 41857](http://redump.org/disc/41857/):
  - as a raw track (`.bin`, 2352-byte sectors, 618,639,504 bytes): MD5 `647df8452f2850a6fc5f70221086cf27`,
    SHA-1 `d49c02d8e7ddce02975d7300ca6c70a2e80d5752` (the Redump track checksums; read since release 0.3.0, the
    launchers up to 0.2.4 read only the `.iso` form);
  - as an `.iso` (2048-byte sectors, volume label `BBLIT`, 538,679,296 bytes): MD5 `0e27fd965a462e68a91570865105a85a`,
    SHA-256 `063843cd1c67347cc7dc5aba04b0c66167cc81d5fe78d836bb2308a17d47ae78`.

  The launcher checks the game's files, not the image as a whole. The file that has to match exactly is
  `Datas\bin\bugs.exe`: SHA-256 `6e15f92076614e3ee218c34c5dee566bf273e5bfee77d831cfbf78aa2d29e235` (US 1.6) or
  `74ab71e175a3f186460582cf5b870c2d216ff10d7fedd683b960aa59269f1be4` (Europe 1.0).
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
   mini PC. After that, starting reNowhere goes straight to the game. An update from 0.2.x keeps your saves and the
   imported game files (no new import) and rebuilds the game once, about as long as the first build.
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
  [retro-gl11](https://github.com/MissingTheDao/retro-gl11) 0.1.2,
  [retro-sdl](https://github.com/MissingTheDao/retro-sdl) 0.1.0 and
  [retro-wgpu](https://github.com/MissingTheDao/retro-wgpu) 0.4.1 (all MIT OR Apache-2.0).

The release packages carry exactly this tree next to the launcher.

## How it was made

reNowhere was written mostly by AI (Anthropic's Claude and a local language model) under the direction of its
maintainer, who sets the goals, tests every build and decides what ships. Each change is checked against the original
game's behaviour before it lands.

## What is verified

reNowhere is checked against the original PC game running the same input (US 1.6 and Europe 1.0, the executables
listed above). A check passes only when the port and the original agree.

- **Level checks:** 6 levels (B07, B21, B49, B51, B52, B57) and 2 scripted runs, 600 game steps each from the same pad
  input; the game state is compared every step and must be identical. All pass.
- **Frame checks:** 3 levels (B04, B21, B57), compared as pictures (77, 77 and 19 frames): 100 % of the pixels within
  2 levels of the original, except one fade-out frame in B57 where the capture is one step off (the capture, not the
  game). The same in the Europe 1.0 edition.
- **Demo checks:** the game's four attract-mode demos run on the port and on the original: the game state matches every
  step, and the pictures match (one demo frame at 99.9 %).
- **Sound checks:** in the four demos, which effects, music and speech play is compared with the original step by
  step: all four match.
- **Played levels:** levels recorded by a human player, replayed on the original and on the port: the hub (LS01) and
  the first Stone Age level (L01A) are identical. More levels follow one at a time.
- **Reproducible build:** every player's build decompiles to exactly the same code as the release (checked against a
  manifest, per edition).

Not verified yet: the levels not listed above, beyond what the demos cover. Report anything that plays differently
from the original.

## Known issues

- **Windows:** the first build may show a Windows Firewall prompt for Java (used by the decompile step). Choose Cancel
  or Deny; nothing needs network access there.
- **Windows:** when the data folder's path has characters the build tools cannot handle (letters outside plain
  English, a typographic apostrophe, & or !), the build files go to `C:\renowhere-build-<number>`; the launcher shows
  that folder. The game, saves and settings stay in the data folder. Delete the build folder yourself when you remove
  reNowhere.
- **Linux:** the same for a data folder with letters outside plain English in its path (an umlaut in the home folder's
  name, for example): the build files go to `~/.cache/renowhere-build-<number>` (or a private folder in `/var/tmp`), and
  the launcher shows it.
- **Floor layers, Original preset:** part of a floor's glow can show the PC version's dark patches for up to about a
  second when it first comes into view (the hub and some levels). Modern is unaffected.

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
