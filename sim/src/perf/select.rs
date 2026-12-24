// The hand-written replacements of generated functions (0.4.0 performance rewrites; release/0.4.0-PERF-MECHANISM.md).
// Included at the end of the generated sim/src/gen/mod.rs: an explicit `pub use` here shadows that function's glob
// re-export there, so every caller (crate::gen::f_X, sim::gen::f_X, byaddr) reaches the replacement. One line per
// replaced function, in address order:
//   #[cfg(not(feature = "gen-only"))] pub use crate::perf::f_00411350::f_00411350;
