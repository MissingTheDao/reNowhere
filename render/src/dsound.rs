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
    pub dirty: Vec<(u32, u32)>,
    /// released for the last time: its object (and its data, when no live duplicate shares it) went back to the heap
    pub dead: bool,
}

#[derive(Default)]
pub struct DSound {
    pub objects: HashMap<u32, Kind>,
    pub buffers: Vec<Buffer>,
    pub log: bool,
    /// something the audio mirror copies changed since the last flush (advisor 2026-11-27: set by every call except
    /// the read-only ones; ds_flush skips its diff while clear)
    pub changed: bool,
    /// review C4: COM reference counts of buffer objects beyond the first (AddRef +1, Release -1); the last Release
    /// stops the buffer and forgets the object, as DirectSound frees it
    pub extra_refs: HashMap<u32, u32>,
    /// heap blocks a last Release gave up, freed by the caller after the call (2026-12-04, L03A2 freeze: Release freed
    /// nothing, so every level's sound bank stayed on the 32 MB heap until a level load found no room)
    pub to_free: Vec<u32>,
    /// sample stores freed since the mirror's last diff: a new buffer at the same address must be sent again
    pub dropped: Vec<u32>,
}

pub enum Kind {
    Device,
    Buffer(usize),
}

impl DSound {
    pub fn new() -> DSound {
        DSound {
            objects: HashMap::new(),
            buffers: Vec::new(),
            log: false,
            changed: true,
            extra_refs: HashMap::new(),
            to_free: Vec::new(),
            dropped: Vec::new(),
        }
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
                mem.set_u32(o, 0x0D5B0000 + self.buffers.len() as u32);
                self.buffers.push(Buffer { obj: o, data, size, rate, channels, bits, block_align: block_align.max(1), avg_bytes,
                    playing: false, looping: false, play_start: 0, start_pos: 0, volume: 0, pan: 0, freq: rate, primary, dirty: Vec::new(), dead: false });
                self.objects.insert(o, Kind::Buffer(self.buffers.len() - 1));
                if out != 0 { mem.set_u32(out, o); }
            }
            if off == 0x14 {
                // DuplicateSoundBuffer(this, src, &out): a new buffer object over the same sample data and format,
                // with its own play state (2026-11-24: the effect voices are duplicates of the bank's buffers)
                let (src, out) = (a(1), a(2));
                let Some(Kind::Buffer(si)) = self.objects.get(&src) else { return 0x8007_0057 };
                let si = *si;
                let o = alloc(mem, 16);
                mem.set_u32(o, 0x0D5B0000 + self.buffers.len() as u32);
                let s = &self.buffers[si];
                let nb = Buffer { obj: o, data: s.data, size: s.size, rate: s.rate, channels: s.channels, bits: s.bits,
                    block_align: s.block_align, avg_bytes: s.avg_bytes, playing: false, looping: false, play_start: 0,
                    start_pos: 0, volume: s.volume, pan: s.pan, freq: s.freq, primary: false, dirty: Vec::new(), dead: false };
                self.buffers.push(nb);
                self.objects.insert(o, Kind::Buffer(self.buffers.len() - 1));
                if out != 0 { mem.set_u32(out, o); }
            }
            return 0;   // Release, GetCaps, SetCooperativeLevel, ...: nothing to do
        };
        // a non-looping buffer that played to its end stops with its position back at 0 (the game replays such buffers
        // with SetFrequency + Play only, no SetCurrentPosition)
        if self.ended(i, now, per_step) { let b = &mut self.buffers[i]; if b.playing || b.start_pos != 0 { self.changed = true; } b.playing = false; b.start_pos = 0; }
        let cur = self.play_cursor(i, now, per_step);
        let b = &mut self.buffers[i];
        match off {
            0x10 => {
                if self.log { eprintln!("[dsound] cursor {cur:#x} now {now} per {per_step} start {} playing {}", b.play_start, b.playing); }
                if a(1) != 0 { mem.set_u32(a(1), cur); }
                if a(2) != 0 { mem.set_u32(a(2), (cur + 2 * b.block_align as u32) % b.size); }
            }
            0x24 => { if sim::env_var!("STATUSLOG").ok().and_then(|v| v.parse::<u32>().ok()) == Some(b.size) { eprintln!("[status] {now} obj {:#x} playing {} looping {} start {:#x} play_start {} freq {} rate {}", b.obj, b.playing, b.looping, b.start_pos, b.play_start, b.freq, b.rate); } if self.log { eprintln!("[dsound] status playing {} looping {} size {:#x} start {:#x} rate {} freq {} align {} play_start {} now {} per {}", b.playing, b.looping, b.size, b.start_pos, b.rate, b.freq, b.block_align, b.play_start, now, per_step); } if a(1) != 0 { mem.set_u32(a(1), (b.playing as u32) | if b.looping { 4 } else { 0 }); } }
            0x2c => {
                let (mut o, mut bytes, flags) = (a(1), a(2), a(7));
                if flags & 2 != 0 { o = 0; bytes = b.size; }
                if flags & 1 != 0 { o = (cur + 2 * b.block_align as u32) % b.size; }
                // DirectSound refuses a lock larger than the buffer (DSERR_INVALIDPARAM) and writes no outputs (fix
                // 2026-11-24: the refill 0x4014f0's silence pad asks for a negative size after a cutscene stream start;
                // accepted, its fill loop ran ~2^30 writes = the user's hang)
                if bytes > b.size || bytes == 0 { return 0x8007_0057; }
                o %= b.size;
                let n1 = bytes.min(b.size - o);
                let n2 = bytes - n1;
                if a(3) != 0 { mem.set_u32(a(3), b.data + o); }
                if a(4) != 0 { mem.set_u32(a(4), n1); }
                if a(5) != 0 { mem.set_u32(a(5), if n2 > 0 { b.data } else { 0 }); }
                if a(6) != 0 { mem.set_u32(a(6), n2); }
            }
            0x30 => { if sim::env_var!("PLAYLOG").is_ok() { eprintln!("[play] {} size {} obj {:#x} playing {} pos {:#x} loop {} freq {} vol {} pan {}", now, b.size, b.obj, b.playing, cur, a(3) & 1, b.freq, b.volume, b.pan); } if !b.playing { b.start_pos = cur; b.play_start = now; } b.playing = true; b.looping = a(3) & 1 != 0; }
            0x34 => { b.start_pos = a(1) % b.size; b.play_start = now; }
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
                        if !self.buffers.iter().any(|o| !o.dead && o.data == data) { self.to_free.push(data); self.dropped.push(data); }
                        return 0;
                    }
                }
            }
            // review C8: DirectSound takes -10000..0 (hundredths of dB) and refuses anything else (DSERR_INVALIDPARAM)
            0x3c if (a(1) as i32) > 0 || (a(1) as i32) < -10000 => return 0x8007_0057,
            0x3c => { b.volume = a(1) as i32; if sim::env_var!("PLAYLOG").is_ok() { eprintln!("[vol] {} size {} obj {:#x} vol {} pan {} freq {}", now, b.size, b.obj, b.volume, b.pan, b.freq); } }
            0x40 => b.pan = a(1) as i32,
            0x44 => b.freq = a(1),
            0x48 => { b.start_pos = cur; b.playing = false; }
            0x4c => {
                if a(2) != 0 { b.dirty.push((a(1).wrapping_sub(b.data), a(2))); }
                if a(4) != 0 { b.dirty.push((a(3).wrapping_sub(b.data), a(4))); }
            }
            _ => {}   // Release, GetFormat, SetFormat, Restore, ...
        }
        0
    }

    /// the step clock (PLAN 'Audio timing', decision 2026-11-17): the cursor advances frequency * block_align / 30
    /// bytes per step (the music ring: 44100 * 4 / 30 = 5880); review change 2026-11-24: the current frequency
    /// (SetFrequency), not the format's average rate
    pub fn play_cursor(&self, i: usize, now: u64, per_step: u64) -> u32 {
        let b = &self.buffers[i];
        if !b.playing || per_step == 0 { return b.start_pos; }
        let steps = now.saturating_sub(b.play_start) / per_step;
        let bps = (if b.freq != 0 { b.freq } else { b.rate }) as u64 * b.block_align as u64 / 30;
        let mut pos = b.start_pos as u64 + steps * bps;
        pos -= pos % b.block_align as u64;
        if b.looping { (pos % b.size as u64) as u32 } else { pos.min(b.size as u64) as u32 }
    }
    /// a non-looping buffer has ended once the clock passed its audio length (size - start) / (frequency * block_align)
    /// seconds, one step = per_step counts at 30 steps/s. On the ideal step clock (gates: now = step * per_step) this is the
    /// PLAN rule play step + ceil((size - start) * 30 / rate). In real time the end is the exact time, as a device's
    /// play cursor reports it (2026-12-03, rc4 audio gate D76: rounding the length up to whole steps put the end on the
    /// poll instant itself, so jitter of under 1 ms ended a 8.04-step sound a step late, and a voice of another def
    /// restarting the shared buffer in that step kept it alive for a second length)
    pub fn ended(&self, i: usize, now: u64, per_step: u64) -> bool {
        let b = &self.buffers[i];
        if !b.playing || b.looping || per_step == 0 { return false; }
        let rate = (if b.freq != 0 { b.freq } else { b.rate }) as u128 * b.block_align as u128;
        if rate == 0 { return false; }
        now.saturating_sub(b.play_start) as u128 * rate >= (b.size - b.start_pos) as u128 * 30 * per_step as u128
    }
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
        assert!(ds.buffers.iter().all(|b| b.dead));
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
