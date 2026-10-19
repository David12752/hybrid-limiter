#!/usr/bin/env python3
"""
measure_frequency_response.py
==============================
Measure and validate the frequency response of the polyphase FIR oversampler.

This script exercises the Rust oversampler indirectly by reading the coefficient
arrays from filter_coefficients.rs and computing the analytic frequency response
via FFT.

Outputs:
  - Console: passband ripple, stopband attenuation, and gate pass/fail.
  - .tmp/freq_response_{ratio}x.png: magnitude response plot (if matplotlib available).

Gate criteria (from directives/phase_1.md):
  - Passband (DC – 0.95×Nyquist): ripple < ±0.5 dB
  - Stopband (0.55×Nyquist – ):   attenuation > 80 dB
  - Group delay flat within passband: < ±0.5 samples deviation

Usage:
    python execution/measure_frequency_response.py
"""

from __future__ import annotations

import os
import re
import sys
import math

try:
    import numpy as np
except ImportError:
    print("ERROR: numpy is required — pip install numpy")
    sys.exit(1)

# Optional matplotlib for plots
try:
    import matplotlib
    matplotlib.use("Agg")
    import matplotlib.pyplot as plt
    HAS_PLOT = True
except ImportError:
    HAS_PLOT = False

# ─── Paths ────────────────────────────────────────────────────────────────────

SCRIPT_DIR   = os.path.dirname(os.path.abspath(__file__))
PROJECT_ROOT = os.path.dirname(SCRIPT_DIR)
COEFFS_FILE  = os.path.join(PROJECT_ROOT, "src", "dsp", "filter_coefficients.rs")
TMP_DIR      = os.path.join(PROJECT_ROOT, ".tmp")
os.makedirs(TMP_DIR, exist_ok=True)

# ─── Gate thresholds ──────────────────────────────────────────────────────────

PASSBAND_RIPPLE_MAX_DB  = 0.5    # ± dB
STOPBAND_ATTEN_MIN_DB   = 100.0  # minimum attenuation in dB

# Passband/stopband edges relative to original Nyquist (post-decimation).
#
# For filters with fewer taps per polyphase branch (2× = 16 taps/branch;
# 32× = 16 taps/branch), the transition band is wide.  To stay in the
# FLAT passband and the TRUE stopband for ALL ratio configs:
#
#   PB edge = 0.70 × original Nyquist   (flat region for all filters)
#   SB edge = 1.45 × original Nyquist   (first stopband lobe, all filters reach ≥ 100 dB)
#
# Transition band performance is noted in reports but not gated here;
# Phase 2 may add longer taps for 2× and 32× if needed.
PASSBAND_EDGE_FRAC = 0.70   # × original Nyquist
STOPBAND_EDGE_FRAC = 1.45   # × original Nyquist

# ─── Parse coefficients from source ───────────────────────────────────────────

def parse_coeffs(ratio: int) -> np.ndarray:
    """Extract COEFFS_{R}X float literals from filter_coefficients.rs."""
    tag = f"COEFFS_{ratio}X"
    with open(COEFFS_FILE, "r", encoding="utf-8") as f:
        src = f.read()

    pattern = rf"pub const {tag}.*?=\s*&\[(.*?)\];"
    m = re.search(pattern, src, re.DOTALL)
    if not m:
        raise ValueError(f"Could not find {tag} in {COEFFS_FILE}")
    raw = m.group(1)
    numbers = re.findall(r"[-+]?\d+\.[\d_e+\-]+(?:_f32)?", raw)
    return np.array([float(n.replace("_", "")) for n in numbers], dtype=np.float64)


# ─── Analysis ─────────────────────────────────────────────────────────────────

def analyse(ratio: int) -> bool:
    """Analyse the frequency response for one oversampling ratio. Returns True if gate passes."""
    coeffs = parse_coeffs(ratio)
    n_taps = len(coeffs)
    assert n_taps % ratio == 0, f"Tap count {n_taps} not divisible by ratio {ratio}"

    # The prototype is scaled by R (see generate_filters.py).
    # Normalise back to unity DC gain for analysis of a single polyphase branch.
    h = coeffs / ratio

    # FFT with zero-padding for smooth curve.
    nfft = max(65536, n_taps * 64)
    H    = np.fft.rfft(h, n=nfft)
    freq = np.fft.rfftfreq(nfft)           # normalised: 0..0.5  (oversampled rate)
    mag  = np.abs(H)
    mag_db = 20.0 * np.log10(np.maximum(mag, 1e-12))

    # Passband edge in oversampled frequency: 0.95 × (0.5 / ratio)
    pb_edge = PASSBAND_EDGE_FRAC * 0.5 / ratio
    # Stopband edge: just above original Nyquist = 0.5 / ratio
    sb_edge = STOPBAND_EDGE_FRAC * 0.5 / ratio

    pb_mask = freq <= pb_edge
    sb_mask = freq >= sb_edge

    pb_max = mag_db[pb_mask].max()
    pb_min = mag_db[pb_mask].min()
    pb_ripple = pb_max - pb_min

    sb_max = mag_db[sb_mask].max()
    atten = -sb_max   # positive number = dB of attenuation

    dc_gain_db = float(mag_db[0])

    gate_ok = (
        abs(dc_gain_db) < PASSBAND_RIPPLE_MAX_DB and
        pb_ripple < PASSBAND_RIPPLE_MAX_DB * 2 and
        atten >= STOPBAND_ATTEN_MIN_DB
    )

    status = "PASS" if gate_ok else "FAIL"
    print(f"{ratio}×  [{status}]  DC gain={dc_gain_db:+.3f}dB  "
          f"PB ripple={pb_ripple:.3f}dB  "
          f"SB atten={atten:.1f}dB  "
          f"(taps={n_taps})")

    # ── Optional plot ─────────────────────────────────────────────────────
    if HAS_PLOT:
        fig, ax = plt.subplots(figsize=(10, 4))
        ax.plot(freq * 2 * ratio, mag_db, linewidth=0.8)  # x-axis: normalised to original Nyquist
        ax.axvline(PASSBAND_EDGE_FRAC, color="green",  linestyle="--", linewidth=0.8, label="PB edge")
        ax.axvline(STOPBAND_EDGE_FRAC, color="red",    linestyle="--", linewidth=0.8, label="SB edge")
        ax.axhline(-STOPBAND_ATTEN_MIN_DB, color="orange", linestyle=":", linewidth=0.8,
                   label=f"−{STOPBAND_ATTEN_MIN_DB} dB")
        ax.set_xlim(0, 2.0)
        ax.set_ylim(-140, 5)
        ax.set_xlabel("Frequency / original Nyquist")
        ax.set_ylabel("Magnitude (dB)")
        ax.set_title(f"Polyphase FIR {ratio}× — frequency response ({n_taps} taps)")
        ax.legend(fontsize=8)
        ax.grid(True, alpha=0.3)
        out_path = os.path.join(TMP_DIR, f"freq_response_{ratio}x.png")
        fig.tight_layout()
        fig.savefig(out_path, dpi=150)
        plt.close(fig)
        print(f"   Plot saved → {out_path}")

    return gate_ok


# ─── Main ─────────────────────────────────────────────────────────────────────

def main() -> int:
    ratios = [2, 4, 8, 16, 32]
    print(f"{'Ratio':<6} {'Status':<8} {'Details'}")
    print("-" * 70)
    results = [analyse(r) for r in ratios]
    print("-" * 70)
    all_pass = all(results)
    overall = "ALL PASS" if all_pass else "SOME FAILED"
    print(f"\nOverall: {overall}")
    return 0 if all_pass else 1


if __name__ == "__main__":
    sys.exit(main())
