//! The software backend: the same API computed on f64 (deterministic on one platform's libm, NOT bit-exact with the x87:
//! every operation rounds to 53 bits). A fallback for non-x86 targets and a selectable mode; never the parity mode.
use super::{Cw, X80};

/// The backend in use (for provenance lines): "soft".
pub const BACKEND: &str = "soft";

fn enc(x: f64) -> X80 {
    // f64 -> the 80-bit register format (exact)
    let b = x.to_bits(); let s = (b >> 63) as u16; let e = ((b >> 52) & 0x7ff) as i32; let f = b & ((1u64 << 52) - 1);
    let (se, m) = if e == 0 && f == 0 { (s << 15, 0u64) }
        else if e == 0x7ff { ((s << 15) | 0x7fff, if f == 0 { 1u64 << 63 } else { (1u64 << 63) | (1u64 << 62) | (f << 11) }) }
        else if e == 0 { let lz = f.leading_zeros() - 11; (((s << 15) as i32 | (16383 - 1022 - lz as i32)) as u16, f << (11 + lz)) }
        else { ((s << 15) | (e - 1023 + 16383) as u16, (1u64 << 63) | (f << 11)) };
    let mut o = [0u8; 10]; o[0..8].copy_from_slice(&m.to_le_bytes()); o[8..10].copy_from_slice(&se.to_le_bytes());
    X80::from_bytes(o)
}
fn dec(x: X80) -> f64 {
    // the 80-bit value -> f64, round to nearest even (exponents past f64's range saturate to inf / flush to 0)
    let b = x.to_bytes(); let m = u64::from_le_bytes(b[0..8].try_into().unwrap()); let se = u16::from_le_bytes([b[8], b[9]]);
    let s = if se & 0x8000 != 0 { -1.0 } else { 1.0 }; let e = (se & 0x7fff) as i32;
    if e == 0x7fff { return if m << 1 == 0 { s * f64::INFINITY } else { f64::NAN }; }
    if m == 0 { return s * 0.0; }
    // m * 2^(e - 16383 - 63): split so the conversion rounds once (u64 -> f64 rounds to nearest even)
    // scaled in two exact power-of-two steps so the result underflows (or overflows) only at the last one
    let mf = m as f64; let k = e - 16383 - 63; let k1 = k.clamp(-1000, 1000);
    s * (mf * 2f64.powi(k1)) * 2f64.powi((k - k1).clamp(-1100, 1100))
}
impl X80 {
    pub fn from_f64(x: f64) -> X80 { enc(x) }
    pub fn from_f32(x: f32) -> X80 { enc(x as f64) }
    pub fn from_i32(x: i32) -> X80 { enc(x as f64) }
    pub fn to_f64(self, _cw: Cw) -> f64 { dec(self) }
    pub fn to_f32(self, _cw: Cw) -> f32 { dec(self) as f32 }
    pub fn to_i32(self, _cw: Cw) -> i32 { let v = dec(self).round_ties_even(); if v.is_nan() || v >= 2147483648.0 || v < -2147483648.0 { i32::MIN } else { v as i32 } }
    pub fn to_i64(self, cw: Cw) -> i64 { let x = dec(self); let v = if cw.0 & 0x0c00 == 0x0c00 { x.trunc() } else { x.round_ties_even() }; if v.is_nan() || v >= 9.223372036854775807e18 || v < -9.223372036854775808e18 { i64::MIN } else { v as i64 } }
    pub fn add(self, o: X80, _cw: Cw) -> X80 { enc(dec(self) + dec(o)) }
    pub fn sub(self, o: X80, _cw: Cw) -> X80 { enc(dec(self) - dec(o)) }
    pub fn mul(self, o: X80, _cw: Cw) -> X80 { enc(dec(self) * dec(o)) }
    pub fn div(self, o: X80, _cw: Cw) -> X80 { enc(dec(self) / dec(o)) }
    pub fn fscale(self, o: X80, _cw: Cw) -> X80 { enc(dec(self) * 2f64.powi(dec(o).trunc() as i32)) }
    pub fn fprem1_once(self, o: X80, _cw: Cw) -> X80 { enc(dec(self) % dec(o)) }
    pub fn sqrt(self, _cw: Cw) -> X80 { enc(dec(self).sqrt()) }
    pub fn fcos(self, _cw: Cw) -> X80 { enc(dec(self).cos()) }
    pub fn fsin(self, _cw: Cw) -> X80 { enc(dec(self).sin()) }
    pub fn f2xm1(self, _cw: Cw) -> X80 { enc(dec(self).exp2() - 1.0) }
    pub fn frndint(self, _cw: Cw) -> X80 { enc(dec(self).round_ties_even()) }
    pub fn fabs(self, _cw: Cw) -> X80 { enc(dec(self).abs()) }
    pub fn fchs(self, _cw: Cw) -> X80 { enc(-dec(self)) }
    pub fn fpatan(y: X80, x: X80, _cw: Cw) -> X80 { enc(dec(y).atan2(dec(x))) }
    pub fn fyl2x(y: X80, x: X80, _cw: Cw) -> X80 { enc(dec(y) * dec(x).log2()) }
    pub fn one() -> X80 { enc(1.0) }
    pub fn zero() -> X80 { enc(0.0) }
    pub fn pi() -> X80 { enc(core::f64::consts::PI) }
    pub fn l2e() -> X80 { enc(core::f64::consts::LOG2_E) }
    pub fn l2t() -> X80 { enc(core::f64::consts::LOG2_10) }
    pub fn lg2() -> X80 { enc(core::f64::consts::LOG10_2) }
    pub fn ln2() -> X80 { enc(core::f64::consts::LN_2) }
}

// the status-word variants: no exception flags in software (status 0), the values as above
impl X80 {
    pub fn from_f64_sw(x: f64) -> (X80, u16) { (enc(x), 0) }
    pub fn from_f32_sw(x: f32) -> (X80, u16) { (enc(x as f64), 0) }
    pub fn from_i32_sw(x: i32) -> (X80, u16) { (enc(x as f64), 0) }
    pub fn to_f64_sw(self, cw: Cw) -> (f64, u16) { (self.to_f64(cw), 0) }
    pub fn to_f32_sw(self, cw: Cw) -> (f32, u16) { (self.to_f32(cw), 0) }
    pub fn to_i32_sw(self, cw: Cw) -> (i32, u16) { (self.to_i32(cw), 0) }
    pub fn to_i16_sw(self, cw: Cw) -> (i16, u16) { let v = self.to_i32(cw); (if v as i16 as i32 == v { v as i16 } else { i16::MIN }, 0) }
    pub fn add_sw(self, o: X80, cw: Cw) -> (X80, u16) { (self.add(o, cw), 0) }
    pub fn sub_sw(self, o: X80, cw: Cw) -> (X80, u16) { (self.sub(o, cw), 0) }
    pub fn mul_sw(self, o: X80, cw: Cw) -> (X80, u16) { (self.mul(o, cw), 0) }
    pub fn div_sw(self, o: X80, cw: Cw) -> (X80, u16) { (self.div(o, cw), 0) }
    pub fn fscale_sw(self, o: X80, cw: Cw) -> (X80, u16) { (self.fscale(o, cw), 0) }
    pub fn fprem_sw(self, o: X80, cw: Cw) -> (X80, u16) { (self.fprem1_once(o, cw), 0) }
    pub fn fprem1_sw(self, o: X80, _cw: Cw) -> (X80, u16) { (enc(dec(self) - (dec(self) / dec(o)).round_ties_even() * dec(o)), 0) }
    pub fn sqrt_sw(self, cw: Cw) -> (X80, u16) { (self.sqrt(cw), 0) }
    pub fn fcos_sw(self, cw: Cw) -> (X80, u16) { (self.fcos(cw), 0) }
    pub fn fsin_sw(self, cw: Cw) -> (X80, u16) { (self.fsin(cw), 0) }
    pub fn f2xm1_sw(self, cw: Cw) -> (X80, u16) { (self.f2xm1(cw), 0) }
    pub fn frndint_sw(self, cw: Cw) -> (X80, u16) { (self.frndint(cw), 0) }
    pub fn fabs_sw(self, cw: Cw) -> (X80, u16) { (self.fabs(cw), 0) }
    pub fn fchs_sw(self, cw: Cw) -> (X80, u16) { (self.fchs(cw), 0) }
    pub fn fpatan_sw(y: X80, x: X80, cw: Cw) -> (X80, u16) { (X80::fpatan(y, x, cw), 0) }
    pub fn fyl2x_sw(y: X80, x: X80, cw: Cw) -> (X80, u16) { (X80::fyl2x(y, x, cw), 0) }
    pub fn fcom_sw(self, o: X80, _unordered: bool) -> u16 {
        use core::cmp::Ordering::*;
        match crate::machine::compare(self, o) { Some(Greater) => 0, Some(Less) => 0x100, Some(Equal) => 0x4000, None => 0x4500 }
    }
}
