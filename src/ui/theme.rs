//! Visual design constants — colors, fonts, and type scale.
//!
//! Every color in the UI is defined here as a named `[u8; 4]` (RGBA) constant.
//! No magic hex values may appear anywhere else in the codebase.
//!
//! The `vizia_color` and `vg_color` helper functions convert these to the
//! types expected by the vizia layout engine and femtovg canvas respectively.

use nih_plug_vizia::vizia::prelude::Color;
use nih_plug_vizia::vizia::vg;

// ─── Backgrounds ─────────────────────────────────────────────────────────────

pub const COLOR_BG_DARKEST:   [u8; 4] = [0x14, 0x14, 0x16, 0xFF]; // #141416
pub const COLOR_BG_DARK:      [u8; 4] = [0x1C, 0x1C, 0x1F, 0xFF]; // #1C1C1F
pub const COLOR_BG_MID:       [u8; 4] = [0x26, 0x26, 0x2A, 0xFF]; // #26262A
pub const COLOR_BG_LIGHT:     [u8; 4] = [0x32, 0x32, 0x38, 0xFF]; // #323238

// ─── Borders ─────────────────────────────────────────────────────────────────

pub const COLOR_BORDER_SUBTLE:[u8; 4] = [0x3A, 0x3A, 0x42, 0xFF]; // #3A3A42
pub const COLOR_BORDER_ACTIVE:[u8; 4] = [0x5A, 0x5A, 0x6A, 0xFF]; // #5A5A6A

// ─── Accent ──────────────────────────────────────────────────────────────────

pub const COLOR_ACCENT:       [u8; 4] = [0x4A, 0x9E, 0xFF, 0xFF]; // #4A9EFF
pub const COLOR_ACCENT_DIM:   [u8; 4] = [0x4A, 0x9E, 0xFF, 0x40]; // 25% alpha

// ─── GR gradient (green → orange → red) ──────────────────────────────────────

pub const COLOR_GR_LOW:       [u8; 4] = [0x00, 0xC8, 0x64, 0xFF]; // #00C864
pub const COLOR_GR_MID:       [u8; 4] = [0xFF, 0xA5, 0x00, 0xFF]; // #FFA500
pub const COLOR_GR_HIGH:      [u8; 4] = [0xFF, 0x32, 0x32, 0xFF]; // #FF3232

// ─── Text ────────────────────────────────────────────────────────────────────

pub const COLOR_TEXT_PRIMARY:  [u8; 4] = [0xE8, 0xE8, 0xEE, 0xFF]; // #E8E8EE
pub const COLOR_TEXT_SECONDARY:[u8; 4] = [0x88, 0x88, 0x99, 0xFF]; // #888899
pub const COLOR_TEXT_DIM:      [u8; 4] = [0x55, 0x55, 0x66, 0xFF]; // #555566

// ─── Spectrum ────────────────────────────────────────────────────────────────

pub const COLOR_SPECTRUM_PRE:  [u8; 4] = [0x4A, 0x9E, 0xFF, 0x60]; // pre-limit fill
pub const COLOR_SPECTRUM_POST: [u8; 4] = [0x4A, 0x9E, 0xFF, 0xA0]; // post-limit fill
pub const COLOR_SPECTRUM_LINE: [u8; 4] = [0x4A, 0x9E, 0xFF, 0xFF]; // top edge line

// ─── Delta / warning ─────────────────────────────────────────────────────────

pub const COLOR_WARNING:       [u8; 4] = [0xFF, 0x8C, 0x00, 0xFF]; // #FF8C00

// ─── Font sizes (in reference/medium logical pixels) ─────────────────────────

/// LUFS integrated value readout.
pub const FONT_SIZE_LUFS_LARGE:   f32 = 22.0;
/// General dB / numeric readout.
pub const FONT_SIZE_VALUE:        f32 = 14.0;
/// Group / control label.
pub const FONT_SIZE_LABEL:        f32 = 11.0;
/// Secondary label / unit suffix.
pub const FONT_SIZE_UNIT:         f32 = 10.0;
/// Plugin name in header.
pub const FONT_SIZE_HEADER_NAME:  f32 = 13.0;

// ─── Font family names ────────────────────────────────────────────────────────
//
// These strings must match the family name embedded in the TTF file.

pub const FONT_FAMILY_MONO:   &str = "JetBrains Mono";
pub const FONT_FAMILY_SANS:   &str = "Inter";

// ─── Font bytes (embedded at compile time) ────────────────────────────────────

/// JetBrains Mono Regular — Apache 2.0 license. Free for commercial use.
pub static FONT_MONO: &[u8] =
    include_bytes!("../../assets/fonts/JetBrainsMono-Regular.ttf");

/// Inter Regular — SIL Open Font License. Free for commercial use.
pub static FONT_SANS: &[u8] =
    include_bytes!("../../assets/fonts/Inter-Regular.ttf");

/// Inter Medium — SIL Open Font License. Free for commercial use.
pub static FONT_SANS_MEDIUM: &[u8] =
    include_bytes!("../../assets/fonts/Inter-Medium.ttf");

// ─── Color conversion helpers ─────────────────────────────────────────────────

/// Convert an RGBA `[u8; 4]` constant to a vizia layout `Color`.
#[inline]
pub fn vizia_color(c: [u8; 4]) -> Color {
    Color::rgba(c[0], c[1], c[2], c[3])
}

/// Convert an RGBA `[u8; 4]` constant to a femtovg canvas `vg::Color`.
#[inline]
pub fn vg_color(c: [u8; 4]) -> vg::Color {
    vg::Color::rgba(c[0], c[1], c[2], c[3])
}
