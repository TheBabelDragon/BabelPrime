//! Symbol frequency and ordered-pair distribution diagnostics.

use std::collections::HashMap;

use crate::alphabet::{normalize_final, ALPHABET};
use crate::angelic::{pair_for, AngelicPair};

/// Count of a single ordered pair.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairCount {
    /// The ordered pair.
    pub pair: AngelicPair,
    /// How many times it occurred.
    pub count: usize,
}

/// Analysis report for a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnalysisReport {
    /// Frequency of each alphabet symbol (normalized).
    pub symbol_freq: HashMap<char, usize>,
    /// Ordered-pair distribution for known letters.
    pub pair_counts: Vec<PairCount>,
    /// Total characters examined.
    pub total_chars: usize,
    /// Characters that were alphabet symbols.
    pub alphabet_chars: usize,
}

/// Analyze symbol frequencies and angelic-pair distribution.
pub fn analyze_symbols(text: &str) -> AnalysisReport {
    let mut symbol_freq: HashMap<char, usize> = HashMap::new();
    let mut pair_map: HashMap<AngelicPair, usize> = HashMap::new();
    let mut alphabet_chars = 0usize;

    for c in text.chars() {
        let n = normalize_final(c);
        if ALPHABET.contains(&n) {
            *symbol_freq.entry(n).or_insert(0) += 1;
            alphabet_chars += 1;
            if let Ok(pair) = pair_for(n) {
                *pair_map.entry(pair).or_insert(0) += 1;
            }
        }
    }

    let mut pair_counts: Vec<PairCount> = pair_map
        .into_iter()
        .map(|(pair, count)| PairCount { pair, count })
        .collect();
    pair_counts.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.pair.cmp(&b.pair)));

    AnalysisReport {
        symbol_freq,
        pair_counts,
        total_chars: text.chars().count(),
        alphabet_chars,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty() {
        let r = analyze_symbols("");
        assert_eq!(r.total_chars, 0);
        assert!(r.symbol_freq.is_empty());
    }

    #[test]
    fn simple_hebrew() {
        let r = analyze_symbols("אבא");
        assert_eq!(r.alphabet_chars, 3);
        assert_eq!(r.symbol_freq.get(&'א'), Some(&2));
        assert_eq!(r.symbol_freq.get(&'ב'), Some(&1));
        assert!(!r.pair_counts.is_empty());
    }

    #[test]
    fn ignores_unknown() {
        let r = analyze_symbols("A1😂");
        assert_eq!(r.alphabet_chars, 0);
        assert_eq!(r.total_chars, 3);
    }
}
