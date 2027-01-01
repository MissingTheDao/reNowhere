//! Two calculations that need the 80-bit numbers of the processors of 1999. Everything else in floating point can be done with 64 bits, because
//! the game tells the processor to round every sum and product to that; but cosine and arc tangent come back in full. With the usual settings no
//! level of a texture depends on it (`what_eighty_bits_decide` in the tests of the render crate); the numbers between do.
use a2m_x87::{Cw, X80};

/// How the game has set the processor: products are rounded to 64-bit numbers, the nearest one.
const ROUNDING: Cw = Cw(0x027f);

/// cos(a) * factor / cos(b)
pub fn ratio_of_cosines(a: f64, factor: f64, b: f64) -> f64 {
    let cosine = |angle: f64| X80::from_f64(angle).fcos(ROUNDING);
    cosine(a).mul(X80::from_f64(factor), ROUNDING).div(cosine(b), ROUNDING).to_f64(ROUNDING)
}

/// The angle with this cosine, times a factor
pub fn arc_cosine(cosine: f64, factor: f64) -> f64 {
    let sine = ((1.0 + cosine) * (1.0 - cosine)).sqrt();
    X80::fpatan(X80::from_f64(sine), X80::from_f64(cosine), ROUNDING).mul(X80::from_f64(factor), ROUNDING).to_f64(ROUNDING)
}
