//! BBLIT-Remaster's pair blend (render.c: build_match, the jump test of prepare_pair, pair_a, interp_positions; MIT,
//! InLineR495), audit D5-D12 (advisor 2026-11-26: port BBLIT's design exactly). Spec tools/ai_specs/bblend_rs.md;
//! chunk 1 drafted by the local model, reviewed and fixed by Claude (f64 math as the C, no statistics, no pointer cache:
//! the caller prepares once per pair). Repair (chunk 2) and reproject (chunk 3) follow.

use crate::spin::Cam;

/// one recorded vertex of a step (BBLIT struct bb_vert, the fields the blend reads); obj 0 = not interpolated
#[derive(Clone, Copy, Default, Debug)]
pub struct BVert { pub x: f32, pub y: f32, pub z: f32, pub obj: u32, pub local: u16, pub tag: u8 }

/// one step's vertices in draw order and its build id
#[derive(Default)]
pub struct Snap { pub verts: Vec<BVert>, pub build: u32 }

const HBITS: u32 = 18;
const BAD_BITS: u32 = 12;

fn hkey(obj: u32, local: u16) -> u32 { (obj.wrapping_mul(2654435761) ^ (local as u32).wrapping_mul(40503)) >> (32 - HBITS) }
/// the engine's perspective divisor (0x40fa90): -z in front, z + 1 behind
pub fn divisor(z: f64) -> f64 { if z >= 0.0 { z + 1.0 } else { -z } }

/// per-pair state (BBLIT's statics)
pub struct Blend {
    htab: Vec<i32>,
    pub match_idx: Vec<i32>,
    pub vjump: Vec<bool>,
    bad_obj: Vec<u32>,
    pub bad_nv: Vec<u16>,
    pub bad_nm: Vec<u16>,
    pub bad_nj: Vec<u16>,
    pub bad_ok: Vec<bool>,
    /// repaired A positions of unmatched vertices (repair_objects)
    pub syn: Vec<[f32; 3]>,
    pub vsyn: Vec<bool>,
    /// reprojected A positions (reproject) and their flags
    pub rp: Vec<[f32; 3]>,
    pub vrep: Vec<bool>,
    bad_res: Vec<f32>,
    /// the pair's camera cut (BBLIT cam_cut: turn over 30 degrees, eye moved over 1500, or a camera missing)
    pub cam_cut: bool,
    /// BBLIT reproj (on by default)
    pub reproj_on: bool,
}

impl Default for Blend { fn default() -> Self { Self::new() } }

impl Blend {
    pub fn new() -> Self {
        let nb = 1usize << BAD_BITS;
        Blend { htab: vec![-1; 1 << HBITS], match_idx: Vec::new(), vjump: Vec::new(), bad_obj: vec![0; nb], bad_nv: vec![0; nb],
                bad_nm: vec![0; nb], bad_nj: vec![0; nb], bad_ok: vec![false; nb], syn: Vec::new(), vsyn: Vec::new(),
                rp: Vec::new(), vrep: Vec::new(), bad_res: vec![0.0; nb], cam_cut: true, reproj_on: true }
    }

    /// pairs b's vertices with a's by (obj, local); the first vertex of a key in a wins
    fn build_match(&mut self, a: &Snap, b: &Snap) {
        let mask = (1u32 << HBITS) - 1;
        self.htab.fill(-1);
        for (i, v) in a.verts.iter().enumerate() {
            if v.obj == 0 { continue; }
            let mut h = hkey(v.obj, v.local);
            while self.htab[h as usize] >= 0 && !(a.verts[self.htab[h as usize] as usize].obj == v.obj && a.verts[self.htab[h as usize] as usize].local == v.local) {
                h = (h + 1) & mask;
            }
            if self.htab[h as usize] < 0 { self.htab[h as usize] = i as i32; }
        }
        self.match_idx.clear();
        self.match_idx.resize(b.verts.len(), -1);
        for (i, v) in b.verts.iter().enumerate() {
            if v.obj == 0 { continue; }
            let mut h = hkey(v.obj, v.local);
            while self.htab[h as usize] >= 0 {
                let j = self.htab[h as usize] as usize;
                if a.verts[j].obj == v.obj && a.verts[j].local == v.local { self.match_idx[i] = j as i32; break; }
                h = (h + 1) & mask;
            }
        }
    }

    pub fn bad_add(&mut self, obj: u32) -> usize {
        let mut h = obj.wrapping_mul(2654435761) >> (32 - BAD_BITS);
        while self.bad_obj[h as usize] != 0 && self.bad_obj[h as usize] != obj { h = (h + 1) & ((1 << BAD_BITS) - 1); }
        self.bad_obj[h as usize] = obj;
        h as usize
    }

    pub fn bad_slot(&self, obj: u32) -> Option<usize> {
        let mut h = obj.wrapping_mul(2654435761) >> (32 - BAD_BITS);
        while self.bad_obj[h as usize] != 0 {
            if self.bad_obj[h as usize] == obj { return Some(h as usize); }
            h = (h + 1) & ((1 << BAD_BITS) - 1);
        }
        None
    }

    /// the object is drawn from B as a whole (a vertex without a pair or with a jump, not repaired)
    pub fn bad_has(&self, obj: u32) -> bool { self.bad_slot(obj).is_some_and(|h| !self.bad_ok[h]) }

    /// BBLIT prepare_pair's matching and jump test (once per pair). `ih` = 1 / [0x4efb30], `k` = jump_k / 10. The
    /// caller runs spin_hide after this (BBLIT: between build_match and the jump test; it reads only match_idx and
    /// rewrites B positions, so the jump test must see its result: call `prepare_match`, spin_hide, `prepare_jumps`)
    pub fn prepare_match(&mut self, a: &Snap, b: &Snap) { self.build_match(a, b); }

    pub fn prepare_jumps(&mut self, a: &Snap, b: &Snap, ih: f64, k: f64) {
        self.bad_obj.fill(0); self.bad_nv.fill(0); self.bad_nm.fill(0); self.bad_nj.fill(0); self.bad_ok.fill(false);
        self.vsyn.clear(); self.vsyn.resize(b.verts.len(), false);
        self.syn.clear(); self.syn.resize(b.verts.len(), [0.0; 3]);
        self.vjump.clear(); self.vjump.resize(b.verts.len(), false);
        for i in 0..b.verts.len() {
            let v = b.verts[i];
            let j = self.match_idx[i];
            if v.obj == 0 { continue; }
            if j < 0 { let h = self.bad_add(v.obj); self.bad_nm[h] += 1; continue; }
            let u = a.verts[j as usize];
            let (da, db) = (divisor(u.z as f64) * ih, divisor(v.z as f64) * ih);
            let (ax, ay, bx, by) = (u.x as f64 * da, u.y as f64 * da, v.x as f64 * db, v.y as f64 * db);
            let ra = (ax * ax + ay * ay + u.z as f64 * u.z as f64).sqrt();
            let rb = (bx * bx + by * by + v.z as f64 * v.z as f64).sqrt();
            let (dx, dy, dz) = (bx - ax, by - ay, v.z as f64 - u.z as f64);
            if (dx * dx + dy * dy + dz * dz).sqrt() > (0.5 * ra.max(rb) + 500.0) * k {
                self.vjump[i] = true;
                let h = self.bad_add(v.obj); self.bad_nj[h] += 1;
            }
        }
    }

    /// BBLIT spin_snap's result (render.c 1144): the paired effect vertices (`fx`) of the snapped objects count as jumps,
    /// so those objects are drawn from B as a whole and not repaired
    pub fn mark_snapped(&mut self, b: &Snap, fx: &[bool], objs: &std::collections::HashSet<u64>) {
        for i in 0..b.verts.len() {
            let v = b.verts[i];
            if v.obj == 0 || self.match_idx[i] < 0 || self.vjump[i] || !fx.get(i).copied().unwrap_or(false) || !objs.contains(&(v.obj as u64)) { continue; }
            self.vjump[i] = true;
            let h = self.bad_add(v.obj); self.bad_nj[h] += 1;
        }
    }

    /// BBLIT pair_a: vertex i of b in step A (screen X, Y and view Z) if it blends: a pair without a jump, or the
    /// repaired position of a repaired object; None = drawn from B as is
    pub fn pair_a(&self, a: Option<&Snap>, b: &Snap, i: usize) -> Option<[f32; 3]> {
        let a = a?;
        if b.verts[i].obj == 0 || self.bad_has(b.verts[i].obj) { return None; }
        let j = self.match_idx[i];
        if j >= 0 { return if self.vjump[i] { None } else { let u = a.verts[j as usize]; Some([u.x, u.y, u.z]) }; }
        if self.vsyn[i] { Some(self.syn[i]) } else { None }
    }

    /// BBLIT interp_positions' blend of one pair (u = A, w = B): in view space (X d, Y d, Z), back to the screen with
    /// the blended z's divisor
    pub fn lerp(u: [f32; 3], w: [f32; 3], alpha: f64) -> [f32; 3] {
        let (za, zb) = (u[2] as f64, w[2] as f64);
        let (da, db) = (divisor(za), divisor(zb));
        let px = u[0] as f64 * da + (w[0] as f64 * db - u[0] as f64 * da) * alpha;
        let py = u[1] as f64 * da + (w[1] as f64 * db - u[1] as f64 * da) * alpha;
        let z = za + (zb - za) * alpha;
        let d = divisor(z);
        [(px / d) as f32, (py / d) as f32, z as f32]
    }

    /// BBLIT interp_positions (prepare already run for this pair). `a_half` / `b_half`: the half_rate replacements
    /// (pair_a_half / pair_b_half), None = pair_a / B's position
    pub fn interp(&self, a: Option<&Snap>, b: &Snap, alpha: f64, a_half: &dyn Fn(usize) -> Option<Option<[f32; 3]>>,
                  b_half: &dyn Fn(usize) -> Option<[f32; 3]>, ipos: &mut Vec<[f32; 3]>) {
        let on = a.is_some() && alpha != 1.0;
        ipos.clear();
        for (i, v) in b.verts.iter().enumerate() {
            let u = if on { a_half(i).unwrap_or_else(|| self.pair_a(a, b, i)) } else { None };
            ipos.push(match u {
                Some(u) => Self::lerp(u, b_half(i).unwrap_or([v.x, v.y, v.z]), alpha),
                None => [v.x, v.y, v.z],
            });
        }
    }
}

const REP_MAX: u32 = 256;

/// screen X, Y and view Z -> view space (X d ih, Y d ih, Z)
pub fn to_view(p: [f32; 3], ih: f64) -> [f64; 3] {
    let d = divisor(p[2] as f64) * ih;
    [p[0] as f64 * d, p[1] as f64 * d, p[2] as f64]
}

/// symmetric 3x3 -> eigenvalues on the diagonal, eigenvectors as the columns of v (Jacobi)
fn eig3(a: &mut [[f64; 3]; 3], v: &mut [[f64; 3]; 3]) {
    for i in 0..3 {
        for j in 0..3 {
            v[i][j] = if i == j { 1.0 } else { 0.0 };
        }
    }
    for _sweep in 0..32 {
        let off = a[0][1].abs() + a[0][2].abs() + a[1][2].abs();
        if off <= 1e-15 * (a[0][0].abs() + a[1][1].abs() + a[2][2].abs()) {
            break;
        }
        for p in 0..2 {
            for q in (p + 1)..3 {
                if a[p][q] == 0.0 {
                    continue;
                }
                let th = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
                let t = (if th >= 0.0 { 1.0 } else { -1.0 }) / (th.abs() + (th * th + 1.0).sqrt());
                let c = 1.0 / (t * t + 1.0).sqrt();
                let sn = t * c;
                for k in 0..3 {
                    let kp = a[k][p];
                    let kq = a[k][q];
                    a[k][p] = c * kp - sn * kq;
                    a[k][q] = sn * kp + c * kq;
                }
                for k in 0..3 {
                    let pk = a[p][k];
                    let qk = a[q][k];
                    a[p][k] = c * pk - sn * qk;
                    a[q][k] = sn * pk + c * qk;
                }
                for k in 0..3 {
                    let kp = v[k][p];
                    let kq = v[k][q];
                    v[k][p] = c * kp - sn * kq;
                    v[k][q] = sn * kp + c * kq;
                }
            }
        }
    }
}

impl Blend {
    /// BBLIT repair_objects (render.c 658): objects bad only through unpaired vertices (no jump) get those vertices' A
    /// positions from the paired ones (affine pseudo-inverse fit, 4 nearest neighbours as the fallback) under the same
    /// jump test; a repaired object blends (bad_ok)
    #[allow(non_snake_case)]
    pub fn repair_objects(&mut self, a: &Snap, b: &Snap, ih: f64, k: f64) {
        let mut bad_ci = vec![-1i16; 1 << BAD_BITS];
        let mut rep_off = vec![0u32; 257];
        let mut rep_list = vec![0u32; b.verts.len()];
        let mut syn = vec![[0.0f64; 3]; b.verts.len()];
        let mut vsyn = vec![false; b.verts.len()];

        let mut ncand = 0u32;
        self.bad_ok.fill(false);
        for h in 0..(1u32 << BAD_BITS) {
            if ncand >= REP_MAX { break; }
            if self.bad_obj[h as usize] != 0 && self.bad_nm[h as usize] != 0 && self.bad_nj[h as usize] == 0 {
                bad_ci[h as usize] = ncand as i16;
                ncand += 1;
            }
        }
        if ncand == 0 {
            return;
        }

        rep_off[0] = 0;
        for i in 0..b.verts.len() {
            let h = if self.match_idx[i] >= 0 {
                self.bad_slot(b.verts[i].obj)
            } else {
                None
            };
            if let Some(h) = h {
                if bad_ci[h] >= 0 {
                    rep_off[bad_ci[h] as usize + 1] += 1;
                }
            }
        }

        for c in 0..ncand {
            rep_off[c as usize + 1] += rep_off[c as usize];
        }

        let mut fill = rep_off.clone();
        for i in 0..b.verts.len() {
            let h = if self.match_idx[i] >= 0 {
                self.bad_slot(b.verts[i].obj)
            } else {
                None
            };
            if let Some(h) = h {
                if bad_ci[h] >= 0 {
                    rep_list[fill[bad_ci[h] as usize] as usize] = i as u32;
                    fill[bad_ci[h] as usize] += 1;
                }
            }
        }

        let mut L = vec![[[0.0f64; 3]; 3]; ncand as usize];
        let mut mua = vec![[0.0f64; 3]; ncand as usize];
        let mut mub = vec![[0.0f64; 3]; ncand as usize];
        let mut dmax = vec![0.0f64; ncand as usize];
        let mut mode = vec![0i8; ncand as usize];

        for c in 0..ncand {
            let n = rep_off[(c + 1) as usize] - rep_off[c as usize];
            mode[c as usize] = 0;
            if n < 4 {
                continue;
            }

            let mut sb = [0.0f64; 3];
            let mut sa = [0.0f64; 3];
            let mut C = [[0.0f64; 3]; 3];
            let mut D = [[0.0f64; 3]; 3];
            let mut V = [[0.0f64; 3]; 3];

            for t in rep_off[c as usize]..rep_off[(c + 1) as usize] {
                let v_idx = rep_list[t as usize] as usize;
                let a_idx = self.match_idx[v_idx] as usize;
                let pb_view = to_view([b.verts[v_idx].x, b.verts[v_idx].y, b.verts[v_idx].z], ih);
                let pa_view = to_view([a.verts[a_idx].x, a.verts[a_idx].y, a.verts[a_idx].z], ih);
                for r in 0..3 {
                    sb[r] += pb_view[r];
                    sa[r] += pa_view[r];
                }
            }

            for r in 0..3 {
                mub[c as usize][r] = sb[r] / n as f64;
                mua[c as usize][r] = sa[r] / n as f64;
            }

            for t in rep_off[c as usize]..rep_off[(c + 1) as usize] {
                let v_idx = rep_list[t as usize] as usize;
                let a_idx = self.match_idx[v_idx] as usize;
                let pb_view = to_view([b.verts[v_idx].x, b.verts[v_idx].y, b.verts[v_idx].z], ih);
                let pa_view = to_view([a.verts[a_idx].x, a.verts[a_idx].y, a.verts[a_idx].z], ih);
                for r in 0..3 {
                    for q in 0..3 {
                        C[r][q] += (pb_view[r] - mub[c as usize][r]) * (pb_view[q] - mub[c as usize][q]);
                        D[r][q] += (pb_view[r] - mub[c as usize][r]) * (pa_view[q] - mua[c as usize][q]);
                    }
                }
            }

            let spread2 = (C[0][0] + C[1][1] + C[2][2]) / n as f64;
            eig3(&mut C, &mut V);
            let lmax = C[0][0].max(C[1][1].max(C[2][2]));
            let mut inv = [0.0f64; 3];
            let mut rank = 0;
            for r in 0..3 {
                inv[r] = if C[r][r] > 1e-4 * lmax && C[r][r] > 0.0 {
                    1.0 / C[r][r]
                } else {
                    0.0
                };
                rank += (inv[r] > 0.0) as i32;
            }

            let mut Cp = [[0.0f64; 3]; 3];
            for r in 0..3 {
                for q in 0..3 {
                    Cp[r][q] = V[r][0] * inv[0] * V[q][0] + V[r][1] * inv[1] * V[q][1] + V[r][2] * inv[2] * V[q][2];
                }
            }

            for r in 0..3 {
                for q in 0..3 {
                    L[c as usize][r][q] = D[0][r] * Cp[0][q] + D[1][r] * Cp[1][q] + D[2][r] * Cp[2][q];
                }
            }

            let mut res = 0.0f64;
            dmax[c as usize] = 0.0f64;
            for t in rep_off[c as usize]..rep_off[(c + 1) as usize] {
                let v_idx = rep_list[t as usize] as usize;
                let a_idx = self.match_idx[v_idx] as usize;
                let pb_view = to_view([b.verts[v_idx].x, b.verts[v_idx].y, b.verts[v_idx].z], ih);
                let pa_view = to_view([a.verts[a_idx].x, a.verts[a_idx].y, a.verts[a_idx].z], ih);
                let dd = (pa_view[0] - pb_view[0]).powi(2) + (pa_view[1] - pb_view[1]).powi(2) + (pa_view[2] - pb_view[2]).powi(2);
                dmax[c as usize] = dmax[c as usize].max(dd.sqrt());
                for r in 0..3 {
                    let mut e = mua[c as usize][r] - pa_view[r];
                    for q in 0..3 {
                        e += L[c as usize][r][q] * (pb_view[q] - mub[c as usize][q]);
                    }
                    res += e * e;
                }
            }

            mode[c as usize] = if rank >= 2 && (res / n as f64).sqrt() <= 1.0 + 0.002 * spread2.sqrt() {
                1
            } else {
                2
            };
        }

        for i in 0..b.verts.len() {
            let v = &b.verts[i];
            if self.match_idx[i] >= 0 || v.obj == 0 {
                continue;
            }
            let h = self.bad_slot(v.obj);
            if h.is_none() || bad_ci[h.unwrap()] < 0 {
                continue;
            }
            let c = bad_ci[h.unwrap()] as usize;
            let pb = to_view([v.x, v.y, v.z], ih);
            let mut use_knn = mode[c] == 2;
            let mut pa = [0.0f64; 3];
            if mode[c] == 1 {
                for r in 0..3 {
                    pa[r] = mua[c][r] + L[c][r][0] * (pb[0] - mub[c][0]) + L[c][r][1] * (pb[1] - mub[c][1]) +
                             L[c][r][2] * (pb[2] - mub[c][2]);
                }
                let ds = (pa[0] - pb[0]).powi(2) + (pa[1] - pb[1]).powi(2) + (pa[2] - pb[2]).powi(2);
                if ds.sqrt() > 2.0 * dmax[c] + 1.0 {
                    use_knn = true;
                }
            } else if mode[c] != 2 {
                continue;
            }

            if use_knn {
                let mut nj = [-1i32; 4];
                let mut nd = [1e300f64; 4];
                let mut wsum = 0.0f64;
                let mut nt = [0u32; 4];

                for t in rep_off[c]..rep_off[c + 1] {
                    let j = self.match_idx[rep_list[t as usize] as usize];
                    if nj.contains(&j) {
                        continue;
                    }
                    let v_idx = rep_list[t as usize] as usize;
                    let pb_view = to_view([b.verts[v_idx].x, b.verts[v_idx].y, b.verts[v_idx].z], ih);
                    let dd = (pb_view[0] - pb[0]).powi(2) + (pb_view[1] - pb[1]).powi(2) + (pb_view[2] - pb[2]).powi(2);
                    for s4 in 0..4 {
                        if dd < nd[s4] {
                            for m in (s4 + 1..4).rev() {
                                nd[m] = nd[m - 1];
                                nj[m] = nj[m - 1];
                                nt[m] = nt[m - 1];
                            }
                            nd[s4] = dd;
                            nj[s4] = j;
                            nt[s4] = rep_list[t as usize];
                            break;
                        }
                    }
                }

                pa = [0.0f64; 3];
                for s4 in 0..4 {
                    if nj[s4] < 0 {
                        break;
                    }
                    let w = 1.0 / (nd[s4] + 1.0);
                    let q_view = to_view([b.verts[nt[s4] as usize].x, b.verts[nt[s4] as usize].y, b.verts[nt[s4] as usize].z], ih);
                    let qa_view = to_view([a.verts[nj[s4] as usize].x, a.verts[nj[s4] as usize].y, a.verts[nj[s4] as usize].z], ih);
                    for r in 0..3 {
                        pa[r] += w * (qa_view[r] - q_view[r]);
                    }
                    wsum += w;
                }
                for r in 0..3 {
                    pa[r] = pb[r] + pa[r] / wsum;
                }
            }

            let ra = (pa[0] * pa[0] + pa[1] * pa[1] + pa[2] * pa[2]).sqrt();
            let rb = (pb[0] * pb[0] + pb[1] * pb[1] + pb[2] * pb[2]).sqrt();
            let dx = pb[0] - pa[0];
            let dy = pb[1] - pa[1];
            let dz = pb[2] - pa[2];
            let da = divisor(pa[2]) * ih;
            if (dx * dx + dy * dy + dz * dz).sqrt() > (0.5 * ra.max(rb) + 500.0) * k || da < 1e-6 {
                mode[c] = 0;
                continue;
            }

            syn[i] = [pa[0] / da, pa[1] / da, pa[2]];
            vsyn[i] = true;
        }

        for h in 0..(1u32 << BAD_BITS) {
            if bad_ci[h as usize] >= 0 && mode[bad_ci[h as usize] as usize] != 0 {
                self.bad_ok[h as usize] = mode[bad_ci[h as usize] as usize] != 0;
            }
        }

        self.syn.clear();
        self.syn.resize(b.verts.len(), [0.0; 3]);
        self.vsyn.clear();
        self.vsyn.resize(b.verts.len(), false);

        for i in 0..b.verts.len() {
            if vsyn[i] {
                self.syn[i] = [syn[i][0] as f32, syn[i][1] as f32, syn[i][2] as f32];
                self.vsyn[i] = true;
            }
        }
    }
}


/// REP_ZMIN: vertices nearer than 16 to the eye are not reprojected
const REP_ZMIN: f64 = 16.0;

/// BBLIT is_world (render.c 312; tags as mark.h): HUD3D / text / overlays / IMM no; billboards only z < -8
pub fn is_world(v: &BVert) -> bool { match v.tag { 5 | 7 | 8 | 9 | 10 | 15 => false, 6 => v.z < -8.0, _ => true } }

/// BBLIT hr_screen: view -> screen X, Y and view Z; None at the camera plane
pub fn hr_screen(v: &[f64; 3], ih: f64) -> Option<[f32; 3]> {
    let d = divisor(v[2]) * ih;
    if d < 1e-6 { return None; }
    Some([(v[0] / d) as f32, (v[1] / d) as f32, v[2] as f32])
}

impl Blend {
    /// BBLIT reproject (render.c 1019; chunk 3 drafted by the local model, fixed: cam_cut always computed, hr_screen
    /// with the divisor): with no camera cut, vertices of b without a usable pair (and repaired ones of objects whose pairs
    /// stand still in the world) get their A position by the exact camera reprojection C_A (C_B^-1 v + e_B - e_A)
    pub fn reproject(&mut self, a: &Snap, b: &Snap, ka: Option<&Cam>, kb: Option<&Cam>, ih: f64) {
        self.vrep.clear(); self.vrep.resize(b.verts.len(), false);
        self.rp.clear(); self.rp.resize(b.verts.len(), [0.0; 3]);
        let (rka, rkb) = match (ka, kb) {
            (Some(x), Some(y)) => (x, y),
            _ => { self.cam_cut = true; return; }
        };
        let mut m = [0.0f64; 9];
        for r in 0..3 { for c in 0..3 {
            m[3 * r + c] = rkb.c[3 * r] * rka.ci[c] + rkb.c[3 * r + 1] * rka.ci[3 + c] + rkb.c[3 * r + 2] * rka.ci[6 + c];
        } }
        let mut de = 0.0;
        for r in 0..3 { de += (rkb.e[r] - rka.e[r]) * (rkb.e[r] - rka.e[r]); }
        self.cam_cut = (m[0] + m[4] + m[8] - 1.0) * 0.5 < 0.866 || de > 1500.0 * 1500.0;
        if self.cam_cut || !self.reproj_on { return; }
        self.bad_res.fill(0.0);
        for i in 0..b.verts.len() {
            let v = b.verts[i];
            let j = self.match_idx[i];
            if v.obj == 0 || j < 0 || self.vjump[i] || !is_world(&v) { continue; }
            let Some(h) = self.bad_slot(v.obj) else { continue };
            if !self.bad_ok[h] { continue; }
            let q = rka.view(&rkb.world(&to_view([v.x, v.y, v.z], ih)));
            let u = a.verts[j as usize];
            let pa = to_view([u.x, u.y, u.z], ih);
            let e = (q[0] - pa[0]).abs() + (q[1] - pa[1]).abs() + (q[2] - pa[2]).abs();
            let tol = 3.0 + 4e-4 * (pa[0].abs() + pa[1].abs() + pa[2].abs());
            if e / tol > self.bad_res[h] as f64 { self.bad_res[h] = (e / tol) as f32; }
        }
        for i in 0..b.verts.len() {
            let v = b.verts[i];
            if !is_world(&v) || (v.z as f64) > -REP_ZMIN { continue; }
            let h = if v.obj != 0 { self.bad_slot(v.obj) } else { None };
            if self.pair_a(Some(a), b, i).is_some() {
                if !self.vsyn[i] || h.map_or(true, |h| self.bad_res[h] > 1.0) { continue; }
            } else if h.is_some_and(|h| self.bad_nj[h] != 0) {
                continue;
            }
            let q = rka.view(&rkb.world(&to_view([v.x, v.y, v.z], ih)));
            if let Some(p) = hr_screen(&q, ih) { self.rp[i] = p; self.vrep[i] = true; }
        }
    }

    /// BBLIT pair_a_half: A's position with the reprojection and the half_rate replacement (vhalf 2 = second half)
    pub fn pair_a_half(&self, a: Option<&Snap>, b: &Snap, i: usize, vhalf: &[u8], hr_pos: &[[f32; 3]]) -> Option<[f32; 3]> {
        if a.is_some() && self.vrep.get(i).copied().unwrap_or(false) { return Some(self.rp[i]); }
        let u = self.pair_a(a, b, i)?;
        Some(if vhalf.get(i) == Some(&2) { hr_pos[i] } else { u })
    }

    /// BBLIT pair_b_half: B's position, or the half_rate replacement (vhalf 1 = first half)
    pub fn pair_b_half(b: &Snap, i: usize, vhalf: &[u8], hr_pos: &[[f32; 3]]) -> [f32; 3] {
        if vhalf.get(i) == Some(&1) { hr_pos[i] } else { let v = b.verts[i]; [v.x, v.y, v.z] }
    }
}


/// BBLIT HR_LOCK: a full every-other-step pattern holds the lock for this many pairs (half_lock)
const HR_LOCK: u8 = 16;
#[derive(Default, Clone, Copy)]
struct HrObj { build: u32, lockb: u32, hist: u8, lock: u8 }

/// BBLIT half_rate's state (render.c 837-860, 916-1012): object history, the first half's world poses per B index
#[derive(Default)]
pub struct HalfRate {
    tab: std::collections::HashMap<u32, HrObj>,
    prev_build: u32,
    w1: [Vec<[f32; 3]>; 2],
    w1ok: [Vec<bool>; 2],
    cur: usize,
    /// per vertex of b: 0 as is, 1 = first half (B replaced by hr_pos), 2 = second half (A replaced)
    pub vhalf: Vec<u8>,
    pub hr_pos: Vec<[f32; 3]>,
}

impl HalfRate {
    /// BBLIT half_rate=off: memset(vhalf, 0, b->nverts)
    pub fn off(&mut self, n: usize) { self.vhalf.clear(); self.vhalf.resize(n, 0); }
}

impl Blend {
    /// BBLIT half_rate (render.c 916), run inside prepare after repair_objects: objects animated every other step get
    /// their motion spread over two steps. History from every matched pair; the replacement only where pair_a gives A
    pub fn half_rate(&self, hr: &mut HalfRate, a: &Snap, b: &Snap, ka: &Cam, kb: &Cam, ih: f64, half_lock: bool) {
        let prev = hr.cur;
        let w1_valid = hr.prev_build == a.build;
        hr.cur ^= 1;
        hr.prev_build = b.build;
        let n = b.verts.len();
        let c = hr.cur;
        hr.w1ok[c].clear(); hr.w1ok[c].resize(n, false);
        hr.w1[c].clear(); hr.w1[c].resize(n, [0.0; 3]);
        // hr_rebuild: over half of the 1 << 12 slots used, keep the objects seen since A's build
        if hr.tab.len() > (1 << 12) / 2 { let keep = a.build; hr.tab.retain(|_, o| o.build >= keep); }
        for i in 0..n {
            let v = b.verts[i];
            let j = self.match_idx[i];
            if v.obj == 0 || j < 0 { continue; }
            let o = hr.tab.entry(v.obj).or_default();
            if o.build != b.build { o.hist = if o.build == a.build { o.hist << 1 } else { 0 }; o.build = b.build; }
            let u = a.verts[j as usize];
            let (pa, pb) = (to_view([u.x, u.y, u.z], ih), to_view([v.x, v.y, v.z], ih));
            let (wa, wb) = (ka.world(&pa), kb.world(&pb));
            let tol = 1.5 + 2e-4 * (pb[0] * pb[0] + pb[1] * pb[1] + pb[2] * pb[2]).sqrt();
            let dw = (wb[0] - wa[0]).abs() + (wb[1] - wa[1]).abs() + (wb[2] - wa[2]).abs();
            if dw > tol { o.hist |= 1; }
        }
        hr.vhalf.clear(); hr.vhalf.resize(n, 0);
        hr.hr_pos.clear(); hr.hr_pos.resize(n, [0.0; 3]);
        for i in 0..n {
            let v = b.verts[i];
            let Some(u) = (if v.obj != 0 { self.pair_a(Some(a), b, i) } else { None }) else { continue };
            let Some(o) = hr.tab.get_mut(&v.obj) else { continue };
            if o.build != b.build { continue; }
            let h = o.hist & 63;
            if o.lockb != b.build {
                o.lockb = b.build;
                if h == 21 || h == 42 { o.lock = HR_LOCK; } else if o.lock > 0 { o.lock -= 1; }
            }
            let lk = half_lock && o.lock > 0;
            let (pa, pb) = (to_view(u, ih), to_view([v.x, v.y, v.z], ih));
            if h == 21 || (lk && h & 3 == 1) {
                // 010101: moved after a rest, the first half (A's pose under camera B, half way to B)
                let wa = ka.world(&pa);
                let q = kb.view(&wa);
                let q = [0.5 * (pb[0] + q[0]), 0.5 * (pb[1] + q[1]), 0.5 * (pb[2] + q[2])];
                let Some(p) = hr_screen(&q, ih) else { continue };
                hr.hr_pos[i] = p;
                hr.w1[c][i] = [wa[0] as f32, wa[1] as f32, wa[2] as f32];
                hr.w1ok[c][i] = true;
                hr.vhalf[i] = 1;
            } else if (h == 42 || (lk && h & 2 != 0)) && w1_valid && self.match_idx[i] >= 0
                && hr.w1ok[prev].get(self.match_idx[i] as usize).copied().unwrap_or(false) {
                // 101010: rest after a move, the second half (the first half's pose X1 under camera A, half way to A)
                let w1 = hr.w1[prev][self.match_idx[i] as usize];
                let q = ka.view(&[w1[0] as f64, w1[1] as f64, w1[2] as f64]);
                let q = [0.5 * (pa[0] + q[0]), 0.5 * (pa[1] + q[1]), 0.5 * (pa[2] + q[2])];
                let Some(p) = hr_screen(&q, ih) else { continue };
                hr.hr_pos[i] = p;
                hr.vhalf[i] = 2;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn vt(x: f32, y: f32, z: f32, obj: u32, local: u16) -> BVert { BVert { x, y, z, obj, local, tag: 3 } }
    #[test]
    fn match_jump_and_lerp() {
        let a = Snap { verts: vec![vt(10.0, 0.0, -1000.0, 7, 0), vt(10.0, 0.0, -1000.0, 7, 0), vt(0.0, 0.0, -1000.0, 8, 0)], build: 1 };
        let b = Snap { verts: vec![vt(20.0, 0.0, -1000.0, 7, 0), vt(0.0, 0.0, -9000.0, 8, 0), vt(0.0, 0.0, -1000.0, 9, 0)], build: 2 };
        let mut bl = Blend::new();
        bl.prepare_match(&a, &b);
        assert_eq!(bl.match_idx, vec![0, 2, -1]);   // first key wins; obj 9 has no pair
        bl.prepare_jumps(&a, &b, 1.0 / 400.0, 1.0);
        // obj 8 moved 8000 in z: |d| 8000 > 0.5 x 9000 + 500 = 5000 -> jump; obj 9 unmatched -> bad
        assert_eq!(bl.vjump, vec![false, true, false]);
        assert!(bl.pair_a(Some(&a), &b, 0).is_some() && bl.pair_a(Some(&a), &b, 1).is_none() && bl.pair_a(Some(&a), &b, 2).is_none());
        // same depth: screen x blends linearly (10 -> 20 at 0.5 = 15)
        assert_eq!(Blend::lerp([10.0, 0.0, -1000.0], [20.0, 0.0, -1000.0], 0.5), [15.0, 0.0, -1000.0]);
        // depth change: view x = X d: 10 x 1000 and 10 x 3000 -> 20000 at z -2000 -> X 10
        assert_eq!(Blend::lerp([10.0, 0.0, -1000.0], [10.0, 0.0, -3000.0], 0.5), [10.0, 0.0, -2000.0]);
    }
    #[test]
    fn repair_translated_object() {
        // object 5: B = A moved 4 screen units right at z -1000; B has one vertex more (local 9, no pair)
        let pts = [(0.0f32, 0.0f32), (40.0, 0.0), (0.0, 30.0), (40.0, 30.0), (20.0, 10.0)];
        let a = Snap { verts: pts.iter().enumerate().map(|(i, &(x, y))| vt(x, y, -1000.0, 5, i as u16)).collect(), build: 1 };
        let mut bv: Vec<BVert> = pts.iter().enumerate().map(|(i, &(x, y))| vt(x + 4.0, y, -1000.0, 5, i as u16)).collect();
        bv.push(vt(54.0, 20.0, -1000.0, 5, 9));
        let b = Snap { verts: bv, build: 2 };
        let mut bl = Blend::new();
        bl.prepare_match(&a, &b);
        bl.prepare_jumps(&a, &b, 1.0 / 400.0, 1.0);
        assert!(bl.bad_has(5));
        bl.repair_objects(&a, &b, 1.0 / 400.0, 1.0);
        assert!(!bl.bad_has(5) && bl.vsyn[5]);
        // the repaired A position: 54 - 4 = 50 (z flat, so the fit is rank 2 and exact)
        let p = bl.pair_a(Some(&a), &b, 5).unwrap();
        assert!((p[0] - 50.0).abs() < 1e-3 && (p[1] - 20.0).abs() < 1e-3 && p[2] == -1000.0, "{p:?}");
    }
    #[test]
    fn reproject_static_camera() {
        let id = Cam { c: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], ci: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], e: [0.0; 3] };
        let a = Snap { verts: vec![BVert { x: 1.0, y: 2.0, z: -1000.0, obj: 3, local: 0, tag: 1 }], build: 1 };
        let b = Snap { verts: vec![BVert { x: 30.0, y: -5.0, z: -2000.0, obj: 4, local: 0, tag: 1 },
                                   BVert { x: 30.0, y: -5.0, z: -10.0, obj: 4, local: 1, tag: 1 }], build: 2 };
        let mut bl = Blend::new();
        bl.prepare_match(&a, &b);
        bl.prepare_jumps(&a, &b, 1.0 / 400.0, 1.0);
        bl.reproject(&a, &b, Some(&id), Some(&id), 1.0 / 400.0);
        assert!(!bl.cam_cut);
        // same camera: A's position = B's; the vertex nearer than REP_ZMIN 16 is not reprojected
        let p = bl.pair_a_half(Some(&a), &b, 0, &[], &[]).unwrap();
        assert!((p[0] - 30.0).abs() < 1e-4 && (p[1] + 5.0).abs() < 1e-4 && p[2] == -2000.0, "{p:?}");
        assert!(bl.pair_a_half(Some(&a), &b, 1, &[], &[]).is_none());
        // a 90 degree turn is a cut
        let rot = Cam { c: [0.0, 0.0, -1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.0], ci: [0.0, 0.0, 1.0, 0.0, 1.0, 0.0, -1.0, 0.0, 0.0], e: [0.0; 3] };
        bl.reproject(&a, &b, Some(&id), Some(&rot), 1.0 / 400.0);
        assert!(bl.cam_cut && !bl.vrep[0]);
    }
    #[test]
    fn half_rate_spreads_every_other_step_motion() {
        // an object moving 100 units in x every other step (screen = view x 400 / 1000 at z -1000), as halfrate.rs's test
        let id = Cam { c: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], ci: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], e: [0.0; 3] };
        let ih = 1.0 / 400.0;
        let sx = |x: f64| (x * 400.0 / 1000.0) as f32;
        let snap = |x: f64, build: u32| Snap { verts: vec![BVert { x: sx(x), y: 0.0, z: -1000.0, obj: 1, local: 0, tag: 3 }], build };
        let (mut bl, mut hr) = (Blend::new(), HalfRate::default());
        let mut x = 0.0;
        let mut a = snap(x, 0);
        for build in 1..=13u32 {
            if build % 2 == 0 { x += 100.0; }
            let b = snap(x, build);
            bl.prepare_match(&a, &b);
            bl.prepare_jumps(&a, &b, ih, 1.0);
            bl.half_rate(&mut hr, &a, &b, &id, &id, ih, true);
            if build == 12 {
                // moved after a rest (history ..010101): B becomes the half-way point (x - 50)
                assert_eq!(hr.vhalf[0], 1);
                assert!((hr.hr_pos[0][0] - sx(x - 50.0)).abs() < 1e-3);
            }
            if build == 13 {
                // rests after the move: A becomes half way between the first half's start (x - 100) and A (x) = x - 50
                assert_eq!(hr.vhalf[0], 2);
                assert!((hr.hr_pos[0][0] - sx(x - 50.0)).abs() < 1e-3);
            }
            a = b;
        }
    }
}
