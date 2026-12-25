/// W3D File I/O for AABTree serialization/deserialization
///
/// Implements loading and saving of AABTrees from/to W3D chunk format
/// Compatible with C++ WW3D2 chunk format
use crate::aabtree::{AABTree, CullNode};
use glam::Vec3;
use std::io::{self, Read, Write};

/// W3D Chunk Header
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct W3dChunkHeader {
    pub chunk_type: u32,
    pub chunk_size: u32, // Size of chunk data (not including header)
}

impl W3dChunkHeader {
    pub fn new(chunk_type: u32, chunk_size: u32) -> Self {
        Self {
            chunk_type,
            chunk_size,
        }
    }

    pub fn read<R: Read>(reader: &mut R) -> io::Result<Self> {
        let mut buf = [0u8; 8];
        reader.read_exact(&mut buf)?;

        Ok(Self {
            chunk_type: u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]),
            chunk_size: u32::from_le_bytes([buf[4], buf[5], buf[6], buf[7]]),
        })
    }

    pub fn write<W: Write>(&self, writer: &mut W) -> io::Result<()> {
        writer.write_all(&self.chunk_type.to_le_bytes())?;
        writer.write_all(&self.chunk_size.to_le_bytes())?;
        Ok(())
    }
}

