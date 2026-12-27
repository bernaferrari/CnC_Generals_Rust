////////////////////////////////////////////////////////////////////////////////
//																																						//
//  (c) 2001-2003 Electronic Arts Inc.																				//
//																																						//
////////////////////////////////////////////////////////////////////////////////

//! BIG File System Implementation
//!
//! This module provides a complete implementation of the BIG file archive format
//! used by Command & Conquer Generals to store game assets. It handles reading
//! BIG files, parsing their directory structures, and extracting individual files.
//!
//! BIG File Format:
//! - Header: "BIGF" magic bytes (4 bytes)
//! - Archive size: Total size of archive in bytes (4 bytes, little endian)
//! - File count: Number of files in archive (4 bytes, big endian)
//! - First file offset: Offset to first file data (4 bytes, big endian)
//! - Directory entries: File offset (4 bytes, big endian), file size (4 bytes, big endian), null-terminated filename
//! - File data: Raw file data at the specified offsets
//!
//! Bryan Cleveland, August 2002
//! Rust conversion: 2025

use std::collections::HashSet;
use std::path::{Path, PathBuf};

mod archive_file;
mod backend;
mod big_file;
mod file_system;
#[cfg(test)]
mod tests;
#[cfg(test)]
pub(crate) use tests::write_test_big;

pub use self::backend::{BigArchiveBackend, BigArchiveReadSnapshot};
pub use self::big_file::{BIG_FILE_IDENTIFIER, BigFile, BigFileEntry, BigFileHeader};
pub use self::file_system::BigFileSystem;

use self::archive_file::BigArchiveFile;
use self::big_file::{BigFileReader, extract_entry_positional};

/// Perform case-insensitive wildcard matching supporting `*` and `?` tokens.
fn wildcard_match(candidate: &str, mask: &str) -> bool {
    let candidate_bytes = candidate.as_bytes();
    let mask_bytes = mask.as_bytes();

    let mut cand_idx = 0usize;
    let mut mask_idx = 0usize;
    let mut star_idx: Option<usize> = None;
    let mut match_idx = 0usize;

    while cand_idx < candidate_bytes.len() {
        let cand_ch = candidate_bytes[cand_idx];
        if mask_idx < mask_bytes.len()
            && (mask_bytes[mask_idx] == cand_ch || mask_bytes[mask_idx] == b'?')
        {
            cand_idx += 1;
            mask_idx += 1;
        } else if mask_idx < mask_bytes.len() && mask_bytes[mask_idx] == b'*' {
            star_idx = Some(mask_idx);
            match_idx = cand_idx;
            mask_idx += 1;
        } else if let Some(star) = star_idx {
            mask_idx = star + 1;
            match_idx += 1;
            cand_idx = match_idx;
        } else {
            return false;
        }
    }

    while mask_idx < mask_bytes.len() && mask_bytes[mask_idx] == b'*' {
        mask_idx += 1;
    }

    mask_idx == mask_bytes.len()
}

fn normalize_archive_path_key(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/").to_lowercase()
}

/// AudioEventRTS.cpp::adjustForLocalization appends a basename that
/// begins with a separator to a language directory ending in one. Preserve
/// the event's spelling but treat repeated separators as one within BIGs.
fn member_key(name: &str) -> String {
    let mut key = name.replace('\\', "/").to_lowercase();
    if key.contains("//") {
        let mut slash = false;
        key.retain(|c| {
            let repeated = c == '/' && slash;
            slash = c == '/';
            !repeated
        });
    }
    key
}

/// Canonical filesystem identity of a scan root, falling back to its original
/// spelling when the root cannot currently be resolved.
fn scan_root_identity(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Preserve the first spelling and ordering of startup scan roots while
/// removing roots that resolve to the same physical directory. Scanning uses
/// the original spelling (not the canonical key), so archive paths keep the
/// exact precedence/alias spelling the first root would have produced.
fn dedup_startup_scan_roots(paths: &[PathBuf]) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    let mut deduped = Vec::new();
    for path in paths {
        if seen.insert(scan_root_identity(path)) {
            deduped.push(path.clone());
        }
    }
    deduped
}
