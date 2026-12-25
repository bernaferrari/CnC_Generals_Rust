////////////////////////////////////////////////////////////////////////////////
//																																						//
//  (c) 2001-2003 Electronic Arts Inc.																				//
//																																						//
////////////////////////////////////////////////////////////////////////////////

//! Directory System Implementation
//!
//! Provides directory and file system operations for the game engine.
//! Handles path manipulation, directory traversal, and file enumeration.
//!
//! Rust conversion: 2025

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::common::ascii_string::AsciiString;

/// File information structure
#[derive(Debug, Clone)]
pub struct FileInfo {
    pub name: AsciiString,
    pub path: PathBuf,
    pub size: u64,
    pub modified_time: SystemTime,
    pub is_directory: bool,
    pub is_readable: bool,
    pub is_writable: bool,
}

impl FileInfo {

    /// Get file extension
    pub fn get_extension(&self) -> AsciiString {
        self.path
            .extension()
            .and_then(|ext| ext.to_str())
            .map(|s| AsciiString::from(s))
            .unwrap_or_else(|| AsciiString::new())
    }

    /// Check if file matches pattern
    pub fn matches_pattern(&self, pattern: &str) -> bool {
        let name = self.name.as_str();
        match_pattern(name, pattern)
    }
}

/// Simple wildcard pattern matching
fn match_pattern(text: &str, pattern: &str) -> bool {
    let text_chars: Vec<char> = text.chars().collect();
    let pattern_chars: Vec<char> = pattern.chars().collect();
    match_pattern_recursive(&text_chars, &pattern_chars, 0, 0)
}

fn match_pattern_recursive(
    text: &[char],
    pattern: &[char],
    text_idx: usize,
    pattern_idx: usize,
) -> bool {
    if pattern_idx >= pattern.len() {
        return text_idx >= text.len();
    }

    if text_idx >= text.len() {
        // Check if remaining pattern is all '*'
        for i in pattern_idx..pattern.len() {
            if pattern[i] != '*' {
                return false;
            }
        }
        return true;
    }

    match pattern[pattern_idx] {
        '*' => {
            // Try matching zero or more characters
            if pattern_idx + 1 >= pattern.len() {
                return true; // '*' at end matches everything
            }

            // Try matching zero characters
            if match_pattern_recursive(text, pattern, text_idx, pattern_idx + 1) {
                return true;
            }

            // Try matching one or more characters
            for i in text_idx..text.len() {
                if match_pattern_recursive(text, pattern, i + 1, pattern_idx + 1) {
                    return true;
                }
            }
            false
        }
        '?' => {
            // Match any single character
            match_pattern_recursive(text, pattern, text_idx + 1, pattern_idx + 1)
        }
        c if c == text[text_idx] => {
            // Exact character match
            match_pattern_recursive(text, pattern, text_idx + 1, pattern_idx + 1)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use tempfile::TempDir;

    #[test]
    fn test_pattern_matching() {
        assert!(match_pattern("test.txt", "*.txt"));
        assert!(match_pattern("test.txt", "test.*"));
        assert!(match_pattern("test.txt", "t?st.txt"));
        assert!(!match_pattern("test.txt", "*.exe"));
        assert!(match_pattern("anything", "*"));
        assert!(match_pattern("a", "?"));
        assert!(!match_pattern("ab", "?"));
    }

    #[cfg(unix)]
    #[test]
    fn file_info_uses_effective_open_access_when_read_bits_exist() {
        use std::os::unix::fs::PermissionsExt;

        let temp_dir = TempDir::new().unwrap();
        let path = temp_dir.path().join("other-class-read-only.txt");
        File::create(&path).unwrap();
        // The owner has no read bit, while the other class does. For a
        // nonprivileged owner, effective access should still be denied.
        fs::set_permissions(&path, fs::Permissions::from_mode(0o004)).unwrap();
        let can_open_as_this_process = fs::File::open(&path).is_ok();
        let info = FileInfo::from_path(&path).unwrap();
        assert_eq!(info.is_readable, can_open_as_this_process);
        if !can_open_as_this_process {
            assert_ne!(fs::metadata(&path).unwrap().permissions().mode() & 0o444, 0);
            assert!(!info.is_readable);
        }
    }

    #[cfg(unix)]
    #[test]
    fn file_info_rejects_non_utf8_names() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let name = OsStr::from_bytes(b"invalid-\xff-name");
        // Some filesystems (including the macOS test filesystem) reject such
        // names at creation. Test FileInfo's explicit failure policy directly
        // so the behavior remains covered on both permissive and strict FSes.
        let error = FileInfo::from_path(Path::new(name)).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    }

}
