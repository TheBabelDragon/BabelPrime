//! Versioned, deterministic, reversible positional base-22 byte encoding
//! with explicit framing and length preservation (including leading zeros).
//!
//! Arbitrary-length payloads are supported via big-endian byte-vector arithmetic
//! (no fixed-width integer overflow or silent truncation).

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
/// The length field is the original byte count so leading zero bytes and empty
/// input are preserved exactly on decode. Payload size is unbounded.
pub fn encode_base22(data: &[u8]) -> String {
    let mut out = String::from("B22");
    out.push(BASE22_VERSION as char);
    out.push_str(&data.len().to_string());
    out.push(':');

    if data.is_empty() {
        return out;
    }

    let mut n: Vec<u8> = data.to_vec();
    strip_leading_zeros(&mut n);
    if n.is_empty() {
        out.push(symbol_at(0).unwrap());
        return out;
    }

    let mut digits = Vec::new();
    while !is_zero(&n) {
        let rem = divmod_small(&mut n, ALPHABET_LEN as u32);
        digits.push(rem as u8);
    }
    digits.reverse();

    for d in digits {
        out.push(symbol_at(d as usize).unwrap());
    }
    out
}

/// Decode a base-22 frame back to the original bytes (length-preserving).
///
/// Rejects noncanonical frames: leading zeros in the length field (except `"0"`),
/// whitespace anywhere, empty symbol payload when `len > 0`, payload magnitude
/// larger than the declared length, invalid alphabet symbols, and wrong version.
pub fn decode_base22(frame: &str) -> Result<Vec<u8>, Base22Error> {
    if frame.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(Base22Error::Malformed("whitespace or control character in frame"));
    }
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
    if len_str.is_empty() || !len_str.chars().all(|c| c.is_ascii_digit()) {
        return Err(Base22Error::Malformed("invalid length"));
    }
    if len_str.len() > 1 && len_str.starts_with('0') {
        return Err(Base22Error::Malformed("noncanonical length with leading zeros"));
    }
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

    if symbols.is_empty() {
        return Err(Base22Error::Malformed("missing symbols for non-empty payload"));
    }

    let mut n: Vec<u8> = vec![0];
    for c in symbols.chars() {
        let idx = symbol_index(c).map_err(|_| Base22Error::InvalidSymbol(c))?;
        mul_small(&mut n, ALPHABET_LEN as u32);
        add_small(&mut n, idx as u32);
    }

    strip_leading_zeros(&mut n);
    if n.len() > len {
        return Err(Base22Error::Malformed("payload exceeds declared length"));
    }
    let mut bytes = vec![0u8; len - n.len()];
    bytes.extend_from_slice(&n);
    Ok(bytes)
}

fn strip_leading_zeros(n: &mut Vec<u8>) {
    let first = n.iter().position(|&b| b != 0).unwrap_or(n.len());
    if first > 0 {
        n.drain(0..first);
    }
}

fn is_zero(n: &[u8]) -> bool {
    n.iter().all(|&b| b == 0)
}

fn divmod_small(n: &mut Vec<u8>, divisor: u32) -> u32 {
    debug_assert!((1..=255).contains(&divisor));
    let mut rem: u32 = 0;
    for b in n.iter_mut() {
        let cur = (rem << 8) | (*b as u32);
        *b = (cur / divisor) as u8;
        rem = cur % divisor;
    }
    strip_leading_zeros(n);
    rem
}

fn mul_small(n: &mut Vec<u8>, m: u32) {
    debug_assert!((1..=255).contains(&m));
    let mut carry: u32 = 0;
    for b in n.iter_mut().rev() {
        let prod = (*b as u32) * m + carry;
        *b = (prod & 0xff) as u8;
        carry = prod >> 8;
    }
    while carry > 0 {
        n.insert(0, (carry & 0xff) as u8);
        carry >>= 8;
    }
}

fn add_small(n: &mut Vec<u8>, a: u32) {
    debug_assert!(a < 256);
    let mut carry = a;
    for b in n.iter_mut().rev() {
        let sum = (*b as u32) + carry;
        *b = (sum & 0xff) as u8;
        carry = sum >> 8;
        if carry == 0 {
            return;
        }
    }
    while carry > 0 {
        n.insert(0, (carry & 0xff) as u8);
        carry >>= 8;
    }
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
    fn all_zeros() {
        let data = vec![0u8; 8];
        let enc = encode_base22(&data);
        assert_eq!(decode_base22(&enc).unwrap(), data);
    }

    #[test]
    fn large_payload_roundtrip() {
        let data: Vec<u8> = (0u8..64).collect();
        let enc = encode_base22(&data);
        assert_eq!(decode_base22(&enc).unwrap(), data);
    }

    #[test]
    fn very_large_payload_roundtrip() {
        let data: Vec<u8> = (0..256).map(|i| (i * 7 + 3) as u8).collect();
        let enc = encode_base22(&data);
        assert_eq!(decode_base22(&enc).unwrap(), data);
    }

    #[test]
    fn malformed() {
        assert!(decode_base22("").is_err());
        assert!(decode_base22("B22").is_err());
        assert!(decode_base22("B22X0:").is_err());
        assert!(decode_base22("B221abc:").is_err());
        assert!(decode_base22("B2210:א").is_err());
        assert!(decode_base22("XXXX").is_err());
        assert!(decode_base22(" B2210:").is_err());
        assert!(decode_base22("B2210:\n").is_err() || decode_base22("B2210:\n").is_err());
        assert!(decode_base22("B22101:").is_err());
        assert!(decode_base22("B221001:א").is_err());
    }

    #[test]
    fn invalid_symbol() {
        assert!(decode_base22("B2212:!!").is_err());
        assert!(decode_base22("B2211:A").is_err());
        assert!(decode_base22("B2211: ").is_err());
    }

    #[test]
    fn trailing_and_wrong_version() {
        assert!(decode_base22("B2200:").is_err());
        assert!(decode_base22("B2220:").is_err());
    }

    #[test]
    fn encode_is_canonical_decode() {
        for data in [
            vec![],
            vec![0u8],
            vec![0, 0, 0],
            vec![1, 2, 3],
            (0u8..40).collect::<Vec<_>>(),
        ] {
            let enc = encode_base22(&data);
            let dec = decode_base22(&enc).unwrap();
            assert_eq!(dec, data, "roundtrip {data:?}");
            assert_eq!(encode_base22(&dec), enc);
        }
    }
}
