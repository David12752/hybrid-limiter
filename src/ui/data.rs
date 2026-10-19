//! Shared data structures for the audio-thread → UI pipeline.
//!
//! These types are passed across thread boundaries using lock-free triple
//! buffers (`triple_buffer::TripleBuffer`). The audio thread writes via
//! `Input<T>`; the UI thread reads via `Output<T>`.
//!
//! All array sizes are deliberately small enough that a single Copy/Clone
//! fits comfortably in a few cache lines without heap allocation at use time.

/// Number of FFT magnitude bins exposed to the spectrum display.
pub const SPECTRUM_BINS: usize = 1024;

/// Number of gain-reduction history samples stored in the ring buffer.
/// At a typical UI update rate of ~60 fps this covers roughly 34 seconds.
pub const GR_HISTORY_LEN: usize = 2048;

// ─── SpectrumData ─────────────────────────────────────────────────────────────

/// Pre- and post-limiting FFT magnitudes for the spectrum analyser display.
///
/// Written by the audio thread every `SPECTRUM_UPDATE_INTERVAL` blocks.
/// Read by the UI thread via `triple_buffer::Output<SpectrumData>`.
#[derive(Clone)]
pub struct SpectrumData {
    /// Input (pre-limiter) spectrum in dBFS. Silence ≈ −90 dB.
    pub pre_magnitude_db: [f32; SPECTRUM_BINS],
    /// Output (post-limiter) spectrum in dBFS. Silence ≈ −90 dB.
    pub post_magnitude_db: [f32; SPECTRUM_BINS],
    /// Host sample rate at last FFT computation — needed to map bins to Hz.
    pub sample_rate: f32,
    /// Monotonically increasing counter incremented on every write.
    /// The UI can compare this to detect stale data.
    pub timestamp: u64,
}

impl Default for SpectrumData {
    fn default() -> Self {
        Self {
            pre_magnitude_db:  [-90.0_f32; SPECTRUM_BINS],
            post_magnitude_db: [-90.0_f32; SPECTRUM_BINS],
            sample_rate: 44100.0,
            timestamp: 0,
        }
    }
}

// ─── GrHistoryData ────────────────────────────────────────────────────────────

/// Ring-buffer of recent gain-reduction values for the GR trace overlay.
///
/// Written by the audio thread every block; read by the UI thread.
#[derive(Clone)]
pub struct GrHistoryData {
    /// Gain reduction for the left channel in dB (0 = no reduction, negative = reducing).
    pub gr_l: [f32; GR_HISTORY_LEN],
    /// Gain reduction for the right channel in dB.
    pub gr_r: [f32; GR_HISTORY_LEN],
    /// Next write position in the ring buffer.
    pub write_pos: usize,
}

impl Default for GrHistoryData {
    fn default() -> Self {
        Self {
            gr_l:      [0.0_f32; GR_HISTORY_LEN],
            gr_r:      [0.0_f32; GR_HISTORY_LEN],
            write_pos: 0,
        }
    }
}

// ─── MeteringData (snapshot, for UI rendering) ────────────────────────────────

/// A single-frame snapshot of all metering outputs.
///
/// The UI assembles this from the individual atomics in `MeteringOutput`
/// once per display frame. Not used for cross-thread transfer — just a
/// convenient bundle for widget draw calls.
pub struct MeteringData {
    pub gr_l:          f32,
    pub gr_r:          f32,
    pub lufs_i:        f32,
    pub lufs_s:        f32,
    pub lufs_m:        f32,
    pub lra:           f32,
    pub tp_l:          f32,
    pub tp_r:          f32,
    pub correlation:   f32,
    pub crest_factor:  f32,
    pub input_peak_l:  f32,
    pub input_peak_r:  f32,
}
