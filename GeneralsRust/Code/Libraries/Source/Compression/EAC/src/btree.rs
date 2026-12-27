//! Binary prefix trees for the Rust BTree codec.

use crate::{EacError, Result};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// Maximum symbol value (8-bit)
const MAX_SYMBOL: usize = 256;

/// BTree node for compression tree
#[derive(Debug, Clone)]
struct BTreeNode {
    symbol: Option<u8>,
    frequency: u64,
    left: Option<Box<BTreeNode>>,
    right: Option<Box<BTreeNode>>,
}

impl BTreeNode {
    fn new_leaf(symbol: u8, frequency: u64) -> Self {
        Self {
            symbol: Some(symbol),
            frequency,
            left: None,
            right: None,
        }
    }

    fn new_internal(frequency: u64, left: BTreeNode, right: BTreeNode) -> Self {
        Self {
            symbol: None,
            frequency,
            left: Some(Box::new(left)),
            right: Some(Box::new(right)),
        }
    }

    fn is_leaf(&self) -> bool {
        self.left.is_none() && self.right.is_none()
    }
}

impl PartialEq for BTreeNode {
    fn eq(&self, other: &Self) -> bool {
        self.frequency == other.frequency
    }
}

impl Eq for BTreeNode {}

impl PartialOrd for BTreeNode {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for BTreeNode {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        // Reverse ordering for min-heap behavior
        other.frequency.cmp(&self.frequency)
    }
}

/// BTree compression encoder
pub struct BTreeEncoder {
    frequency_table: [u64; MAX_SYMBOL],
    code_table: [Option<Vec<bool>>; MAX_SYMBOL],
    tree_root: Option<BTreeNode>,
}

impl BTreeEncoder {
    pub fn new() -> Self {
        Self {
            frequency_table: [0; MAX_SYMBOL],
            code_table: [const { None }; MAX_SYMBOL],
            tree_root: None,
        }
    }

    /// Encode data using BTree algorithm
    pub fn encode(&mut self, input: &[u8]) -> Result<Vec<u8>> {
        if input.is_empty() {
            return Ok(Vec::new());
        }

        // Build frequency table
        self.build_frequency_table(input);

        // Build compression tree
        self.build_compression_tree()?;

        // Generate code table
        self.generate_code_table();

        // Encode data
        self.encode_with_tree(input)
    }

    fn build_frequency_table(&mut self, input: &[u8]) {
        self.frequency_table.fill(0);

        for &byte in input {
            self.frequency_table[byte as usize] += 1;
        }
    }

    /// Build binary tree for compression
    fn build_compression_tree(&mut self) -> Result<()> {
        // Create priority queue of nodes
        let mut heap = BinaryHeap::new();

        // Add leaf nodes for symbols that appear in input
        for (symbol, &frequency) in self.frequency_table.iter().enumerate() {
            if frequency > 0 {
                heap.push(Reverse(BTreeNode::new_leaf(symbol as u8, frequency)));
            }
        }

        if heap.is_empty() {
            return Err(EacError::CompressionFailed(
                "No symbols to compress".to_string(),
            ));
        }

        // Single symbol special case
        if heap.len() == 1 {
            let Some(Reverse(single_node)) = heap.pop() else {
                return Err(EacError::CompressionFailed(
                    "No symbols to compress".to_string(),
                ));
            };
            self.tree_root = Some(single_node);
            return Ok(());
        }

        // Build tree by combining nodes
        while heap.len() > 1 {
            let Some(Reverse(left)) = heap.pop() else {
                return Err(EacError::CompressionFailed(
                    "Failed to build compression tree: missing left node".to_string(),
                ));
            };
            let Some(Reverse(right)) = heap.pop() else {
                return Err(EacError::CompressionFailed(
                    "Failed to build compression tree: missing right node".to_string(),
                ));
            };

            let combined_frequency = left.frequency + right.frequency;
            let internal_node = BTreeNode::new_internal(combined_frequency, left, right);

            heap.push(Reverse(internal_node));
        }

        let Some(Reverse(root)) = heap.pop() else {
            return Err(EacError::CompressionFailed(
                "No symbols to compress".to_string(),
            ));
        };
        self.tree_root = Some(root);
        Ok(())
    }

    /// Generate code table from compression tree
    fn generate_code_table(&mut self) {
        // Clear previous codes
        for code in &mut self.code_table {
            *code = None;
        }

        // Check if tree has single leaf
        let has_single_leaf = self
            .tree_root
            .as_ref()
            .map(|r| r.is_leaf())
            .unwrap_or(false);
        let single_symbol = if has_single_leaf {
            self.tree_root.as_ref().and_then(|r| r.symbol)
        } else {
            None
        };

        if let Some(symbol) = single_symbol {
            // Special case: single symbol gets code "0"
            self.code_table[symbol as usize] = Some(vec![false]);
        } else if let Some(root) = self.tree_root.as_ref() {
            let mut code = Vec::new();
            Self::generate_codes_recursive_impl(root, &mut code, &mut self.code_table);
        }
    }

    /// Recursively generate codes for tree nodes (static method to avoid borrowing issues)
    fn generate_codes_recursive_impl(
        node: &BTreeNode,
        code: &mut Vec<bool>,
        code_table: &mut [Option<Vec<bool>>; MAX_SYMBOL],
    ) {
        if node.is_leaf() {
            if let Some(symbol) = node.symbol {
                code_table[symbol as usize] = Some(code.clone());
            }
        } else {
            // Left = 0, Right = 1
            if let Some(ref left) = node.left {
                code.push(false);
                Self::generate_codes_recursive_impl(left, code, code_table);
                code.pop();
            }

            if let Some(ref right) = node.right {
                code.push(true);
                Self::generate_codes_recursive_impl(right, code, code_table);
                code.pop();
            }
        }
    }

    /// Encode input using generated codes
    fn encode_with_tree(&self, input: &[u8]) -> Result<Vec<u8>> {
        let mut bit_buffer = Vec::new();

        // Encode tree structure first
        self.encode_tree_structure(&mut bit_buffer)?;

        // Encode data
        for &byte in input {
            if let Some(ref code) = self.code_table[byte as usize] {
                bit_buffer.extend(code);
            } else {
                return Err(EacError::CompressionFailed(format!(
                    "No code for symbol {}",
                    byte
                )));
            }
        }

        // Convert bits to bytes
        crate::bitstream::pack(&bit_buffer)
    }

    /// Encode tree structure for decoder
    fn encode_tree_structure(&self, bit_buffer: &mut Vec<bool>) -> Result<()> {
        if let Some(ref root) = self.tree_root {
            self.encode_tree_recursive(root, bit_buffer);
        }
        Ok(())
    }

    /// Recursively encode tree structure
    fn encode_tree_recursive(&self, node: &BTreeNode, bit_buffer: &mut Vec<bool>) {
        if node.is_leaf() {
            // Leaf node: bit 1 + 8-bit symbol
            bit_buffer.push(true);
            if let Some(symbol) = node.symbol {
                for i in (0..8).rev() {
                    bit_buffer.push((symbol >> i) & 1 != 0);
                }
            }
        } else {
            // Internal node: bit 0 + left subtree + right subtree
            bit_buffer.push(false);

            if let Some(ref left) = node.left {
                self.encode_tree_recursive(left, bit_buffer);
            }

            if let Some(ref right) = node.right {
                self.encode_tree_recursive(right, bit_buffer);
            }
        }
    }
}

impl Default for BTreeEncoder {
    fn default() -> Self {
        Self::new()
    }
}

/// BTree compression decoder
pub struct BTreeDecoder {
    tree_root: Option<BTreeNode>,
}

impl BTreeDecoder {
    pub fn new() -> Self {
        Self { tree_root: None }
    }

    /// Decode BTree compressed data
    pub fn decode(&mut self, input: &[u8], expected_size: usize) -> Result<Vec<u8>> {
        if input.is_empty() && expected_size == 0 {
            return Ok(Vec::new());
        }
        let bits = crate::bitstream::unpack(input)?;

        // Decode tree structure
        let mut bit_pos = 0;
        self.tree_root = Some(Self::decode_tree_recursive(&bits, &mut bit_pos, 0)?);

        // Decode data
        self.decode_with_tree(&bits, bit_pos, expected_size)
    }

    /// Recursively decode tree structure
    fn decode_tree_recursive(
        bits: &[bool],
        bit_pos: &mut usize,
        depth: usize,
    ) -> Result<BTreeNode> {
        // A binary code for 256 distinct bytes has at most 255 edges to a leaf.
        if depth >= MAX_SYMBOL {
            return Err(EacError::DecompressionFailed("BTree is too deep".into()));
        }
        if *bit_pos >= bits.len() {
            return Err(EacError::DecompressionFailed(
                "Unexpected end of tree data".to_string(),
            ));
        }

        let is_leaf = bits[*bit_pos];
        *bit_pos += 1;

        if is_leaf {
            // Decode 8-bit symbol
            if *bit_pos + 8 > bits.len() {
                return Err(EacError::DecompressionFailed(
                    "Not enough bits for symbol".to_string(),
                ));
            }

            let mut symbol = 0u8;
            for i in 0..8 {
                if bits[*bit_pos + i] {
                    symbol |= 1 << (7 - i);
                }
            }
            *bit_pos += 8;

            Ok(BTreeNode::new_leaf(symbol, 0)) // Frequency not needed for decoding
        } else {
            // Decode internal node
            let left = Box::new(Self::decode_tree_recursive(bits, bit_pos, depth + 1)?);
            let right = Box::new(Self::decode_tree_recursive(bits, bit_pos, depth + 1)?);

            Ok(BTreeNode {
                symbol: None,
                frequency: 0,
                left: Some(left),
                right: Some(right),
            })
        }
    }

    /// Decode data using tree
    fn decode_with_tree(
        &self,
        bits: &[bool],
        start_pos: usize,
        expected_size: usize,
    ) -> Result<Vec<u8>> {
        let mut bit_pos = start_pos;

        let root = self
            .tree_root
            .as_ref()
            .ok_or_else(|| EacError::DecompressionFailed("No tree available".to_string()))?;

        // Every symbol consumes at least one bit, including the zero code
        // assigned to each occurrence when there is only one leaf.
        let payload = &bits[start_pos..];
        if let Some(symbol) = root.symbol {
            if payload.len() != expected_size || payload.iter().any(|&bit| bit) {
                return Err(EacError::DecompressionFailed(
                    "Invalid single-symbol data".into(),
                ));
            }
            return Ok(vec![symbol; expected_size]);
        }
        let mut result = Vec::with_capacity(expected_size.min(payload.len()));
        while result.len() < expected_size && bit_pos < bits.len() {
            let symbol = self.decode_symbol(root, bits, &mut bit_pos)?;
            result.push(symbol);
        }

        if result.len() != expected_size {
            return Err(EacError::DecompressionFailed(format!(
                "Size mismatch: expected {}, got {}",
                expected_size,
                result.len()
            )));
        }

        Ok(result)
    }

    /// Decode single symbol from bit stream
    fn decode_symbol(&self, root: &BTreeNode, bits: &[bool], bit_pos: &mut usize) -> Result<u8> {
        let mut current = root;

        loop {
            if current.is_leaf() {
                return current.symbol.ok_or_else(|| {
                    EacError::DecompressionFailed("Leaf node without symbol".to_string())
                });
            }

            if *bit_pos >= bits.len() {
                return Err(EacError::DecompressionFailed(
                    "Unexpected end of data while decoding symbol".to_string(),
                ));
            }

            let bit = bits[*bit_pos];
            *bit_pos += 1;

            current = if bit {
                current.right.as_ref()
            } else {
                current.left.as_ref()
            }
            .ok_or_else(|| EacError::DecompressionFailed("Invalid tree structure".to_string()))?;
        }
    }
}

impl Default for BTreeDecoder {
    fn default() -> Self {
        Self::new()
    }
}

/// High-level encode function
pub fn encode(input: &[u8]) -> Result<Vec<u8>> {
    let mut encoder = BTreeEncoder::new();
    encoder.encode(input)
}

/// High-level decode function
pub fn decode(input: &[u8], expected_size: usize) -> Result<Vec<u8>> {
    let mut decoder = BTreeDecoder::new();
    decoder.decode(input, expected_size)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn test_btree_empty() {
        let mut encoder = BTreeEncoder::new();
        let compressed = encoder.encode(b"").unwrap();
        assert!(compressed.is_empty());

        let mut decoder = BTreeDecoder::new();
        let decompressed = decoder.decode(&compressed, 0).unwrap();
        assert!(decompressed.is_empty());
        assert!(decoder.decode(&[], 1).is_err());
        assert!(decoder.decode(&[0], 0).is_err());
    }

    #[test]
    fn malformed_tree_and_missing_single_symbol_codes_are_rejected() {
        let deep = crate::bitstream::pack(&[false; MAX_SYMBOL + 1]).unwrap();
        assert!(decode(&deep, 1).is_err());
        let single = encode(b"a").unwrap();
        assert!(decode(&single, 2).is_err());
        assert!(decode(&single, usize::MAX).is_err());
    }

    #[test]
    fn test_btree_single_byte() {
        let input = b"a";
        let mut encoder = BTreeEncoder::new();
        let compressed = encoder.encode(input).unwrap();
        assert_eq!(compressed, [10, 0, 0, 0, 0xb0, 0x80]);

        let mut decoder = BTreeDecoder::new();
        let decompressed = decoder.decode(&compressed, input.len()).unwrap();
        assert_eq!(input, &decompressed[..]);
    }

    #[test]
    fn test_btree_repeated_data() {
        let input = b"aaaaaaaaaaaaaaaa"; // 16 'a's
        let mut encoder = BTreeEncoder::new();
        let compressed = encoder.encode(input).unwrap();

        // Should compress extremely well due to single symbol
        assert!(compressed.len() < input.len());

        let mut decoder = BTreeDecoder::new();
        let decompressed = decoder.decode(&compressed, input.len()).unwrap();
        assert_eq!(input, &decompressed[..]);
    }

    #[test]
    fn test_btree_frequency_table() {
        let mut encoder = BTreeEncoder::new();
        let input = b"aabbbcccc";

        encoder.build_frequency_table(input);

        assert_eq!(encoder.frequency_table[b'a' as usize], 2);
        assert_eq!(encoder.frequency_table[b'b' as usize], 3);
        assert_eq!(encoder.frequency_table[b'c' as usize], 4);
        assert_eq!(encoder.frequency_table[b'd' as usize], 0);
    }

    #[test]
    fn test_btree_tree_building() {
        let mut encoder = BTreeEncoder::new();
        let input = b"abc";

        encoder.build_frequency_table(input);
        encoder.build_compression_tree().unwrap();

        assert!(encoder.tree_root.is_some());

        // Generate and verify codes
        encoder.generate_code_table();
        assert!(encoder.code_table[b'a' as usize].is_some());
        assert!(encoder.code_table[b'b' as usize].is_some());
        assert!(encoder.code_table[b'c' as usize].is_some());
    }

    #[test]
    fn test_bits_to_bytes_conversion() {
        let bits = vec![true, false, true, false, true, false, true, false];
        let bytes = crate::bitstream::pack(&bits).unwrap();

        // Should have 4 bytes for bit count + 1 byte for data
        assert_eq!(bytes.len(), 5);
        assert_eq!(
            u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
            8
        );
        assert_eq!(bytes[4], 0b10101010);
    }

    #[test]
    fn test_tree_structure_encoding() {
        let mut encoder = BTreeEncoder::new();
        let input = b"aab";

        encoder.build_frequency_table(input);
        encoder.build_compression_tree().unwrap();

        let mut bit_buffer = Vec::new();
        encoder.encode_tree_structure(&mut bit_buffer).unwrap();

        // Should have encoded a tree structure
        assert!(!bit_buffer.is_empty());
    }

    proptest! {
        #[test]
        fn test_btree_roundtrip(input in any::<Vec<u8>>()) {
            if !input.is_empty() {
                let mut encoder = BTreeEncoder::new();
                let compressed = encoder.encode(&input).unwrap();

                let mut decoder = BTreeDecoder::new();
                let decompressed = decoder.decode(&compressed, input.len()).unwrap();

                assert_eq!(input, decompressed);
            }
        }

        #[test]
        fn test_btree_frequency_analysis(input in any::<Vec<u8>>()) {
            if !input.is_empty() {
                let mut encoder = BTreeEncoder::new();
                encoder.build_frequency_table(&input);

                let total_freq: u64 = encoder.frequency_table.iter().sum();
                assert_eq!(total_freq, input.len() as u64);

                // Verify individual frequencies
                let mut manual_counts = [0u64; 256];
                for &byte in &input {
                    manual_counts[byte as usize] += 1;
                }

                assert_eq!(encoder.frequency_table, manual_counts);
            }
        }

        #[test]
        fn test_parallel_btree(input in prop::collection::vec(any::<u8>(), 1001..1100)) {
            let compressed_serial = encode(&input).unwrap();
            let compressed_parallel = crate::compress_parallel(
                &input, crate::CompressionType::BTree, 500
            ).unwrap();
            assert_eq!(decode(&compressed_serial, input.len()).unwrap(), input);
            assert_eq!(crate::decompress(&compressed_parallel).unwrap(), input);
        }
    }
}
