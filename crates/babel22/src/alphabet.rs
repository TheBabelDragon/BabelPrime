//! Canonical 22-letter Hebrew alphabet, indexing, and final-form normalization.

use thiserror::Error;

/// Number of symbols in the canonical alphabet.
pub const ALPHABET_LEN: usize = 22;

/// Canonical 22-letter order (non-final forms).
pub const ALPHABET: [char; ALPHABET_LEN] = [
    'א', 'ב', 'ג', 'ד', 'ה', 'ו', 'ז', 'ח', 'ט', 'י', 'כ', 'ל', 'מ', 'נ', 'ס', 'ע', 'פ', 'צ', 'ק',
    'ר', 'ש', 'ת',
];

/// Final-form letters → non-final equivalents.
const FINAL_TO_NORMAL: &[(char, char)] = &[
    ('ך', 'כ'),
    ('ם', 'מ'),
    ('ן', 'נ'),
    ('ף', 'פ'),
    ('ץ', 'צ'),
];

/// Errors from alphabet operations.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum AlphabetError {
    /// Index out of range.
    #[error("alphabet index out of range: {0}")]
    IndexOutOfRange(usize),
    /// Character is not a recognized alphabet symbol (including finals).
    #[error("not an alphabet symbol: {0:?}")]
    NotInAlphabet(char),
}

/// Return the symbol at the given 0-based index.
pub fn symbol_at(index: usize) -> Result<char, AlphabetError> {
    ALPHABET
        .get(index)
        .copied()
        .ok_or(AlphabetError::IndexOutOfRange(index))
}

/// Return the 0-based index of a (possibly final-form) letter.
pub fn symbol_index(c: char) -> Result<usize, AlphabetError> {
    let normalized = normalize_final(c);
    ALPHABET
        .iter()
        .position(|&x| x == normalized)
        .ok_or(AlphabetError::NotInAlphabet(c))
}

/// Map final-form letters to their non-final counterparts; leave others unchanged.
pub fn normalize_final(c: char) -> char {
    for &(final_form, normal) in FINAL_TO_NORMAL {
        if c == final_form {
            return normal;
        }
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alphabet_len_is_22() {
        assert_eq!(ALPHABET_LEN, 22);
        assert_eq!(ALPHABET.len(), 22);
    }

    #[test]
    fn all_symbols_roundtrip_index() {
        for (i, &ch) in ALPHABET.iter().enumerate() {
            assert_eq!(symbol_at(i).unwrap(), ch);
            assert_eq!(symbol_index(ch).unwrap(), i);
        }
    }

    #[test]
    fn final_forms_normalize() {
        assert_eq!(normalize_final('ך'), 'כ');
        assert_eq!(normalize_final('ם'), 'מ');
        assert_eq!(normalize_final('ן'), 'נ');
        assert_eq!(normalize_final('ף'), 'פ');
        assert_eq!(normalize_final('ץ'), 'צ');
        assert_eq!(normalize_final('א'), 'א');
        assert_eq!(normalize_final('A'), 'A');
    }

    #[test]
    fn final_forms_have_same_index() {
        assert_eq!(symbol_index('ך').unwrap(), symbol_index('כ').unwrap());
        assert_eq!(symbol_index('ם').unwrap(), symbol_index('מ').unwrap());
        assert_eq!(symbol_index('ן').unwrap(), symbol_index('נ').unwrap());
        assert_eq!(symbol_index('ף').unwrap(), symbol_index('פ').unwrap());
        assert_eq!(symbol_index('ץ').unwrap(), symbol_index('צ').unwrap());
    }

    #[test]
    fn out_of_range_and_unknown() {
        assert!(symbol_at(22).is_err());
        assert!(symbol_index('x').is_err());
        assert!(symbol_index('😂').is_err());
    }
}
