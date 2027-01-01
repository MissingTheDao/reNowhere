//! renowhere-texdump: the textures of every level as the game uploads them, headless (advisor 2026-11-27: separate crate,
//! no edits to render / sim; one process per level). Each level boots as rboot.rs does (RenderHost::boot with the machine profile
//! from this host (render/src/profile.rs, screen 640 x 480), "bugs.exe /Bxx /OPENGL /no_skip"), with no renderer, then runs the original main loop for the same
//! window as the dev dump (dump.sh: 14 s); glhost's TEXDUMP writes each upload, which is then keyed by FNV-1a 64 of its
//! bytes (the texture pack's key, render/src/menudraw.rs fnv) as <key>_<w>x<h>.rgba. Local-model draft (spec.md),
//! rewritten in review (Claude). Links the game code translated on the player's machine.
//!
//! renowhere-texdump <game bin dir> <out dir> <level>
//! renowhere-texdump --all <game bin dir> <out dir> [jobs]   (levels 0..=62; stdout "progress d t", "textures n")
//! Each level writes <out dir>/levels/L<nn>.txt (its texture files); --all runs level 0 (the title) first.
//! A file <out dir>/CANCEL stops a running --all and its level processes (the launcher's Cancel).
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::Path;
use std::rc::Rc;
use render::{glhost::GlHost, renderhost::RenderHost};
use sim::gatehost::{exe_data, Host, HostStep};
use sim::Sim;

const SLOTS: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../tools/c2rs_in/glslots.tsv"));
const LEVELS: u32 = 62;

/// the texture pack's key (render/src/menudraw.rs fnv, private there; same function)
fn fnv(b: &[u8]) -> u64 { b.iter().fold(0xcbf29ce484222325u64, |h, &x| (h ^ x as u64).wrapping_mul(0x100000001b3)) }

/// no save folder unless one is passed (RENOWHERE_SAVES): the game code this runs (settings, menus, the title panel)
/// would otherwise resolve render::settings::saves_dir() to the default data folder, whatever data folder the install
/// uses (2026-12-03: the panel copy landed in ~/.local/share/renowhere/cache from the launcher's texdump)
fn no_default_saves() {
    if std::env::var_os("RENOWHERE_SAVES").is_none() { std::env::set_var("SAVES", "0"); }
}

fn main() {
    no_default_saves();   // first: inherited by the level processes too
    let a: Vec<String> = std::env::args().collect();
    let r = if a.get(1).map(|s| s.as_str()) == Some("--all") && a.len() >= 4 {
        let jobs = a.get(4).and_then(|j| j.parse().ok()).unwrap_or(4usize).max(1);
        all(&a[2], &a[3], jobs)
    } else if a.len() == 4 {
        match a[3].parse::<u32>() { Ok(l) if l <= LEVELS => level(&a[1], &a[2], l), _ => Err("level must be 0..62 (0 = the title)".into()) }
    } else { Err("usage: renowhere-texdump <game bin dir> <out dir> <level>  |  --all <game bin dir> <out dir> [jobs]".into()) };
    if let Err(e) = r { eprintln!("[texdump] {e}"); std::process::exit(1); }
}

/// RENOWHERE_TEXCOLOUR=ps1: the uploads without the PC's colour grade, as the game makes them with "PS1 colours" on
/// (Modern), so the texture pack made from this dump is keyed by the hashes that preset uploads; else (pc) graded, as
/// before. Inherited by the level processes; `--all` writes it to <out>/colour.txt for the pack (DM + advisor 2026-12-02)
fn colour() -> &'static str { if std::env::var("RENOWHERE_TEXCOLOUR").as_deref() == Ok("ps1") { "ps1" } else { "pc" } }

fn all(game: &str, out: &str, jobs: usize) -> Result<(), String> {
    std::fs::create_dir_all(out).map_err(|e| format!("{out}: {e}"))?;
    std::fs::write(Path::new(out).join("colour.txt"), format!("{}\n", colour())).map_err(|e| format!("{out}: {e}"))?;
    let _ = std::fs::remove_file(Path::new(out).join("CANCEL"));
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    // level 0 = the title / front end first (its textures are shown first), then the levels in order
    let mut next = 0u32;
    let mut running: Vec<(u32, std::process::Child)> = Vec::new();
    let (mut done, mut failed) = (0u32, Vec::new());
    let total = LEVELS + 1;
    while next <= LEVELS || !running.is_empty() {
        while running.len() < jobs && next <= LEVELS {
            let c = std::process::Command::new(&me).args([game, out, &next.to_string()])
                .stdout(std::process::Stdio::null()).spawn().map_err(|e| e.to_string())?;
            running.push((next, c));
            next += 1;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
        // the launcher's Cancel: <out>/CANCEL stops every running level and this process
        if Path::new(out).join("CANCEL").exists() {
            for (_, c) in running.iter_mut() { let _ = c.kill(); let _ = c.wait(); }
            return Err("cancelled".into());
        }
        let mut i = 0;
        while i < running.len() {
            match running[i].1.try_wait() {
                Ok(Some(st)) => {
                    let (l, _) = running.remove(i);
                    if !st.success() { eprintln!("[texdump] level {l} failed: {st}"); failed.push(l); }
                    done += 1;
                    println!("progress {done} {total}");
                }
                Ok(None) => i += 1,
                Err(e) => return Err(e.to_string()),
            }
        }
    }
    let n = std::fs::read_dir(out).map(|r| r.flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".rgba")).count()).unwrap_or(0);
    let _ = total;
    println!("textures {n}");
    if failed.is_empty() { Ok(()) } else { Err(format!("levels failed: {failed:?}")) }
}

fn level(game: &str, out: &str, level: u32) -> Result<(), String> {
    let tmp = Path::new(out).join(format!("tmp_L{level:02}"));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
    // before any sim::env_var! call site caches it; exe_data reads GAMEDIR
    std::env::set_var("TEXDUMP", &tmp);
    std::env::set_var("GAMEDIR", game);
    // the colour handling of the uploads (render delegate pc_grade reads the feature)
    sim::features::set(sim::features::Feature::Ps1TexColours, colour() == "ps1");
    let mut mem = sim::mem::Mem::default();
    for (base, bytes) in exe_data() { mem.add(base, bytes); }
    let hs = Rc::new(RefCell::new(HostStep { step: 0, ticks: 0, music: None, load: None, voices: None }));
    let gl = GlHost::new(SLOTS, None);
    let mut host = RenderHost { inner: Host { pad: vec![], log: BTreeMap::new(), hs: hs.clone() }, gl, sim: Rc::new(Sim {}), menus: render::renderhost::own_menus(),
        io: render::loadio::LoadIo::new(std::path::PathBuf::from(game), render::loadio::HEAP_BASE, render::loadio::HEAP_SIZE) };
    sim::mem::DEMAND_ZERO.with(|d| d.set(true));
    sim::mem::MEM_HOOKS.store(false, std::sync::atomic::Ordering::Relaxed);
    host.io.log = false;
    let t0 = std::time::Instant::now();
    let prof = render::profile::Profile::from_host((640, 480), render::profile::host_cpu_mhz());
    let r = host.boot(&mut mem, &prof, &format!("bugs.exe /B{level:02} /OPENGL /no_skip"));
    if r == 0 { return Err(format!("level {level}: boot returned 0")); }
    // the original main loop (rplay's: run state 1), for the dev dump's 14 s window from the start
    let sim = host.sim.clone();
    let mut calls = 0u32;
    while matches!(mem.u32(0x45f2b0), 1 | 0x13) && t0.elapsed().as_secs_f32() < 14.0 {
        if mem.u32(0x45f2b0) == 0x13 { mem.set_u32(0x45f2b0, 1); }
        sim::gen::f_00405950(&mut mem, &sim, &mut host);
        calls += 1;
        if calls % 256 == 0 && Path::new(out).join("CANCEL").exists() { let _ = std::fs::remove_dir_all(&tmp); return Err("cancelled".into()); }
    }
    let mut n = 0;
    let mut names: Vec<String> = Vec::new();
    for e in std::fs::read_dir(&tmp).map_err(|e| e.to_string())?.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some(dims) = name.rsplit_once('_').map(|x| x.1) else { continue };
        let Ok(b) = std::fs::read(e.path()) else { continue };
        let fname = format!("{:016x}_{dims}", fnv(&b));
        let dest = Path::new(out).join(&fname);
        if !dest.exists() { let _ = std::fs::rename(e.path(), &dest); }
        names.push(fname);
        n += 1;
    }
    let _ = std::fs::remove_dir_all(&tmp);
    // the level's texture list (the upscaler's order: level by level; advisor 2026-11-27)
    names.sort(); names.dedup();
    let lv = Path::new(out).join("levels");
    let _ = std::fs::create_dir_all(&lv);
    let _ = std::fs::write(lv.join(format!("L{level:02}.txt")), names.join("\n") + "\n");
    eprintln!("L{level:02}: {n} uploads kept, {calls} main-loop calls in {:.1} s", t0.elapsed().as_secs_f32());
    Ok(())
}

#[cfg(test)]
mod tests {
    /// without RENOWHERE_SAVES, nothing in the game code resolves a save folder (no write can reach the default folder)
    #[test]
    fn no_save_folder_without_an_explicit_one() {
        std::env::remove_var("RENOWHERE_SAVES");
        std::env::set_var("XDG_DATA_HOME", "/tmp/rn-would-be-default");
        super::no_default_saves();
        assert_eq!(render::settings::saves_dir(), None);
    }
}
