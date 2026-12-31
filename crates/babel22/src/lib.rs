//! Babel22 / Ultimate Angelic Cipher v0.1
//!
//! Independent engine crate. Does not alter BabelPrime factorization,
//! checkpoint formats, or public APIs.
//!
//! Modules:
//! - [`alphabet`] — canonical 22-symbol Hebrew order with final-form normalization
//! - [`base22`] — length-preserving positional base-22 byte codec
//! - [`angelic`] — exact `DEFAULT_ANGELIC_PAIRS` from the Ultimate Angelic Cipher reference
//! - [`gematria`] — forward values and reverse lookup by sum
//! - [`analysis`] — frequency / pair distribution diagnostics
//! - [`codec`] — stable reversible text/byte interfaces
//! - [`corpus`] — small authentic test corpus + reverse index
//! - [`triad_field`] — exploratory 72-triad complex lattice simulation
//! - [`numerical_verification`] — independent numerical checks and documentation

#![deny(missing_docs)]

pub mod alphabet;
pub mod analysis;
pub mod angelic;
pub mod base22;
pub mod codec;
pub mod corpus;
pub mod gematria;
pub mod numerical_verification;
pub mod triad_field;

pub use alphabet::{
    normalize_final, symbol_at, symbol_index, AlphabetError, ALPHABET, ALPHABET_LEN,
};
pub use analysis::{analyze_symbols, AnalysisReport, PairCount};
pub use angelic::{
    decode_value, encode_char, encode_text, pair_for, AngelicError, AngelicPair,
    DEFAULT_ANGELIC_PAIRS,
};
pub use base22::{decode_base22, encode_base22, Base22Error, BASE22_VERSION};
pub use codec::{
    decode_bytes, decode_text, encode_angelic_char, encode_angelic_only, encode_angelic_strict,
    encode_bytes, encode_text_utf8, normalize_hebrew_finals, transliterate_english_to_hebrew,
    CodecError, CodecFrame,
};
pub use corpus::{
    build_reverse_index, verify_corpus_authenticity, CorpusEntry, CORPUS, REFERENCE_LETTER_SUMS,
};
pub use gematria::{
    gematria_of, reverse_lookup, reverse_lookup_all, GematriaError, DEFAULT_GEMATRIA,
};

pub use triad_field::{
    amplitude_phase_from_gematria, run_simulation, text_gematria, Complex, DominantNode,
    SimulationConfig, SimulationResult, TriadField, DEFAULT_ALPHA, DEFAULT_BETA, DEFAULT_GAMMA,
    DEFAULT_PERTURB_STRENGTH, DEFAULT_STEPS, FIELD_COLS, FIELD_ROWS, TRIADS, TRIAD_COUNT,
};

pub use numerical_verification::{reference_entropy, reference_polar, reference_variance};
