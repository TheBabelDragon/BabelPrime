//! Stable text/byte interfaces, reversible decoding, validation, and frame format.
//!
//! # Text encoding vs transliteration
//!
//! Two separate transformations are provided:
//!
//! 1. **[`encode_text_utf8`] / [`decode_text`]** — **lossless, reversible** encoding of
//!    arbitrary Unicode text.
//!    - Hebrew alphabet symbols (including final forms) become decimal angelic-sum tokens.
//!      Final forms are normalized to their non-final counterparts on encode; decode yields
//!      the non-final form (reference alphabet identity).
//!    - Every other scalar (English letters, punctuation, whitespace, digits, emoji, …)
//!      becomes a `U+HHHH` escape token.
//!    - **English is not transliterated** on this path. Round-trip holds:
//!      `decode_text(encode_text_utf8(s)) == normalize_hebrew_finals(s)` where only
//!      final-form Hebrew letters change to non-final (all other characters are exact).
//!
//! 2. **[`transliterate_english_to_hebrew`]** — **lossy, irreversible** mapping of English
//!    letters/digraphs to Hebrew letters (reference CH/SH/TH/TS/X rules). This is an
//!    explicit, separately documented transform. Callers who want English → Hebrew →
//!    angelic sums should apply it *before* [`encode_text_utf8`].
//!
//! 3. **[`encode_angelic_only`] / [`encode_angelic_strict`]** — low-level: return `Err` for
//!    unsupported characters (never silently drop).

use thiserror::Error;

use crate::alphabet::{normalize_final, symbol_index};
use crate::angelic::{decode_value, encode_char, AngelicError};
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
    /// Angelic encoding failure.
    #[error(transparent)]
    Angelic(#[from] AngelicError),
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

/// Normalize only final-form Hebrew letters to non-final; leave all other characters unchanged.
pub fn normalize_hebrew_finals(text: &str) -> String {
    text.chars().map(normalize_final).collect()
}

/// Transliterate English (and digraphs) to Hebrew form per reference rules.
///
/// **This is not reversible.** It is an explicit, separate transform from lossless
/// [`encode_text_utf8`]. Digraphs: CH→ח, SH→ש, TH→ת, TS→צ; X→קס; A–Z singles map to
/// fixed Hebrew letters. Non-English characters are left unchanged.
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

/// Lossless Unicode text encoding (see module docs).
///
/// Hebrew alphabet symbols → angelic sum tokens (finals normalized).
/// All other characters → `U+…` escapes. English is **not** transliterated.
pub fn encode_text_utf8(text: &str) -> CodecFrame {
    let mut tokens = Vec::new();
    for c in text.chars() {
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

/// Decode a token frame produced by [`encode_text_utf8`].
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

/// Low-level angelic encoding of a single character: `Ok(sum)` or explicit `Err`.
pub fn encode_angelic_char(c: char) -> Result<String, AngelicError> {
    encode_char(c)
}

/// Low-level angelic encoding: one result per character; never silently drops.
pub fn encode_angelic_only(text: &str) -> Vec<Result<String, AngelicError>> {
    text.chars().map(encode_char).collect()
}

/// Angelic-encode alphabet-only text; `Err` if any character is unsupported.
pub fn encode_angelic_strict(text: &str) -> Result<Vec<String>, AngelicError> {
    text.chars().map(encode_char).collect()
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
    fn hebrew_roundtrip_exact_non_final() {
        let text = "שלומ";
        let f = encode_text_utf8(text);
        assert_eq!(decode_text(&f).unwrap(), text);
    }

    #[test]
    fn hebrew_finals_normalize_on_roundtrip() {
        let text = "שלום";
        let f = encode_text_utf8(text);
        let decoded = decode_text(&f).unwrap();
        assert_eq!(decoded, normalize_hebrew_finals(text));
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
    fn exact_roundtrip_english() {
        let text = "Hello, World!";
        let f = encode_text_utf8(text);
        assert_eq!(decode_text(&f).unwrap(), text);
    }

    #[test]
    fn exact_roundtrip_mixed_no_finals() {
        let text = "Hello שלומ 123!";
        let f = encode_text_utf8(text);
        assert_eq!(decode_text(&f).unwrap(), text);
    }

    #[test]
    fn exact_roundtrip_punctuation_whitespace_digits_emoji() {
        let text = "A1! 😂\t\n.,;:()-_";
        let f = encode_text_utf8(text);
        assert_eq!(decode_text(&f).unwrap(), text);
    }

    #[test]
    fn exact_roundtrip_pure_emoji_space() {
        let text = " 😀 ";
        assert_eq!(decode_text(&encode_text_utf8(text)).unwrap(), text);
    }

    #[test]
    fn exact_roundtrip_pure_punctuation() {
        let text = ",.;:!?-_()[]{}";
        assert_eq!(decode_text(&encode_text_utf8(text)).unwrap(), text);
    }

    #[test]
    fn decode_encode_equals_input_property() {
        let samples = [
            "",
            "abc",
            "Hello",
            "שלומ",
            "את",
            "test 123",
            "emoji 🎉 party!",
            "mixed: שלומ + Hello",
            "\t\n\r",
            "日本語",
        ];
        for s in samples {
            let decoded = decode_text(&encode_text_utf8(s)).unwrap();
            assert_eq!(decoded, s, "failed for {s:?}");
        }
    }

    #[test]
    fn decode_encode_equals_normalized_finals() {
        let s = "שלום";
        let decoded = decode_text(&encode_text_utf8(s)).unwrap();
        assert_eq!(decoded, normalize_hebrew_finals(s));
    }

    #[test]
    fn english_not_transliterated_by_encode_text_utf8() {
        let f = encode_text_utf8("A");
        match &f {
            CodecFrame::AngelicSums(tokens) => {
                assert_eq!(tokens.len(), 1);
                assert_eq!(tokens[0], "U+41");
            }
            _ => panic!("expected AngelicSums"),
        }
        assert_eq!(decode_text(&f).unwrap(), "A");
    }

    #[test]
    fn transliteration_is_separate_api() {
        let t = transliterate_english_to_hebrew("CHAT");
        assert_eq!(t, "חאט");
        let f = encode_text_utf8(&t);
        match &f {
            CodecFrame::AngelicSums(tokens) => {
                assert!(tokens.iter().all(|tok| is_decimal_sum(tok)));
            }
            _ => panic!("expected AngelicSums"),
        }
    }

    #[test]
    fn rejects_empty_token_and_bad_escape() {
        assert!(decode_text(&CodecFrame::AngelicSums(vec!["".into()])).is_err());
        assert!(decode_text(&CodecFrame::AngelicSums(vec!["U+".into()])).is_err());
        assert!(decode_text(&CodecFrame::AngelicSums(vec!["U+ZZZZ".into()])).is_err());
        assert!(decode_text(&CodecFrame::AngelicSums(vec!["not-a-token".into()])).is_err());
    }

    #[test]
    fn angelic_only_errors_on_unsupported() {
        let results = encode_angelic_only("א!");
        assert!(results[0].is_ok());
        assert!(results[1].is_err());
        assert!(encode_angelic_strict("שלומ").is_ok());
        assert!(encode_angelic_strict("hi").is_err());
    }
}
