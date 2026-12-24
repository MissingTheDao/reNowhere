# Render-only c2rs call entries (module 4, hand-written, Advisor 2026-11-23): callees of 0x422a40's non-GL branch
# KNOWN WRONG behind these panics (findings 20 and the x87-stack sweep, 2026-12-07; stsweep/TABLE.md, local): before the
# non-GL software-palette branch is ever enabled, fix first: 0x425590 (brightness LUT: a constant kept on the x87 stack across
# __ftol becomes 0 after the first pass; reference patch dec5/fixed/00425590 prepared), 0x426e90 (channels 0 and 1 of the
# colour blends become 0), 0x427dd0 (green/blue box accumulators become 0; also its divisor: the original rounds it to f32,
# the port divides by the u32 as f64), 0x428f80 (the median-cut split term Q kept at ST1 becomes 0); and 0x425b50's
# palette-mode handlers 0x426010 / 0x426120 / 0x426370 / 0x4265a0 are not generated (the host dispatch panics if called).
# Reached only with the command-line switches /PAL, /pal, /PAL:<name> or /? (0x408f70 sets 0x4b1ce0), never via the launcher.
# (file loading and CRT). The port runs the OpenGL back end only (0x4ac094 bit 2), so these are never reached: a call
# panics loudly instead of loading files into the render crate (file loading is the module-2 loader's job).
{
 '00424840': ('{{ panic!("0x424840: 0x422a40 non-GL branch, not reached in GL mode") }}', [], None),
 '00425590': ('{{ panic!("0x425590: 0x422a40 non-GL branch, not reached in GL mode") }}', [], None),
 '0044fc30': ('{{ panic!("0x44fc30 (malloc): 0x422a40 non-GL branch, not reached in GL mode"); #[allow(unreachable_code)] 0u32 }}', [], 'uint'),
 '0044fd70': ('{{ panic!("0x44fd70 (free): 0x422a40 non-GL branch, not reached in GL mode") }}', [], None),
 '_strstr': ('out.str_str(mem, {0}, {1})', ['uint', 'uint'], 'uint'),   # (2026-11-24) 0x422050's GL vendor / renderer checks: glGetString now returns the host's strings
}
