//! EAC algorithm selection and serial or parallel frame encoding.

use crate::{CompressionType, EacHeader, Result};

/// Configuration options for encoding
#[derive(Debug, Clone)]
pub struct EncoderConfig {
    /// Compression level (1-9, higher = better compression, slower)
    pub compression_level: u8,
    /// Enable parallel processing for large data
    pub parallel: bool,
    /// Chunk size for parallel processing
    pub chunk_size: usize,
    /// Enable SIMD optimizations
    pub use_simd: bool,
    /// Memory limit for compression (bytes)
    pub memory_limit: usize,
    /// Enable adaptive compression type selection
    pub adaptive: bool,
}

impl Default for EncoderConfig {
    fn default() -> Self {
        Self {
            compression_level: 6,
            parallel: true,
            chunk_size: 64 * 1024, // 64KB chunks
            use_simd: cfg!(feature = "simd"),
            memory_limit: 256 * 1024 * 1024, // 256MB
            adaptive: true,
        }
    }
}

/// High-performance EAC encoder
pub struct Encoder {
    config: EncoderConfig,
}

impl Encoder {
    /// Create new encoder with default configuration
    pub fn new() -> Self {
        Self::with_config(EncoderConfig::default())
    }

    /// Create encoder with custom configuration
    pub fn with_config(config: EncoderConfig) -> Self {
        Self { config }
    }

    /// Encode data using specified compression type
    pub fn encode(&mut self, data: &[u8], compression_type: CompressionType) -> Result<Vec<u8>> {
        if data.is_empty() {
            return Ok(EacHeader::new(CompressionType::None, 0).to_bytes().to_vec());
        }

        // Adaptive compression type selection
        let actual_type = if self.config.adaptive && compression_type != CompressionType::None {
            self.select_optimal_compression(data)
        } else {
            compression_type
        };

        // Choose encoding strategy based on data size and configuration
        if self.config.parallel && data.len() > self.config.chunk_size.saturating_mul(4) {
            crate::compress_parallel(data, actual_type, self.config.chunk_size)
        } else {
            crate::compress(data, actual_type)
        }
    }

    /// Select optimal compression type based on data analysis
    fn select_optimal_compression(&self, data: &[u8]) -> CompressionType {
        if data.len() < 1024 {
            return CompressionType::RefPack;
        }

        // Parallel analysis of data characteristics
        let (entropy, (repetition_ratio, pattern_count)) = rayon::join(
            || self.calculate_entropy(data),
            || {
                (
                    self.calculate_repetition_ratio(data),
                    self.calculate_pattern_count(data),
                )
            },
        );

        log::debug!(
            "Data analysis: entropy={:.3}, repetition={:.3}, patterns={}",
            entropy,
            repetition_ratio,
            pattern_count
        );

        // Decision tree based on data characteristics
        if entropy < 0.4 && repetition_ratio > 0.4 {
            CompressionType::BTree
        } else if entropy < 0.6 || pattern_count > data.len() / 8 {
            CompressionType::Huffman
        } else {
            CompressionType::RefPack
        }
    }

    /// Shannon entropy normalized to the eight bits in a byte.
    fn calculate_entropy(&self, data: &[u8]) -> f64 {
        let mut counts = [0usize; 256];
        for &byte in data {
            counts[byte as usize] += 1;
        }

        let len = data.len() as f64;
        let mut entropy = 0.0;

        for &count in &counts {
            if count > 0 {
                let p = count as f64 / len;
                entropy -= p * p.log2();
            }
        }

        entropy / 8.0
    }

    /// Equal pairs per aligned four-byte pattern. This score can exceed one.
    /// Each occurrence adds exactly one pair for each previous occurrence.
    fn calculate_repetition_ratio(&self, data: &[u8]) -> f64 {
        let (patterns, _) = data.as_chunks::<4>();
        if patterns.len() < 2 {
            return 0.0;
        }

        let mut counts = std::collections::HashMap::new();
        let mut pairs = 0u128;
        for &pattern in patterns {
            let previous = counts.entry(pattern).or_insert(0usize);
            pairs += *previous as u128;
            *previous += 1;
        }
        pairs as f64 / patterns.len() as f64
    }

    /// Count distinct patterns in data
    fn calculate_pattern_count(&self, data: &[u8]) -> usize {
        use std::collections::HashSet;

        if data.len() < 4 {
            return data.len();
        }

        let mut patterns = HashSet::new();
        for window in data.windows(4) {
            patterns.insert([window[0], window[1], window[2], window[3]]);
        }

        patterns.len()
    }

    /// Get compression statistics
    pub fn get_stats(&self, original_size: usize, compressed_size: usize) -> CompressionStats {
        CompressionStats {
            original_size,
            compressed_size,
            compression_ratio: compressed_size as f64 / original_size as f64,
            space_saving: 1.0 - (compressed_size as f64 / original_size as f64),
        }
    }
}

impl Default for Encoder {
    fn default() -> Self {
        Self::new()
    }
}

/// Compression statistics
#[derive(Debug, Clone)]
pub struct CompressionStats {
    pub original_size: usize,
    pub compressed_size: usize,
    pub compression_ratio: f64,
    pub space_saving: f64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn test_encoder_config_default() {
        let config = EncoderConfig::default();
        assert_eq!(config.compression_level, 6);
        assert!(config.parallel);
        assert_eq!(config.chunk_size, 64 * 1024);
    }

    #[test]
    fn test_encoder_empty_data() {
        let mut encoder = Encoder::new();
        let compressed = encoder.encode(&[], CompressionType::RefPack).unwrap();
        assert_eq!(compressed.len(), EacHeader::SIZE);
    }

    #[test]
    fn test_adaptive_compression() {
        let mut encoder = Encoder::with_config(EncoderConfig {
            adaptive: true,
            ..Default::default()
        });

        // Test with highly repetitive data (should choose BTree)
        let repetitive_data = vec![0u8; 1024];
        let compressed = encoder
            .encode(&repetitive_data, CompressionType::RefPack)
            .unwrap();

        // Should be well compressed
        assert!(compressed.len() < repetitive_data.len());
    }

    #[test]
    fn test_entropy_calculation() {
        let encoder = Encoder::new();

        // All same bytes = low entropy
        let uniform_data = vec![42u8; 1000];
        let entropy = encoder.calculate_entropy(&uniform_data);
        assert!(entropy < 0.1);

        // Random bytes = high entropy
        let random_data: Vec<u8> = (0..1000).map(|i| (i * 37 % 256) as u8).collect();
        let entropy = encoder.calculate_entropy(&random_data);
        assert!(entropy > 0.5);
    }

    proptest! {
        #[test]
        fn adaptive_entropy_is_normalized(data in any::<Vec<u8>>()) {
            let entropy = Encoder::new().calculate_entropy(&data);
            prop_assert!((0.0..=1.0).contains(&entropy));
        }

        #[test]
        fn adaptive_repetition_matches_aligned_pairs(
            pattern_ids in prop::collection::vec(0u8..8, 1..64),
            tail in prop::collection::vec(any::<u8>(), 0..4),
        ) {
            let mut data: Vec<_> = pattern_ids.iter().flat_map(|&id| [id; 4]).collect();
            data.extend(tail);
            let mut pairs = 0;
            for (i, id) in pattern_ids.iter().enumerate() {
                pairs += pattern_ids[..i].iter().filter(|&other| other == id).count();
            }
            let expected = pairs as f64 / pattern_ids.len() as f64;
            prop_assert_eq!(Encoder::new().calculate_repetition_ratio(&data), expected);
        }
    }

    #[test]
    fn adaptive_repetition_handles_more_than_i32_max_pairs() {
        let data = vec![0; 512 * 1024];
        let score = Encoder::new().calculate_repetition_ratio(&data);
        assert_eq!(score, (data.len() / 4 - 1) as f64 / 2.0);
    }

    #[test]
    fn test_compression_stats() {
        let stats = Encoder::new().get_stats(1000, 600);
        assert_eq!(stats.compression_ratio, 0.6);
        assert_eq!(stats.space_saving, 0.4);
    }
}
