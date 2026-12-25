////////////////////////////////////////////////////////////////////////////////
//																																						//
//  (c) 2001-2003 Electronic Arts Inc.																				//
//																																						//
////////////////////////////////////////////////////////////////////////////////

//! Data Chunk System Implementation
//!
//! Provides efficient data storage and retrieval using chunked memory blocks.
//! Used for managing large amounts of game data with optimal memory usage.
//!
//! Rust conversion: 2025

use super::compression::{
    CompressionLevel, compress_data, decompress_data, get_preferred_compression, is_data_compressed,
};
use std::collections::HashMap;

/// Data chunk header information
#[derive(Debug, Clone)]
pub struct DataChunkHeader {
    pub chunk_id: u32,
    pub chunk_type: u32,
    pub data_size: u32,
    pub flags: u32,
    pub checksum: u32,
}

impl Default for DataChunkHeader {
    fn default() -> Self {
        Self {
            chunk_id: 0,
            chunk_type: 0,
            data_size: 0,
            flags: 0,
            checksum: 0,
        }
    }
}

// Data chunk flags
bitflags::bitflags! {
    pub struct ChunkFlags: u32 {
        const COMPRESSED = 0x00000001;
        const ENCRYPTED = 0x00000002;
        const CACHED = 0x00000004;
        const READ_ONLY = 0x00000008;
        const DIRTY = 0x00000010;
    }
}

/// Data chunk implementation
pub struct DataChunk {
    header: DataChunkHeader,
    data: Vec<u8>,
    is_loaded: bool,
}

impl Default for DataChunk {
    fn default() -> Self {
        Self::new()
    }
}

impl DataChunk {
    /// Create a new empty data chunk
    pub fn new() -> Self {
        Self {
            header: DataChunkHeader::default(),
            data: Vec::new(),
            is_loaded: false,
        }
    }

    /// Create a data chunk with specific data
    pub fn new_with_data(chunk_id: u32, chunk_type: u32, data: Vec<u8>) -> Self {
        let checksum = Self::calculate_checksum(&data);
        Self {
            header: DataChunkHeader {
                chunk_id,
                chunk_type,
                data_size: data.len() as u32,
                flags: 0,
                checksum,
            },
            data,
            is_loaded: true,
        }
    }

    /// Get the chunk data
    pub fn get_data(&self) -> &[u8] {
        &self.data
    }

    /// Set the chunk data
    pub fn set_data(&mut self, data: Vec<u8>) {
        self.header.data_size = data.len() as u32;
        self.header.checksum = Self::calculate_checksum(&data);
        self.data = data;
        self.is_loaded = true;
        self.mark_dirty();
    }

    /// Check if the chunk is loaded
    pub fn is_loaded(&self) -> bool {
        self.is_loaded
    }

    /// Load chunk data from the currently attached payload.
    pub fn load(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        if self.is_loaded {
            return Ok(());
        }

        if self.data.is_empty() {
            return Err("DataChunk has no backing data payload".into());
        }

        if self.has_flag(ChunkFlags::COMPRESSED) || is_data_compressed(&self.data) {
            self.decompress()?;
        }

        self.is_loaded = true;
        Ok(())
    }

    /// Unload chunk data to save memory
    pub fn unload(&mut self) {
        if !self.has_flag(ChunkFlags::CACHED) {
            self.data.clear();
            self.is_loaded = false;
        }
    }

    /// Validate chunk data integrity
    pub fn validate(&self) -> bool {
        let calculated_checksum = Self::calculate_checksum(&self.data);
        calculated_checksum == self.header.checksum
    }

    /// Calculate checksum for data
    fn calculate_checksum(data: &[u8]) -> u32 {
        let mut checksum = 0u32;
        for &byte in data {
            checksum = checksum.wrapping_add(byte as u32);
            checksum = checksum.rotate_left(1);
        }
        checksum
    }

    /// Set a flag
    pub fn set_flag(&mut self, flag: ChunkFlags) {
        self.header.flags |= flag.bits();
    }

    /// Clear a flag
    pub fn clear_flag(&mut self, flag: ChunkFlags) {
        self.header.flags &= !flag.bits();
    }

    /// Check if a flag is set
    pub fn has_flag(&self, flag: ChunkFlags) -> bool {
        (self.header.flags & flag.bits()) != 0
    }

    /// Mark chunk as dirty (modified)
    pub fn mark_dirty(&mut self) {
        self.set_flag(ChunkFlags::DIRTY);
    }

    /// Check if chunk is dirty
    pub fn is_dirty(&self) -> bool {
        self.has_flag(ChunkFlags::DIRTY)
    }

    /// Compress chunk data.
    pub fn compress(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        if self.has_flag(ChunkFlags::COMPRESSED) {
            return Ok(()); // Already compressed
        }

        if self.data.is_empty() {
            return Ok(());
        }

        let compressed = compress_data(
            &self.data,
            get_preferred_compression(),
            CompressionLevel::Default,
        )?;
        self.data = compressed;
        self.header.data_size = self.data.len() as u32;
        self.header.checksum = Self::calculate_checksum(&self.data);
        self.set_flag(ChunkFlags::COMPRESSED);
        self.mark_dirty();
        Ok(())
    }

    /// Decompress chunk data.
    pub fn decompress(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        if !self.has_flag(ChunkFlags::COMPRESSED) {
            return Ok(()); // Not compressed
        }

        if self.data.is_empty() {
            self.clear_flag(ChunkFlags::COMPRESSED);
            return Ok(());
        }

        self.data = decompress_data(&self.data)?;
        self.header.data_size = self.data.len() as u32;
        self.header.checksum = Self::calculate_checksum(&self.data);
        self.clear_flag(ChunkFlags::COMPRESSED);
        self.mark_dirty();
        Ok(())
    }

    /// Get chunk size in bytes
    pub fn size(&self) -> usize {
        self.data.len()
    }

    /// Check if chunk is empty
    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_data_chunk_creation() {
        let chunk = DataChunk::new();
        assert!(!chunk.is_loaded());
        assert!(chunk.is_empty());
        assert_eq!(chunk.header.chunk_id, 0);
    }

    #[test]
    fn test_data_chunk_with_data() {
        let data = vec![1, 2, 3, 4, 5];
        let chunk = DataChunk::new_with_data(123, 456, data.clone());

        assert!(chunk.is_loaded());
        assert_eq!(chunk.get_data(), data);
        assert_eq!(chunk.header.chunk_id, 123);
        assert_eq!(chunk.header.chunk_type, 456);
        assert_eq!(chunk.header.data_size, 5);
    }

    #[test]
    fn test_chunk_flags() {
        let mut chunk = DataChunk::new();

        assert!(!chunk.has_flag(ChunkFlags::COMPRESSED));
        chunk.set_flag(ChunkFlags::COMPRESSED);
        assert!(chunk.has_flag(ChunkFlags::COMPRESSED));

        chunk.clear_flag(ChunkFlags::COMPRESSED);
        assert!(!chunk.has_flag(ChunkFlags::COMPRESSED));
    }

    #[test]
    fn test_chunk_validation() {
        let data = vec![1, 2, 3, 4, 5];
        let chunk = DataChunk::new_with_data(1, 1, data);

        assert!(chunk.validate());
    }

    #[test]
    fn test_dirty_tracking() {
        let mut chunk = DataChunk::new();
        assert!(!chunk.is_dirty());

        chunk.mark_dirty();
        assert!(chunk.is_dirty());

        chunk.mark_clean();
        assert!(!chunk.is_dirty());
    }

    #[test]
    fn test_chunk_compress_round_trip() {
        let mut chunk = DataChunk::new_with_data(10, 20, b"compress me please".to_vec());
        let original = chunk.get_data().to_vec();

        chunk.compress().expect("compress");
        assert!(chunk.has_flag(ChunkFlags::COMPRESSED));
        assert_ne!(chunk.get_data(), original);

        chunk.decompress().expect("decompress");
        assert!(!chunk.has_flag(ChunkFlags::COMPRESSED));
        assert_eq!(chunk.get_data(), original);
    }

    #[test]
    fn test_empty_chunk_load_fails_without_payload() {
        let mut chunk = DataChunk::new();
        let err = chunk.load().expect_err("load should fail without payload");
        assert!(err.to_string().contains("no backing data payload"));
    }
}
