//! Custom vizia widgets.
//!
//! Each widget is implemented in its own sub-module.

// Phase UI-1:   knob, segmented_selector              ← implemented
// Phase UI-2:   vbar_meter, lufs_display, correlation_meter  ← implemented
// Phase UI-3:   spectrum_display                       ← implemented
// Phase UI-4:   routing_indicator

pub mod knob;
pub mod segmented_selector;
pub mod vbar_meter;
pub mod lufs_display;
pub mod correlation_meter;
pub mod spectrum_display;

pub use knob::KnobWidget;
pub use segmented_selector::SegmentedSelector;
pub use vbar_meter::{VBarMeter, VBarMode, Channel};
pub use lufs_display::LufsDisplay;
pub use correlation_meter::CorrelationMeter;
pub use spectrum_display::SpectrumDisplay;
