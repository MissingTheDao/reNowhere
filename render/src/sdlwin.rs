//! SDL3 window + keyboard for the real-time host (step4/REALTIME_HOST.md). Drafted by
//! the local model from tools/ai_specs/sdlwin_rs.md.
use sdl3_sys::everything::*;
use std::ffi::CStr;
use std::ptr::NonNull;
use retro_wgpu::present::WindowHandles;   // review fix (Claude): the draft declared its own enum

/// the window's fullscreen state as the port set it (the menu's Display row shows this, not the saved setting)
pub static FULLSCREEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn is_fullscreen() -> bool { FULLSCREEN.load(std::sync::atomic::Ordering::Relaxed) }
pub struct SdlWin {
    win: *mut SDL_Window,
    quit: bool,
    focused: bool,
    keys: [u8; 256],
    /// key-down events (virtual-key codes) since the last take, for the game's WM_KEYDOWN handling (Esc pause, F1..F4)
    keydowns: Vec<u8>,
    resized: Option<(u32, u32)>,
}

impl SdlWin {
    /// SDL_Init(SDL_INIT_VIDEO), SDL_CreateWindow(title, w, h, SDL_WINDOW_RESIZABLE); the window handles for the
    /// current video driver ("wayland": SDL_PROP_WINDOW_WAYLAND_DISPLAY_POINTER / _SURFACE_POINTER; "x11":
    /// SDL_PROP_WINDOW_X11_DISPLAY_POINTER, _SCREEN_NUMBER, _WINDOW_NUMBER), as in the reference's `native()`.
    pub unsafe fn open(title: &CStr, w: u32, h: u32) -> Result<(SdlWin, WindowHandles), String> {
        if !SDL_Init(SDL_INIT_VIDEO) { return Err("SDL_Init failed".into()); }   // review fix: SDL3 returns bool
        let window = SDL_CreateWindow(title.as_ptr(), w as i32, h as i32, SDL_WINDOW_RESIZABLE);
        if window.is_null() { return Err("SDL_CreateWindow failed".into()); }
        
        let props = SDL_GetWindowProperties(window);
        let driver = CStr::from_ptr(SDL_GetCurrentVideoDriver()).to_string_lossy().into_owned();
        let handles = match driver.as_str() {
            "wayland" => {
                let display = SDL_GetPointerProperty(props, SDL_PROP_WINDOW_WAYLAND_DISPLAY_POINTER, std::ptr::null_mut());
                let surface = SDL_GetPointerProperty(props, SDL_PROP_WINDOW_WAYLAND_SURFACE_POINTER, std::ptr::null_mut());
                WindowHandles::wayland(NonNull::new(display).ok_or("no wl_display")?, NonNull::new(surface).ok_or("no wl_surface")?)
            }
            "x11" => {
                let display = SDL_GetPointerProperty(props, SDL_PROP_WINDOW_X11_DISPLAY_POINTER, std::ptr::null_mut());
                let screen = SDL_GetNumberProperty(props, SDL_PROP_WINDOW_X11_SCREEN_NUMBER, 0) as i32;
                let window = SDL_GetNumberProperty(props, SDL_PROP_WINDOW_X11_WINDOW_NUMBER, 0) as u64;
                WindowHandles::xlib(NonNull::new(display), screen, window)
            }
            "windows" => {
                let hwnd = SDL_GetPointerProperty(props, SDL_PROP_WINDOW_WIN32_HWND_POINTER, std::ptr::null_mut());
                let hinst = SDL_GetPointerProperty(props, SDL_PROP_WINDOW_WIN32_INSTANCE_POINTER, std::ptr::null_mut());
                WindowHandles::win32(
                    std::num::NonZeroIsize::new(hwnd as isize).ok_or("no HWND")?,
                    std::num::NonZeroIsize::new(hinst as isize),
                )
            }
            other => return Err(format!("video driver {other} not supported")),
        };
        
        Ok((
            SdlWin {
                win: window,
                quit: false,
                focused: true,
                keys: [0; 256],
                keydowns: Vec::new(),
                resized: None,
            },
            handles,
        ))
    }
    
    /// polls all pending events: SDL_EVENT_QUIT and SDL_EVENT_WINDOW_CLOSE_REQUESTED -> quit = true;
    /// SDL_EVENT_WINDOW_FOCUS_GAINED / _LOST -> focused; SDL_EVENT_WINDOW_PIXEL_SIZE_CHANGED -> resized =
    /// Some((data1, data2)); SDL_EVENT_KEY_DOWN / SDL_EVENT_KEY_UP -> set_key(scancode, down) (ignore key repeats).
    /// Returns self.quit.
    pub fn pump(&mut self) -> bool {
        let mut ev = SDL_Event::default();
        // review fix (Claude): FFI calls and event-union reads inside one unsafe block
        while unsafe { SDL_PollEvent(&mut ev) } {
            match SDL_EventType(unsafe { ev.r#type }) {
                SDL_EVENT_QUIT | SDL_EVENT_WINDOW_CLOSE_REQUESTED => {
                    self.quit = true;
                }
                SDL_EVENT_WINDOW_FOCUS_GAINED => {
                    self.focused = true;
                }
                SDL_EVENT_WINDOW_FOCUS_LOST => {
                    self.focused = false;
                }
                SDL_EVENT_WINDOW_PIXEL_SIZE_CHANGED => {
                    self.resized = Some(unsafe { (ev.window.data1 as u32, ev.window.data2 as u32) });
                }
                SDL_EVENT_KEY_DOWN | SDL_EVENT_KEY_UP => {
                    // review fix (Claude): SDL3 key events carry the scancode directly; repeats are ignored
                    let down = SDL_EventType(unsafe { ev.r#type }) == SDL_EVENT_KEY_DOWN;
                    if !unsafe { ev.key.repeat } { let scancode = unsafe { ev.key.scancode }; self.set_key(scancode, down); if down { if let Some(vk) = vk_of(scancode) { self.keydowns.push(vk as u8); } } }
                }
                _ => {}
            }
        }
        self.quit
    }
    
    pub fn quit(&self) -> bool {
        self.quit
    }
    
    pub fn focused(&self) -> bool {
        self.focused
    }
    
    /// the Windows GetKeyboardState array: index = virtual-key code, bit 7 (0x80) = down, else 0
    /// the key-down events since the last call (virtual-key codes)
    /// borderless fullscreen on / off (the game's Video menu Display, applied by run state 0x13)
    /// the window's display size in pixels ((0, 0) if SDL does not know it; GetSystemMetrics SM_CXSCREEN / SM_CYSCREEN)
    pub fn display_size(&self) -> (u32, u32) {
        unsafe {
            let m = SDL_GetCurrentDisplayMode(SDL_GetDisplayForWindow(self.win));
            if m.is_null() { (0, 0) } else { ((*m).w.max(0) as u32, (*m).h.max(0) as u32) }
        }
    }
    /// the window's display refresh rate in whole Hz (0 if SDL does not know it; BBLIT bb_pacer_init's display rate)
    pub fn display_hz(&self) -> i32 {
        unsafe {
            let m = SDL_GetCurrentDisplayMode(SDL_GetDisplayForWindow(self.win));
            if m.is_null() { 0 } else { (*m).refresh_rate as i32 }
        }
    }
    /// the display's fullscreen modes as distinct (w, h), largest first (PLAN 7d resolution switch)
    pub fn display_modes(&self) -> Vec<(u32, u32)> {
        let mut v: Vec<(u32, u32)> = Vec::new();
        unsafe {
            let id = SDL_GetDisplayForWindow(self.win);
            let mut n: core::ffi::c_int = 0;
            let list = SDL_GetFullscreenDisplayModes(id, &mut n);
            if !list.is_null() {
                for i in 0..n.max(0) as usize {
                    let m = *list.add(i);
                    if !m.is_null() { let wh = ((*m).w as u32, (*m).h as u32); if !v.contains(&wh) { v.push(wh); } }
                }
                SDL_free(list as *mut core::ffi::c_void);
            }
        }
        v.sort_by(|a, b| (b.0 * b.1).cmp(&(a.0 * a.1)).then(b.0.cmp(&a.0)));
        v
    }
    /// switches the output to (w, h): the window size, or when fullscreen the display mode of that size (exclusive)
    pub fn set_resolution(&mut self, w: u32, h: u32, fullscreen: bool) {
        unsafe {
            if fullscreen {
                let id = SDL_GetDisplayForWindow(self.win);
                // the highest refresh rate of that size (review fix 2026-11-25, user: "doesn't feel buttery smooth
                // anymore": refresh 0 picked the display's preferred 60 Hz mode on a 320 Hz monitor)
                let mut best = 0.0f32;
                let mut n: core::ffi::c_int = 0;
                let list = SDL_GetFullscreenDisplayModes(id, &mut n);
                if !list.is_null() {
                    for i in 0..n.max(0) as usize { let m = *list.add(i); if !m.is_null() && (*m).w == w as i32 && (*m).h == h as i32 { best = best.max((*m).refresh_rate); } }
                    SDL_free(list as *mut core::ffi::c_void);
                }
                let mut mode: SDL_DisplayMode = core::mem::zeroed();
                if SDL_GetClosestFullscreenDisplayMode(id, w as i32, h as i32, best, true, &mut mode) {
                    SDL_SetWindowFullscreenMode(self.win, &mode);
                    eprintln!("[display] fullscreen {}x{} @ {:.2} Hz", mode.w, mode.h, mode.refresh_rate);
                } else {
                    SDL_SetWindowFullscreenMode(self.win, core::ptr::null());
                }
                SDL_SetWindowFullscreen(self.win, true);
            } else {
                SDL_SetWindowFullscreen(self.win, false);
                SDL_SetWindowSize(self.win, w as i32, h as i32);
                SDL_SetWindowPosition(self.win, SDL_WINDOWPOS_CENTERED, SDL_WINDOWPOS_CENTERED);
            }
        }
        FULLSCREEN.store(fullscreen, std::sync::atomic::Ordering::Relaxed);
    }
    pub fn set_fullscreen(&mut self, on: bool) { unsafe { SDL_SetWindowFullscreen(self.win, on); } FULLSCREEN.store(on, std::sync::atomic::Ordering::Relaxed); }
    pub fn take_keydowns(&mut self) -> Vec<u8> { std::mem::take(&mut self.keydowns) }
    pub fn key_state(&self) -> [u8; 256] {
        self.keys
    }
    
    /// the window's size in pixels (high-resolution rendering, 2026-11-24)
    pub fn size(&self) -> (u32, u32) {
        let (mut w, mut h) = (0i32, 0i32);
        unsafe { SDL_GetWindowSizeInPixels(self.win, &mut w, &mut h); }
        (w.max(1) as u32, h.max(1) as u32)
    }
    pub fn take_resize(&mut self) -> Option<(u32, u32)> {
        self.resized.take()
    }
    
    fn set_key(&mut self, sc: SDL_Scancode, down: bool) {
        if let Some(vk) = vk_of(sc) {
            self.keys[vk as usize] = if down { 0x80 } else { 0 };
        }
        
        // Handle modifier keys
        self.keys[0x10] = if self.keys[0xA0] & 0x80 != 0 || self.keys[0xA1] & 0x80 != 0 {
            0x80
        } else {
            0
        };
        self.keys[0x11] = if self.keys[0xA2] & 0x80 != 0 || self.keys[0xA3] & 0x80 != 0 {
            0x80
        } else {
            0
        };
        self.keys[0x12] = if self.keys[0xA4] & 0x80 != 0 || self.keys[0xA5] & 0x80 != 0 {
            0x80
        } else {
            0
        };
    }
}

impl Drop for SdlWin {
    fn drop(&mut self) {
        unsafe {
            SDL_DestroyWindow(self.win);
            SDL_Quit();
        }
    }
}

fn vk_of(sc: SDL_Scancode) -> Option<u8> {
    match sc {
        SDL_SCANCODE_A => Some(0x41),
        SDL_SCANCODE_B => Some(0x42),
        SDL_SCANCODE_C => Some(0x43),
        SDL_SCANCODE_D => Some(0x44),
        SDL_SCANCODE_E => Some(0x45),
        SDL_SCANCODE_F => Some(0x46),
        SDL_SCANCODE_G => Some(0x47),
        SDL_SCANCODE_H => Some(0x48),
        SDL_SCANCODE_I => Some(0x49),
        SDL_SCANCODE_J => Some(0x4A),
        SDL_SCANCODE_K => Some(0x4B),
        SDL_SCANCODE_L => Some(0x4C),
        SDL_SCANCODE_M => Some(0x4D),
        SDL_SCANCODE_N => Some(0x4E),
        SDL_SCANCODE_O => Some(0x4F),
        SDL_SCANCODE_P => Some(0x50),
        SDL_SCANCODE_Q => Some(0x51),
        SDL_SCANCODE_R => Some(0x52),
        SDL_SCANCODE_S => Some(0x53),
        SDL_SCANCODE_T => Some(0x54),
        SDL_SCANCODE_U => Some(0x55),
        SDL_SCANCODE_V => Some(0x56),
        SDL_SCANCODE_W => Some(0x57),
        SDL_SCANCODE_X => Some(0x58),
        SDL_SCANCODE_Y => Some(0x59),
        SDL_SCANCODE_Z => Some(0x5A),
        SDL_SCANCODE_1 => Some(0x31),
        SDL_SCANCODE_2 => Some(0x32),
        SDL_SCANCODE_3 => Some(0x33),
        SDL_SCANCODE_4 => Some(0x34),
        SDL_SCANCODE_5 => Some(0x35),
        SDL_SCANCODE_6 => Some(0x36),
        SDL_SCANCODE_7 => Some(0x37),
        SDL_SCANCODE_8 => Some(0x38),
        SDL_SCANCODE_9 => Some(0x39),
        SDL_SCANCODE_0 => Some(0x30),
        SDL_SCANCODE_F1 => Some(0x70),
        SDL_SCANCODE_F2 => Some(0x71),
        SDL_SCANCODE_F3 => Some(0x72),
        SDL_SCANCODE_F4 => Some(0x73),
        SDL_SCANCODE_F5 => Some(0x74),
        SDL_SCANCODE_F6 => Some(0x75),
        SDL_SCANCODE_F7 => Some(0x76),
        SDL_SCANCODE_F8 => Some(0x77),
        SDL_SCANCODE_F9 => Some(0x78),
        SDL_SCANCODE_F10 => Some(0x79),
        SDL_SCANCODE_F11 => Some(0x7A),
        SDL_SCANCODE_F12 => Some(0x7B),
        SDL_SCANCODE_LEFT => Some(0x25),
        SDL_SCANCODE_UP => Some(0x26),
        SDL_SCANCODE_RIGHT => Some(0x27),
        SDL_SCANCODE_DOWN => Some(0x28),
        SDL_SCANCODE_RETURN => Some(0x0D),
        SDL_SCANCODE_ESCAPE => Some(0x1B),
        SDL_SCANCODE_SPACE => Some(0x20),
        SDL_SCANCODE_TAB => Some(0x09),
        SDL_SCANCODE_BACKSPACE => Some(0x08),
        SDL_SCANCODE_LSHIFT => Some(0xA0),
        SDL_SCANCODE_RSHIFT => Some(0xA1),
        SDL_SCANCODE_LCTRL => Some(0xA2),
        SDL_SCANCODE_RCTRL => Some(0xA3),
        SDL_SCANCODE_LALT => Some(0xA4),
        SDL_SCANCODE_RALT => Some(0xA5),
        SDL_SCANCODE_INSERT => Some(0x2D),
        SDL_SCANCODE_DELETE => Some(0x2E),
        SDL_SCANCODE_HOME => Some(0x24),
        SDL_SCANCODE_END => Some(0x23),
        SDL_SCANCODE_PAGEUP => Some(0x21),
        SDL_SCANCODE_PAGEDOWN => Some(0x22),
        SDL_SCANCODE_KP_1 => Some(0x61),
        SDL_SCANCODE_KP_2 => Some(0x62),
        SDL_SCANCODE_KP_3 => Some(0x63),
        SDL_SCANCODE_KP_4 => Some(0x64),
        SDL_SCANCODE_KP_5 => Some(0x65),
        SDL_SCANCODE_KP_6 => Some(0x66),
        SDL_SCANCODE_KP_7 => Some(0x67),
        SDL_SCANCODE_KP_8 => Some(0x68),
        SDL_SCANCODE_KP_9 => Some(0x69),
        SDL_SCANCODE_KP_0 => Some(0x60),
        SDL_SCANCODE_KP_ENTER => Some(0x0D),
        SDL_SCANCODE_KP_PLUS => Some(0x6B),
        SDL_SCANCODE_KP_MINUS => Some(0x6D),
        SDL_SCANCODE_KP_MULTIPLY => Some(0x6A),
        SDL_SCANCODE_KP_DIVIDE => Some(0x6F),
        SDL_SCANCODE_KP_PERIOD => Some(0x6E),
        _ => None,
    }
}

// The real-time host's window (hand-written by Claude, 2026-11-24): one per thread; RenderHost's real-time paths are
// active while it is open, and the start instant is the clock's zero (GetTickCount, QueryPerformanceCounter).
thread_local! { static WIN: std::cell::RefCell<Option<(SdlWin, std::time::Instant)>> = const { std::cell::RefCell::new(None) }; }
/// drops the window now (SDL_DestroyWindow + SDL_Quit) instead of at thread-local teardown
pub fn uninstall() { WIN.with(|c| { c.borrow_mut().take(); }); }
pub fn install(w: SdlWin) { WIN.with(|c| *c.borrow_mut() = Some((w, std::time::Instant::now()))); }
pub fn active() -> bool { WIN.with(|c| c.borrow().is_some()) }
pub fn with<R>(f: impl FnOnce(&mut SdlWin) -> R) -> Option<R> { WIN.with(|c| c.borrow_mut().as_mut().map(|(w, _)| f(w))) }
/// main-loop calls so far, set by the real-time player (KEYSTEPS test aid, hand-written 2026-11-24)
pub static STEP: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// time since the window opened (recorded / replayed by the clock log below)
/// the clock read's call site, logged with each read so a replay can name where it first left the recorded path
/// (advisor 2026-11-26, RC1): 1 the pacer's QPC (0x7c95d8), 2 other QPC reads, 3 timeGetTime, 4 the DirectSound cursor,
/// 0 anything else (test aids, logs)
pub const SITE_OTHER: u8 = 0;
pub const SITE_PACER: u8 = 1;
pub const SITE_QPC: u8 = 2;
pub const SITE_TICKS: u8 = 3;
pub const SITE_DS: u8 = 4;
pub fn elapsed() -> std::time::Duration { elapsed_at(SITE_OTHER) }
/// the real clock since the window opened, never logged or replayed (host waits such as the pacer's sleep)
pub fn raw_elapsed() -> std::time::Duration { WIN.with(|c| c.borrow().as_ref().map(|(_, t)| t.elapsed()).unwrap_or_default()).saturating_sub(held()) }
/// the loading-picture holds so far (user 2026-11-27, advisor): taken out of every clock the game reads, so the game, its
/// pacer and recordings never see them
static HOLD_NS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub fn held() -> std::time::Duration { std::time::Duration::from_nanos(HOLD_NS.load(std::sync::atomic::Ordering::Relaxed)) }
pub fn hold_add(d: std::time::Duration) { HOLD_NS.fetch_add(d.as_nanos() as u64, std::sync::atomic::Ordering::Relaxed); }
/// any key or pad button down now (the hold's skip, as the logo waits' key flag)
pub fn any_pressed() -> bool {
    let keys = with(|w| !w.keydowns.is_empty()).unwrap_or(false);
    keys || PADS.with(|c| c.borrow_mut().as_mut().and_then(|p| p.poll()).is_some_and(|s| s.buttons.iter().any(|&b| b)))
}
/// a clock log is being replayed
pub fn replaying() -> bool { CLK.with(|c| matches!(&*c.borrow(), ClockLog::Play(..))) }
pub fn elapsed_at(site: u8) -> std::time::Duration {
    let r = elapsed_at_inner(site);
    // CLKTRACE=<from ms>-<to ms> (diagnostics): site changes of the clock reads in that window of the returned time, with
    // the innermost running generated function (record vs replay comparison)
    if let Ok(w) = sim::env_var!("CLKTRACE") { if let Some((a, b)) = w.split_once('-') { let (a, b): (u128, u128) = (a.parse().unwrap_or(0), b.parse().unwrap_or(0));
        let ms = r.as_millis(); thread_local! { static LS: std::cell::Cell<u8> = const { std::cell::Cell::new(255) }; }
        if ms >= a && ms <= b && LS.with(|l| l.replace(site)) != site { eprintln!("[clktrace] {ms} site {site} fn {:#x}", sim::gen::where_now().0); } } }
    r
}
fn elapsed_at_inner(site: u8) -> std::time::Duration {
    let real = WIN.with(|c| c.borrow().as_ref().map(|(_, t)| t.elapsed()).unwrap_or_default()).saturating_sub(held());
    CLK.with(|c| match &mut *c.borrow_mut() {
        ClockLog::Off => real,
        ClockLog::Rec(v) => {
            // 1 ms resolution; a run of equal reads at one site is one entry (tag 2, u8 site, u64 ns, u32 count): the
            // pacer spins on the clock
            let ms = std::time::Duration::from_millis(real.as_millis() as u64);
            let ns = ms.as_nanos() as u64;
            let n = v.len();
            if n >= 14 && REC_LAST0.with(|l| l.get()) == Some(n - 14) && v[n - 13] == site && u64::from_le_bytes(v[n - 12..n - 4].try_into().unwrap()) == ns {
                let c = u32::from_le_bytes(v[n - 4..].try_into().unwrap()); v[n - 4..].copy_from_slice(&(c + 1).to_le_bytes());
            } else { REC_LAST0.with(|l| l.set(Some(n))); v.push(2); v.push(site); v.extend_from_slice(&ns.to_le_bytes()); v.extend_from_slice(&1u32.to_le_bytes()); }
            ms
        }
        ClockLog::Play(d, k) => {
            // tag 0 (older logs, no site) or tag 2 (with the site)
            let (len, at) = match d.get(*k) { Some(0) => (13, 1), Some(2) => (14, 2), _ => (0, 0) };
            if len > 0 && *k + len <= d.len() {
                if len == 14 && d[*k + 1] != site { site_note(*k, d[*k + 1], site, real); }
                let n = u64::from_le_bytes(d[*k + at..*k + at + 8].try_into().unwrap());
                let left = u32::from_le_bytes(d[*k + at + 8..*k + len].try_into().unwrap());
                if left <= 1 { *k += len } else { d[*k + at + 8..*k + len].copy_from_slice(&(left - 1).to_le_bytes()); }
                let t = std::time::Duration::from_nanos(n);
                // real-time replay (advisor 2026-11-26, RC1): the recorded clock never runs ahead of the real one; the
                // pacer's waits take as long as they did when recorded, so sound, window and pad keep in step
                if t > real + std::time::Duration::from_millis(1) { std::thread::sleep(t - real); }
                t
            } else { clock_off_note(*k, d.len()); real }
        }
    })
}
fn site_note(k: usize, rec: u8, now: u8, real: std::time::Duration) {
    thread_local! { static SAID: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
    if !SAID.with(|s| s.replace(true)) { eprintln!("[clock] replay diverged at byte {k} ({:.2} s): recorded a read at site {rec}, this run reads at site {now} (1 pacer, 2 QPC, 3 ticks, 4 DS cursor, 0 other)", real.as_secs_f32()); }
}

// Clock log (module 7 harness, hand-written 2026-11-24): the game reads the real clock (pacer, speech timing), so an
// input replay alone drifts when the machine runs at another speed. Recording logs every clock read
// (1 ms steps, runs of equal reads as tag 0, u64 ns, u32 count) and every batch of window key-downs (tag 1, u8 count,
// keys) in call order; replay returns them in the same order.
// Past the end, or on a tag mismatch (the replay left the recorded path), the live clock and keys take over.
pub enum ClockLog { Off, Rec(Vec<u8>), Play(Vec<u8>, usize) }
thread_local! { static CLK: std::cell::RefCell<ClockLog> = const { std::cell::RefCell::new(ClockLog::Off) };
    static REC_LAST0: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) }; }
pub fn clock_record() { CLK.with(|c| *c.borrow_mut() = ClockLog::Rec(Vec::new())); }
pub fn clock_play(d: Vec<u8>) { CLK.with(|c| *c.borrow_mut() = ClockLog::Play(d, 0)); }
/// the recording so far (None unless recording)
pub fn clock_bytes() -> Option<Vec<u8>> { CLK.with(|c| if let ClockLog::Rec(v) = &*c.borrow() { Some(v.clone()) } else { None }) }
/// a replay (PADPLAY) has used up its recording: the player quits (user 2026-11-27: "close the replay when it's done")
pub static REPLAY_DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
fn clock_off_note(k: usize, len: usize) {
    if k >= len { REPLAY_DONE.store(true, std::sync::atomic::Ordering::Relaxed); }
    thread_local! { static SAID: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
    if !SAID.with(|s| s.replace(true)) { eprintln!("[clock] replay log {} at byte {k} of {len}: live clock and keys from here", if k >= len { "ended" } else { "left the recorded path" }); }
}
/// the window's key-downs since the last call (recorded / replayed by the clock log)
/// the device used last (PLAN 7b button glyphs): 0 keyboard, 1 PlayStation, 2 Xbox / generic, 3 Nintendo
pub static LAST_DEVICE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
pub fn last_device() -> u8 { LAST_DEVICE.load(std::sync::atomic::Ordering::Relaxed) }
pub fn take_keydowns() -> Vec<u8> {
    let mut real = with(|w| w.take_keydowns()).unwrap_or_default();
    if !real.is_empty() { LAST_DEVICE.store(0, std::sync::atomic::Ordering::Relaxed); }
    if PAD_ESC.with(|e| e.replace(false)) { real.push(0x1b); }
    // KEYDOWNS=<vk hex>@<ms>[,...] (test aid, 2026-11-25): scripted key-down messages on the real clock (Esc etc.)
    if let Ok(v) = sim::env_var!("KEYDOWNS") {
        thread_local! { static DONE: std::cell::RefCell<std::collections::HashSet<usize>> = std::cell::RefCell::new(Default::default()); }
        let t = elapsed().as_millis() as u32;
        for (i, e) in v.split(',').enumerate() {
            let Some((vk, ms)) = e.split_once('@') else { continue };
            let (Ok(vk), Ok(ms)) = (u8::from_str_radix(vk.trim_start_matches("0x"), 16), ms.parse::<u32>()) else { continue };
            if ms <= t && DONE.with(|d| d.borrow_mut().insert(i)) { real.push(vk); }
        }
    }
    CLK.with(|c| match &mut *c.borrow_mut() {
        ClockLog::Off => real,
        ClockLog::Rec(v) => { if !real.is_empty() { v.push(1); v.push(real.len().min(255) as u8); v.extend_from_slice(&real[..real.len().min(255)]); } real }
        ClockLog::Play(d, k) => {
            if *k + 2 <= d.len() && d[*k] == 1 { let n = d[*k + 1] as usize; let keys = d[*k + 2..(*k + 2 + n).min(d.len())].to_vec(); *k += 2 + n; keys }
            else if *k >= d.len() { real } else { Vec::new() }
        }
    })
}

// Gamepads (module 6, hand-written by Claude 2026-11-24, step4/INPUT.md): the first SDL3 gamepad, mapped to the PS1 pad
// packet as the PS1 version's Configuration 1 lays it out (the standard, user 2026-11-17) on SDL's positional layout.
thread_local! { static PADS: std::cell::RefCell<Option<retro_sdl::gamepad::Pads>> = const { std::cell::RefCell::new(None) }; }
thread_local! { static PAD_START: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
thread_local! { static BACK_ESC: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
/// Back sent an Esc this poll (BBLIT n1_post: Back also sets extraInputKeys 0x4b18d0 |= 2, audit M9); read once
pub fn take_back_esc() -> bool { BACK_ESC.with(|e| e.replace(false)) }
thread_local! { static PAD_BACK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; static PAD_ESC: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
thread_local! { static TURN_SCALE: std::cell::Cell<Option<i32>> = const { std::cell::Cell::new(None) }; }
/// RSTICK: 0 off, 1 digital, 2 analog (default: BBLIT cam_stick)
fn rstick() -> u8 {
    static V: std::sync::OnceLock<u8> = std::sync::OnceLock::new();
    *V.get_or_init(|| match sim::env_var!("RSTICK").unwrap_or_default().to_ascii_lowercase().as_str() { "off" | "0" => 0, "digital" | "1" => 1, _ => 2 })
}
/// the analog right-stick turn step of this poll, None = the original step 0x26 (PLAN 7d); replays (PADPLAY) keep 0x26
pub fn turn_scale() -> Option<i32> { if sim::env_var!("PADPLAY").is_ok() { return None; } TURN_SCALE.with(|t| t.get()) }
/// a game controller is connected (open at start or seen by a poll; PADS is the input thread's, this flag is read by the game
/// thread): console wording before the pad's first press
/// the connected pad's glyph family (1 PlayStation, 2 Xbox, 3 Nintendo; 0 none seen): Auto before the first press
pub static PAD_FAMILY: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
static PAD_OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// the pad went away: the next pad's icon set is looked up at its first poll
static PAD_REDETECT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn pad_present() -> bool { PAD_OPEN.load(std::sync::atomic::Ordering::Relaxed) }
pub fn open_pads() { if let Ok(p) = retro_sdl::gamepad::Pads::open(None) { PAD_OPEN.store(p.name().is_some(), std::sync::atomic::Ordering::Relaxed); if p.name().is_some() { PAD_FAMILY.store(match p.family() { retro_sdl::gamepad::Family::PlayStation => 1, retro_sdl::gamepad::Family::Nintendo | retro_sdl::gamepad::Family::GameCube => 3, _ => 2 }, std::sync::atomic::Ordering::Relaxed); } eprintln!("[pad] open: {:?}", p.name()); PADS.with(|c| *c.borrow_mut() = Some(p)); } }
/// the pressed buttons as packet bits (set = pressed; the packet itself is active low): (byte 2, byte 3)
/// byte 2: Select 0, L3 1, R3 2, Start 3, Up 4, Right 5, Down 6, Left 7; byte 3: L2 0, R2 1, L1 2, R1 3, Triangle 4,
/// Circle 5, Cross 6, Square 7. Right stick right / left = L2 / R2 (the camera-turn actions 0x1 / 0x2, 0x4318f0);
/// the left stick adds the D-pad directions (digital via deadzone)
thread_local! {
    static PAD_EAST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static PAD_EAST_EDGE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static LSTICK: std::cell::Cell<(i16, i16)> = const { std::cell::Cell::new((0, 0)) };
    static STICK_DIRS: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
}
/// B (east) went down in the last pad_bits poll
pub fn east_edge() -> bool { PAD_EAST_EDGE.with(|c| c.get()) }
/// the left stick of the last pad_bits poll (SDL axes: y down-positive)
pub fn left_stick() -> (i16, i16) { LSTICK.with(|c| c.get()) }
/// the byte-2 direction bits of the last poll that came from the left stick alone (not also from the D-pad)
pub fn stick_only_dirs() -> u8 { STICK_DIRS.with(|c| c.get()) }
/// BBLIT di_axis (input.c, the original's DInput pad): -127..128 with a 20 % deadzone per axis
pub fn di_axis(v: i16) -> i32 {
    let f = (v as f64 / 32767.0).clamp(-1.0, 1.0);
    let g = (f.abs() - 0.2) / 0.8;
    if g <= 0.0 { 0 } else if f > 0.0 { (g * 128.0).round() as i32 } else { -((g * 127.0).round() as i32) }
}
/// BBLIT n2_map_pad's menu direction bits from the left stick (SDL axes, y down-positive = BBLIT's -LY): at the edges of
/// the emulated DInput axes (< 0x10, > 0xe0)
pub fn di_dirs(lx: i16, ly: i16) -> u8 {
    let bx = (di_axis(lx) + 0x80).min(0xff); let by = (di_axis(ly) + 0x80).min(0xff);
    (if by < 0x10 { 0x10 } else { 0 }) | (if bx > 0xe0 { 0x20 } else { 0 }) | (if by > 0xe0 { 0x40 } else { 0 }) | (if bx < 0x10 { 0x80 } else { 0 })
}
thread_local! { static VIRT: std::cell::Cell<[bool; 11]> = const { std::cell::Cell::new([false; 11]) }; static STICK_TURN: std::cell::Cell<u8> = const { std::cell::Cell::new(0) }; }
/// the last poll's virtual buttons (BBLIT vbtn order) and the right stick's L2 / R2 turn bits
thread_local! { static CAM_STEP: std::cell::Cell<i32> = const { std::cell::Cell::new(0) }; }
/// the analog right stick's yaw step of the last poll (BBLIT K2: round(52 t^1.5), at least 1, t past the 12 % deadzone;
/// right = +); 0 = none
pub fn cam_step() -> i32 { CAM_STEP.with(|c| c.get()) }
/// consumed by the turn (BBLIT zeroes cam_step after use)
pub fn cam_take() -> i32 { CAM_STEP.with(|c| c.replace(0)) }
pub fn virt_buttons() -> ([bool; 11], u8) { (VIRT.with(|v| v.get()), STICK_TURN.with(|c| c.get())) }
pub fn pad_bits() -> (u8, u8) {
    use retro_sdl::gamepad::*;
    let Some(s) = PADS.with(|c| c.borrow_mut().as_mut().and_then(|p| p.poll())) else { LSTICK.with(|c| c.set((0, 0))); STICK_DIRS.with(|c| c.set(0)); TURN_SCALE.with(|c| c.set(None)); CAM_STEP.with(|c| c.set(0)); PAD_EAST_EDGE.with(|c| c.set(false)); VIRT.with(|v| v.set([false; 11])); STICK_TURN.with(|c| c.set(0));
        // unplugged (review 2026-11-30 C3): no pad icons for a keyboard player, no press latched across the gap, and the
        // next pad's icon set looked up at its first poll
        PAD_OPEN.store(false, std::sync::atomic::Ordering::Relaxed); PAD_REDETECT.store(true, std::sync::atomic::Ordering::Relaxed);
        PAD_START.with(|p| p.set(false)); PAD_BACK.with(|p| p.set(false)); PAD_EAST.with(|p| p.set(false));
        return (0, 0) };   // no pad: nothing carried over (audit B7)
    PAD_OPEN.store(true, std::sync::atomic::Ordering::Relaxed);   // connected (also after a later hotplug)
    // the pad's glyph set (crate::padglyph), looked up again every 256 polls (hotplug)
    { thread_local! { static N: std::cell::Cell<u32> = const { std::cell::Cell::new(0) }; }
      if N.with(|n| { let v = n.get(); n.set(v.wrapping_add(1)); v % 256 == 0 }) | PAD_REDETECT.swap(false, std::sync::atomic::Ordering::Relaxed) { crate::padglyph::PAD_SET.store(crate::padglyph::detect_set(), std::sync::atomic::Ordering::Relaxed); } }
    { let fam = PADS.with(|c| c.borrow().as_ref().map(|p| p.family())).unwrap_or(retro_sdl::gamepad::Family::Xbox);
      PAD_FAMILY.store(match fam { retro_sdl::gamepad::Family::PlayStation => 1, retro_sdl::gamepad::Family::Nintendo | retro_sdl::gamepad::Family::GameCube => 3, _ => 2 }, std::sync::atomic::Ordering::Relaxed); }
    // the pad's family becomes the glyph style once it is used (any button or a stick past the deadzone)
    if s.buttons.iter().any(|&b| b) || s.axes.iter().take(4).any(|&a| a.unsigned_abs() > 12000) {
        let fam = PADS.with(|c| c.borrow().as_ref().map(|p| p.family())).unwrap_or(retro_sdl::gamepad::Family::Xbox);
        let d = match fam { retro_sdl::gamepad::Family::PlayStation => 1, retro_sdl::gamepad::Family::Nintendo | retro_sdl::gamepad::Family::GameCube => 3, _ => 2 };
        LAST_DEVICE.store(d, std::sync::atomic::Ordering::Relaxed);
    }
    if sim::env_var!("PADLOG").is_ok() && s.buttons[retro_sdl::gamepad::START] { eprintln!("[padlog] pad_bits sees start"); }
    let b = |i: usize| s.buttons[i];
    const DZ: i16 = 12000;
    let (lx, ly, rx) = (s.axes[LEFT_X], s.axes[LEFT_Y], s.axes[RIGHT_X]);
    let mut b2 = 0u8; let mut b3 = 0u8;
    // Back = Esc for backing out of menus (user 2026-11-25); in a level it no longer opens the pause menu, only Start does
    // (user 2026-11-25 controller sweep: "start and select open the start menu" -> Select backs out only). The original
    // gives Select no function of its own (pad word bit 0x0100, read by no game code found). A rising edge sends one Esc
    if PAD_BACK.with(|p| !p.replace(b(BACK))) && b(BACK)
        && (!crate::menuhost::IN_LEVEL.load(std::sync::atomic::Ordering::Relaxed) || crate::menuhost::is_open()) { PAD_ESC.with(|e| e.set(true)); BACK_ESC.with(|e| e.set(true)); }
    // Start opens the pause menu in a level, as on the PS1 (user 2026-11-25: "start opens the pause menu here"); on the
    // title and in menus it stays the confirm button
    if PAD_START.with(|p| !p.replace(b(START))) && b(START) && crate::menuhost::IN_LEVEL.load(std::sync::atomic::Ordering::Relaxed) { PAD_ESC.with(|e| e.set(true)); }
    // B (east) pressed this poll: in the pause menu it backs out (BBLIT input.c: G_EXTRA |= 2, cond 0x60, as Esc)
    PAD_EAST_EDGE.with(|e| e.set(PAD_EAST.with(|p| !p.replace(b(EAST))) && b(EAST)));
    if b(BACK) { b2 |= 1; } if b(LEFT_STICK) { b2 |= 2; } if b(RIGHT_STICK) { b2 |= 4; } if b(START) { b2 |= 8; }
    LSTICK.with(|c| c.set((lx, ly)));
    STICK_DIRS.with(|c| c.set((if !b(DPAD_UP) && ly < -DZ { 0x10 } else { 0 }) | (if !b(DPAD_RIGHT) && lx > DZ { 0x20 } else { 0 })
        | (if !b(DPAD_DOWN) && ly > DZ { 0x40 } else { 0 }) | (if !b(DPAD_LEFT) && lx < -DZ { 0x80 } else { 0 })));
    if b(DPAD_UP) || ly < -DZ { b2 |= 0x10; } if b(DPAD_RIGHT) || lx > DZ { b2 |= 0x20; }
    if b(DPAD_DOWN) || ly > DZ { b2 |= 0x40; } if b(DPAD_LEFT) || lx < -DZ { b2 |= 0x80; }
    // right-stick camera option (PLAN 7d, port.cfg right_stick / RSTICK): off = the stick does not turn; digital = the
    // camera-turn bits via the deadzone; analog = the same bits, and cam_turn() gives BBLIT's step for the deflection
    let rs = rstick();
    // analog (BBLIT input.c K2, cam_stick 1, stick_dz 12, cam_speed 52): deadzone 12 % of full deflection
    let dzr: i16 = if rs == 2 { 3932 } else { DZ };
    let (stick_l, stick_r) = if rs == 0 { (false, false) } else { (rx < -dzr, rx > dzr) };
    // BBLIT vbtn: a trigger is pressed above 30 of 255 (XInput byte; SDL's 0..32767 scale: 30 x 32767 / 255; audit M9)
    let (trig_l, trig_r) = (s.axes[LEFT_TRIGGER] as i32 > 30 * 32767 / 255, s.axes[RIGHT_TRIGGER] as i32 > 30 * 32767 / 255);
    // BBLIT cam_swap 1 (its default): LT / RT turn the camera toward the trigger's side, i.e. LT = R2, RT = L2; CAMSWAP=0
    // keeps the original's L2 / R2 directions
    let swap = sim::env_var!("CAMSWAP").as_deref() != Ok("0");
    let (trig_l, trig_r) = if swap { (trig_r, trig_l) } else { (trig_l, trig_r) };
    // action 0x1 (L2) turns the yaw 0x4b3e1a up, 0x2 (R2) down (0x4318f0); BBLIT K2: stick right = yaw up, so the
    // stick's right goes to L2 (with cam_swap that is also RT's side)
    // analog (BBLIT K2, audit M10): the stick turns by its own yaw step in 0x4318f0's no-target branch
    // (renderhost r_cam_step), not through the L2 / R2 action bits; digital (ours) keeps the bits
    let (stick_l, stick_r, step) = if rs == 2 {
        let a = (rx.unsigned_abs() as f64 / 32767.0).min(1.0);
        let st = if a > 0.12 { let t = (a - 0.12) / (1.0 - 0.12); ((52.0 * t * t.sqrt()).round() as i32).max(1) } else { 0 };
        (false, false, if rx > 0 { st } else { -st })
    } else { (stick_l, stick_r, 0) };
    CAM_STEP.with(|c| c.set(step));
    if trig_l || stick_r { b3 |= 1; } if trig_r || stick_l { b3 |= 2; }
    // BBLIT vbtn's virtual buttons (0 Y, 1 B, 2 A, 3 X, 4 LB, 5 RB, 6 LT, 7 RT, 8 RS, 9 Start, 10 LS; triggers unswapped)
    // for the game's joyMap remap (renderhost r_input_poll, audit M9), and the right stick's own turn bits
    let (tl, tr) = if swap { (trig_r, trig_l) } else { (trig_l, trig_r) };
    VIRT.with(|v| v.set([b(NORTH), b(EAST), b(SOUTH), b(WEST), b(LEFT_SHOULDER), b(RIGHT_SHOULDER), tl, tr, b(RIGHT_STICK), b(START), b(LEFT_STICK)]));
    STICK_TURN.with(|c| c.set((stick_r as u8) | (stick_l as u8) << 1));
    // analog: BBLIT's step per tick round(52 t^1.5), at least 1, t = (|rx| - dz) / (1 - dz), only when the stick alone
    // turns (a trigger or key keeps the original step)
    let a = (rx.unsigned_abs() as f64 / 32767.0).min(1.0);
    let t = (a - 0.12) / (1.0 - 0.12);
    TURN_SCALE.with(|c| c.set(if rs == 2 && (stick_l || stick_r) && !(trig_l || trig_r) { Some(((52.0 * t * t.sqrt()).round() as i32).max(1)) } else { None }));
    if b(LEFT_SHOULDER) { b3 |= 4; } if b(RIGHT_SHOULDER) { b3 |= 8; }
    if b(NORTH) { b3 |= 0x10; } if b(EAST) { b3 |= 0x20; } if b(SOUTH) { b3 |= 0x40; } if b(WEST) { b3 |= 0x80; }
    (b2, b3)
}

#[cfg(test)]
mod di_tests {
    use super::*;
    #[test]
    fn di_axis_is_bblit() {
        assert_eq!(di_axis(32767), 128);
        assert_eq!(di_axis(-32767), -127);
        assert_eq!(di_axis(-32768), -127);
        assert_eq!(di_axis(6553), 0);           // 0.19999: inside the 20 % deadzone
        // 80 % deflection: g = 0.75 -> 96 -> 0xe0, not past the edge; 90 %: 112 -> 0xf0
        assert_eq!(di_dirs((0.8 * 32767.0) as i16, 0), 0);
        assert_eq!(di_dirs((0.9 * 32767.0) as i16, 0), 0x20);
        assert_eq!(di_dirs(-32767, 0), 0x80);
        assert_eq!(di_dirs(0, -32767), 0x10);
        assert_eq!(di_dirs(0, 32767), 0x40);
        assert_eq!(di_dirs(0, 0), 0);
    }
}
