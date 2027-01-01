//! downloads in process (0.4.0 goal "Launcher without System32 tar/curl", Coordinator 2026-12-19): on Windows through
//! WinHTTP (a system DLL, also in Wine; no crate, so no C build in the players' builds); elsewhere through the system's
//! curl. Drafted by the local model; reviewed (handles closed by Handle, reserved pointer, curl's stderr, path args,
//! one Content-Length query).
//!
//! 0.4.3: a download goes on with the part that is already in `dest` (a Range request), and a broken one is tried again
//! from there by itself. The caller checks the finished file's sha256 and removes `dest` when it wants a fresh start.

/// the whole of `url` in `dest`: broken connections are tried again as long as they bring something; it ends with an error
/// after `TRIES` in a row that brought nothing
pub fn download(url: &str, dest: &std::path::Path, progress: &mut dyn FnMut(u64, Option<u64>)) -> Result<(), String> {
    let mut pace = Pace::default();
    let t0 = std::time::Instant::now();
    log(dest, &format!("start {url}, {} bytes there", size_of(dest)));
    let r = again(dest, std::time::Duration::from_secs(3), &mut |empty| {
        let way = pace.way(empty);
        let (had, begun) = (size_of(dest), std::time::Instant::now());
        let mut first: Option<(std::time::Instant, u64)> = None;
        let r = download_once(url, dest, way, &mut |done, total| {
            progress(done, total);
            let f = *first.get_or_insert((std::time::Instant::now(), done));
            pace.go_on(way, f.0.elapsed().as_secs_f64(), done.saturating_sub(f.1))
        });
        let (n, s) = (size_of(dest).saturating_sub(had), begun.elapsed().as_secs_f64());
        log(dest, &format!("{} brought {n} bytes in {s:.1} s = {:.2} MB/s: {}", way_name(way, dest), n as f64 / 1e6 / s.max(0.001), match &r { Ok(()) => "done".into(), Err(e) => format!("{e:?}") }));
        r
    });
    log(dest, &format!("end after {:.1} s: {r:?}", t0.elapsed().as_secs_f64()));
    r
}

fn size_of(p: &std::path::Path) -> u64 { std::fs::metadata(p).map_or(0, |m| m.len()) }

/// `line` without the folder `dir` and the folders above it that say whose computer this is: a player puts the log into a public
/// report. Also in the form a text in quotes has ("C:\\\\Users"), with either slash and in any case (Windows)
fn without_folders(line: &str, dir: &std::path::Path, home: Option<&std::path::Path>) -> String {
    let mut out = line.to_string();
    for (p, name) in [(Some(dir), "<downloads>"), (home, "<home>")] {
        let Some(p) = p.map(|p| p.to_string_lossy().trim_end_matches(['\\', '/']).to_string()).filter(|p| p.len() > 3) else { continue };
        for form in [p.clone(), p.replace('\\', "\\\\"), p.replace('\\', "/")] {
            let low = form.to_ascii_lowercase();   // as long as the text itself, byte for byte
            while let Some(i) = out.to_ascii_lowercase().find(&low) { out.replace_range(i..i + low.len(), name); }
        }
    }
    out
}

/// downloads.log beside the files: which way brought how much how fast, for a player's report
fn log(dest: &std::path::Path, line: &str) {
    use std::io::Write;
    let Some(d) = dest.parent() else { return };
    if let Ok(mut f) = std::fs::File::options().create(true).append(true).open(d.join("downloads.log")) {
        let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(std::path::PathBuf::from);
        let line = without_folders(line, d, home.as_deref());
        let _ = writeln!(f, "{}: {line}", dest.file_name().unwrap_or_default().to_string_lossy());
    }
}

fn way_name(way: u32, dest: &std::path::Path) -> &'static str { if way == 0 && curl(dest).is_some() { "curl" } else { "WinHTTP" } }

/// which of the two ways a download takes: curl first; when it is slow the other is tried for as long, and the faster one goes on.
/// (A player's PC, 0.4.2: slow here, fast in the browser, and not to be seen on other PCs. So the PC itself decides)
#[derive(Default)]
struct Pace { now: u32, rate: [Option<f64>; 2] }

impl Pace {
    /// seconds a way is looked at; bytes a second that are fast enough to leave it alone
    const LOOK: f64 = 12.0;
    const FAST: f64 = 3e6;

    /// the way of the next attempt: after one that brought nothing (`empty`), the other
    fn way(&mut self, empty: u32) -> u32 {
        if empty > 0 { self.now ^= 1; }
        self.now
    }
    /// false: this attempt ends here, the other way goes on with the part
    fn go_on(&mut self, way: u32, secs: f64, bytes: u64) -> bool {
        if !cfg!(any(windows, test)) || secs < Self::LOOK || self.rate[way as usize].is_some() { return true; }
        let r = bytes as f64 / secs;
        self.rate[way as usize] = Some(r);
        let change = match self.rate[(way ^ 1) as usize] { None => r < Self::FAST, Some(o) => r < o };
        if change { self.now = way ^ 1; }
        !change
    }
}

const TRIES: u32 = 3;

fn again(dest: &std::path::Path, pause: std::time::Duration, once: &mut dyn FnMut(u32) -> Result<(), Stop>) -> Result<(), String> {
    let size = || size_of(dest);
    let (mut empty, mut have) = (0, size());
    loop {
        match once(empty) {
            Ok(()) => return Ok(()),
            Err(Stop::Final(e)) => return Err(e),
            Err(Stop::Slow) => { empty = 0; have = size(); }
            Err(Stop::Broke(e)) => {
                let now = size();
                empty = if now > have { 0 } else { empty + 1 };
                have = now;
                if empty >= TRIES { return Err(e); }
                std::thread::sleep(pause);
            }
        }
    }
}

/// why one attempt ended: another may help, or not
#[derive(Debug)]
enum Stop { Broke(String), Final(String), Slow }

/// what an answer to "the bytes from `have` on" means
#[derive(Debug, PartialEq)]
enum Answer {
    /// the body goes behind the part (the whole file's size, when known)
    Append(Option<u64>),
    /// the body is the whole file: the part is dropped
    Whole,
    /// the part is the whole file already
    Complete,
    /// the part does not belong to this file: it goes, then again
    Restart,
}

/// `range`: the Content-Range header
#[cfg_attr(not(windows), allow(dead_code))]
fn answer(status: u32, have: u64, range: &str) -> Result<Answer, Stop> {
    let total = range.rsplit('/').next().and_then(|t| t.trim().parse::<u64>().ok());
    match status {
        200 => Ok(Answer::Whole),
        206 => {
            let from = range.trim().strip_prefix("bytes").and_then(|r| r.trim().split('-').next()).and_then(|v| v.trim().parse::<u64>().ok());
            Ok(if have > 0 && from == Some(have) { Answer::Append(total) } else { Answer::Restart })
        }
        416 if have > 0 && total == Some(have) => Ok(Answer::Complete),
        416 if have > 0 => Ok(Answer::Restart),
        // a server that is busy for a moment; everything else (a wrong address, no permission) stays as it is
        408 | 429 | 500..=599 => Err(Stop::Broke(format!("the server answered HTTP {status}"))),
        _ => Err(Stop::Final(format!("the server answered HTTP {status}"))),
    }
}

/// the system's curl; Windows: its own curl.exe (Windows 10 1803 and later), when the file's path is plain ASCII (curl.exe reads
/// its arguments in the ANSI code page). None: WinHTTP
fn curl(dest: &std::path::Path) -> Option<std::path::PathBuf> {
    let c = crate::build::sys_tool("curl.exe");
    (!cfg!(windows) || (c.is_file() && dest.to_str().is_some_and(|d| d.is_ascii()))).then_some(c)
}

#[cfg(not(windows))]
fn download_once(url: &str, dest: &std::path::Path, _way: u32, progress: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<(), Stop> {
    by_curl(&curl(dest).unwrap_or_else(|| "curl".into()), url, dest, progress)
}

/// `way` 0 = curl.exe when there is one, 1 = WinHTTP; `progress` answers false to end the attempt
#[cfg(windows)]
fn download_once(url: &str, dest: &std::path::Path, way: u32, progress: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<(), Stop> {
    match curl(dest).filter(|_| way == 0) {
        Some(c) => by_curl(&c, url, dest, progress),
        None => by_winhttp(url, dest, progress),
    }
}

fn by_curl(curl: &std::path::Path, url: &str, dest: &std::path::Path, progress: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<(), Stop> {
    if !url.starts_with("https://") {
        return Err(Stop::Final("only https downloads".to_string()));
    }
    let mut cmd = std::process::Command::new(curl);
    crate::console::no_window(&mut cmd).args([
        "--connect-timeout",
        "30",
        // no byte for 30 seconds: this connection is dead
        "--speed-limit",
        "1",
        "--speed-time",
        "30",
        "--fail",
        "--location",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--silent",
        "--show-error",
        "--continue-at",
        "-",
        "--output",
    ])
    .arg(dest)
    .arg(url)
    .stdout(std::process::Stdio::null())
    .stderr(std::process::Stdio::piped());

    let mut child = cmd.spawn().map_err(|e| Stop::Broke(format!("curl did not start ({})", e)))?;
    let total = None;

    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    let mut stderr = String::new();
                    if let Some(mut e) = child.stderr.take() { let _ = std::io::Read::read_to_string(&mut e, &mut stderr); }
                    let why = format!("the download failed ({})", stderr.trim());
                    // the part is as long as the file or longer, or the server cannot go on in the middle: from the start
                    if matches!(status.code(), Some(33)) || stderr.contains("416") { let _ = std::fs::remove_file(dest); return Err(Stop::Broke(why)); }
                    return Err(if stderr.contains("error: 4") { Stop::Final(why) } else { Stop::Broke(why) });
                }
                break;
            }
            Ok(None) => {
                let size = std::fs::metadata(dest).map(|m| m.len()).unwrap_or(0);
                if !progress(size, total) {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(Stop::Slow);
                }
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
            Err(e) => return Err(Stop::Final(format!("waiting for curl failed ({})", e))),
        }
    }

    Ok(())
}

#[cfg(windows)]
fn by_winhttp(url: &str, dest: &std::path::Path, progress: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<(), Stop> {
    use std::ffi::c_void;
    use std::io::Write;
    use std::ptr::{null, null_mut};

    type HINTERNET = *mut c_void;

    #[link(name = "winhttp")]
    extern "system" {
        fn WinHttpOpen(agent: *const u16, access_type: u32, proxy: *const u16, bypass: *const u16, flags: u32) -> HINTERNET;
        fn WinHttpConnect(session: HINTERNET, server: *const u16, port: u16, reserved: u32) -> HINTERNET;
        fn WinHttpOpenRequest(connect: HINTERNET, verb: *const u16, object: *const u16, version: *const u16,
                              referrer: *const u16, accept_types: *const *const u16, flags: u32) -> HINTERNET;
        fn WinHttpSendRequest(req: HINTERNET, headers: *const u16, headers_len: u32, optional: *const c_void,
                              optional_len: u32, total_len: u32, context: usize) -> i32;
        fn WinHttpReceiveResponse(req: HINTERNET, reserved: *mut c_void) -> i32;
        fn WinHttpQueryHeaders(req: HINTERNET, info_level: u32, name: *const u16, buffer: *mut c_void,
                                buffer_len: *mut u32, index: *mut u32) -> i32;
        fn WinHttpReadData(req: HINTERNET, buffer: *mut c_void, to_read: u32, read: *mut u32) -> i32;
        fn WinHttpSetTimeouts(h: HINTERNET, resolve: i32, connect: i32, send: i32, receive: i32) -> i32;
        fn WinHttpSetOption(h: HINTERNET, option: u32, buffer: *const c_void, buffer_len: u32) -> i32;
        fn WinHttpCloseHandle(h: HINTERNET) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetLastError() -> u32;
    }

    const WINHTTP_ACCESS_TYPE_DEFAULT_PROXY: u32 = 0;
    const WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY: u32 = 4;
    const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
    const WINHTTP_OPTION_SECURE_PROTOCOLS: u32 = 84;
    const WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2: u32 = 0x0000_0800;
    const WINHTTP_QUERY_STATUS_CODE: u32 = 19;
    const WINHTTP_QUERY_CONTENT_LENGTH: u32 = 5;
    const WINHTTP_QUERY_CONTENT_RANGE: u32 = 53;
    const WINHTTP_QUERY_FLAG_NUMBER: u32 = 0x2000_0000;

    #[derive(Debug)]
    struct Handle(HINTERNET);

    impl Drop for Handle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    WinHttpCloseHandle(self.0);
                }
            }
        }
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    if !url.starts_with("https://") {
        return Err(Stop::Final("only https downloads".to_string()));
    }

    let url = url["https://".len()..].to_string();
    let (host, path) = match url.find('/') {
        Some(pos) => (url[..pos].to_string(), url[pos..].to_string()),
        None => (url, "/".to_string()),
    };

    let (host, port) = match host.find(':') {
        Some(pos) => {
            let port_str = &host[pos + 1..];
            let port = port_str.parse::<u16>().map_err(|_| Stop::Final("invalid port".into()))?;
            (host[..pos].to_string(), port)
        }
        None => (host, 443),
    };

    let last = || unsafe { GetLastError() };
    let agent = wide("reNowhere-launcher");
    let mut s = unsafe { WinHttpOpen(agent.as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, null(), null(), 0) };
    if s.is_null() { s = unsafe { WinHttpOpen(agent.as_ptr(), WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, null(), null(), 0) }; }
    let session = Handle(s);
    if session.0.is_null() { return Err(Stop::Final(format!("WinHTTP could not start (error {})", last()))); }
    unsafe { WinHttpSetTimeouts(session.0, 30000, 30000, 30000, 30000) };
    // TLS 1.2 asked for by name: Windows 7 and 8.1 leave it out of WinHTTP's defaults, and the download servers take nothing
    // older. A system that cannot (Windows 7 without its update) says so here instead of failing at the connection
    let tls = WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2;
    if unsafe { WinHttpSetOption(session.0, WINHTTP_OPTION_SECURE_PROTOCOLS, &tls as *const u32 as *const c_void, 4) } == 0 {
        return Err(Stop::Final(format!("this Windows cannot make TLS 1.2 connections (error {}); install its updates", last())));
    }
    let host_w = wide(&host);
    let connect = Handle(unsafe { WinHttpConnect(session.0, host_w.as_ptr(), port, 0) });
    if connect.0.is_null() { return Err(Stop::Broke(format!("WinHTTP could not reach {host} (error {})", last()))); }
    let (verb, object) = (wide("GET"), wide(&path));
    let req = Handle(unsafe { WinHttpOpenRequest(connect.0, verb.as_ptr(), object.as_ptr(), null(), null(), null(), WINHTTP_FLAG_SECURE) });
    if req.0.is_null() { return Err(Stop::Broke(format!("WinHTTP could not open the request (error {})", last()))); }
    // the part of an earlier attempt: only the rest is asked for (WinHTTP keeps the header on the way through a redirect)
    let mut have = std::fs::metadata(dest).map_or(0, |m| m.len());
    let range = wide(&format!("Range: bytes={have}-\r\n"));
    let (hdr, hdr_len) = if have > 0 { (range.as_ptr(), u32::MAX) } else { (null(), 0) };   // u32::MAX: up to the 0
    let ok = unsafe { WinHttpSendRequest(req.0, hdr, hdr_len, null(), 0, 0, 0) != 0 && WinHttpReceiveResponse(req.0, null_mut()) != 0 };
    if !ok { return Err(Stop::Broke(format!("the connection to {host} failed (error {})", last()))); }
    let req = req.0;

    let mut status: u32 = 0;
    let mut len = 4;
    let result = unsafe {
        WinHttpQueryHeaders(
            req,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            &mut status as *mut _ as *mut c_void,
            &mut len,
            null_mut(),
        ) != 0
    };

    if !result { return Err(Stop::Broke(format!("no answer status from {host} (error {})", last()))); }
    let mut text = [0u16; 128];
    let mut len = 254;
    let has_range = unsafe { WinHttpQueryHeaders(req, WINHTTP_QUERY_CONTENT_RANGE, null(), text.as_mut_ptr() as *mut c_void, &mut len, null_mut()) != 0 };
    let range = if has_range { String::from_utf16_lossy(&text[..(len / 2) as usize]) } else { String::new() };
    let whole = match answer(status, have, &range)? {
        Answer::Complete => return Ok(()),
        Answer::Restart => {
            std::fs::remove_file(dest).map_err(|e| Stop::Final(format!("{} cannot be removed: {e}", dest.file_name().unwrap_or_default().to_string_lossy())))?;
            return Err(Stop::Broke("the part on the disk does not fit the file".into()));
        }
        Answer::Whole => { have = 0; None }
        Answer::Append(total) => total,
    };

    let mut content_length: u32 = 0;
    let mut len = 4;
    let has_len = unsafe { WinHttpQueryHeaders(req, WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER, null(),
        &mut content_length as *mut u32 as *mut c_void, &mut len, null_mut()) != 0 };
    let total = whole.or(has_len.then_some(have + content_length as u64));

    let mut file = if have > 0 { std::fs::File::options().append(true).open(dest) } else { std::fs::File::create(dest) }
        .map_err(|e| Stop::Final(format!("failed to create file: {}", e)))?;
    let mut done = have;
    let mut buffer = vec![0u8; 1024 * 1024];

    loop {
        let mut read = 0u32;
        let result = unsafe {
            WinHttpReadData(req, buffer.as_mut_ptr() as *mut c_void, buffer.len() as u32, &mut read)
        };

        if result == 0 {
            return Err(Stop::Broke(format!("the download from {host} broke off (error {})", last())));
        }

        if read == 0 {
            break;
        }

        file.write_all(&buffer[..read as usize])
            .map_err(|e| Stop::Final(format!("failed to write to file: {}", e)))?;
        done += read as u64;
        if !progress(done, total) { return Err(Stop::Slow); }
    }

    if let Some(total) = total {
        if done != total {
            return Err(Stop::Broke("the download ended early".to_string()));
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{again, answer, Answer, Pace, Stop};

    /// every way a folder can get into an error: nothing of it reaches the log
    #[test]
    fn the_log_names_no_folder() {
        use std::path::Path;
        let (dir, home) = (Path::new("C:\\Users\\Erika Muster\\Downloads\\re\\build-cache\\downloads"), Path::new("C:\\Users\\Erika Muster"));
        for e in ["curl: (23) C:\\Users\\Erika Muster\\Downloads\\re\\build-cache\\downloads\\g.zip.part: no", "c:/users/erika muster/Downloads/re/x",
                  "C:\\Users\\Erika Muster\\.curlrc: bad", "twice C:\\Users\\Erika Muster and C:\\USERS\\ERIKA MUSTER\\y"] {
            for l in [e.to_string(), format!("{:?}", Stop::Final(e.to_string()))] {
                let got = super::without_folders(&l, dir, Some(home));
                assert!(!got.to_lowercase().contains("erika") && got.contains('<'), "{l} -> {got}");
            }
        }
        assert_eq!(super::without_folders("curl brought 5 bytes", dir, None), "curl brought 5 bytes");
        assert_eq!(super::without_folders("a/b", Path::new("/"), Some(Path::new(""))), "a/b", "no folder to hide");
        // the file itself: a failed download of a file whose folder names somebody
        let d = std::env::temp_dir().join(format!("rn-erika-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        super::log(&d.join("g.zip.part"), &format!("end: {}", d.join("g.zip.part").display()));
        let text = std::fs::read_to_string(d.join("downloads.log")).unwrap();
        std::fs::remove_dir_all(&d).unwrap();
        assert!(!text.contains("erika") && text.starts_with("g.zip.part: end: <downloads>"), "{text}");
    }

    /// broken attempts go on from the part while each brings something; three empty ones in a row end it; an error that
    /// another attempt cannot help ends it at once
    #[test]
    fn a_broken_download_goes_on() {
        let f = std::env::temp_dir().join(format!("rn-again-{}", std::process::id()));
        let mut ways = vec![];   // the attempts before it that brought nothing: the other way is taken after one
        let mut run = |steps: &[i32]| {   // > 0: so many bytes, then broken; 0: broken at once; -1: done; -2: final
            let _ = std::fs::remove_file(&f);
            let mut n = 0;
            ways.clear();
            let r = again(&f, std::time::Duration::ZERO, &mut |way| {
                ways.push(way);
                let s = steps[n];
                n += 1;
                if s > 0 {
                    let have = std::fs::read(&f).unwrap_or_default();
                    std::fs::write(&f, [have, vec![b'x'; s as usize]].concat()).unwrap();
                }
                match s { -1 => Ok(()), -2 => Err(Stop::Final("no".into())), _ => Err(Stop::Broke("broke".into())) }
            });
            (r.is_ok(), n)
        };
        assert_eq!(run(&[5, 0, 0, 5, 0, 0, 5, -1]), (true, 8));
        assert_eq!(run(&[5, 0, 0, 0, -1]), (false, 4));
        assert_eq!(run(&[0, 5, 5, 0, -1]), (true, 5));
        assert_eq!(run(&[5, -2, -1]), (false, 2));
        assert_eq!(run(&[0, 5, 0, -1]), (true, 4));
        assert_eq!(ways, [0, 1, 0, 1]);
        let _ = std::fs::remove_file(&f);
    }

    /// a slow way is left for the other, and the faster of the two brings the rest; a fast one is never left
    #[test]
    fn the_faster_way_goes_on() {
        // MB/s of curl and of WinHTTP -> the ways taken
        let run = |speed: [f64; 2]| {
            let (mut p, mut took) = (Pace::default(), vec![]);
            loop {
                let w = p.way(0);
                took.push(w);
                assert!(took.len() < 9);
                if (0..100).all(|s| p.go_on(w, s as f64, (speed[w as usize] * 1e6 * s as f64) as u64)) { return took; }
            }
        };
        assert_eq!(run([50.0, 1.0]), [0]);
        assert_eq!(run([0.2, 1.0]), [0, 1]);
        assert_eq!(run([1.0, 0.2]), [0, 1, 0]);
        assert_eq!(run([0.0, 0.0]), [0, 1]);
        let mut p = Pace::default();
        assert_eq!([p.way(0), p.way(1), p.way(0), p.way(1)], [0, 1, 1, 0], "an attempt that brought nothing: the other way");
    }

    #[test]
    fn answers_to_a_range() {
        let a = |s, h, r| answer(s, h, r).unwrap();
        assert_eq!(a(200, 0, ""), Answer::Whole);
        assert_eq!(a(200, 500, ""), Answer::Whole, "a server that ignores the range sends everything");
        assert_eq!(a(206, 500, "bytes 500-999/1000"), Answer::Append(Some(1000)));
        assert_eq!(a(206, 500, "bytes 500-999/*"), Answer::Append(None));
        assert_eq!(a(206, 500, "bytes 0-999/1000"), Answer::Restart, "another place than asked for");
        assert_eq!(a(206, 500, ""), Answer::Restart);
        assert_eq!(a(416, 1000, "bytes */1000"), Answer::Complete);
        assert_eq!(a(416, 1200, "bytes */1000"), Answer::Restart);
        assert!(matches!(answer(503, 0, ""), Err(Stop::Broke(_))));
        assert!(matches!(answer(404, 0, ""), Err(Stop::Final(_))));
    }

    /// NET (needs the internet, run by hand): the first half of a small file on the disk, the rest fetched, the same bytes
    #[test]
    #[ignore]
    fn goes_on_with_a_part_from_the_net() {
        let url = "https://static.rust-lang.org/rustup/release-stable.toml";
        let f = std::env::temp_dir().join(format!("rn-part-{}", std::process::id()));
        let _ = std::fs::remove_file(&f);
        super::download(url, &f, &mut |_, _| {}).unwrap();
        let all = std::fs::read(&f).unwrap();
        assert!(all.len() > 10);
        std::fs::write(&f, &all[..all.len() / 2]).unwrap();
        let mut first = None;
        super::download(url, &f, &mut |d, _| { first.get_or_insert(d); }).unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), all);
        super::download(url, &f, &mut |_, _| {}).unwrap();   // whole already
        assert_eq!(std::fs::read(&f).unwrap(), all);
        let _ = std::fs::remove_file(&f);
    }

    /// nothing is fetched without https; the error reaches the caller (stock Wine 11.23 checks: laneb notes)
    #[test]
    fn refuses_plain_http() {
        let out = std::env::temp_dir().join(format!("rn-net-{}", std::process::id()));
        let r = super::download("http://example.invalid/x", &out, &mut |_, _| {});
        assert!(r.as_ref().is_err_and(|e| e.contains("https")), "{r:?}");
        assert!(!out.exists());
    }
}
