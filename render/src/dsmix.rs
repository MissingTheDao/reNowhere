//! DirectSound mirror for the audio thread (advisor 2026-11-26, root cause RC2: the game thread mixed all buffers per
//! step and any stall over the ~130 ms queue silenced the music; the original's DirectSound mixes independently). The
//! game thread sends the buffers' stores, written regions (Unlock) and voice states once per step (Sender::diff); the
//! audio thread keeps copies and mixes on the real clock (Mirror::mix) with today's rules. Local-model draft, reviewed.

use std::collections::HashMap;
use crate::dsound::DSound;
use sim::mem::Mem;
use retro_audio::resample::{Resampler, KernelBank, Quality};

pub enum DsEvent {
    Store { data: u32, bytes: Vec<u8> },
    Write { data: u32, off: u32, bytes: Vec<u8> },
    Voice { id: usize, data: u32, size: u32, channels: u16, bits: u16, block_align: u16, playing: bool, looping: bool, restart: bool, start_pos: u32, volume: i32, pan: i32, freq: u32 },
    /// a released buffer: its voice is never heard again
    Gone { id: usize },
    /// samples no buffer uses any more
    Drop { data: u32 },
}

/// DSEVLOG (diagnostics): one line per event (kind, buffer, region, voice state, a hash of the bytes); none for what only gives
/// memory back, which is nothing the game did
pub fn ev_line(e: &DsEvent) -> Option<String> {
    let h = |b: &[u8]| b.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &x| (h ^ x as u64).wrapping_mul(0x100_0000_01b3));
    Some(match e {
        DsEvent::Gone { .. } | DsEvent::Drop { .. } => return None,
        DsEvent::Store { data, bytes } => format!("store {data:#x} {} {:016x}", bytes.len(), h(bytes)),
        DsEvent::Write { data, off, bytes } => format!("write {data:#x} {off:#x} {} {:016x}", bytes.len(), h(bytes)),
        DsEvent::Voice { id, data, playing, looping, restart, start_pos, volume, pan, freq, .. } => format!("voice {id} {data:#x} {playing} {looping} {restart} {start_pos:#x} {volume} {pan} {freq}"),
    })
}

/// the mixer is paused (silence, voice positions kept): the loading picture's hold stops the game, and the audio with it
pub static PAUSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// the mixer is muted (voices advance, output silent): the background pause, as DirectSound mutes the original's buffers
/// while its window is not in front (they are made without DSBCAPS_GLOBALFOCUS / STICKYFOCUS: flags 0x100e0), so the play
/// cursors and the game's stream refills stay where the original has them on resume
pub static MUTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// frames the audio thread mixes ahead of the output (rplay's retro-audio stream ring, kept full by the engine's
/// update): the sound's fixed delay behind the game. 4096 (93 ms) made speech audibly late behind the picture (0.3.0
/// playtest; measured 2026-12-02 against the EU original under Wine, level start
/// picture to music: original +12 ms, 4096 +118 ms, 1024 +10 ms). At least one device period (one callback takes that
/// many frames at once), a power of two (retro-audio's StreamRing rounds up to one)
pub const STREAM_RING: usize = 1024;
/// the stream ring for a device period of `device` frames (None = unknown); AUDIORING=<frames> overrides (diagnostics)
pub fn stream_ring(device: Option<u32>) -> usize {
    sim::env_var!("AUDIORING").ok().and_then(|v| v.parse::<usize>().ok()).filter(|&n| (64..=65536).contains(&n))
        .unwrap_or_else(|| ring_for(device))
}
/// STREAM_RING, or the device period rounded up to a power of two when that is larger
pub fn ring_for(device: Option<u32>) -> usize {
    STREAM_RING.max(device.map_or(0, |d| (d as usize).next_power_of_two()))
}

#[derive(Default)]
pub struct Sender {
    stores: HashMap<u32, u32>, // data -> size
    sent: HashMap<usize, (bool, bool, u64, u32, i32, i32, u32)>, // (playing, looping, play_start, start_pos, volume, pan, freq)
}

impl Sender {
    pub fn diff(&mut self, ds: &mut DSound, mem: &Mem) -> Vec<DsEvent> {
        let mut events = Vec::new();

        // stores freed by a last Release (their address may come back with other samples)
        for d in ds.dropped.drain(..) { if self.stores.remove(&d).is_some() { events.push(DsEvent::Drop { data: d }); } }
        // Process stores (data buffers)
        for (_, buffer) in ds.buffers.iter() {
            if buffer.primary || buffer.dead || buffer.lost { continue; }
            let data = buffer.data;
            let size = buffer.size;
            
            // Check if this store is new or changed
            match self.stores.get(&data) {
                None => {
                    // New store
                    let mut bytes = Vec::with_capacity(size as usize);
                    for i in 0..size {
                        bytes.push(mem.u8(data + i));
                    }
                    events.push(DsEvent::Store { data, bytes });
                    self.stores.insert(data, size);
                }
                Some(&old_size) => {
                    if old_size != size {
                        // Resized store
                        let mut bytes = Vec::with_capacity(size as usize);
                        for i in 0..size {
                            bytes.push(mem.u8(data + i));
                        }
                        events.push(DsEvent::Store { data, bytes });
                        self.stores.insert(data, size);
                    }
                }
            }
        }

        // Process write events for dirty regions (drained)
        for (_, buffer) in ds.buffers.iter_mut() {
            if buffer.primary || buffer.dead || buffer.lost { buffer.dirty.clear(); continue; }
            let (data, size) = (buffer.data, buffer.size);
            for (off, len) in buffer.dirty.drain(..) {
                if off >= size { continue; }
                let end = off.saturating_add(len).min(size);
                events.push(DsEvent::Write { data, off, bytes: (off..end).map(|k| mem.u8(data + k)).collect() });
            }
        }

        // Process voice events
        let mut gone = Vec::new();
        for (i, buffer) in ds.buffers.iter() {
            if buffer.dead { gone.push(i); }
            if buffer.primary { continue; }
            let current = (buffer.playing, buffer.looping, buffer.play_start, buffer.start_pos, buffer.volume, buffer.pan, buffer.freq);
            let old = self.sent.get(&i).copied();
            if old == Some(current) { continue; }
            // (re)started: Play / SetCurrentPosition set play_start; a voice first seen playing starts too
            let restart = old.map_or(buffer.playing, |o| o.2 != buffer.play_start || (buffer.playing && !o.0));
            events.push(DsEvent::Voice { id: i, data: buffer.data, size: buffer.size, channels: buffer.channels, bits: buffer.bits,
                block_align: buffer.block_align, playing: buffer.playing, looping: buffer.looping, restart, start_pos: buffer.start_pos,
                volume: buffer.volume, pan: buffer.pan, freq: buffer.freq });
            self.sent.insert(i, current);
        }
        for id in gone {
            ds.buffers.remove(id);
            if self.sent.remove(&id).is_some() { events.push(DsEvent::Gone { id }); }
        }
        events
    }
}

pub struct Mirror {
    stores: HashMap<u32, Vec<u8>>,
    voices: std::collections::BTreeMap<usize, V>,   // mixed in the order of their numbers
    bank: KernelBank,
}

struct V {
    data: u32,
    size: u32,
    ch2: bool,
    bits: u16,
    align: u32,
    playing: bool,
    looping: bool,
    volume: i32,
    pan: i32,
    freq: u32,
    rs: Resampler,
    pos: u32,
    fresh: bool,
}

impl Mirror {
    pub fn new() -> Mirror {
        Mirror {
            stores: HashMap::new(),
            voices: Default::default(),
            bank: KernelBank::new(),
        }
    }

    pub fn apply(&mut self, e: DsEvent) {
        match e {
            DsEvent::Store { data, bytes } => {
                self.stores.insert(data, bytes);
            }
            DsEvent::Write { data, off, bytes } => {
                if let Some(store) = self.stores.get_mut(&data) {
                    let off = off as usize;
                    let end = (off + bytes.len()).min(store.len());
                    if off < store.len() {
                        store[off..end].copy_from_slice(&bytes[..end - off]);
                    }
                }
            }
            DsEvent::Voice { id, data, size, channels, bits, block_align, playing, looping, restart, start_pos, volume, pan, freq } => {
                let v = self.voices.entry(id).or_insert_with(|| V { data, size, ch2: channels == 2, bits, align: block_align.max(2) as u32,
                    playing: false, looping, volume, pan, freq, rs: Resampler::default(), pos: start_pos, fresh: true });
                v.data = data; v.size = size; v.ch2 = channels == 2; v.bits = bits; v.align = block_align.max(2) as u32;
                v.playing = playing; v.looping = looping; v.volume = volume; v.pan = pan; v.freq = freq;
                // a restart plays from start_pos with a primed resampler; Stop keeps the position
                if restart { v.pos = start_pos; v.fresh = true; }
            }
            DsEvent::Gone { id } => { self.voices.remove(&id); }
            DsEvent::Drop { data } => { self.stores.remove(&data); }
        }
    }

    pub fn mix(&mut self, out: &mut [f32]) {
        out.iter_mut().for_each(|x| *x = 0.0);
        if PAUSED.load(std::sync::atomic::Ordering::Relaxed) { return; }   // silence, no voice advances
        let bank = &self.bank;
        for v in self.voices.values_mut() {
            if !v.playing || v.bits != 16 || v.size == 0 { continue; }
            let Some(store) = self.stores.get(&v.data) else { continue };
            // a one-shot that played to its end
            if !v.looping && v.pos + v.align > v.size { v.playing = false; continue; }
            let gain = if v.volume <= -10000 { 0.0 } else { 10f32.powf(v.volume as f32 / 2000.0) };
            let (gl, gr) = if v.pan < 0 { (1.0, 10f32.powf(v.pan as f32 / 2000.0)) } else { (10f32.powf(-v.pan as f32 / 2000.0), 1.0) };
            let step = if v.freq == 0 { 44100.0 } else { v.freq as f64 } / 44100.0;
            let (size, align, looping, ch2) = (v.size.min(store.len() as u32), v.align, v.looping, v.ch2);
            if size < 2 { continue; }
            let s16 = |o: u32| -> f32 { let o = o as usize; i16::from_le_bytes([store[o], store[(o + 1) % store.len()]]) as f32 / 32768.0 };
            let read = |pos: &mut u32| -> [f32; 2] {
                if !looping && *pos + align > size { return [0.0; 2]; }
                let o = *pos % size;
                *pos = if looping { (*pos + align) % size } else { *pos + align };
                let l = s16(o);
                [l, if ch2 { s16((o + 2) % size) } else { l }]
            };
            let (rs, pos) = (&mut v.rs, &mut v.pos);
            if v.fresh { rs.reset(); rs.prime(|| read(pos)); v.fresh = false; }
            for k in 0..out.len() / 2 {
                let [l, r] = rs.sample(bank, step, Quality::Sinc);
                rs.advance(step, || read(pos));
                out[2 * k] += l * gain * gl;
                out[2 * k + 1] += r * gain * gr;
            }
        }
        if MUTED.load(std::sync::atomic::Ordering::Relaxed) { out.iter_mut().for_each(|x| *x = 0.0); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_looping_mono_voice() {
        let mut mirror = Mirror::new();
        let mut store = vec![0; 4];
        store[0] = 0x00; store[1] = 0x40; // 16384 in little-endian
        store[2] = 0x00; store[3] = 0x40;
        mirror.stores.insert(0x1000, store);
        
        let event = DsEvent::Voice {
            id: 0,
            data: 0x1000,
            size: 4,
            channels: 1,
            bits: 16,
            block_align: 2,
            playing: true,
            looping: true,
            restart: true,
            start_pos: 0,
            volume: 0,
            pan: 0,
            freq: 44100,
        };
        
        mirror.apply(event);
        
        // Prime the resampler with some initial samples
        let mut buffer = vec![0.0; 2 * 100];
        for _ in 0..10 {
            mirror.mix(&mut buffer);
        }
        
        // Check that we get roughly 0.5 on both channels
        assert!(buffer[0].abs() > 0.45 && buffer[0] < 0.55);
        assert!(buffer[1].abs() > 0.45 && buffer[1] < 0.55);
    }

    #[test]
    fn test_sender_diff() {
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
        let mut sender = Sender::default();
        let events = sender.diff(&mut ds, &mem);
        assert_eq!(events.len(), 2); // Store and Voice
        let events2 = sender.diff(&mut ds, &mem);
        assert_eq!(events2.len(), 0);
    }

    /// a level's worth of samples and 1,000 effects, each played and released, as the game does it: nothing of them stays on either
    /// side; a duplicate still playing keeps its samples and is heard; a new buffer at the old address is sent again
    #[test]
    fn released_sounds_leave_every_list() {
        let (mut ds, mut mem) = (DSound::new(), Mem::default());
        mem.add(0x1000, vec![0; 0x5000]); mem.add(0x10000, vec![0x40; 0x200000]);
        let mut next = 0x10000u32;
        let mut alloc = |_m: &mut Mem, n: u32| { let a = next; next += (n + 15) & !15; a };
        ds.create(&mut mem, &mut alloc, 0x1000);
        let (dev, desc, fmt) = (mem.u32(0x1000), 0x2000, 0x3000);
        mem.set_u32(desc + 8, 0x1000); mem.set_u32(desc + 0x10, fmt);
        mem.set_u16(fmt, 1); mem.set_u16(fmt + 2, 2); mem.set_u32(fmt + 4, 44100); mem.set_u32(fmt + 8, 176400); mem.set_u16(fmt + 0xc, 4); mem.set_u16(fmt + 0xe, 16);
        let (mut sender, mut mirror) = (Sender::default(), Mirror::new());
        ds.call(&mut mem, &mut alloc, dev, 0x0c, &[dev, desc, 0x1004, 0], 0, 100);
        let first = mem.u32(0x1004);
        let mut most = 0;
        for n in 0..1000u64 {
            ds.call(&mut mem, &mut alloc, dev, 0x14, &[dev, first, 0x1008], n, 100);
            let v = mem.u32(0x1008);
            ds.call(&mut mem, &mut alloc, v, 0x30, &[v, 0, 0, 0], n, 100);
            for e in sender.diff(&mut ds, &mem) { mirror.apply(e); }
            most = most.max(mirror.voices.len());
            ds.call(&mut mem, &mut alloc, v, 0x08, &[v], n, 100);
            for e in sender.diff(&mut ds, &mem) { mirror.apply(e); }
        }
        assert_eq!(most, 2, "the effect was there while it played");
        assert_eq!((ds.buffers.count(), sender.sent.len(), mirror.voices.len(), mirror.stores.len()), (1, 1, 1, 1));
        // the first buffer goes while a duplicate plays: the samples stay
        ds.call(&mut mem, &mut alloc, dev, 0x14, &[dev, first, 0x1008], 0, 100);
        let v = mem.u32(0x1008);
        ds.call(&mut mem, &mut alloc, v, 0x30, &[v, 0, 0, 1], 0, 100);
        ds.call(&mut mem, &mut alloc, first, 0x08, &[first], 0, 100);
        for e in sender.diff(&mut ds, &mem) { mirror.apply(e); }
        let mut out = vec![0.0; 400]; mirror.mix(&mut out); mirror.mix(&mut out);
        assert!(out[300] > 0.4, "the duplicate is heard: {}", out[300]);
        ds.call(&mut mem, &mut alloc, v, 0x08, &[v], 0, 100);
        let ev = sender.diff(&mut ds, &mem);
        assert!(ev.iter().all(|e| match e { DsEvent::Gone { .. } | DsEvent::Drop { .. } => ev_line(e).is_none(), _ => ev_line(e).is_some() }));
        for e in ev { mirror.apply(e); }
        assert_eq!((ds.buffers.count(), sender.sent.len(), sender.stores.len(), mirror.voices.len(), mirror.stores.len()), (0, 0, 0, 0, 0));
    }

    /// the delay from the audio thread's mix to the output, measured on the engine as rplay runs it: a stream of
    /// STREAM_RING frames kept full by update() between device-sized renders; a sound mixed while output frame P plays
    /// must be heard within the ring plus one device period after P
    #[test]
    fn stream_ring_delay() {
        use retro_audio::engine::{Engine, EngineConfig, PlayOptions};
        use std::sync::atomic::{AtomicU64, Ordering};
        use std::sync::Arc;
        let period = 512usize;
        let mut lead = Vec::new();
        for ring in [STREAM_RING, 4096] {
            let (mut eng, mut mixer) = Engine::new(EngineConfig { sample_rate: 44100, ..Default::default() });
            // the output position (frames played so far) the source sees when it mixes; it mixes one loud frame at its
            // first pull after 1 s of output, and records the output position at that moment
            let played = Arc::new(AtomicU64::new(0));
            let mixed_at = Arc::new(AtomicU64::new(u64::MAX));
            let (p2, m2) = (played.clone(), mixed_at.clone());
            let mut fired = false;
            let src = move |out: &mut [f32]| -> usize {
                out.iter_mut().for_each(|x| *x = 0.0);
                if !fired && p2.load(Ordering::Relaxed) >= 44100 && !out.is_empty() { out[0] = 0.9; out[1] = 0.9; fired = true; m2.store(p2.load(Ordering::Relaxed), Ordering::Relaxed); }
                out.len() / 2
            };
            eng.play_stream(src, retro_audio::buffer::Channels::Stereo, 44100, ring, PlayOptions::default()).unwrap();
            let mut out = vec![0f32; period * 2];
            let mut heard = None;
            for _ in 0..400 {
                eng.update();
                mixer.render(&mut out, 2);
                let p = played.load(Ordering::Relaxed);
                if heard.is_none() { if let Some(k) = out.chunks(2).position(|f| f[0].abs() > 0.5) { heard = Some(p + k as u64); } }
                played.store(p + period as u64, Ordering::Relaxed);
            }
            let (heard, at) = (heard.expect("impulse never heard"), mixed_at.load(Ordering::Relaxed));
            eprintln!("ring {ring}: mixed while output frame {at} played, heard at output frame {heard}: {} frames = {:.1} ms late", heard - at, (heard - at) as f64 * 1000.0 / 44100.0);
            lead.push(heard - at);
        }
        assert!(lead[0] <= (STREAM_RING + period) as u64, "ring {STREAM_RING}: {} frames late", lead[0]);
        assert!(lead[1] > lead[0], "the old 4096 ring must be later than the new one");
    }

    #[test]
    fn ring_follows_the_device_period() {
        assert_eq!(ring_for(None), STREAM_RING);
        assert_eq!(ring_for(Some(441)), STREAM_RING);    // a 10 ms Windows period
        assert_eq!(ring_for(Some(1024)), 1024);          // PipeWire's default quantum
        assert_eq!(ring_for(Some(1500)), 2048);          // larger periods: the next power of two
        assert_eq!(ring_for(Some(4096)), 4096);
    }
}
