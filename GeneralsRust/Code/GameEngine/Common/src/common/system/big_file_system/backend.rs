use super::*;

use std::any::Any;
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use log::warn;

use crate::common::ascii_string::AsciiString;
use crate::common::system::compression::CompressionEngine;
use crate::common::system::file::{File as GameFile, FileAccess};
use crate::common::system::file_system::{
    FileInfo as SystemFileInfo, FileSystemBackend, FilenameList,
};

/// Immutable concurrent read view over the mounted BIG archive set. Captured
/// by [`BigFileSystem::read_snapshot`]; validated against late mounts through
/// the generation counter. Precedence replication is exact: the index is
/// copied from the same precedence-resolved file index the serial path
/// consults, not rebuilt with parallel rules.
pub struct BigArchiveReadSnapshot {
    pub(super) generation: u64,
    pub(super) readers: Vec<Option<BigFileReader>>,
    pub(super) index: HashMap<Arc<str>, (usize, BigFileEntry)>,
    pub(super) compression_engine: CompressionEngine,
}

impl BigArchiveReadSnapshot {
    /// Mount generation this snapshot was captured at.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Whether the owning file system still has the exact mount state this
    /// snapshot captured. A false result means precedence may have changed
    /// and the snapshot must be recaptured before further use.
    pub fn is_current_for(&self, system: &BigFileSystem) -> bool {
        self.generation == system.generation()
    }

    /// Whether the captured precedence index contains the virtual path.
    pub fn contains(&self, filename: &str) -> bool {
        let canonical = member_key(filename);
        self.index.contains_key(canonical.as_str())
    }

    /// Read and decompress one archived file by virtual path. Returns `None`
    /// when no mounted archive owns the path, mirroring the serial absence
    /// semantics; read and decompression failures surface as errors exactly
    /// as the seek-based extraction reports them.
    pub fn read_file(&self, filename: &str) -> io::Result<Option<Vec<u8>>> {
        let canonical = member_key(filename);
        let Some((archive_slot, entry)) = self.index.get(canonical.as_str()) else {
            return Ok(None);
        };
        log::trace!(target: "sprite_lite_assets", "BIG member {filename}");
        let reader = self
            .readers
            .get(*archive_slot)
            .and_then(|reader| reader.as_ref())
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::NotConnected, "BIG archive handle unavailable in snapshot")
            })?;
        extract_entry_positional(reader, entry, &self.compression_engine).map(Some)
    }
}

/// File-system backend that surfaces BIG archives through the general `FileSystem` API.
pub struct BigArchiveBackend {
    big_system: BigFileSystem,
    pub(super) search_paths: Vec<PathBuf>,
    mounted_search_paths: usize,
    // Lazily captured concurrent read view, invalidated purely by the mount
    // generation. The owning facade mutex already serializes access, so a
    // plain cell is race-free here; readers clone the Arc and never touch
    // this backend again.
    snapshot_cache: Option<(u64, Arc<BigArchiveReadSnapshot>)>,
}

impl BigArchiveBackend {
    pub fn new() -> Self {
        Self {
            big_system: BigFileSystem::new(),
            search_paths: Vec::new(),
            mounted_search_paths: 0,
            snapshot_cache: None,
        }
    }

    /// Clone the generation-validated concurrent read snapshot. Late mounts
    /// bump the mount generation, so a stale cache entry can never survive:
    /// precedence the serial path would observe is exactly what readers
    /// through the returned snapshot observe.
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

    pub fn add_search_path<P: AsRef<Path>>(&mut self, path: P) {
        let incoming = path.as_ref();
        let incoming_identity = scan_root_identity(incoming);
        if !self
            .search_paths
            .iter()
            .any(|existing| scan_root_identity(existing) == incoming_identity)
        {
            self.search_paths.push(incoming.to_path_buf());
        }
    }

    pub(in super::super) fn mount_user_mod(&mut self, path: &Path) -> io::Result<()> {
        self.big_system.mount_user_mod(path)
    }

    /// Mount an application-supplied BIG image in the Common filesystem.
    pub fn mount_archive_bytes(&mut self, name: &str, bytes: Arc<[u8]>) -> io::Result<()> {
        self.big_system.mount_archive_bytes(name, bytes)
    }

    /// Check that a named mount itself provides the requested member.
    #[cfg(any(test, all(target_arch = "wasm32", target_os = "unknown")))]
    pub(crate) fn archive_contains(&self, archive_name: &str, member: &str) -> bool {
        self.big_system.archives.iter().any(|archive| {
            archive.path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.eq_ignore_ascii_case(archive_name))
                && archive.big_file.find_entry(member).is_some()
        })
    }

    pub fn virtual_paths(&self) -> Vec<String> {
        self.big_system.virtual_paths()
    }
}

impl FileSystemBackend for BigArchiveBackend {
    fn identifier(&self) -> &'static str {
        "big"
    }

    fn init(&mut self) {
        // Additional roots may be admitted after the filesystem starts. Append
        // them in precedence order without tearing down the existing mounts.
        // The startup batch deduplicates physically identical roots and shares
        // overlapping directory listings while preserving this exact order.
        let pending = &self.search_paths[self.mounted_search_paths..];
        if !pending.is_empty() {
            self.big_system.load_startup_big_files(pending);
        }
        self.mounted_search_paths = self.search_paths.len();
    }

    fn reset(&mut self) {
        self.big_system.close_all_archive_files();
        self.mounted_search_paths = 0;
    }

    fn update(&mut self) {}

    fn open_file(&mut self, filename: &str, access: FileAccess) -> Option<Box<dyn GameFile>> {
        if !access.contains(FileAccess::READ) || access.contains(FileAccess::WRITE) {
            return None;
        }

        let streaming = access.contains(FileAccess::STREAMING);

        let prepared = match self.big_system.prepare_entry(filename, streaming) {
            Ok(Some(entry)) => entry,
            Ok(None) => return None,
            Err(err) => {
                warn!("Failed to resolve archive entry {}: {}", filename, err);
                return None;
            }
        };

        if let Some(data) = prepared.data {
            match BigArchiveFile::from_data(filename, data) {
                Ok(file) => Some(Box::new(file)),
                Err(err) => {
                    warn!("Failed to materialize archive file {}: {}", filename, err);
                    None
                }
            }
        } else if let Some(file) = prepared.stream {
            match BigArchiveFile::from_stream(
                filename,
                file,
                prepared.entry.offset as u64,
                prepared.entry.size as u64,
            ) {
                Ok(file) => Some(Box::new(file)),
                Err(err) => {
                    warn!("Failed to open archive stream {}: {}", filename, err);
                    None
                }
            }
        } else {
            None
        }
    }

    fn does_file_exist(&self, filename: &str) -> bool {
        self.big_system.does_file_exist(filename)
    }

    fn get_file_list_in_directory(
        &self,
        base_path: &AsciiString,
        directory: &AsciiString,
        search_name: &AsciiString,
        filename_list: &mut FilenameList,
        search_subdirectories: bool,
    ) {
        let mut combined = base_path.clone();
        if !directory.is_empty() {
            if !combined.is_empty() {
                combined.push('/');
            }
            combined.push_str(directory.as_str());
        }

        self.big_system.collect_matching_files(
            &combined,
            search_name,
            filename_list,
            search_subdirectories,
        );
    }

    fn get_file_info(&self, filename: &AsciiString) -> Option<SystemFileInfo> {
        self.big_system
            .get_archived_file_info(filename)
            .map(|info| SystemFileInfo {
                size_high: ((info.size >> 32) & 0xFFFFFFFF) as i32,
                size_low: (info.size & 0xFFFFFFFF) as i32,
                timestamp_high: 0,
                timestamp_low: 0,
            })
    }

    fn create_directory(&mut self, _directory: AsciiString) -> bool {
        false
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}
