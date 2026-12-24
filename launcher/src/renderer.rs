//! the graphics API for the game under Wine (0.4.0, 2026-12-22): Wine's own DX12 opens, but its shader compiler cannot build
//! the game's shaders ("Shader model 5.1+ resource array"), so the window stays black and the game's fallback never runs.
//! Under Wine the launcher therefore names Vulkan when a usable device exists, else OpenGL. Real Windows keeps the game's order.

/// the names the game understands (retro-wgpu Backend::parse); it ignores any other, as if RENDERER were unset
fn known(name: &str) -> bool {
    matches!(name.to_ascii_lowercase().as_str(), "vulkan" | "vk" | "dx12" | "d3d12" | "gl" | "opengl" | "gles")
}

/// RENDERER for the game and the log line; None: leave it alone. `vulkan` is asked only when the answer matters
pub fn choice(wine: bool, player: Option<&str>, vulkan: impl FnOnce() -> Result<String, String>) -> Option<(&'static str, String)> {
    if !wine { return None; }
    if let Some(p) = player.filter(|p| known(p)) {
        eprintln!("[launcher] Wine: RENDERER={p} was set by the player and stays");
        return None;
    }
    Some(match vulkan() {
        Ok(device) => ("vulkan", format!("Wine: starting the game with Vulkan ({device}); Wine's DirectX 12 cannot build its shaders")),
        Err(why) => ("gl", format!("Wine: starting the game with OpenGL (no usable Vulkan: {why}); Wine's DirectX 12 cannot build its shaders")),
    })
}

/// sets RENDERER for the game where needed
pub fn apply(command: &mut std::process::Command) {
    let player = std::env::var("RENDERER").ok();
    if let Some((name, line)) = choice(is_wine(), player.as_deref(), vulkan_device) {
        eprintln!("[launcher] {line}");
        command.env("RENDERER", name);
    }
}

#[cfg(not(windows))]
pub fn is_wine() -> bool { false }
#[cfg(not(windows))]
fn vulkan_device() -> Result<String, String> { Err("not asked on this system".into()) }

#[cfg(windows)]
mod sys {
    use std::ffi::{c_char, c_void};
    #[link(name = "kernel32")]
    extern "system" {
        pub fn GetModuleHandleA(name: *const c_char) -> *mut c_void;
        pub fn LoadLibraryA(name: *const c_char) -> *mut c_void;
        pub fn GetProcAddress(module: *mut c_void, name: *const c_char) -> *mut c_void;
    }
}

/// Wine's ntdll exports wine_get_version; Windows' does not
#[cfg(windows)]
pub fn is_wine() -> bool {
    unsafe {
        let ntdll = sys::GetModuleHandleA(c"ntdll.dll".as_ptr());
        !ntdll.is_null() && !sys::GetProcAddress(ntdll, c"wine_get_version".as_ptr()).is_null()
    }
}

/// the first Vulkan device that can draw into a window: an instance with the Win32 surface extensions, and a device with a
/// graphics queue and VK_KHR_swapchain. The loader stays loaded (the launcher ends with the game)
#[cfg(windows)]
fn vulkan_device() -> Result<String, String> {
    use std::ffi::{c_char, c_void, CStr};
    use std::mem::transmute;
    use std::ptr::{null, null_mut};
    type Handle = *mut c_void;
    #[repr(C)]
    struct AppInfo { s_type: i32, next: *const c_void, app: *const c_char, app_version: u32, engine: *const c_char, engine_version: u32, api: u32 }
    #[repr(C)]
    struct InstanceInfo { s_type: i32, next: *const c_void, flags: u32, app: *const AppInfo, layer_count: u32, layers: *const *const c_char, ext_count: u32, exts: *const *const c_char }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct QueueFamily { flags: u32, count: u32, timestamp_bits: u32, granularity: [u32; 3] }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Extension { name: [c_char; 256], version: u32 }
    type GetProc = unsafe extern "system" fn(Handle, *const c_char) -> *mut c_void;
    type Create = unsafe extern "system" fn(*const InstanceInfo, *const c_void, *mut Handle) -> i32;
    type Destroy = unsafe extern "system" fn(Handle, *const c_void);
    type Devices = unsafe extern "system" fn(Handle, *mut u32, *mut Handle) -> i32;
    type Queues = unsafe extern "system" fn(Handle, *mut u32, *mut QueueFamily);
    type Extensions = unsafe extern "system" fn(Handle, *const c_char, *mut u32, *mut Extension) -> i32;
    type Properties = unsafe extern "system" fn(Handle, *mut c_void);

    unsafe {
        let lib = sys::LoadLibraryA(c"vulkan-1.dll".as_ptr());
        if lib.is_null() { return Err("no vulkan-1.dll".into()); }
        let p = sys::GetProcAddress(lib, c"vkGetInstanceProcAddr".as_ptr());
        if p.is_null() { return Err("vulkan-1.dll has no vkGetInstanceProcAddr".into()); }
        let get: GetProc = transmute(p);
        let create = get(null_mut(), c"vkCreateInstance".as_ptr());
        if create.is_null() { return Err("no vkCreateInstance".into()); }
        let create: Create = transmute(create);
        let app = AppInfo { s_type: 0, next: null(), app: null(), app_version: 0, engine: null(), engine_version: 0, api: 1 << 22 };
        let exts = [c"VK_KHR_surface".as_ptr(), c"VK_KHR_win32_surface".as_ptr()];
        let info = InstanceInfo { s_type: 1, next: null(), flags: 0, app: &app, layer_count: 0, layers: null(), ext_count: 2, exts: exts.as_ptr() };
        let mut instance: Handle = null_mut();
        let r = create(&info, null(), &mut instance);
        if r != 0 || instance.is_null() { return Err(format!("vkCreateInstance: {r}")); }
        let f = |name: &CStr| -> Result<*mut c_void, String> {
            let p = get(instance, name.as_ptr());
            if p.is_null() { Err(format!("no {}", name.to_string_lossy())) } else { Ok(p) }
        };
        let found = (|| {
            let devices: Devices = transmute(f(c"vkEnumeratePhysicalDevices")?);
            let queues: Queues = transmute(f(c"vkGetPhysicalDeviceQueueFamilyProperties")?);
            let extensions: Extensions = transmute(f(c"vkEnumerateDeviceExtensionProperties")?);
            let properties: Properties = transmute(f(c"vkGetPhysicalDeviceProperties")?);
            let mut n = 0u32;
            let r = devices(instance, &mut n, null_mut());
            if r != 0 || n == 0 { return Err(format!("no device (result {r})")); }
            let mut list = vec![null_mut(); n as usize];
            let r = devices(instance, &mut n, list.as_mut_ptr());
            if r < 0 { return Err(format!("vkEnumeratePhysicalDevices: {r}")); }
            for &d in list.iter().take(n as usize) {
                let mut q = 0u32;
                queues(d, &mut q, null_mut());
                let mut qs = vec![QueueFamily { flags: 0, count: 0, timestamp_bits: 0, granularity: [0; 3] }; q as usize];
                queues(d, &mut q, qs.as_mut_ptr());
                let mut e = 0u32;
                if extensions(d, null(), &mut e, null_mut()) < 0 { continue; }
                let mut es = vec![Extension { name: [0; 256], version: 0 }; e as usize];
                if extensions(d, null(), &mut e, es.as_mut_ptr()) < 0 { continue; }
                let swapchain = es.iter().take(e as usize).any(|x| CStr::from_ptr(x.name.as_ptr()) == c"VK_KHR_swapchain");
                if !swapchain || !qs.iter().take(q as usize).any(|x| x.flags & 1 != 0 && x.count > 0) { continue; }
                // VkPhysicalDeviceProperties: five u32, then the name (256 bytes); the whole structure is 824 bytes
                let mut props = [0u64; 256];
                properties(d, props.as_mut_ptr() as *mut c_void);
                return Ok(CStr::from_ptr((props.as_ptr() as *const c_char).add(20)).to_string_lossy().into_owned());
            }
            Err(format!("none of {n} devices can draw into a window"))
        })();
        if let Ok(p) = f(c"vkDestroyInstance") { let destroy: Destroy = transmute(p); destroy(instance, null()); }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn never() -> Result<String, String> { panic!("Vulkan was asked although the answer cannot matter") }

    #[test]
    fn real_windows_is_left_alone() {
        assert!(choice(false, None, never).is_none());
        assert!(choice(false, Some("gl"), never).is_none());
    }
    #[test]
    fn wine_takes_vulkan_then_gl() {
        let (name, line) = choice(true, None, || Ok("Test GPU".into())).unwrap();
        assert_eq!(name, "vulkan"); assert!(line.contains("Test GPU"));
        let (name, line) = choice(true, None, || Err("no device".into())).unwrap();
        assert_eq!(name, "gl"); assert!(line.contains("no device"));
    }
    #[test]
    fn the_players_choice_wins() {
        for p in ["vulkan", "vk", "GL", "opengl", "gles", "dx12", "D3D12"] { assert!(choice(true, Some(p), never).is_none(), "{p}"); }
        // a name the game does not know counts as unset there, so it must here too
        for p in ["", "metal"] { assert_eq!(choice(true, Some(p), || Err("x".into())).unwrap().0, "gl", "{p:?}"); }
    }
    #[cfg(not(windows))]
    #[test]
    fn linux_is_never_wine() { assert!(!is_wine()); }
}
