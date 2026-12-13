# Hybrid Mastering Limiter

A professional-grade, true-peak-accurate mastering limiter built in Rust using
the [nih-plug](https://github.com/robbert-vdh/nih-plug) framework.

Comparable in quality target to FabFilter Pro-L 2, iZotope Ozone Maximizer,
and DMG Limitless. Not a quick utility plugin — this is intended for commercial
mastering work.

## Status

| Phase | Description                          | Status                                          |
|-------|--------------------------------------|-------------------------------------------------|
| 0     | Project infrastructure               | ✅ Complete                                     |
| 1     | Core DSP (oversampler, detectors)    | ✅ Complete                                     |
| 2     | Full signal chain                    | ✅ Complete                                     |
| 3     | Measurement & validation             | ✅ Complete                                     |
| 4     | Reference comparison                 | 🟡 Tooling done, awaiting reference renders     |
| 5     | Human-in-the-loop tuning             | 🟡 First round done (8/15 null tests at ≥60 dB) |

Gate reports for each phase are in [`docs/phases/`](docs/phases/).

## Features (target V1)

- **Multiple character modes**: Transparent, Analog console, Tape saturation
  — all with ADAA (Antiderivative Anti-Aliasing)
- **Parallel detector bank**: Fast / Medium / Slow / Adaptive envelope followers
- **Event classifier**: Transient probability, LF dominance, spectral stress
- **Four styles**: Transparent / Punchy / Aggressive / Safe
- **Dual stereo linking**: Separate transient-link and release-link coefficients
- **True-peak detection**: ITU-R BS.1770-4 compliant, always-active 4× sidechain
- **Mastering-grade metering**: LUFS-I/S/M, LRA, TP, correlation, crest factor
- **Audition modes**: Normal / Delta / Unity Gain / Bypass (all latency-matched)
- **TPDF dither + 9th-order noise shaping** (POW-r style)
- **Polyphase FIR oversampling**: 1× to 32×, Kaiser-windowed, 120 dB stopband
- CLAP and VST3 plugin formats

## Building

### Prerequisites

- Rust 1.75+ (`rustup update stable`)
- A C compiler (MSVC on Windows, GCC/Clang on Linux/macOS)
- Python 3.9+ with `numpy` and `scipy` (for filter coefficient generation)

### One-time setup: generate filter coefficients

The FIR and biquad coefficients are computed offline and embedded in the source:

```bash
pip install numpy scipy
python scripts/generate_filters.py
```

This overwrites `src/dsp/filter_coefficients.rs` with production-quality
Kaiser-windowed FIR and psychoacoustically optimised noise shaping coefficients.

### Build the plugin

```bash
# Debug build (fast, with assert_process_allocs allocaiton checking)
cargo build

# Release build (fully optimised)
cargo build --release
```

Plugin output:
- CLAP: `target/release/hybrid_limiter.clap`  (Linux/macOS)
- VST3: `target/release/hybrid_limiter.vst3`  (all platforms, via bundler)

### Bundle as VST3 (using nih-plug's bundler)

```bash
cargo xtask bundle hybrid-limiter --release
```

### Run tests

```bash
cargo test
```

### Run benchmarks

```bash
cargo bench
# Open HTML report: target/criterion/report/index.html
```

## Project structure

```
src/
  lib.rs           — Plugin entry point, nih-plug boilerplate
  params.rs        — All parameter definitions
  dsp/
    mod.rs
    oversampler.rs      — Polyphase FIR up/down-sampler
    character.rs        — Waveshaping with ADAA
    lookahead.rs        — Audio delay + O(1) peak tracking
    true_peak.rs        — ITU-R BS.1770-4 true peak detector
    pre_emphasis.rs     — Detector-path psychoacoustic tilt filter
    detectors.rs        — Parallel envelope follower bank
    classifier.rs       — Event classifier
    gain_computer.rs    — Style-specific gain reduction curve
    stereo_link.rs      — Dual-stage stereo linking
    dither.rs           — TPDF + noise shaping
    metering.rs         — BS.1770 / EBU R128 metering
    routing.rs          — Normal / Delta / Unity Gain / Bypass
    utils.rs            — Shared math helpers
    filter_coefficients.rs — Generated FIR/biquad constants
  bin/
    limiter_render.rs   — CLI offline renderer (Phase 3)
    measure.rs          — Measurement tool (Phase 3)
tests/
  common/mod.rs         — Shared test fixtures
  integration_tests.rs  — Integration tests
benches/
  dsp_bench.rs          — Criterion benchmarks
scripts/
  generate_filters.py   — Offline coefficient generator
docs/
  phases/               — Phase completion reports
  measurements/         — Measurement plots and data
```

## Architecture

Full signal flow:

```
Input
  → [DC Removal]  — optional one-pole highpass
  → [M/S Matrix]  — optional mid/side encoding
  → [Input Gain]  — user drive control
  → [Upsampler]   — polyphase FIR, user-selected or adaptive ratio
  → [Character]   — waveshaping with ADAA (Transparent/Analog/Tape)
  → [Split]
      ├─ SIDECHAIN (≥4× always) → [Pre-Emphasis] → [Classifier] → [Detector Bank]
      └─ AUDIO PATH             → [Lookahead Buffer]
  → [Gain Computer]  — style-specific GR curve
  → [Stereo Linker]  — dual transient/release linking
  → [Gain Application]
  → [Downsampler]    — matching FIR, inverse of upsampler
  → [Ceiling Safety] — final brickwall at original sample rate
  → [Dither]         — TPDF + optional noise shaping
  → Output
```

## License

MIT (see `LICENSE`). A VST3 build links the GPLv3 VST3 bindings that NIH-plug uses, so a distributed VST3 binary falls
under GPLv3. The bundled fonts (Inter, JetBrains Mono) are under the SIL Open Font License (`assets/fonts/OFL.txt`).

## Author

David — professional mastering engineer, music educator, Israel.
