# Changelog

## [0.4.0] — ECM Stage 2, mid-curve resume, authenticated checkpoints

### Added
- **ECM Stage 2** (prime-by-prime Montgomery ladder): B2 bound, incremental primes, batched GCD with isolation when GCD equals the modulus. Mid-prime ladder resume. Outcomes distinguish Stage-1 vs Stage-2 factors. Correctness-first; not a BSGS implementation.
- **Mid-curve Stage 1 resume**: scalar-mul bit index and ladder points in checkpoints.
- **Mid-prime Stage 2 resume**: ladder `r0`/`r1`/`next_bit` persisted and validated.
- **Authenticated checkpoints**: optional HMAC-SHA-256 over the envelope; integrity-only mode remains default.
- Resource bounds `max_b1` / `max_b2` with sieve allocation limits.

### Changed
- Checkpoint schema / algorithm version 0.3.0.
- Workspace version 0.4.0.

### Security
- HMAC authenticates only when the key is protected and provisioned securely (`BABELPRIME_CHECKPOINT_KEY` / `_FILE`). No raw secrets on CLI.

## [0.3.x]
Prior releases: Stage 1 ECM, curve-boundary checkpoints, integrity digests.

## Not yet implemented
- QS, GNFS, distributed relation collection, quantum backends.
