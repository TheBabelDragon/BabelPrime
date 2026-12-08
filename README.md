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

## BabelPrime Lab (static dashboard)

GitHub Pages dashboard (static assets only):

**https://thebabeldragon.github.io/BabelPrime/**

| Item | Detail |
|------|--------|
| Source tree | [`web/`](web/) |
| Deploy workflow | [`.github/workflows/pages.yml`](.github/workflows/pages.yml) |
| Trigger | Push to `main`, or manual `workflow_dispatch` |
| Contract | Versioned JSON `babelprime.lab.v1` (see `web/js/contract.js`) |

### Supported **browser** operations

- Build and validate a native factor job (request JSON)
- Copy a suggested `cargo run -p babelprime-api …` command
- Paste and **display** structured results
- Lightweight **structural** product check on decimal factor lists (labeled as browser-only; not `babelprime-verify`)

### **Native-only** operations

- All factorization and primality algorithms (trial, rho, p−1, ECM Stage 1/2, Miller–Rabin)
- Checkpoint save/load (integrity-only and HMAC-authenticated)
- Authoritative verification via `babelprime-verify`

The dashboard does **not** load the CLI into WASM and does **not** substitute JavaScript arithmetic for the Rust engine.

### Security & checkpoints

- Do not paste HMAC key material into the dashboard.
- Authenticated checkpoints require a protected key (`BABELPRIME_CHECKPOINT_KEY` / key file) on the native host.
- Native big-integer code is not constant-time; research use only.

### Local dashboard checks

```bash
node web/tests/run.mjs
```

## Build (native)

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
