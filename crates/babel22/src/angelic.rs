//! Exact DEFAULT_ANGELIC_PAIRS and encode/decode from BabelCompiler reference.

use std::collections::HashMap;

use thiserror::Error;

use crate::alphabet::normalize_final;
use crate::gematria::gematria_of;

/// Ordered pair of Hebrew letters.
pub type AngelicPair = (char, char);

/// Exact pair table from reference/angelic_cipher.py (and cipher_behavior.md).
pub const DEFAULT_ANGELIC_PAIRS: &[(char, AngelicPair)] = &[
    ('א', ('א', 'ב')),
    ('ב', ('ג', 'ד')),
    ('ג', ('ה', 'ו')),
    ('ד', ('ז', 'ח')),
    ('ה', ('ט', 'י')),
    ('ו', ('כ', 'ל')),
    ('ז', ('מ', 'נ')),
    ('ח', ('ס', 'ע')),
    ('ט', ('פ', 'צ')),
    ('י', ('ק', 'ר')),
    ('כ', ('ש', 'ת')),
    ('ל', ('א', 'ג')),
    ('מ', ('ב', 'ד')),
    ('נ', ('ה', 'ז')),
    ('ס', ('ו', 'ח')),
    ('ע', ('ט', 'כ')),
    ('פ', ('י', 'ל')),
    ('צ', ('מ', 'ס')),
    ('ק', ('נ', 'ע')),
    ('ר', ('פ', 'ק')),
    ('ש', ('צ', 'ר')),
    ('ת', ('ש', 'א')),
];

/// Errors from angelic operations.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum AngelicError {
    /// Character has no angelic pair.
    #[error("no angelic pair for {0:?}")]
    NoPair(char),
    /// Sum string does not map to a letter.
    #[error("no letter for sum value {0}")]
    NoLetterForSum(String),
}

fn pair_map() -> HashMap<char, AngelicPair> {
    DEFAULT_ANGELIC_PAIRS.iter().copied().collect()
}

fn sum_to_letter() -> HashMap<String, char> {
    let mut m = HashMap::new();
    for &(ch, (a, b)) in DEFAULT_ANGELIC_PAIRS {
        let sum = gematria_of(a).unwrap() + gematria_of(b).unwrap();
        m.insert(sum.to_string(), ch);
    }
    m
}

/// Return the ordered pair for a letter (final forms accepted).
pub fn pair_for(c: char) -> Result<AngelicPair, AngelicError> {
    let n = normalize_final(c);
    pair_map().get(&n).copied().ok_or(AngelicError::NoPair(c))
}

/// Encode a single character: decimal string of Gematria(pair0)+Gematria(pair1).
pub fn encode_char(c: char) -> Result<String, AngelicError> {
    let (a, b) = pair_for(c)?;
    let sum = gematria_of(a).unwrap() + gematria_of(b).unwrap();
    Ok(sum.to_string())
}

/// Encode text: sequence of sum strings (unknown characters become empty string).
pub fn encode_text(text: &str) -> Vec<String> {
    text.chars()
        .map(|c| encode_char(c).unwrap_or_default())
        .collect()
}

/// Decode a sum string back to the unique letter.
pub fn decode_value(sum: &str) -> Result<char, AngelicError> {
    if sum.is_empty() {
        return Err(AngelicError::NoLetterForSum(sum.to_string()));
    }
    sum_to_letter()
        .get(sum)
        .copied()
        .ok_or_else(|| AngelicError::NoLetterForSum(sum.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn all_22_pairs_and_sums() {
        let expected: &[(char, u32)] = &[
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
        let mut sums = HashSet::new();
        for &(ch, expected_sum) in expected {
            let s = encode_char(ch).unwrap();
            assert_eq!(s.parse::<u32>().unwrap(), expected_sum, "letter {}", ch);
            assert!(sums.insert(expected_sum), "sum {} not unique", expected_sum);
            assert_eq!(decode_value(&s).unwrap(), ch);
        }
        assert_eq!(sums.len(), 22);
    }

    #[test]
    fn pair_table_exact() {
        assert_eq!(pair_for('א').unwrap(), ('א', 'ב'));
        assert_eq!(pair_for('ת').unwrap(), ('ש', 'א'));
        assert_eq!(pair_for('כ').unwrap(), ('ש', 'ת'));
        assert_eq!(pair_for('ך').unwrap(), ('ש', 'ת'));
    }

    #[test]
    fn unknown_char() {
        assert!(pair_for('A').is_err());
        assert!(encode_char('😂').is_err());
        assert_eq!(encode_text("A1😂"), vec!["".to_string(); 3]);
    }

    #[test]
    fn roundtrip_hebrew() {
        let text = "אבגדהוזחטיכלמנסעפצקרשת";
        let encoded = encode_text(text);
        let decoded: String = encoded
            .iter()
            .map(|s| decode_value(s).unwrap())
            .collect();
        assert_eq!(decoded, text);
    }
}
