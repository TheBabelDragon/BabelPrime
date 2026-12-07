# BabelPrime

Classical integer factorization research toolkit in Rust.

## Features

- Trial division, perfect-power detection, GCD / modular arithmetic
- Miller–Rabin probable-prime testing with seed-controlled bases
- Pollard rho and Pollard p−1 (Stage 1)
- **ECM Stage 1** (Montgomery X:Z, Suyama curves, mid-curve resume)
- **ECM Stage 2** (prime-by-prime Montgomery ladder, B2 bound, batched GCD with isolation; correctness-first, not BSGS)
- Authenticated checkpoints (HMAC-SHA-256) with integrity-only legacy mode
- CLI resource controls: operation budget, timeout, checkpoints

## Build

```bash
cargo build --workspace --release
cargo test --workspace --all-features
```

## Example

```bash
# Factor with ECM Stage 1 + Stage 2 and optional checkpoint
cargo run -p babelprime-api --release -- factor 455839 \
  --ecm-b1 20 --ecm-b2 800 --seed 1
```

See `docs/ALGORITHMS.md`, `docs/ARCHITECTURE.md`, and `docs/SECURITY.md` for details.
