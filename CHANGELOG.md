## [Unreleased]

### Added
- Quadratic Sieve (`babelprime-qs`) and GF(2) linear algebra (`babelprime-linear-algebra`); CLI `--qs*` (disabled by default).
- BabelPrime Lab static dashboard under `web/` with versioned JSON contract `babelprime.lab.v1`.
- GitHub Pages workflow `.github/workflows/pages.yml` (build validation + artifact deploy).
- Frontend unit tests (`node web/tests/run.mjs`).

### Security
- Pages deploy restricted to `refs/heads/main`; feature-branch workflow_dispatch cannot deploy.
- Dashboard uses textContent / explicit DOM nodes (no innerHTML for user data).
