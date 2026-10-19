# Null Test Report — Limiter round-trip null (same settings x2)

**Generated**: 2026-04-23 03:51 UTC

## Files

| | Path |
|--|--|
| Reference | `docs/null_tests/selftest/sine_rendered.wav` |
| DUT       | `docs/null_tests/selftest/sine_rendered2.wav` |

## Alignment

| Metric | Value |
|--------|-------|
| Shift | -221 samples (-5.01 ms) |
  *Positive = Reference leads DUT (DUT has shorter latency)*

## Null Metrics

| Metric | Value |
|--------|-------|
| Reference RMS | -9.01 dBFS |
| Reference peak | -5.95 dBFS |
| Null RMS       | -53.43 dBFS |
| Null peak      | -44.59 dBFS |
| **Null depth** | **44.4 dB** |
| Pass threshold | 60 dB |
| Result         | **FAIL ⚠** |

## Interpretation

A null depth ≥ 60 dB indicates the two renders are effectively identical at the audible level.  A round-trip (limiter → limiter with same settings) should reach −150 dB (float32 noise floor).  Differences at −20 to −40 dB are audible; differences at −60 dB+ are not.

**This tool is NOT a compliance test.** Our limiter is expected to differ from commercial references in character.  Use the null depth to quantify *how much* it differs and *where* (see spectrogram).
