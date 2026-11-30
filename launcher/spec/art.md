# Task: write `art.rs` for the reNowhere launcher (Rust 2021, std only)

## Public API (exactly)
```rust
/// an RGBA8 image, rows top-first
pub struct Image { pub w: u32, pub h: u32, pub px: Vec<u8> }

/// Windows BMP decoder for the disc's 8-bit paletted pictures (and 24-bit): BITMAPFILEHEADER (14 bytes: "BM", u32 size,
/// u32 reserved, u32 pixel-data offset at byte 10) + BITMAPINFOHEADER (at 14: u32 header size (40), i32 width at 18,
/// i32 height at 22 (positive = rows stored bottom-up, negative = top-down), u16 planes at 26, u16 bit count at 28,
/// u32 compression at 30 (only 0 = BI_RGB supported), u32 colours used at 46 (0 = 2^bitcount)). Palette follows the
/// info header (at 14 + header size): 4 bytes per entry B, G, R, reserved. Each row is padded to a multiple of 4 bytes.
/// 8-bit: one palette index per pixel; 24-bit: B, G, R per pixel. Output alpha 255. Err(String) on anything else.
pub fn decode_bmp(bytes: &[u8]) -> Result<Image, String>;

/// The four title textures the launcher draws (the game's logo halves and its menu-panel pieces), as the game uploads
/// them: OpenGL rows bottom-first, RGBA8. Identified by FNV-1a 64 of the uploaded bytes.
pub const LOGO: [u64; 2] = [0x577e2ba72124cdfd, 0xede588ae6a0bb30d];      // 512 x 128 each
pub const PANEL: [u64; 2] = [0x04538e2fd1cd4183, 0x34ccd01f97bc1bd8];     // 128 x 128 each

/// Loads texture `key` of upload size (w, h): first an upscaled pack version from `texpack`
/// (file "<key as 16 lowercase hex>_<W>x<H>.rgba" with W/w == H/h an integer k >= 2, W*H*4 bytes; take the largest
/// such file, then box-filter it down by the largest integer factor that keeps it >= max(w, h) * 4 / max(w,h)... i.e.
/// so its width stays >= 2 * w), else "<key hex>.rgba" in `art` (w*h*4 bytes). Rows flipped to top-first. None if neither.
pub fn load_texture(art: &Path, texpack: &Path, key: u64, w: u32, h: u32) -> Option<Image>;

/// the 4n x n menu panel from the two n x n pieces A and B (top-first): columns [A | B | B mirrored | A mirrored]
pub fn compose_panel(a: &Image, b: &Image) -> Option<Image>;   // None if sizes differ or not square

/// After a capture run of the game with TEXDUMP=<dump> (files "<name>_<w>x<h>.rgba"), find the four textures by FNV-1a
/// 64 of each file's bytes and copy each found one to "<art>/<key hex>.rgba". Returns how many of the 4 were found.
pub fn harvest(dump: &Path, art: &Path) -> usize;
```
`fnv1a64(h, bytes)` and `FNV_START` exist in `crate::setup` (use them).

## Box filter
Average each k x k block per channel with premultiplied alpha: sum(c * a) / sum(a) for colour (0 if sum(a) == 0),
alpha = sum(a) / (k*k), rounded.

## Constraints
No panics on bad input (bounds-check everything, use checked arithmetic for sizes). Output only the Rust source.
