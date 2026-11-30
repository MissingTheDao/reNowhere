//! Game-agnostic 4x texture upscaler (advisor 2026-11-27): ESRGAN-layout weights (weights.rs), the network on wgpu in
//! fp32 (gpu.rs), the CPU steps around it (prepost.rs). RGBA8 in, RGBA8 4x out; only RGB goes through the model, alpha
//! is the source alpha nearest x4 (PS1 semi-transparency codes kept exactly).
pub mod gpu;
pub mod prepost;
pub mod weights;

/// edge padding around every image before the model (as the dev pipeline upscale2.py)
pub const PAD: usize = 8;

/// the largest padded side processed whole (advisor 2026-11-27: the 4x buffers of 64 channels stay under 128 MiB)
pub const WHOLE_MAX: usize = 176;

/// tile core and context: 112 + 32 (= WHOLE_MAX per tile). Advisor started at 128 + 16; its seam band (+-4 output texels)
/// reached max abs 8..14 vs the whole run, 112 + 32 gives 1 (gate G1b, 2026-11-27). Cut from the padded image; cores only
pub const TILE: usize = 112;
pub const CONTEXT: usize = 32;

/// the network over a padded planar image ([3][ph][pw]) in tiles: each tile = core + CONTEXT on every side (clamped to
/// the image), the 4x output of its core copied into the full result ([3][4ph][4pw])
pub fn run_tiled(up: &gpu::Upscaler, img: &[f32], pw: usize, ph: usize, tile: usize, ctx: usize) -> Result<Vec<f32>, String> {
    let (ow, oh) = (4 * pw, 4 * ph);
    let mut out = vec![0.0f32; 3 * ow * oh];
    for ty in (0..ph).step_by(tile) {
        for tx in (0..pw).step_by(tile) {
            let (cw, ch) = (tile.min(pw - tx), tile.min(ph - ty));
            let (x0, y0) = (tx.saturating_sub(ctx), ty.saturating_sub(ctx));
            let (x1, y1) = ((tx + cw + ctx).min(pw), (ty + ch + ctx).min(ph));
            let (tw, th) = (x1 - x0, y1 - y0);
            let mut t = vec![0.0f32; 3 * tw * th];
            for c in 0..3 { for y in 0..th { let s = c * pw * ph + (y0 + y) * pw + x0; t[c * tw * th + y * tw..][..tw].copy_from_slice(&img[s..s + tw]); } }
            let r = up.run(&t, tw, th, 64)?;
            let (rw, rh) = (4 * tw, 4 * th);
            let (ox, oy) = (4 * (tx - x0), 4 * (ty - y0));
            for c in 0..3 { for y in 0..4 * ch {
                let s = c * rw * rh + (oy + y) * rw + ox;
                let d = c * ow * oh + (4 * ty + y) * ow + 4 * tx;
                out[d..d + 4 * cw].copy_from_slice(&r[s..s + 4 * cw]);
            } }
        }
    }
    Ok(out)
}

/// one texture, tiled: RGBA8 w x h -> RGBA8 4w x 4h
pub fn upscale(up: &gpu::Upscaler, rgba: &[u8], w: usize, h: usize) -> Result<Vec<u8>, String> {
    let (img, ph, pw) = prepost::model_input(rgba, w, h, PAD);
    // test aid: TILE_CORE / TILE_CTX override the tile geometry (seam experiments)
    let env = |k: &str, d: usize| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
    let out = run_tiled(up, &img, pw, ph, env("TILE_CORE", TILE), env("TILE_CTX", CONTEXT))?;
    Ok(prepost::finish(rgba, w, h, PAD, &out, 4 * pw, 4 * ph))
}

/// any texture: whole when its padded side fits WHOLE_MAX, else tiled
pub fn upscale_any(up: &gpu::Upscaler, rgba: &[u8], w: usize, h: usize) -> Result<Vec<u8>, String> {
    if w.max(h) + 2 * PAD <= WHOLE_MAX { upscale_whole(up, rgba, w, h) } else { upscale(up, rgba, w, h) }
}

/// one texture through the network, whole (no tiles): RGBA8 w x h -> RGBA8 4w x 4h
pub fn upscale_whole(up: &gpu::Upscaler, rgba: &[u8], w: usize, h: usize) -> Result<Vec<u8>, String> {
    let (img, ph, pw) = prepost::model_input(rgba, w, h, PAD);
    let out = up.run(&img, pw, ph, 64)?;
    Ok(prepost::finish(rgba, w, h, PAD, &out, 4 * pw, 4 * ph))
}
