# Task: write `src/gpu.rs` (Rust 2021; crates wgpu 30, pollster 1, bytemuck 1) : run an ESRGAN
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

## WGSL (exists; three modules, entry points and bindings)
- `conv.wgsl` entry `conv3x3`, workgroup (8,8,1): 0 input (storage read f32), 1 output (storage read_write f32),
  2 residual (storage read f32), 3 weights (storage read vec4<f32>), 4 bias (storage read vec4<f32>), 5 uniform Params
  {w,h,y0,rows,in_off,in_ch,out_off,out_ch,w_off,b_off,act,res_off: u32; res_scale: f32; has_res,pad0,pad1: u32}
  (64 bytes). gid.x = x, gid.y = row within band (y = y0 + gid.y, rows = band height), gid.z = output-channel group of 4.
  Weight vec4 index = w_off + (g*in_ch + ci)*9 + ky*3 + kx holds output channels 4g..4g+3 (missing = 0);
  bias vec4 index = b_off + g (missing channels = 0). Residual binding must always be bound (bind the input buffer
  when has_res = 0).
- `up2x.wgsl` entry `up2x`, workgroup 64: 0 in, 1 out (read_write), 2 uniform {w,h,ch,pad} (input size). Element
  index i = gid.x + gid.y * num_workgroups.x * 64 over ch*(2w)*(2h): dispatch (min(groups, 65535), ceil(groups/65535)).
- `axpy.wgsl` entry `axpy`, workgroup 64: 0 src, 1 y (bind src when has_y = 0), 2 out (read_write), 3 uniform
  {n, src_off, y_off, out_off: u32; a: f32; has_y, pad0, pad1: u32}; same 2-D element indexing as up2x.
Load each with `include_str!`.

## wgpu 30 API (use exactly these forms; they differ from older wgpu)
```rust
let instance = wgpu::Instance::new(wgpu::InstanceDescriptor { backends: wgpu::Backends::PRIMARY, ..wgpu::InstanceDescriptor::new_without_display_handle() });
let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
    power_preference: wgpu::PowerPreference::HighPerformance, compatible_surface: None, force_fallback_adapter: false, apply_limit_buckets: false,
})).map_err(|e| format!("no GPU adapter: {e}"))?;
let info = adapter.get_info();            // info.device_type == wgpu::DeviceType::Cpu -> refuse; info.name for messages
let limits = adapter.limits();            // request these exact limits
let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor { label: Some("upscale"), required_limits: limits, required_features: wgpu::Features::empty(), ..Default::default() })).map_err(|e| format!("device: {e}"))?;
let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("conv"), source: wgpu::ShaderSource::Wgsl(include_str!("conv.wgsl").into()) });
let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor { label: Some("conv"), layout: None, module: &module, entry_point: Some("conv3x3"), compilation_options: Default::default(), cache: None });
let layout = pipeline.get_bind_group_layout(0);
// buffers: wgpu::util::DeviceExt::create_buffer_init(&device, &wgpu::util::BufferInitDescriptor { label, contents: bytemuck::cast_slice(&v), usage })
// storage usage: wgpu::BufferUsages::STORAGE | COPY_SRC | COPY_DST; uniform: UNIFORM; readback: MAP_READ | COPY_DST
let bg = device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &layout, entries: &[wgpu::BindGroupEntry { binding: 0, resource: buf.as_entire_binding() }, ...] });
let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
{ let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: None, timestamp_writes: None });
  pass.set_pipeline(&pipeline); pass.set_bind_group(0, &bg, &[]); pass.dispatch_workgroups(x, y, z); }
enc.copy_buffer_to_buffer(&src, 0, &dst, 0, size);
queue.submit([enc.finish()]);
let slice = staging.slice(..);
slice.map_async(wgpu::MapMode::Read, |_| {});
device.poll(wgpu::PollType::wait_indefinitely()).map_err(|e| format!("poll: {e}"))?;
let data = slice.get_mapped_range();      // &[u8]; copy out with bytemuck::cast_slice::<u8, f32>(&data).to_vec()
```
Uniforms: one small uniform buffer per dispatch (create_buffer_init with the 64 / 16 / 32 byte struct as [u32; N]
with the f32 written via f32::to_bits). Submit one encoder per ~64 dispatches (keeps command buffers small).
Zero-fill: new storage buffers from create_buffer (mapped_at_creation false) are zero-initialised by wgpu.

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

Weight repack (CPU, once in new): for each layer with out_ch O, in_ch I: groups G = ceil(O/4); vec4 array of
G*I*9 entries; entry (g*I + ci)*9 + t = [w[(4g+k)*I*9 + ci*9 + t] for k in 0..4, 0 if 4g+k >= O]; bias G vec4.
Append all layers into one weights vec and one bias vec, remembering (w_off, b_off) in vec4 units per layer.
Output only the Rust source of src/gpu.rs.
