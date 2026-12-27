//! Decoder for the Rust LZH fixed-table stream and optional CRC header.

use crate::{
    LzhError, LzhHeader, Result,
    compress::{DISTANCE_BITS, FIXED_TABLE_MARKER, MIN_MATCH_LENGTH},
};

/// LZH Decompressor state
pub struct LzhDecompressor {
    window_size: usize,

    // Bit reader state
    bit_buffer: u32,
    bit_count: u8,
    input_pos: usize,
}

impl LzhDecompressor {
    /// Create a new decompressor
    pub fn new() -> Self {
        Self::with_window_size(32768) // 32KB default window
    }

    /// Create decompressor with specific window size
    pub fn with_window_size(window_size: usize) -> Self {
        Self {
            window_size,
            bit_buffer: 0,
            bit_count: 0,
            input_pos: 0,
        }
    }

    /// Decompress data buffer
    ///
    /// Input should include the LZH header. Returns the decompressed data.
    pub fn decompress(&mut self, input: &[u8]) -> Result<Vec<u8>> {
        if input.is_empty() {
            return Ok(Vec::new());
        }

        // Parse header
        if input.len() < LzhHeader::SIZE {
            return Err(LzhError::BufferTooSmall {
                needed: LzhHeader::SIZE,
                available: input.len(),
            });
        }

        let header = LzhHeader::from_bytes(&input[0..LzhHeader::SIZE])?;

        // Setup for decompression
        let compressed_data = &input[LzhHeader::SIZE..];
        if header.compressed_size != compressed_data.len() as u64 {
            return Err(LzhError::InvalidHeader(
                "Compressed length mismatch".to_string(),
            ));
        }
        let output_size = usize::try_from(header.uncompressed_size).map_err(|_| {
            LzhError::InvalidHeader("Output size exceeds address space".to_string())
        })?;

        // Decompress the data
        let decompressed = self.decompress_internal(compressed_data, output_size)?;

        // Verify CRC32
        let calculated_crc = crc32fast::hash(&decompressed);
        if calculated_crc != header.crc32 {
            return Err(LzhError::DecompressionFailed(format!(
                "CRC mismatch: expected 0x{:08X}, got 0x{:08X}",
                header.crc32, calculated_crc
            )));
        }

        Ok(decompressed)
    }

    /// Decompress without header (raw compressed data)
    pub fn decompress_raw(&mut self, input: &[u8], expected_size: usize) -> Result<Vec<u8>> {
        self.decompress_internal(input, expected_size)
    }

    fn decompress_internal(&mut self, input: &[u8], output_size: usize) -> Result<Vec<u8>> {
        if input.is_empty() && output_size == 0 {
            return Ok(Vec::new());
        }
        if input.first() != Some(&FIXED_TABLE_MARKER) {
            return Err(LzhError::DecompressionFailed(
                "Missing fixed table marker".to_string(),
            ));
        }
        self.input_pos = 1;
        self.bit_buffer = 0;
        self.bit_count = 0;

        // A declared size alone must not cause an unbounded allocation.
        let mut output = Vec::with_capacity(output_size.min(input.len()));
        while output.len() < output_size {
            if self.read_bit(input)? {
                let length = self.read_bits(8, input)? as usize + MIN_MATCH_LENGTH;
                let distance = self.read_bits(DISTANCE_BITS, input)? as usize;
                if distance == 0 || distance > output.len() || distance > self.window_size {
                    return Err(LzhError::DecompressionFailed(format!(
                        "Invalid match distance: {} (output size: {})",
                        distance,
                        output.len()
                    )));
                }
                if length > output_size - output.len() {
                    return Err(LzhError::DecompressionFailed(
                        "Match exceeds expected output size".to_string(),
                    ));
                }
                // Recalculate after each byte so the back-reference can overlap
                // the region being appended. The output itself is the window.
                for _ in 0..length {
                    output.push(output[output.len() - distance]);
                }
            } else {
                // Literal codes arrive MSB first, unlike the match fields.
                output.push((self.read_bits(8, input)? as u8).reverse_bits());
            }
        }
        if self.input_pos != input.len() {
            return Err(LzhError::DecompressionFailed(
                "Trailing bytes after compressed data".to_string(),
            ));
        }
        Ok(output)
    }

    /// Read a single bit from input
    fn read_bit(&mut self, input: &[u8]) -> Result<bool> {
        if self.bit_count == 0 {
            if self.input_pos >= input.len() {
                return Err(LzhError::DecompressionFailed(
                    "Unexpected end of input".to_string(),
                ));
            }

            self.bit_buffer = input[self.input_pos] as u32;
            self.input_pos += 1;
            self.bit_count = 8;
        }

        let bit = (self.bit_buffer & 1) != 0;
        self.bit_buffer >>= 1;
        self.bit_count -= 1;

        Ok(bit)
    }

    /// Read multiple bits from input
    fn read_bits(&mut self, count: u8, input: &[u8]) -> Result<u32> {
        let mut result = 0u32;
        for i in 0..count {
            let bit = self.read_bit(input)?;
            if bit {
                result |= 1 << i;
            }
        }
        Ok(result)
    }
}

impl Default for LzhDecompressor {
    fn default() -> Self {
        Self::new()
    }
}

/// Decompress raw data without header
pub fn decompress_raw(input: &[u8], output_size: usize) -> Result<Vec<u8>> {
    let mut decompressor = LzhDecompressor::new();
    decompressor.decompress_raw(input, output_size)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CompressionLevel, compress::LzhCompressor};

    #[test]
    fn test_decompressor_creation() {
        let decompressor = LzhDecompressor::new();
        assert_eq!(decompressor.window_size, 32768);
    }

    #[test]
    fn test_empty_decompression() {
        let mut decompressor = LzhDecompressor::new();
        let result = decompressor.decompress(&[]);
        assert!(result.is_ok());
        assert!(result.unwrap().is_empty());
    }

    #[test]
    fn test_compress_decompress_roundtrip() {
        let original = b"Hello, World! This is a test of LZH compression.";

        // Compress
        let mut compressor = LzhCompressor::new(CompressionLevel::Default);
        let compressed = compressor.compress(original).unwrap();

        // Decompress
        let mut decompressor = LzhDecompressor::new();
        let decompressed = decompressor.decompress(&compressed).unwrap();

        assert_eq!(original.as_ref(), decompressed.as_slice());
    }

    #[test]
    fn fixed_stream_has_exact_literal_and_match_codes() {
        // 0xff, three MSB-first literal codes, then a match of length 3
        // and distance 3. Fields straddle byte boundaries.
        let wire = [0xff, 0x04, 0x09, 0x11, 0x0e, 0x30, 0, 0];
        let mut compressor = LzhCompressor::new(CompressionLevel::Default);
        assert_eq!(compressor.compress_raw(b"ABCABC").unwrap(), wire);
        assert_eq!(compressor.literals_encoded(), 3);
        assert_eq!(compressor.matches_found(), 1);
        assert_eq!(decompress_raw(&wire, 6).unwrap(), b"ABCABC");

        for end in 0..wire.len() {
            assert!(decompress_raw(&wire[..end], 6).is_err());
        }
        assert!(decompress_raw(&wire, 5).is_err());
        assert!(decompress_raw(&wire, 7).is_err());
        assert!(decompress_raw(&[0xff, 1, 0, 0], 3).is_err());
        assert!(
            LzhDecompressor::with_window_size(2)
                .decompress_raw(&wire, 6)
                .is_err()
        );
    }

    #[test]
    fn independent_streams_reset_the_dictionary_and_statistics() {
        let mut compressor = LzhCompressor::new(CompressionLevel::Default);
        let mut decoder = LzhDecompressor::new();
        for bytes in [b"ABCABC".as_slice(), b"ABC", b"", b"ABC"] {
            let raw = compressor.compress_raw(bytes).unwrap();
            assert_eq!(decoder.decompress_raw(&raw, bytes.len()).unwrap(), bytes);
            assert_eq!(compressor.matches_found(), usize::from(bytes.len() > 3));
            assert_eq!(compressor.literals_encoded(), bytes.len().min(3));
        }
    }

    #[test]
    fn roundtrip_across_windows_and_block_boundaries() {
        let mut bytes = b"ABC".to_vec();
        bytes.resize(32768, 0);
        bytes.extend_from_slice(b"ABC");
        bytes.extend((0u8..=255).cycle().take(470000));
        for level in [
            CompressionLevel::Fast,
            CompressionLevel::Default,
            CompressionLevel::High,
            CompressionLevel::Maximum,
        ] {
            let mut compressor = LzhCompressor::new(level);
            let compressed = compressor.compress(&bytes).unwrap();
            assert!(compressed.len() < bytes.len());
            assert!(compressor.matches_found() > 0);
            assert_eq!(
                LzhDecompressor::new().decompress(&compressed).unwrap(),
                bytes
            );
        }
    }

    #[test]
    fn framed_stream_rejects_bad_length_and_crc() {
        let mut compressor = LzhCompressor::new(CompressionLevel::High);
        let compressed = compressor.compress(b"abcabc").unwrap();
        for offset in [8, 16, 24] {
            let mut malformed = compressed.clone();
            malformed[offset] ^= 1;
            assert!(LzhDecompressor::new().decompress(&malformed).is_err());
        }
        let mut malformed = compressed;
        malformed[8..16].copy_from_slice(&u64::MAX.to_le_bytes());
        assert!(LzhDecompressor::new().decompress(&malformed).is_err());
    }

    #[test]
    fn test_invalid_header() {
        let mut decompressor = LzhDecompressor::new();
        let bad_data = vec![0u8; 10]; // Too short for header
        let result = decompressor.decompress(&bad_data);
        assert!(result.is_err());
    }

    #[test]
    fn test_repetitive_data() {
        // Highly compressible repetitive data
        let original = b"AAAAAAAAAA".repeat(100);

        let mut compressor = LzhCompressor::new(CompressionLevel::High);
        let compressed = compressor.compress(&original).unwrap();

        let mut decompressor = LzhDecompressor::new();
        let decompressed = decompressor.decompress(&compressed).unwrap();

        assert_eq!(original, decompressed);
    }

    #[test]
    fn test_random_data() {
        // Less compressible random-like data
        let original: Vec<u8> = (0..1000).map(|i| ((i * 37 + 13) % 256) as u8).collect();

        let mut compressor = LzhCompressor::new(CompressionLevel::Default);
        let compressed = compressor.compress(&original).unwrap();

        let mut decompressor = LzhDecompressor::new();
        let decompressed = decompressor.decompress(&compressed).unwrap();

        assert_eq!(original, decompressed);
    }
}
