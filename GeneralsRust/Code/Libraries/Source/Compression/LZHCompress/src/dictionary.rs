//! Sliding Window Dictionary for LZ77 Compression
//!
//! This module implements the sliding window dictionary used in LZ77 compression.
//! The dictionary maintains a history buffer and provides efficient pattern matching.
//!
//! ## Algorithm
//!
//! - **Sliding Window**: Fixed-size circular buffer of recent data
//! - **Hash Table**: Fast lookup structure for finding potential matches
//! - **Hash Chains**: Multiple positions for each hash value
//! - **Match Finding**: Scan hash chains to find longest matching string
//!

use crate::LzhMatch;
use std::collections::{HashMap, VecDeque};

/// Sliding window dictionary for LZ77 compression
pub struct Dictionary {
    // Sliding window buffer
    window: Vec<u8>,
    window_size: usize,
    window_pos: usize,
    bytes_in_window: usize,

    // Hash table for fast pattern matching
    hash_table: HashMap<u32, VecDeque<usize>>,
    hash_mask: u32,

    // Hash chain limits
    max_chain_length: usize,
}

impl Dictionary {
    /// Create a new dictionary with specified window size
    pub fn new(window_size: usize) -> Self {
        Self {
            window: vec![0; window_size],
            window_size,
            window_pos: 0,
            bytes_in_window: 0,
            hash_table: HashMap::new(),
            hash_mask: 0xFFFF,
            max_chain_length: 256,
        }
    }

    /// Add a byte to the dictionary
    pub fn add_byte(&mut self, byte: u8) {
        if self.window_size == 0 {
            return;
        }
        if self.bytes_in_window == self.window_size && self.window_size >= 3 {
            // The oldest three-byte sequence will be overwritten. A bounded chain
            // may already have evicted it, so only remove the matching position.
            let hash = self.hash_at(self.window_pos);
            if let Some(chain) = self.hash_table.get_mut(&hash) {
                if chain.front() == Some(&self.window_pos) {
                    chain.pop_front();
                }
                if chain.is_empty() {
                    self.hash_table.remove(&hash);
                }
            }
        }

        self.window[self.window_pos] = byte;
        self.window_pos = (self.window_pos + 1) % self.window_size;

        if self.bytes_in_window < self.window_size {
            self.bytes_in_window += 1;
        }

        // Update hash table when we have enough bytes for a pattern
        if self.bytes_in_window >= 3 {
            self.update_hash();
        }
    }

    /// Find the longest match in the dictionary
    ///
    /// Returns a match with (length, distance) if found.
    pub fn find_longest_match(
        &self,
        data: &[u8],
        min_length: usize,
        max_length: usize,
        max_search_depth: usize,
    ) -> LzhMatch {
        if data.len() < min_length {
            return LzhMatch::new(0, 0);
        }

        // Calculate hash for the current position
        let hash = self.calculate_hash(data);

        // Look up positions in hash table
        let positions = match self.hash_table.get(&hash) {
            Some(pos) => pos,
            None => return LzhMatch::new(0, 0),
        };

        let mut best_match = LzhMatch::new(0, 0);
        let search_limit = std::cmp::min(positions.len(), max_search_depth);

        // Search through hash chain for best match
        for &pos in positions.iter().rev().take(search_limit) {
            let distance = self.calculate_distance(pos);

            // Skip if distance is invalid
            if distance == 0 || distance > self.bytes_in_window {
                continue;
            }

            // Find match length at this position
            let match_length = self.find_match_length(pos, data, max_length);

            // Update best match if this is better
            if match_length >= min_length && match_length > best_match.length {
                best_match = LzhMatch::new(match_length, distance);

                // Early exit if we found maximum possible match
                if match_length >= max_length {
                    break;
                }
            }
        }

        best_match
    }

    /// Calculate hash value for pattern
    fn calculate_hash(&self, data: &[u8]) -> u32 {
        if data.len() < 3 {
            return 0;
        }

        // Three-byte hash used for both insertion and lookup.
        let h1 = data[0] as u32;
        let h2 = data[1] as u32;
        let h3 = data[2] as u32;

        ((h1 << 10) ^ (h2 << 5) ^ h3) & self.hash_mask
    }

    fn hash_at(&self, pos: usize) -> u32 {
        self.calculate_hash(&[
            self.window[pos],
            self.window[(pos + 1) % self.window_size],
            self.window[(pos + 2) % self.window_size],
        ])
    }

    fn update_hash(&mut self) {
        // window_pos is the next write, so the completed pattern starts three
        // bytes back, including when it straddles the end of the ring.
        let pos = (self.window_pos + self.window_size - 3) % self.window_size;
        let hash = self.hash_at(pos);
        let chain = self.hash_table.entry(hash).or_default();
        chain.push_back(pos);
        if chain.len() > self.max_chain_length {
            chain.pop_front();
        }
    }

    /// Calculate distance from current position
    fn calculate_distance(&self, pos: usize) -> usize {
        let current = if self.window_pos == 0 {
            self.window_size
        } else {
            self.window_pos
        };

        if pos < current {
            current - pos
        } else {
            self.window_size - pos + current
        }
    }

    /// Find match length at specific position
    fn find_match_length(&self, dict_pos: usize, data: &[u8], max_length: usize) -> usize {
        let max_len = std::cmp::min(max_length, data.len());
        let mut length = 0;
        let distance = self.calculate_distance(dict_pos);

        for (i, byte) in data.iter().take(max_len).enumerate() {
            // An overlapping back-reference copies bytes it has just output.
            let source = if i < distance {
                self.window[(dict_pos + i) % self.window_size]
            } else {
                data[i - distance]
            };
            if source != *byte {
                break;
            }
            length += 1;
        }

        length
    }

    /// Clear the dictionary
    pub fn clear(&mut self) {
        self.window.fill(0);
        self.window_pos = 0;
        self.bytes_in_window = 0;
        self.hash_table.clear();
    }

    /// Get current window size
    pub fn window_size(&self) -> usize {
        self.window_size
    }

    /// Get number of bytes currently in window
    pub fn bytes_in_window(&self) -> usize {
        self.bytes_in_window
    }
}

impl Default for Dictionary {
    fn default() -> Self {
        Self::new(8192)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_dictionary_creation() {
        let dict = Dictionary::new(4096);
        assert_eq!(dict.window_size(), 4096);
        assert_eq!(dict.bytes_in_window(), 0);
    }

    #[test]
    fn test_add_byte() {
        let mut dict = Dictionary::new(1024);
        dict.add_byte(b'A');
        assert_eq!(dict.bytes_in_window(), 1);

        for _ in 0..100 {
            dict.add_byte(b'B');
        }
        assert_eq!(dict.bytes_in_window(), 101);
    }

    #[test]
    fn test_find_match_simple() {
        let mut dict = Dictionary::new(1024);

        // Add pattern "ABC" to dictionary
        dict.add_byte(b'A');
        dict.add_byte(b'B');
        dict.add_byte(b'C');

        // Try to find "ABC" again
        let data = b"ABCD";
        let match_result = dict.find_longest_match(data, 3, 10, 16);

        assert!(match_result.length >= 3);
        assert!(match_result.distance > 0);
    }

    #[test]
    fn overlap_uses_already_copied_bytes_across_ring_wrap() {
        let mut dict = Dictionary::new(5);
        for &byte in b"1234ABC" {
            dict.add_byte(byte);
        }
        let repeated = dict.find_longest_match(b"ABCABCABC", 3, 9, 16);
        assert_eq!((repeated.length, repeated.distance), (9, 3));
        let stale = dict.find_longest_match(b"ABC34", 3, 5, 16);
        assert_eq!((stale.length, stale.distance), (3, 3));
        assert_eq!(
            dict.hash_table.values().map(VecDeque::len).sum::<usize>(),
            3
        );
    }

    #[test]
    fn test_no_match() {
        let mut dict = Dictionary::new(1024);

        // Add some data
        dict.add_byte(b'A');
        dict.add_byte(b'B');
        dict.add_byte(b'C');

        // Try to find completely different pattern
        let data = b"XYZ";
        let match_result = dict.find_longest_match(data, 3, 10, 16);

        assert_eq!(match_result.length, 0);
    }

    #[test]
    fn test_repetitive_data() {
        let mut dict = Dictionary::new(1024);

        // Add repetitive pattern
        for _ in 0..10 {
            dict.add_byte(b'A');
        }

        // Should find long match
        let data = b"AAAAAAAAAA";
        let match_result = dict.find_longest_match(data, 3, 100, 32);

        assert!(match_result.length >= 3);
        assert!(match_result.is_valid());
    }

    #[test]
    fn test_window_wraparound() {
        let mut dict = Dictionary::new(16);

        // Fill window and then some
        for i in 0..32 {
            dict.add_byte((i % 256) as u8);
        }

        assert_eq!(dict.bytes_in_window(), 16); // Should be capped at window size
    }

    #[test]
    fn test_clear() {
        let mut dict = Dictionary::new(1024);

        dict.add_byte(b'A');
        dict.add_byte(b'B');
        dict.add_byte(b'C');

        dict.clear();

        assert_eq!(dict.bytes_in_window(), 0);
    }

    #[test]
    fn test_hash_calculation() {
        let dict = Dictionary::new(1024);

        let pattern1 = b"ABC";
        let pattern2 = b"ABC";
        let pattern3 = b"XYZ";

        let hash1 = dict.calculate_hash(pattern1);
        let hash2 = dict.calculate_hash(pattern2);
        let hash3 = dict.calculate_hash(pattern3);

        // Same patterns should have same hash
        assert_eq!(hash1, hash2);

        // Different patterns should (usually) have different hash
        assert_ne!(hash1, hash3);
    }

    #[test]
    fn test_match_length_calculation() {
        let mut dict = Dictionary::new(1024);

        // Add "ABCDEF" to dictionary
        for &byte in b"ABCDEF" {
            dict.add_byte(byte);
        }

        // Find match length for "ABCXYZ"
        let data = b"ABCXYZ";
        let length = dict.find_match_length(0, data, 10);

        assert_eq!(length, 3); // Should match "ABC"
    }

    #[test]
    fn test_distance_calculation() {
        let mut dict = Dictionary::new(100);

        // Add some bytes
        for i in 0..10 {
            dict.add_byte(i);
        }

        // Distance should be calculated correctly
        let dist = dict.calculate_distance(0);
        assert_eq!(dist, 10);
    }
}
