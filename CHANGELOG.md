# Changelog

## [0.4.0] – 2026-12-07

### Added

- **ECM Stage 2** (Brent–Suyama style): B2 bound, prime/product schedule, batched GCD with isolation when GCD equals the modulus. Outcomes distinguish Stage-1 vs Stage-2 factors.
- **Mid-curve scalar-multiplication checkpoint/resume**: versioned `ScalarMulState` (modulus, curve identity, ladder points, bit index). Resume at the next unprocessed bit with full parameter validation.
- **Checkpoint authenticity**: optional HMAC-SHA-256 with domain separation, key ids, constant-time compare. Modes: `integrity-only` (default) and `required`. Keys from env/file only.
- CLI: `--ecm-b2`, `--checkpoint-interval`, `--checkpoint-auth`, `--checkpoint-key-id`.
- `FactorJobConfig.ecm_b2`, `checkpoint_auth`, `checkpoint_key_id`; config hash includes B2 and auth policy.
- Checkpoint schema version **0.3.0** with migration for **0.2.0** integrity-only envelopes.
- Algorithm version **0.3.0**.

### Changed

- `EcmOutcome` now reports `Stage1Factor` / `Stage2Factor` / `NoFactor` / `Interrupted` / `InvalidConfig`.
- `future::ecm_stage2_available()` returns `true`.

### Explicit non-goals (unchanged)

- Quadratic sieve, GNFS, distributed collection, quantum backends, ECDLP solver.

## [0.2.0] – 2026-11-26

### Added

- **babelprime-checkpoint**: durable checkpoint/resume with **SHA-256** integrity digests
  (corruption detection only — not a keyed authenticator), collision-resistant temp files,
  atomic replace, and job-identity validation (input, config hash, seed, algorithm, algorithm version).
- **babelprime-ecm**: operational ECM **Stage 1** (Montgomery projective arithmetic, Suyama
  parametrization, deterministic curve seeds, B1 stage-1, budgets, curve-boundary checkpoint payload).
- Factor dispatcher invokes ECM after trial / Pollard rho / Pollard p−1 when `enable_ecm` is set.
- Job checkpoint helpers (`save_job_checkpoint` / `load_job_checkpoint`) at curve-boundary granularity.
- CLI flags `--ecm`, `--ecm-b1`, `--ecm-curves`.
- Package version **0.2.0**. Result `schema_version` remains **0.1.0** (contract unchanged).
  `algorithm_version` is **0.2.0**.

### Fixed

- Removed ineffective `--json` from the factor CLI path; Python package no longer passes it.
- Stage-1 exponent construction uses checked `u64` multiplies to avoid silent overflow on large B1.
- Added regression tests that ECM Stage 1 recovers a known factor of `455839` and that exponent construction is stable for large B1.
- Documentation (README, ALGORITHMS) updated to describe v0.2 ECM Stage 1 and checkpoint/resume limits.

### Explicit non-goals

- ECM Stage 2, QS, GNFS, distributed collection, quantum backends.
- Mid-curve scalar-multiplication resume (curve-boundary only).
- Checkpoint authenticity (MAC/signature).
- ECDLP / quantum order-finding implementation (not started in v0.2).

## [0.1.0] – 2026-11-26

Initial release: trial division, perfect-power, Miller–Rabin, Pollard rho/p−1, structural verifier, CLI, CI.
