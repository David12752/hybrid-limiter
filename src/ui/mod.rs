//! Hybrid Limiter UI module — wry WebView + React frontend.
//!
//! # Architecture
//!
//! The UI is a React/TypeScript application (built by Vite) embedded inside a
//! `wry` WebView child window.  Communication between the Rust host and the
//! web front-end happens through a JSON IPC channel:
//!
//! - JS → Rust : `window.ipc.postMessage(json)` (parameter changes, resize)
//! - Rust → JS : `webview.evaluate_script(js)` (meter data, initial params)
//!
//! The DSP engine is completely untouched — this module only reads from:
//! - `Arc<MeteringOutput>` — atomic metering values
//! - `triple_buffer::Output<SpectrumData>` — FFT magnitudes
//! - `triple_buffer::Output<GrHistoryData>` — GR trace history
//! - nih-plug's parameter system (via GuiContext)

pub mod data;
pub mod ipc;
pub mod webview_editor;

pub use webview_editor::WebViewEditor;
