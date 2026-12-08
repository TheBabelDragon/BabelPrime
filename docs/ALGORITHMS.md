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

Opt-in via `--qs` / `enable_qs` (default **off**).

Implemented:
- Factor base: 2 plus odd primes `p ≤ B` with Legendre(N/p) ∈ {0,1}
- Modular roots via Tonelli–Shanks
- Polynomial `Q(x) = (⌊√N⌋ + x)² − N` on `[-M, M]`
- Logarithmic sieve scores only select candidates; smoothness always confirmed by exact trial division
- GF(2) dependencies via `babelprime-linear-algebra`
- Factors from `gcd(X ± Y, N)` with exact divisibility checks

**Not** implemented: large-prime variation, MPQS, SIQS, GNFS.
