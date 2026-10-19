//! DSP engine sub-modules for the Hybrid Mastering Limiter.
//!
//! Each module corresponds to one discrete stage in the signal chain.
//! All modules share the same real-time safety contract:
//!
//! - **Zero allocations** in any `process()` / hot path.
//! - **Pre-allocated buffers** sized at `initialize()` time.
//! - **No locks** on callers that run on the audio thread.
//!   Lock-free communication (atomics / crossbeam-channel) only.
//!
//! # Module map
//!
//! | Module | Signal chain position |
//! |--------|-----------------------|
//! | `oversampler`   | Up/down-sample using polyphase FIR |
//! | `character`     | Waveshaping with ADAA |
//! | `lookahead`     | Audio delay + O(1) peak tracking |
//! | `true_peak`     | ITU-R BS.1770-4 true peak detector |
//! | `pre_emphasis`  | Psychoacoustic tilt on detector path |
//! | `detectors`     | Parallel envelope follower bank |
//! | `classifier`    | Event classifier (transient/sustained/LF) |
//! | `gain_computer` | Style-specific gain reduction curve |
//! | `stereo_link`   | Dual transient+release stereo linking |
//! | `dither`        | TPDF + 9th-order noise shaping |
//! | `metering`      | BS.1770 LUFS / TP / LRA / correlation |
//! | `routing`       | Normal / Delta / Unity Gain / Bypass |
//! | `utils`         | Shared math helpers |
//! | `filter_coefficients` | Generated FIR / biquad coefficients |

pub mod character;
pub mod classifier;
pub mod detectors;
pub mod dither;
pub mod filter_coefficients;
pub mod gain_computer;
pub mod lookahead;
pub mod metering;
pub mod oversampler;
pub mod pre_emphasis;
pub mod routing;
pub mod stereo_link;
pub mod true_peak;
pub mod utils;
