//! Output audition / monitoring routing modes.
//!
//! Provides Normal, Delta, Unity-Gain, and Bypass modes.
//! All modes are latency-compensated via a delay line so that switching
//! between modes does not introduce sample-position glitches in DAW
//! recordings or mix comparisons.
//!
//! # Mode descriptions
//!
//! | Mode       | Output formula                          | Use case                      |
//! |------------|-----------------------------------------|-------------------------------|
//! | Normal     | `out = limited(in)`                     | Standard use                  |
//! | Delta      | `out = in[delayed] − limited(in)`       | Diagnostic — hear GR artefact |
//! | UnityGain  | `out = limited(in) × LUFS-match-trim`  | Honest A/B without loudness   |
//! | Bypass     | `out = in[delayed]` (latency-matched)   | True bypass with no click     |
//!
//! The `in[delayed]` notation means the input delayed by exactly the plugin's
//! reported latency so Bypass and Delta are sample-accurate.
//!
//! # Latency compensation
//!
//! The `Router` owns a circular delay buffer of depth `max_latency`.
//! On each sample, it writes the raw input and reads the delayed version.
//! `max_latency` is set at construction to accommodate the largest possible
//! oversampler + lookahead latency.

/// Output routing mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoutingMode {
    Normal,
    Delta,
    UnityGain,
    Bypass,
}

// ─── Delay line ───────────────────────────────────────────────────────────────

/// Fixed-capacity circular delay line for one channel.
struct DelayLine {
    buf:   Vec<f32>,
    read:  usize,
    write: usize,
    delay: usize,
}

impl DelayLine {
    fn new(max_delay_samples: usize) -> Self {
        Self {
            buf:   vec![0.0_f32; max_delay_samples + 1],
            read:  0,
            write: 0,
            delay: 0,
        }
    }

    /// Set the active delay in samples. Resets buffer state.
    fn set_delay(&mut self, samples: usize) {
        debug_assert!(samples < self.buf.len());
        self.delay = samples;
        self.buf.fill(0.0);
        self.read  = 0;
        self.write = samples % self.buf.len();
    }

    /// Push one sample; return the sample delayed by `delay` samples.
    ///
    /// When delay is 0 this is a pure passthrough — no buffer involvement.
    #[inline]
    fn process(&mut self, input: f32) -> f32 {
        if self.delay == 0 {
            return input;
        }
        let cap = self.buf.len();
        let out = self.buf[self.read];
        self.buf[self.write] = input;
        self.read  = (self.read  + 1) % cap;
        self.write = (self.write + 1) % cap;
        out
    }

    fn reset(&mut self) {
        self.buf.fill(0.0);
        self.read  = 0;
        self.write = self.delay % self.buf.len();
    }
}

// ─── Router ───────────────────────────────────────────────────────────────────

/// Stereo output router with latency compensation.
///
/// Maintains a latency-matched delay line for the raw (pre-limiter) signal
/// so that all routing modes are sample-accurate.
pub struct Router {
    mode: RoutingMode,

    /// Latency-match delay line — L channel.
    delay_l: DelayLine,
    /// Latency-match delay line — R channel.
    delay_r: DelayLine,

    /// LUFS-M trim gain for UnityGain mode.
    /// Updated by the metering engine at a slower rate.
    unity_gain_trim: f32,

    /// Current plugin latency in samples.
    latency_samples: usize,
}

impl Router {
    /// Create a router.
    ///
    /// # Arguments
    /// * `max_latency` — maximum latency the plugin will ever report (samples).
    ///   Sized for largest oversampling ratio + maximum lookahead.
    pub fn new(max_latency: usize) -> Self {
        Self {
            mode:            RoutingMode::Normal,
            delay_l:         DelayLine::new(max_latency),
            delay_r:         DelayLine::new(max_latency),
            unity_gain_trim: 1.0,
            latency_samples: 0,
        }
    }

    /// Update the delay length to match the current plugin latency.
    ///
    /// Must be called from `initialize()` or when latency changes.
    /// **No allocation** — the delay line is already sized to `max_latency`.
    pub fn set_latency(&mut self, samples: usize) {
        self.latency_samples = samples;
        self.delay_l.set_delay(samples);
        self.delay_r.set_delay(samples);
    }

    /// Set the routing mode.
    pub fn set_mode(&mut self, mode: RoutingMode) {
        self.mode = mode;
    }

    /// Update the Unity-Gain trim factor.
    ///
    /// Should be called periodically by the metering engine with the ratio
    /// `LUFS_M_input / LUFS_M_output`.
    pub fn set_unity_gain_trim(&mut self, trim: f32) {
        self.unity_gain_trim = trim.clamp(0.1, 10.0);
    }

    /// Route one stereo sample pair.
    ///
    /// # Arguments
    /// * `raw_l`, `raw_r`       — input samples *before* limiting.
    /// * `limited_l`, `limited_r` — samples *after* the full gain chain.
    ///
    /// Returns `(out_l, out_r)`.
    #[inline]
    pub fn process(
        &mut self,
        raw_l: f32,
        raw_r: f32,
        limited_l: f32,
        limited_r: f32,
    ) -> (f32, f32) {
        // Always push raw signal into the delay line for latency match.
        let delayed_l = self.delay_l.process(raw_l);
        let delayed_r = self.delay_r.process(raw_r);

        match self.mode {
            RoutingMode::Normal => (limited_l, limited_r),
            RoutingMode::Delta  => (delayed_l - limited_l, delayed_r - limited_r),
            RoutingMode::UnityGain => {
                let t = self.unity_gain_trim;
                (limited_l * t, limited_r * t)
            }
            RoutingMode::Bypass => (delayed_l, delayed_r),
        }
    }

    /// Reset all delay-line state.
    pub fn reset(&mut self) {
        self.delay_l.reset();
        self.delay_r.reset();
    }
}

// ─── Tests ────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_mode_passes_limited_signal() {
        let mut router = Router::new(512);
        router.set_mode(RoutingMode::Normal);
        let (l, r) = router.process(1.0, 1.0, 0.5, 0.6);
        assert!((l - 0.5).abs() < 1e-5);
        assert!((r - 0.6).abs() < 1e-5);
    }

    #[test]
    fn bypass_is_latency_matched() {
        let delay = 4_usize;
        let mut router = Router::new(64);
        router.set_latency(delay);
        router.set_mode(RoutingMode::Bypass);

        // Push 1.0 at sample 0, then silence.
        let _ = router.process(1.0, 0.0, 0.0, 0.0);
        for _ in 1..delay {
            router.process(0.0, 0.0, 0.0, 0.0);
        }
        // The 1.0 should emerge after exactly `delay` samples.
        let (out_l, _) = router.process(0.0, 0.0, 0.0, 0.0);
        assert!(
            out_l.abs() > 0.9,
            "bypass must delay by latency ({delay} samples), got {out_l}"
        );
    }

    #[test]
    fn delta_mode_outputs_difference() {
        let mut router = Router::new(8);
        router.set_latency(0); // zero latency for this test
        router.set_mode(RoutingMode::Delta);

        let (delta_l, _) = router.process(1.0, 0.0, 0.7, 0.0);
        // With zero latency, delayed = raw = 1.0; limited = 0.7 → delta = 0.3.
        assert!(
            (delta_l - 0.3).abs() < 1e-5,
            "delta must be raw - limited, got {delta_l}"
        );
    }
}
