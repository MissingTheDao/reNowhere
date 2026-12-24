//! Hand-written, readable replacements of the generated render and loader functions (gen_render.rs, gen_loader.rs).
//! The rules are the sim crate's (sim/src/perf/mod.rs): the same signature, the same host-visible protocol, every
//! game-memory write mirrored, selected by one line in perf/select.rs, the original reachable as
//! `crate::gen::generated::f_<addr>`, switched back by the feature `gen-only` or `PERFORIG` (`sim::perf_orig!`).

pub mod f_004124b0;
pub mod ot;

#[cfg(test)]
mod tests {
    /// advisor condition (a): no generated file names a generated function by its own module path (fns::f_X,
    /// generated::f_X), which would bypass a replacement; the same check as tools/gen_game.py no_bypass(). Skips the
    /// generated files a tree without generated code lacks.
    #[test]
    fn no_call_bypasses_the_selection() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
        let mut files: Vec<std::path::PathBuf> = ["sim/src/gen/script.rs", "sim/src/gen/mod.rs", "render/src/gen_render.rs",
            "render/src/gen_loader.rs", "render/src/byaddr.rs", "sim/examples/common/byaddr.rs", "render/examples/rbyaddr.rs"]
            .iter().map(|p| root.join(p)).collect();
        if let Ok(d) = std::fs::read_dir(root.join("sim/src/gen/fns")) { files.extend(d.flatten().map(|e| e.path())); }
        let mut bad = Vec::new();
        for f in files.iter().filter(|f| f.is_file()) {
            for (n, line) in std::fs::read_to_string(f).unwrap_or_default().lines().enumerate() {
                if line.starts_with("pub use fns::") || line.starts_with("pub mod ") { continue; }
                for pre in ["fns::f_", "generated::f_"] {
                    if let Some(i) = line.find(pre) {
                        let hex = &line[i + pre.len()..];
                        let word_start = i == 0 || !line.as_bytes()[i - 1].is_ascii_alphanumeric() && line.as_bytes()[i - 1] != b'_';
                        if word_start && hex.len() >= 8 && hex[..8].bytes().all(|b| b.is_ascii_hexdigit()) { bad.push(format!("{}:{}", f.display(), n + 1)); }
                    }
                }
            }
        }
        assert!(bad.is_empty(), "calls past the replacement selection: {bad:?}");
    }
}
