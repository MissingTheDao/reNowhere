//! Effect volume, pan and pitch laws of the original (Q10, model-drafted; review fixes: module wrapper removed, f64 pitch).
/// (v - 127) * 3000 >> 7 with i32 arithmetic (v may be outside 0..=127; no clamping here).
pub fn level_to_millibels(v: i32) -> i32 {
    let val = (v - 127) * 3000;
    // Arithmetic right shift
    val >> 7
}

/// 10^(mb / 2000) as f32 (mb = 0 -> 1.0; mb <= -10000 -> 0.0).
pub fn millibels_to_gain(mb: i32) -> f32 {
    if mb <= -10000 {
        return 0.0;
    }
    let exponent = mb as f32 / 2000.0;
    10.0_f32.powf(exponent)
}

/// (44100.0 * 2^(n / 12)) truncated to u32.
pub fn semitones_to_rate(n: i32) -> u32 {
    let rate = 44100.0 * 2.0_f64.powf(n as f64 / 12.0); // review fix: f64 (f32 can truncate 1 Hz low)
    rate as u32
}

/// DirectSound pan -> (left gain, right gain): pan < 0: left 1, right = millibels_to_gain(pan); pan > 0: left =
/// millibels_to_gain(-pan), right 1; clamp pan to -10000..=10000.
pub fn pan_to_gains(pan: i32) -> (f32, f32) {
    let clamped_pan = pan.max(-10000).min(10000);
    if clamped_pan < 0 {
        (1.0, millibels_to_gain(clamped_pan))
    } else if clamped_pan > 0 {
        (millibels_to_gain(-clamped_pan), 1.0)
    } else {
        (1.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_level_to_millibels_127() {
        assert_eq!(level_to_millibels(127), 0);
    }

    #[test]
    fn test_level_to_millibels_0() {
        // (-127 * 3000) = -381000 >> 7 = -2976.56 -> floor -2977
        assert_eq!(level_to_millibels(0), -2977);
    }

    #[test]
    fn test_level_to_millibels_103() {
        // (-24 * 3000) = -72000 >> 7 = -562.5 -> floor -563
        assert_eq!(level_to_millibels(103), -563);
    }

    #[test]
    fn test_millibels_to_gain_zero() {
        assert_eq!(millibels_to_gain(0), 1.0);
    }

    #[test]
    fn test_millibels_to_gain_negative() {
        // 10^(-2000/2000) = 10^-1 = 0.1
        let gain = millibels_to_gain(-2000);
        assert!((gain - 0.1).abs() < 1e-6);
    }

    #[test]
    fn test_millibels_to_gain_clamp() {
        assert_eq!(millibels_to_gain(-10000), 0.0);
        assert_eq!(millibels_to_gain(-10001), 0.0);
    }

    #[test]
    fn test_semitones_to_rate_twelve() {
        // 44100 * 2^(12/12) = 44100 * 2 = 88200
        assert_eq!(semitones_to_rate(12), 88200);
    }

    #[test]
    fn test_semitones_to_rate_negative_twelve() {
        // 44100 * 2^(-12/12) = 44100 / 2 = 22050
        assert_eq!(semitones_to_rate(-12), 22050);
    }

    #[test]
    fn test_semitones_to_rate_one() {
        // 44100 * 2^(1/12) ≈ 44100 * 1.0594631 ≈ 46722.3
        assert_eq!(semitones_to_rate(1), 46722);
    }

    #[test]
    fn test_capture_effect_023() {
        // step 2 capture: effect 023 at -24 mB; 10^(-24/2000) = 0.972747...
        assert!((millibels_to_gain(-24) - 0.972747).abs() < 1e-5);
    }

    #[test]
    fn test_pan_to_gains_zero() {
        assert_eq!(pan_to_gains(0), (1.0, 1.0));
    }

    #[test]
    fn test_pan_to_gains_negative() {
        let (l, r) = pan_to_gains(-2000);
        assert_eq!(l, 1.0);
        assert!((r - 0.1).abs() < 1e-6);
    }

    #[test]
    fn test_pan_to_gains_positive() {
        let (l, r) = pan_to_gains(2000);
        assert!((l - 0.1).abs() < 1e-6);
        assert_eq!(r, 1.0);
    }

    #[test]
    fn test_pan_to_gains_clamp() {
        // Pan > 10000 should behave like 10000
        let (l, r) = pan_to_gains(20000);
        let (l_clamped, r_clamped) = pan_to_gains(10000);
        assert_eq!(l, l_clamped);
        assert_eq!(r, r_clamped);
    }
}
