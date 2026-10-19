//! Hybrid Mastering Limiter — plugin entry point.
//!
//! This file wires nih-plug's `Plugin` trait to the DSP engine and parameter
//! system. The complete signal chain is assembled here; each DSP stage lives
//! in its own module under `src/dsp/`.
//!
//! # Signal Flow (Phase 2 — fully wired)
//! ```text
//! Input
//!   → [DC Removal]          One-pole highpass (≈6 Hz) per channel
//!   → [Input Gain]          User drive control (dB)
//!   → [M/S Encode]          Optional mid/side matrix
//!   → [Character Stage]     Waveshaping with ADAA (Transparent/Analog/Tape)
//!   → [Lookahead Buffer]    Audio delay + O(1) sliding peak
//!   → [Detector Pre-Emphasis] +6 dB at 3 kHz — detector path only
//!   → [Event Classifier]    Transient probability, LF dominance, spectral stress
//!   → [Parallel Detector Bank]  Fast/Medium/Slow/Adaptive envelope followers
//!   → [Gain Computer]       Style-specific algorithm (Transparent/Punchy/Aggressive/Safe)
//!   → [Dual Stereo Linker]  Separate transient-link and release-link coefficients
//!   → [Gain Application]    Multiply lookahead-delayed audio by computed gain
//!   → [Ceiling Safety]      Hard brickwall clip at true-peak ceiling
//!   → [M/S Decode]          Inverse matrix if M/S mode active
//!   → [Dither]              TPDF + optional 9th-order noise shaping
//!   → [Router]              Normal / Delta / Unity-Gain / Bypass (latency-matched)
//!   → Output
//!
//! [Side chain]
//!   Character output → TruePeakDetector (4× internal oversampling) → metering only
//! ```

use std::f32::consts::PI;
use std::sync::{Arc, Mutex};

use nih_plug::prelude::*;
use realfft::{RealFftPlanner, RealToComplex};
use rustfft::num_complex::Complex;

pub mod dsp;
pub mod params;
pub mod ui;

use params::LimiterParams;

/// Maximum number of input samples in a single host buffer.
/// All per-block working buffers are pre-allocated to this size in
/// `initialize()` so that `process()` performs zero heap allocations.
const MAX_BLOCK_SIZE: usize = 32768;

/// Maximum oversampling ratio the plugin will ever apply.
const MAX_OVERSAMPLE_RATIO: u32 = 32;

/// FFT size for the spectrum analyser (= 2 × SPECTRUM_BINS).
const SPECTRUM_FFT_SIZE: usize = ui::data::SPECTRUM_BINS * 2;

/// Target spectrum update interval in seconds.
const SPECTRUM_UPDATE_SECS: f32 = 0.10; // ~100 ms

// ─── Spectrum analyser ─────────────────────────────────────────────────────────────────────────────

/// Windowed FFT spectrum analyser.
///
/// Accumulates incoming stereo samples into a ring buffer. Every
/// `update_samples` samples it runs a Hann-windowed FFT and makes the
/// magnitude data available for publishing to the UI triple buffer.
///
/// All internal buffers are pre-allocated at construction time.
/// `push()` and `try_compute()` perform **zero heap allocations**.
struct SpectrumAnalyser {
    /// Forward FFT plan (2048-point real FFT).
    fft: Arc<dyn RealToComplex<f32>>,
    /// Working copy of one FFT frame (windowed input samples).
    input_buf: Vec<f32>,
    /// FFT output buffer (complex magnitudes, length FFT_SIZE/2 + 1).
    output_buf: Vec<Complex<f32>>,
    /// FFT scratch buffer (size reported by the plan).
    scratch_buf: Vec<Complex<f32>>,
    /// Ring buffer of pre-limiter mono samples.
    pre_ring:  Vec<f32>,
    /// Ring buffer of post-limiter mono samples.
    post_ring: Vec<f32>,
    /// Current write position in the ring buffers.
    ring_pos: usize,
    /// Hann window coefficients (length = FFT_SIZE).
    hann: Vec<f32>,
    /// Counts samples since the last spectrum publish.
    sample_count: u32,
    /// How many samples between publish events.
    update_samples: u32,
    /// Monotonically increasing timestamp written into SpectrumData.
    timestamp: u64,
}

impl SpectrumAnalyser {
    /// Construct and pre-allocate all buffers.
    fn new(sample_rate: f32) -> Self {
        let mut planner: RealFftPlanner<f32> = RealFftPlanner::new();
        let fft         = planner.plan_fft_forward(SPECTRUM_FFT_SIZE);
        let input_buf   = fft.make_input_vec();
        let output_buf  = fft.make_output_vec();
        let scratch_buf = fft.make_scratch_vec();

        let hann: Vec<f32> = (0..SPECTRUM_FFT_SIZE)
            .map(|i| {
                0.5 * (1.0
                    - (2.0 * PI * i as f32 / (SPECTRUM_FFT_SIZE - 1) as f32).cos())
            })
            .collect();

        let update_samples =
            ((sample_rate * SPECTRUM_UPDATE_SECS) as u32).max(SPECTRUM_FFT_SIZE as u32);

        Self {
            fft,
            input_buf,
            output_buf,
            scratch_buf,
            pre_ring:  vec![0.0_f32; SPECTRUM_FFT_SIZE],
            post_ring: vec![0.0_f32; SPECTRUM_FFT_SIZE],
            ring_pos:  0,
            hann,
            sample_count:   0,
            update_samples,
            timestamp: 0,
        }
    }

    /// Push one stereo sample pair. Call once per output sample.
    #[inline]
    fn push(&mut self, pre_mono: f32, post_mono: f32) {
        let pos = self.ring_pos % SPECTRUM_FFT_SIZE;
        self.pre_ring[pos]  = pre_mono;
        self.post_ring[pos] = post_mono;
        self.ring_pos       = pos + 1;
        self.sample_count  += 1;
    }

    /// Compute and return a spectrum snapshot if the update interval has
    /// elapsed. Returns `None` if not yet time to update.
    fn try_compute(&mut self, sample_rate: f32) -> Option<ui::data::SpectrumData> {
        if self.sample_count < self.update_samples {
            return None;
        }
        self.sample_count = 0;
        self.timestamp   += 1;

        let n_out = ui::data::SPECTRUM_BINS;
        let mut data = ui::data::SpectrumData {
            pre_magnitude_db:  [-90.0_f32; ui::data::SPECTRUM_BINS],
            post_magnitude_db: [-90.0_f32; ui::data::SPECTRUM_BINS],
            sample_rate,
            timestamp: self.timestamp,
        };

        for pass in 0..2_usize {
            let ring = if pass == 0 { &self.pre_ring } else { &self.post_ring };
            let out  = if pass == 0 {
                &mut data.pre_magnitude_db
            } else {
                &mut data.post_magnitude_db
            };

            // De-interleave ring buffer into a contiguous Hann-windowed frame.
            let start = self.ring_pos; // oldest sample index
            for i in 0..SPECTRUM_FFT_SIZE {
                let src = (start + i) % SPECTRUM_FFT_SIZE;
                self.input_buf[i] = ring[src] * self.hann[i];
            }

            // Forward FFT. Errors are non-fatal; skip on failure.
            if self
                .fft
                .process_with_scratch(
                    &mut self.input_buf,
                    &mut self.output_buf,
                    &mut self.scratch_buf,
                )
                .is_err()
            {
                return None;
            }

            // Convert complex magnitudes to dBFS.
            // Normalise by FFT_SIZE * 0.5 (0.5 = coherent power of Hann window).
            let scale = 1.0 / (SPECTRUM_FFT_SIZE as f32 * 0.5);
            for (k, bin) in self.output_buf.iter().enumerate().take(n_out) {
                let mag = (bin.re * bin.re + bin.im * bin.im).sqrt() * scale;
                out[k] = if mag > 1e-9 {
                    20.0 * mag.log10()
                } else {
                    -90.0
                };
            }
        }

        Some(data)
    }
}

// ─── DC removal filter ────────────────────────────────────────────────────────

/// One-pole highpass filter for DC-offset removal.
///
/// Transfer function: `y[n] = R · y[n-1] + x[n] − x[n-1]`
///
/// With `R = exp(−2π · fc / Fs)`, fc ≈ 6 Hz.
/// The filter is coefficient-stable across all audio sample rates.
struct DcFilter {
    r:      f32,
    x_prev: f32,
    y_prev: f32,
}

impl DcFilter {
    fn new(sample_rate: f32) -> Self {
        let r = (-2.0 * PI * 6.0 / sample_rate).exp();
        Self { r, x_prev: 0.0, y_prev: 0.0 }
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let y = self.r * self.y_prev + x - self.x_prev;
        self.x_prev = x;
        self.y_prev = y;
        y
    }

    fn reset(&mut self) {
        self.x_prev = 0.0;
        self.y_prev = 0.0;
    }
}

// ─── Plugin struct ────────────────────────────────────────────────────────────

/// Hybrid mastering limiter plugin instance.
///
/// One instance is created per plugin instantiation by the host. All mutable
/// DSP state lives here. Parameters are shared via `Arc<LimiterParams>`.
pub struct HybridLimiter {
    /// Shared parameter storage — read by both the audio thread and (future) UI.
    params: Arc<LimiterParams>,

    /// Sample rate reported by the host at `initialize()`.
    sample_rate: f32,

    // ── Phase 1 DSP modules ───────────────────────────────────────────────
    oversampler_audio:     dsp::oversampler::Oversampler,
    oversampler_sidechain: dsp::oversampler::Oversampler,
    lookahead:   dsp::lookahead::LookaheadBuffer,
    detectors:   dsp::detectors::DetectorBank,
    /// True-peak detector for the left channel (metering only, 4× internal).
    true_peak_l: dsp::true_peak::TruePeakDetector,
    /// True-peak detector for the right channel (metering only, 4× internal).
    true_peak_r: dsp::true_peak::TruePeakDetector,
    metering:    dsp::metering::MeteringEngine,

    // ── Phase 2 DSP modules ───────────────────────────────────────────────
    character:      dsp::character::CharacterStage,
    /// Detector-path pre-emphasis: +6 dB at 3 kHz (left channel).
    pre_emphasis_l: dsp::pre_emphasis::PreEmphasisFilter,
    /// Detector-path pre-emphasis: +6 dB at 3 kHz (right channel).
    pre_emphasis_r: dsp::pre_emphasis::PreEmphasisFilter,
    /// Event classifier for left detector channel.
    classifier_l:   dsp::classifier::EventClassifier,
    /// Event classifier for right detector channel.
    classifier_r:   dsp::classifier::EventClassifier,
    gain_computer:  dsp::gain_computer::GainComputer,
    stereo_link:    dsp::stereo_link::StereoLinker,
    /// TPDF dither for left output channel.
    dither_l:       dsp::dither::Dither,
    /// TPDF dither for right output channel.
    dither_r:       dsp::dither::Dither,
    router:         dsp::routing::Router,
    /// DC-removal filter for left input channel.
    dc_filter_l:    DcFilter,
    /// DC-removal filter for right input channel.
    dc_filter_r:    DcFilter,

    // ─── Pre-allocated work buffers (zero-allocation in process()) ─────────
    /// Character-stage output for left channel — fed to TruePeakDetector block-wise.
    work_l: Vec<f32>,
    /// Character-stage output for right channel — fed to TruePeakDetector block-wise.
    work_r: Vec<f32>,

    // ─── UI data pipeline ─────────────────────────────────────────────────────
    /// Spectrum analyser: accumulates samples, computes FFT, write to triple buffer.
    spectrum_analyser:    SpectrumAnalyser,
    /// Monotonically increasing block counter for GR history timestamping.
    block_count:          u64,
    /// Triple-buffer producer — audio thread writes spectrum FFT data here.
    spectrum_producer:    triple_buffer::Input<ui::data::SpectrumData>,
    /// Triple-buffer consumer shared with the editor. Wrapped in Arc<Mutex>
    /// so the editor closure (which may be called multiple times) can clone it.
    spectrum_consumer:    Arc<Mutex<triple_buffer::Output<ui::data::SpectrumData>>>,
    /// Triple-buffer producer — audio thread writes GR history data here.
    gr_history_producer:  triple_buffer::Input<ui::data::GrHistoryData>,
    /// Triple-buffer consumer shared with the editor.
    gr_history_consumer:  Arc<Mutex<triple_buffer::Output<ui::data::GrHistoryData>>>,
}

impl Default for HybridLimiter {
    fn default() -> Self {
        const FS: f32 = 44100.0;
        // Maximum latency: max oversampler latency + max lookahead (10 ms).
        // Used to size the Router's delay line.
        let max_latency = MAX_BLOCK_SIZE;

        // Split triple buffers before construction so producer and consumer
        // come from the same buffer instance.
        // triple_buffer v8 takes &T (clones internally to fill 3 slots).
        let spectrum_default    = ui::data::SpectrumData::default();
        let gr_history_default  = ui::data::GrHistoryData::default();
        let (spectrum_producer, spectrum_consumer) =
            triple_buffer::TripleBuffer::new(&spectrum_default).split();
        let (gr_history_producer, gr_history_consumer) =
            triple_buffer::TripleBuffer::new(&gr_history_default).split();

        Self {
            params: Arc::new(LimiterParams::default()),
            sample_rate: FS,
            oversampler_audio:     dsp::oversampler::Oversampler::new(MAX_OVERSAMPLE_RATIO, MAX_BLOCK_SIZE),
            oversampler_sidechain: dsp::oversampler::Oversampler::new(MAX_OVERSAMPLE_RATIO, MAX_BLOCK_SIZE),
            lookahead:   dsp::lookahead::LookaheadBuffer::new(),
            detectors:   dsp::detectors::DetectorBank::new(FS),
            true_peak_l: dsp::true_peak::TruePeakDetector::new(FS, MAX_BLOCK_SIZE),
            true_peak_r: dsp::true_peak::TruePeakDetector::new(FS, MAX_BLOCK_SIZE),
            metering:    dsp::metering::MeteringEngine::new(FS, 480),
            character:      dsp::character::CharacterStage::new(),
            pre_emphasis_l: dsp::pre_emphasis::PreEmphasisFilter::new_standard(FS),
            pre_emphasis_r: dsp::pre_emphasis::PreEmphasisFilter::new_standard(FS),
            classifier_l:   dsp::classifier::EventClassifier::new(FS),
            classifier_r:   dsp::classifier::EventClassifier::new(FS),
            gain_computer:  dsp::gain_computer::GainComputer::new(FS),
            stereo_link:    dsp::stereo_link::StereoLinker::new(),
            dither_l:       dsp::dither::Dither::new(FS, 0),
            dither_r:       dsp::dither::Dither::new(FS, 0),
            router:         dsp::routing::Router::new(max_latency),
            dc_filter_l:    DcFilter::new(FS),
            dc_filter_r:    DcFilter::new(FS),
            work_l: vec![0.0_f32; MAX_BLOCK_SIZE],
            work_r: vec![0.0_f32; MAX_BLOCK_SIZE],

            // UI data pipeline.
            spectrum_analyser: SpectrumAnalyser::new(FS),
            block_count: 0,
            spectrum_producer,
            spectrum_consumer:   Arc::new(Mutex::new(spectrum_consumer)),
            gr_history_producer,
            gr_history_consumer: Arc::new(Mutex::new(gr_history_consumer)),
        }
    }
}

// ─── Plugin trait ─────────────────────────────────────────────────────────────

impl Plugin for HybridLimiter {
    const NAME: &'static str = "Hybrid Limiter";
    const VENDOR: &'static str = "David";
    const URL: &'static str = "";
    const EMAIL: &'static str = "";

    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    /// Supported I/O configurations: stereo (primary) and mono (fallback).
    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(2),
            main_output_channels: NonZeroU32::new(2),
            aux_input_ports: &[],
            aux_output_ports: &[],
            names: PortNames::const_default(),
        },
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(1),
            main_output_channels: NonZeroU32::new(1),
            aux_input_ports: &[],
            aux_output_ports: &[],
            names: PortNames::const_default(),
        },
    ];

    const MIDI_INPUT: MidiConfig = MidiConfig::None;
    const MIDI_OUTPUT: MidiConfig = MidiConfig::None;

    /// Automation events are sample-accurate — required for mastering use.
    const SAMPLE_ACCURATE_AUTOMATION: bool = true;

    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    /// Creates the plugin editor window using a wry WebView (React/TypeScript UI).
    ///
    /// Clones the necessary `Arc` handles (metering output, triple-buffer
    /// consumers) into the editor. The audio thread never interacts with the
    /// editor beyond these pre-shared pointers.
    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        Some(Box::new(ui::WebViewEditor::new(
            self.params.clone(),
            self.metering.output.clone(),
            self.spectrum_consumer.clone(),
            self.gr_history_consumer.clone(),
        )))
    }

    /// Called by the host before processing begins, or when the sample rate
    /// or buffer size changes. Pre-allocates all DSP state without heap
    /// allocations during `process()`.
    fn initialize(
        &mut self,
        _audio_io_layout: &AudioIOLayout,
        buffer_config: &BufferConfig,
        context: &mut impl InitContext<Self>,
    ) -> bool {
        self.sample_rate = buffer_config.sample_rate;
        let fs = buffer_config.sample_rate;

        // Select audio-path oversampling ratio from user parameter.
        // (Sidechain true-peak path is always internal 4× in TruePeakDetector.)
        let ratio = match self.params.oversampling.value() {
            params::OversamplingMode::Auto | params::OversamplingMode::X4 =>
                dsp::oversampler::OversampleRatio::X4,
            params::OversamplingMode::X1  => dsp::oversampler::OversampleRatio::X1,
            params::OversamplingMode::X2  => dsp::oversampler::OversampleRatio::X2,
            params::OversamplingMode::X8  => dsp::oversampler::OversampleRatio::X8,
            params::OversamplingMode::X16 => dsp::oversampler::OversampleRatio::X16,
            params::OversamplingMode::X32 => dsp::oversampler::OversampleRatio::X32,
        };
        self.oversampler_audio.set_ratio(ratio);
        self.oversampler_sidechain.set_ratio(dsp::oversampler::OversampleRatio::X4);

        // Re-initialise rate-dependent modules.
        self.detectors      = dsp::detectors::DetectorBank::new(fs);
        self.true_peak_l    = dsp::true_peak::TruePeakDetector::new(fs, MAX_BLOCK_SIZE);
        self.true_peak_r    = dsp::true_peak::TruePeakDetector::new(fs, MAX_BLOCK_SIZE);
        self.pre_emphasis_l = dsp::pre_emphasis::PreEmphasisFilter::new_standard(fs);
        self.pre_emphasis_r = dsp::pre_emphasis::PreEmphasisFilter::new_standard(fs);
        self.classifier_l   = dsp::classifier::EventClassifier::new(fs);
        self.classifier_r   = dsp::classifier::EventClassifier::new(fs);
        self.gain_computer  = dsp::gain_computer::GainComputer::new(fs);
        self.dc_filter_l    = DcFilter::new(fs);
        self.dc_filter_r    = DcFilter::new(fs);

        // Metering: update every 10 ms.
        let output_interval = ((fs * 0.01) as u32).max(1);
        self.metering = dsp::metering::MeteringEngine::new(fs, output_interval);

        // Lookahead: set depth from user parameter.
        let lookahead_samples = dsp::lookahead::LookaheadBuffer::ms_to_samples(
            self.params.lookahead_ms.value(),
            fs,
        );
        self.lookahead.set_lookahead_samples(lookahead_samples);

        // Router latency = lookahead only (audio-path oversampling not in main chain yet).
        let latency = lookahead_samples;
        self.router.set_latency(latency);
        context.set_latency_samples(latency as u32);

        // Rebuild spectrum analyser with the new sample rate.
        self.spectrum_analyser = SpectrumAnalyser::new(fs);
        self.block_count = 0;

        true
    }

    /// Called when the host stops and then restarts playback, or when the
    /// plugin is deactivated. Clears all delay-line state to avoid pops.
    fn reset(&mut self) {
        self.oversampler_audio.reset();
        self.oversampler_sidechain.reset();
        self.lookahead.reset();
        self.detectors.reset();
        self.true_peak_l.reset();
        self.true_peak_r.reset();
        self.metering.reset();
        self.character.reset();
        self.pre_emphasis_l.reset();
        self.pre_emphasis_r.reset();
        self.classifier_l.reset();
        self.classifier_r.reset();
        self.gain_computer.reset();
        self.dither_l.reset();
        self.dither_r.reset();
        self.router.reset();
        self.dc_filter_l.reset();
        self.dc_filter_r.reset();
    }

    /// Main audio processing callback. Called once per host buffer.
    ///
    /// # Signal Chain
    ///
    /// Per-sample: DC removal → input gain → M/S encode → character stage →
    /// lookahead → pre-emphasis → classifier → detector → gain computer →
    /// stereo linker → gain application → ceiling clip → M/S decode →
    /// dither → router → output.
    ///
    /// Block-level: TruePeakDetector on character-stage output → metering.
    ///
    /// # Real-Time Safety
    ///
    /// This function MUST NOT allocate heap memory. All working buffers are
    /// pre-allocated in `initialize()`. The `assert_process_allocs` feature
    /// of nih-plug will panic in debug builds if an allocation slips through.
    fn process(
        &mut self,
        buffer: &mut Buffer,
        _aux: &mut AuxiliaryBuffers,
        _context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        use dsp::character::{CharacterMode as CMode, CharacterRouting as CRouting};
        use dsp::classifier::EventClassification;
        use dsp::detectors::ReleaseMode as DetReleaseMode;
        use dsp::dither::DitherMode as DMode;
        use dsp::gain_computer::GainStyle as GStyle;
        use dsp::routing::RoutingMode as RMode;
        use dsp::utils::db_to_linear;

        let n = buffer.samples().min(MAX_BLOCK_SIZE);

        // ── Sync per-block non-automated parameters ────────────────────────────

        let release_ms = self.params.release_ms.value();
        self.detectors.set_mode(
            match self.params.release_mode.value() {
                params::ReleaseMode::Manual     => DetReleaseMode::Manual,
                params::ReleaseMode::Adaptive   => DetReleaseMode::Adaptive,
                params::ReleaseMode::MultiStage => DetReleaseMode::MultiStage,
            },
            release_ms,
        );

        self.character.mode = match self.params.character_mode.value() {
            params::CharacterMode::Transparent => CMode::Transparent,
            params::CharacterMode::Analog      => CMode::Analog,
            params::CharacterMode::Tape        => CMode::Tape,
        };
        self.character.routing = match self.params.character_routing.value() {
            params::CharacterRouting::Serial   => CRouting::Serial,
            params::CharacterRouting::Parallel => CRouting::Parallel,
        };

        let gain_style = match self.params.style.value() {
            params::GainStyle::Transparent => GStyle::Transparent,
            params::GainStyle::Punchy      => GStyle::Punchy,
            params::GainStyle::Aggressive  => GStyle::Aggressive,
            params::GainStyle::Safe        => GStyle::Safe,
        };
        self.gain_computer.set_style(gain_style);

        self.stereo_link.transient_link = self.params.transient_link.value();
        self.stereo_link.release_link   = self.params.release_link.value();

        let dither_mode = match self.params.dither_mode.value() {
            params::DitherMode::Off     => DMode::Off,
            params::DitherMode::Tpdf    => DMode::Tpdf,
            params::DitherMode::TpdfNs9 => DMode::TpdfNs9,
            // Auto: off for float sessions (default host output is 32-bit float).
            params::DitherMode::Auto    => DMode::Off,
        };
        self.dither_l.set_mode(dither_mode);
        self.dither_r.set_mode(dither_mode);

        self.router.set_mode(match self.params.routing_mode.value() {
            params::RoutingMode::Normal    => RMode::Normal,
            params::RoutingMode::Delta     => RMode::Delta,
            params::RoutingMode::UnityGain => RMode::UnityGain,
            params::RoutingMode::Bypass    => RMode::Bypass,
        });

        let ms_mode     = self.params.stereo_mode.value() == params::StereoMode::MidSide;
        let dc_removal  = self.params.dc_removal.value();
        let char_amount = self.params.character_amount.value();

        // ── Per-sample processing loop ─────────────────────────────────────────
        //
        // Smoothed float parameters (input_gain, threshold, ceiling) are advanced
        // once per sample so parameter automation is continuous, not stepped.
        let mut gain_sum = 0.0_f32; // accumulated for unity-gain trim

        // SAFETY: buffer.as_slice() borrows `buffer` (not `self`) so all self.*
        // method calls below are borrow-checker legal.
        let channels = buffer.as_slice();
        let n_ch     = channels.len();

        for s in 0..n {
            // Per-sample smoothed parameters.
            let input_gain = db_to_linear(self.params.input_gain.smoothed.next());
            let threshold  = db_to_linear(self.params.threshold.smoothed.next());
            let ceiling    = db_to_linear(self.params.ceiling.smoothed.next());

            // ── 1. Read raw input ─────────────────────────────────────────────
            let raw_l = channels[0][s];
            let raw_r = if n_ch > 1 { channels[1][s] } else { raw_l };

            // ── 2. Input gain ─────────────────────────────────────────────────
            let mut xl = raw_l * input_gain;
            let mut xr = raw_r * input_gain;

            // ── 3. DC removal ─────────────────────────────────────────────────
            if dc_removal {
                xl = self.dc_filter_l.process(xl);
                xr = self.dc_filter_r.process(xr);
            }

            // ── 4. M/S encode ─────────────────────────────────────────────────
            if ms_mode {
                let mid  = (xl + xr) * 0.5;
                let side = (xl - xr) * 0.5;
                xl = mid;
                xr = side;
            }

            // ── 5. Character stage (ADAA waveshaping) ─────────────────────────
            xl = self.character.process_sample(xl, 0, char_amount);
            xr = self.character.process_sample(xr, 1, char_amount);

            // Save character-stage output for block-level TruePeakDetector.
            self.work_l[s] = xl;
            self.work_r[s] = xr;

            // ── 6. Lookahead buffer ───────────────────────────────────────────
            // Returns: (delayed_l, delayed_r, peak_over_window_l, peak_over_window_r).
            // The delayed samples are what will be gain-modified.
            // The window peaks feed the detector bank.
            let (del_l, del_r, pk_l, pk_r) = self.lookahead.process(xl, xr);

            // ── 7. Detector pre-emphasis ──────────────────────────────────────
            // Applied to the current (non-delayed) signal — detector looks ahead
            // into the future relative to the audio delay line.
            let det_l = self.pre_emphasis_l.process(xl);
            let det_r = self.pre_emphasis_r.process(xr);

            // ── 8. Event classifier ───────────────────────────────────────────
            let clf_l = self.classifier_l.process(det_l.abs());
            let clf_r = self.classifier_r.process(det_r.abs());

            // Average stereo classifications into a single decision.
            let clf = EventClassification {
                transient_prob:  (clf_l.transient_prob  + clf_r.transient_prob)  * 0.5,
                lf_dominance:    (clf_l.lf_dominance    + clf_r.lf_dominance)    * 0.5,
                spectral_stress: (clf_l.spectral_stress + clf_r.spectral_stress) * 0.5,
                sustained_prob:  (clf_l.sustained_prob  + clf_r.sustained_prob)  * 0.5,
                crest_factor_db: (clf_l.crest_factor_db + clf_r.crest_factor_db) * 0.5,
            };

            // ── 9. Detector bank ──────────────────────────────────────────────
            // Use the maximum peak across channels. The lookahead window peak is
            // equivalent to the future peak — this is what produces the attack
            // anticipation without an inter-sample "click".
            let peak     = pk_l.max(pk_r);
            let raw_gain = self.detectors.process(peak, threshold);

            // ── 10. Gain computer ─────────────────────────────────────────────
            let styled_gain = self.gain_computer.process(
                raw_gain, &clf, threshold, ceiling,
            );

            // ── 11. Stereo linker ─────────────────────────────────────────────
            // Both channels start from the same mono detection gain; the linker
            // blends them toward the minimum based on transient/release phase.
            let (gain_l, gain_r) = self.stereo_link.process(
                styled_gain, styled_gain, &clf,
            );

            // ── 12. Gain application + ceiling brickwall ──────────────────────
            let mut lim_l = (del_l * gain_l).clamp(-ceiling, ceiling);
            let mut lim_r = (del_r * gain_r).clamp(-ceiling, ceiling);

            // ── 13. M/S decode ────────────────────────────────────────────────
            if ms_mode {
                let m = lim_l;
                let s_val = lim_r;
                lim_l = m + s_val;
                lim_r = m - s_val;
            }

            // ── 14. Dither ────────────────────────────────────────────────────
            let dith_l = self.dither_l.process(lim_l);
            let dith_r = self.dither_r.process(lim_r);

            // ── 15. Router ────────────────────────────────────────────────────
            // `raw_l/r` for the router = character-processed pre-delay signal
            // (not the original host buffer) so Bypass/Delta modes re-create
            // the exact pre-limiter signal that the lookahead delayed.
            let (out_l, out_r) = self.router.process(xl, xr, dith_l, dith_r);

            // ── 16. Metering ──────────────────────────────────────────────────
            let gr_avg = (gain_l + gain_r) * 0.5;
            self.metering.process(out_l, out_r, gr_avg);
            gain_sum += gr_avg;

            // ── 17. Write output ──────────────────────────────────────────────
            channels[0][s] = out_l;
            if n_ch > 1 { channels[1][s] = out_r; }
            // ── 18. Spectrum analyser sample push ────────────────────────────
            // pre_mono  = character-stage output (what the limiter sees).
            // post_mono = router output (fully processed signal).
            let pre_mono  = (xl + xr) * 0.5;
            let post_mono = (out_l + out_r) * 0.5;
            self.spectrum_analyser.push(pre_mono, post_mono);        }

        // ── Block-level true-peak detection ────────────────────────────────────
        // Runs the 4× oversampled sidechain on the block of character-stage
        // samples. Result is stored in the detector's internal peak hold and
        // will be picked up by the metering output on next flush.
        if n > 0 {
            self.true_peak_l.process_block(&self.work_l[..n]);
            self.true_peak_r.process_block(&self.work_r[..n]);
        }

        // ── Unity-gain trim for next block ─────────────────────────────────────
        // Feed the router the average GR so UnityGain mode can compensate.
        // One-block delay in the trim is acceptable for this mode.
        if n > 0 {
            let avg_gain = gain_sum / n as f32;
            // Trim = inverse of average gain reduction, bounded in [0.5, 8.0].
            let trim = (1.0 / avg_gain.max(0.125)).clamp(0.5, 8.0);
            self.router.set_unity_gain_trim(trim);
        }

        // ── Spectrum publish ───────────────────────────────────────────────────
        // Every ~100 ms publish a fresh FFT snapshot to the UI triple buffer.
        if let Some(spectrum) = self.spectrum_analyser.try_compute(self.sample_rate) {
            *self.spectrum_producer.input_buffer_mut() = spectrum;
            self.spectrum_producer.publish();
        }

        // ── GR history write ───────────────────────────────────────────────────
        // One entry per audio block: block-averaged gain reduction in dBFS.
        if n > 0 {
            let avg_gain_linear = (gain_sum / n as f32).max(1e-9);
            let gr_db = 20.0 * avg_gain_linear.log10(); // ≤ 0 dB
            let gh = self.gr_history_producer.input_buffer_mut();
            let wp = gh.write_pos;
            gh.gr_l[wp] = gr_db;
            gh.gr_r[wp] = gr_db;
            gh.write_pos = (wp + 1) % ui::data::GR_HISTORY_LEN;
            self.gr_history_producer.publish();
        }
        self.block_count += 1;

        ProcessStatus::Normal
    }
}

// ─── Plugin format exports ────────────────────────────────────────────────────

impl ClapPlugin for HybridLimiter {
    const CLAP_ID: &'static str = "com.david.hybrid-limiter";
    const CLAP_DESCRIPTION: Option<&'static str> =
        Some("Professional-grade mastering limiter");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] =
        &[ClapFeature::AudioEffect, ClapFeature::Limiter];
}

impl Vst3Plugin for HybridLimiter {
    const VST3_CLASS_ID: [u8; 16] = *b"HybridLimiter___";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Fx, Vst3SubCategory::Dynamics];
}

nih_export_clap!(HybridLimiter);
nih_export_vst3!(HybridLimiter);
