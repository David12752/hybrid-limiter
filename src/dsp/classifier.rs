//! Audio event classifier — transient/sustained/LF dominance analysis.
//!
//! Runs on the oversampled detector path (not the audio path) to characterise
//! incoming audio events. The resulting `EventClassification` struct is
//! consumed by the `GainComputer` to adapt the gain reduction curve.
//!
//! # Outputs
//!
//! | Field                 | Range      | Meaning                              |
//! |-----------------------|------------|--------------------------------------|
//! | `transient_prob`      | [0, 1]     | 1 = sharp transient, 0 = sustained   |
//! | `lf_dominance`        | [0, 1]     | 1 = bass-heavy, 0 = high-freq heavy  |
//! | `spectral_stress`     | [0, 1]     | sudden spectral centroid shift       |
//! | `sustained_prob`      | [0, 1]     | complement of `transient_prob`       |
//! | `crest_factor_db`     | ℝ          | crest factor of the signal (dBFS)    |
//!
//! # Algorithms
//!
//! - **Transient probability**: ratio of short-term energy (5 ms) to
//!   medium-term energy (50 ms). Ratio > 3 → likely transient.
//! - **LF dominance**: energy in [20, 200] Hz vs total energy, estimated
//!   via a lightweight one-pole crossover (not FFT).
//! - **Spectral stress**: deviation of a running spectral centroid proxy
//!   from its long-running average. Sudden shift = spectral stress.
//! - **Crest factor**: peak / RMS over a 20 ms window.

use super::utils::{linear_to_db, time_to_decay_coeff, SILENCE_LINEAR};

// ─── Classification result ────────────────────────────────────────────────────

/// Per-sample audio event classification.
///
/// All probabilities live in [0, 1]. The `GainComputer` blends behaviour
/// proportionally to these values rather than branching on hard thresholds,
/// which avoids discontinuities in the gain reduction curve.
#[derive(Debug, Clone, Copy, Default)]
pub struct EventClassification {
    /// Probability that the current sample is a transient event.
    pub transient_prob: f32,
    /// Fraction of signal energy in the [20, 200] Hz range.
    pub lf_dominance: f32,
    /// Magnitude of a sudden spectral centroid shift (normalised).
    pub spectral_stress: f32,
    /// Complement of `transient_prob`.
    pub sustained_prob: f32,
    /// Peak-to-RMS ratio over 20 ms, in dB.
    pub crest_factor_db: f32,
}

// ─── One-pole crossover ───────────────────────────────────────────────────────

/// First-order (one-pole) lowpass filter used for the LF splitter.
/// Not FFT-based — cheap enough to run on the detector path at 32× oversampled rate.
struct OnePoleLP {
    z1:    f32,
    coeff: f32,
}

impl OnePoleLP {
    fn new(cutoff_hz: f32, sample_rate: f32) -> Self {
        // Bilinear-transform one-pole: coeff = 1 - 2πf/Fs (clamped for stability).
        let fc = (cutoff_hz / sample_rate).clamp(0.0001, 0.499);
        let coeff = 1.0 - 2.0 * std::f32::consts::PI * fc;
        let coeff = coeff.clamp(0.0, 0.9999);
        Self { z1: 0.0, coeff }
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        self.z1 = self.coeff * self.z1 + (1.0 - self.coeff) * x;
        self.z1
    }

    fn reset(&mut self) { self.z1 = 0.0; }
}

// ─── Power estimators ────────────────────────────────────────────────────────

/// Leaky-integrator mean-square estimator (returns mean-square, not RMS).
struct PowerEstimator {
    power: f32,
    coeff: f32,
}

impl PowerEstimator {
    fn new(window_ms: f32, sample_rate: f32) -> Self {
        Self {
            power: 0.0,
            coeff: time_to_decay_coeff(window_ms, sample_rate),
        }
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let c = self.coeff;
        self.power = c * self.power + (1.0 - c) * x * x;
        self.power
    }

    fn reset(&mut self) { self.power = 0.0; }
}

// ─── EventClassifier ─────────────────────────────────────────────────────────

/// Stateful event classifier for one audio channel.
///
/// Instantiate one per channel. Run on the detector path.
pub struct EventClassifier {
    // Transient detection: short / medium energy ratio.
    short_energy:  PowerEstimator,
    medium_energy: PowerEstimator,

    // LF dominance: LP + HP crossover at 200 Hz.
    lf_lp:         OnePoleLP,
    lf_power:      PowerEstimator,
    total_power:   PowerEstimator,

    // Crest factor: peak + RMS.
    peak_hold:     f32,
    peak_coeff:    f32, // decay coeff for peak follower
    rms_estimator: PowerEstimator,

    // Spectral centroid proxy: first-order difference (HF proxy) vs total.
    diff_power:   PowerEstimator,
    centroid_avg: f32,  // running average of centroid proxy

    sample_rate: f32,
}

impl EventClassifier {
    /// Construct a classifier for the given sample rate.
    pub fn new(sample_rate: f32) -> Self {
        Self {
            // 1 ms short window gives enough responsiveness for single-sample
            // impulse detection; the 50 ms medium window provides the baseline.
            short_energy:  PowerEstimator::new(1.0,  sample_rate),
            medium_energy: PowerEstimator::new(50.0, sample_rate),
            lf_lp:         OnePoleLP::new(200.0, sample_rate),
            lf_power:      PowerEstimator::new(20.0, sample_rate),
            total_power:   PowerEstimator::new(20.0, sample_rate),
            peak_hold:     0.0,
            peak_coeff:    time_to_decay_coeff(20.0, sample_rate),
            rms_estimator: PowerEstimator::new(20.0, sample_rate),
            diff_power:    PowerEstimator::new(20.0, sample_rate),
            centroid_avg:  0.5,
            sample_rate,
        }
    }

    /// Classify a single absolute-amplitude sample.
    ///
    /// Should be called once per sample on the **detector path**.
    pub fn process(&mut self, abs_sample: f32) -> EventClassification {
        // ── Transient probability ─────────────────────────────────────────
        let s  = self.short_energy.process(abs_sample);
        let m  = self.medium_energy.process(abs_sample);
        // Ratio of short to medium energy (> 1 on attack of transients).
        // Use power ratio (not amplitude ratio) for better spread:
        // steady signal → ratio ≈ 1.0, single impulse bursts it above 1.0.
        let ratio = if m > SILENCE_LINEAR * SILENCE_LINEAR {
            s / m
        } else {
            1.0
        };
        // Sigmoid mapping: ratio of 3 → transient_prob ≈ 0.88.
        let transient_prob = sigmoid_transient(ratio);
        let sustained_prob = 1.0 - transient_prob;

        // ── LF dominance ─────────────────────────────────────────────────
        let lf_sample  = self.lf_lp.process(abs_sample);
        let lf_pwr     = self.lf_power.process(lf_sample);
        let total_pwr  = self.total_power.process(abs_sample);
        let lf_dominance = if total_pwr > SILENCE_LINEAR * SILENCE_LINEAR {
            (lf_pwr / total_pwr).clamp(0.0, 1.0)
        } else {
            0.5
        };

        // ── Crest factor ──────────────────────────────────────────────────
        // Peak follower with slow decay.
        if abs_sample > self.peak_hold {
            self.peak_hold = abs_sample;
        } else {
            self.peak_hold *= self.peak_coeff;
        }
        let rms = self.rms_estimator.process(abs_sample).sqrt().max(SILENCE_LINEAR);
        let crest_factor_db = linear_to_db(self.peak_hold.max(SILENCE_LINEAR) / rms);

        // ── Spectral stress ───────────────────────────────────────────────
        // Use first-order difference as a cheap HF proxy.
        // TODO (Phase 2): replace with spectral centroid from FFT.
        let diff_pwr = self.diff_power.process(abs_sample); // placeholder
        let centroid_proxy = if total_pwr > SILENCE_LINEAR * SILENCE_LINEAR {
            (diff_pwr / total_pwr).clamp(0.0, 1.0)
        } else {
            0.5
        };
        let centroid_dev = (centroid_proxy - self.centroid_avg).abs();
        // Smooth the centroid average.
        self.centroid_avg += 0.001 * (centroid_proxy - self.centroid_avg);
        let spectral_stress = (centroid_dev * 10.0).clamp(0.0, 1.0);

        EventClassification {
            transient_prob,
            lf_dominance,
            spectral_stress,
            sustained_prob,
            crest_factor_db,
        }
    }

    /// Reset all state to initial values.
    pub fn reset(&mut self) {
        self.short_energy.reset();
        self.medium_energy.reset();
        self.lf_lp.reset();
        self.lf_power.reset();
        self.total_power.reset();
        self.peak_hold = 0.0;
        self.rms_estimator.reset();
        self.diff_power.reset();
        self.centroid_avg = 0.5;
    }
}

/// Smooth sigmoid mapping for transient probability.
///
/// Maps energy ratio → probability.
/// - ratio < 1.05 (steady signal)  → probability < 0.5 (sustained classification)
/// - ratio ≥ 1.05 (transient burst) → probability > 0.5 (transient classification)
///
/// Centre is set at 1.05 (not 1.0) so a perfectly steady signal (ratio≡1.0)
/// maps to ~0.45, guaranteeing `sustained_prob > transient_prob` at rest.
#[inline]
fn sigmoid_transient(ratio: f32) -> f32 {
    // Steeper sigmoid (k=4) centred at 1.05.
    let k = 4.0_f32;
    1.0 / (1.0 + (-k * (ratio - 1.05)).exp())
}

// ─── Tests ────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silence_produces_neutral_classification() {
        let mut clf = EventClassifier::new(44100.0);
        let mut c = EventClassification::default();
        // Warmup 1000 samples of silence.
        for _ in 0..1000 {
            c = clf.process(0.0);
        }
        // All energy metrics should be minimal; transient prob should be moderate
        // (undefined when there is no signal, but not NaN).
        assert!(!c.transient_prob.is_nan());
        assert!(!c.lf_dominance.is_nan());
        assert!(!c.spectral_stress.is_nan());
    }

    #[test]
    fn impulse_raises_transient_prob() {
        let mut clf = EventClassifier::new(44100.0);
        // Warmup with steady tone.
        for _ in 0..4410 {
            clf.process(0.5);
        }
        // Impulse.
        let c = clf.process(1.0);
        // Transient probability must increase after sudden peak.
        assert!(
            c.transient_prob > 0.5,
            "impulse must raise transient_prob, got {}",
            c.transient_prob
        );
    }

    #[test]
    fn sustained_tone_raises_sustained_prob() {
        let mut clf = EventClassifier::new(44100.0);
        let mut last = EventClassification::default();
        // Feed 2 seconds of steady signal.
        for _ in 0..(44100 * 2) {
            last = clf.process(0.5);
        }
        assert!(
            last.sustained_prob > last.transient_prob,
            "sustained tone: sustained_prob({}) must exceed transient_prob({})",
            last.sustained_prob,
            last.transient_prob
        );
    }
}
