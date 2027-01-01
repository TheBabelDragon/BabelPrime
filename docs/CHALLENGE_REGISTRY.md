# RSA Challenge Registry (v0.1.0)

Crate: `babelprime-challenge`  
Schema: `REGISTRY_SCHEMA_VERSION = 0.1.0`  
Format: `REGISTRY_FORMAT_VERSION = 0.1.0`

## Goals

- Provide a **versioned, integrity-checked** catalogue of factorization challenges.
- Separate **public-record completeness** from **local verification state**.
- Never fabricate moduli or factors; never claim verified factors without the
  native verifier (`babelprime-verify`).
- Preserve existing factorization engines, checkpoints, CLI, and
  `babelprime.lab.v1` (no browser-side factorization).

## Categories

| Category | Meaning |
|----------|---------|
| `classic` | Authentic RSA Factoring Challenge (or related published) modulus |
| `synthetic` | Deterministic in-repo fixture (tests / demos) |
| `custom` | User-supplied; not claimed authentic |

## States

| Field | Values | Meaning |
|-------|--------|---------|
| `factorization_completeness` | `complete` / `partial` / `unknown` | Whether factors are present in the **public / fixture record** |
| `verification_state` | `verified` / `unverified` / `failed` | Local status under **native** `babelprime-verify` |

A complete public factor list still starts as `verification_state = unverified`
until the independent verifier confirms structural reconstruction.

## Integrity

- Each entry carries `entry_sha256` over a canonical payload that **excludes**
  the checksum field itself.
- The manifest carries `manifest_sha256` over the ordered list of
  `{id, entry_sha256}` pairs.
- Load paths call `verify_manifest` (schema, uniqueness, modulus form, checksums).

## Included data (v0.1.0)

- Synthetic: `syn-15`, `syn-91`, `syn-143-open`, `syn-455839`
- Classic: `rsa-100` (authentic published modulus and factors; verification remains unverified)

**RSA-4018 is not included.** It will not be added unless an authentic complete
modulus is available in-tree.

## API surface (re-exported from `babelprime-core`)

- `default_registry`, `classic_rsa100`, `synthetic_fixtures`
- `build_entry`, `build_manifest`, `verify_manifest`, `verify_entry_checksum`
- `validate_modulus`, `parse_manifest_json`, `load_manifest_path`, `manifest_to_json`
- `find_by_id`, `sha256_hex`

## Tests

Registry-specific coverage:

- schema / default registry
- checksum stability and mismatch detection
- deterministic fixtures and product checks
- malformed modulus (leading zeros)
- duplicate IDs
- factors must divide modulus
- RSA-4018 exclusion
- JSON round-trip
