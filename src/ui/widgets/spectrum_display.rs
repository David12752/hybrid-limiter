//! Spectrum + GR trace display widget.
//!
//! Draws the GR trace history and spectrum analyser on the left panel of
//! the display area. Background grid, dB reference lines, and labels are
//! included so the display looks professional even without audio.

use std::sync::{Arc, Mutex};

use nih_plug_vizia::vizia::prelude::*;
use nih_plug_vizia::vizia::vg;

use crate::ui::data::{GrHistoryData, SpectrumData, GR_HISTORY_LEN};
use crate::ui::theme::*;

// ─── Widget ──────────────────────────────────────────────────────────────────

pub struct SpectrumDisplay {
    spectrum:   Arc<Mutex<triple_buffer::Output<SpectrumData>>>,
    gr_history: Arc<Mutex<triple_buffer::Output<GrHistoryData>>>,
}

impl SpectrumDisplay {
    pub fn new<'a>(
        cx:         &'a mut Context,
        spectrum:   Arc<Mutex<triple_buffer::Output<SpectrumData>>>,
        gr_history: Arc<Mutex<triple_buffer::Output<GrHistoryData>>>,
    ) -> Handle<'a, Self> {
        Self { spectrum, gr_history }.build(cx, |_cx| {})
    }
}

// ─── View ────────────────────────────────────────────────────────────────────

impl View for SpectrumDisplay {
    fn element(&self) -> Option<&'static str> { Some("spectrum-display") }

    fn draw(&self, cx: &mut DrawContext, canvas: &mut Canvas) {
        let b = cx.bounds();
        if b.w < 4.0 || b.h < 4.0 { return; }

        // ── Background ───────────────────────────────────────────────────────
        {
            let mut p = vg::Path::new();
            p.rect(b.x, b.y, b.w, b.h);
            canvas.fill_path(&p, &vg::Paint::color(vg_color(COLOR_BG_DARKEST)));
        }

        // ── Accent glow at top ────────────────────────────────────────────────
        {
            let grad = vg::Paint::linear_gradient(
                b.x, b.y, b.x, b.y + 20.0,
                vg::Color::rgba(COLOR_ACCENT[0], COLOR_ACCENT[1], COLOR_ACCENT[2], 0x20),
                vg::Color::rgba(0, 0, 0, 0),
            );
            let mut p = vg::Path::new();
            p.rect(b.x, b.y, b.w, 20.0);
            canvas.fill_path(&p, &grad);
        }

        // ── Grid geometry ─────────────────────────────────────────────────────
        let label_w  = 34.0_f32;
        let grid_x   = b.x + label_w;
        let grid_w   = b.w - label_w - 4.0;
        let top_pad  = 16.0_f32;
        let bot_pad  = 12.0_f32;
        let grid_top = b.y + top_pad;
        let grid_h   = b.h - top_pad - bot_pad;
        let gr_range = 24.0_f32;

        // ── dB reference lines ────────────────────────────────────────────────
        let grid_levels: &[(f32, bool)] = &[
            (0.0,   true),
            (-3.0,  false),
            (-6.0,  true),
            (-12.0, true),
            (-18.0, false),
            (-24.0, true),
        ];

        for &(level, prominent) in grid_levels {
            let t      = (-level / gr_range).clamp(0.0, 1.0);
            let line_y = grid_top + t * grid_h;

            let alpha: u8 = if prominent { 0x40 } else { 0x22 };
            let mut p = vg::Path::new();
            p.move_to(grid_x, line_y);
            p.line_to(grid_x + grid_w, line_y);
            let mut pp = vg::Paint::color(vg::Color::rgba(
                COLOR_BORDER_ACTIVE[0], COLOR_BORDER_ACTIVE[1],
                COLOR_BORDER_ACTIVE[2], alpha,
            ));
            pp.set_line_width(if prominent { 1.0 } else { 0.5 });
            canvas.stroke_path(&p, &pp);

            // dB label.
            let lbl = if level == 0.0 { "  0".to_string() } else { format!("{:.0}", level) };
            let mut lp = vg::Paint::color(vg_color(
                if prominent { COLOR_TEXT_SECONDARY } else { COLOR_TEXT_DIM }
            ));
            lp.set_font_size(FONT_SIZE_DISPLAY_LBL);
            lp.set_text_align(vg::Align::Right);
            lp.set_text_baseline(vg::Baseline::Middle);
            let _ = canvas.fill_text(grid_x - 4.0, line_y, &lbl, &lp);
        }

        // "dB" unit.
        {
            let mut up = vg::Paint::color(vg_color(COLOR_TEXT_DIM));
            up.set_font_size(FONT_SIZE_DISPLAY_LBL);
            up.set_text_align(vg::Align::Right);
            up.set_text_baseline(vg::Baseline::Alphabetic);
            let _ = canvas.fill_text(grid_x - 4.0, b.y + b.h - 3.0, "dB", &up);
        }

        // "GR TRACE" header.
        {
            let mut hp = vg::Paint::color(vg_color(COLOR_TEXT_SECONDARY));
            hp.set_font_size(FONT_SIZE_DISPLAY_LBL);
            hp.set_text_align(vg::Align::Left);
            hp.set_text_baseline(vg::Baseline::Alphabetic);
            let _ = canvas.fill_text(grid_x + 4.0, b.y + 9.0, "GR TRACE", &hp);
        }

        // ── GR history trace ──────────────────────────────────────────────────
        if let Ok(mut output) = self.gr_history.lock() {
            let data = output.read();
            let samples = grid_w as usize;
            let samples = samples.min(GR_HISTORY_LEN);

            if samples > 1 {
                let wp   = data.write_pos;
                let step = grid_w / samples as f32;

                // Filled area under the GR trace (using gr_l).
                let mut fill_path = vg::Path::new();
                let zero_y = grid_top; // 0 dB is at the top of the grid

                fill_path.move_to(grid_x, zero_y);

                for i in 0..samples {
                    let ring_idx = (wp + GR_HISTORY_LEN - samples + i) % GR_HISTORY_LEN;
                    let gr_db    = data.gr_l[ring_idx].max(-gr_range).min(0.0);
                    let t        = (-gr_db / gr_range).clamp(0.0, 1.0);
                    let px       = grid_x + i as f32 * step;
                    let py       = grid_top + t * grid_h;
                    fill_path.line_to(px, py);
                }

                fill_path.line_to(grid_x + grid_w, zero_y);
                fill_path.close();

                // Subtle gradient fill.
                let fill_grad = vg::Paint::linear_gradient(
                    grid_x, grid_top,
                    grid_x, grid_top + grid_h,
                    vg::Color::rgba(COLOR_ACCENT[0], COLOR_ACCENT[1], COLOR_ACCENT[2], 0x50),
                    vg::Color::rgba(COLOR_ACCENT[0], COLOR_ACCENT[1], COLOR_ACCENT[2], 0x08),
                );
                canvas.fill_path(&fill_path, &fill_grad);

                // Bright top line on the GR trace.
                let mut line_path = vg::Path::new();
                let mut first = true;
                for i in 0..samples {
                    let ring_idx = (wp + GR_HISTORY_LEN - samples + i) % GR_HISTORY_LEN;
                    let gr_db    = data.gr_l[ring_idx].max(-gr_range).min(0.0);
                    let t        = (-gr_db / gr_range).clamp(0.0, 1.0);
                    let px       = grid_x + i as f32 * step;
                    let py       = grid_top + t * grid_h;
                    if first { line_path.move_to(px, py); first = false; }
                    else      { line_path.line_to(px, py); }
                }
                let mut lp = vg::Paint::color(vg_color(COLOR_ACCENT));
                lp.set_line_width(1.5);
                canvas.stroke_path(&line_path, &lp);
            }
        }
    }
}
