# Architecture

## Goals

- Independently verifiable results
- Resumable, budgeted computation
- Clear separation of algorithms from orchestration
- No silent truncation of large integers
- Honest completeness and primality status

## Crate graph

```
babelprime-api
      │
babelprime-core
      │
      ├── babelprime-factor
      │         ├── babelprime-primality
      │         ├── babelprime-ecm
      │         ├── babelprime-checkpoint
      │         └── babelprime-arithmetic
      ├── babelprime-verify
      │         ├── babelprime-factor
      │         └── babelprime-primality
      ├── babelprime-curve
      └── (re-exports)
```

`babelprime-arithmetic` is the foundation and has no internal BabelPrime dependencies.

## Job model

A factorization job is described by `FactorJobConfig`:

- deterministic seed
- wall-clock timeout
- operation budget
- Miller–Rabin rounds
- trial-division bound
- feature flags for rho / p−1 / ECM
- ECM B1, optional B2, curve count
- checkpoint path, interval, auth mode, key id
- maximum recursion depth

Computation is pure with respect to this configuration. Persistence and distributed orchestration are deliberately outside the core.

## Checkpoint model

- **Integrity**: SHA-256 over the envelope (always).
- **Authenticity** (optional): HMAC-SHA-256 with domain separation; key from env or key file.
- **Granularity**: job-level, ECM curve-boundary, ECM mid-curve scalar-mul.
- Schema version `0.3.0` with migration for `0.2.0` integrity-only envelopes.

## Result ownership

The versioned `FactorizationResult` document is the sole contract between the engine and consumers. Verification is performed by an independent crate that re-checks divisibility, product reconstruction, and primality claims.

## Future backends

Stubs exist for quadratic sieve, GNFS, and quantum order-finding. They return “not available” and are never selected by the dispatcher. ECM Stage 2 is operational.
