//! `generals-save`: the versioned binary save archive envelope.
//!
//! Every GeneralsRust `.sav` file is one framed archive:
//!
//! ```text
//! [8B  magic "GZHRSAV\0"][u64 LE plain_len][zstd frame]
//! ```
//!
//! The zstd frame expands to a bincode-legacy serialization of the archive
//! schema owned by the caller (`SaveArchive` in `Main`). This crate owns the
//! *envelope only*: magic authentication, the decompressed-size field, the
//! size cap, and the codec pair. Schema versioning is the payload's
//! responsibility — `SaveArchive.version` is checked by `Main` after decode.
//!
//! # Versioning policy
//!
//! - **Envelope version**: implicit. `SAVE_MAGIC` identifies the file family;
//!   there is no envelope version field. If the framing itself ever changes,
//!   change the magic so old readers reject the file as `InvalidFormat`
//!   rather than mis-parsing it.
//! - **Schema version**: a `version` field inside the serialized payload,
//!   checked by the owner crate after [`decode`]. Bumping a schema version is
//!   a schema-owner decision; this crate does not interpret it.
//!
//! # Determinism
//!
//! `encode` is byte-for-byte deterministic **iff** the serialized value is:
//! bincode-legacy has a fixed layout for a given value, and `zstd::bulk` at a
//! fixed level is deterministic for identical input. Callers must therefore
//! serialize maps in a deterministic order (`BTreeMap`/sorted `Vec`, not
//! `HashMap`) for save → byte-identical-save guarantees.
//!
//! # Error model
//!
//! [`SaveError`] distinguishes untrusted-input failures (format, corruption,
//! codec, version) from host I/O. `decode` never panics on crafted input:
//! the size cap is enforced *before* decompression allocation, and bincode is
//! required to consume the payload exactly (no trailing bytes).

#![cfg_attr(not(test), deny(dead_code, clippy::unwrap_used))]

use serde::{Serialize, de::DeserializeOwned};

/// File-family magic. First 8 bytes of every archive; identifies the framing.
/// Change this (not just a version field) if the frame layout ever changes.
pub const SAVE_MAGIC: &[u8; 8] = b"GZHRSAV\0";

/// Hard cap on the decompressed payload. Bounds allocation against crafted
/// length fields before `zstd` sees the frame.
pub const MAX_SAVE_BYTES: usize = 512 * 1024 * 1024;

/// Fixed zstd compression level. Deterministic output requires the level to
/// be part of the format, not a caller choice.
pub const ZSTD_LEVEL: i32 = 3;

/// Bytes in the frame header: magic + little-endian u64 decompressed size.
pub const HEADER_BYTES: usize = 16;

/// Errors produced by archive encode/decode. Carries no host details beyond
/// the codec's own message; callers layer I/O context on top.
#[derive(Debug)]
pub enum SaveError {
    /// Bytes are not a `SAVE_MAGIC` archive (too short, or wrong magic).
    InvalidFormat,
    /// The frame authenticated but is malformed: size overflow, size cap
    /// exceeded, or declared vs. actual decompressed length mismatch.
    Corrupted(String),
    /// zstd failed to compress or decompress the payload.
    Compression(String),
    /// bincode failed to serialize or deserialize the payload schema.
    Serialization(String),
}

impl std::fmt::Display for SaveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidFormat => write!(f, "not a GeneralsRust save archive"),
            Self::Corrupted(msg) => write!(f, "corrupted save archive: {msg}"),
            Self::Compression(msg) => write!(f, "save archive compression error: {msg}"),
            Self::Serialization(msg) => write!(f, "save archive serialization error: {msg}"),
        }
    }
}

impl std::error::Error for SaveError {}

pub type SaveResult<T> = Result<T, SaveError>;

/// Serialize `value` and wrap it in the versioned archive frame.
///
/// The stored size is the *decompressed* payload length; readers use it as a
/// trusted bound for `zstd::bulk::decompress` after the cap check.
pub fn encode<T: Serialize + ?Sized>(value: &T) -> SaveResult<Vec<u8>> {
    let plain =
        bincode_legacy::serialize(value).map_err(|e| SaveError::Serialization(e.to_string()))?;
    let compressed = zstd::bulk::compress(&plain, ZSTD_LEVEL)
        .map_err(|e| SaveError::Compression(e.to_string()))?;
    let mut out = Vec::with_capacity(compressed.len() + HEADER_BYTES);
    out.extend_from_slice(SAVE_MAGIC);
    out.extend_from_slice(&(plain.len() as u64).to_le_bytes());
    out.extend_from_slice(&compressed);
    Ok(out)
}

/// Decompress and deserialize one archive payload.
///
/// Rejects non-archives, oversized payloads, and size lies. Requires bincode
/// to consume the decompressed payload exactly — trailing bytes are
/// corruption, not forward-compatibility, because the schema owner
/// (not this crate) is responsible for extension fields.
pub fn decode<T: DeserializeOwned>(data: &[u8]) -> SaveResult<T> {
    deserialize_plain(&decompress_payload(data)?)
}

/// Authenticate the frame and return the decompressed payload bytes.
///
/// Exported for callers that must inspect the payload before committing to a
/// schema decode (e.g. reading a header field first). Prefer [`decode`].
pub fn decompress_payload(data: &[u8]) -> SaveResult<Vec<u8>> {
    if data.len() < HEADER_BYTES || &data[..8] != SAVE_MAGIC {
        return Err(SaveError::InvalidFormat);
    }
    let plain_len = u64::from_le_bytes(data[8..16].try_into().expect("size field"));
    let plain_len = usize::try_from(plain_len).map_err(|_| {
        SaveError::Corrupted("archive size does not fit this platform".into())
    })?;
    if plain_len > MAX_SAVE_BYTES {
        return Err(SaveError::Corrupted(format!(
            "archive is too large: {plain_len} bytes"
        )));
    }
    let plain = zstd::bulk::decompress(&data[HEADER_BYTES..], plain_len)
        .map_err(|e| SaveError::Compression(e.to_string()))?;
    if plain.len() != plain_len {
        return Err(SaveError::Corrupted(format!(
            "archive size mismatch: expected {plain_len}, got {}",
            plain.len()
        )));
    }
    Ok(plain)
}

/// Deserialize a decompressed payload with the exact-consumption check that
/// [`decode`] applies. Use with [`decompress_payload`] for two-stage reads.
pub fn deserialize_plain<T: DeserializeOwned>(plain: &[u8]) -> SaveResult<T> {
    use bincode_legacy::Options;
    bincode_legacy::DefaultOptions::new()
        .deserialize(plain)
        .map_err(|e| SaveError::Serialization(e.to_string()))
}

/// Frame already-compressed zstd bytes into an archive.
///
/// Test/utility path for constructing archives whose payload was produced
/// outside [`encode`] (e.g. fixtures embedding retail-era bytes). The frame
/// is still fully authenticated on decode.
pub fn frame_compressed(plain_len: usize, compressed: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(compressed.len() + HEADER_BYTES);
    out.extend_from_slice(SAVE_MAGIC);
    out.extend_from_slice(&(plain_len as u64).to_le_bytes());
    out.extend_from_slice(compressed);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::{Deserialize, Serialize};
    use std::collections::BTreeMap;

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Fixture {
        version: u32,
        name: String,
        table: BTreeMap<u32, Vec<u8>>,
        maybe: Option<(i64, f64)>,
    }

    fn fixture() -> Fixture {
        Fixture {
            version: 6,
            name: "dune".into(),
            table: [(3u32, vec![1, 2]), (1, vec![9])].into_iter().collect(),
            maybe: Some((-7, 0.5)),
        }
    }

    #[test]
    fn roundtrip() {
        let bytes = encode(&fixture()).unwrap();
        assert_eq!(&bytes[..8], SAVE_MAGIC);
        assert_eq!(decode::<Fixture>(&bytes).unwrap(), fixture());
    }

    #[test]
    fn encode_is_deterministic() {
        assert_eq!(encode(&fixture()).unwrap(), encode(&fixture()).unwrap());
    }

    #[test]
    fn rejects_wrong_magic_and_truncation() {
        for data in [&b""[..], &b"GZHRSAV"[..], &b"GZHRSAV\0\0"[..], &b"NOTASAVE________"[..]] {
            assert!(matches!(decode::<Fixture>(data), Err(SaveError::InvalidFormat)));
        }
    }

    #[test]
    fn rejects_size_cap() {
        let oversized = frame_compressed(MAX_SAVE_BYTES + 1, &[0; 4]);
        assert!(matches!(
            decode::<Fixture>(&oversized),
            Err(SaveError::Corrupted(_))
        ));
    }

    #[test]
    fn rejects_size_lie() {
        // Declared plain_len larger than the real payload: zstd output is
        // shorter than declared, caught by the post-decompress check.
        let bytes = encode(&fixture()).unwrap();
        let compressed = &bytes[HEADER_BYTES..];
        let lie = frame_compressed(16 * 1024 * 1024, compressed);
        assert!(matches!(
            decode::<Fixture>(&lie),
            Err(SaveError::Corrupted(_)) | Err(SaveError::Compression(_))
        ));
    }

    #[test]
    fn rejects_trailing_payload_bytes() {
        let mut plain = decompress_payload(&encode(&fixture()).unwrap()).unwrap();
        plain.push(0);
        let framed = frame_compressed(
            plain.len(),
            &zstd::bulk::compress(&plain, ZSTD_LEVEL).unwrap(),
        );
        assert!(matches!(
            decode::<Fixture>(&framed),
            Err(SaveError::Serialization(_))
        ));
    }

    #[test]
    fn corrupted_zstd_is_compression_error() {
        let bytes = encode(&fixture()).unwrap();
        let lie = frame_compressed(1024, b"not a zstd frame");
        assert!(matches!(
            decode::<Fixture>(&lie),
            Err(SaveError::Compression(_))
        ));
        // Also: valid zstd of non-bincode bytes is a serialization error.
        let junk = zstd::bulk::compress(b"hello", ZSTD_LEVEL).unwrap();
        let framed = frame_compressed(5, &junk);
        assert!(matches!(
            decode::<Fixture>(&framed),
            Err(SaveError::Serialization(_)) | Err(SaveError::Corrupted(_))
        ));
        let _ = bytes;
    }
}
