# Algorithms (v0.4)

## Operational

### Trial division
Deterministic search for factors up to a configurable bound. Used both for small complete factorizations and as a first stage for larger inputs.

### Perfect-power detection
Tests whether n = a^b for b ≥ 2 by searching integer roots from the largest plausible exponent downward. When found, the base is factored and exponents are multiplied.

### GCD & modular arithmetic
Standard binary GCD, extended GCD, modular inverse, and modular exponentiation. All operations are exact.

### Miller–Rabin
Probable-prime test with explicit rounds and a seed-controlled base generator (ChaCha20). Small inputs fall back to deterministic trial division and are reported as `ProvenPrime`. Larger inputs that survive the configured rounds are reported as `ProbablePrime` together with an error-bound estimate in bits. A composite witness yields `Composite`.

### Pollard rho
Classic Pollard rho with a quadratic iterator and GCD steps. The constant and starting point are derived from a reproducible seed. Bounded by the job operation budget and timeout.

### Pollard p−1
Stage-1 only. Accumulates a^k! (approximately) up to a smoothness bound derived from the trial bound. Returns a non-trivial factor when the smoothness condition is met.

### ECM Stage 1
Lenstra ECM using Montgomery curves in projective (X:Z) coordinates with Suyama parametrization. Curve parameters are derived deterministically from the job seed and curve index. Stage-1 bound B1 and curve count are configurable. Factor detection uses `gcd(Z, n)` after the stage-1 scalar multiplication. Operation budgets and wall-clock timeouts are honoured.

**Checkpoints:**
- **Curve-boundary** — after each completed curve (legacy-compatible).
- **Mid-curve** — inside Stage-1 scalar multiplication at a configurable operation interval. Resume continues at the next unprocessed scalar bit with full validation of modulus, curve parameters, seed, B1/B2, scalar identity, stage, and algorithm version. No arithmetic step is replayed or skipped.

### ECM Stage 2

After Stage 1 produces residual point `Q = [k]P` with
`k = ∏_{p≤B1} p^{⌊log_p B1⌋}`, Stage 2 searches primes `q ∈ (B1, B2]`.

**Implemented algorithm (prime-by-prime Montgomery ladder):**

1. Enumerate primes strictly in `(B1, B2]` **incrementally** (no full prime list allocation).
2. For each prime `q`, compute `R = [q]Q` using the Montgomery ladder. Every differential addition receives a correct difference point. The ladder is **interruptible and resumable** at bit granularity (mid-prime checkpoints store `r0`, `r1`, and `next_bit`).
3. Accumulate the product of `Z(R)` coordinates modulo `n` in a fixed-size batch.
4. Periodically compute `gcd(acc, n)`. A nontrivial proper divisor is a Stage-2 factor.
5. If a batch GCD equals `n`, isolate individual `Z` terms by pairwise GCD.

Requires `B2 > B1`. Resource limits: `max_b1` / `max_b2` (defaults 1e6 / 1e7). Sieve memory is bounded. All loops honour operation budget and timeout.

This is a **correctness-first** classical Stage 2. It is slower than an optimised Brent–Suyama BSGS table and is **not** a BSGS implementation.

Outcomes distinguish Stage-1 factor, Stage-2 factor, no factor, interrupted, and invalid configuration.

### Quadratic Sieve (correctness-first, v0.1)

Single-polynomial QS (`babelprime-qs`), **opt-in** via `FactorJobConfig::enable_qs` / CLI `--qs` (disabled by default).

- **Factor base:** primes p for which `(n/p) = 1` (Legendre), with square roots via Tonelli–Shanks.
- **Relations:** exact smoothness trial division over the factor base (not a logarithmic sieve). Signed relations are retained.
- **Linear algebra:** GF(2) dependency search (`babelprime-linear-algebra`) over the relation matrix.
- **Factor extraction:** only after verifying `X² ≡ Y² (mod n)` exactly; candidates are `gcd(|X±Y|, n)`. Trivial factors (1 or n) and non-divisors are rejected.
- **Resources:** operation budget and optional wall-clock deadline enforced during collection; allocation bounds on factor-base size and relation count.

Out of scope for v0.1: multi-polynomial QS, log-sieve filtering, large-prime variants.

### Truncatable prime chains (v0.1)

BabelPrime can discover and verify **left-truncatable** (LTP), **right-truncatable** (RTP), and **bidirectionally truncatable** (BTP) primes via `babelprime-truncatable` (independently testable; re-exported from `babelprime-core`).

**Definitions**

- **Left-truncatable:** every successive left-truncated suffix is prime (e.g. 317 → 17 → 7).
- **Right-truncatable:** every successive right-truncated prefix is prime (e.g. 3797 → 379 → 37 → 3).
- **Bidirectional:** both properties hold.

Leading zeros are rejected for multi-digit representations. Single-digit primes {2,3,5,7} are the seeds for generation.

**Primality policy**

All primality claims reuse `babelprime-primality::miller_rabin`. `ProvenPrime` is only claimed after complete trial division up to √n (or n = 2). Miller–Rabin probable-prime results are never labelled as formal proofs.

**Data structures**

- `PrimeChain` — original value, classification, truncation steps with evidence.
- `PrimeProof` — value + `PrimalityEvidence` with explicit proven/probable distinction.
- `SequenceIndex` — enumerated chains with filters by digit count, direction, chain length, and base.

**Numeral bases**

Interfaces accept a `NumeralBase` enum. Only decimal is production-supported in v0.1; the design permits future base-N exploration without API breakage.

**Generation**

LTP generation prepends digits 1–9 to known LTPs. RTP generation appends digits 0–9 and retains only those that remain fully right-truncatable. Enumeration is deterministic for a fixed `TruncatableConfig` (MR rounds + seed).

### Recursive decomposition
After each non-trivial factor is found it is divided out completely (all powers). The cofactor and, when necessary, the factor itself are re-submitted to the dispatcher.

## Checkpoint authenticity

Checkpoints always carry a SHA-256 **integrity** digest (corruption detection). Optional **HMAC-SHA-256 authenticity** binds the full canonical envelope to a secret key provisioned via `BABELPRIME_CHECKPOINT_KEY` (env) or `BABELPRIME_CHECKPOINT_KEY_FILE` (file). Key material is never accepted on CLI arguments and is never serialized into the checkpoint. Integrity-only checkpoints are never silently treated as authenticated.

`FactorJobConfig::config_hash` covers algorithmic settings only (seed, algorithm enables/bounds, auth mode). Runtime limits `timeout_ms` and `operation_budget` are excluded so a checkpoint written under a tight interrupt budget can be resumed with a larger budget under the same algorithm configuration.

## Not operational (stubs only)

- General Number Field Sieve
- Distributed relation collection
- Quantum order-finding

These will never be reported as used in `algorithms_used` until implemented and tested.

## Complexity honesty

- Primality testing is in P (AKS) and practical with Miller–Rabin + deterministic witnesses for moderate sizes.
- General-purpose classical integer factorization has no known polynomial-time algorithm. The best general methods are subexponential (GNFS). BabelPrime’s classical algorithms remain exponential in the bit length of the smallest prime factor for the hard case; ECM Stage 1/2 improves the practical constant for medium-sized factors relative to pure Pollard methods. The correctness-first QS is intended for moderate composites and research verification, not production-scale RSA moduli.
