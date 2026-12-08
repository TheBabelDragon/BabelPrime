## [Unreleased]

### Added
- **Quadratic Sieve** (`babelprime-qs`): correctness-first single-polynomial QS with exact smoothness, signed relations, and `X² ≡ Y²` verification before GCD.
- **GF(2) linear algebra** (`babelprime-linear-algebra`): reusable packed bitset matrix / dependency finder for QS and future GNFS.
- CLI flags `--qs`, `--qs-factor-base`, `--qs-sieve-interval`, `--qs-max-relations` (QS disabled by default).
- FactorJobConfig fields: `enable_qs`, `qs_factor_base_bound`, `qs_sieve_interval`, `qs_max_relations`, `qs_max_dependencies`, `qs_operation_budget` (0 = remaining global budget).

## [0.4.0] — ECM Stage 2, mid-curve resume, authenticated checkpoints

### Added
- **ECM Stage 2** (prime-by-prime Montgomery ladder with B2, batched GCD, mid-prime resume).
- Mid-curve and authenticated checkpoint resume paths.
- CLI controls for B1/B2, budgets, and checkpoint authentication modes.
- BabelPrime Lab static dashboard under `web/` with versioned JSON contract `babelprime.lab.v1`.
- GitHub Pages workflow (main-only deploy).

### Notes
- Stage 2 is correctness-first (not a Brent–Suyama BSGS implementation).
