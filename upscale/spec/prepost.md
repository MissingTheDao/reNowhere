# Task: write `src/prepost.rs` (Rust 2021, std only): the CPU steps around a 4x image model

Image = RGBA8, rows top-first, `&[u8]` of w*h*4. Must reproduce this Python (numpy) reference EXACTLY:
```python
def bleed(a):   # a: uint8 (h, w, 4)
    rgb = a[..., :3].astype(np.float32); known = a[..., 3] > 0
    for _ in range(64):
        if known.all(): break
        P = np.pad(rgb, ((1, 1), (1, 1), (0, 0)), mode='edge'); K = np.pad(known, 1, mode='edge').astype(np.float32)
        s = np.zeros_like(rgb); n = np.zeros(known.shape, np.float32)
        for dy in (0, 1, 2):
            for dx in (0, 1, 2):
                k = K[dy:dy + h, dx:dx + w]
                s += P[dy:dy + h, dx:dx + w] * k[..., None]; n += k
        new = (~known) & (n > 0)
        rgb[new] = s[new] / n[new][:, None]; known = known | new
    return rgb.round().astype(np.uint8)      # numpy round = round half to even
```
Notes: all sums in f32 in the order dy then dx (0,1,2 each); `s` and `n` accumulate per pixel in that order; the new
values of one iteration are computed from the previous iteration's rgb/known only (no in-place update during the
sweep); edge padding = clamp coordinates to the image. `rgb` stays f32 between iterations and is rounded once at the
end with `f32::round_ties_even`.

## API (exactly)
```rust
/// bled RGB (3 bytes per texel), as the Python above
pub fn bleed(rgba: &[u8], w: usize, h: usize) -> Vec<u8>;
/// the model input: bled RGB padded by `p` texels on every side with edge replication, as planar f32 [3][H][W]
/// (H = h + 2p, W = w + 2p), values byte / 255.0
pub fn model_input(rgba: &[u8], w: usize, h: usize, p: usize) -> (Vec<f32>, usize, usize);
/// the final RGBA8 (w*4 x h*4, rows top-first): RGB from the model output `out` (planar f32 [3][4H][4W] of the padded
/// input), cropped to the unpadded area [4p .. 4p + 4h) x [4p .. 4p + 4w), clamped to 0..1, * 255.0 and rounded with
/// round_ties_even; alpha = the source alpha scaled 4x nearest (each source texel -> a 4x4 block, byte-exact)
pub fn finish(rgba: &[u8], w: usize, h: usize, p: usize, out: &[f32], ow: usize, oh: usize) -> Vec<u8>;
```
Include #[cfg(test)] tests with hand-checkable values: a 2x1 image [opaque (10,20,30), transparent] bleeds to
(10,20,30) twice; a fully transparent 2x2 image keeps its RGB; finish's alpha of a 1x1 image with alpha 6 is sixteen 6s.
Output only the Rust source.
