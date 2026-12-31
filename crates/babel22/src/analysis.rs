//! Symbol frequency and ordered-pair distribution diagnostics.

use std::collections::HashMap;

use crate::alphabet::{normalize_final, symbol_index, ALPHABET, ALPHABET_LEN};

/// Frequency of a single alphabet symbol.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairCount {
    /// Ordered pair of characters.
    pub pair: (char, char),
    /// Occurrence count.
    pub count: usize,
}

/// Analysis report for a text sample.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnalysisReport {
    /// Per-symbol frequency (index 0..22).
    pub symbol_freq: [usize; ALPHABET_LEN],
    /// Ordered pair counts, sorted by count descending then pair ascending.
    pub pair_counts: Vec<PairCount>,
    /// Total characters examined (including non-alphabet).
    pub total_chars: usize,
    /// Count of alphabet characters (after final normalization).
    pub alphabet_chars: usize,
}

/// Analyze symbol frequencies and consecutive ordered pairs over alphabet letters only.
pub fn analyze_symbols(text: &str) -> AnalysisReport {
    let mut symbol_freq = [0usize; ALPHABET_LEN];
    let mut pair_map: HashMap<(char, char), usize> = HashMap::new();
    let mut alphabet_chars = 0usize;
    let mut prev: Option<char> = None;

    for c in text.chars() {
        let n = normalize_final(c);
        if let Ok(idx) = symbol_index(n) {
            symbol_freq[idx] += 1;
            alphabet_chars += 1;
            if let Some(p) = prev {
                *pair_map.entry((p, ALPHABET[idx])).or_insert(0) += 1;
            }
            prev = Some(ALPHABET[idx]);
        } else {
            prev = None;
        }
    }

    let mut pair_counts: Vec<PairCount> =
        pair_map.into_iter().map(|(pair, count)| PairCount { pair, count }).collect();
    pair_counts.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.pair.cmp(&b.pair)));

    AnalysisReport { symbol_freq, pair_counts, total_chars: text.chars().count(), alphabet_chars }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty() {
        let r = analyze_symbols("");
        assert_eq!(r.alphabet_chars, 0);
        assert!(r.pair_counts.is_empty());
    }

    #[test]
    fn simple_hebrew() {
        let r = analyze_symbols("אבא");
        assert_eq!(r.alphabet_chars, 3);
        assert_eq!(r.symbol_freq[0], 2); // aleph
        assert_eq!(r.symbol_freq[1], 1); // bet
        assert!(!r.pair_counts.is_empty());
    }

    #[test]
    fn ignores_unknown() {
        let r = analyze_symbols("א!ב");
        assert_eq!(r.alphabet_chars, 2);
        // pair broken by non-alphabet
        assert!(r.pair_counts.is_empty() || r.pair_counts.iter().all(|p| p.count == 0));
    }
}
