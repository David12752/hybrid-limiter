# Null Test Report — Sonnox Oxford Limiter v2 vs hybrid-limiter — T9_bs1770

**Generated**: 2026-04-23 09:20 UTC

## Files

| | Path |
|--|--|
| Reference | `C:\Users\דוד\Desktop\LIMITER\docs\reference_renders\oxford\T9_bs1770.wav` |
| DUT       | `C:\Users\דוד\Desktop\LIMITER\docs\reference_renders\hl\T9_bs1770.wav` |

## Alignment

| Metric | Value |
|--------|-------|
| Shift | -221 samples (-5.01 ms) |
  *Positive = Reference leads DUT (DUT has shorter latency)*

## Level Matching

DUT was **+3.30 dB** louder than Reference before matching.
Both signals were normalised to the same RMS before computing the null.
This isolates processing-character differences from absolute-level differences
(e.g. DAW stereo panning law vs our mono CLI renderer).

## Null Metrics

| Metric | Value |
|--------|-------|
| Reference RMS | -7.31 dBFS |
| Reference peak | -4.31 dBFS |
| Null RMS       | -51.36 dBFS |
| Null peak      | -26.92 dBFS |
| **Null depth** | **44.0 dB** |
| Pass threshold | 60 dB |
| Result         | **FAIL ⚠** |

## Interpretation

A null depth ≥ 60 dB indicates the two renders are effectively identical at the audible level.  A round-trip (limiter → limiter with same settings) should reach −150 dB (float32 noise floor).  Differences at −20 to −40 dB are audible; differences at −60 dB+ are not.

**This tool is NOT a compliance test.** Our limiter is expected to differ from commercial references in character.  Use the null depth to quantify *how much* it differs and *where* (see spectrogram).
