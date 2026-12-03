//! "PS1 sounds": the PS1's sound tables and samples in a PC level pack. Every other byte of the PC pack stays: each
//! PC-used slot takes the PS1 slot at the same (program, tone) (mapping from the decompiles), a slot only the PC uses
//! keeps its PC sample; the bank holds only the referenced samples; it replaces the PC bank in place and the chunk-3
//! offsets behind it (textures 29/2a, text 49/4a: the only chunk-3 references) shift. Level sfx: table 00/01 (chunk 4),
//! bank 00/02 (chunk 3); voices: 00/4c + 00/4d per language chunk (kinds 6,5,7,8,9,10). Changed chunks are re-packed
//! with crate::lzenc, unchanged ones keep their packed bytes.
//! Spec tools/ai_specs/ps1transplant_rs.md; the local model's draft was unusable (packed bytes read as data, chunk-1 edits
//! lost), rewritten by Claude from the reference prototype.
use crate::bze::{chunk_bytes, lz_decode, read_pack};
use crate::bzz2bze::script_entries;
use crate::lzenc::lz_encode;
use crate::ps1sound::{pc_bank, pc_table};
use std::collections::{BTreeSet, HashMap};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransplantError { BadPack(&'static str), Lz(u32), Script, Layout(&'static str) }

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report { pub ps1_slots: usize, pub pc_kept: usize, pub dropped: usize, pub sfx: bool, pub voice: usize }

const LANG_KINDS: [u32; 6] = [6, 5, 7, 8, 9, 10];
type Ent = (u8, u8, usize, usize);

fn le32(b: &[u8], o: usize) -> u32 { u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) }

struct Unpacked { version: u32, order: Vec<u32>, data: HashMap<u32, Vec<u8>>, packed: HashMap<u32, Vec<u8>> }

fn unpack(d: &[u8], what: &'static str) -> Result<Unpacked, TransplantError> {
    let p = read_pack(d).ok_or(TransplantError::BadPack(what))?;
    let mut u = Unpacked { version: p.version, order: Vec::new(), data: HashMap::new(), packed: HashMap::new() };
    for e in &p.chunks {
        let raw = chunk_bytes(d, e).ok_or(TransplantError::BadPack(what))?;
        u.data.insert(e.kind, lz_decode(raw).map_err(|_| TransplantError::Lz(e.kind))?.0);
        u.packed.insert(e.kind, raw.to_vec());
        u.order.push(e.kind);
    }
    Ok(u)
}

fn args(c1: &[u8], e: &Ent) -> Vec<u32> { (0..e.3 / 4).map(|i| le32(c1, e.2 + 4 * i)).collect() }
fn put(c1: &mut [u8], e: &Ent, a: &[u32]) { for (i, v) in a.iter().enumerate() { c1[e.2 + 4 * i..e.2 + 4 * i + 4].copy_from_slice(&v.to_le_bytes()); } }
fn find(ents: &[Ent], c1: &[u8], key: (u8, u8)) -> Option<(Vec<u32>, Ent)> {
    ents.iter().find(|e| (e.0, e.1) == key).map(|e| (args(c1, e), *e))
}
fn range(c: &[u8], o: u32, l: u32) -> Result<&[u8], TransplantError> {
    c.get(o as usize..o as usize + l as usize).ok_or(TransplantError::Layout("range"))
}

/// AIFF entries of a bank: u32 count, u32 offsets, entries ("FORM", u32 BE size)
pub fn bank_entries(b: &[u8]) -> Vec<Vec<u8>> {
    if b.len() < 4 { return Vec::new(); }
    (0..le32(b, 0) as usize).filter_map(|k| {
        let o = le32(b, 4 + 4 * k) as usize;
        let sz = u32::from_be_bytes(b.get(o + 4..o + 8)?.try_into().ok()?) as usize;
        b.get(o..o + 8 + sz).map(|x| x.to_vec())
    }).collect()
}

pub fn build_bank(ents: &[Vec<u8>]) -> Vec<u8> {
    let mut out = (ents.len() as u32).to_le_bytes().to_vec();
    let mut off = 4 + 4 * ents.len() as u32;
    for e in ents { out.extend_from_slice(&off.to_le_bytes()); off += e.len() as u32; }
    for e in ents { out.extend_from_slice(e); }
    out
}

/// -> (new table, same size as the PC table; new bank)
fn merge(pc_tab: &[u8], pc_bank_bytes: &[u8], ps1_blk: &[u8], ps1_bank_bytes: &[u8], rep: &mut Report) -> (Vec<u8>, Vec<u8>) {
    let (ps1_tab, samp, _) = pc_table(ps1_blk);
    let mut ents = bank_entries(&pc_bank(ps1_bank_bytes, &samp));
    let pc_ents = bank_entries(pc_bank_bytes);
    let (n, pn) = (le32(pc_tab, 0) as usize, le32(&ps1_tab, 0) as usize);
    let mut new = pc_tab.to_vec();
    let mut extra: HashMap<usize, usize> = HashMap::new();
    for i in 0..n * 16 {
        let o = 4 + 8 * i;
        let s = &pc_tab[o..o + 8];
        if s == [0u8; 8] { continue; }
        let ps: &[u8] = if i / 16 < pn { &ps1_tab[o..o + 8] } else { &[0u8; 8] };
        if ps != [0u8; 8] {
            new[o..o + 8].copy_from_slice(ps);
            rep.ps1_slots += 1;
        } else {
            // only the PC has this sound: keep its sample
            let k = u16::from_le_bytes([s[0], s[1]]) as usize - 1;
            let idx = *extra.entry(k).or_insert_with(|| { ents.push(pc_ents[k].clone()); ents.len() });
            new[o..o + 2].copy_from_slice(&(idx as u16).to_le_bytes());
            new[o + 2..o + 8].copy_from_slice(&s[2..8]);
            rep.pc_kept += 1;
        }
    }
    // keep only the referenced samples, renumbered in first-use order
    let mut used: HashMap<usize, usize> = HashMap::new();
    let mut out = Vec::new();
    for i in 0..n * 16 {
        let o = 4 + 8 * i;
        if new[o..o + 8] == [0u8; 8] { continue; }
        let k = u16::from_le_bytes([new[o], new[o + 1]]) as usize - 1;
        let idx = *used.entry(k).or_insert_with(|| { out.push(ents[k].clone()); out.len() });
        new[o..o + 2].copy_from_slice(&(idx as u16).to_le_bytes());
    }
    rep.dropped += ents.len() - out.len();
    (new, build_bank(&out))
}

/// c[..off] + bank (zero padded to 4) + c[off + old_len..] -> (chunk, shift for offsets behind the old range)
pub fn splice(c: &[u8], off: usize, old_len: usize, nb: &[u8]) -> (Vec<u8>, i64) {
    let mut b = nb.to_vec();
    while b.len() % 4 != 0 { b.push(0); }
    let shift = b.len() as i64 - old_len as i64;
    let mut out = c[..off].to_vec();
    out.extend_from_slice(&b);
    out.extend_from_slice(&c[off + old_len..]);
    (out, shift)
}

pub fn transplant(pc: &[u8], ps1: &[u8]) -> Result<Option<(Vec<u8>, Report)>, TransplantError> {
    let mut u = unpack(pc, "PC pack")?;
    let s = unpack(ps1, "PS1 pack")?;
    let mut rep = Report::default();
    let mut c1 = u.data.get(&1).cloned().ok_or(TransplantError::BadPack("chunk 1"))?;
    let p1 = s.data.get(&1).ok_or(TransplantError::BadPack("PS1 chunk 1"))?;
    let ents = script_entries(&c1).map_err(|_| TransplantError::Script)?;
    let pents = script_entries(p1).map_err(|_| TransplantError::Script)?;
    let mut changed: BTreeSet<u32> = BTreeSet::new();

    if let (Some((a1, _)), Some((a2, e2)), Some((q1, _)), Some((q2, _))) =
        (find(&ents, &c1, (0, 1)), find(&ents, &c1, (0, 2)), find(&pents, p1, (0, 1)), find(&pents, p1, (0, 2))) {
        let (c3, c4) = (&u.data[&3], &u.data[&4]);
        let (s3, s4) = (s.data.get(&3).ok_or(TransplantError::BadPack("PS1 chunk 3"))?, s.data.get(&4).ok_or(TransplantError::BadPack("PS1 chunk 4"))?);
        let (nt, nb) = merge(range(c4, a1[0], a1[1])?, range(c3, a2[0], a2[1])?, range(s4, q1[0], q1[1])?, range(s3, q2[0], q2[1])?, &mut rep);
        let mut n4 = c4.clone();
        n4[a1[0] as usize..(a1[0] + a1[1]) as usize].copy_from_slice(&nt);
        let (n3, shift) = splice(c3, a2[0] as usize, a2[1] as usize, &nb);
        let end = a2[0] + a2[1];
        for e in &ents {
            match (e.0, e.1) {
                (0x29, 0x2a) => { let mut a = args(&c1, e); if a[0] >= end { a[0] = (a[0] as i64 + shift) as u32; } put(&mut c1, e, &a); }
                (0x49, 0x4a) => {
                    let a: Vec<u32> = args(&c1, e).iter().enumerate().map(|(i, &x)| if i % 2 == 0 && x >= end { (x as i64 + shift) as u32 } else { x }).collect();
                    put(&mut c1, e, &a);
                }
                _ => {}
            }
        }
        put(&mut c1, &e2, &[a2[0], nb.len() as u32]);
        u.data.insert(3, n3);
        u.data.insert(4, n4);
        changed.extend([1, 3, 4]);
        rep.sfx = true;
    }

    if let (Some((a4c, _)), Some((a4d, e4d)), Some((q4c, _)), Some((q4d, _))) =
        (find(&ents, &c1, (0, 0x4c)), find(&ents, &c1, (0, 0x4d)), find(&pents, p1, (0, 0x4c)), find(&pents, p1, (0, 0x4d))) {
        let mut n4d = a4d.clone();
        for (li, kind) in LANG_KINDS.into_iter().enumerate() {
            let (Some(c), Some(sc)) = (u.data.get(&kind), s.data.get(&kind)) else { continue };
            if a4d[2 * li] as usize + a4d[2 * li + 1] as usize > c.len() { return Err(TransplantError::Layout("voice")); }
            let (nt, nb) = merge(range(c, a4c[2 * li], a4c[2 * li + 1])?, range(c, a4d[2 * li], a4d[2 * li + 1])?,
                                 range(sc, q4c[2 * li], q4c[2 * li + 1])?, range(sc, q4d[2 * li], q4d[2 * li + 1])?, &mut rep);
            let mut nc = c.clone();
            nc[a4c[2 * li] as usize..(a4c[2 * li] + a4c[2 * li + 1]) as usize].copy_from_slice(&nt);
            let (nc, _) = splice(&nc, a4d[2 * li] as usize, a4d[2 * li + 1] as usize, &nb);
            n4d[2 * li + 1] = nb.len() as u32;
            u.data.insert(kind, nc);
            changed.insert(kind);
            rep.voice += 1;
        }
        put(&mut c1, &e4d, &n4d);
        changed.insert(1);
    }

    if changed.is_empty() { return Ok(None); }
    u.data.insert(1, c1);
    let mut hdr = vec![0u8; 0x800];
    hdr[0..4].copy_from_slice(&u.version.to_le_bytes());
    hdr[4..8].copy_from_slice(&(u.order.len() as u32).to_le_bytes());
    let mut body = Vec::new();
    for (j, k) in u.order.iter().enumerate() {
        let p = if changed.contains(k) { lz_encode(&u.data[k]) } else { u.packed[k].clone() };
        let alloc = (p.len() + 0x7ff) & !0x7ff;
        for (i, v) in [*k, p.len() as u32, alloc as u32].into_iter().enumerate() { hdr[8 + 12 * j + 4 * i..12 + 12 * j + 4 * i].copy_from_slice(&v.to_le_bytes()); }
        body.extend_from_slice(&p);
        body.resize(body.len() + alloc - p.len(), 0);
    }
    let sum: i32 = hdr[..0x7fc].iter().map(|&b| b as i8 as i32).sum();
    hdr[0x7fc..].copy_from_slice(&sum.to_le_bytes());
    hdr.extend_from_slice(&body);
    Ok(Some((hdr, rep)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bank_round_trip() {
        let e = |n: u8| { let mut v = b"FORM".to_vec(); v.extend_from_slice(&3u32.to_be_bytes()); v.extend_from_slice(&[n; 3]); v };
        let ents = vec![e(1), e(2)];
        assert_eq!(bank_entries(&build_bank(&ents)), ents);
    }

    #[test]
    fn splice_pads_and_shifts() {
        let (c, s) = splice(&[1, 2, 3, 4, 5, 6], 1, 2, &[9, 9, 9]);
        assert_eq!(c, vec![1, 9, 9, 9, 0, 4, 5, 6]);
        assert_eq!(s, 2);
    }
}
