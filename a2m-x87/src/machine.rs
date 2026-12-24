//! An emulated 32-bit x86 machine state for code translated instruction by instruction from x87 helper routines
//! (`tools/translate/x87gen.py` emits Rust over this module): the eight integer registers, the arithmetic flags, a
//! byte-addressed stack region, the x87 register stack (eight [`X80`] registers, TOP, empty tags), the control word and the
//! condition codes C0-C3. Every floating-point operation goes through the [`X80`] operations under the machine's control
//! word, so a translated routine computes what the original instruction sequence computes on the same hardware.
//!
//! The status word is kept as the x87 keeps it: C0-C3, TOP and the sticky exception flags (bits 0-5), set by every
//! operation from the hardware's own status word of that operation; `fnstsw`, `fnclex`, `fsave` / `frstor` see them.
//!
//! Not modelled (a translated routine that needs them stops with a panic naming the condition, never silently):
//! - x87 stack overflow / underflow (masked stack faults): `push` onto a full register and reads of an empty one panic;
//! - unmasked exceptions: an exception flag set while its mask bit in the control word is clear panics (the original
//!   would trap at its next x87 instruction);
//! - memory outside the stack region: the generator embeds constant data of the program at generation time and routes
//!   the program's own runtime data (declared per executable) through [`Env::read32`] / [`Env::write32`]; any other
//!   address panics.
//!
//! [`roles`] holds the one runtime-library hook a generated routine calls but does not translate: the user-overridable
//! `_matherr` of the Microsoft C runtime, with its documented default.
use crate::{Cw, X80};

pub const EAX: usize = 0;
pub const ECX: usize = 1;
pub const EDX: usize = 2;
pub const EBX: usize = 3;
pub const ESP: usize = 4;
pub const EBP: usize = 5;
pub const ESI: usize = 6;
pub const EDI: usize = 7;

/// The emulated stack region: [STACK_BASE, STACK_BASE + STACK_SIZE). ESP starts STACK_CALLER bytes below its top, so a
/// routine may read a little of its caller's frame (zero bytes).
pub const STACK_BASE: u32 = 0x7f00_0000;
pub const STACK_SIZE: u32 = 0x4000;
pub const STACK_CALLER: u32 = 0x100;
/// The return address an entry is called with; `ret` to it ends the translated routine.
pub const RET_SENTINEL: u32 = 0xfffe_fff0;

/// What a translated routine needs from the program around it.
pub trait Env {
    /// A dword of the program's runtime data (a region the executable's helper table declares: errno, flags, ...).
    fn read32(&mut self, addr: u32) -> u32;
    /// A dword written to the program's runtime data.
    fn write32(&mut self, addr: u32, _v: u32) { panic!("write to runtime data {addr:#x}: this Env keeps no writable data"); }
    /// The C runtime's `_matherr` hook (Microsoft: `int _matherr(struct _exception *except)`; the runtime calls it when a
    /// math function reports an error; a program may define its own to replace the result). The default is the
    /// runtime's own: returns 0 and changes nothing.
    fn matherr(&mut self, _e: &mut MathException) -> i32 { 0 }
    /// An import the helper table declares as a no-op for the result (e.g. a debug output), with its stack arguments.
    fn import(&mut self, _name: &str, _args: &[u32]) {}
    /// Called at the start of every translated block when the routines were generated with `--coverage`.
    fn block(&mut self, _addr: u32) {}
}

/// Microsoft's `struct _exception` as `_matherr` receives it (32-bit layout: type at 0, name at 4, arg1 at 8, arg2 at
/// 16, retval at 24). `type`: 1 _DOMAIN, 2 _SING, 3 _OVERFLOW, 4 _UNDERFLOW, 5 _TLOSS, 6 _PLOSS.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MathException { pub kind: i32, pub name: u32, pub arg1: f64, pub arg2: f64, pub retval: f64 }

/// A byte-granular read of `n` (<= 16) bytes of runtime data through [`Env::read32`] (dword-aligned reads).
pub fn env_read(env: &mut dyn Env, a: u32, n: u32) -> u128 {
    let mut v = 0u128;
    for k in 0..n { let b = a.wrapping_add(k); let d = env.read32(b & !3); v |= (((d >> (8 * (b & 3))) & 0xff) as u128) << (8 * k); }
    v
}
/// A byte-granular write of `n` (<= 16) bytes of runtime data (read-modify-write of the dwords it touches).
pub fn env_write(env: &mut dyn Env, a: u32, n: u32, v: u128) {
    for k in 0..n {
        let b = a.wrapping_add(k); let sh = 8 * (b & 3); let d = env.read32(b & !3);
        env.write32(b & !3, (d & !(0xff << sh)) | ((((v >> (8 * k)) & 0xff) as u32) << sh));
    }
}

/// An [`Env`] whose runtime data are listed dwords (unlisted reads panic; writes update or add).
#[derive(Clone, Debug, Default)]
pub struct Globals(pub Vec<(u32, u32)>);
impl Env for Globals {
    fn read32(&mut self, addr: u32) -> u32 {
        match self.0.iter().find(|g| g.0 == addr) { Some(g) => g.1, None => panic!("runtime data {addr:#x} has no value") }
    }
    fn write32(&mut self, addr: u32, v: u32) {
        match self.0.iter_mut().find(|g| g.0 == addr) { Some(g) => g.1 = v, None => self.0.push((addr, v)) }
    }
}

/// The machine state of a translated routine.
#[derive(Clone)]
pub struct X87Machine {
    /// EAX, ECX, EDX, EBX, ESP, EBP, ESI, EDI
    pub r: [u32; 8],
    pub cf: bool, pub pf: bool, pub af: bool, pub zf: bool, pub sf: bool, pub of: bool,
    st: [X80; 8],
    empty: [bool; 8],
    top: usize,
    /// the x87 control word
    pub cw: u16,
    pub c0: bool, pub c1: bool, pub c2: bool, pub c3: bool,
    /// the sticky exception flags of the status word (bits 0-5: IE DE ZE OE UE PE)
    pub exc: u16,
    mem: Vec<u8>,
}

#[inline] fn mask(bits: u32) -> u32 { if bits == 32 { u32::MAX } else { (1u32 << bits) - 1 } }

/// The class of an 80-bit value as the x87 sees it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Class { Zero, Denormal, Normal, Inf, Nan, Unsupported }
pub fn classify(x: X80) -> Class {
    let b = x.to_bytes(); let m = u64::from_le_bytes(b[0..8].try_into().unwrap()); let e = u16::from_le_bytes([b[8], b[9]]) & 0x7fff;
    let j = m >> 63 != 0;
    match e {
        0 => if m == 0 { Class::Zero } else { Class::Denormal },   // pseudo-denormals (J set) count as denormals
        0x7fff => if !j { Class::Unsupported } else if m << 1 == 0 { Class::Inf } else { Class::Nan },
        _ => if j { Class::Normal } else { Class::Unsupported },
    }
}
/// The exact order of two 80-bit values as `fcom` sees it: None for unordered (a NaN or an unsupported encoding).
pub fn compare(a: X80, b: X80) -> Option<core::cmp::Ordering> {
    use core::cmp::Ordering::*;
    let (ca, cb) = (classify(a), classify(b));
    if matches!(ca, Class::Nan | Class::Unsupported) || matches!(cb, Class::Nan | Class::Unsupported) { return None; }
    // a value as (sign, key) with key ordered by magnitude: (biased exponent with denormals at 1, mantissa)
    let key = |x: X80, c: Class| -> (bool, i32, u64) {
        let b = x.to_bytes(); let m = u64::from_le_bytes(b[0..8].try_into().unwrap()); let se = u16::from_le_bytes([b[8], b[9]]);
        let neg = se & 0x8000 != 0;
        match c {
            Class::Zero => (false, i32::MIN, 0),
            Class::Inf => (neg, i32::MAX, 0),
            Class::Denormal => { let lz = m.leading_zeros() as i32; (neg, 1 - lz, m << lz) }
            _ => (neg, (se & 0x7fff) as i32, m),
        }
    };
    let (na, ea, ma) = key(a, ca); let (nb, eb, mb) = key(b, cb);
    if ca == Class::Zero && cb == Class::Zero { return Some(Equal); }
    let mag = (ea, ma).cmp(&(eb, mb));
    let sa = if ca == Class::Zero { false } else { na }; let sb = if cb == Class::Zero { false } else { nb };
    Some(match (sa, sb) {
        (false, false) => if ca == Class::Zero && cb != Class::Zero { Less } else if cb == Class::Zero && ca != Class::Zero { Greater } else { mag },
        (true, true) => mag.reverse(),
        (false, true) => Greater,
        (true, false) => Less,
    })
}

impl X87Machine {
    /// A fresh machine: registers 0, ESP inside the stack region, the x87 stack empty (as after `fninit`), control word `cw`.
    pub fn new(cw: Cw) -> X87Machine {
        let mut r = [0u32; 8]; r[ESP] = STACK_BASE + STACK_SIZE - STACK_CALLER;
        X87Machine { r, cf: false, pf: false, af: false, zf: false, sf: false, of: false, st: [X80::zero(); 8], empty: [true; 8], top: 0,
            cw: cw.0, c0: false, c1: false, c2: false, c3: false, exc: 0, mem: vec![0u8; STACK_SIZE as usize] }
    }
    #[inline] pub fn cwv(&self) -> Cw { Cw(self.cw) }
    /// The control word the hardware operations run under: the machine's with every exception masked (an exception
    /// the machine's control word leaves unmasked panics in [`X87Machine::flags`] instead of trapping the process).
    #[inline] pub fn cwm(&self) -> Cw { Cw(self.cw | 0x3f) }

    // ---- memory (the stack region only) ----
    #[inline] fn off(&self, a: u32, n: u32) -> usize {
        let o = a.wrapping_sub(STACK_BASE);
        if o > STACK_SIZE - n { panic!("memory access at {a:#x} ({n} bytes) outside the emulated stack region"); }
        o as usize
    }
    pub fn rd8(&self, a: u32) -> u32 { self.mem[self.off(a, 1)] as u32 }
    pub fn rd16(&self, a: u32) -> u32 { let o = self.off(a, 2); u16::from_le_bytes([self.mem[o], self.mem[o + 1]]) as u32 }
    pub fn rd32(&self, a: u32) -> u32 { let o = self.off(a, 4); u32::from_le_bytes(self.mem[o..o + 4].try_into().unwrap()) }
    pub fn rd64(&self, a: u32) -> u64 { let o = self.off(a, 8); u64::from_le_bytes(self.mem[o..o + 8].try_into().unwrap()) }
    pub fn rd80(&self, a: u32) -> X80 { let o = self.off(a, 10); X80::from_bytes(self.mem[o..o + 10].try_into().unwrap()) }
    pub fn wr8(&mut self, a: u32, v: u32) { let o = self.off(a, 1); self.mem[o] = v as u8; }
    pub fn wr16(&mut self, a: u32, v: u32) { let o = self.off(a, 2); self.mem[o..o + 2].copy_from_slice(&(v as u16).to_le_bytes()); }
    pub fn wr32(&mut self, a: u32, v: u32) { let o = self.off(a, 4); self.mem[o..o + 4].copy_from_slice(&v.to_le_bytes()); }
    pub fn wr64(&mut self, a: u32, v: u64) { let o = self.off(a, 8); self.mem[o..o + 8].copy_from_slice(&v.to_le_bytes()); }
    pub fn wr80(&mut self, a: u32, v: X80) { let o = self.off(a, 10); self.mem[o..o + 10].copy_from_slice(&v.to_bytes()); }
    pub fn push32(&mut self, v: u32) { self.r[ESP] = self.r[ESP].wrapping_sub(4); let sp = self.r[ESP]; self.wr32(sp, v); }
    pub fn pop32(&mut self) -> u32 { let v = self.rd32(self.r[ESP]); self.r[ESP] = self.r[ESP].wrapping_add(4); v }

    // ---- partial registers ----
    pub fn get8(&self, reg: usize, high: bool) -> u32 { if high { (self.r[reg] >> 8) & 0xff } else { self.r[reg] & 0xff } }
    pub fn set8(&mut self, reg: usize, high: bool, v: u32) {
        if high { self.r[reg] = (self.r[reg] & !0xff00) | ((v & 0xff) << 8); } else { self.r[reg] = (self.r[reg] & !0xff) | (v & 0xff); }
    }
    pub fn set16(&mut self, reg: usize, v: u32) { self.r[reg] = (self.r[reg] & !0xffff) | (v & 0xffff); }

    // ---- integer flags (as the x86 sets them; AF only as far as sahf needs it) ----
    fn szp(&mut self, r: u32, bits: u32) {
        let r = r & mask(bits);
        self.zf = r == 0; self.sf = (r >> (bits - 1)) & 1 != 0; self.pf = (r as u8).count_ones() % 2 == 0;
    }
    pub fn add(&mut self, a: u32, b: u32, bits: u32) -> u32 {
        let m = mask(bits); let (a, b) = (a & m, b & m); let w = a as u64 + b as u64; let r = (w as u32) & m;
        self.cf = w > m as u64; self.of = ((a ^ r) & (b ^ r)) >> (bits - 1) & 1 != 0; self.af = (a ^ b ^ r) & 0x10 != 0;
        self.szp(r, bits); r
    }
    pub fn sub(&mut self, a: u32, b: u32, bits: u32) -> u32 {
        let m = mask(bits); let (a, b) = (a & m, b & m); let r = a.wrapping_sub(b) & m;
        self.cf = a < b; self.of = ((a ^ b) & (a ^ r)) >> (bits - 1) & 1 != 0; self.af = (a ^ b ^ r) & 0x10 != 0;
        self.szp(r, bits); r
    }
    pub fn adc(&mut self, a: u32, b: u32, bits: u32) -> u32 {
        let m = mask(bits); let (a, b) = (a & m, b & m); let w = a as u64 + b as u64 + self.cf as u64; let r = (w as u32) & m;
        self.cf = w > m as u64; self.of = ((a ^ r) & (b ^ r)) >> (bits - 1) & 1 != 0; self.af = (a ^ b ^ r) & 0x10 != 0;
        self.szp(r, bits); r
    }
    pub fn sbb(&mut self, a: u32, b: u32, bits: u32) -> u32 {
        let m = mask(bits); let (a, b) = (a & m, b & m); let c = self.cf as u64; let r = (a as u64).wrapping_sub(b as u64 + c) as u32 & m;
        self.cf = (a as u64) < b as u64 + c; self.of = ((a ^ b) & (a ^ r)) >> (bits - 1) & 1 != 0; self.af = (a ^ b ^ r) & 0x10 != 0;
        self.szp(r, bits); r
    }
    /// and / or / xor / test: CF = OF = 0
    pub fn logic(&mut self, r: u32, bits: u32) -> u32 { let r = r & mask(bits); self.cf = false; self.of = false; self.af = false; self.szp(r, bits); r }
    /// inc / dec keep CF
    pub fn inc(&mut self, a: u32, bits: u32) -> u32 { let cf = self.cf; let r = self.add(a, 1, bits); self.cf = cf; r }
    pub fn dec(&mut self, a: u32, bits: u32) -> u32 { let cf = self.cf; let r = self.sub(a, 1, bits); self.cf = cf; r }
    pub fn neg(&mut self, a: u32, bits: u32) -> u32 { let r = self.sub(0, a, bits); self.cf = a & mask(bits) != 0; r }
    pub fn shl(&mut self, a: u32, n: u32, bits: u32) -> u32 {
        let n = n & 31; let m = mask(bits); let a = a & m;
        if n == 0 { return a; }
        let r = if n >= bits { 0 } else { (a << n) & m };
        self.cf = if n <= bits { (a >> (bits - n)) & 1 != 0 } else { false };
        self.of = ((r >> (bits - 1)) & 1 != 0) != self.cf;
        self.szp(r, bits); r
    }
    pub fn shr(&mut self, a: u32, n: u32, bits: u32) -> u32 {
        let n = n & 31; let m = mask(bits); let a = a & m;
        if n == 0 { return a; }
        let r = if n >= bits { 0 } else { a >> n };
        self.cf = if n <= bits { (a >> (n - 1)) & 1 != 0 } else { false };
        self.of = (a >> (bits - 1)) & 1 != 0;
        self.szp(r, bits); r
    }
    pub fn sar(&mut self, a: u32, n: u32, bits: u32) -> u32 {
        let n = n & 31; let m = mask(bits); let a = a & m;
        if n == 0 { return a; }
        let sx = ((a << (32 - bits)) as i32) >> (32 - bits);   // sign-extended
        let r = ((sx >> n.min(31)) as u32) & m;
        self.cf = ((sx >> (n - 1).min(31)) & 1) != 0; self.of = false;
        self.szp(r, bits); r
    }
    /// shld dst, src, n (32-bit)
    pub fn shld(&mut self, d: u32, s: u32, n: u32) -> u32 {
        let n = n & 31;
        if n == 0 { return d; }
        let r = (d << n) | (s >> (32 - n));
        self.cf = (d >> (32 - n)) & 1 != 0; self.of = ((r ^ d) >> 31) & 1 != 0;
        self.szp(r, 32); r
    }
    /// shrd dst, src, n (32-bit)
    pub fn shrd(&mut self, d: u32, s: u32, n: u32) -> u32 {
        let n = n & 31;
        if n == 0 { return d; }
        let r = (d >> n) | (s << (32 - n));
        self.cf = (d >> (n - 1)) & 1 != 0; self.of = ((r ^ d) >> 31) & 1 != 0;
        self.szp(r, 32); r
    }
    /// sahf: SF, ZF, AF, PF, CF from AH
    pub fn sahf(&mut self) {
        let ah = (self.r[EAX] >> 8) & 0xff;
        self.cf = ah & 0x01 != 0; self.pf = ah & 0x04 != 0; self.af = ah & 0x10 != 0; self.zf = ah & 0x40 != 0; self.sf = ah & 0x80 != 0;
    }

    // ---- x87 register stack ----
    pub fn depth(&self) -> usize { self.empty.iter().filter(|e| !**e).count() }
    pub fn top(&self) -> usize { self.top }
    pub fn st(&self, i: usize) -> X80 {
        let p = (self.top + i) & 7;
        if self.empty[p] { panic!("x87 stack underflow: ST({i}) is empty (masked stack faults are not modelled)"); }
        self.st[p]
    }
    pub fn set_st(&mut self, i: usize, v: X80) {
        let p = (self.top + i) & 7;
        if self.empty[p] { panic!("x87 stack underflow: ST({i}) is empty (masked stack faults are not modelled)"); }
        self.st[p] = v;
    }
    pub fn push(&mut self, v: X80) {
        let p = (self.top + 7) & 7;
        if !self.empty[p] { panic!("x87 stack overflow (masked stack faults are not modelled)"); }
        self.top = p; self.st[p] = v; self.empty[p] = false; self.c1 = false;
    }
    pub fn pop(&mut self) -> X80 { let v = self.st(0); self.empty[self.top] = true; self.top = (self.top + 1) & 7; v }
    pub fn fxch(&mut self, i: usize) { let (a, b) = (self.st(0), self.st(i)); self.set_st(0, b); self.set_st(i, a); self.c1 = false; }
    /// The flags of one operation's status word: its exception flags join the sticky ones, C1 is the operation's
    /// (round-up indicator); an exception that the control word does not mask panics.
    pub fn flags(&mut self, sw: u16) {
        self.exc |= sw & 0x3f; self.c1 = sw & 0x200 != 0;
        let pending = self.exc & !self.cw & 0x3f;
        if pending != 0 { panic!("x87 exception {pending:#x} unmasked by the control word {:#06x} (not modelled)", self.cw); }
    }
    /// An operation's value, its status word taken in ([`X87Machine::flags`]).
    pub fn ar(&mut self, r: (X80, u16)) -> X80 { self.flags(r.1); r.0 }
    /// fld m64 / m32 / fild m32 (the value, the load's flags taken in)
    pub fn ld64(&mut self, bits: u64) -> X80 { let r = X80::from_f64_sw(f64::from_bits(bits)); self.ar(r) }
    pub fn ld32(&mut self, bits: u32) -> X80 { let r = X80::from_f32_sw(f32::from_bits(bits)); self.ar(r) }
    pub fn ldi32(&mut self, v: u32) -> X80 { let r = X80::from_i32_sw(v as i32); self.ar(r) }
    /// fst m64 / m32, fist m32 / m16 under the control word (the stored bits; the store's flags taken in)
    pub fn st64(&mut self, v: X80) -> u64 { let (d, sw) = v.to_f64_sw(self.cwm()); self.flags(sw); d.to_bits() }
    pub fn st32(&mut self, v: X80) -> u32 { let (d, sw) = v.to_f32_sw(self.cwm()); self.flags(sw); d.to_bits() }
    pub fn sti32(&mut self, v: X80) -> u32 { let (d, sw) = v.to_i32_sw(self.cwm()); self.flags(sw); d as u32 }
    pub fn sti16(&mut self, v: X80) -> u32 { let (d, sw) = v.to_i16_sw(self.cwm()); self.flags(sw); d as u16 as u32 }
    /// fcom a, b (an ordered compare: any NaN raises IE): C3 C2 C0 > 000, < 001, = 100, unordered 111; C1 = 0
    pub fn fcom(&mut self, a: X80, b: X80) { let sw = a.fcom_sw(b, false); self.cmp_sw(sw); }
    /// fucom a, b (only a signalling NaN raises IE)
    pub fn fucom(&mut self, a: X80, b: X80) { let sw = a.fcom_sw(b, true); self.cmp_sw(sw); }
    fn cmp_sw(&mut self, sw: u16) {
        self.c0 = sw & 0x100 != 0; self.c2 = sw & 0x400 != 0; self.c3 = sw & 0x4000 != 0;
        self.flags(sw);
    }
    /// fxam: C3 C2 C0 the class, C1 the sign
    pub fn fxam(&mut self) {
        let p = self.top;
        let (c3, c2, c0) = if self.empty[p] { (true, false, true) } else {
            match classify(self.st[p]) { Class::Unsupported => (false, false, false), Class::Nan => (false, false, true), Class::Normal => (false, true, false),
                Class::Inf => (false, true, true), Class::Zero => (true, false, false), Class::Denormal => (true, true, false) } };
        let b = self.st[p].to_bytes();
        self.c3 = c3; self.c2 = c2; self.c0 = c0; self.c1 = b[9] & 0x80 != 0;
    }
    /// fnstsw: the exception flags, ES and B (both set when a flag is unmasked: never, see [`X87Machine::flags`]),
    /// C0-C3 and TOP
    pub fn fnstsw(&self) -> u32 {
        let es = if self.exc & !self.cw & 0x3f != 0 { 0x8080 } else { 0 };
        self.exc as u32 | es | (self.c0 as u32) << 8 | (self.c1 as u32) << 9 | (self.c2 as u32) << 10 | (self.top as u32) << 11 | (self.c3 as u32) << 14
    }
    /// fnclex: the exception flags cleared
    pub fn fnclex(&mut self) { self.exc = 0; }
    fn tag(&self, p: usize) -> u32 {
        if self.empty[p] { return 3; }
        match classify(self.st[p]) { Class::Normal => 0, Class::Zero => 1, _ => 2 }
    }
    /// fsave / fnsave m108 (32-bit protected-mode layout), then the fninit state. Instruction and operand pointers are
    /// stored as 0 (not modelled).
    pub fn fsave(&mut self, a: u32) {
        self.wr32(a, self.cw as u32 | 0xffff_0000);
        self.wr32(a + 4, self.fnstsw() | 0xffff_0000);
        let tw = (0..8).fold(0u32, |t, p| t | self.tag(p) << (2 * p));
        self.wr32(a + 8, tw | 0xffff_0000);
        for k in 0..4 { self.wr32(a + 12 + 4 * k, 0); }
        for i in 0..8 { let p = (self.top + i) & 7; let v = self.st[p]; self.wr80(a + 28 + 10 * i as u32, v); }
        self.cw = 0x037f; self.c0 = false; self.c1 = false; self.c2 = false; self.c3 = false; self.exc = 0; self.top = 0; self.empty = [true; 8];
    }
    /// frstor m108
    pub fn frstor(&mut self, a: u32) {
        self.cw = self.rd16(a) as u16;
        let sw = self.rd16(a + 4);
        self.c0 = sw & 0x100 != 0; self.c1 = sw & 0x200 != 0; self.c2 = sw & 0x400 != 0; self.c3 = sw & 0x4000 != 0;
        self.exc = (sw & 0x3f) as u16;
        self.top = ((sw >> 11) & 7) as usize;
        let tw = self.rd16(a + 8);
        for i in 0..8 { let p = (self.top + i) & 7; self.st[p] = self.rd80(a + 28 + 10 * i as u32); }
        for p in 0..8 { self.empty[p] = (tw >> (2 * p)) & 3 == 3; }
    }
}

/// The runtime-library hooks translated code calls but does not translate. Each takes the machine at the call
/// instruction (the return address not pushed) and leaves it as a routine of that contract leaves it at its return.
pub mod roles {
    use super::*;

    /// The C runtime's `_matherr` hook at a cdecl call: `int _matherr(struct _exception *except)` with the pointer at
    /// [ESP]. Microsoft documents it as user-replaceable: the runtime's default returns 0 (report the error as usual)
    /// and leaves the record unchanged; a program's own version may change `retval` and return nonzero. The call goes
    /// to [`Env::matherr`] (default: the runtime's default); EAX = its result, `retval` written back; nothing else
    /// changes.
    pub fn matherr(m: &mut X87Machine, env: &mut dyn Env) {
        let p = m.rd32(m.r[ESP]);
        let mut e = MathException { kind: m.rd32(p) as i32, name: m.rd32(p + 4), arg1: f64::from_bits(m.rd64(p + 8)),
            arg2: f64::from_bits(m.rd64(p + 16)), retval: f64::from_bits(m.rd64(p + 24)) };
        let before = e;
        let r = env.matherr(&mut e);
        if e.retval.to_bits() != before.retval.to_bits() { m.wr64(p + 24, e.retval.to_bits()); }
        m.r[EAX] = r as u32;
    }
}
