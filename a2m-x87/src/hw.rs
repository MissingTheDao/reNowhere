//! The x87 backend: every operation is one `asm!` block on 80-bit memory operands under an explicit control word.
//! Operand order is spelled out with the non-popping `op st, st(1)` forms where Intel and AT&T syntax disagree.
use super::{Cw, X80};
use core::arch::asm;

/// The backend in use (for provenance lines): "x87".
pub const BACKEND: &str = "x87";

const Z: X80 = X80 { b: [0; 10] };

/// One block: save CW, load `cw`, load the operands (second first, so the first is ST0), run `$ins`, store ST0 as m80,
/// pop what is left, restore CW.
macro_rules! op1 {
    ($(#[$m:meta])* $name:ident, $ins:literal) => {
        $(#[$m])*
        pub fn $name(self, cw: Cw) -> X80 {
            let mut o = Z; let mut old = 0u16;
            unsafe { asm!(
                "fnstcw word ptr [{old}]", "fldcw word ptr [{cw}]",
                "fld tbyte ptr [{a}]",
                $ins,
                "fstp tbyte ptr [{o}]",
                "fldcw word ptr [{old}]",
                old = in(reg) &mut old as *mut u16, cw = in(reg) &cw.0 as *const u16,
                a = in(reg) &self as *const X80, o = in(reg) &mut o as *mut X80,
                out("st(0)") _, out("st(1)") _, out("st(2)") _, out("st(3)") _, out("st(4)") _, out("st(5)") _, out("st(6)") _, out("st(7)") _,
                options(nostack)); }
            o
        }
    };
}
/// ST0 = self, ST1 = other; `$ins` leaves the result in ST0 and one value below it (or pops it itself: `$pops`).
macro_rules! op2 {
    ($(#[$m:meta])* $name:ident, $ins:literal, $tail:literal) => {
        $(#[$m])*
        pub fn $name(self, other: X80, cw: Cw) -> X80 {
            let mut o = Z; let mut old = 0u16;
            unsafe { asm!(
                "fnstcw word ptr [{old}]", "fldcw word ptr [{cw}]",
                "fld tbyte ptr [{b}]", "fld tbyte ptr [{a}]",
                $ins,
                "fstp tbyte ptr [{o}]",
                $tail,
                "fldcw word ptr [{old}]",
                old = in(reg) &mut old as *mut u16, cw = in(reg) &cw.0 as *const u16,
                a = in(reg) &self as *const X80, b = in(reg) &other as *const X80, o = in(reg) &mut o as *mut X80,
                out("st(0)") _, out("st(1)") _, out("st(2)") _, out("st(3)") _, out("st(4)") _, out("st(5)") _, out("st(6)") _, out("st(7)") _,
                options(nostack)); }
            o
        }
    };
}
macro_rules! konst {
    ($(#[$m:meta])* $name:ident, $ins:literal) => {
        $(#[$m])*
        pub fn $name() -> X80 {
            let mut o = Z;
            unsafe { asm!($ins, "fstp tbyte ptr [{o}]", o = in(reg) &mut o as *mut X80,
                out("st(0)") _, out("st(1)") _, out("st(2)") _, out("st(3)") _, out("st(4)") _, out("st(5)") _, out("st(6)") _, out("st(7)") _,
                options(nostack)); }
            o
        }
    };
}

impl X80 {
    /// fld m64 (exact)
    pub fn from_f64(x: f64) -> X80 {
        let mut o = Z;
        unsafe { asm!("fld qword ptr [{a}]", "fstp tbyte ptr [{o}]", a = in(reg) &x as *const f64, o = in(reg) &mut o as *mut X80,
            out("st(0)") _, out("st(1)") _, out("st(2)") _, out("st(3)") _, out("st(4)") _, out("st(5)") _, out("st(6)") _, out("st(7)") _,
            options(nostack)); }
        o
    }
    /// fld m32 (exact)
    pub fn from_f32(x: f32) -> X80 {
        let mut o = Z;
        unsafe { asm!("fld dword ptr [{a}]", "fstp tbyte ptr [{o}]", a = in(reg) &x as *const f32, o = in(reg) &mut o as *mut X80,
            out("st(0)") _, out("st(1)") _, out("st(2)") _, out("st(3)") _, out("st(4)") _, out("st(5)") _, out("st(6)") _, out("st(7)") _,
            options(nostack)); }
        o
    }
    /// fild m32 (exact)
    pub fn from_i32(x: i32) -> X80 {
        let mut o = Z;
        unsafe { asm!("fild dword ptr [{a}]", "fstp tbyte ptr [{o}]", a = in(reg) &x as *const i32, o = in(reg) &mut o as *mut X80,
            out("st(0)") _, out("st(1)") _, out("st(2)") _, out("st(3)") _, out("st(4)") _, out("st(5)") _, out("st(6)") _, out("st(7)") _,
            options(nostack)); }
        o
    }
    /// fstp m64 under `cw` (rounding control; precision control does not apply to stores)
    pub fn to_f64(self, cw: Cw) -> f64 {
        let mut o = 0f64; let mut old = 0u16;
        unsafe { asm!("fnstcw word ptr [{old}]", "fldcw word ptr [{cw}]", "fld tbyte ptr [{a}]", "fstp qword ptr [{o}]", "fldcw word ptr [{old}]",
            old = in(reg) &mut old as *mut u16, cw = in(reg) &cw.0 as *const u16, a = in(reg) &self as *const X80, o = in(reg) &mut o as *mut f64,
            out("st(0)") _, out("st(1)") _, out("st(2)") _, out("st(3)") _, out("st(4)") _, out("st(5)") _, out("st(6)") _, out("st(7)") _,
            options(nostack)); }
        o
    }
    /// fstp m32 under `cw`
    pub fn to_f32(self, cw: Cw) -> f32 {
        let mut o = 0f32; let mut old = 0u16;
        unsafe { asm!("fnstcw word ptr [{old}]", "fldcw word ptr [{cw}]", "fld tbyte ptr [{a}]", "fstp dword ptr [{o}]", "fldcw word ptr [{old}]",
            old = in(reg) &mut old as *mut u16, cw = in(reg) &cw.0 as *const u16, a = in(reg) &self as *const X80, o = in(reg) &mut o as *mut f32,
            out("st(0)") _, out("st(1)") _, out("st(2)") _, out("st(3)") _, out("st(4)") _, out("st(5)") _, out("st(6)") _, out("st(7)") _,
            options(nostack)); }
        o
    }
    /// fistp m32 under `cw` (rounding control); out of range gives the integer indefinite 0x80000000, as the x87
    pub fn to_i32(self, cw: Cw) -> i32 {
        let mut o = 0i32; let mut old = 0u16;
        unsafe { asm!("fnstcw word ptr [{old}]", "fldcw word ptr [{cw}]", "fld tbyte ptr [{a}]", "fistp dword ptr [{o}]", "fldcw word ptr [{old}]",
            old = in(reg) &mut old as *mut u16, cw = in(reg) &cw.0 as *const u16, a = in(reg) &self as *const X80, o = in(reg) &mut o as *mut i32,
            out("st(0)") _, out("st(1)") _, out("st(2)") _, out("st(3)") _, out("st(4)") _, out("st(5)") _, out("st(6)") _, out("st(7)") _,
            options(nostack)); }
        o
    }

    /// fistp m64 under `cw` (rounding control); out of range gives the integer indefinite 0x8000000000000000, as the x87
    pub fn to_i64(self, cw: Cw) -> i64 {
        let mut o = 0i64; let mut old = 0u16;
        unsafe { asm!("fnstcw word ptr [{old}]", "fldcw word ptr [{cw}]", "fld tbyte ptr [{a}]", "fistp qword ptr [{o}]", "fldcw word ptr [{old}]",
            old = in(reg) &mut old as *mut u16, cw = in(reg) &cw.0 as *const u16, a = in(reg) &self as *const X80, o = in(reg) &mut o as *mut i64,
            out("st(0)") _, out("st(1)") _, out("st(2)") _, out("st(3)") _, out("st(4)") _, out("st(5)") _, out("st(6)") _, out("st(7)") _,
            options(nostack)); }
        o
    }

    op2!(/// self + other (fadd, rounded to the precision control)
         add, "fadd st, st(1)", "fstp st(0)");
    op2!(/// self - other (fsub st, st(1): ST0 = ST0 - ST1)
         sub, "fsub st, st(1)", "fstp st(0)");
    op2!(/// self * other
         mul, "fmul st, st(1)", "fstp st(0)");
    op2!(/// self / other (fdiv st, st(1): ST0 = ST0 / ST1)
         div, "fdiv st, st(1)", "fstp st(0)");
    op2!(/// fscale: self * 2^trunc(other)
         fscale, "fscale", "fstp st(0)");
    op2!(/// fprem: the partial remainder of self / other (one instruction; the caller loops while C2 is set, see fprem_full)
         fprem1_once, "fprem", "fstp st(0)");
    op1!(/// fsqrt (rounded to the precision control)
         sqrt, "fsqrt");
    op1!(/// fcos (64-bit result; precision control does not apply)
         fcos, "fcos");
    op1!(/// fsin (64-bit result)
         fsin, "fsin");
    op1!(/// f2xm1: 2^self - 1 for |self| <= 1 (64-bit result)
         f2xm1, "f2xm1");
    op1!(/// frndint under the rounding control
         frndint, "frndint");
    op1!(/// fabs
         fabs, "fabs");
    op1!(/// fchs
         fchs, "fchs");

    /// fpatan: atan(y / x) with the quadrant of (x, y): ST1 = y, ST0 = x (64-bit result)
    pub fn fpatan(y: X80, x: X80, cw: Cw) -> X80 { X80::fpatan_raw(x, y, cw) }
    op2!(fpatan_raw, "fpatan", "nop");
    /// fyl2x: y * log2(x): ST1 = y, ST0 = x (64-bit result)
    pub fn fyl2x(y: X80, x: X80, cw: Cw) -> X80 { X80::fyl2x_raw(x, y, cw) }
    op2!(fyl2x_raw, "fyl2x", "nop");

    konst!(/// fld1
           one, "fld1");
    konst!(/// fldz
           zero, "fldz");
    konst!(/// fldpi (the x87's 64-bit pi)
           pi, "fldpi");
    konst!(/// fldl2e
           l2e, "fldl2e");
    konst!(/// fldl2t
           l2t, "fldl2t");
    konst!(/// fldlg2
           lg2, "fldlg2");
    konst!(/// fldln2
           ln2, "fldln2");
}

// ---- the same operations with the x87 status word (for the emulated machine, which keeps the sticky exception flags
// and C1 of the original): each block clears the flags after loading the control word and stores the status word
// straight after the instruction. Loads of m80 operands raise nothing, so the flags are those of the instruction. ----
macro_rules! op1s {
    ($(#[$m:meta])* $name:ident, $ins:literal) => {
        $(#[$m])*
        pub fn $name(self, cw: Cw) -> (X80, u16) {
            let mut o = Z; let mut old = 0u16; let mut sw = 0u16;
            unsafe { asm!(
                "fnstcw word ptr [{old}]", "fldcw word ptr [{cw}]",
                "fld tbyte ptr [{a}]", "fnclex",
                $ins,
                "fnstsw word ptr [{sw}]",
                "fstp tbyte ptr [{o}]",
                "fldcw word ptr [{old}]",
                old = in(reg) &mut old as *mut u16, cw = in(reg) &cw.0 as *const u16, sw = in(reg) &mut sw as *mut u16,
                a = in(reg) &self as *const X80, o = in(reg) &mut o as *mut X80,
                out("st(0)") _, out("st(1)") _, out("st(2)") _, out("st(3)") _, out("st(4)") _, out("st(5)") _, out("st(6)") _, out("st(7)") _,
                options(nostack)); }
            (o, sw)
        }
    };
}
macro_rules! op2s {
    ($(#[$m:meta])* $name:ident, $ins:literal, $tail:literal) => {
        $(#[$m])*
        pub fn $name(self, other: X80, cw: Cw) -> (X80, u16) {
            let mut o = Z; let mut old = 0u16; let mut sw = 0u16;
            unsafe { asm!(
                "fnstcw word ptr [{old}]", "fldcw word ptr [{cw}]",
                "fld tbyte ptr [{b}]", "fld tbyte ptr [{a}]", "fnclex",
                $ins,
                "fnstsw word ptr [{sw}]",
                "fstp tbyte ptr [{o}]",
                $tail,
                "fldcw word ptr [{old}]",
                old = in(reg) &mut old as *mut u16, cw = in(reg) &cw.0 as *const u16, sw = in(reg) &mut sw as *mut u16,
                a = in(reg) &self as *const X80, b = in(reg) &other as *const X80, o = in(reg) &mut o as *mut X80,
                out("st(0)") _, out("st(1)") _, out("st(2)") _, out("st(3)") _, out("st(4)") _, out("st(5)") _, out("st(6)") _, out("st(7)") _,
                options(nostack)); }
            (o, sw)
        }
    };
}
/// a load from memory (`$ins` loads `{a}`): the value and the status word of the load
macro_rules! lds {
    ($(#[$m:meta])* $name:ident, $t:ty, $ins:literal) => {
        $(#[$m])*
        pub fn $name(x: $t) -> (X80, u16) {
            let mut o = Z; let mut sw = 0u16;
            unsafe { asm!("fnclex", $ins, "fnstsw word ptr [{sw}]", "fstp tbyte ptr [{o}]",
                a = in(reg) &x as *const $t, o = in(reg) &mut o as *mut X80, sw = in(reg) &mut sw as *mut u16,
                out("st(0)") _, out("st(1)") _, out("st(2)") _, out("st(3)") _, out("st(4)") _, out("st(5)") _, out("st(6)") _, out("st(7)") _,
                options(nostack)); }
            (o, sw)
        }
    };
}
/// a store to memory under `cw` (`$ins` stores ST0 to `{o}` and pops): the stored value and the status word of the store
macro_rules! sts {
    ($(#[$m:meta])* $name:ident, $t:ty, $z:expr, $ins:literal) => {
        $(#[$m])*
        pub fn $name(self, cw: Cw) -> ($t, u16) {
            let mut o: $t = $z; let mut old = 0u16; let mut sw = 0u16;
            unsafe { asm!("fnstcw word ptr [{old}]", "fldcw word ptr [{cw}]", "fld tbyte ptr [{a}]", "fnclex", $ins,
                "fnstsw word ptr [{sw}]", "fldcw word ptr [{old}]",
                old = in(reg) &mut old as *mut u16, cw = in(reg) &cw.0 as *const u16, a = in(reg) &self as *const X80,
                o = in(reg) &mut o as *mut $t, sw = in(reg) &mut sw as *mut u16,
                out("st(0)") _, out("st(1)") _, out("st(2)") _, out("st(3)") _, out("st(4)") _, out("st(5)") _, out("st(6)") _, out("st(7)") _,
                options(nostack)); }
            (o, sw)
        }
    };
}

impl X80 {
    lds!(/// fld m64 with its status word (IE for a signalling NaN, DE for a denormal)
         from_f64_sw, f64, "fld qword ptr [{a}]");
    lds!(/// fld m32 with its status word
         from_f32_sw, f32, "fld dword ptr [{a}]");
    lds!(/// fild m32 with its status word
         from_i32_sw, i32, "fild dword ptr [{a}]");
    sts!(/// fstp m64 under `cw` with its status word (IE, OE, UE, PE; C1 the rounding direction)
         to_f64_sw, f64, 0f64, "fstp qword ptr [{o}]");
    sts!(/// fstp m32 under `cw` with its status word
         to_f32_sw, f32, 0f32, "fstp dword ptr [{o}]");
    sts!(/// fistp m32 under `cw` with its status word
         to_i32_sw, i32, 0i32, "fistp dword ptr [{o}]");
    sts!(/// fistp m16 under `cw` with its status word
         to_i16_sw, i16, 0i16, "fistp word ptr [{o}]");
    op2s!(/// [`X80::add`] with the status word
          add_sw, "fadd st, st(1)", "fstp st(0)");
    op2s!(/// [`X80::sub`] with the status word
          sub_sw, "fsub st, st(1)", "fstp st(0)");
    op2s!(/// [`X80::mul`] with the status word
          mul_sw, "fmul st, st(1)", "fstp st(0)");
    op2s!(/// [`X80::div`] with the status word
          div_sw, "fdiv st, st(1)", "fstp st(0)");
    op2s!(/// [`X80::fscale`] with the status word
          fscale_sw, "fscale", "fstp st(0)");
    op2s!(/// one fprem with the status word (C2 set: incomplete; C0 C3 C1 the low quotient bits)
          fprem_sw, "fprem", "fstp st(0)");
    op2s!(/// one fprem1 with the status word
          fprem1_sw, "fprem1", "fstp st(0)");
    op1s!(/// [`X80::sqrt`] with the status word
          sqrt_sw, "fsqrt");
    op1s!(/// [`X80::fcos`] with the status word
          fcos_sw, "fcos");
    op1s!(/// [`X80::fsin`] with the status word
          fsin_sw, "fsin");
    op1s!(/// [`X80::f2xm1`] with the status word
          f2xm1_sw, "f2xm1");
    op1s!(/// [`X80::frndint`] with the status word
          frndint_sw, "frndint");
    op1s!(/// [`X80::fabs`] with the status word
          fabs_sw, "fabs");
    op1s!(/// [`X80::fchs`] with the status word
          fchs_sw, "fchs");
    /// [`X80::fpatan`] with the status word (ST1 = y, ST0 = x)
    pub fn fpatan_sw(y: X80, x: X80, cw: Cw) -> (X80, u16) { X80::fpatan_raw_sw(x, y, cw) }
    op2s!(fpatan_raw_sw, "fpatan", "nop");
    /// [`X80::fyl2x`] with the status word (ST1 = y, ST0 = x)
    pub fn fyl2x_sw(y: X80, x: X80, cw: Cw) -> (X80, u16) { X80::fyl2x_raw_sw(x, y, cw) }
    op2s!(fyl2x_raw_sw, "fyl2x", "nop");

    /// fcom (ordered: `unordered` false, any NaN raises IE) or fucom (`unordered` true: only a signalling NaN raises IE)
    /// of ST0 = self with `other`: the status word (C0 C2 C3, C1 = 0, the flags)
    pub fn fcom_sw(self, other: X80, unordered: bool) -> u16 {
        let mut sw = 0u16;
        if unordered {
            unsafe { asm!("fld tbyte ptr [{b}]", "fld tbyte ptr [{a}]", "fnclex", "fucompp", "fnstsw word ptr [{sw}]",
                a = in(reg) &self as *const X80, b = in(reg) &other as *const X80, sw = in(reg) &mut sw as *mut u16,
                out("st(0)") _, out("st(1)") _, out("st(2)") _, out("st(3)") _, out("st(4)") _, out("st(5)") _, out("st(6)") _, out("st(7)") _,
                options(nostack)); }
        } else {
            unsafe { asm!("fld tbyte ptr [{b}]", "fld tbyte ptr [{a}]", "fnclex", "fcompp", "fnstsw word ptr [{sw}]",
                a = in(reg) &self as *const X80, b = in(reg) &other as *const X80, sw = in(reg) &mut sw as *mut u16,
                out("st(0)") _, out("st(1)") _, out("st(2)") _, out("st(3)") _, out("st(4)") _, out("st(5)") _, out("st(6)") _, out("st(7)") _,
                options(nostack)); }
        }
        sw
    }
}
