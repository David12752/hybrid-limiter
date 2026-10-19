//! JSON IPC message types exchanged between the Rust host and the WebView UI.
//!
//! # Protocol
//!
//! JavaScript → Rust: `window.ipc.postMessage(JSON)` (wry injects `window.ipc`).
//! Rust → JavaScript: `webview.evaluate_script("window.__bridge.onMeter({…})")`.
//!
//! Every message is a JSON object with a `"type"` discriminator.

use serde::{Deserialize, Serialize};

// ─── JS → Rust ────────────────────────────────────────────────────────────────

/// Messages sent from the React UI to the Rust host.
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum InMessage {
    /// Request initial parameter values + open the session.
    Init,

    /// Start an automation gesture for `id`.
    BeginParam { id: String },

    /// Set `id` to `normalized` value (0.0 … 1.0).
    SetParam { id: String, normalized: f32 },

    /// End the automation gesture for `id`.
    EndParam { id: String },

    /// Scale the UI window: 2/3, 1.0, or 4/3.
    Resize { scale: f32 },

    /// Ask Rust to push the latest meter snapshot right now.
    ReqMeters,
}

// ─── Rust → JS ────────────────────────────────────────────────────────────────

/// Meter snapshot pushed to JS every ~16 ms.
#[derive(Debug, Serialize)]
pub struct MeterPayload {
    pub gr_l: f32,
    pub gr_r: f32,
    pub lufs_m: f32,
    pub lufs_s: f32,
    pub lufs_i: f32,
    pub lra: f32,
    pub true_peak_dbtp: f32,
    pub correlation: f32,
    pub crest_db: f32,
    /// Pre-limiting spectrum: 256 dBFS values (log-spaced from 20 Hz–Nyquist).
    pub spectrum_pre:  Vec<f32>,
    /// Post-limiting spectrum: 256 dBFS values.
    pub spectrum_post: Vec<f32>,
    pub sample_rate: f32,
}

/// All parameter values (normalized 0..1) — sent on `Init` or automation change.
#[derive(Debug, Serialize, Default)]
pub struct ParamPayload {
    pub input_gain:        f32,
    pub threshold:         f32,
    pub ceiling:           f32,
    pub lookahead_ms:      f32,
    pub release_ms:        f32,
    pub character_amount:  f32,
    pub transient_link:    f32,
    pub release_link:      f32,
    pub dc_removal:        f32,
    pub release_mode:      f32,
    pub character_mode:    f32,
    pub character_routing: f32,
    pub style:             f32,
    pub oversampling:      f32,
    pub stereo_mode:       f32,
    pub dither_mode:       f32,
    pub routing_mode:      f32,
}
