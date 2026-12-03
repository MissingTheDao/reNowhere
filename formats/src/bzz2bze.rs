//! PS1 level pack (.BZZ) -> PC level pack (.BZE), so the PC code runs a PS1 level unchanged (step: PS1 assets).
//! Model-drafted from tools/ai_specs/bzz2bze_rs.md (local model), review fixes by Claude: f32 vertices and 0x44 strips,
//! per-kind uv tables, the 22/3f offset argument, every input chunk kept, the TMD top map, one conversion per TMD.
//! What changes (everything else is copied): texture references (VRAM page/CLUT -> texture index, uv rescaled to the
//! texture), TIM headers (no VRAM position), TMD vertices and 0x44 strips (i16 -> f32), chunk-4 offsets in the script,
//! and the sound block/bank (no PC counterpart yet: empty). Chunks are re-packed with an all-literal LZ stream.
use std::collections::BTreeMap;
use std::collections::HashMap;
use crate::bze::{chunk_bytes, lz_decode, read_pack, SECTOR};
use crate::loadscript::arg_size;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConvError { BadPack, Lz(u32), MissingChunk(u32), Script(usize), TmdOverlap(usize), C4Overlap(usize), Normals, BankNotAtStart(u32), VoiceLayout(usize) }

/// one problem that did not stop the conversion
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Warning { Pitch { program: usize, tone: usize, pitch: u16 }, Prim { kind: u8, cba: u16, tsb: u16 }, Sprite { cba: u16, tpage: u16 }, RuntimeSlot { section: u8, op: u8 } }

pub struct Report { pub tims: usize, pub warnings: Vec<Warning> }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tim { pub bpp: u32, pub clut: Option<[u16; 4]>, pub clut_at: Option<usize>, pub img: [u16; 4], pub img_at: usize }

fn rd16(b: &[u8], o: usize) -> u16 { u16::from_le_bytes([b[o], b[o + 1]]) }
fn rd32(b: &[u8], o: usize) -> u32 { u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) }
fn rdi16(b: &[u8], o: usize) -> i16 { i16::from_le_bytes([b[o], b[o + 1]]) }
fn wr16(b: &mut [u8], o: usize, v: u16) { b[o..o + 2].copy_from_slice(&v.to_le_bytes()); }
fn wr32(b: &mut [u8], o: usize, v: u32) { b[o..o + 4].copy_from_slice(&v.to_le_bytes()); }

/// primitive kind -> (bytes, grouped)
fn lay(kind: u8) -> Option<(usize, bool)> {
    Some(match kind {
        0x00 | 0x04 => (16, false), 0x08 | 0x0c => (56, false), 0x10 => (20, false),
        0x14 => (16, true), 0x18 => (20, true), 0x1c => (24, true), 0x20 => (28, true), 0x24 => (20, true),
        0x28 => (24, true), 0x48 => (24, true), 0x2c => (32, true), 0x30 => (36, true), 0x34 => (24, true),
        0x38 => (28, true), 0x3c => (32, true), 0x40 => (40, true), 0x4a => (28, true), 0x4c => (28, true),
        0x4e => (32, true), 0x64 => (16, true),
        _ => return None,
    })
}

/// textured kinds: uv byte offsets (u, v alternating), CBA offset, TSB offset
fn tex(kind: u8) -> Option<(&'static [usize], usize, usize)> {
    match kind {
        0x34 | 0x3c => Some((&[4, 5, 8, 9, 12, 13], 6, 10)),
        0x38 | 0x40 => Some((&[4, 5, 8, 9, 12, 13, 14, 15], 6, 10)),
        _ => None,
    }
}

const TMD_REFS: [(u8, u8); 3] = [(0x22, 0x24), (0x20, 0x24), (0x22, 0x40)];
/// chunk-4 references: (section, op) -> index of the offset among the u32 arguments
fn c4_ref(k: (u8, u8)) -> Option<usize> {
    match k { (0x22, 0x24) | (0x20, 0x24) | (0x22, 0x40) | (0x22, 0x25) | (0x36, 0x37) => Some(0), (0x22, 0x3f) => Some(1), _ => None }
}

pub fn lz_literals(data: &[u8]) -> Vec<u8> {
    let n = data.len().max(1) - 1;
    let mut out = vec![0, (n >> 16) as u8, (n >> 8) as u8, n as u8];
    for blk in data.chunks(8) {
        out.push(if blk.len() < 8 { (1u16 << blk.len()) as u8 - 1 } else { 0xff });
        out.extend_from_slice(blk);
    }
    out
}

pub fn write_pack(version: u32, chunks: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let mut hdr = vec![0u8; SECTOR];
    wr32(&mut hdr, 0, version);
    wr32(&mut hdr, 4, chunks.len() as u32);
    let mut body = Vec::new();
    for (i, (kind, data)) in chunks.iter().enumerate() {
        let p = lz_literals(data);
        let alloc = (p.len() + 0x7ff) & !0x7ff;
        wr32(&mut hdr, 8 + 12 * i, *kind);
        wr32(&mut hdr, 12 + 12 * i, p.len() as u32);
        wr32(&mut hdr, 16 + 12 * i, alloc as u32);
        body.extend_from_slice(&p);
        body.resize(body.len() + alloc - p.len(), 0);
    }
    let sum: i32 = hdr[..0x7fc].iter().map(|&b| b as i8 as i32).sum();
    hdr[0x7fc..].copy_from_slice(&sum.to_le_bytes());
    hdr.extend_from_slice(&body);
    hdr
}

/// every script entry: (section, op, argument offset, argument bytes)
pub fn script_entries(b: &[u8]) -> Result<Vec<(u8, u8, usize, usize)>, ConvError> {
    let at = |i: usize| b.get(i).copied().ok_or(ConvError::Script(i));
    let mut ents = Vec::new();
    let mut i = 0;
    if b.starts_with(b"-E") {
        i = 1;
        while at(i)? != b'.' { i += 2; }
        i += 1;
    }
    while at(i)? != b'/' {
        let c = at(i)?;
        i += 1;
        if c == b',' || c == b'K' { continue; }
        if c != b'-' { return Err(ConvError::Script(i - 1)); }
        let code = at(i)?;
        i += 1;
        while at(i)? != b'.' {
            let op = at(i)?;
            let n = arg_size(code, op).ok_or(ConvError::Script(i))?;
            if i + 1 + n > b.len() { return Err(ConvError::Script(i)); }
            ents.push((code, op, i + 1, n));
            i += 1 + n;
        }
        i += 1;
    }
    Ok(ents)
}

/// PS1 texel column inside the texture -> PC u (0 = left edge, else the right edge of that texel), 0..255
pub fn uv_pc(r: i32, w: i32) -> u8 { if r == 0 { 0 } else { ((r + 1) * 256 / w - 1).clamp(0, 255) as u8 } }
/// PS1 texel row -> PC v (bottom-up)
pub fn v_pc(r: i32, h: i32) -> u8 { if r == 0 { 255 } else { (255 - (r + 1) * 256 / h).clamp(0, 255) as u8 } }

/// a run-time texture area: its slot id, VRAM origin (16-bit units) and the box its texels use (w, h, powers of two)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Slot { pub id: u16, pub x: u16, pub y: u16, pub w: i32, pub h: i32 }
/// CBA -> slot
pub type Slots = HashMap<u16, Slot>;
/// the texel origin of a slot inside the texture page `tsb` (x in texels: 4bpp x4, 8bpp x2, 15bpp x1)
fn slot_origin(s: &Slot, tsb: u16) -> (i32, i32) {
    let px = (tsb & 0xf) as i32 * 64;
    let py = ((tsb >> 4) & 1) as i32 * 256;
    let bpp = (tsb >> 7) & 3;
    let m = match bpp { 0 => 4, 1 => 2, _ => 1 };
    ((s.x as i32 - px) * m, s.y as i32 - py)
}
/// smallest power of two >= n (n >= 1)
fn pow2(n: i32) -> i32 {
    if n <= 1 { 1 } else {
        let mut p = 1;
        while p < n { p <<= 1; }
        p
    }
}

pub fn tim_info(c3: &[u8], off: usize) -> Tim {
    let flags = rd32(c3, off + 4);
    let mut o = off + 8;
    let (mut clut, mut clut_at) = (None, None);
    if flags & 8 != 0 {
        clut = Some([rd16(c3, o + 4), rd16(c3, o + 6), rd16(c3, o + 8), rd16(c3, o + 10)]);
        clut_at = Some(o + 4);
        o += rd32(c3, o) as usize;
    }
    Tim { bpp: flags & 7, clut, clut_at, img: [rd16(c3, o + 4), rd16(c3, o + 6), rd16(c3, o + 8), rd16(c3, o + 10)], img_at: o + 4 }
}

/// the TIM with this CLUT and depth whose image holds every texel -> (index, ox, oy, W, H): texel x = ox + u, y = oy + v
pub fn find_tim(tims: &[Tim], cba: u16, tsb: u16, us: &[i32], vs: &[i32]) -> Option<(usize, i32, i32, i32, i32)> {
    let (cx, cy) = ((cba & 0x3f) as i32 * 16, ((cba >> 6) & 0x1ff) as i32);
    let (px, py, tp) = ((tsb & 0xf) as i32 * 64, ((tsb >> 4) & 1) as i32 * 256, ((tsb >> 7) & 3) as u32);
    let mul = match tp { 0 => 4, 1 => 2, _ => 1 };
    for (i, t) in tims.iter().enumerate() {
        if t.bpp != tp { continue; }
        if tp < 2 && t.clut.map_or(true, |c| (c[0] as i32, c[1] as i32) != (cx, cy)) { continue; }
        let (x, y, w, h) = (t.img[0] as i32 * mul, t.img[1] as i32, t.img[2] as i32 * mul, t.img[3] as i32);
        if us.iter().zip(vs).all(|(&u, &v)| x <= px * mul + u && px * mul + u < x + w && y <= py + v && py + v < y + h) {
            return Some((i, px * mul - x, py - y, w, h));
        }
    }
    None
}

fn conv_prim(kind: u8, p: &mut [u8], tims: &[Tim], warn: &mut Vec<Warning>, slots: &mut Slots, collect: bool) {
    if let Some((uvo, to, so)) = tex(kind) {
        let (cba, tsb) = (rd16(p, to), rd16(p, so));
        let us: Vec<i32> = uvo.iter().step_by(2).map(|&o| p[o] as i32).collect();
        let vs: Vec<i32> = uvo.iter().skip(1).step_by(2).map(|&o| p[o] as i32).collect();
        match find_tim(tims, cba, tsb, &us, &vs) {
            Some((i, ox, oy, w, h)) => {
                wr16(p, to, (i + 1) as u16);
                wr16(p, so, (tsb & 0x60) | 0x80);
                for uv in uvo.chunks(2) {
                    p[uv[0]] = uv_pc(ox + p[uv[0]] as i32, w);
                    p[uv[1]] = v_pc(oy + p[uv[1]] as i32, h);
                }
            }
            None => {
                if let Some(&slot) = slots.get(&cba) {
                    if collect {
                        // grow the slot's box
                        let ox = slot_origin(&slot, tsb).0;
                        let oy = slot_origin(&slot, tsb).1;
                        let mut w = slot.w;
                        let mut h = slot.h;
                        for &u in &us {
                            w = w.max(pow2(u - ox + 1));
                        }
                        for &v in &vs {
                            h = h.max(pow2(v - oy + 1));
                        }
                        slots.insert(cba, Slot { id: slot.id, x: slot.x, y: slot.y, w, h });
                    } else {
                        // write slot id and adjusted uvs
                        wr16(p, to, slot.id);
                        wr16(p, so, (tsb & 0x60) | 0x80);
                        let ox = slot_origin(&slot, tsb).0;
                        let oy = slot_origin(&slot, tsb).1;
                        for uv in uvo.chunks(2) {
                            p[uv[0]] = uv_pc(p[uv[0]] as i32 - ox, slot.w);
                            p[uv[1]] = v_pc(p[uv[1]] as i32 - oy, slot.h);
                        }
                    }
                } else if !collect {
                    warn.push(Warning::Prim { kind, cba, tsb });
                }
            }
        }
    } else if kind == 0x64 {
        let (tp, u, v, cba, w, h) = (rd16(p, 6), p[8] as i32, p[9] as i32, rd16(p, 10), rd16(p, 12) as i32, rd16(p, 14) as i32);
        match find_tim(tims, cba, tp, &[u, u + w - 1], &[v, v + h - 1]) {
            Some((i, ox, oy, _, _)) => {
                wr16(p, 6, tp & 0x60);
                p[8] = (ox + u) as u8;
                p[9] = (oy + v) as u8;
                wr16(p, 10, (i + 1) as u16);
            }
            None => {
                if let Some(&slot) = slots.get(&cba) {
                    if !collect {
                        wr16(p, 6, tp & 0x60);
                        p[8] = (u - slot_origin(&slot, tp).0) as u8;
                        p[9] = (v - slot_origin(&slot, tp).1) as u8;
                        wr16(p, 10, slot.id);
                    }
                } else if !collect {
                    warn.push(Warning::Sprite { cba, tpage: tp });
                }
            }
        }
    }
}

/// PS1 TMD at b[off..] -> (PC TMD bytes, PS1 bytes used)
pub fn convert_tmd(b: &[u8], off: usize, tims: &[Tim], warn: &mut Vec<Warning>, slots: &mut Slots, collect: bool) -> Result<(Vec<u8>, usize), ConvError> {
    let nobj = rd32(b, off + 8) as usize;
    let base = off + 12;
    let objs: Vec<[u32; 7]> = (0..nobj).map(|k| core::array::from_fn(|j| rd32(b, base + 28 * k + 4 * j))).collect();
    // old start (relative to base) -> (old length, new bytes)
    let mut segs: BTreeMap<usize, (usize, Vec<u8>)> = BTreeMap::new();
    for o in &objs {
        let [vt, nv, _nt, nn, pt, np, _sc] = o.map(|x| x as usize);
        if nn != 0 { return Err(ConvError::Normals); }
        if nv != 0 && !segs.contains_key(&vt) {
            let mut nb = Vec::with_capacity(16 * nv);
            for i in 0..nv {
                let a = base + vt + 8 * i;
                for j in 0..3 { nb.extend_from_slice(&(rdi16(b, a + 2 * j) as f32).to_le_bytes()); }
                nb.extend_from_slice(&(rd16(b, a + 6) as u32).to_le_bytes());
            }
            segs.insert(vt, (8 * nv, nb));
        }
        if np != 0 && !segs.contains_key(&pt) {
            let mut p = base + pt;
            let mut left = np as i64;
            let mut nb = Vec::new();
            // cull groups (kinds 0/4/8/0xc) skip the prims they cover by a word count at +4 (0x40fe90: u32 for 0/4, u16
            // for 8/0xc); the PC packs carry it for the PC prim sizes (0x44 strips grow), so it is recomputed from the
            // old -> new offset of every prim start (fix 2026-11-30: a stale skip left the walker spinning)
            let mut at: BTreeMap<usize, usize> = BTreeMap::new();
            let mut groups: Vec<(usize, usize, u8)> = Vec::new();
            while left > 0 {
                let (cnt, kind) = (rd16(b, p) as usize, b[p + 3]);
                at.insert(p, nb.len());
                if matches!(kind, 0x00 | 0x04 | 0x08 | 0x0c) { groups.push((p, nb.len(), kind)); }
                if kind == 0x44 {
                    nb.extend_from_slice(&b[p..p + 4]);
                    for i in 0..cnt {
                        for j in 0..3 { nb.extend_from_slice(&(rdi16(b, p + 4 + 8 * i + 2 * j) as f32).to_le_bytes()); }
                    }
                    p += cnt * 8 + 4;
                    left -= 1;
                    continue;
                }
                let (sz, grouped) = lay(kind).ok_or(ConvError::TmdOverlap(p))?;
                let n = if grouped { cnt } else { 1 };
                for j in 0..n {
                    let mut prim = b[p + j * sz..p + (j + 1) * sz].to_vec();
                    conv_prim(kind, &mut prim, tims, warn, slots, collect);
                    nb.extend_from_slice(&prim);
                }
                p += n * sz;
                left -= n as i64;
            }
            at.insert(p, nb.len());
            for (op, np, kind) in groups {
                let wide = matches!(kind, 0x00 | 0x04);
                let words = if wide { rd32(b, op + 4) as usize } else { rd16(b, op + 4) as usize };
                let t = *at.get(&(op + 4 * words)).ok_or(ConvError::TmdOverlap(op))?;
                let w = (t - np) / 4;
                if wide { nb[np + 4..np + 8].copy_from_slice(&(w as u32).to_le_bytes()); }
                else { nb[np + 4..np + 6].copy_from_slice(&(w as u16).to_le_bytes()); }
            }
            segs.insert(pt, (p - base - pt, nb));
        }
    }
    let hdr_end = 28 * nobj;
    let mut out = b[off..base + hdr_end].to_vec();
    let mut omap: BTreeMap<usize, u32> = BTreeMap::new();
    let mut cur = hdr_end;
    for (&s, (l, nb)) in &segs {
        if s < cur { return Err(ConvError::TmdOverlap(off + s)); }
        out.extend_from_slice(&b[base + cur..base + s]);
        omap.insert(s, (out.len() - 12) as u32);
        out.extend_from_slice(nb);
        cur = s + l;
    }
    let end = (out.len() - 12) as u32;
    omap.insert(cur, end);
    let m = |t: usize| omap.get(&t).copied().or(if t <= hdr_end { Some(t as u32) } else { None });
    for (k, o) in objs.iter().enumerate() {
        let [vt, nv, nt, nn, pt, np, sc] = *o;
        let nvt = if nv != 0 { m(vt as usize) } else { Some(end) };
        let npt = if np != 0 { m(pt as usize) } else { Some(end) };
        let nnt = omap.get(&(nt as usize)).copied();
        let (Some(nvt), Some(npt), Some(nnt)) = (nvt, npt, nnt) else { return Err(ConvError::TmdOverlap(off + 12 + 28 * k)) };
        for (j, v) in [nvt, nv, nnt, nn, npt, np, sc].into_iter().enumerate() { wr32(&mut out, 12 + 28 * k + 4 * j, v); }
    }
    Ok((out, 12 + cur))
}

/// what to take from the PS1 pack (the rest stays as the PS1 has it)
#[derive(Debug, Clone, Copy)]
pub struct Options { pub sound: bool }

pub fn convert(ps1: &[u8]) -> Result<(Vec<u8>, Report), ConvError> { convert_with(ps1, Options { sound: true }) }

pub fn convert_with(ps1: &[u8], opts: Options) -> Result<(Vec<u8>, Report), ConvError> {
    let pack = read_pack(ps1).ok_or(ConvError::BadPack)?;
    let mut chunks: Vec<(u32, Vec<u8>)> = Vec::new();
    for e in &pack.chunks {
        let raw = chunk_bytes(ps1, e).ok_or(ConvError::MissingChunk(e.kind))?;
        chunks.push((e.kind, lz_decode(raw).map_err(|_| ConvError::Lz(e.kind))?.0));
    }
    let take = |k: u32, ch: &mut Vec<(u32, Vec<u8>)>| ch.iter_mut().find(|c| c.0 == k).map(|c| std::mem::take(&mut c.1)).ok_or(ConvError::MissingChunk(k));
    let mut c1 = take(1, &mut chunks)?;
    let mut c3 = take(3, &mut chunks)?;
    let c4 = take(4, &mut chunks)?;
    let ents = script_entries(&c1)?;
    let args = |c1: &[u8], e: &(u8, u8, usize, usize)| -> Vec<u32> { (0..e.3 / 4).map(|i| rd32(c1, e.2 + 4 * i)).collect() };
    let put = |c1: &mut [u8], e: &(u8, u8, usize, usize), a: &[u32]| for (i, &v) in a.iter().enumerate() { wr32(c1, e.2 + 4 * i, v) };
    let mut warnings = Vec::new();

    // textures: the list in script order, id = position + 1 (0 is no texture); PC TIM headers carry no VRAM position
    let mut tims = Vec::new();
    for e in ents.iter().filter(|e| (e.0, e.1) == (0x29, 0x2a)) {
        let a = args(&c1, e);
        tims.push(tim_info(&c3, a[0] as usize));
        put(&mut c1, e, &[a[0], tims.len() as u32]);   // id = position + 1: id 0 is never a texture in a PC pack
    }
    for t in &tims {
        if let Some(at) = t.clut_at { wr32(&mut c3, at, 0); }
        wr32(&mut c3, t.img_at, 0);
    }
    // sound: the PS1 program/tone table (chunk-4 head) -> PC table; the PS1 SPU ADPCM bank (chunk-3 head) -> AIFF bank
    let mut blk_len = None;
    let mut bank_ref = None;
    for e in &ents {
        match (e.0, e.1) {
            (0x00, 0x01) => blk_len = Some(args(&c1, e)[1] as usize),
            (0x00, 0x02) => bank_ref = Some(*e),
            _ => {}
        }
    }
    let mut snd_tab = None;
    if let Some(l) = blk_len.filter(|_| opts.sound) {
        let (tab, samp, inexact) = crate::ps1sound::pc_table(&c4[..l]);
        warnings.extend(inexact.into_iter().map(|(p, t, pitch)| Warning::Pitch { program: p, tone: t, pitch }));
        if let Some(e) = bank_ref {
            let a = args(&c1, &e);
            if a[0] != 0 { return Err(ConvError::BankNotAtStart(a[0])); }
            let len = a[1] as usize;
            let mut nb = crate::ps1sound::pc_bank(&c3[..len], &samp);
            while nb.len() % 4 != 0 { nb.push(0); }
            let shift = nb.len() as i64 - len as i64;
            let mut n3 = nb.clone();
            n3.extend_from_slice(&c3[len..]);
            c3 = n3;
            for e in &ents {
                let mut b = args(&c1, e);
                match (e.0, e.1) {
                    (0x29, 0x2a) => { b[0] = (b[0] as i64 + shift) as u32; put(&mut c1, e, &b); }
                    (0x49, 0x4a) => { for v in b.iter_mut().step_by(2) { *v = (*v as i64 + shift) as u32; } put(&mut c1, e, &b); }
                    _ => {}
                }
            }
            put(&mut c1, &e, &[0, nb.len() as u32]);
        }
        snd_tab = Some(tab);
    } else if let Some(e) = bank_ref {
        let o = args(&c1, &e)[0] as usize;
        wr32(&mut c3, o, 0);
    }
    // per-language voice banks: 00/4c (tables) and 00/4d (banks), one pair per language chunk (kinds 6,5,7,8,9,10)
    let e4c = ents.iter().find(|e| (e.0, e.1) == (0x00, 0x4c)).copied();
    let e4d = ents.iter().find(|e| (e.0, e.1) == (0x00, 0x4d)).copied();
    if let (true, Some(e4c), Some(e4d)) = (opts.sound, e4c, e4d) {
        let (a4c, a4d) = (args(&c1, &e4c), args(&c1, &e4d));
        let (mut n4c, mut n4d) = (a4c.clone(), a4d.clone());
        for (li, kind) in [6u32, 5, 7, 8, 9, 10].into_iter().enumerate() {
            let Some(c) = chunks.iter_mut().find(|c| c.0 == kind) else { continue };
            let (to, tl, bo, bl) = (a4c[2 * li] as usize, a4c[2 * li + 1] as usize, a4d[2 * li] as usize, a4d[2 * li + 1] as usize);
            if to != 0 || bo < tl || bo + bl > c.1.len() { return Err(ConvError::VoiceLayout(li)); }
            let (mut tab, samp, inexact) = crate::ps1sound::pc_table(&c.1[..tl]);
            warnings.extend(inexact.into_iter().map(|(p, t, pitch)| Warning::Pitch { program: p, tone: t, pitch }));
            let nb = crate::ps1sound::pc_bank(&c.1[bo..bo + bl], &samp);
            while tab.len() % 4 != 0 { tab.push(0); }
            n4c[2 * li..2 * li + 2].copy_from_slice(&[0, tab.len() as u32]);
            n4d[2 * li..2 * li + 2].copy_from_slice(&[tab.len() as u32, nb.len() as u32]);
            tab.extend_from_slice(&nb);
            c.1 = tab;
        }
        put(&mut c1, &e4c, &n4c);
        put(&mut c1, &e4d, &n4d);
    }
    // chunk 4: the sound block, then every referenced region in order, TMDs converted
    let mut regions: BTreeMap<usize, bool> = BTreeMap::new();
    for e in &ents {
        if let Some(i) = c4_ref((e.0, e.1)) {
            regions.entry(args(&c1, e)[i] as usize).or_insert(TMD_REFS.contains(&(e.0, e.1)));
        }
    }
    // run-time texture slots (ops 0b/0c in actor sections 07/08/0a): PS1 0b = the area's VRAM origin, 0c = its CLUT;
    // PC 0b = (slot id, 0), 0c = (0, 0), the ids are the gaps of its texture-id list (2026-12-01: a raw PS1 x read as
    // an id linked real texture chains into a cycle in 0x4247a0)
    let mut slots = Slots::new();
    let mut by_xy: BTreeMap<(u16, u16), u16> = BTreeMap::new();
    for (i, e) in ents.iter().enumerate() {
        if e.1 != 0x0b || !matches!(e.0, 0x07 | 0x08 | 0x0a) { continue; }
        // the next entry of the same section, if the section continues
        let next = ents.get(i + 1).filter(|n| n.0 == e.0 && n.1 == 0x0c);
        let Some(next) = next else { warnings.push(Warning::RuntimeSlot { section: e.0, op: e.1 }); continue };
        let (x, y, cx, cy) = (rd16(&c1, e.2), rd16(&c1, e.2 + 2), rd16(&c1, next.2), rd16(&c1, next.2 + 2));
        let n = by_xy.len();
        let id = *by_xy.entry((x, y)).or_insert((tims.len() + n + 1) as u16);
        slots.entry((cy << 6) | (cx >> 4)).or_insert(Slot { id, x, y, w: 1, h: 1 });
        wr16(&mut c1, e.2, id);
        wr16(&mut c1, e.2 + 2, 0);
        wr16(&mut c1, next.2, 0);
        wr16(&mut c1, next.2 + 2, 0);
    }
    // collect pass before the chunk-4 rebuild
    for (&o, &is_tmd) in &regions {
        if is_tmd {
            convert_tmd(&c4, o, &tims, &mut Vec::new(), &mut slots, true)?;
        }
    }
    let mut new4 = Vec::new();
    let mut omap: BTreeMap<usize, (u32, u32)> = BTreeMap::new();   // old offset -> (new offset, new TMD length)
    let mut cur = 0;
    if let Some(l) = blk_len { new4.extend_from_slice(snd_tab.as_deref().unwrap_or(&[0; 4])); cur = l; }
    for (&o, &is_tmd) in &regions {
        if o < cur { return Err(ConvError::C4Overlap(o)); }
        new4.extend_from_slice(&c4[cur..o]);
        while new4.len() % 4 != 0 { new4.push(0); }
        let at = new4.len() as u32;
        if is_tmd {
            let (t, used) = convert_tmd(&c4, o, &tims, &mut warnings, &mut slots, false)?;
            omap.insert(o, (at, t.len() as u32));
            new4.extend_from_slice(&t);
            cur = o + used;
        } else {
            omap.insert(o, (at, 0));
            cur = o;
        }
    }
    new4.extend_from_slice(&c4[cur..]);
    for e in &ents {
        let k = (e.0, e.1);
        let mut a = args(&c1, e);
        if k == (0x00, 0x01) {
            put(&mut c1, e, &[0, snd_tab.as_ref().map_or(4, |t| t.len() as u32)]);
        } else if let Some(i) = c4_ref(k) {
            let (at, len) = omap[&(a[i] as usize)];
            a[i] = at;
            if TMD_REFS.contains(&k) { a[i + 1] = len; }
            put(&mut c1, e, &a);
        }
    }
    for c in chunks.iter_mut() {
        match c.0 { 1 => c.1 = std::mem::take(&mut c1), 3 => c.1 = std::mem::take(&mut c3), 4 => c.1 = std::mem::take(&mut new4), _ => {} }
    }
    Ok((write_pack(pack.version, &chunks), Report { tims: tims.len(), warnings }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bze::lz_decode;

    #[test]
    fn lz_literals_round_trip() {
        for n in [1usize, 8, 9, 100] {
            let d: Vec<u8> = (0..n).map(|i| (i * 7) as u8).collect();
            assert_eq!(lz_decode(&lz_literals(&d)).unwrap().0, d);
        }
    }

    #[test]
    fn uv_rules() {
        assert_eq!([uv_pc(0, 32), uv_pc(16, 32), uv_pc(31, 32), uv_pc(340, 512)], [0, 135, 255, 169]);
        assert_eq!([v_pc(0, 32), v_pc(15, 32), v_pc(31, 32), v_pc(127, 128)], [255, 127, 0, 0]);
    }

    #[test]
    fn cull_group_skip_follows_wider_strips() {
        // one object: 1 vertex at 28, prims at 36: a kind-0 cull group (16 B, skip 7 words = itself + the strip) and a
        // 1-vertex 0x44 strip (4 + 8 B); the PC strip is 4 + 12 B, so the group must skip 8 words
        let mut b = vec![0u8; 12 + 64];
        b[8] = 1;
        for (j, v) in [28u32, 1, 64, 0, 36, 2, 0].into_iter().enumerate() { wr32(&mut b, 12 + 4 * j, v); }
        wr32(&mut b, 12 + 36, 1);
        wr32(&mut b, 12 + 36 + 4, 7);
        b[12 + 52] = 1;
        b[12 + 55] = 0x44;
        let (out, used) = convert_tmd(&b, 0, &[], &mut Vec::new(), &mut Slots::new(), false).unwrap();
        assert_eq!(used, b.len());
        let g = 12 + 44;
        assert_eq!((out[g + 3], rd32(&out, g + 4), out[g + 16 + 3]), (0x00, 8, 0x44));
        assert_eq!(rd32(&out, 12 + 8), 76);   // normals top = the new end (28 + 16 vertex + 16 group + 16 strip)
    }

    #[test]
    fn script_walk() {
        let mut s = b"-E\x00.,-\x29\x2a".to_vec();
        s.extend_from_slice(&[0; 8]);
        s.extend_from_slice(b"./");
        assert_eq!(script_entries(&s).unwrap(), vec![(0x29, 0x2a, 8, 8)]);
    }

    #[test]
    fn slot_origin_and_pow2() {
        assert_eq!(pow2(1), 1);
        assert_eq!(pow2(17), 32);
        assert_eq!(pow2(32), 32);
        let slot = Slot { id: 0, x: 464, y: 32, w: 1, h: 1 };
        assert_eq!(slot_origin(&slot, 7), (64, 32));
        let slot = Slot { id: 0, x: 296, y: 480, w: 1, h: 1 };
        assert_eq!(slot_origin(&slot, 0x14), (160, 224));
    }

    #[test]
    fn slot_prim_gets_slot_id() {
        let mut p = vec![0; 32];
        p[3] = 0x3c;
        wr16(&mut p, 6, 0x76c0);
        wr16(&mut p, 10, 7);
        p[4] = 64;
        p[5] = 32;
        p[8] = 95;
        p[9] = 32;
        p[12] = 64;
        p[13] = 63;
        let mut slots = Slots::new();
        slots.insert(0x76c0, Slot { id: 381, x: 464, y: 32, w: 32, h: 32 });
        let mut warnings = Vec::new();
        conv_prim(0x3c, &mut p, &[], &mut warnings, &mut slots, false);
        assert_eq!(rd16(&p, 6), 381);
        assert_eq!(rd16(&p, 10), 0x80);
        assert_eq!(p[4], 0);
        assert_eq!(p[5], 255);
        assert_eq!(p[8], 255);
        assert_eq!(p[13], 0);
    }
}
