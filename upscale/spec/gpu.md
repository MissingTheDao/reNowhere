# Task: write `src/gpu.rs` (Rust 2021; crates wgpu 30, pollster 1, bytemuck 1) and `src/conv.wgsl`: run an ESRGAN
# 4x network (fp32) on the GPU

## Given (do not rewrite)
```rust
// crate::weights
pub struct Conv { pub name: String, pub out_ch: usize, pub in_ch: usize, pub w: Vec<f32> /* [o][i][ky][kx] */, pub b: Vec<f32> }
pub struct Model { pub convs: Vec<Conv> }   // 351 layers, network order (index table below)
```
Layer indices in `convs`: 0 = first conv (3->64); for block b in 0..23, rdb r in 0..3, conv c in 0..5:
index 1 + b*15 + r*5 + c (conv c reads 64 + 32*c channels; c < 4 writes 32 channels with LeakyReLU(0.2); c == 4 writes 64
channels, no activation); 346 = trunk conv (64->64, no act); 347 = up conv 1, 348 = up conv 2, 349 = HR conv
(64->64, LeakyReLU 0.2 each); 350 = last conv (64->3, no act).

## Network (PyTorch reference semantics; conv = 3x3, stride 1, zero padding 1)
```
fea  = conv0(img)                                   # img: [3][H][W] in 0..1
x    = fea
repeat 23 blocks:                                   # RRDB
    r = x
    for rdb in 0..3:                                # RDB
        x1 = lrelu(c0(x)); x2 = lrelu(c1(cat(x,x1))); x3 = lrelu(c2(cat(x,x1,x2))); x4 = lrelu(c3(cat(x,x1,x2,x3)))
        x  = c4(cat(x,x1,x2,x3,x4)) * 0.2 + x
    x = x * 0.2 + r
t    = trunk(x) + fea
u1   = lrelu(up1(nearest2x(t)))                     # [64][2H][2W]
u2   = lrelu(up2(nearest2x(u1)))                    # [64][4H][4W]
out  = last(lrelu(hr(u2)))                          # [3][4H][4W], then clamp(0, 1)
```

## Buffer plan (all storage buffers of f32, planar layout [c][y][x])
- IMG [3][H][W]; F [64] (fea); R [64] (block input copy); X, Y [192] each (concat buffers: channels 0..64 = x,
  64..96 = x1, 96..128 = x2, 128..160 = x3, 160..192 = x4); T [64]; U1 [64][2H][2W]; V1 [64][2H][2W]; U2, V2, V3
  [64][4H][4W]; OUT [3][4H][4W].
- An RDB reads concat buffer S (ch 0..64 = x) and writes its conv1..4 results into S's channels 64..192, then conv5
  with residual (scale 0.2, residual = S ch 0..64) into D ch 0..64 where D is the other concat buffer. Per block:
  copy X[0..64] -> R; RDB X->Y; RDB Y->X; RDB X->Y; then X[0..64] = 0.2 * Y[0..64] + R (axpy kernel).
- conv0 writes F; copy F -> X[0..64]; after the blocks: trunk reads X[0..64], writes T with residual F (scale 1.0:
  T = conv + F). Then up / conv steps as above.

## WGSL kernels (one module `conv.wgsl`, f32 only)
1. `conv3x3`: workgroup_size(8, 8, 1). global_id.x = x, global_id.y = row within the band (+ params.y0),
   global_id.z = output-channel group g (4 output channels per invocation). Bindings (group 0): 0 input
   (array<f32>, read), 1 output (array<f32>, read_write), 2 residual (array<f32>, read), 3 weights
   (array<vec4<f32>>, read), 4 bias (array<f32>, read), 5 uniform Params { w, h, y0, rows, in_off, in_ch, out_off,
   out_ch, w_off, b_off, act, res_off, res_scale (f32), has_res, pad0, pad1 } (u32 except res_scale).
   in channel ci at pixel (x, y) = input[in_off + ci*w*h + y*w + x]; outside the image = 0.
   Weights repacked on the CPU: for group g, input channel ci, tap t (= ky*3 + kx): vec4 at index
   w_off + (g * in_ch + ci) * 9 + t holds the weights of output channels 4g..4g+3 (missing channels = 0).
   acc = vec4(bias[b_off+4g .. +3]) (missing = 0); acc += in * w over ci, ky, kx (input pixel (x+kx-1, y+ky-1));
   if act: acc = select(acc*0.2, acc, acc >= 0); if has_res: acc = acc * res_scale + residual[res_off + oc*w*h + p];
   write output[out_off + oc*w*h + y*w + x] for the 4 channels oc = 4g+k < out_ch. Skip x >= w or y >= h.
2. `up2x`: nearest 2x: out[c][y][x] = in[c][y/2][x/2] for the given channel count, size (2w, 2h).
3. `axpy`: out[out_off + i] = a * src[src_off + i] + (if has_y { y[y_off + i] } else { 0 }) for i < n (copy = a 1, no y).
Each with its own small uniform struct; dispatch counts computed on the CPU.

## Rust API (exactly)
```rust
pub struct Upscaler { /* device, queue, pipelines, the weights buffer (all layers repacked into one vec4 array) and
                         the bias buffer, per-layer (w_off, b_off) */ }
impl Upscaler {
    /// picks a high-performance adapter; Err if none, if its device_type is DeviceType::Cpu ("software renderer"),
    /// or if its max_storage_buffer_binding_size < `need_binding` bytes. Requests the adapter's own limits.
    pub fn new(model: &crate::weights::Model, need_binding: u64) -> Result<Upscaler, String>;
    /// runs the network on img ([3][h][w] f32) and returns ([3][4h][4w] f32 clamped to 0..1). Buffers are created per
    /// call (sized for this h, w). conv dispatches are split into row bands of at most `band` rows (Windows GPU
    /// timeout); all work for one call goes into command encoders submitted in order; the result is read back with a
    /// mapped staging buffer (pollster::block_on on the map callback / device.poll(wgpu::PollType::Wait)).
    pub fn run(&self, img: &[f32], w: usize, h: usize, band: usize) -> Result<Vec<f32>, String>;
}
```
Uniforms: create one uniform buffer per dispatch (simple) or one buffer with 256-byte aligned records and dynamic
offsets (preferred). Bind groups per dispatch are fine. Use `wgpu::util::DeviceExt::create_buffer_init`.
Output both files: first `src/gpu.rs`, then a line `// ===== conv.wgsl =====`, then the WGSL source
(include it in gpu.rs with include_str!("conv.wgsl")).
