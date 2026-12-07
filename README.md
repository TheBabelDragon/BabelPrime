# BabelPrime

Arbitrary-precision integer factorization, primality testing, and elliptic-curve research engine.

## Elliptic-curve foundation (v0.3)

`babelprime-curve` provides research-grade short-Weierstrass arithmetic:

- Probable-prime field moduli via Miller–Rabin (deterministic seed for reproducibility;
  optional randomized path for external moduli). Probable primes are **not** upgraded to proven primes.
- Private curve parameters; construction always validates modulus + nonsingularity.
- Jacobian group operations (add, double, scalar mul) — **not** constant-time.
- secp256k1 SEC 2 parameters, generator validation, and known-answer tests.
- ECDLP **instance validation** schema (no solver in v0.3).

CLI:

```
babelprime curve info --curve secp256k1
babelprime curve validate --curve secp256k1 <x> <y>
babelprime curve multiply --curve secp256k1 <scalar>
babelprime curve check-subgroup --curve secp256k1 <x> <y>
```

**Not provided:** production ECDLP solvers, constant-time crypto, wallets, or secp256k1 private-key recovery claims.
Integer factorization and ECDLP remain separate subsystems.
