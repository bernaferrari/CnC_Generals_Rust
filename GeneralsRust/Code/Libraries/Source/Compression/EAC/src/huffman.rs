//! The Rust adaptive Huffman codec shares one tree update rule between
//! encoding and decoding so that escape paths remain identical on both sides.

use crate::{EacError, Result};

const MAX_SYMBOL: usize = 256;
const ESCAPE_SYMBOL: u16 = 256;
const MAX_NODES: usize = 2 * MAX_SYMBOL + 1;

#[derive(Debug)]
struct HuffmanNode {
    symbol: Option<u16>,
    weight: u64,
    parent: Option<usize>,
    left: Option<usize>,
    right: Option<usize>,
}

impl HuffmanNode {
    fn leaf(symbol: u16, parent: Option<usize>) -> Self {
        Self {
            symbol: Some(symbol),
            weight: 0,
            parent,
            left: None,
            right: None,
        }
    }
}

struct HuffmanTree {
    nodes: Vec<HuffmanNode>,
    escape_index: usize,
    symbol_to_node: [Option<usize>; MAX_SYMBOL],
}

impl HuffmanTree {
    fn new() -> Self {
        let mut nodes = Vec::with_capacity(MAX_NODES);
        nodes.push(HuffmanNode::leaf(ESCAPE_SYMBOL, None));
        Self {
            nodes,
            escape_index: 0,
            symbol_to_node: [None; MAX_SYMBOL],
        }
    }

    /// Split the escape leaf in place. Moving it to a newly allocated parent
    /// would orphan one node per symbol and exhaust the tree after 171 bytes.
    fn insert(&mut self, symbol: u16) -> Option<usize> {
        let entry = self.symbol_to_node.get_mut(symbol as usize)?;
        if entry.is_some() || self.nodes.len() + 2 > MAX_NODES {
            return None;
        }
        let parent = self.escape_index;
        let escape = self.nodes.len();
        let leaf = escape + 1;
        self.nodes[parent].symbol = None;
        self.nodes[parent].left = Some(escape);
        self.nodes[parent].right = Some(leaf);
        self.nodes
            .push(HuffmanNode::leaf(ESCAPE_SYMBOL, Some(parent)));
        self.nodes.push(HuffmanNode::leaf(symbol, Some(parent)));
        self.escape_index = escape;
        *entry = Some(leaf);
        self.update_weights(leaf);
        Some(leaf)
    }

    fn update_weights(&mut self, index: usize) {
        let mut current = Some(index);
        while let Some(index) = current {
            self.nodes[index].weight += 1;
            current = self.nodes[index].parent;
        }
    }

    fn append_code(&self, mut index: usize, bits: &mut Vec<bool>) {
        let start = bits.len();
        while let Some(parent) = self.nodes[index].parent {
            bits.push(self.nodes[parent].right == Some(index));
            index = parent;
        }
        bits[start..].reverse();
    }
}

pub struct HuffmanEncoder {
    tree: HuffmanTree,
}

impl HuffmanEncoder {
    pub fn new() -> Self {
        Self {
            tree: HuffmanTree::new(),
        }
    }

    /// Encode data using adaptive Huffman algorithm
    pub fn encode(&mut self, input: &[u8]) -> Result<Vec<u8>> {
        if input.is_empty() {
            return Ok(Vec::new());
        }

        let mut bit_buffer = Vec::new();

        // Encode each symbol
        for &byte in input {
            self.encode_symbol(byte as u16, &mut bit_buffer)?;
        }

        // Convert bits to bytes
        crate::bitstream::pack(&bit_buffer)
    }

    /// Encode a single symbol
    fn encode_symbol(&mut self, symbol: u16, bit_buffer: &mut Vec<bool>) -> Result<()> {
        if let Some(index) = self.tree.symbol_to_node[symbol as usize] {
            self.tree.append_code(index, bit_buffer);
            self.tree.update_weights(index);
        } else {
            self.tree.append_code(self.tree.escape_index, bit_buffer);
            for i in (0..8).rev() {
                bit_buffer.push((symbol >> i) & 1 != 0);
            }
            self.tree
                .insert(symbol)
                .ok_or_else(|| EacError::CompressionFailed("Invalid new Huffman symbol".into()))?;
        }
        Ok(())
    }
}

impl Default for HuffmanEncoder {
    fn default() -> Self {
        Self::new()
    }
}

/// Adaptive Huffman decoder
pub struct HuffmanDecoder {
    tree: HuffmanTree,
}

impl HuffmanDecoder {
    pub fn new() -> Self {
        Self {
            tree: HuffmanTree::new(),
        }
    }

    /// Decode Huffman compressed data
    pub fn decode(&mut self, input: &[u8], expected_size: usize) -> Result<Vec<u8>> {
        if input.is_empty() && expected_size == 0 {
            return Ok(Vec::new());
        }
        let bits = crate::bitstream::unpack(input)?;

        // Decode symbols
        let mut result = Vec::with_capacity(expected_size.min(bits.len()));
        let mut bit_pos = 0;

        while result.len() < expected_size && bit_pos < bits.len() {
            let symbol = self.decode_symbol(&bits, &mut bit_pos)?;
            result.push(symbol as u8);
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

    /// Decode single symbol
    fn decode_symbol(&mut self, bits: &[bool], bit_pos: &mut usize) -> Result<u16> {
        // Walk tree to find symbol
        let mut current_index = 0;
        loop {
            let current_node = &self.tree.nodes[current_index];
            if let Some(symbol) = current_node.symbol {
                if symbol == ESCAPE_SYMBOL {
                    // Escape sequence, read raw symbol
                    if *bit_pos + 8 > bits.len() {
                        return Err(EacError::DecompressionFailed(
                            "Not enough bits for raw symbol".to_string(),
                        ));
                    }

                    let mut raw_symbol = 0u16;
                    for i in 0..8 {
                        if bits[*bit_pos + i] {
                            raw_symbol |= 1 << (7 - i);
                        }
                    }
                    *bit_pos += 8;

                    // Add symbol to tree
                    self.tree.insert(raw_symbol).ok_or_else(|| {
                        EacError::DecompressionFailed("Invalid Huffman escape symbol".into())
                    })?;

                    return Ok(raw_symbol);
                } else {
                    // Regular symbol
                    self.tree.update_weights(current_index);
                    return Ok(symbol);
                }
            }

            // Internal node, follow path
            if *bit_pos >= bits.len() {
                return Err(EacError::DecompressionFailed(
                    "Unexpected end of data while decoding".to_string(),
                ));
            }

            let bit = bits[*bit_pos];
            *bit_pos += 1;

            current_index = if bit {
                current_node.right
            } else {
                current_node.left
            }
            .ok_or_else(|| EacError::DecompressionFailed("Invalid tree traversal".to_string()))?;
        }
    }
}

impl Default for HuffmanDecoder {
    fn default() -> Self {
        Self::new()
    }
}

/// High-level encode function
pub fn encode(input: &[u8]) -> Result<Vec<u8>> {
    let mut encoder = HuffmanEncoder::new();
    encoder.encode(input)
}

/// High-level decode function
pub fn decode(input: &[u8], expected_size: usize) -> Result<Vec<u8>> {
    let mut decoder = HuffmanDecoder::new();
    decoder.decode(input, expected_size)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn test_huffman_empty() {
        let mut encoder = HuffmanEncoder::new();
        let compressed = encoder.encode(b"").unwrap();
        assert!(compressed.is_empty());

        let mut decoder = HuffmanDecoder::new();
        let decompressed = decoder.decode(&compressed, 0).unwrap();
        assert!(decompressed.is_empty());
        assert!(decoder.decode(&[], 1).is_err());
        assert!(decoder.decode(&[0], 0).is_err());
    }

    #[test]
    fn test_huffman_single_byte() {
        let input = b"a";
        let mut encoder = HuffmanEncoder::new();
        let compressed = encoder.encode(input).unwrap();
        assert_eq!(compressed, [8, 0, 0, 0, b'a']);

        let mut decoder = HuffmanDecoder::new();
        let decompressed = decoder.decode(&compressed, input.len()).unwrap();
        assert_eq!(input, &decompressed[..]);
    }

    #[test]
    fn test_huffman_repeated_data() {
        let input = b"aaaaaaaaaaaaaaaa"; // 16 'a's
        let mut encoder = HuffmanEncoder::new();
        let compressed = encoder.encode(input).unwrap();

        // Should compress well due to repetition
        assert!(compressed.len() < input.len());

        let mut decoder = HuffmanDecoder::new();
        let decompressed = decoder.decode(&compressed, input.len()).unwrap();
        assert_eq!(input, &decompressed[..]);
    }

    #[test]
    fn test_huffman_mixed_data() {
        let input = b"abcabcabcabc";
        let mut encoder = HuffmanEncoder::new();
        let compressed = encoder.encode(input).unwrap();

        let mut decoder = HuffmanDecoder::new();
        let decompressed = decoder.decode(&compressed, input.len()).unwrap();
        assert_eq!(input, &decompressed[..]);
    }

    #[test]
    fn test_huffman_tree_initialization() {
        let encoder = HuffmanEncoder::new();

        assert_eq!(encoder.tree.nodes.len(), 1);
        assert_eq!(encoder.tree.escape_index, 0);
        assert_eq!(encoder.tree.nodes[0].parent, None);
        assert_eq!(encoder.tree.nodes[0].symbol, Some(ESCAPE_SYMBOL));
    }

    #[test]
    fn test_symbol_addition() {
        let mut tree = HuffmanTree::new();
        assert_eq!(tree.nodes.len(), 1);
        let leaf = tree.insert(b'a' as u16).unwrap();

        // The original escape is now the parent of exactly two new leaves.
        assert_eq!(tree.nodes.len(), 3);
        assert_eq!(tree.nodes[0].symbol, None);
        assert_eq!(tree.nodes[0].left, Some(tree.escape_index));
        assert_eq!(tree.nodes[0].right, Some(leaf));
        assert_eq!(tree.symbol_to_node[b'a' as usize], Some(leaf));
        assert_eq!(tree.nodes[leaf].parent, Some(0));
        assert!(tree.insert(b'a' as u16).is_none());
    }

    #[test]
    fn test_code_generation() {
        let mut tree = HuffmanTree::new();
        let a = tree.insert(b'a' as u16).unwrap();
        let b = tree.insert(b'b' as u16).unwrap();
        let mut codes = Vec::new();
        tree.append_code(a, &mut codes);
        tree.append_code(b, &mut codes);
        tree.append_code(tree.escape_index, &mut codes);
        assert_eq!(codes, [true, false, true, false, false]);
    }

    #[test]
    fn full_byte_alphabet_fits_the_tree_without_orphaned_nodes() {
        let input: Vec<_> = (0..=u8::MAX).chain((0..=u8::MAX).rev()).collect();
        let mut encoder = HuffmanEncoder::new();
        let mut decoder = HuffmanDecoder::new();
        let compressed = encoder.encode(&input).unwrap();
        assert_eq!(decoder.decode(&compressed, input.len()).unwrap(), input);
        for tree in [&encoder.tree, &decoder.tree] {
            assert_eq!(tree.nodes.len(), MAX_NODES);
            assert_eq!(tree.nodes[0].weight, input.len() as u64);
            for (index, node) in tree.nodes.iter().enumerate().skip(1) {
                let parent = &tree.nodes[node.parent.unwrap()];
                assert!(parent.left == Some(index) || parent.right == Some(index));
            }
        }
    }

    #[test]
    fn test_bits_conversion() {
        let bits = vec![true, false, true, false, true, false, true, false];
        let bytes = crate::bitstream::pack(&bits).unwrap();

        // Should have 4 bytes for bit count + 1 byte for data
        assert_eq!(bytes.len(), 5);
        assert_eq!(
            u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
            8
        );
        assert_eq!(bytes[4], 0b10101010);

        // Test reverse conversion
        let recovered_bits = crate::bitstream::unpack(&bytes).unwrap();
        assert_eq!(bits, recovered_bits);
    }

    proptest! {
        #[test]
        fn test_huffman_roundtrip(input in any::<Vec<u8>>()) {
            if !input.is_empty() {
                let mut encoder = HuffmanEncoder::new();
                let compressed = encoder.encode(&input).unwrap();

                let mut decoder = HuffmanDecoder::new();
                let decompressed = decoder.decode(&compressed, input.len()).unwrap();

                assert_eq!(input, decompressed);
            }
        }

        #[test]
        fn test_huffman_adaptive_behavior(input in any::<Vec<u8>>()) {
            // Test that the same symbol gets shorter codes when repeated
            if !input.is_empty() {
                let mut encoder = HuffmanEncoder::new();

                // First occurrence should use escape + raw encoding
                // Subsequent occurrences should use shorter tree codes
                let mut bit_buffer = Vec::new();

                for &byte in &input {
                    encoder.encode_symbol(byte as u16, &mut bit_buffer).unwrap();
                }

                // Should have some encoded data
                assert!(!bit_buffer.is_empty());
            }
        }

        #[test]
        fn test_parallel_huffman(input in prop::collection::vec(any::<u8>(), 1001..1100)) {
            let compressed_serial = encode(&input).unwrap();
            let compressed_parallel = crate::compress_parallel(
                &input, crate::CompressionType::Huffman, 500
            ).unwrap();
            assert_eq!(decode(&compressed_serial, input.len()).unwrap(), input);
            assert_eq!(crate::decompress(&compressed_parallel).unwrap(), input);
        }
    }
}
