//! Display area background widget — FabFilter-style dark display with
//! dB reference grid and section labels. Replaced by live GR trace in Phase UI-3.

use nih_plug_vizia::vizia::prelude::*;
use nih_plug_vizia::vizia::vg;

use super::super::theme::*;
use super::super::layout::*;

// ─── Widget ──────────────────────────────────────────────────────────────────

pub struct DisplayBackground;

impl DisplayBackground {
    pub fn new(cx: &mut Context) -> Handle<'_, Self> {
        Self.build(cx, |_cx| {})
    }
}

// ─── View ────────────────────────────────────────────────────────────────────

impl View for DisplayBackground {
    fn element(&self) -> Option<&'static str> { Some("display-bg") }

    fn draw(&self, cx: &mut DrawContext, canvas: &mut Canvas) {
        let b = cx.bounds();
        if b.w < 4.0 || b.h < 4.0 { return; }

        // ── Solid background ─────────────────────────────────────────────────
        {
            let mut p = vg::Path::new();
            p.rect(b.x, b.y, b.w, b.h);
            canvas.fill_path(&p, &vg::Paint::color(vg_color(COLOR_BG_DARKEST)));
        }

        // ── Accent glow strip at top edge ────────────────────────────────────
        {
            let grad = vg::Paint::linear_gradient(
                b.x, b.y,
                b.x, b.y + 24.0,
                vg::Color::rgba(
                    COLOR_ACCENT[0], COLOR_ACCENT[1], COLOR_ACCENT[2], 0x22,
                ),
                vg::Color::rgba(0, 0, 0, 0),
            );
            let mut p = vg::Path::new();
            p.rect(b.x, b.y, b.w, 24.0);
            canvas.fill_path(&p, &grad);
        }

        // ── dB reference grid (GR trace section, left of divider) ────────────
        let label_col_w = 36.0_f32;
        let trace_x     = b.x + label_col_w;
        let divider_x   = b.x + LAYOUT_DISPLAY_WIDTH;
        let trace_w     = divider_x - trace_x - 6.0;

        let top_pad  = 18.0_f32;
        let bot_pad  = 14.0_f32;
        let grid_top = b.y + top_pad;
        let grid_h   = b.h - top_pad - bot_pad;
        let gr_range = 24.0_f32;

        let levels: &[(f32, bool)] = &[
            (0.0,   false),
            (-3.0,  false),
            (-6.0,  true),
            (-12.0, true),
            (-18.0, false),
            (-24.0, false),
        ];

        for &(level, prominent) in levels {
            let t      = (-level / gr_range).clamp(0.0, 1.0);
            let line_y = grid_top + t * grid_h;

            // Reference line.
            let line_alpha: u8 = if prominent { 0x44 } else { 0x28 };
            let mut lp = vg::Path::new();
            lp.move_to(trace_x, line_y);
            lp.line_to(trace_x + trace_w, line_y);
            let mut paint = vg::Paint::color(vg::Color::rgba(
                COLOR_BORDER_ACTIVE[0],
                COLOR_BORDER_ACTIVE[1],
                COLOR_BORDER_ACTIVE[2],
                line_alpha,
            ));
            paint.set_line_width(if prominent { 1.0 } else { 0.5 });
            canvas.stroke_path(&lp, &paint);

            // dB label.
            let label = if level == 0.0 {
                "  0".to_string()
            } else {
                format!("{:.0}", level)
            };
            let mut tp = vg::Paint::color(vg_color(
                if prominent { COLOR_TEXT_SECONDARY } else { COLOR_TEXT_DIM }
            ));
            tp.set_font_size(FONT_SIZE_DISPLAY_LBL);
            tp.set_text_align(vg::Align::Right);
            tp.set_text_baseline(vg::Baseline::Middle);
            let _ = canvas.fill_text(trace_x - 4.0, line_y, &label, &tp);
        }

        // "dB" unit below the lowest line.
        {
            let mut up = vg::Paint::color(vg_color(COLOR_TEXT_DIM));
            up.set_font_size(FONT_SIZE_DISPLAY_LBL);
            up.set_text_align(vg::Align::Right);
            up.set_text_baseline(vg::Baseline::Alphabetic);
            let _ = canvas.fill_text(trace_x - 4.0, b.y + b.h - 4.0, "dB", &up);
        }

        // ── Vertical section divider ──────────────────────────────────────────
        {
            let grad = vg::Paint::linear_gradient(
                divider_x, b.y,
                divider_x, b.y + b.h,
                vg::Color::rgba(
                    COLOR_BORDER_ACTIVE[0],
                    COLOR_BORDER_ACTIVE[1],
                    COLOR_BORDER_ACTIVE[2],
                    0x00,
                ),
                vg::Color::rgba(
                    COLOR_BORDER_ACTIVE[0],
                    COLOR_BORDER_ACTIVE[1],
                    COLOR_BORDER_ACTIVE[2],
                    0x88,
                ),
            );
            let mut p = vg::Path::new();
            p.move_to(divider_x, b.y);
            p.line_to(divider_x, b.y + b.h);
            let mut pp = vg::Paint::color(vg_color(COLOR_BORDER_SUBTLE));
            pp.set_line_width(1.0);
            canvas.stroke_path(&p, &pp);
            // Subtle glow on the divider.
            let mut gp = vg::Path::new();
            gp.rect(divider_x - 4.0, b.y, 8.0, b.h);
            canvas.fill_path(&gp, &grad);
        }

        // ── Section header labels ─────────────────────────────────────────────
        section_label(canvas, trace_x + 6.0, b.y + 10.0, "GR TRACE");
        section_label(canvas, divider_x + 10.0, b.y + 10.0, "CONTROLS");
    }
}

// ─── Helpers ─────────────────────────────────────────────────────────────────

fn section_label(canvas: &mut Canvas, x: f32, y: f32, text: &str) {
    let mut p = vg::Paint::color(vg_color(COLOR_TEXT_SECONDARY));
    p.set_font_size(FONT_SIZE_DISPLAY_LBL);
    p.set_text_align(vg::Align::Left);
    p.set_text_baseline(vg::Baseline::Alphabetic);
    let _ = canvas.fill_text(x, y, text, &p);
}
