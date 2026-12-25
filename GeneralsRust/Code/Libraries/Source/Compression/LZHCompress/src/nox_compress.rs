use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;

use crate::{CompressionLevel, calc_max_compressed_size_raw, compress_raw, decompress_raw};

pub type Bool = bool;
pub type Int = i32;
pub type UnsignedInt = u32;

pub const MAP_EXTENSION: &str = ".map";

/// Matches C++ function: DecompressMemory(void*, Int, void*, Int&)
pub fn decompress_memory(
    in_buffer: &[u8],
    in_size: Int,
    out_buffer: &mut [u8],
    out_size: &mut Int,
) -> Bool {
    if in_buffer.is_empty() || out_buffer.is_empty() || in_size < 4 || *out_size <= 0 {
        return false;
    }

    let expected_size = *out_size as usize;
    if out_buffer.len() < expected_size {
        return false;
    }

    let in_size = in_size as usize;
    if in_size > in_buffer.len() {
        return false;
    }

    match decompress_raw(&in_buffer[..in_size], expected_size) {
        Ok(data) => {
            if data.len() != expected_size {
                return false;
            }
            out_buffer[..data.len()].copy_from_slice(&data);
            true
        }
        Err(_) => false,
    }
}

