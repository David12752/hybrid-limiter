//! Detector bank — envelope followers + predictive hold-and-release.
//!
//! # Release modes
//!
//! | Mode        | Algorithm                                                |
//! |-------------|----------------------------------------------------------|
//! | Manual      | Single slow follower (user release time)                 |
//! | Adaptive    | Single follower; release tracks crest factor             |
//! | MultiStage  | **Predictive**: instant attack, single-TC release        |
//!
//! ## MultiStage — Predictive hold-and-release
//!
//! Unlike an envelope follower, `MultiStage` applies gain reduction
//! *instantaneously* whenever the raw lookahead peak exceeds threshold.
//! The release rises back to unity via a single exponential time constant,
//! producing a clean, artefact-free GR curve.
//!
//! ```text
//! gr_required = if peak > threshold { threshold / peak } else { 1.0 }
//! if gr_required < gr_state:
//!     gr_state = gr_required          // attack: single sample
//! else:
//!     deficit  = 1.0 - gr_state
//!     gr_state = 1.0 - deficit × α   // release: α = exp(-1/τ)
//! ```
//!
//! ## Adaptive release formula (Adaptive mode)
//!
//! ```text
//! crest_db   = 20·log10(peak_rms / rms_rms)
//! crest_norm = clamp((crest_db - 13.0) / 10.0, -1.5, 1.5)
//! release_mult = 2^(-crest_norm)
//! actual_release = clamp(base_release × release_mult, 1.0, 2000.0) ms
//! ```

use super::utils::{linear_to_db, time_to_decay_coeff, SILENCE_LINEAR};

/// Release mode selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReleaseMode {
    Manual,
    Adaptive,
    MultiStage,
}

// ─── Single envelope follower ─────────────────────────────────────────────────

/// One-pole peak envelope follower with separate attack and release coefficients.
struct Follower {
    /// Current envelope level (linear amplitude).
    env: f32,
    /// Attack coefficient (α_a). Computed from attack time constant.
    attack_coeff: f32,
    /// Release coefficient (α_r). Computed from release time constant.
    release_coeff: f32,
}

impl Follower {
    fn new(attack_ms: f32, release_ms: f32, sample_rate: f32) -> Self {
        Self {
            env:           0.0,
            attack_coeff:  time_to_decay_coeff(attack_ms, sample_rate),
            release_coeff: time_to_decay_coeff(release_ms, sample_rate),
        }
    }

    fn set_times(&mut self, attack_ms: f32, release_ms: f32, sample_rate: f32) {
        self.attack_coeff  = time_to_decay_coeff(attack_ms, sample_rate);
        self.release_coeff = time_to_decay_coeff(release_ms, sample_rate);
    }

    /// Process one absolute amplitude sample, return the envelope level.
    #[inline]
    fn process(&mut self, abs_input: f32) -> f32 {
        let coeff = if abs_input > self.env {
            self.attack_coeff
        } else {
            self.release_coeff
        };
        self.env = coeff * self.env + (1.0 - coeff) * abs_input;
        self.env
    }

    fn reset(&mut self) { self.env = 0.0; }
}

// ─── RMS estimator (for crest factor) ────────────────────────────────────────

/// Leaky-integrator RMS estimator.
struct RmsEstimator {
    power: f32,
    coeff: f32,
}

impl RmsEstimator {
    fn new(window_ms: f32, sample_rate: f32) -> Self {
        Self {
            power: 0.0,
            coeff: time_to_decay_coeff(window_ms, sample_rate),
        }
    }

    #[inline]
    fn process(&mut self, sample: f32) -> f32 {
        let coeff = self.coeff;
        self.power = coeff * self.power + (1.0 - coeff) * sample * sample;
        self.power.sqrt().max(SILENCE_LINEAR)
    }

    fn reset(&mut self) { self.power = 0.0; }
}

// ─── Predictive hold-and-release detector ─────────────────────────────────────

/// Instantaneous-attack / smooth-release gain computer.
///
/// The attack is sample-accurate: GR drops immediately to the exact level
/// required by the current peak with no integrator lag.  Release is a single
/// exponential time constant, producing a clean, linear-in-dB recovery.
///
/// # PSR-adaptive release
///
/// When `release_scale > 1.0` the per-sample decay coefficient is recomputed
/// to lengthen the effective release time constant:
/// `effective_release_ms = base_release_ms × release_scale`.
/// The PSR tracker (in `DetectorBank`) drives this scaling factor based on
/// short-term loudness — dense material (pink noise, mastered tracks) gets
/// a slower release to avoid pumping, while transient material keeps the
/// fast user-set release for snap.
struct PredictiveHold {
    /// Current GR multiplier (1.0 = no reduction, 0.0 = silence).
    gr_state:        f32,
    /// Per-sample decay coefficient for the release phase (base, scale=1.0).
    base_release_coeff: f32,
    /// Effective decay coefficient currently in use (base scaled by PSR factor).
    release_coeff:   f32,
    /// Cached log of base_release_coeff for fast scale recomputation.
    log_base_release: f32,
    sample_rate:     f32,
    base_release_ms: f32,
    /// Consecutive samples the signal has been below threshold.
    silence_counter: u32,
    /// After this many consecutive sub-threshold samples, snap GR to 1.0.
    /// Tracks the *effective* release time, not the base.
    gate_samples:    u32,

    // ── Soft-knee parameters ──────────────────────────────────────────────
    /// Half-width of the soft-knee in linear-amplitude ratio domain.
    /// `0.0` = brickwall. Default mapping uses `knee_db = 1.0 dB`.
    knee_db:        f32,

    // ── Hold time ──────────────────────────────────────────────────────────
    /// Minimum samples between attack and start of release. Prevents the
    /// release from "chasing the source" on rapidly modulated material —
    /// keeps GR depressed for at least `hold_samples` after the latest peak.
    hold_samples:    u32,
    /// Countdown of samples remaining in the hold phase.
    hold_counter:    u32,
}

impl PredictiveHold {
    fn new(release_ms: f32, sample_rate: f32) -> Self {
        let base = time_to_decay_coeff(release_ms, sample_rate);
        Self {
            gr_state:           1.0,
            base_release_coeff: base,
            release_coeff:      base,
            log_base_release:   base.ln(),
            sample_rate,
            base_release_ms:    release_ms,
            silence_counter:    0,
            gate_samples:       (release_ms * 0.001 * sample_rate) as u32,
            knee_db:            1.0,
            hold_samples:       (1.0_f32 * 0.001 * sample_rate) as u32, // 1 ms default
            hold_counter:       0,
        }
    }

    fn set_release(&mut self, release_ms: f32, sample_rate: f32) {
        let base = time_to_decay_coeff(release_ms, sample_rate);
        self.base_release_coeff = base;
        self.release_coeff      = base;
        self.log_base_release   = base.ln();
        self.sample_rate        = sample_rate;
        self.base_release_ms    = release_ms;
        self.gate_samples       = (release_ms * 0.001 * sample_rate) as u32;
    }

    /// Set the soft-knee width in dB.  `0.0` = brickwall (legacy behaviour).
    /// Recommended range: `0.5 .. 2.0` dB for transparent mastering.
    #[inline]
    fn set_knee_db(&mut self, knee_db: f32) {
        self.knee_db = knee_db.max(0.0);
    }

    /// Set the post-attack hold time in milliseconds.  `0.0` = no hold.
    #[inline]
    fn set_hold_ms(&mut self, hold_ms: f32) {
        self.hold_samples = (hold_ms.max(0.0) * 0.001 * self.sample_rate) as u32;
    }

    /// Apply a scale factor to the release time constant.
    ///
    /// `scale = 1.0` → base release (no change). `scale = 4.0` → 4× slower
    /// release. The decay coefficient is recomputed as
    /// `coeff = exp(ln(base) / scale)`, which is mathematically equivalent
    /// to multiplying the time constant by `scale`.
    #[inline]
    fn set_release_scale(&mut self, scale: f32) {
        let s = scale.clamp(0.25, 8.0);
        // exp(ln(base)/scale) lengthens TC by factor scale.
        self.release_coeff = (self.log_base_release / s).exp();
        // Update gate to track effective release length.
        let eff_ms = self.base_release_ms * s;
        self.gate_samples = (eff_ms * 0.001 * self.sample_rate) as u32;
    }

    /// Compute the *target* GR multiplier for an instantaneous peak.
    ///
    /// With `knee_db = 0` this is the brickwall ratio `threshold / peak`
    /// when above threshold and `1.0` otherwise.  With `knee_db > 0` a
    /// quadratic interpolation in dB-domain produces a soft transition
    /// across `[T - knee/2, T + knee/2]` so the GR curve is C¹-continuous
    /// at the threshold — eliminating the audible "click" at onset that
    /// hard-knee limiters produce.
    #[inline]
    fn target_gr(&self, abs_peak: f32, threshold: f32) -> f32 {
        if self.knee_db <= 0.0 {
            // Brickwall fallback.
            return if abs_peak > threshold { threshold / abs_peak } else { 1.0 };
        }

        // Knee bounds in linear amplitude.
        let half_knee_lin = (self.knee_db * 0.5 * 0.115_129_25_f32).exp(); // 10^(knee_db/40 * ln10)
        let lower = threshold / half_knee_lin; // T - knee/2  (in dB)
        let upper = threshold * half_knee_lin; // T + knee/2

        if abs_peak <= lower {
            // Fully below knee — no reduction.
            1.0
        } else if abs_peak >= upper {
            // Fully above knee — brickwall ratio.
            threshold / abs_peak
        } else {
            // Inside the knee — quadratic blend in dB domain for smoothness.
            // Reduction in dB at this peak under brickwall:
            //   R = -20*log10(threshold / abs_peak) = 20*log10(abs_peak / threshold)
            // Soft reduction:
            //   R_soft = R * R / (2 * knee_db)
            // Then convert R_soft back to a multiplier:
            //   gr = 10^(-R_soft/20)
            let over_db = 20.0 * (abs_peak / threshold).log10();
            let r_soft = (over_db + self.knee_db * 0.5).powi(2) / (2.0 * self.knee_db);
            // r_soft is the GR depth in dB (always ≥ 0 inside the knee).
            (-r_soft * 0.115_129_25_f32).exp()
        }
    }

    #[inline]
    fn process(&mut self, abs_peak: f32, threshold: f32) -> f32 {
        let gr_required = self.target_gr(abs_peak, threshold);

        if gr_required < self.gr_state {
            // Attack: instantaneous — GR drops to the exact required level.
            self.gr_state        = gr_required;
            self.silence_counter = 0;
            // Arm hold: release is blocked until counter expires.
            self.hold_counter    = self.hold_samples;
        } else if self.hold_counter > 0 {
            // Hold phase: GR stays put, counter decrements.
            self.hold_counter -= 1;
            // Track silence for the gate even while holding.
            if abs_peak < threshold {
                self.silence_counter = self.silence_counter.saturating_add(1);
            } else {
                self.silence_counter = 0;
            }
        } else {
            // Release: exponential recovery toward 1.0.
            // deficit decays by release_coeff each sample.
            let deficit = 1.0 - self.gr_state;
            self.gr_state = 1.0 - deficit * self.release_coeff;

            // Release gate: after one full release TC of consecutive
            // sub-threshold signal, snap GR to unity.  The tail is
            // imperceptible on silence and this prevents infinite lingering.
            if abs_peak < threshold {
                self.silence_counter = self.silence_counter.saturating_add(1);
                if self.silence_counter >= self.gate_samples {
                    self.gr_state = 1.0;
                }
            } else {
                self.silence_counter = 0;
            }
        }

        self.gr_state
    }

    fn reset(&mut self) {
        self.gr_state        = 1.0;
        self.silence_counter = 0;
        self.hold_counter    = 0;
    }
}

// ─── PSR (Peak-to-Short-term-Loudness Ratio) tracker ──────────────────────────

/// Tracks PSR over a 400 ms sliding window via a leaky-integrator on x².
///
/// PSR is the headroom between a fast peak and the medium-term loudness:
///
/// ```text
/// PSR_dB = 20·log10(peak_short / sqrt(power_400ms))
/// ```
///
/// Interpretation:
///
/// | PSR (dB) | Material              | Release scale |
/// |----------|-----------------------|---------------|
/// | < 9      | dense / mastered      | 4×  (slow)    |
/// | 9 – 18   | mixed program         | linear blend  |
/// | > 18     | transient / drums     | 1× (fast)     |
///
/// The mapping follows EBU R128 PSR ranges and FabFilter's "Modern" style
/// behaviour as reverse-engineered from null tests.
struct PsrTracker {
    /// Mean-square accumulator over ~400 ms (BS.1770 short-term window).
    power_400ms: f32,
    power_coeff: f32,
    /// Fast peak follower (5 ms attack, 50 ms release).
    peak_fast: f32,
    peak_attack: f32,
    peak_release: f32,
}

impl PsrTracker {
    fn new(sample_rate: f32) -> Self {
        Self {
            power_400ms:  0.0,
            // 400 ms leaky integrator: τ = 400 ms.
            power_coeff:  time_to_decay_coeff(400.0, sample_rate),
            peak_fast:    0.0,
            peak_attack:  time_to_decay_coeff(5.0,  sample_rate),
            peak_release: time_to_decay_coeff(50.0, sample_rate),
        }
    }

    fn set_sample_rate(&mut self, sample_rate: f32) {
        self.power_coeff  = time_to_decay_coeff(400.0, sample_rate);
        self.peak_attack  = time_to_decay_coeff(5.0,   sample_rate);
        self.peak_release = time_to_decay_coeff(50.0,  sample_rate);
    }

    /// Process one sample, return the PSR-derived release-scale factor in [1.0, 4.0].
    ///
    /// Returns `1.0` for transient/sparse material (fast release preferred),
    /// up to `4.0` for dense material (slow release prevents pumping).
    #[inline]
    fn process(&mut self, abs_input: f32) -> f32 {
        // Update 400 ms mean-square.
        let c = self.power_coeff;
        self.power_400ms = c * self.power_400ms + (1.0 - c) * abs_input * abs_input;

        // Update fast peak follower.
        let coeff = if abs_input > self.peak_fast {
            self.peak_attack
        } else {
            self.peak_release
        };
        self.peak_fast = coeff * self.peak_fast + (1.0 - coeff) * abs_input;

        // Compute PSR in dB (with floor for silence).
        let loudness = self.power_400ms.sqrt().max(SILENCE_LINEAR);
        let peak     = self.peak_fast.max(SILENCE_LINEAR);
        let psr_db   = linear_to_db(peak / loudness);

        // Map PSR → release scale: < 9 dB → 4.0, > 18 dB → 1.0, linear blend.
        // Lower PSR (dense material) → longer release → less pumping.
        let scale = if psr_db <= 9.0 {
            4.0
        } else if psr_db >= 18.0 {
            1.0
        } else {
            // Linear interpolation in dB domain.
            let t = (psr_db - 9.0) / 9.0; // 0..1
            4.0 - 3.0 * t
        };
        scale
    }

    fn reset(&mut self) {
        self.power_400ms = 0.0;
        self.peak_fast   = 0.0;
    }
}

// ─── DetectorBank ────────────────────────────────────────────────────────────

/// Detector bank that computes the gain reduction multiplier needed to keep
/// signal peaks below the threshold.
///
/// `MultiStage` mode uses predictive hold-and-release (instantaneous attack).
/// `Manual` and `Adaptive` modes use traditional envelope followers.
pub struct DetectorBank {
    fast:       Follower,
    medium:     Follower,
    slow:       Follower,
    adaptive:   Follower,
    predictive: PredictiveHold,
    psr:        PsrTracker,

    rms:        RmsEstimator,
    peak_short: Follower, // short peak for crest-factor numerator

    mode:            ReleaseMode,
    sample_rate:     f32,
    /// Base release time in ms (user parameter).
    base_release_ms: f32,
    /// Enable PSR-adaptive release in `MultiStage` mode.
    psr_adaptive:    bool,
}

impl DetectorBank {
    /// Construct a detector bank for the given sample rate.
    pub fn new(sample_rate: f32) -> Self {
        Self {
            fast:       Follower::new(0.01,  1.0,    sample_rate),
            medium:     Follower::new(0.05,  50.0,   sample_rate),
            slow:       Follower::new(0.5,   500.0,  sample_rate),
            adaptive:   Follower::new(0.01,  100.0,  sample_rate),
            predictive: PredictiveHold::new(100.0, sample_rate),
            psr:        PsrTracker::new(sample_rate),
            rms:        RmsEstimator::new(20.0, sample_rate),
            peak_short: Follower::new(0.01, 5.0, sample_rate),
            mode:            ReleaseMode::MultiStage,
            sample_rate,
            base_release_ms: 100.0,
            psr_adaptive:    true,
        }
    }

    /// Update the release mode and user-specified release time.
    pub fn set_mode(&mut self, mode: ReleaseMode, release_ms: f32) {
        self.mode = mode;
        self.base_release_ms = release_ms;
        self.slow.set_times(0.5, release_ms, self.sample_rate);
        self.predictive.set_release(release_ms, self.sample_rate);
    }

    /// Enable/disable PSR-adaptive release scaling (MultiStage mode only).
    ///
    /// When enabled (default), the release time is automatically lengthened
    /// up to 4× on dense program material to prevent pumping, while transient
    /// material keeps the user-set release for snap.
    pub fn set_psr_adaptive(&mut self, enabled: bool) {
        self.psr_adaptive = enabled;
        if !enabled {
            self.predictive.set_release_scale(1.0);
        }
    }

    /// Set the soft-knee width in dB for the predictive (MultiStage) detector.
    ///
    /// `0.0` → brickwall threshold (legacy).  Recommended `0.5..2.0` dB for
    /// transparent mastering — the GR curve becomes C¹-continuous at the
    /// threshold, eliminating onset clicks.
    pub fn set_knee_db(&mut self, knee_db: f32) {
        self.predictive.set_knee_db(knee_db);
    }

    /// Set the post-attack hold time in ms for the predictive detector.
    ///
    /// During hold, release is blocked and GR stays at the attack level.
    /// `1..5 ms` is typical for mastering; up to `50 ms` for vocal-bus
    /// transient preservation.
    pub fn set_hold_ms(&mut self, hold_ms: f32) {
        self.predictive.set_hold_ms(hold_ms);
    }

    /// Process one absolute amplitude sample; return gain multiplier in (0, 1].
    ///
    /// `threshold_linear` is the detection threshold in linear amplitude.
    ///
    /// Returns 1.0 when no gain reduction is needed.
    #[inline]
    pub fn process(&mut self, abs_input: f32, threshold_linear: f32) -> f32 {
        // Update crest factor estimators.
        let rms   = self.rms.process(abs_input);
        let peak  = self.peak_short.process(abs_input);
        let crest_db = linear_to_db((peak / rms).max(SILENCE_LINEAR));

        // Adaptive release: clamped to [1, 2000] ms.
        let crest_norm = ((crest_db - 13.0) / 10.0).clamp(-1.5, 1.5);
        let release_mult = 2.0_f32.powf(-crest_norm);
        let adaptive_release = (self.base_release_ms * release_mult).clamp(1.0, 2000.0);
        self.adaptive.set_times(0.01, adaptive_release, self.sample_rate);

        // Run selected detectors.
        let env = match self.mode {
            ReleaseMode::Manual    => self.slow.process(abs_input),
            ReleaseMode::Adaptive  => self.adaptive.process(abs_input),
            ReleaseMode::MultiStage => {
                // Predictive hold-and-release: attack is instantaneous (GR
                // drops to the exact required level in one sample), release
                // is a single exponential decay back to unity.
                //
                // PSR-adaptive: scale release by program-material density.
                if self.psr_adaptive {
                    let scale = self.psr.process(abs_input);
                    self.predictive.set_release_scale(scale);
                }
                // Returns the GR multiplier directly — skip the env/threshold
                // division below.
                return self.predictive.process(abs_input, threshold_linear);
            }
        };

        // Compute gain: reduce only when envelope exceeds threshold.
        if env > threshold_linear {
            threshold_linear / env
        } else {
            1.0
        }
    }

    /// Reset all envelope states to zero.
    pub fn reset(&mut self) {
        self.fast.reset();
        self.medium.reset();
        self.slow.reset();
        self.adaptive.reset();
        self.predictive.reset();
        self.psr.reset();
        self.rms.reset();
        self.peak_short.reset();
    }
}

// ─── Tests ────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::utils::db_to_linear;

    #[test]
    fn no_reduction_below_threshold() {
        let mut bank = DetectorBank::new(44100.0);
        let threshold = db_to_linear(-3.0);
        // Signal well below threshold.
        let gain = bank.process(db_to_linear(-20.0), threshold);
        assert!((gain - 1.0).abs() < 0.01, "below threshold: gain must be ≈ 1.0, got {gain}");
    }

    #[test]
    fn gain_reduces_above_threshold() {
        let mut bank = DetectorBank::new(44100.0);
        bank.set_mode(ReleaseMode::Manual, 100.0);
        let threshold = db_to_linear(-6.0);
        let hot_signal = db_to_linear(0.0); // full scale

        // Run for enough samples to let the envelope settle.
        let mut gain = 1.0_f32;
        for _ in 0..4410 {
            gain = bank.process(hot_signal, threshold);
        }
        assert!(gain < 0.9, "full-scale signal must be reduced, got gain {gain}");
    }

    #[test]
    fn reset_clears_state() {
        let mut bank = DetectorBank::new(44100.0);
        let threshold = db_to_linear(-6.0);
        for _ in 0..100 {
            bank.process(1.0, threshold);
        }
        bank.reset();
        // After reset, a single quiet sample should produce gain ≈ 1.
        let gain = bank.process(0.001, threshold);
        assert!(gain > 0.99, "after reset gain must be near 1.0, got {gain}");
    }

    /// Verify the slow follower's attack time constant is within 10 % of spec.
    ///
    /// The slow follower uses `attack_ms = 0.5 ms` at 44100 Hz.
    /// Time constant τ = 0.5 ms × 44100 Hz = 22.05 samples.
    /// After τ samples the envelope should be at (1 − e⁻¹) ≈ 63.2 % of the
    /// step input.  We simulate this with the `time_to_decay_coeff` formula
    /// directly and verify the result is within 10 % of the analytical value.
    #[test]
    fn slow_follower_attack_time_constant_within_10_pct() {
        use super::super::utils::time_to_decay_coeff;

        let sample_rate = 44100.0_f32;
        let attack_ms   = 0.5_f32;
        let tau         = attack_ms * 0.001 * sample_rate; // ≈ 22.05 samples
        let tau_int     = tau.round() as usize;

        // Run the IIR formula for exactly τ samples starting from env = 0.
        let alpha = time_to_decay_coeff(attack_ms, sample_rate);
        let mut env = 0.0_f32;
        for _ in 0..tau_int {
            env = alpha * env + (1.0 - alpha) * 1.0;
        }

        let expected   = 1.0_f32 - f32::exp(-1.0);          // ≈ 0.6321
        let err_frac   = (env - expected).abs() / expected;
        assert!(
            err_frac < 0.10,
            "slow attack τ={tau_int}s: expected ≈{expected:.4}, got {env:.4} ({:.1}% error)",
            err_frac * 100.0
        );
    }

    /// Verify the fast follower's release time constant is within 10 % of spec.
    ///
    /// The fast follower uses `release_ms = 1 ms` at 44100 Hz.
    /// Time constant τ = 1 ms × 44100 Hz = 44.1 samples.
    /// Starting from env = 1.0, after τ samples the envelope should be at
    /// e⁻¹ ≈ 36.8 % of the initial value.
    #[test]
    fn fast_follower_release_time_constant_within_10_pct() {
        use super::super::utils::time_to_decay_coeff;

        let sample_rate  = 44100.0_f32;
        let release_ms   = 1.0_f32;
        let tau          = release_ms * 0.001 * sample_rate; // ≈ 44.1 samples
        let tau_int      = tau.round() as usize;

        let alpha = time_to_decay_coeff(release_ms, sample_rate);
        let mut env = 1.0_f32;
        for _ in 0..tau_int {
            env = alpha * env + (1.0 - alpha) * 0.0; // decay to silence
        }

        let expected  = f32::exp(-1.0);                      // ≈ 0.3679
        let err_frac  = (env - expected).abs() / expected;
        assert!(
            err_frac < 0.10,
            "fast release τ={tau_int}s: expected ≈{expected:.4}, got {env:.4} ({:.1}% error)",
            err_frac * 100.0
        );
    }

    /// Verify that gain monotonically decreases during the attack phase, and
    /// monotonically increases during the release phase.
    #[test]
    fn gain_attack_and_release_are_monotonic() {
        let mut bank = DetectorBank::new(44100.0);
        bank.set_mode(ReleaseMode::Manual, 200.0);
        let threshold = db_to_linear(-6.0);

        // ── Attack phase: full-scale input → gain should decrease. ──────────
        let mut prev = 1.0_f32;
        let mut violations = 0_u32;
        for _ in 0..2000 {
            let g = bank.process(1.0, threshold);
            if g > prev + 1e-5 { violations += 1; }
            prev = g;
        }
        assert!(violations < 5, "attack: {violations} out-of-order gain steps");

        // ── Release phase: silence → gain should increase. ──────────────────
        prev = bank.process(0.0, threshold);
        violations = 0;
        for _ in 0..44100 {
            let g = bank.process(0.0, threshold);
            if g < prev - 1e-5 { violations += 1; }
            prev = g;
        }
        assert!(violations < 5, "release: {violations} out-of-order gain steps");

        // After 1 s of silence the gain should have substantially recovered.
        assert!(prev > 0.7, "gain after 1 s release must be > 0.7, got {prev:.4}");
    }

    /// Adaptive mode must not panic on impulsive or silent input.
    ///
    /// This test drives the adaptive detector through patterns that stress the
    /// crest-factor estimator (impulse train, silence, sustained tone) and
    /// verifies that gain remains in the valid range (0, 1].
    #[test]
    fn adaptive_mode_stays_in_range() {
        let mut bank = DetectorBank::new(44100.0);
        bank.set_mode(ReleaseMode::Adaptive, 200.0);
        let threshold = db_to_linear(-6.0);

        // Sparse impulse train.
        for i in 0..4410_usize {
            let amp = if i % 441 == 0 { 1.0_f32 } else { 0.0 };
            let g = bank.process(amp, threshold);
            assert!(g > 0.0 && g <= 1.0,
                "adaptive gain out of range at impulse train sample {i}: {g}");
        }

        // Sustained tone near threshold.
        for i in 0..4410_usize {
            let g = bank.process(0.7, threshold);
            assert!(g > 0.0 && g <= 1.0,
                "adaptive gain out of range at sustained sample {i}: {g}");
        }

        // Extended silence (release phase).
        for i in 0..8820_usize {
            let g = bank.process(0.0, threshold);
            assert!(g > 0.0 && g <= 1.001,
                "adaptive gain out of range at silence sample {i}: {g}");
        }
    }

    /// The adaptive crest-factor formula produces release multipliers in the
    /// correct direction: high crest → multiplier < 1 (shorter release),
    /// low crest → multiplier > 1 (longer release).
    ///
    /// Tested directly against the math, not through the full bank.
    #[test]
    fn adaptive_release_multiplier_direction() {
        // High crest factor (e.g., impulse-heavy material): crest_db = 25 dB > 13
        let high_crest_db = 25.0_f32;
        let crest_norm_h  = ((high_crest_db - 13.0) / 10.0).clamp(-1.5, 1.5);
        let mult_h        = 2.0_f32.powf(-crest_norm_h);
        assert!(mult_h < 1.0,
            "high crest → release multiplier must be < 1; got {mult_h:.4}");

        // Low crest factor (sustained drone): crest_db = 3 dB < 13
        let low_crest_db  = 3.0_f32;
        let crest_norm_l  = ((low_crest_db - 13.0) / 10.0).clamp(-1.5, 1.5);
        let mult_l        = 2.0_f32.powf(-crest_norm_l);
        assert!(mult_l > 1.0,
            "low crest → release multiplier must be > 1; got {mult_l:.4}");

        // High crest → shorter release than low crest.
        assert!(mult_h < mult_l,
            "high-crest multiplier ({mult_h:.4}) must be less than low-crest ({mult_l:.4})");
    }
}
