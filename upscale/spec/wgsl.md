# Task: write `src/conv.wgsl` (WGSL, compute only, f32) with exactly these three kernels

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


Use separate @group(0) bindings per entry point as listed (each kernel has its own uniform struct at binding 5 for
conv3x3; up2x: bindings 0 input, 1 output, 2 uniform {w, h, ch, pad} (w, h = input size); axpy: 0 src, 1 y, 2 out,
3 uniform {n, src_off, y_off, out_off, a (f32), has_y, pad0, pad1}). workgroup_size(64) for up2x and axpy with
global_id.x = element index (up2x: index over ch*(2w)*(2h)). Output only the WGSL source.
