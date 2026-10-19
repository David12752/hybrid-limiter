//! Fixed-capacity lookahead buffer with O(1) peak tracking.
//!
//! The lookahead buffer delays the audio path so the gain computer can
//! "see ahead" and start reducing gain before a peak arrives. This is
//! what eliminates the audible click you would get from instantaneous
//! limiting without lookahead.
//!
//! # Design
//!
//! Two structures operate in tandem per channel:
//! - `CircularBuffer` — stores the delayed audio samples (O(1) read/write).
//! - `MonotonicDeque` — maintains the sliding-window maximum in O(1) amortised
//!   time (Lemire 2006 "Streaming Maximum-Minimum Filter Using No More than
//!   Three Comparisons per Element").
//!
//! The buffer capacity is fixed at `max_lookahead_samples` so no allocation
//! occurs at runtime.
//!
//! # Reference
//!
//! Lemire, D. (2006). "Streaming Maximum-Minimum Filter Using No More
//! than Three Comparisons per Element".
//! arXiv:cs/0610046.

// Maximum lookahead in samples at the highest expected sample rate (192 kHz)
// with the maximum user-selectable lookahead (10 ms):
// 192_000 × 0.010 = 1920 samples.  Round up to a power of two for cheap modulo.
const MAX_LOOKAHEAD_SAMPLES: usize = 2048;

// ─── Circular audio buffer ─────────────────────────────────────────────────

struct CircularBuffer {
    buf: [f32; MAX_LOOKAHEAD_SAMPLES],
    read:  usize,
    write: usize,
    len:   usize, // active length (lookahead depth in samples)
}

impl CircularBuffer {
    fn new() -> Self {
        Self {
            buf:   [0.0; MAX_LOOKAHEAD_SAMPLES],
            read:  0,
            write: 0,
            len:   0,
        }
    }

    /// Set the active lookahead length. Must be ≤ `MAX_LOOKAHEAD_SAMPLES`.
    fn set_len(&mut self, samples: usize) {
        debug_assert!(samples <= MAX_LOOKAHEAD_SAMPLES);
        self.len   = samples;
        self.read  = 0;
        self.write = 0;
        self.buf.fill(0.0);
    }

    /// Push a new sample and return the delayed output.
    #[inline]
    fn push(&mut self, input: f32) -> f32 {
        let out = self.buf[self.read];
        self.buf[self.write] = input;
        self.read  = (self.read  + 1) % self.len.max(1);
        self.write = (self.write + 1) % self.len.max(1);
        out
    }

    fn reset(&mut self) {
        self.buf.fill(0.0);
        self.read  = 0;
        self.write = 0;
    }
}

// ─── Monotonic deque peak tracker ─────────────────────────────────────────

/// Sliding-window maximum via a monotonic deque.
///
/// Maintains a deque of (value, position) pairs such that values are
/// decreasing. The front of the deque is always the maximum over the window.
///
/// Amortised O(1) per sample because each element is enqueued and dequeued
/// at most once.
///
/// Max deque size = window size = max lookahead ≤ 2048.
struct MonotonicDeque {
    buf:    [(f32, usize); MAX_LOOKAHEAD_SAMPLES], // (|amplitude|, position)
    front:  usize,
    back:   usize,
    filled: usize,
    pos:    usize, // global sample position counter
    window: usize, // active window size in samples
}

impl MonotonicDeque {
    fn new() -> Self {
        Self {
            buf:    [(0.0, 0); MAX_LOOKAHEAD_SAMPLES],
            front:  0,
            back:   0,
            filled: 0,
            pos:    0,
            window: 0,
        }
    }

    fn set_window(&mut self, samples: usize) {
        self.window  = samples;
        self.front   = 0;
        self.back    = 0;
        self.filled  = 0;
        self.pos     = 0;
        self.buf.iter_mut().for_each(|e| *e = (0.0, 0));
    }

    /// Push an absolute amplitude value and return the current window maximum.
    #[inline]
    fn push(&mut self, amplitude: f32) -> f32 {
        // Evict expired entries from the front.
        while self.filled > 0
            && self.pos.wrapping_sub(self.buf[self.front].1) >= self.window
        {
            self.front  = (self.front + 1) % MAX_LOOKAHEAD_SAMPLES;
            self.filled -= 1;
        }

        // Pop smaller values from the back (maintain decreasing invariant).
        while self.filled > 0
            && self.buf[(self.back + MAX_LOOKAHEAD_SAMPLES - 1) % MAX_LOOKAHEAD_SAMPLES].0
                <= amplitude
        {
            if self.filled == 0 { break; }
            self.back   = (self.back + MAX_LOOKAHEAD_SAMPLES - 1) % MAX_LOOKAHEAD_SAMPLES;
            self.filled -= 1;
        }

        // Enqueue new entry.
        self.buf[self.back] = (amplitude, self.pos);
        self.back    = (self.back + 1) % MAX_LOOKAHEAD_SAMPLES;
        self.filled += 1;
        self.pos    += 1;

        // Maximum is at the front.
        if self.filled > 0 { self.buf[self.front].0 } else { 0.0 }
    }

    fn reset(&mut self) {
        self.front  = 0;
        self.back   = 0;
        self.filled = 0;
        self.pos    = 0;
    }
}

// ─── LookaheadBuffer ──────────────────────────────────────────────────────

/// Combined lookahead audio delay + sliding peak tracker (stereo).
///
/// Provides:
/// - A delayed audio output (by `lookahead_samples`).
/// - The peak amplitude over the lookahead window, for use by the detector.
pub struct LookaheadBuffer {
    audio:   [CircularBuffer; 2],
    peaks:   [MonotonicDeque; 2],
    samples: usize,
}

impl LookaheadBuffer {
    /// Create a zero-initialised lookahead buffer.
    pub fn new() -> Self {
        Self {
            audio: [CircularBuffer::new(), CircularBuffer::new()],
            peaks: [MonotonicDeque::new(), MonotonicDeque::new()],
            samples: 0,
        }
    }

    /// Set the lookahead depth in samples (must be ≤ `MAX_LOOKAHEAD_SAMPLES`).
    ///
    /// Resets the internal state to silence. Should only be called from
    /// `initialize()` or when the user changes the lookahead parameter.
    pub fn set_lookahead_samples(&mut self, samples: usize) {
        debug_assert!(
            samples <= MAX_LOOKAHEAD_SAMPLES,
            "Requested lookahead {samples} exceeds max {MAX_LOOKAHEAD_SAMPLES}"
        );
        self.samples = samples;
        for ch in 0..2 {
            self.audio[ch].set_len(samples);
            self.peaks[ch].set_window(samples);
        }
    }

    /// Convert a lookahead time in milliseconds to samples.
    pub fn ms_to_samples(ms: f32, sample_rate: f32) -> usize {
        (ms * 0.001 * sample_rate).round() as usize
    }

    /// Process one stereo sample pair.
    ///
    /// Returns `(delayed_l, delayed_r, peak_l, peak_r)` where:
    /// - `delayed_*` is the input sample delayed by `lookahead_samples`.
    /// - `peak_*`    is the maximum `|amplitude|` over the lookahead window.
    ///
    /// The peak values are what the detector uses; the delayed audio is what
    /// gets multiplied by the computed gain reduction.
    #[inline]
    pub fn process(&mut self, l: f32, r: f32) -> (f32, f32, f32, f32) {
        let delayed_l = self.audio[0].push(l);
        let delayed_r = self.audio[1].push(r);
        let peak_l    = self.peaks[0].push(l.abs());
        let peak_r    = self.peaks[1].push(r.abs());
        (delayed_l, delayed_r, peak_l, peak_r)
    }

    /// Current lookahead depth in samples.
    pub fn lookahead_samples(&self) -> usize { self.samples }

    /// Reset all state to silence.
    pub fn reset(&mut self) {
        for ch in 0..2 {
            self.audio[ch].reset();
            self.peaks[ch].reset();
        }
    }
}

impl Default for LookaheadBuffer {
    fn default() -> Self { Self::new() }
}

// ─── Tests ────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delay_accuracy() {
        let mut buf = LookaheadBuffer::new();
        buf.set_lookahead_samples(4);

        // Push 1.0 into L and silence into R.
        let (d0_l, _, _, _) = buf.process(1.0, 0.0);
        let (d1_l, _, _, _) = buf.process(0.0, 0.0);
        let (d2_l, _, _, _) = buf.process(0.0, 0.0);
        let (d3_l, _, _, _) = buf.process(0.0, 0.0);
        // After 4 pushes the initial 1.0 should emerge.
        let (d4_l, _, _, _) = buf.process(0.0, 0.0);

        assert!(d0_l.abs() < 1e-6, "sample 0 delayed output should still be silence");
        assert!(d4_l.abs() > 0.9, "sample 4 should contain the delayed impulse");
        let _ = (d1_l, d2_l, d3_l); // suppress unused warnings
    }

    #[test]
    fn peak_tracks_maximum() {
        let mut buf = LookaheadBuffer::new();
        buf.set_lookahead_samples(8);

        let mut max_peak = 0.0_f32;
        let values = [0.1_f32, 0.9, 0.3, 0.5, 0.2, 0.1, 0.05, 0.05];
        for &v in &values {
            let (_, _, pl, _) = buf.process(v, 0.0);
            max_peak = max_peak.max(pl);
        }
        // Peak within the window must equal the maximum input value.
        assert!(
            max_peak >= 0.89,
            "peak tracker must capture 0.9, got {max_peak}"
        );
    }

    #[test]
    fn reset_clears_state() {
        let mut buf = LookaheadBuffer::new();
        buf.set_lookahead_samples(4);
        buf.process(1.0, 1.0);
        buf.reset();
        let (l, r, pl, pr) = buf.process(0.0, 0.0);
        assert!(l.abs() < 1e-6 && r.abs() < 1e-6, "audio must be silent after reset");
        let _ = (pl, pr);
    }
}
