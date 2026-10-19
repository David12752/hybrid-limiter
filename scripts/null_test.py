#!/usr/bin/env python3
"""
null_test.py — Reference-based null test for hybrid-limiter (Phase 4).

Aligns two WAV files via cross-correlation, computes sample-accurate null
(A − B), and reports null depth, RMS error, and spectrogram of the difference.

Usage
-----
python scripts/null_test.py \\
    --ref  path/to/reference.wav \\
    --dut  path/to/our_render.wav \\
    --out-dir docs/null_tests \\
    [--title "Pro-L 2 vs hybrid-limiter"] \\
    [--max-shift-ms 50] \\
    [--pdf]

The script exits with code 0 when the null is >= 60 dB (passes) and 1 when
it is shallower.  For a perfect round-trip the null should reach -200 dB
(limited only by float32 dynamic range ≈ -150 dBFS).

Dependencies
------------
    numpy, scipy, matplotlib
    (all already required by the analysis scripts)
"""

from __future__ import annotations

import argparse
import os
import sys
from pathlib import Path

import numpy as np

# Ensure stdout/stderr use UTF-8 on Windows consoles that default to legacy
# code pages (cp1255, cp1252).  Python 3.7+ supports `reconfigure`.
for _stream in (sys.stdout, sys.stderr):
    if hasattr(_stream, "reconfigure"):
        try:
            _stream.reconfigure(encoding="utf-8", errors="backslashreplace")
        except (AttributeError, ValueError):
            pass

# --------------------------------------------------------------------------- #
#  Optional imports                                                             #
# --------------------------------------------------------------------------- #
try:
    from scipy.signal import correlate, spectrogram as scipy_spectrogram
    HAS_SCIPY = True
except ImportError:
    HAS_SCIPY = False
    print("Warning: scipy not available — alignment limited to ±0 samples.",
          file=sys.stderr)

try:
    import matplotlib
    matplotlib.use("Agg")
    import matplotlib.pyplot as plt
    from matplotlib.backends.backend_pdf import PdfPages
    HAS_MPL = True
except ImportError:
    HAS_MPL = False
    print("Warning: matplotlib not available — no plots will be generated.",
          file=sys.stderr)

try:
    import soundfile as sf
    HAS_SF = True
except ImportError:
    HAS_SF = False

# --------------------------------------------------------------------------- #
#  WAV I/O                                                                      #
# --------------------------------------------------------------------------- #

def _read_wav_scipy(path: str) -> tuple[np.ndarray, int]:
    """Read WAV with scipy.io.wavfile (always available if scipy is present)."""
    from scipy.io import wavfile
    sr, data = wavfile.read(path)
    if data.dtype == np.int16:
        data = data.astype(np.float32) / 32768.0
    elif data.dtype == np.int32:
        data = data.astype(np.float32) / 2_147_483_648.0
    else:
        data = data.astype(np.float32)
    if data.ndim == 1:
        data = data[:, np.newaxis]
    return data, int(sr)


def _read_wav_soundfile(path: str) -> tuple[np.ndarray, int]:
    data, sr = sf.read(path, dtype="float32", always_2d=True)
    return data, int(sr)


def read_wav(path: str) -> tuple[np.ndarray, int]:
    """Return (samples, sample_rate).  samples shape: (N, channels)."""
    if HAS_SF:
        return _read_wav_soundfile(path)
    if HAS_SCIPY:
        return _read_wav_scipy(path)
    raise RuntimeError(
        "No WAV reader available. Install scipy or soundfile:\n"
        "  pip install scipy soundfile"
    )


def write_wav(path: str, data: np.ndarray, sr: int) -> None:
    """Write float32 WAV."""
    if HAS_SF:
        sf.write(path, data, sr, subtype="FLOAT")
        return
    if HAS_SCIPY:
        from scipy.io import wavfile
        wavfile.write(path, sr, data.astype(np.float32))
        return
    raise RuntimeError("No WAV writer available. Install scipy or soundfile.")


# --------------------------------------------------------------------------- #
#  Alignment                                                                    #
# --------------------------------------------------------------------------- #

def align(ref: np.ndarray, dut: np.ndarray,
          max_shift_samples: int) -> tuple[np.ndarray, np.ndarray, int]:
    """
    Cross-correlate ref and dut (mono sum) to find the sample offset that
    maximises correlation, then refine with a sample-accurate minimum-residual
    search within ±REFINE_WINDOW samples of the coarse lag.

    The refinement step is critical for low-frequency content (e.g. a 20 Hz
    sweep) where the cross-correlation peak can be tens of samples wide and
    the coarse argmax is therefore ambiguous.  Sub-sample alignment is not
    attempted — the residual after RMS matching is sensitive enough to find
    the integer-sample optimum.

    Returns (ref_aligned, dut_aligned, shift_samples).
    Positive shift means ref leads dut (DUT has shorter latency).
    """
    REFINE_WINDOW = 64  # ± samples around coarse lag for fine-grained search

    if not HAS_SCIPY:
        n = min(len(ref), len(dut))
        return ref[:n], dut[:n], 0

    ref_mono = ref.mean(axis=1)
    dut_mono = dut.mean(axis=1)

    # ── Stage 1: coarse cross-correlation ─────────────────────────────────
    n_total = min(len(ref_mono), len(dut_mono))
    chunk   = min(n_total, max(8192, max_shift_samples * 4))

    corr = correlate(ref_mono[:chunk], dut_mono[:chunk], mode="full")
    lags = np.arange(-(chunk - 1), chunk)
    mask = np.abs(lags) <= max_shift_samples
    coarse_lag = int(lags[mask][np.argmax(np.abs(corr[mask]))])

    # ── Stage 2: sample-accurate minimum-residual refinement ──────────────
    # Search ±REFINE_WINDOW around the coarse lag; for each candidate shift
    # compute the actual RMS-matched residual and pick the deepest null.
    # Use a long, content-rich window (entire signal up to 1 M samples) so the
    # search is robust to local features.
    eval_n = min(n_total, 1_000_000)
    ref_eval = ref_mono[:eval_n].astype(np.float64)
    dut_eval = dut_mono[:eval_n].astype(np.float64)

    def _residual_rms(shift: int) -> float:
        if shift >= 0:
            r = ref_eval[shift:]
            d = dut_eval[: len(r)]
        else:
            d = dut_eval[-shift:]
            r = ref_eval[: len(d)]
        m = min(len(r), len(d))
        if m < 64:
            return np.inf
        r = r[:m]; d = d[:m]
        rms_r = np.sqrt(np.mean(r * r))
        rms_d = np.sqrt(np.mean(d * d))
        if rms_d > 1e-15:
            d = d * (rms_r / rms_d)
        diff = r - d
        return float(np.sqrt(np.mean(diff * diff)))

    best_shift = coarse_lag
    best_rms   = _residual_rms(coarse_lag)
    for cand in range(coarse_lag - REFINE_WINDOW, coarse_lag + REFINE_WINDOW + 1):
        if abs(cand) > max_shift_samples:
            continue
        rms = _residual_rms(cand)
        if rms < best_rms:
            best_rms   = rms
            best_shift = cand

    best_lag = best_shift

    # ── Apply final shift ─────────────────────────────────────────────────
    if best_lag >= 0:
        ref_out = ref[best_lag:]
        dut_out = dut
    else:
        ref_out = ref
        dut_out = dut[-best_lag:]

    n = min(len(ref_out), len(dut_out))
    return ref_out[:n], dut_out[:n], int(best_lag)


def match_channels(ref: np.ndarray, dut: np.ndarray,
                   ) -> tuple[np.ndarray, np.ndarray]:
    """
    Ensure ref and dut have the same channel count.

    When one is stereo and the other is mono, we DOWN-mix the stereo one
    to mono by taking the LEFT channel only.  This avoids the -3 dB
    constant-power-panning artefact that DAWs introduce when a mono clip
    is panned to centre on a stereo bus.

    If both are multichannel with the same count, return unchanged.
    """
    ref_ch = ref.shape[1]
    dut_ch = dut.shape[1]
    if ref_ch == dut_ch:
        return ref, dut
    # Down-mix to the minimum channel count, picking left channel(s)
    target = min(ref_ch, dut_ch)
    if ref_ch > target:
        ref = ref[:, :target]
    if dut_ch > target:
        dut = dut[:, :target]
    return ref, dut


# --------------------------------------------------------------------------- #
#  Null computation                                                             #
# --------------------------------------------------------------------------- #

def compute_null(ref: np.ndarray, dut: np.ndarray
                 ) -> tuple[np.ndarray, float, float, float, float]:
    """
    Level-match DUT to REF (by RMS), then compute difference signal.

    Level matching separates DSP-character differences from absolute-level
    differences (e.g. DAW panning law vs our mono renders).  The pre-match
    level offset is reported separately.

    Returns
    -------
    diff          : ndarray (N, channels)
    null_depth_db : float  — 20·log10(RMS_ref / RMS_diff) after matching.
    rms_ref_db    : float
    rms_diff_db   : float
    level_offset_db : float — how much DUT was louder than REF before matching
                              (positive = DUT was louder)
    """
    ref64 = ref.astype(np.float64)
    dut64 = dut.astype(np.float64)

    eps = 1e-15
    rms_ref = np.sqrt(np.mean(ref64 ** 2))
    rms_dut = np.sqrt(np.mean(dut64 ** 2))

    level_offset_db = 20.0 * np.log10(max(rms_dut, eps) / max(rms_ref, eps))

    # Scale DUT so its RMS matches REF
    if rms_dut > eps:
        dut64 = dut64 * (rms_ref / rms_dut)

    diff = ref64 - dut64

    rms_diff = np.sqrt(np.mean(diff ** 2))

    rms_ref_db  = 20.0 * np.log10(max(rms_ref,  eps))
    rms_diff_db = 20.0 * np.log10(max(rms_diff, eps))
    null_depth_db = rms_ref_db - rms_diff_db

    return diff.astype(np.float32), null_depth_db, rms_ref_db, rms_diff_db, level_offset_db


def peak_dbfs(data: np.ndarray) -> float:
    peak = np.max(np.abs(data.astype(np.float64)))
    return 20.0 * np.log10(max(peak, 1e-15))


# --------------------------------------------------------------------------- #
#  Plots                                                                        #
# --------------------------------------------------------------------------- #

_pdf_figures: list = []


def save_and_register(fig: "plt.Figure", path: Path) -> None:
    fig.savefig(str(path), dpi=150, bbox_inches="tight")
    _pdf_figures.append(path)
    plt.close(fig)


def plot_waveform_comparison(ref: np.ndarray, dut: np.ndarray,
                              diff: np.ndarray, sr: int,
                              out_dir: Path, prefix: str,
                              title: str) -> None:
    """Plot ref, DUT, and null on one figure."""
    if not HAS_MPL:
        return
    t = np.arange(len(ref)) / sr

    fig, axes = plt.subplots(3, 1, figsize=(12, 8), sharex=True)
    fig.suptitle(f"{title} — Waveform comparison")

    def _mono(x: np.ndarray) -> np.ndarray:
        return x.mean(axis=1) if x.ndim > 1 else x

    axes[0].plot(t, _mono(ref),  lw=0.3, color="steelblue")
    axes[0].set_ylabel("Reference")
    axes[0].set_ylim(-1.1, 1.1)

    axes[1].plot(t, _mono(dut),  lw=0.3, color="darkorange")
    axes[1].set_ylabel("DUT")
    axes[1].set_ylim(-1.1, 1.1)

    axes[2].plot(t, _mono(diff), lw=0.3, color="crimson")
    axes[2].set_ylabel("Null (A − B)")
    axes[2].set_xlabel("Time (s)")

    plt.tight_layout()
    save_and_register(fig, out_dir / f"{prefix}_waveforms.png")


def plot_null_spectrum(diff: np.ndarray, sr: int,
                       ref: np.ndarray,
                       out_dir: Path, prefix: str,
                       title: str) -> None:
    """
    Plot magnitude spectrum of null vs reference (both averaged over channels).
    Uses Welch PSD so even long files are handled quickly.
    """
    if not HAS_MPL or not HAS_SCIPY:
        return
    from scipy.signal import welch

    def _mono(x: np.ndarray) -> np.ndarray:
        return x.mean(axis=1) if x.ndim > 1 else x

    nperseg = min(4096, len(diff))
    f_ref,  p_ref  = welch(_mono(ref).astype(np.float64),  sr, nperseg=nperseg)
    f_diff, p_diff = welch(_mono(diff).astype(np.float64), sr, nperseg=nperseg)

    eps = 1e-20
    fig, ax = plt.subplots(figsize=(10, 5))
    ax.semilogx(f_ref[1:],  10 * np.log10(p_ref[1:]  + eps),
                lw=1.0, color="steelblue", label="Reference")
    ax.semilogx(f_diff[1:], 10 * np.log10(p_diff[1:] + eps),
                lw=1.0, color="crimson",    label="Null / Difference")
    ax.set_xlim(20, sr / 2)
    ax.set_xlabel("Frequency (Hz)")
    ax.set_ylabel("Power (dB/Hz, relative)")
    ax.set_title(f"{title} — Null spectrum vs Reference")
    ax.legend()
    ax.grid(which="both", alpha=0.3)
    ax.set_ylim(-220, 20)

    plt.tight_layout()
    save_and_register(fig, out_dir / f"{prefix}_spectrum.png")


def plot_null_spectrogram(diff: np.ndarray, sr: int,
                          out_dir: Path, prefix: str,
                          title: str) -> None:
    """Spectrogram of the null signal — reveals *where* (time+freq) differences live."""
    if not HAS_MPL or not HAS_SCIPY:
        return

    def _mono(x: np.ndarray) -> np.ndarray:
        return x.mean(axis=1) if x.ndim > 1 else x

    mono = _mono(diff).astype(np.float64)
    nperseg = min(2048, len(mono))
    f, t, Sxx = scipy_spectrogram(mono, sr, nperseg=nperseg,
                                   noverlap=nperseg * 3 // 4)

    eps = 1e-20
    Sxx_db = 10 * np.log10(Sxx + eps)

    fig, ax = plt.subplots(figsize=(12, 5))
    pcm = ax.pcolormesh(t, f, Sxx_db, shading="gouraud",
                         cmap="inferno", vmin=-160, vmax=0)
    ax.set_yscale("log")
    ax.set_ylim(20, sr / 2)
    ax.set_xlabel("Time (s)")
    ax.set_ylabel("Frequency (Hz)")
    ax.set_title(f"{title} — Null spectrogram")
    fig.colorbar(pcm, ax=ax, label="dB")

    plt.tight_layout()
    save_and_register(fig, out_dir / f"{prefix}_spectrogram.png")


def write_pdf_report(out_dir: Path, prefix: str, title: str) -> None:
    if not HAS_MPL or not _pdf_figures:
        return
    pdf_path = out_dir / f"{prefix}_report.pdf"
    with PdfPages(str(pdf_path)) as pdf:
        for png_path in _pdf_figures:
            if not png_path.exists():
                continue
            img = plt.imread(str(png_path))
            fig, ax = plt.subplots(figsize=(11.69, 8.27))
            ax.imshow(img)
            ax.axis("off")
            pdf.savefig(fig, bbox_inches="tight")
            plt.close(fig)
    print(f"PDF report -> {pdf_path}")


# --------------------------------------------------------------------------- #
#  Text / CSV report                                                            #
# --------------------------------------------------------------------------- #

def write_text_report(out_dir: Path, prefix: str,
                      title: str,
                      ref_path: str, dut_path: str,
                      shift_samples: int, sr: int,
                      null_depth_db: float,
                      rms_ref_db: float, rms_diff_db: float,
                      peak_ref_db: float, peak_diff_db: float,
                      level_offset_db: float,
                      pass_threshold_db: float) -> None:
    md_path  = out_dir / f"{prefix}_report.md"
    csv_path = out_dir / f"{prefix}_report.csv"

    passed = null_depth_db >= pass_threshold_db
    status = "PASS ✅" if passed else "FAIL ⚠"
    shift_ms = shift_samples / sr * 1000.0

    # ── Markdown ────────────────────────────────────────────────────────────
    with open(md_path, "w", encoding="utf-8") as f:
        f.write(f"# Null Test Report — {title}\n\n")
        f.write(f"**Generated**: {_timestamp()}\n\n")
        f.write("## Files\n\n")
        f.write(f"| | Path |\n|--|--|\n")
        f.write(f"| Reference | `{ref_path}` |\n")
        f.write(f"| DUT       | `{dut_path}` |\n\n")
        f.write("## Alignment\n\n")
        f.write(f"| Metric | Value |\n|--------|-------|\n")
        f.write(f"| Shift | {shift_samples:+d} samples ({shift_ms:+.2f} ms) |\n")
        f.write(f"  *Positive = Reference leads DUT (DUT has shorter latency)*\n\n")
        f.write("## Level Matching\n\n")
        f.write(f"DUT was **{level_offset_db:+.2f} dB** louder than Reference before matching.\n")
        f.write("Both signals were normalised to the same RMS before computing the null.\n")
        f.write("This isolates processing-character differences from absolute-level differences\n")
        f.write("(e.g. DAW stereo panning law vs our mono CLI renderer).\n\n")
        f.write("## Null Metrics\n\n")
        f.write(f"| Metric | Value |\n|--------|-------|\n")
        f.write(f"| Reference RMS | {rms_ref_db:.2f} dBFS |\n")
        f.write(f"| Reference peak | {peak_ref_db:.2f} dBFS |\n")
        f.write(f"| Null RMS       | {rms_diff_db:.2f} dBFS |\n")
        f.write(f"| Null peak      | {peak_diff_db:.2f} dBFS |\n")
        f.write(f"| **Null depth** | **{null_depth_db:.1f} dB** |\n")
        f.write(f"| Pass threshold | {pass_threshold_db:.0f} dB |\n")
        f.write(f"| Result         | **{status}** |\n\n")
        f.write("## Interpretation\n\n")
        f.write(
            "A null depth ≥ 60 dB indicates the two renders are effectively identical "
            "at the audible level.  A round-trip (limiter → limiter with same settings) "
            "should reach −150 dB (float32 noise floor).  "
            "Differences at −20 to −40 dB are audible; "
            "differences at −60 dB+ are not.\n\n"
            "**This tool is NOT a compliance test.** "
            "Our limiter is expected to differ from commercial references "
            "in character.  Use the null depth to quantify *how much* it differs "
            "and *where* (see spectrogram).\n"
        )

    # ── CSV ─────────────────────────────────────────────────────────────────
    with open(csv_path, "w", encoding="utf-8") as f:
        f.write("metric,value,unit,status\n")
        result_str = "PASS" if passed else "FAIL"
        f.write(f"shift_samples,{shift_samples},samples,\n")
        f.write(f"shift_ms,{shift_ms:.3f},ms,\n")
        f.write(f"level_offset_db,{level_offset_db:.3f},dB,\n")
        f.write(f"rms_ref_db,{rms_ref_db:.3f},dBFS,\n")
        f.write(f"peak_ref_db,{peak_ref_db:.3f},dBFS,\n")
        f.write(f"rms_null_db,{rms_diff_db:.3f},dBFS,\n")
        f.write(f"peak_null_db,{peak_diff_db:.3f},dBFS,\n")
        f.write(f"null_depth_db,{null_depth_db:.3f},dB,{result_str}\n")

    print(f"Markdown -> {md_path}")
    print(f"CSV      -> {csv_path}")


def _timestamp() -> str:
    import datetime
    return datetime.datetime.now(datetime.timezone.utc).strftime(
        "%Y-%m-%d %H:%M UTC"
    )


# --------------------------------------------------------------------------- #
#  CLI                                                                          #
# --------------------------------------------------------------------------- #

def parse_args(argv: list[str]) -> argparse.Namespace:
    p = argparse.ArgumentParser(
        description=__doc__,
        formatter_class=argparse.RawDescriptionHelpFormatter,
    )
    p.add_argument("--ref",          required=True,
                   help="Reference WAV (e.g. Pro-L 2 output)")
    p.add_argument("--dut",          required=True,
                   help="DUT WAV (our limiter output)")
    p.add_argument("--out-dir",      default="docs/null_tests",
                   help="Output directory for reports and plots (default: docs/null_tests)")
    p.add_argument("--prefix",       default="null",
                   help="Filename prefix for all output files (default: null)")
    p.add_argument("--title",        default="Null test",
                   help="Human-readable title for report headers")
    p.add_argument("--max-shift-ms", type=float, default=50.0,
                   help="Search window for alignment (ms, default 50)")
    p.add_argument("--pass-db",      type=float, default=60.0,
                   help="Null depth that constitutes a PASS (dB, default 60)")
    p.add_argument("--save-null",    action="store_true",
                   help="Write null signal as WAV for auditioning")
    p.add_argument("--pdf",          action="store_true",
                   help="Collect all plots into a single PDF report")
    return p.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(sys.argv[1:] if argv is None else argv)

    out_dir = Path(args.out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)

    # ── Load ────────────────────────────────────────────────────────────────
    print(f"Loading reference: {args.ref}")
    ref_data, ref_sr = read_wav(args.ref)
    print(f"  {len(ref_data)} samples × {ref_data.shape[1]} ch @ {ref_sr} Hz")

    print(f"Loading DUT:       {args.dut}")
    dut_data, dut_sr = read_wav(args.dut)
    print(f"  {len(dut_data)} samples × {dut_data.shape[1]} ch @ {dut_sr} Hz")

    if ref_sr != dut_sr:
        print(f"Error: sample rates differ ({ref_sr} vs {dut_sr}). "
              "Resample to match before running null test.", file=sys.stderr)
        return 2

    # Mix to same channel count — DOWN-mix the multichannel file to mono
    # (takes left channel) instead of up-tiling the mono file to stereo.
    # This avoids the -3 dB constant-power-panning artefact of DAW exports.
    ref_data, dut_data = match_channels(ref_data, dut_data)
    if ref_data.shape[1] != dut_data.shape[1]:
        # Fallback: equalise by tiling (should not normally be reached)
        ch = max(ref_data.shape[1], dut_data.shape[1])
        if ref_data.shape[1] < ch:
            ref_data = np.tile(ref_data, (1, ch))
        if dut_data.shape[1] < ch:
            dut_data = np.tile(dut_data, (1, ch))

    # ── Align ───────────────────────────────────────────────────────────────
    max_shift = int(args.max_shift_ms * ref_sr / 1000.0)
    print(f"Aligning (search window ±{args.max_shift_ms} ms = ±{max_shift} samples)…")
    ref_al, dut_al, shift = align(ref_data, dut_data, max_shift)
    print(f"  Shift: {shift:+d} samples ({shift / ref_sr * 1000:+.2f} ms)")
    print(f"  Aligned length: {len(ref_al)} samples "
          f"({len(ref_al) / ref_sr:.2f} s)")

    # ── Null ────────────────────────────────────────────────────────────────
    print("Computing null…")
    diff, null_depth, rms_ref_db, rms_diff_db, level_offset = compute_null(ref_al, dut_al)
    pk_ref  = peak_dbfs(ref_al)
    pk_diff = peak_dbfs(diff)
    print(f"  Level offset  : {level_offset:+.2f} dB  (DUT was louder by this amount before matching)")
    print(f"  Reference RMS : {rms_ref_db:.2f} dBFS")
    print(f"  Null RMS      : {rms_diff_db:.2f} dBFS")
    print(f"  Null peak     : {pk_diff:.2f} dBFS")
    print(f"  Null depth    : {null_depth:.1f} dB  "
          f"({'PASS' if null_depth >= args.pass_db else 'FAIL'})")

    # ── Optional null WAV ───────────────────────────────────────────────────
    if args.save_null:
        null_wav = out_dir / f"{args.prefix}_null.wav"
        write_wav(str(null_wav), diff, ref_sr)
        print(f"  Null WAV -> {null_wav}")

    # ── Plots ───────────────────────────────────────────────────────────────
    if HAS_MPL:
        print("Generating plots…")
        plot_waveform_comparison(ref_al, dut_al, diff, ref_sr,
                                  out_dir, args.prefix, args.title)
        plot_null_spectrum(diff, ref_sr, ref_al,
                           out_dir, args.prefix, args.title)
        plot_null_spectrogram(diff, ref_sr,
                               out_dir, args.prefix, args.title)
        if args.pdf:
            write_pdf_report(out_dir, args.prefix, args.title)

    # ── Text / CSV ──────────────────────────────────────────────────────────
    write_text_report(
        out_dir, args.prefix, args.title,
        args.ref, args.dut, shift, ref_sr,
        null_depth, rms_ref_db, rms_diff_db, pk_ref, pk_diff,
        level_offset,
        args.pass_db,
    )

    return 0 if null_depth >= args.pass_db else 1


if __name__ == "__main__":
    sys.exit(main())
