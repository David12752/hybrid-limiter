//! TPDF dither and noise shaping.
//!
//! Dither randomises the quantisation error so it becomes spectrally flat noise
//! rather than correlated distortion. Noise shaping pushes that flat noise into
//! frequency regions where hearing is less sensitive.
//!
//! # Modes
//!
//! | Mode    | Description                                               |
//! |---------|-----------------------------------------------------------|
//! | Off     | Pass through. Use for 32-bit float sessions.             |
//! | Tpdf    | TPDF dither only — two independent PRNGs summed.         |
//! | TpdfNs9 | TPDF + 9th-order IIR noise shaper (POW-r style).         |
//! | Auto    | Off for float, TpdfNs9 for 16/24-bit integer target.     |
//!
//! # TPDF
//!
//! Triangular PDF dither is produced by summing two independent uniform PRNGs.
//! The result has a triangular probability distribution that decorrelates the
//! quantisation error without adding correlated noise.
//!
//! Amplitude: ±1 LSB at the target bit depth (2 LSB peak-to-peak).
//!
//! # Noise shaper
//!
//! IIR error-feedback architecture:
//! ```text
//! quantised[n]  = round(input[n] + shaped_error[n])
//! error[n]      = input[n] - quantised[n]
//! shaped_error[n+1] = sum_{k=1}^{9} h[k] * error[n+1-k]
//! ```
//!
//! The 9-tap feedback coefficients `h[k]` are stored in
//! `filter_coefficients::NOISE_SHAPE_COEFFS_*`.
//!
//! # Reference
//!
//! Lipshitz, S.P., Vanderkooy, J. (1992). "Pulse-Code Modulation for
//! High-Quality Sound Recording".  AES preprint 3404.

use super::filter_coefficients::NOISE_SHAPE_COEFFS_44100;

/// Dither mode selector.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DitherMode {
    Off,
    Tpdf,
    TpdfNs9,
    Auto,
}

// ─── PRNG ────────────────────────────────────────────────────────────────────

/// Fast 32-bit xorshift PRNG — zero-allocation, lock-free, deterministic.
struct Xorshift32 {
    state: u32,
}

impl Xorshift32 {
    const fn new(seed: u32) -> Self { Self { state: seed } }

    #[inline]
    fn next(&mut self) -> u32 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.state = x;
        x
    }

    /// Output in [-1, +1) range (normalised from u32).
    #[inline]
    fn next_f32(&mut self) -> f32 {
        // Map u32 to [-1, +1) by treating the value as a fixed-point number.
        (self.next() as f32) / (u32::MAX as f32 + 1.0) * 2.0 - 1.0
    }
}

// ─── Dither struct ───────────────────────────────────────────────────────────

/// TPDF dither and optional noise shaping (one instance per channel).
pub struct Dither {
    mode:         DitherMode,
    /// PRNG A — first triangle source.
    rng_a:        Xorshift32,
    /// PRNG B — second triangle source (independent seed for triangular PDF).
    rng_b:        Xorshift32,
    /// Amplitude of 1 LSB at the target bit depth (in normalised float).
    lsb_amp:      f32,
    /// Error feedback history: `err[k]` = error k samples ago.
    err:          [f32; 9],
    /// Write pointer into the circular error buffer.
    err_ptr:      usize,
    /// Pre-selected noise shaping coefficients (borrow of static array).
    ns_coeffs:    [f32; 9],
}

impl Dither {
    /// Construct a dither stage for the given sample rate and target bit depth.
    ///
    /// # Arguments
    /// * `sample_rate` — used to select appropriate noise shaping coefficients.
    /// * `bit_depth`   — target integer bit depth (16 or 24 typical); 0 = float.
    pub fn new(sample_rate: f32, bit_depth: u32) -> Self {
        let lsb_amp = if bit_depth == 0 {
            0.0
        } else {
            1.0 / (1u64 << (bit_depth - 1)) as f32
        };

        // Select noise shaping coefficients appropriate to the sample rate.
        // Phase 2: add 48 kHz and higher-rate variants.
        let ns_coeffs = NOISE_SHAPE_COEFFS_44100;
        let _ = sample_rate; // used once generate_filters.py fills real coefficients

        Self {
            mode:    DitherMode::Off,
            rng_a:   Xorshift32::new(0xDEAD_BEEF),
            rng_b:   Xorshift32::new(0xCAFE_F00D),
            lsb_amp,
            err:     [0.0; 9],
            err_ptr: 0,
            ns_coeffs,
        }
    }

    /// Set the dither mode at runtime.
    pub fn set_mode(&mut self, mode: DitherMode) {
        self.mode = mode;
    }

    /// Set the 1-LSB amplitude for a given bit depth.
    pub fn set_bit_depth(&mut self, bit_depth: u32) {
        self.lsb_amp = if bit_depth == 0 {
            0.0
        } else {
            1.0 / (1u64 << (bit_depth - 1)) as f32
        };
    }

    /// Process one sample.
    ///
    /// Returns the sample with dither (and optional noise shaping) applied.
    #[inline]
    pub fn process(&mut self, input: f32) -> f32 {
        match self.mode {
            DitherMode::Off  => input,
            DitherMode::Tpdf => input + self.tpdf_sample(),
            DitherMode::TpdfNs9 => {
                let noise = self.tpdf_sample();
                self.noise_shaped(input, noise)
            }
            DitherMode::Auto => input, // Auto resolved at init; handled outside
        }
    }

    /// Reset error feedback state (call on transport restart).
    pub fn reset(&mut self) {
        self.err.fill(0.0);
        self.err_ptr = 0;
    }

    // ── Internal ─────────────────────────────────────────────────────────────

    /// One TPDF dither sample: sum of two uniform PRNGs → triangular PDF.
    #[inline]
    fn tpdf_sample(&mut self) -> f32 {
        let a = self.rng_a.next_f32();
        let b = self.rng_b.next_f32();
        // Scale to ±1 LSB peak.
        (a + b) * 0.5 * self.lsb_amp
    }

    /// Apply IIR noise-shaping error feedback around the dithered sample.
    #[inline]
    fn noise_shaped(&mut self, input: f32, dither_noise: f32) -> f32 {
        // Accumulate shaped error from the IIR feedback loop.
        let mut shaped_err = 0.0_f32;
        for k in 0..9 {
            let idx = (self.err_ptr + 9 - k - 1) % 9;
            shaped_err += self.ns_coeffs[k] * self.err[idx];
        }

        let dithered = input + dither_noise + shaped_err;
        // In a real integer converter, we would round to the nearest LSB here.
        // In float output, we pass through (quantisation happens in the DAW exporter).
        let quantised = (dithered / self.lsb_amp).round() * self.lsb_amp;

        // Update error feedback history.
        let error = dithered - quantised;
        self.err[self.err_ptr] = error;
        self.err_ptr = (self.err_ptr + 1) % 9;

        quantised
    }
}

// ─── Tests ────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_mode_is_identity() {
        let mut d = Dither::new(44100.0, 24);
        d.set_mode(DitherMode::Off);
        let input = 0.5_f32;
        assert_eq!(d.process(input), input);
    }

    #[test]
    fn tpdf_adds_small_noise() {
        let mut d = Dither::new(44100.0, 24);
        d.set_mode(DitherMode::Tpdf);
        let input = 0.5_f32;
        let out   = d.process(input);
        // Noise must be within ±1 LSB of 24-bit audio.
        let lsb = 1.0 / (1u64 << 23) as f32;
        let diff = (out - input).abs();
        assert!(
            diff <= lsb * 1.1,
            "TPDF must add at most 1 LSB ({lsb:.2e}), got diff {diff:.2e}"
        );
    }

    #[test]
    fn xorshift_is_deterministic() {
        let mut rng1 = Xorshift32::new(42);
        let mut rng2 = Xorshift32::new(42);
        for _ in 0..1000 {
            assert_eq!(rng1.next(), rng2.next());
        }
    }

    #[test]
    fn xorshift_outputs_vary() {
        let mut rng = Xorshift32::new(1);
        let a = rng.next_f32();
        let b = rng.next_f32();
        assert!((a - b).abs() > 1e-6, "consecutive PRNG outputs must differ");
    }
}
