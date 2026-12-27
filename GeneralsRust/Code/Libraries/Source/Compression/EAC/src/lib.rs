#![cfg_attr(test, cfg(feature = "internal"))]
#![cfg_attr(not(test), deny(clippy::unwrap_used))]
//! # EA Compression (EAC) Library
//!
//! RefPack supports the original literal stream. The Rust BTree and adaptive
//! Huffman codecs share high-bit-first packing and a local bit-count prefix.
//! The parallel encoder writes independent frames in a MULT container.
//!
//! ## Example Usage
//!
//! ```rust,no_run
//! use eac_compression::*;
//!
//! // Compress data using RefPack
//! let data = b"Hello, World! This is test data for compression.";
//! let compressed = compress_refpack(data)?;
//! let decompressed = decompress(&compressed)?;
//! assert_eq!(data, &decompressed[..]);
//!
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

use rayon::prelude::*;
use thiserror::Error;

mod bitstream;
pub mod btree;
pub mod decoder;
pub mod encoder;
pub mod gimex;
pub mod huffman;

/// EAC compression error types
#[derive(Error, Debug)]
pub enum EacError {
    #[error("Invalid compression format: {0}")]
    InvalidFormat(String),

    #[error("Compression failed: {0}")]
    CompressionFailed(String),

    #[error("Decompression failed: {0}")]
    DecompressionFailed(String),

    #[error("Buffer too small: need {needed}, got {available}")]
    BufferTooSmall { needed: usize, available: usize },

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Invalid header signature: expected {expected:?}, got {got:?}")]
    InvalidSignature { expected: [u8; 4], got: [u8; 4] },

    #[error("Unsupported compression type: {0}")]
    UnsupportedType(u8),
}

pub type Result<T> = std::result::Result<T, EacError>;

/// Compression types supported by EAC
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum CompressionType {
    None = 0,
    RefPack = 1,
    BTree = 2,
    Huffman = 3,
}

impl CompressionType {
    /// Get the signature bytes for this compression type
    pub fn signature(&self) -> [u8; 4] {
        match self {
            Self::None => *b"NONE",
            Self::RefPack => *b"EAR\0",
            Self::BTree => *b"EAB\0",
            Self::Huffman => *b"EAH\0",
        }
    }

    /// Get compression type from signature bytes
    pub fn from_signature(sig: &[u8; 4]) -> Option<Self> {
        match sig {
            b"NONE" => Some(Self::None),
            b"EAR\0" => Some(Self::RefPack),
            b"EAB\0" => Some(Self::BTree),
            b"EAH\0" => Some(Self::Huffman),
            _ => None,
        }
    }

    /// Get human-readable name
    pub fn name(&self) -> &'static str {
        match self {
            Self::None => "No compression",
            Self::RefPack => "RefPack",
            Self::BTree => "BTree",
            Self::Huffman => "Huffman",
        }
    }
}

/// EAC compression header format
#[derive(Debug, Clone)]
pub struct EacHeader {
    pub signature: [u8; 4],
    pub uncompressed_size: u32,
    pub compression_type: CompressionType,
}

impl EacHeader {
    pub const SIZE: usize = 8;

    /// Create new header
    pub fn new(compression_type: CompressionType, uncompressed_size: u32) -> Self {
        Self {
            signature: compression_type.signature(),
            uncompressed_size,
            compression_type,
        }
    }

    /// Parse header from bytes
    pub fn from_bytes(data: &[u8]) -> Result<Self> {
        if data.len() < Self::SIZE {
            return Err(EacError::BufferTooSmall {
                needed: Self::SIZE,
                available: data.len(),
            });
        }

        let mut signature = [0u8; 4];
        signature.copy_from_slice(&data[0..4]);

        let compression_type = CompressionType::from_signature(&signature).ok_or({
            EacError::InvalidSignature {
                expected: *b"EAR\0",
                got: signature,
            }
        })?;

        let uncompressed_size = u32::from_le_bytes([data[4], data[5], data[6], data[7]]);

        Ok(Self {
            signature,
            uncompressed_size,
            compression_type,
        })
    }

    /// Convert header to bytes
    pub fn to_bytes(&self) -> [u8; 8] {
        let mut bytes = [0u8; 8];
        bytes[0..4].copy_from_slice(&self.signature);
        bytes[4..8].copy_from_slice(&self.uncompressed_size.to_le_bytes());
        bytes
    }
}

/// Encode a single frame, including the header for uncompressed data.
pub fn compress(data: &[u8], compression_type: CompressionType) -> Result<Vec<u8>> {
    let size = u32::try_from(data.len())
        .map_err(|_| EacError::CompressionFailed("Input exceeds the EAC size field".into()))?;
    let payload = match compression_type {
        CompressionType::None => data.to_vec(),
        CompressionType::RefPack => encode_ref_decode_body(data),
        CompressionType::BTree => btree::encode(data)?,
        CompressionType::Huffman => huffman::encode(data)?,
    };
    let header = EacHeader::new(compression_type, size);
    let mut result = Vec::with_capacity(EacHeader::SIZE + payload.len());
    result.extend_from_slice(&header.to_bytes());
    result.extend_from_slice(&payload);
    Ok(result)
}

/// Decode a single frame or a parallel MULT stream.
pub fn decompress(data: &[u8]) -> Result<Vec<u8>> {
    decoder::Decoder::new().decode(data)
}

/// Compress with a literal 0x10FB body that REF_decode can read.
pub fn compress_refpack(data: &[u8]) -> Result<Vec<u8>> {
    compress(data, CompressionType::RefPack)
}

pub fn decompress_refpack(data: &[u8], uncompressed_size: usize) -> Result<Vec<u8>> {
    let mut out = ref_decode(data)?;
    if uncompressed_size > 0 && out.len() > uncompressed_size {
        out.truncate(uncompressed_size);
    }
    Ok(out)
}

pub fn encode_ref_decode_body(src: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(5 + src.len() + src.len() / 112 + 1);
    body.extend_from_slice(&[0x10, 0xFB]);
    let len = src.len();
    if len > 0x00FF_FFFF {
        body[0] = 0x90;
        body.push((len >> 24) as u8);
    }
    body.push((len >> 16) as u8);
    body.push((len >> 8) as u8);
    body.push(len as u8);
    let mut index = 0;
    while src.len() - index >= 4 {
        let run = ((src.len() - index).min(112) / 4) * 4;
        let code = ((run - 4) / 4) as u8;
        body.push(0xE0 | code);
        body.extend_from_slice(&src[index..index + run]);
        index += run;
    }
    let tail = src.len() - index;
    body.push(0xFC | (tail as u8));
    body.extend_from_slice(&src[index..]);
    body
}

pub fn ref_decode(data: &[u8]) -> Result<Vec<u8>> {
    if data.len() < 5 {
        return Err(EacError::DecompressionFailed("short refpack header".into()));
    }
    let type_id = ((data[0] as u32) << 8) | data[1] as u32;
    let mut s = 2usize;
    let size_bytes = if type_id & 0x8000 != 0 { 4 } else { 3 };
    if type_id & 0x100 != 0 {
        s += size_bytes;
    }
    if s + size_bytes > data.len() {
        return Err(EacError::DecompressionFailed("short refpack size".into()));
    }
    let mut ulen = 0usize;
    for _ in 0..size_bytes {
        ulen = (ulen << 8) | data[s] as usize;
        s += 1;
    }
    let mut out = Vec::with_capacity(ulen);
    loop {
        if s >= data.len() {
            return Err(EacError::DecompressionFailed("truncated refpack".into()));
        }
        let first = data[s];
        s += 1;
        if first & 0x80 == 0 {
            let second = *data
                .get(s)
                .ok_or_else(|| EacError::DecompressionFailed("truncated refpack".into()))?;
            s += 1;
            let run = (first & 3) as usize;
            let literal = data
                .get(s..s + run)
                .ok_or_else(|| EacError::DecompressionFailed("truncated refpack".into()))?;
            out.extend_from_slice(literal);
            s += run;
            let back = (((first & 0x60) as usize) << 3) + second as usize;
            let mut copy = ((first & 0x1c) >> 2) as usize + 3;
            if out.len() < back + 1 {
                return Err(EacError::DecompressionFailed("refpack backref".into()));
            }
            let mut at = out.len() - 1 - back;
            while copy > 0 {
                out.push(out[at]);
                at += 1;
                copy -= 1;
            }
            continue;
        }
        if first & 0x40 == 0 {
            let pair = data
                .get(s..s + 2)
                .ok_or_else(|| EacError::DecompressionFailed("truncated refpack".into()))?;
            let second = pair[0];
            let third = pair[1];
            s += 2;
            let run = (second >> 6) as usize;
            let literal = data
                .get(s..s + run)
                .ok_or_else(|| EacError::DecompressionFailed("truncated refpack".into()))?;
            out.extend_from_slice(literal);
            s += run;
            let back = (((second & 0x3f) as usize) << 8) + third as usize;
            let mut copy = (first & 0x3f) as usize + 4;
            if out.len() < back + 1 {
                return Err(EacError::DecompressionFailed("refpack backref".into()));
            }
            let mut at = out.len() - 1 - back;
            while copy > 0 {
                out.push(out[at]);
                at += 1;
                copy -= 1;
            }
            continue;
        }
        if first & 0x20 == 0 {
            let bytes = data
                .get(s..s + 3)
                .ok_or_else(|| EacError::DecompressionFailed("truncated refpack".into()))?;
            s += 3;
            let run = (first & 3) as usize;
            let literal = data
                .get(s..s + run)
                .ok_or_else(|| EacError::DecompressionFailed("truncated refpack".into()))?;
            out.extend_from_slice(literal);
            s += run;
            let back = (((first & 0x10) as usize) >> 4 << 16)
                + ((bytes[0] as usize) << 8)
                + bytes[1] as usize;
            let mut copy = (((first & 0x0c) as usize) >> 2 << 8) + bytes[2] as usize + 5;
            if out.len() < back + 1 {
                return Err(EacError::DecompressionFailed("refpack backref".into()));
            }
            let mut at = out.len() - 1 - back;
            while copy > 0 {
                out.push(out[at]);
                at += 1;
                copy -= 1;
            }
            continue;
        }
        let mut run = (((first & 0x1f) as usize) << 2) + 4;
        if run <= 112 {
            let literal = data
                .get(s..s + run)
                .ok_or_else(|| EacError::DecompressionFailed("truncated refpack".into()))?;
            out.extend_from_slice(literal);
            s += run;
            continue;
        }
        run = (first & 3) as usize;
        let literal = data
            .get(s..s + run)
            .ok_or_else(|| EacError::DecompressionFailed("truncated refpack".into()))?;
        out.extend_from_slice(literal);
        break;
    }
    if ulen != 0 && out.len() > ulen {
        out.truncate(ulen);
    }
    Ok(out)
}

/// Compress data using BTree algorithm
pub fn compress_btree(data: &[u8]) -> Result<Vec<u8>> {
    compress(data, CompressionType::BTree)
}

/// Decompress BTree data
pub fn decompress_btree(data: &[u8], uncompressed_size: usize) -> Result<Vec<u8>> {
    btree::decode(data, uncompressed_size)
}

/// Compress data using Huffman algorithm
pub fn compress_huffman(data: &[u8]) -> Result<Vec<u8>> {
    compress(data, CompressionType::Huffman)
}

/// Decompress Huffman data
pub fn decompress_huffman(data: &[u8], uncompressed_size: usize) -> Result<Vec<u8>> {
    huffman::decode(data, uncompressed_size)
}

/// Parallel compression for large datasets
pub fn compress_parallel(
    data: &[u8],
    compression_type: CompressionType,
    chunk_size: usize,
) -> Result<Vec<u8>> {
    if chunk_size == 0 {
        return Err(EacError::CompressionFailed("Zero chunk size".into()));
    }
    if data.len() <= chunk_size {
        return compress(data, compression_type);
    }

    let size = u32::try_from(data.len())
        .map_err(|_| EacError::CompressionFailed("Input exceeds the EAC size field".into()))?;
    let chunks: Result<Vec<_>> = data
        .par_chunks(chunk_size)
        .map(|chunk| compress(chunk, compression_type))
        .collect();
    let chunks = chunks?;
    let mut result = EacHeader::new(compression_type, size).to_bytes().to_vec();
    result.extend_from_slice(b"MULT");
    result.extend_from_slice(&(chunks.len() as u32).to_le_bytes());
    result.extend_from_slice(&(chunk_size as u32).to_le_bytes());
    for chunk in chunks {
        let size = u32::try_from(chunk.len())
            .map_err(|_| EacError::CompressionFailed("Encoded chunk exceeds u32".into()))?;
        result.extend_from_slice(&size.to_le_bytes());
        result.extend_from_slice(&chunk);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn test_header_round_trip() {
        let header = EacHeader::new(CompressionType::RefPack, 12345);
        let bytes = header.to_bytes();
        let parsed = EacHeader::from_bytes(&bytes).unwrap();

        assert_eq!(header.signature, parsed.signature);
        assert_eq!(header.uncompressed_size, parsed.uncompressed_size);
        assert_eq!(header.compression_type, parsed.compression_type);
    }

    #[test]
    fn test_compression_types() {
        for &comp_type in &[
            CompressionType::RefPack,
            CompressionType::BTree,
            CompressionType::Huffman,
        ] {
            let sig = comp_type.signature();
            let parsed = CompressionType::from_signature(&sig).unwrap();
            assert_eq!(comp_type, parsed);
        }
    }

    proptest! {
        #[test]
        fn test_compress_decompress_roundtrip(data in any::<Vec<u8>>()) {
            if !data.is_empty() {
                for &comp_type in &[CompressionType::RefPack, CompressionType::BTree, CompressionType::Huffman] {
                    let compressed = compress(&data, comp_type).unwrap();
                    let decompressed = decompress(&compressed).unwrap();
                    assert_eq!(data, decompressed);
                }
            }
        }
    }
}
