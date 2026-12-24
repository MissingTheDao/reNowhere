// The hand-written replacements of the generated render and loader functions (gen_render.rs, gen_loader.rs; 0.4.0
// performance rewrites, release/0.4.0-PERF-MECHANISM.md). Included in lib.rs's `mod gen` after the glob re-export of
// the generated functions: an explicit `pub use` here shadows the generated one for every caller. One line per
// replaced function, in address order:
//   #[cfg(not(feature = "gen-only"))] pub use crate::perf::f_004124b0::f_004124b0;
#[cfg(not(feature = "gen-only"))] pub use crate::perf::f_004124b0::f_004124b0;
