//! BBLIT's per-snapshot preparation (moved verbatim from examples/rplay.rs's render thread, perf04 2026-12-17, so the offline
//! A/B renderer and rplay run the same code; the only edits: `render::` -> `crate::`, `pub`).

/// BBGPU=1, once per new snapshot: BBLIT's prepare_pair on the snapshots (match, jumps, spin_snap, repair, half_rate,
/// reproject), its list scans (dc_scan, hud_scan, title_scan, fd_scan) and gpu_upload, then the buffers to the GPU.
/// spin_hide rewrites B's effect vertices in the snapshot itself (the next pair takes them as A), as BBLIT
#[allow(clippy::too_many_arguments)]
pub fn bb_prepare(a: &Option<Box<crate::bbsnap::Snapshot>>, b: &mut crate::bbsnap::Snapshot, pair: &mut crate::bblend::Blend, lists: &mut crate::bbgpu::Lists,
              fadein: &mut crate::bbgpu::FadeIn, half: &mut crate::bblend::HalfRate, spin: &mut crate::spin::SpinHide, up: &mut crate::bbgpu::Upload,
              cfg: &crate::bbgpu::BbCfg, gl: &mut crate::glhost::GlHost, draw: &mut crate::bbdraw::BbDraw) -> (f32, f32) {
    let to = |s: &crate::bbsnap::Snapshot| crate::bblend::Snap { verts: s.verts.iter().map(|v| crate::bblend::BVert { x: v.x, y: v.y, z: v.z, obj: v.obj, local: v.local, tag: v.tag }).collect(), build: s.build };
    let pt0 = std::time::Instant::now(); let mut pts: Vec<(&str, f32)> = Vec::new();
    let mut mark = |n: &'static str| pts.push((n, pt0.elapsed().as_secs_f32() * 1000.0));
    let mut sb = to(b);
    let sa = a.as_deref().map(to);
    mark("conv");
    let ih = 1.0 / 400.0;
    let kb = b.cam8.and_then(|w| crate::spin::Cam::from_words(&w));
    let ka = a.as_deref().and_then(|a| a.cam8).and_then(|w| crate::spin::Cam::from_words(&w));
    // BBLIT pacer: no pair across a level load (the build gap rules are the frame's alpha)
    let sa = sa.filter(|_| a.as_deref().is_some_and(|a| a.level_gen == b.level_gen));
    let vm0 = b.variants.clone();
    let vmf = |t: u32| vm0.get(t as usize).copied().unwrap_or(-1);
    // BBLIT fx_mark: the vertices of translucent world primitives (spin_hide / spin_snap's effects)
    let mut fx = vec![false; b.verts.len()];
    for p in &b.prims {
        if crate::bbgpu::is_world(&b.verts[p.first as usize]) && crate::bbgpu::is_translucent(b, p, cfg.trans_mode, &vmf) {
            for k in 0..p.nverts as usize { fx[p.first as usize + k] = true; }
        }
    }
    if let Some(sa) = sa.as_ref() {
        pair.prepare_match(sa, &sb);
        mark("match");
        // BBLIT spin_hide (between the match and the jump test): effects that spin turn at their own steady speed; B's
        // vertices are turned in place
        if let (Some(ka), Some(kb)) = (&ka, &kb) {
            let idx: Vec<usize> = (0..sb.verts.len()).filter(|&i| fx[i] && sb.verts[i].obj != 0).collect();
            let mut fv: Vec<crate::spin::FxVert> = idx.iter().map(|&i| {
                let v = sb.verts[i]; let j = pair.match_idx[i];
                crate::spin::FxVert { obj: v.obj as u64, b: [v.x, v.y, v.z], a: (j >= 0).then(|| { let u = sa.verts[j as usize]; [u.x, u.y, u.z] }) }
            }).collect();
            if !fv.is_empty() {
                spin.apply(b.build, ka, kb, ih, &mut fv);
                for (&i, f) in idx.iter().zip(fv) {
                    sb.verts[i].x = f.b[0]; sb.verts[i].y = f.b[1]; sb.verts[i].z = f.b[2];
                    b.verts[i].x = f.b[0]; b.verts[i].y = f.b[1]; b.verts[i].z = f.b[2];
                }
            }
        }
        mark("spin");
        pair.prepare_jumps(sa, &sb, ih, 1.0);
        mark("jumps");
        // BBLIT spin_snap: an effect object that turned too far this step is drawn from B as a whole
        let mut sv = Vec::new();
        for i in 0..sb.verts.len() {
            let v = sb.verts[i]; let j = pair.match_idx[i];
            if v.obj == 0 || j < 0 || pair.vjump[i] || !fx[i] { continue; }
            let u = sa.verts[j as usize];
            sv.push((v.obj as u64, crate::hfrcam::to_view(u.x, u.y, u.z), crate::hfrcam::to_view(v.x, v.y, v.z)));
        }
        let snapped = crate::spin::snap(&sv);
        if !snapped.is_empty() { pair.mark_snapped(&sb, &fx, &snapped); }
        mark("snap");
        pair.repair_objects(sa, &sb, ih, 1.0);
        mark("repair");
        match (&ka, &kb) { (Some(ka), Some(kb)) => pair.half_rate(half, sa, &sb, ka, kb, ih, true), _ => half.off(sb.verts.len()) }
        mark("half");
        pair.reproject(sa, &sb, ka.as_ref(), kb.as_ref(), ih);
        mark("reproj");
    } else { half.off(sb.verts.len()); pair.cam_cut = true; }
    let vm = |t: u32| b.variants.get(t as usize).copied().unwrap_or(-1);
    let ra = a.as_deref();
    // the pause screens keep the gameplay HUD anchors (2026-11-26; BBLIT
    // hud_gameplay drops them while paused)
    let gameplay = b.level.is_some_and(|l| crate::bbgpu::hud_gameplay(l, false));
    let (cw, ch) = gl.r.as_ref().map_or((1, 1), |r| r.internal_size());
    let vw = (ch * 4 / 3).min(cw).max(1);
    let hud_k = vw as f64 / cw.max(1) as f64;
    let frame = crate::bbgpu::hud_frame(cfg.hud_aspect, hud_k);
    lists.hud_scan(b, gameplay, cfg.hud_edges != 0, frame, hud_k);
    if sim::env_var!("HUDLOG").is_ok() { let n1 = lists.hud_anchor.iter().filter(|&&x| x == 1).count(); let n2 = lists.hud_anchor.iter().filter(|&&x| x == 2).count(); eprintln!("[hud] gameplay {gameplay} level {:?} paused {} edges {} frame {frame:.3} k {hud_k:.3} anchors L {n1} R {n2}", b.level, b.paused, cfg.hud_edges); }
    mark("hud");
    lists.title_scan(b, b.level);
    mark("title");
    lists.dc_scan(b, b.build, kb.as_ref(), cfg.decals != 0 && sim::features::on(sim::features::Feature::Decals));   // the Decals toggle
    fadein.scan(b, b.build, b.level_gen, sa.is_some(), pair.cam_cut, ka.as_ref().zip(kb.as_ref()), 1.0 / b.fcull.max(1e-6) * hud_k);
    mark("dc+fade");
    let has_a = sa.is_some();
    let vhalf = half.vhalf.clone(); let hrp = half.hr_pos.clone();
    let pair_fn = |i: usize| -> (Option<[f32; 3]>, [f32; 3]) {
        if !has_a { let v = sb.verts[i]; return (None, [v.x, v.y, v.z]); }
        let u = pair.pair_a_half(sa.as_ref(), &sb, i, &vhalf, &hrp);
        (u, crate::bblend::Blend::pair_b_half(&sb, i, &vhalf, &hrp))
    };
    let inp = crate::bbgpu::UploadIn { pair: &pair_fn, ka: ka.as_ref(), kb: kb.as_ref(), cam_cut: pair.cam_cut, ghost_on: cfg.ghost != 0,
        trans_mode: cfg.trans_mode, fade_in: cfg.fade_in != 0, title_logo: cfg.title_logo, hud_k, frame, variant_mode: &vm, stream: crate::bbgpu::stream_order(b.level_gen) };
    lists.build(ra.filter(|_| has_a), b, fadein, &inp, up);
    let logo = crate::bbdraw::logo_on_pixels(b, up, (cw, ch));
    // PARTLOG=1 (diagnostics, 2026-11-30 "sinking" check): every 60th build, the player's primitives with their list,
    // tag, flags, state, depth and fade, to see whether the feet reach the lists
    if sim::env_var!("PARTLOG").is_ok() && b.build % 60 == 0 {
        for (i, p) in b.prims.iter().enumerate() {
            let v0 = &b.verts[p.first as usize];
            let near_feet = !b.pu_parts.contains(&v0.obj) && b.verts[p.first as usize..p.first as usize + p.nverts as usize].iter()
                .any(|v| v.z < -1450.0 && v.z > -1650.0 && v.y > -40.0 && v.y < 40.0);
            if !b.pu_parts.contains(&v0.obj) && !near_feet { continue; }
            let vs = &b.verts[p.first as usize..p.first as usize + p.nverts as usize];
            let (ylo, yhi) = vs.iter().fold((f32::MAX, f32::MIN), |(a, c), v| (a.min(v.y), c.max(v.y)));
            let (zlo, zhi) = vs.iter().fold((f32::MAX, f32::MIN), |(a, c), v| (a.min(v.z), c.max(v.z)));
            let st = &b.states[p.state as usize];
            eprintln!("[part] build {} prim {i} obj {:#x} tag {} fl {} state {} caps {:#x} dfunc {:#x} list {} nv {} y {:.1}..{:.1} z {:.2}..{:.2} fade {:.2}",
                b.build, v0.obj, v0.tag, v0.fl, p.state, st.caps, st.dfunc, lists.prim_list(b, i, cfg.trans_mode, &vm), p.nverts, ylo, yhi, zlo, zhi,
                fadein.fade(b.build, v0, cfg.fade_in != 0));
        }
    }
    mark("build");
    if let Some(r) = gl.r.as_mut() { let (gpu, rr, texs, _, _) = r.host_draw(); draw.logo_for(gpu, rr, logo);
        if sim::env_var!("SHRINKLOG").is_ok() { crate::bbdraw::shrink_log(b, up, (cw, ch), &|t| texs.get(&t).map(|t| (t.1, t.2))); }
        draw.upload(gpu, rr, up); }
    mark("upload");
    if sim::env_var!("PREPLOG").is_ok() && pt0.elapsed().as_secs_f32() > 0.001 { let mut last = 0.0; eprintln!("[prepparts] {}", pts.iter().map(|(n, t)| { let d = t - last; last = *t; format!("{n} {d:.2}") }).collect::<Vec<_>>().join(" ")); }
    let n = pts.len(); let up = if n >= 2 { pts[n - 1].1 - pts[n - 2].1 } else { 0.0 };
    (pt0.elapsed().as_secs_f32() * 1e6 - up * 1000.0, up * 1000.0)
}

/// The BBLIT frame of snapshot `b` (pair `a`, blend factor `alpha`): haze strength, layer top and colour, then bbdraw's
/// passes into the frame being recorded (moved verbatim from rplay's render thread; returns its timing points).
#[allow(clippy::too_many_arguments)]
pub fn draw_frame(host_gl: &mut crate::glhost::GlHost, bs_a: Option<&crate::bbsnap::Snapshot>, b: &crate::bbsnap::Snapshot, alpha: f32, rec_hz0: u32,
                  bb_haze: &mut crate::haze::HazeTop, bb_draw: &mut crate::bbdraw::BbDraw, bb_up: &crate::bbgpu::Upload, bb_cfg: &crate::bbgpu::BbCfg) -> (std::time::Instant, f32, f32) {
    let lvl = rec_hz0;
    let hz = crate::haze::strength(lvl);
    let top = bb_haze.top(b.level_gen, -b.ply[1] - (-800.0));
    let r = host_gl.r.as_mut().unwrap();
    let (gpu, rr, texs, _fog, size) = r.host_draw();
    let ft0 = std::time::Instant::now();
    let col = bb_haze.colour(if sim::env_var!("NOHZREAD").is_ok() { None } else { bb_draw.horizon_mean(gpu, rr, bs_a, b, alpha as f64, size) });
    let ft1 = ft0.elapsed().as_secs_f32() * 1000.0;
    let tex = |n: u32| texs.get(&n).map(|t| t.0);
    let fi = crate::bbdraw::FrameIn { a: bs_a, b, up: bb_up, alpha: alpha as f64, cfg: bb_cfg, tex: &tex, size, haze: hz, hz_top: top as f32, hz_col: col };
    bb_draw.frame(gpu, rr, &fi);
    let ft2 = ft0.elapsed().as_secs_f32() * 1000.0;
    (ft0, ft1, ft2)
}

/// the window handles move to the render thread once (the surface is created there)
/// anti-aliasing (presentation only, never in the frame gate, which runs rrun): MSAA=<samples> (default 4, 1 = off;
/// clamped to what the device supports), SSAA=<factor> (default 1), POSTAA=fxaa|smaa (default none). Scaling stays
/// Stretch as before (set_output's own default would be Fit).
pub fn apply_aa(r: &mut retro_gl11::render::GlRenderer) {
    use retro_gl11::render::{OutputConfig, PostAa};
    let num = |k: &str, d: u32| std::env::var(k).ok().and_then(|v| v.parse::<u32>().ok()).unwrap_or(d).max(1);
    let post = match sim::env_var!("POSTAA").unwrap_or_default().to_ascii_lowercase().as_str() {
        "fxaa" => PostAa::Fxaa, "smaa" => PostAa::Smaa, _ => PostAa::None };
    // widescreen off (Original): the 4:3 picture keeps its shape with bars at the sides (2026-11-30: it was stretched)
    let scale = if sim::env_var!("WIDE").as_deref() == Ok("0") { retro_wgpu::ScaleMode::Fit } else { retro_wgpu::ScaleMode::Stretch };
    #[allow(unused_mut)]
    let mut cfg = OutputConfig { scale, msaa: num("MSAA", 4), supersample: num("SSAA", 1), post, dither15: crate::glhost::PS1.load(std::sync::atomic::Ordering::Relaxed) && sim::env_var!("DITHER").as_deref() != Ok("0"), ..Default::default() };   // PS1 preset: 15-bit + dither (PLAN 7c)
    // FSR=<render scale %> (experiment, local retro-gl11/retro-wgpu only): the scene renders smaller, FSR 1 upscales it
    #[cfg(feature = "a2c")]
    if let Some(p) = std::env::var("FSR").ok().and_then(|v| v.parse::<u32>().ok()).filter(|p| (25..=100).contains(p)) {
        cfg.render_scale = p as f32 / 100.0;
        cfg.fsr = true;
    }
    r.set_output(cfg, &mut None);
    eprintln!("[aa] msaa {} ssaa {} post {:?}", cfg.msaa, cfg.supersample, cfg.post);
}
