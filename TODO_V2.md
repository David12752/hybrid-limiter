# TODO V2 — Deferred Features

Items explicitly out of scope for V1. Do not implement these until Phase 5
is complete and David has approved V1 for mastering work.

---

## GUI (V2)

- nih_plug_vizia-based GUI.
- Gain reduction trace (scrolling waveform display).
- LUFS-I / LUFS-S / LUFS-M meters with numeric readouts.
- True-peak dBTP meter.
- LRA meter.
- Correlation meter (Goniometer optional).
- Waveform input/output overlay.
- Preset browser.

## Multiband (V3)

- 4-band crossover (Linkwitz-Riley 4th order).
- Independent limiting per band.
- Per-band gain reduction metering.

## Additional character modes (V2)

- **Spectral mode**: FFT-based soft clipping in frequency domain.
  4096-sample windows, 75% overlap, magnitude-only shaping.
  Distributes distortion spectrally rather than concentrating in harmonics.

## MIDI control (V2)

- MIDI CC mapping for threshold, ceiling, style.
- MIDI learn.

## Sidechain input (V2)

- External sidechain input port for ducking / mastering to picture.

## SIMD optimisation (Phase 1/2 improvement)

- Profile first. Implement SIMD only for the hottest paths:
  - Polyphase FIR inner loop (upsample/downsample).
  - Parallel detector bank (4× SSE/AVX dot product).
- Use `std::simd` (portable SIMD) or `wide` crate.

## Adaptive oversampling improvements

- Per-band oversampling (different ratio for character vs. output path).
- User-visible CPU meter to guide oversampling selection.

## Metering improvements

- LRA (Loudness Range) computation with proper gating.
- Dynamic range display (histogram).
- LUFS-I with absolute and relative gating (full BS.1770 compliance).
- Export metering data as CSV from CLI tool.

## Preset system

- TOML-based preset files.
- Factory presets: Transparent Master, Warm Vinyl, Broadcast Safe, EDM Crush.
- Preset randomiser for discovery.

## AAX format

- AAX plugin format for Pro Tools (requires iLok / PACE SDK partnership).
  Out of scope until there is commercial demand.

---

## [P4-gap] Items from Phase 4 Gap Analysis

These items were identified during Phase 4 reference comparison setup.
They are deferred pending David's subjective evaluation (Phase 5).

- **[P4-gap] Spectral character mode**: Implement `CharacterMode::Spectral`
  (FFT-based soft clipping in 4096-sample overlapped windows).
  Currently listed in `CharacterMode` enum but not wired.

- **[P4-gap] Below-threshold transparency**: Round-trip null of a −6 dBFS sine
  (below threshold) yields ~44 dB null depth due to FIR oversampler edge
  transients.  For mastering use this is below audibility, but investigate
  whether zero-phase FIR or pre-roll silence improves it.

- **[P4-gap] `render_corpus.sh` for Linux/macOS**: `scripts/render_corpus.ps1`
  covers Windows.  Add a POSIX shell equivalent for cross-platform CI.

- **[P4-gap] Subjective style comparison docs**: After Phase 5, write
  `docs/styles/{Transparent,Punchy,Aggressive,Safe}.md` per PLAN §Phase 5.
