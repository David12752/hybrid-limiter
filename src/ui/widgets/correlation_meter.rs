//! Correlation and crest-factor display widget.
//!
//! Shows L/R phase correlation as a horizontal needle meter, with the crest
//! factor as a numeric readout below.
//!
//! # Correlation bar
//! The bar spans −1 (left, out-of-phase) to +1 (right, mono/in-phase).
//! The needle / fill is colored:
//!   - +1  → accent blue (#4A9EFF) — perfect mono signal
//!   - 0   → accent blue (neutral)
//!   -  −1 → warning orange (#FF8C00) — out-of-phase (potential issues)
//!
//! Layout (80 × 110 px, medium scale):
//! ```text
//! ┌──────────┐
//! │  CORR    │  ← header
//! │ [-|----] │  ← horizontal needle bar
//! │  +0.92   │  ← numeric readout
//! │──────────│
//! │  CREST   │  ← header
//! │  12.3 dB │  ← numeric readout
//! └──────────┘
//! ```

use std::cell::Cell;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use nih_plug_vizia::vizia::prelude::*;
use nih_plug_vizia::vizia::vg;

use crate::dsp::metering::MeteringOutput;
use super::super::theme::*;

// ─── Widget ──────────────────────────────────────────────────────────────────

/// Composite widget showing L/R correlation bar + crest factor readout.
pub struct CorrelationMeter {
    metering:  Arc<MeteringOutput>,
    /// Smoothed correlation value in [-1.0, 1.0].
    smoothed_corr: Cell<f32>,
}

fn load_f32(atom: &std::sync::atomic::AtomicU32) -> f32 {
    f32::from_bits(atom.load(Ordering::Relaxed))
}

impl CorrelationMeter {
    /// Build and insert the widget into the Vizia context.
    pub fn new<'a>(
        cx:       &'a mut Context,
        metering: Arc<MeteringOutput>,
    ) -> Handle<'a, Self> {
        Self { metering, smoothed_corr: Cell::new(0.0) }.build(cx, |_cx| {})
    }
}

// ─── View implementation ──────────────────────────────────────────────────────

impl View for CorrelationMeter {
    fn element(&self) -> Option<&'static str> {
        Some("correlation-meter")
    }

    fn draw(&self, cx: &mut DrawContext, canvas: &mut Canvas) {
        let bounds = cx.bounds();
        if bounds.w < 4.0 || bounds.h < 4.0 {
            return;
        }

        // Smooth correlation with interior mutability.
        let target = load_f32(&self.metering.correlation).clamp(-1.0, 1.0);
        let alpha  = 0.12_f32;
        let prev   = self.smoothed_corr.get();
        let smoothed = prev + alpha * (target - prev);
        self.smoothed_corr.set(smoothed);

        let pad = 4.0_f32;
        let x   = bounds.x + pad;
        let w   = bounds.w - 2.0 * pad;
        let mid_y = bounds.y + bounds.h * 0.37;   // vertical split point

        // ─── Upper half: correlation ───────────────────────────────────────────

        // "CORR" label.
        let corr_label_y = bounds.y + 13.0;
        draw_small_label(canvas, x + w * 0.5, corr_label_y, "CORR");

        // Bar track.
        let bar_y = corr_label_y + 4.0;
        let bar_h = 10.0_f32;
        let bar_w = w;
        {
            let mut path = vg::Path::new();
            path.rect(x, bar_y, bar_w, bar_h);
            canvas.fill_path(&path, &vg::Paint::color(vg_color(COLOR_BG_MID)));

            let mut border = vg::Path::new();
            border.rect(x, bar_y, bar_w, bar_h);
            canvas.stroke_path(&border, &vg::Paint::color(vg_color(COLOR_BORDER_SUBTLE)));
        }

        // A thin tick at the center (zero correlation).
        {
            let cx_bar = x + bar_w * 0.5;
            let mut path = vg::Path::new();
            path.move_to(cx_bar, bar_y);
            path.line_to(cx_bar, bar_y + bar_h);
            canvas.stroke_path(&path, &vg::Paint::color(vg_color(COLOR_BORDER_ACTIVE)));
        }

        // Filled section from center toward the correlation value.
        {
            let centre_x = x + bar_w * 0.5;
            let needle_x = x + bar_w * (smoothed + 1.0) / 2.0;
            let fill_x   = centre_x.min(needle_x);
            let fill_w   = (needle_x - centre_x).abs().max(1.0);

            let fill_color = lerp_corr_color(smoothed);
            let mut path = vg::Path::new();
            path.rect(fill_x, bar_y + 1.0, fill_w, bar_h - 2.0);
            canvas.fill_path(&path, &vg::Paint::color(fill_color));
        }

        // Correlation numeric value.
        let corr_text = format!("{:+.2}", smoothed);
        let corr_val_y = bar_y + bar_h + 13.0;
        draw_value(canvas, x + w * 0.5, corr_val_y, &corr_text,
                   vg_color(COLOR_TEXT_PRIMARY));

        // ─── Divider ───────────────────────────────────────────────────────────
        {
            let mut path = vg::Path::new();
            path.move_to(x, mid_y + 6.0);
            path.line_to(x + w, mid_y + 6.0);
            canvas.stroke_path(&path, &vg::Paint::color(vg_color(COLOR_BORDER_SUBTLE)));
        }

        // ─── Lower half: crest factor ──────────────────────────────────────────

        let crest_label_y = mid_y + 20.0;
        draw_small_label(canvas, x + w * 0.5, crest_label_y, "CREST");

        let crest = load_f32(&self.metering.crest_factor_db);
        let crest_text = if crest.is_finite() && crest > 0.0 {
            format!("{:.1}", crest)
        } else {
            "--.-".to_string()
        };
        let crest_val_y = crest_label_y + 17.0;
        draw_value(canvas, x + w * 0.5, crest_val_y, &crest_text,
                   vg_color(COLOR_TEXT_PRIMARY));

        // "dB" unit.
        let unit_y = crest_val_y + 12.0;
        {
            let mut paint = vg::Paint::color(vg_color(COLOR_TEXT_DIM));
            paint.set_font_size(FONT_SIZE_UNIT);
            paint.set_text_align(vg::Align::Center);
            paint.set_text_baseline(vg::Baseline::Alphabetic);
            let _ = canvas.fill_text(x + w * 0.5, unit_y, "dB", &paint);
        }
    }
}

// ─── Color helper ─────────────────────────────────────────────────────────────

/// Map correlation value [-1, +1] to a color.
///   −1 → warning orange (out of phase)
///    0 → accent blue (neutral)
///   +1 → accent blue (in phase — healthy)
fn lerp_corr_color(corr: f32) -> vg::Color {
    if corr >= 0.0 {
        // 0..+1: accent blue at full brightness.
        vg_color(COLOR_ACCENT)
    } else {
        // -1..0: blend from warning orange (−1) to accent blue (0).
        let t = (-corr).clamp(0.0, 1.0);
        let r = lerp_u8(COLOR_ACCENT[0],  COLOR_WARNING[0], t);
        let g = lerp_u8(COLOR_ACCENT[1],  COLOR_WARNING[1], t);
        let b = lerp_u8(COLOR_ACCENT[2],  COLOR_WARNING[2], t);
        vg::Color::rgba(r, g, b, 255)
    }
}

#[inline]
fn lerp_u8(a: u8, b: u8, t: f32) -> u8 {
    (a as f32 + (b as f32 - a as f32) * t).round() as u8
}

// ─── Draw helpers ─────────────────────────────────────────────────────────────

fn draw_small_label(canvas: &mut Canvas, cx: f32, cy: f32, text: &str) {
    let mut paint = vg::Paint::color(vg_color(COLOR_TEXT_SECONDARY));
    paint.set_font_size(FONT_SIZE_LABEL);
    paint.set_text_align(vg::Align::Center);
    paint.set_text_baseline(vg::Baseline::Alphabetic);
    let _ = canvas.fill_text(cx, cy, text, &paint);
}

fn draw_value(canvas: &mut Canvas, cx: f32, cy: f32, text: &str, color: vg::Color) {
    let mut paint = vg::Paint::color(color);
    paint.set_font_size(FONT_SIZE_VALUE);
    paint.set_text_align(vg::Align::Center);
    paint.set_text_baseline(vg::Baseline::Alphabetic);
    let _ = canvas.fill_text(cx, cy, text, &paint);
}
