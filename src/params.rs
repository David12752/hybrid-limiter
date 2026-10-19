//! Hybrid Mastering Limiter — parameter definitions.
//!
//! All nih-plug parameters are defined here with their ranges, defaults,
//! smoothing styles, and display units. Parameter IDs are stable strings
//! that DAWs use to recall settings — **never rename an ID after release**.
//!
//! # Groups
//! Parameters are organised into logical groups:
//! 1. Input Stage
//! 2. Limiting Core (threshold, ceiling)
//! 3. Timing (lookahead, release)
//! 4. Character Stage (waveshaping mode and amount)
//! 5. Gain Style
//! 6. Oversampling
//! 7. Stereo Linking
//! 8. Output Stage (dither, routing / audition mode)

use nih_plug::prelude::*;
use std::sync::Arc;

// ─── Enum types ──────────────────────────────────────────────────────────────
// Each enum that drives an EnumParam<T> must implement nih-plug's `Enum` trait.

/// Oversampling ratio selection.
///
/// "Auto" adapts based on sample rate and character amount (see PLAN §1).
/// Higher ratios improve alias rejection at the cost of CPU and latency.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Enum)]
pub enum OversamplingMode {
    /// Selects ratio automatically based on host sample rate + character amount.
    Auto,
    /// 1× — no oversampling. Not recommended for production; may alias.
    X1,
    /// 2× oversampling.
    X2,
    /// 4× oversampling.
    X4,
    /// 8× oversampling. Good balance of quality and CPU for 44.1/48 kHz sessions.
    X8,
    /// 16× oversampling. High quality.
    X16,
    /// 32× oversampling. Maximum quality; significant CPU cost.
    X32,
}

/// Waveshaping character mode.
///
/// All modes use ADAA (Antiderivative Anti-Aliasing) to suppress aliasing
/// artifacts from the nonlinear waveshaper.
///
/// Reference: Parker, Zavalishin, Le Bivic (2016) — "Reducing the Aliasing
/// of Nonlinear Waveshapers Using Continuous-Time Convolution".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Enum)]
pub enum CharacterMode {
    /// `f(x) = tanh(k·x) / tanh(k)`, k = 1.5.
    /// Minimal harmonic addition; ideal for transparent mastering.
    Transparent,
    /// Asymmetric tanh with k_pos = 2.5, k_neg = 2.0.
    /// Introduces 2nd-order harmonics reminiscent of analog console saturation.
    Analog,
    /// Simplified Jiles-Atherton model with feedback: hysteresis-like behaviour
    /// and natural HF rolloff characteristic of tape compression.
    Tape,
}

/// How the character waveshaper is inserted in the signal chain.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Enum)]
pub enum CharacterRouting {
    /// Shaped signal replaces the input directly.
    Serial,
    /// Dry/wet blend: `output = (1 − amount)·input + amount·shaped(input)`.
    Parallel,
}

/// Gain reduction style — selects the algorithmic behaviour of the gain computer.
///
/// Each style targets a different mastering application.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Enum)]
pub enum GainStyle {
    /// Passes the minimum gain from the detector bank with no modification.
    /// Predictable, surgical. Best for critical mastering.
    Transparent,
    /// Adds a 2 ms hold on the release after transient events, preserving snap.
    /// Best for rhythmic material (drums, electronic music).
    Punchy,
    /// Allows slightly higher transient overshoot; limits sustained content harder.
    /// Useful when maximum loudness density is required.
    Aggressive,
    /// Conservative attack + minimum 20 ms release + LP-smoothed GR curve.
    /// ISP guard targets 2 dB below ceiling. Best for broadcast delivery.
    Safe,
}

/// Envelope follower release architecture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Enum)]
pub enum ReleaseMode {
    /// Single envelope follower with a fixed user-set release time.
    Manual,
    /// Crest-factor-modulated release time. Faster on sparse signals, slower
    /// on dense signals.
    Adaptive,
    /// Four parallel detectors (Fast / Medium / Slow / Adaptive) combined via
    /// `min()`. Default — most musical for general mastering.
    MultiStage,
}

/// Stereo channel configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Enum)]
pub enum StereoMode {
    /// Process L/R channels directly (standard).
    LeftRight,
    /// Encode to Mid/Side before processing, decode after.
    /// Useful when the mid channel needs different treatment from the sides.
    MidSide,
}

/// TPDF dither and noise shaping configuration.
///
/// Only relevant when the output is to be dithered to an integer bit depth.
/// Leave on `Auto` for typical mastering workflows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Enum)]
pub enum DitherMode {
    /// No dither applied. Use for 32-bit float sessions.
    Off,
    /// TPDF only — 2 LSB amplitude, uniform spectral distribution.
    Tpdf,
    /// TPDF plus 9th-order POW-r-style noise shaping.
    /// Pushes quantization noise out of the 2–5 kHz perceptual sensitivity peak.
    TpdfNs9,
    /// Automatically selects `Off` for 32-bit float output, `TpdfNs9` for
    /// 16-bit or 24-bit integer output as signalled by the host.
    Auto,
}

/// Output audition / monitoring mode.
///
/// All modes are latency-compensated so switching does not cause timing offsets
/// in DAW recordings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Enum)]
pub enum RoutingMode {
    /// Normal output: `out = limited(in)`.
    Normal,
    /// Difference: `out = in − limited(in)`. Hear exactly what is removed.
    /// Essential diagnostic tool for mastering engineers.
    Delta,
    /// Limited signal with output gain trimmed to match input LUFS-M.
    /// Enables honest A/B without the "louder sounds better" bias.
    UnityGain,
    /// Latency-compensated bypass — straight wire, delay-matched to plugin path.
    Bypass,
}

// ─── Parameter struct ─────────────────────────────────────────────────────────

/// Complete parameter set for the Hybrid Mastering Limiter.
///
/// Derives nih-plug's `Params` trait, which handles serialisation, smoothing
/// dispatch, and host parameter notification automatically.
#[derive(Params)]
pub struct LimiterParams {

    // ── Input Stage ──────────────────────────────────────────────────────────

    /// Input gain / drive applied before the limiting stage.
    /// Use to push the signal into the limiter character stage.
    #[id = "input_gain"]
    pub input_gain: FloatParam,

    /// DC-offset removal filter on the input.
    /// Recommended always-on when receiving signal from hardware chains.
    #[id = "dc_removal"]
    pub dc_removal: BoolParam,

    // ── Limiting Core ─────────────────────────────────────────────────────────

    /// Detection threshold in dBFS.
    /// Gain reduction begins when the detector path exceeds this level.
    #[id = "threshold"]
    pub threshold: FloatParam,

    /// Output ceiling in dBTP (true peak).
    /// No true-peak sample will exceed this value after processing.
    #[id = "ceiling"]
    pub ceiling: FloatParam,

    // ── Timing ────────────────────────────────────────────────────────────────

    /// Lookahead window duration (ms).
    /// Larger values produce smoother limiting at the cost of added latency.
    #[id = "lookahead_ms"]
    pub lookahead_ms: FloatParam,

    /// Release time used when `release_mode` is `Manual` (ms).
    #[id = "release_ms"]
    pub release_ms: FloatParam,

    /// Selects the envelope follower architecture.
    #[id = "release_mode"]
    pub release_mode: EnumParam<ReleaseMode>,

    // ── Character Stage ───────────────────────────────────────────────────────

    /// Waveshaping algorithm applied before limiting.
    #[id = "character_mode"]
    pub character_mode: EnumParam<CharacterMode>,

    /// Amount of waveshaping applied. 0.0 = off, 1.0 = full effect.
    #[id = "character_amount"]
    pub character_amount: FloatParam,

    /// Serial or parallel blending for the character stage.
    #[id = "character_routing"]
    pub character_routing: EnumParam<CharacterRouting>,

    // ── Gain Style ────────────────────────────────────────────────────────────

    /// Gain reduction algorithm style.
    #[id = "style"]
    pub style: EnumParam<GainStyle>,

    // ── Oversampling ──────────────────────────────────────────────────────────

    /// Audio-path oversampling ratio.
    /// The sidechain true-peak detection path is always ≥ 4× regardless.
    #[id = "oversampling"]
    pub oversampling: EnumParam<OversamplingMode>,

    // ── Stereo Linking ────────────────────────────────────────────────────────

    /// Stereo channel encoding before processing.
    #[id = "stereo_mode"]
    pub stereo_mode: EnumParam<StereoMode>,

    /// Stereo linking coefficient applied during transient events.
    /// 0.0 = independent channels, 1.0 = fully linked (gain = min(L, R)).
    /// High values preserve center image stability on kick/snare transients.
    #[id = "transient_link"]
    pub transient_link: FloatParam,

    /// Stereo linking coefficient applied during release tails.
    /// Lower values let each channel recover at its own natural rate.
    #[id = "release_link"]
    pub release_link: FloatParam,

    // ── Output Stage ──────────────────────────────────────────────────────────

    /// TPDF dither and noise shaping mode.
    #[id = "dither_mode"]
    pub dither_mode: EnumParam<DitherMode>,

    /// Output audition / monitoring routing.
    #[id = "routing_mode"]
    pub routing_mode: EnumParam<RoutingMode>,
}

impl Default for LimiterParams {
    fn default() -> Self {
        Self {

            // ── Input Stage ──────────────────────────────────────────────────
            input_gain: FloatParam::new(
                "Input Gain",
                0.0,
                FloatRange::Linear {
                    min: -12.0,
                    max: 24.0,
                },
            )
            .with_smoother(SmoothingStyle::Linear(5.0))
            .with_unit(" dB")
            .with_step_size(0.1),

            dc_removal: BoolParam::new("DC Removal", true),

            // ── Limiting Core ────────────────────────────────────────────────
            threshold: FloatParam::new(
                "Threshold",
                -1.0,
                FloatRange::Linear {
                    min: -60.0,
                    max: 0.0,
                },
            )
            .with_smoother(SmoothingStyle::Linear(5.0))
            .with_unit(" dB")
            .with_step_size(0.1),

            ceiling: FloatParam::new(
                "Ceiling",
                -0.3,
                FloatRange::Linear {
                    min: -12.0,
                    max: 0.0,
                },
            )
            .with_smoother(SmoothingStyle::Linear(5.0))
            .with_unit(" dBTP")
            .with_step_size(0.1),

            // ── Timing ───────────────────────────────────────────────────────
            lookahead_ms: FloatParam::new(
                "Lookahead",
                3.0,
                FloatRange::Skewed {
                    min: 0.5,
                    max: 10.0,
                    factor: FloatRange::skew_factor(-1.0),
                },
            )
            .with_unit(" ms")
            .with_step_size(0.01),

            release_ms: FloatParam::new(
                "Release",
                100.0,
                FloatRange::Skewed {
                    min: 1.0,
                    max: 2000.0,
                    factor: FloatRange::skew_factor(-2.0),
                },
            )
            .with_smoother(SmoothingStyle::Logarithmic(20.0))
            .with_unit(" ms")
            .with_step_size(0.1),

            release_mode: EnumParam::new("Release Mode", ReleaseMode::MultiStage),

            // ── Character Stage ───────────────────────────────────────────────
            character_mode: EnumParam::new("Character Mode", CharacterMode::Transparent),

            character_amount: FloatParam::new(
                "Character Amount",
                0.0,
                FloatRange::Linear { min: 0.0, max: 1.0 },
            )
            .with_smoother(SmoothingStyle::Linear(5.0))
            .with_step_size(0.01),

            character_routing: EnumParam::new(
                "Character Routing",
                CharacterRouting::Serial,
            ),

            // ── Gain Style ────────────────────────────────────────────────────
            style: EnumParam::new("Style", GainStyle::Transparent),

            // ── Oversampling ──────────────────────────────────────────────────
            oversampling: EnumParam::new("Oversampling", OversamplingMode::Auto),

            // ── Stereo Linking ────────────────────────────────────────────────
            stereo_mode: EnumParam::new("Stereo Mode", StereoMode::LeftRight),

            transient_link: FloatParam::new(
                "Transient Link",
                1.0,
                FloatRange::Linear { min: 0.0, max: 1.0 },
            )
            .with_smoother(SmoothingStyle::Linear(5.0))
            .with_step_size(0.01),

            release_link: FloatParam::new(
                "Release Link",
                0.5,
                FloatRange::Linear { min: 0.0, max: 1.0 },
            )
            .with_smoother(SmoothingStyle::Linear(5.0))
            .with_step_size(0.01),

            // ── Output Stage ──────────────────────────────────────────────────
            dither_mode: EnumParam::new("Dither", DitherMode::Auto),

            routing_mode: EnumParam::new("Output Mode", RoutingMode::Normal),
        }
    }
}
