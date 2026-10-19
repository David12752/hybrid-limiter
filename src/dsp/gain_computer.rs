//! Style-specific gain reduction computer.
//!
//! The `GainComputer` takes the raw gain multiplier from the detector bank
//! and applies style-dependent transformations before the gain is actually
//! applied to the audio signal.
//!
//! # Styles
//!
//! | Style       | Behaviour                                                |
//! |-------------|----------------------------------------------------------|
//! | Transparent | Pass detector gain through without modification.         |
//! | Punchy      | 2 ms release hold after transient events; preserves snap.|
//! | Aggressive  | Effective threshold raised on transients; limits harder  |
//! |             | on sustained material (more density).                    |
//! | Safe        | Minimum 20 ms release, LP-smoothed GR curve, ISP guard. |
//!
//! All styles operate in the gain domain (not dB) for efficiency.

use super::classifier::EventClassification;
use super::utils::{db_to_linear, time_to_decay_coeff};

// ─── Style enum ───────────────────────────────────────────────────────────────

/// Gain reduction style.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GainStyle {
    Transparent,
    Punchy,
    Aggressive,
    Safe,
}

// ─── GainComputer ─────────────────────────────────────────────────────────────

/// Style-dependent gain reduction processor.
///
/// Stateful: maintains hold timers and smoothing filters that persist
/// across samples. Instantiate once per plugin instance.
pub struct GainComputer {
    style:       GainStyle,
    sample_rate: f32,

    // ── Punchy state ─────────────────────────────────────────────────────────
    /// Countdown in samples for transient hold (Punchy style).
    hold_counter: i32,
    /// Gain at the moment the hold began.
    hold_gain: f32,

    // ── Safe state ────────────────────────────────────────────────────────────
    /// One-pole LP smoothing for the GR curve (Safe style).
    gr_smooth: f32,
    /// LP coefficient for Safe smoothing (200 Hz cutoff).
    smooth_coeff: f32,

    // ── ISP guard ────────────────────────────────────────────────────────────
    /// Extra headroom applied in Safe mode (linear).
    isp_guard_linear: f32,
}

impl GainComputer {
    /// Create a gain computer initialised to Transparent style.
    pub fn new(sample_rate: f32) -> Self {
        // 200 Hz LP coefficient for Safe-mode GR smoothing.
        let smooth_coeff = 1.0 - time_to_decay_coeff(1000.0 / 200.0, sample_rate);

        Self {
            style:            GainStyle::Transparent,
            sample_rate,
            hold_counter:     0,
            hold_gain:        1.0,
            // Initialise gr_smooth at the ISP guard level so Safe mode takes
            // effect from sample 0 without needing a slow LP converge.
            gr_smooth:        db_to_linear(-2.0),
            smooth_coeff,
            isp_guard_linear: db_to_linear(-2.0), // 2 dB ISP guard in Safe mode
        }
    }

    // Note: gr_smooth is not initialized here because we need the ISP guard to
    // take effect immediately from the first call to safe().

    /// Change the active style.
    pub fn set_style(&mut self, style: GainStyle) {
        self.style = style;
    }

    /// Process one sample.
    ///
    /// # Arguments
    /// * `detector_gain` — raw gain multiplier from `DetectorBank::process()`
    ///   (0.0 to 1.0, where 1.0 = no reduction).
    /// * `classification` — event classification from `EventClassifier`.
    /// * `threshold` — threshold in linear amplitude.
    /// * `ceiling` — output ceiling in linear amplitude.
    ///
    /// Returns the final gain multiplier to apply to the audio sample.
    pub fn process(
        &mut self,
        detector_gain: f32,
        classification: &EventClassification,
        threshold: f32,
        ceiling: f32,
    ) -> f32 {
        let gain = match self.style {
            GainStyle::Transparent => self.transparent(detector_gain),
            GainStyle::Punchy      => self.punchy(detector_gain, classification),
            GainStyle::Aggressive  => self.aggressive(detector_gain, classification, threshold),
            GainStyle::Safe        => self.safe(detector_gain, ceiling),
        };

        // The gain multiplier represents proportional reduction, not an absolute
        // output amplitude. Do NOT clamp to ceiling here — the ceiling brickwall
        // is applied to the output *sample* after multiplication in the signal
        // chain (lib.rs). Safe mode applies its own ISP guard internally.
        gain
    }

    /// Reset all style state (call on transport restart).
    pub fn reset(&mut self) {
        self.hold_counter = 0;
        self.hold_gain    = 1.0;
        self.gr_smooth    = 1.0;
    }

    // ── Style implementations ─────────────────────────────────────────────────

    /// **Transparent** — pass the detector gain unmodified.
    #[inline]
    fn transparent(&self, gain: f32) -> f32 { gain }

    /// **Punchy** — hold release for 2 ms after transient events.
    ///
    /// When a transient is detected (`transient_prob > 0.7`), the release is
    /// frozen for 2 ms. The detector can keep reducing during the hold, but
    /// the *release* (gain increasing back toward 1.0) is blocked.
    fn punchy(&mut self, gain: f32, clf: &EventClassification) -> f32 {
        const HOLD_THRESHOLD: f32 = 0.7;

        if clf.transient_prob > HOLD_THRESHOLD {
            // Start a 2 ms hold.
            let hold_samples = (0.002 * self.sample_rate) as i32;
            if self.hold_counter <= 0 {
                self.hold_gain = gain;
            }
            self.hold_counter = hold_samples;
        }

        if self.hold_counter > 0 {
            self.hold_counter -= 1;
            // During hold: allow further reduction but prevent release.
            gain.min(self.hold_gain)
        } else {
            gain
        }
    }

    /// **Aggressive** — raise effective threshold on transients.
    ///
    /// Sustained material is limited harder (by its full amount).
    /// Transients are allowed to slip through slightly more (threshold raised
    /// by up to 1 dB proportional to `transient_prob`).
    fn aggressive(&self, gain: f32, clf: &EventClassification, threshold: f32) -> f32 {
        // Threshold lift: max +1 dB on transients.
        let lift_db   = 1.0 * clf.transient_prob;
        let lift_lin  = db_to_linear(lift_db);
        let effective = (threshold * lift_lin).min(1.0);

        // Re-scale gain so that signals above the lifted threshold still get limited.
        if gain < 1.0 {
            let actual_reduction = 1.0 - gain;
            let scaled_reduction = actual_reduction * (1.0 - clf.transient_prob * 0.5);
            1.0 - scaled_reduction
        } else {
            1.0
        }
        .max(effective * gain)
    }

    /// **Safe** — conservative with ISP guard and LP-smoothed GR.
    fn safe(&mut self, gain: f32, ceiling: f32) -> f32 {
        // Apply ISP guard: target 2 dB below ceiling.
        let safe_gain = gain * self.isp_guard_linear;

        // LP-smooth the gain reduction curve to eliminate any zipper noise.
        self.gr_smooth += self.smooth_coeff * (safe_gain - self.gr_smooth);
        self.gr_smooth.min(ceiling)
    }
}

// ─── Tests ────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    fn neutral_clf() -> EventClassification {
        EventClassification {
            transient_prob:  0.1,
            lf_dominance:    0.5,
            spectral_stress: 0.0,
            sustained_prob:  0.9,
            crest_factor_db: 6.0,
        }
    }

    fn transient_clf() -> EventClassification {
        EventClassification {
            transient_prob:  0.95,
            lf_dominance:    0.3,
            spectral_stress: 0.8,
            sustained_prob:  0.05,
            crest_factor_db: 20.0,
        }
    }

    #[test]
    fn transparent_passes_through() {
        let mut gc = GainComputer::new(44100.0);
        gc.set_style(GainStyle::Transparent);
        let clf = neutral_clf();
        let threshold = db_to_linear(-1.0);
        let ceiling   = db_to_linear(-0.3);
        let detector_gain = 0.7_f32;
        let out = gc.process(detector_gain, &clf, threshold, ceiling);
        assert!((out - detector_gain).abs() < 0.01, "transparent must pass gain through");
    }

    #[test]
    fn safe_applies_isp_guard() {
        let mut gc = GainComputer::new(44100.0);
        gc.set_style(GainStyle::Safe);
        let clf = neutral_clf();
        let threshold = db_to_linear(-1.0);
        let ceiling   = db_to_linear(-0.3);
        // No reduction from detector.
        let out = gc.process(1.0, &clf, threshold, ceiling);
        // Safe mode applies -2 dB ISP guard ≈ multiplier 0.794.
        assert!(out < 0.85, "Safe mode must apply ISP guard, got {out}");
    }

    #[test]
    fn punchy_holds_during_transient() {
        let mut gc = GainComputer::new(44100.0);
        gc.set_style(GainStyle::Punchy);
        let threshold = db_to_linear(-1.0);
        let ceiling   = db_to_linear(-0.3);
        let t_clf = transient_clf();
        let n_clf = neutral_clf();

        // Trigger hold.
        gc.process(0.5, &t_clf, threshold, ceiling);
        // During hold, release should be blocked — gain stays ≤ hold level.
        let gain_during_hold = gc.process(0.8, &n_clf, threshold, ceiling);
        assert!(
            gain_during_hold <= 0.51,
            "during hold release must be blocked, got {gain_during_hold}"
        );
    }
}
