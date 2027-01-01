//! Pictures of the launcher. The game's own art is read by gameart.rs.

/// an RGBA8 image, rows top-first
pub struct Image { pub w: u32, pub h: u32, pub px: Vec<u8> }

/// k x k box filter, colours averaged premultiplied (as menudraw.rs box_down)
pub fn box_down(px: &[u8], w: usize, h: usize, k: usize) -> Vec<u8> {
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
