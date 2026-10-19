//! LUFS display widget — shows LUFS-M, LUFS-S, LUFS-I, and LRA.
//!
//! Layout (400 × 110 px, medium scale):
//! ```text
//! ┌─────────────────────────────────────────────────┐
//! │   LUFS-M        LUFS-S        LUFS-I     LRA    │
//! │   -14.2         -13.8         -13.5      4.2    │
//! │    LUFS          LUFS          LUFS       LU    │
//! └─────────────────────────────────────────────────┘
//! ```
//!
//! Each value is printed in the large font size. Below the value, the unit
//! suffix ("LUFS" or "LU") is printed in a smaller, dimmed label.
//! The block label ("LUFS-M", "LUFS-S", etc.) is above the value.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use nih_plug_vizia::vizia::prelude::*;
use nih_plug_vizia::vizia::vg;

use crate::dsp::metering::MeteringOutput;
use super::super::theme::*;

// ─── Widget ──────────────────────────────────────────────────────────────────

/// Composite LUFS display widget. Shows all four loudness metrics side-by-side
/// using canvas text rendering.
pub struct LufsDisplay {
    metering: Arc<MeteringOutput>,
}

impl LufsDisplay {
    /// Build and insert the widget into the Vizia context.
    pub fn new<'a>(
        cx:       &'a mut Context,
        metering: Arc<MeteringOutput>,
    ) -> Handle<'a, Self> {
        Self { metering }.build(cx, |_cx| {})
    }
}

// ─── Value reading helpers ────────────────────────────────────────────────────

fn load_f32(atom: &std::sync::atomic::AtomicU32) -> f32 {
    f32::from_bits(atom.load(Ordering::Relaxed))
}

/// Format a LUFS value. Returns "--.-" when the value is not yet meaningful
/// (below threshold / still in silence gating).
fn fmt_lufs(val: f32) -> String {
    if val.is_finite() && val > -80.0 {
        format!("{:.1}", val)
    } else {
        "--.-".to_string()
    }
}

/// Format an LRA (Loudness Range) value in LU.
fn fmt_lra(val: f32) -> String {
    if val.is_finite() && val > 0.0 {
        format!("{:.1}", val)
    } else {
        "---".to_string()
    }
}

// ─── View implementation ──────────────────────────────────────────────────────

impl View for LufsDisplay {
    fn element(&self) -> Option<&'static str> {
        Some("lufs-display")
    }

    fn draw(&self, cx: &mut DrawContext, canvas: &mut Canvas) {
        let bounds = cx.bounds();
        if bounds.w < 4.0 || bounds.h < 4.0 {
            return;
        }

        // Read current metering values.
        let lufs_m = load_f32(&self.metering.lufs_m);
        let lufs_s = load_f32(&self.metering.lufs_s);
        let lufs_i = load_f32(&self.metering.lufs_i);
        let lra    = load_f32(&self.metering.lra);

        // Four columns, evenly divided.
        let col_w = bounds.w / 4.0;
        let columns = [
            ("LUFS-M", fmt_lufs(lufs_m), "LUFS"),
            ("LUFS-S", fmt_lufs(lufs_s), "LUFS"),
            ("LUFS-I", fmt_lufs(lufs_i), "LUFS"),
            ("LRA",    fmt_lra(lra),      "LU"),
        ];

        // Vertical layout within the 110 px meter bar:
        //   label (top)   → FONT_SIZE_LABEL = 11
        //   value (mid)   → FONT_SIZE_LUFS_LARGE = 22
        //   unit  (bot)   → FONT_SIZE_UNIT = 10
        let total_text_h = FONT_SIZE_LABEL + 4.0 + FONT_SIZE_LUFS_LARGE + 4.0 + FONT_SIZE_UNIT;
        let text_start_y = bounds.y + (bounds.h - total_text_h) * 0.5;

        let label_y  = text_start_y + FONT_SIZE_LABEL;
        let value_y  = label_y + 4.0 + FONT_SIZE_LUFS_LARGE;
        let unit_y   = value_y + 4.0 + FONT_SIZE_UNIT;

        for (i, (header, value, unit)) in columns.iter().enumerate() {
            let cx_col = bounds.x + col_w * (i as f32 + 0.5);

            // Vertical divider (skip first).
            if i > 0 {
                let mut path = vg::Path::new();
                path.move_to(bounds.x + col_w * i as f32, bounds.y + 8.0);
                path.line_to(bounds.x + col_w * i as f32, bounds.y + bounds.h - 8.0);
                let div_paint = vg::Paint::color(vg_color(COLOR_BORDER_SUBTLE));
                canvas.stroke_path(&path, &div_paint);
            }

            // Header label (e.g., "LUFS-M").
            let mut label_paint = vg::Paint::color(vg_color(COLOR_TEXT_SECONDARY));
            label_paint.set_font_size(FONT_SIZE_LABEL);
            label_paint.set_text_align(vg::Align::Center);
            label_paint.set_text_baseline(vg::Baseline::Alphabetic);
            let _ = canvas.fill_text(cx_col, label_y, header, &label_paint);

            // Value (e.g., "-14.2").
            // Highlight LUFS-I in the accent color — this is the primary metric.
            let value_color = if *header == "LUFS-I" {
                vg_color(COLOR_ACCENT)
            } else {
                vg_color(COLOR_TEXT_PRIMARY)
            };
            let mut value_paint = vg::Paint::color(value_color);
            value_paint.set_font_size(FONT_SIZE_LUFS_LARGE);
            value_paint.set_text_align(vg::Align::Center);
            value_paint.set_text_baseline(vg::Baseline::Alphabetic);
            let _ = canvas.fill_text(cx_col, value_y, value, &value_paint);

            // Unit suffix (e.g., "LUFS").
            let mut unit_paint = vg::Paint::color(vg_color(COLOR_TEXT_DIM));
            unit_paint.set_font_size(FONT_SIZE_UNIT);
            unit_paint.set_text_align(vg::Align::Center);
            unit_paint.set_text_baseline(vg::Baseline::Alphabetic);
            let _ = canvas.fill_text(cx_col, unit_y, unit, &unit_paint);
        }
    }
}
