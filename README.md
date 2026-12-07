# BabelPrime

**Verifiable arbitrary-precision integer factorization and primality research engine.**

BabelPrime provides a modular classical factorization system with independently verifiable results, algorithm selection under explicit resource budgets, and interfaces for future distributed and quantum backends.

> **Honest scope statement:** BabelPrime does **not** claim polynomial-time classical integer factorization. General-purpose classical factoring remains subexponential (and in practice exponential for hard instances). Primality testing, by contrast, is in P.

## Features (v0.4)

- Arbitrary-precision integers (via `num-bigint`)
- Small-prime trial division (including boundary primes such as 251)
- Perfect-power detection
- GCD and modular arithmetic
- Miller–Rabin probable-prime testing with explicit assurance metadata
- Pollard rho (reproducible seeds, bounded retries)
- Pollard p−1 (underflow-safe)
- **ECM Stage 1** (Montgomery projective arithmetic, Suyama parametrization, deterministic curve seeds, B1 bound, operation budgets)
- **ECM Stage 2** (Brent–Suyama product schedule, B2 bound, batched GCD with isolation)
- Algorithm dispatch with wall-clock timeout and operation budgets
- Recursive factor decomposition
- Versioned, independently verifiable JSON result schema
- Deterministic job configuration and full config hashing
- Independent structural verification crate
- **Job-level, ECM curve-boundary, and mid-curve scalar-mul checkpoint/resume**
- **SHA-256 integrity** and optional **HMAC-SHA-256 authenticity** (key from env/file only)

### Explicitly *not* operational

- Quadratic sieve
- General Number Field Sieve (GNFS)
- Distributed relation collection
- Quantum order-finding backend

Interfaces for later algorithms remain stubs.

## Elliptic-curve foundation (v0.3)

`babelprime-curve` provides research-grade short-Weierstrass arithmetic over probable-prime fields:

- **Prime-modulus policy:** Miller–Rabin at construction (`Curve::new` deterministic seed for reproducibility; optional `Curve::new_randomized`). Probable primes are **never** upgraded to proven primes. Fixed-seed MR is a reproducibility policy, not an independent-random-witness error bound.
- **Private curve parameters:** no unchecked struct literals or `Deserialize` bypass; wire format re-validates via `CurveParamsDto`.
- Jacobian point addition, doubling, and scalar multiplication — **not constant-time**.
- secp256k1 SEC 2 parameters, generator validation, 2G known-answer tests.
- ECDLP **instance validation** schema only (no discrete-log solver).

### Curve CLI

```bash
cargo run -p babelprime-api -- curve info --curve secp256k1
cargo run -p babelprime-api -- curve validate --curve secp256k1 <x> <y>
cargo run -p babelprime-api -- curve multiply --curve secp256k1 <scalar>
cargo run -p babelprime-api -- curve check-subgroup --curve secp256k1 <x> <y>
```

### Explicit non-goals (curve)

- Production ECDLP solvers or practical secp256k1 private-key recovery
- Constant-time / side-channel-safe arithmetic
- Wallet, signing, key storage, or transaction handling

## What the verifier proves

`babelprime-verify` performs **structural reconstruction only**:

- every listed factor divides the input;
- product of factors (× remaining cofactor) equals the input;
- completeness, verification status, and remaining cofactor are consistent;
- complete results do not list composite-status factors.

It does **not** issue primality certificates. Probable primes remain labelled as such. Use `recheck_primality` for an independent Miller–Rabin re-evaluation.

## Architecture ownership

BabelPrime owns factorization, primality testing, arbitrary-precision interfaces for factoring, algorithm selection, job/result schemas, and factorization-specific benchmarking. It does **not** own general execution authorization, typed state frameworks, tensor infrastructure, or other BabelDragon research domains. There are no mandatory dependencies on other BabelDragon repositories.

## Quick start

```bash
# Build (Rust 1.70+)
cargo build --release

# Factor an integer (stdout is always JSON)
cargo run -p babelprime-api -- factor 143
cargo run -p babelprime-api -- factor 0xC27

# Factor with ECM Stage 1 + Stage 2 and optional checkpoint
cargo run -p babelprime-api -- factor 455839 --ecm --ecm-b1 200 --ecm-b2 5000 --ecm-curves 40 --checkpoint /tmp/job.ckpt
cargo run -p babelprime-api -- factor 455839 --ecm --resume /tmp/job.ckpt

# Authenticated checkpoints (key never on argv)
export BABELPRIME_CHECKPOINT_KEY="$(openssl rand -hex 32)"
cargo run -p babelprime-api -- factor 455839 --ecm --checkpoint /tmp/job.ckpt \
  --checkpoint-auth required --checkpoint-key-id primary

# Primality test
cargo run -p babelprime-api -- primality 18446744073709551557

# Verify a result JSON
cargo run -p babelprime-api -- factor 91 | cargo run -p babelprime-api -- verify
```

## Documentation

- [ARCHITECTURE.md](docs/ARCHITECTURE.md)
- [ALGORITHMS.md](docs/ALGORITHMS.md)
- [RESULT_SCHEMA.md](docs/RESULT_SCHEMA.md)
- [SECURITY.md](docs/SECURITY.md)
- [CONTRIBUTING.md](CONTRIBUTING.md)
- [CHANGELOG.md](CHANGELOG.md)

## License

MIT
