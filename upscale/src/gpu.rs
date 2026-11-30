//! The ESRGAN network on wgpu in fp32. Local-model draft (spec/gpu2.md): adapter / pipelines kept, the weight repack and
//! run() rewritten in review (Claude).
use wgpu::util::DeviceExt;
use wgpu::util::BufferInitDescriptor;
use wgpu::{Device, Queue, ComputePipeline, BindGroup, Buffer, BindGroupLayout, BufferUsages};
use pollster::block_on;
use bytemuck::{Pod, Zeroable};
use crate::weights::Model;

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct Params {
    w: u32,
    h: u32,
    y0: u32,
    rows: u32,
    in_off: u32,
    in_ch: u32,
    out_off: u32,
    out_ch: u32,
    w_off: u32,
    b_off: u32,
    act: u32,
    res_off: u32,
    res_scale: f32,
    has_res: u32,
    pad0: u32,
    pad1: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct Up2xParams {
    w: u32,
    h: u32,
    ch: u32,
    pad: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct AxpyParams {
    n: u32,
    src_off: u32,
    y_off: u32,
    out_off: u32,
    a: f32,
    has_y: u32,
    pad0: u32,
    pad1: u32,
}

pub struct Upscaler {
    device: Device,
    queue: Queue,
    conv_pipeline: ComputePipeline,
    conv_ip_pipeline: ComputePipeline,
    conv_ip_layout: BindGroupLayout,
    up2x_pipeline: ComputePipeline,
    axpy_pipeline: ComputePipeline,
    weights: Buffer,
    biases: Buffer,
    conv_layout: BindGroupLayout,
    up2x_layout: BindGroupLayout,
    axpy_layout: BindGroupLayout,
    layer_info: Vec<(u32, u32)>, // (w_off, b_off) in vec4 units
    layer_shapes: Vec<(usize, usize)>, // (out_ch, in_ch)
}

impl Upscaler {
    pub fn new(model: &Model, need_binding: u64) -> Result<Upscaler, String> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        })).map_err(|e| format!("no GPU adapter: {e}"))?;
        let info = adapter.get_info();
        eprintln!("[upscale] GPU: {} ({:?}, {:?})", info.name, info.backend, info.device_type);
        if info.device_type == wgpu::DeviceType::Cpu {
            return Err(format!("{}: a software renderer, no GPU to upscale with", info.name));
        }
        let limits = adapter.limits();
        let limits_binding = limits.max_storage_buffer_binding_size as u64;
        if limits_binding < need_binding { return Err(format!("{}: storage buffers up to {} bytes, {} needed", info.name, limits_binding, need_binding)); }
        let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("upscale"),
            required_limits: limits,
            required_features: wgpu::Features::empty(),
            ..Default::default()
        })).map_err(|e| format!("device: {e}"))?;

        let conv_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("conv"),
            source: wgpu::ShaderSource::Wgsl(include_str!("conv.wgsl").into())
        });
        let conv_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("conv"),
            layout: None,
            module: &conv_module,
            entry_point: Some("conv3x3"),
            compilation_options: Default::default(),
            cache: None,
        });
        let conv_layout = conv_pipeline.get_bind_group_layout(0);
        // the dense-block convs read and write one concat buffer (other channels): wgpu forbids one buffer as read-only and
        // read-write in a dispatch, so this variant reads its input through the output binding (binding 0 unused)
        let ip_src = include_str!("conv.wgsl").replace("acc += input[", "acc += output[");
        let ip_module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("conv_inplace"), source: wgpu::ShaderSource::Wgsl(ip_src.into()) });
        let conv_ip_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor { label: Some("conv_inplace"), layout: None, module: &ip_module, entry_point: Some("conv3x3"), compilation_options: Default::default(), cache: None });
        let conv_ip_layout = conv_ip_pipeline.get_bind_group_layout(0);

        let up2x_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("up2x"),
            source: wgpu::ShaderSource::Wgsl(include_str!("up2x.wgsl").into())
        });
        let up2x_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("up2x"),
            layout: None,
            module: &up2x_module,
            entry_point: Some("up2x"),
            compilation_options: Default::default(),
            cache: None,
        });
        let up2x_layout = up2x_pipeline.get_bind_group_layout(0);

        let axpy_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("axpy"),
            source: wgpu::ShaderSource::Wgsl(include_str!("axpy.wgsl").into())
        });
        let axpy_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("axpy"),
            layout: None,
            module: &axpy_module,
            entry_point: Some("axpy"),
            compilation_options: Default::default(),
            cache: None,
        });
        let axpy_layout = axpy_pipeline.get_bind_group_layout(0);

        let mut weights = Vec::new();
        let mut biases = Vec::new();
        let mut layer_info = Vec::new();
        let mut w_off = 0u32;
        let mut b_off = 0u32;

        // repack (review fix, Claude: the draft copied [o][i] order without grouping 4 output channels per vec4):
        // vec4 (g*I + ci)*9 + t = weights of output channels 4g..4g+3 (0 past out_ch); bias padded to groups of 4
        for conv in &model.convs {
            let (o, i) = (conv.out_ch, conv.in_ch);
            let groups = o.div_ceil(4);
            layer_info.push((w_off, b_off));
            for g in 0..groups {
                for ci in 0..i {
                    for t in 0..9 {
                        for k in 0..4 { let oc = 4 * g + k; weights.push(if oc < o { conv.w[(oc * i + ci) * 9 + t] } else { 0.0 }); }
                    }
                }
                for k in 0..4 { let oc = 4 * g + k; biases.push(if oc < o { conv.b[oc] } else { 0.0 }); }
            }
            w_off += (groups * i * 9) as u32;
            b_off += groups as u32;
        }
        if (weights.len() * 4) as u64 > limits_binding { return Err(format!("{}: weights need {} bytes per binding, the GPU allows {}", info.name, weights.len() * 4, limits_binding)); }

        let weights_buffer = device.create_buffer_init(&BufferInitDescriptor {
            label: Some("weights"),
            contents: bytemuck::cast_slice(&weights),
            usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
        });
        let biases_buffer = device.create_buffer_init(&BufferInitDescriptor {
            label: Some("biases"),
            contents: bytemuck::cast_slice(&biases),
            usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
        });

        Ok(Upscaler {
            device,
            queue,
            conv_pipeline,
            conv_ip_pipeline,
            conv_ip_layout,
            up2x_pipeline,
            axpy_pipeline,
            weights: weights_buffer,
            biases: biases_buffer,
            conv_layout,
            up2x_layout,
            axpy_layout,
            layer_shapes: model.convs.iter().map(|c| (c.out_ch, c.in_ch)).collect(),
            layer_info,
        })
    }

    fn storage(&self, label: &str, floats: usize) -> Buffer {
        self.device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: (floats * 4) as u64, usage: BufferUsages::STORAGE | BufferUsages::COPY_SRC | BufferUsages::COPY_DST, mapped_at_creation: false })
    }

    fn uniform(&self, words: &[u32]) -> Buffer {
        self.device.create_buffer_init(&BufferInitDescriptor { label: None, contents: bytemuck::cast_slice(words), usage: BufferUsages::UNIFORM })
    }

    fn pass(&self, enc: &mut wgpu::CommandEncoder, pipe: &ComputePipeline, bg: &BindGroup, x: u32, y: u32, z: u32) {
        let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: None, timestamp_writes: None });
        pass.set_pipeline(pipe);
        pass.set_bind_group(0, bg, &[]);
        pass.dispatch_workgroups(x, y, z);
    }

    /// 3x3 conv of layer `l` (w x h), in row bands; residual: (buffer, offset, scale)
    #[allow(clippy::too_many_arguments)]
    fn conv(&self, enc: &mut wgpu::CommandEncoder, l: usize, w: usize, h: usize, band: usize, inp: &Buffer, in_off: usize, out: &Buffer, out_off: usize, act: bool, res: Option<(&Buffer, usize, f32)>, convs: &[(usize, usize)]) {
        let (oc, ic) = convs[l];
        let (wo, bo) = self.layer_info[l];
        let mut y0 = 0;
        while y0 < h {
            let rows = band.min(h - y0);
            let u = self.uniform(&[w as u32, h as u32, y0 as u32, rows as u32, in_off as u32, ic as u32, out_off as u32, oc as u32,
                wo, bo, act as u32, res.map_or(0, |r| r.1) as u32, res.map_or(0.0f32, |r| r.2).to_bits(), res.is_some() as u32, 0, 0]);
            let inplace = inp == out;
            let mut entries = vec![
                wgpu::BindGroupEntry { binding: 1, resource: out.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: res.map_or(if inplace { &self.biases } else { inp }, |r| r.0).as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: self.weights.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 4, resource: self.biases.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 5, resource: u.as_entire_binding() },
            ];
            if !inplace { entries.push(wgpu::BindGroupEntry { binding: 0, resource: inp.as_entire_binding() }); }
            let layout = if inplace { &self.conv_ip_layout } else { &self.conv_layout };
            let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout, entries: &entries });
            self.pass(enc, if inplace { &self.conv_ip_pipeline } else { &self.conv_pipeline }, &bg, w.div_ceil(8) as u32, rows.div_ceil(8) as u32, oc.div_ceil(4) as u32);
            y0 += rows;
        }
    }

    fn grid(n: usize) -> (u32, u32) { let g = n.div_ceil(64); if g <= 65535 { (g as u32, 1) } else { (65535, g.div_ceil(65535) as u32) } }

    fn up2x(&self, enc: &mut wgpu::CommandEncoder, inp: &Buffer, out: &Buffer, w: usize, h: usize, ch: usize) {
        let u = self.uniform(&[w as u32, h as u32, ch as u32, 0]);
        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &self.up2x_layout, entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: inp.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: out.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 2, resource: u.as_entire_binding() },
        ] });
        let (gx, gy) = Self::grid(ch * 4 * w * h);
        self.pass(enc, &self.up2x_pipeline, &bg, gx, gy, 1);
    }

    /// out[out_off..+n] = a * src[src_off..] (+ y[y_off..])
    #[allow(clippy::too_many_arguments)]
    fn axpy(&self, enc: &mut wgpu::CommandEncoder, n: usize, a: f32, src: &Buffer, src_off: usize, y: Option<(&Buffer, usize)>, out: &Buffer, out_off: usize) {
        let u = self.uniform(&[n as u32, src_off as u32, y.map_or(0, |v| v.1) as u32, out_off as u32, a.to_bits(), y.is_some() as u32, 0, 0]);
        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &self.axpy_layout, entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: src.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: y.map_or(src, |v| v.0).as_entire_binding() },
            wgpu::BindGroupEntry { binding: 2, resource: out.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 3, resource: u.as_entire_binding() },
        ] });
        let (gx, gy) = Self::grid(n);
        self.pass(enc, &self.axpy_pipeline, &bg, gx, gy, 1);
    }

    /// the network on img ([3][h][w], 0..1) -> [3][4h][4w] clamped to 0..1 (review rewrite, Claude: the draft unrolled
    /// every layer by hand with errors, e.g. LeakyReLU on the first conv and a 3-channel feature buffer)
    pub fn run(&self, img: &[f32], w: usize, h: usize, band: usize) -> Result<Vec<f32>, String> {
        let convs: Vec<(usize, usize)> = self.layer_shapes.clone();
        let pl = w * h;
        let imgb = self.device.create_buffer_init(&BufferInitDescriptor { label: Some("img"), contents: bytemuck::cast_slice(img), usage: BufferUsages::STORAGE });
        let f = self.storage("fea", 64 * pl);
        let r = self.storage("r", 64 * pl);
        let x = self.storage("x", 192 * pl);
        let y = self.storage("y", 192 * pl);
        let t = self.storage("t", 64 * pl);
        let (w2, h2, w4, h4) = (2 * w, 2 * h, 4 * w, 4 * h);
        let u1 = self.storage("u1", 64 * w2 * h2);
        let v1 = self.storage("v1", 64 * w2 * h2);
        let u2 = self.storage("u2", 64 * w4 * h4);
        let v2 = self.storage("v2", 64 * w4 * h4);
        let v3 = self.storage("v3", 64 * w4 * h4);
        let out = self.storage("out", 3 * w4 * h4);
        let mut enc = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        let mut n = 0;
        let flush = |enc: &mut wgpu::CommandEncoder, n: &mut usize, force: bool| {
            *n += 1;
            if force || *n % 48 == 0 {
                let e = std::mem::replace(enc, self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None }));
                self.queue.submit([e.finish()]);
            }
        };
        self.conv(&mut enc, 0, w, h, band, &imgb, 0, &f, 0, false, None, &convs);
        self.axpy(&mut enc, 64 * pl, 1.0, &f, 0, None, &x, 0);
        for b in 0..23 {
            self.axpy(&mut enc, 64 * pl, 1.0, &x, 0, None, &r, 0);
            let mut bufs = (&x, &y);
            for rd in 0..3 {
                let (s, d) = bufs;
                for c in 0..5 {
                    let l = 1 + b * 15 + rd * 5 + c;
                    if c < 4 { self.conv(&mut enc, l, w, h, band, s, 0, s, (64 + 32 * c) * pl, true, None, &convs); }
                    else { self.conv(&mut enc, l, w, h, band, s, 0, d, 0, false, Some((s, 0, 0.2)), &convs); }
                    flush(&mut enc, &mut n, false);
                }
                bufs = (d, s);
            }
            // after three RDBs the result is in y (x -> y -> x -> y); block output into x
            self.axpy(&mut enc, 64 * pl, 0.2, &y, 0, Some((&r, 0)), &x, 0);
        }
        self.conv(&mut enc, 346, w, h, band, &x, 0, &t, 0, false, Some((&f, 0, 1.0)), &convs);
        self.up2x(&mut enc, &t, &u1, w, h, 64);
        self.conv(&mut enc, 347, w2, h2, band, &u1, 0, &v1, 0, true, None, &convs);
        flush(&mut enc, &mut n, true);
        self.up2x(&mut enc, &v1, &u2, w2, h2, 64);
        self.conv(&mut enc, 348, w4, h4, band, &u2, 0, &v2, 0, true, None, &convs);
        flush(&mut enc, &mut n, true);
        self.conv(&mut enc, 349, w4, h4, band, &v2, 0, &v3, 0, true, None, &convs);
        flush(&mut enc, &mut n, true);
        self.conv(&mut enc, 350, w4, h4, band, &v3, 0, &out, 0, false, None, &convs);
        let staging = self.device.create_buffer(&wgpu::BufferDescriptor { label: Some("staging"), size: (3 * w4 * h4 * 4) as u64, usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST, mapped_at_creation: false });
        enc.copy_buffer_to_buffer(&out, 0, &staging, 0, (3 * w4 * h4 * 4) as u64);
        self.queue.submit([enc.finish()]);
        let slice = staging.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        self.device.poll(wgpu::PollType::wait_indefinitely()).map_err(|e| format!("poll: {e}"))?;
        let data = slice.get_mapped_range().map_err(|e| format!("readback: {e:?}"))?;
        Ok(bytemuck::cast_slice::<u8, f32>(&data).iter().map(|v| v.clamp(0.0, 1.0)).collect())
    }
}
