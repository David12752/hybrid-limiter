//! Polyphase FIR oversampler.
//!
//! Implements up/down-sampling using true polyphase decomposition of
//! Kaiser-windowed FIR lowpass filters. Supports ratios 1x, 2x, 4x, 8x,
//! 16x, 32x.
//!
//! # Algorithm -- polyphase decomposition
//!
//! Given a prototype lowpass filter `H[z]` of length `N` and oversampling
//! ratio `R`, decompose into `R` polyphase branches:
//!
//! ```text
//! E_k[j] = h[k + j*R]   for  k = 0...R-1,  j = 0...M-1,  M = N/R
//! ```
//!
//! ## Upsampling
//!
//! For each input sample x\[n\], produce R output samples:
//! ```text
//! y[n*R + k] = sum_{j=0}^{M-1}  h[k + j*R] * x[n-j]
//! ```
//! Coefficients `COEFFS_NX` are pre-scaled by R (see `generate_filters.py`)
//! so each polyphase branch sums to ~1.0 -- correct DC gain without extra scaling.
//!
//! ## Downsampling
//!
//! Push every oversampled sample into a delay line. On every R-th input,
//! compute the full N-tap FIR dot product then divide by R (because the
//! prototype has total DC gain = R):
//! ```text
//! y[m] = (1/R) * sum_{j=0}^{N-1}  h[j] * x[m*R - j]
//! ```
//!
//! Both functions are strictly allocation-free after construction.
//!
//! # Latency
//!
//! One-way group delay : `(N-1) / 2 / R` original-rate samples (integer division).
//! Round-trip (up+down): `(N-1) / R` original-rate samples.
//!
//! # Reference
//!
//! Vaidyanathan, P.P. (1993). *Multirate Systems and Filter Banks*.
//! Prentice Hall, Chapter 4.

use super::filter_coefficients;

// ---- OversampleRatio --------------------------------------------------------

/// Oversampling ratio selector.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OversampleRatio {
    /// Pass-through, no oversampling.
    X1  = 1,
    /// 2x oversampling.
    X2  = 2,
    /// 4x oversampling (minimum for ITU-R BS.1770-4 true-peak compliance).
    X4  = 4,
    /// 8x oversampling.
    X8  = 8,
    /// 16x oversampling.
    X16 = 16,
    /// 32x oversampling. Maximum quality, highest CPU cost.
    X32 = 32,
}

impl OversampleRatio {
    /// Ratio as `usize`.
    #[inline] pub fn as_usize(self) -> usize { self as usize }
    /// Ratio as `u32`.
    #[inline] pub fn as_u32(self)   -> u32   { self as u32   }
}

// ---- Coefficient helper -----------------------------------------------------

/// Return the static prototype FIR coefficients for `ratio`.
#[inline]
fn get_coeffs(ratio: OversampleRatio) -> &'static [f32] {
    match ratio {
        OversampleRatio::X1  => &[],
        OversampleRatio::X2  => filter_coefficients::COEFFS_2X,
        OversampleRatio::X4  => filter_coefficients::COEFFS_4X,
        OversampleRatio::X8  => filter_coefficients::COEFFS_8X,
        OversampleRatio::X16 => filter_coefficients::COEFFS_16X,
        OversampleRatio::X32 => filter_coefficients::COEFFS_32X,
    }
}

// ---- Oversampler ------------------------------------------------------------

/// Polyphase FIR oversampler -- allocation-free after construction.
///
/// Two separate circular delay lines are maintained:
/// - `delay_up`   : holds `branch_len = N/R` input-rate samples for the upsampler.
/// - `delay_down` : holds `filter_len = N`   oversampled samples for the downsampler.
///
/// `set_ratio()` zeroes the delay lines and resets phase counters without
/// any heap allocation.
pub struct Oversampler {
    /// Currently active ratio.
    ratio: OversampleRatio,

    // -- Upsampler state -------------------------------------------------------
    /// Circular delay line for input-rate history (capacity = max_filter_len).
    /// Only the first `branch_len` entries are active.
    delay_up: Vec<f32>,
    /// Write cursor for `delay_up`; wraps modulo `branch_len`.
    write_pos_up: usize,

    // -- Downsampler state -----------------------------------------------------
    /// Circular delay line for oversampled-rate history (capacity = max_filter_len).
    /// All `filter_len` entries are active.
    delay_down: Vec<f32>,
    /// Write cursor for `delay_down`; wraps modulo `filter_len`.
    write_pos_down: usize,
    /// Phase counter (0..ratio-1). An output sample is produced when this is 0.
    down_phase: usize,

    // -- Shared metadata -------------------------------------------------------
    /// Total taps in the prototype filter for the current ratio (N).
    filter_len: usize,
    /// Taps per polyphase branch (M = N / R).
    branch_len: usize,
    /// Largest ratio this instance was constructed for.
    max_ratio: u32,
}

impl Oversampler {
    /// Construct a new `Oversampler` with pre-allocated delay lines.
    ///
    /// Both internal buffers are sized to `max_filter_len` floats so that
    /// no reallocation ever occurs, regardless of which ratio is later
    /// chosen via `set_ratio()`.
    ///
    /// # Arguments
    /// * `max_ratio`       -- largest oversampling ratio that may be requested.
    /// * `_max_block_size` -- reserved for future SIMD staging; currently unused.
    pub fn new(max_ratio: u32, _max_block_size: usize) -> Self {
        let cap = filter_coefficients::max_filter_len_for_ratio(max_ratio).max(1);
        Self {
            ratio:          OversampleRatio::X1,
            delay_up:       vec![0.0_f32; cap],
            write_pos_up:   0,
            delay_down:     vec![0.0_f32; cap],
            write_pos_down: 0,
            down_phase:     0,
            filter_len:     0,
            branch_len:     0,
            max_ratio,
        }
    }

    /// Select a new oversampling ratio at runtime.
    ///
    /// Zeroes both delay lines and resets all phase counters. **No heap
    /// allocation occurs** -- delay line capacity was fixed at `new()`.
    pub fn set_ratio(&mut self, ratio: OversampleRatio) {
        self.ratio = ratio;
        if ratio == OversampleRatio::X1 {
            self.filter_len = 0;
            self.branch_len = 0;
        } else {
            self.filter_len = filter_coefficients::filter_len_for_ratio(ratio.as_u32());
            self.branch_len = self.filter_len / ratio.as_usize();
        }
        // Zero only the active portion (the rest is already inert).
        let m = self.branch_len.max(1);
        let n = self.filter_len.max(1);
        self.delay_up[..m].fill(0.0);
        self.delay_down[..n].fill(0.0);
        self.write_pos_up   = 0;
        self.write_pos_down = 0;
        self.down_phase     = 0;
    }

    /// Upsample `input` by the current ratio into `output`.
    ///
    /// `output.len()` must equal `input.len() * ratio`. For ratio 1x this is
    /// a zero-copy pass-through. For all higher ratios the full polyphase FIR
    /// convolution is applied -- no zero-stuffing artefacts.
    pub fn upsample(&mut self, input: &[f32], output: &mut [f32]) {
        debug_assert_eq!(
            output.len(),
            input.len() * self.ratio.as_usize(),
            "upsample: output must be ratio * input length"
        );

        if self.ratio == OversampleRatio::X1 {
            output.copy_from_slice(input);
            return;
        }

        let r      = self.ratio.as_usize();
        let m      = self.branch_len;
        let coeffs = get_coeffs(self.ratio);

        for (n, &x) in input.iter().enumerate() {
            // Write x[n] into the input-rate circular delay line.
            self.delay_up[self.write_pos_up] = x;
            self.write_pos_up = (self.write_pos_up + 1) % m;

            // For each polyphase branch k, generate one output sample:
            //   y[n*R + k] = sum_{j=0}^{M-1}  h[k + j*R] * x[n-j]
            //
            // After advancing write_pos_up, x[n] is at (write_pos_up-1+M)%M,
            // x[n-1] is one step further back, etc.
            for k in 0..r {
                let mut acc = 0.0_f32;
                for j in 0..m {
                    let h   = coeffs[k + j * r];
                    let idx = (self.write_pos_up + m - 1 - j) % m;
                    acc    += h * self.delay_up[idx];
                }
                output[n * r + k] = acc;
            }
        }
    }

    /// Downsample `input` by the current ratio into `output`.
    ///
    /// `input.len()` must equal `output.len() * ratio`. For ratio 1x this is
    /// a zero-copy pass-through. For all higher ratios a full N-tap
    /// anti-aliasing FIR is applied before decimation.
    pub fn downsample(&mut self, input: &[f32], output: &mut [f32]) {
        debug_assert_eq!(
            input.len(),
            output.len() * self.ratio.as_usize(),
            "downsample: input must be ratio * output length"
        );

        if self.ratio == OversampleRatio::X1 {
            output.copy_from_slice(input);
            return;
        }

        let r      = self.ratio.as_usize();
        let n_len  = self.filter_len;
        let coeffs = get_coeffs(self.ratio);
        // Divide by R to correct for prototype DC gain = R (generator scales by R).
        let inv_r  = 1.0_f32 / r as f32;
        let mut out_idx = 0_usize;

        for &x in input {
            // Push oversampled sample into the downsampler delay line.
            self.delay_down[self.write_pos_down] = x;
            self.write_pos_down = (self.write_pos_down + 1) % n_len;

            // On the FIRST sample of each group of R, compute one decimated output:
            //   y[m] = (1/R) * sum_{j=0}^{N-1} h[j] * x[m*R - j]
            // This gives correct causal FIR decimation with phase aligned to the
            // first (most recent) sample of each group.
            if self.down_phase == 0 {
                let wp  = self.write_pos_down;
                let mut acc = 0.0_f32;
                for (j, &coeff) in coeffs.iter().enumerate() {
                    let idx = (wp + n_len - 1 - j) % n_len;
                    acc    += coeff * self.delay_down[idx];
                }
                output[out_idx] = acc * inv_r;
                out_idx += 1;
            }
            self.down_phase = (self.down_phase + 1) % r;
        }

        debug_assert_eq!(
            out_idx,
            output.len(),
            "downsample: phase accounting error -- produced {} outputs, expected {}",
            out_idx,
            output.len()
        );
    }

    /// Group delay introduced by one pass through the oversampler FIR,
    /// expressed in **original-rate** samples.
    ///
    /// This is the ONE-WAY latency. The ROUND-TRIP latency (up then down) is
    /// `2 * latency_samples()` and must be reported to the host in `initialize()`.
    pub fn latency_samples(&self) -> u32 {
        if self.filter_len == 0 {
            return 0;
        }
        // A linear-phase FIR of length N has group delay (N-1)/2 samples at
        // the oversampled rate. Dividing by ratio converts to original-rate.
        (self.filter_len as u32 - 1) / 2 / self.ratio.as_u32()
    }

    /// Reset all delay-line state to zero (call on transport stop/start).
    pub fn reset(&mut self) {
        let m = self.branch_len.max(1);
        let n = self.filter_len.max(1);
        self.delay_up[..m].fill(0.0);
        self.delay_down[..n].fill(0.0);
        self.write_pos_up   = 0;
        self.write_pos_down = 0;
        self.down_phase     = 0;
    }

    /// Currently active oversampling ratio.
    #[inline]
    pub fn ratio(&self) -> OversampleRatio { self.ratio }
}

// ---- Tests ------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI;

    // ---- basic contract tests (Phase 0 carry-over) --------------------------

    #[test]
    fn upsample_1x_is_identity() {
        let mut osr = Oversampler::new(32, 256);
        osr.set_ratio(OversampleRatio::X1);
        let input  = [0.1_f32, 0.2, -0.3, 0.4];
        let mut output = [0.0_f32; 4];
        osr.upsample(&input, &mut output);
        assert_eq!(&input, &output);
    }

    #[test]
    fn downsample_1x_is_identity() {
        let mut osr = Oversampler::new(32, 256);
        osr.set_ratio(OversampleRatio::X1);
        let input  = [0.1_f32, 0.2, -0.3, 0.4];
        let mut output = [0.0_f32; 4];
        osr.downsample(&input, &mut output);
        assert_eq!(&input, &output);
    }

    #[test]
    fn upsample_4x_output_length() {
        let mut osr = Oversampler::new(32, 256);
        osr.set_ratio(OversampleRatio::X4);
        let input  = vec![0.0_f32; 64];
        let mut output = vec![0.0_f32; 256];
        osr.upsample(&input, &mut output); // must not panic
    }

    #[test]
    fn set_ratio_does_not_reallocate() {
        // Verifies no panic / memory corruption across all ratio transitions.
        let mut osr = Oversampler::new(32, 256);
        for &ratio in &[
            OversampleRatio::X1,
            OversampleRatio::X2,
            OversampleRatio::X4,
            OversampleRatio::X8,
            OversampleRatio::X16,
            OversampleRatio::X32,
        ] {
            osr.set_ratio(ratio);
            assert_eq!(osr.ratio, ratio);
        }
    }

    // ---- Phase 1: correctness tests -----------------------------------------

    #[test]
    fn latency_samples_nonzero_for_oversampled_ratios() {
        // For any ratio > 1x, the polyphase FIR introduces measurable latency.
        for &ratio in &[
            OversampleRatio::X2,
            OversampleRatio::X4,
            OversampleRatio::X8,
            OversampleRatio::X16,
            OversampleRatio::X32,
        ] {
            let mut osr = Oversampler::new(32, 256);
            osr.set_ratio(ratio);
            assert!(
                osr.latency_samples() > 0,
                "ratio {:?}: expected non-zero latency, got 0",
                ratio
            );
        }
    }

    #[test]
    fn upsample_passband_sine_amplitude_preserved() {
        // A low-frequency sine (1% of Nyquist) is well within the 4x passband
        // (edge at ~23.8% of original Nyquist). After the filter's group-delay
        // warmup, each output sample cluster should have peak amplitude ~1.0.
        let mut osr = Oversampler::new(4, 1024);
        osr.set_ratio(OversampleRatio::X4);

        let n_orig    = 512_usize;
        let freq_norm = 0.01_f32; // 1% of original Nyquist
        let input: Vec<f32> = (0..n_orig)
            .map(|i| (2.0 * PI * freq_norm * i as f32).sin())
            .collect();

        let mut upsampled = vec![0.0_f32; n_orig * 4];
        osr.upsample(&input, &mut upsampled);

        // Skip group-delay warmup (one-way latency in oversampled samples).
        let lat_os = osr.latency_samples() as usize * 4;
        let start  = lat_os + 32;
        let end    = upsampled.len() - 32;

        let peak: f32 = upsampled[start..end]
            .iter()
            .map(|&s| s.abs())
            .fold(0.0_f32, f32::max);

        assert!(
            peak > 0.9 && peak < 1.1,
            "passband sine peak after upsample should be ~1.0, got {peak:.4}"
        );
    }

    #[test]
    fn downsample_stopband_sine_is_attenuated() {
        // A signal at 1.5x the original Nyquist is well inside the stopband
        // (passband edge is at 0.95/R = 23.75% of oversampled Nyquist for 4x).
        // After downsampling it must be attenuated by > 40 dB.
        let mut osr = Oversampler::new(4, 2048);
        osr.set_ratio(OversampleRatio::X4);

        let n_os   = 2048_usize;
        let n_orig = n_os / 4;
        // Normalised to oversampled Nyquist: 0.375 (1.5x original Nyquist / 4).
        let freq_os = 0.375_f32;
        let input: Vec<f32> = (0..n_os)
            .map(|i| (2.0 * PI * freq_os * i as f32).sin())
            .collect();

        let mut output = vec![0.0_f32; n_orig];
        osr.downsample(&input, &mut output);

        // RMS of a unity sine = 1/sqrt(2).
        let in_rms = 0.5_f32.sqrt();

        let skip = (osr.latency_samples() as usize + 4).min(n_orig / 2);
        let out_rms: f32 = {
            let vals = &output[skip..];
            (vals.iter().map(|&s| s * s).sum::<f32>() / vals.len() as f32).sqrt()
        };

        let atten_db = 20.0 * (out_rms / in_rms.max(1e-9)).max(1e-9).log10();
        assert!(
            atten_db < -40.0,
            "stopband alias should be > 40 dB down, got {atten_db:.1} dB"
        );
    }

    #[test]
    fn round_trip_amplitude_preserved() {
        // Up then immediately down on a low-frequency sine. After filter
        // warmup the OUTPUT RMS must be within 3 % of the INPUT RMS.
        //
        // Note: the FIR group delay is non-integer (e.g. 15.875 original-rate
        // samples for 4x/128-tap), so a sample-by-sample phase comparison is
        // unreliable. An RMS-amplitude check is the correct assertion here.
        let mut osr = Oversampler::new(4, 2048);
        osr.set_ratio(OversampleRatio::X4);

        let n_orig  = 1024_usize;
        let freq_nm = 0.01_f32; // well within the 4x passband

        let input: Vec<f32> = (0..n_orig)
            .map(|i| (2.0 * PI * freq_nm * i as f32).sin())
            .collect();

        let mut upsampled   = vec![0.0_f32; n_orig * 4];
        let mut downsampled = vec![0.0_f32; n_orig];
        osr.upsample(&input, &mut upsampled);
        osr.downsample(&upsampled, &mut downsampled);

        // Skip the filter warmup region generously.
        let skip = 64_usize;
        let end  = n_orig - 64;

        let in_rms: f32 = {
            let s = &input[skip..end];
            (s.iter().map(|&x| x * x).sum::<f32>() / s.len() as f32).sqrt()
        };
        let out_rms: f32 = {
            let s = &downsampled[skip..end];
            (s.iter().map(|&x| x * x).sum::<f32>() / s.len() as f32).sqrt()
        };

        let rms_err = (out_rms / in_rms.max(1e-9) - 1.0).abs();
        assert!(
            rms_err < 0.03,
            "round-trip RMS amplitude error must be < 3%, got {rms_err:.4}"
        );
    }

    #[test]
    fn downsample_produces_exact_output_count() {
        // Every ratio must produce exactly output.len() samples.
        for &(ratio, r) in &[
            (OversampleRatio::X2,  2_usize),
            (OversampleRatio::X4,  4),
            (OversampleRatio::X8,  8),
            (OversampleRatio::X16, 16),
            (OversampleRatio::X32, 32),
        ] {
            let mut osr    = Oversampler::new(32, 256);
            osr.set_ratio(ratio);
            let n_out      = 64_usize;
            let input      = vec![0.5_f32; n_out * r];
            let mut output = vec![0.0_f32; n_out];
            osr.downsample(&input, &mut output); // must not panic
        }
    }

    /// Deep-stopband alias rejection of the 4× downsampler must exceed 60 dB.
    ///
    /// A tone at 0.30 cycles/sample (normalised to the oversampled rate, where
    /// 0.5 = Nyquist) is at 0.60 of the oversampled Nyquist = 2.4 × original
    /// Nyquist — solidly inside the Kaiser FIR stopband.
    ///
    /// The analytical Kaiser (β = 12.27, 128 taps) response is ≥ 120 dB,
    /// verified by `scripts/generate_filters.py`.  The f32 runtime arithmetic
    /// floor limits the measurable attenuation to ~70–80 dB (single-precision
    /// MACs accumulate ≈ ±2^-23 of rounding per multiply).  We gate at 60 dB,
    /// which is 60 dB better than the required limiter headroom; any genuine
    /// regression in filter quality (e.g., wrong coefficients) will blow this.
    #[test]
    fn downsample_4x_deep_stopband_exceeds_60db() {
        let mut osr = Oversampler::new(4, 4096);
        osr.set_ratio(OversampleRatio::X4);

        let n_orig = 4096_usize;
        let n_os   = n_orig * 4;
        // 0.30 cycles/sample at the 4× rate ≡ 0.60 of oversampled Nyquist
        // = 2.4 × original Nyquist.
        let freq_os = 0.30_f32;
        let input: Vec<f32> = (0..n_os)
            .map(|i| (2.0 * PI * freq_os * i as f32).sin())
            .collect();

        let mut output = vec![0.0_f32; n_orig];
        osr.downsample(&input, &mut output);

        let in_rms = f32::sqrt(0.5);
        let skip   = (osr.latency_samples() as usize + 8).min(n_orig / 2);
        let out_rms: f32 = {
            let v = &output[skip..];
            (v.iter().map(|&s| s * s).sum::<f32>() / v.len() as f32).sqrt()
        };

        let atten_db = 20.0 * (out_rms / in_rms.max(1e-12)).max(1e-12_f32).log10();
        assert!(
            atten_db < -60.0,
            "4× downsampler deep-stopband attenuation must exceed 60 dB; got {atten_db:.1} dB \
             (analytical target is ≥ 120 dB; f32 floor limits runtime to ~70–80 dB)"
        );
    }

    /// Prototype FIR coefficients are symmetric (linear-phase check).
    ///
    /// A Type I linear-phase FIR of odd length N satisfies h[k] = h[N-1-k].
    /// For even-length filters the symmetry is h[k] = h[N-1-k] for all k.
    /// We check this for the 4× filter (128 taps) because linear phase is
    /// critical for phase-coherent limiter operation.
    #[test]
    fn prototype_fir_4x_is_symmetric() {
        use super::super::filter_coefficients::COEFFS_4X;

        let n = COEFFS_4X.len();
        assert!(n > 0 && n % 2 == 0, "COEFFS_4X must have even length, got {n}");

        let max_err = COEFFS_4X.iter()
            .enumerate()
            .map(|(k, &h)| (h - COEFFS_4X[n - 1 - k]).abs())
            .fold(0.0_f32, f32::max);

        assert!(
            max_err < 1e-6,
            "4× FIR must be symmetric (linear phase); max asymmetry = {max_err:.2e}"
        );
    }

    /// The sum of all polyphase branch DC values must be ≈ 1.0 after
    /// the generator's × R pre-scaling.
    ///
    /// Each polyphase branch sums to 1/R of the total DC gain.  The generator
    /// pre-scales by R so the full prototype sums to R (upsampler gain = R,
    /// corrected by ×(1/R) at the downsampler).  When we look at the entire
    /// COEFFS_4X array divided by 4, the sum must be ≈ 1.0.
    #[test]
    fn prototype_fir_4x_dc_gain_is_ratio() {
        use super::super::filter_coefficients::COEFFS_4X;
        let r = 4_f32;
        let sum: f32 = COEFFS_4X.iter().sum();
        // Generator pre-scales by R, so sum ≈ R.
        let err = (sum / r - 1.0).abs();
        assert!(
            err < 0.01,
            "4× FIR sum/R must be ≈ 1.0 (got {:.6}; sum={:.6})",
            sum / r,
            sum
        );
    }
}
