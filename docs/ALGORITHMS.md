# Algorithms

## Trial division and perfect powers

Classical trial division up to a configurable bound, plus perfect-power detection via integer nth-root search.

## Miller–Rabin

Seed-controlled bases. ProvenPrime only after complete trial screening up to √n (or n = 2). ProbablePrime is never upgraded to ProvenPrime.

## Pollard rho and p−1

Classical Stage-1 methods with operation budgets and deterministic seeds.

## ECM Stage 1 / Stage 2

Montgomery X:Z arithmetic, Suyama curves, mid-curve resume. Stage 2 is prime-by-prime ladder with batched GCD (correctness-first).

## Quadratic Sieve (correctness-first, v0.1)

Single-polynomial QS with GF(2) dependency search. Factor-base via Legendre/Tonelli–Shanks. Relation collection uses **exact smoothness trial division** (not a logarithmic sieve). Dependencies produce candidates via gcd(|X±Y|, n) after exact square check. Budget and optional deadline enforced during collection. Out of scope: multi-polynomial and log-sieve filtering.

## Truncatable prime chains (v0.1)

BabelPrime can discover and verify **left-truncatable** (LTP), **right-truncatable** (RTP), and **bidirectionally truncatable** (BTP) primes.

### Definitions

- **Left-truncatable**: every successive left-truncated suffix is prime (e.g. 317 → 17 → 7).
- **Right-truncatable**: every successive right-truncated prefix is prime (e.g. 3797 → 379 → 37 → 3).
- **Bidirectional**: both properties hold.

Leading zeros are rejected for multi-digit representations. Single-digit primes {2,3,5,7} are the seeds for generation.

### Primality policy

All primality claims reuse `babelprime-primality::miller_rabin`. ProvenPrime is only claimed after complete trial division up to √n (or n = 2). Miller–Rabin probable-prime results are never labelled as formal proofs.

### Data structures

- `PrimeChain` — original value, classification, truncation steps with evidence.
- `PrimeProof` — value + `PrimalityEvidence` with explicit proven/probable distinction.
- `SequenceIndex` — enumerated chains with filters by digit count, direction, chain length, and base.

### Numeral bases

Interfaces accept a `NumeralBase` enum. Only decimal is production-supported in v0.1; the design permits future base-N exploration without API breakage.

### Generation

LTP generation prepends digits 1–9 to known LTPs. RTP generation appends digits 0–9 and retains only those that remain fully right-truncatable. Enumeration is deterministic for a fixed `TruncatableConfig` (MR rounds + seed).
