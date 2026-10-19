#!/usr/bin/env python3
"""
run_null_tests.py — Batch null-test runner for Phase 4 comparison.

Each limiter has its own sub-directory under docs/reference_renders/:

    docs/reference_renders/
        hl/          ← hybrid-limiter renders (auto-generated)
        prol2/       ← FabFilter Pro-L 2
        oxford/      ← Sonnox Oxford Limiter v2
        elephant/    ← Voxengo Elephant

WAV files inside each folder are named by test ID only: T1_sine.wav, etc.
The script pairs every non-hl folder against hl/ for the same test IDs.

Usage
-----
    python scripts/run_null_tests.py [--out-dir docs/null_tests] [--pdf] [--save-null]

Results are collected in docs/null_tests/comparison_summary.csv.
"""

from __future__ import annotations

import argparse
import csv
import sys
from pathlib import Path

_SCRIPT_DIR = Path(__file__).parent
_ROOT       = _SCRIPT_DIR.parent
_NULL_TEST  = _SCRIPT_DIR / "null_test.py"

# Friendly names for the summary table
_LIMITER_NAMES = {
    "hl":        "hybrid-limiter",
    "prol2":     "FabFilter Pro-L 2",
    "oxford":    "Sonnox Oxford Limiter v2",
    "elephant":  "Voxengo Elephant",
    "ozone":     "iZotope Ozone Maximizer",
    "limitless": "DMG Limitless",
}


def parse_args() -> argparse.Namespace:
    p = argparse.ArgumentParser(description=__doc__,
                                formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--renders-dir", default="docs/reference_renders",
                   help="Root directory containing per-limiter sub-folders")
    p.add_argument("--out-dir",     default="docs/null_tests",
                   help="Output directory for null test results")
    p.add_argument("--max-shift-ms", type=float, default=50.0)
    p.add_argument("--pass-db",      type=float, default=60.0)
    # Tests whose source corpus has long pre-silence need a wider alignment window.
    # Map from test_id prefix → override max-shift-ms.
    # T4_onset: corpus file has 500 ms of silence before the onset, but Cubase
    # exports from the onset onwards; the mismatch is ~495 ms.
    p.add_argument("--max-shift-overrides", default="T4_onset:600",
                   help="Comma-separated test_id:ms overrides, e.g. T4_onset:600")
    p.add_argument("--pdf",          action="store_true")
    p.add_argument("--save-null",    action="store_true")
    return p.parse_args()


def discover_renders(renders_dir: Path) -> dict[str, dict[str, Path]]:
    """
    Scan sub-directories of renders_dir.  Each sub-dir is a limiter slug.
    WAV files inside are named by test ID: T1_sine.wav, T2_sweep.wav, etc.

    Returns {test_id: {limiter_slug: path}}.
    """
    result: dict[str, dict[str, Path]] = {}
    for subdir in sorted(renders_dir.iterdir()):
        if not subdir.is_dir():
            continue
        limiter = subdir.name.lower()
        for wav in sorted(subdir.glob("*.wav")):
            test_id = wav.stem          # e.g. "T1_sine"
            result.setdefault(test_id, {})[limiter] = wav
    return result


def run_null_test(ref: Path, dut: Path,
                  out_dir: Path, prefix: str,
                  title: str, args: argparse.Namespace) -> dict | None:
    """Run null_test.py as a subprocess and return the parsed CSV row."""
    import subprocess, csv as _csv, io

    cmd = [
        sys.executable, str(_NULL_TEST),
        "--ref",          str(ref),
        "--dut",          str(dut),
        "--out-dir",      str(out_dir),
        "--prefix",       prefix,
        "--title",        title,
        "--max-shift-ms", str(args.max_shift_ms),
        "--pass-db",      str(args.pass_db),
    ]
    if args.pdf:
        cmd.append("--pdf")
    if args.save_null:
        cmd.append("--save-null")

    result = subprocess.run(cmd, capture_output=False)
    csv_path = out_dir / f"{prefix}_report.csv"
    if not csv_path.exists():
        return None

    with open(csv_path, newline="", encoding="utf-8") as fh:
        reader = _csv.DictReader(fh)
        rows = {r["metric"]: r["value"] for r in reader}

    rows["passed"] = "PASS" if result.returncode == 0 else "FAIL"
    rows["prefix"] = prefix
    return rows


def main() -> int:
    args = parse_args()
    renders_dir = _ROOT / args.renders_dir
    out_dir     = _ROOT / args.out_dir

    # Build per-test-id max-shift overrides dict.
    shift_overrides: dict[str, float] = {}
    for token in args.max_shift_overrides.split(","):
        token = token.strip()
        if not token:
            continue
        try:
            tid, ms = token.split(":", 1)
            shift_overrides[tid.strip()] = float(ms)
        except ValueError:
            print(f"Warning: ignoring malformed shift override '{token}'", file=sys.stderr)

    if not renders_dir.exists():
        print(f"Renders directory not found: {renders_dir}", file=sys.stderr)
        print("Create it and populate with reference WAV files per the comparison_protocol.md",
              file=sys.stderr)
        return 2

    renders = discover_renders(renders_dir)
    if not renders:
        print(f"No WAV files matching {{limiter}}_{{test_id}}.wav found in {renders_dir}",
              file=sys.stderr)
        return 2

    summary_rows = []
    any_fail = False

    for test_id, limiters in sorted(renders.items()):
        if "hl" not in limiters:
            print(f"[{test_id}] No hybrid-limiter render found — skipping")
            continue
        hl_path = limiters["hl"]

        for limiter, ref_path in sorted(limiters.items()):
            if limiter == "hl":
                continue
            name = _LIMITER_NAMES.get(limiter, limiter)
            prefix = f"{limiter}_{test_id.lower()}"
            limiter_out = out_dir / limiter
            limiter_out.mkdir(parents=True, exist_ok=True)
            title = f"{name} vs hybrid-limiter — {test_id}"

            print(f"\n=== {title} ===")
            # Use per-test shift override if defined, else global default.
            effective_shift_ms = shift_overrides.get(test_id, args.max_shift_ms)
            import copy
            args_for_test = copy.copy(args)
            args_for_test.max_shift_ms = effective_shift_ms
            row = run_null_test(ref_path, hl_path, limiter_out, prefix,
                                title, args_for_test)
            if row is None:
                print(f"  WARNING: no CSV output produced")
                continue

            null_db = float(row.get("null_depth_db", "0"))
            passed  = row.get("passed") == "PASS"
            if not passed:
                any_fail = True
            print(f"  Null depth: {null_db:.1f} dB  [{row['passed']}]")

            summary_rows.append({
                "competitor":   name,
                "test_id":      test_id,
                "null_depth_db": null_db,
                "shift_ms":     row.get("shift_ms", ""),
                "rms_null_db":  row.get("rms_null_db", ""),
                "peak_null_db": row.get("peak_null_db", ""),
                "passed":       row.get("passed"),
            })

    # Write summary CSV
    if summary_rows:
        summary_path = out_dir / "comparison_summary.csv"
        fieldnames = ["competitor", "test_id", "null_depth_db",
                      "shift_ms", "rms_null_db", "peak_null_db", "passed"]
        with open(summary_path, "w", newline="", encoding="utf-8") as fh:
            writer = csv.DictWriter(fh, fieldnames=fieldnames)
            writer.writeheader()
            writer.writerows(summary_rows)
        print(f"\nSummary -> {summary_path}")

    return 1 if any_fail else 0


if __name__ == "__main__":
    sys.exit(main())
