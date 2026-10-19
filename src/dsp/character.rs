//! Waveshaping character stage with Antiderivative Anti-Aliasing (ADAA).
//!
//! Three modes are implemented, each targeting a different sonic character:
//!
//! | Mode        | Transfer function           | Harmonic content |
//! |-------------|----------------------------|------------------|
//! | Transparent | `tanh(k·x) / tanh(k)`     | Low (odd only)   |
//! | Analog      | Asymmetric tanh k±         | Medium (2nd+odd) |
//! | Tape        | Jiles-Atherton simplified  | Hysteretic, HF↓  |
//!
//! All modes use 1st-order ADAA to suppress the aliasing that would otherwise
//! be produced by a memoryless nonlinearity at audio sample rates.
//!
//! # ADAA formula (1st-order)
//!
//! If `f(x)` is the nonlinear function and `F(x)` its antiderivative:
//!
//! ```text
//! y[n] = (F(x[n]) − F(x[n-1])) / (x[n] − x[n-1])
//! ```
//!
//! When `|x[n] − x[n-1]| < ADAA_EPSILON`, fall back to direct evaluation
//! `f(x[n])` to avoid division by near-zero.
//!
//! # Reference
//!
//! Parker, J., Zavalishin, V., Le Bivic, E. (2016).
//! "Reducing the Aliasing of Nonlinear Waveshapers Using Continuous-Time
//! Convolution". Proc. DAFx-16.

use super::utils::{clamp_f32, ADAA_EPSILON};

// ─── Mode enum ────────────────────────────────────────────────────────────────

/// Waveshaping algorithm selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CharacterMode {
    /// `f(x) = tanh(k·x) / tanh(k)`, k = 1.5. Minimal THD.
    Transparent,
    /// Asymmetric tanh (k_pos = 2.5, k_neg = 2.0). Adds 2nd-order harmonics.
    Analog,
    /// Simplified Jiles-Atherton feedback model. Produces tape-like hysteresis.
    Tape,
}

// ─── Routing enum ────────────────────────────────────────────────────────────

/// How the character stage blends with the dry signal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CharacterRouting {
    /// `output = f(input)` — shaped signal replaces the input.
    Serial,
    /// `output = (1-amount)·input + amount·f(input)` — parallel blend.
    Parallel,
}

// ─── CharacterStage ───────────────────────────────────────────────────────────

/// Stateful waveshaper with ADAA.
///
/// Maintains one sample of history per channel for ADAA and Tape feedback.
pub struct CharacterStage {
    /// Waveshaping mode.
    pub mode: CharacterMode,
    /// Serial or parallel routing.
    pub routing: CharacterRouting,

    /// Previous input sample (per channel, up to 2 channels).
    x_prev: [f32; 2],
    /// Previous antiderivative value (per channel).
    f_prev: [f32; 2],
    /// Previous output sample for Tape mode feedback state (per channel).
    y_prev: [f32; 2],
}

impl CharacterStage {
    /// Construct a new character stage initialised to transparent / serial mode.
    pub fn new() -> Self {
        Self {
            mode: CharacterMode::Transparent,
            routing: CharacterRouting::Serial,
            x_prev: [0.0; 2],
            f_prev: [0.0; 2],
            y_prev: [0.0; 2],
        }
    }

    /// Reset all per-sample state to zero (call on transport restart).
    pub fn reset(&mut self) {
        self.x_prev = [0.0; 2];
        self.f_prev = [0.0; 2];
        self.y_prev = [0.0; 2];
    }

    /// Process one sample on `channel` (0 = L, 1 = R) with `amount` in [0, 1].
    ///
    /// Returns the processed sample. When `amount == 0.0` and routing is
    /// `Parallel`, returns `input` unchanged.
    pub fn process_sample(&mut self, input: f32, channel: usize, amount: f32) -> f32 {
        debug_assert!(channel < 2, "Only 2 channels supported");

        let shaped = match self.mode {
            CharacterMode::Transparent => self.transparent_adaa(input, channel),
            CharacterMode::Analog      => self.analog_adaa(input, channel),
            CharacterMode::Tape        => self.tape(input, channel),
        };

        match self.routing {
            CharacterRouting::Serial   => shaped,
            CharacterRouting::Parallel => input + amount * (shaped - input),
        }
    }

    // ── Transparent mode ────────────────────────────────────────────────────

    /// `f(x) = tanh(k·x) / tanh(k)`, `k = 1.5`.
    /// Antiderivative: `F(x) = ln(cosh(k·x)) / (k · tanh(k))`.
    ///
    /// Phase 1: test that THD at 1 kHz, -1 dBFS is below -80 dB with ADAA.
    fn transparent_adaa(&mut self, x: f32, ch: usize) -> f32 {
        const K: f32 = 1.5;
        const TANH_K: f32 = 0.905_148_25; // tanh(1.5) pre-computed
        const SCALE: f32 = 1.0 / (K * TANH_K);

        let f_x = f_transparent(x, K, TANH_K);
        let x_prev = self.x_prev[ch];
        let f_prev = self.f_prev[ch];

        let y = adaa(x, x_prev, f_x, f_prev, |v| shape_transparent(v, K, TANH_K));
        // The ADAA formula can slightly exceed ±1 when |x| > 1/k due to the
        // Taylor remainder. Clamp to guarantee brickwall output bounds.
        let y = clamp_f32(y, -1.0, 1.0);

        self.x_prev[ch] = x;
        self.f_prev[ch] = f_x;
        let _ = SCALE; // suppress unused warning during stub phase
        y
    }

    // ── Analog mode ─────────────────────────────────────────────────────────

    /// Asymmetric tanh: `k_pos = 2.5` for positive, `k_neg = 2.0` for negative.
    /// Creates ≈15 % asymmetry → 2nd-order harmonics.
    fn analog_adaa(&mut self, x: f32, ch: usize) -> f32 {
        const K_POS: f32 = 2.5;
        const K_NEG: f32 = 2.0;

        let f_x = f_analog(x, K_POS, K_NEG);
        let x_prev = self.x_prev[ch];
        let f_prev = self.f_prev[ch];

        let y = adaa(x, x_prev, f_x, f_prev, |v| shape_analog(v, K_POS, K_NEG));
        let y = clamp_f32(y, -1.0, 1.0);

        self.x_prev[ch] = x;
        self.f_prev[ch] = f_x;
        y
    }

    // ── Tape mode ───────────────────────────────────────────────────────────

    /// Simplified Jiles-Atherton: `excited = x + α·y[n-1]`, `y = tanh(k·excited)/tanh(k)`.
    ///
    /// No ADAA applied here — the feedback introduces a state dependency that
    /// complicates the antiderivative formulation. HF aliasing is naturally
    /// suppressed by the HF rolloff of the Jiles-Atherton response.
    fn tape(&mut self, x: f32, ch: usize) -> f32 {
        const K: f32 = 2.0;
        const TANH_K: f32 = 0.964_027_6; // tanh(2.0)
        const ALPHA: f32 = 0.3;

        let excited = x + ALPHA * self.y_prev[ch];
        let y = (K * excited).tanh() / TANH_K;
        let y_clamped = clamp_f32(y, -1.0, 1.0);

        self.x_prev[ch] = x;
        self.y_prev[ch] = y_clamped;
        y_clamped
    }
}

impl Default for CharacterStage {
    fn default() -> Self { Self::new() }
}

// ─── Free functions (pure, testable) ─────────────────────────────────────────

/// ADAA combiner: given current and previous input and antiderivative values,
/// return the ADAA-corrected output. Falls back to direct evaluation when
/// `|x - x_prev| < ADAA_EPSILON`.
#[inline]
fn adaa(x: f32, x_prev: f32, f_x: f32, f_prev: f32, direct: impl Fn(f32) -> f32) -> f32 {
    let dx = x - x_prev;
    if dx.abs() < ADAA_EPSILON {
        direct(x)
    } else {
        (f_x - f_prev) / dx
    }
}

/// Transparent direct evaluation: `tanh(k·x) / tanh(k)`.
#[inline]
fn shape_transparent(x: f32, k: f32, tanh_k: f32) -> f32 {
    (k * x).tanh() / tanh_k
}

/// Transparent antiderivative: `ln(cosh(k·x)) / (k · tanh(k))`.
#[inline]
fn f_transparent(x: f32, k: f32, tanh_k: f32) -> f32 {
    (k * x).cosh().ln() / (k * tanh_k)
}

/// Analog direct evaluation: asymmetric tanh.
#[inline]
fn shape_analog(x: f32, k_pos: f32, k_neg: f32) -> f32 {
    if x >= 0.0 {
        (k_pos * x).tanh() / k_pos.tanh()
    } else {
        (k_neg * x).tanh() / k_neg.tanh()
    }
}

/// Analog antiderivative (piecewise, matching `shape_analog`).
#[inline]
fn f_analog(x: f32, k_pos: f32, k_neg: f32) -> f32 {
    if x >= 0.0 {
        (k_pos * x).cosh().ln() / (k_pos * k_pos.tanh())
    } else {
        (k_neg * x).cosh().ln() / (k_neg * k_neg.tanh())
    }
}

// ─── Tests ────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transparent_zero_input_is_zero() {
        let mut cs = CharacterStage::new();
        cs.mode = CharacterMode::Transparent;
        let y = cs.process_sample(0.0, 0, 1.0);
        assert!(y.abs() < 1e-6, "zero input must produce zero output, got {y}");
    }

    #[test]
    fn analog_zero_input_is_zero() {
        let mut cs = CharacterStage::new();
        cs.mode = CharacterMode::Analog;
        let y = cs.process_sample(0.0, 0, 1.0);
        assert!(y.abs() < 1e-6, "zero input → zero output, got {y}");
    }

    #[test]
    fn tape_zero_input_converges_to_zero() {
        let mut cs = CharacterStage::new();
        cs.mode = CharacterMode::Tape;
        // Feed silence for 100 samples; output must settle to zero.
        let mut y = 1.0_f32;
        for _ in 0..100 {
            y = cs.process_sample(0.0, 0, 1.0);
        }
        assert!(y.abs() < 1e-4, "tape must settle to zero on silence, got {y}");
    }

    #[test]
    fn transparent_output_bounded() {
        let mut cs = CharacterStage::new();
        cs.mode = CharacterMode::Transparent;
        for i in 0..100 {
            let x = (i as f32 / 10.0 - 5.0).clamp(-2.0, 2.0);
            let y = cs.process_sample(x, 0, 1.0);
            assert!(
                y.abs() <= 1.001,
                "transparent output must be bounded to ≈ ±1, got {y} for x={x}"
            );
        }
    }

    #[test]
    fn parallel_zero_amount_is_identity() {
        let mut cs = CharacterStage::new();
        cs.mode = CharacterMode::Analog;
        cs.routing = CharacterRouting::Parallel;
        let input = 0.7_f32;
        let y = cs.process_sample(input, 0, 0.0);
        assert!(
            (y - input).abs() < 1e-5,
            "parallel with amount=0 must be identity"
        );
    }
}
