//! Per-step masked hash records for the parity runner's continuous pass (playrec/parity/mask/spec_stephash.md; LOCAL
//! ONLY). Shared source: the port (sim::stephash) and the original-side hook (gltrace, #[path] include). Drafted by the
//! local model; review fixes by Claude: region 2 tuple, translated game/ctx/region addresses, unreadable regions recorded
//! with length 0, parse bounded by the record length, tests.
use super::stepmask as sm;

pub trait Side {
    fn rd32(&self, a: u32) -> u32;
    fn rd16(&self, a: u32) -> i16;
    fn bytes(&self, a: u32, n: u32) -> Option<Vec<u8>>;
}

pub fn regions(s: &dyn Side) -> Vec<(u32, u32)> {
    let game = s.rd32(0x52fd00);
    let r32_4b24a0 = s.rd32(0x4b24a0);
    let r16_4b28c0 = s.rd16(0x4b28c0);
    let r32_4b2240 = s.rd32(0x4b2240);
    let r16_4b2244 = s.rd16(0x4b2244);
    let r32_4b3b70 = s.rd32(0x4b3b70);
    let r16_4b3644 = s.rd16(0x4b3644);
    let r32_4efac0 = s.rd32(0x4efac0);
    let r32_4b3a00 = s.rd32(0x4b3a00);
    let r32_4b247c = s.rd32(0x4b247c);
    let r32_4b3734 = s.rd32(0x4b3734);
    let r32_4b3744 = s.rd32(0x4b3744);
    
    vec![
        (0x4b1800, 0x2800),
        (0x4ae610, 4),
        (if game != 0 { game.wrapping_add(0x10000) } else { 0 }, 0x200),
        (r32_4b24a0, (r16_4b28c0 as i32).wrapping_mul(500) as u32),
        (r32_4b2240, (r16_4b2244 as i32).wrapping_mul(0xb8) as u32),
        (r32_4b3b70, (r16_4b3644 as i32).wrapping_mul(0x58) as u32),
        (0x4e5e44, 4),
        (0x4efb88, 8),
        (0x623650, 8),
        (0x7c95ec, 0x1c),
        (0x45f2ac, 8),
        (0x52fba0, 0x160),
        (0x4efb30, 4),
        (r32_4efac0, 0x600),
        (0x4ae130, 0xa8),
        (r32_4b3a00, r32_4b247c),
        (r32_4b3734, r32_4b3744),
        (0, 32),
        (0x7c9480, 0x100),
        (0x9ca700, 0x200),
        (0x4efa80, 0x140),
        (0x7c95a0, 0x80),
        (0x4e5e40, 0x60),
        (0x7c6240, 0x20),
        (0x4e5ea0, 0x2a160),
        (0, 0),
        (0x467b00, 0x1e80),
        (game, GAME_LEN),   // 27: the whole game block
        // v3 (2026-12-07, coverage list approved by the DM): memory outside regions 0..27 that the game changes during play
        (0x467740, 8),       // 28: fade level (f32 0x467740, i16 0x467744; 0x44c4b0 / 0x44bef0), read by game code (0x41ce60, 0x417c20)
        (0x553200, 0x1a4),   // 29: sound loop table + stream objects 0x5532a0 / 0x553320 + stream count 0x5533a0 (pointer fields masked)
        (0x4abf8c, 0xc),     // 30: music/speech state outside region 29
        (0x6ac220, 0x30),    // 31: camera / matrix floats (render transform output; step-exact with the frame schedule replayed)
        (0x623680, 0xc),     // 32: screen ints
        (0x734de0, 0x11000), // 33: vertex pool (written end ~0x745d6d)
        (0x52fd60, 0x202a0), // 34: texture descriptor table (2000 x 0x30, 0x4477a0) and the load-time tables after it to 0x550000
        (0x4ad3b6, 0x612),   // 35: level-setup bytes 0x4ad3b6..0x4ad9c8 (0x430e60 / 0x431770)
    ]
}

/// `stale`: the cond rows' stale source (required when the table has cond rows; see stepmask::Row). With cond rows the
/// unused slot 25 carries the masked cond bytes: (0, their count, FNV of their addresses), so two sides that masked
/// different bytes (a stale file from another pass) differ in region 25.
pub fn record(s: &dyn Side, rows: &[sm::Row], step: u32, blocks: &[sm::Block], ctx: &sm::Ctx) -> (Vec<u8>, usize) {
    let stale = ctx.stale;
    let regions = regions(s);
    let mut result = Vec::with_capacity(RECORD_LEN);
    result.extend_from_slice(&step.to_le_bytes());
    // the values of the table's root rows (block pointers), in table order, translated; unused slots 0 (v2, 2026-12-05)
    let roots: Vec<u32> = rows.iter().filter(|r| r.kind == sm::Kind::Root).map(|r| sm::translate_addr(s.rd32(r.a), blocks)).collect();
    result.extend_from_slice(&(ROOTS as u32).to_le_bytes());
    for i in 0..ROOTS { result.extend_from_slice(&roots.get(i).copied().unwrap_or(0).to_le_bytes()); }
    result.extend_from_slice(&(N as u32).to_le_bytes());

    let mut word_count = 0;
    for (idx, &(addr, len)) in regions.iter().enumerate() {
        if idx == MENU_SLOT && addr == 0 && (sm::has_menu(rows) || !sm::dead_cursors(rows).is_empty()) {
            // (0, bits, dead-row bytes masked): bit 0 the port's menu flag for this record, bit 1 the game's text drawer had
            // glyph records last frame (i16 0x4b39a8 at step entry: 0x447d40 zeroes it, 0x44d100 counts, 0x44cfa0 draws, all
            // inside 0x4065e0), bit 2 set (menu/dead rows in the table)
            // bit 3: the loader ran in the step before (0x430f80 -> 0x447d40 a second time, after the frame was drawn)
            // bit 4: the carried flag (the last frame that emitted a 2D quad was flagged; the menu rows mask on it)
            let bits = (ctx.menu == Some(true)) as u32 | ((s.rd16(GLYPHS) > 0) as u32) << 1 | 4 | ((ctx.loader == Some(true)) as u32) << 3 | ((ctx.carried == Some(true)) as u32) << 4
                | ((ctx.emitted == Some(true)) as u32) << 5;
            let dead = sm::dead_masked(rows, &regions, &|a| s.rd32(a), ctx.peer);
            result.extend_from_slice(&0u32.to_le_bytes()); result.extend_from_slice(&bits.to_le_bytes()); result.extend_from_slice(&(dead as u64).to_le_bytes());
            continue;
        }
        if idx == COND_SLOT && addr == 0 && len == 0 && sm::has_cond(rows) {
            let st = stale.expect("mask table has cond rows but this side has no stale source");
            let m = sm::cond_masked(rows, &|a| s.rd32(a), &|a| s.rd16(a), st);
            let b: Vec<u8> = m.iter().flat_map(|a| a.to_le_bytes()).collect();
            result.extend_from_slice(&0u32.to_le_bytes()); result.extend_from_slice(&(m.len() as u32).to_le_bytes()); result.extend_from_slice(&sm::fnv(&b).to_le_bytes());
            continue;
        }
        let bytes = if addr == 0 || len == 0 || len > 0x800000 { None } else { s.bytes(addr, len) };
        // v3 regions are fixed exe .data/.bss ranges: the port creates their pages on the first write (unmapped = zero, as
        // the original's committed .bss), so an unreadable one hashes as zeros instead of "absent"
        let bytes = if bytes.is_none() && idx >= 28 && addr != 0 { Some(vec![0u8; len as usize]) } else { bytes };
        let Some(bytes) = bytes else {
            result.extend_from_slice(&addr.to_le_bytes()); result.extend_from_slice(&0u32.to_le_bytes()); result.extend_from_slice(&0u64.to_le_bytes());
            continue;
        };
        result.extend_from_slice(&sm::translate_addr(addr, blocks).to_le_bytes());
        result.extend_from_slice(&len.to_le_bytes());
        let mask = sm::region_mask(rows, idx as u32, addr, len, &|a| s.rd32(a), &|a| s.rd16(a), ctx);
        if mask.iter().all(|&b| b) { result.extend_from_slice(&0u64.to_le_bytes()); continue; }
        let mut copy = bytes;
        word_count += sm::translate(&mut copy, addr, blocks);
        result.extend_from_slice(&sm::fnv_masked(&copy, &mask).to_le_bytes());
    }

    (result, word_count)
}

/// the unused region slot that carries the cond fingerprint
pub const COND_SLOT: usize = 25;
/// the unused region slot (call capture only) that carries the menu state: (0, bits, dead-row bytes masked)
pub const MENU_SLOT: usize = 17;
/// the text drawer's glyph record count (i16), the game-side twin of the port's menu flag
pub const GLYPHS: u32 = 0x4b39a8;
/// The game block's size: the loader's malloc(0x400000) stored at 0x52fd00 (gen_loader, 2026-12-05).
pub const GAME_LEN: u32 = 0x400000;
/// Regions per record: the stepcap regions 0..26 (call-capture-only ones empty), the game block (27) and the v3 ranges 28..35.
pub const N: usize = 36;
/// Root slots per record (the table's root rows, in order).
pub const ROOTS: usize = 8;
/// step, root count, roots, region count, regions
pub const RECORD_LEN: usize = 12 + ROOTS * 4 + N * 16;

pub fn header(table_fnv: u64) -> Vec<u8> {
    let mut header = Vec::with_capacity(24);
    header.extend_from_slice(b"RNMH");
    header.extend_from_slice(&3u32.to_le_bytes());   // v3: regions 28..35 (v2: root values instead of game/ctx)
    header.extend_from_slice(&table_fnv.to_le_bytes());
    header
}

/// Opt-in extra ranges (port STEPHASH_EXTRA, hook RENOWHERE_STEPHASH_EXTRA; 2026-12-06): "<hex addr>:<hex len>[,...]".
/// The main record is unchanged; each side writes a second stream <stream>.extra: header "RNMX", v1, range count,
/// (addr, len) per range; then one record per step: step, one plain FNV per range (no masks, no translation; 0 when
/// unreadable). At its dump steps each side appends to <stream>.extraraw: step, then every range's bytes (0 if unreadable).
pub fn parse_extra(s: &str) -> Vec<(u32, u32)> {
    let h = |x: &str| u32::from_str_radix(x.trim().trim_start_matches("0x"), 16).ok();
    s.split(',').filter_map(|p| { let (a, l) = p.split_once(':')?; Some((h(a)?, h(l)?)) }).filter(|&(a, l)| a != 0 && l != 0 && l <= 0x800000).collect()
}

pub fn extra_header(r: &[(u32, u32)]) -> Vec<u8> {
    let mut h = b"RNMX".to_vec();
    h.extend_from_slice(&1u32.to_le_bytes());
    h.extend_from_slice(&(r.len() as u32).to_le_bytes());
    for &(a, l) in r { h.extend_from_slice(&a.to_le_bytes()); h.extend_from_slice(&l.to_le_bytes()); }
    h
}

pub fn extra_record(s: &dyn Side, step: u32, r: &[(u32, u32)]) -> Vec<u8> {
    let mut v = step.to_le_bytes().to_vec();
    for &(a, l) in r { v.extend_from_slice(&s.bytes(a, l).map_or(0, |b| sm::fnv(&b)).to_le_bytes()); }
    v
}

pub fn extra_raw(s: &dyn Side, step: u32, r: &[(u32, u32)]) -> Vec<u8> {
    let mut v = step.to_le_bytes().to_vec();
    for &(a, l) in r { v.extend(s.bytes(a, l).unwrap_or_else(|| vec![0; l as usize])); }
    v
}

pub fn parse(b: &[u8]) -> Option<(u32, Vec<u32>, Vec<(u32, u32, u64)>)> {
    if b.len() < RECORD_LEN { return None; }
    let u = |o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
    if u(4) as usize != ROOTS || u(8 + ROOTS * 4) as usize != N { return None; }
    let roots = (0..ROOTS).map(|i| u(8 + 4 * i)).collect();
    let base = 12 + ROOTS * 4;
    let regions = (0..N).map(|k| { let o = base + 16 * k; (u(o), u(o + 4), u64::from_le_bytes(b[o + 8..o + 16].try_into().unwrap())) }).collect();
    Some((u(0), roots, regions))
}

/// The text drawer's glyph box in the 512 x 384 frame (the reduced video gate, DM 2026-12-07), from game state only:
/// - records: *0x4b373c, i16 0x4b39a8 of them (at step entry: the frame before's, see GLYPHS), 8 bytes each: u32 glyph,
///   i16 x at +4, i8 y at +6 (0x44d100 writes them; 0x44cfa0 reads them);
/// - 0x44cfa0 makes a sprite prim per record: x, y, width - 1 = i16 glyph+0xc - 1, height - 1 = i16 glyph+0xe - 1, drawn by
///   0x40b130 (slot 0x7c6250): left = x * f32 0x4efb7c, top = -y * f32 0x4efb80, right = left + width * f32 0x4efb84,
///   bottom = top - height * f32 0x4efb84 (0x40d1a0 sets the three: screen / virtual size per axis, and the size step);
/// - the 2D projection (0x40daf0): glOrtho(-W/2, W/2, -H/2, H/2) with W, H = i32 0x467748 / 0x46774c (exe constants
///   -0.5 / 0.5 at 0x45c300 / 0x45c2f8), so frame x = (X + W/2) * 512 / W, frame y = (H/2 - Y) * 384 / H.
/// Returns the union of the records' boxes, widened to whole pixels and clamped to the frame; None without records.
pub fn glyph_box(s: &dyn Side) -> Option<[i32; 4]> {
    let n = s.rd16(GLYPHS).max(0) as u32;
    let buf = s.rd32(TEXT_BUF);
    let f = |a: u32| f32::from_bits(s.rd32(a)) as f64;
    let (sx, sy, sk) = (f(0x4efb7c), f(0x4efb80), f(0x4efb84));
    let (w, h) = (s.rd32(0x467748) as i32 as f64, s.rd32(0x46774c) as i32 as f64);
    if n == 0 || buf == 0 || w <= 0.0 || h <= 0.0 { return None; }
    let recs: Vec<(f64, f64, f64, f64)> = (0..n).filter_map(|k| {
        let e = buf.wrapping_add(8 * k);
        let g = s.rd32(e);
        if g == 0 { return None; }
        let x = s.rd16(e + 4) as f64;
        let y = s.bytes(e + 6, 1)?[0] as i8 as f64;
        Some((x, y, s.rd16(g + 0xc) as f64, s.rd16(g + 0xe) as f64))
    }).collect();
    frame_box(&recs, (sx, sy, sk), (w, h))
}

/// The frame box of glyph records (x, y, width, height in text units) under scales (x, y, size) and a W x H screen
/// (the mapping of glyph_box), as [x0, y0, x1, y1) pixels of the 512 x 384 frame.
pub fn frame_box(recs: &[(f64, f64, f64, f64)], (sx, sy, sk): (f64, f64, f64), (w, h): (f64, f64)) -> Option<[i32; 4]> {
    let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    for &(x, y, gw, gh) in recs {
        let (l, t) = (x * sx, -y * sy);
        let (r, bt) = (l + gw * sk, t - gh * sk);
        let (fx0, fx1) = ((l + w / 2.0) * 512.0 / w, (r + w / 2.0) * 512.0 / w);
        let (fy0, fy1) = ((h / 2.0 - t) * 384.0 / h, (h / 2.0 - bt) * 384.0 / h);
        b = [b[0].min(fx0.min(fx1)), b[1].min(fy0.min(fy1)), b[2].max(fx0.max(fx1)), b[3].max(fy0.max(fy1))];
    }
    if b[0] > b[2] { return None; }
    Some([(b[0].floor() as i32).clamp(0, 512), (b[1].floor() as i32).clamp(0, 384), (b[2].ceil() as i32).clamp(0, 512), (b[3].ceil() as i32).clamp(0, 384)])
}
/// the text drawer's record buffer pointer (u32; 0x4065e0 passes *0x4b373c to the text drawing)
pub const TEXT_BUF: u32 = 0x4b373c;

/// The menu rows' verdict over two streams' records (port, original; each record RECORD_LEN bytes, headers stripped):
/// a FAIL line per step where the port's menu flag (slot 17 bit 0) differs from the original's text-drawer state (bit 1),
/// or where regions 32 / 33 differ without the flag. Also the number of flagged steps and of steps where the dead rows
/// masked bytes (port side), and their total. None when the table has no menu/dead rows (slot 17 bit 2 clear).
pub struct MenuVerdict { pub fails: Vec<String>, pub flagged: usize, pub dead_steps: usize, pub dead_bytes: u64, pub load_steps: Vec<u32>, pub carried: Vec<u32> }
pub fn menu_check(port: &[u8], orig: &[u8]) -> Option<MenuVerdict> {
    let mut v = MenuVerdict { fails: Vec::new(), flagged: 0, dead_steps: 0, dead_bytes: 0, load_steps: Vec::new(), carried: Vec::new() };
    let mut any = false;
    // the carried flag recomputed from its evidence on each side (bit 5: emitted; the port's flag, bit 0, is on both sides)
    let (mut cp, mut co) = (false, false);
    // each side's last emitting frame (the record step whose bit 5 was set last; -1 = none yet)
    let (mut lp, mut lo) = (-1i64, -1i64);
    for (p, o) in port.chunks_exact(RECORD_LEN).zip(orig.chunks_exact(RECORD_LEN)) {
        let (Some((step, _, pr)), Some((_, _, or))) = (parse(p), parse(o)) else { continue };
        let (pb, ob) = (pr[MENU_SLOT].1, or[MENU_SLOT].1);
        if pb & 4 == 0 { continue; }
        any = true;
        let flag = pb & 1 != 0;
        let active = ob & 2 != 0;
        if pb & 32 != 0 { cp = flag; lp = step as i64; }
        if ob & 32 != 0 { co = ob & 1 != 0; lo = step as i64; }
        for (side, rec, want) in [("port", pb, cp), ("original", ob, co)] {
            if (rec & 16 != 0) != want { v.fails.push(format!("FAIL step {step}: {side} carried flag {} but its last emitting frame was {}flagged", (rec & 16 != 0) as u8, if want { "" } else { "not " })); }
        }
        if flag { v.flagged += 1; }
        if pr[MENU_SLOT].2 > 0 { v.dead_steps += 1; v.dead_bytes += pr[MENU_SLOT].2; }
        // the load step (DM 2026-12-07, option b): the flag without a glyph count is allowed only where both sides show the
        // loader's second 0x447d40 run in the step before (bit 3), i.e. the count was reset after the frame was drawn
        let loader = pb & 8 != 0 && ob & 8 != 0;
        // without the flag the game draws its own text on both sides (in-level text, font_texts off): the original's
        // glyph state must then equal the port's own (bit 1 of the port record), not "none" (154834_orig4, steps 1086+);
        // regions 32/33 stay compared unmasked there, so that text is verified byte for byte
        let want = if flag { true } else { pb & 2 != 0 };
        if flag && !active && loader { v.load_steps.push(step); }
        else if active != want { v.fails.push(format!("FAIL step {step}: port menu flag {} (port text drawer {}) but the original's text drawer {}{}", flag as u8, if pb & 2 != 0 { "had glyph records" } else { "had none" }, if active { "had glyph records" } else { "had none" },
            if flag && (pb ^ ob) & 8 != 0 { " (the loader ran on one side only)" } else { "" })); }
        // region 32 (the quad cursors, kept until the next emission): a difference needs the carried flag on one side at
        // least (that side's cursors still hold a flagged frame's quad: the port may emit nothing in a menu frame whose
        // letters it all replaced, the original emits them), each side's carried flag checked against its own emissions
        // above; region 33 (cursor-bounded, dead row): the step's own flag
        // (DM 2026-12-07) and the carrying side's last emitting frame must be at least as recent as the other side's: an
        // old menu frame on one side never excuses a fresh non-menu emission on the other
        let carried = (pb & 16 != 0 && lp >= lo) || (ob & 16 != 0 && lo >= lp);
        if !carried && (pr[32].1 != or[32].1 || pr[32].2 != or[32].2) {
            v.fails.push(if pb & 16 != 0 || ob & 16 != 0 {
                format!("FAIL step {step}: region 32 differs; the flagged side's last emitting frame ({}) is older than the other side's ({})", if pb & 16 != 0 { lp } else { lo }, if pb & 16 != 0 { lo } else { lp })
            } else { format!("FAIL step {step}: region 32 differs and neither side's last emitting frame was flagged") });
        }
        if !flag && (pr[33].1 != or[33].1 || pr[33].2 != or[33].2) { v.fails.push(format!("FAIL step {step}: region 33 differs without the menu flag")); }
        if carried { v.carried.push(step); }
    }
    any.then_some(v)
}

pub fn diff(a: &[(u32, u32, u64)], b: &[(u32, u32, u64)]) -> Vec<usize> {
    a.iter()
        .zip(b.iter())
        .enumerate()
        .filter(|(_, (x, y))| x.1 != y.1 || x.2 != y.2)
        .map(|(i, _)| i)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    struct T(HashMap<u32, u8>);
    impl T {
        fn set32(&mut self, a: u32, v: u32) { for (j, b) in v.to_le_bytes().iter().enumerate() { self.0.insert(a + j as u32, *b); } }
    }
    impl Side for T {
        fn rd32(&self, a: u32) -> u32 { u32::from_le_bytes(std::array::from_fn(|j| *self.0.get(&(a + j as u32)).unwrap_or(&0))) }
        fn rd16(&self, a: u32) -> i16 { i16::from_le_bytes(std::array::from_fn(|j| *self.0.get(&(a + j as u32)).unwrap_or(&0))) }
        fn bytes(&self, a: u32, n: u32) -> Option<Vec<u8>> { (0..n).map(|j| self.0.get(&(a + j)).copied()).collect() }
    }

    #[test]
    fn region_list() {
        let mut t = T(HashMap::new());
        t.set32(0x52fd00, 0x1000); t.set32(0x4b24a0, 0x2000); t.0.insert(0x4b28c0, 2);
        let r = regions(&t);
        assert_eq!(r.len(), N);
        assert_eq!(r[27], (0x1000, GAME_LEN));   // the game block
        assert_eq!(r[2], (0x11000, 0x200));   // game + 0x10000
        assert_eq!(r[3], (0x2000, 1000));     // 2 objects x 500
    }

    #[test]
    fn one_readable_region() {
        // (region 27 needs *0x52fd00 != 0: with game 0 it is empty like the others)
        let mut t = T(HashMap::new());
        t.set32(0x4ae610, 0x04030201);
        let (rec, n) = record(&t, &[], 7, &[], &sm::Ctx::default());
        assert_eq!(rec.len(), RECORD_LEN); assert_eq!(n, 0);
        let (step, _, regs) = parse(&rec).unwrap();
        assert_eq!(step, 7);
        assert_eq!(regs[1], (0x4ae610, 4, sm::fnv_masked(&[1, 2, 3, 4], &[false; 4])));
        // every other region unreadable (region 0 is absent memory, 2 has game 0, 17/25 address 0): len 0, hash 0
        for (k, r) in regs.iter().enumerate().take(28) { if k != 1 { assert_eq!((r.1, r.2), (0, 0), "region {k}"); } }
        // v3 ranges 28..35: unreadable = zero bytes (pages not created yet), so their length is kept and the hash is of zeros
        for (k, r) in regs.iter().enumerate().skip(28) { assert_eq!(r.2, sm::fnv_masked(&vec![0u8; r.1 as usize], &vec![false; r.1 as usize]), "region {k}"); }
        // a whole-region row: len kept, hash 0
        let rows = sm::parse("region\t1\t0\ts\tr\n").unwrap();
        let (rec, _) = record(&t, &rows, 7, &[], &sm::Ctx::default());
        assert_eq!(parse(&rec).unwrap().2[1], (0x4ae610, 4, 0));
    }

    #[test]
    fn translated_like_the_original() {
        let blocks = [sm::Block { port: 0x30000000, orig: 0x029e0020, len: 0x100 }];
        let mut p = T(HashMap::new()); p.set32(0x4ae610, 0x30000010);
        let mut o = T(HashMap::new()); o.set32(0x4ae610, 0x029e0030);   // 0x029e0020 + 0x10
        let (rp, n) = record(&p, &[], 1, &blocks, &sm::Ctx::default());
        let (ro, _) = record(&o, &[], 1, &[], &sm::Ctx::default());
        assert_eq!(n, 1);
        assert_eq!(parse(&rp).unwrap().2[1], parse(&ro).unwrap().2[1]);
        assert!(diff(&parse(&rp).unwrap().2, &parse(&ro).unwrap().2).is_empty());
        let mut o2 = T(HashMap::new()); o2.set32(0x4ae610, 0x029e0034);
        let (ro2, _) = record(&o2, &[], 1, &[], &sm::Ctx::default());
        assert_eq!(diff(&parse(&rp).unwrap().2, &parse(&ro2).unwrap().2), vec![1]);
    }

    #[test]
    fn extra_ranges() {
        assert_eq!(parse_extra("6ac220:30, 0x623680:c,bad,0:4"), vec![(0x6ac220, 0x30), (0x623680, 0xc)]);
        let mut t = T(HashMap::new()); t.set32(0x100, 0x04030201);
        let r = [(0x100, 4), (0x200, 2)];
        let rec = extra_record(&t, 9, &r);
        assert_eq!(rec.len(), 4 + 16);
        assert_eq!(&rec[..4], &9u32.to_le_bytes());
        assert_eq!(&rec[4..12], &sm::fnv(&[1, 2, 3, 4]).to_le_bytes());
        assert_eq!(&rec[12..20], &0u64.to_le_bytes());   // unreadable
        assert_eq!(extra_raw(&t, 9, &r), vec![9, 0, 0, 0, 1, 2, 3, 4, 0, 0]);
        assert_eq!(extra_header(&r).len(), 12 + 16);
    }

    #[test]
    fn header_and_short_parse() {
        let h = header(0x1122334455667788);
        assert_eq!(&h[..4], b"RNMH"); assert_eq!(h.len(), 16);
        assert!(parse(&[0u8; RECORD_LEN - 1]).is_none());
        // roots: a root row for 0x4ae610 records its value, translated (0x30000010 -> 0x029e0030)
        let mut p = T(HashMap::new()); p.set32(0x4ae610, 0x30000010);
        let rows = sm::parse("root\t0x4ae610\t0\ts\tr\n").unwrap();
        let (rec, _) = record(&p, &rows, 3, &[sm::Block { port: 0x30000000, orig: 0x029e0020, len: 0x100 }], &sm::Ctx::default());
        let (_, roots, _) = parse(&rec).unwrap();
        assert_eq!(roots, vec![0x029e0030, 0, 0, 0, 0, 0, 0, 0]);
    }

    /// two sides at one step: the port (cursor `pc`, region 32 word `p32`) and the original (`oc`, `o32`), glyph count `g`
    fn menu_pair(rows: &[sm::Row], flag: bool, g: i16, (pc, p32): (u32, u32), (oc, o32): (u32, u32), extra_orig_quad: bool) -> (Vec<u8>, Vec<u8>) {
        // regions 32 and 33 readable in full (an unreadable v3 range hashes as zeros and would compare equal)
        let side = |c: u32, w: u32| { let mut t = T(HashMap::new()); t.set32(0x623680, 0); t.set32(0x623688, c); t.set32(0x623684, w); t.0.insert(GLYPHS, g as u8); t.0.insert(GLYPHS + 1, (g >> 8) as u8);
            for k in 0..0x11000u32 { t.0.insert(0x734de0 + k, k as u8); } t };
        let p = side(pc, p32);
        let mut o = side(oc, o32);
        if extra_orig_quad { for k in 0x40..0x80u32 { o.0.insert(0x734de0 + k, 0xee); } }
        let peer = move |c: u32| (c == 0x623688).then_some(pc);
        let (rp, _) = record(&p, rows, 5, &[], &sm::Ctx { menu: Some(flag), carried: Some(flag), emitted: Some(true), ..Default::default() });
        let (ro, _) = record(&o, rows, 5, &[], &sm::Ctx { menu: Some(flag), peer: Some(&peer), carried: Some(flag), emitted: Some(true), ..Default::default() });
        (rp, ro)
    }

    #[test]
    fn menu_rows_verdict_and_forced_flag_mutation() {
        let rows = sm::parse("menu\t32\t0\ts\tr\ndead\t33\t0x623688\ts\tr\n").unwrap();
        // a real menu step: the text drawer had glyph records on both sides, the original drew one more quad (its menu)
        // past the port's cursor; region 32 differs (the cursors); flagged: no FAIL, dead row masks 0x11000 - 0x40 bytes
        let (p, o) = menu_pair(&rows, true, 12, (0x734de0, 1), (0x734e20, 2), true);
        let v = menu_check(&p, &o).unwrap();
        assert!(v.fails.is_empty(), "{:?}", v.fails);
        assert_ne!(parse(&p).unwrap().2[33].2, sm::fnv(&[]), "region 33 hashed");
        assert_eq!((v.flagged, v.dead_steps, v.dead_bytes), (1, 1, 0x11000 - 0x40));
        assert_eq!(parse(&p).unwrap().2[MENU_SLOT], (0, 0b110111, 0x11000 - 0x40));
        // the same difference on a step without the flag: FAIL (region 32), and region 33 is still compared up to the
        // lower cursor on both sides (equal there), so only region 32 fails
        let (p, o) = menu_pair(&rows, false, 0, (0x734de0, 1), (0x734e20, 2), true);
        let v = menu_check(&p, &o).unwrap();
        assert_eq!(v.fails, vec!["FAIL step 5: region 32 differs and neither side's last emitting frame was flagged".to_string()]);
        // mutation: the flag forced on at that non-menu step (both sides then mask region 32) must not hide it: the
        // original's text drawer had no glyph records -> FAIL
        let (p, o) = menu_pair(&rows, true, 0, (0x734de0, 1), (0x734e20, 2), true);
        assert_eq!(parse(&p).unwrap().2[32].2, parse(&o).unwrap().2[32].2, "region 32 masked on both sides");
        let v = menu_check(&p, &o).unwrap();
        assert_eq!(v.fails, vec!["FAIL step 5: port menu flag 1 (port text drawer had none) but the original's text drawer had none".to_string()]);
        // a difference inside the live part of region 33 is never masked, flag or not
        let (p, mut o) = menu_pair(&rows, true, 12, (0x734de0, 1), (0x734de0, 1), false);
        let side = { let mut t = T(HashMap::new()); t.set32(0x623680, 0); t.set32(0x623688, 0x734de0); t.set32(0x623684, 1); t.0.insert(GLYPHS, 12);
            for k in 0..0x11000u32 { t.0.insert(0x734de0 + k, k as u8); } t.0.insert(0x734de0 + 7, 0x99); t };
        o = record(&side, &rows, 5, &[], &sm::Ctx { menu: Some(true), peer: Some(&|c: u32| (c == 0x623688).then_some(0x734de0)), carried: Some(true), emitted: Some(true), ..Default::default() }).0;
        assert_eq!(diff(&parse(&p).unwrap().2, &parse(&o).unwrap().2), vec![33]);
        // the load step: the flag without a glyph count passes only where both sides show the loader's second reset
        let rec = |side: &T, loader: bool| record(side, &rows, 9, &[], &sm::Ctx { menu: Some(true), loader: Some(loader), peer: Some(&|_| None), carried: Some(true), emitted: Some(true), ..Default::default() }).0;
        let t = { let mut t = T(HashMap::new()); t.set32(0x623680, 0); t.set32(0x623688, 0); t.0.insert(GLYPHS, 0); t };
        let v = menu_check(&rec(&t, true), &rec(&t, true)).unwrap();
        assert!(v.fails.is_empty() && v.load_steps == vec![9], "{:?}", v.fails);
        assert_eq!(parse(&rec(&t, true)).unwrap().2[MENU_SLOT].1, 0b111101);
        let v = menu_check(&rec(&t, true), &rec(&t, false)).unwrap();
        assert_eq!(v.fails, vec!["FAIL step 9: port menu flag 1 (port text drawer had none) but the original's text drawer had none (the loader ran on one side only)".to_string()]);
        let v = menu_check(&rec(&t, false), &rec(&t, false)).unwrap();
        assert_eq!(v.fails.len(), 1);
        // no menu/dead rows: no verdict
        let (p, o) = menu_pair(&[], false, 0, (0, 0), (0, 0), false);
        assert!(menu_check(&p, &o).is_none());
    }

    #[test]
    fn glyph_box_by_hand() {
        // a 640 x 480 screen on the 512 x 240 virtual one: sx = 1.25, sy = 2.0, size step 1.0 (0x40d1a0: w/vw 1.25 < 1.5)
        // record x = 10, y = -20, glyph 8 x 9: left 12.5, top 40, right 20.5, bottom 31
        // frame x = (12.5 + 320) * 0.8 = 266, (20.5 + 320) * 0.8 = 272.4 -> 273; frame y = (240 - 40) * 0.8 = 160,
        // (240 - 31) * 0.8 = 167.2 -> 168
        assert_eq!(frame_box(&[(10.0, -20.0, 8.0, 9.0)], (1.25, 2.0, 1.0), (640.0, 480.0)), Some([266, 160, 273, 168]));
        // two records: the union; the second (x -256, y 140: frame x 0..6.4, y (240 + 280) * 0.8 = 416..423.2) is clamped
        assert_eq!(frame_box(&[(10.0, -20.0, 8.0, 9.0), (-256.0, 140.0, 8.0, 9.0)], (1.25, 2.0, 1.0), (640.0, 480.0)), Some([0, 160, 273, 384]));
        assert_eq!(frame_box(&[], (1.0, 1.0, 1.0), (512.0, 384.0)), None);
        // from memory: the same record through glyph_box
        let mut t = T(HashMap::new());
        t.set32(TEXT_BUF, 0x9000); t.0.insert(GLYPHS, 1); t.0.insert(GLYPHS + 1, 0);
        t.set32(0x9000, 0xa000); t.0.insert(0x9004, 10); t.0.insert(0x9005, 0); t.0.insert(0x9006, (-20i8) as u8);
        t.0.insert(0xa00c, 8); t.0.insert(0xa00d, 0); t.0.insert(0xa00e, 9); t.0.insert(0xa00f, 0);
        t.set32(0x4efb7c, 1.25f32.to_bits()); t.set32(0x4efb80, 2.0f32.to_bits()); t.set32(0x4efb84, 1.0f32.to_bits());
        t.set32(0x467748, 640); t.set32(0x46774c, 480);
        assert_eq!(glyph_box(&t), Some([266, 160, 273, 168]));
    }

    /// a stream of records for the carried-flag tests: per step (flag, emitted, carried as recorded) at steps 100.., the
    /// region-32 word `w32`; the glyph count follows the flag (12 on flagged steps, else 0) unless `glyphs` overrides it
    fn carried_stream(rows: &[sm::Row], steps: &[(bool, bool, bool)], w32: u32, glyphs: Option<i16>) -> Vec<u8> {
        let mut out = Vec::new();
        for (i, &(flag, em, car)) in steps.iter().enumerate() {
            let g = glyphs.unwrap_or(if flag { 12 } else { 0 });
            let mut t = T(HashMap::new()); t.set32(0x623680, 0); t.set32(0x623684, w32); t.set32(0x623688, 0);
            t.0.insert(GLYPHS, g as u8); t.0.insert(GLYPHS + 1, 0);
            out.extend(record(&t, rows, 100 + i as u32, &[], &sm::Ctx { menu: Some(flag), carried: Some(car), emitted: Some(em), peer: Some(&|_| None), ..Default::default() }).0);
        }
        out
    }

    #[test]
    fn carried_flag_cases() {
        let rows = sm::parse("menu\t32\t0\ts\tr\ndead\t33\t0x623688\ts\tr\n").unwrap();
        // the leftover case: a flagged emitting frame at step 100 (both sides' last quad there differs: the original drew
        // more menu letters), then no emission at 101..103; region 32 still differs at 103 -> masked (carried), passes.
        // The glyph count follows the flag (12 at 100, 0 after) on both sides.
        let mk = |w: u32, steps: &[(bool, bool, bool)]| carried_stream(&rows, steps, w, None);
        let leftover = [(true, true, true), (false, false, true), (false, false, true), (false, false, true)];
        let (p, o) = (mk(0x6ac270, &leftover), mk(0x6ac300, &leftover));
        let v = menu_check(&p, &o).unwrap();
        assert!(v.fails.is_empty(), "{:?}", v.fails);
        assert_eq!(v.carried, vec![100, 101, 102, 103]);
        // a non-flagged emission at 101 after the flagged 100, region 32 differing at 101: FAIL
        let fresh = [(true, true, true), (false, true, false)];
        let v = menu_check(&mk(0x6ac270, &fresh), &mk(0x6ac300, &fresh)).unwrap();
        assert_eq!(v.fails, vec!["FAIL step 101: region 32 differs and neither side's last emitting frame was flagged".to_string()]);
        // a menu frame whose letters the port all replaced: the port emits nothing (its cursors keep an unflagged frame's
        // quad), the original emits its letters (carried on its side only): region 32 differs, allowed
        let port = [(false, true, false), (true, false, false), (true, false, false)];
        let orig = [(false, true, false), (true, true, true), (true, true, true)];
        let v = menu_check(&carried_stream(&rows, &port, 0x6ac270, Some(12)), &carried_stream(&rows, &orig, 0x6ac300, Some(12))).unwrap();
        // (step 100: no flag, the game's own text on both sides (12 glyphs each): no text-drawer FAIL, region 32 checked)
        assert_eq!(v.fails, vec!["FAIL step 100: region 32 differs and neither side's last emitting frame was flagged".to_string()]);
        assert_eq!(v.carried, vec![101, 102]);
        // the original's flagged menu frame at 100, then the port draws fresh non-menu quads at 105 (unflagged) while region
        // 32 differs: the original's carried flag is older than the port's emission -> FAIL
        let port = [(true, false, false), (false, false, false), (false, false, false), (false, false, false), (false, false, false), (false, true, false)];
        let orig = [(true, true, true), (false, false, true), (false, false, true), (false, false, true), (false, false, true), (false, false, true)];
        let v = menu_check(&carried_stream(&rows, &port, 0x6ac270, Some(12)), &carried_stream(&rows, &orig, 0x6ac300, Some(12))).unwrap();
        let r32: Vec<&String> = v.fails.iter().filter(|f| f.contains("region 32")).collect();
        assert_eq!(r32, vec!["FAIL step 105: region 32 differs; the flagged side's last emitting frame (100) is older than the other side's (105)"]);
        // mutation: the carried flag forced on after that unflagged emitting frame (both sides, so region 32 is masked):
        // the recomputed carried flag disagrees -> FAIL on both sides, nothing hidden
        let forced = [(true, true, true), (false, true, true)];
        let v = menu_check(&mk(0x6ac270, &forced), &mk(0x6ac300, &forced)).unwrap();
        assert_eq!(v.fails, vec!["FAIL step 101: port carried flag 1 but its last emitting frame was not flagged".to_string(),
            "FAIL step 101: original carried flag 1 but its last emitting frame was not flagged".to_string()]);
        // mutation as before: the per-step flag forced on at a non-menu step (carried consistent with it): the text-drawer
        // check fails (glyph count 0)
        let p = carried_stream(&rows, &[(true, true, true)], 0x6ac270, Some(0));
        let o = carried_stream(&rows, &[(true, true, true)], 0x6ac300, Some(0));
        let v = menu_check(&p, &o).unwrap();
        assert_eq!(v.fails, vec!["FAIL step 100: port menu flag 1 (port text drawer had none) but the original's text drawer had none".to_string()]);
    }

    #[test]
    fn in_level_text_without_flag() {
        // 154834_orig4 steps 1086+: no menu flag, the game draws its own text on both sides (font_texts off): passes, and
        // regions 32/33 are compared (equal here)
        let rows = sm::parse("menu\t32\t0\ts\tr\ndead\t33\t0x623688\ts\tr\n").unwrap();
        let st = [(false, true, false), (false, true, false)];
        let v = menu_check(&carried_stream(&rows, &st, 0x6ac270, Some(12)), &carried_stream(&rows, &st, 0x6ac270, Some(12))).unwrap();
        assert!(v.fails.is_empty() && v.flagged == 0 && v.carried.is_empty(), "{:?}", v.fails);
        // the same text but region 32 differs: FAIL (nothing masked without the flag)
        let v = menu_check(&carried_stream(&rows, &st, 0x6ac270, Some(12)), &carried_stream(&rows, &st, 0x6ac300, Some(12))).unwrap();
        assert_eq!(v.fails.len(), 2, "{:?}", v.fails);
        assert!(v.fails.iter().all(|f| f.contains("region 32 differs")));
        // mutation: the original's text drawer had records the port's did not (no flag): FAIL
        let v = menu_check(&carried_stream(&rows, &st[..1], 0x6ac270, Some(0)), &carried_stream(&rows, &st[..1], 0x6ac270, Some(12))).unwrap();
        assert_eq!(v.fails, vec!["FAIL step 100: port menu flag 0 (port text drawer had none) but the original's text drawer had glyph records".to_string()]);
        // and the reverse: the port's drawer had records, the original's none: FAIL
        let v = menu_check(&carried_stream(&rows, &st[..1], 0x6ac270, Some(12)), &carried_stream(&rows, &st[..1], 0x6ac270, Some(0))).unwrap();
        assert_eq!(v.fails, vec!["FAIL step 100: port menu flag 0 (port text drawer had glyph records) but the original's text drawer had none".to_string()]);
    }
}
