//! Stable text/byte interfaces, reversible decoding, validation, and frame format.

use thiserror::Error;

use crate::angelic::{decode_value, encode_text};
use crate::base22::{decode_base22, encode_base22, Base22Error};

/// High-level codec frame kinds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodecFrame {
    /// Angelic sum sequence (comma-separated decimal strings).
    AngelicSums(Vec<String>),
    /// Raw base-22 byte frame.
    Base22(String),
    /// Plain UTF-8 text (pass-through for non-Hebrew).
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

/// Transliterate English (and digraphs) to Hebrew form per reference rules.
pub fn transliterate_english_to_hebrew(text: &str) -> String {
    let upper: String = text.to_uppercase();
    let chars: Vec<char> = upper.chars().collect();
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
            let two: String = chars[i..i + 2].iter().collect();
            if let Some((_, heb)) = digraphs.iter().find(|(d, _)| *d == two) {
                out.push_str(heb);
                i += 2;
                continue;
            }
        }
        let c = chars[i];
        if let Some((_, heb)) = singles.iter().find(|(s, _)| *s == c) {
            out.push_str(heb);
        } else {
            out.push(c);
        }
        i += 1;
    }
    out
}

/// Encode UTF-8 text: first transliterate, then angelic-encode known letters.
pub fn encode_text_utf8(text: &str) -> CodecFrame {
    let heb = transliterate_english_to_hebrew(text);
    let sums = encode_text(&heb);
    CodecFrame::AngelicSums(sums)
}

/// Decode angelic sum sequence back to Hebrew-form string.
pub fn decode_text(frame: &CodecFrame) -> Result<String, CodecError> {
    match frame {
        CodecFrame::AngelicSums(sums) => {
            let mut out = String::new();
            for s in sums {
                if s.is_empty() {
                    out.push('?');
                } else {
                    let ch = decode_value(s).map_err(|e| CodecError::Decode(e.to_string()))?;
                    out.push(ch);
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
        // finals normalize on encode path
        assert_eq!(decoded, "שלומ");
    }

    #[test]
    fn byte_roundtrip() {
        let data = b"\x00\x01\xff";
        let f = encode_bytes(data);
        assert_eq!(decode_bytes(&f).unwrap(), data);
    }
}
