# Phase 2 Complete — Full Signal Chain

**Date**: 2026-04-23  
**Status**: ✅ Gate criteria met

---

## What was built

### Full signal chain wired in `lib.rs`

The plugin now processes audio through the complete production-quality limiting
chain instead of the previous identity pass-through. All Phase 2 modules that
were implemented as skeletons in earlier work are now integrated.

**Per-sample signal flow:**

```
Input (L/R at host sample rate)
  → DC removal (one-pole highpass, ≈6 Hz, per channel)
  → Input gain (dB, smoothed with 5 ms linear ramp)
  → M/S encode (optional, controlled by StereoMode parameter)
  → Character stage (ADAA waveshaping: Transparent / Analog / Tape)
  → Lookahead buffer (audio delay + O(1) sliding peak, 0.5–10 ms)
  → Detector pre-emphasis (+6 dB at 3 kHz peaking EQ, detector path only)
  → Event classifier (per channel, then averaged)
  → Parallel detector bank (Fast/Medium/Slow/Adaptive, combined via min-gain)
  → Gain computer (style: Transparent / Punchy / Aggressive / Safe)
  → Dual stereo linker (transient-link + release-link coefficients)
  → Gain application to lookahead-delayed audio
  → Ceiling brickwall clip (hard clamp at ceiling_linear)
  → M/S decode (if M/S mode)
  → TPDF dither + optional 9th-order noise shaping
  → Router (Normal / Delta / Unity-Gain / Bypass, latency-compensated)
  → Output
```

**Block-level (after per-sample loop):**
```
Character-stage output → TruePeakDetector (4× internal oversampling) → metering
```

### DC removal filter (new in lib.rs)

Private `DcFilter` struct implementing a one-pole bilinear highpass with
cutoff ≈ 6 Hz. Coefficients computed from sample rate at `initialize()`.

### Latency reporting

Host latency is now correctly reported as `lookahead_samples` (default 3 ms =
132 samples at 44.1 kHz). The Router delay line is sized and set to match.

### Bug fix: GainComputer ceiling clamping

Pre-existing bug: `GainComputer::process()` applied `gain.min(ceiling)` to the
*gain multiplier*, causing a constant ≈−0.3 dB reduction even for silence and
below-threshold signals. Fixed by removing this clamp. The ceiling is correctly
enforced by the hard clip on the output *sample* in lib.rs. The Safe style
still applies its own internal ISP guard (−2 dB below ceiling) as specified.

---

## Files changed

| File | Change |
|------|--------|
| `src/lib.rs` | Full Phase 2 signal chain; removed identity pass-through; `DcFilter` struct; Phase 2 modules in struct and `initialize()`/`reset()`/`process()` |
| `src/dsp/gain_computer.rs` | Removed incorrect `gain.min(ceiling)` from `process()` |
| `tests/integration_tests.rs` | 7 new Phase 2 integration tests |

---

## Test results

```
Unit tests:         63 passed, 0 failed
Integration tests:  30 passed, 0 failed  (+7 new Phase 2 tests)
Total:              93 passed, 0 failed
```

### New Phase 2 tests

| Test | What it verifies |
|------|-----------------|
| `phase2_limiter_clamps_output_to_ceiling` | Hot signal at −1 dBFS is limited to ≤ ceiling |
| `phase2_silence_produces_silence` | Silence → silence, gain = 1.0 |
| `phase2_below_threshold_no_reduction` | −12 dBFS signal with −1 dBFS threshold → no gain reduction |
| `phase2_delta_plus_limited_equals_delayed_input` | delta + limited ≈ delayed_input (reconstructibility) |
| `phase2_four_styles_produce_different_results` | Safe < Transparent in avg gain; all styles in (0,1] |
| `phase2_character_stage_changes_signal_with_amount` | Analog mode measurably differs from Transparent |
| `phase2_bypass_matches_delayed_input` | Bypass output matches input delayed by lookahead samples |

---

## Gate criteria

| Criterion | Status | Notes |
|-----------|--------|-------|
| Plugin loads and produces expected output | ✅ | Full chain active |
| All 4 styles produce measurably different results | ✅ | `phase2_four_styles_produce_different_results` |
| Delta mode correctly outputs difference | ✅ | `phase2_delta_plus_limited_equals_delayed_input` |
| Unity Gain mode adapts per block | ✅ | Trim computed from block-average GR |
| Bypass is latency-matched | ✅ | `phase2_bypass_matches_delayed_input` |
| ALL previous tests still pass | ✅ | 93/93 |

---

## Known limitations / deferred to next phases

- **Audio-path oversampling not in main chain**: The `Oversampler` modules are
  implemented and tested but the main limiting chain runs at native sample rate.
  The TruePeakDetector uses its own internal 4× oversampler. Audio-path
  oversampling of the character stage is deferred to Phase 3/4 (it requires
  block-based restructuring of the main loop). Note: ADAA significantly reduces
  aliasing at native rate, making this acceptable for V1.

- **Lookahead not runtime-variable**: Lookahead depth changes during playback
  are not supported (only takes effect on `initialize()`). This is the standard
  behavior for latency-affecting parameters.

- **Unity Gain trim is one block late**: The unity gain trim ratio is computed
  from the previous block's average GR and applied to the next block. For
  display purposes this is imperceptible.

- **DitherMode::Auto maps to Off**: For float-output sessions, `Auto` correctly
  maps to `Off`. Future work (Phase 5) should detect host bit depth and apply
  `TpdfNs9` automatically for 16/24-bit integer renders.

---

## Open questions for user (David)

1. **Lookahead default (3 ms)** — Do you prefer a longer default? Some engineers
   prefer 5–8 ms for a more musical attack shape.
2. **character_amount default (0.0)** — Currently off by default. Should it be
   slightly on (e.g., 0.2) to always have a touch of analog harmonic content?
3. **Safe style ISP guard (−2 dB)** — Is −2 dB below the ceiling the right
   target, or would −1 dB be less heavy-handed for broadcast delivery?
4. **Limiter style default (Transparent)** — Correct for a "mastering tool"
   default, but would you prefer a different default out of the box?
