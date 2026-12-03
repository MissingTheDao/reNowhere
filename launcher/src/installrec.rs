//! The install record (edition gating, eu10-gating design step 1, 2026-12-01): which PC discs are imported and the files
//! each installed, kept next to the launcher's settings (never in the game folder, never compiled in). What a disc
//! provides is available only when its record AND its files are there; the game languages offered follow from it: a
//! language needs its speech file and every loading-screen set in that language (no fallback to another language).
//! Local-model draft (spec installrec.md); parse, the language rule and the tests rewritten in review.
use std::fs;
use std::io::{self, Write};
use std::path::Path;

#[derive(Debug, Clone, PartialEq)]
pub struct RecFile { pub path: String, pub size: u64, pub fnv: u64 }
#[derive(Debug, Clone, PartialEq)]
pub struct RecDisc { pub name: String, pub files: Vec<RecFile> }
/// discs in import order; base: the disc whose code the game is built from and whose files win on shared paths
/// (None in a version-1 record: the first disc)
#[derive(Debug, Clone, PartialEq, Default)]
pub struct InstallRecord { pub discs: Vec<RecDisc>, pub base: Option<String> }

/// the game's language index (config.pc byte 8, 0x9ca828) -> its name in that language
pub const LANG_NAMES: [&str; 6] = ["English", "Français", "Deutsch", "Español", "Italiano", "Nederlands"];
const HEADER: &str = "# reNowhere install record 2";

/// a game-folder path the launcher may create or delete (QA X3, 2026-12-02): relative, '/'-separated, without empty,
/// "." or ".." parts, a root, a drive or stream colon or a backslash; rows of discs.tsv / view.tsv that are not are ignored
pub fn safe_rel(p: &str) -> bool {
    !p.is_empty() && !p.starts_with('/') && !p.contains(['\\', ':', '\0']) && p.split('/').all(|c| !c.is_empty() && c != "." && c != "..")
}

impl InstallRecord {
    pub fn parse(text: &str) -> InstallRecord {
        let mut r = InstallRecord::default();
        for line in text.lines() {
            if line.is_empty() || line.starts_with('#') { continue; }
            match line.split('\t').collect::<Vec<_>>().as_slice() {
                ["base", name] => r.base = Some(name.to_string()),
                ["disc", name] => r.discs.push(RecDisc { name: name.to_string(), files: Vec::new() }),
                ["file", path, size, fnv] if safe_rel(path) => {
                    if let (Ok(size), Ok(fnv), Some(d)) = (size.parse::<u64>(), u64::from_str_radix(fnv, 16), r.discs.last_mut()) {
                        d.files.push(RecFile { path: path.to_string(), size, fnv });
                    }
                }
                _ => {}
            }
        }
        r
    }

    pub fn to_text(&self) -> String {
        let mut s = format!("{HEADER}\n");
        if let Some(b) = &self.base { s += &format!("base\t{b}\n"); }
        for d in &self.discs {
            s += &format!("disc\t{}\n", d.name);
            for f in &d.files { s += &format!("file\t{}\t{}\t{:016x}\n", f.path, f.size, f.fnv); }
        }
        s
    }

    /// None: no record (a missing or unreadable file, or no disc in it)
    pub fn load(p: &Path) -> Option<InstallRecord> {
        Some(InstallRecord::parse(&fs::read_to_string(p).ok()?)).filter(|r| !r.discs.is_empty())
    }

    pub fn save(&self, p: &Path) -> io::Result<()> {
        if let Some(d) = p.parent() { fs::create_dir_all(d)?; }
        let tmp = p.with_file_name(format!("{}.tmp", p.file_name().unwrap_or_default().to_string_lossy()));
        fs::File::create(&tmp)?.write_all(self.to_text().as_bytes())?;
        fs::rename(tmp, p)
    }

    /// an imported disc: replaces the record of the same disc (re-import) in its place, else is added last; the first
    /// disc of an install becomes the base
    pub fn add_disc(&mut self, d: RecDisc) {
        if self.base.is_none() && self.discs.is_empty() { self.base = Some(d.name.clone()); }
        match self.discs.iter_mut().find(|x| x.name == d.name) { Some(x) => *x = d, None => self.discs.push(d) }
    }

    /// a removed disc (never the base: switch first)
    pub fn remove_disc(&mut self, name: &str) -> bool {
        if self.base_disc().map(|b| b.name.as_str()) == Some(name) { return false; }
        let n = self.discs.len();
        self.discs.retain(|d| d.name != name);
        self.discs.len() != n
    }

    pub fn set_base(&mut self, name: &str) -> bool {
        if !self.discs.iter().any(|d| d.name == name) { return false; }
        self.base = Some(name.to_string());
        true
    }

    /// the base disc (the record's base line, else the first disc)
    pub fn base_disc(&self) -> Option<&RecDisc> {
        self.base.as_ref().and_then(|b| self.discs.iter().find(|d| &d.name == b)).or(self.discs.first())
    }

    /// the game folder's files: every file of the base disc, then the paths the base lacks from the other discs in
    /// import order (ASCII case-insensitive paths); each with the disc it comes from
    pub fn view(&self) -> Vec<(&RecDisc, &RecFile)> {
        let mut out: Vec<(&RecDisc, &RecFile)> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let order = self.base_disc().into_iter().chain(self.discs.iter().filter(|d| Some(*d) != self.base_disc()));
        for d in order {
            for f in &d.files {
                if seen.insert(f.path.to_ascii_lowercase()) { out.push((d, f)); }
            }
        }
        out
    }

    /// a file of the game folder by its path (ASCII case-insensitive): the base's, else the first other disc's
    pub fn file(&self, path: &str) -> Option<&RecFile> {
        let order = self.base_disc().into_iter().chain(self.discs.iter().filter(|d| Some(*d) != self.base_disc()));
        order.flat_map(|d| d.files.iter()).find(|f| f.path.eq_ignore_ascii_case(path))
    }

    /// every path any recorded disc installed (the paths the launcher manages in the game folder)
    pub fn managed(&self, path: &str) -> bool { self.discs.iter().flat_map(|d| d.files.iter()).any(|f| f.path.eq_ignore_ascii_case(path)) }
}

impl RecDisc {
    pub fn from_disc(d: &crate::manifest::Disc) -> RecDisc {
        RecDisc { name: d.name.to_string(), files: d.files.iter().map(|f| RecFile { path: f.path.to_string(), size: f.size, fnv: f.fnv }).collect() }
    }
}

fn present(root: &Path, f: &RecFile) -> bool { fs::metadata(root.join(&f.path)).map(|m| m.is_file() && m.len() == f.size).unwrap_or(false) }

/// every file of the game folder's view exists under root with its recorded size (no hashing)
pub fn files_present(rec: &InstallRecord, root: &Path) -> bool {
    rec.view().into_iter().all(|(_, f)| present(root, f))
}

/// every file of one disc exists in its store folder with its recorded size
pub fn store_present(d: &RecDisc, store: &Path) -> bool { d.files.iter().all(|f| present(store, f)) }

/// the languages (0..=5, ascending) the game may offer: speeches/speechNN.xa and, for every loading-screen set (a
/// recorded "<base>_0.bze"), "<base>_N.bze" are recorded and present with their recorded sizes
pub fn offered_languages(rec: &InstallRecord, root: &Path) -> Vec<u8> {
    let counts = |p: &str| rec.file(p).is_some_and(|f| present(root, f));
    let sets: Vec<&str> = rec.view().into_iter().map(|(_, f)| f)
        .filter(|f| f.path.len() > 6 && f.path.is_char_boundary(f.path.len() - 6) && f.path[f.path.len() - 6..].eq_ignore_ascii_case("_0.bze"))
        .map(|f| &f.path[..f.path.len() - 6]).collect();
    (0..=5u8).filter(|n| !sets.is_empty() && counts(&format!("speeches/speech{n:02}.xa"))
        && sets.iter().all(|b| counts(&format!("{b}_{n}.bze")))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("renowhere-installrec-{}-{}", std::process::id(), name));
        let _ = fs::remove_dir_all(&d);
        d
    }
    /// a one-disc record of these paths, sizes 1, 2, 3, ...
    fn rec(paths: &[String]) -> InstallRecord {
        InstallRecord { discs: vec![RecDisc { name: "Test".into(), files: paths.iter().enumerate()
            .map(|(i, p)| RecFile { path: p.clone(), size: i as u64 + 1, fnv: i as u64 }).collect() }], base: None }
    }
    fn make(root: &Path, r: &InstallRecord) {
        for f in r.discs.iter().flat_map(|d| d.files.iter()) {
            let p = root.join(&f.path);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, vec![0u8; f.size as usize]).unwrap();
        }
    }
    fn files(langs: &[u8]) -> Vec<String> {
        let mut v: Vec<String> = langs.iter().map(|n| format!("speeches/speech{n:02}.xa")).collect();
        for b in ["bze/L_A", "bze/L_B"] { v.extend(langs.iter().map(|n| format!("{b}_{n}.bze"))); }
        v.push("bze/LB04_8.bze".into());
        v
    }
    fn installed(name: &str, langs: &[u8]) -> (PathBuf, InstallRecord) {
        let (d, r) = (dir(name), rec(&files(langs)));
        make(&d, &r);
        (d, r)
    }

    #[test]
    fn roundtrip() {
        let mut r = rec(&["bin/bugs.exe".into(), "a/b.dat".into()]);
        r.discs.push(RecDisc { name: "Second".into(), files: vec![RecFile { path: "c.xa".into(), size: 7, fnv: 0xfedc_ba98_7654_3210 }] });
        assert!(r.to_text().starts_with("# reNowhere install record 2\n"));
        r.base = Some("Second".into());
        assert_eq!(InstallRecord::parse(&r.to_text()), r);
        assert_eq!(InstallRecord::parse(&r.to_text()), r);
    }

    /// QA X3: rows with unsafe paths are dropped
    #[test]
    fn parse_drops_unsafe_paths() {
        let t = "disc\tD\nfile\t../../x\t1\t01\nfile\t/etc/passwd\t1\t01\nfile\tC:\\\\x\t1\t01\nfile\ta/./b\t1\t01\nfile\ta//b\t1\t01\nfile\tbin/ok.dat\t2\t02\n";
        let r = InstallRecord::parse(t);
        assert_eq!(r.discs[0].files, vec![RecFile { path: "bin/ok.dat".into(), size: 2, fnv: 2 }]);
        for ok in ["bin/bugs.exe", "bze/L_A_0.bze", "a"] { assert!(safe_rel(ok), "{ok}"); }
        for bad in ["", "..", "a/../b", "/a", "a\\b", "c:x", "a/", "./a"] { assert!(!safe_rel(bad), "{bad}"); }
    }

    #[test]
    fn parse_ignores_malformed() {
        let r = InstallRecord::parse("file\torphan\t1\t00\n\ndisc\tD\nfile\ta\t1\nfile\tb\tx\t00\nfile\tc\t3\t0000000000000003\n# c\n");
        assert_eq!(r, InstallRecord { discs: vec![RecDisc { name: "D".into(), files: vec![RecFile { path: "c".into(), size: 3, fnv: 3 }] }], base: None });
    }

    #[test]
    fn us_like() {
        let (d, r) = installed("us", &[0, 1, 3]);
        assert_eq!(offered_languages(&r, &d), [0, 1, 3]);
        assert!(files_present(&r, &d));
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn eu_like() {
        let (d, r) = installed("eu", &[0, 1, 2, 3, 4, 5]);
        assert_eq!(offered_languages(&r, &d), [0, 1, 2, 3, 4, 5]);
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn missing_speech_hides_the_language() {
        let (d, r) = installed("nospeech", &[0, 1, 2, 3, 4, 5]);
        fs::remove_file(d.join("speeches/speech02.xa")).unwrap();
        assert_eq!(offered_languages(&r, &d), [0, 1, 3, 4, 5]);
        assert!(!files_present(&r, &d));
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn missing_loading_screen_hides_the_language() {
        let (d, r) = installed("noscreen", &[0, 1, 2, 3, 4, 5]);
        fs::remove_file(d.join("bze/L_B_4.bze")).unwrap();
        assert_eq!(offered_languages(&r, &d), [0, 1, 2, 3, 5]);
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn unrecorded_file_does_not_count() {
        // a speech file on disk that no imported disc installed (e.g. copied in by hand) does not offer the language
        let (d, r) = installed("unrecorded", &[0, 1, 3]);
        fs::write(d.join("speeches/speech02.xa"), b"x").unwrap();
        for b in ["bze/L_A", "bze/L_B"] { fs::write(d.join(format!("{b}_2.bze")), b"x").unwrap(); }
        assert_eq!(offered_languages(&r, &d), [0, 1, 3]);
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn wrong_size() {
        let (d, r) = installed("size", &[0, 1, 2, 3, 4, 5]);
        let f = r.file("speeches/speech05.xa").unwrap();
        fs::write(d.join(&f.path), vec![0u8; f.size as usize + 1]).unwrap();
        assert_eq!(offered_languages(&r, &d), [0, 1, 2, 3, 4]);
        assert!(!files_present(&r, &d));
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn no_sets_no_languages() {
        let (d, r) = (dir("nosets"), rec(&["speeches/speech00.xa".into(), "speeches/speech01.xa".into()]));
        make(&d, &r);
        assert_eq!(offered_languages(&r, &d), Vec::<u8>::new());
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn case_insensitive_paths() {
        let r = rec(&["Speeches/Speech01.XA".into()]);
        assert_eq!(r.file("speeches/speech01.xa").map(|f| f.size), Some(1));
    }

    #[test]
    fn from_disc_keeps_the_manifest() {
        for disc in crate::manifest::DISCS {
            let d = RecDisc::from_disc(disc);
            assert_eq!(d.files.len(), disc.files.len());
            assert!(d.files.iter().zip(disc.files).all(|(a, b)| a.path == b.path && a.size == b.size && a.fnv == b.fnv));
        }
    }

    #[test]
    fn the_real_discs_offer_their_languages() {
        // US PC disc: speech 00/01/03 and 28 loading-screen sets _0/_1/_3; Europe: all six (manifest only, no files)
        let langs = |i: usize| -> Vec<u8> {
            let r = InstallRecord { discs: vec![RecDisc::from_disc(&crate::manifest::DISCS[i])], base: None };
            (0..=5u8).filter(|n| r.file(&format!("speeches/speech{n:02}.xa")).is_some()).collect()
        };
        assert_eq!(langs(0), [0, 1, 3]);
        assert_eq!(langs(1), [0, 1, 2, 3, 4, 5]);
    }

    fn disc(name: &str, files: &[(&str, u64)]) -> RecDisc {
        RecDisc { name: name.into(), files: files.iter().map(|(p, n)| RecFile { path: p.to_string(), size: *n, fnv: *n }).collect() }
    }

    #[test]
    fn version_1_record_has_its_first_disc_as_base() {
        let r = InstallRecord::parse("# reNowhere install record 1\ndisc\tUS\nfile\ta\t1\t01\ndisc\tEU\nfile\ta\t2\t02\n");
        assert_eq!(r.base, None);
        assert_eq!(r.base_disc().unwrap().name, "US");
        assert_eq!(r.file("A").unwrap().size, 1);
    }

    #[test]
    fn view_base_first_then_import_order() {
        let mut r = InstallRecord::default();
        r.add_disc(disc("US", &[("bin/bugs.exe", 10), ("ScrnBgEn.bmp", 11), ("bze/t_0.bze", 12)]));
        r.add_disc(disc("EU", &[("bin/BUGS.EXE", 20), ("speeches/speech02.xa", 21), ("bze/t_0.bze", 22)]));
        assert_eq!(r.base.as_deref(), Some("US"));
        let v: Vec<(String, u64)> = r.view().iter().map(|(d, f)| (d.name.clone(), f.size)).collect();
        assert_eq!(v, [("US".into(), 10), ("US".into(), 11), ("US".into(), 12), ("EU".into(), 21)]);
        assert_eq!(r.file("bin/bugs.exe").unwrap().size, 10);
        assert!(r.set_base("EU"));
        let v: Vec<(String, u64)> = r.view().iter().map(|(d, f)| (d.name.clone(), f.size)).collect();
        assert_eq!(v, [("EU".into(), 20), ("EU".into(), 21), ("EU".into(), 22), ("US".into(), 11)]);
        assert!(!r.remove_disc("EU"), "the base is not removed");
        assert!(r.remove_disc("US"));
        assert_eq!(r.view().len(), 3);
        assert!(!r.set_base("US"));
    }

    #[test]
    fn readd_replaces_in_place() {
        let mut r = InstallRecord::default();
        r.add_disc(disc("US", &[("a", 1)]));
        r.add_disc(disc("EU", &[("b", 2)]));
        r.add_disc(disc("US", &[("a", 3)]));
        assert_eq!(r.discs.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(), ["US", "EU"]);
        assert_eq!(r.file("a").unwrap().size, 3);
    }

    #[test]
    fn save_load() {
        let d = dir("save");
        let p = d.join("discs.tsv");
        let r = rec(&files(&[0, 1, 3]));
        r.save(&p).unwrap();
        assert_eq!(InstallRecord::load(&p), Some(r));
        assert_eq!(InstallRecord::load(&d.join("missing.tsv")), None);
        fs::remove_dir_all(d).unwrap();
    }
}
