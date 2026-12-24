//! dsmodel.rs: the DirectSound buffer rules of the port, versioned (parity runner, DM 2026-12-06). Hand-written (the local
//! model was down for more than an hour). Pure: no Mem, no host. Used by render/src/dsound.rs (the port's DirectSound) and,
//! through #[path], by the original's step-clock double (port/dstrace/src/stepclock.rs), so both sides run one rule table.
//!
//! Versions (a recording replays under the model it was made with; DirectSound is the environment, not game code):
//!   V0a  builds before 82ed99e (2026-12-03, render dsound.rs blob 9c1a78c): a one-shot ends at the next whole step
//!   V0   82ed99e .. 47d6fb6 (blob a84139b, 0.3.0 / 0.3.1): a one-shot ends at its exact audio length; GetStatus keeps
//!        DSBSTATUS_LOOPING after Stop; write cursor = play + 2 block_align; no range or control checks
//!   V1   from 47d6fb6: Wine's dsound (dlls/dsound/buffer.c + mixer.c, audited 2026-12-06):
//!        - GetStatus: PLAYING | LOOPING only while playing; a stopped buffer is 0
//!        - GetCurrentPosition: write cursor = play cursor (the game never reads the write cursor: 0x4014f0 overwrites
//!          its slot by a Lock before every read and locks with flags 0; 0x41edb0 overwrites it before every read), so the
//!          lead is 0
//!        - SetCurrentPosition: newpos >= buflen -> E_INVALIDARG, no change; else aligned down to the block
//!        - Lock: outputs zeroed first; writecursor >= buflen or writebytes > buflen -> DSERR_INVALIDPARAM; 0 bytes is fine
//!        - SetFrequency: primary or no CTRLFREQUENCY -> DSERR_CONTROLUNAVAIL; 0 = the format's rate; outside
//!          100..200000 -> DSERR_INVALIDPARAM
//!        - SetPan: outside -10000..10000 -> DSERR_INVALIDPARAM; no CTRLPAN -> DSERR_CONTROLUNAVAIL
//!        - SetVolume: outside -10000..0 -> DSERR_INVALIDPARAM (all versions); no CTRLVOLUME -> DSERR_CONTROLUNAVAIL (V1)
//! Unchanged in every version: Play (a playing buffer only takes the new flags; a stopped one starts at its position),
//! Stop (keeps the position), the end of a one-shot (stopped, position 0), the play cursor of the step clock.
//! V0a / V0 exist only outside release builds (cfg not feature "release"); tools/export_public.py checks the gate.

pub const DSERR_INVALIDPARAM: u32 = 0x8007_0057;
pub const E_INVALIDARG: u32 = 0x8007_0057;
pub const DSERR_CONTROLUNAVAIL: u32 = 0x8878_001e;
pub const CTRLFREQUENCY: u32 = 0x20;
pub const CTRLPAN: u32 = 0x40;
pub const CTRLVOLUME: u32 = 0x80;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Version {
    #[cfg(not(feature = "release"))]
    V0a,
    #[cfg(not(feature = "release"))]
    V0,
    V1,
}

impl Default for Version { fn default() -> Version { Version::V1 } }

impl Version {
    pub fn name(self) -> &'static str {
        match self {
            #[cfg(not(feature = "release"))]
            Version::V0a => "v0a",
            #[cfg(not(feature = "release"))]
            Version::V0 => "v0",
            Version::V1 => "v1",
        }
    }
    pub fn parse(s: &str) -> Option<Version> {
        match s.split_whitespace().next().unwrap_or("") {
            #[cfg(not(feature = "release"))]
            "v0a" => Some(Version::V0a),
            #[cfg(not(feature = "release"))]
            "v0" => Some(Version::V0),
            "v1" => Some(Version::V1),
            _ => None,
        }
    }
    fn v1(self) -> bool { self == Version::V1 }
    /// every version the build has (the shared tests run each)
    pub fn all() -> &'static [Version] {
        #[cfg(not(feature = "release"))]
        { &[Version::V0a, Version::V0, Version::V1] }
        #[cfg(feature = "release")]
        { &[Version::V1] }
    }
}

/// One secondary (or primary) buffer: what both sides track. `freq` 0 = the format's rate (V0 stored 0 as given).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Buf {
    pub size: u32,
    pub rate: u32,
    pub align: u32,
    pub freq: u32,
    pub caps: u32,
    pub primary: bool,
    pub playing: bool,
    pub looping: bool,
    /// the clock count (`now`) at which the current stretch of play started (Play on a stopped buffer, SetCurrentPosition)
    pub play_start: u64,
    /// the position at play_start
    pub start_pos: u32,
}

/// error-path counter (DM 2026-12-06): a V1 error return of items 2-5 in a replay is reported once per kind
#[cfg(not(feature = "release"))]
fn note_error(kind: &'static str) {
    use std::sync::Mutex;
    static SEEN: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
    let mut s = SEEN.lock().unwrap();
    if !s.contains(&kind) { s.push(kind); eprintln!("[dsmodel] error path taken (first time): {kind}"); }
}
#[cfg(feature = "release")]
fn note_error(_kind: &'static str) {}

impl Buf {
    pub fn new(size: u32, rate: u32, align: u32, caps: u32, primary: bool) -> Buf {
        Buf { size, rate, align: align.max(1), freq: rate, caps, primary, ..Default::default() }
    }
    fn eff_freq(&self) -> u32 { if self.freq != 0 { self.freq } else { self.rate } }

    /// the step clock (PLAN 'Audio timing', 2026-11-17): the cursor advances frequency * block_align / 30 bytes per step
    pub fn cursor(&self, now: u64, per: u64) -> u32 {
        if !self.playing || per == 0 { return self.start_pos; }
        let steps = now.saturating_sub(self.play_start) / per;
        let bps = self.eff_freq() as u64 * self.align as u64 / 30;
        let mut pos = self.start_pos as u64 + steps * bps;
        pos -= pos % self.align as u64;
        if self.looping { (pos % self.size.max(1) as u64) as u32 } else { pos.min(self.size as u64) as u32 }
    }

    /// whether a playing one-shot has passed its end
    pub fn ended(&self, v: Version, now: u64, per: u64) -> bool {
        if !self.playing || self.looping || per == 0 { return false; }
        let rate = self.eff_freq() as u128 * self.align as u128;
        if rate == 0 { return false; }
        match v {
            // the whole-step rule: play step + ceil((size - start) * 30 / rate)
            #[cfg(not(feature = "release"))]
            Version::V0a => {
                let steps = now.saturating_sub(self.play_start) / per;
                let need = ((self.size - self.start_pos) as u128 * 30 + rate - 1) / rate;
                steps as u128 >= need
            }
            // the exact audio length (82ed99e)
            _ => now.saturating_sub(self.play_start) as u128 * rate >= (self.size - self.start_pos) as u128 * 30 * per as u128,
        }
    }

    /// applied before every buffer method: an ended one-shot stops with its position back at 0 (Wine's mixer: mixpos 0,
    /// STOPPED). Returns whether anything changed.
    pub fn settle(&mut self, v: Version, now: u64, per: u64) -> bool {
        if self.ended(v, now, per) {
            let ch = self.playing || self.start_pos != 0;
            self.playing = false;
            self.start_pos = 0;
            ch
        } else { false }
    }

    /// GetStatus (after settle)
    pub fn status(&self, v: Version) -> u32 {
        let lp = if self.looping { 4 } else { 0 };
        if v.v1() { if self.playing { 1 | lp } else { 0 } } else { (self.playing as u32) | lp }
    }

    /// GetCurrentPosition's write cursor for play cursor `cur`
    pub fn write_cursor(&self, v: Version, cur: u32) -> u32 {
        if v.v1() { cur } else { (cur + 2 * self.align) % self.size.max(1) }
    }

    /// Play(flags) at play cursor `cur`
    pub fn play(&mut self, now: u64, cur: u32, flags: u32) {
        if !self.playing { self.start_pos = cur; self.play_start = now; }
        self.playing = true;
        self.looping = flags & 1 != 0;
    }

    /// Stop at play cursor `cur`
    pub fn stop(&mut self, cur: u32) {
        self.start_pos = cur;
        self.playing = false;
    }

    /// SetCurrentPosition
    pub fn set_pos(&mut self, v: Version, now: u64, p: u32) -> u32 {
        if v.v1() {
            if p >= self.size { note_error("SetCurrentPosition past the end"); return E_INVALIDARG; }
            self.start_pos = p - p % self.align;
        } else {
            self.start_pos = p % self.size.max(1);
        }
        self.play_start = now;
        0
    }

    /// SetFrequency
    pub fn set_freq(&mut self, v: Version, f: u32) -> u32 {
        if v.v1() {
            if self.primary || self.caps & CTRLFREQUENCY == 0 { note_error("SetFrequency without control"); return DSERR_CONTROLUNAVAIL; }
            let f = if f == 0 { self.rate } else { f };
            if !(100..=200_000).contains(&f) { note_error("SetFrequency out of range"); return DSERR_INVALIDPARAM; }
            self.freq = f;
        } else {
            self.freq = f;
        }
        0
    }

    /// SetPan: Ok(()) when the pan is taken
    pub fn check_pan(&self, v: Version, pan: i32) -> u32 {
        if v.v1() {
            if !(-10_000..=10_000).contains(&pan) { note_error("SetPan out of range"); return DSERR_INVALIDPARAM; }
            if self.caps & CTRLPAN == 0 { note_error("SetPan without control"); return DSERR_CONTROLUNAVAIL; }
        }
        0
    }

    /// SetVolume: 0 when the volume is taken
    pub fn check_volume(&self, v: Version, vol: i32) -> u32 {
        if !(-10_000..=0).contains(&vol) { return DSERR_INVALIDPARAM; }
        if v.v1() && self.caps & CTRLVOLUME == 0 { note_error("SetVolume without control"); return DSERR_CONTROLUNAVAIL; }
        0
    }

    /// Lock: Ok((offset, bytes1, bytes2)) or Err(hr). `zero_outputs` tells the caller to clear the four outputs before
    /// returning (V1, as Wine, also on errors after the pointer check).
    pub fn lock(&self, v: Version, cur: u32, off: u32, bytes: u32, flags: u32) -> (Result<(u32, u32, u32), u32>, bool) {
        if v.v1() {
            let o = if flags & 1 != 0 { self.write_cursor(v, cur) } else { off };
            let bytes = if flags & 2 != 0 { self.size } else { bytes };
            if o >= self.size { note_error("Lock offset past the end"); return (Err(DSERR_INVALIDPARAM), true); }
            if bytes > self.size { note_error("Lock larger than the buffer"); return (Err(DSERR_INVALIDPARAM), true); }
            let n1 = bytes.min(self.size - o);
            (Ok((o, n1, bytes - n1)), true)
        } else {
            let (mut o, mut b) = (off, bytes);
            if flags & 2 != 0 { o = 0; b = self.size; }
            if flags & 1 != 0 { o = (cur + 2 * self.align) % self.size.max(1); }
            // DirectSound refuses a lock larger than the buffer (fix 2026-11-24, the refill's negative size)
            if b > self.size || b == 0 { return (Err(DSERR_INVALIDPARAM), false); }
            o %= self.size;
            let n1 = b.min(self.size - o);
            (Ok((o, n1, b - n1)), false)
        }
    }
}

/// The recording's model (DM 2026-12-06): `ds_model=<v>` in its meta, else the port build in its `port=` line looked up
/// in tools/dsmodel_versions.tsv (commit -> version; the first listed commit of the line that the table knows decides).
/// None when neither gives one (the caller refuses to replay).
pub fn version_for_meta(meta: &str, table: &str) -> Option<Version> {
    for l in meta.lines() {
        if let Some(v) = l.trim().strip_prefix("ds_model=") { return Version::parse(v); }
    }
    let port = meta.lines().find_map(|l| l.trim().strip_prefix("port=").map(|s| s.to_string()))?;
    let rows: Vec<(String, String)> = table.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .filter_map(|l| { let mut c = l.split_whitespace(); Some((c.next()?.to_string(), c.next()?.to_string())) }).collect();
    for tok in port.split(|c: char| !c.is_ascii_hexdigit()).filter(|t| t.len() >= 7) {
        if let Some((_, v)) = rows.iter().find(|(c, _)| c.starts_with(tok) || tok.starts_with(c.as_str())) { return Version::parse(v); }
    }
    None
}

/// tools/dsmodel_versions.tsv (the port and the original's double read the same table). Parity/replay provenance only, read
/// at run time from the source tree the binary was built in, not compiled in (2026-12-07: the compiled-in table broke every build
/// from the exported tree, which does not hold the file; diagnostic packages build without sim/release too). A build without
/// that tree (a player's or a diagnostic package) has no table: a replay then needs the recording's own .dsmodel / ds_model=.
/// A release build never replays (PADPLAY is a diagnostic switch it drops) and reads nothing.
pub fn version_table() -> String {
    if cfg!(feature = "release") { return String::new(); }
    std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../tools/dsmodel_versions.tsv")).unwrap_or_default()
}

/// The model for a replay of `pad` (its `<stem>.meta.txt`, stem = the name before '@' / '.pad'); None if it has no meta
/// or the meta names no known build.
pub fn version_for_pad(pad: &str) -> Option<Version> {
    let p = std::path::Path::new(pad);
    let stem = p.file_name()?.to_str()?.trim_end_matches(".pad");
    let base = stem.split('@').next()?;
    let dir = p.parent()?;
    // a recording made from 2026-12-06 on carries its model in <stem>.dsmodel (written by the recorder)
    for name in [format!("{stem}.dsmodel"), format!("{base}.dsmodel")] {
        if let Ok(v) = std::fs::read_to_string(dir.join(&name)) { return Version::parse(&v); }
    }
    for name in [format!("{stem}.meta.txt"), format!("{base}.meta.txt")] {
        if let Ok(m) = std::fs::read_to_string(dir.join(&name)) { return version_for_meta(&m, &version_table()); }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[cfg(not(feature = "release"))]   // V0 / V0a (older recordings' models) do not exist in a player's build
    fn version_table_read_from_the_tree() {
        // a build in the source tree finds tools/dsmodel_versions.tsv at run time (parity replays of older recordings need it)
        let t = version_table();
        assert!(t.lines().any(|l| l.starts_with("684296d")), "the table should map 684296d");
        assert_eq!(version_for_meta("port=rc-0.3.0 684296d (0.3.0)", &t), Some(Version::V0));
    }
    // one shared test set, run under every version (DM 2026-12-06: one rule table for both sides, tested per version)
    fn b() -> Buf { Buf::new(0x1000, 44100, 4, CTRLFREQUENCY | CTRLPAN | CTRLVOLUME, false) }

    #[test]
    fn play_stop_status_cursor() {
        for &v in Version::all() {
            let mut x = b();
            assert_eq!(x.status(v), 0, "{v:?} fresh");
            x.play(0, x.cursor(0, 100), 1);
            assert_eq!(x.status(v), 5, "{v:?} looping");
            assert_eq!(x.cursor(300, 100), (3 * 5880) % 0x1000, "{v:?} cursor");
            let cur = x.cursor(300, 100);
            x.stop(cur);
            assert_eq!(x.cursor(400, 100), cur, "{v:?} stop keeps the position");
            let want_stopped = if v == Version::V1 { 0 } else { 4 };
            assert_eq!(x.status(v), want_stopped, "{v:?} stopped after a looping play");
            // Play on a stopped buffer starts at its position; on a playing one only the flags change
            x.play(400, x.cursor(400, 100), 0);
            assert_eq!((x.play_start, x.start_pos, x.looping), (400, cur, false), "{v:?} restart");
            x.play(500, x.cursor(500, 100), 1);
            assert_eq!((x.play_start, x.looping), (400, true), "{v:?} flags only");
        }
    }

    #[test]
    fn one_shot_end() {
        // 7448 bytes at 15592 Hz mono 16-bit = 7.165 steps
        for &v in Version::all() {
            let mut x = Buf::new(7448, 15592, 2, CTRLFREQUENCY, false);
            x.play(0, 0, 0);
            assert_eq!(x.status(v), 1);
            if v.name() == "v0a" {
                // the whole-step rule: ceil(7.165) = 8 steps
                assert!(!x.ended(v, 7999, 1000), "v0a before step 8");
                assert!(x.ended(v, 8000, 1000), "v0a at step 8");
            } else {
                assert!(x.ended(v, 7166, 1000), "{v:?} past the exact length");
                assert!(!x.ended(v, 7165, 1000), "{v:?} before it");
            }
            assert!(x.settle(v, 9000, 1000));
            assert_eq!((x.playing, x.start_pos, x.status(v)), (false, 0, 0), "{v:?} ended one-shot");
        }
    }

    #[test]
    fn write_cursor_and_lock() {
        for &v in Version::all() {
            let x = b();
            let w = x.write_cursor(v, 0x100);
            assert_eq!(w, if v == Version::V1 { 0x100 } else { 0x108 }, "{v:?}");
            let (r, zero) = x.lock(v, 0, 0xff0, 0x20, 0);
            assert_eq!(r, Ok((0xff0, 0x10, 0x10)), "{v:?} wrap");
            assert_eq!(zero, v == Version::V1);
            assert_eq!(x.lock(v, 0, 0, 0x1001, 0).0, Err(DSERR_INVALIDPARAM), "{v:?} too large");
            if v == Version::V1 {
                assert_eq!(x.lock(v, 0, 0x1000, 4, 0).0, Err(DSERR_INVALIDPARAM), "offset past the end");
                assert_eq!(x.lock(v, 0, 0x10, 0, 0).0, Ok((0x10, 0, 0)), "0 bytes");
            } else {
                assert_eq!(x.lock(v, 0, 0x1010, 4, 0).0, Ok((0x10, 4, 0)), "{v:?} offset wraps");
                assert_eq!(x.lock(v, 0, 0x10, 0, 0).0, Err(DSERR_INVALIDPARAM), "{v:?} 0 bytes refused");
            }
        }
    }

    #[test]
    fn set_pos_freq_pan_volume() {
        for &v in Version::all() {
            let mut x = b();
            let v1 = v == Version::V1;
            assert_eq!(x.set_pos(v, 10, 0x1003), if v1 { E_INVALIDARG } else { 0 }, "{v:?}");
            assert_eq!(x.start_pos, if v1 { 0 } else { 3 });
            assert_eq!(x.set_pos(v, 10, 0x103), 0);
            assert_eq!(x.start_pos, if v1 { 0x100 } else { 0x103 }, "{v:?} alignment");
            assert_eq!(x.set_freq(v, 0), 0);
            assert_eq!(x.cursor(0, 100), x.start_pos);
            assert_eq!(x.set_freq(v, 50), if v1 { DSERR_INVALIDPARAM } else { 0 }, "{v:?} freq range");
            assert_eq!(x.check_pan(v, 20_000), if v1 { DSERR_INVALIDPARAM } else { 0 });
            assert_eq!(x.check_volume(v, 1), DSERR_INVALIDPARAM);
            let mut y = Buf::new(0x1000, 44100, 4, 0, false);
            assert_eq!(y.set_freq(v, 22050), if v1 { DSERR_CONTROLUNAVAIL } else { 0 }, "{v:?} no control");
            assert_eq!(y.check_volume(v, -100), if v1 { DSERR_CONTROLUNAVAIL } else { 0 });
        }
    }

    #[test]
    fn version_from_meta() {
        let t = "d1e44c0\tv0a\n27e9f6c\tv0a\na0f5fdb\tv0a\n684296d\tv0\nc829370\tv0\n47d6fb6\tv1\n";
        assert_eq!(version_for_meta("x=1\nds_model=v1\nport=rc-0.3.0 684296d", t), Some(Version::V1));
        #[cfg(not(feature = "release"))]
        {
            assert_eq!(version_for_meta("port=rc-0.3.0 684296d + heap fix c829370 (hotfix)", t), Some(Version::V0));
            assert_eq!(version_for_meta("port=option-c 27e9f6c + exit fix a0f5fdb (D76", t), Some(Version::V0a));
        }
        assert_eq!(version_for_meta("port=unknown 1234567", t), None);
        assert_eq!(version_for_meta("no port line", t), None);
    }
}
