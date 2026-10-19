# Null Test Report — Identity self-null

**Generated**: 2026-04-23 03:51 UTC

## Files

| | Path |
|--|--|
| Reference | `tests/corpus/sine_1khz_m6dbfs.wav` |
| DUT       | `tests/corpus/sine_1khz_m6dbfs.wav` |

## Alignment

| Metric | Value |
|--------|-------|
| Shift | +0 samples (+0.00 ms) |
  *Positive = Reference leads DUT (DUT has shorter latency)*

## Null Metrics

| Metric | Value |
|--------|-------|
| Reference RMS | -9.01 dBFS |
| Reference peak | -6.00 dBFS |
| Null RMS       | -300.00 dBFS |
| Null peak      | -300.00 dBFS |
| **Null depth** | **291.0 dB** |
| Pass threshold | 140 dB |
| Result         | **PASS ✅** |

## Interpretation

A null depth ≥ 60 dB indicates the two renders are effectively identical at the audible level.  A round-trip (limiter → limiter with same settings) should reach −150 dB (float32 noise floor).  Differences at −20 to −40 dB are audible; differences at −60 dB+ are not.

**This tool is NOT a compliance test.** Our limiter is expected to differ from commercial references in character.  Use the null depth to quantify *how much* it differs and *where* (see spectrogram).
