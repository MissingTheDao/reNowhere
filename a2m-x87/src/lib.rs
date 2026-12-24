//! a2m-x87: the x87 FPU's 80-bit values and operations for ports of x87 code (a2m-engine, 2026-12-07; reNowhere finding 19).
//!
//! An original program built for the x87 keeps intermediate results in 80-bit registers: a transcendental (fpatan, fcos,
//! fyl2x, f2xm1) always returns 64 mantissa bits, and the arithmetic after it rounds to the precision control of the
//! program's control word. A port that rounds every step to f64 rounds twice and differs in the last bit. This crate keeps
//! the values as [`X80`] (the register format, 10 bytes) and runs every operation under an explicit control word:
//!
//! - **x87 backend** (x86 / x86_64, the default there): each operation is one `asm!` block that saves the control word,
//!   loads the requested one, runs the instruction on 80-bit operands from memory, stores the 80-bit result (`fstp m80`,
//!   exact) and restores the control word. A chain of operations therefore equals the original instruction sequence bit
//!   for bit on the same hardware. MXCSR is not touched; all x87 registers are declared clobbered.
//! - **soft backend** (other targets, or the `soft` feature): the same API on f64, deterministic but NOT bit-exact.
//!   A fallback and a selectable mode, never the parity mode.
//!
//! The crate holds generic primitives only (the instruction set), no program's routines: a port composes its own sequences
//! (e.g. generated from the user's executable) from these operations.
//! The only `unsafe` code of a port's float path lives here; every function is safe to call.
//!
//! [`machine`] is the emulated machine state that translated helper routines run on (registers, flags, a stack region,
//! the x87 register stack, control word and condition codes); `tools/translate/x87gen.py` generates such routines from a
//! program's machine code (player-side output, never kept in a repo).
#![cfg_attr(not(any(target_arch = "x86", target_arch = "x86_64")), allow(dead_code))]

/// The x87 control word (precision control bits 8-9, rounding control bits 10-11, exception masks bits 0-5).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Cw(pub u16);
impl Cw {
    /// 53-bit precision, round to nearest, all exceptions masked (MSVC's default for 32-bit programs)
    pub const PC53: Cw = Cw(0x027f);
    /// 24-bit precision, round to nearest, all exceptions masked (Direct3D's default)
    pub const PC24: Cw = Cw(0x007f);
    /// 64-bit precision, round to nearest, all exceptions masked (the x87 reset value)
    pub const PC64: Cw = Cw(0x037f);
}

/// An x87 register value: 64-bit mantissa with explicit integer bit, 15-bit exponent, sign (little-endian, as `fstp m80`).
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
#[repr(C, align(16))]
pub struct X80 { b: [u8; 10] }

impl core::fmt::Debug for X80 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let se = u16::from_le_bytes([self.b[8], self.b[9]]);
        let m = u64::from_le_bytes(self.b[0..8].try_into().unwrap());
        write!(f, "X80({se:04x}:{m:016x} ~{})", self.to_f64_nearest())
    }
}

impl X80 {
    /// The raw 10 bytes (as `fstp m80` stores them).
    pub fn to_bytes(self) -> [u8; 10] { self.b }
    pub fn from_bytes(b: [u8; 10]) -> X80 { X80 { b } }
    /// The value as f64 under round-to-nearest (diagnostics; use [`X80::to_f64`] for the program's store).
    pub fn to_f64_nearest(self) -> f64 { self.to_f64(Cw::PC53) }
    /// The x87 compare (`fcom` / `fucom`, then the condition-code test) of two values, exact at 80 bits (the x87 never
    /// rounds an operand for a compare): `rel` 0 `<`, 1 `>`, 2 `<=`, 3 `>=`, 4 `==`, 5 `!=`; `unordered` is the result when
    /// either value is a NaN (or an unsupported encoding), which depends on how the original tests the condition codes.
    pub fn fcmp(self, other: X80, rel: u8, unordered: bool) -> bool {
        use core::cmp::Ordering::*;
        match machine::compare(self, other) {
            None => unordered,
            Some(o) => match rel { 0 => o == Less, 1 => o == Greater, 2 => o != Greater, 3 => o != Less, 4 => o == Equal, _ => o != Equal },
        }
    }
}

#[cfg(all(any(target_arch = "x86", target_arch = "x86_64"), not(feature = "soft")))]
mod hw;
#[cfg(all(any(target_arch = "x86", target_arch = "x86_64"), not(feature = "soft")))]
pub use hw::BACKEND;
#[cfg(not(all(any(target_arch = "x86", target_arch = "x86_64"), not(feature = "soft"))))]
mod soft;
#[cfg(not(all(any(target_arch = "x86", target_arch = "x86_64"), not(feature = "soft"))))]
pub use soft::BACKEND;

pub mod machine;

#[cfg(test)]
mod tests;
