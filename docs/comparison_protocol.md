# Comparison Protocol — hybrid-limiter vs Industry References

**Purpose**: Provide a repeatable procedure for null testing hybrid-limiter
against FabFilter Pro-L 2, iZotope Ozone Maximizer, and DMG Limitless, so that
objective and subjective differences are clearly documented.

---

## 1. Objective

We are NOT trying to null perfectly against reference products.  That would mean
identical DSP, which is neither the goal nor expected.  Instead we want to:

1. Quantify how different our output is from each reference (null depth in dB).
2. Locate differences in the time/frequency plane (null spectrogram).
3. Identify areas where hybrid-limiter is **competitive** (null > 60 dB) and
   where it **diverges** (null < 40 dB), which points to tuning opportunities.

---

## 2. Test Material

Render each item below through every limiter under test.  David provides the
source material; the rendered files are committed to `docs/reference_renders/`.

| ID  | Description                           | Duration | Notes                         |
|-----|---------------------------------------|----------|-------------------------------|
| T1  | 997 Hz sine at −6 dBFS                | 5 s      | Best-case — nearly linear     |
| T2  | Sine sweep 20 Hz–20 kHz at −6 dBFS   | 10 s     | Frequency response comparison |
| T3  | Pink noise at −12 dBFS                | 10 s     | Sustained broadband           |
| T4  | Square-wave onset (1 kHz, −3 dBFS)   | 3 s      | Attack/release dynamic test    |
| T5  | Full mix A — transient-heavy         | 30 s     | Jazz / acoustic drums          |
| T6  | Full mix B — dense sustained         | 30 s     | Modern pop / EDM              |
| T7  | Full mix C — sub-heavy               | 30 s     | Hip-hop / bass music           |
| T8  | Full mix D — sparse                  | 30 s     | Classical piano or solo guitar |
| T9  | BS.1770 true-peak test (997 Hz −0.5) | 4 s      | ISP accuracy verification      |

> Items T5–T8 are user-supplied.  They must be royalty-free or owned by David.

---

## 3. Render Settings

### Hybrid-limiter CLI

```sh
# Example: T1 sine, threshold −1 dBFS, ceiling −0.3 dBTP
cargo build --release
.\target\release\limiter_render \
    --input  tests/corpus/sine_1khz_m6dbfs.wav \
    --output docs/reference_renders/hl_T1_sine.wav \
    --threshold -1.0 \
    --ceiling   -0.3 \
    --lookahead-ms 5.0 \
    --style     Transparent \
    --character None \
    --dither    Off
```

Render all test items with the shell script:

```sh
scripts/render_corpus.sh   # see below
```

### FabFilter Pro-L 2 (in DAW)

Use these settings to best match hybrid-limiter's Transparent mode:

| Pro-L 2 control      | Value         | Notes                                |
|----------------------|---------------|--------------------------------------|
| Threshold            | −1.0 dBFS     | Same as CLI `--threshold`            |
| Output ceiling       | −0.3 dBTP     | Same as CLI `--ceiling`              |
| Mode                 | Transparent   | Closest to our Transparent style     |
| Lookahead            | 5 ms          | Match CLI `--lookahead-ms 5.0`       |
| True Peak limiting   | ON            | Always on in hybrid-limiter          |
| Channel linking      | 100%          | Match `--transient-link 1.0 --release-link 1.0` |
| Attack               | Automatic     | Pro-L 2 default                      |
| Release              | Automatic     | Maps to `--release-mode Adaptive`    |
| Oversampling         | 4×            | Matches sidechain internal rate      |
| Dithering            | Off           | Match `--dither Off`                 |

### iZotope Ozone Maximizer (in DAW)

| Ozone control        | Value         | Notes                                |
|----------------------|---------------|--------------------------------------|
| Threshold            | −1.0 dBFS     |                                      |
| Ceiling              | −0.3 dBTP     |                                      |
| Mode                 | IRC I         | Most linear — closest to Transparent |
| Transient Emphasis   | 0%            | Neutral                              |
| Stereo Independence  | 0%            | Full stereo link                     |
| True Peak Limit      | ON            |                                      |
| Margin               | 0 dB          |                                      |

### DMG Limitless (in DAW)

| Limitless control    | Value         | Notes                                |
|----------------------|---------------|--------------------------------------|
| Threshold            | −1.0 dBFS     |                                      |
| Output               | −0.3 dBTP     |                                      |
| Style                | Transparent   |                                      |
| Lookahead            | 5 ms          |                                      |
| Release              | Auto          |                                      |
| ISP mode             | On            |                                      |

### Saving rendered files

Export each render as **32-bit float WAV, same sample rate as source**.
Do NOT apply dither, normalisation, or format conversion.

Naming convention:
```
docs/reference_renders/{limiter}_{test_id}.wav
```
Examples:
```
docs/reference_renders/prol2_T1_sine.wav
docs/reference_renders/ozone_T1_sine.wav
docs/reference_renders/limitless_T1_sine.wav
docs/reference_renders/hl_T1_sine.wav
```

---

## 4. Running Null Tests

After all renders are in `docs/reference_renders/`, run:

```sh
# Single test (Pro-L 2 vs hybrid-limiter on T1)
python scripts/null_test.py \
    --ref   docs/reference_renders/prol2_T1_sine.wav \
    --dut   docs/reference_renders/hl_T1_sine.wav \
    --out-dir docs/null_tests/prol2 \
    --prefix T1_sine \
    --title "Pro-L 2 vs hybrid-limiter — T1 Sine" \
    --pdf

# Batch helper (runs all combinations)
python scripts/run_null_tests.py   # see docs/null_tests/README.md
```

Null test outputs land in `docs/null_tests/{competitor}/`:
```
T1_sine_report.md
T1_sine_report.csv
T1_sine_waveforms.png
T1_sine_spectrum.png
T1_sine_spectrogram.png
T1_sine_report.pdf        # (if --pdf)
T1_sine_null.wav          # (if --save-null)
```

---

## 5. Round-Trip Self-Null (Gate Criterion 1)

Before comparing against competitors, verify the infrastructure itself is
correct by null-testing a file against itself (no processing at all):

```sh
# Expect null depth ≥ 150 dB (float32 noise floor)
python scripts/null_test.py \
    --ref tests/corpus/sine_1khz_m6dbfs.wav \
    --dut tests/corpus/sine_1khz_m6dbfs.wav \
    --out-dir docs/null_tests/selftest \
    --prefix identity \
    --title "Identity self-null" \
    --pass-db 140
```

Expected result: `Null depth ≥ 140 dB — PASS`.

---

## 6. Expected Tolerances

These are the project's benchmarks.  Being *different* is expected; these
numbers tell us if the difference is audible or not.

| Region of spectrum | Null depth we consider competitive |
|--------------------|-------------------------------------|
| Sub bass (< 80 Hz) | ≥ 40 dB                             |
| Bass (80–500 Hz)   | ≥ 50 dB                             |
| Midrange / HF      | ≥ 50 dB                             |
| Full-band RMS      | ≥ 45 dB                             |

> A null of 45 dB means our limiter differs from the reference by −45 dBFS RMS.
> At typical mastering levels this difference is below audibility.

---

## 7. Metrics to Record per Test

For each `{limiter}_{test_id}` combination:

| Metric                 | How to measure                          |
|------------------------|-----------------------------------------|
| Null depth (dB)        | `null_test.py` CSV → `null_depth_db`    |
| Shift (ms)             | CSV → `shift_ms`                        |
| Peak limiter output    | `measure.rs` → `peak_dbfs`             |
| ISP error (dBTP)       | `measure.rs` → `isp_error_db`          |
| THD+N (dB)             | `measure.rs` → `thd_n_db`              |
| LUFS-I                 | DAW meter or `measure.rs`              |
| Transient overshoot    | `measure.rs` → `dynamic_overshoot_db`  |
| Settle time (ms)       | `measure.rs` → `dynamic_settle_ms`     |

Collect results in `docs/null_tests/comparison_summary.csv`.

---

## 8. Subjective Evaluation (David)

After metrics, David performs a blind A/B comparison in the DAW:

1. Load reference render and HL render into two tracks.
2. Match loudness using LUFS-M (use Unity Gain routing mode in HL if needed).
3. Evaluate on reference monitoring (headphones + nearfields):
   - **Transient preservation**: Does the drum snap feel the same?
   - **Stereo width**: Does double-tracked guitar keep its spread?
   - **Low end clarity**: Does the kick stay punchy after limiting?
   - **Brightness**: Does limiting dull the high end?
   - **Artefacts**: Any distortion, pumping, or zipper noise?
4. Score each criterion 1–5 (5 = competitive / superior).

Record in `docs/null_tests/subjective_notes.md`.

---

## 9. Identifying Improvement Areas

After completing the matrix:

1. Any metric where hybrid-limiter scores **worse** than all three references
   is logged as a `TODO_V2.md` item (tagged `[P4-gap]`).
2. Any style where transient overshoot > 0.5 dB triggers a tuning task.
3. Subjective scores < 3 on any criterion trigger an investigation.

---

## 10. Phase 4 Gate Criteria Checklist

- [ ] Self-null infrastructure test passes (round-trip ≥ 140 dB)
- [ ] All T1–T4 synthetic renders completed for all limiters
- [ ] T5–T8 mix renders completed (user supplies source material)
- [ ] Null tests run for all combinations
- [ ] `comparison_summary.csv` populated
- [ ] David's subjective evaluation notes written
- [ ] Improvement areas documented in `TODO_V2.md`
- [ ] `docs/phases/phase_4_report.md` written
