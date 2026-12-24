//! The level-entry summary (player report P1, advisor review 2026-12-06): one log line per level entry, always on (also in
//! the player's release build), so a player's log shows what the first seconds of a level cost: the wgpu objects created
//! (render pipelines, textures, texture writes, shader modules), the texture pack's reads, and the frames that stalled.
//! The window is the first WINDOW_S seconds after the load's first frame; the load gap itself is reported apart, the
//! objects created during the load count in the window.

/// seconds after a level's first frame that the summary covers
pub const WINDOW_S: f64 = 15.0;
/// a frame gap at or over this is a stall (ms)
pub const STALL_MS: f64 = 50.0;

#[derive(Default)]
pub struct LevelEntry {
    /// (level_gen, level id, visit number of this id in the session, time of the first frame, load gap ms)
    cur: Option<(u32, u32, u32, f64, f64)>,
    frames: u32,
    /// render pipelines, textures, texture writes, shader modules
    ev: [u32; 4],
    stalls: u32,
    stall_ms: f64,
    max_gap: f64,
    max_draw: f64,
    max_present: f64,
    /// the texture pack's totals (ns, calls) at the window's start
    tp0: (u64, u64),
    tp: (u64, u64),
    /// the totals at the previous frame (any level): the load's reads come before the window's first frame (N150 pass 3b,
    /// 2026-12-07: every line said 0 reads with a 4121-texture pack in use)
    last_tp: (u64, u64),
    seen: Vec<u32>,
    done: bool,
}

impl LevelEntry {
    /// one BBLIT frame: level_gen and id of its snapshot, its time (s), its gap to the previous frame, draw and present ms,
    /// the wgpu events since the previous frame, the texture pack's totals. Returns the summary line once the window ends.
    #[allow(clippy::too_many_arguments)]
    pub fn frame(&mut self, lg: u32, id: u32, t: f64, gap: f64, draw: f64, present: f64, ev: [u32; 4], tp: (u64, u64)) -> Option<String> {
        let mut out = None;
        let prev_tp = std::mem::replace(&mut self.last_tp, tp);
        if self.cur.is_none_or(|c| c.0 != lg) {
            if !self.done { out = self.line(); }
            let visit = self.seen.iter().filter(|&&s| s == id).count() as u32 + 1;
            self.seen.push(id);
            // the first frame's gap is the load, reported apart; its events (the load's objects) and the texture pack reads
            // since the previous frame (the load's) count
            *self = LevelEntry { cur: Some((lg, id, visit, t, gap)), ev, tp0: prev_tp, tp, last_tp: tp, seen: std::mem::take(&mut self.seen), ..Default::default() };
            return out;
        }
        if self.done { return None; }
        self.frames += 1;
        for k in 0..4 { self.ev[k] += ev[k]; }
        if gap >= STALL_MS { self.stalls += 1; self.stall_ms += gap; }
        self.max_gap = self.max_gap.max(gap);
        self.max_draw = self.max_draw.max(draw);
        self.max_present = self.max_present.max(present);
        self.tp = tp;
        if t - self.cur.unwrap().3 >= WINDOW_S { out = self.line(); self.done = true; }
        out
    }
    fn line(&self) -> Option<String> {
        let (lg, id, visit, _, load) = self.cur?;
        let (tpn, tpc) = (self.tp.0 - self.tp0.0, self.tp.1 - self.tp0.1);
        Some(format!("[levelentry] level {id:#x} visit {visit} (load {lg}), first {WINDOW_S:.0} s: load gap {load:.0} ms; {} frames; pipelines {} textures {} texture writes {} shaders {}; texture pack {tpc} read(s) {:.1} ms; stalls >= {STALL_MS:.0} ms: {} ({:.0} ms, max gap {:.0} ms); max draw {:.1} ms, max present {:.1} ms",
            self.frames, self.ev[0], self.ev[1], self.ev[2], self.ev[3], tpn as f64 / 1e6, self.stalls, self.stall_ms, self.max_gap, self.max_draw, self.max_present))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// a level's window: the load gap apart, stalls counted, one line at the window's end, the visit number per level id
    #[test]
    fn one_line_per_level_entry() {
        let mut e = LevelEntry::default();
        assert_eq!(e.frame(1, 0x10, 0.0, 900.0, 1.0, 1.0, [3, 0, 0, 0], (0, 0)), None);   // load: the first frame
        assert_eq!(e.frame(1, 0x10, 0.1, 16.0, 2.0, 1.0, [1, 2, 3, 0], (1_000_000, 1)), None);
        assert_eq!(e.frame(1, 0x10, 0.4, 300.0, 5.0, 280.0, [0, 0, 0, 1], (3_000_000, 2)), None);
        let l = e.frame(1, 0x10, 15.0, 16.0, 1.0, 1.0, [0; 4], (3_000_000, 2)).unwrap();
        assert!(l.contains("level 0x10 visit 1"), "{l}");
        assert!(l.contains("load gap 900 ms; 3 frames; pipelines 4 textures 2 texture writes 3 shaders 1"), "{l}");
        assert!(l.contains("texture pack 2 read(s) 3.0 ms"), "{l}");
        assert!(l.contains("stalls >= 50 ms: 1 (300 ms, max gap 300 ms)"), "{l}");
        assert_eq!(e.frame(1, 0x10, 16.0, 16.0, 1.0, 1.0, [0; 4], (0, 0)), None);   // after the window: quiet
        // the next level, then the first one again: visit 2; a load before the window ends gives the partial line
        assert_eq!(e.frame(2, 0x20, 20.0, 500.0, 1.0, 1.0, [0; 4], (3_000_000, 2)), None);
        let l = e.frame(3, 0x10, 22.0, 400.0, 1.0, 1.0, [0; 4], (3_000_000, 2)).unwrap();
        assert!(l.contains("level 0x20 visit 1"), "{l}");
        let l = e.frame(3, 0x10, 40.0, 16.0, 1.0, 1.0, [0; 4], (3_000_000, 2)).unwrap();
        assert!(l.contains("level 0x10 visit 2"), "{l}");
    }
    /// the load's texture pack reads happen before the level's first frame: they count to the level (N150 pass 3b)
    #[test]
    fn load_reads_count() {
        let mut e = LevelEntry::default();
        assert_eq!(e.frame(1, 0x10, 0.0, 0.0, 1.0, 1.0, [0; 4], (0, 0)), None);           // the title
        assert_eq!(e.frame(1, 0x10, 1.0, 16.0, 1.0, 1.0, [0; 4], (1_000_000, 1)), None);  // a read on the title
        assert!(e.frame(2, 0x04, 5.0, 3000.0, 1.0, 1.0, [0; 4], (148_000_000, 428)).unwrap().contains("texture pack 1 read(s) 1.0 ms"));
        let l = e.frame(2, 0x04, 20.0, 16.0, 1.0, 1.0, [0; 4], (148_000_000, 428)).unwrap();
        assert!(l.contains("level 0x4 visit 1") && l.contains("texture pack 427 read(s) 147.0 ms"), "{l}");
    }
}
