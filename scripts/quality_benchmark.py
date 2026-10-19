#!/usr/bin/env python3
"""
Commercial-grade limiter quality benchmark.

Measures the same set of objective quality metrics across all four limiters
(hybrid-limiter, FabFilter Pro-L 2, Sonnox Oxford, Voxengo Elephant) using
the rendered output WAVs in `docs/reference_renders/`.

Metrics (all measured on identical rendered output):

| Metric              | What it measures                          | Lower is better |
|---------------------|-------------------------------------------|-----------------|
| THD+N (T1 sine)     | Harmonic distortion + noise on 997 Hz     | yes             |
| ISP overshoot count | True-peak excursions above ceiling (16x)  | yes             |
| PSR variance (T3)   | Pumping on pink noise — sigma over 100 ms | yes             |
| Aliasing rejection  | Energy above Nyquist on sweep             | yes (more neg)  |
| Crest reduction     | Original_crest - output_crest (T4 onset)  | lower=more open |
| LUFS-I delta        | Loudness consistency vs reference         | n/a (info)      |

The output is a single CSV with all limiters as columns and metrics as rows,
plus a one-line "Quality Score" computed as the mean rank across metrics.
"""

import argparse
import csv
import sys
from pathlib import Path

import numpy as np
from scipy.io import wavfile
from scipy.signal import resample_poly, welch

# Force UTF-8 output for Hebrew Windows consoles.
try:
    sys.stdout.reconfigure(encoding="utf-8")
except Exception:
    pass

ROOT = Path(__file__).resolve().parent.parent
RENDER_ROOT = ROOT / "docs" / "reference_renders"
LIMITERS = ["hl", "elephant", "oxford", "prol2"]
LIMITER_NAMES = {
    "hl":       "hybrid-limiter",
    "elephant": "Voxengo Elephant",
    "oxford":   "Sonnox Oxford",
    "prol2":    "FabFilter Pro-L 2",
}
CEILING_DBTP = -0.3  # All renders are at -0.3 dBTP per SETTINGS.md.

# Mapping from test ID → original (un-limited) reference WAV in tests/corpus/.
CORPUS_FILE = {
    "T1_sine":   "sine_1khz_m6dbfs.wav",
    "T2_sweep":  "sine_sweep_m6dbfs.wav",
    "T3_pink":   "pink_noise_m12dbfs.wav",
    "T4_onset":  "square_onset_m3dbfs.wav",
    "T9_bs1770": "bs1770_tp_test_997hz.wav",
}


# ─── Helpers ──────────────────────────────────────────────────────────────────


def load_wav(path: Path) -> tuple[int, np.ndarray]:
    """Load a WAV file as (sample_rate, mono_or_stereo float64 array)."""
    sr, data = wavfile.read(str(path))
    if data.dtype.kind == "i":
        max_v = float(np.iinfo(data.dtype).max)
        data = data.astype(np.float64) / max_v
    elif data.dtype == np.float32:
        data = data.astype(np.float64)
    return sr, data


def to_mono(x: np.ndarray) -> np.ndarray:
    return x.mean(axis=1) if x.ndim == 2 else x


# ─── Metric: THD+N on 997 Hz sine (T1) ───────────────────────────────────────


def measure_thd_n(path: Path, sr_target: int = 44100) -> float:
    """Return THD+N in dB (lower = more transparent)."""
    sr, data = load_wav(path)
    x = to_mono(data)

    # Trim to a stable region (skip first and last 0.25 s).
    n_skip = int(0.25 * sr)
    x = x[n_skip : len(x) - n_skip]
    if len(x) < sr // 2:
        return float("nan")

    # FFT one second of data.
    n = min(len(x), sr)
    x = x[:n] * np.hanning(n)
    spec = np.abs(np.fft.rfft(x))
    freqs = np.fft.rfftfreq(n, 1.0 / sr)

    # Find fundamental in 800-1200 Hz window.
    mask = (freqs > 800) & (freqs < 1200)
    if not mask.any():
        return float("nan")
    fundamental_idx = mask.nonzero()[0][np.argmax(spec[mask])]
    f0 = freqs[fundamental_idx]

    # Sum power in bins within ±5 Hz of fundamental.
    bin_hz = sr / n
    half_w = max(1, int(np.ceil(5.0 / bin_hz)))
    f0_lo = max(0, fundamental_idx - half_w)
    f0_hi = min(len(spec), fundamental_idx + half_w + 1)
    fund_power = float((spec[f0_lo:f0_hi] ** 2).sum())

    # Everything else is THD+N.
    total_power = float((spec ** 2).sum())
    noise_power = max(total_power - fund_power, 1e-30)

    return 10.0 * np.log10(noise_power / fund_power)


# ─── Metric: ISP overshoots via 16× oracle ───────────────────────────────────


def measure_isp_overshoots(path: Path) -> tuple[int, float]:
    """
    Count true-peak excursions above the declared ceiling using a 16×
    polyphase FIR oversampling oracle.  Returns (count, max_overshoot_db).
    """
    sr, data = load_wav(path)
    x = to_mono(data)

    # Polyphase 16× upsampling using scipy resample_poly with Kaiser window.
    up = resample_poly(x, up=16, down=1, window=("kaiser", 14.0))

    ceil_lin = 10.0 ** (CEILING_DBTP / 20.0)
    abs_up = np.abs(up)
    over_mask = abs_up > ceil_lin

    if not over_mask.any():
        return (0, 0.0)

    overshoot_lin = abs_up[over_mask] / ceil_lin
    overshoot_db = 20.0 * np.log10(overshoot_lin.max())
    # Count discrete events: contiguous over-ceiling regions count once.
    events = int(np.diff(over_mask.astype(np.int8), prepend=0).clip(min=0).sum())
    return (events, float(overshoot_db))


# ─── Metric: PSR variance on pink noise (T3) ─────────────────────────────────


def measure_psr_variance(path: Path) -> float:
    """
    Compute the standard deviation (in dB) of the Peak-to-Short-loudness
    Ratio measured over 100 ms windows.  Lower σ → less pumping.
    """
    sr, data = load_wav(path)
    x = to_mono(data)

    win = int(0.100 * sr)
    if len(x) < 2 * win:
        return float("nan")

    n_frames = len(x) // win
    psr_db = np.zeros(n_frames, dtype=np.float64)
    for i in range(n_frames):
        seg = x[i * win : (i + 1) * win]
        peak = float(np.max(np.abs(seg)))
        rms = float(np.sqrt(np.mean(seg ** 2)))
        if rms < 1e-10 or peak < 1e-10:
            psr_db[i] = np.nan
            continue
        psr_db[i] = 20.0 * np.log10(peak / rms)

    psr_db = psr_db[~np.isnan(psr_db)]
    if len(psr_db) < 4:
        return float("nan")
    return float(np.std(psr_db))


# ─── Metric: aliasing rejection (energy above Nyquist after 16× upsample) ────


def measure_aliasing(path: Path) -> float:
    """
    Measure energy above the original Nyquist as a fraction of total energy
    after 16× upsampling.  Lower (more negative) dB → cleaner oversampler.

    Use T2_sweep where any product limiter will hit the antialiasing filter.
    """
    sr, data = load_wav(path)
    x = to_mono(data)

    up = resample_poly(x, up=4, down=1, window=("kaiser", 14.0))
    sr_up = sr * 4
    f, pxx = welch(up, fs=sr_up, nperseg=8192)

    nyq = sr / 2
    in_band = pxx[f <= nyq].sum()
    out_band = pxx[(f > nyq) & (f <= sr_up / 2)].sum()
    if in_band <= 0:
        return float("nan")
    return 10.0 * np.log10(max(out_band, 1e-30) / in_band)


# ─── Metric: crest factor reduction ──────────────────────────────────────────


def measure_crest_reduction(path: Path, ref_path: Path) -> float:
    """Original crest minus output crest, in dB.  Lower = more open."""
    sr_o, orig = load_wav(ref_path)
    sr_p, proc = load_wav(path)
    o = to_mono(orig)
    p = to_mono(proc)

    def crest_db(sig: np.ndarray) -> float:
        peak = float(np.max(np.abs(sig)))
        rms = float(np.sqrt(np.mean(sig ** 2)))
        if rms < 1e-10:
            return float("nan")
        return 20.0 * np.log10(peak / rms)

    return crest_db(o) - crest_db(p)


# ─── LUFS-I (BS.1770-4) — quick implementation ───────────────────────────────


def measure_lufs_i(path: Path) -> float:
    """Integrated LUFS per BS.1770-4. Mono fallback (channel weight 1.0)."""
    sr, data = load_wav(path)
    x = to_mono(data)

    # K-weighting: shelf @ 1681 Hz then RLB HP @ 38 Hz.
    # Pre-stage shelf (HF boost ~+4 dB above 1.7 kHz).
    from scipy.signal import lfilter

    # Coefficients per BS.1770-4 (44.1/48 k assumed close enough; for production
    # use exact pre-warped values per sample rate).
    # Pre-filter: H(z) = (a0 + a1 z^-1 + a2 z^-2)/(1 + b1 z^-1 + b2 z^-2)
    # Values for 48 kHz; small error at 44.1 / 96 k but adequate for relative ranking.
    pre_b = [1.53512485958697, -2.69169618940638,  1.19839281085285]
    pre_a = [1.0,              -1.69065929318241,  0.73248077421585]
    rlb_b = [1.0, -2.0, 1.0]
    rlb_a = [1.0, -1.99004745483398, 0.99007225036621]

    y = lfilter(pre_b, pre_a, x)
    y = lfilter(rlb_b, rlb_a, y)

    # 400 ms blocks, 75 % overlap (per BS.1770).
    block = int(0.4 * sr)
    hop = block // 4
    if len(y) < block:
        return float("nan")
    n = (len(y) - block) // hop + 1
    blocks = np.lib.stride_tricks.as_strided(
        y, shape=(n, block), strides=(y.strides[0] * hop, y.strides[0])
    )
    ms = (blocks ** 2).mean(axis=1)
    # Absolute gating: -70 LUFS.
    lufs_blocks = -0.691 + 10.0 * np.log10(np.maximum(ms, 1e-30))
    abs_pass = lufs_blocks >= -70.0
    if not abs_pass.any():
        return float("nan")
    # Relative gating: -10 LU below the absolute-gated mean.
    abs_mean_l = -0.691 + 10.0 * np.log10(ms[abs_pass].mean())
    rel_pass = lufs_blocks >= (abs_mean_l - 10.0)
    final = ms[abs_pass & rel_pass]
    if len(final) == 0:
        return float("nan")
    return float(-0.691 + 10.0 * np.log10(final.mean()))


# ─── Driver ──────────────────────────────────────────────────────────────────


def render_path(limiter: str, test: str) -> Path:
    return RENDER_ROOT / limiter / f"{test}.wav"


def corpus_path(test: str) -> Path:
    return ROOT / "tests" / "corpus" / CORPUS_FILE[test]


def main() -> int:
    ap = argparse.ArgumentParser(description="Commercial limiter quality benchmark")
    ap.add_argument(
        "--out",
        type=Path,
        default=ROOT / "docs" / "null_tests" / "quality_benchmark.csv",
        help="CSV output path",
    )
    args = ap.parse_args()

    rows = []  # list of (metric, hl, elephant, oxford, prol2, lower_better, weight)

    print("Quality benchmark — running...", flush=True)

    # 1. THD+N on T1_sine
    print("  THD+N on T1_sine...", flush=True)
    thd = {lim: measure_thd_n(render_path(lim, "T1_sine")) for lim in LIMITERS}
    rows.append(("THD+N (T1) [dB]", thd, True, 1.0))

    # 2. ISP overshoots — count + worst — across all five tests
    print("  ISP overshoots (16x oracle)...", flush=True)
    isp_count_total = {lim: 0 for lim in LIMITERS}
    isp_worst = {lim: 0.0 for lim in LIMITERS}
    for test in ["T1_sine", "T2_sweep", "T3_pink", "T4_onset", "T9_bs1770"]:
        for lim in LIMITERS:
            p = render_path(lim, test)
            if not p.exists():
                continue
            cnt, db = measure_isp_overshoots(p)
            isp_count_total[lim] += cnt
            if db > isp_worst[lim]:
                isp_worst[lim] = db
    rows.append(("ISP events (all tests)", isp_count_total, True, 1.5))
    rows.append(("Worst ISP [dB above ceiling]", isp_worst, True, 1.5))

    # 3. PSR variance on T3_pink
    print("  PSR variance on T3_pink...", flush=True)
    psr = {lim: measure_psr_variance(render_path(lim, "T3_pink")) for lim in LIMITERS}
    rows.append(("PSR sigma (T3) [dB]", psr, True, 1.0))

    # 4. Aliasing on T2_sweep
    print("  Aliasing rejection on T2_sweep...", flush=True)
    alias = {lim: measure_aliasing(render_path(lim, "T2_sweep")) for lim in LIMITERS}
    rows.append(("Aliasing above Nyquist [dB]", alias, True, 1.0))

    # 5. Crest reduction on T4_onset (lower = more open / less squashed)
    print("  Crest reduction on T4_onset...", flush=True)
    crest = {}
    for lim in LIMITERS:
        p = render_path(lim, "T4_onset")
        if not p.exists():
            crest[lim] = float("nan")
            continue
        crest[lim] = measure_crest_reduction(p, corpus_path("T4_onset"))
    rows.append(("Crest reduction (T4) [dB]", crest, True, 0.5))

    # 6. LUFS-I on T3_pink (informational, not scored)
    print("  LUFS-I on T3_pink (informational)...", flush=True)
    lufs = {lim: measure_lufs_i(render_path(lim, "T3_pink")) for lim in LIMITERS}
    rows.append(("LUFS-I T3_pink [LUFS] (info)", lufs, False, 0.0))

    # ─── Compute quality score ─────────────────────────────────────────────
    # For each scored row, rank limiters (1 = best). Sum weighted ranks → lower = better.
    score = {lim: 0.0 for lim in LIMITERS}
    score_w = 0.0
    for label, vals, lower_better, w in rows:
        if w <= 0:
            continue
        valid = [(lim, v) for lim, v in vals.items() if not (isinstance(v, float) and np.isnan(v))]
        if len(valid) < 2:
            continue
        valid.sort(key=lambda kv: kv[1], reverse=not lower_better)
        for rank, (lim, _v) in enumerate(valid, start=1):
            score[lim] += w * rank
        score_w += w

    # Normalise: average rank.
    for lim in LIMITERS:
        score[lim] = score[lim] / score_w if score_w > 0 else float("nan")

    # ─── Print + write CSV ─────────────────────────────────────────────────
    headers = ["Metric"] + [LIMITER_NAMES[l] for l in LIMITERS]
    print()
    print(f"{'Metric':<35} " + " ".join(f"{LIMITER_NAMES[l]:>20}" for l in LIMITERS))
    print("-" * (35 + 21 * len(LIMITERS)))
    for label, vals, _lb, _w in rows:
        cells = []
        for lim in LIMITERS:
            v = vals.get(lim, float("nan"))
            if isinstance(v, float):
                cells.append(f"{v:>20.3f}")
            else:
                cells.append(f"{v:>20}")
        print(f"{label:<35} " + " ".join(cells))
    print("-" * (35 + 21 * len(LIMITERS)))
    print(
        f"{'AVG RANK (lower = better)':<35} "
        + " ".join(f"{score[l]:>20.3f}" for l in LIMITERS)
    )

    args.out.parent.mkdir(parents=True, exist_ok=True)
    with args.out.open("w", newline="", encoding="utf-8") as f:
        w = csv.writer(f)
        w.writerow(headers)
        for label, vals, _lb, _wt in rows:
            w.writerow([label] + [vals.get(l, "") for l in LIMITERS])
        w.writerow(["AVG RANK"] + [score[l] for l in LIMITERS])
    print(f"\nCSV -> {args.out}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
