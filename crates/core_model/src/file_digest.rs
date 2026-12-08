use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Bytes in a SHA-256 digest.
pub const FILE_DIGEST_BYTES: usize = 32;

/// The SHA-256 of a file's bytes: what the app recorded for an installed plugin file, so the
/// bytes on disk can be checked against it. Written and read as 64 lowercase hex characters.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct FileDigest([u8; FILE_DIGEST_BYTES]);

/// Text that is not a SHA-256 written as 64 hex characters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidFileDigest;

impl fmt::Display for InvalidFileDigest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("not a SHA-256 written as 64 hex characters")
    }
}

impl std::error::Error for InvalidFileDigest {}

impl FileDigest {
    /// Wraps the 32 bytes of a SHA-256.
    pub fn from_bytes(bytes: [u8; FILE_DIGEST_BYTES]) -> Self {
        Self(bytes)
    }

    /// The 32 bytes.
    pub fn as_bytes(&self) -> &[u8; FILE_DIGEST_BYTES] {
        &self.0
    }

    /// Reads 64 hex characters (either case).
    ///
    /// # Errors
    /// [`InvalidFileDigest`] for any other text.
    pub fn from_hex(text: &str) -> Result<Self, InvalidFileDigest> {
        let (pairs, rest) = text.as_bytes().as_chunks::<2>();
        if !rest.is_empty() || pairs.len() != FILE_DIGEST_BYTES {
            return Err(InvalidFileDigest);
        }
        let mut bytes = [0_u8; FILE_DIGEST_BYTES];
        for (byte, pair) in bytes.iter_mut().zip(pairs) {
            let [high, low] = *pair;
            *byte = (hex_value(high)? << 4) | hex_value(low)?;
        }
        Ok(Self(bytes))
    }

    /// The digest as 64 lowercase hex characters.
    pub fn to_hex(&self) -> String {
        let mut text = String::with_capacity(FILE_DIGEST_BYTES * 2);
        for byte in self.0 {
            text.push(hex_digit(byte >> 4));
            text.push(hex_digit(byte & 0x0f));
        }
        text
    }
}

fn hex_value(character: u8) -> Result<u8, InvalidFileDigest> {
    match character {
        b'0'..=b'9' => Ok(character - b'0'),
        b'a'..=b'f' => Ok(character - b'a' + 10),
        b'A'..=b'F' => Ok(character - b'A' + 10),
        _ => Err(InvalidFileDigest),
    }
}

fn hex_digit(nibble: u8) -> char {
    char::from_digit(u32::from(nibble), 16).unwrap_or('0')
}

impl fmt::Display for FileDigest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.to_hex())
    }
}

impl fmt::Debug for FileDigest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "FileDigest({})", self.to_hex())
    }
}

impl Serialize for FileDigest {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_hex())
    }
}

impl<'de> Deserialize<'de> for FileDigest {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::from_hex(&text).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "00ff10a0b1c2d3e4f5061728394a5b6c7d8e9fa0b1c2d3e4f5061728394a5b6c";

    #[test]
    fn from_hex_round_trips_through_to_hex() {
        let digest = FileDigest::from_hex(SAMPLE).unwrap();
        assert_eq!(digest.to_hex(), SAMPLE);
        assert_eq!(digest.as_bytes()[1], 0xff);
    }

    #[test]
    fn from_hex_accepts_upper_case_and_writes_lower_case() {
        let digest = FileDigest::from_hex(&SAMPLE.to_uppercase()).unwrap();
        assert_eq!(digest.to_hex(), SAMPLE);
    }

    #[test]
    fn from_hex_rejects_wrong_length_odd_length_and_non_hex() {
        for text in [
            "",
            "00",
            &SAMPLE[1..],
            &format!("{SAMPLE}00"),
            &SAMPLE.replace('a', "g"),
        ] {
            assert_eq!(FileDigest::from_hex(text), Err(InvalidFileDigest), "{text}");
        }
    }

    #[test]
    fn serde_writes_hex_and_refuses_bad_text() {
        let digest = FileDigest::from_bytes([7; FILE_DIGEST_BYTES]);
        let json = serde_json::to_string(&digest).unwrap();
        assert_eq!(json, format!("\"{}\"", "07".repeat(FILE_DIGEST_BYTES)));
        assert_eq!(serde_json::from_str::<FileDigest>(&json).unwrap(), digest);
        assert!(serde_json::from_str::<FileDigest>("\"zz\"").is_err());
    }
}
