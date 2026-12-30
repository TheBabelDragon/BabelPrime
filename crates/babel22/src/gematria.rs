//! Canonical gematria values and reverse lookup.

use std::collections::HashMap;

use thiserror::Error;

use crate::alphabet::{normalize_final, ALPHABET};

/// Exact canonical gematria table from BabelCompiler reference.
pub const DEFAULT_GEMATRIA: &[(char, u32)] = &[
    ('א', 1),
    ('ב', 2),
    ('ג', 3),
    ('ד', 4),
    ('ה', 5),
    ('ו', 6),
    ('ז', 7),
    ('ח', 8),
    ('ט', 9),
    ('י', 10),
    ('כ', 20),
    ('ל', 30),
    ('מ', 40),
    ('נ', 50),
    ('ס', 60),
    ('ע', 70),
    ('פ', 80),
    ('צ', 90),
    ('ק', 100),
    ('ר', 200),
    ('ש', 300),
    ('ת', 400),
];

/// Errors from gematria operations.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum GematriaError {
    /// Character has no gematria value.
    #[error("no gematria value for {0:?}")]
    Unknown(char),
    /// Value does not map to any letter.
    #[error("no letter for gematria value {0}")]
    NoLetterForValue(u32),
}

fn table() -> HashMap<char, u32> {
    DEFAULT_GEMATRIA.iter().copied().collect()
}

/// Forward gematria lookup (final forms accepted).
pub fn gematria_of(c: char) -> Result<u32, GematriaError> {
    let n = normalize_final(c);
    table().get(&n).copied().ok_or(GematriaError::Unknown(c))
}

/// Reverse lookup: first letter that has the given value (deterministic order of ALPHABET).
pub fn reverse_lookup(value: u32) -> Result<char, GematriaError> {
    for &ch in &ALPHABET {
        if gematria_of(ch).ok() == Some(value) {
            return Ok(ch);
        }
    }
    Err(GematriaError::NoLetterForValue(value))
}

/// All letters that share the given value (usually one).
pub fn reverse_lookup_all(value: u32) -> Vec<char> {
    ALPHABET
        .iter()
        .filter(|&&ch| gematria_of(ch).ok() == Some(value))
        .copied()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_22_values() {
        let expected: &[(char, u32)] = &[
            ('א', 1),
            ('ב', 2),
            ('ג', 3),
            ('ד', 4),
            ('ה', 5),
            ('ו', 6),
            ('ז', 7),
            ('ח', 8),
            ('ט', 9),
            ('י', 10),
            ('כ', 20),
            ('ל', 30),
            ('מ', 40),
            ('נ', 50),
            ('ס', 60),
            ('ע', 70),
            ('פ', 80),
            ('צ', 90),
            ('ק', 100),
            ('ר', 200),
            ('ש', 300),
            ('ת', 400),
        ];
        for &(ch, v) in expected {
            assert_eq!(gematria_of(ch).unwrap(), v);
        }
    }

    #[test]
    fn final_forms() {
        assert_eq!(gematria_of('ך').unwrap(), 20);
        assert_eq!(gematria_of('ם').unwrap(), 40);
        assert_eq!(gematria_of('ן').unwrap(), 50);
        assert_eq!(gematria_of('ף').unwrap(), 80);
        assert_eq!(gematria_of('ץ').unwrap(), 90);
    }

    #[test]
    fn reverse_unique() {
        for &(ch, v) in DEFAULT_GEMATRIA {
            assert_eq!(reverse_lookup(v).unwrap(), ch);
        }
    }

    #[test]
    fn unknown_and_invalid() {
        assert!(gematria_of('A').is_err());
        assert!(gematria_of('😂').is_err());
        assert!(reverse_lookup(999).is_err());
        assert!(reverse_lookup(0).is_err());
    }
}
