# Directive: Security Standards

> Layer 1 (Directive). Describes security requirements for every phase.
> The orchestrator enforces these before approving any gate review.

## Scope

This project is a Rust audio plugin (CLAP / VST3). It runs inside a DAW process,
processes audio buffers sent by the host, and never communicates over a network.
The OWASP Top 10 is adapted for this context below.

## Security Requirements by Phase

### All Phases — Non-Negotiable

| Requirement | Enforcement |
|-------------|-------------|
| Zero `unsafe` blocks | `#![forbid(unsafe_code)]` in `lib.rs` (add Phase 1) |
| No `unwrap()` in production paths | `cargo clippy` warns, CI treats as error |
| No panics on audio thread at runtime | `debug_assert!` only; `expect("reason")` for invariants |
| No heap allocation on audio thread | `assert_process_allocs` feature of nih-plug |
| Dependency vulnerability scan | `cargo audit` in CI on every push |
| Arithmetic safety | integer index calculations use `wrapping_*` or checked ops where overflow is possible |

### OWASP Mapping (Rust Audio Plugin Context)

| OWASP A-Category | Relevance | Mitigation |
|------------------|-----------|------------|
| A01 Broken Access Control | Low — no user accounts | Plugin permissions governed by DAW sandbox |
| A02 Cryptographic Failures | N/A | No sensitive data stored |
| A03 Injection | Low — no shell exec, no SQL | Parameter values are typed f32/enum; no string eval |
| A04 Insecure Design | Medium — buffer overruns possible | `debug_assert` bounds checks; Rust ownership |
| A05 Security Misconfiguration | Low | No server/service — CI must catch `cargo audit` failures |
| A06 Vulnerable Components | High — Cargo dependencies | `cargo audit` in CI; `cargo update` quarterly |
| A07 Auth / ID Failures | N/A | |
| A08 Software Integrity | Medium | Pin critical deps in Cargo.lock; do not accept PRs that add `[patch]` without review |
| A09 Logging Failures | Low | No user data logged; no PII |
| A10 SSRF | N/A | No network I/O |

### Specific Rust Risks

1. **Index out-of-bounds**: all array indexing inside `process()` must use `debug_assert_eq!`
   to verify lengths at the start of the function, not inline. Production builds skip assertions
   so they must be provably safe by construction.

2. **Integer overflow in phase counters**: `write_pos % len` is safe only if `len > 0`.
   All modular arithmetic is guarded by `len.max(1)` or an early return for the degenerate case.

3. **Uninitialized memory**: all `Vec::new()` / `vec![...]` in this codebase are zero-initialised
   (`vec![0.0_f32; N]`). Never use `MaybeUninit` without a peer review.

4. **Unsafe FFI**: nih-plug wraps the VST3 / CLAP host ABI. We do not write additional FFI.
   Any future FFI addition must be reviewed and documented.

5. **Coefficient injection**: `filter_coefficients.rs` is generated offline and committed.
   Never load filter coefficients from a user-supplied file at runtime.

## Execution Checklist (run before each gate review)

```bash
cargo audit                          # check known CVEs in deps
cargo clippy --all-targets -- -D warnings  # zero warnings = zero issues
cargo test --all-targets             # all tests green
```

If `cargo audit` is not installed:
```bash
cargo install cargo-audit
```

## Self-Annealing

If `cargo audit` reports a vulnerability:
1. Identify if the vulnerable dep is a direct dep or transitive.
2. If direct: upgrade in `Cargo.toml`, run `cargo update`, test.
3. If transitive: check if the parent dep has a patched version; update accordingly.
4. If no fix exists: document in `TODO_V2.md` with severity and workaround.
5. Update this directive with the outcome.

## Open Questions

- Should we add `cargo deny` (stricter than `cargo audit`) for license compliance? Added to TODO_V2.md.
