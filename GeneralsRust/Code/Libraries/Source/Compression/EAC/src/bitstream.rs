//! Shared bit-count framing for the Rust BTree and adaptive Huffman codecs.
//! BTREE_writebits and SQgetbits in EAC consume the high bit of a byte first.

use crate::{EacError, Result};

pub(super) fn pack(bits: &[bool]) -> Result<Vec<u8>> {
    let count = u32::try_from(bits.len())
        .map_err(|_| EacError::CompressionFailed("Bit count exceeds u32".to_string()))?;
    let mut bytes = Vec::with_capacity(4 + bits.len().div_ceil(8));
    bytes.extend_from_slice(&count.to_le_bytes());
    for chunk in bits.chunks(8) {
        let mut byte = 0;
        for (offset, &bit) in chunk.iter().enumerate() {
            byte |= u8::from(bit) << (7 - offset);
        }
        bytes.push(byte);
    }
    Ok(bytes)
}

pub(super) fn unpack(input: &[u8]) -> Result<Vec<bool>> {
    let Some((count, bytes)) = input.split_first_chunk::<4>() else {
        return Err(EacError::DecompressionFailed(
            "Input too short to contain bit count".to_string(),
        ));
    };
    let count = u32::from_le_bytes(*count) as usize;
    if count.div_ceil(8) > bytes.len() {
        return Err(EacError::DecompressionFailed(
            "Not enough bits in input".to_string(),
        ));
    }
    Ok(bytes
        .iter()
        .flat_map(|byte| (0..8).rev().map(move |shift| (byte >> shift) & 1 != 0))
        .take(count)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_byte_is_left_aligned_and_padding_is_not_payload() {
        let bits = [true, false, true, false, false, true, false, true, true];
        assert_eq!(pack(&bits).unwrap(), [9, 0, 0, 0, 0xa5, 0x80]);
        assert_eq!(unpack(&[9, 0, 0, 0, 0xa5, 0xff]).unwrap(), bits);
        assert!(unpack(&[9, 0, 0, 0, 0xa5]).is_err());
        assert!(unpack(&u32::MAX.to_le_bytes()).is_err());
    }
}
