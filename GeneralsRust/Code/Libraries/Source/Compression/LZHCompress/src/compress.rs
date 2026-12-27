//! LZ77 with the fixed codebook used by this crate's 0xff decoder.
//!
//! The original NoxCompress.cpp calls an external LZHL library. Its sources
//! are absent here, so this stream is not evidence of retail compatibility.

use crate::{CompressionLevel, LzhHeader, LzhMatch, Result, dictionary::Dictionary};

/// Maximum block size for compression (matches C++ BLOCKSIZE = 500000)
const MAX_BLOCK_SIZE: usize = 500_000;

/// Minimum match length to be worth encoding
pub(super) const MIN_MATCH_LENGTH: usize = 3;
pub(super) const FIXED_TABLE_MARKER: u8 = 0xff;
pub(super) const DISTANCE_BITS: u8 = 15;
const MAX_DISTANCE: usize = (1 << DISTANCE_BITS) - 1;

/// LZH Compressor state
pub struct LzhCompressor {
    level: CompressionLevel,
    dictionary: Dictionary,
    stats: CompressorStats,
}

/// Internal statistics for compression
#[derive(Debug, Default)]
struct CompressorStats {
    matches_found: usize,
    literals_encoded: usize,
}

impl LzhCompressor {
    /// Create a new compressor with specified compression level
    pub fn new(level: CompressionLevel) -> Self {
        Self {
            level,
            dictionary: Dictionary::new(level.window_size()),
            stats: CompressorStats::default(),
        }
    }

    /// Compress data buffer
    ///
    /// Returns compressed data with LZH header prepended.
    pub fn compress(&mut self, data: &[u8]) -> Result<Vec<u8>> {
        Ok(self.encode_stream(data).finish_framed(data, self.level))
    }

    /// Upper bound for a framed stream.
    pub fn calc_max_compressed_size(uncompressed_size: usize) -> usize {
        Self::calc_max_compressed_size_raw(uncompressed_size) + LzhHeader::SIZE
    }

    /// Each literal uses nine bits. A 24-bit match replaces at least three literals.
    pub fn calc_max_compressed_size_raw(uncompressed_size: usize) -> usize {
        (uncompressed_size * 9) / 8 + 1024
    }

    /// Compress an independent stream without an LZH header.
    pub fn compress_raw(&mut self, input: &[u8]) -> Result<Vec<u8>> {
        Ok(self.encode_stream(input).finish())
    }

    fn encode_stream(&mut self, input: &[u8]) -> FixedHuffmanEncoder {
        self.stats = CompressorStats::default();
        self.dictionary.clear();
        let mut encoder = FixedHuffmanEncoder::new(input.len());
        for block in input.chunks(MAX_BLOCK_SIZE) {
            self.compress_block(block, &mut encoder);
        }
        encoder
    }

    fn compress_block(&mut self, block: &[u8], encoder: &mut FixedHuffmanEncoder) {
        let mut pos = 0;
        while pos < block.len() {
            let best = self.find_best_match(block, pos);
            // A full 32 KiB window has one more position than a nonzero
            // 15-bit distance can represent. Never clamp a back-reference.
            let length = if best.is_valid() && best.distance <= MAX_DISTANCE {
                encoder.encode_match(best);
                self.stats.matches_found += 1;
                best.length
            } else {
                encoder.encode_literal(block[pos]);
                self.stats.literals_encoded += 1;
                1
            };
            for &byte in &block[pos..pos + length] {
                self.dictionary.add_byte(byte);
            }
            pos += length;
        }
    }

    /// Find the best match in the dictionary
    fn find_best_match(&self, data: &[u8], pos: usize) -> LzhMatch {
        if pos + MIN_MATCH_LENGTH > data.len() {
            return LzhMatch::new(0, 0);
        }

        let search_depth = self.level.search_depth();
        let max_length = std::cmp::min(self.level.max_match_length(), data.len() - pos);

        self.dictionary
            .find_longest_match(&data[pos..], MIN_MATCH_LENGTH, max_length, search_depth)
    }

    /// Get number of matches found
    pub fn matches_found(&self) -> usize {
        self.stats.matches_found
    }

    /// Get number of literals encoded
    pub fn literals_encoded(&self) -> usize {
        self.stats.literals_encoded
    }
}

/// Encode chunks independently, then concatenate their unpadded bits. Each
/// distance stays local to its chunk, so an ordinary decoder can read the result.
#[cfg(feature = "parallel")]
pub fn compress_parallel(
    data: &[u8],
    level: CompressionLevel,
    chunk_size: usize,
) -> Result<Vec<u8>> {
    use rayon::prelude::*;

    if chunk_size == 0 {
        return Err(crate::LzhError::CompressionFailed("Zero chunk size".into()));
    }
    if data.len() <= chunk_size {
        return crate::compress(data, level);
    }
    let chunks: Vec<_> = data
        .par_chunks(chunk_size)
        .map_init(
            || LzhCompressor::new(level),
            |compressor, chunk| compressor.encode_stream(chunk),
        )
        .collect();
    let mut combined = FixedHuffmanEncoder::new(data.len());
    for chunk in chunks {
        // Skip the per-chunk marker. Only the complete stream gets padding.
        let bytes = &chunk.output[1..];
        if combined.bit_count == 0 {
            combined.output.extend_from_slice(bytes);
        } else {
            for &byte in bytes {
                combined.write_bits(u32::from(byte), 8);
            }
        }
        combined.write_bits(chunk.pending, chunk.bit_count);
    }
    Ok(combined.finish_framed(data, level))
}

/// The 0xff marker selects a fixed table. There are no code lengths or
/// frequencies on the wire from which a decoder could rebuild a custom tree.
struct FixedHuffmanEncoder {
    output: Vec<u8>,
    pending: u32,
    bit_count: u8,
}

impl FixedHuffmanEncoder {
    fn new(input_size: usize) -> Self {
        let mut output = Vec::with_capacity(input_size + 1);
        output.push(FIXED_TABLE_MARKER);
        Self {
            output,
            pending: 0,
            bit_count: 0,
        }
    }

    fn encode_literal(&mut self, byte: u8) {
        // The zero tag comes first, followed by the eight-bit canonical
        // literal code, most significant bit first.
        self.write_bits(u32::from(byte.reverse_bits()) << 1, 9);
    }

    fn encode_match(&mut self, found: LzhMatch) {
        // Match fields, unlike the literal codes, are read least bit first.
        let length = (found.length - MIN_MATCH_LENGTH) as u32;
        let distance = found.distance as u32;
        self.write_bits(1 | (length << 1) | (distance << 9), 9 + DISTANCE_BITS);
    }

    fn write_bits(&mut self, bits: u32, count: u8) {
        // At most seven pending bits and one 24-bit match fit in a u32.
        self.pending |= bits << self.bit_count;
        self.bit_count += count;
        while self.bit_count >= 8 {
            self.output.push(self.pending as u8);
            self.pending >>= 8;
            self.bit_count -= 8;
        }
    }

    fn finish(mut self) -> Vec<u8> {
        if self.bit_count > 0 {
            self.output.push(self.pending as u8);
        }
        if self.output.len() == 1 {
            self.output.clear();
        }
        self.output
    }

    fn finish_framed(self, data: &[u8], level: CompressionLevel) -> Vec<u8> {
        let payload = self.finish();
        if data.is_empty() {
            return payload;
        }
        let header = LzhHeader::new(
            level,
            data.len() as u64,
            payload.len() as u64,
            crc32fast::hash(data),
        );
        let mut result = Vec::with_capacity(LzhHeader::SIZE + payload.len());
        result.extend_from_slice(&header.to_bytes());
        result.extend_from_slice(&payload);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_compressor_creation() {
        let compressor = LzhCompressor::new(CompressionLevel::Default);
        assert_eq!(compressor.matches_found(), 0);
        assert_eq!(compressor.literals_encoded(), 0);
    }

    #[test]
    fn test_empty_compression() {
        let mut compressor = LzhCompressor::new(CompressionLevel::Fast);
        let result = compressor.compress(&[]);
        assert!(result.is_ok());
        assert!(result.unwrap().is_empty());
    }

    #[test]
    fn test_small_compression() {
        let mut compressor = LzhCompressor::new(CompressionLevel::Default);
        let data = b"Hello, World!";
        let result = compressor.compress(data);
        assert!(result.is_ok());

        let compressed = result.unwrap();
        assert!(compressed.len() >= LzhHeader::SIZE);
    }

    #[test]
    fn test_max_compressed_size_calculation() {
        assert!(LzhCompressor::calc_max_compressed_size(1000) > 1000);
        assert!(LzhCompressor::calc_max_compressed_size(0) >= LzhHeader::SIZE);
    }

    #[cfg(feature = "parallel")]
    #[test]
    fn parallel_chunks_preserve_unaligned_bits_and_full_crc() {
        let data = b"abcabcabcabc---ABCABCABCABC\0\0\0xyz";
        for chunk_size in 1..=data.len() + 1 {
            let encoded = compress_parallel(data, CompressionLevel::Fast, chunk_size).unwrap();
            let header = LzhHeader::from_bytes(&encoded).unwrap();
            assert_eq!(header.crc32, crc32fast::hash(data));
            assert_eq!(
                header.compressed_size as usize,
                encoded.len() - LzhHeader::SIZE
            );
            assert_eq!(encoded[LzhHeader::SIZE], FIXED_TABLE_MARKER);
            assert_eq!(crate::decompress(&encoded).unwrap(), data);
        }
        assert!(compress_parallel(data, CompressionLevel::Fast, 0).is_err());
    }

    #[test]
    fn test_huffman_encoder() {
        let mut encoder = FixedHuffmanEncoder::new(2);
        encoder.encode_literal(65);
        encoder.encode_literal(66);
        assert_eq!(encoder.finish(), [0xff, 0x04, 0x09, 0x01]);
    }
}
