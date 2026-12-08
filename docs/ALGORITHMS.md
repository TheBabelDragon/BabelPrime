# Algorithms

## Trial division

Odd-trial loop up to a configured bound.

## Perfect power detection

Detects `n = b^e` for small exponents and recurses on the base.

## Miller–Rabin

Probabilistic primality with configurable rounds and seed.

## Pollard rho

Brent-style pollard rho with several random polynomials.

## Pollard p−1

Stage-1 style p−1 with bounded exponents.

## ECM Stage 1 / Stage 2

Lenstra ECM in Montgomery form with Suyama curves; Stage 2 is prime-by-prime Montgomery ladder with batched GCD (see prior ECM documentation).

## Quadratic Sieve (basic, single-polynomial)

Opt-in via `--qs` / `FactorJobConfig::enable_qs` (default **off**).

Implemented:
- Factor base: 2 plus odd primes `p ≤ B` with Legendre(N/p) ∈ {0,1}
- Modular roots via Tonelli–Shanks
- Polynomial `Q(x) = (⌊√N⌋ + x)² − N` on `[-M, M]`
- Logarithmic sieve scores only select candidates; smoothness always confirmed by exact trial division
- Signed exponent parity (sign column) in the GF(2) matrix
- Dependency verification against original relation rows; explicit `X² ≡ Y² (mod N)` before GCD
- Factors from `gcd(X ± Y, N)` with exact divisibility checks

**Not** implemented: large-prime variation, MPQS, SIQS, GNFS.

Resource limits: factor-base bound, sieve interval, max relations, max dependencies, operation budget.

## Checkpoint authenticity

Checkpoints always carry a SHA-256 **integrity** digest (corruption detection). Optional **HMAC-SHA-256 authenticity** binds the full canonical envelope to a secret key provisioned via `BABELPRIME_CHECKPOINT_KEY` (env) or `BABELPRIME_CHECKPOINT_KEY_FILE` (file). Key material is never accepted on CLI arguments and is never serialized into the checkpoint. Integrity-only checkpoints are never silently treated as authenticated.

## Not operational (stubs only)

- General Number Field Sieve
- Distributed relation collection
- Quantum order-finding
- MPQS / SIQS / large-prime variation

These will never be reported as used in `algorithms_used` until implemented and tested.

## Complexity honesty

- Primality testing is in P (AKS) and practical with Miller–Rabin + deterministic witnesses for moderate sizes.
- General-purpose classical integer factorization has no known polynomial-time algorithm. The best general methods are subexponential (GNFS). BabelPrime’s classical algorithms remain exponential in the bit length of the smallest prime factor for the hard case; ECM Stage 1/2 improves the practical constant for medium-sized factors relative to pure Pollard methods.
