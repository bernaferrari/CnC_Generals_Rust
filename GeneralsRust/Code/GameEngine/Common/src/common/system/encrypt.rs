//! Encryption and Decryption Utilities
//!
//! Provides encryption and decryption functionality for game data.

use thiserror::Error;

/// Basic XOR encryption for simple obfuscation
pub fn xor_encrypt(data: &[u8], key: &[u8]) -> Vec<u8> {
    if key.is_empty() {
        return data.to_vec();
    }

    data.iter()
        .enumerate()
        .map(|(i, &b)| b ^ key[i % key.len()])
        .collect()
}

/// Basic XOR decryption (same as encryption for XOR)
pub fn xor_decrypt(data: &[u8], key: &[u8]) -> Vec<u8> {
    xor_encrypt(data, key)
}

/// Max password length for legacy EncryptString.
pub const MAX_ENCRYPTED_STRING: usize = 8;

/// Legacy Westwood Online password obfuscation.
pub fn encrypt_string(input: &str) -> String {
    const BASE_STRING: &[u8; 64] =
        b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789./";

    let bytes = input.as_bytes();
    let length = bytes.len().min(MAX_ENCRYPTED_STRING);
    let mut temp_buffer = [0u8; MAX_ENCRYPTED_STRING];
    let mut source = [0u8; MAX_ENCRYPTED_STRING + 1];
    source[..length].copy_from_slice(&bytes[..length]);

    for up in 0..length {
        // Match C++ exactly: DnCnt starts at Length and reads the implicit NUL at `source[length]`.
        let dn = length - up;
        let src = source[up];
        let shift = src & 0x01;
        let other = source[dn];
        let shifted = src.wrapping_shl(shift as u32);
        let value = if (src & 0x01) != 0 {
            shifted & other
        } else {
            shifted ^ other
        };
        temp_buffer[up] = value;
    }

    let mut output = String::with_capacity(MAX_ENCRYPTED_STRING);
    for idx in 0..MAX_ENCRYPTED_STRING {
        let mapped = BASE_STRING[(temp_buffer[idx] & 0x3F) as usize];
        output.push(mapped as char);
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encrypt_string_matches_legacy_reference_values() {
        assert_eq!(encrypt_string("abcd"), "agcgaaaa");
        assert_eq!(encrypt_string("password"), "WaIMMsbf");
        assert_eq!(encrypt_string("abc12345"), "axeIaGxI");
    }

}
