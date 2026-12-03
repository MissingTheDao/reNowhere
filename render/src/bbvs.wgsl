// BBLIT-Remaster's vertex shader gpu_vs (render.c 1799-1865, MIT, InLineR495) in WGSL for the GPU blend (advisor
// 2026-11-26). Same math as render/src/bbvs.rs (the CPU reference, Gate 2); the one difference: wgpu's clip depth is
// [0, w] where GL's is [-w, w], so z = (z_gl + w) / 2. Drafted by the local model, fixed by Claude (depth remap,
// interpolation qualifiers, select instead of an if-expression, integer shifts in u32).

// one per-draw block (a retro-wgpu program has one, group 1 binding 0): the vertex stage's uniforms, then the fragment
// stage's (BbFrag's fields, below)
struct BbUniforms {
    alpha: f32, xs_world: f32, xs_bb: f32, fadek: f32, szk: f32, fogs: i32, bgpass: i32, gdepth: i32,
    tex: i32, flat_: i32, afunc: i32, abr: i32, fadd: i32, stp: i32, centroid: i32, clampuv: i32,
    light: f32, akill: f32, aref: f32, gain: f32, fogD: f32, fogS: f32, hz: f32, hzTop: f32,
    hzThick: f32, hzNear: f32, hzFar: f32, hzMax: f32, hzA0: f32, hzA1: f32, fbh: f32, _p1: f32,
    ci0: vec4<f32>, ci1: vec4<f32>, ci2: vec4<f32>, vp: vec4<f32>, scr: vec4<f32>, hzCol: vec4<f32>,
};
@group(1) @binding(0) var<uniform> u: BbUniforms;

/// BBLIT's gpu_vert as the vertex math takes it
struct BbIn { pa: vec3<f32>, pb: vec3<f32>, uv: vec4<f32>, ca: vec4<f32>, cb: vec4<f32>, flags: vec4<f32>, sz: vec2<f32>, fade: f32, hw: vec2<f32> };

/// the vertex buffer (retro-wgpu's semantic locations): Position = pa, Normal = pb, Color = ca, TexCoord0 = uv,
/// TexCoord1 = cb, TexCoord2 = (sz, fade, 0), TexCoord3 = hw, BlendWeights = flags (bytes as 0..1)
struct VIn {
    @location(0) pa: vec3<f32>,
    @location(1) pb: vec3<f32>,
    @location(2) ca: vec4<f32>,
    @location(3) uv: vec4<f32>,
    @location(4) cb: vec4<f32>,
    @location(5) szf: vec4<f32>,
    @location(6) hw: vec2<f32>,
    @location(7) flags: vec4<f32>,
};

struct VOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(perspective, centroid) uvc: vec2<f32>,
    @location(2) col: vec4<f32>,
    @location(3) w: f32,
    @location(4) @interpolate(flat) colf: vec4<f32>,
    @location(5) @interpolate(flat) spr: f32,
    @location(6) @interpolate(flat) nofog: f32,
    @location(7) @interpolate(flat) fade: f32,
    @location(8) h: f32,
};

fn dv(z: f32) -> f32 {
    if (z >= 0.0) { return z + 1.0; }
    return max(-z, 1e-4);
}

fn gl_mix2(a: vec2<f32>, b: vec2<f32>, t: f32) -> vec2<f32> { return a * (1.0 - t) + b * t; }

// the vertex math as a plain function (the vertex entry calls it; Gate 2's compute check too)
fn bb_vertex(i: BbIn, vid: u32) -> VOut {
    var o: VOut;
    if (u.bgpass != 0) {
        let q = vec2<f32>(f32((vid << 1u) & 2u), f32(vid & 2u));
        o.position = vec4<f32>(q * 2.0 - 1.0, 1.0, 1.0);
        o.uv = vec2<f32>(0.0); o.uvc = vec2<f32>(0.0);
        o.col = vec4<f32>(1.0); o.colf = vec4<f32>(1.0);
        o.w = 0.0; o.h = 0.0; o.fade = 1.0; o.nofog = 1.0; o.spr = 0.0;
        return o;
    }
    let t = u.alpha;
    o.fade = i.fade + u.alpha * u.fadek;
    o.h = i.hw.x * (1.0 - t) + i.hw.y * t;
    var c = i.ca * (1.0 - t) + i.cb * t;
    var n = i.pb.xy;
    var z = i.pb.z;
    if (any(i.pa != i.pb)) {
        z = i.pa.z * (1.0 - t) + i.pb.z * t;
        n = gl_mix2(i.pa.xy * dv(i.pa.z), i.pb.xy * dv(i.pb.z), t) / dv(z);
    }
    o.w = 0.0;
    let fw = i32(i.flags.w + 0.5);
    o.nofog = f32(fw & 1);
    if (i.flags.y > 0.5) {
        // screen geometry: affine (w = 1), its ortho depth blended; GL z in [-1, 1] -> wgpu [0, 1]
        let zg = i.sz.x * (1.0 - t) + i.sz.y * t;
        o.position = vec4<f32>(n, (zg + 1.0) * 0.5, 1.0);
        o.nofog = 1.0;
    } else {
        let ZF = 65536.0;
        let ZN = 8.0;
        let d = dv(z);
        let w = -z;
        o.w = w;
        n.x = n.x * select(u.xs_world, u.xs_bb, i.flags.x > 0.5);
        // shadow: depth nearer by the margin (sz.x), the screen position unchanged (audit M7's depth-only pull)
        let wz = select(w, max(w - i.sz.x * u.szk, ZN * 1.01), (fw & 2) != 0);
        let zg = w * ((ZF + ZN) / (ZF - ZN) - 2.0 * ZF * ZN / ((ZF - ZN) * wz));
        o.position = vec4<f32>(n * d, (zg + w) * 0.5, w);
        // depth as the original (2026-11-30, "Feet on the ground"; advisor): the original draws pre-transformed vertices
        // under glOrtho, so its depth is linear in the view distance and interpolated across the screen; here the clip z
        // is that linear depth times w, which the rasterizer turns back into it (bias, early-z and the shadow pull kept)
        if (u.gdepth != 0) { o.position.z = (wz - ZN) / (ZF - ZN) * w; }
        // the 'sharp' fog: only far world vertices, not billboards; integer math as BBLIT
        if (c.a < 1.0 && i.flags.x < 0.5 && u.fogs > 10 && z < -8000.0) {
            let ai = i32(c.a * 255.0 + 0.5);
            c.a = f32(min(255, ai * u.fogs / 10)) / 255.0;
        }
    }
    o.uv = gl_mix2(i.uv.xy, i.uv.zw, t);
    o.uvc = o.uv;
    o.col = c;
    o.colf = c;
    o.spr = i.flags.z;
    return o;
}

@vertex
fn vs_bb(v: VIn, @builtin(vertex_index) vid: u32) -> VOut {
    var i: BbIn;
    i.pa = v.pa; i.pb = v.pb; i.uv = v.uv; i.ca = v.ca; i.cb = v.cb;
    i.flags = round(v.flags * 255.0);
    i.sz = v.szf.xy; i.fade = v.szf.z; i.hw = v.hw;
    return bb_vertex(i, vid);
}

// ---- BBLIT's fragment shader gpu_fs (render.c 1866-1999) ----
// Window coordinates: GL's origin is bottom-left, wgpu's top-left. The sky copy is read at the same pixel in either
// (both copies keep their target's orientation); the Bayer row and scr()'s y use the GL row (fbh - 1 - row), so the
// pattern and the haze ray are BBLIT's. vp is the world viewport in GL window coordinates (origin bottom-left).
// Drafted by the local model, rewritten by Claude (WGSL has no ternary; helpers take the fragment input; the
// implicit-derivative sample is taken in uniform control flow; texel clamp, abr 2's alpha and the y origin fixed).
// the fragment stage's uniforms are BbUniforms' second part (u)
@group(2) @binding(0) var t_smp: texture_2d<f32>;
@group(2) @binding(1) var s_smp: sampler;
@group(2) @binding(2) var t_sky: texture_2d<f32>;
@group(2) @binding(3) var s_sky: sampler;

// gl_FragCoord.xy from wgpu's position (pixel centres; y flipped to GL's bottom-left origin)
fn glfc(p: vec4<f32>) -> vec2<f32> { return vec2<f32>(p.x, u.fbh - p.y); }

fn fogf(i: VOut) -> f32 {
    if (u.fogD <= 0.0 || i.nofog > 0.5) { return 0.0; }
    return clamp((i.w - u.fogS * u.fogD) / ((1.0 - u.fogS) * u.fogD), 0.0, 1.0);
}
fn sky(p: vec4<f32>) -> vec3<f32> { return textureLoad(t_sky, vec2<i32>(p.xy), 0).rgb; }
fn scr(fc: vec2<f32>) -> vec2<f32> {
    let n = (fc - u.vp.xy) / u.vp.zw * 2.0 - 1.0;
    return vec2<f32>(n.x / u.scr.z * u.scr.x, n.y * u.scr.y);
}
fn hazecol() -> vec3<f32> { return u.hzCol.xyz; }
fn background(p: vec4<f32>) -> vec3<f32> {
    let s = sky(p);
    if (u.hz <= 0.0) { return s; }
    let q = scr(glfc(p));
    let v = vec3<f32>(q / 400.0, -1.0);
    let d = normalize(u.ci0.xyz * v.x + u.ci1.xyz * v.y + u.ci2.xyz * v.z);
    return mix(s, hazecol(), smoothstep(u.hzA0, u.hzA1, d.y) * u.hz);
}
fn hazef(i: VOut) -> f32 {
    if (u.hz <= 0.0 || i.nofog > 0.5) { return 0.0; }
    let fh = clamp((u.hzTop - i.h) / u.hzThick, 0.0, 1.0);
    let fd = clamp((i.w - u.hzNear) / (u.hzFar - u.hzNear), 0.0, 1.0);
    return fh * fd * u.hz * u.hzMax;
}
fn atest(a: f32) -> bool {
    switch (u.afunc) {
        case 0x200: { return false; }
        case 0x201: { return a < u.aref; }
        case 0x202: { return a == u.aref; }
        case 0x203: { return a <= u.aref; }
        case 0x204: { return a > u.aref; }
        case 0x205: { return a != u.aref; }
        case 0x206: { return a >= u.aref; }
        default: { return true; }
    }
}
fn ps1_color(t: vec4<f32>) -> vec3<f32> {
    if (u.abr == 2) { return t.rgb; }
    let k = select(select(4.0, 4.0 / 3.0, u.abr == 1), 2.0, u.abr == 0);
    let m = min(1.0, t.a * k);
    return pow(max(pow(t.rgb, vec3<f32>(1.2)) - (1.0 - m), vec3<f32>(0.0)), vec3<f32>(1.0 / 1.2));
}
fn bayer4(p: vec2<i32>) -> f32 {
    var m = array<f32, 16>(0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0);
    return (m[(p.x & 3) + 4 * (p.y & 3)] + 0.5) / 16.0;
}

@fragment
fn fs_bb(i: VOut) -> @location(0) vec4<f32> {
    // uniform control flow first: the filtered sample (GLSL texture()) and the uv it uses
    var uv = select(i.uv, i.uvc, u.centroid != 0);
    let tsz = vec2<i32>(textureDimensions(t_smp, 0));
    if (u.clampuv != 0 && u.tex != 0) { let h = 0.5 / vec2<f32>(tsz); uv = clamp(uv, h, 1.0 - h); }
    let ts = textureSample(t_smp, s_smp, uv);
    if (u.bgpass != 0) { return vec4<f32>(background(i.position), 1.0); }
    if (i.fade < 1.0 && bayer4(vec2<i32>(glfc(i.position))) > i.fade) { discard; }
    let col = select(i.col, i.colf, u.flat_ != 0);
    if (u.abr < 0) {
        let t = select(vec4<f32>(1.0), ts, u.tex != 0);
        var o = t * col;   // GL_MODULATE
        if (u.light > 0.0 && i.w > 0.0 && i.spr < 0.5) { o = vec4<f32>(min(t.rgb * col.rgb * u.light, vec3<f32>(1.0)), o.a); }
        // PS1 HUD (spr 2, bbgpu.rs): the PS1's 2x modulation of textured polygons (vertex / 128 against the PC's / 255)
        if (i.spr > 1.5 && u.tex != 0) { o = vec4<f32>(min(t.rgb * col.rgb * 2.0, vec3<f32>(1.0)), o.a); }
        if (!atest(o.a)) { discard; }
        // the alpha split's passes: akill > 0 keeps a >= akill, akill < 0 keeps the fringe a < -akill
        var kill = false;
        if (u.akill > 0.0) { kill = (o.a < u.akill); } else { kill = (u.akill < 0.0) && (o.a >= -u.akill); }
        if (kill) { discard; }
        let fg = fogf(i);
        let hf = hazef(i);
        if (hf > 0.0) { o = vec4<f32>(select(mix(o.rgb, hazecol(), hf), o.rgb * (1.0 - hf), u.fadd != 0), o.a); }
        if (fg > 0.0) { o = vec4<f32>(select(mix(o.rgb, background(i.position), fg), o.rgb * (1.0 - fg), u.fadd != 0), o.a); }
        return o;
    }
    // PS1 path: each texel converted and saturated, then bilinear with REPEAT by hand
    let p = uv * vec2<f32>(tsz) - 0.5;
    let fl = floor(p);
    let fr = p - fl;
    let g = select(u.gain, 1.0, i.spr > 0.5);
    var F = vec3<f32>(0.0);
    var cov = 0.0;
    var dk = 0.0;
    var co = 0.0;
    var Fo = vec3<f32>(0.0);
    let alim = select(select(select(2.0, 0.26, u.abr == 3), 0.76, u.abr == 1), 0.52, u.abr == 0);
    for (var k = 0; k < 4; k++) {
        let d = vec2<i32>(k & 1, k >> 1u);
        var q = fl + vec2<f32>(d);
        q -= vec2<f32>(tsz) * floor(q / vec2<f32>(tsz));
        let T = textureLoad(t_smp, clamp(vec2<i32>(q), vec2<i32>(0), tsz - 1), 0);
        if (T.a <= 0.0 && max(T.r, max(T.g, T.b)) < 0.5) { continue; }
        let w = select(1.0 - fr.x, fr.x, d.x == 1) * select(1.0 - fr.y, fr.y, d.y == 1);
        if (u.stp != 0 && T.a > alim) { Fo += w * min(T.rgb * col.rgb * g, vec3<f32>(1.0)); co += w; continue; }
        cov += w;
        if (u.abr == 2 && max(T.r, max(T.g, T.b)) < 0.25 * T.a) { dk += w * T.a; continue; }
        F += w * min(ps1_color(T) * col.rgb * g, vec3<f32>(1.0));
    }
    if (cov + co <= 0.0) { discard; }
    F *= col.a;   // the engine fog's fade
    var o: vec4<f32>;
    if (u.abr == 0) { o = vec4<f32>(0.5 * F, 0.5 * cov * col.a); }
    else { o = vec4<f32>(select(F, 0.25 * F, u.abr == 3), select(0.0, dk * col.a, u.abr == 2)); }
    o += vec4<f32>(Fo, co) * col.a;   // opaque texels on top (premultiplied)
    let fg = fogf(i);
    let hf = hazef(i);
    if (hf > 0.0) { if (u.abr == 2) { o *= 1.0 - hf; } else { o = vec4<f32>(mix(o.rgb, hazecol() * o.a, hf), o.a); } }
    if (fg > 0.0) { if (u.abr == 2) { o *= 1.0 - fg; } else { o = vec4<f32>(mix(o.rgb, background(i.position) * o.a, fg), o.a); } }
    return o;
}
