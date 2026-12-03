//! Import step for the player's own PS1 disc ("PS1 sounds"): every PS1 level pack whose PC pack is installed becomes
//! the PC pack with the PS1 sound tables and samples (formats::ps1transplant), written to <game>/ps1sound. The PC files
//! are never written; nothing PS1-derived is shipped. Model-drafted from tools/ai_specs/ps1import_rs.md (local model);
//! review fixes by Claude: PC pack and output names, no panic on folders, a failed pack is recorded (not fatal),
//! the image opened once and read mutably.
use std::fs;
use std::io::Write;
use std::path::PathBuf;

use crate::iso::{Iso, IsoEntry};
use crate::setup::{Paths, Shared, Source};

/// the folder for converted packs: <game root>/ps1sound
pub fn out_dir(paths: &Paths) -> PathBuf { paths.game_root().join("ps1sound") }

/// a PS1 Bugs Bunny: Lost in Time disc image (EU SLES_017.26 or USA SLUS_008.38)
pub fn is_ps1_disc(src: &Source) -> bool {
    let Source::Iso(path) = src else { return false };
    Iso::open(path).is_ok_and(|iso| iso.find("SYSTEM.CNF").is_some() && (iso.find("SLES_017.26").is_some() || iso.find("SLUS_008.38").is_some()))
}

fn fail(p: &Shared, m: String) { if let Ok(mut g) = p.lock() { g.error = Some(m); g.finished = true; } }

/// worker thread body (see the spec): converts, writes <out_dir>/<PC pack name in lowercase> and import.txt
pub fn import(src: Source, paths: &Paths, p: Shared) {
    let Source::Iso(path) = src else { return fail(&p, "Choose the PS1 disc image (.bin/.cue or .iso).".into()) };
    let mut iso = match Iso::open(&path) { Ok(i) => i, Err(e) => return fail(&p, format!("Could not read {}: {e}", path.display())) };
    let dir = out_dir(paths);
    if let Err(e) = fs::create_dir_all(&dir) { return fail(&p, format!("Cannot create {}: {e}", dir.display())); }
    let bze = paths.game_root().join("bze");
    let pc_names: Vec<String> = fs::read_dir(&bze).map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
    let packs: Vec<IsoEntry> = iso.entries.iter().filter(|e| !e.is_dir && e.path.to_ascii_lowercase().ends_with(".bzz"))
        .map(|e| IsoEntry { path: e.path.clone(), lba: e.lba, size: e.size, is_dir: false }).collect();
    if let Ok(mut g) = p.lock() { g.total = packs.len() as u64; g.done = 0; }
    let (mut lines, mut written) = (Vec::new(), 0usize);
    for e in &packs {
        if let Ok(mut g) = p.lock() { g.file = e.path.clone(); }
        let stem = e.path.rsplit('/').next().unwrap_or(&e.path);
        let stem = &stem[..stem.len() - 4];
        let pc = pc_names.iter().find(|n| n.len() == stem.len() + 4 && n[..stem.len()].eq_ignore_ascii_case(stem) && n.to_ascii_lowercase().ends_with(".bze"));
        if let Some(pc) = pc {
            let mut ps1 = Vec::with_capacity(e.size as usize);
            let r = iso.copy_to(e, &mut ps1, &mut |_| {}).map_err(|x| x.to_string())
                .and_then(|_| fs::read(bze.join(pc)).map_err(|x| x.to_string()))
                .and_then(|pcd| formats::ps1transplant::transplant(&pcd, &ps1).map_err(|x| format!("{x:?}")));
            match r {
                Ok(Some((out, rep))) => {
                    let name = pc.to_lowercase();
                    let (dest, part) = (dir.join(&name), dir.join(format!("{name}.part")));
                    match fs::write(&part, &out).and_then(|_| fs::rename(&part, &dest)) {
                        Ok(()) => { lines.push(format!("{name} {} {} {}", rep.ps1_slots, rep.pc_kept, rep.voice)); written += 1; }
                        Err(x) => lines.push(format!("error {name} {x}")),
                    }
                }
                Ok(None) => {}
                Err(x) => lines.push(format!("error {} {x}", e.path)),
            }
        }
        if let Ok(mut g) = p.lock() { g.done += 1; }
    }
    import_speech(&mut iso, paths, &mut lines);
    import_language_screen(&mut iso, paths, &mut lines);
    let _ = fs::File::create(dir.join("import.txt")).and_then(|mut f| lines.iter().try_for_each(|l| writeln!(f, "{l}")));
    if written == 0 { return fail(&p, "No level of this PS1 disc matched the installed PC game.".into()); }
    if let Ok(mut g) = p.lock() { g.finished = true; }
}

/// the PS1's language screen (level 2, LEVEL1/LANGUAGE.BZZ) as a PC pack in <game>/ps1lang/language.bze
/// (formats::bzz2bze; the PC exe still has level 2 and its code, only the file is on no PC disc)
fn import_language_screen(iso: &mut Iso, paths: &Paths, lines: &mut Vec<String>) {
    let Some(e) = iso.find("LEVEL1/LANGUAGE.BZZ").map(|e| IsoEntry { path: e.path.clone(), lba: e.lba, size: e.size, is_dir: false }) else { return };
    let mut b = Vec::with_capacity(e.size as usize);
    if let Err(x) = iso.copy_to(&e, &mut b, &mut |_| {}) { lines.push(format!("error language screen {x}")); return; }
    let dir = paths.game_root().join("ps1lang");
    let r = formats::bzz2bze::convert(&b).map_err(|x| format!("{x:?}"))
        .and_then(|(out, rep)| fs::create_dir_all(&dir).and_then(|_| fs::write(dir.join("language.bze.part"), &out))
            .and_then(|_| fs::rename(dir.join("language.bze.part"), dir.join("language.bze"))).map(|_| rep.warnings.len()).map_err(|x| x.to_string()));
    match r { Ok(w) => lines.push(format!("language screen ({w} warnings)")), Err(x) => lines.push(format!("error language screen {x}")) }
}

/// the discs and languages whose speech is taken (2026-11-30): only the USA disc - its NTSC speech has the PC's timing,
/// while the EU disc's is stretched 1.2x for PAL (60/50 Hz) and the cutscene timers would cut it. All 64 clips of its
/// six languages (channels 0-5, the PC's language numbers) were checked to be the PC's lines (transcripts and loudness
/// envelopes) and none is longer than the PC clip; clip index 32 differs (the PS1 cuts it short) and is left empty,
/// so the game plays the PC clip there.
const SPEECH_CHECKED: &[(&str, &[u8])] = &[("SLUS_008.38", &[0, 1, 2, 3, 4, 5])];
const SPEECH_DIFFERS: &[usize] = &[32];

/// the PS1 speech of the checked languages as sidecars in <game>/ps1speech (formats::ps1speech): lossless XA areas
fn import_speech(iso: &mut Iso, paths: &Paths, lines: &mut Vec<String>) {
    let Some((exe_name, langs)) = SPEECH_CHECKED.iter().find(|(n, _)| iso.find(n).is_some()).copied() else { return };
    let (Some(xa), Some(exe)) = (iso.find("XA/SPEECHES.XA").map(|e| (e.lba, e.size)), iso.find(exe_name).map(|e| IsoEntry { path: e.path.clone(), lba: e.lba, size: e.size, is_dir: false })) else { return };
    if iso.raw_sector(xa.0).is_none() { lines.push("speech skipped: the image has no raw sectors (use the .bin/.cue)".into()); return; }
    let mut exe_bytes = Vec::new();
    if iso.copy_to(&exe, &mut exe_bytes, &mut |_| {}).is_err() { lines.push("error speech: exe".into()); return; }
    let t = match formats::ps1speech::find_tables(&exe_bytes, (xa.1 / 2048) as u32) { Ok(t) => t, Err(e) => { lines.push(format!("error speech: {e:?}")); return } };
    let dir = paths.game_root().join("ps1speech");
    if let Err(e) = fs::create_dir_all(&dir) { lines.push(format!("error speech: {e}")); return; }
    for &lang in langs {
        let mut read = |n: u32| iso.raw_sector(xa.0 + n);
        match formats::ps1speech::extract(&t, lang, &mut read) {
            Ok(mut side) => {
                for &k in SPEECH_DIFFERS { let at = 12 + 8 * k + 4; side[at..at + 4].copy_from_slice(&0u32.to_le_bytes()); }
                let (dest, part) = (dir.join(format!("speech{lang:02}.rnxa")), dir.join(format!("speech{lang:02}.rnxa.part")));
                match fs::write(&part, &side).and_then(|_| fs::rename(&part, &dest)) {
                    Ok(()) => lines.push(format!("speech{lang:02} {} bytes", side.len())),
                    Err(e) => lines.push(format!("error speech{lang:02} {e}")),
                }
            }
            Err(e) => lines.push(format!("error speech{lang:02} {e:?}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        let paths = Paths::new();
        assert!(out_dir(&paths).ends_with("ps1sound"));
        assert!(!is_ps1_disc(&Source::Folder(PathBuf::from("."))));
    }

    /// LOCAL: RENOWHERE_TEST_PS1 = the player's PS1 image, RENOWHERE_HOME = a scratch home with run/game/bze installed
    #[test]
    fn import_local_disc() {
        let Ok(img) = std::env::var("RENOWHERE_TEST_PS1") else { return };
        let src = Source::Iso(PathBuf::from(img));
        assert!(is_ps1_disc(&src));
        let paths = Paths::new();
        let p: Shared = Default::default();
        import(src, &paths, p.clone());
        let g = p.lock().unwrap();
        assert!(g.finished && g.error.is_none(), "{:?}", g.error);
        assert_eq!(g.done, g.total);
        println!("{}", fs::read_to_string(out_dir(&paths).join("import.txt")).unwrap());
    }
}
