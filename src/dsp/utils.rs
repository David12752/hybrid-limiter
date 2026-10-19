//! Shared DSP utilities — conversions, constants, and math primitives.
//!
//! Keep this module small and dependency-free. Every function here is called
//! from multiple DSP modules, so correctness and performance both matter.

// ─── Level conversions ────────────────────────────────────────────────────────

/// Convert a decibel value to a linear amplitude multiplier.
///
/// `0.0 dB → 1.0`, `20.0 dB → 10.0`, `-20.0 dB → 0.1`.
#[inline(always)]
pub fn db_to_linear(db: f32) -> f32 {
    10.0_f32.powf(db * 0.05)
}

/// Convert a linear amplitude to decibels.
///
/// Returns `-f32::INFINITY` for a zero input.
///
/// # Safety
/// `linear` must be non-negative. Negative input returns NaN (undefined
/// behaviour in audio context).
#[inline(always)]
pub fn linear_to_db(linear: f32) -> f32 {
    20.0 * linear.abs().log10()
}

// ─── Filter coefficient helpers ───────────────────────────────────────────────

/// Compute a one-pole IIR smoothing coefficient from a time constant.
///
/// Uses the standard formula: `α = 1 − exp(−1 / (τ_s · Fs))`.
/// As τ→0 (fast), α→1 (instant). As τ→∞ (slow), α→0 (no change).
///
/// # Arguments
/// * `tau_ms`      — time constant in milliseconds
/// * `sample_rate` — current sample rate in Hz
#[inline(always)]
pub fn time_to_coeff(tau_ms: f32, sample_rate: f32) -> f32 {
    1.0 - (-1.0 / (tau_ms * 0.001 * sample_rate)).exp()
}

/// Compute a one-pole IIR smoothing coefficient from a time constant,
/// using the alternative formula: `α = exp(−1 / (τ_s · Fs))`.
///
/// This gives the coefficient such that the envelope decays by factor α per
/// sample, making it more intuitive for envelope followers.
///
/// # Arguments
/// * `tau_ms`      — time constant in milliseconds
/// * `sample_rate` — current sample rate in Hz
#[inline(always)]
pub fn time_to_decay_coeff(tau_ms: f32, sample_rate: f32) -> f32 {
    (-1.0 / (tau_ms * 0.001 * sample_rate)).exp()
}

// ─── Constants ────────────────────────────────────────────────────────────────

/// Minimum absolute difference below which ADAA uses direct evaluation
/// (avoids division by near-zero). Value: 1e-5.
///
/// Reference: Parker et al. (2016), §3.3.
pub const ADAA_EPSILON: f32 = 1e-5;

/// Minimum linear amplitude treated as silence to avoid `log10(0)`.
pub const SILENCE_LINEAR: f32 = 1e-9; // ≈ -180 dBFS

// ─── Utility functions ────────────────────────────────────────────────────────

/// Return the larger of two f32 values.
/// Equivalent to `f32::max` but inlined for clarity in signal flow code.
#[inline(always)]
pub fn max_f32(a: f32, b: f32) -> f32 {
    if a > b { a } else { b }
}

/// Return the smaller of two f32 values.
#[inline(always)]
pub fn min_f32(a: f32, b: f32) -> f32 {
    if a < b { a } else { b }
}

/// Clamp `value` to `[lo, hi]`.
#[inline(always)]
pub fn clamp_f32(value: f32, lo: f32, hi: f32) -> f32 {
    value.clamp(lo, hi)
}

// ─── Tests ────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn db_linear_roundtrip() {
        for &db in &[-60.0f32, -24.0, -12.0, -6.0, -3.0, 0.0, 6.0, 12.0, 20.0] {
            let lin = db_to_linear(db);
            let back = linear_to_db(lin);
            assert!(
                (back - db).abs() < 1e-4,
                "Roundtrip failed at {db} dB: got {back}"
            );
        }
    }

    #[test]
    fn zero_db_is_unity() {
        let lin = db_to_linear(0.0);
        assert!((lin - 1.0).abs() < 1e-7, "0 dB must be 1.0, got {lin}");
    }

    #[test]
    fn time_to_coeff_range() {
        let c = time_to_coeff(10.0, 44100.0);
        assert!(c > 0.0 && c < 1.0, "Coefficient out of (0,1): {c}");
    }

    #[test]
    fn decay_coeff_range() {
        let c = time_to_decay_coeff(100.0, 44100.0);
        assert!(c > 0.0 && c < 1.0, "Decay coeff out of (0,1): {c}");
    }
}
