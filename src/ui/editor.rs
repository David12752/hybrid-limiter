//! Vizia editor — creates and wires up the plugin window.
//!
//! # Architecture
//!
//! ```text
//! create_editor()
//!   └─ ViziaState::new(|| (WINDOW_WIDTH, WINDOW_HEIGHT))   ← base medium size
//!   └─ create_vizia_editor(state, ViziaTheming::Custom, app_fn)
//!        └─ app_fn(cx, gui_context)
//!             ├─ register fonts
//!             ├─ EditorData::build(cx)       ← Vizia data model
//!             └─ build_ui(cx)
//!                  ├─ header bar
//!                  ├─ display area (placeholder — Phase UI-3)
//!                  └─ meter bar (Phase UI-2) — GR / LUFS / TP / Correlation
//! ```
//!
//! # Thread safety
//!
//! The editor closure is `Send + Sync + 'static`. All shared data reaches it
//! through `Arc` clones captured before the move closure. No DSP functions are
//! called from any UI code path.

use std::sync::{Arc, Mutex};

use nih_plug::prelude::Editor;
use nih_plug_vizia::vizia::prelude::*;
use nih_plug_vizia::widgets::{GuiContextEvent, ResizeHandle};
use nih_plug_vizia::{assets, create_vizia_editor, ViziaState, ViziaTheming};

use crate::dsp::metering::MeteringOutput;
use crate::params::LimiterParams;
use super::data::{GrHistoryData, SpectrumData};
use super::layout::*;
use super::theme::*;
use super::widgets::{
    VBarMeter, VBarMode, Channel, LufsDisplay, CorrelationMeter,
    KnobWidget, SegmentedSelector, SpectrumDisplay,
};

// ─── Data model ──────────────────────────────────────────────────────────────

/// Vizia data model shared across all widgets in this editor.
///
/// All fields are `Arc`-wrapped so the model can be cloned cheaply for
/// injection into the Vizia context each time the editor window opens.
#[derive(Lens, Clone)]
pub struct EditorData {
    /// All plugin parameters — the canonical source of truth.
    pub params: Arc<LimiterParams>,
    /// Live metering outputs written by the audio thread. Read-only in UI.
    pub metering: Arc<MeteringOutput>,
    /// Triple-buffer consumer for the spectrum analyser display.
    pub spectrum: Arc<Mutex<triple_buffer::Output<SpectrumData>>>,
    /// Triple-buffer consumer for the GR trace history.
    pub gr_history: Arc<Mutex<triple_buffer::Output<GrHistoryData>>>,
}

impl Model for EditorData {}

// ─── Public API ───────────────────────────────────────────────────────────────

/// Returns the initial `ViziaState` for this editor.
///
/// Base logical size is medium (840 × 390). The user-scale-factor starts
/// at 1.0 (medium). The persisted `scale_factor` inside `ViziaState` is
/// restored by nih-plug on plugin load.
pub fn default_editor_state() -> Arc<ViziaState> {
    ViziaState::new(|| (WINDOW_WIDTH, WINDOW_HEIGHT))
}

/// Create the nih-plug `Editor` for this plugin.
///
/// # Parameters
/// - `editor_state` — the persisted window state (comes from `LimiterParams`).
/// - `params`       — shared parameter storage.
/// - `metering`     — `Arc` to the audio-thread metering output atomics.
/// - `spectrum`     — triple-buffer consumer for FFT spectrum data.
/// - `gr_history`   — triple-buffer consumer for GR trace history.
pub fn create_editor(
    editor_state:  Arc<ViziaState>,
    params:        Arc<LimiterParams>,
    metering:      Arc<MeteringOutput>,
    spectrum:      Arc<Mutex<triple_buffer::Output<SpectrumData>>>,
    gr_history:    Arc<Mutex<triple_buffer::Output<GrHistoryData>>>,
) -> Option<Box<dyn Editor>> {
    let data = EditorData { params, metering, spectrum, gr_history };

    create_vizia_editor(editor_state, ViziaTheming::Custom, move |cx, _| {
        // ── Font registration ─────────────────────────────────────────────
        // Required by ViziaTheming::Custom (see nih_plug_vizia docs).
        assets::register_noto_sans_light(cx);
        assets::register_noto_sans_thin(cx);

        // Register our custom fonts so CSS / inline styles can reference them.
        cx.add_font_mem(FONT_MONO);
        cx.add_font_mem(FONT_SANS);
        cx.add_font_mem(FONT_SANS_MEDIUM);

        // ── Data model ────────────────────────────────────────────────────
        data.clone().build(cx);

        // ── Top-level layout ──────────────────────────────────────────────
        VStack::new(cx, |cx| {
            build_header(cx);

            // ── Middle row: spectrum display + controls ─────────────────────
            build_display_area(cx, data.spectrum.clone(), data.gr_history.clone());

            // ── Meter bar ────────────────────────────────────────────────────
            build_meter_bar(cx, data.metering.clone());
        })
        .width(Percentage(100.0))
        .height(Percentage(100.0))
        .background_color(vizia_color(COLOR_BG_DARKEST));

        // Drag handle for freeform resize (in addition to S/M/L buttons).
        ResizeHandle::new(cx);

        // ── Meter refresh timer ────────────────────────────────────────────
        // Drive continuous redraws at ~60 fps so the meter widgets always show
        // fresh values from the audio-thread atomics.  `None` duration = runs
        // forever until the editor window is closed.
        let timer = cx.add_timer(Duration::from_millis(16), None, |cx, action| {
            if let TimerAction::Tick(_) = action {
                cx.needs_redraw();
            }
        });
        cx.start_timer(timer);
    })
}

// ─── Header bar ───────────────────────────────────────────────────────────────

/// Builds the 36-pixel-high header bar containing the plugin name and size
/// cycling buttons. Additional controls (style selector, oversampling, dither)
/// are added in Phase UI-1.
fn build_header(cx: &mut Context) {
    VStack::new(cx, |cx| {
        // Main content row.
        HStack::new(cx, |cx| {
            // "HYBRID" in accent + " LIMITER" in secondary.
            Label::new(cx, "HYBRID")
                .color(vizia_color(COLOR_ACCENT))
                .font_size(FONT_SIZE_HEADER_NAME)
                .font_family(vec![FamilyOwned::Name(FONT_FAMILY_SANS.to_string())])
                .child_top(Stretch(1.0))
                .child_bottom(Stretch(1.0))
                .left(Pixels(LAYOUT_PADDING));

            Label::new(cx, " LIMITER")
                .color(vizia_color(COLOR_TEXT_SECONDARY))
                .font_size(FONT_SIZE_HEADER_NAME)
                .font_family(vec![FamilyOwned::Name(FONT_FAMILY_SANS.to_string())])
                .child_top(Stretch(1.0))
                .child_bottom(Stretch(1.0));

            Element::new(cx).width(Stretch(1.0));

            SizeButton::new(cx, "S", SCALE_SMALL);
            SizeButton::new(cx, "M", SCALE_MEDIUM);
            SizeButton::new(cx, "L", SCALE_LARGE);

            Element::new(cx).width(Pixels(LAYOUT_PADDING));
        })
        .height(Pixels(LAYOUT_HEADER_HEIGHT - 1.0))
        .width(Percentage(100.0));

        // 1 px accent separator at the bottom of the header.
        Element::new(cx)
            .height(Pixels(1.0))
            .width(Percentage(100.0))
            .background_color(vizia_color(COLOR_ACCENT_LINE));
    })
    .height(Pixels(LAYOUT_HEADER_HEIGHT))
    .width(Percentage(100.0))
    .background_color(vizia_color(COLOR_BG_DARK));
}

// ─── Display area (spectrum + controls) ──────────────────────────────────────

/// Builds the middle zone: spectrum analyser display (left) and control
/// knobs / selectors (right).
fn build_display_area(
    cx:         &mut Context,
    spectrum:   Arc<Mutex<triple_buffer::Output<SpectrumData>>>,
    gr_history: Arc<Mutex<triple_buffer::Output<GrHistoryData>>>,
) {
    HStack::new(cx, move |cx| {
        // ── Spectrum analyser display ──────────────────────────────────────
        SpectrumDisplay::new(cx, spectrum, gr_history)
            .width(Pixels(LAYOUT_DISPLAY_WIDTH))
            .height(Percentage(100.0));

        // ── Thin vertical divider ─────────────────────────────────────────
        Element::new(cx)
            .width(Pixels(1.0))
            .height(Percentage(100.0))
            .background_color(vizia_color(COLOR_BORDER_SUBTLE));

        // ── Parameter controls ─────────────────────────────────────────────
        build_controls(cx);
    })
    .height(Pixels(LAYOUT_DISPLAY_HEIGHT))
    .width(Percentage(100.0))
    .background_color(vizia_color(COLOR_BG_DARKEST));
}

// ─── Controls area ────────────────────────────────────────────────────────────

/// Builds the 280 px controls area on the right side of the display zone.
///
/// Layout (top to bottom):
/// - Row 1 (Stretch): Threshold knob  │ Ceiling knob
/// - Row 2 (Stretch): Input Gain knob │ Release knob
/// - Row 3 (Stretch): T.Link knob     │ R.Link knob
/// - Divider (1 px)
/// - Row 4 (22 px):  Style selector          [full width]
/// - Row 5 (22 px):  Release Mode selector   [full width]
/// - Row 6 (22 px):  Routing Mode selector   [full width]
/// - Row 7 (Stretch): Lookahead knob │ Char. Amount knob
fn build_controls(cx: &mut Context) {
    VStack::new(cx, |cx| {
        // Small top padding.
        Element::new(cx).height(Pixels(LAYOUT_GAP));

        // ── Row 1: Threshold + Ceiling ────────────────────────────────────
        HStack::new(cx, |cx| {
            KnobWidget::new(cx, EditorData::params, |p: &Arc<LimiterParams>| &p.threshold, "Threshold")
                .width(Stretch(1.0))
                .height(Percentage(100.0));
            KnobWidget::new(cx, EditorData::params, |p: &Arc<LimiterParams>| &p.ceiling, "Ceiling")
                .width(Stretch(1.0))
                .height(Percentage(100.0));
        })
        .height(Stretch(1.0));

        // ── Row 2: Input Gain + Release ───────────────────────────────────
        HStack::new(cx, |cx| {
            KnobWidget::new(cx, EditorData::params, |p: &Arc<LimiterParams>| &p.input_gain, "Input Gain")
                .width(Stretch(1.0))
                .height(Percentage(100.0));
            KnobWidget::new(cx, EditorData::params, |p: &Arc<LimiterParams>| &p.release_ms, "Release")
                .width(Stretch(1.0))
                .height(Percentage(100.0));
        })
        .height(Stretch(1.0));

        // ── Row 3: Transient Link + Release Link ──────────────────────────
        HStack::new(cx, |cx| {
            KnobWidget::new(cx, EditorData::params, |p: &Arc<LimiterParams>| &p.transient_link, "Trans. Link")
                .width(Stretch(1.0))
                .height(Percentage(100.0));
            KnobWidget::new(cx, EditorData::params, |p: &Arc<LimiterParams>| &p.release_link, "Rel. Link")
                .width(Stretch(1.0))
                .height(Percentage(100.0));
        })
        .height(Stretch(1.0));

        // ── Divider ───────────────────────────────────────────────────────
        Element::new(cx)
            .height(Pixels(1.0))
            .width(Percentage(100.0))
            .background_color(vizia_color(COLOR_BORDER_SUBTLE));

        // ── Row 4: Style selector ─────────────────────────────────────────
        SegmentedSelector::new(cx, EditorData::params, |p: &Arc<LimiterParams>| &p.style)
            .height(Pixels(22.0))
            .width(Percentage(100.0));

        Element::new(cx).height(Pixels(LAYOUT_GAP));

        // ── Row 5: Release mode selector ──────────────────────────────────
        SegmentedSelector::new(cx, EditorData::params, |p: &Arc<LimiterParams>| &p.release_mode)
            .height(Pixels(22.0))
            .width(Percentage(100.0));

        Element::new(cx).height(Pixels(LAYOUT_GAP));

        // ── Row 6: Routing mode ───────────────────────────────────────────
        SegmentedSelector::new(cx, EditorData::params, |p: &Arc<LimiterParams>| &p.routing_mode)
            .height(Pixels(22.0))
            .width(Percentage(100.0));

        Element::new(cx).height(Pixels(LAYOUT_GAP));

        // ── Row 7: Lookahead + Character Amount ───────────────────────────
        HStack::new(cx, |cx| {
            KnobWidget::new(cx, EditorData::params, |p: &Arc<LimiterParams>| &p.lookahead_ms, "Lookahead")
                .width(Stretch(1.0))
                .height(Percentage(100.0));
            KnobWidget::new(cx, EditorData::params, |p: &Arc<LimiterParams>| &p.character_amount, "Character")
                .width(Stretch(1.0))
                .height(Percentage(100.0));
        })
        .height(Stretch(1.0));

        Element::new(cx).height(Pixels(LAYOUT_GAP));
    })
    .width(Pixels(LAYOUT_CONTROLS_WIDTH))
    .height(Percentage(100.0))
    .background_color(vizia_color(COLOR_BG_DARK));
}

// ─── Meter bar ────────────────────────────────────────────────────────────────

/// Builds the 110-pixel-high meter bar at the bottom of the plugin window.
///
/// Section layout (left → right at medium 840 px):
/// ```text
/// │← 60 →│← 60 →│── 400 ──────────────────│← 80 →│← 80 →│← 80 →│[gap]│
/// │  GR-L │  GR-R │       LUFS display      │ TP-L  │ TP-R  │ CORR  │     │
/// ```
/// Total metered columns: 60+60+400+80+80+80 = 760 px.
/// The remaining 80 px is absorbed by a flexible spacer inside the LUFS area.
fn build_meter_bar(cx: &mut Context, metering: Arc<MeteringOutput>) {
    HStack::new(cx, |cx| {
        // ── GR meters (L + R) ──────────────────────────────────────────────
        VBarMeter::new(
            cx,
            metering.clone(),
            VBarMode::GainReduction,
            Channel::Left,
        )
        .width(Pixels(LAYOUT_GR_METERS_WIDTH / 2.0))
        .height(Percentage(100.0));

        VBarMeter::new(
            cx,
            metering.clone(),
            VBarMode::GainReduction,
            Channel::Right,
        )
        .width(Pixels(LAYOUT_GR_METERS_WIDTH / 2.0))
        .height(Percentage(100.0));

        // Vertical divider.
        meter_divider(cx);

        // ── LUFS display ────────────────────────────────────────────────────
        LufsDisplay::new(cx, metering.clone())
            .width(Stretch(1.0))
            .height(Percentage(100.0));

        // Vertical divider.
        meter_divider(cx);

        // ── True-peak meters (L + R) ────────────────────────────────────────
        VBarMeter::new(
            cx,
            metering.clone(),
            VBarMode::TruePeak,
            Channel::Left,
        )
        .width(Pixels(LAYOUT_TP_METERS_WIDTH / 2.0))
        .height(Percentage(100.0));

        VBarMeter::new(
            cx,
            metering.clone(),
            VBarMode::TruePeak,
            Channel::Right,
        )
        .width(Pixels(LAYOUT_TP_METERS_WIDTH / 2.0))
        .height(Percentage(100.0));

        // Vertical divider.
        meter_divider(cx);

        // ── Correlation + crest factor ──────────────────────────────────────
        CorrelationMeter::new(cx, metering)
            .width(Pixels(LAYOUT_CORR_WIDTH))
            .height(Percentage(100.0));
    })
    .height(Pixels(LAYOUT_METER_HEIGHT))
    .width(Percentage(100.0))
    .background_color(vizia_color(COLOR_BG_DARK))
    .border_color(vizia_color(COLOR_BORDER_SUBTLE));
}

/// A thin 1 px vertical divider between meter sections.
fn meter_divider(cx: &mut Context) {
    Element::new(cx)
        .width(Pixels(1.0))
        .height(Percentage(100.0))
        .background_color(vizia_color(COLOR_BORDER_SUBTLE));
}

// ─── SizeButton ──────────────────────────────────────────────────────────────

/// A small labelled button that sets the user-scale-factor to a fixed preset.
///
/// Implemented as a custom `View` so we can handle `WindowEvent::MouseDown`
/// the same way `EditorModeButton` does in the spectral_compressor example.
struct SizeButton {
    target_scale: f64,
}

impl SizeButton {
    fn new<'a>(cx: &'a mut Context, label: &str, target_scale: f64) -> Handle<'a, Self> {
        Self { target_scale }
            .build(cx, |cx| {
                Label::new(cx, label)
                    .color(vizia_color(COLOR_TEXT_SECONDARY))
                    .font_size(FONT_SIZE_LABEL)
                    .font_family(vec![FamilyOwned::Name(FONT_FAMILY_SANS.to_string())])
                    .child_top(Stretch(1.0))
                    .child_bottom(Stretch(1.0))
                    .child_left(Stretch(1.0))
                    .child_right(Stretch(1.0))
                    .hoverable(false);
            })
            .width(Pixels(24.0))
            .height(Pixels(LAYOUT_HEADER_HEIGHT))
            .cursor(CursorIcon::Hand)
    }
}

impl View for SizeButton {
    fn event(&mut self, cx: &mut EventContext, event: &mut Event) {
        event.map(|window_event, meta| match window_event {
            WindowEvent::MouseDown(MouseButton::Left)
            | WindowEvent::MouseDoubleClick(MouseButton::Left)
            | WindowEvent::MouseTripleClick(MouseButton::Left) => {
                cx.set_user_scale_factor(self.target_scale);
                // Also emit GuiContextEvent::Resize so hosts that don't
                // automatically pick up the scale change get notified.
                cx.emit(GuiContextEvent::Resize);
                meta.consume();
            }
            _ => {}
        });
    }
}
