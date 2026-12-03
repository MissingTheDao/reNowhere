//! "PS1 speech" (decision 2026-11-30): a verified PS1 clip plays in place of the PC speech stream as a host DirectSound
//! buffer at the clip's own rate (37.8 kHz stereo XA, decoded losslessly from the importer's sidecar); the audio mirror
//! resamples it like every buffer. The speech stream calls of 0x41e2b0 (struct 0x5532a0) reach these methods first
//! (tools/c2rs_calls/loader.py); without the toggle, a sidecar, or a verified clip (an empty one, e.g. clip 32) every call
//! returns "not taken" and the PC stream runs unchanged.
//! Model-drafted from tools/ai_specs/ps1voice_rs.md (local model); review fixes by Claude: crate paths, out-pointers in
//! game memory (not Rust locals), the cache check, the timer length from the sidecar sizes (no decode).
use crate::dsound::Kind;
use crate::renderhost::RenderHost;
use formats::ps1speech::{format, parse, XaDecoder};
use sim::features::{on, Feature};
use sim::mem::Mem;

const STREAM: u32 = 0x5532a0;
const AREA: usize = 2304;

#[derive(Default)]
pub struct Ps1Speech {
    /// the loaded sidecar and its language
    sidecar: Option<(u8, Vec<u8>)>,
    /// the PS1 clip playing in place of the PC stream
    voice: Option<Voice>,
}

/// the buffer object; the heap block holding the descriptor (+0), the out pointer (+0x20), a status word (+0x24 after
/// the format at +0x28)
struct Voice { obj: u32, desc: u32 }

impl RenderHost {
    /// the sidecar of a language (loaded once), if the toggle is on and the file is there
    fn ps1_sidecar(&mut self, lang: u8) -> Option<&[u8]> {
        if !on(Feature::Ps1Speech) { return None; }
        if self.io.ps1speech.sidecar.as_ref().map(|s| s.0) != Some(lang) {
            let p = self.io.game_root().join("ps1speech").join(format!("speech{lang:02}.rnxa"));
            let data = std::fs::read(p).ok()?;
            self.io.ps1speech.sidecar = Some((lang, data));
        }
        self.io.ps1speech.sidecar.as_ref().map(|s| s.1.as_slice())
    }

    /// (channels, rate, areas) of a verified clip: None when it is missing or empty (not verified)
    fn ps1_clip_info(&mut self, lang: u8, k: usize) -> Option<(u16, u32, usize)> {
        let side = parse(self.ps1_sidecar(lang)?).ok()?;
        let clip = side.clips.get(k).filter(|c| !c.is_empty())?;
        let (rate, ch) = format(side.coding);
        Some((ch, rate, clip.len() / AREA))
    }

    fn ps1_clip(&mut self, lang: u8, k: usize) -> Option<(u16, u32, Vec<i16>)> {
        let (ch, rate, _) = self.ps1_clip_info(lang, k)?;
        let side = parse(self.ps1_sidecar(lang)?).ok()?;
        let mut dec = XaDecoder::new(ch == 2);
        let mut pcm = Vec::new();
        for area in side.clips[k].chunks_exact(AREA) { dec.sector(area, &mut pcm); }
        Some((ch, rate, pcm))
    }

    fn lang_and_clip(m: &Mem) -> Option<(u8, usize)> {
        let id = m.u8(0x4b322e);
        // the speech language (crate::loadio::speech_lang: the game's, or English with "English speech")
        (id >= 2).then(|| (crate::loadio::speech_lang(m) as u8, (id - 2) as usize))
    }

    pub fn r_speech_open(&mut self, m: &mut Mem, s: u32) -> Option<u32> {
        if s != STREAM { return None; }
        let (lang, k) = Self::lang_and_clip(m)?;
        let (ch, rate, pcm) = self.ps1_clip(lang, k)?;
        let device = self.io.ds.objects.iter().find(|(_, v)| matches!(v, Kind::Device)).map(|(o, _)| *o)?;
        self.r_speech_stop(m, s);
        let desc = self.io.heap_alloc(m, 0x40);
        let fmt = desc + 0x28;
        m.set_u32(desc, 0x24);
        m.set_u32(desc + 4, 0xe0);
        m.set_u32(desc + 8, (pcm.len() * 2) as u32);
        m.set_u32(desc + 0xc, 0);
        m.set_u32(desc + 0x10, fmt);
        m.set_u16(fmt, 1);
        m.set_u16(fmt + 2, ch);
        m.set_u32(fmt + 4, rate);
        m.set_u32(fmt + 8, rate * ch as u32 * 2);
        m.set_u16(fmt + 0xc, ch * 2);
        m.set_u16(fmt + 0xe, 16);
        m.set_u16(fmt + 0x10, 0);
        m.set_u32(desc + 0x20, 0);
        self.r_com_call(m, device, 0x0c, &[device, desc, desc + 0x20, 0]);
        let obj = m.u32(desc + 0x20);
        let Some(&Kind::Buffer(i)) = self.io.ds.objects.get(&obj) else { self.io.heap_free(m, desc); return None };
        let data = self.io.ds.buffers[i].data;
        for (j, &x) in pcm.iter().enumerate() { m.set_u16(data + 2 * j as u32, x as u16); }
        // the buffer reached the audio mirror empty when it was created: send the samples as a written region (as Unlock)
        let b = &mut self.io.ds.buffers[i];
        b.dirty.push((0, b.size));
        self.io.ds.changed = true;
        // the PC stream's volume and pan (set when the game made the speech stream)
        if let Some(Kind::Buffer(pi)) = self.io.ds.objects.get(&m.u32(s + 0x6c)) {
            let (vol, pan) = (self.io.ds.buffers[*pi].volume, self.io.ds.buffers[*pi].pan);
            self.r_com_call(m, obj, 0x3c, &[obj, vol as u32]);
            self.r_com_call(m, obj, 0x40, &[obj, pan as u32]);
        }
        if self.io.log { eprintln!("[ps1voice] clip {k} language {lang}: {} frames at {rate} Hz", pcm.len() / ch as usize); }
        self.io.ps1speech.voice = Some(Voice { obj, desc });
        Some(0)
    }

    pub fn r_speech_play(&mut self, m: &mut Mem, s: u32) -> bool {
        let Some(obj) = self.io.ps1speech.voice.as_ref().filter(|_| s == STREAM).map(|v| v.obj) else { return false };
        self.r_com_call(m, obj, 0x30, &[obj, 0, 0, 0]);
        true
    }

    pub fn r_speech_fill(&mut self, _m: &mut Mem, s: u32) -> Option<u32> {
        (s == STREAM && self.io.ps1speech.voice.is_some()).then_some(0)
    }

    pub fn r_speech_done(&mut self, m: &mut Mem, s: u32) -> Option<u32> {
        let (obj, desc) = self.io.ps1speech.voice.as_ref().filter(|_| s == STREAM).map(|v| (v.obj, v.desc))?;
        m.set_u32(desc + 0x24, 0);
        self.r_com_call(m, obj, 0x24, &[obj, desc + 0x24]);
        if m.u32(desc + 0x24) & 1 != 0 { return Some(0); }
        if self.io.log { eprintln!("[ps1voice] done"); }
        self.r_speech_stop(m, s);
        Some(1)
    }

    pub fn r_speech_stop(&mut self, m: &mut Mem, s: u32) -> bool {
        if s != STREAM { return false; }
        let Some(v) = self.io.ps1speech.voice.take() else { return false };
        if self.io.log { eprintln!("[ps1voice] stop state {} {:x?}", m.u8(0x4b2277), sim::gen::CALLS.with(|c| c.borrow().clone())); }
        self.r_com_call(m, v.obj, 0x48, &[v.obj]);
        self.r_com_call(m, v.obj, 0x08, &[v.obj]);
        self.io.heap_free(m, v.desc);
        true
    }

    /// the fallback timer's clip size: the PS1 clip's duration in PC bytes (0x45c968 bytes per second)
    pub fn r_speech_len(&mut self, m: &mut Mem, lang: u32, id: u32) -> Option<u32> {
        if id < 2 { return None; }
        let (ch, rate, areas) = self.ps1_clip_info(lang as u8, (id - 2) as usize)?;
        let frames = areas as u64 * 4032 / ch as u64;
        Some((frames * m.u32(0x45c968) as u64 / rate as u64) as u32)
    }
}
