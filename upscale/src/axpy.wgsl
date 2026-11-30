// out[out_off + i] = a * src[src_off + i] (+ y[y_off + i])
struct Ax { n : u32, src_off : u32, y_off : u32, out_off : u32, a : f32, has_y : u32, pad0 : u32, pad1 : u32, };
@group(0) @binding(0) var<storage, read> ax_src : array<f32>;
@group(0) @binding(1) var<storage, read> ax_y : array<f32>;
@group(0) @binding(2) var<storage, read_write> ax_out : array<f32>;
@group(0) @binding(3) var<uniform> ax : Ax;

@compute @workgroup_size(64, 1, 1)
fn axpy(@builtin(global_invocation_id) gid : vec3<u32>, @builtin(num_workgroups) nwg : vec3<u32>) {
  let i = gid.x + gid.y * nwg.x * 64u;
  if (i >= ax.n) { return; }
  var v = ax.a * ax_src[ax.src_off + i];
  if (ax.has_y != 0u) { v += ax_y[ax.y_off + i]; }
  ax_out[ax.out_off + i] = v;
}
