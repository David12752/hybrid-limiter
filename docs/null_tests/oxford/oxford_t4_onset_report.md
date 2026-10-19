# Null Test Report — Sonnox Oxford Limiter v2 vs hybrid-limiter — T4_onset

**Generated**: 2026-04-23 09:19 UTC

## Files

| | Path |
|--|--|
| Reference | `C:\Users\דוד\Desktop\LIMITER\docs\reference_renders\oxford\T4_onset.wav` |
| DUT       | `C:\Users\דוד\Desktop\LIMITER\docs\reference_renders\hl\T4_onset.wav` |

## Alignment

| Metric | Value |
|--------|-------|
| Shift | -22263 samples (-504.83 ms) |
  *Positive = Reference leads DUT (DUT has shorter latency)*

## Level Matching

DUT was **+2.62 dB** louder than Reference before matching.
Both signals were normalised to the same RMS before computing the null.
This isolates processing-character differences from absolute-level differences
(e.g. DAW stereo panning law vs our mono CLI renderer).

## Null Metrics

| Metric | Value |
|--------|-------|
| Reference RMS | -7.14 dBFS |
| Reference peak | -5.63 dBFS |
| Null RMS       | -57.94 dBFS |
| Null peak      | -37.16 dBFS |
| **Null depth** | **50.8 dB** |
| Pass threshold | 60 dB |
| Result         | **FAIL ⚠** |

## Interpretation

A null depth ≥ 60 dB indicates the two renders are effectively identical at the audible level.  A round-trip (limiter → limiter with same settings) should reach −150 dB (float32 noise floor).  Differences at −20 to −40 dB are audible; differences at −60 dB+ are not.

**This tool is NOT a compliance test.** Our limiter is expected to differ from commercial references in character.  Use the null depth to quantify *how much* it differs and *where* (see spectrogram).
