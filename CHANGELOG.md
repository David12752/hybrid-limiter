# Changelog

All notable changes to the Hybrid Mastering Limiter are documented here.
Format: [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) conventions.

---

## [Unreleased]

### Phase 3 — Measurement-Based Validation (2025-07-13)

#### Added
- **`src/bin/limiter_render.rs`** — offline WAV renderer CLI. Reads i16/i24/i32/f32
  WAV, processes through the full DSP chain, writes 32-bit float WAV. Optional
  gain-reduction trace CSV (every 128 frames).
- **`src/bin/measure.rs`** — acoustic measurement CLI. Computes peak, RMS, crest
  factor, THD+N (DFT correlation, middle-80% window), ISP accuracy vs ceiling, and
  per-octave-band frequency response. Outputs Markdown + CSV reports.
- **`scripts/generate_test_corpus.py`** — generates 9 reference WAV files in
  `tests/corpus/` (sine tones, log sweep, pink noise, impulse, square onset,
  7-tone multitone).
- **`scripts/analyze_measurements.py`** — reads GR trace and metrics CSV; produces
  GR trace, frequency response, and level summary PNG plots.
- **Phase 3 regression tests** (`tests/integration_tests.rs`): THD+N passthrough,
  ISP accuracy, freq response flatness, attack/release timing, silence pass-through.
- **`docs/phases/phase_3_report.md`** — phase gate report with measurements.
- **`docs/measurements/`** — Markdown, CSV, and PNG measurement artefacts.

#### Fixed
- `limiter_render.rs`: `CharacterRouting::Serial` was applied even when character
  mode was disabled (`char_mode = None`). `Serial` routing ignores `eff_amount`,
  causing `tanh(k=1.5)` expansion (+3 dB peak, −28 dB THD+N). Fix: bypass
  `CharacterStage::process_sample` entirely when no character mode is selected.

#### Measured
- Pass-through THD+N (1 kHz, −6 dBFS, threshold −1 dBFS): **−109.6 dB** ✅
- ISP accuracy vs −0.3 dBTP ceiling: **5.65 dB below ceiling** ✅
- Max gain reduction on below-threshold material: **0.00 dB** ✅
- All 36 integration tests pass.



#### Added
- **Detector unit tests**: attack/release time constant accuracy (±10 %),
  monotonic gain envelope, adaptive mode range guard, crest-factor
  multiplier direction.
- **True-peak unit tests**: 1 kHz accuracy (< 0.5 dBTP error), near-Nyquist
  inter-sample peak detection (≥ 90 % of amplitude).
- **Oversampler unit tests**: 4× stopband alias rejection (≥ 60 dB runtime f32),
  linear-phase symmetry of prototype FIR, DC-gain pre-scaling check.
- **Phase 1 integration tests** (`tests/integration_tests.rs`):
  - 1 kHz round-trip amplitude through 4× oversampler (RMS error < 1 %).
  - Lookahead delay and peak-tracker accuracy test.
  - True-peak accuracy for −3 dBFS / 1 kHz (< 0.5 dBTP error).
  - LUFS-M finite-and-in-range for a loud tone.
  - Full chain smoke test (oversampler + lookahead + true-peak).
- `docs/phases/phase_1_report.md` — gate review report with measurements.

#### Verified
- Oversampler analytical frequency response (Python script):
  all 5 ratios pass with stopband attenuation ≥ 112 dB.
- `cargo clippy` — zero warnings.
- 86 tests total: 63 unit + 23 integration, 0 failures.

---

### Phase 0 — Project Infrastructure (2026-04-22)

#### Added
- `Cargo.toml` with nih-plug (CLAP + VST3), arrayvec, crossbeam-channel,
  realfft, rustfft, and criterion dependencies.
- `src/lib.rs` — plugin entry point with full nih-plug boilerplate.
  Identity pass-through in `process()` (Phase 0).
- `src/params.rs` — complete parameter set:
  - Input gain (-12 to +24 dB), DC removal
  - Threshold (-60 to 0 dB), ceiling (-12 to 0 dBTP)
  - Lookahead (0.5–10 ms), release (1–2000 ms), release mode
  - Character mode / amount / routing
  - Gain style, oversampling mode
  - Stereo mode, transient link, release link
  - Dither mode, output routing mode
- `src/dsp/` — full module skeleton:
  - `oversampler.rs` — polyphase FIR stub with correct API
  - `character.rs`   — ADAA waveshaper (Transparent/Analog/Tape, compilable)
  - `lookahead.rs`   — O(1) monotonic-deque peak tracker + circular audio delay
  - `detectors.rs`   — parallel envelope follower bank
  - `classifier.rs`  — event classifier (transient/LF/spectral stress)
  - `gain_computer.rs` — 4-style gain computer
  - `stereo_link.rs` — dual transient/release stereo linker
  - `true_peak.rs`   — ITU-R BS.1770-4 true-peak detector stub
  - `pre_emphasis.rs` — 3 kHz peaking EQ for detector path
  - `dither.rs`      — TPDF + IIR noise shaping stub
  - `metering.rs`    — BS.1770 K-weighted LUFS / correlation metering
  - `routing.rs`     — Normal / Delta / Unity Gain / Bypass with delay lines
  - `utils.rs`       — dB conversions, time-to-coefficient helpers
  - `filter_coefficients.rs` — placeholder coefficients (run `generate_filters.py`)
- `tests/common/mod.rs` — test fixtures: sine sweep, impulse, pink noise,
  RMS/peak measurement helpers.
- `tests/integration_tests.rs` — Phase 0 construction sanity checks.
- `benches/dsp_bench.rs` — Criterion benchmark skeletons.
- `scripts/generate_filters.py` — offline Kaiser FIR + biquad + noise-shaper
  coefficient generator (requires numpy / scipy).
- `src/bin/limiter_render.rs` — CLI offline renderer stub (Phase 3).
- `src/bin/measure.rs`        — measurement tool stub (Phase 3).
- `.github/workflows/ci.yml`  — multi-OS CI: check + clippy + test + fmt +
  Python filter generation smoke test.
- `README.md`, `CONTRIBUTING.md`, `CHANGELOG.md`, `TODO_V2.md`.

---

## Future phases (planned)

### Phase 1 — Core DSP Infrastructure
- Production-quality polyphase FIR oversampler with SIMD.
- Lookahead verified with delay accuracy tests.
- True-peak accuracy against ITU BS.1770 test signals (< 0.1 dB error).
- All 4 envelope followers with measured time constants.
- Full BS.1770 / EBU R128 metering with gating.

### Phase 2 — Full Signal Chain
- Complete integration of all DSP modules.
- All 4 gain styles measurably different.
- Delta mode, Unity Gain mode, latency-matched bypass.

### Phase 3 — Measurement & Validation
- CLI render tool.
- Automated THD+N, ISP, frequency response suite.
- Python analysis plots.
- Regression test corpus.

### Phase 4 — Reference Comparison
- Null test against Pro-L 2 / Ozone / Limitless renders (user-supplied).
- Comparative report.

### Phase 5 — Human-in-the-Loop Tuning
- Per-style subjective tuning by David.
- Edge-case regression tests.
