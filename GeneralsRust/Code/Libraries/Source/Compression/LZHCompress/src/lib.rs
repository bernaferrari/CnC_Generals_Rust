#![cfg_attr(test, cfg(feature = "internal"))]
#![cfg_attr(not(test), deny(clippy::unwrap_used))]
//! # LZH Compression Library
//!
//! The Rust stream combines LZ77 sliding-window matches with a fixed
//! codebook. The optional parallel encoder joins independently compressed
//! chunks before padding and emits one ordinary stream with a single CRC.
//! Retail LZHL interoperability is unverified.
//!
//! ## Example Usage
//!
//! ```rust,no_run
//! use lzh_compression::*;
//!
//! // Basic compression
//! let data = b"This is test data that will be compressed using LZH algorithm.";
//! let compressed = compress(data, CompressionLevel::Default)?;
//! let decompressed = decompress(&compressed)?;
//! assert_eq!(data, &decompressed[..]);
//!
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

use thiserror::Error;

#[cfg(feature = "parallel")]
pub use compress::compress_parallel;

pub mod compress;
pub mod decompress;
pub mod dictionary;

/// LZH compression error types
#[derive(Error, Debug)]
pub enum LzhError {
    #[error("Compression failed: {0}")]
    CompressionFailed(String),

    #[error("Decompression failed: {0}")]
    DecompressionFailed(String),

    #[error("Invalid header: {0}")]
    InvalidHeader(String),

    #[error("Buffer too small: need {needed}, got {available}")]
    BufferTooSmall { needed: usize, available: usize },

    #[error("Dictionary error: {0}")]
    DictionaryError(String),

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Invalid compression level: {0}")]
    InvalidCompressionLevel(u8),
}

pub type Result<T> = std::result::Result<T, LzhError>;

/// Compression levels for LZH algorithm
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
#[derive(Default)]
pub enum CompressionLevel {
    /// Fastest compression, lower ratio
    Fast = 1,
    /// Balanced speed/ratio
    #[default]
    Default = 5,
    /// Best compression ratio, slower
    High = 9,
    /// Maximum compression with all optimizations
    Maximum = 15,
}

impl CompressionLevel {
    /// Get window size for compression level
    pub fn window_size(&self) -> usize {
        match self {
            Self::Fast => 4096,     // 4KB
            Self::Default => 8192,  // 8KB
            Self::High => 16384,    // 16KB
            Self::Maximum => 32768, // 32KB
        }
    }

    /// Get maximum match length
    pub fn max_match_length(&self) -> usize {
        match self {
            Self::Fast => 32,
            Self::Default => 64,
            Self::High => 128,
            Self::Maximum => 256,
        }
    }

    /// Get number of hash chains to search
    pub fn search_depth(&self) -> usize {
        match self {
            Self::Fast => 4,
            Self::Default => 16,
            Self::High => 64,
            Self::Maximum => 256,
        }
    }
}

impl TryFrom<u8> for CompressionLevel {
    type Error = LzhError;

    fn try_from(value: u8) -> Result<Self> {
        match value {
            1 => Ok(Self::Fast),
            5 => Ok(Self::Default),
            9 => Ok(Self::High),
            15 => Ok(Self::Maximum),
            _ => Err(LzhError::InvalidCompressionLevel(value)),
        }
    }
}

/// LZH file header format
#[derive(Debug, Clone)]
pub struct LzhHeader {
    pub signature: [u8; 4], // "LZH\0"
    pub version: u16,       // Format version
    pub compression_level: CompressionLevel,
    pub uncompressed_size: u64, // Original data size
    pub compressed_size: u64,   // Compressed data size
    pub crc32: u32,             // CRC32 of original data
    pub flags: u32,             // Compression flags
}

impl LzhHeader {
    pub const SIZE: usize = 32;
    pub const SIGNATURE: [u8; 4] = *b"LZH\0";
    pub const VERSION: u16 = 2;

    /// Create new header
    pub fn new(
        compression_level: CompressionLevel,
        uncompressed_size: u64,
        compressed_size: u64,
        crc32: u32,
    ) -> Self {
        Self {
            signature: Self::SIGNATURE,
            version: Self::VERSION,
            compression_level,
            uncompressed_size,
            compressed_size,
            crc32,
            flags: 0,
        }
    }

    /// Parse header from bytes
    pub fn from_bytes(data: &[u8]) -> Result<Self> {
        if data.len() < Self::SIZE {
            return Err(LzhError::BufferTooSmall {
                needed: Self::SIZE,
                available: data.len(),
            });
        }

        let mut signature = [0u8; 4];
        signature.copy_from_slice(&data[0..4]);

        if signature != Self::SIGNATURE {
            return Err(LzhError::InvalidHeader(format!(
                "Invalid signature: expected {:?}, got {:?}",
                Self::SIGNATURE,
                signature
            )));
        }

        let version = u16::from_le_bytes([data[4], data[5]]);
        if version != Self::VERSION {
            return Err(LzhError::InvalidHeader(format!(
                "Unsupported version: {}",
                version
            )));
        }

        let compression_level = CompressionLevel::try_from(data[6])?;
        let uncompressed_size = u64::from_le_bytes([
            data[8], data[9], data[10], data[11], data[12], data[13], data[14], data[15],
        ]);
        let compressed_size = u64::from_le_bytes([
            data[16], data[17], data[18], data[19], data[20], data[21], data[22], data[23],
        ]);
        let crc32 = u32::from_le_bytes([data[24], data[25], data[26], data[27]]);
        let flags = u32::from_le_bytes([data[28], data[29], data[30], data[31]]);

        Ok(Self {
            signature,
            version,
            compression_level,
            uncompressed_size,
            compressed_size,
            crc32,
            flags,
        })
    }

    /// Convert header to bytes
    pub fn to_bytes(&self) -> [u8; Self::SIZE] {
        let mut bytes = [0u8; Self::SIZE];

        bytes[0..4].copy_from_slice(&self.signature);
        bytes[4..6].copy_from_slice(&self.version.to_le_bytes());
        bytes[6] = self.compression_level as u8;
        bytes[7] = 0; // Reserved
        bytes[8..16].copy_from_slice(&self.uncompressed_size.to_le_bytes());
        bytes[16..24].copy_from_slice(&self.compressed_size.to_le_bytes());
        bytes[24..28].copy_from_slice(&self.crc32.to_le_bytes());
        bytes[28..32].copy_from_slice(&self.flags.to_le_bytes());

        bytes
    }
}

/// LZH match structure for dictionary coding
#[derive(Debug, Clone, Copy)]
pub struct LzhMatch {
    pub length: usize,   // Length of match
    pub distance: usize, // Distance back in buffer
}

impl LzhMatch {
    pub fn new(length: usize, distance: usize) -> Self {
        Self { length, distance }
    }

    pub fn is_valid(&self) -> bool {
        self.length >= 3 && self.distance > 0
    }
}

/// Compression statistics
#[derive(Debug, Clone)]
pub struct CompressionStats {
    pub original_size: usize,
    pub compressed_size: usize,
    pub compression_ratio: f64,
    pub compression_time: std::time::Duration,
    pub matches_found: usize,
    pub literals_encoded: usize,
}

impl CompressionStats {
    pub fn space_saving(&self) -> f64 {
        1.0 - self.compression_ratio
    }
}

/// High-level compression function
pub fn compress(data: &[u8], level: CompressionLevel) -> Result<Vec<u8>> {
    let mut compressor = compress::LzhCompressor::new(level);
    compressor.compress(data)
}

/// High-level raw compression function (no LZH header)
pub fn compress_raw(data: &[u8], level: CompressionLevel) -> Result<Vec<u8>> {
    let mut compressor = compress::LzhCompressor::new(level);
    compressor.compress_raw(data)
}

/// High-level decompression function  
pub fn decompress(data: &[u8]) -> Result<Vec<u8>> {
    let mut decompressor = decompress::LzhDecompressor::new();
    decompressor.decompress(data)
}

/// High-level raw decompression function (no LZH header)
pub fn decompress_raw(data: &[u8], output_size: usize) -> Result<Vec<u8>> {
    decompress::decompress_raw(data, output_size)
}

/// Calculate maximum compressed size for raw buffers (no LZH header)
pub fn calc_max_compressed_size_raw(uncompressed_size: usize) -> usize {
    compress::LzhCompressor::calc_max_compressed_size_raw(uncompressed_size)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn test_compression_levels() {
        let levels = [
            CompressionLevel::Fast,
            CompressionLevel::Default,
            CompressionLevel::High,
            CompressionLevel::Maximum,
        ];

        for level in &levels {
            assert!(level.window_size() >= 4096);
            assert!(level.max_match_length() >= 32);
            let dictionary = dictionary::Dictionary::new(level.window_size());
            assert_eq!(dictionary.window_size(), level.window_size());
            assert!(level.search_depth() >= 4);
        }

        // Higher levels should have larger parameters
        assert!(CompressionLevel::Maximum.window_size() > CompressionLevel::Fast.window_size());
        assert!(CompressionLevel::High.search_depth() > CompressionLevel::Default.search_depth());
    }

    #[test]
    fn test_lzh_header() {
        let header = LzhHeader::new(CompressionLevel::High, 12345, 8765, 0xDEADBEEF);
        let bytes = header.to_bytes();
        let parsed = LzhHeader::from_bytes(&bytes).unwrap();

        assert_eq!(header.signature, parsed.signature);
        assert_eq!(header.version, parsed.version);
        assert_eq!(header.compression_level, parsed.compression_level);
        assert_eq!(header.uncompressed_size, parsed.uncompressed_size);
        assert_eq!(header.compressed_size, parsed.compressed_size);
        assert_eq!(header.crc32, parsed.crc32);
    }

    #[test]
    fn test_lzh_match() {
        let valid_match = LzhMatch::new(10, 5);
        assert!(valid_match.is_valid());

        let invalid_match = LzhMatch::new(2, 5); // Too short
        assert!(!invalid_match.is_valid());

        let zero_distance = LzhMatch::new(10, 0); // Zero distance
        assert!(!zero_distance.is_valid());
    }

    #[test]
    fn test_compression_level_conversion() {
        assert_eq!(
            CompressionLevel::try_from(1).unwrap(),
            CompressionLevel::Fast
        );
        assert_eq!(
            CompressionLevel::try_from(5).unwrap(),
            CompressionLevel::Default
        );
        assert_eq!(
            CompressionLevel::try_from(9).unwrap(),
            CompressionLevel::High
        );
        assert_eq!(
            CompressionLevel::try_from(15).unwrap(),
            CompressionLevel::Maximum
        );

        assert!(CompressionLevel::try_from(99).is_err());
    }

    proptest! {
        #[test]
        fn test_header_roundtrip(
            uncompressed_size in 0u64..=u64::MAX,
            compressed_size in 0u64..=u64::MAX,
            crc32 in any::<u32>(),
        ) {
            let header = LzhHeader::new(CompressionLevel::Default, uncompressed_size, compressed_size, crc32);
            let bytes = header.to_bytes();
            let parsed = LzhHeader::from_bytes(&bytes).unwrap();

            assert_eq!(header.uncompressed_size, parsed.uncompressed_size);
            assert_eq!(header.compressed_size, parsed.compressed_size);
            assert_eq!(header.crc32, parsed.crc32);
        }
    }
}
pub mod nox_compress;
