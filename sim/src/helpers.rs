//! Host helpers for the generated code: the C library stand-ins (rand, sprintf with one argument) and the x87 site shims.
use crate::mem::Mem;

/// 0x450810 = rand() of the C library (MSVC LCG, state at 0x4ae610). C library, not game logic.
pub fn rand(mem: &mut Mem) -> u32 {
    let mut s = mem.u32(0x4ae610);
    s = s.wrapping_mul(0x343fd).wrapping_add(0x269ec3);
    mem.set_u32(0x4ae610, s);
    (s >> 0x10) & 0x7fff
}

/// x87 step of the text layout 0x44d100 (five sites; Ghidra shows only `__ftol()`): trunc(base + width * scale),
/// scale = the f32 at 0x4efb88. Exact in f64: the game only ever stores 1.0 or 1.5 there (asm 0x406389, 0x40d24d..
/// 0x40d2b5), so every intermediate is a multiple of 0.5 well inside 24 bits and the FPU precision setting does not
/// matter; __ftol (0x44fd40) truncates toward zero. Hand-written (6 lines), checked per site against the asm.
pub fn x87_add_scaled_trunc(mem: &Mem, base: i32, width: u32) -> i32 {
    let scale = f32::from_bits(mem.u32(0x4efb88)) as f64;
    (base as f64 + width as f64 * scale).trunc() as i32
}

/// 0x450420 = sprintf(dst, fmt, one int argument) of the C library (0x453400 = the formatter): only the
/// conversions the game's callers use with one argument (%d %i %u %x %X %c and %%; no width/flags). Writes the
/// string and its 0 terminator, returns the length. Hand-written (C library, not game logic), 20 lines.
pub fn c_sprintf1(mem: &mut Mem, dst: u32, fmt: u32, arg: i32) -> u32 {
    let mut out: Vec<u8> = Vec::new();
    let mut i = fmt;
    loop {
        let c = mem.u8(i); i += 1;
        if c == 0 { break; }
        if c != b'%' { out.push(c); continue; }
        let k = mem.u8(i); i += 1;
        match k {
            b'd' | b'i' => out.extend(arg.to_string().bytes()),
            b'u' => out.extend((arg as u32).to_string().bytes()),
            b'x' => out.extend(format!("{:x}", arg as u32).bytes()),
            b'X' => out.extend(format!("{:X}", arg as u32).bytes()),
            b'c' => out.push(arg as u8),
            b'%' => out.push(b'%'),
            other => panic!("c_sprintf1: unsupported conversion %{}", other as char),
        }
    }
    for (j, b) in out.iter().enumerate() { mem.set_u8(dst + j as u32, *b); }
    mem.set_u8(dst + out.len() as u32, 0);
    out.len() as u32
}

/// x87 site of 0x40ceb0 (camera; asm 0x40cfd3..0x40cfec, Ghidra shows only `__ftol()`): ftol(fsqrt(fild n)),
/// n = the 32-bit wrapped sum of two squares. A negative n gives NaN, which __ftol (fistp) turns into the integer
/// indefinite 0x80000000. f64 sqrt + truncation equals the x87 result at 53- or 64-bit precision control (the
/// process default; /OPENGL creates no Direct3D device); at 24-bit precision values near k^2 could round up:
/// TO CONFIRM by a per-call capture of 0x40ceb0. Hand-written (4 lines).
pub fn x87_sqrt_trunc(n: i32) -> i32 {
    if n < 0 { return i32::MIN; }
    (n as f64).sqrt().trunc() as i32
}

/// 0x44bef0's x87 site that stores i * 2^-12 to 0x467740 as f32 (fild, fmul f32 [0x45cc90] = 2^-12, fstp f32):
/// returns the f32 bits. Exact on every host for |i| < 2^24 (a power-of-two scale); the game's i is at most 0x1000.
/// Hand-written (2 lines).
pub fn f32_int_mul(i: i32, k_bits: u32) -> u32 {
    ((i as f64 * f32::from_bits(k_bits) as f64) as f32).to_bits()
}

/// 0x40fe90's portal bounding-box sites (asm 0x410c6a.., 0x410cf4.., 0x410d82.., 0x410e10..; Ghidra shows only
/// `__ftol()`): the minimum / maximum of four f32 corner values through the exe's fcomp/fnstsw branch tree.
/// min: `test ah,1` = C0 = a < b or unordered; max: `test ah,0x41` clear = a > b (ordered). Same tree for both:
/// a?b first, then the winner against c, then against d. Hand-written (8 lines), checked against the asm.
pub fn x87_min4(a: f64, b: f64, c: f64, d: f64) -> f64 {
    let lt = |x: f64, y: f64| !(x >= y);
    let pick = |x: f64, y: f64| if lt(x, y) { x } else { y };
    if lt(a, b) { if lt(a, c) { pick(a, d) } else { pick(c, d) } } else if lt(b, c) { pick(b, d) } else { pick(c, d) }
}
pub fn x87_max4(a: f64, b: f64, c: f64, d: f64) -> f64 {
    let pick = |x: f64, y: f64| if x > y { x } else { y };
    if a > b { if a > c { pick(a, d) } else { pick(c, d) } } else if b > c { pick(b, d) } else { pick(c, d) }
}

/// x87 FPATAN (`fpatan(st1, st0)` in the decompile = atan(st1 / st0) with the quadrant) for 0x4079e0; the exe runs
/// at 53-bit precision, so f64::atan2 is the candidate; not guaranteed bit-exact to the x87 result: the per-call proof
/// decides (hand-written, 2026-11-18).
pub fn fpatan(y: f64, x: f64) -> f64 { y.atan2(x) }
