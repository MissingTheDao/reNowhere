//! Host DirectSound objects for the generated sound code (module 5). Drafted by the local model from
//! tools/ai_specs/dsound_rs.md; reviewed by Claude (review rewrite of `call`: device and buffer methods share vtable
//! offsets, Lock's out-pointer writes, Play's start position, borrows).

use sim::mem::Mem;
use std::collections::HashMap;

pub struct Buffer {
    pub obj: u32,
    pub data: u32,
    pub size: u32,
    pub rate: u32,
    pub channels: u16,
    pub bits: u16,
    pub block_align: u16,
    pub avg_bytes: u32,
    pub playing: bool,
    pub looping: bool,
    pub play_start: u64,
    pub start_pos: u32,
    pub volume: i32,
    pub pan: i32,
    pub freq: u32,
    pub primary: bool,
    /// DSBUFFERDESC.dwFlags (the CTRL* bits decide which setters a v1 buffer accepts)
    pub caps: u32,
    pub dirty: Vec<(u32, u32)>,
    /// released for the last time: its object (and its data, when no live duplicate shares it) went back to the heap
    pub dead: bool,
    /// the buffer the samples were made for, not a duplicate
    pub first: bool,
    /// the game cannot reach it any more (`DSound::forget_lost`): its samples are gone, only its address is still taken
    pub lost: bool,
}

/// The buffers by their number. Numbers are given once and never again (the mixer and the object words in the game's memory
/// carry them); a released buffer leaves the list as soon as the mixer has been told (dsmix::Sender::diff). The game makes a
/// buffer for every effect it plays, 35,000 in two hours.
#[derive(Default)]
pub struct Buffers { all: std::collections::BTreeMap<usize, Buffer>, next: usize }
impl Buffers {
    pub fn push(&mut self, b: Buffer) -> usize { let i = self.next; self.next += 1; self.all.insert(i, b); i }
    /// the number the next buffer gets
    pub fn next(&self) -> usize { self.next }
    pub fn iter(&self) -> impl Iterator<Item = (usize, &Buffer)> { self.all.iter().map(|(i, b)| (*i, b)) }
    pub fn iter_mut(&mut self) -> impl Iterator<Item = (usize, &mut Buffer)> { self.all.iter_mut().map(|(i, b)| (*i, b)) }
    pub fn remove(&mut self, i: usize) { self.all.remove(&i); }
    pub fn count(&self) -> usize { self.all.len() }
}
impl std::ops::Index<usize> for Buffers { type Output = Buffer; fn index(&self, i: usize) -> &Buffer { &self.all[&i] } }
impl std::ops::IndexMut<usize> for Buffers { fn index_mut(&mut self, i: usize) -> &mut Buffer { self.all.get_mut(&i).expect("a buffer in the list") } }

#[derive(Default)]
pub struct DSound {
    pub objects: HashMap<u32, Kind>,
    pub buffers: Buffers,
    pub log: bool,
    /// something the audio mirror copies changed since the last flush (advisor 2026-11-27: set by every call except
    /// the read-only ones; ds_flush skips its diff while clear)
    pub changed: bool,
    /// the buffer rules in force (sim::dsmodel; a replay runs the model its recording was made with, else v1)
    pub ver: sim::dsmodel::Version,
    /// review C4: COM reference counts of buffer objects beyond the first (AddRef +1, Release -1); the last Release
    /// stops the buffer and forgets the object, as DirectSound frees it
    pub extra_refs: HashMap<u32, u32>,
    /// heap blocks a last Release gave up, freed by the caller after the call (2026-12-04, L03A2 freeze: Release freed
    /// nothing, so every level's sound bank stayed on the 32 MB heap until a level load found no room)
    pub to_free: Vec<u32>,
    /// sample stores freed since the mirror's last diff: a new buffer at the same address must be sent again
    pub dropped: Vec<u32>,
    /// samples nobody can reach any more (address, size): the caller gives their memory back, their addresses stay taken
    pub forgotten: Vec<(u32, u32)>,
}

/// The DirectSound model of this run (DM 2026-12-06): a replay (PADPLAY) runs the model its recording was made with
/// (sim::dsmodel::version_for_pad: <stem>.dsmodel, else the meta's ds_model= / port= build); a recording that names none is
/// refused. Everything else runs v1; a new recording (PADREC) gets <stem>.dsmodel = v1 next to it.
pub fn run_version() -> sim::dsmodel::Version {
    static V: std::sync::OnceLock<sim::dsmodel::Version> = std::sync::OnceLock::new();
    *V.get_or_init(|| {
        // a run that records (PADREC, also lane 2's PADPLAY + PADREC) is a new recording: v1, stamped below
        if let (Ok(p), Err(_)) = (sim::env_var!("PADPLAY"), sim::env_var!("PADREC")) {
            match sim::dsmodel::version_for_pad(&p) {
                Some(v) => { eprintln!("[dsmodel] {} (the model {p} was recorded with)", v.name()); v }
                None => { eprintln!("[dsmodel] replay refused: {p} names no DirectSound model (no .dsmodel, no ds_model= or known port= build in its meta; tools/dsmodel_versions.tsv)"); std::process::exit(4) }
            }
        } else {
            if let Ok(p) = sim::env_var!("PADREC") {
                let stem = p.trim_end_matches(".pad");
                let _ = std::fs::write(format!("{stem}.dsmodel"), "v1\n");
            }
            sim::dsmodel::Version::V1
        }
    })
}

/// lost buffers the game has played all the same: must stay 0
pub static LOST_PLAYED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub enum Kind {
    Device,
    Buffer(usize),
}

impl DSound {
    pub fn new() -> DSound {
        DSound {
            objects: HashMap::new(),
            buffers: Buffers::default(),
            log: false,
            changed: true,
            ver: sim::dsmodel::Version::V1,
            extra_refs: HashMap::new(),
            to_free: Vec::new(),
            dropped: Vec::new(),
            forgotten: Vec::new(),
        }
    }

    /// A fault of the original: of a sound that repeats it gives back only the first pair of ten buffers when the level goes, and loses the other
    /// eight with the list they stood in. Every level left about half a megabyte of samples behind, for ever. They are found here: duplicates that
    /// are silent and whose first buffer is released. Only asked before a new buffer with samples of its own is made, which is when the
    /// next level loads: while a level goes, the first buffer of an ordinary sound is released shortly before its duplicates.
    /// The addresses stay taken, so everything that comes later lies where it lies in the original's way.
    fn forget_lost(&mut self, now: u64, per_step: u64) {
        let owned: std::collections::HashSet<u32> = self.buffers.iter().filter(|(_, b)| b.first && !b.dead).map(|(_, b)| b.data).collect();
        let ver = self.ver;
        let mut lost: std::collections::BTreeMap<u32, (u32, bool)> = Default::default();   // samples -> size, all are silent
        let known: Vec<usize> = self.buffers.iter().filter(|(_, b)| !b.dead && !b.lost && !b.primary && !owned.contains(&b.data)).map(|(i, _)| i).collect();
        for &i in &known {
            let mut m = self.model(i);
            m.settle(ver, now, per_step);
            let e = lost.entry(self.buffers[i].data).or_insert((self.buffers[i].size, true));
            e.1 &= !m.playing;
        }
        for i in known {
            let b = &mut self.buffers[i];
            b.lost = lost[&b.data].1;
        }
        for (data, (size, silent)) in lost {
            if silent { self.forgotten.push((data, size)); self.dropped.push(data); }
        }
    }

    /// The lost buffers give their addresses back too: only when the area would else be full, after hundreds of levels.
    pub fn free_lost(&mut self) {
        let all: Vec<(usize, u32, u32)> = self.buffers.iter().filter(|(_, b)| b.lost).map(|(i, b)| (i, b.obj, b.data)).collect();
        let mut samples = std::collections::BTreeSet::new();
        for (i, obj, data) in all {
            self.objects.remove(&obj);
            self.extra_refs.remove(&obj);
            self.to_free.push(obj);
            samples.insert(data);
            self.buffers[i].dead = true;   // leaves the list with the next word to the mixer
        }
        self.to_free.extend(samples);
        self.changed = true;
    }

    pub fn create(
        &mut self,
        mem: &mut Mem,
        alloc: &mut dyn FnMut(&mut Mem, u32) -> u32,
        out: u32,
    ) -> u32 {
        self.changed = true;
        let obj = alloc(mem, 16);
        mem.set_u32(obj, 0x0D500000);
        self.objects.insert(obj, Kind::Device);
        mem.set_u32(out, obj);
        0
    }

    pub fn call(
        &mut self,
        mem: &mut Mem,
        alloc: &mut dyn FnMut(&mut Mem, u32) -> u32,
        obj: u32,
        off: u32,
        w: &[u32],
        now: u64,
        per_step: u64,
    ) -> u32 {
        let a = |k: usize| w.get(k).copied().unwrap_or(0);
        let kind = match self.objects.get(&obj) { Some(Kind::Device) => None, Some(Kind::Buffer(i)) => Some(*i), None => { if self.log { eprintln!("[dsound] unknown object {obj:#x} off {off:#x}"); } return 0 } };
        if self.log { eprintln!("[dsound] {obj:#x} {} {off:#x} {:x?}", if kind.is_some() { "buffer" } else { "device" }, w); }
        // read-only buffer methods (GetCaps 0x0c, GetCurrentPosition 0x10, GetFormat 0x14, GetVolume 0x18, GetPan 0x1c,
        // GetFrequency 0x20, GetStatus 0x24, Lock 0x2c: no field the mirror compares); everything else marks a change
        if !(kind.is_some() && matches!(off, 0x0c | 0x10 | 0x14 | 0x18 | 0x1c | 0x20 | 0x24 | 0x2c)) { self.changed = true; }
        let Some(i) = kind else {
            // IDirectSound
            if off == 0x0c {
                self.forget_lost(now, per_step);
                let (desc, out) = (a(1), a(2));
                let flags = mem.u32(desc + 4);
                let bytes = mem.u32(desc + 8);
                let fmt = mem.u32(desc + 0x10);
                let primary = flags & 1 != 0;
                if self.log { eprintln!("[dsound] CreateSoundBuffer desc {desc:#x}: size {:#x} flags {flags:#x} bytes {bytes:#x} fmt {fmt:#x} [{:x?}]", mem.u32(desc), (0..18).map(|k| mem.u8(fmt + k)).collect::<Vec<_>>()); }
                let (channels, rate, bits, block_align, avg_bytes) = if fmt != 0 {
                    (mem.u16(fmt + 2), mem.u32(fmt + 4), mem.u16(fmt + 0xe), mem.u16(fmt + 0xc), mem.u32(fmt + 8))
                } else { (2, 44100, 16, 4, 176400) };
                let size = if bytes == 0 { 4096 } else { bytes };
                let data = alloc(mem, size);
                let o = alloc(mem, 16);
                mem.set_u32(o, 0x0D5B0000 + self.buffers.next() as u32);
                let i = self.buffers.push(Buffer { obj: o, data, size, rate, channels, bits, block_align: block_align.max(1), avg_bytes,
                    playing: false, looping: false, play_start: 0, start_pos: 0, volume: 0, pan: 0, freq: rate, primary, caps: flags, dirty: Vec::new(), dead: false, first: true, lost: false });
                self.objects.insert(o, Kind::Buffer(i));
                if out != 0 { mem.set_u32(out, o); }
            }
            if off == 0x14 {
                // DuplicateSoundBuffer(this, src, &out): a new buffer object over the same sample data and format,
                // with its own play state (2026-11-24: the effect voices are duplicates of the bank's buffers)
                let (src, out) = (a(1), a(2));
                let Some(Kind::Buffer(si)) = self.objects.get(&src) else { return 0x8007_0057 };
                let si = *si;
                let o = alloc(mem, 16);
                mem.set_u32(o, 0x0D5B0000 + self.buffers.next() as u32);
                let s = &self.buffers[si];
                let nb = Buffer { obj: o, data: s.data, size: s.size, rate: s.rate, channels: s.channels, bits: s.bits,
                    block_align: s.block_align, avg_bytes: s.avg_bytes, playing: false, looping: false, play_start: 0,
                    start_pos: 0, volume: s.volume, pan: s.pan, freq: s.freq, primary: false, caps: s.caps, dirty: Vec::new(), dead: false, first: false, lost: false };
                let i = self.buffers.push(nb);
                self.objects.insert(o, Kind::Buffer(i));
                if out != 0 { mem.set_u32(out, o); }
            }
            return 0;   // Release, GetCaps, SetCooperativeLevel, ...: nothing to do
        };
        // the buffer rules are sim::dsmodel's, shared with the original's step-clock double (versioned, DM 2026-12-06):
        // every call first settles an ended one-shot (stopped, position 0), then applies the method
        let ver = self.ver;
        if self.buffers[i].lost && off == 0x30 { eprintln!("[dsound] {obj:#x}: a lost buffer is played, silently"); LOST_PLAYED.fetch_add(1, std::sync::atomic::Ordering::Relaxed); }
        let mut m = self.model(i);
        if m.settle(ver, now, per_step) { self.changed = true; }
        let cur = m.cursor(now, per_step);
        let b = &mut self.buffers[i];
        let mut hr = 0u32;
        match off {
            0x10 => {
                if self.log { eprintln!("[dsound] cursor {cur:#x} now {now} per {per_step} start {} playing {}", m.play_start, m.playing); }
                // DSPOSLOG (parity runner, opt-in, 2026-12-07): every GetCurrentPosition answer with the step (the hook's POSALL)
                if sim::env_var!("DSPOSLOG").is_ok() { eprintln!("POSALL step {} {:#x} {} {} now {now}", sim::stephash_port::CURRENT.load(std::sync::atomic::Ordering::Relaxed), obj, cur, m.write_cursor(ver, cur)); }
                if a(1) != 0 { mem.set_u32(a(1), cur); }
                if a(2) != 0 { mem.set_u32(a(2), m.write_cursor(ver, cur)); }
            }
            0x24 => {
                if sim::env_var!("STATUSLOG").ok().and_then(|v| v.parse::<u32>().ok()) == Some(m.size) { eprintln!("[status] {now} obj {:#x} playing {} looping {} start {:#x} play_start {} freq {} rate {}", b.obj, m.playing, m.looping, m.start_pos, m.play_start, m.freq, m.rate); }
                if self.log { eprintln!("[dsound] status playing {} looping {} size {:#x} start {:#x} rate {} freq {} align {} play_start {} now {} per {}", m.playing, m.looping, m.size, m.start_pos, m.rate, m.freq, m.align, m.play_start, now, per_step); }
                let st = m.status(ver);
                if a(1) != 0 { mem.set_u32(a(1), st); }
                // DSSTATUSLOG (parity runner, 2026-12-06): every GetStatus with its ordinal (= the original's replay queue index), step and answer
                if sim::env_var!("DSSTATUSLOG").is_ok() { static K: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0); let k = K.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    eprintln!("STATUS {:#x} step {} q {k} now {now} per {per_step} | {} {} {:#x} {} {:#x} {} {} -> {}", b.obj, sim::stephash_port::CURRENT.load(std::sync::atomic::Ordering::Relaxed) as i32, m.playing as u8, m.looping as u8, m.start_pos, m.play_start, m.size, m.freq, m.align, st); }
            }
            0x2c => {
                let (res, zero) = m.lock(ver, cur, a(1), a(2), a(7));
                if zero { for k in 3..=6 { if a(k) != 0 { mem.set_u32(a(k), 0); } } }
                match res {
                    Err(e) => hr = e,
                    Ok((o, n1, n2)) => {
                        if a(3) != 0 { mem.set_u32(a(3), b.data + o); }
                        if a(4) != 0 { mem.set_u32(a(4), n1); }
                        if a(5) != 0 { mem.set_u32(a(5), if n2 > 0 { b.data } else { 0 }); }
                        if a(6) != 0 { mem.set_u32(a(6), n2); }
                    }
                }
            }
            0x30 => { if sim::env_var!("PLAYLOG").is_ok() { eprintln!("[play] {} size {} obj {:#x} playing {} pos {:#x} loop {} freq {} vol {} pan {}", now, m.size, b.obj, m.playing, cur, a(3) & 1, m.freq, b.volume, b.pan); } m.play(now, cur, a(3)); }
            0x34 => hr = m.set_pos(ver, now, a(1)),
            0x3c => { hr = m.check_volume(ver, a(1) as i32); if hr == 0 { b.volume = a(1) as i32; if sim::env_var!("PLAYLOG").is_ok() { eprintln!("[vol] {} size {} obj {:#x} vol {} pan {} freq {}", now, m.size, b.obj, b.volume, b.pan, m.freq); } } }
            0x40 => { hr = m.check_pan(ver, a(1) as i32); if hr == 0 { b.pan = a(1) as i32; } }
            0x44 => hr = m.set_freq(ver, a(1)),
            0x48 => m.stop(cur),
            0x04 => { let n = self.extra_refs.entry(b.obj).or_insert(0); *n += 1; return *n + 1; }
            0x08 => {
                let obj = b.obj;
                match self.extra_refs.get_mut(&obj) {
                    Some(n) if *n > 0 => { *n -= 1; return *n + 1; }
                    _ => {
                        if b.playing { b.playing = false; self.changed = true; }
                        // as DirectSound frees the buffer: its object, and its samples once no live duplicate uses them
                        b.dead = true;
                        let data = b.data;
                        self.extra_refs.remove(&obj);
                        self.objects.remove(&obj);
                        self.to_free.push(obj);
                        if !self.buffers.iter().any(|(_, o)| !o.dead && o.data == data) { self.to_free.push(data); self.dropped.push(data); }
                        return 0;
                    }
                }
            }
            0x4c => {
                if a(2) != 0 { b.dirty.push((a(1).wrapping_sub(b.data), a(2))); }
                if a(4) != 0 { b.dirty.push((a(3).wrapping_sub(b.data), a(4))); }
            }
            _ => {}   // Release, GetFormat, SetFormat, Restore, ...
        }
        b.playing = m.playing; b.looping = m.looping; b.play_start = m.play_start; b.start_pos = m.start_pos; b.freq = m.freq;
        hr
    }

    /// buffer i under the rules in force (sim::dsmodel)
    fn model(&self, i: usize) -> sim::dsmodel::Buf {
        let b = &self.buffers[i];
        sim::dsmodel::Buf { size: b.size, rate: b.rate, align: b.block_align as u32, freq: b.freq, caps: b.caps, primary: b.primary,
            playing: b.playing, looping: b.looping, play_start: b.play_start, start_pos: b.start_pos }
    }
    /// the step clock's play cursor (sim::dsmodel::Buf::cursor)
    pub fn play_cursor(&self, i: usize, now: u64, per_step: u64) -> u32 { self.model(i).cursor(now, per_step) }
    /// whether a playing one-shot has passed its end (sim::dsmodel::Buf::ended, under the rules in force)
    pub fn ended(&self, i: usize, now: u64, per_step: u64) -> bool { self.model(i).ended(self.ver, now, per_step) }
}

#[cfg(test)]
mod tests {
    // review rewrite (Claude): the drafted test used a non-existent Mem API
    use super::*;
    #[test]
    fn buffer_lock_and_cursor() {
        let mut ds = DSound::new();
        let mut mem = Mem::default();
        mem.add(0x1000, vec![0; 0x10000]);
        let mut next = 0x8000u32;
        let mut alloc = |_m: &mut Mem, n: u32| { let a = next; next += (n + 15) & !15; a };
        mem.add(0x8000, vec![0; 0x8000]);
        ds.create(&mut mem, &mut alloc, 0x1000);
        let dev = mem.u32(0x1000);
        let (desc, fmt) = (0x2000, 0x3000);
        mem.set_u32(desc + 8, 0x1000); mem.set_u32(desc + 0x10, fmt);
        mem.set_u16(fmt, 1); mem.set_u16(fmt + 2, 2); mem.set_u32(fmt + 4, 44100); mem.set_u32(fmt + 8, 176400);
        mem.set_u16(fmt + 0xc, 4); mem.set_u16(fmt + 0xe, 16);
        ds.call(&mut mem, &mut alloc, dev, 0x0c, &[dev, desc, 0x1004, 0], 0, 100);
        let buf = mem.u32(0x1004);
        ds.call(&mut mem, &mut alloc, buf, 0x2c, &[buf, 0x0ff0, 0x20, 0x1010, 0x1014, 0x1018, 0x101c, 0], 0, 100);
        assert_eq!(mem.u32(0x1014), 0x10); assert_eq!(mem.u32(0x101c), 0x10); assert_eq!(mem.u32(0x1018), ds.buffers[0].data);
        assert_eq!(mem.u32(0x1010), ds.buffers[0].data + 0xff0);
        ds.call(&mut mem, &mut alloc, buf, 0x30, &[buf, 0, 0, 1], 0, 100);
        ds.call(&mut mem, &mut alloc, buf, 0x10, &[buf, 0x1020, 0], 300, 100);
        assert_eq!(mem.u32(0x1020), (3 * 5880) % 0x1000);
    }
    /// GetStatus (0x24): DSBSTATUS_LOOPING (4) only with PLAYING (1); a stopped buffer reports 0, also after a looping
    /// play (parity 080823, 2026-12-06; hand-written: the local model was down)
    #[test]
    fn status_looping_only_while_playing() {
        let mut ds = DSound::new();
        let mut mem = Mem::default();
        mem.add(0x1000, vec![0; 0x10000]);
        let mut next = 0x8000u32;
        let mut alloc = |_m: &mut Mem, n: u32| { let a = next; next += (n + 15) & !15; a };
        mem.add(0x8000, vec![0; 0x8000]);
        ds.create(&mut mem, &mut alloc, 0x1000);
        let dev = mem.u32(0x1000);
        mem.set_u32(0x2008, 0x1000);   // 4 KiB, default format (44100 Hz, 4-byte frames: 0.023 s)
        ds.call(&mut mem, &mut alloc, dev, 0x0c, &[dev, 0x2000, 0x1004, 0], 0, 100);
        let buf = mem.u32(0x1004);
        let status = |ds: &mut DSound, mem: &mut Mem, alloc: &mut dyn FnMut(&mut Mem, u32) -> u32, now: u64| {
            mem.set_u32(0x1030, 0xdead); ds.call(mem, alloc, buf, 0x24, &[buf, 0x1030], now, 100); mem.u32(0x1030)
        };
        assert_eq!(status(&mut ds, &mut mem, &mut alloc, 0), 0, "never played");
        ds.call(&mut mem, &mut alloc, buf, 0x30, &[buf, 0, 0, 1], 0, 100);   // looping
        assert_eq!(status(&mut ds, &mut mem, &mut alloc, 10_000), 5, "looping and playing (well past the data's end)");
        ds.call(&mut mem, &mut alloc, buf, 0x48, &[buf], 10_000, 100);        // Stop
        assert_eq!(status(&mut ds, &mut mem, &mut alloc, 10_100), 0, "stopped after a looping play");
        ds.call(&mut mem, &mut alloc, buf, 0x30, &[buf, 0, 0, 0], 10_100, 100); // one-shot
        assert_eq!(status(&mut ds, &mut mem, &mut alloc, 10_100), 1, "one-shot playing");
        assert_eq!(status(&mut ds, &mut mem, &mut alloc, 10_000_000), 0, "one-shot past its end");
    }
    #[test]
    fn last_release_frees_object_and_unshared_data() {
        let mut ds = DSound::new();
        let mut mem = Mem::default();
        mem.add(0x1000, vec![0; 0x10000]);
        let mut next = 0x8000u32;
        let mut alloc = |_m: &mut Mem, n: u32| { let a = next; next += (n + 15) & !15; a };
        ds.create(&mut mem, &mut alloc, 0x1000);
        let dev = mem.u32(0x1000);
        mem.set_u32(0x2008, 0x100);
        ds.call(&mut mem, &mut alloc, dev, 0x0c, &[dev, 0x2000, 0x1004, 0], 0, 100);
        let buf = mem.u32(0x1004);
        ds.call(&mut mem, &mut alloc, dev, 0x14, &[dev, buf, 0x1008], 0, 100);
        let dup = mem.u32(0x1008);
        let data = ds.buffers[0].data;
        ds.call(&mut mem, &mut alloc, buf, 0x04, &[buf], 0, 100);
        ds.call(&mut mem, &mut alloc, buf, 0x08, &[buf], 0, 100);
        assert!(ds.to_free.is_empty(), "a Release after AddRef keeps the buffer");
        ds.call(&mut mem, &mut alloc, buf, 0x08, &[buf], 0, 100);
        assert_eq!(ds.to_free, vec![buf], "the duplicate still uses the samples");
        ds.to_free.clear();
        ds.call(&mut mem, &mut alloc, dup, 0x08, &[dup], 0, 100);
        assert_eq!(ds.to_free, vec![dup, data]);
        assert_eq!(ds.dropped, vec![data]);
        assert!(ds.buffers.iter().all(|(_, b)| b.dead));
    }
    /// two levels, each with one ordinary and one repeating sound as the game makes and releases them (10 and 2 of 10 buffers)
    #[test]
    fn what_the_game_loses_gives_its_memory_back() {
        let mut ds = DSound::new();
        let mut mem = Mem::default();
        mem.add(0x1000, vec![0; 0x100000]);
        let mut next = 0x8000u32;
        let mut alloc = |_m: &mut Mem, n: u32| { let a = next; next += (n + 15) & !15; a };
        ds.create(&mut mem, &mut alloc, 0x1000);
        let dev = mem.u32(0x1000);
        mem.set_u32(0x2008, 0x3000);
        let mut make = |ds: &mut DSound, mem: &mut Mem, from: u32| {   // from 0: with samples of its own
            let args = if from == 0 { (0x0c, [dev, 0x2000, 0x1004, 0]) } else { (0x14, [dev, from, 0x1004, 0]) };
            ds.call(mem, &mut alloc, dev, args.0, &args.1, 0, 100);
            mem.u32(0x1004)
        };
        let mut no = |_: &mut Mem, _: u32| -> u32 { unreachable!() };
        let mut told = vec![];
        for level in 0..3 {
            let first = make(&mut ds, &mut mem, 0);
            told.push(std::mem::take(&mut ds.forgotten).len());
            let ordinary: Vec<u32> = std::iter::once(first).chain((1..10).map(|_| make(&mut ds, &mut mem, first))).collect();
            let pair = [make(&mut ds, &mut mem, 0), make(&mut ds, &mut mem, 0)];
            let repeating: Vec<u32> = pair.into_iter().chain((2..10).map(|i| make(&mut ds, &mut mem, pair[i % 2]))).collect();
            assert!(ds.forgotten.is_empty(), "nothing of a level that is there is lost");
            if level == 1 { ds.call(&mut mem, &mut no, repeating[3], 0x30, &[repeating[3], 0, 0, 1], 0, 100); }   // still heard
            for b in ordinary.iter().chain(&repeating[..2]) { ds.call(&mut mem, &mut no, *b, 0x08, &[*b], 0, 100); }
        }
        make(&mut ds, &mut mem, 0);
        told.push(ds.forgotten.len());
        assert_eq!(told, [0, 2, 1, 2], "both halves of each repeating sound; not the one that is still heard");
        assert_eq!(ds.buffers.iter().filter(|(_, b)| b.lost && !b.dead).count(), 20);
        ds.to_free.clear();
        ds.free_lost();
        assert_eq!(ds.to_free.len(), 20 + 5);
        assert!(ds.buffers.iter().all(|(_, b)| !b.lost || b.dead));
    }
    #[test]
    fn buffer_end_is_exact_in_real_time() {
        let mut ds = DSound::new();
        let mut mem = Mem::default();
        mem.add(0x1000, vec![0; 0x10000]);
        let mut next = 0x8000u32;
        let mut alloc = |_m: &mut Mem, n: u32| { let a = next; next += (n + 15) & !15; a };
        mem.add(0x8000, vec![0; 0x8000]);
        ds.create(&mut mem, &mut alloc, 0x1000);
        let dev = mem.u32(0x1000);
        let (desc, fmt) = (0x2000, 0x3000);
        mem.set_u32(desc + 8, 7448); mem.set_u32(desc + 0x10, fmt);
        mem.set_u16(fmt, 1); mem.set_u16(fmt + 2, 1); mem.set_u32(fmt + 4, 15592); mem.set_u32(fmt + 8, 31184);
        mem.set_u16(fmt + 0xc, 2); mem.set_u16(fmt + 0xe, 16);
        ds.call(&mut mem, &mut alloc, dev, 0x0c, &[dev, desc, 0x1004, 0], 0, 100);
        let buf = mem.u32(0x1004);
        ds.call(&mut mem, &mut alloc, buf, 0x30, &[buf, 0, 0, 0], 0, 100);
        
        // 7448 bytes at 15592 Hz mono 16-bit = 7.1652 steps: real time ends at the exact length (the old whole-step rule
        // reported it playing until 8000)
        assert!(!ds.ended(0, 7000, 1000));
        assert!(!ds.ended(0, 7165, 1000));
        assert!(ds.ended(0, 7166, 1000));
        assert!(ds.ended(0, 8000, 1000));
        
        // the ideal step clock (gates): unchanged, play step + ceil(7.165) = 8
        for k in 0..20 {
            assert_eq!(ds.ended(0, k * 1000, 1000), k >= 8);
        }
    }
}
