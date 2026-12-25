//! `generals-save`: the single versioned binary save archive envelope and codec.
//!
//! Every GeneralsRust save/progress archive is one framed zstd archive:
//!
//! ```text
//! [8B magic "GZHRSAV\0"][u32 LE format_version][u64 LE plain_len][optional zstd skippable metadata frame][zstd frame]
//! ```
//!
//! The zstd frame expands to a `bincode` 2 (`config::standard()`) serde payload.
//!
//! # Versioning policy
//!
//! `FORMAT_VERSION` in the outer header is the single authoritative schema/wire
//! version for GeneralsRust archives. Readers validate `SAVE_MAGIC` and
//! `FORMAT_VERSION` before decompressing or decoding any payload bytes.
//!
//! # Determinism
//!
//! [`encode`] is byte-for-byte deterministic **iff** the serialized value is:
//! `bincode::config::standard()` has a fixed layout for a given value, and
//! `zstd::bulk` at [`ZSTD_LEVEL`] is deterministic for identical input. Callers
//! should serialize maps in deterministic order (`BTreeMap` / sorted `Vec`).

#![cfg_attr(not(test), deny(dead_code, clippy::unwrap_used))]

use serde::{Serialize, de::DeserializeOwned};
use std::io::{self, Read};

/// Single bincode 2 serde codec shared across all non-network persistence paths.
pub mod codec {
    use crate::{SaveError, SaveResult};
    use bincode::config;
    use serde::{Serialize, de::DeserializeOwned};

    /// Encode `value` with `bincode::config::standard()`.
    pub fn encode<T: Serialize + ?Sized>(value: &T) -> SaveResult<Vec<u8>> {
        bincode::serde::encode_to_vec(value, config::standard())
            .map_err(|e| SaveError::Serialization(e.to_string()))
    }

    /// Decode `T` with `bincode::config::standard()`, rejecting trailing bytes.
    pub fn decode_exact<T: DeserializeOwned>(bytes: &[u8]) -> SaveResult<T> {
        let (value, consumed) = bincode::serde::decode_from_slice(bytes, config::standard())
            .map_err(|e| SaveError::Serialization(e.to_string()))?;
        if consumed != bytes.len() {
            return Err(SaveError::Serialization(format!(
                "trailing bytes in payload: consumed {consumed} of {} bytes",
                bytes.len()
            )));
        }
        Ok(value)
    }

    /// Decode `T` with a hard byte-read/allocation limit, rejecting trailing bytes.
    pub fn decode_exact_with_limit<const LIMIT: usize, T: DeserializeOwned>(
        bytes: &[u8],
    ) -> SaveResult<T> {
        let cfg = config::standard().with_limit::<LIMIT>();
        let (value, consumed) = bincode::serde::decode_from_slice(bytes, cfg)
            .map_err(|e| SaveError::Serialization(e.to_string()))?;
        if consumed != bytes.len() {
            return Err(SaveError::Serialization(format!(
                "trailing bytes in payload: consumed {consumed} of {} bytes",
                bytes.len()
            )));
        }
        Ok(value)
    }
}

/// Self-describing payload codec: every struct field and enum variant is stored
/// under its name (MessagePack maps). A field added later loads from an older
/// save as its `#[serde(default)]` (or `None` for an `Option`), and a field
/// removed later is skipped, so ordinary schema growth needs no migration.
///
/// `Option<Option<T>>` cannot be told apart in this format; wrap such a field
/// with [`nested_option`].
pub mod named {
    use crate::{SaveError, SaveResult};
    use serde::{Serialize, de::DeserializeOwned};

    pub fn encode<T: Serialize + ?Sized>(value: &T) -> SaveResult<Vec<u8>> {
        rmp_serde::to_vec_named(value).map_err(|e| SaveError::Serialization(e.to_string()))
    }

    /// Decode `T`, rejecting trailing bytes.
    pub fn decode_exact<T: DeserializeOwned>(bytes: &[u8]) -> SaveResult<T> {
        let mut rest = std::io::Cursor::new(bytes);
        let value = T::deserialize(&mut rmp_serde::Deserializer::new(&mut rest))
            .map_err(|e| SaveError::Serialization(e.to_string()))?;
        if rest.position() != bytes.len() as u64 {
            return Err(SaveError::Serialization(format!(
                "trailing bytes in payload: consumed {} of {} bytes",
                rest.position(),
                bytes.len()
            )));
        }
        Ok(value)
    }
}

/// Keeps `Some(None)` distinct from `None` in the self-describing format, for
/// `#[serde(default, with = "generals_save::nested_option")]`.
pub mod nested_option {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<T: Serialize, S: Serializer>(
        value: &Option<Option<T>>,
        out: S,
    ) -> Result<S::Ok, S::Error> {
        value.as_ref().map(|inner| (inner,)).serialize(out)
    }

    pub fn deserialize<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
        input: D,
    ) -> Result<Option<Option<T>>, D::Error> {
        Ok(Option::<(Option<T>,)>::deserialize(input)?.map(|(inner,)| inner))
    }
}

/// Decode a payload written by any supported format version.
fn decode_payload<T: DeserializeOwned>(version: u32, plain: &[u8]) -> SaveResult<T> {
    if version < NAMED_FIELDS_VERSION {
        codec::decode_exact(plain)
    } else {
        named::decode_exact(plain)
    }
}

/// File-family magic. First 8 bytes of every archive; identifies the framing.
pub const SAVE_MAGIC: &[u8; 8] = b"GZHRSAV\0";

/// Single archive format & schema version written in the outer frame header.
pub const FORMAT_VERSION: u32 = 9;

/// First version whose payload stores fields by name. Older payloads are
/// positional and load only while their struct layouts are unchanged.
const NAMED_FIELDS_VERSION: u32 = 9;

/// Oldest archive format version accepted by [`decode`] and [`decode_reader`].
pub const MIN_SUPPORTED_FORMAT_VERSION: u32 = 8;

/// Parsed outer header of a `GZHRSAV\0` archive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArchiveHeader {
    pub format_version: u32,
    pub plain_len: usize,
}

/// Hard cap on the decompressed payload. Bounds allocation against crafted
/// length fields before `zstd` sees the frame.
pub const MAX_SAVE_BYTES: usize = 512 * 1024 * 1024;

/// Fixed zstd compression level. Deterministic output requires the level to
/// be part of the format, not a caller choice.
pub const ZSTD_LEVEL: i32 = 3;

/// Bytes in the frame header: 8B magic + 4B format version + 8B plain length.
pub const HEADER_BYTES: usize = 20;
const METADATA_FRAME_MAGIC: [u8; 4] = 0x184D_2A5E_u32.to_le_bytes();
const ZSTD_FRAME_MAGIC: [u8; 4] = 0xFD2F_B528_u32.to_le_bytes();
const MAX_METADATA_BYTES: usize = 64 * 1024;

/// Errors produced when reading, encoding, or decoding an archive.
#[derive(Debug)]
pub enum SaveError {
    /// Bytes are not a `SAVE_MAGIC` archive (too short, or wrong magic).
    InvalidFormat,
    /// Outer header version is outside the supported range.
    VersionMismatch { expected: u32, actual: u32 },
    /// The frame authenticated but is malformed: size overflow, size cap
    /// exceeded, or declared vs. actual decompressed length mismatch.
    Corrupted(String),
    /// zstd failed to compress or decompress the payload.
    Compression(String),
    /// bincode failed to serialize or deserialize the payload schema.
    Serialization(String),
    /// Reading the archive failed for a reason other than truncation.
    Io(io::Error),
}

impl std::fmt::Display for SaveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidFormat => write!(f, "not a GeneralsRust save archive"),
            Self::VersionMismatch { expected, actual } => write!(
                f,
                "save archive version mismatch: expected {expected}, got {actual}"
            ),
            Self::Corrupted(msg) => write!(f, "corrupted save archive: {msg}"),
            Self::Compression(msg) => write!(f, "save archive compression error: {msg}"),
            Self::Serialization(msg) => write!(f, "save archive serialization error: {msg}"),
            Self::Io(error) => write!(f, "save archive read error: {error}"),
        }
    }
}

impl std::error::Error for SaveError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}

pub type SaveResult<T> = Result<T, SaveError>;

/// Serialize `value` and wrap it in the versioned archive frame.
pub fn encode<T: Serialize + ?Sized>(value: &T) -> SaveResult<Vec<u8>> {
    encode_frame(value, None)
}

fn encode_frame<T: Serialize + ?Sized>(value: &T, metadata: Option<&[u8]>) -> SaveResult<Vec<u8>> {
    let plain = named::encode(value)?;
    check_payload_size(plain.len())?;
    let compressed = zstd::bulk::compress(&plain, ZSTD_LEVEL)
        .map_err(|e| SaveError::Compression(e.to_string()))?;
    let metadata_bytes = metadata.map_or(0, |bytes| 8 + bytes.len());
    let mut out = Vec::with_capacity(HEADER_BYTES + metadata_bytes + compressed.len());
    out.extend_from_slice(SAVE_MAGIC);
    out.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
    out.extend_from_slice(&(plain.len() as u64).to_le_bytes());
    if let Some(metadata) = metadata {
        out.extend_from_slice(&METADATA_FRAME_MAGIC);
        out.extend_from_slice(&(metadata.len() as u32).to_le_bytes());
        out.extend_from_slice(metadata);
    }
    out.extend_from_slice(&compressed);
    Ok(out)
}

/// Add a metadata record that can be read separately from the compressed payload.
/// A standard zstd decoder skips the record when loading the save.
pub fn encode_with_metadata<T: Serialize, M: Serialize>(
    value: &T,
    metadata: &M,
) -> SaveResult<Vec<u8>> {
    let metadata = named::encode(metadata)?;
    if metadata.len() > MAX_METADATA_BYTES {
        return Err(SaveError::Serialization(format!(
            "save metadata exceeds {MAX_METADATA_BYTES} bytes"
        )));
    }
    encode_frame(value, Some(&metadata))
}

/// Read the required metadata record without decompressing the save payload.
pub fn read_metadata<M: DeserializeOwned>(mut reader: impl Read) -> SaveResult<M> {
    fn read(reader: &mut impl Read, buffer: &mut [u8]) -> SaveResult<()> {
        reader
            .read_exact(buffer)
            .map_err(|error| SaveError::Corrupted(error.to_string()))
    }

    let mut header = [0; HEADER_BYTES];
    reader
        .read_exact(&mut header)
        .map_err(|_| SaveError::InvalidFormat)?;
    let version = inspect_header(&header)?.format_version;
    let mut field = [0; 4];
    read(&mut reader, &mut field)?;
    if field != METADATA_FRAME_MAGIC {
        return Err(SaveError::Corrupted("missing save metadata".into()));
    }
    read(&mut reader, &mut field)?;
    let len = u32::from_le_bytes(field) as usize;
    if len > MAX_METADATA_BYTES {
        return Err(SaveError::Corrupted(format!(
            "metadata is too large: {len} bytes"
        )));
    }
    let mut bytes = vec![0; len];
    read(&mut reader, &mut bytes)?;
    read(&mut reader, &mut field)?;
    if field != ZSTD_FRAME_MAGIC {
        return Err(SaveError::Corrupted(
            "missing compressed save payload".into(),
        ));
    }
    if version < NAMED_FIELDS_VERSION {
        codec::decode_exact_with_limit::<MAX_METADATA_BYTES, M>(&bytes)
    } else {
        named::decode_exact(&bytes)
    }
}

/// Decompress and deserialize one archive payload from bytes.
pub fn decode<T: DeserializeOwned>(data: &[u8]) -> SaveResult<T> {
    decode_payload(inspect_header(data)?.format_version, &decompress_payload(data)?)
}

/// Validate and return the outer header of a `GZHRSAV\0` archive without
/// decompressing the payload.
pub fn inspect_header(data: &[u8]) -> SaveResult<ArchiveHeader> {
    let rest = data.strip_prefix(SAVE_MAGIC).ok_or(SaveError::InvalidFormat)?;
    let (version_bytes, rest) = rest
        .split_first_chunk::<4>()
        .ok_or(SaveError::InvalidFormat)?;
    let (size_bytes, _) = rest
        .split_first_chunk::<8>()
        .ok_or(SaveError::InvalidFormat)?;
    let format_version = u32::from_le_bytes(*version_bytes);
    if !(MIN_SUPPORTED_FORMAT_VERSION..=FORMAT_VERSION).contains(&format_version) {
        return Err(SaveError::VersionMismatch {
            expected: FORMAT_VERSION,
            actual: format_version,
        });
    }
    let plain_len = u64::from_le_bytes(*size_bytes);
    let plain_len = usize::try_from(plain_len)
        .map_err(|_| SaveError::Corrupted("archive size does not fit this platform".into()))?;
    check_payload_size(plain_len)?;
    Ok(ArchiveHeader {
        format_version,
        plain_len,
    })
}

/// Read, decompress, and deserialize one archive payload from a reader.
pub fn decode_reader<T: DeserializeOwned>(reader: impl Read) -> SaveResult<T> {
    let (version, plain) = read_payload(reader)?;
    decode_payload(version, &plain)
}

/// Authenticate the frame and return the decompressed payload bytes.
pub fn decompress_payload(data: &[u8]) -> SaveResult<Vec<u8>> {
    let plain_len = parse_header(data)?;
    decompress_frame(&data[HEADER_BYTES..], plain_len)
}

/// Read and decompress an archive. Checks the header before buffering input
/// and bounds the compressed bytes by what the encoder can write for that size.
fn read_payload(mut reader: impl Read) -> SaveResult<(u32, Vec<u8>)> {
    let mut header = [0; HEADER_BYTES];
    reader.read_exact(&mut header).map_err(|error| {
        if error.kind() == io::ErrorKind::UnexpectedEof {
            SaveError::InvalidFormat
        } else {
            SaveError::Io(error)
        }
    })?;
    let ArchiveHeader { format_version, plain_len } = inspect_header(&header)?;
    let limit = compressed_size_limit(plain_len);
    let mut compressed = Vec::new();
    reader
        .take(limit as u64 + 1)
        .read_to_end(&mut compressed)
        .map_err(SaveError::Io)?;
    Ok((format_version, decompress_frame(&compressed, plain_len)?))
}

fn compressed_size_limit(plain_len: usize) -> usize {
    // The optional skippable metadata frame adds two u32 fields and its data.
    zstd::zstd_safe::compress_bound(plain_len) + 8 + MAX_METADATA_BYTES
}

fn decompress_frame(compressed: &[u8], plain_len: usize) -> SaveResult<Vec<u8>> {
    if compressed.len() > compressed_size_limit(plain_len) {
        return Err(SaveError::Corrupted(
            "compressed archive is too large".into(),
        ));
    }
    let plain = zstd::bulk::decompress(compressed, plain_len)
        .map_err(|e| SaveError::Compression(e.to_string()))?;
    if plain.len() != plain_len {
        return Err(SaveError::Corrupted(format!(
            "archive size mismatch: expected {plain_len}, got {}",
            plain.len()
        )));
    }
    Ok(plain)
}

fn parse_header(data: &[u8]) -> SaveResult<usize> {
    Ok(inspect_header(data)?.plain_len)
}

fn check_payload_size(len: usize) -> SaveResult<()> {
    if len > MAX_SAVE_BYTES {
        return Err(SaveError::Corrupted(format!(
            "archive is too large: {len} bytes"
        )));
    }
    Ok(())
}

/// Frame already-compressed zstd bytes into an archive with [`FORMAT_VERSION`].
pub fn frame_compressed(plain_len: usize, compressed: &[u8]) -> Vec<u8> {
    frame_compressed_with_version(FORMAT_VERSION, plain_len, compressed)
}

/// Frame already-compressed zstd bytes with an explicit header version (for testing).
pub fn frame_compressed_with_version(
    version: u32,
    plain_len: usize,
    compressed: &[u8],
) -> Vec<u8> {
    let mut out = Vec::with_capacity(compressed.len() + HEADER_BYTES);
    out.extend_from_slice(SAVE_MAGIC);
    out.extend_from_slice(&version.to_le_bytes());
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
        name: String,
        table: BTreeMap<u32, Vec<u8>>,
        maybe: Option<(i64, f64)>,
    }

    fn fixture() -> Fixture {
        Fixture {
            name: "dune".into(),
            table: [(3u32, vec![1, 2]), (1, vec![9])].into_iter().collect(),
            maybe: Some((-7, 0.5)),
        }
    }

    #[test]
    fn roundtrip() {
        let bytes = encode(&fixture()).unwrap();
        assert_eq!(&bytes[..8], SAVE_MAGIC);
        assert_eq!(&bytes[8..12], &FORMAT_VERSION.to_le_bytes());
        assert_eq!(decode::<Fixture>(&bytes).unwrap(), fixture());
        assert_eq!(decode_reader::<Fixture>(bytes.as_slice()).unwrap(), fixture());
    }

    #[test]
    fn rejects_unsupported_format_version_before_decompressing() {
        for bad_version in [0_u32, MIN_SUPPORTED_FORMAT_VERSION - 1, FORMAT_VERSION + 1, u32::MAX] {
            let framed = frame_compressed_with_version(bad_version, 4, b"junk");
            assert!(matches!(
                decode::<Fixture>(&framed),
                Err(SaveError::VersionMismatch { expected: FORMAT_VERSION, actual })
                    if actual == bad_version
            ));
            assert!(matches!(
                read_metadata::<String>(framed.as_slice()),
                Err(SaveError::VersionMismatch { expected: FORMAT_VERSION, actual })
                    if actual == bad_version
            ));
        }
    }

    #[test]
    fn reads_metadata_without_reading_the_payload() {
        use std::io::Cursor;

        let value = fixture();
        let bytes = encode_with_metadata(&value, &value.name).unwrap();
        let mut cursor = Cursor::new(&bytes);
        assert_eq!(read_metadata::<String>(&mut cursor).unwrap(), value.name);
        assert!((cursor.position() as usize) < bytes.len());
        assert_eq!(decode::<Fixture>(&bytes).unwrap(), value);
        assert_eq!(decode_reader::<Fixture>(bytes.as_slice()).unwrap(), value);
    }

    #[test]
    fn rejects_missing_or_oversized_listing_metadata() {
        let value = fixture();
        assert!(matches!(
            read_metadata::<String>(&encode(&value).unwrap()[..]),
            Err(SaveError::Corrupted(_))
        ));
        let metadata = "x".repeat(MAX_METADATA_BYTES);
        assert!(matches!(
            encode_with_metadata(&value, &metadata),
            Err(SaveError::Serialization(_))
        ));
    }

    #[test]
    fn encode_is_deterministic() {
        assert_eq!(encode(&fixture()).unwrap(), encode(&fixture()).unwrap());
    }

    #[test]
    fn rejects_wrong_magic_and_truncation() {
        for data in [
            &b""[..],
            &b"GZHRSAV"[..],
            &b"GZHRSAV\0\0"[..],
            &b"GZHRSAV\0\x01\x00\x00\x00\x00\x00"[..],
            &b"NOTASAVE____________"[..],
        ] {
            assert!(matches!(
                decode::<Fixture>(data),
                Err(SaveError::InvalidFormat)
            ));
        }
    }

    #[test]
    fn rejects_size_cap() {
        let oversized = frame_compressed(MAX_SAVE_BYTES + 1, &[0; 4]);
        assert!(matches!(
            decode::<Fixture>(&oversized),
            Err(SaveError::Corrupted(_))
        ));
        let mut reader = std::io::Cursor::new(oversized);
        assert!(matches!(
            read_payload(&mut reader),
            Err(SaveError::Corrupted(_))
        ));
        assert_eq!(reader.position(), HEADER_BYTES as u64);
    }

    #[test]
    fn bounds_compressed_input_before_reaching_eof() {
        let limit = compressed_size_limit(4);
        let bytes = frame_compressed(4, &vec![0; limit + 32]);
        let mut reader = std::io::Cursor::new(bytes);
        assert!(matches!(
            read_payload(&mut reader),
            Err(SaveError::Corrupted(_))
        ));
        assert_eq!(reader.position() as usize, HEADER_BYTES + limit + 1);
    }

    #[test]
    fn rejects_size_lie() {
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
        let lie = frame_compressed(1024, b"not a zstd frame");
        assert!(matches!(
            decode::<Fixture>(&lie),
            Err(SaveError::Compression(_))
        ));
        let junk = zstd::bulk::compress(b"hello", ZSTD_LEVEL).unwrap();
        let framed = frame_compressed(5, &junk);
        assert!(matches!(
            decode::<Fixture>(&framed),
            Err(SaveError::Serialization(_)) | Err(SaveError::Corrupted(_))
        ));
    }

    #[test]
    fn positional_archives_from_version_8_still_load() {
        let plain = codec::encode(&fixture()).unwrap();
        let old = frame_compressed_with_version(
            8,
            plain.len(),
            &zstd::bulk::compress(&plain, ZSTD_LEVEL).unwrap(),
        );
        assert_eq!(decode::<Fixture>(&old).unwrap(), fixture());
        assert_eq!(decode_reader::<Fixture>(old.as_slice()).unwrap(), fixture());
    }

    #[test]
    fn older_saves_survive_added_removed_and_reordered_fields() {
        #[derive(Debug, PartialEq, Serialize, Deserialize)]
        struct Grown {
            #[serde(default)]
            morale: u32,
            maybe: Option<(i64, f64)>,
            crew: Option<String>,
            name: String,
        }
        assert_eq!(
            decode::<Grown>(&encode(&fixture()).unwrap()).unwrap(),
            Grown { morale: 0, maybe: Some((-7, 0.5)), crew: None, name: "dune".into() }
        );
    }

    #[test]
    fn nested_options_keep_all_three_states() {
        #[derive(Debug, PartialEq, Serialize, Deserialize)]
        struct Owner {
            #[serde(default, with = "crate::nested_option")]
            id: Option<Option<u32>>,
        }
        for id in [None, Some(None), Some(Some(4))] {
            let bytes = encode(&Owner { id }).unwrap();
            assert_eq!(decode::<Owner>(&bytes).unwrap(), Owner { id });
        }
    }
}
