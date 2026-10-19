# Contributing to Hybrid Mastering Limiter

These rules are non-negotiable. Every contribution — including from the
primary developer — must follow them.

---

## Language

- **Code comments and documentation: English only.**
  The developer thinks in Hebrew, the codebase is English.
  No Hebrew characters anywhere in `.rs` files.
- Variable names: `snake_case`. Type names: `PascalCase`. Constants: `SCREAMING_CASE`.

---

## Real-Time Safety (highest priority)

The audio callback (`process()`) runs on a real-time thread. OS scheduling
jitter means a single blocked microsecond can cause an audible dropout.

**Rules — no exceptions:**

1. **Zero heap allocations** in `process()` or any function called from it.
   Use `cargo test --features assert_process_allocs` — debug builds panic
   immediately if an allocation slips through.
2. Pre-allocate all working buffers in `initialize()`. Size them for the
   maximum buffer size and oversampling ratio.
3. Use `ArrayVec`, fixed-size arrays, or slices — never `Vec::new()` in hot paths.
4. **No mutex locking on the audio thread.** Use `std::sync::atomic` or
   `crossbeam-channel` (lock-free) for communication between audio and UI.
5. No `println!()`, no `format!()`, no `String::new()` on the audio thread.
   Use atomics or pre-formatted strings.

---

## Code Quality

### Documentation

- Every `pub` item **must** have a `///` doc comment explaining:
  - What it does (one sentence).
  - Non-obvious parameters.
  - Any invariants the caller must uphold.
- Every algorithm **must** cite its source. Format:
  ```rust
  // Reference: Author (Year) "Title". Publisher/Journal. §Section.
  ```
  If the algorithm is custom (no published precedent), include the full
  mathematical derivation as a block comment.

### Error handling

- **No `unwrap()` in production code paths.** Use `expect("reason")` at
  minimum where a panic is truly impossible. Use `?` or explicit `match`
  where propagation is meaningful.
- Panics are acceptable in `debug_assert!()` for invariant checking.
  They must never trigger in release mode under valid input.

### No dead code

- Remove code that is no longer used. Do not comment it out.
- Use `TODO_V2.md` to record deferred ideas instead of leaving dead `// TODO` blocks.

---

## Testing

### Unit tests (in each module)

Every DSP module must have `#[cfg(test)]` tests covering:
1. **Zero input → zero output** (or mathematically correct zero).
2. **Boundary conditions** (silence, full-scale, DC offset).
3. **Known-good output** for at least one non-trivial input value.
4. **Round-trip identity** where applicable (e.g., upsample → downsample).

### Integration tests (`tests/`)

Integration tests run the full DSP chain on synthetic signals and verify:
- Frequency response within ±0.1 dB from 20 Hz to 20 kHz.
- THD+N below the spec for the current phase.
- All DSP modules construct and run without panicking.

### Golden rule

**`cargo test` must always pass.** If a test is failing:
- Fix the code, or
- If the test is definitively wrong, discuss with David before removing it.
- **Never delete or weaken a test** to make the build pass.

---

## Git conventions

### Commit message format

```
phase(N): brief summary of what changed

Optional body explaining WHY, not just what.
Reference issues or spec sections if relevant.
```

Examples:
```
phase(0): add project skeleton and all parameter definitions
phase(1): implement polyphase FIR oversampler with Kaiser window
fix(oversampler): correct polyphase branch index wraparound
```

### Branching

- `main` — always builds and tests pass. No direct commits to main for
  multi-file changes; use a feature branch.
- `phase/N` — work branch for phase N.

---

## Scope discipline

- **No GUI in V1.** The user has explicitly deferred GUI to V2.
- **No new features mid-phase.** Log ideas in `TODO_V2.md`.
- **No premature optimisation.** Profile first with `cargo bench`, then
  optimise the hot path. Speculative SIMD is a V2 concern.
- **No refactoring unprompted.** If existing code is poor, note it in the
  phase report. Do not fix it without discussion.

---

## Phase gate reviews

After each phase, produce a `docs/phases/phase_N_report.md` containing:
- Files created / modified.
- Gate criteria status (✅ / ❌ with explanation).
- Measurements achieved.
- Open questions for David.

**Do not start the next phase without explicit approval from David.**
