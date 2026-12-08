# Security

## Design principles

- No network execution by default. The core is a pure computational library.
- No unbounded worker spawning. Recursion depth and operation budgets are explicit.
- No hidden fallback behavior. Unimplemented algorithms are never silently substituted.
- No silent integer truncation. All integers are carried as arbitrary-precision values and serialized in full decimal form.
- No false primality claims. Probable primes are labelled as such with round counts and error-bound estimates.
- No fabricated completion results. Partial and incomplete outcomes are first-class and cannot be misinterpreted as complete factorizations.
- All external string inputs are validated before conversion to integers.

## Checkpoint integrity and authenticity

- **Integrity (SHA-256)** detects accidental corruption and truncated writes. It does **not** authenticate authorship.
- **Authenticity (HMAC-SHA-256)** is optional and explicit. When `checkpoint_auth=required`, restore fails unless a valid MAC under a known key id is present.
- Key material is provisioned via `BABELPRIME_CHECKPOINT_KEY` or `BABELPRIME_CHECKPOINT_KEY_FILE` only. Keys are never accepted as CLI arguments and are never written into checkpoint files, logs, or error messages.
- Integrity-only checkpoints are never silently treated as authenticated.
- HMAC authenticates only when the key is protected and provisioned securely by the operator.

## Threat model (v0.4)

BabelPrime is a research and verification tool, not a cryptographic boundary. It does not protect against:

- maliciously crafted job configurations that exhaust resources (timeouts and budgets mitigate this),
- side-channel leakage from the host process,
- compromise of the host or the language runtime,
- an adversary who can rewrite both payload and integrity digest without a secret MAC key (use authenticated mode).

Users who treat factorization results as security-critical must independently re-verify them with the supplied verification crate (or an independent implementation of the same checks).

## Dependency policy

Core crates depend only on well-known, widely audited crates (`num-bigint`, `serde`, `rand`/`rand_chacha`, `thiserror`, `sha2`, `hmac`, `subtle`). Optional CLI dependencies are isolated in `babelprime-api`.
