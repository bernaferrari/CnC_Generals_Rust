//! GIMEX API definitions (ported from gimex.h).

use core::ffi::c_void;

pub type GCHANNEL = u8;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct ARGB {
    pub b: GCHANNEL,
    pub g: GCHANNEL,
    pub r: GCHANNEL,
    pub a: GCHANNEL,
}

/// Reads 1–4 big-endian bytes. Returns `None` for an invalid width or a short slice.
#[inline]
pub fn ggetm(src: &[u8], bytes: usize) -> Option<u32> {
    if !(1..=4).contains(&bytes) {
        return None;
    }
    let src = src.get(..bytes)?;
    let mut value = [0; 4];
    value[4 - bytes..].copy_from_slice(src);
    Some(u32::from_be_bytes(value))
}

/// Reads 1–4 little-endian bytes. Returns `None` for an invalid width or a short slice.
#[inline]
pub fn ggeti(src: &[u8], bytes: usize) -> Option<u32> {
    if !(1..=4).contains(&bytes) {
        return None;
    }
    let src = src.get(..bytes)?;
    let mut value = [0; 4];
    value[..bytes].copy_from_slice(src);
    Some(u32::from_le_bytes(value))
}

/// Writes the low 1–4 bytes in big-endian order.
/// Returns `false` without modifying the slice for an invalid width or a short slice.
#[inline]
pub fn gputm(dst: &mut [u8], data: u32, bytes: usize) -> bool {
    if !(1..=4).contains(&bytes) {
        return false;
    }
    let Some(dst) = dst.get_mut(..bytes) else {
        return false;
    };
    dst.copy_from_slice(&data.to_be_bytes()[4 - bytes..]);
    true
}

/// Writes the low 1–4 bytes in little-endian order.
/// Returns `false` without modifying the slice for an invalid width or a short slice.
#[inline]
pub fn gputi(dst: &mut [u8], data: u32, bytes: usize) -> bool {
    if !(1..=4).contains(&bytes) {
        return false;
    }
    let Some(dst) = dst.get_mut(..bytes) else {
        return false;
    };
    dst.copy_from_slice(&data.to_le_bytes()[..bytes]);
    true
}

#[cfg(test)]
mod tests {
    use super::{ggeti, ggetm, gputi, gputm};

    #[test]
    fn endian_operations_cover_all_widths() {
        let big = [0x12, 0x34, 0x56, 0x78, 0xaa];
        let little = [0x78, 0x56, 0x34, 0x12, 0xaa];
        let big_values = [0x12, 0x1234, 0x123456, 0x12345678];
        let little_values = [0x78, 0x5678, 0x345678, 0x12345678];
        for bytes in 1..=4 {
            assert_eq!(ggetm(&big, bytes), Some(big_values[bytes - 1]));
            assert_eq!(ggeti(&little, bytes), Some(little_values[bytes - 1]));
            let mut out = [0xaa; 5];
            assert!(gputm(&mut out, big_values[bytes - 1], bytes));
            assert_eq!(&out[..bytes], &big[..bytes]);
            assert!(out[bytes..].iter().all(|&b| b == 0xaa));
            let mut out = [0xaa; 5];
            assert!(gputi(&mut out, little_values[bytes - 1], bytes));
            assert_eq!(&out[..bytes], &little[..bytes]);
            assert!(out[bytes..].iter().all(|&b| b == 0xaa));
        }
    }

    #[test]
    fn writes_truncate_high_bytes() {
        let mut out = [0; 3];
        assert!(gputm(&mut out, 0x12345678, 3));
        assert_eq!(out, [0x34, 0x56, 0x78]);
        assert!(gputi(&mut out, 0x12345678, 3));
        assert_eq!(out, [0x78, 0x56, 0x34]);
    }

    #[test]
    fn invalid_widths_and_short_buffers_are_rejected_without_writes() {
        for bytes in [0, 1, 2, 3, 4, 5, usize::MAX] {
            for len in 0..=4 {
                if (1..=4).contains(&bytes) && len >= bytes {
                    continue;
                }
                let src = [0x12; 4];
                assert_eq!(ggetm(&src[..len], bytes), None);
                assert_eq!(ggeti(&src[..len], bytes), None);
                let mut dst = [0xaa; 4];
                assert!(!gputm(&mut dst[..len], u32::MAX, bytes));
                assert_eq!(dst, [0xaa; 4]);
                assert!(!gputi(&mut dst[..len], u32::MAX, bytes));
                assert_eq!(dst, [0xaa; 4]);
            }
        }
    }
}
