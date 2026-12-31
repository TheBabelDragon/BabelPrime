//! Stable text/byte interfaces, reversible decoding, validation, and frame format.
//!
//! # Text encoding model
//!
//! `encode_text_utf8` produces [`CodecFrame::AngelicSums`] — a sequence of tokens:
//!
//! - **Alphabet letter** (including final forms, normalized): decimal string of the
//!   angelic pair sum (e.g. `"3"` for א). Final forms encode as their non-final
//!   counterparts (reference normalization).
//! - **English A–Z / digraphs**: transliterated to Hebrew first, then same as above.
//! - **Any other Unicode character** (punctuation, whitespace, digits, emoji,
//!   non-Latin letters, control chars): escaped as `U+HHHH` or `U+HHHHH` /
//!   `U+HHHHHH` (1–6 uppercase hex digits of the scalar value). Never discarded
//!   and never replaced with `?`.
//!
//! Decoding is the inverse: decimal tokens → letter via the unique pair-sum table;
//! `U+…` tokens → the original character. Empty input yields an empty token list.

use thiserror::Error;

use crate::alphabet::{normalize_final, symbol_index};
use crate::angelic::{decode_value, encode_char, encode_text};
use crate::base22::{decode_base22, encode_base22, Base22Error};

/// High-level codec frame kinds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodecFrame {
    /// Token sequence: angelic decimal sums and/or `U+…` Unicode escapes.
    AngelicSums(Vec<String>),
    /// Raw base-22 byte frame.
    Base22(String),
    /// Plain UTF-8 text (pass-through).
    Text(String),
}

/// Codec errors.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum CodecError {
    /// Base22 failure.
    #[error(transparent)]
    Base22(#[from] Base22Error),
    /// Malformed angelic frame.
    #[error("malformed angelic frame: {0}")]
    MalformedAngelic(&'static str),
    /// Decode failure.
    #[error("decode failed: {0}")]
    Decode(String),
}

fn unicode_escape(c: char) -> String {
    format!("U+{:X}", c as u32)
}

fn parse_unicode_escape(token: &str) -> Result<char, CodecError> {
    if !token.starts_with("U+") || token.len() < 3 {
        return Err(CodecError::Decode(format!("invalid unicode escape: {token}")));
    }
    let hex = &token[2..];
    if hex.is_empty() || hex.len() > 6 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(CodecError::Decode(format!("invalid unicode escape: {token}")));
    }
    let cp = u32::from_str_radix(hex, 16)
        .map_err(|_| CodecError::Decode(format!("invalid unicode escape: {token}")))?;
    char::from_u32(cp).ok_or_else(|| CodecError::Decode(format!("invalid codepoint in {token}")))
}

fn is_decimal_sum(token: &str) -> bool {
    !token.is_empty() && token.chars().all(|c| c.is_ascii_digit())
}

/// Transliterate English (and digraphs) to Hebrew form per reference rules.
///
/// Non-English characters are left unchanged (including punctuation, digits,
/// whitespace, emoji). Case is folded only when matching A–Z digraphs/singles;
/// the original character is emitted for everything else.
pub fn transliterate_english_to_hebrew(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    let mut out = String::new();
    let digraphs: &[(&str, &str)] = &[("CH", "ח"), ("SH", "ש"), ("TH", "ת"), ("TS", "צ")];
    let singles: &[(char, &str)] = &[
        ('A', "א"),
        ('B', "ב"),
        ('C', "ג"),
        ('D', "ד"),
        ('E', "ע"),
        ('F', "פ"),
        ('G', "ג"),
        ('H', "ה"),
        ('I', "י"),
        ('J', "י"),
        ('K', "כ"),
        ('L', "ל"),
        ('M', "מ"),
        ('N', "נ"),
        ('O', "ו"),
        ('P', "פ"),
        ('Q', "ק"),
        ('R', "ר"),
        ('S', "ס"),
        ('T', "ט"),
        ('U', "ו"),
        ('V', "ו"),
        ('W', "ו"),
        ('X', "קס"),
        ('Y', "י"),
        ('Z', "ז"),
    ];

    while i < chars.len() {
        if i + 1 < chars.len() {
            let two: String = chars[i..i + 2]
                .iter()
                .map(|c| c.to_ascii_uppercase())
                .collect();
            if let Some((_, heb)) = digraphs.iter().find(|(d, _)| *d == two) {
                out.push_str(heb);
                i += 2;
                continue;
            }
        }
        let c = chars[i];
        let up = c.to_ascii_uppercase();
        if let Some((_, heb)) = singles.iter().find(|(s, _)| *s == up) {
            out.push_str(heb);
        } else {
            out.push(c);
        }
        i += 1;
    }
    out
}

/// Encode UTF-8 text into a reversible token frame.
pub fn encode_text_utf8(text: &str) -> CodecFrame {
    let heb = transliterate_english_to_hebrew(text);
    let mut tokens = Vec::new();
    for c in heb.chars() {
        let normalized = normalize_final(c);
        if symbol_index(normalized).is_ok() {
            match encode_char(normalized) {
                Ok(sum) => tokens.push(sum),
                Err(_) => tokens.push(unicode_escape(c)),
            }
        } else {
            tokens.push(unicode_escape(c));
        }
    }
    CodecFrame::AngelicSums(tokens)
}

/// Decode a token frame back to a Unicode string.
pub fn decode_text(frame: &CodecFrame) -> Result<String, CodecError> {
    match frame {
        CodecFrame::AngelicSums(tokens) => {
            let mut out = String::new();
            for t in tokens {
                if t.is_empty() {
                    return Err(CodecError::Decode(
                        "empty token is not valid; use U+ escapes for non-alphabet".into(),
                    ));
                }
                if t.starts_with("U+") {
                    out.push(parse_unicode_escape(t)?);
                } else if is_decimal_sum(t) {
                    let ch = decode_value(t).map_err(|e| CodecError::Decode(e.to_string()))?;
                    out.push(ch);
                } else {
                    return Err(CodecError::Decode(format!("unrecognized token: {t}")));
                }
            }
            Ok(out)
        }
        CodecFrame::Text(t) => Ok(t.clone()),
        CodecFrame::Base22(_) => Err(CodecError::Decode(
            "cannot decode base22 frame as text".into(),
        )),
    }
}

/// Encode raw bytes via base-22.
pub fn encode_bytes(data: &[u8]) -> CodecFrame {
    CodecFrame::Base22(encode_base22(data))
}

/// Decode a base-22 frame to bytes.
pub fn decode_bytes(frame: &CodecFrame) -> Result<Vec<u8>, CodecError> {
    match frame {
        CodecFrame::Base22(s) => Ok(decode_base22(s)?),
        _ => Err(CodecError::Decode("not a base22 frame".into())),
    }
}

/// Low-level angelic-encode only (empty string for non-alphabet).
pub fn encode_angelic_only(text: &str) -> Vec<String> {
    encode_text(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digraphs_and_x() {
        assert_eq!(transliterate_english_to_hebrew("CH"), "ח");
        assert_eq!(transliterate_english_to_hebrew("SH"), "ש");
        assert_eq!(transliterate_english_to_hebrew("TH"), "ת");
        assert_eq!(transliterate_english_to_hebrew("TS"), "צ");
        assert_eq!(transliterate_english_to_hebrew("X"), "קס");
        assert_eq!(transliterate_english_to_hebrew("chat"), "חאט");
    }

    #[test]
    fn unknown_survive_translit() {
        assert_eq!(transliterate_english_to_hebrew("1!😂"), "1!😂");
    }

    #[test]
    fn empty() {
        let f = encode_text_utf8("");
        assert_eq!(decode_text(&f).unwrap(), "");
        let b = encode_bytes(&[]);
        assert_eq!(decode_bytes(&b).unwrap(), Vec::<u8>::new());
    }

    #[test]
    fn hebrew_roundtrip() {
        let text = "שלום";
        let f = encode_text_utf8(text);
        let decoded = decode_text(&f).unwrap();
        assert_eq!(decoded, "שלומ");
    }

    #[test]
    fn final_forms_encode_as_non_final() {
        for (final_ch, normal) in [('ך', 'כ'), ('ם', 'מ'), ('ן', 'נ'), ('ף', 'פ'), ('ץ', 'צ')] {
            let f = encode_text_utf8(&final_ch.to_string());
            let d = decode_text(&f).unwrap();
            assert_eq!(d, normal.to_string(), "final {final_ch}");
        }
    }

    #[test]
    fn byte_roundtrip() {
        let data = b"\x00\x01\xff";
        let f = encode_bytes(data);
        assert_eq!(decode_bytes(&f).unwrap(), data);
    }

    #[test]
    fn mixed_hebrew_english_punctuation_whitespace() {
        let text = "שלום, Hello!";
        let f = encode_text_utf8(text);
        let d = decode_text(&f).unwrap();
        assert!(!d.contains('?'));
        let f2 = encode_text_utf8(&d);
        let d2 = decode_text(&f2).unwrap();
        assert_eq!(d, d2);
    }

    #[test]
    fn digits_punctuation_emoji_roundtrip() {
        let text = "A1! 😂\t\n.";
        let f = encode_text_utf8(text);
        let d = decode_text(&f).unwrap();
        assert!(!d.contains('?'));
        match &f {
            CodecFrame::AngelicSums(tokens) => {
                assert!(tokens.iter().any(|t| t.starts_with("U+")));
                assert!(tokens.iter().any(|t| is_decimal_sum(t)));
            }
            _ => panic!("expected AngelicSums"),
        }
        assert_eq!(d.chars().filter(|&c| c == '😂').count(), 1);
        assert!(d.contains('!'));
        assert!(d.contains('1'));
        assert!(d.contains('\t'));
        assert!(d.contains('\n'));
        assert!(d.contains('.'));
    }

    #[test]
    fn pure_emoji_and_space_exact() {
        let text = " 😀 ";
        let f = encode_text_utf8(text);
        let d = decode_text(&f).unwrap();
        assert_eq!(d, text);
    }

    #[test]
    fn pure_punctuation_exact() {
        let text = ",.;:!?-_()[]{}";
        let f = encode_text_utf8(text);
        assert_eq!(decode_text(&f).unwrap(), text);
    }

    #[test]
    fn rejects_empty_token_and_bad_escape() {
        let bad = CodecFrame::AngelicSums(vec!["".into()]);
        assert!(decode_text(&bad).is_err());
        let bad2 = CodecFrame::AngelicSums(vec!["U+".into()]);
        assert!(decode_text(&bad2).is_err());
        let bad3 = CodecFrame::AngelicSums(vec!["U+ZZZZ".into()]);
        assert!(decode_text(&bad3).is_err());
        let bad4 = CodecFrame::AngelicSums(vec!["not-a-token".into()]);
        assert!(decode_text(&bad4).is_err());
    }

    #[test]
    fn no_question_mark_placeholder() {
        let text = "hi 🎉 world!";
        let f = encode_text_utf8(text);
        if let CodecFrame::AngelicSums(tokens) = &f {
            assert!(tokens.iter().all(|t| t != "?" && !t.is_empty()));
        }
        let d = decode_text(&f).unwrap();
        assert!(!d.chars().any(|c| c == '?' && !text.contains('?')));
    }
}
