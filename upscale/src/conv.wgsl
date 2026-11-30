// 3x3 convolution, fp32, planar [c][y][x]; 4 output channels per invocation (local-model draft, fixed in review: named
// structs, builtin parameters, padded bias). Zero padding: y + ky - 1 wraps past h for y = 0 (unsigned), so the bounds
// test covers both edges.
struct Params {
  w : u32, h : u32, y0 : u32, rows : u32,
  in_off : u32, in_ch : u32, out_off : u32, out_ch : u32,
  w_off : u32, b_off : u32, act : u32, res_off : u32,
  res_scale : f32, has_res : u32, pad0 : u32, pad1 : u32,
};
@group(0) @binding(0) var<storage, read> input : array<f32>;
@group(0) @binding(1) var<storage, read_write> output : array<f32>;
@group(0) @binding(2) var<storage, read> residual : array<f32>;
@group(0) @binding(3) var<storage, read> weights : array<vec4<f32>>;
@group(0) @binding(4) var<storage, read> bias : array<vec4<f32>>;
@group(0) @binding(5) var<uniform> params : Params;

@compute @workgroup_size(8, 8, 1)
fn conv3x3(@builtin(global_invocation_id) gid : vec3<u32>) {
  let x = gid.x;
  let y = gid.y + params.y0;
  let g = gid.z;
  let oc = g * 4u;
  if (x >= params.w || gid.y >= params.rows || y >= params.h || oc >= params.out_ch) { return; }
  let plane = params.w * params.h;
  var acc = bias[params.b_off + g];
  for (var ci = 0u; ci < params.in_ch; ci += 1u) {
    let base = params.in_off + ci * plane;
    let wb = params.w_off + (g * params.in_ch + ci) * 9u;
    for (var ky = 0u; ky < 3u; ky += 1u) {
      let yi = y + ky - 1u;
      if (yi >= params.h) { continue; }
      for (var kx = 0u; kx < 3u; kx += 1u) {
        let xi = x + kx - 1u;
        if (xi >= params.w) { continue; }
        acc += input[base + yi * params.w + xi] * weights[wb + ky * 3u + kx];
      }
    }
  }
  if (params.act != 0u) { acc = select(acc * 0.2, acc, acc >= vec4<f32>(0.0)); }
  for (var i = 0u; i < 4u; i += 1u) {
    let o = oc + i;
    if (o >= params.out_ch) { break; }
    var v = acc[i];
    if (params.has_res != 0u) { v = v * params.res_scale + residual[params.res_off + o * plane + y * params.w + x]; }
    output[params.out_off + o * plane + y * params.w + x] = v;
  }
}
