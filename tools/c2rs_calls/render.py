# Render-only c2rs call entries (module 4, hand-written, Advisor 2026-11-23): callees of 0x422a40's non-GL branch
# (file loading and CRT). The port runs the OpenGL back end only (0x4ac094 bit 2), so these are never reached: a call
# panics loudly instead of loading files into the render crate (file loading is the module-2 loader's job).
{
 '00424840': ('{{ panic!("0x424840: 0x422a40 non-GL branch, not reached in GL mode") }}', [], None),
 '00425590': ('{{ panic!("0x425590: 0x422a40 non-GL branch, not reached in GL mode") }}', [], None),
 '0044fc30': ('{{ panic!("0x44fc30 (malloc): 0x422a40 non-GL branch, not reached in GL mode"); #[allow(unreachable_code)] 0u32 }}', [], 'uint'),
 '0044fd70': ('{{ panic!("0x44fd70 (free): 0x422a40 non-GL branch, not reached in GL mode") }}', [], None),
 '_strstr': ('out.str_str(mem, {0}, {1})', ['uint', 'uint'], 'uint'),   # (2026-11-24) 0x422050's GL vendor / renderer checks: glGetString now returns the host's strings
}
