//! Versioned RSA challenge registry for BabelPrime.
//!
//! # Design principles
//!
//! - **Authentic data only**: classic moduli from published RSA Factoring Challenge numbers.
//! - **No fabricated factors**: published factor lists carry external provenance only.
//! - **Separate states**: factorization completeness vs local verification_state.
//! - **Integrity**: SHA-256 over canonical entry and manifest payloads.
//! - **RSA-4018**: excluded unless an authentic complete modulus is present in-tree.
//!
//! Native engines remain authoritative; this crate does not factor in the browser.

#![deny(missing_docs)]

include!("registry_body.rs");

#[cfg(test)]
include!("registry_tests.rs");
