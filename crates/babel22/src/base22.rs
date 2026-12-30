//! Versioned, deterministic, reversible positional base-22 byte encoding
//! with explicit framing and length preservation (including leading zeros).

use thiserror::Error;

use crate::alphabet::{symbol_at, symbol_index, ALPHABET_LEN};

/// Codec version byte (ASCII '1').
pub const BASE22_VERSION: u8 = b'1';

/// Errors from base-22 operations.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum Base22Error {
    /// Unsupported version.
    #[error("unsupported base22 version: {0}")]
    UnsupportedVersion(u8),
    /// Malformed frame.
    #[error("malformed base22 frame: {0}")]
    Malformed(&'static str),
    /// Symbol not in alphabet.
    #[error("invalid base22 symbol: {0:?}")]
    InvalidSymbol(char),
}

/// Encode arbitrary bytes into a versioned base-22 frame.
///
/// Frame format (UTF-8 text):
///   `B22` + version_char + length_decimal + `:` + symbols
///
/// Length is the original byte count so leading zero bytes and empty input
/// are preserved exactly on decode.
pub fn encode_base22(data: &[u8]) -> String {
    let mut out = String::from("B22");
    out.push(BASE22_VERSION as char);
    out.push_str(&data.len().to_string());
    out.push(':');

    if data.is_empty() {
        return out;
    }

    let mut n = num_from_bytes(data);
    let mut digits = Vec::new();
    if n == 0 {
        digits.push(0u8);
    } else {
        while n > 0 {
            let rem = (n % ALPHABET_LEN as u128) as u8;
            digits.push(rem);
            n /= ALPHABET_LEN as u128;
        }
        digits.reverse();
    }

    for d in digits {
        out.push(symbol_at(d as usize).unwrap());
    }
    out
}

/// Decode a base-22 frame back to the original bytes (length-preserving).
pub fn decode_base22(frame: &str) -> Result<Vec<u8>, Base22Error> {
    if !frame.starts_with("B22") {
        return Err(Base22Error::Malformed("missing B22 magic"));
    }
    let rest = &frame[3..];
    if rest.is_empty() {
        return Err(Base22Error::Malformed("missing version"));
    }
    let version = rest.as_bytes()[0];
    if version != BASE22_VERSION {
        return Err(Base22Error::UnsupportedVersion(version));
    }
    let after_ver = &rest[1..];
    let colon = after_ver
        .find(':')
        .ok_or(Base22Error::Malformed("missing length colon"))?;
    let len_str = &after_ver[..colon];
    let len: usize = len_str
        .parse()
        .map_err(|_| Base22Error::Malformed("invalid length"))?;
    let symbols = &after_ver[colon + 1..];

    if len == 0 {
        if !symbols.is_empty() {
            return Err(Base22Error::Malformed("empty length but symbols present"));
        }
        return Ok(Vec::new());
    }

    let mut n: u128 = 0;
    for c in symbols.chars() {
        let idx = symbol_index(c).map_err(|_| Base22Error::InvalidSymbol(c))?;
        n = n
            .checked_mul(ALPHABET_LEN as u128)
            .and_then(|x| x.checked_add(idx as u128))
            .ok_or(Base22Error::Malformed("integer overflow"))?;
    }

    let mut bytes = num_to_be_bytes(n);
    if bytes.len() < len {
        let mut padded = vec![0u8; len - bytes.len()];
        padded.extend_from_slice(&bytes);
        bytes = padded;
    } else if bytes.len() > len {
        bytes = bytes[bytes.len() - len..].to_vec();
    }
    Ok(bytes)
}

fn num_from_bytes(data: &[u8]) -> u128 {
    let mut n: u128 = 0;
    for &b in data {
        n = (n << 8) | b as u128;
    }
    n
}

fn num_to_be_bytes(mut n: u128) -> Vec<u8> {
    if n == 0 {
        return vec![0];
    }
    let mut v = Vec::new();
    while n > 0 {
        v.push((n & 0xff) as u8);
        n >>= 8;
    }
    v.reverse();
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_roundtrip() {
        let enc = encode_base22(&[]);
        assert!(enc.starts_with("B2210:"));
        assert_eq!(decode_base22(&enc).unwrap(), Vec::<u8>::new());
    }

    #[test]
    fn leading_zeros() {
        let data = vec![0u8, 0, 1, 2];
        let enc = encode_base22(&data);
        let dec = decode_base22(&enc).unwrap();
        assert_eq!(dec, data);
    }

    #[test]
    fn simple_bytes() {
        let data = b"Hi";
        let enc = encode_base22(data);
        assert_eq!(decode_base22(&enc).unwrap(), data);
    }

    #[test]
    fn malformed() {
        assert!(decode_base22("").is_err());
        assert!(decode_base22("B22").is_err());
        assert!(decode_base22("B22X0:").is_err());
        assert!(decode_base22("B221abc:").is_err());
    }
}
