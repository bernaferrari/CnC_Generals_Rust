//! Classic bincode 1 API on top of bincode 2's `legacy()` config.
//!
//! bincode 3.0.0 is a stub that does not compile. 2.0.1 is the newest working
//! release. `legacy()` matches bincode 1's fixed-int little-endian layout.

#![cfg_attr(not(test), deny(clippy::unwrap_used))]

use serde::{Serialize, de::DeserializeOwned};

pub type Error = Box<dyn std::error::Error + Send + Sync + 'static>;
pub type Result<T> = std::result::Result<T, Error>;

fn config() -> impl bincode::config::Config {
    bincode::config::legacy()
}

pub fn serialize<T: Serialize + ?Sized>(value: &T) -> Result<Vec<u8>> {
    bincode::serde::encode_to_vec(value, config()).map_err(|e| Error::from(e.to_string()))
}

pub fn deserialize<T: DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    bincode::serde::decode_from_slice(bytes, config())
        .map(|(value, _)| value)
        .map_err(|e| Error::from(e.to_string()))
}

pub trait Options: Sized {
    fn deserialize<T: DeserializeOwned>(self, bytes: &[u8]) -> Result<T>;
    fn serialize<T: Serialize + ?Sized>(self, value: &T) -> Result<Vec<u8>>;
}

