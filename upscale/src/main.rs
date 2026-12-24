//! renowhere-upscale <texture dir> <texpack dir> [weights.safetensors]: every <key>_<w>x<h>.rgba of the texture dir (the
//! texdump output) upscaled 4x into <texpack>/<key>_<4w>x<4h>.rgba (resumable: existing outputs are skipped; written to
//! .part and renamed). stdout "progress <done> <total>"; exit 0 = complete, 1 = error, 3 = no suitable GPU (the launcher
//! offers Skip). Weights default: <texpack>/../models/4x-UltraSharp.safetensors.
//! Order: level by level (texdump's levels/L<nn>.txt), smallest first per level; identical inputs run once (dedupe).
//! stdout also "level <done> <levels>". --bench: "bench <s/run> <s/padded texel>" (zero weights, no model needed);
//! --plan <texture dir>: "plan <textures> <runs> <run units> <padded texels>".
//! Test modes: --g0 <weights> <texture.rgba> <w> <h> <reference.rgba>; --gate <weights> <set dir> <reference dir>.
fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.get(1).map(|s| s.as_str()) == Some("--g0") {
        let model = upscale::weights::load(&std::fs::read(&a[2]).expect("weights")).expect("weights");
        let (w, h): (usize, usize) = (a[4].parse().unwrap(), a[5].parse().unwrap());
        let src = std::fs::read(&a[3]).expect("texture");
        let refp = std::fs::read(&a[6]).expect("reference");
        let t0 = std::time::Instant::now();
        let up = upscale::gpu::Upscaler::new(&model, 1 << 27).expect("gpu");
        let t1 = std::time::Instant::now();
        let out = upscale::upscale_whole(&up, &src, w, h).expect("run");
        let t2 = std::time::Instant::now();
        let (mut se, mut n, mut maxd, mut adiff) = (0f64, 0u64, 0i32, 0u64);
        for (o, r) in out.chunks(4).zip(refp.chunks(4)) {
            if o[3] != r[3] { adiff += 1; }
            if o[3] == 0 { continue; }
            for c in 0..3 { let d = o[c] as i32 - r[c] as i32; se += (d * d) as f64; maxd = maxd.max(d.abs()); n += 1; }
        }
        let psnr = if se == 0.0 { f64::INFINITY } else { 10.0 * (255.0f64 * 255.0 / (se / n as f64)).log10() };
        println!("G0 {w}x{h}: init {:.2}s run {:.2}s  RGB on alpha>0: PSNR {psnr:.2} dB, max abs {maxd}; alpha differing texels {adiff} of {}", (t1 - t0).as_secs_f32(), (t2 - t1).as_secs_f32(), out.len() / 4);
        let _ = std::fs::write(format!("{}.g0.rgba", a[3]), &out);
        return;
    }
    if a.get(1).map(|s| s.as_str()) == Some("--gate") { gate(&a[2], &a[3], &a[4]); return; }
    if a.get(1).map(|s| s.as_str()) == Some("--plan") { plan(&a[2]); return; }
    if a.get(1).map(|s| s.as_str()) == Some("--bench") { std::process::exit(bench()); }
    if a.len() >= 3 && !a[1].starts_with("--") { std::process::exit(batch(&a[1], &a[2], a.get(3).map(|s| s.as_str()))); }
    eprintln!("usage: renowhere-upscale <texture dir> <texpack dir> [weights.safetensors]");
    std::process::exit(2);
}

/// gate G1 (advisor 2026-11-27): every texture of <set>/list.txt ("<file> <w> <h>") against the frozen reference
/// <ref>/<key>_<4w>x<4h>.rgba: RGB over all texels (max abs, PSNR), alpha byte-exact vs nearest x4 of the source
fn gate(weights: &str, set: &str, refd: &str) {
    let model = upscale::weights::load(&std::fs::read(weights).expect("weights")).expect("weights");
    let up = upscale::gpu::Upscaler::new(&model, 1 << 27).expect("gpu");
    for line in std::fs::read_to_string(format!("{set}/list.txt")).expect("list").lines() {
        let v: Vec<&str> = line.split_whitespace().collect();
        let (f, w, h): (&str, usize, usize) = (v[0], v[1].parse().unwrap(), v[2].parse().unwrap());
        let key = &f[..16];
        let src = std::fs::read(format!("{set}/{f}")).expect("src");
        let t0 = std::time::Instant::now();
        let out = if w.max(h) + 2 * upscale::PAD <= upscale::WHOLE_MAX { upscale::upscale_whole(&up, &src, w, h) } else { upscale::upscale(&up, &src, w, h) };
        let dt = t0.elapsed().as_secs_f32();
        let out = match out { Ok(o) => o, Err(e) => { println!("{key} {w}x{h}: {e}"); continue; } };
        let r = std::fs::read(format!("{refd}/{key}_{}x{}.rgba", 4 * w, 4 * h)).expect("ref");
        let (mut se, mut maxd) = (0f64, 0i32);
        for (o, q) in out.chunks(4).zip(r.chunks(4)) { for c in 0..3 { let d = o[c] as i32 - q[c] as i32; se += (d * d) as f64; maxd = maxd.max(d.abs()); } }
        let n = (out.len() / 4 * 3) as f64;
        let psnr = if se == 0.0 { f64::INFINITY } else { 10.0 * (255.0f64 * 255.0 / (se / n)).log10() };
        let mut abad = 0;
        for y in 0..4 * h { for x in 0..4 * w { if out[(y * 4 * w + x) * 4 + 3] != src[((y / 4) * w + x / 4) * 4 + 3] { abad += 1; } } }
        let mut seam = String::new();
        // tiled textures: seam band (+-4 output texels around every interior core edge) vs the whole run (advisor)
        if w.max(h) + 2 * upscale::PAD > upscale::WHOLE_MAX && std::env::var("SEAMCHECK").is_ok() {
            if let Ok(wh) = upscale::upscale_whole(&up, &src, w, h) {
                let (fw, fh) = (4 * w, 4 * h);
                let mut m = 0i32;
                for y in 0..fh { for x in 0..fw {
                    let near = |v: usize| { let pv = v / 4 + upscale::PAD; (1..=(pv / 16 + 1)).any(|k| { let e = (k * std::env::var("TILE_CORE").ok().and_then(|v| v.parse().ok()).unwrap_or(upscale::TILE)) as i64 * 4 - 4 * upscale::PAD as i64; (v as i64 - e).abs() <= 4 }) };
                    if !(near(x) || near(y)) { continue; }
                    let i = (y * fw + x) * 4;
                    for c in 0..3 { m = m.max((out[i + c] as i32 - wh[i + c] as i32).abs()); }
                } }
                let (mut se2, mut mx2) = (0f64, 0i32);
                for (o, q) in out.chunks(4).zip(wh.chunks(4)) { for c in 0..3 { let d = o[c] as i32 - q[c] as i32; se2 += (d * d) as f64; mx2 = mx2.max(d.abs()); } }
                let p2 = if se2 == 0.0 { f64::INFINITY } else { 10.0 * (255.0f64 * 255.0 / (se2 / n)).log10() };
                seam = format!("  | tiled vs whole: PSNR {p2:.1}, max abs {mx2}, seam-band max abs {m}");
            } else { seam = "  | whole run not possible on this GPU".into(); }
        }
        println!("{key} {w}x{h}: {:.3}s  RGB max abs {maxd} PSNR {psnr:.1}  alpha mismatches {abad}{seam}", dt);
    }
}

/// the textures of a texdump folder in the advisor's order (2026-11-27): level by level (levels/L<nn>.txt, first occurrence),
/// within a level smallest first; files not listed come last, smallest first. (file, key, w, h, level index or 999)
fn ordered(tex: &str) -> Vec<(String, String, usize, usize, usize)> {
    let mut all: Vec<(String, String, usize, usize)> = Vec::new();
    for e in std::fs::read_dir(tex).map(|r| r.flatten().collect::<Vec<_>>()).unwrap_or_default() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some(stem) = name.strip_suffix(".rgba") else { continue };
        let Some((key, wh)) = stem.split_once('_') else { continue };
        let Some((w, h)) = wh.split_once('x').and_then(|(a, b)| Some((a.parse::<usize>().ok()?, b.parse::<usize>().ok()?))) else { continue };
        if key.len() != 16 || w == 0 || h == 0 { continue; }
        all.push((name.clone(), key.to_string(), w, h));
    }
    let mut level_of: std::collections::HashMap<String, usize> = Default::default();
    for l in 0..100 {
        let Ok(t) = std::fs::read_to_string(std::path::Path::new(tex).join("levels").join(format!("L{l:02}.txt"))) else { continue };
        for n in t.lines() { level_of.entry(n.trim().to_string()).or_insert(l); }
    }
    let mut v: Vec<_> = all.into_iter().map(|(n, k, w, h)| { let l = *level_of.get(&n).unwrap_or(&999); (n, k, w, h, l) }).collect();
    v.sort_by(|a, b| (a.4, a.2 * a.3, &a.0).cmp(&(b.4, b.2 * b.3, &b.0)));
    v
}

/// the model input of a texture and its content key (dedupe: textures with the same bled, padded RGB share one run)
fn input_of(src: &[u8], w: usize, h: usize) -> (Vec<f32>, usize, usize, u64) {
    let (img, ph, pw) = upscale::prepost::model_input(src, w, h, upscale::PAD);
    let mut k = 0xcbf29ce484222325u64 ^ (w as u64) << 32 ^ h as u64;
    for v in &img { for b in v.to_bits().to_le_bytes() { k = (k ^ b as u64).wrapping_mul(0x100000001b3); } }
    (img, ph, pw, k)
}

/// the network on a model input, whole or tiled (as upscale_any)
fn run_net(up: &upscale::gpu::Upscaler, img: &[f32], pw: usize, ph: usize) -> Result<Vec<f32>, String> {
    if pw.max(ph) <= upscale::WHOLE_MAX { up.run(img, pw, ph, 64) } else { upscale::run_tiled(up, img, pw, ph, upscale::TILE, upscale::CONTEXT) }
}

/// cost units of one model run: (runs, padded texels); a tiled texture = one run per tile, its texels incl. context,
/// over the same grid as upscale::run_tiled
fn units(pw: usize, ph: usize) -> (f64, f64) {
    if pw.max(ph) <= upscale::WHOLE_MAX { return (1.0, (pw * ph) as f64); }
    let (t, c) = (upscale::TILE, upscale::CONTEXT);
    let span = |n: usize, s: usize| (s + t.min(n - s) + c).min(n) - s.saturating_sub(c);
    let (mut runs, mut tex) = (0.0, 0.0);
    for ty in (0..ph).step_by(t) { for tx in (0..pw).step_by(t) { runs += 1.0; tex += (span(pw, tx) * span(ph, ty)) as f64; } }
    (runs, tex)
}

/// --plan <texture dir>: the deduped work: "plan <textures> <model runs> <run units> <padded texels>"
fn plan(tex: &str) {
    let list = ordered(tex);
    let mut seen = std::collections::HashSet::new();
    let (mut runs, mut un, mut tx) = (0usize, 0f64, 0f64);
    for (name, _, w, h, _) in &list {
        let Ok(src) = std::fs::read(std::path::Path::new(tex).join(name)) else { continue };
        let (_, ph, pw, k) = input_of(&src, *w, *h);
        if seen.insert(k) { runs += 1; let (u, t) = units(pw, ph); un += u; tx += t; }
    }
    println!("plan {} {runs} {un:.0} {tx:.0}", list.len());
}

/// --bench: speed of this GPU with zero weights (the timing does not depend on them): "bench <s per run> <s per padded texel>"
/// from runs of 4x4 (20x20 padded) and 64x64 (80x80), after a warm-up (pipeline compile excluded)
fn bench() -> i32 {
    let convs = upscale::weights::layer_table().into_iter().map(|(name, o, i)| upscale::weights::Conv { name, out_ch: o, in_ch: i, w: vec![0.0; o * i * 9], b: vec![0.0; o] }).collect();
    let model = upscale::weights::Model { convs };
    let up = match upscale::gpu::Upscaler::new(&model, 1 << 27) { Ok(u) => u, Err(e) => { eprintln!("[upscale] {e}"); return 3; } };
    // 4x4 and 64x64 textures (20x20 / 80x80 padded): the sizes that dominate the work; a 176x176 test took 95 s on the
    // N150 iGPU (launcher2), this one about a fifth of that. Tiled textures extrapolate linearly in texels.
    let small = vec![0.5f32; 3 * 20 * 20];
    let big = vec![0.5f32; 3 * 80 * 80];
    if up.run(&small, 20, 20, 64).is_err() || up.run(&big, 80, 80, 64).is_err() { return 1; }
    let t = |img: &Vec<f32>, s: usize, n: usize| { let t0 = std::time::Instant::now(); for _ in 0..n { let _ = up.run(img, s, s, 64); } t0.elapsed().as_secs_f64() / n as f64 };
    let ts = t(&small, 20, 5);
    let tb = t(&big, 80, 2);
    let b = ((tb - ts) / (80.0 * 80.0 - 400.0)).max(0.0);
    let a = (ts - b * 400.0).max(0.0);
    println!("bench {a:.6} {b:.3e}");
    0
}

/// the batch run (launcher protocol); returns the exit code
fn batch(tex: &str, pack: &str, weights: Option<&str>) -> i32 {
    use std::io::Write;
    let wpath = weights.map(std::path::PathBuf::from).unwrap_or_else(|| std::path::Path::new(pack).join("../models/4x-UltraSharp.safetensors"));
    let model = match std::fs::read(&wpath).map_err(|e| format!("{}: {e}", wpath.display())).and_then(|b| upscale::weights::load(&b)) {
        Ok(m) => m, Err(e) => { eprintln!("[upscale] weights: {e}"); return 1; } };
    let up = match upscale::gpu::Upscaler::new(&model, 1 << 27) { Ok(u) => u, Err(e) => { eprintln!("[upscale] {e}"); return 3; } };
    if let Err(e) = std::fs::create_dir_all(pack) { eprintln!("[upscale] {pack}: {e}"); return 1; }
    // the pack's colour tag from the dump (texdump writes colour.txt; missing = pc): the game uses only a pack of its colours
    let colour = std::fs::read_to_string(std::path::Path::new(tex).join("colour.txt")).map(|t| t.trim().to_string()).unwrap_or_else(|_| "pc".into());
    if let Err(e) = std::fs::write(std::path::Path::new(pack).join("colour.txt"), format!("{colour}\n")) { eprintln!("[upscale] {pack}: {e}"); return 1; }
    // the completion marker (player report P7, 2026-12-05): written after the last texture, removed while a run is going, so
    // a run ended part-way (the launcher closed, a crash) leaves a pack the launcher offers to continue
    let _ = std::fs::remove_file(std::path::Path::new(pack).join(COMPLETE));
    let list = ordered(tex);
    let total = list.len();
    let nlevels = list.iter().filter(|x| x.4 != 999).map(|x| x.4).collect::<std::collections::BTreeSet<_>>();
    let t0 = std::time::Instant::now();
    let dest_of = |key: &str, w: usize, h: usize| std::path::Path::new(pack).join(format!("{key}_{}x{}.rgba", 4 * w, 4 * h));
    // dedupe groups: content key -> indices (the first member's position decides when the group runs)
    let mut inputs: Vec<Option<(Vec<f32>, usize, usize, u64)>> = Vec::with_capacity(total);
    let mut srcs: Vec<Option<Vec<u8>>> = Vec::with_capacity(total);
    let mut groups: std::collections::HashMap<u64, Vec<usize>> = Default::default();
    for (i, (name, _, w, h, _)) in list.iter().enumerate() {
        let src = std::fs::read(std::path::Path::new(tex).join(name)).ok().filter(|b| b.len() == w * h * 4);
        let inp = src.as_ref().map(|s| input_of(s, *w, *h));
        if let Some(x) = &inp { groups.entry(x.3).or_default().push(i); }
        inputs.push(inp); srcs.push(src);
    }
    let mut done = vec![false; total];
    let (mut ndone, mut levels_done, mut runs) = (0usize, 0usize, 0usize);
    let mut cur_level = list.first().map(|x| x.4).unwrap_or(0);
    for i in 0..total {
        let (name, key, w, h, lvl) = &list[i];
        if *lvl != cur_level { if nlevels.contains(&cur_level) { levels_done += 1; println!("level {levels_done} {}", nlevels.len()); } cur_level = *lvl; }
        if !done[i] {
            let Some((img, ph, pw, k)) = inputs[i].take() else { eprintln!("[upscale] {name}: unreadable or wrong size, skipped"); done[i] = true; ndone += 1; println!("progress {ndone} {total}"); continue };
            let members = groups.get(&k).cloned().unwrap_or_else(|| vec![i]);
            let missing: Vec<usize> = members.iter().copied().filter(|&j| !done[j] && !dest_of(&list[j].1, list[j].2, list[j].3).exists()).collect();
            if !missing.is_empty() {
                let tt = std::time::Instant::now();
                let out = match run_net(&up, &img, pw, ph) { Ok(o) => o, Err(e) => { eprintln!("[upscale] {name}: {e}"); return 1; } };
                runs += 1;
                eprintln!("[upscale] tex {key} {w}x{h} {:.0} ms ({} member(s))", tt.elapsed().as_secs_f64() * 1000.0, missing.len());
                for &j in &missing {
                    let (_, kj, wj, hj, _) = &list[j];
                    let Some(src) = srcs[j].as_ref() else { continue };
                    let res = upscale::prepost::finish(src, *wj, *hj, upscale::PAD, &out, 4 * pw, 4 * ph);
                    let dest = dest_of(kj, *wj, *hj);
                    let part = dest.with_extension("rgba.part");
                    if std::fs::write(&part, &res).and_then(|_| std::fs::rename(&part, &dest)).is_err() { eprintln!("[upscale] cannot write {}", dest.display()); return 1; }
                }
            }
            for &j in &members { if !done[j] { done[j] = true; ndone += 1; inputs[j] = None; } }
            srcs[i] = None;
            println!("progress {ndone} {total}");
            let _ = std::io::stdout().flush();
        }
    }
    if nlevels.contains(&cur_level) { levels_done += 1; println!("level {levels_done} {}", nlevels.len()); }
    eprintln!("[upscale] {runs} model runs (deduped) for {total} textures");
    eprintln!("[upscale] {total} textures in {:.1} s", t0.elapsed().as_secs_f32());
    if let Err(e) = std::fs::write(std::path::Path::new(pack).join(COMPLETE), format!("{total}\n")) { eprintln!("[upscale] {pack}: {e}"); return 1; }
    0
}
/// the pack's completion marker (launcher setup::texpack_complete)
const COMPLETE: &str = "complete.txt";

#[cfg(test)]
mod estimate_tests {
    /// the launcher's ETA (bench a s per run + b s per padded texel over these units) against the N150's measured times
    /// (2026-12-01, 0.2.3 log: bench a 0.174039, b 0.0009322; a 512x128 texture 153994 ms, a 4x4 texture 548..573 ms)
    #[test]
    fn units_match_the_n150_times() {
        let (a, b) = (0.174039, 0.0009322);
        let pad = |n: usize| n + 2 * upscale::PAD;
        let (r, t) = super::units(pad(512), pad(128));
        assert_eq!((r, t), (10.0, 163_072.0));
        let est = a * r + b * t;
        assert!((est - 153.994).abs() / 153.994 < 0.02, "512x128: {est:.1} s vs 154.0 s measured");
        let (r, t) = super::units(pad(4), pad(4));
        let est = a * r + b * t;
        assert!((0.53..0.58).contains(&est), "4x4: {est:.3} s vs 0.55..0.57 s measured");
    }
}
