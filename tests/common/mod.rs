//! Test fixtures and helpers shared across all integration tests.
//!
//! # Signal generators
//! - `sine_sweep()` — logarithmic sine sweep 20 Hz to 20 kHz
//! - `sine_tone()`  — single-frequency sine wave
//! - `impulse()`    — unit impulse response test
//! - `pink_noise()` — approximate pink noise via IIR filter
//!
//! # Measurement helpers
//! - `rms_db()`     — compute RMS of a buffer in dBFS

// Phase 0: peak_db and assert_close are defined for Phase 1+ tests.
#![allow(dead_code)]
//! - `peak_db()`    — compute sample peak in dBFS

use std::f32::consts::PI;

/// Generate a mono buffer of `num_samples` samples at `sample_rate` Hz.
///
/// The output contains `len` silence samples followed by a unit impulse at
/// sample 0, then silence. Use to characterise impulse response of DSP chains.
pub fn impulse(num_samples: usize) -> Vec<f32> {
    let mut buf = vec![0.0_f32; num_samples];
    if !buf.is_empty() {
        buf[0] = 1.0;
    }
    buf
}

/// Generate a mono sine-wave buffer.
///
/// # Arguments
/// * `freq_hz`     — frequency of the sine tone
/// * `amplitude`   — peak amplitude (1.0 = 0 dBFS)
/// * `num_samples` — number of samples
/// * `sample_rate` — host sample rate in Hz
pub fn sine_tone(freq_hz: f32, amplitude: f32, num_samples: usize, sample_rate: f32) -> Vec<f32> {
    (0..num_samples)
        .map(|i| amplitude * (2.0 * PI * freq_hz * i as f32 / sample_rate).sin())
        .collect()
}

/// Generate a logarithmic sine sweep from `f_start` to `f_end` Hz.
///
/// Constant amplitude. Useful for measuring frequency response of a DSP chain.
///
/// # Arguments
/// * `f_start`     — start frequency (Hz)
/// * `f_end`       — end frequency (Hz, must be > `f_start`)
/// * `amplitude`   — peak amplitude
/// * `num_samples` — total sweep length
/// * `sample_rate` — host sample rate (Hz)
pub fn sine_sweep(
    f_start: f32,
    f_end: f32,
    amplitude: f32,
    num_samples: usize,
    sample_rate: f32,
) -> Vec<f32> {
    let t_total = num_samples as f32 / sample_rate;
    let k = t_total / (f_end / f_start).ln();
    (0..num_samples)
        .map(|i| {
            let t = i as f32 / sample_rate;
            let phase = 2.0 * PI * f_start * k * ((t / k).exp() - 1.0);
            amplitude * phase.sin()
        })
        .collect()
}

/// Generate an approximate pink noise buffer using Paul Kellett's IIR method.
///
/// Not calibrated to a specific LUFS level; normalise externally if needed.
///
/// # Arguments
/// * `num_samples` — number of samples to generate
/// * `seed`        — PRNG seed (different seeds give different noise instances)
pub fn pink_noise(num_samples: usize, seed: u32) -> Vec<f32> {
    let mut state = seed;
    let mut b0 = 0.0_f32;
    let mut b1 = 0.0_f32;
    let mut b2 = 0.0_f32;
    let mut b3 = 0.0_f32;
    let mut b4 = 0.0_f32;
    let mut b5 = 0.0_f32;
    let mut b6 = 0.0_f32;

    (0..num_samples)
        .map(|_| {
            // xorshift32 PRNG.
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            let white = (state as f32 / u32::MAX as f32) * 2.0 - 1.0;

            // Paul Kellett's pink noise filter (approximate 1/f).
            b0 = 0.99886 * b0 + white * 0.0555179;
            b1 = 0.99332 * b1 + white * 0.0750759;
            b2 = 0.96900 * b2 + white * 0.153_852;
            b3 = 0.86650 * b3 + white * 0.3104856;
            b4 = 0.55000 * b4 + white * 0.5329522;
            b5 = -0.7616  * b5 - white * 0.0168980;
            let pink = b0 + b1 + b2 + b3 + b4 + b5 + b6 + white * 0.5362;
            b6 = white * 0.115926;
            pink * 0.11 // normalise approximate amplitude
        })
        .collect()
}

// ─── Measurement helpers ────────────────────────────────────────────────────

/// Compute RMS of `buf` in dBFS. Returns `-f32::INFINITY` for silence.
pub fn rms_db(buf: &[f32]) -> f32 {
    if buf.is_empty() { return f32::NEG_INFINITY; }
    let mean_sq = buf.iter().map(|&s| s * s).sum::<f32>() / buf.len() as f32;
    if mean_sq <= 0.0 { f32::NEG_INFINITY } else { 20.0 * mean_sq.sqrt().log10() }
}

/// Compute sample peak of `buf` in dBFS. Returns `-f32::INFINITY` for silence.
pub fn peak_db(buf: &[f32]) -> f32 {
    let peak = buf.iter().fold(0.0_f32, |acc, &s| acc.max(s.abs()));
    if peak <= 0.0 { f32::NEG_INFINITY } else { 20.0 * peak.log10() }
}

/// Assert that two values are within `tolerance` of each other.
/// Panics with a descriptive message if not.
pub fn assert_close(actual: f32, expected: f32, tolerance: f32, label: &str) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{label}: expected ≈ {expected:.4}, got {actual:.4} (tolerance ±{tolerance:.4})"
    );
}

// ─── Tests of the test helpers themselves ───────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn impulse_has_unit_peak_at_zero() {
        let buf = impulse(64);
        assert_eq!(buf[0], 1.0);
        assert!(buf[1..].iter().all(|&s| s.abs() < 1e-7));
    }

    #[test]
    fn sine_tone_peak_near_amplitude() {
        let buf = sine_tone(1000.0, 0.9, 4096, 44100.0);
        let peak = buf.iter().fold(0.0_f32, |a, &s| a.max(s.abs()));
        assert!((peak - 0.9).abs() < 0.01, "sine peak should be near 0.9, got {peak}");
    }

    #[test]
    fn pink_noise_bounded() {
        let buf = pink_noise(44100, 0xABCD1234);
        let peak = buf.iter().fold(0.0_f32, |a, &s| a.max(s.abs()));
        assert!(peak < 1.0, "pink noise peak should not clip, got {peak}");
    }

    #[test]
    fn rms_db_of_unity_sine_near_minus_3() {
        // RMS of a full-scale sine is 1/√2 ≈ -3.01 dBFS.
        let buf = sine_tone(1000.0, 1.0, 44100, 44100.0);
        let rms = rms_db(&buf);
        assert!((rms + 3.01).abs() < 0.1, "RMS of unity sine must be ≈ -3 dBFS, got {rms}");
    }
}
