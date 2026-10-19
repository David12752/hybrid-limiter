#!/usr/bin/env python3
"""
generate_test_corpus.py — Generate reference WAV files for Phase 3 validation
==============================================================================

Writes a set of precisely-characterised test signals to ``tests/corpus/``.
These WAVs are used with ``limiter_render`` and ``measure`` to validate the
limiter's audio quality offline, independently of any DAW.

Generated signals
-----------------
1. ``sine_1khz_m6dbfs.wav``    — 1 kHz sine, −6 dBFS, 5 s (THD+N reference)
2. ``sine_100hz_m6dbfs.wav``   — 100 Hz sine, −6 dBFS, 5 s (LF response)
3. ``sine_10khz_m6dbfs.wav``   — 10 kHz sine, −6 dBFS, 5 s (HF response)
4. ``sine_1khz_m1dbfs.wav``    — 1 kHz sine, −1 dBFS, 5 s (above threshold)
5. ``sine_sweep_m6dbfs.wav``   — log sweep 20–20 kHz, −6 dBFS, 10 s
6. ``pink_noise_m12dbfs.wav``  — pink noise (approx. −12 dBFS RMS), 10 s
7. ``impulse.wav``             — unit impulse, 1 s (step-response analysis)
8. ``square_onset_m3dbfs.wav`` — 1 kHz square wave burst onset, −3 dBFS, 3 s
9. ``multitone_m18dbfs.wav``   — ITU-R BS.1770 multi-tone, −18 dBFS, 5 s

Usage
-----
    python scripts/generate_test_corpus.py [--sr 44100] [--out tests/corpus]

Requirements
------------
    pip install numpy scipy
"""

from __future__ import annotations

import argparse
import os
import struct
import math
from pathlib import Path

try:
    import numpy as np
    from scipy.io import wavfile
    from scipy import signal as sp_signal
except ImportError:
    print("ERROR: numpy and scipy are required.")
    print("       Install with: pip install numpy scipy")
    raise SystemExit(1)

# ─── Helpers ──────────────────────────────────────────────────────────────────

def db_to_linear(db: float) -> float:
    return 10.0 ** (db / 20.0)


def to_float32(arr: np.ndarray) -> np.ndarray:
    """Clip and convert to float32 in [-1, 1]."""
    return np.clip(arr, -1.0, 1.0).astype(np.float32)


def write_wav(path: Path, sr: int, data: np.ndarray) -> None:
    """Write a 32-bit float WAV."""
    data_f32 = to_float32(data)
    wavfile.write(str(path), sr, data_f32)
    peak_db = 20.0 * math.log10(max(np.abs(data_f32).max(), 1e-9))
    rms     = math.sqrt(np.mean(data_f32 ** 2))
    rms_db  = 20.0 * math.log10(max(rms, 1e-9))
    if data_f32.ndim > 1:
        shape = f"stereo, {data_f32.shape[0]} frames"
    else:
        shape = f"mono, {len(data_f32)} frames"
    print(f"  Wrote {path.name}: {shape}, peak={peak_db:+.1f} dBFS, RMS={rms_db:+.1f} dBFS")


# ─── Signal generators ────────────────────────────────────────────────────────

def sine(freq: float, amp_db: float, duration_s: float, sr: int) -> np.ndarray:
    t   = np.arange(int(duration_s * sr)) / sr
    return (db_to_linear(amp_db) * np.sin(2.0 * np.pi * freq * t)).astype(np.float32)


def log_sweep(f_start: float, f_end: float, amp_db: float,
              duration_s: float, sr: int) -> np.ndarray:
    """Logarithmic sine sweep, constant amplitude."""
    n       = int(duration_s * sr)
    t       = np.arange(n) / sr
    t_total = n / sr
    k       = t_total / math.log(f_end / f_start)
    phase   = 2.0 * np.pi * f_start * k * (np.exp(t / k) - 1.0)
    return (db_to_linear(amp_db) * np.sin(phase)).astype(np.float32)


def pink_noise(amp_db: float, duration_s: float, sr: int,
               seed: int = 42) -> np.ndarray:
    """Paul Kellett's pink noise IIR approximation (1/f spectrum)."""
    rng   = np.random.default_rng(seed)
    n     = int(duration_s * sr)
    white = rng.standard_normal(n).astype(np.float64)

    b0 = b1 = b2 = b3 = b4 = b5 = b6 = 0.0
    out = np.empty(n, dtype=np.float64)
    for i in range(n):
        w = white[i]
        b0 = 0.99886 * b0 + w * 0.0555179
        b1 = 0.99332 * b1 + w * 0.0750759
        b2 = 0.96900 * b2 + w * 0.1538522
        b3 = 0.86650 * b3 + w * 0.3104856
        b4 = 0.55000 * b4 + w * 0.5329522
        b5 = -0.7616  * b5 - w * 0.0168980
        out[i] = b0 + b1 + b2 + b3 + b4 + b5 + b6 + w * 0.5362
        b6 = w * 0.115926

    out *= 0.11  # approximate normalisation
    # Scale to target RMS
    current_rms = math.sqrt(np.mean(out ** 2))
    if current_rms > 1e-9:
        target_rms = db_to_linear(amp_db) / math.sqrt(2.0)
        out *= target_rms / current_rms

    return out.astype(np.float32)


def impulse(duration_s: float, sr: int) -> np.ndarray:
    """Unit impulse at sample 0."""
    n   = int(duration_s * sr)
    buf = np.zeros(n, dtype=np.float32)
    if n > 0:
        buf[0] = 1.0
    return buf


def square_onset(freq: float, amp_db: float, duration_s: float,
                 onset_s: float, sr: int) -> np.ndarray:
    """
    Square wave (fundamental only — filtered to avoid ISP surprises) that
    starts at `onset_s` seconds into the buffer. Used to measure attack timing.
    """
    n   = int(duration_s * sr)
    t   = np.arange(n) / sr

    # Bandlimit: sum of odd harmonics up to Nyquist
    nyquist  = sr / 2.0
    max_harm = int(nyquist / freq)
    buf      = np.zeros(n, dtype=np.float64)
    for k in range(1, max_harm + 1, 2):
        buf += np.sin(2.0 * np.pi * k * freq * t) / k
    buf *= (4.0 / np.pi)  # normalise square wave

    # Apply onset envelope: silence before onset_s
    onset_sample = int(onset_s * sr)
    if onset_sample > 0:
        buf[:onset_sample] = 0.0

    # Scale to target peak
    peak = np.abs(buf).max()
    if peak > 1e-9:
        buf *= db_to_linear(amp_db) / peak

    return buf.astype(np.float32)


def multitone(amp_db: float, duration_s: float, sr: int) -> np.ndarray:
    """
    Multi-sine test signal inspired by ITU-R BS.1770 test suite.
    Sums sine components at 50 Hz, 200 Hz, 500 Hz, 1 kHz, 2 kHz, 4 kHz,
    8 kHz (equal power per tone, random phases to control crest factor).
    """
    freqs = [50.0, 200.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0]
    n     = int(duration_s * sr)
    t     = np.arange(n) / sr

    rng   = np.random.default_rng(0xBAD_C0DE)
    buf   = np.zeros(n, dtype=np.float64)
    for freq in freqs:
        if freq < sr / 2.0:
            phase = rng.uniform(0, 2 * np.pi)
            buf  += np.sin(2.0 * np.pi * freq * t + phase)

    # Normalise to target peak
    peak = np.abs(buf).max()
    if peak > 1e-9:
        buf *= db_to_linear(amp_db) / peak

    return buf.astype(np.float32)


# ─── Main ─────────────────────────────────────────────────────────────────────

def main() -> None:
    parser = argparse.ArgumentParser(
        description="Generate reference test corpus WAV files"
    )
    parser.add_argument("--sr",  type=int,   default=44100,          help="Sample rate [44100]")
    parser.add_argument("--out", type=str,   default="tests/corpus", help="Output directory")
    args = parser.parse_args()

    sr      = args.sr
    out_dir = Path(args.out)
    out_dir.mkdir(parents=True, exist_ok=True)

    print(f"Generating test corpus at {sr} Hz → {out_dir}/")
    print()

    # ── 1. THD+N reference: 1 kHz below threshold
    write_wav(out_dir / "sine_1khz_m6dbfs.wav",  sr, sine(1000.0,  -6.0, 5.0, sr))
    # ── 2. LF frequency response
    write_wav(out_dir / "sine_100hz_m6dbfs.wav",  sr, sine(100.0,  -6.0, 5.0, sr))
    # ── 3. HF frequency response
    write_wav(out_dir / "sine_10khz_m6dbfs.wav",  sr, sine(10000.0, -6.0, 5.0, sr))
    # ── 4. Above-threshold limiting test
    write_wav(out_dir / "sine_1khz_m1dbfs.wav",   sr, sine(1000.0,  -1.0, 5.0, sr))
    # ── 5. Logarithmic sweep (frequency response via limiter_render)
    write_wav(out_dir / "sine_sweep_m6dbfs.wav",   sr, log_sweep(20.0, 20000.0, -6.0, 10.0, sr))
    # ── 6. Pink noise (crest factor measurement)
    write_wav(out_dir / "pink_noise_m12dbfs.wav",  sr, pink_noise(-12.0, 10.0, sr))
    # ── 7. Impulse (step response)
    write_wav(out_dir / "impulse.wav",             sr, impulse(1.0, sr))
    # ── 8. Square-wave onset (attack timing)
    write_wav(out_dir / "square_onset_m3dbfs.wav", sr,
              square_onset(1000.0, -3.0, 3.0, onset_s=0.5, sr=sr))
    # ── 9. ITU-R-style multi-tone
    write_wav(out_dir / "multitone_m18dbfs.wav",   sr, multitone(-18.0, 5.0, sr))
    # ── 10. BS.1770-4 / EBU R128 true-peak test: 997 Hz at -0.5 dBFS
    # A 997 Hz sine at -0.5 dBFS generates inter-sample peaks that reach ~0 dBTP
    # (per EBU Tech 3341 Annex 2 & ITU-R BS.1770-4 §2.7).  Used to verify that
    # the limiter's true-peak detection and ceiling enforcement work correctly.
    write_wav(out_dir / "bs1770_tp_test_997hz.wav", sr, sine(997.0, -0.5, 4.0, sr))

    print()
    print("Test corpus complete.")
    print()
    print("Suggested workflow:")
    print("  1. Process a below-threshold signal to verify pass-through quality:")
    print(f"     limiter_render --input {out_dir}/sine_1khz_m6dbfs.wav \\")
    print(f"                    --output out_sine_1khz.wav \\")
    print(f"                    --threshold -1.0 --ceiling -0.3")
    print()
    print("  2. Measure the rendered output:")
    print("     measure --input out_sine_1khz.wav \\")
    print("             --tone-freq 1000 --ceiling -0.3 \\")
    print("             --output report.md --csv report.csv")
    print()
    print("  3. Analyse and plot (requires matplotlib):")
    print("     python scripts/analyze_measurements.py --csv report.csv")


if __name__ == "__main__":
    main()
