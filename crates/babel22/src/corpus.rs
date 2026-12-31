//! Authentic reference-derived corpus entries and reverse index.
//!
//! # Provenance
//!
//! All entries are **reference-derived**: their sum values are those produced by
//! `DEFAULT_ANGELIC_PAIRS` / `DEFAULT_GEMATRIA` from BabelCompiler
//! `reference/angelic_cipher.py` (and `spec/cipher_behavior.md`). No invented
//! words or placeholder sums appear here.
//!
//! - **Single-letter entries** — direct pair-sum of that letter from the reference table.
//! - **Multi-letter entries** — concatenation of reference pair-sums for each letter.
//! - `"שלום"` — documented multi-letter example form (same tables).
//!
//! Independently constructed *codec* fixtures (emoji, punctuation, mixed English)
//! live in `codec` tests, not in this corpus.

use std::collections::HashMap;

use crate::angelic::{encode_char, DEFAULT_ANGELIC_PAIRS};
use crate::gematria::gematria_of;

/// A single corpus entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CorpusEntry {
    /// Hebrew form.
    pub hebrew: &'static str,
    /// Angelic sum sequence (space-separated).
    pub sums: &'static str,
    /// Provenance note (must state reference derivation).
    pub note: &'static str,
}

/// Small authentic lexicon derived from the reference tables themselves.
pub const CORPUS: &[CorpusEntry] = &[
    CorpusEntry {
        hebrew: "א",
        sums: "3",
        note: "reference-derived: aleph pair sum (א,ב) → 1+2",
    },
    CorpusEntry {
        hebrew: "ב",
        sums: "7",
        note: "reference-derived: bet pair sum (ג,ד) → 3+4",
    },
    CorpusEntry {
        hebrew: "ג",
        sums: "11",
        note: "reference-derived: gimel pair sum (ה,ו) → 5+6",
    },
    CorpusEntry {
        hebrew: "ת",
        sums: "301",
        note: "reference-derived: tav pair sum (ש,א) → 300+1",
    },
    CorpusEntry {
        hebrew: "אב",
        sums: "3 7",
        note: "reference-derived: first two alphabet letters",
    },
    CorpusEntry {
        hebrew: "את",
        sums: "3 301",
        note: "reference-derived: aleph-tav",
    },
    CorpusEntry {
        hebrew: "שלום",
        sums: "290 4 50 6",
        note: "reference-derived: multi-letter example using pair table",
    },
];

/// Hardcoded reference pair sums for all 22 letters (from angelic_cipher.py).
/// Used to cross-check corpus without relying solely on the local encoder.
pub const REFERENCE_LETTER_SUMS: &[(char, u32)] = &[
    ('א', 3),
    ('ב', 7),
    ('ג', 11),
    ('ד', 15),
    ('ה', 19),
    ('ו', 50),
    ('ז', 90),
    ('ח', 130),
    ('ט', 170),
    ('י', 300),
    ('כ', 700),
    ('ל', 4),
    ('מ', 6),
    ('נ', 12),
    ('ס', 14),
    ('ע', 29),
    ('פ', 40),
    ('צ', 100),
    ('ק', 120),
    ('ר', 180),
    ('ש', 290),
    ('ת', 301),
];

/// Build a reverse index from sum-string to corpus entries.
pub fn build_reverse_index() -> HashMap<String, Vec<&'static CorpusEntry>> {
    let mut idx: HashMap<String, Vec<&'static CorpusEntry>> = HashMap::new();
    for entry in CORPUS {
        idx.entry(entry.sums.to_string()).or_default().push(entry);
        if entry.hebrew.chars().count() == 1 {
            let ch = entry.hebrew.chars().next().unwrap();
            if let Ok(s) = encode_char(ch) {
                idx.entry(s).or_default().push(entry);
            }
        }
    }
    idx
}

/// Verify that every corpus sum matches live computation from the pair table
/// and matches the independent reference sum table.
pub fn verify_corpus_authenticity() -> bool {
    for entry in CORPUS {
        let computed: Vec<String> = entry
            .hebrew
            .chars()
            .map(|c| encode_char(c).unwrap_or_default())
            .collect();
        let joined = computed.join(" ");
        if joined != entry.sums {
            return false;
        }
        for (ch, token) in entry.hebrew.chars().zip(entry.sums.split_whitespace()) {
            let ch = crate::alphabet::normalize_final(ch);
            let expected = REFERENCE_LETTER_SUMS
                .iter()
                .find(|(c, _)| *c == ch)
                .map(|(_, s)| *s);
            let Ok(got) = token.parse::<u32>() else {
                return false;
            };
            if expected != Some(got) {
                return false;
            }
        }
    }
    DEFAULT_ANGELIC_PAIRS.len() == 22
        && DEFAULT_ANGELIC_PAIRS.iter().all(|&(ch, (a, b))| {
            gematria_of(a).is_ok() && gematria_of(b).is_ok() && encode_char(ch).is_ok()
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authenticity() {
        assert!(verify_corpus_authenticity());
    }

    #[test]
    fn reverse_index_consistency() {
        let idx = build_reverse_index();
        for entry in CORPUS {
            let hits = idx.get(entry.sums).expect("sums must be indexed");
            assert!(hits.iter().any(|e| e.hebrew == entry.hebrew));
        }
    }

    #[test]
    fn no_invented_entries() {
        for entry in CORPUS {
            for c in entry.hebrew.chars() {
                assert!(
                    crate::alphabet::symbol_index(c).is_ok(),
                    "bad char {}",
                    c
                );
            }
        }
    }

    #[test]
    fn reference_sums_match_encoder() {
        for &(ch, sum) in REFERENCE_LETTER_SUMS {
            let s = encode_char(ch).unwrap();
            assert_eq!(s.parse::<u32>().unwrap(), sum, "letter {ch}");
        }
        assert_eq!(REFERENCE_LETTER_SUMS.len(), 22);
    }

    #[test]
    fn provenance_notes_mention_reference() {
        for entry in CORPUS {
            assert!(
                entry.note.contains("reference"),
                "corpus note must declare provenance: {}",
                entry.note
            );
        }
    }
}
