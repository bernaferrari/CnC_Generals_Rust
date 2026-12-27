//! High-performance EAC decoder with SIMD optimizations
//!
//! This module provides unified decoding interface for all EAC compression algorithms
//! with support for parallel processing and streaming decompression.

use crate::{CompressionType, EacError, EacHeader, Result};
use rayon::prelude::*;

/// Configuration for decoder behavior
#[derive(Debug, Clone)]
pub struct DecoderConfig {
    /// Enable parallel processing for multi-part compressed data
    pub parallel: bool,
    /// Maximum memory usage for decompression buffers
    pub memory_limit: usize,
    /// Enable SIMD optimizations
    pub use_simd: bool,
    /// Verify decompressed data integrity
    pub verify_integrity: bool,
}

impl Default for DecoderConfig {
    fn default() -> Self {
        Self {
            parallel: true,
            memory_limit: 512 * 1024 * 1024, // 512MB
            use_simd: cfg!(feature = "simd"),
            verify_integrity: true,
        }
    }
}

/// High-performance EAC decoder
pub struct Decoder {
    config: DecoderConfig,
}

impl Decoder {
    /// Create new decoder with default configuration
    pub fn new() -> Self {
        Self::with_config(DecoderConfig::default())
    }

    /// Create decoder with custom configuration
    pub fn with_config(config: DecoderConfig) -> Self {
        Self { config }
    }

    /// Decode EAC compressed data
    pub fn decode(&mut self, data: &[u8]) -> Result<Vec<u8>> {
        let header = EacHeader::from_bytes(data)?;
        let payload = &data[EacHeader::SIZE..];
        let expected_size = header.uncompressed_size as usize;
        if expected_size > self.config.memory_limit {
            return Err(EacError::DecompressionFailed(format!(
                "Decompressed size {} exceeds memory limit {}",
                expected_size, self.config.memory_limit
            )));
        }

        if Self::is_multipart(&header, payload) {
            self.decode_multipart(payload, &header)
        } else {
            self.decode_single_part(payload, &header)
        }
    }

    fn is_multipart(header: &EacHeader, payload: &[u8]) -> bool {
        // A plain, uncompressed buffer can itself begin with 'MULT'.
        payload.starts_with(b"MULT")
            && !(header.compression_type == CompressionType::None
                && payload.len() == header.uncompressed_size as usize)
    }

    fn decode_single_part(&self, data: &[u8], header: &EacHeader) -> Result<Vec<u8>> {
        let expected_size = header.uncompressed_size as usize;
        let result = match header.compression_type {
            CompressionType::None => {
                if data.len() != expected_size {
                    return Err(EacError::DecompressionFailed(format!(
                        "Uncompressed size mismatch: expected {}, got {}",
                        expected_size,
                        data.len()
                    )));
                }
                data.to_vec()
            }
            CompressionType::RefPack => crate::decompress_refpack(data, expected_size)?,
            CompressionType::BTree => crate::decompress_btree(data, expected_size)?,
            CompressionType::Huffman => crate::decompress_huffman(data, expected_size)?,
        };

        // Verify integrity if enabled
        if self.config.verify_integrity && result.len() != expected_size {
            return Err(EacError::DecompressionFailed(format!(
                "Size verification failed: expected {}, got {}",
                expected_size,
                result.len()
            )));
        }

        Ok(result)
    }

    /// Decode multi-part compressed data (parallel)
    fn decode_multipart(&mut self, data: &[u8], header: &EacHeader) -> Result<Vec<u8>> {
        if data.len() < 12 {
            return Err(EacError::DecompressionFailed(
                "Multi-part header too short".to_string(),
            ));
        }

        // Parse multi-part header
        let chunk_count = u32::from_le_bytes([data[4], data[5], data[6], data[7]]) as usize;
        let chunk_size = u32::from_le_bytes([data[8], data[9], data[10], data[11]]) as usize;

        let size = header.uncompressed_size as usize;
        // Validate before allocating from a count supplied by the stream. Each
        // child has a length prefix and its own ordinary EAC header.
        if chunk_size == 0
            || chunk_count != size.div_ceil(chunk_size)
            || chunk_count > (data.len() - 12) / (4 + EacHeader::SIZE)
        {
            return Err(EacError::DecompressionFailed(
                "Invalid chunk dimensions".into(),
            ));
        }
        let mut chunks = Vec::with_capacity(chunk_count);
        let mut remaining = &data[12..];
        for index in 0..chunk_count {
            let Some((len, rest)) = remaining.split_first_chunk::<4>() else {
                return Err(EacError::DecompressionFailed("Missing chunk length".into()));
            };
            let Some((chunk, rest)) = rest.split_at_checked(u32::from_le_bytes(*len) as usize)
            else {
                return Err(EacError::DecompressionFailed("Truncated chunk".into()));
            };
            let child = EacHeader::from_bytes(chunk)?;
            let expected = chunk_size.min(size - index * chunk_size);
            if child.uncompressed_size as usize != expected
                || child.compression_type != header.compression_type
            {
                return Err(EacError::DecompressionFailed(
                    "Inconsistent chunk header".into(),
                ));
            }
            chunks.push((child, &chunk[EacHeader::SIZE..]));
            remaining = rest;
        }
        if !remaining.is_empty() {
            return Err(EacError::DecompressionFailed(
                "Unexpected trailing chunks".into(),
            ));
        }

        // The encoder writes independent single frames. Avoid recursively
        // interpreting arbitrary payloads as another multipart container.
        let decode = |(child, body): &(EacHeader, &[u8])| self.decode_single_part(body, child);
        let decoded: Result<Vec<_>> = if self.config.parallel && chunk_count > 1 {
            chunks.par_iter().map(decode).collect()
        } else {
            chunks.iter().map(decode).collect()
        };
        Ok(decoded?.concat())
    }

    /// Get information about compressed data without decompressing
    pub fn probe(&self, data: &[u8]) -> Result<CompressionInfo> {
        if data.len() < EacHeader::SIZE {
            return Err(EacError::BufferTooSmall {
                needed: EacHeader::SIZE,
                available: data.len(),
            });
        }

        let header = EacHeader::from_bytes(data)?;
        let compressed_data = &data[EacHeader::SIZE..];

        let is_multipart = Self::is_multipart(&header, compressed_data);

        let (chunk_count, chunk_size) = if is_multipart && compressed_data.len() >= 12 {
            let chunk_count = u32::from_le_bytes([
                compressed_data[4],
                compressed_data[5],
                compressed_data[6],
                compressed_data[7],
            ]) as usize;
            let chunk_size = u32::from_le_bytes([
                compressed_data[8],
                compressed_data[9],
                compressed_data[10],
                compressed_data[11],
            ]) as usize;
            (chunk_count, chunk_size)
        } else {
            (1, compressed_data.len())
        };

        Ok(CompressionInfo {
            compression_type: header.compression_type,
            uncompressed_size: header.uncompressed_size as usize,
            compressed_size: data.len(),
            is_multipart,
            chunk_count,
            chunk_size,
            compression_ratio: data.len() as f64 / header.uncompressed_size as f64,
        })
    }

    /// Validate compressed data format without decompressing
    pub fn validate(&self, data: &[u8]) -> Result<bool> {
        let info = self.probe(data)?;

        // Basic format validation
        if info.uncompressed_size == 0 && info.compression_type != CompressionType::None {
            return Ok(false);
        }

        if info.compressed_size < EacHeader::SIZE {
            return Ok(false);
        }

        // More detailed validation could be added here
        Ok(true)
    }
}

impl Default for Decoder {
    fn default() -> Self {
        Self::new()
    }
}

/// Information about compressed data
#[derive(Debug, Clone)]
pub struct CompressionInfo {
    pub compression_type: CompressionType,
    pub uncompressed_size: usize,
    pub compressed_size: usize,
    pub is_multipart: bool,
    pub chunk_count: usize,
    pub chunk_size: usize,
    pub compression_ratio: f64,
}

impl CompressionInfo {
    pub fn is_compressed(&self) -> bool {
        self.compression_type != CompressionType::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CompressionType, compress, encoder::Encoder};

    #[test]
    fn test_decoder_config_default() {
        let config = DecoderConfig::default();
        assert!(config.parallel);
        assert_eq!(config.memory_limit, 512 * 1024 * 1024);
        assert!(config.verify_integrity);
    }

    #[test]
    fn test_decode_uncompressed() {
        let mut decoder = Decoder::new();

        // Create uncompressed data
        let original = b"Hello, World!";
        let compressed = Encoder::new()
            .encode(original, CompressionType::None)
            .unwrap();
        let decompressed = decoder.decode(&compressed).unwrap();

        assert_eq!(original, &decompressed[..]);
    }

    #[test]
    fn test_probe_compressed_data() {
        let decoder = Decoder::new();

        let original = b"This is test data for compression analysis.";
        let compressed = compress(original, CompressionType::RefPack).unwrap();
        let info = decoder.probe(&compressed).unwrap();

        assert_eq!(info.compression_type, CompressionType::RefPack);
        assert_eq!(info.uncompressed_size, original.len());
        assert!(info.is_compressed());
        assert!(!info.is_multipart);
    }

    #[test]
    fn test_validate_compressed_data() {
        let decoder = Decoder::new();

        // Valid compressed data
        let original = b"Valid test data";
        let compressed = compress(original, CompressionType::RefPack).unwrap();
        assert!(decoder.validate(&compressed).unwrap());

        // Invalid data (too short)
        let invalid_data = b"ABC";
        assert!(matches!(
            decoder.validate(invalid_data),
            Err(EacError::BufferTooSmall { .. })
        ));
    }

    #[test]
    fn test_compression_info() {
        let mut bytes = EacHeader::new(CompressionType::RefPack, 1000)
            .to_bytes()
            .to_vec();
        bytes.resize(600, 0);
        let info = Decoder::new().probe(&bytes).unwrap();
        assert_eq!(info.compression_ratio, 0.6);
        assert!(info.is_compressed());
    }

    #[test]
    fn multipart_uses_one_format_for_both_encoders_and_decoders() {
        let input = b"MULT remains ordinary data, including inside a chunk";
        let mut encoder = Encoder::with_config(crate::encoder::EncoderConfig {
            adaptive: false,
            chunk_size: 7,
            ..Default::default()
        });
        for kind in [
            CompressionType::None,
            CompressionType::RefPack,
            CompressionType::BTree,
            CompressionType::Huffman,
        ] {
            let encoded = crate::compress_parallel(input, kind, 7).unwrap();
            assert_eq!(encoder.encode(input, kind).unwrap(), encoded);
            assert_eq!(crate::decompress(&encoded).unwrap(), input);
            let mut decoder = Decoder::with_config(DecoderConfig {
                parallel: false,
                ..Default::default()
            });
            let info = decoder.probe(&encoded).unwrap();
            assert_eq!(info.chunk_count, input.len().div_ceil(7));
            assert_eq!(info.chunk_size, 7);
            assert_eq!(decoder.decode(&encoded).unwrap(), input);
            assert!(crate::compress_parallel(input, kind, 0).is_err());
        }
        let single = compress(input, CompressionType::None).unwrap();
        assert!(!Decoder::new().probe(&single).unwrap().is_multipart);
        assert_eq!(crate::decompress(&single).unwrap(), input);
    }

    #[test]
    fn multipart_validates_limits_counts_and_sizes_before_decoding() {
        let encoded = crate::compress_parallel(b"abcdefghijkl", CompressionType::BTree, 5).unwrap();
        let mut limited = Decoder::with_config(DecoderConfig {
            memory_limit: 8,
            ..Default::default()
        });
        assert!(limited.decode(&encoded).is_err());
        for offset in [12, 16, 20, 28] {
            let mut bad = encoded.clone();
            bad[offset..offset + 4].copy_from_slice(&u32::MAX.to_le_bytes());
            assert!(crate::decompress(&bad).is_err());
        }
        let mut bad = encoded.clone();
        bad[16..20].fill(0);
        assert!(crate::decompress(&bad).is_err());
        assert!(crate::decompress(&encoded[..encoded.len() - 1]).is_err());
    }

    #[test]
    fn test_memory_limit() {
        let config = DecoderConfig {
            memory_limit: 100, // Very small limit
            ..Default::default()
        };

        let mut decoder = Decoder::with_config(config);

        // Try to decode data that would exceed memory limit
        let large_data = vec![0u8; 1000];
        let compressed = Encoder::new()
            .encode(&large_data, CompressionType::None)
            .unwrap();

        assert!(matches!(
            decoder.decode(&compressed),
            Err(EacError::DecompressionFailed(msg)) if msg.contains("exceeds memory limit")
        ));
    }
}
