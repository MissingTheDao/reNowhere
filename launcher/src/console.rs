//! Windows: the release launcher and game are GUI programs (Coordinator 2026-12-19, N150 wintest2: a double-click opened a black
//! console window behind the game; the 0.3.x launcher had the same). Their stderr / stdout go to the parent's console when there
//! is one (started from a terminal: the messages show as before), else to <data folder>/launcher.log (the previous run's kept as
//! launcher.prev.log). The game, started by the launcher with inherited stdio, writes into the same log. Debug builds stay
//! console programs. Hand-written (a few lines; the local model was off).
use std::path::Path;

#[cfg(all(windows, not(debug_assertions)))]
pub fn attach_or_log(dir: &Path) {
    use std::os::windows::io::AsRawHandle;
    #[link(name = "kernel32")]
    extern "system" {
        fn AttachConsole(pid: u32) -> i32;
        fn SetStdHandle(which: u32, h: *mut core::ffi::c_void) -> i32;
    }
    const ATTACH_PARENT_PROCESS: u32 = u32::MAX;
    const STD_OUTPUT_HANDLE: u32 = -11i32 as u32;
    const STD_ERROR_HANDLE: u32 = -12i32 as u32;
    if unsafe { AttachConsole(ATTACH_PARENT_PROCESS) } != 0 { return; }
    let log = dir.join("launcher.log");
    let _ = std::fs::rename(&log, dir.join("launcher.prev.log"));
    let Ok(f) = std::fs::File::create(&log) else { return };
    let h = f.as_raw_handle();
    // the file stays open for the process's life (std's stderr looks the handle up at every write; Command duplicates it for
    // the game as an inheritable handle)
    std::mem::forget(f);
    unsafe { SetStdHandle(STD_ERROR_HANDLE, h); SetStdHandle(STD_OUTPUT_HANDLE, h); }
}

#[cfg(not(all(windows, not(debug_assertions))))]
pub fn attach_or_log(_dir: &Path) {}

/// a console program the launcher starts (Python, texdump, upscale) gets no console window of its own on Windows
pub fn no_window(c: &mut std::process::Command) -> &mut std::process::Command {
    #[cfg(windows)]
    { use std::os::windows::process::CommandExt; c.creation_flags(0x0800_0000); }   // CREATE_NO_WINDOW
    c
}
