//! Detector-path psychoacoustic pre-emphasis filter.
//!
//! Applied **only** to the detector sidechain — never to the audio output.
//! Emphasises the 2–5 kHz frequency band where human hearing is most sensitive
//! (Fletcher-Munson equal-loudness contour peak), causing the limiter to react
//! earlier and more aggressively to perceptually loud high-frequency content.
//!
//! # Filter specification
//!
//! 2nd-order peaking EQ (biquad):
//! - Centre frequency: 3 kHz
//! - Peak gain: +6 dB
//! - Q: 0.7
//!
//! Biquad coefficients are computed at run time from the host sample rate
//! using the Audio EQ Cookbook formula (Bristow-Johnson):
//!
//! ```text
//! w0 = 2π × f0 / Fs
//! A  = 10^(dBgain/40)
//! α  = sin(w0) / (2Q)
//!
//! b0 =  1 + α·A
//! b1 = -2·cos(w0)
//! b2 =  1 - α·A
//! a0 =  1 + α/A
//! a1 = -2·cos(w0)
//! a2 =  1 - α/A
//!
//! Normalise: divide b0, b1, b2 by a0; a1 /= a0; a2 /= a0.
//! ```
//!
//! # Reference
//!
//! Bristow-Johnson, R. "Cookbook formulae for audio EQ biquad filter coefficients".
//! <https://www.w3.org/TR/audio-eq-cookbook/>

// ─── Pre-emphasis filter ──────────────────────────────────────────────────────

/// Biquad Direct-Form-I peaking EQ used for detector pre-emphasis.
///
/// One instance per channel.
pub struct PreEmphasisFilter {
    // Numerator (feed-forward) coefficients, normalised by a0.
    b0: f32,
    b1: f32,
    b2: f32,
    // Denominator (feed-back) normalised coefficients (a0 = 1 by definition).
    a1: f32,
    a2: f32,
    // State: two delay elements per Direct Form I.
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
}

impl PreEmphasisFilter {
    /// Compute biquad peaking-EQ coefficients and return a new filter.
    ///
    /// # Arguments
    /// * `sample_rate` — host sample rate in Hz
    /// * `freq_hz`     — centre frequency in Hz (default: 3000)
    /// * `gain_db`     — peak gain in dB (default: +6.0)
    /// * `q`           — filter Q (default: 0.7)
    pub fn new(sample_rate: f32, freq_hz: f32, gain_db: f32, q: f32) -> Self {
        let (b0, b1, b2, a1, a2) = peaking_eq_coeffs(sample_rate, freq_hz, gain_db, q);
        Self { b0, b1, b2, a1, a2, x1: 0.0, x2: 0.0, y1: 0.0, y2: 0.0 }
    }

    /// Create with the specification from the PLAN (3 kHz, +6 dB, Q = 0.7).
    pub fn new_standard(sample_rate: f32) -> Self {
        Self::new(sample_rate, 3000.0, 6.0, 0.7)
    }

    /// Process one sample through the peaking EQ.
    ///
    /// Used on the detector path only — the audio path never touches this.
    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x
              + self.b1 * self.x1
              + self.b2 * self.x2
              - self.a1 * self.y1
              - self.a2 * self.y2;

        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;

        y
    }

    /// Reset filter state to zero (call on transport restart).
    pub fn reset(&mut self) {
        self.x1 = 0.0;
        self.x2 = 0.0;
        self.y1 = 0.0;
        self.y2 = 0.0;
    }
}

/// Compute normalised biquad peaking-EQ coefficients.
///
/// Returns `(b0, b1, b2, a1, a2)` with `a0 = 1`.
pub fn peaking_eq_coeffs(
    sample_rate: f32,
    freq_hz: f32,
    gain_db: f32,
    q: f32,
) -> (f32, f32, f32, f32, f32) {
    use std::f32::consts::PI;

    let w0   = 2.0 * PI * freq_hz / sample_rate;
    let cos_w0 = w0.cos();
    let sin_w0 = w0.sin();

    // A = 10^(dBgain/40), so that gain in power = A^2 = 10^(dBgain/20).
    let a_amp = 10.0_f32.powf(gain_db / 40.0);
    let alpha  = sin_w0 / (2.0 * q);

    let b0_raw =  1.0 + alpha * a_amp;
    let b1_raw = -2.0 * cos_w0;
    let b2_raw =  1.0 - alpha * a_amp;
    let a0_raw =  1.0 + alpha / a_amp;
    let a1_raw = -2.0 * cos_w0;
    let a2_raw =  1.0 - alpha / a_amp;

    // Normalise by a0.
    let inv_a0 = 1.0 / a0_raw;
    (
        b0_raw * inv_a0,
        b1_raw * inv_a0,
        b2_raw * inv_a0,
        a1_raw * inv_a0,
        a2_raw * inv_a0,
    )
}

// ─── Tests ────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI;

    /// Measure the magnitude response of the filter at a given frequency
    /// by driving it with a sine wave and measuring the steady-state amplitude.
    fn measure_gain_db(filter: &mut PreEmphasisFilter, freq_hz: f32, sample_rate: f32) -> f32 {
        let mut max_out = 0.0_f32;
        let n = (sample_rate as usize).max(4096);
        for i in 0..n {
            let x = (2.0 * PI * freq_hz * i as f32 / sample_rate).sin();
            let y = filter.process(x);
            // Take peak from the last 10 % of the signal (settled region).
            if i > n * 9 / 10 {
                max_out = max_out.max(y.abs());
            }
        }
        20.0 * max_out.log10()
    }

    #[test]
    fn dc_response_is_unity() {
        let mut f = PreEmphasisFilter::new_standard(44100.0);
        // DC: feed 1.0 for a long time and measure DC output.
        let mut out = 0.0_f32;
        for _i in 0..4410 {
            out = f.process(1.0);
        }
        // At DC, the peaking EQ should have unity gain (0 dB).
        assert!(
            (out - 1.0).abs() < 0.05,
            "DC gain must be ≈ 1.0, got {out}"
        );
    }

    #[test]
    fn boost_at_3khz() {
        let mut f = PreEmphasisFilter::new_standard(44100.0);
        let gain_db = measure_gain_db(&mut f, 3000.0, 44100.0);
        // Expect approximately +6 dB at 3 kHz (allow ±1.5 dB tolerance).
        assert!(
            (gain_db - 6.0).abs() < 1.5,
            "Expected ≈ +6 dB at 3 kHz, got {gain_db:.2} dB"
        );
    }

    #[test]
    fn reset_clears_state() {
        let mut f = PreEmphasisFilter::new_standard(44100.0);
        f.process(1.0);
        f.reset();
        let y = f.process(0.0);
        assert!(y.abs() < 1e-6, "after reset, zero input must give zero output");
    }
}
