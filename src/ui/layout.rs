//! Window size definitions and section geometry.
//!
//! The UI is designed at **medium** (840 × 390 logical pixels) and scaled
//! uniformly via `ViziaState`'s user-scale-factor.
//!
//! | Preset | Scale | Logical size |
//! |--------|-------|-------------|
//! | Small  | 2/3   | 560 × 260   |
//! | Medium | 1.0   | 840 × 390   |
//! | Large  | 4/3   | 1120 × 520  |
//!
//! All pixel values in the UI source code are **medium-scale** values.
//! vizia's coordinate system follows the scale factor, so every element
//! renders proportionally across all three size presets.

// ─── Reference (medium) dimensions ───────────────────────────────────────────

/// Reference window width in logical pixels (medium preset).
pub const WINDOW_WIDTH:  u32 = 840;
/// Reference window height in logical pixels (medium preset).
pub const WINDOW_HEIGHT: u32 = 390;

// ─── Scale factors ────────────────────────────────────────────────────────────

/// User scale factor for the Small preset (560 × 260).
pub const SCALE_SMALL:  f64 = 2.0 / 3.0;
/// User scale factor for the Medium preset (840 × 390) — the design reference.
pub const SCALE_MEDIUM: f64 = 1.0;
/// User scale factor for the Large preset (1120 × 520).
pub const SCALE_LARGE:  f64 = 4.0 / 3.0;

// ─── Section heights (medium, in logical pixels) ──────────────────────────────

/// Header bar height — contains name, selectors, size buttons.
pub const LAYOUT_HEADER_HEIGHT:   f32 = 36.0;
/// Combined spectrum/controls display area height.
pub const LAYOUT_DISPLAY_HEIGHT:  f32 = 240.0;
/// Meter bar height at the bottom.
pub const LAYOUT_METER_HEIGHT:    f32 = 110.0;

// ─── Section widths (medium) ──────────────────────────────────────────────────

/// Spectrum analyser display width (left portion of the display area).
pub const LAYOUT_DISPLAY_WIDTH:   f32 = 560.0;
/// Controls area width (right portion of the display area).
pub const LAYOUT_CONTROLS_WIDTH:  f32 = 280.0;

// ─── Meter section widths ─────────────────────────────────────────────────────

/// GR meters (L + R) combined width.
pub const LAYOUT_GR_METERS_WIDTH:    f32 = 120.0;
/// LUFS meters (M/S/I/LRA) combined width.
pub const LAYOUT_LUFS_METERS_WIDTH:  f32 = 400.0;
/// True-peak meters (L + R) combined width.
pub const LAYOUT_TP_METERS_WIDTH:    f32 = 160.0;
/// Correlation + crest-factor combined width.
pub const LAYOUT_CORR_WIDTH:         f32 = 80.0;

// ─── Common spacing ───────────────────────────────────────────────────────────

/// Outer padding applied inside panel borders.
pub const LAYOUT_PADDING: f32 = 8.0;
/// Gap between adjacent controls in a row.
pub const LAYOUT_GAP:     f32 = 4.0;
