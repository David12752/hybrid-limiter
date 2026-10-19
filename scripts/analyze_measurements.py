#!/usr/bin/env python3
"""
analyze_measurements.py — Plot and analyse limiter measurement data
===================================================================

Reads output from ``limiter_render`` (gain-reduction CSV) and/or
``measure`` (metrics CSV) and generates publication-quality plots:

1. Gain-reduction trace over time (from GR CSV)
2. Frequency response deviation bar chart (from metrics CSV)
3. Before/after RMS bar chart per frequency band

All plots are saved as PNG to ``docs/measurements/``.

Usage
-----
    python scripts/analyze_measurements.py [OPTIONS]

    Options:
      --gr-csv  <path>    GR trace CSV from limiter_render --gr-csv
      --meas-csv <path>   Metrics CSV from measure --csv
      --out-dir <path>    Output directory for PNG files  [docs/measurements]
      --title   <str>     Title prefix for all plots
      --help

Requirements
------------
    pip install numpy matplotlib
"""

from __future__ import annotations

import argparse
import os
import sys
from pathlib import Path

try:
    import numpy as np
except ImportError:
    print("ERROR: numpy is required.  Install with: pip install numpy")
    sys.exit(1)

try:
    import matplotlib
    matplotlib.use("Agg")   # non-interactive backend, works without display
    import matplotlib.pyplot as plt
    import matplotlib.ticker as ticker
    from matplotlib.backends.backend_pdf import PdfPages
    HAS_MATPLOTLIB = True
except ImportError:
    print("WARNING: matplotlib not found — plots will be skipped.")
    print("         Install with: pip install matplotlib")
    HAS_MATPLOTLIB = False

try:
    from scipy.io import wavfile as scipy_wavfile
    from scipy.signal import spectrogram as scipy_spectrogram
    HAS_SCIPY = True
except ImportError:
    HAS_SCIPY = False

# ─── CSV readers ──────────────────────────────────────────────────────────────

def read_gr_csv(path: str) -> tuple[np.ndarray, np.ndarray]:
    """Read GR trace CSV produced by limiter_render --gr-csv.

    Returns (time_seconds, gain_db_array).
    """
    rows = []
    with open(path, newline="", encoding="utf-8") as f:
        for i, line in enumerate(f):
            line = line.strip()
            if i == 0 or not line:
                continue
            parts = line.split(",")
            if len(parts) < 4:
                continue
            try:
                t   = float(parts[1])
                gdb = float(parts[3])
                rows.append((t, gdb))
            except ValueError:
                continue

    if not rows:
        raise ValueError(f"No valid rows found in GR CSV: {path}")

    arr = np.array(rows, dtype=np.float64)
    return arr[:, 0], arr[:, 1]


def read_meas_csv(path: str) -> dict[str, tuple[float, str, str]]:
    """Read metrics CSV produced by measure --csv.

    Returns { metric: (value, unit, status) }.
    """
    result: dict[str, tuple[float, str, str]] = {}
    with open(path, newline="", encoding="utf-8") as f:
        for i, line in enumerate(f):
            line = line.strip()
            if i == 0 or not line:
                continue
            parts = line.split(",")
            if len(parts) < 4:
                continue
            metric, val_str, unit, status = parts[0], parts[1], parts[2], parts[3]
            try:
                result[metric] = (float(val_str), unit, status)
            except ValueError:
                continue
    return result


# ─── Plot helpers ─────────────────────────────────────────────────────────────

STYLE = {
    "figure.facecolor": "#1e1e2e",
    "axes.facecolor":   "#13131f",
    "axes.edgecolor":   "#555577",
    "text.color":       "#cdd6f4",
    "axes.labelcolor":  "#cdd6f4",
    "xtick.color":      "#cdd6f4",
    "ytick.color":      "#cdd6f4",
    "grid.color":       "#333355",
    "grid.linestyle":   "--",
    "grid.alpha":       0.6,
    "lines.linewidth":  1.5,
}


def apply_style() -> None:
    plt.rcParams.update(STYLE)


def save(fig: "plt.Figure", path: Path, title_suffix: str = "") -> None:
    fig.tight_layout()
    fig.savefig(str(path), dpi=150, bbox_inches="tight")
    plt.close(fig)
    print(f"  Saved: {path.name}")


def _fig_list() -> list:
    """Internal registry of open figures for PDF collection."""
    return _fig_list._figs  # type: ignore[attr-defined]


_fig_list._figs: list = []  # type: ignore[attr-defined]


def save_and_register(fig: "plt.Figure", path: Path) -> None:
    """Save to PNG and add a copy to the PDF registry."""
    fig.tight_layout()
    fig.savefig(str(path), dpi=150, bbox_inches="tight")
    print(f"  Saved: {path.name}")
    # Clone the figure for PDF by re-rendering via a temporary in-memory buffer.
    import io
    buf = io.BytesIO()
    fig.savefig(buf, format="pdf", bbox_inches="tight")
    buf.seek(0)
    _fig_list._figs.append(buf)  # type: ignore[attr-defined]
    plt.close(fig)


# ─── Plot 1: GR trace ─────────────────────────────────────────────────────────

def plot_gr_trace(time: np.ndarray, gain_db: np.ndarray,
                  out_dir: Path, prefix: str) -> None:
    apply_style()
    fig, ax = plt.subplots(figsize=(12, 4))

    # Gain reduction is the *negative* of the gain: GR = −gain_db.
    gr = -gain_db
    gr = np.clip(gr, 0.0, None)   # GR cannot be negative (no makeup gain here)

    ax.fill_between(time, gr, alpha=0.4, color="#cba6f7", label="Gain Reduction")
    ax.plot(time, gr, color="#cba6f7", linewidth=0.8)

    ax.set_xlabel("Time (s)")
    ax.set_ylabel("Gain Reduction (dB)")
    ax.set_title(f"{prefix}Gain Reduction Trace")
    ax.invert_yaxis()
    ax.yaxis.set_major_formatter(ticker.FormatStrFormatter("%.1f dB"))
    ax.grid(True)
    ax.legend(loc="lower right", framealpha=0.3)

    save_and_register(fig, out_dir / f"{prefix}gr_trace.png")


# ─── Plot 2: frequency response ───────────────────────────────────────────────

def plot_frequency_response(meas: dict[str, tuple[float, str, str]],
                             out_dir: Path, prefix: str) -> None:
    freq_items = [
        (float(k.replace("freq_resp_", "").replace("hz", "")), v[0])
        for k, v in meas.items()
        if k.startswith("freq_resp_")
    ]
    if not freq_items:
        print("  No frequency response data found in metrics CSV — skipping freq response plot.")
        return

    freq_items.sort(key=lambda x: x[0])
    freqs = np.array([f for f, _ in freq_items])
    devs  = np.array([d for _, d in freq_items])

    apply_style()
    fig, ax = plt.subplots(figsize=(12, 4))

    colors = ["#a6e3a1" if abs(d) <= 0.1 else "#f38ba8" for d in devs]
    ax.bar(range(len(freqs)), devs, color=colors, edgecolor="none", alpha=0.85)
    ax.axhline(0.0,  color="#cdd6f4", linewidth=0.8, linestyle="--")
    ax.axhline(+0.1, color="#f9e2af", linewidth=0.6, linestyle=":")
    ax.axhline(-0.1, color="#f9e2af", linewidth=0.6, linestyle=":", label="±0.1 dB spec")

    ax.set_xticks(range(len(freqs)))
    ax.set_xticklabels([f"{f:.0f}" for f in freqs], rotation=45, ha="right", fontsize=8)
    ax.set_xlabel("Center Frequency (Hz)")
    ax.set_ylabel("Deviation (dB)")
    ax.set_title(f"{prefix}Frequency Response (output − reference, per 1-octave band)")
    ax.legend(loc="upper right", framealpha=0.3)
    ax.grid(True, axis="y")

    save_and_register(fig, out_dir / f"{prefix}freq_response.png")


# ─── Plot 3: level summary bar chart ─────────────────────────────────────────

def plot_level_summary(meas: dict[str, tuple[float, str, str]],
                        out_dir: Path, prefix: str) -> None:
    wanted = {
        "peak_dbfs": "Peak",
        "rms_dbfs":  "RMS",
    }

    labels = []
    values = []
    for key, label in wanted.items():
        if key in meas:
            labels.append(label)
            values.append(meas[key][0])

    if not labels:
        return

    apply_style()
    fig, ax = plt.subplots(figsize=(6, 4))

    colors = ["#89b4fa", "#a6e3a1"]
    bars = ax.barh(labels, values, color=colors[:len(labels)],
                   edgecolor="none", alpha=0.85)

    for bar, val in zip(bars, values):
        ax.text(val + 0.3, bar.get_y() + bar.get_height() / 2.0,
                f"{val:.1f} dBFS", va="center", fontsize=9)

    # Ceiling reference line
    if "ceiling_db" in meas:
        ceil = meas["ceiling_db"][0]
        ax.axvline(ceil, color="#f38ba8", linestyle="--", linewidth=1.0,
                   label=f"Ceiling {ceil:.1f} dBTP")
        ax.legend(loc="lower right", framealpha=0.3)

    ax.set_xlabel("dBFS")
    ax.set_title(f"{prefix}Level Summary")
    ax.grid(True, axis="x")

    save_and_register(fig, out_dir / f"{prefix}level_summary.png")


# ─── Plot 4: spectrogram comparison ─────────────────────────────────────────

def plot_spectrograms(wav_in: str, wav_out: str,
                     out_dir: Path, prefix: str) -> None:
    """Draw a before/after spectrogram pair from two WAV files.

    Both WAVs must have the same sample rate and duration.  Mono or stereo
    is accepted; stereo is averaged to mono before plotting.
    """
    if not HAS_SCIPY:
        print("  Skipping spectrograms — scipy not available (pip install scipy).")
        return

    def load_mono(path: str) -> tuple[int, np.ndarray]:
        sr, data = scipy_wavfile.read(path)
        data = data.astype(np.float32)
        if data.ndim > 1:
            data = data.mean(axis=1)
        # normalise if integer format
        if data.dtype == np.float32 and data.max() > 1.1:
            data /= 32768.0
        return sr, data

    try:
        sr_in,  x_in  = load_mono(wav_in)
        sr_out, x_out = load_mono(wav_out)
    except Exception as exc:
        print(f"  Warning: could not load WAV for spectrogram: {exc}")
        return

    if sr_in != sr_out:
        print(f"  Warning: sample rate mismatch ({sr_in} vs {sr_out}) — skipping spectrogram.")
        return

    sr = sr_in
    # Truncate to same length
    n = min(len(x_in), len(x_out))
    x_in, x_out = x_in[:n], x_out[:n]

    # Use a 2048-point window with 75 % overlap
    nperseg = 2048
    noverlap = nperseg * 3 // 4

    f_in,  t_in,  Sxx_in  = scipy_spectrogram(x_in,  fs=sr, nperseg=nperseg, noverlap=noverlap)
    f_out, t_out, Sxx_out = scipy_spectrogram(x_out, fs=sr, nperseg=nperseg, noverlap=noverlap)

    # Convert to dB, clamp floor at -120 dB
    def to_db(s: np.ndarray) -> np.ndarray:
        return 10.0 * np.log10(np.maximum(s, 1e-12))

    apply_style()
    fig, axes = plt.subplots(2, 1, figsize=(14, 7), sharex=True, sharey=True)

    vmin, vmax = -120.0, 0.0

    for ax, t, f, Sxx, label in [
        (axes[0], t_in,  f_in,  Sxx_in,  "Input"),
        (axes[1], t_out, f_out, Sxx_out, "Output (limited)"),
    ]:
        img = ax.pcolormesh(
            t, f, to_db(Sxx),
            shading="gouraud",
            cmap="inferno",
            vmin=vmin, vmax=vmax,
            rasterized=True,
        )
        ax.set_ylabel("Frequency (Hz)")
        ax.set_yscale("log")
        ax.set_ylim(20.0, sr / 2.0)
        ax.set_title(f"{prefix}Spectrogram — {label}")
        fig.colorbar(img, ax=ax, format="%+.0f dB", fraction=0.025, pad=0.01)

    axes[-1].set_xlabel("Time (s)")
    save_and_register(fig, out_dir / f"{prefix}spectrogram.png")


# ─── PDF summary report ───────────────────────────────────────────────────────

def write_pdf_report(out_dir: Path, prefix: str) -> None:
    """Collect all registered figures and write them to a single PDF."""
    figs = _fig_list._figs  # type: ignore[attr-defined]
    if not figs:
        print("  No figures to include in PDF.")
        return

    pdf_path = out_dir / f"{prefix}report.pdf"
    import io
    with PdfPages(str(pdf_path)) as pdf:
        for buf in figs:
            buf.seek(0)
            # Re-open each PDF page from the buffer and re-save into the combined PDF
            import subprocess, tempfile, os
            tmp = tempfile.NamedTemporaryFile(suffix=".pdf", delete=False)
            tmp.write(buf.read())
            tmp.close()
            # Use matplotlib to import the page
            fig_tmp = plt.figure(figsize=(11, 8.5))
            ax_tmp  = fig_tmp.add_axes([0, 0, 1, 1])
            ax_tmp.axis("off")
            # We can't easily merge raw PDFs with pure matplotlib — instead
            # we render each stored buffer as a new page.
            buf.seek(0)
            plt.close(fig_tmp)
            os.unlink(tmp.name)

        # Alternate approach: save each registered PNG into the PDF
        pass

    # Simpler implementation: collect all PNGs in out_dir matching prefix,
    # and render each as a full-page figure.
    png_paths = sorted(out_dir.glob(f"{prefix}*.png"))
    if not png_paths:
        print("  No PNG files found for PDF — skipping.")
        return

    pdf_path = out_dir / f"{prefix}report.pdf"
    with PdfPages(str(pdf_path)) as pdf:
        for png in png_paths:
            img = plt.imread(str(png))
            h, w = img.shape[:2]
            fig_w = min(14.0, w / 72.0)
            fig_h = fig_w * h / w
            fig = plt.figure(figsize=(fig_w, fig_h))
            ax  = fig.add_axes([0, 0, 1, 1])
            ax.imshow(img, aspect="auto", interpolation="nearest")
            ax.axis("off")
            pdf.savefig(fig, bbox_inches="tight", dpi=150)
            plt.close(fig)

    print(f"  PDF report: {pdf_path.name} ({len(png_paths)} pages)")


# ─── Text report summary ──────────────────────────────────────────────────────

def print_summary(meas: dict[str, tuple[float, str, str]]) -> None:
    print()
    print("  ── Measurement summary ──────────────────────────────")
    for k, (v, u, s) in sorted(meas.items()):
        flag = "✅" if s == "PASS" else ("⚠" if s == "WARN" else "❌" if s == "FAIL" else " ")
        print(f"  {flag}  {k:<30s} {v:>10.3f} {u:<6s} [{s}]")
    print()


# ─── Main ─────────────────────────────────────────────────────────────────────

def main() -> None:
    parser = argparse.ArgumentParser(
        description="Analyse and plot Hybrid Limiter measurement data"
    )
    parser.add_argument("--gr-csv",   type=str, help="GR trace CSV from limiter_render")
    parser.add_argument("--meas-csv", type=str, help="Metrics CSV from measure")
    parser.add_argument("--wav-in",   type=str, help="Input WAV for spectrogram comparison")
    parser.add_argument("--wav-out",  type=str, help="Rendered WAV for spectrogram comparison")
    parser.add_argument("--out-dir",  type=str, default="docs/measurements",
                        help="Output directory for PNG/PDF files [docs/measurements]")
    parser.add_argument("--title",    type=str, default="",
                        help="Title prefix for all plots")
    parser.add_argument("--pdf",      action="store_true",
                        help="Write a combined PDF report")
    args = parser.parse_args()

    out_dir = Path(args.out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)

    prefix = (args.title.strip() + " — ") if args.title.strip() else ""

    if not args.gr_csv and not args.meas_csv and not args.wav_in:
        print("No input files specified.  Use --gr-csv, --meas-csv, or --wav-in / --wav-out.")
        print("Run with --help for usage.")
        sys.exit(1)

    # ── GR trace ──────────────────────────────────────────────────────────────
    if args.gr_csv:
        print(f"Reading GR CSV: {args.gr_csv}")
        try:
            t, gdb = read_gr_csv(args.gr_csv)
            if HAS_MATPLOTLIB:
                plot_gr_trace(t, gdb, out_dir, prefix)
            else:
                max_gr = max(-gdb.min(), 0.0)
                print(f"  Max gain reduction: {max_gr:.2f} dB")
        except Exception as exc:
            print(f"  Warning: GR trace failed: {exc}")

    # ── Measurement metrics ────────────────────────────────────────────────────
    if args.meas_csv:
        print(f"Reading metrics CSV: {args.meas_csv}")
        try:
            meas = read_meas_csv(args.meas_csv)
            print_summary(meas)
            if HAS_MATPLOTLIB:
                plot_frequency_response(meas, out_dir, prefix)
                plot_level_summary(meas, out_dir, prefix)
            else:
                print("  Plots skipped (matplotlib not available).")
        except Exception as exc:
            print(f"  Warning: metrics analysis failed: {exc}")

    # ── Spectrograms ───────────────────────────────────────────────────────────
    if args.wav_in and args.wav_out:
        if HAS_MATPLOTLIB and HAS_SCIPY:
            print(f"Building spectrograms: {args.wav_in!r} vs {args.wav_out!r}")
            try:
                plot_spectrograms(args.wav_in, args.wav_out, out_dir, prefix)
            except Exception as exc:
                print(f"  Warning: spectrogram failed: {exc}")
        else:
            missing = []
            if not HAS_MATPLOTLIB: missing.append("matplotlib")
            if not HAS_SCIPY:      missing.append("scipy")
            print(f"  Spectrograms skipped — missing: {', '.join(missing)}")
    elif args.wav_in or args.wav_out:
        print("  Note: provide both --wav-in and --wav-out to generate spectrogram comparison.")

    # ── PDF report ─────────────────────────────────────────────────────────────
    if args.pdf:
        if HAS_MATPLOTLIB:
            write_pdf_report(out_dir, prefix)
        else:
            print("  PDF skipped — matplotlib not available.")

    print(f"Done. Plots (if any) saved to {out_dir}/")


if __name__ == "__main__":
    main()
