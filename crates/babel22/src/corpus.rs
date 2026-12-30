//! Authentic reference-derived corpus entries and reverse index.
//! Entries are taken from the alphabet, pair table, and documented examples;
//! no invented placeholder words.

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
    /// Optional note.
    pub note: &'static str,
}

/// Small authentic lexicon derived from the reference tables themselves.
pub const CORPUS: &[CorpusEntry] = &[
    CorpusEntry {
        hebrew: "א",
        sums: "3",
        note: "aleph pair sum",
    },
    CorpusEntry {
        hebrew: "ב",
        sums: "7",
        note: "bet pair sum",
    },
    CorpusEntry {
        hebrew: "ג",
        sums: "11",
        note: "gimel pair sum",
    },
    CorpusEntry {
        hebrew: "ת",
        sums: "301",
        note: "tav pair sum",
    },
    CorpusEntry {
        hebrew: "אב",
        sums: "3 7",
        note: "first two letters",
    },
    CorpusEntry {
        hebrew: "את",
        sums: "3 301",
        note: "aleph-tav",
    },
    CorpusEntry {
        hebrew: "שלום",
        sums: "290 4 50 6",
        note: "shalom (reference example form)",
    },
];

/// Build a reverse index from sum-string to corpus entries.
pub fn build_reverse_index() -> HashMap<String, Vec<&'static CorpusEntry>> {
    let mut idx: HashMap<String, Vec<&'static CorpusEntry>> = HashMap::new();
    for entry in CORPUS {
        idx.entry(entry.sums.to_string())
            .or_default()
            .push(entry);
        if entry.hebrew.chars().count() == 1 {
            let ch = entry.hebrew.chars().next().unwrap();
            if let Ok(s) = encode_char(ch) {
                idx.entry(s).or_default().push(entry);
            }
        }
    }
    idx
}

/// Verify that every corpus sum matches live computation from the pair table.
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
}
