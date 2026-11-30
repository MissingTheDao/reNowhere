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
}

/// DSEVLOG (diagnostics): one line per event (kind, buffer, region, voice state, a hash of the bytes)
pub fn ev_line(e: &DsEvent) -> String {
    let h = |b: &[u8]| b.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &x| (h ^ x as u64).wrapping_mul(0x100_0000_01b3));
    match e {
        DsEvent::Store { data, bytes } => format!("store {data:#x} {} {:016x}", bytes.len(), h(bytes)),
        DsEvent::Write { data, off, bytes } => format!("write {data:#x} {off:#x} {} {:016x}", bytes.len(), h(bytes)),
        DsEvent::Voice { id, data, playing, looping, restart, start_pos, volume, pan, freq, .. } => format!("voice {id} {data:#x} {playing} {looping} {restart} {start_pos:#x} {volume} {pan} {freq}"),
    }
}

#[derive(Default)]
pub struct Sender {
    stores: HashMap<u32, u32>, // data -> size
    sent: Vec<Option<(bool, bool, u64, u32, i32, i32, u32)>>, // (playing, looping, play_start, start_pos, volume, pan, freq)
}

impl Sender {
    pub fn diff(&mut self, ds: &mut DSound, mem: &Mem) -> Vec<DsEvent> {
        let mut events = Vec::new();

        // Process stores (data buffers)
        for buffer in &ds.buffers {
            if buffer.primary { continue; }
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
        for buffer in ds.buffers.iter_mut() {
            if buffer.primary { buffer.dirty.clear(); continue; }
            let (data, size) = (buffer.data, buffer.size);
            for (off, len) in buffer.dirty.drain(..) {
                if off >= size { continue; }
                let end = off.saturating_add(len).min(size);
                events.push(DsEvent::Write { data, off, bytes: (off..end).map(|k| mem.u8(data + k)).collect() });
            }
        }

        // Process voice events
        if self.sent.len() < ds.buffers.len() { self.sent.resize(ds.buffers.len(), None); }
        for (i, buffer) in ds.buffers.iter().enumerate() {
            if buffer.primary { continue; }
            let current = (buffer.playing, buffer.looping, buffer.play_start, buffer.start_pos, buffer.volume, buffer.pan, buffer.freq);
            let old = self.sent[i];
            if old == Some(current) { continue; }
            // (re)started: Play / SetCurrentPosition set play_start; a voice first seen playing starts too
            let restart = old.map_or(buffer.playing, |o| o.2 != buffer.play_start || (buffer.playing && !o.0));
            events.push(DsEvent::Voice { id: i, data: buffer.data, size: buffer.size, channels: buffer.channels, bits: buffer.bits,
                block_align: buffer.block_align, playing: buffer.playing, looping: buffer.looping, restart, start_pos: buffer.start_pos,
                volume: buffer.volume, pan: buffer.pan, freq: buffer.freq });
            self.sent[i] = Some(current);
        }
        events
    }
}

pub struct Mirror {
    stores: HashMap<u32, Vec<u8>>,
    voices: Vec<Option<V>>,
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
            voices: Vec::new(),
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
                if id >= self.voices.len() { self.voices.resize_with(id + 1, || None); }
                let v = self.voices[id].get_or_insert_with(|| V { data, size, ch2: channels == 2, bits, align: block_align.max(2) as u32,
                    playing: false, looping, volume, pan, freq, rs: Resampler::default(), pos: start_pos, fresh: true });
                v.data = data; v.size = size; v.ch2 = channels == 2; v.bits = bits; v.align = block_align.max(2) as u32;
                v.playing = playing; v.looping = looping; v.volume = volume; v.pan = pan; v.freq = freq;
                // a restart plays from start_pos with a primed resampler; Stop keeps the position
                if restart { v.pos = start_pos; v.fresh = true; }
            }
        }
    }

    pub fn mix(&mut self, out: &mut [f32]) {
        out.iter_mut().for_each(|x| *x = 0.0);
        let bank = &self.bank;
        for v in self.voices.iter_mut().flatten() {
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
}
