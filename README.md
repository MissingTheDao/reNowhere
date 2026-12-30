# reNowhere

![reNowhere: a Stone Age level in 21:9, rendered at 3440x1440](docs/dino-21x9.png)

*Somebody took a wrong turn in time. This is the burrow they dug back out of.*

<a href="https://quiverlauncher.com/apps/bugs-bunny-lost-in-time-renowhere">
  <img src="https://quiverlauncher.com/badges/available-on-quiver.png" alt="Available on Quiver Launcher" height="56" />
</a>

reNowhere is a native port of **Bugs Bunny: Lost in Time** (PC, 1999) for Linux and Windows. It runs without Wine;
the original program is only read, never started. Play it as the original was, or in widescreen at your monitor's refresh rate with the
fixes and options of the BBLIT-Remaster mod and more.

## Bring your own carrot

reNowhere contains **no part of the game**: no original code, no game files, no sounds. You bring your own copy, and
the launcher builds the port on your computer from it:

- your own `bugs.exe` is decompiled and translated into the game's code, right there on your machine;
- the game's data is copied from your own disc.

Nothing from the game is downloaded, and nothing from the game is in this repository or in the release files.

## What's in the basket

- **Two presets:** **Original** is the PC game as it shipped, its own menus and bugs included (an even 30 frames per
  second, each game frame shown once, as the original draws them), and the lightest on older hardware. **Modern** turns
  on the fixes and the new look. A new install asks which one you want; you can change it later in Settings, first row: Preset.
  Every improvement is also its own setting (any change makes the preset "Custom").
- **Widescreen (Hor+):** more of the world at the sides. In Modern the HUD stands at the screen's edges and is no longer
  squeezed.
- **Smooth frames:** drawn at any refresh rate while the game logic keeps its original 30 Hz step, or at a fixed rate.
- **BBLIT-Remaster's fixes and options:** draw distance with fog and haze, PS1 brightness, PS1 transparency, the
  sound and gameplay fixes, anti-aliasing (MSAA 2x / 4x / 8x or SMAA).
- **Fixes of the PC version's own bugs**, on in Modern: for example the dark shapes on the floor of the time machine,
  where you choose a level, are gone (the PC version's depth test cut the floor's glow layers), and a skipped talk no
  longer leaves the wrong music playing in a boss fight.
- **The PlayStation version's drawing order** in about half of the levels (Modern): it fixes surfaces that flickered or
  covered each other wrongly. The other levels look better without it and keep the PC version's.
- **Renderer:** Vulkan on Linux; DirectX 12 by default on Windows (Vulkan and OpenGL as fallbacks).
- **Controllers:** any controller SDL recognises. In Modern the game's hints show that controller's buttons: Xbox,
  PlayStation, Switch, GameCube, Steam Controller, Steam Deck, or a neutral set.
- **Keyboard and mouse:** W, A, S, D for walking and Space for jumping, and a mouse camera with its own speed and
  invert setting; on in Modern. The mouse is taken only while you play and let go in menus and when the window loses focus.
- **Menus:** in Modern, title, pause and settings menus in the game's own letters, drawn sharp at your resolution, in
  the game's language (English, French, German, Spanish, Italian, Dutch). Settings opens from the title screen and from
  the pause menu; its first row is the preset, its pages are Video, Controls, Sound, Graphics, Game fixes, Menus and Advanced. Original keeps the PC
  version's own menus; there, press Select or F10 on the title screen or in the pause menu for the same Settings.
- **Both PC editions:** the US 1.6 and the European 1.0 release. With both discs imported you get the languages of both;
  "Discs…" in the launcher adds or removes a disc and chooses which release you play ("Play as US 1.6" or "Play as EU
  1.0", one rebuild). A language is offered only when its speech and its loading screens are on one of your discs.
- **Languages:** the European edition opens with a language screen; "Language choice" under Settings > Menus shows it at
  every start, only at the first, or never. If you play as US 1.6 with the European disc imported too, you pick the
  language in the launcher. "English speech" under Settings > Sound keeps the English voices with the text in your
  language.
- **Loading screens** shown 4:3 at full height instead of stretched, each for 3 seconds as the logos (Modern).
- **Sharper textures, if you want them:** the launcher upscales the game's textures on your own GPU with the 4x-UltraSharp
  model, which is downloaded only if you say yes to its licence. See-through things such as glass, railings and glows
  keep the original's pictures.
- **Saves:** in the game's own format.
- **Portable:** the download keeps the build, the game, saves and settings in a `renowhere-data` folder next to the
  launcher (delete `portable.txt` for the per-user folder instead). If you used an earlier reNowhere without portable
  mode, the launcher keeps using that data folder (`%APPDATA%\renowhere` or `~/.local/share/renowhere`), so your saves
  stay; to start fresh next to the launcher, create an empty `renowhere-data` folder there first. The launcher shows
  the data folder it uses, and the build folder when the build has to live elsewhere (see *Known issues*).
- **Your own tools, if you like:** "Own tools…" lets the build use your own Ghidra, Java and Rust (on Linux also
  the linker: a Zig folder, or one with a C compiler; on Windows also Python, llvm-mingw and CMake) instead of downloading them, so a build still works when a download does not.

## What you need in your rabbit hole

- **Bugs Bunny: Lost in Time, PC CD (1999)**, the US edition (English / French / Spanish) or the European edition
  (English, French, German, Italian, Spanish, Dutch), or a disc image of it (`.iso`, `.bin` / `.cue`).
  The tested disc is the US release, version 1.6, serial 47031-301BUG, verified against
  [Redump entry 41857](http://redump.org/disc/41857/):
  - as a raw track (`.bin`, 2352-byte sectors, 618,639,504 bytes): MD5 `647df8452f2850a6fc5f70221086cf27`,
    SHA-1 `d49c02d8e7ddce02975d7300ca6c70a2e80d5752` (the Redump track checksums);
  - as an `.iso` (2048-byte sectors, volume label `BBLIT`, 538,679,296 bytes): MD5 `0e27fd965a462e68a91570865105a85a`,
    SHA-256 `063843cd1c67347cc7dc5aba04b0c66167cc81d5fe78d836bb2308a17d47ae78`.

  The launcher checks the game's files, not the image as a whole. The file that has to match exactly is
  `Datas\bin\bugs.exe`: SHA-256 `6e15f92076614e3ee218c34c5dee566bf273e5bfee77d831cfbf78aa2d29e235` (US 1.6) or
  `74ab71e175a3f186460582cf5b870c2d216ff10d7fedd683b960aa59269f1be4` (Europe 1.0).
- **Linux** (x86-64), see below, or **Windows 10/11** (x64). The Windows package also runs under Wine, in a window
  (tried with Wine 11.23); on Linux the AppImage is the better choice.
- For the first build: about **1 GB** of downloads, and about **4 GB** of disk space on Linux or **5 to 7 GB** on Windows.
  Most of it is the build cache, which can be deleted afterwards. Sharper textures take about 1 GB more.

**Linux: what must be installed.** Python 3 and curl, which most distributions already have. SDL3 comes with reNowhere, and
the launcher downloads the build tools itself. It needs glibc 2.31 or newer, so distributions from about 2020 on. If curl is
missing:
- Arch: `sudo pacman -S --needed curl`
- Fedora: `sudo dnf install curl`
- Debian / Ubuntu: `sudo apt install curl`

Steam Deck: nothing has to be installed there. A player reported that 0.4.1 installs and starts on one; we have no Steam Deck to test with.

If you build from this repository instead of the release, you need a C compiler and SDL3 (3.2 or newer) with its development
files as well.

## Down the hole in four hops

1. Download the launcher from the [releases](../../releases):
   - Linux: `renowhere-<version>-x86_64.AppImage`. Make it executable and run it.
   - Windows: `renowhere-<version>-windows-x64.zip`. Unpack it and run `renowhere.exe`.
2. Pick your disc, your disc image, or the folder of a mounted disc. The launcher checks it and copies the game's data.
3. The launcher builds the game. The first time, it downloads the pinned build tools (Ghidra, a Java runtime, the
   Rust toolchain, on Linux Zig for linking and on Windows Python), checks each one against its SHA-256, decompiles your `bugs.exe`, generates
   the game code and compiles it. Measured: about 5 minutes on a fast desktop PC with Linux, about 35 minutes on an Intel
   N150 mini PC with Windows 11. Then it asks whether you want to play in Modern or Original. After that, starting reNowhere goes straight to the game. An update keeps your saves,
   settings and imported files and rebuilds the game once.
4. Play. The launcher puts reNowhere in your app menu (Linux) or your Start menu (Windows).

## How the trick works

reNowhere's own code (renderer, sound, input, menus, launcher) is in this repository. Most of the game's logic is not:
it is translated on your computer, from your copy, by the tools in `tools/`: decompile, apply this repository's
reference patches, translate to Rust, compile. The generated code is checked against a fixed list of hashes, so every
player builds from the same tested code.

Some of the game's functions are being replaced, step by step, with versions rewritten by hand, to make the game faster
and easier to improve. These are our own code, written after studying how the original functions work, and they are part
of this repository. So far that is one: the function that draws each frame.

## Where things live

- The port is the repository itself: the host, renderer, sound, input, menus and launcher, with the build tools in
  `tools/`.
- The shared crates it builds against are separate public repositories, pinned by commit in `render/Cargo.toml`:
  [retro-audio](https://github.com/MissingTheDao/retro-audio) 0.2.6,
  [retro-gl11](https://github.com/MissingTheDao/retro-gl11) 0.1.2,
  [retro-sdl](https://github.com/MissingTheDao/retro-sdl) 0.1.0 and
  [retro-wgpu](https://github.com/MissingTheDao/retro-wgpu) 0.4.1 (all MIT OR Apache-2.0).

The release packages carry exactly this tree next to the launcher.

## Testers wanted

We can only try this on a few computers. If you have an NVIDIA card, Windows 10, a Steam Deck or a controller we don't know, tell us how it runs: [open an issue](https://github.com/MissingTheDao/reNowhere/issues) with your system, graphics card, controller and the newest log. "Everything works" helps us too. The log can contain folder names with your user name, so please have a look at it first.

## How it was made

reNowhere was written mostly by AI (Anthropic's Claude and a local language model) under the direction of its
maintainer, who sets the goals, tests every build and decides what ships. Each change is checked against the original
game's behaviour before it lands.

## What was checked for 0.4.0

reNowhere is checked against the original PC game (US 1.6) playing the same recorded input. These checks ran while 0.4.0
was made, in the Original look; the two boss fights and the menu runs were repeated shortly before the release.

- **Played sessions:** nine recorded sessions of a person playing, about 580,000 game steps (more than five hours), across
  64 levels, boss fights and story scenes. The game's state was compared with the original's at every step and the sound
  effects, music and speech it started as well: they matched, apart from a few leftover memory values that the game did not
  use again.
- **Two boss fights** (3,027 and 5,799 steps) are among them; on them, the last builds before the release gave exactly the
  same record again.
- **Pictures:** one frame in 30 from those sessions, about 19,000 in all, was compared with the original's. None failed; a
  handful could not be compared, and menu and text screens were left out.
- **Original's title and pause menus:** scripted runs through both gave the same state as the original game.
- **The PlayStation drawing order does not change the play:** eight of those sessions gave the same record with it on.
- **European edition:** its build plays the second boss fight step for step like the US build. It was not compared with
  the original European game as closely.
- **Fresh installs:** both editions, with the release files, on Linux and under Wine, from the disc image to Nowhere,
  the pause menu and back to the title. Each build generated the expected code. On a mini PC with Windows 11 (Intel
  N150) the US edition was installed from the release file too, played into Nowhere, and switched to full screen and
  back.
- **Saves:** a 0.3.1 save loads in 0.4.0, and a game saved in 0.4.0 loads again.

Not checked: the other levels and scenes against the original, and anything a player does that is not in those sessions.
Modern has no original to compare with; its pictures were looked at by eye. Report anything that plays differently from
the original.

## Known issues

- **Windows:** the first build may show a Windows Firewall prompt for Java (used by the decompile step). Choose Cancel
  or Deny; nothing needs network access there.
- **Windows:** when the data folder's path is longer than 86 characters, or has characters the build tools cannot handle
  (letters outside plain English, a typographic apostrophe, & or !), the build files go to
  `%LOCALAPPDATA%\reNowhere\build-<number>`; the launcher shows that folder. The game, saves and settings stay in the data
  folder. Delete the build folder yourself when you remove reNowhere.
- **Linux:** the same for a data folder with letters outside plain English in its path (an umlaut in the home folder's
  name, for example): the build files go to `~/.cache/renowhere-build-<number>` (or a private folder in `/var/tmp`), and
  the launcher shows it.
- **Wine:** switching Fullscreen on can close the game. Stay in the window, or use the AppImage on Linux.
- **Original preset:** some floors show the PC version's dark patches (in the time machine, for example), as the original
  does. Modern fixes them.

The issues of each version are listed in its release notes.

## Credits and licences

- **reNowhere:** MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`, `NOTICE`).
- **BBLIT-Remaster** by InLineR495 (MIT): the fixes and options follow it. <https://github.com/InLineR495/BBLIT-Remaster>
- **SMAA** by Jorge Jimenez, Jose I. Echevarria, Belen Masia, Fernando Navarro and Diego Gutierrez (MIT): the SMAA
  anti-aliasing. <https://github.com/iryoku/smaa>
- **Noto Sans** and **Bowlby One SC** (the launcher's text) and **Liberation Sans** (the trademark notice at the start),
  all under the SIL Open Font License 1.1.
- **The launcher's frame:** an ornament from the Cleland Ornaments in American Type Founders' 1923 specimen book (public
  domain in the United States; Wikimedia Commons, `Cleland_frame_9612.svg`).
- **Thanks to Kenney** (<https://kenney.nl>), whose Input Prompts (CC0) were the button icons up to 0.3.1.
- **SDL3** (Zlib licence) is in both packages. Its texts, and those of the Rust libraries inside the launcher:
  `LICENSES-SDL3-ZIG.txt` and `LICENSES-RUST.txt`.
- **Downloaded by the launcher, not included:** Ghidra (Apache 2.0), Eclipse Temurin (GPLv2 with the Classpath
  Exception), Rust (MIT / Apache 2.0), on Linux Zig (MIT), and on Windows Python (PSF License), llvm-mingw and CMake, and on request the 4x-UltraSharp model by
  Kim2091 (CC BY-NC-SA 4.0).

Bugs Bunny, Looney Tunes and all related characters and names are trademarks of Warner Bros. Bugs Bunny: Lost in Time
was developed by Behaviour Interactive and published by Infogrames. reNowhere is a fan project, not affiliated with or
endorsed by any of them.

*The hole's dug. The carrot is yours to bring.*
