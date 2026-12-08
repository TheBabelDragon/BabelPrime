## [Unreleased]

### Added
- BabelPrime Lab static dashboard under `web/` with versioned JSON contract `babelprime.lab.v1`.
- GitHub Pages workflow `.github/workflows/pages.yml` (build validation + artifact deploy).
- Frontend unit tests (`node web/tests/run.mjs`).

# Changelog

## [0.4.0] — ECM Stage 2, mid-curve resume, authenticated checkpoints

### Added
- **ECM Stage 2** (prime-by-prime Montgomery ladder with B2, batched GCD, mid-prime resume).
- Mid-curve and authenticated checkpoint resume paths.
- CLI controls for B1/B2, budgets, and checkpoint authentication modes.

### Notes
- Stage 2 is correctness-first (not a Brent–Suyama BSGS implementation).
