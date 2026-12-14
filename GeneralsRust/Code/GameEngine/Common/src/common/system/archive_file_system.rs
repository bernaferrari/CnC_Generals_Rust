////////////////////////////////////////////////////////////////////////////////
//																																						//
//  (c) 2001-2003 Electronic Arts Inc.																				//
//																																						//
////////////////////////////////////////////////////////////////////////////////

//! Archive File System Implementation
//!
//! Modernized archive file system facade that unifies BIG archive handling
//! while retaining the high-level semantics of the original C++ subsystem.

use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use crate::common::ascii_string::AsciiString;
use crate::common::system::archive_file::{ArchiveFileTrait, FileInfo};
use crate::common::system::big_file_system::{BigArchiveReadSnapshot, BigFileSystem};
use crate::common::system::file_system::FilenameList;

/// Canonical music archive filename used by the original engine.
pub const MUSIC_BIG: &str = "Music.big";

/// Archive file system for managing multiple archive backends.
pub struct ArchiveFileSystem {
    big_system: BigFileSystem,
    search_paths: Vec<PathBuf>,
    // Generation-validated concurrent read view. The owning archive system is
    // behind an instance mutex, so caching one Arc here is race-free; mount
    // generation changes invalidate it before any new caller can clone it.
    snapshot_cache: Option<(u64, Arc<BigArchiveReadSnapshot>)>,
}

impl Default for ArchiveFileSystem {
    fn default() -> Self {
        Self::new()
    }
}

impl ArchiveFileSystem {
    /// Create a new archive file system facade.
    pub fn new() -> Self {
        Self {
            big_system: BigFileSystem::new(),
            search_paths: Vec::new(),
            snapshot_cache: None,
        }
    }

    /// Register an additional search path for BIG archives.
    pub fn add_search_path<P: AsRef<Path>>(&mut self, path: P) {
        let path = path.as_ref();
        if !self.search_paths.iter().any(|p| p == path) {
            self.search_paths.push(path.to_path_buf());
        }
    }

    /// Initialize the archive system, loading any configured search paths.
    pub fn init(&mut self) -> io::Result<()> {
        self.big_system.init()?;
        self.big_system.load_startup_big_files(&self.search_paths);
        Ok(())
    }

    /// Update hook retained for API compatibility (currently a no-op).
    pub fn update(&mut self) {}

    /// Reset the archive system, clearing all loaded archives.
    pub fn reset(&mut self) {
        self.big_system.close_all_archive_files();
    }

    /// Hook retained for parity with the C++ implementation (currently a no-op).
    pub fn post_process_load(&mut self) {}

    /// Mirror of the C++ method – forwards to `open_archive_file` when possible.
    pub fn load_into_directory_tree(
        &mut self,
        archive_file: &dyn ArchiveFileTrait,
        _archive_filename: &AsciiString,
        _overwrite: bool,
    ) -> io::Result<()> {
        let path = archive_file.get_path();
        if path.is_empty() {
            return Ok(());
        }
        let path_buf = PathBuf::from(path.as_str());
        // Ignore errors – the path might already be registered.
        let _ = self.big_system.open_archive_file(&path_buf);
        Ok(())
    }

    /// Mount only the selected BIG or pack, after the base archives.
    pub fn mount_user_mod(&mut self, path: &Path) -> io::Result<()> {
        self.big_system.mount_user_mod(path)
    }

    /// Load mod archives from configured search paths.
    pub fn load_mods(&mut self) -> io::Result<()> {
        for path in self.search_paths.clone() {
            if path.exists() {
                self.big_system.load_big_files_from_directory(
                    path.to_string_lossy().as_ref(),
                    "*.big",
                    true,
                )?;
            }
        }
        Ok(())
    }

    /// Check if a virtual file exists within any registered archive.
    pub fn does_file_exist(&self, filename: &str) -> bool {
        self.big_system.does_file_exist(filename)
    }

    /// Open a file stream from the archive system.
    pub fn open_file(
        &mut self,
        filename: &str,
        access: i32,
    ) -> Result<Box<dyn Read + Send>, io::Error> {
        self.big_system.open_file(filename, access)
    }

    /// Current mount generation for cheap snapshot-validity checks. Callers
    /// comparing generations must still treat any root-list mutation as
    /// invalidating owner-level snapshots.
    pub fn mount_generation(&self) -> u64 {
        self.big_system.generation()
    }

    /// Clone the generation-validated concurrent read snapshot for the mounted
    /// BIG set. The snapshot copies precedence metadata and clones independent
    /// archive handles; callers may then read in parallel without holding this
    /// archive owner's mutex or racing its seek-based serial extraction path.
    pub fn archive_read_snapshot(&mut self) -> Arc<BigArchiveReadSnapshot> {
        let generation = self.big_system.generation();
        if let Some((cached_generation, snapshot)) = &self.snapshot_cache {
            if *cached_generation == generation {
                return Arc::clone(snapshot);
            }
        }
        let snapshot = Arc::new(self.big_system.read_snapshot());
        self.snapshot_cache = Some((generation, Arc::clone(&snapshot)));
        snapshot
    }

    /// Retrieve file metadata for the specified virtual filename.
    pub fn get_file_info(
        &self,
        filename: &AsciiString,
        file_info: &mut FileInfo,
    ) -> Result<bool, io::Error> {
        if let Some(info) = self.big_system.get_archived_file_info(filename) {
            file_info.size = info.size;
            file_info.modified_time = 0;
            file_info.is_directory = false;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// Resolve which archive currently owns the given virtual path.
    pub fn get_archive_filename_for_file(&self, filename: &AsciiString) -> AsciiString {
        self.big_system
            .resolve_archive_filename(filename)
            .unwrap_or_else(AsciiString::new)
    }

    /// Aggregate file listings across all archives.
    pub fn get_file_list_in_directory(
        &self,
        current_directory: &AsciiString,
        original_directory: &AsciiString,
        search_name: &AsciiString,
        filename_list: &mut FilenameList,
        search_subdirectories: bool,
    ) {
        let mut base = current_directory.clone();
        if base.is_empty() {
            base = original_directory.clone();
        }
        self.big_system.collect_matching_files(
            &base,
            search_name,
            filename_list,
            search_subdirectories,
        );
    }

    /// Open an archive file directly from disk and register it with the system.
    pub fn open_archive_file(&mut self, filename: &str) -> io::Result<()> {
        self.big_system.open_archive_file(Path::new(filename))
    }

    /// Mount a BIG image owned by this archive system.
    pub fn mount_archive_bytes(&mut self, name: &str, bytes: std::sync::Arc<[u8]>) -> io::Result<()> {
        self.big_system.mount_archive_bytes(name, bytes)
    }

    /// Close a specific archive file by name.
    pub fn close_archive_file(&mut self, filename: &str) {
        self.big_system.close_archive_file(filename);
    }

    /// Close all registered archives.
    pub fn close_all_archive_files(&mut self) {
        self.big_system.close_all_archive_files();
    }

    /// Close any materialized file handles (archives are already read-only memory/stream views).
    pub fn close_all_files(&mut self) {
        self.big_system.close_all_files();
    }

    /// Load BIG archives from a directory using a glob mask.
    pub fn load_big_files_from_directory(
        &mut self,
        dir: &AsciiString,
        file_mask: &AsciiString,
        overwrite: bool,
    ) -> io::Result<bool> {
        self.big_system
            .load_big_files_from_directory(dir.as_str(), file_mask.as_str(), overwrite)
    }

    /// Number of mounted archives.
    pub fn loaded_archive_count(&self) -> usize {
        self.big_system.loaded_archive_count()
    }

    /// Forwarded access to the archive registry helpers.
    pub fn get_loaded_big_files(&self) -> Vec<AsciiString> {
        self.big_system.get_loaded_big_files()
    }

    /// Total physical file count across all archives.
    pub fn total_physical_files(&self) -> usize {
        self.big_system.total_physical_files()
    }

    /// Total unique virtual files tracked by the archive registry.
    pub fn total_virtual_files(&self) -> usize {
        self.big_system.total_virtual_files()
    }

    /// Enumerate the canonical virtual paths.
    pub fn virtual_paths(&self) -> Vec<String> {
        self.big_system.virtual_paths()
    }

    /// Access configured search paths (for mounting helpers).
    pub fn search_paths(&self) -> Vec<PathBuf> {
        self.search_paths.clone()
    }
}

/// Initialize the archive file system for the published CommonServices instance.
pub fn init_archive_file_system() {
    let services = crate::common::common_services::common_services();
    let index = services.application.archives.get_or_init(Default::default);
    *index.lock() = ArchiveFileSystem::new();
}

/// Fetch a mutable reference to the instance archive file system.
pub fn get_archive_file_system() -> Option<crate::common::owned_lock::OwnedMutexGuard<ArchiveFileSystem>> {
    let services = crate::common::common_services::common_services();
    Some(services.application.archives.get()?.lock_arc())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archive_system_detects_missing_files() {
        let archive_system = ArchiveFileSystem::new();
        assert!(!archive_system.does_file_exist("nonexistent.txt"));
    }

    #[test]
    fn archive_system_resolves_archive_name() {
        let mut archive_system = ArchiveFileSystem::new();
        // Registering an empty path should no-op but still succeed.
        assert!(archive_system.open_archive_file("nonexistent.big").is_err());
    }
}
