//! Babel22: Hebrew angelic cipher, gematria, and positional base-22 encoding.
//!
//! Systems are kept separate:
//! - Alphabet / final-form normalization
//! - Gematria (letter → value, reverse lookup)
//! - Angelic pair cipher (pair sums)
//! - Positional Base22 byte codec (versioned frames)
//! - Analysis diagnostics
//! - High-level codec (text/bytes)
//! - Reference-derived corpus

#![deny(missing_docs)]

pub mod alphabet;
pub mod analysis;
pub mod angelic;
pub mod base22;
pub mod codec;
pub mod corpus;
pub mod gematria;

pub use alphabet::{
    normalize_final, symbol_at, symbol_index, ALPHABET, ALPHABET_LEN, AlphabetError,
};
pub use analysis::{analyze_symbols, AnalysisReport, PairCount};
pub use angelic::{
    decode_value, encode_char, encode_text, pair_for, AngelicError, AngelicPair, DEFAULT_ANGELIC_PAIRS,
};
pub use base22::{decode_base22, encode_base22, Base22Error, BASE22_VERSION};
pub use codec::{
    decode_bytes, decode_text, encode_angelic_char, encode_angelic_only, encode_angelic_strict,
    encode_bytes, encode_text_utf8, normalize_hebrew_finals, transliterate_english_to_hebrew,
    CodecError, CodecFrame,
};
pub use corpus::{build_reverse_index, verify_corpus_authenticity, CorpusEntry, CORPUS, REFERENCE_LETTER_SUMS};
pub use gematria::{gematria_of, reverse_gematria, GematriaError, DEFAULT_GEMATRIA};
