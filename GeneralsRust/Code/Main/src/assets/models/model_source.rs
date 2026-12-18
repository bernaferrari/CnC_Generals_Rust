//! Model import policy is independent of mesh vs sprite presentation.
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ModelSource {
    Westwood,
    Glb,
    Original,
    Enhanced,
}

impl ModelSource {
    pub(crate) fn configured() -> Self {
        match std::env::var("GENERALS_MODEL_SOURCE")
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "w3d" => Self::Westwood,
            "glb" => Self::Glb,
            "original" => Self::Original,
            _ => Self::Enhanced,
        }
    }

    pub(crate) fn library() -> PathBuf {
        std::env::var_os("GENERALS_MODEL_LIBRARY")
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("UserData/Models"))
    }
}

pub(super) fn digest(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    use std::fmt::Write;
    let mut key = String::with_capacity(64);
    for b in Sha256::digest(bytes).iter() {
        write!(key, "{b:02x}").unwrap();
    }
    key
}
