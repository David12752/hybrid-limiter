//! Vertical bar meter widget — used for GR and True-Peak displays.
//!
//! The bar fills from the **top** for gain reduction (more reduction = taller bar)
//! or from the **bottom** for true peak (louder signal = taller bar).
//!
//! # Color gradient
//! Green (#00C864) → orange (#FFA500) → red (#FF3232).
//! The transition matches standard metering conventions:
//! - GR: green (low reduction), red (heavy reduction).
//! - TP: green (well below 0 dBTP), red (at/above 0 dBTP).

use std::cell::Cell;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use nih_plug_vizia::vizia::prelude::*;
use nih_plug_vizia::vizia::vg;

use crate::dsp::metering::MeteringOutput;
use super::super::theme::*;

// ─── Mode ─────────────────────────────────────────────────────────────────────

/// Whether this instance shows gain reduction or true-peak level.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum VBarMode {
    /// Gain reduction: range 0 dB (top, empty) → -24 dB (bottom, full).
    GainReduction,
    /// True-peak: range -36 dBTP (bottom, empty) → 0 dBTP (top, full).
    TruePeak,
}

// ─── Widget ──────────────────────────────────────────────────────────────────

/// Vertical bar meter that reads live values from `MeteringOutput` atomics.
///
/// Layout:
/// ```text
/// ┌────────────┐
/// │  label (L) │ ← channel label
/// │  ┌──────┐  │
/// │  │ bar  │  │ ← colored fill
/// │  └──────┘  │
/// │  -18.3 dB  │ ← numeric readout
/// └────────────┘
/// ```
pub struct VBarMeter {
    metering: Arc<MeteringOutput>,
    mode:     VBarMode,
    channel:  Channel,
    /// Smoothed display value (dB). Updated in draw() via interior mutability.
    smoothed: Cell<f32>,
}

/// Which audio channel to display.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    Left,
    Right,
}

impl VBarMeter {
    /// Build and insert the widget into the Vizia context.
    ///
    /// # Arguments
    /// * `metering` — shared metering output from the audio thread.
    /// * `mode`     — `GainReduction` or `TruePeak`.
    /// * `channel`  — `Left` or `Right`.
    pub fn new<'a>(
        cx:       &'a mut Context,
        metering: Arc<MeteringOutput>,
        mode:     VBarMode,
        channel:  Channel,
    ) -> Handle<'a, Self> {
        let initial = match mode {
            VBarMode::GainReduction => 0.0_f32,
            VBarMode::TruePeak      => -36.0_f32,
        };
        Self { metering, mode, channel, smoothed: Cell::new(initial) }
            .build(cx, |_cx| {})
    }

    /// Read the raw (unsmoothed) dB value from the shared atomics.
    fn raw_db(&self) -> f32 {
        match self.mode {
            VBarMode::GainReduction => {
                // `gain_reduction_db` is always ≤ 0 (0 = no reduction).
                f32::from_bits(
                    self.metering.gain_reduction_db.load(Ordering::Relaxed)
                ).max(-48.0)
            }
            VBarMode::TruePeak => {
                f32::from_bits(
                    self.metering.true_peak_dbtp.load(Ordering::Relaxed)
                ).clamp(-48.0, 3.0)
            }
        }
    }
}

// ─── View implementation ──────────────────────────────────────────────────────

impl View for VBarMeter {
    fn element(&self) -> Option<&'static str> {
        Some("vbar-meter")
    }

    fn draw(&self, cx: &mut DrawContext, canvas: &mut Canvas) {
        let bounds = cx.bounds();
        if bounds.w < 2.0 || bounds.h < 2.0 {
            return;
        }

        // Smooth the incoming value with a simple IIR (≈30 ms at 60 fps).
        // Cell enables mutation from &self during draw.
        let target = self.raw_db();
        let alpha  = 0.15_f32;
        let prev   = self.smoothed.get();
        let next   = match self.mode {
            VBarMode::GainReduction => {
                if target < prev { target } else { prev + alpha * (target - prev) }
            }
            VBarMode::TruePeak => {
                if target > prev { target } else { prev + (alpha * 0.3) * (target - prev) }
            }
        };
        self.smoothed.set(next);

        let x = bounds.x;
        let y = bounds.y;
        let w = bounds.w;
        let h = bounds.h;

        // ── Layout within the bounding box ────────────────────────────────────
        let label_h   = 14.0_f32;   // channel label at the top
        let readout_h = 14.0_f32;   // numeric readout at the bottom
        let pad       = 2.0_f32;    // inner horizontal padding
        let bar_x     = x + pad;
        let bar_w     = w - 2.0 * pad;
        let bar_y     = y + label_h + pad;
        let bar_h     = h - label_h - readout_h - 2.0 * pad;

        if bar_h < 2.0 || bar_w < 2.0 {
            return;
        }

        // ── GR / TP range mapping ──────────────────────────────────────────────
        let (range_min, range_max) = match self.mode {
            VBarMode::GainReduction => (-24.0_f32, 0.0_f32),
            VBarMode::TruePeak      => (-36.0_f32, 0.0_f32),
        };
        // Normalize 0.0 (empty) → 1.0 (full).
        let normalized = ((next - range_max) / (range_min - range_max)).clamp(0.0, 1.0);

        // ── Background (track) ────────────────────────────────────────────────
        let mut path = vg::Path::new();
        path.rect(bar_x, bar_y, bar_w, bar_h);
        canvas.fill_path(&path, &vg::Paint::color(vg_color(COLOR_BG_MID)));

        // ── Colored fill ──────────────────────────────────────────────────────
        if normalized > 0.001 {
            let fill_h = bar_h * normalized;
            // Bar fills from the top for both GR and TP for visual symmetry:
            //   GR fills down (0 dB at top → −24 dB at bottom).
            //   TP fills up from bottom (−36 at bottom → 0 at top).
            let (fill_x, fill_y, fill_w, fill_h_actual) = match self.mode {
                VBarMode::GainReduction => {
                    (bar_x, bar_y, bar_w, fill_h) // fill from top downward
                }
                VBarMode::TruePeak => {
                    (bar_x, bar_y + bar_h - fill_h, bar_w, fill_h) // fill from bottom up
                }
            };

            // Color: lerp from green (low) → orange (mid) → red (high).
            let fill_color = lerp_meter_color(normalized);

            let mut fill_path = vg::Path::new();
            fill_path.rect(fill_x, fill_y, fill_w, fill_h_actual);
            canvas.fill_path(&fill_path, &vg::Paint::color(fill_color));
        }

        // ── Track border ──────────────────────────────────────────────────────
        let mut border = vg::Path::new();
        border.rect(bar_x, bar_y, bar_w, bar_h);
        let border_paint = vg::Paint::color(vg_color(COLOR_BORDER_SUBTLE));
        canvas.stroke_path(&border, &border_paint);

        // ── Tick marks at key levels ──────────────────────────────────────────
        let tick_levels: &[f32] = match self.mode {
            VBarMode::GainReduction => &[-6.0, -12.0, -18.0],
            VBarMode::TruePeak      => &[-18.0, -12.0, -6.0, -3.0, -1.0],
        };
        let tick_paint = vg::Paint::color(vg_color(COLOR_BORDER_ACTIVE));
        for &level in tick_levels {
            let t = ((level - range_max) / (range_min - range_max)).clamp(0.0, 1.0);
            let tick_y = match self.mode {
                VBarMode::GainReduction => bar_y + bar_h * t,
                VBarMode::TruePeak      => bar_y + bar_h * (1.0 - t),
            };
            let mut tick_path = vg::Path::new();
            tick_path.move_to(bar_x, tick_y);
            tick_path.line_to(bar_x + bar_w, tick_y);
            canvas.stroke_path(&tick_path, &tick_paint);
        }

        // ── Channel label (L / R) ──────────────────────────────────────────────
        let ch_label = match self.channel {
            Channel::Left  => "L",
            Channel::Right => "R",
        };
        let mut label_paint = vg::Paint::color(vg_color(COLOR_TEXT_SECONDARY));
        label_paint.set_font_size(FONT_SIZE_LABEL);
        label_paint.set_text_align(vg::Align::Center);
        label_paint.set_text_baseline(vg::Baseline::Middle);
        let _ = canvas.fill_text(x + w * 0.5, y + label_h * 0.5, ch_label, &label_paint);

        // ── Numeric readout ──────────────────────────────────────────────────
        let readout_text = format_db(next, self.mode);
        let readout_y = y + h - readout_h * 0.5;
        let mut ro_paint = vg::Paint::color(vg_color(COLOR_TEXT_SECONDARY));
        ro_paint.set_font_size(FONT_SIZE_LABEL);
        ro_paint.set_text_align(vg::Align::Center);
        ro_paint.set_text_baseline(vg::Baseline::Middle);
        let _ = canvas.fill_text(x + w * 0.5, readout_y, &readout_text, &ro_paint);
    }
}

// ─── Helpers ──────────────────────────────────────────────────────────────────

/// Linearly interpolate the meter color from green → orange → red.
/// `t` in [0.0, 1.0] where 0.0 = minimal activity, 1.0 = maximum.
fn lerp_meter_color(t: f32) -> vg::Color {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        // Green (#00C864) → Orange (#FFA500)
        let u = t * 2.0;
        let r = lerp_u8(COLOR_GR_LOW[0],  COLOR_GR_MID[0],  u);
        let g = lerp_u8(COLOR_GR_LOW[1],  COLOR_GR_MID[1],  u);
        let b = lerp_u8(COLOR_GR_LOW[2],  COLOR_GR_MID[2],  u);
        vg::Color::rgb(r, g, b)
    } else {
        // Orange (#FFA500) → Red (#FF3232)
        let u = (t - 0.5) * 2.0;
        let r = lerp_u8(COLOR_GR_MID[0],  COLOR_GR_HIGH[0], u);
        let g = lerp_u8(COLOR_GR_MID[1],  COLOR_GR_HIGH[1], u);
        let b = lerp_u8(COLOR_GR_MID[2],  COLOR_GR_HIGH[2], u);
        vg::Color::rgb(r, g, b)
    }
}

#[inline]
fn lerp_u8(a: u8, b: u8, t: f32) -> u8 {
    (a as f32 + (b as f32 - a as f32) * t).round() as u8
}

/// Format a dB value for the numeric readout.
fn format_db(val: f32, mode: VBarMode) -> String {
    match mode {
        VBarMode::GainReduction => {
            if val >= -0.05 {
                "  0.0".to_string()
            } else if val > -10.0 {
                format!(" {:.1}", val)
            } else {
                format!("{:.1}", val)
            }
        }
        VBarMode::TruePeak => {
            if val >= -0.05 {
                format!("{:+.1}", val)
            } else if val > -10.0 {
                format!(" {:.1}", val)
            } else {
                format!("{:.1}", val)
            }
        }
    }
}
