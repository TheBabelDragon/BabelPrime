# RSA challenge registry data

Versioned challenge data for BabelPrime (`babelprime-challenge` crate).

## Layout

| Path | Purpose |
|------|---------|
| `classic/` | Authentic RSA Factoring Challenge moduli (published) |
| `synthetic/` | Deterministic in-repo fixtures for tests |
| `custom/` | Placeholder for user-supplied moduli (not claimed authentic) |
| `fixtures/` | Golden JSON manifests for regression |

## Policy

- Do **not** fabricate moduli or factors.
- Do **not** claim `verification_state = verified` without running the native
  `babelprime-verify` path.
- Factorization completeness (public record) is independent of local verification.
- **RSA-4018 is excluded** until an authentic complete modulus is available in-tree.

The authoritative schema and hashing live in `crates/babelprime-challenge`.
JSON files here are optional exports of the same embedded registry.
