# babel22 — Ultimate Angelic Cipher engine v0.1

Independent Rust crate implementing the Babel22 / Ultimate Angelic Cipher computational core.

## Scope

| Module | Role |
|--------|------|
| `alphabet` | Canonical 22-letter order, final-form normalization |
| `base22` | Versioned, length-preserving positional base-22 byte codec |
| `angelic` | Exact `DEFAULT_ANGELIC_PAIRS` from the reference source |
| `gematria` | Forward values + reverse lookup |
| `analysis` | Frequency and pair-distribution diagnostics |
| `codec` | Stable reversible text/byte interfaces |
| `corpus` | Small authentic test corpus + reverse index |

This crate does **not** modify BabelPrime factorization algorithms, checkpoint formats, or public APIs. It is registered as a workspace member but is not a default-member.

## Pair-table source

`DEFAULT_ANGELIC_PAIRS` and `DEFAULT_GEMATRIA` are taken **verbatim** from:

- Repository: [TheBabelDragon/BabelCompiler](https://github.com/TheBabelDragon/BabelCompiler)
- File: `reference/angelic_cipher.py`
- Supporting spec: `spec/cipher_behavior.md`

No pairs were invented, reordered, or derived.

## Build & test

```bash
cargo test -p babel22
cargo fmt --check
cargo test --workspace --all-features   # existing BabelPrime suites must stay green
```

## License

MIT
