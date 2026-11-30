//! CPU steps around the 4x model, as the reference upscale script except alpha (nearest x4). Local-model
//! draft (spec/prepost.md); bleed kept, model_input / finish rewritten in review (Claude).

pub fn bleed(rgba: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut rgb = vec![0.0f32; w * h * 3];
    let mut known = vec![false; w * h];
    
    // Initialize from rgba
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            rgb[i * 3 + 0] = rgba[i * 4 + 0] as f32;
            rgb[i * 3 + 1] = rgba[i * 4 + 1] as f32;
            rgb[i * 3 + 2] = rgba[i * 4 + 2] as f32;
            known[i] = rgba[i * 4 + 3] > 0;
        }
    }
    
    // Bleed for 64 iterations
    for _ in 0..64 {
        if known.iter().all(|&k| k) {
            break;
        }
        
        // Pad rgb and known
        let pad_rgb = pad_rgb(&rgb, w, h);
        let pad_known = pad_known(&known, w, h);
        
        let mut s = vec![0.0f32; w * h * 3];
        let mut n = vec![0.0f32; w * h];
        
        // Accumulate in order dy=0,1,2 then dx=0,1,2
        for dy in 0..3 {
            for dx in 0..3 {
                let k = pad_known[dy..dy + h]
                    .iter()
                    .map(|row| &row[dx..dx + w])
                    .collect::<Vec<_>>();
                
                for y in 0..h {
                    for x in 0..w {
                        let k_val = k[y][x];
                        let i = y * w + x;
                        s[i * 3 + 0] += pad_rgb[dy + y][dx + x][0] * k_val;
                        s[i * 3 + 1] += pad_rgb[dy + y][dx + x][1] * k_val;
                        s[i * 3 + 2] += pad_rgb[dy + y][dx + x][2] * k_val;
                        n[i] += k_val;
                    }
                }
            }
        }
        
        // Compute new values
        let mut new = vec![false; w * h];
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                if !known[i] && n[i] > 0.0 {
                    new[i] = true;
                }
            }
        }
        
        // Update rgb and known
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                if new[i] {
                    rgb[i * 3 + 0] = s[i * 3 + 0] / n[i];
                    rgb[i * 3 + 1] = s[i * 3 + 1] / n[i];
                    rgb[i * 3 + 2] = s[i * 3 + 2] / n[i];
                    known[i] = true;
                }
            }
        }
    }
    
    // Round and convert to u8
    rgb.iter()
        .map(|&x| x.round_ties_even().max(0.0).min(255.0) as u8)
        .collect()
}

fn pad_rgb(rgb: &[f32], w: usize, h: usize) -> Vec<Vec<[f32; 3]>> {
    let mut padded = vec![vec![[0.0f32; 3]; w + 2]; h + 2];
    
    // Copy rgb into center
    for y in 0..h {
        for x in 0..w {
            padded[y + 1][x + 1] = [
                rgb[(y * w + x) * 3 + 0],
                rgb[(y * w + x) * 3 + 1],
                rgb[(y * w + x) * 3 + 2]
            ];
        }
    }
    
    // Pad edges
    for y in 0..h + 2 {
        padded[y][0] = padded[y][1];
        padded[y][w + 1] = padded[y][w];
    }
    
    for x in 0..w + 2 {
        padded[0][x] = padded[1][x];
        padded[h + 1][x] = padded[h][x];
    }
    
    padded
}

fn pad_known(known: &[bool], w: usize, h: usize) -> Vec<Vec<f32>> {
    let mut padded = vec![vec![0.0f32; w + 2]; h + 2];
    
    // Copy known into center
    for y in 0..h {
        for x in 0..w {
            padded[y + 1][x + 1] = if known[y * w + x] { 1.0 } else { 0.0 };
        }
    }
    
    // Pad edges
    for y in 0..h + 2 {
        padded[y][0] = padded[y][1];
        padded[y][w + 1] = padded[y][w];
    }
    
    for x in 0..w + 2 {
        padded[0][x] = padded[1][x];
        padded[h + 1][x] = padded[h][x];
    }
    
    padded
}

/// the model input: bled RGB padded by `p` texels on every side with edge replication, planar f32 [3][H][W],
/// H = h + 2p, W = w + 2p, values byte / 255.0 (review rewrite, Claude: the draft skipped the bleed and mixed layouts)
pub fn model_input(rgba: &[u8], w: usize, h: usize, p: usize) -> (Vec<f32>, usize, usize) {
    let rgb = bleed(rgba, w, h);
    let (pw, ph) = (w + 2 * p, h + 2 * p);
    let mut out = vec![0.0f32; 3 * pw * ph];
    for y in 0..ph {
        let sy = y.saturating_sub(p).min(h - 1);
        for x in 0..pw {
            let sx = x.saturating_sub(p).min(w - 1);
            for c in 0..3 { out[c * pw * ph + y * pw + x] = rgb[(sy * w + sx) * 3 + c] as f32 / 255.0; }
        }
    }
    (out, ph, pw)
}

/// the final RGBA8 (4w x 4h, rows top-first): RGB = the model output `out` (planar [3][oh][ow] of the padded input)
/// cropped to [4p, 4p + 4h) x [4p, 4p + 4w), clamped to 0..1, * 255, round half to even; alpha = source alpha nearest x4
/// (review rewrite, Claude)
pub fn finish(rgba: &[u8], w: usize, h: usize, p: usize, out: &[f32], ow: usize, oh: usize) -> Vec<u8> {
    let (fw, fh) = (4 * w, 4 * h);
    let mut res = vec![0u8; fw * fh * 4];
    for y in 0..fh {
        for x in 0..fw {
            let (sy, sx) = (y + 4 * p, x + 4 * p);
            let d = (y * fw + x) * 4;
            for c in 0..3 {
                let v = out[c * ow * oh + sy * ow + sx].clamp(0.0, 1.0) * 255.0;
                res[d + c] = v.round_ties_even() as u8;
            }
            res[d + 3] = rgba[((y / 4) * w + x / 4) * 4 + 3];
        }
    }
    res
}

#[cfg(test)]
mod tests {
    use super::*;
    
    #[test]
    fn test_bleed() {
        // Test case: 2x1 image [opaque (10,20,30), transparent]
        let rgba = vec![10, 20, 30, 255, 0, 0, 0, 0];
        let result = bleed(&rgba, 2, 1);
        assert_eq!(result, vec![10, 20, 30, 10, 20, 30]); // Should bleed twice to (10,20,30)
    }
    
    #[test]
    fn fully_transparent_keeps_rgb() {
        let rgba = vec![1, 2, 3, 0, 4, 5, 6, 0, 7, 8, 9, 0, 10, 11, 12, 0];
        assert_eq!(bleed(&rgba, 2, 2), vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]);
    }

    #[test]
    fn model_input_pads_by_edge() {
        let rgba = vec![255, 0, 0, 255, 0, 0, 255, 255];   // 2x1: red, blue
        let (v, h, w) = model_input(&rgba, 2, 1, 1);
        assert_eq!((h, w), (3, 4));
        // R plane rows: 1 1 0 0 (each row); B plane: 0 0 1 1
        assert_eq!(&v[0..4], &[1.0, 1.0, 0.0, 0.0]);
        assert_eq!(&v[2 * 12 + 4..2 * 12 + 8], &[0.0, 0.0, 1.0, 1.0]);
    }

    #[test]
    fn finish_alpha_nearest_and_crop() {
        let rgba = vec![9, 9, 9, 6];
        let (ow, oh) = (12, 12);   // 1x1 image padded by 1 -> 3x3 -> 12x12 out
        let mut out = vec![0.0f32; 3 * ow * oh];
        for y in 4..8 { for x in 4..8 { out[y * ow + x] = 0.5; } }   // R inside the crop: 0.5 -> 127.5 -> 128 (ties even)
        let r = finish(&rgba, 1, 1, 1, &out, ow, oh);
        assert_eq!(r.len(), 64);
        assert!(r.chunks(4).all(|p| p == [128, 0, 0, 6]));
    }
}
