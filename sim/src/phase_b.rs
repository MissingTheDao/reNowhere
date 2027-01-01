//! Phase B of the object pass (Q20, model-drafted; reviewed against the decompile).
use crate::mem::Mem;
use crate::pass::Outside;
use crate::Sim;

pub trait OutsideB: Outside {
    /// What the menus of `game::menus` remember; None: the level's own things are the menus.
    fn menus(&mut self) -> Option<&mut crate::game::menus::Menus> { None }
    fn handler_missing(&mut self, mem: &mut Mem, kind: u16, obj: u32);
    fn anim_start(&mut self, mem: &mut Mem, obj: u32, anim_ptr: u32, unk1: u32, unk2: u32, time: u32);
    /// A script condition id not ported yet (0x42a7d0 table 0x4ac550); returns the value to use.
    fn cond_missing(&mut self, mem: &mut Mem, id: u8, obj: u32, rec: u32) -> u32;
    /// A script action id not ported yet (0x42c6d0 table 0x4ac6e0).
    fn act_missing(&mut self, mem: &mut Mem, id: u8, obj: u32, rec: u32);
    /// 0x4373f0(&{x, y, z}): camera follow after the player is placed (not ported).
    fn player_cam(&mut self, mem: &mut Mem, x: i32, y: i32, z: i32);
    /// 0x41d5f0: apply the effect volume 0x9ca854 to the DirectSound buffer (platform; default: nothing).
    fn sound_volume(&mut self, _mem: &mut Mem) {}
    /// 0x409a10: write the settings 0x9ca820 (0x80 bytes) to the config file (platform; default: nothing).
    fn save_config(&mut self, _mem: &mut Mem) {}
    /// 0x41d5c0: stop the music buffer (platform; default: nothing).
    fn music_stop(&mut self, _mem: &mut Mem) {}
    /// 0x41f7f0: stop the speech stream (platform; default: nothing).
    fn stream_stop(&mut self, _mem: &mut Mem) {}
    /// 0x41e2b0: the music state machine (DirectSound + QueryPerformanceCounter; also owns the music state
    /// 0x4b2277 / 0x4b1c60 / 0x4abf9c, which therefore lives on the audio side; default: nothing).
    fn music_update(&mut self, _mem: &mut Mem) {}
    /// 0x402180(&x, &y, &buttons): poll the joystick into the three words; returns 0 when there is no device
    /// (platform input; default: no device).
    fn joy_poll(&mut self, _mem: &mut Mem, _x: u32, _y: u32, _buttons: u32) -> u32 { 0 }

    // ---- Host interface of the step (main_loop 0x4065e0, coordinator decision (a) 2026-11-17). One method per
    // original function; contract: what it may read / must not write / returns. Defaults do nothing (a host without
    // that duty). "Game state" = anything the simulation reads; a hook whose original writes game state is listed in
    // step4/PLAN.md with its taint-check result.
    // input
    /// Device read of 0x4491c0 (its message pump and 0x403010 / 0x4023e0 / 0x402290; the pad
    /// processing after it is simulation code, f_004491c0). Writes ONLY the pad words: packet 0x4b31c0 (8 bytes),
    /// 0x4b18d0 (u16), 0x7c95f8 (u32) (the injected replay writes exactly these, at 0x44923d); reads anything.
    fn input_poll(&mut self, _mem: &mut Mem) {}
    /// 0x449080: pad device status and actuators (0x402fe0 / 0x408a50 / 0x417010). May write
    /// 0x4b31c1 (0 without a pad) and the actuator bytes 0x4b3240-0x4b3246; the reader check lists any simulation read.
    fn pad_status(&mut self, _mem: &mut Mem) {}
    // render preparation (read game state, write only render-side state; the prepared state goes to the host)
    /// 0x40a1f0(list): part transforms for drawing. Must not write anything the simulation reads.
    fn render_parts(&mut self, _mem: &mut Mem, _list: u32) {}
    /// 0x44b370(x): render preparation. Must not write anything the simulation reads.
    fn render_44b370(&mut self, _mem: &mut Mem, _a: u32) {}
    /// 0x44c4b0(list): render preparation (draw lists). Must not write anything the simulation reads.
    fn render_44c4b0(&mut self, _mem: &mut Mem, _a: u32) {}
    /// 0x40cc10(a, b, c): the overlay's draw call (-> 0x40d910, renderer), called by the generated overlay loop
    /// 0x44bb50 (simulation since 2026-11-18). Must not write anything the simulation reads (liveness rule).
    fn render_40cc10(&mut self, _mem: &mut Mem, _a: u32, _b: u32, _c: u32) {}
    /// 0x44cfa0(glyph buffer): text drawing. Must not write anything the simulation reads.
    fn render_text(&mut self, _mem: &mut Mem, _a: u32) {}
    /// (*0x4b1a90)(): present the frame (0x40d440 / 0x40d4c0). Reads render state only; writes nothing.
    fn present(&mut self, _mem: &mut Mem) {}
    /// (*0x4b1a80)(): renderer reset on a level change (0x413f00 / 0x416ff0). Writes nothing the simulation reads.
    fn render_reset(&mut self, _mem: &mut Mem) {}
    /// `(*ptr)(args)`: a call through a renderer back-end function pointer (the table 0x4b1a74..0x4b1aa4: draw
    /// primitives, present); args as 32-bit words. Must not write anything the simulation reads; returns the pointer's
    /// return value (e.g. the number of draw-list words written; 0 = nothing drawn).
    fn indirect(&mut self, _mem: &mut Mem, _ptr: u32, _args: &[u32]) -> u32 { 0 }
    /// InvalidateRect + UpdateWindow of the game window. Writes nothing.
    fn redraw(&mut self, _mem: &mut Mem) {}
    // sound (the audio side owns its state; must not write anything the simulation reads)
    /// 0x41edb0(x): effect sound update (voice table 0x4b3260 is audio-owned; excluded in detcheck).
    fn sound_update(&mut self, _mem: &mut Mem, _a: u32) {}
    /// 0x41f450: stream / speech update.
    fn stream_update(&mut self, _mem: &mut Mem) {}
    /// 0x41d5e0: music restart.
    fn music_restart(&mut self, _mem: &mut Mem) {}
    /// 0x41f510: stream pause.
    fn stream_pause(&mut self, _mem: &mut Mem) {}
    /// 0x41d900: music selection by the player's area.
    fn music_select(&mut self, _mem: &mut Mem) {}
    // file (C library of the exe: fopen / fread / fwrite / fclose / rewind)
    /// 0x405760(path, mode) / 0x450740(path, mode): open; returns a handle (0 = failure).
    fn file_open(&mut self, _mem: &mut Mem, _path: u32, _mode: u32) -> u32 { 0 }
    /// 0x4508f0(buf, size, n, f): read into game memory at buf; returns the number of items read.
    fn file_read(&mut self, _mem: &mut Mem, _buf: u32, _size: u32, _n: u32, _f: u32) -> u32 { 0 }
    /// 0x4505c0(buf, size, n, f): write from game memory; returns the number of items written.
    fn file_write(&mut self, _mem: &mut Mem, _buf: u32, _size: u32, _n: u32, _f: u32) -> u32 { 0 }
    /// 0x450500(f): close; returns 0.
    fn file_close(&mut self, _mem: &mut Mem, _f: u32) -> u32 { 0 }
    // ---- the level loader's C runtime (module 4 step 2, generated 0x42e7a0; hand-written 2026-11-24): defaults are
    // inert, the render host implements them over the user's game folder ----
    /// `_open(path, oflag, pmode)` (0x458480): a descriptor, or -1.
    fn fd_open(&mut self, _mem: &mut Mem, _path: u32, _oflag: u32, _pmode: u32) -> u32 { u32::MAX }
    /// `_read(fd, buf, n)` (0x44fe80): bytes read into `buf`.
    fn fd_read(&mut self, _mem: &mut Mem, _fd: u32, _buf: u32, _n: u32) -> u32 { 0 }
    /// `_lseek(fd, off, origin)` (0x44fdc0): the new position, or -1.
    fn fd_seek(&mut self, _mem: &mut Mem, _fd: u32, _off: u32, _origin: u32) -> u32 { u32::MAX }
    /// `_close(fd)` (0x451230).
    fn fd_close(&mut self, _mem: &mut Mem, _fd: u32) -> u32 { 0 }
    /// `malloc(n)` (0x44fc30) / `free(p)` (0x44fd70).
    fn heap_alloc(&mut self, _mem: &mut Mem, _n: u32) -> u32 { 0 }
    fn heap_free(&mut self, _mem: &mut Mem, _p: u32) {}
    /// `sprintf(buf, fmt, ...)` (0x450490) with the vararg stack words; returns the length.
    fn fmt_sprintf(&mut self, _mem: &mut Mem, _buf: u32, _fmt: u32, _va: &[u32]) -> u32 { 0 }
    /// `fprintf(stream, fmt, ...)` (0x450580) and the putc slow path `_flsbuf(c, stream)` (0x451600): log output.
    fn fmt_fprintf(&mut self, _mem: &mut Mem, _stream: u32, _fmt: u32, _va: &[u32]) -> u32 { 0 }
    fn put_slow(&mut self, _mem: &mut Mem, c: u32, _stream: u32) -> u32 { c & 0xff }
    /// `rewind(stream)` (0x450ac0).
    fn stream_rewind(&mut self, _mem: &mut Mem, _stream: u32) {}
    /// `qsort(base, n, width, cmp)` (0x451810): the comparator is a generated function, called by address.
    fn qsort(&mut self, _mem: &mut Mem, _base: u32, _n: u32, _width: u32, _cmp: u32) {}
    /// `strtod(s, end)` (0x450f40).
    fn strtod(&mut self, _mem: &mut Mem, _s: u32, _end: u32) -> f64 { 0.0 }
    /// `_itoa(value, buf, radix)` (0x451e00): writes the digits, returns buf.
    fn itoa(&mut self, _mem: &mut Mem, _v: u32, buf: u32, _radix: u32) -> u32 { buf }
    /// The DirectSound sound system (0x41d000..0x41f600) as the level loader calls it: `f` = the original's entry
    /// (0x41da00 init, 0x41dd90 reset, 0x41e0e0 bank load (ptr, size), 0x41d890 / 0x41d8b0 / 0x41de40 / 0x41e030 /
    /// 0x41e070 settings); module 5 implements it. Default: inert, 0.
    fn sound_call(&mut self, _mem: &mut Mem, _f: u32, _args: &[u32]) -> u32 { 0 }
    /// 0x405640: the "insert the CD" message box (printf-style); returns the button (2 = cancel). 0x405850: the CD
    /// search by volume label (GetDriveTypeA / GetVolumeInformationA); the host serves files, so: none found.
    fn ui_message(&mut self, _mem: &mut Mem, _fmt: u32, _va: &[u32]) -> u32 { 2 }
    fn cd_find(&mut self, _mem: &mut Mem) -> u32 { 0 }
    /// `_getch()` (0x45b010): a console key (debug pause in the loader's table builders); default: none (-1).
    fn getch(&mut self, _mem: &mut Mem) -> u32 { u32::MAX }
    /// the game's debug log (0x4055d0: printf-style text to the console, WriteConsoleA): inert by default.
    fn fmt_log(&mut self, _mem: &mut Mem, _fmt: u32, _va: &[u32]) {}
    /// `LoadStringA(hinst, id, buf, n)`: a string resource of the exe (level titles); default: none (empty, 0).
    fn load_string(&mut self, mem: &mut Mem, _hinst: u32, _id: u32, buf: u32, n: u32) -> u32 { if n > 0 { mem.set_u8(buf, 0); } 0 }
    /// `strstr(s, sub)` (0x450cd0), `strrchr(s, c)` (0x451dd0), `_strcmpi(a, b)` (0x45af80): pure memory operations.
    fn str_str(&mut self, mem: &mut Mem, s: u32, sub: u32) -> u32 {
        let z = |m: &Mem, p: u32| { let mut v = Vec::new(); let mut i = 0; loop { let b = m.u8(p.wrapping_add(i)); if b == 0 { break v; } v.push(b); i += 1; } };
        let (hs, nd) = (z(mem, s), z(mem, sub));
        if nd.is_empty() { return s; }
        hs.windows(nd.len()).position(|w| w == nd.as_slice()).map(|i| s + i as u32).unwrap_or(0)
    }
    fn str_rchr(&mut self, mem: &mut Mem, s: u32, c: u32) -> u32 {
        let (c, mut i, mut last) = (c as u8, 0u32, 0u32);
        loop { let b = mem.u8(s.wrapping_add(i)); if b == c { last = s.wrapping_add(i); } if b == 0 { return last; } i += 1; }
    }
    fn str_cmpi(&mut self, mem: &mut Mem, a: u32, b: u32) -> u32 {
        let mut i = 0u32;
        loop { let (x, y) = (mem.u8(a.wrapping_add(i)).to_ascii_lowercase(), mem.u8(b.wrapping_add(i)).to_ascii_lowercase());
               if x != y { return (x as i32 - y as i32) as u32; } if x == 0 { return 0; } i += 1; }
    }
    /// strcmp(a, b) as MSVC's inlined loop leaves it: -1 / 0 / 1 (pure).
    fn str_cmp(&mut self, mem: &mut Mem, a: u32, b: u32) -> i32 {
        let mut i = 0u32;
        loop { let (x, y) = (mem.u8(a.wrapping_add(i)), mem.u8(b.wrapping_add(i)));
               if x != y { return if x < y { -1 } else { 1 }; } if x == 0 { return 0; } i += 1; }
    }
    /// `memmove(dst, src, n)` / `memcpy` (0x451a90): a plain copy in Mem (overlap-safe); returns dst.
    fn mem_move(&mut self, mem: &mut Mem, dst: u32, src: u32, n: u32) -> u32 {
        mem.move_bytes(dst, src, n);   // byte by byte (the taint copy rule sees each byte's copy)
        dst
    }
    // native boot (2026-11-24, step4/BOOT_GEN.md): the C runtime and Win32 init the boot calls. Defaults: inert.
    /// `fseek(f, off, origin)` (0x4501d0), `ftell(f)` (0x450270), `fgets(buf, n, f)` (0x450da0).
    fn file_seek(&mut self, _mem: &mut Mem, _f: u32, _off: u32, _origin: u32) -> u32 { u32::MAX }
    fn file_tell(&mut self, _mem: &mut Mem, _f: u32) -> u32 { u32::MAX }
    fn file_gets(&mut self, _mem: &mut Mem, _buf: u32, _n: u32, _f: u32) -> u32 { 0 }
    /// `sscanf(buf, fmt, ...)` (0x450d50): returns the number of conversions (u32::MAX = EOF).
    fn str_scanf(&mut self, _mem: &mut Mem, _buf: u32, _fmt: u32, _va: &[u32]) -> u32 { u32::MAX }
    /// `atoi(s)` (0x4508e0): pure.
    fn str_atoi(&mut self, mem: &mut Mem, s: u32) -> u32 {
        let mut i = 0u32;
        while matches!(mem.u8(s.wrapping_add(i)), b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c) { i += 1; }
        let neg = mem.u8(s.wrapping_add(i)) == b'-';
        if matches!(mem.u8(s.wrapping_add(i)), b'-' | b'+') { i += 1; }
        let mut v: i32 = 0;
        while mem.u8(s.wrapping_add(i)).is_ascii_digit() { v = v.wrapping_mul(10).wrapping_add((mem.u8(s.wrapping_add(i)) - b'0') as i32); i += 1; }
        (if neg { v.wrapping_neg() } else { v }) as u32
    }
    /// `strncpy(dst, src, n)`: pure (pads with zeros after the end of src, as C does); returns dst.
    fn str_ncpy(&mut self, mem: &mut Mem, dst: u32, src: u32, n: u32) -> u32 {
        let mut end = false;
        for i in 0..n { let b = if end { 0 } else { mem.u8(src.wrapping_add(i)) }; if b == 0 { end = true; } mem.set_u8(dst.wrapping_add(i), b); }
        dst
    }
    /// `_chdir(path)` (0x450760): the host serves files from the game folder; 0 = ok.
    fn chdir(&mut self, _mem: &mut Mem, _path: u32) -> u32 { 0 }
    /// `GetCommandLineA()`: a pointer to the command line in game memory (0 = none).
    fn command_line(&mut self, _mem: &mut Mem) -> u32 { 0 }
    /// `QueryPerformanceFrequency(addr)`: the host writes the 8-byte frequency.
    fn qpf_at(&mut self, _mem: &mut Mem, _addr: u32) {}
    /// `GetSystemDefaultLangID()`.
    fn lang_id(&mut self, _mem: &mut Mem) -> u32 { 0x409 }
    /// `OemKeyScan(ch)` (Europe v1.0 0x409a90, its AZERTY test): scan code (set 1) | shift state << 16 of the key typing
    /// `ch` in the user's keyboard layout, 0xffff_ffff if none. Default: a US QWERTY layout (headless hosts, gates).
    fn oem_key_scan(&mut self, _mem: &mut Mem, ch: u32) -> u32 { crate::edition::qwerty_scan(ch) }
    /// 0x402610: DirectInput set-up (COM); writes the device-found flag 0x4b18c8.
    fn input_init(&mut self, _mem: &mut Mem) {}
    /// 0x40e050: the OpenGL driver probe (LoadLibrary opengl32, entry points, pixel format); nonzero = usable.
    fn gl_probe(&mut self, _mem: &mut Mem) -> u32 { 0 }
    /// 0x42a620: the machine probe (CPU, memory, OS version; log lines); writes its globals.
    fn machine_probe(&mut self, _mem: &mut Mem) {}
    /// 0x409860: DirectDraw display-mode enumeration; writes the mode tables.
    fn video_modes(&mut self, _mem: &mut Mem) {}
    /// GetKeyboardState(buf): the host writes the 256-byte virtual-key state (bit 7 = down); nonzero = ok.
    fn key_state(&mut self, mem: &mut Mem, buf: u32) -> u32 { for i in 0..256 { mem.set_u8(buf + i, 0); } 1 }
    /// 0x402180(&x, &y, &buttons): the DirectInput joystick read (COM); nonzero = a device was read. Default: none.
    fn joy_read(&mut self, mem: &mut Mem, x: u32, y: u32, b: u32) -> u32 { mem.set_u32(x, 0); mem.set_u32(y, 0); mem.set_u32(b, 0); 0 }
    /// DirectSoundCreate(guid, &out, outer) (0x44e910): the host's sound device; 0 = ok. Default: fails (sound off).
    fn ds_create(&mut self, _mem: &mut Mem, _guid: u32, _out: u32, _outer: u32) -> u32 { 0x8000_4005 }
    /// the view word 0x4efb4c as 0x408910 (HUD placement) reads it; a widescreen host answers the 4:3 word.
    fn hud_view(&mut self, mem: &mut Mem) -> u32 { mem.u32(0x4efb4c) }
    /// the view word 0x4efb4c as 0x44c4b0 reads it for the letterbox bars' x and width; a widescreen host answers
    /// the whole picture's width.
    fn bar_width(&mut self, mem: &mut Mem) -> u32 { mem.u32(0x4efb4c) }
    /// 0x4318f0's camera turn per step (actions 0x1 / 0x2): 0x26; the analog right-stick option scales it.
    fn cam_turn(&mut self, _mem: &mut Mem) -> i32 { 0x26 }
    /// BBLIT K2 (audit M10): the analog right stick's yaw step for 0x4318f0's no-target branch this tick; 0 = none,
    /// as the original
    fn cam_step(&mut self, _mem: &mut Mem) -> i32 { 0 }
    /// the same step, consumed (BBLIT zeroes cam_step after the turn)
    fn cam_take(&mut self, _mem: &mut Mem) -> i32 { 0 }
    /// 0x44e310's string for a text id: the level's string table 0x4b3a04 entry (a host may answer its own strings);
    /// obj = the text object being laid out.
    fn text_ptr(&mut self, mem: &mut Mem, id: i32, _obj: i32) -> i32 { let t = mem.u32(0x4b3a04); (mem.u16(t.wrapping_add((id as u32).wrapping_mul(2))) as u32).wrapping_add(t) as i32 }
    /// 0x41edb0's key-off state for a positional loop out of earshot: 2 as the original (frees the voice without a Stop)
    /// (v = the voice 0x4b3260 + 0x14 k, smp = its sample number)
    fn voice_off(&mut self, _mem: &mut Mem, _v: u32, _smp: u32) -> i32 { 2 }
    /// 0x41edb0, a voice in use that is neither starting, stopping nor playing (asm 0x41f2e1): nothing, as the original
    fn voice_idle(&mut self, _mem: &mut Mem, _v: u32) {}
    /// entry of 0x41da00 (DirectSound init): nothing, as the original
    fn sfx_init(&mut self, _mem: &mut Mem) {}
    /// 0x4470e0's re-layout string address (read from the table again): default the address itself; obj = the text object
    fn text_fix(&mut self, _mem: &mut Mem, p: i32, _obj: i32) -> i32 { p }
    /// HOST_KEYNAME (0x44d100, before a key name in its 20-byte buffer `buf` is laid out; `p` = the text pointer there,
    /// site 0 = >J, 1 / 2 = >D): the playable build may put a controller glyph there. Default: nothing, as the original
    fn key_name(&mut self, _mem: &mut Mem, _site: i32, _buf: u32, _p: u32, _x: i32) {}
    /// HOST_GLYPH (0x44cfa0, a glyph record `rec` about to draw as sprite `prim`): non-zero = the host drew it, skip the
    /// game's draw. Default 0, as the original
    fn glyph(&mut self, _mem: &mut Mem, _rec: u32, _prim: u32) -> i32 { 0 }
    /// the TMD walkers' per-texture per-mode variant lookup (make_ps1blend.py): default the lookup itself
    fn prim_variant(&mut self, _mem: &mut Mem, variant: i32, _tex: i32, _node: i32, _node2: i32, _mode: i32) -> i32 { variant }
    /// the flush about to draw a draw-list node (make_ps1blend.py): default nothing
    fn node_blend(&mut self, _mem: &mut Mem, _node: i32) {}
    /// a script action about to run (the port settings menu takes some over): true = handled, skip it. Default: none.
    fn menu_act(&mut self, _mem: &mut Mem, _id: u8, _rec: u32) -> bool { false }
    /// a script condition about to run: Some(value) = handled. Default: none.
    fn menu_cond(&mut self, _mem: &mut Mem, _id: u8) -> Option<u32> { None }
    /// 0x40cc80's zone draw distance on entry (make_0040cc80.py): unchanged = the original
    fn draw_dist(&mut self, _mem: &mut Mem, d: i32) -> i32 { d }
    /// HOST_SCREEN_X (make_00447d40.py): the actor on-screen test's x half-width; 0x100 = the original (4:3)
    fn screen_x(&mut self, _mem: &mut Mem) -> i32 { 0x100 }
    /// HOST_ARENA_RESET (make_004065e0.py / make_00405950.py): right after the draw-list arena is reset (0x4efb8c =
    /// 0x4e5e44); nothing = the original
    fn arena_reset(&mut self, _mem: &mut Mem) {}
    /// HOST_PC_GRADE (make_00420d10.py, c2rs_in/00421770): the OpenGL path's colour grading of texture uploads (0x420960)
    /// runs when the game enables it; 1 = the original
    fn pc_grade(&mut self, _mem: &mut Mem) -> i32 { 1 }
    /// HOST_QUADCULL (make_0040fdc0.py): non-zero = a quad face is culled only when both halves face away; 0 = original
    fn quad_cull(&mut self, _mem: &mut Mem) -> i32 { 0 }
    /// after 0x40cc80's stores: the host may switch the engine's vertex fog off (BBLIT fog_post); nothing = the original
    fn fog_post(&mut self, _mem: &mut Mem) {}
    /// after main_loop's 0x4491c0 (the pad parse, call site 0x40660b): the host may add buttons to the parsed pad
    /// words (BBLIT N1 jump buffer); nothing = the original
    fn pad_post(&mut self, _mem: &mut Mem) {}
    /// 0x414b40's quad split test mask over the four vertex flags (asm 0x414c0a): 2 as the original
    fn quad_split(&mut self, _mem: &mut Mem) -> u32 { 2 }
    /// 0x42e7a0, right before the part pool [0x4b2240] (capacity [0x4b2244]) is cleared: nothing, as the original
    fn part_pool(&mut self, _mem: &mut Mem) {}
    /// 0x42e7a0's entry (BBLIT on_levelload, its pre-detour): nothing, as the original
    fn level_entry(&mut self, _mem: &mut Mem) {}
    /// around each of the five frame builds 0x40ceb0(&0x4b38c0) of the main loop and the logic tick (BBLIT
    /// BEGINBUILD on_begin_build / _post; make_004065e0.py, make_00405950.py); default nothing
    fn begin_build(&mut self, _mem: &mut Mem) {}
    fn end_build(&mut self, _mem: &mut Mem) {}
    /// the part writer slot [0x7c9618] (0x411350) called by the engine's passes: Some = the host ran it (as a slot call,
    /// marking the vertices it writes); None = the simulation runs it
    fn part_slot(&mut self, _mem: &mut Mem, _ptr: u32, _args: &[u32]) -> Option<u32> { None }
    /// 0x447d40's activation limit of a distance-activated actor (asm 0x447f3a): word[+0x3e] as the original
    fn act_limit(&mut self, mem: &mut Mem, _dist: i32, actor: i32) -> i32 { mem.u16(actor as u32 + 0x3e) as i32 }
    /// the limit the sleep timer +0x24 subtracts (the engine's edx after the compare): word[+0x3e] as the original
    fn act_last(&mut self, mem: &mut Mem, actor: i32) -> i32 { mem.u16(actor as u32 + 0x3e) as i32 }
    /// a script condition's value after its evaluation (sim::script::cond): unchanged, as the original
    fn cond_gate(&mut self, _mem: &mut Mem, _id: u8, _obj: u32, v: u32) -> u32 { v }
    /// portal room depth beyond the zone's limit (BBLIT P-FT2); 0 = the original
    fn room_depth(&mut self, _mem: &mut Mem) -> i32 { 0 }
    /// the room-flag bits that put a room-bound actor to sleep (0x447d40); 1 = the original
    fn room_mask(&mut self, _mem: &mut Mem) -> i32 { 1 }
    /// HOST_CULL_GUARD (make_0040fe90.py / make_00411b10.py): kind 0 portal half-width, 1 portal half-height, 2 part
    /// half-height; default = v (the original)
    fn cull_guard(&mut self, _mem: &mut Mem, _kind: i32, v: u32) -> u32 { v }
    /// A COM method call (module 5, DirectSound): object pointer, vtable offset, the pushed words (`this` first). Default: 0 (S_OK).
    fn com_call(&mut self, _mem: &mut Mem, _obj: u32, _off: u32, _args: &[u32]) -> u32 { 0 }
    /// GetSystemMetrics(SM_CXSCREEN = 0 / SM_CYSCREEN = 1).
    fn screen_size(&mut self, _mem: &mut Mem, which: u32) -> u32 { if which == 0 { 640 } else { 480 } }
    /// WinMain's install path + _chdir + CD search: the host writes the CD path (0x4b1928..).
    fn cd_path(&mut self, _mem: &mut Mem) {}
    /// 0x40e790(hinst, show): the window and the renderer set-up; returns the window handle (nonzero).
    fn window_init(&mut self, _mem: &mut Mem) -> u32 { 1 }
    /// 0x450a30(f): rewind.
    fn file_rewind(&mut self, _mem: &mut Mem, _f: u32) {}
    // level load (WRITES GAME STATE: the level's objects and data; moves into the simulation with the loader module)
    /// 0x430e60(level): level set-up before the load.
    fn level_prepare(&mut self, _mem: &mut Mem, _level: u32) {}
    /// 0x430f80(level): load the level into the game block.
    fn level_load(&mut self, _mem: &mut Mem, _level: u32) {}
    // pump / pacer (no game state)
    /// The message loop: drain the host's events; returns nonzero exactly when the game must quit (WM_QUIT).
    /// Called from inside nested frame loops (pause / wait): the host's event handling must work from here.
    fn pump(&mut self, _mem: &mut Mem) -> u32 { 0 }
    /// GetForegroundWindow() == the game window: nonzero when the game has the focus (the frame runs only then,
    /// or while the speech state 0x4b2277 is active).
    fn foreground(&mut self, _mem: &mut Mem) -> u32 { 1 }
    /// GetTickCount: milliseconds.
    fn ticks(&mut self, _mem: &mut Mem) -> u32 { 0 }
    /// Sleep(ms).
    fn sleep(&mut self, _mem: &mut Mem, _ms: u32) {}
    /// QueryPerformanceCounter(&0x7c9600): the host writes the 8-byte counter there (pacer state, excluded in detcheck).
    fn qpc(&mut self, _mem: &mut Mem) {}
    /// QueryPerformanceCounter(addr): the host writes the 8-byte counter at addr (the pacer's clock reads).
    fn qpc_at(&mut self, _mem: &mut Mem, _addr: u32) {}
    /// "PS1 speech" (2026-11-30): the speech stream calls of 0x41e2b0 (struct 0x5532a0): a host that plays the clip itself
    /// returns Some / true; the defaults leave every call to the original stream functions (0x401490 stop, 0x4013c0 open,
    /// 0x4018d0 play, 0x4014f0 refill, 0x401930 done)
    fn speech_stop(&mut self, _mem: &mut Mem, _s: u32) -> bool { false }
    fn speech_open(&mut self, _mem: &mut Mem, _s: u32, _bytes: i32, _fd: u32) -> Option<u32> { None }
    fn speech_play(&mut self, _mem: &mut Mem, _s: u32) -> bool { false }
    fn speech_fill(&mut self, _mem: &mut Mem, _s: u32) -> Option<u32> { None }
    fn speech_done(&mut self, _mem: &mut Mem, _s: u32) -> Option<u32> { None }
    /// the fallback timer's clip size (bytes of the PC clip, timed at 0x45c968 bytes/s); None = the PC table
    fn speech_len(&mut self, _mem: &mut Mem, _lang: u32, _id: u32) -> Option<u32> { None }
    /// 0x406ee0: the frame pacer (waits for the next step; reads/writes only the pacer words 0x7c95ec..0x7c9608).
    fn pacer(&mut self, _mem: &mut Mem) {}
    /// The corners from `first` up to `end` in the picture's store were just made; `maker`: 1 a room, 3 a thing, 4 a shadow, 5 a counter,
    /// 6 a flat picture, of `thing` (0 = none), from the part or the run of corners `source`. The renderer's marks (game::picture::owner).
    fn corners_made(&mut self, _mem: &mut Mem, _first: u32, _end: u32, _maker: u32, _thing: u32, _source: u32) {}
}

pub type Handler = fn(&mut Mem, &mut dyn OutsideB, &mut Sim, u32);
pub struct Kinds { pub table: [Option<Handler>; 0x25] }
