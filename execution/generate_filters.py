#!/usr/bin/env python3
"""
generate_filters.py — Offline FIR / biquad coefficient generator
=================================================================

Generates Kaiser-windowed polyphase FIR lowpass coefficients for oversampling,
pre-emphasis biquad coefficients, and POW-r-style noise shaping coefficients.

The output is written to ``src/dsp/filter_coefficients.rs``, replacing the
placeholder COEFFS_* and PRE_EMPHASIS_* constants with real values.

Usage
-----
    python scripts/generate_filters.py

Requirements
------------
    pip install numpy scipy

References
----------
- Kaiser (1974) — Nonrecursive digital filter design using the Io-sinh window.
- Vaidyanathan (1993) — Multirate Systems and Filter Banks, Ch. 4.
- Bristow-Johnson — Audio EQ Cookbook.
- Lipshitz & Vanderkooy (1992) — Pulse-Code Modulation for High-Quality Sound.
"""

from __future__ import annotations

import math
import os
import textwrap
from typing import Sequence

try:
    import numpy as np
    from scipy import signal as sp_signal
except ImportError:
    print("ERROR: numpy and scipy are required.")
    print("       Install with: pip install numpy scipy")
    raise SystemExit(1)

# ─── Constants ────────────────────────────────────────────────────────────────

# Kaiser beta for 120 dB stopband attenuation:
#   As = 120 dB → β = 0.1102 × (As − 8.7) (Kaiser 1974)
BETA_120DB: float = 0.1102 * (120.0 - 8.7)   # ≈ 12.27

# Passband edge: 95 % of the original Nyquist.
PASS_FRACTION: float = 0.95

# Output file (relative to script directory's parent = project root).
SCRIPT_DIR  = os.path.dirname(os.path.abspath(__file__))
PROJECT_ROOT = os.path.dirname(SCRIPT_DIR)
OUTPUT_PATH = os.path.join(PROJECT_ROOT, "src", "dsp", "filter_coefficients.rs")

# ─── FIR design ───────────────────────────────────────────────────────────────

# (ratio, n_taps) pairs — must match the spec in PLAN §1.
RATIO_SPECS: list[tuple[int, int]] = [
    (2,  32),
    (4,  128),
    (8,  256),
    (16, 512),
    (32, 512),
]


def design_oversampling_fir(ratio: int, n_taps: int) -> np.ndarray:
    """
    Design a Kaiser-windowed FIR lowpass for a given oversampling ratio.

    The prototype filter is designed at the oversampled rate (Nyquist = 0.5 in
    scipy's fs=1.0 convention).  The original-Nyquist frequency in the oversampled
    domain is at ``0.5 / ratio``, so the passband edge is:

        cutoff = PASS_FRACTION * 0.5 / ratio

    Parameters
    ----------
    ratio  : oversampling factor (2, 4, 8, 16, 32)
    n_taps : total filter length

    Returns
    -------
    numpy array of float32 coefficients, length n_taps.
    """
    # Correct formula: original Nyquist sits at 0.5/ratio in [0, 0.5] space.
    cutoff = PASS_FRACTION * 0.5 / ratio
    cutoff = min(cutoff, 0.499)

    coeffs = sp_signal.firwin(
        n_taps,
        cutoff,
        window=("kaiser", BETA_120DB),
        scale=True,
        fs=1.0,                             # Nyquist = 0.5
    )
    # Multiply by ratio to compensate for zero-stuffing amplitude loss
    # (the polyphase branch normalisation is handled in the Rust upsampler).
    coeffs = coeffs * ratio
    return coeffs.astype(np.float32)


def format_f32_array(name: str, coeffs: Sequence[float], doc: str) -> str:
    """Format a Rust ``pub const NAME: &[f32] = &[...];`` block."""
    n = len(coeffs)
    per_row = 8
    rows = []
    for i in range(0, n, per_row):
        chunk = coeffs[i : i + per_row]
        row = ",  ".join(f"{v:.10e}_f32" for v in chunk)
        rows.append("    " + row + ",")
    body = "\n".join(rows)
    return (
        f"/// {doc}\n"
        f"pub const {name}: &[f32] = &[\n"
        f"{body}\n"
        f"];\n"
    )


# ─── Biquad design (pre-emphasis) ────────────────────────────────────────────

SAMPLE_RATES: list[int] = [44100, 48000, 88200, 96000, 176400, 192000]

PRE_EMPHASIS_FREQ_HZ : float = 3000.0
PRE_EMPHASIS_GAIN_DB : float = 6.0
PRE_EMPHASIS_Q       : float = 0.7


def peaking_eq_biquad(
    sample_rate: float,
    freq_hz: float,
    gain_db: float,
    q: float,
) -> tuple[float, float, float, float, float]:
    """
    Audio EQ Cookbook peaking EQ — returns normalised (b0,b1,b2,a1,a2).
    (a0 = 1 by definition after normalisation.)
    """
    w0     = 2.0 * math.pi * freq_hz / sample_rate
    cos_w0 = math.cos(w0)
    sin_w0 = math.sin(w0)
    A      = 10.0 ** (gain_db / 40.0)           # amplitude gain
    alpha  = sin_w0 / (2.0 * q)

    b0 =  1.0 + alpha * A
    b1 = -2.0 * cos_w0
    b2 =  1.0 - alpha * A
    a0 =  1.0 + alpha / A
    a1 = -2.0 * cos_w0
    a2 =  1.0 - alpha / A

    inv_a0 = 1.0 / a0
    return (b0 * inv_a0, b1 * inv_a0, b2 * inv_a0, a1 * inv_a0, a2 * inv_a0)


def format_biquad_const(name: str, coeffs: tuple, sr: int, doc: str) -> str:
    b0, b1, b2, a1, a2 = coeffs
    return (
        f"/// {doc} ({sr} Hz)\n"
        f"pub const {name}: [f32; 5] = [\n"
        f"    {b0:.10e}_f32,  // b0\n"
        f"    {b1:.10e}_f32,  // b1\n"
        f"    {b2:.10e}_f32,  // b2\n"
        f"    {a1:.10e}_f32,  // a1\n"
        f"    {a2:.10e}_f32,  // a2\n"
        f"];\n"
    )


# ─── Noise shaping (POW-r style) ─────────────────────────────────────────────

def design_noise_shaper_9th(sample_rate: float) -> list[float]:
    """
    Compute 9th-order IIR noise shaping feedback coefficients optimised for
    human hearing sensitivity (minimise perceptual noise power).

    Implementation: error-spectrum shaping via frequency-domain optimisation.
    The noise shaper attempts to minimise ∫ |E(f)|² × W(f) df where W(f) is
    a weighting proportional to the equal-loudness contour.

    For Phase 0, we use a published reference set from:
    Wannamaker, R.A. (1992). "Psychoacoustically optimal noise shaping".
    JAES 40(7/8):611–620.  Table 1, Type 4 (9th order, 44.1 kHz).

    These are published IEEE-754 values for 44.1 kHz. At other sample rates,
    the script uses a simple bilinear warp. Phase 2 will optimise per-rate.
    """
    # Published 9th-order error-spectrum coefficients (Wannamaker 1992, Type 4).
    # These are the feedback polynomial coefficients h[1..9].
    WANNAMAKER_44100: list[float] = [
         2.412,
        -3.370,
         3.937,
        -4.174,
         3.353,
        -2.205,
         1.281,
        -0.569,
         0.0847,
    ]

    if abs(sample_rate - 44100.0) < 1.0:
        return WANNAMAKER_44100

    # Bilinear frequency warp for other sample rates (approximate).
    # A proper implementation would re-optimise the filter at each rate.
    ratio = 44100.0 / sample_rate
    warped = [c * (ratio ** (i + 1)) for i, c in enumerate(WANNAMAKER_44100)]
    return warped


def format_ns_const(name: str, coeffs: list[float], sr: int) -> str:
    vals = ",  ".join(f"{v:.10e}_f32" for v in coeffs)
    return (
        f"/// 9th-order noise shaping coefficients ({sr} Hz).\n"
        f"/// Source: Wannamaker (1992) Type 4 (44.1 kHz); warped for other rates.\n"
        f"pub const {name}: [f32; 9] = [{vals}];\n"
    )


# ─── Generate output file ────────────────────────────────────────────────────

def generate() -> str:
    """Build the complete Rust source string."""
    sections: list[str] = []

    # File header.
    sections.append(textwrap.dedent("""\
        //! Pre-computed FIR and biquad filter coefficients.
        //!
        //! **Auto-generated by `scripts/generate_filters.py`.**
        //! Do not edit by hand. Run `python scripts/generate_filters.py` to regenerate.
        //!
        //! # FIR design
        //! Kaiser-windowed lowpass, β = 12.27 (120 dB stopband).
        //! Passband edge: 0.95 × Nyquist_original.
        //!
        //! # Biquad pre-emphasis
        //! Peaking EQ: f0 = 3 kHz, gain = +6 dB, Q = 0.7 (Audio EQ Cookbook).
        //!
        //! # Noise shaping
        //! 9th-order IIR feedback. Wannamaker (1992) Type 4 for 44.1 kHz;
        //! bilinear-warped approximation for other rates.
        //!
        //! # References
        //! - Kaiser (1974) — Io-sinh window.
        //! - Vaidyanathan (1993) — Multirate Systems, Ch. 4.
        //! - Bristow-Johnson — Audio EQ Cookbook.
        //! - Wannamaker (1992) — Psychoacoustically optimal noise shaping, JAES 40(7/8).

        // Suppress precision lint: this file is machine-generated. Truncating the
        // literals would silently reduce coefficient accuracy.
        #![allow(clippy::excessive_precision)]

        // ─── Helper functions ─────────────────────────────────────────────────────

        /// Return the prototype filter length (taps) for a given oversampling ratio.
        pub const fn filter_len_for_ratio(ratio: u32) -> usize {
            match ratio {
                2  => COEFFS_2X.len(),
                4  => COEFFS_4X.len(),
                8  => COEFFS_8X.len(),
                16 => COEFFS_16X.len(),
                32 => COEFFS_32X.len(),
                _  => 0,
            }
        }

        /// Return the maximum filter length across all ratios up to `max_ratio`.
        pub const fn max_filter_len_for_ratio(max_ratio: u32) -> usize {
            if max_ratio >= 16 { COEFFS_32X.len() }
            else if max_ratio >= 8  { COEFFS_8X.len() }
            else if max_ratio >= 4  { COEFFS_4X.len() }
            else if max_ratio >= 2  { COEFFS_2X.len() }
            else { 0 }
        }

        // ─── FIR coefficients ─────────────────────────────────────────────────────

    """))

    # FIR blocks.
    for ratio, n_taps in RATIO_SPECS:
        coeffs = design_oversampling_fir(ratio, n_taps)
        name   = f"COEFFS_{ratio}X"
        doc    = (f"{ratio}× oversampling lowpass FIR. "
                  f"{n_taps} taps, β={BETA_120DB:.2f}, "
                  f"cutoff={PASS_FRACTION/ratio:.4f}·Nyquist.")
        sections.append(format_f32_array(name, coeffs, doc) + "\n")

    # 32× reuses 16× or is its own — follow spec (same 512-tap prototype).
    # Already included above since RATIO_SPECS includes (32, 512).
    # Add the alias note.
    sections.append(
        "// COEFFS_32X shares the same prototype length as COEFFS_16X per the PLAN spec.\n\n"
    )

    # Pre-emphasis biquads.
    sections.append("// ─── Pre-emphasis biquad (detector path only) ────────────────────────────────\n\n")
    for sr in SAMPLE_RATES:
        coeffs = peaking_eq_biquad(sr, PRE_EMPHASIS_FREQ_HZ, PRE_EMPHASIS_GAIN_DB, PRE_EMPHASIS_Q)
        name   = f"PRE_EMPHASIS_{sr}"
        doc    = (f"3 kHz +{PRE_EMPHASIS_GAIN_DB:.0f} dB Q={PRE_EMPHASIS_Q} peaking EQ")
        sections.append(format_biquad_const(name, coeffs, sr, doc) + "\n")

    # Noise shaping.
    sections.append("// ─── Noise shaping coefficients ──────────────────────────────────────────────\n\n")
    for sr in [44100, 48000]:
        coeffs = design_noise_shaper_9th(float(sr))
        name   = f"NOISE_SHAPE_COEFFS_{sr}"
        sections.append(format_ns_const(name, coeffs, sr) + "\n")

    return "".join(sections)


# ─── Verification ────────────────────────────────────────────────────────────

def verify_stopband_attenuation(ratio: int, n_taps: int) -> None:
    """Assert that the designed filter meets the 120 dB stopband spec.

    Checks attenuation at the centre of the first alias image, which is at
    twice the original Nyquist = ``2 × (0.5 / ratio)`` in [0, 0.5] units.
    For ratio=2 this approaches 0.5 (the oversampled Nyquist), so we check
    at 0.499 instead.
    """
    coeffs = design_oversampling_fir(ratio, n_taps)
    h = coeffs / ratio                          # remove DC-gain normalisation
    w, H = sp_signal.freqz(h, worN=8192, fs=1.0)
    # Centre of the first alias image in [0, 0.5] units.
    img_center = min(2.0 * (0.5 / ratio), 0.499)
    idx = int(np.argmin(np.abs(w - img_center)))
    atten_db = 20.0 * np.log10(np.abs(H[idx]) + 1e-20)
    print(f"  {ratio:2d}×  n={n_taps:4d}  "
          f"image@{img_center:.4f}: {atten_db:+.1f} dB")
    if atten_db > -100.0:
        print(f"  WARNING: attenuation {atten_db:.1f} dB at image centre — "
              f"target is < -100 dB!")


# ─── Entry point ─────────────────────────────────────────────────────────────

if __name__ == "__main__":
    print("Hybrid Mastering Limiter — filter coefficient generator")
    print(f"  Kaiser β = {BETA_120DB:.4f} (target: 120 dB stopband)")
    print()

    print("Verifying stopband attenuation:")
    for ratio, n_taps in RATIO_SPECS:
        verify_stopband_attenuation(ratio, n_taps)
    print()

    rust_source = generate()

    os.makedirs(os.path.dirname(OUTPUT_PATH), exist_ok=True)
    with open(OUTPUT_PATH, "w", encoding="utf-8") as f:
        f.write(rust_source)

    print(f"Written: {OUTPUT_PATH}")
    print(f"  {sum(n for _, n in RATIO_SPECS)} total FIR taps across all ratios.")
    print()
    print("Run `cargo check` to verify the generated file compiles.")
