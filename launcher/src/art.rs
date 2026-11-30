//! Launcher art: the disc's title illustration (BMP) and the game's own title textures (logo halves, menu-panel pieces)
//! captured from a title boot of the game binary, or their texture-pack versions. Local-model draft (spec/art.md);
//! decode_bmp bounds/row order and everything below it rewritten in review (Claude).
use std::path::Path;
use crate::setup::{fnv1a64, FNV_START};

/// an RGBA8 image, rows top-first
pub struct Image { pub w: u32, pub h: u32, pub px: Vec<u8> }

fn u32_at(b: &[u8], o: usize) -> Option<u32> { b.get(o..o + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]])) }
fn u16_at(b: &[u8], o: usize) -> Option<u16> { b.get(o..o + 2).map(|s| u16::from_le_bytes([s[0], s[1]])) }

/// Windows BMP, 8-bit paletted or 24-bit, BI_RGB
pub fn decode_bmp(bytes: &[u8]) -> Result<Image, String> {
    let bad = || "not a supported BMP".to_string();
    if bytes.get(0..2) != Some(b"BM") { return Err(bad()); }
    let offset = u32_at(bytes, 10).ok_or_else(bad)? as usize;
    let header_size = u32_at(bytes, 14).ok_or_else(bad)? as usize;
    let width = u32_at(bytes, 18).ok_or_else(bad)? as i32;
    let height = u32_at(bytes, 22).ok_or_else(bad)? as i32;
    let bit_count = u16_at(bytes, 28).ok_or_else(bad)?;
    let compression = u32_at(bytes, 30).ok_or_else(bad)?;
    let colours_used = u32_at(bytes, 46).ok_or_else(bad)? as usize;
    if compression != 0 || !(bit_count == 8 || bit_count == 24) || width <= 0 || height == 0 || width > 16384 || height.abs() > 16384 { return Err(bad()); }
    let (w, h) = (width as usize, height.unsigned_abs() as usize);
    let row_size = (w * bit_count as usize / 8 + 3) & !3;
    if bytes.len() < offset + row_size * h { return Err("BMP pixel data too short".into()); }
    let pal_start = 14 + header_size;
    let ncol = if colours_used == 0 { 256 } else { colours_used.min(256) };
    let mut px = vec![0u8; w * h * 4];
    for y in 0..h {
        let src_y = if height > 0 { h - 1 - y } else { y };   // positive height: stored bottom-up
        let row = &bytes[offset + src_y * row_size..offset + src_y * row_size + row_size];
        for x in 0..w {
            let d = (y * w + x) * 4;
            let (r, g, b) = if bit_count == 8 {
                let i = row[x] as usize;
                match (i < ncol).then(|| bytes.get(pal_start + i * 4..pal_start + i * 4 + 3)).flatten() { Some(p) => (p[2], p[1], p[0]), None => (0, 0, 0) }
            } else { (row[x * 3 + 2], row[x * 3 + 1], row[x * 3]) };
            px[d..d + 4].copy_from_slice(&[r, g, b, 255]);
        }
    }
    Ok(Image { w: w as u32, h: h as u32, px })
}

/// the game's title logo halves (512 x 128) and menu-panel pieces (128 x 128), FNV-1a 64 of the uploaded bytes
/// (render/src/menudraw.rs LOGO_HASH / PANEL_HASH)
pub const LOGO: [u64; 2] = [0x577e2ba72124cdfd, 0xede588ae6a0bb30d];
pub const PANEL: [u64; 2] = [0x04538e2fd1cd4183, 0x34ccd01f97bc1bd8];

fn flip_rows(px: &mut [u8], w: usize, h: usize) {
    let r = w * 4;
    for y in 0..h / 2 { let (a, b) = px.split_at_mut((h - 1 - y) * r); a[y * r..y * r + r].swap_with_slice(&mut b[..r]); }
}

/// k x k box filter, colours averaged premultiplied (as menudraw.rs box_down)
fn box_down(px: &[u8], w: usize, h: usize, k: usize) -> Vec<u8> {
    let (nw, nh) = (w / k, h / k);
    let mut out = vec![0u8; nw * nh * 4];
    for y in 0..nh { for x in 0..nw {
        let (mut s, mut a) = ([0u64; 3], 0u64);
        for dy in 0..k { for dx in 0..k {
            let i = ((y * k + dy) * w + x * k + dx) * 4;
            let al = px[i + 3] as u64;
            for c in 0..3 { s[c] += px[i + c] as u64 * al; }
            a += al;
        } }
        let o = (y * nw + x) * 4;
        for c in 0..3 { out[o + c] = if a == 0 { 0 } else { ((s[c] + a / 2) / a) as u8 }; }
        out[o + 3] = ((a + (k * k / 2) as u64) / (k * k) as u64) as u8;
    } }
    out
}

/// texture `key` (upload size w x h): the largest texture-pack version (box-filtered down while its width stays >=
/// 2 * w), else the captured original in `art`; rows top-first
pub fn load_texture(art: &Path, texpack: &Path, key: u64, w: u32, h: u32) -> Option<Image> {
    let (w, h) = (w as usize, h as usize);
    let prefix = format!("{key:016x}_");
    let mut best: Option<(usize, std::path::PathBuf)> = None;
    if let Ok(rd) = std::fs::read_dir(texpack) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let Some(dims) = name.strip_prefix(&prefix).and_then(|r| r.strip_suffix(".rgba")) else { continue };
            let Some((a, b)) = dims.split_once('x') else { continue };
            let (Ok(pw), Ok(ph)) = (a.parse::<usize>(), b.parse::<usize>()) else { continue };
            if pw % w != 0 || ph % h != 0 || pw / w != ph / h || pw / w < 2 { continue; }
            if best.as_ref().map_or(true, |b| pw / w > b.0) { best = Some((pw / w, e.path())); }
        }
    }
    if let Some((k, p)) = best {
        if let Ok(mut px) = std::fs::read(&p) {
            if px.len() == w * k * h * k * 4 {
                let f = (k / 2).max(1);
                if f > 1 { px = box_down(&px, w * k, h * k, f); }
                let (nw, nh) = (w * k / f, h * k / f);
                flip_rows(&mut px, nw, nh);
                return Some(Image { w: nw as u32, h: nh as u32, px });
            }
        }
    }
    let mut px = std::fs::read(art.join(format!("{key:016x}.rgba"))).ok()?;
    if px.len() != w * h * 4 { return None; }
    flip_rows(&mut px, w, h);
    Some(Image { w: w as u32, h: h as u32, px })
}

/// After a capture run with TEXDUMP=<dump>: the four textures found by the hash of each dumped file's bytes are copied
/// to <art>/<key>.rgba. Returns how many of the four exist in `art` afterwards.
pub fn harvest(dump: &Path, art: &Path) -> usize {
    let _ = std::fs::create_dir_all(art);
    let keys: Vec<u64> = LOGO.iter().chain(PANEL.iter()).copied().collect();
    if let Ok(rd) = std::fs::read_dir(dump) {
        for e in rd.flatten() {
            let Ok(b) = std::fs::read(e.path()) else { continue };
            let k = fnv1a64(FNV_START, &b);
            if keys.contains(&k) { let _ = std::fs::write(art.join(format!("{k:016x}.rgba")), &b); }
        }
    }
    keys.iter().filter(|k| art.join(format!("{k:016x}.rgba")).is_file()).count()
}

