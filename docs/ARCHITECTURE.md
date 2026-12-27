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
      │         ├── babelprime-qs
      │         ├── babelprime-checkpoint
      │         └── babelprime-arithmetic
      ├── babelprime-truncatable
      │         ├── babelprime-primality
      │         └── babelprime-arithmetic
      ├── babelprime-verify
      │         ├── babelprime-factor
      │         └── babelprime-primality
      ├── babelprime-curve
      ├── babelprime-linear-algebra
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
- feature flags for rho / p−1 / ECM / QS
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

## Truncatable prime crate

`babelprime-truncatable` depends only on `babelprime-arithmetic` and `babelprime-primality`. It is re-exported from `babelprime-core`.

No factorization or ECM dependencies. Sequence membership is discovered by enumeration; no hardcoded OEIS tables.

## Future backends

Stubs exist for GNFS and quantum order-finding. They return “not available” and are never selected by the dispatcher. ECM Stage 2 and Quadratic Sieve are operational.
