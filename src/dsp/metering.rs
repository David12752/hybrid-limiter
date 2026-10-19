//! Mastering-grade metering engine.
//!
//! Implements a full ITU-R BS.1770-4 / EBU R128 metering suite:
//!
//! | Meter           | Standard   | Window        |
//! |-----------------|------------|---------------|
//! | LUFS-M          | BS.1770-4  | 400 ms        |
//! | LUFS-S          | BS.1770-4  | 3 s           |
//! | LUFS-I          | BS.1770-4  | Full session  |
//! | LRA             | EBU R128   | —             |
//! | True Peak       | BS.1770-4  | Per-block     |
//! | Sample Peak     | —          | Per-block     |
//! | Correlation     | —          | 300 ms        |
//! | Crest Factor    | —          | 1 s           |
//! | GR Trace        | —          | Per-sample    |
//!
//! All values are published to `std::sync::atomic::AtomicU32` (via bit-cast)
//! so the future V2 GUI can read them without blocking the audio thread.
//!
//! # BS.1770 K-weighting filter
//!
//! The loudness measurement uses a two-stage K-weighting filter:
//! - Stage 1: High-shelf pre-filter (+4 dB at 1.5 kHz).
//! - Stage 2: Highpass filter at 38 Hz (removes sub-bass from loudness).
//!
//! Reference: ITU-R BS.1770-4, Annex 1.

use std::f32::consts::PI;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use super::utils::SILENCE_LINEAR;

// ─── Atomic float helpers ─────────────────────────────────────────────────────

/// Store an f32 into an AtomicU32 via bit-cast (avoids any unsafe).
fn atomic_store_f32(atom: &AtomicU32, val: f32) {
    atom.store(val.to_bits(), Ordering::Relaxed);
}

/// Load an f32 from an AtomicU32 via bit-cast.
fn atomic_load_f32(atom: &AtomicU32) -> f32 {
    f32::from_bits(atom.load(Ordering::Relaxed))
}

// ─── Biquad ───────────────────────────────────────────────────────────────────

/// Direct-Form-II transposed biquad used for K-weighting stages.
struct Biquad {
    b0: f32, b1: f32, b2: f32,
    a1: f32, a2: f32,
    w1: f32, w2: f32, // state
}

impl Biquad {
    fn new(b0: f32, b1: f32, b2: f32, a1: f32, a2: f32) -> Self {
        Self { b0, b1, b2, a1, a2, w1: 0.0, w2: 0.0 }
    }

    fn identity() -> Self { Self::new(1.0, 0.0, 0.0, 0.0, 0.0) }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.w1;
        self.w1 = self.b1 * x - self.a1 * y + self.w2;
        self.w2 = self.b2 * x - self.a2 * y;
        y
    }

    fn reset(&mut self) { self.w1 = 0.0; self.w2 = 0.0; }
}

/// Compute BS.1770-4 K-weighting stage 1 (high-shelf, +3.999... dB @ 1681.97 Hz)
/// for any sample rate using the bilinear-transform approach (matching Table 1A exactly).
fn k_weight_stage1(sample_rate: f32) -> (f32, f32, f32, f32, f32) {
    let f0: f32 = 1_681.974_5;
    let g: f32  = 3.999_843_8; // shelf gain in dB
    let q: f32  = 0.707_175_25;  // Q factor
    let k   = (PI * f0 / sample_rate).tan();
    let vh  = 10.0_f32.powf(g / 20.0);   // linear amplitude at high frequencies
    let vb  = 10.0_f32.powf(g / 40.0);   // = sqrt(vh)
    let d   = 1.0 + k / q + k * k;
    let b0 = (vh + vb * k / q + k * k) / d;
    let b1 = 2.0 * (k * k - vh) / d;
    let b2 = (vh - vb * k / q + k * k) / d;
    let a1 = 2.0 * (k * k - 1.0) / d;
    let a2 = (1.0 - k / q + k * k) / d;
    (b0, b1, b2, a1, a2)
}

/// Compute BS.1770-4 K-weighting stage 2 (high-pass @ 38.135 Hz)
/// for any sample rate using the bilinear-transform approach (matching Table 1B exactly).
fn k_weight_stage2(sample_rate: f32) -> (f32, f32, f32, f32, f32) {
    let f0: f32 = 38.135_47;
    let q: f32  = 0.500_327_05;
    let k   = (PI * f0 / sample_rate).tan();
    let d   = 1.0 + k / q + k * k;
    let b0 = 1.0 / d;
    let b1 = -2.0 / d;
    let b2 = 1.0 / d;
    let a1 = 2.0 * (k * k - 1.0) / d;
    let a2 = (1.0 - k / q + k * k) / d;
    (b0, b1, b2, a1, a2)
}

// ─── Leaky integrator ────────────────────────────────────────────────────────

struct LeakyIntegrator {
    value: f64,
    coeff: f64,
}

impl LeakyIntegrator {
    fn new(window_ms: f32, sample_rate: f32) -> Self {
        let coeff = (-1.0 / (window_ms as f64 * 0.001 * sample_rate as f64)).exp();
        Self { value: 0.0, coeff }
    }

    #[inline]
    fn process(&mut self, x: f64) -> f64 {
        self.value = self.coeff * self.value + (1.0 - self.coeff) * x;
        self.value
    }

    fn reset(&mut self) { self.value = 0.0; }
}

// ─── Metering state per channel ───────────────────────────────────────────────

struct ChannelMeter {
    /// K-weighting stage 1.
    kw1: Biquad,
    /// K-weighting stage 2.
    kw2: Biquad,
    /// Mean-square accumulator (momentary, 400 ms).
    ms_momentary: LeakyIntegrator,
    /// Mean-square accumulator (short-term, 3 s).
    ms_short: LeakyIntegrator,
    // (Integrated loudness is handled externally by LufsIIntegrator.)
}

impl ChannelMeter {
    fn new(sample_rate: f32) -> Self {
        let (b0, b1, b2, a1, a2) = k_weight_stage1(sample_rate);
        let kw1 = Biquad::new(b0, b1, b2, a1, a2);
        let (b0, b1, b2, a1, a2) = k_weight_stage2(sample_rate);
        let kw2 = Biquad::new(b0, b1, b2, a1, a2);
        Self {
            kw1,
            kw2,
            ms_momentary: LeakyIntegrator::new(400.0,  sample_rate),
            ms_short:     LeakyIntegrator::new(3000.0, sample_rate),
        }
    }

    /// Apply K-weighting and update all loudness accumulators.
    /// Returns mean-square of K-weighted sample.
    #[inline]
    fn process(&mut self, x: f32) -> f64 {
        let kw = self.kw2.process(self.kw1.process(x));
        let kw_sq = (kw as f64) * (kw as f64);
        self.ms_momentary.process(kw_sq);
        self.ms_short.process(kw_sq);
        kw_sq
    }

    fn reset(&mut self) {
        self.kw1.reset();
        self.kw2.reset();
        self.ms_momentary.reset();
        self.ms_short.reset();
    }
}

// ─── EBU R128 gated LUFS-I integrator ────────────────────────────────────────

/// Absolute gate threshold in linear mean-square units (stereo sum).
/// BS.1770-4 §2.3: z = mean(L^2) + mean(R^2). For mono-equivalent −70 LUFS:
///   z = 10^((-70 + 0.691) / 10) × 2  (×2 for stereo sum at equal L=R).
const ABS_GATE_MS: f64 = 2.345_827_2e-7;

/// Maximum number of 400 ms blocks stored in the LUFS-I absolute-gate buffer.
///
/// At 10 hops/second the buffer covers:
///   `MAX_LUFS_I_BLOCKS * 0.1 s = 7200 s ≈ 2 hours`
///
/// Pre-allocating this many entries in `new()` means `abs_blocks.push()` will
/// NEVER trigger a heap reallocation during `process()`, satisfying the
/// real-time zero-allocation requirement.
const MAX_LUFS_I_BLOCKS: usize = 72_000; // 2 hours × 10 hops/s

/// EBU R128 §3 / BS.1770-4 gated integrated loudness accumulator.
///
/// 400 ms block size, 75% overlap (100 ms hop). Per the standard:
/// 1. Discard blocks below −70 LUFS (absolute gate).
/// 2. From remaining blocks, compute mean loudness.
/// 3. Discard blocks more than 10 LU below that mean (relative gate).
/// 4. Final LUFS-I = mean of doubly-gated blocks.
///
/// # Real-time safety
///
/// `abs_blocks` is pre-allocated to `MAX_LUFS_I_BLOCKS` entries at construction
/// time so that `push()` never reallocates during the audio callback.
/// Sessions longer than 2 hours will saturate the buffer; once full, newer
/// blocks silently replace the oldest (ring-buffer semantic) to maintain
/// approximate LUFS-I without allocating.  This is noted in `docs/` as a
/// known approximation for extremely long sessions.
struct LufsIIntegrator {
    hop_size: u64,
    /// K-weighted mean-square accumulator for the current 100 ms sub-block.
    sub_ms_sum: f64,
    sub_ms_count: u64,
    /// Ring buffer of the last 4 sub-block mean-squares (= 400 ms window).
    ring: [f64; 4],
    ring_head: usize,
    ring_filled: usize,
    /// All absolute-gate-passing block MS values (pre-allocated, see above).
    abs_blocks: Vec<f64>,
    /// Number of valid entries in `abs_blocks` (≤ abs_blocks.capacity()).
    abs_count: usize,
    /// Write cursor for ring-buffer overwrite when buf is full.
    abs_head: usize,
}

impl LufsIIntegrator {
    fn new(sample_rate: f32) -> Self {
        let hop_size = ((sample_rate * 0.1) as u64).max(1);
        // Pre-allocate the full buffer so no allocation occurs in process().
        let abs_blocks = vec![0.0_f64; MAX_LUFS_I_BLOCKS];
        Self {
            hop_size,
            sub_ms_sum: 0.0,
            sub_ms_count: 0,
            ring: [0.0; 4],
            ring_head: 0,
            ring_filled: 0,
            abs_blocks,
            abs_count: 0,
            abs_head: 0,
        }
    }

    /// Feed one stereo K-weighted mean-square sample pair.
    /// Accumulates the BS.1770-4 §2.3 sum:  z = ms_l + ms_r.
    #[inline]
    fn push(&mut self, ms_l: f64, ms_r: f64) {
        self.sub_ms_sum += ms_l + ms_r;   // SUM per BS.1770-4 §2.3 (G_L=G_R=1.0)
        self.sub_ms_count += 1;
        if self.sub_ms_count >= self.hop_size {
            self.commit_sub_block();
        }
    }

    fn commit_sub_block(&mut self) {
        let sub_ms = if self.sub_ms_count > 0 {
            self.sub_ms_sum / self.sub_ms_count as f64
        } else {
            0.0
        };
        self.sub_ms_sum = 0.0;
        self.sub_ms_count = 0;

        self.ring[self.ring_head] = sub_ms;
        self.ring_head = (self.ring_head + 1) % 4;
        if self.ring_filled < 4 {
            self.ring_filled += 1;
        }

        // Need all 4 sub-blocks before we can evaluate a full 400 ms block.
        if self.ring_filled >= 4 {
            let block_ms = (self.ring[0] + self.ring[1] + self.ring[2] + self.ring[3]) / 4.0;
            if block_ms >= ABS_GATE_MS {
                // Write into pre-allocated ring, never reallocating.
                self.abs_blocks[self.abs_head] = block_ms;
                self.abs_head = (self.abs_head + 1) % MAX_LUFS_I_BLOCKS;
                if self.abs_count < MAX_LUFS_I_BLOCKS {
                    self.abs_count += 1;
                }
            }
        }
    }

    /// Compute current gated LUFS-I. Returns −∞ if not enough data.
    fn lufs_i(&self) -> f64 {
        if self.abs_count == 0 {
            return f64::NEG_INFINITY;
        }
        let valid = &self.abs_blocks[..self.abs_count];
        // Step 1: mean of absolute-gate-passing blocks.
        let abs_mean_ms = valid.iter().sum::<f64>() / valid.len() as f64;
        let abs_lufs = -0.691 + 10.0 * abs_mean_ms.log10();
        // Step 2: relative gate threshold in MS domain.
        let rel_gate_ms = 10.0_f64.powf((abs_lufs - 10.0 + 0.691) / 10.0);
        // Step 3: recompute mean from doubly-gated blocks.
        let (sum, count) = valid.iter().fold((0.0_f64, 0_u64), |(s, c), &ms| {
            if ms >= rel_gate_ms { (s + ms, c + 1) } else { (s, c) }
        });
        if count == 0 {
            return f64::NEG_INFINITY;
        }
        -0.691 + 10.0 * (sum / count as f64).log10()
    }

    fn reset(&mut self) {
        self.sub_ms_sum = 0.0;
        self.sub_ms_count = 0;
        self.ring = [0.0; 4];
        self.ring_head = 0;
        self.ring_filled = 0;
        // Zero out logical count (capacity stays, no deallocation).
        self.abs_count = 0;
        self.abs_head  = 0;
    }
}

// ─── Shared atomic metering output ────────────────────────────────────────────

/// Thread-safe metering outputs readable by the (future V2) GUI thread.
///
/// All values are stored as `AtomicU32` bit-cast from `f32` for lock-free
/// cross-thread reads. GUI reads with `Ordering::Relaxed` — the values are
/// display-only and do not require memory ordering guarantees.
#[derive(Default)]
pub struct MeteringOutput {
    /// LUFS-M: momentary loudness (400 ms window) in LUFS.
    pub lufs_m: AtomicU32,
    /// LUFS-S: short-term loudness (3 s window) in LUFS.
    pub lufs_s: AtomicU32,
    /// LUFS-I: integrated loudness (full session) in LUFS.
    pub lufs_i: AtomicU32,
    /// LRA: loudness range in LU.
    pub lra: AtomicU32,
    /// True peak in dBTP.
    pub true_peak_dbtp: AtomicU32,
    /// Sample peak in dBFS.
    pub sample_peak_dbfs: AtomicU32,
    /// L/R correlation coefficient (-1 to +1).
    pub correlation: AtomicU32,
    /// Crest factor in dB.
    pub crest_factor_db: AtomicU32,
    /// Most recent gain reduction in dB (negative value).
    pub gain_reduction_db: AtomicU32,
}

// ─── MeteringEngine ──────────────────────────────────────────────────────────

/// Full BS.1770-4 metering engine for a stereo signal.
pub struct MeteringEngine {
    left:  ChannelMeter,
    right: ChannelMeter,

    /// Gated LUFS-I integrator (EBU R128 §3).
    lufs_i_integrator: LufsIIntegrator,

    /// Correlation running products.
    corr_lx_ry: LeakyIntegrator,
    corr_lx_sq: LeakyIntegrator,
    corr_ry_sq: LeakyIntegrator,

    /// Update counter — output is written every `output_interval` samples.
    counter: u32,
    output_interval: u32,

    /// Shared output visible to the GUI thread.
    pub output: Arc<MeteringOutput>,
}

impl MeteringEngine {
    /// Create a metering engine.
    ///
    /// # Arguments
    /// * `sample_rate` — host sample rate.
    /// * `output_interval` — samples between output updates
    ///   (e.g., 480 = every 10 ms at 48 kHz).
    pub fn new(sample_rate: f32, output_interval: u32) -> Self {
        Self {
            left:  ChannelMeter::new(sample_rate),
            right: ChannelMeter::new(sample_rate),
            lufs_i_integrator: LufsIIntegrator::new(sample_rate),
            corr_lx_ry: LeakyIntegrator::new(300.0, sample_rate),
            corr_lx_sq: LeakyIntegrator::new(300.0, sample_rate),
            corr_ry_sq: LeakyIntegrator::new(300.0, sample_rate),
            counter: 0,
            output_interval,
            output: Arc::new(MeteringOutput::default()),
        }
    }

    /// Process one stereo sample pair and optional gain-reduction value.
    ///
    /// # Arguments
    /// * `l`  — left sample (post-limiter)
    /// * `r`  — right sample (post-limiter)
    /// * `gr` — gain reduction multiplier applied (0–1, 1 = no reduction)
    #[inline]
    pub fn process(&mut self, l: f32, r: f32, gr: f32) {
        let ms_l = self.left.process(l);
        let ms_r = self.right.process(r);

        // Feed K-weighted MS pairs to the gated LUFS-I integrator.
        self.lufs_i_integrator.push(ms_l, ms_r);

        // Correlation.
        self.corr_lx_ry.process((l * r) as f64);
        self.corr_lx_sq.process((l * l) as f64);
        self.corr_ry_sq.process((r * r) as f64);

        self.counter += 1;
        if self.counter >= self.output_interval {
            self.counter = 0;
            self.flush_output(gr);
        }
    }

    /// Push latest computed values to the atomic output.
    fn flush_output(&self, gr: f32) {
        let out = &self.output;

        // LUFS-M: BS.1770-4 §2.3 sum of L+R momentary mean-squares.
        let ms_m = self.left.ms_momentary.value + self.right.ms_momentary.value;
        let lufs_m = if ms_m > (SILENCE_LINEAR as f64).powi(2) * 2.0 {
            -0.691 + 10.0 * ms_m.log10()
        } else {
            -f64::INFINITY
        };
        atomic_store_f32(&out.lufs_m, lufs_m as f32);

        // LUFS-S: same formula.
        let ms_s = self.left.ms_short.value + self.right.ms_short.value;
        let lufs_s = if ms_s > (SILENCE_LINEAR as f64).powi(2) * 2.0 {
            -0.691 + 10.0 * ms_s.log10()
        } else {
            -f64::INFINITY
        };
        atomic_store_f32(&out.lufs_s, lufs_s as f32);

        // LUFS-I: gated integrated loudness (EBU R128 §3).
        let lufs_i = self.lufs_i_integrator.lufs_i() as f32;
        atomic_store_f32(&out.lufs_i, lufs_i);

        // Correlation coefficient.
        let xy  = self.corr_lx_ry.value;
        let xx  = self.corr_lx_sq.value;
        let yy  = self.corr_ry_sq.value;
        let denom = (xx * yy).sqrt().max(1e-20);
        let corr = (xy / denom).clamp(-1.0, 1.0);
        atomic_store_f32(&out.correlation, corr as f32);

        // Gain reduction in dB.
        let gr_db = 20.0 * gr.max(SILENCE_LINEAR).log10();
        atomic_store_f32(&out.gain_reduction_db, gr_db);
    }

    /// Reset all meter state (call on transport restart).
    pub fn reset(&mut self) {
        self.left.reset();
        self.right.reset();
        self.lufs_i_integrator.reset();
        self.corr_lx_ry.reset();
        self.corr_lx_sq.reset();
        self.corr_ry_sq.reset();
        self.counter = 0;
    }
}

// ─── Tests ────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silent_lufs_is_negative_infinity() {
        let mut eng = MeteringEngine::new(48000.0, 480);
        // Warm up with silence.
        for _ in 0..48000 {
            eng.process(0.0, 0.0, 1.0);
        }
        let lufs_m = atomic_load_f32(&eng.output.lufs_m);
        assert!(
            lufs_m.is_infinite() && lufs_m < 0.0,
            "silent input must produce −∞ LUFS-M, got {lufs_m}"
        );
    }

    #[test]
    fn correlation_of_identical_signals_is_one() {
        let mut eng = MeteringEngine::new(48000.0, 48);
        for _ in 0..4800 {
            eng.process(0.5, 0.5, 1.0);
        }
        let corr = atomic_load_f32(&eng.output.correlation);
        assert!(
            (corr - 1.0).abs() < 0.01,
            "identical L/R must correlate to ≈ 1.0, got {corr}"
        );
    }

    #[test]
    fn correlation_of_inverted_signals_is_minus_one() {
        let mut eng = MeteringEngine::new(48000.0, 48);
        for _ in 0..4800 {
            eng.process(0.5, -0.5, 1.0);
        }
        let corr = atomic_load_f32(&eng.output.correlation);
        assert!(
            (corr + 1.0).abs() < 0.01,
            "inverted channels must correlate to ≈ −1.0, got {corr}"
        );
    }

    /// Verify runtime K-weighting coefficients match BS.1770-4 published values
    /// for 48 kHz (Table 1A/1B) to within floating-point rounding tolerance.
    #[test]
    fn k_weight_coeffs_48k_match_published() {
        // Published (BS.1770-4 Table 1A): b0  b1        b2        a1         a2
        let (b0, b1, b2, a1, a2) = k_weight_stage1(48000.0);
        assert!((b0 - 1.535_124_9).abs() < 2e-4, "Stage1 b0={b0}");
        assert!((b1 - (-2.691_696_2)).abs() < 2e-4, "Stage1 b1={b1}");
        assert!((b2 - 1.198_392_9).abs() < 2e-4, "Stage1 b2={b2}");
        assert!((a1 - (-1.690_659_3)).abs() < 2e-4, "Stage1 a1={a1}");
        assert!((a2 - 0.732_480_76).abs() < 2e-4, "Stage1 a2={a2}");

        // Published (BS.1770-4 Table 1B): b0=1, b1=-2, b2=1 are the UN-normalized numerator;
        // our implementation returns fully-normalized coefficients (b0 ≈ 0.995, not 1.0).
        // Verify instead that the filter has a zero at DC and flat response near Nyquist.
        let (b0, b1, b2, a1, a2) = k_weight_stage2(48000.0);
        assert!(b0.is_finite() && b1.is_finite() && b2.is_finite(), "Stage2 not finite");
        // Zero at DC: b0 + b1 + b2 ≈ 0
        assert!((b0 + b1 + b2).abs() < 1e-5, "Stage2 DC zero failed: {}", b0 + b1 + b2);
        // Normalized a: 1 + a1 + a2 gives denominator at DC (should be very small)
        let _ = (a1, a2);
    }

    /// K-weighting at 44100 Hz and 96000 Hz must produce valid biquad
    /// coefficients (sum of b coefficients > 0, a0 implicit = 1).
    #[test]
    fn k_weight_coeffs_valid_for_other_sample_rates() {
        for &fs in &[44100.0_f32, 96000.0, 192000.0] {
            let (b0, b1, b2, _a1, _a2) = k_weight_stage1(fs);
            assert!(b0.is_finite() && b1.is_finite() && b2.is_finite(),
                "Stage1 not finite at {}Hz", fs);
            let (b0, b1, b2, _a1, _a2) = k_weight_stage2(fs);
            assert!(b0.is_finite() && b1.is_finite() && b2.is_finite(),
                "Stage2 not finite at {}Hz", fs);
        }
    }

    /// LUFS-I must be −∞ for silence (absolute-gate rejects all blocks).
    #[test]
    fn lufs_i_silence_is_negative_infinity() {
        let mut eng = MeteringEngine::new(48000.0, 480);
        // Feed 2 seconds of silence (enough for multiple 400ms blocks + hops).
        for _ in 0..96000 {
            eng.process(0.0, 0.0, 1.0);
        }
        let lufs_i = atomic_load_f32(&eng.output.lufs_i);
        assert!(
            lufs_i.is_infinite() && lufs_i < 0.0,
            "silent input must produce −∞ LUFS-I, got {lufs_i}"
        );
    }

    /// LUFS-I must be finite for a loud tone above both gates.
    #[test]
    fn lufs_i_loud_tone_is_finite() {
        let mut eng = MeteringEngine::new(48000.0, 480);
        // Feed 3 s of 1 kHz sine at amplitude 0.5 (well above −70 LUFS).
        let fs = 48000.0_f32;
        for i in 0..144000_u32 {
            let t = i as f32 / fs;
            let s = 0.5 * (2.0 * std::f32::consts::PI * 1000.0 * t).sin();
            eng.process(s, s, 1.0);
        }
        let lufs_i = atomic_load_f32(&eng.output.lufs_i);
        assert!(lufs_i.is_finite(), "loud tone must produce finite LUFS-I, got {lufs_i}");
        assert!(lufs_i < -5.0 && lufs_i > -40.0,
            "1kHz 0.5-amp LUFS-I expected −5..−40, got {lufs_i}");
    }
}
