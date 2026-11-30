//! CPU reference of BBLIT-Remaster's vertex shader gpu_vs (render.c 1799-1865, MIT, InLineR495), float for float, for
//! the GPU blend's Gate 2 (advisor 2026-11-26: the WGSL shader is checked vertex-exact against this). GL conventions as
//! BBLIT (clip z in [-w, w]); the WGSL version remaps depth. Drafted by the local model, reviewed by Claude.

/// one vertex of the pair (BBLIT struct gpu_vert, colours as floats): NDC x, y and view z in A and B, uv in A (xy) and B
/// (zw), colour in A and B, flags (x world billboard, y screen, z sprite, w = 1 no fog | 2 shadow), sz (screen: ortho
/// depth in A and B; shadow: depth margin), fade at alpha 0, world height in A and B
#[derive(Clone, Copy, Debug, Default)]
pub struct VsIn { pub pa: [f32; 3], pub pb: [f32; 3], pub uv: [f32; 4], pub ca: [f32; 4], pub cb: [f32; 4], pub flags: [f32; 4], pub sz: [f32; 2], pub fade: f32, pub hw: [f32; 2] }

#[derive(Clone, Copy, Debug, Default)]
pub struct VsUniforms { pub bgpass: i32, pub alpha: f32, pub xs_world: f32, pub xs_bb: f32, pub fadek: f32, pub szk: f32, pub fogs: i32 }

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VsOut { pub position: [f32; 4], pub uv: [f32; 2], pub uvc: [f32; 2], pub col: [f32; 4], pub w: f32, pub colf: [f32; 4], pub spr: f32, pub nofog: f32, pub fade: f32, pub h: f32 }

/// the divisor 0x40fa90 (0 = crossing behind the camera)
pub fn dv(z: f32) -> f32 {
    if z >= 0.0 {
        z + 1.0
    } else {
        z.abs().max(1e-4)
    }
}

pub fn gpu_vs(i: &VsIn, u: &VsUniforms, vertex_id: i32) -> VsOut {
    if u.bgpass != 0 {
        let q = [((vertex_id << 1) & 2) as f32, (vertex_id & 2) as f32];
        return VsOut {
            position: [q[0] * 2.0 - 1.0, q[1] * 2.0 - 1.0, 1.0, 1.0],
            uv: [0.0, 0.0],
            uvc: [0.0, 0.0],
            col: [1.0, 1.0, 1.0, 1.0],
            w: 0.0,
            colf: [1.0, 1.0, 1.0, 1.0],
            spr: 0.0,
            nofog: 1.0,
            fade: 1.0,
            h: 0.0,
        };
    }

    let t = u.alpha;
    let v_fade = i.fade + u.alpha * u.fadek;
    let v_h = i.hw[0] * (1.0 - t) + i.hw[1] * t;
    let c = [
        i.ca[0] * (1.0 - t) + i.cb[0] * t,
        i.ca[1] * (1.0 - t) + i.cb[1] * t,
        i.ca[2] * (1.0 - t) + i.cb[2] * t,
        i.ca[3] * (1.0 - t) + i.cb[3] * t,
    ];
    let mut n = [i.pb[0], i.pb[1]];
    let mut z = i.pb[2];
    if i.pa[0] != i.pb[0] || i.pa[1] != i.pb[1] || i.pa[2] != i.pb[2] {
        z = i.pa[2] * (1.0 - t) + i.pb[2] * t;
        let dv_a = dv(i.pa[2]);
        let dv_b = dv(i.pb[2]);
        n = [
            (i.pa[0] * dv_a * (1.0 - t) + i.pb[0] * dv_b * t) / dv(z),
            (i.pa[1] * dv_a * (1.0 - t) + i.pb[1] * dv_b * t) / dv(z),
        ];
    }
    let mut v_w = 0.0;
    let fw = (i.flags[3] + 0.5) as i32;
    let v_nofog = (fw & 1) as f32;
    if i.flags[1] > 0.5 {
        return VsOut {
            position: [n[0], n[1], i.sz[0] * (1.0 - t) + i.sz[1] * t, 1.0],
            uv: [
                i.uv[0] * (1.0 - t) + i.uv[2] * t,
                i.uv[1] * (1.0 - t) + i.uv[3] * t,
            ],
            uvc: [
                i.uv[0] * (1.0 - t) + i.uv[2] * t,
                i.uv[1] * (1.0 - t) + i.uv[3] * t,
            ],
            col: c,
            w: v_w,
            colf: c,
            spr: i.flags[2],
            nofog: 1.0,
            fade: v_fade,
            h: v_h,
        };
    }

    const ZF: f32 = 65536.0;
    const ZN: f32 = 8.0;
    let d = dv(z);
    let w = -z;
    v_w = w;
    let mut n_x = n[0];
    if i.flags[0] > 0.5 {
        n_x *= u.xs_bb;
    } else {
        n_x *= u.xs_world;
    }
    let wz = if (fw & 2) != 0 {
        (w - i.sz[0] * u.szk).max(ZN * 1.01)
    } else {
        w
    };
    let position = [
        n_x * d,
        n[1] * d,
        w * ((ZF + ZN) / (ZF - ZN) - 2.0 * ZF * ZN / ((ZF - ZN) * wz)),
        w,
    ];

    let mut c_a = c[3];
    if c_a < 1.0 && i.flags[0] < 0.5 && u.fogs > 10 && z < -8000.0 {
        let ai = (c_a * 255.0 + 0.5) as i32;
        c_a = (255.min(ai * u.fogs / 10)) as f32 / 255.0;
    }

    VsOut {
        position,
        uv: [
            i.uv[0] * (1.0 - t) + i.uv[2] * t,
            i.uv[1] * (1.0 - t) + i.uv[3] * t,
        ],
        uvc: [
            i.uv[0] * (1.0 - t) + i.uv[2] * t,
            i.uv[1] * (1.0 - t) + i.uv[3] * t,
        ],
        col: [c[0], c[1], c[2], c_a],
        w: v_w,
        colf: [c[0], c[1], c[2], c_a],
        spr: i.flags[2],
        nofog: v_nofog,
        fade: v_fade,
        h: v_h,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn u() -> VsUniforms { VsUniforms { bgpass: 0, alpha: 0.5, xs_world: 1.0, xs_bb: 1.0, fadek: 0.0, szk: 1.0, fogs: 10 } }
    fn world(pa: [f32; 3], pb: [f32; 3]) -> VsIn { VsIn { pa, pb, ca: [1.0; 4], cb: [1.0; 4], ..Default::default() } }
    #[test]
    fn still_vertex_depth() {
        // pa == pb: B as is; w 1000, z_clip = 1000 x (65544 / 65528 - 1048576 / (65528 x 1000)) = 984.2425
        let o = gpu_vs(&world([0.5, 0.25, -1000.0], [0.5, 0.25, -1000.0]), &u(), 0);
        assert_eq!(&o.position[..2], &[500.0, 250.0]);
        assert!((o.position[2] - 984.2425).abs() < 2e-3, "{:?}", o.position);
        assert_eq!(o.position[3], 1000.0);
        assert_eq!(o.w, 1000.0);
    }
    #[test]
    fn pair_blend_in_view_space() {
        // t 0.5: z -2000, n.x = (0.1 x 1000 x 0.5 + 0.3 x 3000 x 0.5) / 2000 = 0.25, clip x = 0.25 x 2000 = 500
        let o = gpu_vs(&world([0.1, 0.0, -1000.0], [0.3, 0.0, -3000.0]), &u(), 0);
        assert!((o.position[0] - 500.0).abs() < 1e-3 && o.position[3] == 2000.0, "{:?}", o.position);
    }
    #[test]
    fn shadow_depth_pull_and_sharp_fog() {
        // shadow (flags.w 2), margin 100: wz 900; z_clip = 1000 x (1.000244170 - 1048576 / (65528 x 900)) = 982.4641
        let mut v = world([0.0, 0.0, -1000.0], [0.0, 0.0, -1000.0]);
        v.flags[3] = 2.0; v.sz = [100.0, 0.0];
        let o = gpu_vs(&v, &u(), 0);
        assert!((o.position[2] - 982.4641).abs() < 2e-3, "{:?}", o.position);
        // sharp fog: alpha 0.5 beyond z -8000 with fogs 20: int(0.5 x 255 + 0.5) = 128, 128 x 20 / 10 = 256 -> 255 -> 1
        let mut v = world([0.0, 0.0, -9000.0], [0.0, 0.0, -9000.0]);
        v.ca[3] = 0.5; v.cb[3] = 0.5;
        let o = gpu_vs(&v, &VsUniforms { fogs: 20, ..u() }, 0);
        assert_eq!(o.col[3], 1.0);
        // fogs 15: 128 x 15 / 10 = 192 (integer division) -> 192 / 255
        let o = gpu_vs(&v, &VsUniforms { fogs: 15, ..u() }, 0);
        assert_eq!(o.col[3], 192.0 / 255.0);
    }
    #[test]
    fn screen_vertex_is_affine() {
        let mut v = world([0.2, 0.3, 0.0], [0.4, 0.3, 0.0]);
        v.flags[1] = 1.0; v.sz = [0.1, 0.3];
        let o = gpu_vs(&v, &u(), 0);
        // pa != pb but z = 0: dv(0) = 1, n.x = 0.3; position w = 1, z = mix(sz) = 0.2; no fog
        assert!((o.position[0] - 0.3).abs() < 1e-6 && o.position[3] == 1.0 && (o.position[2] - 0.2).abs() < 1e-6 && o.nofog == 1.0);
    }
}
