// nearest 2x: out[c][y][x] = in[c][y/2][x/2] (w, h = input size)
struct Up { w : u32, h : u32, ch : u32, pad : u32, };
@group(0) @binding(0) var<storage, read> up_in : array<f32>;
@group(0) @binding(1) var<storage, read_write> up_out : array<f32>;
@group(0) @binding(2) var<uniform> up : Up;

@compute @workgroup_size(64, 1, 1)
fn up2x(@builtin(global_invocation_id) gid : vec3<u32>, @builtin(num_workgroups) nwg : vec3<u32>) {
  let i = gid.x + gid.y * nwg.x * 64u;
  let ow = 2u * up.w;
  let oplane = ow * 2u * up.h;
  if (i >= up.ch * oplane) { return; }
  let c = i / oplane;
  let r = i % oplane;
  let y = r / ow;
  let x = r % ow;
  up_out[i] = up_in[c * up.w * up.h + (y / 2u) * up.w + x / 2u];
}
