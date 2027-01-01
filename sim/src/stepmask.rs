//! Per-step masked region hashing for the parity runner.
//! Drafted by the local model; review fixes by Claude: per-slot pool/part ranges (the draft compared the slot address
//! with the offset), u64 range ends, translate's shadowed buffer and end underflow, absolute-address alignment, tests
//! with recomputed expected values. The table (playrec/parity/mask/masktable.tsv) is read by both sides: the original's
//! stepcap hook and the port.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind { Abs, Ctx, Game, Buf, Pool, Part, Region, Root, Menu, Dead }

/// `cond` (the token `cond` in the reason column, 2026-12-07): the row's bytes are masked only where that side's stale
/// source says they hold stale stack data at this step (the port: its taint state; the original: the port's
/// port.stale.txt); without a stale source a cond row is an error, never a silent compare or mask. `origins`: the
/// token `origins=<key>[,<key>...]` in the reason (taint origin keys, sim::taint::origin_key): a cond byte is masked only
/// when its origin is listed; a stale byte with another origin fails the pass (no list: every stale origin fails).
///
/// Pool rows (2026-12-09, DM row A/B): `cond` works per slot (every live slot's bytes at the row's offset). `dep=pool:<hex
/// off>`: a plain pool row masked in a slot only where every byte of the cond pool row at that offset is masked in the
/// same slot at the same step (computed bytes derived from stale ones, which the taint does not reach). `count`: the
/// row's masked bytes and slots are counted per step (row_counts; the reports sum them per level). `noread`: the row's
/// origins must never be read as a use (strict TAINTCHECK): a read of one fails the port pass (sim::taint).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row { pub kind: Kind, pub a: u32, pub len: u32, pub cond: bool, pub origins: Vec<String>, pub dep: Option<u32>, pub count: bool, pub noread: bool,
    /// pool rows only: `type=<hex>` / `type!=<hex>` in the reason (DM 2026-12-11, finding 11 row A / A2): the row covers a
    /// slot only when the slot's type word (slot + 0x1c, the 0x448d40 template key) equals / differs from the value
    pub ty: Option<(bool, u16)>,
    /// pool rows only: `things=pause` in the reason: the row covers only the things that are the level's pause menu, which sleep while the menus are ours
    pub pause: bool }

/// A side's stale source for cond rows: the origin key of the stale data a byte holds now (None: not stale).
pub type Stale<'a> = &'a dyn Fn(u32) -> Option<String>;

/// What a side knows about this step beyond its memory (2026-12-07): the cond rows' stale source, the menu flag (the
/// port's own menu replaced the game's text drawing; a menu row without it panics), and for dead rows the other side's
/// cursor value by cursor address (the original takes the port's from the flag file; the port has none).
#[derive(Clone, Copy, Default)]
pub struct Ctx<'a> { pub stale: Option<Stale<'a>>, pub menu: Option<bool>, pub peer: Option<&'a dyn Fn(u32) -> Option<u32>>,
    /// the loader ran in the step before this record: 0x447d40 (the glyph-count reset) ran a second time there (the port:
    /// its entries counted; the original: zero writes to 0x4b39a8 counted by the hook's write watch)
    pub loader: Option<bool>,
    /// the carried menu flag (2026-12-07): the last frame that emitted a 2D quad (0x623650 went above 0) was flagged. The
    /// quad cursors 0x623680..0x62368c keep the last emitted quad however many frames back, so menu rows mask on it.
    pub carried: Option<bool>,
    /// a 2D quad was emitted in the frame before this record (the carried flag's evidence, checked by menu_check)
    pub emitted: Option<bool> }

/// the bytes of a quad's 4 vertices past its cursor (the emitters 0x40a6c0.. write 4 x 0x10 at the cursor)
pub const QUAD_BYTES: u32 = 0x40;

/// A dead row's live end as an absolute address: the cursor (u32 at `cursor`) + QUAD_BYTES, the lower of this side's and
/// the peer's; None when this side's cursor is outside [base, base + len] (no quad yet: the region is compared whole).
pub fn dead_end(cursor: u32, base: u32, len: u32, rd32: &dyn Fn(u32) -> u32, peer: Option<&dyn Fn(u32) -> Option<u32>>) -> Option<u32> {
    let own = rd32(cursor);
    if own < base || own as u64 + QUAD_BYTES as u64 > base as u64 + len as u64 { return None; }
    let end = own + QUAD_BYTES;
    Some(match peer.and_then(|p| p(cursor)) { Some(o) if o >= base && o < own => o + QUAD_BYTES, _ => end })
}

/// The row as the failure message names it: `ctx+0x5a`, `abs 0x4efaf2`.
pub fn row_name(r: &Row) -> String {
    let t = match r.ty { Some((true, v)) => format!(" type={v:#x}"), Some((false, v)) => format!(" type!={v:#x}"), None => String::new() };
    if r.kind == Kind::Ctx { format!("ctx+{:#x}", r.a) } else { format!("{}{t}", format!("{:?} {:#x}", r.kind, r.a).to_lowercase()) }
}

/// The live pool slots' start addresses at this step (*0x4b24a0 + 500 k, k < *0x4b28c0) that row `r` covers (its type=).
pub fn pool_slots(r: &Row, rd32: &dyn Fn(u32) -> u32, rd16: &dyn Fn(u32) -> i16) -> Vec<u32> {
    let p = rd32(0x4b24a0);
    (0..rd16(0x4b28c0).max(0) as u32).map(|k| p.wrapping_add(500 * k))
        .filter(|&b| r.ty.is_none_or(|(eq, v)| (rd16(b.wrapping_add(0x1c)) as u16 == v) == eq)).filter(|&b| !r.pause || is_pause(b, rd32)).collect()
}

/// A thing of the pause menu, as `game::menus::pause::Place::of` knows it: an actor that goes on in a pause and whose first trigger asks
/// whether the pause (variable 12) or a page of it (42) is open.
fn is_pause(o: u32, rd32: &dyn Fn(u32) -> u32) -> bool {
    const TRIGGERS: u32 = 0xfc;
    let first = rd32(o.wrapping_add(TRIGGERS));
    if rd32(o.wrapping_add(0x2c)) & 0xffff != 0x0e || rd32(o.wrapping_add(0x0c)) & 0x4000_0000 == 0 || first == 0 { return false; }
    let [condition, operand, variable, _] = rd32(first.wrapping_add(0x10)).to_le_bytes();
    matches!((condition, variable, operand), (1, 12, 1) | (1 | 37, 42, 2..=6 | 10))
}

/// A row's allowed origin `o` covers byte k of the row with key `key`: a store key as it is; a frame key f:<fn>+<off>
/// names the row's first byte, byte k then holds f:<fn>+<off + k> (frame origins are per byte).
/// a row origin `o` covers byte k of the row with stale key `key` (pub for the offline gate tools)
pub fn allows_key(o: &str, k: u32, key: &str) -> bool { allows(o, k, key) }
fn allows(o: &str, k: u32, key: &str) -> bool {
    if let Some((f, off)) = o.strip_prefix("f:").and_then(|x| x.split_once('+')) {
        return u32::from_str_radix(off, 16).is_ok_and(|off| key == format!("f:{f}+{:x}", off + k));
    }
    o == key
}

/// A cond row's byte `a` (byte k of the row) is masked: stale with an origin the row lists. A stale byte with an
/// origin the row does not list panics (a pass failure, never a mask or a silent compare).
pub fn cond_stale(r: &Row, k: u32, a: u32, stale: Stale) -> bool {
    match stale(a) {
        None => false,
        Some(key) if r.origins.iter().any(|o| allows(o, k, &key)) => true,
        Some(key) => panic!("cond row {}: stale origin {key} not allowed (byte {a:#x}; allowed: {:?})", row_name(r), r.origins),
    }
}

fn num(s: &str) -> Option<u32> {
    match s.strip_prefix("0x") { Some(h) => u32::from_str_radix(h, 16).ok(), None => s.parse().ok() }
}

pub fn parse(text: &str) -> Result<Vec<Row>, String> {
    let mut rows = Vec::new();
    for (i, line) in text.lines().enumerate() {
        if line.trim().is_empty() || line.starts_with('#') { continue; }
        let c: Vec<&str> = line.split('\t').collect();
        if c.len() < 5 { return Err(format!("line {}: expected 5 columns, got {}", i + 1, c.len())); }
        let kind = match c[0] {
            "abs" => Kind::Abs, "ctx" => Kind::Ctx, "game" => Kind::Game, "buf" => Kind::Buf, "root" => Kind::Root, "pool" => Kind::Pool, "part" => Kind::Part, "region" => Kind::Region,
            // menu (2026-12-07): region `a` wholly masked on the steps the port's own menu replaced the game's text drawing
            // (the port's flag file); dead: region `a` masked beyond the live cursor, the u32 at `len` (start of the last
            // 4-vertex quad: + 0x40), on the original the lower of its own and the port's cursor
            "menu" => Kind::Menu, "dead" => Kind::Dead,
            k => return Err(format!("line {}: invalid kind '{}'", i + 1, k)),
        };
        let a = num(c[1]).ok_or_else(|| format!("line {}: invalid a '{}'", i + 1, c[1]))?;
        let len = num(c[2]).ok_or_else(|| format!("line {}: invalid len '{}'", i + 1, c[2]))?;
        // the cond flag only from its own field (DM 2026-12-10): the token pair `cond origins=<list>` (an empty list allows no
        // origin); any other standalone `cond` in the reason text is refused (free text could otherwise set the flag)
        let w5: Vec<&str> = c[4].split_whitespace().collect();
        let cond = (0..w5.len()).any(|j| w5[j] == "cond" && w5.get(j + 1).is_some_and(|x| x.starts_with("origins=")));
        if (0..w5.len()).any(|j| w5[j] == "cond" && !w5.get(j + 1).is_some_and(|x| x.starts_with("origins="))) {
            return Err(format!("line {}: 'cond' outside the field 'cond origins=<list>' (free text may not use the keyword)", i + 1));
        }
        // part (DM 2026-12-10, judge side only: the pinned rplay's parser still refuses it, so such a row lives in a judge table)
        if cond && !matches!(kind, Kind::Abs | Kind::Ctx | Kind::Pool | Kind::Part) { return Err(format!("line {}: cond needs kind abs, ctx, pool or part", i + 1)); }
        let origins: Vec<String> = c[4].split_whitespace().filter_map(|w| w.strip_prefix("origins=")).flat_map(|l| l.split(',')).filter(|k| !k.is_empty()).map(str::to_string).collect();
        let words: Vec<&str> = c[4].split_whitespace().collect();
        let dep = match words.iter().find_map(|w| w.strip_prefix("dep=")) {
            None => None,
            Some(d) => {
                let off = d.strip_prefix("pool:").and_then(num).ok_or_else(|| format!("line {}: dep= needs pool:<offset>, got '{d}'", i + 1))?;
                if kind != Kind::Pool || cond { return Err(format!("line {}: dep= needs a plain (not cond) pool row", i + 1)); }
                Some(off)
            }
        };
        // `count` only on cond/dep rows: older rows use the plain word "count" in their reasons (rows 8, 91, 92)
        let count = words.contains(&"count") && (cond || dep.is_some());
        let noread = words.contains(&"noread");
        if noread && (!cond || origins.is_empty()) { return Err(format!("line {}: noread needs a cond row with origins=", i + 1)); }
        let mut ty = None;
        for w in &words {
            let t = if let Some(v) = w.strip_prefix("type!=") { Some((false, v)) } else { w.strip_prefix("type=").map(|v| (true, v)) };
            if let Some((eq, v)) = t {
                if kind != Kind::Pool { return Err(format!("line {}: type= needs a pool row", i + 1)); }
                if ty.is_some() { return Err(format!("line {}: more than one type= / type!=", i + 1)); }
                let n = num(v).filter(|&n| n <= 0xffff).ok_or_else(|| format!("line {}: invalid type '{v}'", i + 1))?;
                ty = Some((eq, n as u16));
            }
        }
        rows.push(Row { kind, a, len, cond, origins, dep, count, noread, ty, pause: words.contains(&"things=pause") });
    }
    // every dep= names a cond pool row of the table
    for r in &rows { if let Some(d) = r.dep {
        if !rows.iter().any(|x| x.kind == Kind::Pool && x.cond && x.a == d) { return Err(format!("dep=pool:{d:#x}: no cond pool row at that offset")); }
    } }
    Ok(rows)
}

/// The rows and the FNV-64 of the file's bytes (written into the record header; a mismatch stops the compare).
pub fn load(path: &str) -> Result<(Vec<Row>, u64), String> {
    let b = std::fs::read(path).map_err(|e| format!("failed to read {}: {}", path, e))?;
    let rows = parse(&String::from_utf8_lossy(&b))?;
    Ok((rows, fnv(&b)))
}

fn mark(mask: &mut [bool], base: u32, lo: u32, len: u32) {
    let (b, e) = (base as u64, base as u64 + mask.len() as u64);
    let (s, t) = ((lo as u64).max(b), (lo as u64 + len as u64).min(e));
    if s < t { for m in &mut mask[(s - b) as usize..(t - b) as usize] { *m = true; } }
}

/// The table has menu rows (the side must then have the menu flag).
pub fn has_menu(rows: &[Row]) -> bool { rows.iter().any(|r| r.kind == Kind::Menu) }
/// The cursor addresses of the table's dead rows (the port writes their values per step for the original side).
pub fn dead_cursors(rows: &[Row]) -> Vec<u32> { rows.iter().filter(|r| r.kind == Kind::Dead).map(|r| r.len).collect() }
/// The bytes the dead rows mask in their regions at this step (record slot 17's count).
pub fn dead_masked(rows: &[Row], regions: &[(u32, u32)], rd32: &dyn Fn(u32) -> u32, peer: Option<&dyn Fn(u32) -> Option<u32>>) -> u32 {
    rows.iter().filter(|r| r.kind == Kind::Dead).filter_map(|r| {
        let &(base, len) = regions.get(r.a as usize)?;
        dead_end(r.len, base, len, rd32, peer).map(|e| base.wrapping_add(len).wrapping_sub(e))
    }).sum()
}

/// The table has cond rows (the side must then have a stale source).
pub fn has_cond(rows: &[Row]) -> bool { rows.iter().any(|r| r.cond || r.dep.is_some()) }

/// A row's start addresses at this step on this side: abs: a; ctx: *0x4efac0 + a; pool: a in every live slot (the
/// slot's start + a, slot order); part: a in every particle slot; other kinds: none (cond and dep rows are abs, ctx, pool, part).
pub fn row_starts(r: &Row, rd32: &dyn Fn(u32) -> u32, rd16: &dyn Fn(u32) -> i16) -> Vec<u32> {
    match r.kind {
        Kind::Abs => vec![r.a],
        Kind::Ctx => vec![rd32(0x4efac0).wrapping_add(r.a)],
        Kind::Pool => pool_slots(r, rd32, rd16).into_iter().map(|b| b.wrapping_add(r.a)).collect(),
        // part: a in every particle slot (*0x4b2240 + 0xb8 k, k < *0x4b2244), as region_mask's plain part rows
        Kind::Part => { let p = rd32(0x4b2240); (0..rd16(0x4b2244).max(0) as u32).map(|k| p.wrapping_add(0xb8 * k).wrapping_add(r.a)).collect() }
        _ => Vec::new(),
    }
}

/// The cond rows' byte ranges at this step on this side: [start, start + len) for every start (row_starts).
pub fn cond_ranges(rows: &[Row], rd32: &dyn Fn(u32) -> u32, rd16: &dyn Fn(u32) -> i16) -> Vec<(u32, u32)> {
    rows.iter().filter(|r| r.cond).flat_map(|r| row_starts(r, rd32, rd16).into_iter().map(move |s| (s, s.wrapping_add(r.len)))).collect()
}

/// A dep row's masked slots at this step: the start addresses of the slots the dep row covers (its type=) where every
/// byte of a cond pool row at the named offset that covers the same slot is masked (cond_stale), same step (2026-12-11:
/// slot starts, not indexes, so type-split cond rows A / A2 keep their dep rows aligned). Panics (as cond_stale) on a
/// stale byte with an origin the cond row does not list.
pub fn dep_slots(rows: &[Row], r: &Row, rd32: &dyn Fn(u32) -> u32, rd16: &dyn Fn(u32) -> i16, stale: Stale) -> Vec<u32> {
    let Some(d) = r.dep else { return Vec::new() };
    let cs: Vec<&Row> = rows.iter().filter(|x| x.kind == Kind::Pool && x.cond && x.a == d).collect();
    assert!(!cs.is_empty(), "dep=pool:{d:#x}: no cond pool row");
    // each cond row's slot set once per call (was rebuilt per slot: quadratic per step; DM 2026-12-15 box (iv) speed)
    let sets: Vec<std::collections::HashSet<u32>> = cs.iter().map(|c| pool_slots(c, rd32, rd16).into_iter().collect()).collect();
    pool_slots(r, rd32, rd16).into_iter().filter(|&b| {
        let s = b.wrapping_add(d);
        cs.iter().zip(&sets).any(|(c, set)| set.contains(&b) && (0..c.len).all(|k| cond_stale(c, k, s.wrapping_add(k), stale)))
    }).collect()
}

/// The bytes masked by cond and dep rows at this step: every byte of a cond row that `stale` reports (with an allowed
/// origin; another origin panics, see cond_stale) and every byte of a dep row in its masked slots; ascending, no duplicates.
pub fn cond_masked(rows: &[Row], rd32: &dyn Fn(u32) -> u32, rd16: &dyn Fn(u32) -> i16, stale: Stale) -> Vec<u32> {
    let mut v: Vec<u32> = Vec::new();
    for r in rows {
        if r.cond {
            for s in row_starts(r, rd32, rd16) { v.extend((0..r.len).filter(|&k| cond_stale(r, k, s.wrapping_add(k), stale)).map(|k| s.wrapping_add(k))); }
        } else if r.dep.is_some() {
            for b in dep_slots(rows, r, rd32, rd16, stale) { let s = b.wrapping_add(r.a); v.extend((0..r.len).map(|k| s.wrapping_add(k))); }
        }
    }
    v.sort_unstable(); v.dedup();
    v
}

/// The count rows' masked bytes and slots at this step: (row index in the table, bytes, slots). A cond row's slot
/// counts when at least one of its bytes there is masked; abs/ctx rows count as one slot.
pub fn row_counts(rows: &[Row], rd32: &dyn Fn(u32) -> u32, rd16: &dyn Fn(u32) -> i16, stale: Stale) -> Vec<(usize, u32, u32)> {
    rows.iter().enumerate().filter(|(_, r)| r.count).map(|(i, r)| {
        if r.cond {
            let (mut bytes, mut slots) = (0, 0);
            for s in row_starts(r, rd32, rd16) {
                let n = (0..r.len).filter(|&k| cond_stale(r, k, s.wrapping_add(k), stale)).count() as u32;
                bytes += n; slots += (n > 0) as u32;
            }
            (i, bytes, slots)
        } else if r.dep.is_some() {
            let n = dep_slots(rows, r, rd32, rd16, stale).len() as u32;
            (i, n * r.len, n)
        } else { (i, 0, 0) }
    }).collect()
}

/// The noread rows' origin that `key` (a stale byte's origin key) matches: Some(row name) when any byte offset of a
/// noread row allows it (a read of such a byte as a use fails the port pass, sim::taint).
pub fn noread_row(rows: &[Row], key: &str) -> Option<String> {
    rows.iter().filter(|r| r.noread).find(|r| (0..r.len).any(|k| r.origins.iter().any(|o| allows(o, k, key)))).map(row_name)
}

/// port.stale.txt ("step addr len origin" rows, hex addr) -> step -> runs [addr, addr + len) with the origin key of the
/// run's first byte (a frame origin runs on with consecutive offsets: f:<fn>+<o> covers +o.. byte by byte)
pub fn parse_stale(text: &str) -> Result<std::collections::HashMap<u32, Vec<(u32, u32, String)>>, String> {
    let mut m: std::collections::HashMap<u32, Vec<(u32, u32, String)>> = std::collections::HashMap::new();
    for (i, line) in text.lines().enumerate() {
        let c: Vec<&str> = line.split_whitespace().collect();
        if c.is_empty() { continue; }
        let bad = || format!("stale file line {}: '{}'", i + 1, line);
        if c.len() < 4 { return Err(bad()); }
        let step: i64 = c[0].parse().map_err(|_| bad())?;
        let a = u32::from_str_radix(c[1].trim_start_matches("0x"), 16).map_err(|_| bad())?;
        let n: u32 = c[2].parse().map_err(|_| bad())?;
        if step < 0 { continue; }   // before the first step record: never hashed
        m.entry(step as u32).or_default().push((a, a.wrapping_add(n), c[3].to_string()));
    }
    Ok(m)
}

/// The port's menu flag file (STEPHASH_MENUDRAW): the flagged steps, and (step, cursor address) -> the port's cursor value
pub type MenuDraw = (std::collections::HashSet<u32>, std::collections::HashMap<(u32, u32), u32>);
pub fn parse_menudraw(text: &str) -> Result<MenuDraw, String> {
    let (mut flags, mut cur) = (std::collections::HashSet::new(), std::collections::HashMap::new());
    for (i, line) in text.lines().enumerate() {
        let c: Vec<&str> = line.split_whitespace().collect();
        let bad = || format!("menu flag file line {}: '{}'", i + 1, line);
        let hex = |s: &str| u32::from_str_radix(s.trim_start_matches("0x"), 16).map_err(|_| bad());
        match c.as_slice() {
            [] => {}
            [s, "1"] => { flags.insert(s.parse::<u32>().map_err(|_| bad())?); }
            [s, "c", a, v] => { cur.insert((s.parse::<u32>().map_err(|_| bad())?, hex(a)?), hex(v)?); }
            [_, "r", _, _, _, _] => {}   // the port's menu box (the video gate reads it)
            _ => return Err(bad()),
        }
    }
    Ok((flags, cur))
}

/// The origin key of byte `a` under one step's runs of parse_stale (None: not stale): a frame origin's offset advances
/// with the byte, a store origin is the same for the whole run.
pub fn run_origin(runs: &[(u32, u32, String)], a: u32) -> Option<String> {
    let (s, _, k) = runs.iter().find(|&&(s, e, _)| s <= a && a < e)?;
    if let Some((f, o)) = k.strip_prefix("f:").and_then(|x| x.split_once('+')) {
        if let Ok(o) = u32::from_str_radix(o, 16) { return Some(format!("f:{f}+{:x}", o + (a - s))); }
    }
    Some(k.clone())
}

/// mask[j] == true: byte base+j is left out. `idx` = the region's index in the record; rd32/rd16 read the same side's
/// memory; `stale` = the side's stale source for cond rows (None with a cond row panics: a cond table needs one).
pub fn region_mask(rows: &[Row], idx: u32, base: u32, len: u32, rd32: &dyn Fn(u32) -> u32, rd16: &dyn Fn(u32) -> i16, ctx: &Ctx) -> Vec<bool> {
    let stale = ctx.stale;
    let mut mask = vec![false; len as usize];
    for r in rows {
        if r.cond {
            let Some(stale) = stale else { panic!("mask table row {:?} {:#x} is cond but this side has no stale source", r.kind, r.a) };
            for s in row_starts(r, rd32, rd16) {
                for k in 0..r.len { let a = s.wrapping_add(k); if cond_stale(r, k, a, stale) { mark(&mut mask, base, a, 1); } }
            }
            continue;
        }
        if r.dep.is_some() {
            let Some(stale) = stale else { panic!("mask table row {:?} {:#x} has dep= but this side has no stale source", r.kind, r.a) };
            for b in dep_slots(rows, r, rd32, rd16, stale) { mark(&mut mask, base, b.wrapping_add(r.a), r.len); }
            continue;
        }
        match r.kind {
            Kind::Abs => mark(&mut mask, base, r.a, r.len),
            Kind::Ctx => mark(&mut mask, base, rd32(0x4efac0).wrapping_add(r.a), r.len),
            Kind::Game => mark(&mut mask, base, rd32(0x52fd00).wrapping_add(r.a), r.len),
            // buf: a buffer whose start is the u32 at `a` and whose length is the u32 at `len` (both read per step)
            Kind::Buf => mark(&mut mask, base, rd32(r.a), rd32(r.len)),
            Kind::Pool => for b in pool_slots(r, rd32, rd16) { mark(&mut mask, base, b.wrapping_add(r.a), r.len); },
            Kind::Part => { let p = rd32(0x4b2240); for k in 0..rd16(0x4b2244).max(0) as u32 { mark(&mut mask, base, p.wrapping_add(0xb8 * k).wrapping_add(r.a), r.len); } }
            Kind::Region => if r.a == idx { mask.iter_mut().for_each(|m| *m = true); },
            // root: the global at `a` holds a heap block pointer (stephash records its value; the port maps the block)
            Kind::Root => {}
            Kind::Menu => if r.a == idx {
                let Some(on) = ctx.carried else { panic!("mask table has a menu row (region {}) but this side has no carried menu flag", r.a) };
                if on { mask.iter_mut().for_each(|m| *m = true); }
            },
            Kind::Dead => if r.a == idx {
                if let Some(end) = dead_end(r.len, base, len, rd32, ctx.peer) { mark(&mut mask, base, end, (base as u64 + len as u64 - end as u64) as u32); }
            },
        }
    }
    mask
}

/// FNV-1a 64, byte by byte (the stepcap hook's hash).
pub fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf29ce484222325u64, |h, &x| (h ^ x as u64).wrapping_mul(0x100000001b3))
}

/// FNV-1a 64 with masked bytes hashed as 0 (length unchanged).
pub fn fnv_masked(bytes: &[u8], mask: &[bool]) -> u64 {
    bytes.iter().zip(mask).fold(0xcbf29ce484222325u64, |h, (&x, &m)| (h ^ if m { 0 } else { x as u64 }).wrapping_mul(0x100000001b3))
}

/// One heap block: the port's base, the original's base, length in bytes.
#[derive(Clone, Copy, Debug)]
pub struct Block { pub port: u32, pub orig: u32, pub len: u32 }

pub fn translate_addr(a: u32, blocks: &[Block]) -> u32 {
    for b in blocks { if a >= b.port && (a as u64) < b.port as u64 + b.len as u64 { return b.orig.wrapping_add(a - b.port); } }
    a
}

/// Rewrite every little-endian u32 at a 4-aligned ABSOLUTE address (base + i) that points into a block to the original's
/// address. Returns the number of words rewritten (the report's per-step stat, DM 2026-12-05).
pub fn translate(bytes: &mut [u8], base: u32, blocks: &[Block]) -> usize {
    let mut count = 0;
    let mut i = ((4 - (base & 3)) & 3) as usize;
    while i + 4 <= bytes.len() {
        let v = u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap());
        let t = translate_addr(v, blocks);
        if t != v || blocks.iter().any(|b| v >= b.port && (v as u64) < b.port as u64 + b.len as u64) {
            bytes[i..i + 4].copy_from_slice(&t.to_le_bytes()); count += 1;
        }
        i += 4;
    }
    count
}

#[cfg(test)]
mod tests {
    #[test]
    fn part_cond_rows_resolve_per_slot() {
        // particle array at 0x5000 (*0x4b2240), count at *0x4b2244, stride 0xb8; the row part+0xa6 len 2
        let rows = parse("part\t0xa6\t0x2\tx\tstale pad cond origins=f:4088b0+12 noread\n").unwrap();
        assert!(rows[0].cond && rows[0].kind == Kind::Part && rows[0].noread);
        let rd16n = |n: i16| move |a: u32| if a == 0x4b2244 { n } else { 0 };
        let rd32 = |a: u32| if a == 0x4b2240 { 0x5000 } else { 0 };
        assert_eq!(row_starts(&rows[0], &rd32, &rd16n(3)), vec![0x50a6, 0x515e, 0x5216]);
        assert!(row_starts(&rows[0], &rd32, &rd16n(0)).is_empty(), "count 0: no slot");
        assert_eq!(row_starts(&rows[0], &rd32, &rd16n(4)).len(), 4, "a count change mid-run is read per step");
        // stale f:4088b0+12/+13 in slot 1: masked there only; slot 0 not stale: compared
        let stale = |a: u32| match a { 0x515e => Some("f:4088b0+12".to_string()), 0x515f => Some("f:4088b0+13".to_string()), _ => None };
        let m = region_mask(&rows, 0, 0x5000, 0x300, &rd32, &rd16n(3), &Ctx { stale: Some(&stale), ..Default::default() });
        assert_eq!(m.iter().enumerate().filter(|x| *x.1).map(|x| 0x5000 + x.0 as u32).collect::<Vec<_>>(), vec![0x515e, 0x515f]);
        // the pad in the wrong slot offset (not +0xa6): not masked, a difference there is a DIFFER
        let off = |a: u32| if a == 0x5160 { Some("f:4088b0+12".to_string()) } else { None };
        assert!(region_mask(&rows, 0, 0x5000, 0x300, &rd32, &rd16n(3), &Ctx { stale: Some(&off), ..Default::default() }).iter().all(|x| !x));
        // no stale record for the slot: compared (not masked)
        let none = |_: u32| None;
        assert!(region_mask(&rows, 0, 0x5000, 0x300, &rd32, &rd16n(3), &Ctx { stale: Some(&none), ..Default::default() }).iter().all(|x| !x));
        // a foreign origin in the slot fails
        let bad = |a: u32| if a == 0x50a6 { Some("s:4081c0:17".to_string()) } else { None };
        assert!(std::panic::catch_unwind(|| region_mask(&rows, 0, 0x5000, 0x300, &rd32, &rd16n(3), &Ctx { stale: Some(&bad), ..Default::default() })).is_err());
        // still-unsupported kinds refused
        assert!(parse("game\t0x8\t0x2\tx\tcond origins=\n").unwrap_err().contains("cond needs kind"));
        assert!(parse("region\t9\t0\tx\tcond origins=\n").is_err());
    }
    #[test]
    fn cond_flag_only_from_its_field() {
        let r = parse("ctx\t0x6\t0x2\tx\tstale stack cond origins=s:4081c0:17 noread\n").unwrap();
        assert!(r[0].cond && r[0].noread && r[0].origins == vec!["s:4081c0:17".to_string()]);
        // free text naming the keyword: refused, never a cond row
        let e = parse("ctx\t0x6\t0x2\tx\tthis row cannot be cond (reason)\n").unwrap_err();
        assert!(e.contains("'cond' outside the field"), "{e}");
        assert!(parse("pool\t0x4e\t0x2\tx\tnot cond here cond origins=s:1:1\n").is_err());
        // the bare pre-list form is refused: the field needs `origins=` (an empty list allows no origin)
        assert!(parse("ctx\t0x4a\t0x2\tx\tstale stack cond\n").is_err());
        assert!(parse("ctx\t0x4a\t0x2\tx\tstale stack cond origins=\n").unwrap()[0].cond);
        // words that only contain the letters: a plain row
        assert!(!parse("ctx\t0x24\t0x4\tx\tconditional text, recondition\n").unwrap()[0].cond);
    }
    use super::*;

    #[test]
    fn parse_rows() {
        // comments and blank lines skipped; hex and decimal; extra free-text columns kept out of Row
        let r = parse("# c\n\nabs\t0x1000\t0x10\tsrc\twhy\nregion\t9\t0\tsrc\twhy\n").unwrap();
        assert_eq!(r, vec![Row { kind: Kind::Abs, a: 0x1000, len: 0x10, cond: false, origins: Vec::new(), dep: None, count: false, noread: false, ty: None, pause: false }, Row { kind: Kind::Region, a: 9, len: 0, cond: false, origins: Vec::new(), dep: None, count: false, noread: false, ty: None, pause: false }]);
        // bad kind on line 2 (line 1 is a comment)
        let e = parse("# c\ncfg\t0x1\t0x1\ts\tr\n").unwrap_err();
        assert!(e.contains("line 2"), "{e}");
        assert!(parse("abs\t0x1\n").unwrap_err().contains("line 1"));
    }

    #[test]
    fn abs_overlaps_both_ends() {
        // region [0x1000, 0x1020); rows [0xff8, 0x1004) and [0x101c, 0x1028): bytes 0..4 and 0x1c..0x20 masked
        let rows = parse("abs\t0xff8\t0xc\ts\tr\nabs\t0x101c\t0xc\ts\tr\n").unwrap();
        let m = region_mask(&rows, 0, 0x1000, 0x20, &|_| 0, &|_| 0, &Ctx::default());
        let want: Vec<bool> = (0..0x20).map(|j| j < 4 || j >= 0x1c).collect();
        assert_eq!(m, want);
    }

    #[test]
    fn pointer_relative_rows() {
        let rd32 = |a: u32| match a { 0x4efac0 => 0x2000, 0x4b24a0 => 0x3000, 0x4b2240 => 0x4000, _ => 0 };
        let rd16 = |a: u32| match a { 0x4b28c0 => 2, 0x4b2244 => 1, _ => 0 };
        // game +0x8 len 1 with *0x52fd00 = 0x5000 -> byte 0x5008 only
        let g = region_mask(&[Row { kind: Kind::Game, a: 8, len: 1, cond: false, origins: Vec::new(), dep: None, count: false, noread: false, ty: None, pause: false }], 0, 0x5000, 0x10, &|a| if a == 0x52fd00 { 0x5000 } else { 0 }, &rd16, &Ctx::default());
        assert_eq!(g.iter().enumerate().filter(|(_, x)| **x).map(|(j, _)| j).collect::<Vec<_>>(), vec![8]);
        // buf: start *0x4b3450 = 0x6004, length *0x4b38a4 = 3 -> 0x6004..0x6007
        let bf = region_mask(&[Row { kind: Kind::Buf, a: 0x4b3450, len: 0x4b38a4, cond: false, origins: Vec::new(), dep: None, count: false, noread: false, ty: None, pause: false }], 0, 0x6000, 0x10, &|a| match a { 0x4b3450 => 0x6004, 0x4b38a4 => 3, _ => 0 }, &rd16, &Ctx::default());
        assert_eq!(bf.iter().enumerate().filter(|(_, x)| **x).map(|(j, _)| j).collect::<Vec<_>>(), vec![4, 5, 6]);
        // ctx +0x10 len 2 -> 0x2010..0x2012
        let m = region_mask(&[Row { kind: Kind::Ctx, a: 0x10, len: 2, cond: false, origins: Vec::new(), dep: None, count: false, noread: false, ty: None, pause: false }], 0, 0x2000, 0x20, &rd32, &rd16, &Ctx::default());
        assert_eq!(m.iter().enumerate().filter(|(_, x)| **x).map(|(j, _)| j).collect::<Vec<_>>(), vec![0x10, 0x11]);
        // pool +0x7c len 4, 2 slots: 0x307c..0x3080 and 0x3000+500+0x7c = 0x3270..0x3274
        let m = region_mask(&[Row { kind: Kind::Pool, a: 0x7c, len: 4, cond: false, origins: Vec::new(), dep: None, count: false, noread: false, ty: None, pause: false }], 0, 0x3000, 0x400, &rd32, &rd16, &Ctx::default());
        assert_eq!(m.iter().enumerate().filter(|(_, x)| **x).map(|(j, _)| j).collect::<Vec<_>>(), vec![0x7c, 0x7d, 0x7e, 0x7f, 0x270, 0x271, 0x272, 0x273]);
        // part +0xa6 len 2, 1 slot: 0x40a6..0x40a8; slot 1 (0x40b8 + 0xa6) not counted
        let m = region_mask(&[Row { kind: Kind::Part, a: 0xa6, len: 2, cond: false, origins: Vec::new(), dep: None, count: false, noread: false, ty: None, pause: false }], 0, 0x4000, 0x200, &rd32, &rd16, &Ctx::default());
        assert_eq!(m.iter().filter(|&&x| x).count(), 2);
        assert!(m[0xa6] && m[0xa7]);
    }

    #[test]
    fn region_row_only_its_index() {
        let rows = [Row { kind: Kind::Region, a: 9, len: 0, cond: false, origins: Vec::new(), dep: None, count: false, noread: false, ty: None, pause: false }];
        assert!(region_mask(&rows, 9, 0x7c95ec, 0x1c, &|_| 0, &|_| 0, &Ctx::default()).iter().all(|&x| x));
        assert!(region_mask(&rows, 8, 0x7c95ec, 0x1c, &|_| 0, &|_| 0, &Ctx::default()).iter().all(|&x| !x));
    }

    #[test]
    fn fnv_values() {
        assert_eq!(fnv(&[]), 0xcbf29ce484222325);
        assert_eq!(fnv(b"a"), 0xaf63dc4c8601ec8c);   // the published FNV-1a 64 value of "a"
        assert_eq!(fnv_masked(&[0x61], &[true]), fnv(&[0x00]));
        assert_eq!(fnv_masked(&[0x61], &[false]), fnv(b"a"));
    }

    #[test]
    fn translate_aligned_only() {
        let blocks = [Block { port: 0x30000000, orig: 0x029e0020, len: 0x100 }];
        // base 0x1002: absolute 0x1004 is the first aligned word, at i = 2
        let mut b = vec![0u8; 16];
        b[2..6].copy_from_slice(&0x30000010u32.to_le_bytes());   // aligned, in block -> 0x029e0030
        b[6..10].copy_from_slice(&0x30000200u32.to_le_bytes());  // aligned, outside the block -> untouched
        b[11..15].copy_from_slice(&0x30000010u32.to_le_bytes()); // unaligned (absolute 0x100d) -> untouched
        let n = translate(&mut b, 0x1002, &blocks);
        assert_eq!(n, 1);
        assert_eq!(u32::from_le_bytes(b[2..6].try_into().unwrap()), 0x029e0030);
        assert_eq!(u32::from_le_bytes(b[6..10].try_into().unwrap()), 0x30000200);
        assert_eq!(u32::from_le_bytes(b[11..15].try_into().unwrap()), 0x30000010);
        assert_eq!(translate_addr(0x300000ff, &blocks), 0x029e011f);
        assert_eq!(translate_addr(0x30000100, &blocks), 0x30000100);
    }

    #[test]
    fn cond_rows_parse() {
        // the token anywhere in the reason column (5th), not in the source column; old rows stay unconditional
        let r = parse("ctx\t0x2c\t0x4\tsrc cond\twhy\nctx\t0x5a\t0x2\tsrc\tstale stack cond origins= (DM)\nabs\t0x10\t0x2\tsrc\tconditional\n").unwrap();
        assert_eq!(r.iter().map(|x| x.cond).collect::<Vec<_>>(), vec![false, true, false]);
        assert!(has_cond(&r) && !has_cond(&r[..1]));
        assert!(parse("game\t0x8\t0x2\ts\tcond origins=\n").unwrap_err().contains("line 1"));
        assert!(parse("pool\t0x4e\t0x2\ts\tcond origins=\n").is_ok());
    }

    #[test]
    fn cond_rows_mask_only_allowed_stale_bytes() {
        // ctx block at 0x2000; cond rows ctx+0x5a (2, frame origin f:4088b0+12 at its first byte) and abs 0x2100 (4, store
        // origin s:408260:28); one plain row abs 0x2008 (2)
        let rows = parse("ctx\t0x5a\t0x2\ts\tcond origins=f:4088b0+12\nabs\t0x2100\t0x4\ts\tx cond origins=s:408260:28,s:1:2\nabs\t0x2008\t0x2\ts\tr\n").unwrap();
        assert_eq!(rows[1].origins, vec!["s:408260:28".to_string(), "s:1:2".to_string()]);
        let rd32 = |a: u32| if a == 0x4efac0 { 0x2000 } else { 0 };
        // step 7: 0x205b only (row byte 1: origin f:4088b0+13) and 0x2102..0x2106 (row bytes 2, 3)
        let st = parse_stale("-1 205a 2 f:1+0\n7 205b 1 f:4088b0+13\n7 2102 4 s:408260:28\n8 205a 2 f:4088b0+12\n9 205a 1 s:408260:28\n").unwrap();
        let at = |step: u32| { let runs = st.get(&step).cloned().unwrap_or_default(); move |a: u32| run_origin(&runs, a) };
        let s7 = at(7);
        let m = region_mask(&rows, 0, 0x2000, 0x200, &rd32, &|_| 0, &Ctx { stale: Some(&s7), ..Default::default() });
        let on: Vec<usize> = m.iter().enumerate().filter(|(_, x)| **x).map(|(j, _)| j).collect();
        assert_eq!(on, vec![0x8, 0x9, 0x5b, 0x102, 0x103]);
        assert_eq!(cond_masked(&rows, &rd32, &|_| 0, &s7), vec![0x205b, 0x2102, 0x2103]);
        // step 8: the frame run over both row bytes: byte 1 has offset +13 (run_origin advances it)
        assert_eq!(cond_masked(&rows, &rd32, &|_| 0, &at(8)), vec![0x205a, 0x205b]);
        // a step without runs: only the plain row; step -1 rows are dropped
        let s10 = at(10);
        assert_eq!(region_mask(&rows, 0, 0x2000, 0x200, &rd32, &|_| 0, &Ctx { stale: Some(&s10), ..Default::default() }).iter().filter(|&&x| x).count(), 2);
        assert!(!st.values().flatten().any(|(a, _, k)| *a == 0x205a && k == "f:1+0"));
        assert_eq!(cond_ranges(&rows, &rd32, &|_| 0), vec![(0x205a, 0x205c), (0x2100, 0x2104)]);
        // step 9: an allowed origin of another row (s:408260:28 on ctx+0x5a): a failure, not a mask
        let s9 = at(9);
        let e = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| region_mask(&rows, 0, 0x2000, 0x200, &rd32, &|_| 0, &Ctx { stale: Some(&s9), ..Default::default() }))).unwrap_err();
        assert!(e.downcast_ref::<String>().is_some_and(|s| s.contains("cond row ctx+0x5a: stale origin s:408260:28 not allowed")), "{:?}", e.downcast_ref::<String>());
        // a cond row without a list: any stale origin fails
        let bare = parse("ctx\t0x4a\t0x2\ts\tcond origins=\n").unwrap();
        let s4a = |a: u32| (a == 0x204a).then(|| "f:4088b0+12".to_string());
        assert!(std::panic::catch_unwind(|| cond_masked(&bare, &rd32, &|_| 0, &s4a)).is_err());
        // no stale source with a cond row: an error, never a silent compare
        assert!(std::panic::catch_unwind(|| region_mask(&rows, 0, 0x2000, 0x200, &rd32, &|_| 0, &Ctx::default())).is_err());
    }

    #[test]
    fn menu_row_masks_its_region_only_on_flagged_steps() {
        let rows = parse("menu\t32\t0\ts\tr\n").unwrap();
        let on = |f: bool| region_mask(&rows, 32, 0x623680, 0xc, &|_| 0, &|_| 0, &Ctx { carried: Some(f), ..Default::default() });
        assert!(on(true).iter().all(|&m| m));
        assert!(on(false).iter().all(|&m| !m));
        // another region is not touched
        assert!(region_mask(&rows, 33, 0x734de0, 0x10, &|_| 0, &|_| 0, &Ctx { carried: Some(true), ..Default::default() }).iter().all(|&m| !m));
        // no flag source: an error, never a silent compare or mask
        assert!(std::panic::catch_unwind(|| region_mask(&rows, 32, 0x623680, 0xc, &|_| 0, &|_| 0, &Ctx::default())).is_err());
    }

    #[test]
    fn dead_row_compares_up_to_the_live_cursor() {
        // region [0x1000, 0x1100); the cursor (u32 at 0x900) is the start of the last quad, its 4 vertices end 0x40 later
        let rows = parse("dead\t5\t0x900\ts\tr\n").unwrap();
        let masked = |own: u32, peer: Option<u32>| {
            let rd = move |a: u32| if a == 0x900 { own } else { 0 };
            let pf = move |c: u32| if c == 0x900 { peer } else { None };
            let m = region_mask(&rows, 5, 0x1000, 0x100, &rd, &|_| 0, &Ctx { peer: Some(&pf), ..Default::default() });
            (m.iter().position(|&x| x), m.iter().filter(|&&x| x).count())
        };
        // own 0x1040: live end 0x1080, bytes 0x80..0x100 masked (0x80)
        assert_eq!(masked(0x1040, None), (Some(0x80), 0x80));
        // the peer's cursor lower (0x1020): end 0x1060, 0xa0 bytes masked; higher (0x1060): own end stays
        assert_eq!(masked(0x1040, Some(0x1020)), (Some(0x60), 0xa0));
        assert_eq!(masked(0x1040, Some(0x1060)), (Some(0x80), 0x80));
        // the last quad ends exactly at the region end: nothing masked
        assert_eq!(masked(0x10c0, None), (None, 0));
        // no quad (cursor 0, or past the end): compared whole, never dropped
        assert_eq!(masked(0, None), (None, 0));
        assert_eq!(masked(0x10c8, None), (None, 0));
        assert_eq!(dead_masked(&rows, &[(0, 0), (0, 0), (0, 0), (0, 0), (0, 0), (0x1000, 0x100)], &|a| if a == 0x900 { 0x1040 } else { 0 }, None), 0x80);
    }

    #[test]
    fn menudraw_file() {
        let (f, c) = parse_menudraw("210 1\n210 c 623688 734e20\n211 c 623688 0\n\n").unwrap();
        assert!(f.contains(&210) && !f.contains(&211));
        assert_eq!(c.get(&(210, 0x623688)), Some(&0x734e20));
        assert_eq!(c.get(&(211, 0x623688)), Some(&0));
        assert!(parse_menudraw("210 2\n").is_err());
    }
    #[test]
    fn pool_type_split_rows_a_a2() {
        // DM 2026-12-11: row A = type 0x224 only, row A2 = every other type, same origins; each with its dep matrix row.
        // Pool at 0x3000, 3 slots: slot 0 type 0x224, slot 1 type 0x213, slot 2 type 0x224; all six angle bytes stale.
        let t = "pool\t0xdc\t0x6\ts\tcond origins=f:4393e0+28 type=0x224 count\npool\t0xdc\t0x6\ts\tcond origins=f:4393e0+28 type!=0x224 count\n\
                 pool\t0x80\t0x12\ts\tdep=pool:0xdc type=0x224 count\npool\t0x80\t0x12\ts\tdep=pool:0xdc type!=0x224 count\n";
        let rows = parse(t).unwrap();
        assert_eq!(rows.iter().map(|r| r.ty).collect::<Vec<_>>(), vec![Some((true, 0x224)), Some((false, 0x224)), Some((true, 0x224)), Some((false, 0x224))]);
        assert_eq!((row_name(&rows[0]), row_name(&rows[1])), ("pool 0xdc type=0x224".to_string(), "pool 0xdc type!=0x224".to_string()));
        let rd32 = |a: u32| if a == 0x4b24a0 { 0x3000 } else { 0 };
        let rd16 = |a: u32| match a { 0x4b28c0 => 3, 0x3000_u32..=0x3fff if (a - 0x3000) % 500 == 0x1c => if (a - 0x3000) / 500 == 1 { 0x213 } else { 0x224 }, _ => 0 };
        let st = |x: u32| { let o = (x.wrapping_sub(0x3000)) % 500; (x >= 0x3000 && (0xdc..0xe2).contains(&o)).then(|| format!("f:4393e0+{:x}", 0x28 + o - 0xdc)) };
        assert_eq!(pool_slots(&rows[0], &rd32, &rd16), vec![0x3000, 0x3000 + 1000]);
        assert_eq!(pool_slots(&rows[1], &rd32, &rd16), vec![0x3000 + 500]);
        assert_eq!(dep_slots(&rows, &rows[2], &rd32, &rd16, &st), vec![0x3000, 0x3000 + 1000]);
        assert_eq!(dep_slots(&rows, &rows[3], &rd32, &rd16, &st), vec![0x3000 + 500]);
        // counted separately: A 2 slots, A2 1 slot, and their matrix rows likewise
        assert_eq!(row_counts(&rows, &rd32, &rd16, &st), vec![(0, 12, 2), (1, 6, 1), (2, 0x24, 2), (3, 0x12, 1)]);
        // the union masks exactly what the unsplit rows masked (all three slots' angles and matrices)
        let m = region_mask(&rows, 3, 0x3000, 1500, &rd32, &rd16, &Ctx { stale: Some(&st), ..Default::default() });
        let want: Vec<usize> = (0..3).flat_map(|k| (500 * k + 0xdc..500 * k + 0xe2).chain(500 * k + 0x80..500 * k + 0x92)).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
        assert_eq!(m.iter().enumerate().filter(|(_, x)| **x).map(|(j, _)| j).collect::<Vec<_>>(), want);
        // row A alone leaves the 0x213 slot compared (A2 is what masks it)
        let only_a = [rows[0].clone(), rows[2].clone()];
        let m = region_mask(&only_a, 3, 0x3000, 1500, &rd32, &rd16, &Ctx { stale: Some(&st), ..Default::default() });
        assert!(!m[500 + 0xdc] && !m[500 + 0x80] && m[0xdc] && m[1000 + 0x80]);
        // type= only on pool rows; one qualifier per row; a value in range
        assert!(parse("ctx\t0x10\t0x2\ts\tcond origins=s:1:1 type=0x224\n").is_err());
        assert!(parse("pool\t0xdc\t0x6\ts\tcond origins=f:4393e0+28 type=0x224 type!=0x213\n").is_err());
        assert!(parse("pool\t0xdc\t0x6\ts\tcond origins=f:4393e0+28 type=0x12345\n").is_err());
    }
    #[test]
    fn pool_cond_dep_and_counts_are_per_slot_and_step() {
        // pool at 0x3000, 2 slots (500 bytes each); angles row +0xdc (6, cond, frame origin f:4393e0+28 at byte 0) and the
        // matrix row +0x80 (0x12) masked only where all six angle bytes of the same slot are masked
        let rows = parse("pool\t0xdc\t0x6\ts\tcond origins=f:4393e0+28,f:438970+28 count\npool\t0x80\t0x12\ts\tdep=pool:0xdc count\n").unwrap();
        assert_eq!((rows[0].cond, rows[0].count, rows[1].dep, rows[1].count), (true, true, Some(0xdc), true));
        assert!(has_cond(&rows));
        let rd32 = |a: u32| if a == 0x4b24a0 { 0x3000 } else { 0 };
        let rd16 = |a: u32| if a == 0x4b28c0 { 2 } else { 0 };
        let (s0, s1) = (0x3000 + 0xdc, 0x3000 + 500 + 0xdc);
        // step A: slot 0 all six bytes stale (4393e0 frame), slot 1 five of six (438970 frame; byte 5 written for real)
        let a = move |x: u32| if (s0..s0 + 6).contains(&x) { Some(format!("f:4393e0+{:x}", 0x28 + x - s0)) }
            else if (s1..s1 + 5).contains(&x) { Some(format!("f:438970+{:x}", 0x28 + x - s1)) } else { None };
        assert_eq!(dep_slots(&rows, &rows[1], &rd32, &rd16, &a), vec![0x3000], "slot 0 (its start)");
        let m = region_mask(&rows, 3, 0x3000, 1000, &rd32, &rd16, &Ctx { stale: Some(&a), ..Default::default() });
        let on: Vec<usize> = m.iter().enumerate().filter(|(_, x)| **x).map(|(j, _)| j).collect();
        let want: Vec<usize> = (0xdc..0xe2).chain(0x80..0x92).chain(500 + 0xdc..500 + 0xe1).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
        assert_eq!(on, want, "slot 0: angles + matrix; slot 1: five angle bytes, no matrix");
        assert_eq!(row_counts(&rows, &rd32, &rd16, &a), vec![(0, 11, 2), (1, 0x12, 1)]);
        assert_eq!(cond_masked(&rows, &rd32, &rd16, &a).len(), 11 + 0x12);
        assert_eq!(cond_ranges(&rows, &rd32, &rd16), vec![(s0, s0 + 6), (s1, s1 + 6)]);
        // step B: nothing stale: neither row masks anything (the dep follows the same step's stale state)
        let b = |_: u32| None;
        assert!(region_mask(&rows, 3, 0x3000, 1000, &rd32, &rd16, &Ctx { stale: Some(&b), ..Default::default() }).iter().all(|&x| !x));
        assert_eq!(row_counts(&rows, &rd32, &rd16, &b), vec![(0, 0, 0), (1, 0, 0)]);
        // step C: slot 1's bytes stale with an origin the row does not list: a failure, never a mask
        let c = move |x: u32| (s1..s1 + 6).contains(&x).then(|| format!("f:4393e0+{:x}", 0x30 + x - s1));
        assert!(std::panic::catch_unwind(|| dep_slots(&rows, &rows[1], &rd32, &rd16, &c)).is_err());
        // no stale source with a dep row: an error
        assert!(std::panic::catch_unwind(|| region_mask(&rows[1..], 3, 0x3000, 1000, &rd32, &rd16, &Ctx::default())).is_err());
    }

    #[test]
    fn dep_count_noread_parse() {
        assert!(parse("pool\t0x80\t0x12\ts\tdep=pool:0xdc\n").unwrap_err().contains("no cond pool row"));
        assert!(parse("ctx\t0x80\t0x12\ts\tdep=pool:0xdc\npool\t0xdc\t6\ts\tcond origins=\n").unwrap_err().contains("line 1"));
        assert!(parse("pool\t0x80\t0x12\ts\tcond origins= dep=pool:0xdc\n").unwrap_err().contains("plain"));
        assert!(parse("pool\t0x80\t0x12\ts\tdep=0xdc\n").unwrap_err().contains("pool:"));
        assert!(parse("pool\t0x4e\t0x2\ts\tnoread\n").unwrap_err().contains("noread"));
        assert!(parse("pool\t0x4e\t0x2\ts\tcond origins= noread\n").unwrap_err().contains("noread"));
        let r = parse("pool\t0x4e\t0x2\ts\tcond origins=s:4081c0:17,f:4393e0+28 noread count\nctx\t0x56\t0x2\ts\tcond origins=s:408b00:17\n").unwrap();
        assert!(r[0].noread && r[0].count && !r[1].noread);
        assert!(!parse("abs\t0x623654\t0x4\ts\tthe glyph count reset\n").unwrap()[0].count, "the plain word on a plain row is not the token");
        assert_eq!(noread_row(&r, "s:4081c0:17"), Some("pool 0x4e".to_string()));
        assert_eq!(noread_row(&r, "f:4393e0+29"), Some("pool 0x4e".to_string()));   // byte 1 of the row
        assert_eq!(noread_row(&r, "f:4393e0+2a"), None);   // past the row's 2 bytes
        assert_eq!(noread_row(&r, "s:408b00:17"), None);   // a cond row without noread
    }

    /// `things=pause`: of three actors only the one whose first trigger asks for the pause is left out.
    #[test]
    fn a_row_for_the_pause_alone() {
        let rows = parse("pool\t0x144\t4\tx\tthings=pause sleeps").unwrap();
        assert!(rows[0].pause && !parse("pool\t0x144\t4\tx\tthe pause").unwrap()[0].pause);
        let slot = |k: u32| 0x3000 + 500 * k;
        let rd32 = |a: u32| match a {
            0x4b24a0 => 0x3000,
            _ if (0..3).any(|k| a == slot(k) + 0x2c) => 0x0e,
            _ if (0..3).any(|k| a == slot(k) + 0x0c) => 0x4000_0000,
            _ if a == slot(0) + 0xfc => 0x9000,
            _ if a == slot(1) + 0xfc => 0x9100,
            0x9010 => u32::from_le_bytes([1, 1, 12, 18]),
            0x9110 => u32::from_le_bytes([1, 7, 42, 0]),
            _ => 0,
        };
        assert_eq!(pool_slots(&rows[0], &rd32, &|_| 3), [slot(0)]);
    }
}
