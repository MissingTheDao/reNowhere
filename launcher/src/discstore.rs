//! Per-disc stores (edition gating step 2, advisor 2026-12-01): every imported PC disc's files live in an immutable,
//! verified store folder <stores>/<id> (run/discs/us16, run/discs/eu10); the game folder (run/game, the "view") is
//! assembled from the stores as the install record's view: the base disc's files, then the other discs' extra paths.
//! Files are hard-linked from the store where the file system allows, else copied; COPIED files are always copied.
//! The view can hold files the launcher does not manage (PS1 imports, converter output): those are never touched.
//! Reconcile is idempotent and the crash recovery: run it again and the view becomes the record's view.
//! Local-model draft (spec discstore.md); reconcile, the state handling and the platform code rewritten in review.
use crate::installrec::{InstallRecord, RecDisc, RecFile};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mode { Link, Copy }

/// view files that are always copied, never linked (a write to a linked file would change the store). The game and
/// the launcher write no view file in place (their writes go to the save folder, survey 2026-12-01); config.pc is
/// copied regardless, as the one file a player or tool is likely to edit there.
pub const COPIED: &[&str] = &["bin/config.pc"];

#[derive(Debug, Default, PartialEq)]
pub struct Report { pub placed: usize, pub removed: usize, pub kept: usize, pub copied: usize }

pub fn store_dir(stores: &Path, id: &str) -> PathBuf { stores.join(id) }
pub fn part_dir(stores: &Path, id: &str) -> PathBuf { stores.join(format!("{id}.part")) }

/// every file under dir (recursive)
pub fn files_in(dir: &Path) -> Vec<PathBuf> { files_under(dir) }

fn files_under(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(es) = fs::read_dir(&d) else { continue };
        for e in es.flatten() {
            let p = e.path();
            // links are not followed or listed (QA L4: a planted link must not lead the flag changes out of the folder)
            let Ok(t) = e.file_type() else { continue };
            if t.is_symlink() { continue; }
            if t.is_dir() { stack.push(p) } else { out.push(p) }
        }
    }
    out
}

fn set_readonly(p: &Path, ro: bool) {
    // never through a link (QA L4)
    if let Ok(m) = fs::symlink_metadata(p).and_then(|m| if m.file_type().is_symlink() { Err(std::io::ErrorKind::Other.into()) } else { Ok(m) }) {
        let mut perm = m.permissions();
        if perm.readonly() != ro {
            #[allow(clippy::permissions_set_readonly_false)]
            perm.set_readonly(ro);
            let _ = fs::set_permissions(p, perm);
        }
    }
}

/// make every file under dir read-only (recursive); errors ignored
pub fn set_readonly_tree(dir: &Path) { for f in files_under(dir) { set_readonly(&f, true); } }

/// clear the read-only flag of one file (needed before deleting a read-only file on Windows); errors ignored
pub fn make_writable(p: &Path) { set_readonly(p, false); }

pub fn remove_tree(dir: &Path) -> std::io::Result<()> {
    for f in files_under(dir) { make_writable(&f); }
    fs::remove_dir_all(dir)
}

/// the staged store becomes the store: an existing <id> goes (via <id>.old), <id>.part is renamed to <id>, its files
/// read-only
pub fn commit_store(stores: &Path, id: &str) -> std::io::Result<()> {
    let (store, part, old) = (store_dir(stores, id), part_dir(stores, id), stores.join(format!("{id}.old")));
    // already committed (QA L1): nothing staged, the store is there
    if !part.exists() && store.exists() { set_readonly_tree(&store); return Ok(()); }
    if old.exists() { remove_tree(&old)?; }
    if store.exists() { fs::rename(&store, &old)?; }
    fs::rename(&part, &store)?;
    set_readonly_tree(&store);
    if old.exists() { remove_tree(&old)?; }
    Ok(())
}

fn size_of(p: &Path) -> Option<u64> { fs::metadata(p).ok().filter(|m| m.is_file()).map(|m| m.len()) }

/// state file: path -> (disc name, size, mode); keys lower-case, values keep the recorded path
fn load_state(state: &Path) -> HashMap<String, (String, String, u64, String)> {
    let mut m = HashMap::new();
    for line in fs::read_to_string(state).unwrap_or_default().lines() {
        if let [p, d, s, mode] = line.split('\t').collect::<Vec<_>>().as_slice() {
            // QA X3: a row whose path could leave the game folder is ignored
            if !crate::installrec::safe_rel(p) { continue; }
            if let Ok(s) = s.parse() { m.insert(p.to_ascii_lowercase(), (p.to_string(), d.to_string(), s, mode.to_string())); }
        }
    }
    m
}

fn save_state(state: &Path, rows: &[(String, String, u64, String)]) -> Result<(), String> {
    let tmp = state.with_file_name(format!("{}.tmp", state.file_name().unwrap_or_default().to_string_lossy()));
    let text: String = rows.iter().map(|(p, d, s, m)| format!("{p}\t{d}\t{s}\t{m}\n")).collect();
    fs::File::create(&tmp).and_then(|mut f| f.write_all(text.as_bytes())).and_then(|_| fs::rename(&tmp, state))
        .map_err(|e| format!("Cannot write {}: {e}", state.display()))
}

/// assemble `view_root` as rec's view from the stores; `id_of(disc name)` gives each disc's store id. Idempotent.
pub fn reconcile(rec: &InstallRecord, id_of: &dyn Fn(&str) -> Option<String>, stores: &Path, view_root: &Path,
                 state: &Path, mode: Mode) -> Result<Report, String> {
    // 1. every desired file must be in its store with its recorded size, before anything changes
    let mut desired: Vec<(&RecDisc, &RecFile, PathBuf)> = Vec::new();
    for (d, f) in rec.view() {
        let id = id_of(&d.name).ok_or_else(|| format!("no store for {}", d.name))?;
        let src = store_dir(stores, &id).join(&f.path);
        if size_of(&src) != Some(f.size) { return Err(format!("the store of {} is incomplete: {}", d.name, f.path)); }
        desired.push((d, f, src));
    }
    let want: HashSet<String> = desired.iter().map(|(_, f, _)| f.path.to_ascii_lowercase()).collect();
    // 2. files already right: the last reconcile placed them from the same disc, and they are there with that size
    let old = load_state(state);
    let ok = |d: &RecDisc, f: &RecFile| old.get(&f.path.to_ascii_lowercase())
        .is_some_and(|(_, sd, ss, _)| sd == &d.name && *ss == f.size && size_of(&view_root.join(&f.path)) == Some(f.size));
    // 3. paths to remove: placed earlier (state) or installed by a recorded disc, and not in the view now; each with
    //    its state row (a path found on disk without one gets a pending-removal row: disc "", mode "remove")
    let mut to_remove: Vec<(PathBuf, (String, String, u64, String))> = Vec::new();
    for (key, row) in &old { if !want.contains(key) { to_remove.push((view_root.join(&row.0), row.clone())); } }
    for p in files_under(view_root) {
        let Ok(rel) = p.strip_prefix(view_root) else { continue };
        let rel = rel.to_string_lossy().replace('\\', "/");
        let key = rel.to_ascii_lowercase();
        if rec.managed(&rel) && !want.contains(&key) && !old.contains_key(&key) {
            to_remove.push((p, (rel, String::new(), 0, "remove".into())));
        }
    }
    // free space (review 2026-12-01): only the copies this run makes, net of the copies it removes; links need none
    // (a link that fails falls back to a copy: Mode::Copy is chosen by the caller's probe when links do not work)
    let copies = |f: &RecFile| mode == Mode::Copy || COPIED.iter().any(|c| c.eq_ignore_ascii_case(&f.path));
    let need: u64 = desired.iter().filter(|(d, f, _)| !ok(d, f) && copies(f))
        .map(|(_, f, _)| f.size.saturating_sub(size_of(&view_root.join(&f.path)).unwrap_or(0))).sum();
    let freed: u64 = to_remove.iter().filter(|(p, row)| row.3 == "copy" && p.is_file()).map(|(_, row)| row.2).sum();
    if need > freed + (16 << 20) {
        if let Some(free) = free_bytes(view_root) {
            if free < need - freed + (64 << 20) {
                return Err(format!("Not enough free disk space for the game folder: {} MB needed, {} MB free.", ((need - freed) >> 20) + 64, free >> 20));
            }
        }
    }
    // 4. intent: the state keeps what stays untouched and every pending removal (an interrupted run redoes the rest
    //    and still finds what it had to remove)
    let keep: Vec<(String, String, u64, String)> = desired.iter().filter(|(d, f, _)| ok(d, f))
        .filter_map(|(_, f, _)| old.get(&f.path.to_ascii_lowercase()).cloned()).collect();
    let mut intent = keep.clone();
    intent.extend(to_remove.iter().map(|(_, row)| row.clone()));
    save_state(state, &intent)?;
    let mut r = Report { kept: keep.len(), ..Default::default() };
    // 5. removals
    for (p, _) in &to_remove {
        if p.symlink_metadata().is_ok() {
            make_writable(p);
            fs::remove_file(p).map_err(|e| format!("Cannot remove {}: {e}", p.display()))?;
            r.removed += 1;
        }
    }
    // 6. placements
    let mut rows = keep;
    let mut used: HashSet<String> = HashSet::new();
    for (d, f, src) in &desired {
        used.insert(id_of(&d.name).unwrap_or_default());
        if ok(d, f) { continue; }
        let dst = view_root.join(&f.path);
        if let Some(parent) = dst.parent() { fs::create_dir_all(parent).map_err(|e| format!("Cannot create {}: {e}", parent.display()))?; }
        if dst.symlink_metadata().is_ok() {
            make_writable(&dst);
            fs::remove_file(&dst).map_err(|e| format!("Cannot remove {}: {e}", dst.display()))?;
        }
        let link = mode == Mode::Link && !COPIED.iter().any(|c| c.eq_ignore_ascii_case(&f.path)) && fs::hard_link(src, &dst).is_ok();
        if !link {
            fs::copy(src, &dst).map_err(|e| format!("Cannot copy {} to {}: {e}", src.display(), dst.display()))?;
            make_writable(&dst);
            r.copied += 1;
        }
        r.placed += 1;
        rows.push((f.path.clone(), d.name.clone(), f.size, if link { "link" } else { "copy" }.to_string()));
    }
    // 7. a writable flag cleared through a link also cleared the store's: read-only again
    for id in used { set_readonly_tree(&store_dir(stores, &id)); }
    // 8. the full state
    rows.sort();
    save_state(state, &rows)?;
    Ok(r)
}

/// a re-imported disc (review 2026-12-01): its rows leave the state, so the next reconcile places all of its files again
/// from the new store (a damaged file of the same size, or a link to the replaced store's file, is renewed)
pub fn forget_disc(state: &Path, name: &str) -> Result<(), String> {
    let mut rows: Vec<(String, String, u64, String)> = load_state(state).into_values().filter(|r| r.1 != name).collect();
    rows.sort();
    save_state(state, &rows)
}

/// a pre-store single-disc install (files only in view_root): its files move from view_root into the store `id`
/// (staged, each checked by size and hash); an interrupted migration resumes. Unrecorded files stay.
pub fn migrate(disc: &RecDisc, id: &str, stores: &Path, view_root: &Path) -> Result<(), String> {
    if store_dir(stores, id).exists() { return Ok(()); }
    let part = part_dir(stores, id);
    let good = |p: &Path, f: &RecFile| size_of(p) == Some(f.size) && crate::setup::hash_file(p).ok() == Some(f.fnv);
    for f in &disc.files {
        let p = part.join(&f.path);
        if good(&p, f) { continue; }
        let v = view_root.join(&f.path);
        if !good(&v, f) { return Err(format!("{} is missing or differs from the disc; please import the disc again", f.path)); }
        if let Some(parent) = p.parent() { fs::create_dir_all(parent).map_err(|e| format!("Cannot create {}: {e}", parent.display()))?; }
        if fs::rename(&v, &p).is_err() {
            fs::copy(&v, &p).map_err(|e| format!("Cannot copy {}: {e}", v.display()))?;
            make_writable(&v);
            fs::remove_file(&v).map_err(|e| format!("Cannot remove {}: {e}", v.display()))?;
        }
    }
    commit_store(stores, id).map_err(|e| format!("Cannot store the disc files: {e}"))
}

/// free bytes on the volume of `p` (its nearest existing ancestor); None if unknown
pub fn free_bytes(p: &Path) -> Option<u64> {
    let mut q = p;
    while !q.exists() { q = q.parent()?; }
    sys_free(q)
}

#[cfg(target_os = "linux")]
fn sys_free(p: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    // glibc x86_64 / aarch64 struct statvfs
    #[repr(C)]
    struct StatVfs { f_bsize: u64, f_frsize: u64, f_blocks: u64, f_bfree: u64, f_bavail: u64, f_files: u64, f_ffree: u64,
                     f_favail: u64, f_fsid: u64, f_flag: u64, f_namemax: u64, spare: [i32; 6] }
    extern "C" { fn statvfs(path: *const std::ffi::c_char, buf: *mut StatVfs) -> std::ffi::c_int; }
    let c = std::ffi::CString::new(p.as_os_str().as_bytes()).ok()?;
    let mut s: StatVfs = unsafe { std::mem::zeroed() };
    (unsafe { statvfs(c.as_ptr(), &mut s) } == 0).then(|| s.f_bavail.saturating_mul(s.f_frsize))
}

#[cfg(windows)]
fn sys_free(p: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    extern "system" { fn GetDiskFreeSpaceExW(dir: *const u16, avail: *mut u64, total: *mut u64, free: *mut u64) -> i32; }
    let w: Vec<u16> = p.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let mut avail = 0u64;
    (unsafe { GetDiskFreeSpaceExW(w.as_ptr(), &mut avail, std::ptr::null_mut(), std::ptr::null_mut()) } != 0).then_some(avail)
}

#[cfg(not(any(target_os = "linux", windows)))]
fn sys_free(_p: &Path) -> Option<u64> { None }

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("renowhere-discstore-{}-{name}", std::process::id()));
        if p.exists() { remove_tree(&p).unwrap(); }
        fs::create_dir_all(&p).unwrap();
        p
    }
    /// QA L4: links inside a store or game folder (to a file or a folder outside) are not followed by the read-only and
    /// writable flag changes, nor by the removal
    #[cfg(unix)]
    #[test]
    fn links_are_not_followed() {
        use std::os::unix::fs::PermissionsExt;
        let (d, out) = (tmp("links"), tmp("links-outside"));
        put(&d, "bin/a.dat", b"a");
        put(&out, "f.txt", b"outside");
        put(&out, "sub/g.txt", b"outside");
        fs::set_permissions(out.join("f.txt"), fs::Permissions::from_mode(0o644)).unwrap();
        fs::set_permissions(out.join("sub/g.txt"), fs::Permissions::from_mode(0o444)).unwrap();
        std::os::unix::fs::symlink(out.join("f.txt"), d.join("bin/link")).unwrap();
        std::os::unix::fs::symlink(out.join("sub"), d.join("dirlink")).unwrap();
        set_readonly_tree(&d);
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&out.join("f.txt")), 0o644, "read-only set through a link");
        assert!(fs::metadata(d.join("bin/a.dat")).unwrap().permissions().readonly());
        remove_tree(&d).unwrap();
        assert_eq!(mode(&out.join("sub/g.txt")), 0o444, "made writable through a link");
        assert!(out.join("f.txt").is_file() && out.join("sub/g.txt").is_file(), "removed through a link");
        fs::set_permissions(out.join("sub/g.txt"), fs::Permissions::from_mode(0o644)).unwrap();
        let _ = fs::remove_dir_all(&out);
    }
    fn put(dir: &Path, path: &str, bytes: &[u8]) {
        let p = dir.join(path);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        if p.exists() { make_writable(&p); }
        fs::write(p, bytes).unwrap();
    }
    fn disc_from(dir: &Path, name: &str, paths: &[&str]) -> RecDisc {
        RecDisc { name: name.into(), files: paths.iter().map(|p| {
            let f = dir.join(p);
            RecFile { path: p.to_string(), size: fs::metadata(&f).unwrap().len(), fnv: crate::setup::hash_file(&f).unwrap() }
        }).collect() }
    }
    /// two stores: US (exe, title, ScrnBgEn, speech00/01/03), EU (exe, title, config, speech00..05) with different
    /// contents on the shared paths
    fn setup(t: &Path) -> (PathBuf, RecDisc, RecDisc) {
        let stores = t.join("discs");
        let us = stores.join("us16.part");
        for (p, b) in [("bin/bugs.exe", "US exe"), ("bze/title.bze", "US title"), ("ScrnBgEn.bmp", "bg"), ("bin/config.pc", "US config 0"),
                       ("speeches/speech00.xa", "en"), ("speeches/speech01.xa", "fr"), ("speeches/speech03.xa", "es")] { put(&us, p, b.as_bytes()); }
        let usd = disc_from(&us, "US", &["bin/bugs.exe", "bze/title.bze", "ScrnBgEn.bmp", "bin/config.pc", "speeches/speech00.xa", "speeches/speech01.xa", "speeches/speech03.xa"]);
        commit_store(&stores, "us16").unwrap();
        let eu = stores.join("eu10.part");
        for (p, b) in [("bin/bugs.exe", "EU exe!"), ("bze/title.bze", "EU title!"), ("bin/config.pc", "EU config 00"),
                       ("speeches/speech00.xa", "en-eu"), ("speeches/speech02.xa", "de"), ("speeches/speech04.xa", "it")] { put(&eu, p, b.as_bytes()); }
        let eud = disc_from(&eu, "EU", &["bin/bugs.exe", "bze/title.bze", "bin/config.pc", "speeches/speech00.xa", "speeches/speech02.xa", "speeches/speech04.xa"]);
        commit_store(&stores, "eu10").unwrap();
        (stores, usd, eud)
    }
    fn ids(n: &str) -> Option<String> { match n { "US" => Some("us16".into()), "EU" => Some("eu10".into()), _ => None } }
    /// the view folder as (path, content), sorted
    fn listing(view: &Path) -> Vec<(String, String)> {
        let mut v: Vec<(String, String)> = files_under(view).iter().map(|p| (p.strip_prefix(view).unwrap().to_string_lossy().replace('\\', "/"),
            String::from_utf8_lossy(&fs::read(p).unwrap()).to_string())).collect();
        v.sort();
        v
    }
    fn rec_of(discs: &[&RecDisc], base: &str) -> InstallRecord {
        let mut r = InstallRecord::default();
        for d in discs { r.add_disc((*d).clone()); }
        r.set_base(base);
        r
    }

    /// QA X3: a view.tsv row naming a path outside the game folder is ignored, so nothing outside is removed
    #[test]
    fn state_rows_cannot_leave_the_game_folder() {
        let t = tmp("x3");
        let (stores, us, _) = setup(&t);
        let (view, state) = (t.join("game"), t.join("view.tsv"));
        put(&t, "outside.txt", b"keep me");
        fs::write(&state, "../outside.txt\tUS\t7\tcopy\n/etc/x\tUS\t1\tcopy\n").unwrap();
        reconcile(&rec_of(&[&us], "US"), &ids, &stores, &view, &state, Mode::Link).unwrap();
        assert_eq!(fs::read(t.join("outside.txt")).unwrap(), b"keep me");
        assert!(!fs::read_to_string(&state).unwrap().contains(".."));
        remove_tree(&t).unwrap();
    }

    #[test]
    fn single_disc_view_is_the_disc() {
        let t = tmp("single");
        let (stores, us, _) = setup(&t);
        let (view, state) = (t.join("game"), t.join("view.tsv"));
        let r = reconcile(&rec_of(&[&us], "US"), &ids, &stores, &view, &state, Mode::Link).unwrap();
        assert_eq!((r.placed, r.removed, r.kept, r.copied), (7, 0, 0, 1));   // config.pc copied
        let l = listing(&view);
        assert_eq!(l.len(), 7);
        assert!(l.contains(&("bin/bugs.exe".into(), "US exe".into())));
        // idempotent
        let r2 = reconcile(&rec_of(&[&us], "US"), &ids, &stores, &view, &state, Mode::Link).unwrap();
        assert_eq!((r2.placed, r2.removed, r2.kept), (0, 0, 7));
        remove_tree(&t).unwrap();
    }

    #[test]
    fn union_base_wins_and_switch() {
        let t = tmp("union");
        let (stores, us, eu) = setup(&t);
        let (view, state) = (t.join("game"), t.join("view.tsv"));
        reconcile(&rec_of(&[&us, &eu], "US"), &ids, &stores, &view, &state, Mode::Link).unwrap();
        let l = listing(&view);
        assert!(l.contains(&("bin/bugs.exe".into(), "US exe".into())) && l.contains(&("speeches/speech02.xa".into(), "de".into())));
        assert!(l.contains(&("speeches/speech00.xa".into(), "en".into())), "base wins on a shared path");
        assert_eq!(l.len(), 9);
        reconcile(&rec_of(&[&us, &eu], "EU"), &ids, &stores, &view, &state, Mode::Link).unwrap();
        let l = listing(&view);
        assert!(l.contains(&("bin/bugs.exe".into(), "EU exe!".into())) && l.contains(&("bin/config.pc".into(), "EU config 00".into())));
        assert!(l.contains(&("ScrnBgEn.bmp".into(), "bg".into())) && l.contains(&("speeches/speech03.xa".into(), "es".into())));
        remove_tree(&t).unwrap();
    }

    #[test]
    fn import_order_does_not_matter_for_the_same_base() {
        // US then EU then switch to EU == EU then US (EU base)
        let t = tmp("order");
        let (stores, us, eu) = setup(&t);
        let (v1, v2) = (t.join("g1"), t.join("g2"));
        reconcile(&rec_of(&[&us, &eu], "US"), &ids, &stores, &v1, &t.join("s1"), Mode::Link).unwrap();
        reconcile(&rec_of(&[&us, &eu], "EU"), &ids, &stores, &v1, &t.join("s1"), Mode::Link).unwrap();
        reconcile(&rec_of(&[&eu, &us], "EU"), &ids, &stores, &v2, &t.join("s2"), Mode::Copy).unwrap();
        assert_eq!(listing(&v1), listing(&v2));
        remove_tree(&t).unwrap();
    }

    #[test]
    fn removal_round_trip_and_unrecorded_files_survive() {
        let t = tmp("remove");
        let (stores, us, eu) = setup(&t);
        let (view, state) = (t.join("game"), t.join("view.tsv"));
        reconcile(&rec_of(&[&us], "US"), &ids, &stores, &view, &state, Mode::Link).unwrap();
        let single = listing(&view);
        put(&view, "bze/language.bze", b"converter output");
        put(&view, "ps1sound/x.vag", b"ps1");
        reconcile(&rec_of(&[&us, &eu], "US"), &ids, &stores, &view, &state, Mode::Link).unwrap();
        reconcile(&rec_of(&[&us, &eu], "EU"), &ids, &stores, &view, &state, Mode::Link).unwrap();
        reconcile(&rec_of(&[&us, &eu], "US"), &ids, &stores, &view, &state, Mode::Link).unwrap();
        let r = reconcile(&rec_of(&[&us], "US"), &ids, &stores, &view, &state, Mode::Link).unwrap();
        assert_eq!(r.removed, 2);   // speech02, speech04
        let mut l = listing(&view);
        l.retain(|(p, _)| p != "bze/language.bze" && p != "ps1sound/x.vag");
        assert_eq!(l, single, "removing the non-base disc restores the single-disc view");
        assert!(view.join("bze/language.bze").is_file() && view.join("ps1sound/x.vag").is_file());
        remove_tree(&t).unwrap();
    }

    #[test]
    fn a_write_to_a_copied_view_file_leaves_the_store() {
        let t = tmp("write");
        let (stores, us, _) = setup(&t);
        let (view, state) = (t.join("game"), t.join("view.tsv"));
        reconcile(&rec_of(&[&us], "US"), &ids, &stores, &view, &state, Mode::Link).unwrap();
        fs::write(view.join("bin/config.pc"), b"edited by a tool").unwrap();
        assert_eq!(fs::read(stores.join("us16/bin/config.pc")).unwrap(), b"US config 0");
        assert!(fs::metadata(stores.join("us16/bin/bugs.exe")).unwrap().permissions().readonly(), "store files read-only");
        remove_tree(&t).unwrap();
    }

    #[test]
    fn interrupted_reconcile_resumes() {
        let t = tmp("resume");
        let (stores, us, eu) = setup(&t);
        let (view, state) = (t.join("game"), t.join("view.tsv"));
        reconcile(&rec_of(&[&us, &eu], "US"), &ids, &stores, &view, &state, Mode::Link).unwrap();
        // a switch to EU that stopped after its intent and one removal: state without the touched paths, exe gone
        let target = rec_of(&[&us, &eu], "EU");
        let keep: Vec<_> = load_state(&state).into_values().filter(|(p, ..)| !p.ends_with(".exe") && !p.ends_with(".bze")).collect();
        save_state(&state, &keep).unwrap();
        make_writable(&view.join("bin/bugs.exe"));
        fs::remove_file(view.join("bin/bugs.exe")).unwrap();
        reconcile(&target, &ids, &stores, &view, &state, Mode::Link).unwrap();
        let (v2, s2) = (t.join("fresh"), t.join("fresh.tsv"));
        reconcile(&target, &ids, &stores, &v2, &s2, Mode::Copy).unwrap();
        assert_eq!(listing(&view), listing(&v2));
        remove_tree(&t).unwrap();
    }

    #[test]
    fn a_damaged_view_file_is_replaced() {
        let t = tmp("damaged");
        let (stores, us, _) = setup(&t);
        let (view, state) = (t.join("game"), t.join("view.tsv"));
        reconcile(&rec_of(&[&us], "US"), &ids, &stores, &view, &state, Mode::Copy).unwrap();
        fs::write(view.join("bze/title.bze"), b"short").unwrap();
        let r = reconcile(&rec_of(&[&us], "US"), &ids, &stores, &view, &state, Mode::Copy).unwrap();
        assert_eq!(r.placed, 1);
        assert_eq!(fs::read(view.join("bze/title.bze")).unwrap(), b"US title");
        remove_tree(&t).unwrap();
    }

    #[test]
    fn incomplete_store_changes_nothing() {
        let t = tmp("incomplete");
        let (stores, us, eu) = setup(&t);
        let (view, state) = (t.join("game"), t.join("view.tsv"));
        reconcile(&rec_of(&[&us], "US"), &ids, &stores, &view, &state, Mode::Link).unwrap();
        let before = listing(&view);
        let p = stores.join("eu10/speeches/speech02.xa");
        make_writable(&p);
        fs::remove_file(&p).unwrap();
        assert!(reconcile(&rec_of(&[&us, &eu], "US"), &ids, &stores, &view, &state, Mode::Link).unwrap_err().contains("incomplete"));
        assert_eq!(listing(&view), before);
        remove_tree(&t).unwrap();
    }

    #[test]
    fn migrate_moves_only_verified_disc_files() {
        let t = tmp("migrate");
        let (stores, us, _) = setup(&t);
        // an old install: the disc's files in the view folder, plus a converter file
        let view = t.join("game");
        for f in &us.files { fs::create_dir_all(view.join(&f.path).parent().unwrap()).unwrap(); fs::copy(stores.join("us16").join(&f.path), view.join(&f.path)).unwrap(); make_writable(&view.join(&f.path)); }
        put(&view, "bze/language.bze", b"converter output");
        let fresh = t.join("discs2");
        migrate(&us, "us16", &fresh, &view).unwrap();
        assert!(crate::installrec::store_present(&us, &store_dir(&fresh, "us16")));
        assert_eq!(listing(&view), vec![("bze/language.bze".to_string(), "converter output".to_string())]);
        reconcile(&rec_of(&[&us], "US"), &ids, &fresh, &view, &t.join("view.tsv"), Mode::Link).unwrap();
        assert_eq!(listing(&view).len(), 8);
        // a damaged file stops the migration and names it
        let (v3, s3) = (t.join("game3"), t.join("discs3"));
        for f in &us.files { fs::create_dir_all(v3.join(&f.path).parent().unwrap()).unwrap(); fs::copy(stores.join("us16").join(&f.path), v3.join(&f.path)).unwrap(); make_writable(&v3.join(&f.path)); }
        fs::write(v3.join("bze/title.bze"), b"US titlX").unwrap();
        assert!(migrate(&us, "us16", &s3, &v3).unwrap_err().starts_with("bze/title.bze"));
        assert!(!store_dir(&s3, "us16").exists());
        remove_tree(&t).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_removal_keeps_its_rows_and_finishes_later() {
        use std::os::unix::fs::PermissionsExt;
        let t = tmp("pending");
        let (stores, us, eu) = setup(&t);
        let (view, state) = (t.join("game"), t.join("view.tsv"));
        reconcile(&rec_of(&[&us], "US"), &ids, &stores, &view, &state, Mode::Link).unwrap();
        let single = listing(&view);
        reconcile(&rec_of(&[&us, &eu], "US"), &ids, &stores, &view, &state, Mode::Link).unwrap();
        // removing the EU disc stops at its first removal (a read-only folder): the run is interrupted after its intent
        let sp = view.join("speeches");
        fs::set_permissions(&sp, fs::Permissions::from_mode(0o555)).unwrap();
        assert!(reconcile(&rec_of(&[&us], "US"), &ids, &stores, &view, &state, Mode::Link).is_err());
        fs::set_permissions(&sp, fs::Permissions::from_mode(0o755)).unwrap();
        let rows = load_state(&state);
        assert!(rows.contains_key("speeches/speech02.xa") && rows.contains_key("speeches/speech04.xa"), "pending removals kept");
        // the record no longer names the EU disc, yet the next run still removes its files
        reconcile(&rec_of(&[&us], "US"), &ids, &stores, &view, &state, Mode::Link).unwrap();
        assert_eq!(listing(&view), single);
        remove_tree(&t).unwrap();
    }

    #[test]
    fn a_reimport_renews_the_discs_files() {
        let t = tmp("reimport");
        let (stores, us, _) = setup(&t);
        let (view, state) = (t.join("game"), t.join("view.tsv"));
        reconcile(&rec_of(&[&us], "US"), &ids, &stores, &view, &state, Mode::Copy).unwrap();
        fs::write(view.join("bze/title.bze"), b"US titlX").unwrap();   // same size, damaged
        let r = reconcile(&rec_of(&[&us], "US"), &ids, &stores, &view, &state, Mode::Copy).unwrap();
        assert_eq!(r.placed, 0, "a plain start checks sizes only");
        forget_disc(&state, "US").unwrap();
        let r = reconcile(&rec_of(&[&us], "US"), &ids, &stores, &view, &state, Mode::Copy).unwrap();
        assert_eq!(r.placed, 7);
        assert_eq!(fs::read(view.join("bze/title.bze")).unwrap(), b"US title");
        remove_tree(&t).unwrap();
    }

    #[test]
    fn a_complete_copy_view_needs_no_space() {
        // copy mode, nothing to place: the free-space check counts only what is copied (review 2026-12-01)
        let t = tmp("nospace");
        let (stores, us, _) = setup(&t);
        let (view, state) = (t.join("game"), t.join("view.tsv"));
        reconcile(&rec_of(&[&us], "US"), &ids, &stores, &view, &state, Mode::Copy).unwrap();
        let r = reconcile(&rec_of(&[&us], "US"), &ids, &stores, &view, &state, Mode::Copy).unwrap();
        assert_eq!((r.placed, r.removed, r.kept), (0, 0, 7));
        remove_tree(&t).unwrap();
    }

    #[test]
    fn free_space_is_known_here() {
        assert!(free_bytes(&std::env::temp_dir().join("no/such/dir")).unwrap_or(0) > 0);
    }
}
