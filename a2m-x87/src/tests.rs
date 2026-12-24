use super::*;
// values the x87 gives by definition (exact operations), backend-independent where the soft backend is exact too
#[test]
fn conversions_exact() {
    for &x in &[0.0, -0.0, 1.0, -2.5, 1e300, 5e-324, 0.1, f64::MAX] {
        assert_eq!(X80::from_f64(x).to_f64(Cw::PC53).to_bits(), x.to_bits(), "{x}");
    }
    assert_eq!(X80::from_i32(-7).to_f64(Cw::PC53), -7.0);
    assert_eq!(X80::from_f64(2.5).to_i32(Cw::PC53), 2);   // round to nearest even
    assert_eq!(X80::from_f64(3.5).to_i32(Cw::PC53), 4);
}
#[test]
fn arithmetic_order() {
    let (a, b) = (X80::from_f64(10.0), X80::from_f64(4.0));
    assert_eq!(a.sub(b, Cw::PC53).to_f64(Cw::PC53), 6.0);
    assert_eq!(a.div(b, Cw::PC53).to_f64(Cw::PC53), 2.5);
    assert_eq!(X80::fpatan(X80::one(), X80::one(), Cw::PC53).to_f64(Cw::PC53), core::f64::consts::FRAC_PI_4);
    assert_eq!(X80::fyl2x(X80::from_f64(3.0), X80::from_f64(8.0), Cw::PC53).to_f64(Cw::PC53), 9.0);
    assert_eq!(X80::from_f64(1.5).fscale(X80::from_f64(3.7), Cw::PC53).to_f64(Cw::PC53), 12.0);
}
#[cfg(all(any(target_arch = "x86", target_arch = "x86_64"), not(feature = "soft")))]
#[test]
fn x87_keeps_64_bits_until_the_store() {
    // 1/3 at 64-bit precision differs from 1/3 at 53 bits in the extra bits; the store to f64 rounds them once
    let t = X80::one().div(X80::from_f64(3.0), Cw::PC64);
    let d = X80::one().div(X80::from_f64(3.0), Cw::PC53);
    assert_ne!(t, d);
    assert_eq!(d.to_f64(Cw::PC53), 1.0 / 3.0);
    // fldpi carries 64 mantissa bits: rounding it gives f64 pi
    assert_eq!(X80::pi().to_f64(Cw::PC53), core::f64::consts::PI);
    assert_ne!(X80::pi(), X80::from_f64(core::f64::consts::PI));
    // the control word is restored around every operation
    let mut cw = 0u16; unsafe { core::arch::asm!("fnstcw word ptr [{p}]", p = in(reg) &mut cw as *mut u16, options(nostack)); }
    let _ = X80::one().sqrt(Cw(0x0c7f));
    let mut cw2 = 0u16; unsafe { core::arch::asm!("fnstcw word ptr [{p}]", p = in(reg) &mut cw2 as *mut u16, options(nostack)); }
    assert_eq!(cw, cw2);
}

// ---- the emulated machine (machine.rs) ----
use crate::machine::{self, roles, X87Machine, EAX, ESP};
fn f(x: f64) -> X80 { X80::from_f64(x) }

/// The x87 register-form arithmetic encodings as the hardware runs them (Intel SDM; x87gen decodes these bytes, not
/// objdump's mnemonics): ST1 = 10, ST0 = 4 before the instruction; returns (ST0, ST1) after it (ST1 None when popped).
#[cfg(all(any(target_arch = "x86", target_arch = "x86_64"), not(feature = "soft")))]
fn run_enc(op: u8, modrm: u8) -> (f64, Option<f64>) {
    let (a, b) = (10f64, 4f64); let mut o0 = 0f64; let mut o1 = f64::NAN;
    macro_rules! enc { ($bytes:literal, $pop:expr) => {{
        if $pop {
            unsafe { core::arch::asm!("fninit", "fld qword ptr [{a}]", "fld qword ptr [{b}]", $bytes, "fstp qword ptr [{o0}]",
                a = in(reg) &a, b = in(reg) &b, o0 = in(reg) &mut o0,
                out("st(0)") _, out("st(1)") _, out("st(2)") _, out("st(3)") _, out("st(4)") _, out("st(5)") _, out("st(6)") _, out("st(7)") _); }
            None
        } else {
            unsafe { core::arch::asm!("fninit", "fld qword ptr [{a}]", "fld qword ptr [{b}]", $bytes, "fstp qword ptr [{o0}]", "fstp qword ptr [{o1}]",
                a = in(reg) &a, b = in(reg) &b, o0 = in(reg) &mut o0, o1 = in(reg) &mut o1,
                out("st(0)") _, out("st(1)") _, out("st(2)") _, out("st(3)") _, out("st(4)") _, out("st(5)") _, out("st(6)") _, out("st(7)") _); }
            Some(o1)
        }
    }}; }
    let s1 = match (op, modrm) {
        (0xd8, 0xe1) => enc!(".byte 0xd8, 0xe1", false), (0xd8, 0xe9) => enc!(".byte 0xd8, 0xe9", false),
        (0xd8, 0xf1) => enc!(".byte 0xd8, 0xf1", false), (0xd8, 0xf9) => enc!(".byte 0xd8, 0xf9", false),
        (0xdc, 0xe1) => enc!(".byte 0xdc, 0xe1", false), (0xdc, 0xe9) => enc!(".byte 0xdc, 0xe9", false),
        (0xdc, 0xf1) => enc!(".byte 0xdc, 0xf1", false), (0xdc, 0xf9) => enc!(".byte 0xdc, 0xf9", false),
        (0xde, 0xe1) => enc!(".byte 0xde, 0xe1", true), (0xde, 0xe9) => enc!(".byte 0xde, 0xe9", true),
        (0xde, 0xf1) => enc!(".byte 0xde, 0xf1", true), (0xde, 0xf9) => enc!(".byte 0xde, 0xf9", true),
        _ => unreachable!(),
    };
    (o0, s1)
}
#[cfg(all(any(target_arch = "x86", target_arch = "x86_64"), not(feature = "soft")))]
#[test]
fn fsub_fsubr_fdiv_fdivr_operand_order() {
    // the table x87gen implements: D8 /4../7: ST0 = ST0-STi, STi-ST0, ST0/STi, STi/ST0;
    // DC/DE E0+i, E8+i, F0+i, F8+i: STi = ST0-STi, STi-ST0, ST0/STi, STi/ST0 (DE pops)
    assert_eq!(run_enc(0xd8, 0xe1), (4.0 - 10.0, Some(10.0)));
    assert_eq!(run_enc(0xd8, 0xe9), (10.0 - 4.0, Some(10.0)));
    assert_eq!(run_enc(0xd8, 0xf1), (4.0 / 10.0, Some(10.0)));
    assert_eq!(run_enc(0xd8, 0xf9), (10.0 / 4.0, Some(10.0)));
    assert_eq!(run_enc(0xdc, 0xe1), (4.0, Some(4.0 - 10.0)));
    assert_eq!(run_enc(0xdc, 0xe9), (4.0, Some(10.0 - 4.0)));
    assert_eq!(run_enc(0xdc, 0xf1), (4.0, Some(4.0 / 10.0)));
    assert_eq!(run_enc(0xdc, 0xf9), (4.0, Some(10.0 / 4.0)));
    assert_eq!(run_enc(0xde, 0xe1), (4.0 - 10.0, None));
    assert_eq!(run_enc(0xde, 0xe9), (10.0 - 4.0, None));
    assert_eq!(run_enc(0xde, 0xf1), (4.0 / 10.0, None));
    assert_eq!(run_enc(0xde, 0xf9), (10.0 / 4.0, None));
    // the machine composition x87gen emits for DE E9 (fsubp st(1), st): ST1 = ST1 - ST0, pop
    let mut m = X87Machine::new(Cw::PC53);
    m.push(f(10.0)); m.push(f(4.0));
    let v = m.st(1).sub(m.st(0), m.cwv()); m.set_st(1, v); m.pop();
    assert_eq!(m.st(0).to_f64(Cw::PC53), 6.0);
    assert_eq!(m.depth(), 1);
}

#[test]
fn fcom_fnstsw_sahf_jcc() {
    let nan = X80::from_bytes([0, 0, 0, 0, 0, 0, 0, 0xc0, 0xff, 0x7f]);
    // (a, b, a > b, a < b, a == b, unordered)
    let cases = [(f(2.0), f(1.0), true, false, false, false), (f(1.0), f(2.0), false, true, false, false),
                 (f(-0.0), f(0.0), false, false, true, false), (nan, f(1.0), false, false, false, true),
                 (f(5e-324), f(0.0), true, false, false, false), (f(-1e300), f(-1e299), false, true, false, false)];
    for (a, b, gt, lt, eq, un) in cases {
        let mut m = X87Machine::new(Cw::PC53);
        m.fcom(a, b);
        let sw = m.fnstsw(); m.set16(EAX, sw); m.sahf();
        assert_eq!(m.zf, eq || un, "{a:?} {b:?}"); assert_eq!(m.cf, lt || un); assert_eq!(m.pf, un);
        // ja / jae / jb / jbe after fcom a, b; sahf
        assert_eq!(!m.cf && !m.zf, gt); assert_eq!(!m.cf, gt || eq); assert_eq!(m.cf, lt || un); assert_eq!(m.cf || m.zf, !gt);
        // test ah, 0x41 / 0x01 / 0x40 forms
        let ah = (m.r[EAX] >> 8) & 0xff;
        assert_eq!(ah & 0x41 == 0, gt); assert_eq!(ah & 0x01 != 0, lt || un); assert_eq!(ah & 0x40 != 0, eq || un);
    }
}
#[cfg(all(any(target_arch = "x86", target_arch = "x86_64"), not(feature = "soft")))]
#[test]
fn fcom_matches_the_hardware() {
    let vals = [f(1.0), f(-1.0), f(0.0), f(-0.0), f(5e-324), f(f64::INFINITY), f(f64::NEG_INFINITY), X80::pi(), f(core::f64::consts::PI),
                X80::from_bytes([1, 0, 0, 0, 0, 0, 0, 0x80, 0xff, 0x7f]), X80::from_bytes([0, 0, 0, 0, 0, 0, 0, 0x40, 0x00, 0x00]),
                X80::from_bytes([0, 0, 0, 0, 0, 0, 0, 0x80, 0x00, 0x00]), X80::from_bytes([0, 0, 0, 0, 0, 0, 0, 0x00, 0x01, 0x40])];
    for a in vals { for b in vals {
        let mut sw = 0u16;
        unsafe { core::arch::asm!("fninit", "fld tbyte ptr [{b}]", "fld tbyte ptr [{a}]", "fucompp", "fnstsw word ptr [{sw}]",
            a = in(reg) &a, b = in(reg) &b, sw = in(reg) &mut sw,
            out("st(0)") _, out("st(1)") _, out("st(2)") _, out("st(3)") _, out("st(4)") _, out("st(5)") _, out("st(6)") _, out("st(7)") _); }
        let mut m = X87Machine::new(Cw::PC53); m.fcom(a, b);
        assert_eq!(m.fnstsw() & 0x4500, sw as u32 & 0x4500, "{a:?} {b:?}");
    } }
}
#[cfg(all(any(target_arch = "x86", target_arch = "x86_64"), not(feature = "soft")))]
#[test]
fn fstp_m64_rounds_per_control_word() {
    // 1 + 2^-60 and -(1 + 2^-60): 64-bit mantissas between two doubles
    let p = X80::from_bytes([0x08, 0, 0, 0, 0, 0, 0, 0x80, 0xff, 0x3f]);
    let n = X80::from_bytes([0x08, 0, 0, 0, 0, 0, 0, 0x80, 0xff, 0xbf]);
    let up = 1.0 + f64::EPSILON;
    for (cw, pv, nv) in [(0x027f, 1.0, -1.0), (0x067f, 1.0, -up), (0x0a7f, up, -1.0), (0x0e7f, 1.0, -1.0)] {
        let mut m = X87Machine::new(Cw(cw));
        m.push(p); m.push(n);
        let sp = m.r[ESP] - 16;
        let v = m.st(0).to_f64(m.cwv()).to_bits(); m.wr64(sp, v); m.pop();
        let v = m.st(0).to_f64(m.cwv()).to_bits(); m.wr64(sp + 8, v); m.pop();
        assert_eq!(f64::from_bits(m.rd64(sp)), nv, "cw {cw:#x}"); assert_eq!(f64::from_bits(m.rd64(sp + 8)), pv, "cw {cw:#x}");
    }
    // ties to even at nearest: 1 + 2^-53 rounds to 1, 1 + 3*2^-53 to 1 + 2^-51
    let t = X80::from_bytes([0, 0x04, 0, 0, 0, 0, 0, 0x80, 0xff, 0x3f]);
    assert_eq!(t.to_f64(Cw::PC53), 1.0);
    let t3 = X80::from_bytes([0, 0x0c, 0, 0, 0, 0, 0, 0x80, 0xff, 0x3f]);
    assert_eq!(t3.to_f64(Cw::PC53), 1.0 + 2.0 * f64::EPSILON);
}
#[test]
fn integer_flags() {
    let mut m = X87Machine::new(Cw::PC53);
    m.sub(0x3ff0_0000, 0x7ff0_0000, 32); assert!(m.cf && !m.zf && m.sf && !m.of);
    m.sub(0x27f, 0x27f, 16); assert!(m.zf && !m.cf);
    m.sub(0x8000_0000, 1, 32); assert!(m.of && !m.cf && !m.sf);
    m.logic(0x80 & 0x01, 8); assert!(m.zf && !m.cf && !m.of);
    let r = m.shld(0x7ff8_1234, 0xc000_0000, 11); assert_eq!(r, 0xc091_a600); assert!(m.cf);
    m.cf = true; let r = m.inc(0xff, 8); assert_eq!(r, 0); assert!(m.zf && m.cf && !m.of);
    let r = m.shr(0x81, 7, 8); assert_eq!(r, 1); assert!(!m.cf);
    m.set8(machine::ECX, true, 0x80); assert_eq!(m.r[machine::ECX], 0x8000); assert_eq!(m.get8(machine::ECX, true), 0x80);
}
#[test]
fn x87_stack_and_fsave_frstor() {
    let mut m = X87Machine::new(Cw::PC53);
    m.push(f(1.0)); m.push(f(2.0)); m.push(f(3.0));
    m.fxch(2); assert_eq!(m.st(0).to_f64(Cw::PC53), 1.0); assert_eq!(m.st(2).to_f64(Cw::PC53), 3.0);
    m.c3 = true;
    let a = m.r[ESP] - 200;
    m.fsave(a);
    assert_eq!(m.depth(), 0); assert_eq!(m.cw, 0x037f); assert!(!m.c3);
    m.frstor(a);
    assert_eq!(m.depth(), 3); assert_eq!(m.cw, 0x027f); assert!(m.c3);
    assert_eq!(m.st(0).to_f64(Cw::PC53), 1.0); assert_eq!(m.st(1).to_f64(Cw::PC53), 2.0); assert_eq!(m.st(2).to_f64(Cw::PC53), 3.0);
}
#[test]
#[should_panic(expected = "stack underflow")]
fn empty_register_read_panics() { let m = X87Machine::new(Cw::PC53); m.st(0); }
#[test]
fn matherr_role_default_and_override() {
    // struct _exception at p: type, name, arg1, arg2, retval (Microsoft's documented layout)
    let mut m = X87Machine::new(Cw::PC53);
    let p = m.r[ESP] - 64; m.r[ESP] = p - 16;
    m.wr32(p, 1); m.wr32(p + 4, 0x1234); m.wr64(p + 8, 2f64.to_bits()); m.wr64(p + 16, 0); m.wr64(p + 24, f64::NAN.to_bits());
    m.wr32(m.r[ESP], p); m.r[machine::ECX] = 7;
    let mut g = machine::Globals::default();
    roles::matherr(&mut m, &mut g);   // the runtime's default: 0, nothing changed
    assert_eq!(m.r[EAX], 0); assert_eq!(m.rd64(p + 24), f64::NAN.to_bits()); assert_eq!(m.r[machine::ECX], 7);
    struct Mine;
    impl machine::Env for Mine {
        fn read32(&mut self, _a: u32) -> u32 { 0 }
        fn matherr(&mut self, e: &mut machine::MathException) -> i32 { assert_eq!((e.kind, e.name, e.arg1), (1, 0x1234, 2.0)); e.retval = 0.5; 1 }
    }
    roles::matherr(&mut m, &mut Mine);
    assert_eq!(m.r[EAX], 1); assert_eq!(f64::from_bits(m.rd64(p + 24)), 0.5);
}
#[test]
fn runtime_data_bytes_through_env() {
    let mut g = machine::Globals(vec![(0x1000, 0x4433_2211), (0x1004, 0x8877_6655)]);
    assert_eq!(machine::env_read(&mut g, 0x1002, 4), 0x6655_4433);
    machine::env_write(&mut g, 0x1003, 2, 0xbbaa);
    assert_eq!(g.0, vec![(0x1000, 0xaa33_2211), (0x1004, 0x8877_66bb)]);
}
#[test]
fn adc_sbb() {
    let mut m = X87Machine::new(Cw::PC53);
    m.cf = true; assert_eq!(m.sbb(5, 5, 32), u32::MAX); assert!(m.cf);
    m.cf = true; assert_eq!(m.sbb(0, 0, 32), u32::MAX); assert!(m.cf);   // sbb eax, eax after a carry: -1
    m.cf = false; assert_eq!(m.sbb(0, 0, 32), 0); assert!(!m.cf && m.zf);
    m.cf = true; assert_eq!(m.adc(0xff, 0, 8), 0); assert!(m.cf && m.zf);
}
#[cfg(all(any(target_arch = "x86", target_arch = "x86_64"), not(feature = "soft")))]
#[test]
fn sticky_exception_flags_follow_the_hardware() {
    let mut m = X87Machine::new(Cw::PC53);
    // 1 / 0: ZE; fld m64 of a denormal: DE; sqrt(-1): IE; fst m64 of 1e4000: OE PE; 1/10: PE with C1 (rounded up)
    let r = X80::one().div_sw(X80::zero(), m.cwv()); m.ar(r); assert_eq!(m.exc, 0x04);
    m.ld64(5e-324f64.to_bits()); assert_eq!(m.exc, 0x06);
    let r = f(-1.0).sqrt_sw(m.cwv()); m.ar(r); assert_eq!(m.exc, 0x07);
    m.fnclex(); assert_eq!(m.fnstsw() & 0x3f, 0);
    let big = X80::from_bytes([0, 0, 0, 0, 0, 0, 0, 0x80, 0x00, 0x7f]);
    assert_eq!(f64::from_bits(m.st64(big)), f64::INFINITY); assert_eq!(m.exc, 0x28);
    m.fnclex(); let r = X80::one().div_sw(f(10.0), m.cwv()); m.ar(r); assert_eq!(m.exc, 0x20); assert!(m.c1);   // 1/10 rounds up at 53 bits
    // fcom: a QNaN raises IE, fucom does not
    m.fnclex(); m.fucom(f(f64::NAN), f(1.0)); assert_eq!(m.exc, 0); m.fcom(f(f64::NAN), f(1.0)); assert_eq!(m.exc, 0x01);
    // fnstsw carries the flags; fsave / frstor keep them, fsave clears them (fninit)
    assert_eq!(m.fnstsw() & 0xff, 0x01);
    let a = m.r[ESP] - 200; m.fsave(a); assert_eq!(m.exc, 0); m.frstor(a); assert_eq!(m.exc, 0x01);
}
#[cfg(all(any(target_arch = "x86", target_arch = "x86_64"), not(feature = "soft")))]
#[test]
#[should_panic(expected = "unmasked")]
fn unmasked_exception_panics() {
    let mut m = X87Machine::new(Cw(0x027b));   // ZE unmasked
    let r = X80::one().div_sw(X80::zero(), m.cwm()); m.ar(r);
}
#[test]
fn fcmp_exact_at_80_bits() {
    // values that differ only below the 53rd mantissa bit compare unequal (the x87 compares the registers exactly)
    let one = X80::one();
    let mut b = one.to_bytes(); b[0] = 1;   // 1 + 2^-63
    let up = X80::from_bytes(b);
    assert!(one.fcmp(up, 0, false) && !one.fcmp(up, 4, true) && one.fcmp(up, 5, false) && up.fcmp(one, 1, false));
    assert_eq!(up.to_f64(Cw::PC53), 1.0);   // equal after rounding, unequal as registers
    let (m2, p3) = (X80::from_f64(-2.0), X80::from_f64(3.0));
    for (rel, want) in [(0u8, true), (1, false), (2, true), (3, false), (4, false), (5, true)] { assert_eq!(m2.fcmp(p3, rel, false), want, "rel {rel}"); }
    assert!(X80::from_f64(0.0).fcmp(X80::from_f64(-0.0), 4, false));
    let nan = X80::from_f64(f64::NAN);
    for rel in 0..6u8 { assert!(nan.fcmp(one, rel, true) && !one.fcmp(nan, rel, false)); }
}
#[test]
fn to_i64_rounding_control() {
    let chop = Cw(Cw::PC53.0 | 0x0c00);
    assert_eq!(X80::from_f64(-2.75).to_i64(chop), -2);
    assert_eq!(X80::from_f64(2.5).to_i64(Cw::PC53), 2);
    assert_eq!(X80::from_f64(1e19).to_i64(chop), i64::MIN);
    // 3 - 2^-62 (64-bit mantissa): truncates to 2 at 80 bits, to 3 after a rounding to f64 first
    let mut b = X80::from_f64(3.0).to_bytes(); let m = u64::from_le_bytes(b[0..8].try_into().unwrap()) - 1; b[0..8].copy_from_slice(&m.to_le_bytes());
    #[cfg(all(any(target_arch = "x86", target_arch = "x86_64"), not(feature = "soft")))]
    assert_eq!(X80::from_bytes(b).to_i64(chop), 2);
}
