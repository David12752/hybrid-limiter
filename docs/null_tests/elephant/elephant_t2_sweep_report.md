# Null Test Report — Voxengo Elephant vs hybrid-limiter — T2_sweep

**Generated**: 2026-04-23 09:18 UTC

## Files

| | Path |
|--|--|
| Reference | `C:\Users\דוד\Desktop\LIMITER\docs\reference_renders\elephant\T2_sweep.wav` |
| DUT       | `C:\Users\דוד\Desktop\LIMITER\docs\reference_renders\hl\T2_sweep.wav` |

## Alignment

| Metric | Value |
|--------|-------|
| Shift | -221 samples (-5.01 ms) |
  *Positive = Reference leads DUT (DUT has shorter latency)*

## Level Matching

DUT was **+3.31 dB** louder than Reference before matching.
Both signals were normalised to the same RMS before computing the null.
This isolates processing-character differences from absolute-level differences
(e.g. DAW stereo panning law vs our mono CLI renderer).

## Null Metrics

| Metric | Value |
|--------|-------|
| Reference RMS | -12.32 dBFS |
| Reference peak | -9.31 dBFS |
| Null RMS       | -161.71 dBFS |
| Null peak      | -151.89 dBFS |
| **Null depth** | **149.4 dB** |
| Pass threshold | 60 dB |
| Result         | **PASS ✅** |

## Interpretation

A null depth ≥ 60 dB indicates the two renders are effectively identical at the audible level.  A round-trip (limiter → limiter with same settings) should reach −150 dB (float32 noise floor).  Differences at −20 to −40 dB are audible; differences at −60 dB+ are not.

**This tool is NOT a compliance test.** Our limiter is expected to differ from commercial references in character.  Use the null depth to quantify *how much* it differs and *where* (see spectrogram).
