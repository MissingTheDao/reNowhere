
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tim {
    pub bpp: u8,
    pub clut: Option<(usize, usize, Vec<u16>)>, // (width, height, entries row-major)
    pub w16: usize,
    pub h: usize,
    pub data: Vec<u16>,
    pub end: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TimError {
    NotTim(usize),
    Truncated,
}

/// TIM at `off`: u32 magic 0x10, u32 flags (bits 0-2 bpp: 0 = 4, 1 = 8, 2 = 15, 3 = 24; bit 3 = CLUT present);
/// optional CLUT block then the image block; block = u32 length (incl. its 12-byte header), u16 x, y, w, h, then
/// w*h u16 little-endian. `end` = offset after the image block.
pub fn parse(b: &[u8], off: usize) -> Result<Tim, TimError> {
    if off + 8 > b.len() {
        return Err(TimError::Truncated);
    }
    let magic = u32::from_le_bytes(b[off..off + 4].try_into().unwrap());
    if magic != 0x10 {
        return Err(TimError::NotTim(off));
    }
    let flags = u32::from_le_bytes(b[off + 4..off + 8].try_into().unwrap());
    let bpp = (flags & 7) as u8;
    let has_clut = (flags & 8) != 0;

    let mut o = off + 8;
    let clut = if has_clut {
        if o + 12 > b.len() {
            return Err(TimError::Truncated);
        }
        let clut_len = u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
        let _cx = u16::from_le_bytes(b[o + 4..o + 6].try_into().unwrap());
        let _cy = u16::from_le_bytes(b[o + 6..o + 8].try_into().unwrap());
        let cw = u16::from_le_bytes(b[o + 8..o + 10].try_into().unwrap());
        let ch = u16::from_le_bytes(b[o + 10..o + 12].try_into().unwrap());

        let entries = cw as usize * ch as usize; // review fix: no u16 product
        let data_start = o + 12;
        let data_end = data_start + entries * 2;
        if data_end > b.len() {
            return Err(TimError::Truncated);
        }
        let clut_data: Vec<u16> = (0..entries)
            .map(|i| {
                u16::from_le_bytes(b[data_start + i * 2..data_start + i * 2 + 2].try_into().unwrap())
            })
            .collect();
        o += clut_len as usize;
        Some((cw as usize, ch as usize, clut_data))
    } else {
        None
    };

    if o + 12 > b.len() {
        return Err(TimError::Truncated);
    }
    let img_len = u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
    let _ix = u16::from_le_bytes(b[o + 4..o + 6].try_into().unwrap());
    let _iy = u16::from_le_bytes(b[o + 6..o + 8].try_into().unwrap());
    let iw = u16::from_le_bytes(b[o + 8..o + 10].try_into().unwrap());
    let ih = u16::from_le_bytes(b[o + 10..o + 12].try_into().unwrap());

    let data_start = o + 12;
    let num_words = iw as usize * ih as usize; // review fix: u16 product overflowed for 512x512
    let data_end = data_start + num_words * 2;
    if data_end > b.len() {
        return Err(TimError::Truncated);
    }
    let data: Vec<u16> = (0..num_words)
        .map(|i| {
            u16::from_le_bytes(b[data_start + i * 2..data_start + i * 2 + 2].try_into().unwrap())
        })
        .collect();

    let end = o + img_len as usize;

    Ok(Tim {
        bpp,
        clut,
        w16: iw as usize,
        h: ih as usize,
        data,
        end,
    })
}

/// 15-bit colour 0bSBBBBBGGGGGRRRRR -> RGBA: r,g,b = c5 * 255 / 31 (integer division); a = 0 if c == 0,
/// 128 if bit 15 set, else 255.
pub fn c15_to_rgba(c: u16) -> [u8; 4] {
    let r = ((c & 31) as u32 * 255 / 31) as u8;
    let g = (((c >> 5) & 31) as u32 * 255 / 31) as u8;
    let b = (((c >> 10) & 31) as u32 * 255 / 31) as u8;
    let a = if c == 0 {
        0
    } else if c & 0x8000 != 0 {
        128
    } else {
        255
    };
    [r, g, b, a]
}

/// Pixels row-major RGBA. Width: 4 bpp = w16*4, 8 bpp = w16*2, 15 bpp = w16, 24 bpp = w16*2/3.
/// 4/8 bpp: index nibbles/bytes low first; palette = clut row `clut_row` (or the identity 0..255 as u16 when no CLUT).
/// 24 bpp, exactly: raw = every u16 of data as 2 little-endian bytes (low byte first); row stride = w16 * 2 bytes;
/// width = w16 * 2 / 3 (integer); pixel (x, y) = raw[y*w16*2 + 3*x], raw[y*w16*2 + 3*x + 1], raw[y*w16*2 + 3*x + 2]
/// as R, G, B, alpha 255. Write it as two nested loops; no intermediate u16 or u32 packing.
pub fn to_rgba(t: &Tim, clut_row: usize) -> (usize, usize, Vec<u8>) {
    match t.bpp {
        0 => {
            // 4 bpp
            let w = t.w16 * 4;
            let h = t.h;
            let mut out = vec![0u8; w * h * 4];
            let pal = palette(t, clut_row); // review fix: the chosen CLUT row; identity 0..255 without a CLUT
            
            for y in 0..h {
                for x in 0..w {
                    let idx = y * t.w16 + x / 4;
                    if idx >= t.data.len() { break; }
                    let shift = (x % 4) * 4;
                    let color_idx = (t.data[idx] >> shift) & 0xF;
                    let color_val = if color_idx < pal.len() as u16 {
                        pal[color_idx as usize]
                    } else {
                        0
                    };
                    let rgba = c15_to_rgba(color_val);
                    let out_idx = (y * w + x) * 4;
                    out[out_idx] = rgba[0];
                    out[out_idx + 1] = rgba[1];
                    out[out_idx + 2] = rgba[2];
                    out[out_idx + 3] = rgba[3];
                }
            }
            (w, h, out)
        }
        1 => {
            // 8 bpp
            let w = t.w16 * 2;
            let h = t.h;
            let mut out = vec![0u8; w * h * 4];
            let pal = palette(t, clut_row); // review fix: the chosen CLUT row; identity 0..255 without a CLUT

            for y in 0..h {
                for x in 0..w {
                    let idx = y * t.w16 + x / 2;
                    if idx >= t.data.len() { break; }
                    let color_idx = if x % 2 == 0 {
                        t.data[idx] & 0xFF
                    } else {
                        (t.data[idx] >> 8) & 0xFF
                    };
                    let color_val = if color_idx < pal.len() as u16 {
                        pal[color_idx as usize]
                    } else {
                        0
                    };
                    let rgba = c15_to_rgba(color_val);
                    let out_idx = (y * w + x) * 4;
                    out[out_idx] = rgba[0];
                    out[out_idx + 1] = rgba[1];
                    out[out_idx + 2] = rgba[2];
                    out[out_idx + 3] = rgba[3];
                }
            }
            (w, h, out)
        }
        2 => {
            // 15 bpp
            let w = t.w16;
            let h = t.h;
            let mut out = vec![0u8; w * h * 4];

            for y in 0..h {
                for x in 0..w {
                    let idx = y * w + x;
                    if idx >= t.data.len() { break; }
                    let rgba = c15_to_rgba(t.data[idx]);
                    let out_idx = (y * w + x) * 4;
                    out[out_idx] = rgba[0];
                    out[out_idx + 1] = rgba[1];
                    out[out_idx + 2] = rgba[2];
                    out[out_idx + 3] = rgba[3];
                }
            }
            (w, h, out)
        }
        3 => {
            // 24 bpp
            let w = t.w16 * 2 / 3;
            let h = t.h;
            let row_stride = t.w16 * 2;
            let mut out = vec![0u8; w * h * 4];

            for y in 0..h {
                let base = y * row_stride;
                for x in 0..w {
                    let byte_idx = base + x * 3;
                    if byte_idx + 2 >= t.data.len() * 2 { break; }
                    // Convert data to raw bytes manually
                    let raw_bytes: Vec<u8> = t.data.iter().flat_map(|&val| val.to_le_bytes()).collect();
                    let r = raw_bytes[byte_idx];
                    let g = raw_bytes[byte_idx + 1];
                    let b = raw_bytes[byte_idx + 2];
                    let out_idx = (y * w + x) * 4;
                    out[out_idx] = r;
                    out[out_idx + 1] = g;
                    out[out_idx + 2] = b;
                    out[out_idx + 3] = 255;
                }
            }
            (w, h, out)
        }
        _ => {
            let w = 0;
            let h = 0;
            let out = vec![];
            (w, h, out)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_c15_to_rgba_zero() {
        assert_eq!(c15_to_rgba(0), [0, 0, 0, 0]);
    }

    #[test]
    fn test_c15_to_rgba_max() {
        assert_eq!(c15_to_rgba(0x7fff), [255, 255, 255, 255]);
    }

    #[test]
    fn test_c15_to_rgba_semi_transparent_red() {
        // 0x801f: bit 15 set (semi), R=31, G=0, B=0
        assert_eq!(c15_to_rgba(0x801f), [255, 0, 0, 128]);
    }

    #[test]
    fn test_parse_4bpp_with_clut() {
        // Build a minimal TIM manually:
        // Header: magic=0x10, flags=0x01 (4bpp, no clut bit? wait, let's add clut)
        // Let's do 4bpp with CLUT.
        // flags = 0x08 (clut) | 0x00 (4bpp) = 0x08
        // CLUT block: len=12+16*2=44, cx=16, cy=1, cw=16, ch=1
        // CLUT data: 16 entries. Entry 1 = 0x001f (red).
        // Image block: len=12+1*1*2=14, ix=0, iy=0, iw=1 (1 word), ih=1
        // Image data: 0x1111 (indices 1, 1, 1, 1)
        
        let mut buf = Vec::new();
        // Header
        buf.extend_from_slice(&0x10u32.to_le_bytes());
        buf.extend_from_slice(&0x08u32.to_le_bytes()); // flags: clut present, 4bpp
        
        // CLUT block
        let clut_len: u32 = 12 + 16 * 2;
        buf.extend_from_slice(&clut_len.to_le_bytes());
        buf.extend_from_slice(&16u16.to_le_bytes()); // cx
        buf.extend_from_slice(&1u16.to_le_bytes());  // cy
        buf.extend_from_slice(&16u16.to_le_bytes()); // cw
        buf.extend_from_slice(&1u16.to_le_bytes());  // ch
        // 16 entries
        for i in 0..16 {
            let val = i as u16; // identity palette for simplicity, but entry 1 is 0x001f?
            // Wait, spec says entry 1 = 0x001f.
            let entry = if i == 1 { 0x001f } else { i as u16 };
            buf.extend_from_slice(&entry.to_le_bytes());
        }
        
        // Image block
        let img_len: u32 = 12 + 1 * 1 * 2;
        buf.extend_from_slice(&img_len.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes()); // ix
        buf.extend_from_slice(&0u16.to_le_bytes()); // iy
        buf.extend_from_slice(&1u16.to_le_bytes()); // iw
        buf.extend_from_slice(&1u16.to_le_bytes()); // ih
        buf.extend_from_slice(&0x1111u16.to_le_bytes()); // data
        
        let tim = parse(&buf, 0).unwrap();
        assert_eq!(tim.bpp, 0);
        assert!(tim.clut.is_some());
        let (_, _, clut_entries) = tim.clut.clone().unwrap();
        assert_eq!(clut_entries[1], 0x001f);
        assert_eq!(tim.w16, 1);
        assert_eq!(tim.h, 1);
        assert_eq!(tim.data, vec![0x1111]);
        
        let (w, h, rgba) = to_rgba(&tim, 0);
        assert_eq!(w, 4);
        assert_eq!(h, 1);
        assert_eq!(rgba.len(), 16);
        
        // Each pixel should be red (255, 0, 0, 255) because index 1 maps to 0x001f
        for i in 0..4 {
            let off = i * 4;
            assert_eq!(rgba[off], 255);
            assert_eq!(rgba[off + 1], 0);
            assert_eq!(rgba[off + 2], 0);
            assert_eq!(rgba[off + 3], 255);
        }
    }
}

/// Review fix: palette = CLUT row `clut_row` (width cw), as the reference's clut[clut_row]; the identity 0..255 when
/// the TIM has no CLUT. An out-of-range row gives an empty palette (indices then map to 0 as before).
fn palette(t: &Tim, clut_row: usize) -> Vec<u16> {
    match &t.clut {
        Some((cw, _, e)) => e.get(clut_row * cw..clut_row * cw + cw).map(|r| r.to_vec()).unwrap_or_default(),
        None => (0..256u16).collect(),
    }
}
