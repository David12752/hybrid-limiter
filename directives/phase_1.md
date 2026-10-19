# Directive: Phase 1 — Core DSP Infrastructure

> Layer 1 (Directive). Describes WHAT Phase 1 requires.
> The orchestrator (AI) reads this and calls execution/ scripts in the right order.

## Goal

Implement the oversampler, metering engine, and wire them into the plugin skeleton.
Phase 1 is the foundation layer: every later phase depends on a correct oversampler
and metering engine.

## Inputs

- `filter_coefficients.rs` — Kaiser-windowed FIR coefficients (generated in Phase 0).
- `src/dsp/oversampler.rs` — Phase 0 stub to be replaced.
- `src/dsp/metering.rs` — Phase 0 stub (K-weighting hardcoded for 48 kHz) to be upgraded.

## Deliverables

| File | Status after Phase 1 |
|------|---------------------|
| `src/dsp/oversampler.rs` | Real polyphase FIR up/downsample |
| `src/dsp/metering.rs` | Sample-rate-aware K-weighting + gated LUFS-I |
| `src/lib.rs` | Oversampler wired, latency reported to host |
| `execution/measure_frequency_response.py` | Runs after build, saves PNG |
| `execution/validate_bs1770.py` | Validates true-peak vs synthetic signals |

## Execution Sequence (for orchestrator)

1. **Build**: `cargo check --all-targets` — must pass before touching code.
2. **Implement oversampler**: replace phase-0 stubs with polyphase FIR.
3. **Implement K-weighting**: compute biquad coefficients at runtime from sample rate.
4. **Wire into lib.rs**: call `oversampler.set_ratio()` in `initialize()`, report latency.
5. **Test**: `cargo test --lib` — all 44+ tests must pass.
6. **Measure**: `python execution/measure_frequency_response.py` — saves `.tmp/freq_response_*.png`.
7. **Validate**: `python execution/validate_bs1770.py` — prints pass/fail table.
8. **Bench**: `cargo bench` — saves baseline numbers.
9. **Clippy**: `cargo clippy --all-targets -- -D warnings` — zero warnings.

## Algorithms

### Polyphase FIR Upsampler (ratio R, filter length N)

Polyphase decomposition: branch k has taps `e_k[j] = h[k + j·R]` for j = 0…M-1, M = N/R.

```
For each input sample x[n]:
  delay_up[write_pos_up] = x[n]
  write_pos_up = (write_pos_up + 1) % M
  
  For k = 0…R-1:
    acc = sum_{j=0}^{M-1} h[k + j·R] · delay_up[(write_pos_up + M - 1 - j) % M]
    output[n·R + k] = acc
```

Coefficients `COEFFS_NX` are already scaled by R (see `generate_filters.py`), so each
polyphase branch sums to ≈ 1.0, giving correct DC gain without extra normalisation.

### Polyphase FIR Downsampler (ratio R, filter length N)

```
For each oversampled sample x:
  delay_down[write_pos_down] = x
  write_pos_down = (write_pos_down + 1) % N
  
  If down_phase == 0:
    acc = sum_{j=0}^{N-1} h[j] · delay_down[(write_pos_down + N - 1 - j) % N]
    output[out_idx++] = acc / R     # divide by R to correct for filter gain = R
  
  down_phase = (down_phase + 1) % R
```

### Latency

One-way group delay (original-rate samples): `(N−1) / 2 / R` (integer division).
Round-trip (up + down): `(N−1) / R`.

### BS.1770-4 K-Weighting (sample-rate-aware)

Stage 1 — high-shelf +4 dB @ 1681.97 Hz:
```
A     = sqrt(10^(3.9998 / 20)) ≈ 1.5848
f0    = 1681.974450955533 Hz
ω0    = 2π·f0/fs
α     = sin(ω0) / (2 · 0.70717)
cosω0 = cos(ω0)

b0 = A · [(A+1) + (A−1)·cosω0 + 2√A·α]
b1 = −2A · [(A−1) + (A+1)·cosω0]
b2 = A · [(A+1) + (A−1)·cosω0 − 2√A·α]
a0 =      (A+1) − (A−1)·cosω0 + 2√A·α
a1 = 2   ·[(A−1) − (A+1)·cosω0]
a2 =      (A+1) − (A−1)·cosω0 − 2√A·α
```
Then divide b0/b1/b2/a1/a2 by a0.

Stage 2 — high-pass @ 38.135 Hz:
```
f0    = 38.13547087602444 Hz
ω0    = 2π·f0/fs
α     = sin(ω0) / (2 · 0.5003)

b0 =  (1 + cosω0) / 2
b1 = −(1 + cosω0)
b2 =  (1 + cosω0) / 2
a0 =  1 + α
a1 = −2·cosω0
a2 =  1 − α
```
Divide by a0.

### Gated LUFS-I (EBU R128 §3)

Absolute gate: discard blocks whose un-gated mean-square is < −70 LUFS.
Relative gate: discard blocks < (mean_ungated − 10) LUFS.
Integrated loudness = −0.691 + 10·log10(mean of gated blocks).

Block size for gating: 400 ms, with 75% overlap (100 ms hop).

## Gate Criteria (all must be ✅ before Phase 2)

- [ ] `cargo check --all-targets` clean
- [ ] `cargo test --lib` ≥ 48 tests passed (44 Phase 0 + 4 new Phase 1)
- [ ] `cargo clippy --all-targets -- -D warnings` zero warnings
- [ ] Frequency response plot generated at `.tmp/freq_response_4x.png`
- [ ] `validate_bs1770.py` shows true-peak accuracy ≤ 0.1 dB for all synthetic test signals
- [ ] `cargo bench` succeeds (baseline captured)
- [ ] `latency_samples()` returns non-zero for all ratios > 1x

## Error Handling

- If `measure_frequency_response.py` fails due to missing scipy: install with `pip install numpy scipy matplotlib`.
- If Cargo.lock conflicts: run `cargo update` and re-check.
- If a test regresses: fix the implementation, never comment out the test.

## Common Pitfalls

1. **Amplitude normalisation**: COEFFS_NX are already scaled by R. The upsampler does NOT need an additional ×R. The downsampler DOES need ÷R.
2. **Phase tracking for downsampler**: `down_phase == 0` triggers on the FIRST oversampled sample of each group of R, not the last. Starting at 0 is correct.
3. **K-weighting hardcoded for 48 kHz**: the Phase 0 stub used hardcoded coefficients. Phase 1 computes from `sample_rate`.
4. **Filter warmup latency**: round-trip tests must account for `2 × latency_samples()` of delay before comparing against expected output.
