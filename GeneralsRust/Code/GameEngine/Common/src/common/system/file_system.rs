//! FileSystem management module
//!
//! This module provides file system abstraction and management capabilities,
//! including support for multiple file system backends (local files, archives, etc.).

use std::any::Any;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use parking_lot::RwLock;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::common::{
    ascii_string::AsciiString,
    system::{
        file::{File, FileAccess},
        subsystem_interface::{SubsystemInterface, SubsystemResult, SubsystemState},
    },
};

/// File information structure
#[derive(Debug, Clone)]
pub struct FileInfo {
    pub size_high: i32,
    pub size_low: i32,
    pub timestamp_high: i32,
    pub timestamp_low: i32,
}

impl FileInfo {
    pub(crate) fn archive_member(size: u64) -> Self {
        Self {
            size_low: size as i32,
            size_high: (size >> 32) as i32,
            ..Self::default()
        }
    }
}

impl From<std::fs::Metadata> for FileInfo {
    fn from(metadata: std::fs::Metadata) -> Self {
        let timestamp = metadata
            .modified()
            .or_else(|_| metadata.created())
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .unwrap_or_default()
            .as_secs();
        let size = metadata.len();
        Self {
            size_low: size as i32,
            size_high: (size >> 32) as i32,
            timestamp_low: timestamp as i32,
            timestamp_high: (timestamp >> 32) as i32,
        }
    }
}

impl Default for FileInfo {
    fn default() -> Self {
        Self {
            size_high: 0,
            size_low: 0,
            timestamp_high: 0,
            timestamp_low: 0,
        }
    }
}

/// Collection of filenames preserving deterministic, case-insensitive ordering.
#[derive(Debug, Clone, Default)]
pub struct FilenameList {
    entries: BTreeMap<String, AsciiString>,
}

impl FilenameList {
    pub fn new() -> Self {
        Self {
            entries: BTreeMap::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn insert(&mut self, filename: AsciiString) -> bool {
        let key = filename.as_str().replace('\\', "/").to_lowercase();
        self.entries.insert(key, filename).is_none()
    }

    pub fn contains(&self, filename: &AsciiString) -> bool {
        let key = filename.as_str().replace('\\', "/").to_lowercase();
        self.entries.contains_key(&key)
    }

    pub fn iter(&self) -> std::collections::btree_map::Values<'_, String, AsciiString> {
        self.entries.values()
    }
}

impl<'a> IntoIterator for &'a FilenameList {
    type Item = &'a AsciiString;
    type IntoIter = std::collections::btree_map::Values<'a, String, AsciiString>;

    fn into_iter(self) -> Self::IntoIter {
        self.entries.values()
    }
}

impl IntoIterator for FilenameList {
    type Item = AsciiString;
    type IntoIter = std::vec::IntoIter<AsciiString>;

    fn into_iter(self) -> Self::IntoIter {
        self.entries.into_values().collect::<Vec<_>>().into_iter()
    }
}

/// FileSystem trait for different file system implementations
pub trait FileSystemBackend: Send + Sync + Any {
    /// Stable identifier for the backend (used to avoid duplicate registrations)
    fn identifier(&self) -> &'static str;

    /// Initialize the file system backend
    fn init(&mut self);

    /// Reset the file system backend
    fn reset(&mut self);

    /// Update the file system backend
    fn update(&mut self);

    /// Open a file through this backend
    fn open_file(&mut self, filename: &str, access: FileAccess) -> Option<Box<dyn File>>;

    /// Resolve using this backend's mounted content.
    fn open_mounted_file(&mut self, filename: &str, access: FileAccess) -> Option<Box<dyn File>> {
        self.open_file(filename, access)
    }

    /// Check if a file exists in this backend
    fn does_file_exist(&self, filename: &str) -> bool;

    /// Get list of files in a directory
    fn get_file_list_in_directory(
        &self,
        base_path: &AsciiString,
        directory: &AsciiString,
        search_name: &AsciiString,
        filename_list: &mut FilenameList,
        search_subdirectories: bool,
    );

    /// Get file information
    fn get_file_info(&self, filename: &AsciiString) -> Option<FileInfo>;

    /// Create a directory (if supported by this backend)
    fn create_directory(&mut self, _directory: AsciiString) -> bool {
        false // Default implementation for read-only backends
    }

    /// Downcast support for backend management
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
}

/// Main file system manager
///
/// This corresponds to the C++ FileSystem class and manages multiple
/// file system backends in priority order.
pub struct FileSystem {
    /// Subsystem name
    name: String,

    /// Subsystem state
    state: SubsystemState,

    /// Cache for file existence checks
    file_exist_cache: Arc<RwLock<HashMap<String, bool>>>,

    /// Registered file system backends in priority order
    backends: Vec<Box<dyn FileSystemBackend>>,
}

impl FileSystem {
    fn downcast_backend_mut<T: 'static>(backend: &mut dyn FileSystemBackend) -> Option<&mut T> {
        (backend as &mut dyn Any).downcast_mut::<T>()
    }

    /// Create a new FileSystem instance
    pub fn new() -> Self {
        Self {
            name: "FileSystem".to_string(),
            state: SubsystemState::Uninitialized,
            file_exist_cache: Arc::new(RwLock::new(HashMap::new())),
            backends: Vec::new(),
        }
    }

    /// Register a file system backend
    ///
    /// Backends are searched in the order they are registered.
    pub fn register_backend(&mut self, backend: Box<dyn FileSystemBackend>) {
        let identifier = backend.identifier();
        if let Some(existing) = self
            .backends
            .iter()
            .position(|registered| registered.identifier() == identifier)
        {
            self.backends[existing] = backend;
        } else {
            self.backends.push(backend);
        }
        self.clear_cache();
    }

    /// Ensure a backend of type `T` exists, returning a mutable reference to it.
    pub fn ensure_backend<T, F>(&mut self, constructor: F) -> &mut T
    where
        T: FileSystemBackend + 'static,
        F: FnOnce() -> T,
    {
        if let Some(index) = self
            .backends
            .iter()
            .position(|backend| backend.as_any().is::<T>())
        {
            let backend = self.backends[index].as_mut();
            return Self::downcast_backend_mut::<T>(backend)
                .expect("backend type mismatch during downcast");
        }

        self.backends.push(Box::new(constructor()));
        let len = self.backends.len();
        let backend = self.backends[len - 1].as_mut();
        Self::downcast_backend_mut::<T>(backend).expect("backend should downcast after insertion")
    }

    /// Both read paths must see the same override. Normal reads fall back
    /// through the local backend's application archive, while mounted-only
    /// reads bypass that fallback and consult the BIG backend directly.
    pub fn mount_user_mod(&mut self, path: &Path) -> std::io::Result<()> {
        use super::{big_file_system::BigArchiveBackend, local_file_system::LocalFileSystem};
        self.get_backend_mut::<LocalFileSystem>()
            .ok_or_else(|| std::io::Error::other("Mod selection requires a local backend"))?
            .mount_user_mod(path)?;
        self.get_backend_mut::<BigArchiveBackend>()
            .ok_or_else(|| std::io::Error::other("Mod selection requires a BIG backend"))?
            .mount_user_mod(path)?;
        self.clear_cache();
        Ok(())
    }

    /// Open a file using the registered backends
    ///
    /// This searches through all backends in order until a file is found.
    pub fn open_file(&mut self, filename: &str, access: FileAccess) -> Option<Box<dyn File>> {
        for backend in &mut self.backends {
            if let Some(file) = backend.open_file(filename, access) {
                return Some(file);
            }
        }
        None
    }

    /// Open through this application's mounts in their established order.
    /// Local files do not consult the legacy thread's archive here.
    pub fn open_mounted_file(
        &mut self,
        filename: &str,
        access: FileAccess,
    ) -> Option<Box<dyn File>> {
        self.backends
            .iter_mut()
            .find_map(|backend| backend.open_mounted_file(filename, access))
    }

    /// Clone a generation-validated concurrent archive snapshot only when the
    /// backend that would win `open_file` precedence for this path serves it
    /// from a BIG archive. The probe walks backends in the exact serial order:
    /// a loose/local or otherwise non-archive winner returns `None`, as does a
    /// true miss, so callers conservatively keep the existing serial path and
    /// its error behavior unless archive ownership is certain.
    pub fn archive_read_snapshot_for_file(
        &mut self,
        filename: &str,
    ) -> Option<Arc<crate::common::system::big_file_system::BigArchiveReadSnapshot>> {
        use crate::common::system::big_file_system::BigArchiveBackend;
        use crate::common::system::local_file_system::{
            LocalArchiveReadProbe, LocalFileSystem,
        };

        for backend in &mut self.backends {
            if backend.as_any().is::<LocalFileSystem>() {
                let local = Self::downcast_backend_mut::<LocalFileSystem>(backend.as_mut())
                    .expect("backend type mismatch during local downcast");
                match local.archive_read_snapshot_if_serving_read(filename) {
                    LocalArchiveReadProbe::Loose => return None,
                    LocalArchiveReadProbe::Archive(snapshot) => return Some(snapshot),
                    LocalArchiveReadProbe::Missing => continue,
                }
            }
            if backend.as_any().is::<BigArchiveBackend>() {
                let big = Self::downcast_backend_mut::<BigArchiveBackend>(backend.as_mut())
                    .expect("backend type mismatch during BIG downcast");
                if big.does_file_exist(filename) {
                    return Some(big.archive_read_snapshot());
                }
                continue;
            }
            if backend.does_file_exist(filename) {
                return None;
            }
        }
        None
    }

    /// C++ `FileSystem::areMusicFilesOnCD`.
    ///
    /// Walks `TheCDManager` drive roots for `genseczh.big`, plus any discovered
    /// install directory that contains that archive.
    pub fn are_music_files_on_cd(&self) -> bool {
        #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
        {
            use crate::common::system::big_file_system::BigArchiveBackend;
            use crate::common::system::install_layout::GENSECZH_BIG;
            self.backends.iter().any(|backend| {
                backend
                    .as_any()
                    .downcast_ref::<BigArchiveBackend>()
                    .is_some_and(|big| big.archive_contains(GENSECZH_BIG, "generalsbzh.sec"))
            })
        }
        #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
        {
            are_music_files_on_cd()
        }
    }

    /// Check if a file exists in any backend
    ///
    /// This method implements caching to avoid repeated file system queries.
    pub fn does_file_exist(&self, filename: &str) -> bool {
        // The cache is shared across threads; a thread-local NameKey namespace
        // cannot identify the same path consistently in this owner.
        let key = Self::filename_cache_key(filename);

        // Check cache first
        {
            let cache = self.file_exist_cache.read();
            if let Some(&exists) = cache.get(&key) {
                return exists;
            }
        }

        // Check all backends
        let exists = self
            .backends
            .iter()
            .any(|backend| backend.does_file_exist(filename));

        // Update cache
        {
            let mut cache = self.file_exist_cache.write();
            cache.insert(key, exists);
        }

        exists
    }

    /// Get list of files in a directory from all backends
    pub fn get_file_list_in_directory(
        &self,
        directory: &AsciiString,
        search_name: &AsciiString,
        filename_list: &mut FilenameList,
        search_subdirectories: bool,
    ) {
        for backend in &self.backends {
            backend.get_file_list_in_directory(
                &AsciiString::from(""),
                directory,
                search_name,
                filename_list,
                search_subdirectories,
            );
        }
    }

    /// Get file information from backends
    pub fn get_file_info(&self, filename: &AsciiString) -> Option<FileInfo> {
        for backend in &self.backends {
            if let Some(info) = backend.get_file_info(filename) {
                return Some(info);
            }
        }
        None
    }

    /// Create a directory using the first writable backend
    pub fn create_directory(&mut self, directory: AsciiString) -> bool {
        for backend in &mut self.backends {
            if backend.create_directory(directory.clone()) {
                return true;
            }
        }
        false
    }

    /// Simple hash function for filename caching
    ///
    /// This converts a filename to a simple hash key for caching purposes.
    fn filename_cache_key(filename: &str) -> String {
        filename.to_ascii_lowercase()
    }

    /// Clear the file existence cache
    pub fn clear_cache(&self) {
        let mut cache = self.file_exist_cache.write();
        cache.clear();
    }

    /// Get the number of registered backends
    pub fn backend_count(&self) -> usize {
        self.backends.len()
    }

    /// Attempt to retrieve a mutable backend of the requested type.
    pub fn get_backend_mut<T: 'static>(&mut self) -> Option<&mut T> {
        for backend in &mut self.backends {
            if let Some(existing) = Self::downcast_backend_mut::<T>(backend.as_mut()) {
                return Some(existing);
            }
        }
        None
    }
}

impl SubsystemInterface for FileSystem {
    fn name(&self) -> &str {
        &self.name
    }

    fn init(&mut self) -> SubsystemResult<()> {
        self.state = SubsystemState::Initializing;

        // Initialize all backends
        for backend in &mut self.backends {
            backend.init();
        }

        self.state = SubsystemState::Running;
        Ok(())
    }

    fn reset(&mut self) -> SubsystemResult<()> {
        // Reset all backends
        for backend in &mut self.backends {
            backend.reset();
        }

        // Clear cache
        self.clear_cache();

        self.state = SubsystemState::Running;
        Ok(())
    }

    fn update(&mut self, _delta_time: Duration) -> SubsystemResult<()> {
        // Update all backends
        for backend in &mut self.backends {
            backend.update();
        }
        Ok(())
    }

    fn shutdown(&mut self) -> SubsystemResult<()> {
        self.state = SubsystemState::ShuttingDown;

        // Clear cache
        self.clear_cache();

        // Reset all backends
        for backend in &mut self.backends {
            backend.reset();
        }

        self.state = SubsystemState::Shutdown;
        Ok(())
    }

    fn state(&self) -> SubsystemState {
        self.state
    }

    fn as_any(&self) -> &(dyn Any + Send + Sync) {
        self
    }

    fn as_any_mut(&mut self) -> &mut (dyn Any + Send + Sync) {
        self
    }
}

impl Default for FileSystem {
    fn default() -> Self {
        Self::new()
    }
}

/// This application's file system (C++ `TheFileSystem`): owned by the
/// application channels every `CommonServices` bag of one game shares.
pub fn get_file_system() -> Arc<Mutex<FileSystem>> {
    Arc::clone(&crate::common::common_services::common_services().application.file_system)
}

/// Search the retail archive in this browser application's receiving mounts.
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
pub fn are_music_files_on_cd() -> bool {
    get_file_system()
        .lock()
        .ok()
        .is_some_and(|files| files.are_music_files_on_cd())
}

use crate::common::system::critical_section::lock_or_recover;

/// C++ `FileSystem::areMusicFilesOnCD` (does not require a live `FileSystem` instance).
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub fn are_music_files_on_cd() -> bool {
    use crate::common::system::cd_manager::get_cd_manager;
    use crate::common::system::install_layout::{
        GENSECZH_BIG, find_file_case_insensitive, find_genseczh_big,
    };

    if let Some(cd) = get_cd_manager() {
        let cd = lock_or_recover(&cd);
        for index in 0..cd.drive_count() {
            if let Some(drive) = cd.get_drive(index) {
                let root = drive.get_path();
                if find_file_case_insensitive(Path::new(root.as_str()), GENSECZH_BIG).is_some() {
                    return true;
                }
            }
        }
    }

    find_genseczh_big().is_some()
}

/// Directory path constants
///
/// These correspond to the directory defines in the C++ FileSystem.h
pub mod paths {
    pub const TGA_DIR_PATH: &str = "Art/Textures/";
    pub const TERRAIN_TGA_DIR_PATH: &str = "Art/Terrain/";
    pub const MAP_PREVIEW_DIR_PATH: &str = "%sMapPreviews/";
    pub const USER_TGA_DIR_PATH: &str = "%sTextures/";

    #[cfg(feature = "legacy-files")]
    pub mod legacy {
    }

    #[cfg(feature = "test-assets")]
    pub mod test {
        pub const TEST_STRING: &str = "***TESTING";
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::system::big_file_system::BigArchiveBackend;
    use std::collections::HashSet;
    use std::fs;
    use std::io::{Seek, Write};

    // Mock file system backend for testing
    struct MockFileSystemBackend {
        files: HashSet<String>,
    }

    impl MockFileSystemBackend {
        fn new() -> Self {
            let mut files = HashSet::new();
            files.insert("test.txt".to_string());
            files.insert("data/config.ini".to_string());

            Self { files }
        }
    }

    impl FileSystemBackend for MockFileSystemBackend {
        fn identifier(&self) -> &'static str {
            "mock"
        }

        fn init(&mut self) {}
        fn reset(&mut self) {}
        fn update(&mut self) {}

        fn open_file(&mut self, filename: &str, _access: FileAccess) -> Option<Box<dyn File>> {
            if self.files.contains(filename) {
                // Return a mock file implementation
                None // For this test, we'll just return None
            } else {
                None
            }
        }

        fn does_file_exist(&self, filename: &str) -> bool {
            self.files.contains(filename)
        }

        fn get_file_list_in_directory(
            &self,
            _base_path: &AsciiString,
            _directory: &AsciiString,
            _search_name: &AsciiString,
            _filename_list: &mut FilenameList,
            _search_subdirectories: bool,
        ) {
            // Mock implementation
        }

        fn get_file_info(&self, _filename: &AsciiString) -> Option<FileInfo> {
            None
        }

        fn as_any(&self) -> &dyn Any {
            self
        }

        fn as_any_mut(&mut self) -> &mut dyn Any {
            self
        }
    }

    #[test]
    fn test_file_system_creation() {
        let fs = FileSystem::new();
        assert_eq!(fs.backend_count(), 0);
    }

    #[test]
    fn test_file_system_backend_registration() {
        let mut fs = FileSystem::new();
        let backend = Box::new(MockFileSystemBackend::new());

        fs.register_backend(backend);
        assert_eq!(fs.backend_count(), 1);
    }

    #[test]
    fn registering_backend_replaces_same_identifier_and_clears_existence_cache() {
        let mut fs = FileSystem::new();

        assert!(!fs.does_file_exist("test.txt"));

        fs.register_backend(Box::new(MockFileSystemBackend::new()));
        assert_eq!(fs.backend_count(), 1);
        assert!(fs.does_file_exist("test.txt"));

        fs.register_backend(Box::new(MockFileSystemBackend::new()));
        assert_eq!(fs.backend_count(), 1);
        assert!(fs.does_file_exist("data/config.ini"));
    }

    #[test]
    fn test_file_existence_check() {
        let mut fs = FileSystem::new();
        let backend = Box::new(MockFileSystemBackend::new());

        fs.register_backend(backend);

        assert!(fs.does_file_exist("test.txt"));
        assert!(!fs.does_file_exist("nonexistent.txt"));

        // Test caching - second call should use cache
        assert!(fs.does_file_exist("test.txt"));
        assert!(!fs.does_file_exist("nonexistent.txt"));
    }

    #[test]
    fn test_ensure_backend() {
        let mut fs = FileSystem::new();

        {
            let backend: &mut MockFileSystemBackend = fs.ensure_backend(MockFileSystemBackend::new);
            backend.files.insert("extra.txt".to_string());
        }

        assert_eq!(fs.backend_count(), 1);
        assert!(fs.does_file_exist("extra.txt"));

        // Calling ensure_backend again should return the existing backend
        let backend_again: &mut MockFileSystemBackend =
            fs.ensure_backend(MockFileSystemBackend::new);
        assert!(backend_again.files.contains("extra.txt"));
    }

    #[test]
    fn test_filename_cache_key() {
        let key1 = FileSystem::filename_cache_key("test.txt");
        let key2 = FileSystem::filename_cache_key("TEST.TXT");
        let key3 = FileSystem::filename_cache_key("different.txt");

        // Same filename (case insensitive) should produce same key
        assert_eq!(key1, key2);

        // Different filename should produce different key
        assert_ne!(key1, key3);
    }

    #[test]
    fn archive_metadata_splits_large_sizes_without_losing_the_sign_bit() {
        let info = FileInfo::archive_member(0x1_8000_0001);
        assert_eq!((info.size_high, info.size_low as u32), (1, 0x8000_0001));
        assert_eq!((info.timestamp_high, info.timestamp_low), (0, 0));
    }

    #[test]
    fn test_file_info_default() {
        let info = FileInfo::default();
        assert_eq!(info.size_high, 0);
        assert_eq!(info.size_low, 0);
        assert_eq!(info.timestamp_high, 0);
        assert_eq!(info.timestamp_low, 0);
    }

    fn create_single_file_big(path: &std::path::Path) -> Result<(), std::io::Error> {
        let mut file = fs::File::create(path)?;

        file.write_all(b"BIGF")?;
        file.write_all(&100u32.to_le_bytes())?;
        file.write_all(&1u32.to_be_bytes())?;
        file.write_all(&50u32.to_be_bytes())?;

        file.write_all(&50u32.to_be_bytes())?;
        file.write_all(&11u32.to_be_bytes())?;
        file.write_all(b"test.txt\0")?;

        let current_pos = file.stream_position()? as usize;
        file.write_all(&vec![0u8; 50 - current_pos])?;
        file.write_all(b"Hello World")?;

        Ok(())
    }

    fn create_named_single_file_big(
        path: &std::path::Path,
        virtual_path: &str,
        data: &[u8],
    ) -> Result<(), std::io::Error> {
        let mut file = fs::File::create(path)?;
        let data_offset = 16 + 8 + virtual_path.len() + 1;
        let archive_size = data_offset + data.len();
        file.write_all(b"BIGF")?;
        file.write_all(&(archive_size as u32).to_le_bytes())?;
        file.write_all(&1u32.to_be_bytes())?;
        file.write_all(&(data_offset as u32).to_be_bytes())?;
        file.write_all(&(data_offset as u32).to_be_bytes())?;
        file.write_all(&(data.len() as u32).to_be_bytes())?;
        file.write_all(virtual_path.as_bytes())?;
        file.write_all(&[0])?;
        file.write_all(data)?;
        Ok(())
    }

    #[test]
    fn selected_mod_reaches_common_serial_mounted_and_snapshot_reads() {
        const MEMBER: &str = "Data/INI/SelectedModFixture.ini";
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().join("retail");
        let pack = temp.path().join("pack");
        fs::create_dir_all(&base).unwrap();
        fs::create_dir_all(&pack).unwrap();
        create_named_single_file_big(&base.join("retail.big"), MEMBER, b"retail").unwrap();
        create_named_single_file_big(&pack.join("mod.big"), MEMBER, b"mod").unwrap();
        let access = FileAccess::READ.combine(FileAccess::BINARY);

        for (selection, expected) in [
            (Some(pack.clone()), &b"mod"[..]),
            (Some(pack.join("mod.big")), &b"mod"[..]),
            (None, &b"retail"[..]),
        ] {
            let app = crate::common::common_services::ApplicationChannels::new();
            let mut files = app.file_system.lock().unwrap();
            let local = files.ensure_backend(crate::common::system::local_file_system::LocalFileSystem::new);
            local.bind_archives(&app);
            local.add_search_path(&base);
            files.ensure_backend(BigArchiveBackend::new).add_search_path(&base);
            files.init().unwrap();
            let original = files.archive_read_snapshot_for_file(MEMBER).unwrap();
            if let Some(path) = selection {
                files.mount_user_mod(&path).unwrap();
            }
            assert_eq!(original.read_file(MEMBER).unwrap().unwrap(), b"retail");
            assert_eq!(files.archive_read_snapshot_for_file(MEMBER).unwrap().read_file(MEMBER).unwrap().unwrap(), expected);
            assert_eq!(files.open_file(MEMBER, access).unwrap().read_entire_and_close().unwrap(), expected);
            assert_eq!(files.open_mounted_file(MEMBER, access).unwrap().read_entire_and_close().unwrap(), expected);
        }
    }

    #[test]
    fn archive_snapshot_probe_preserves_loose_then_local_archive_precedence() {
        let temp_dir = tempfile::tempdir().unwrap();
        let root = temp_dir.path();
        let virtual_name = "zz-local-archive-snapshot-probe.bin";
        create_named_single_file_big(&root.join("owner.big"), virtual_name, b"archive bytes")
            .unwrap();

        let application = crate::common::common_services::ApplicationChannels::new();
        let mut local = crate::common::system::local_file_system::LocalFileSystem::new();
        local.bind_archives(&application);
        local.add_search_path(root);
        let mut fs = FileSystem::new();
        fs.register_backend(Box::new(local));
        fs.init().unwrap();

        let snapshot = fs
            .archive_read_snapshot_for_file(virtual_name)
            .expect("local backend archive fallback should expose its snapshot");
        assert_eq!(
            snapshot.read_file(virtual_name).unwrap().as_deref(),
            Some(&b"archive bytes"[..])
        );

        fs::write(root.join(virtual_name), b"loose bytes").unwrap();
        assert!(
            fs.archive_read_snapshot_for_file(virtual_name).is_none(),
            "an openable loose winner must keep the exact serial read path"
        );
        let mut file = fs
            .open_file(virtual_name, FileAccess::READ.combine(FileAccess::BINARY))
            .expect("loose probe file");
        assert_eq!(file.read_entire_and_close().unwrap(), b"loose bytes");
    }

    #[test]
    fn archive_snapshot_probe_reaches_big_backend_after_local_archive_miss() {
        let temp_dir = tempfile::tempdir().unwrap();
        let loose_root = temp_dir.path().join("loose");
        let archive_root = temp_dir.path().join("archives");
        fs::create_dir_all(&loose_root).unwrap();
        fs::create_dir_all(&archive_root).unwrap();
        let virtual_name = "zz-big-backend-snapshot-probe.bin";
        create_named_single_file_big(
            &archive_root.join("owner.big"),
            virtual_name,
            b"big backend bytes",
        )
        .unwrap();

        let application = crate::common::common_services::ApplicationChannels::new();
        let mut local = crate::common::system::local_file_system::LocalFileSystem::new();
        local.bind_archives(&application);
        local.add_search_path(&loose_root);
        let mut big = BigArchiveBackend::new();
        big.add_search_path(&archive_root);
        let mut fs = FileSystem::new();
        fs.register_backend(Box::new(local));
        fs.register_backend(Box::new(big));
        fs.init().unwrap();

        let snapshot = fs
            .archive_read_snapshot_for_file(virtual_name)
            .expect("BIG backend winner should expose its snapshot");
        assert_eq!(
            snapshot.read_file(virtual_name).unwrap().as_deref(),
            Some(&b"big backend bytes"[..])
        );
        assert!(fs.archive_read_snapshot_for_file("absent.bin").is_none());
    }

    #[test]
    fn are_music_files_on_cd_finds_discovered_genseczh() {
        assert!(
            are_music_files_on_cd(),
            "FileSystem::areMusicFilesOnCD must find genseczh.big via install/CD discovery"
        );
    }

    #[test]
    fn local_backend_overrides_archived_file_like_cpp_file_system() {
        let temp_dir = tempfile::tempdir().unwrap();
        let loose_dir = temp_dir.path().join("loose");
        let archive_dir = temp_dir.path().join("archives");
        fs::create_dir_all(&loose_dir).unwrap();
        fs::create_dir_all(&archive_dir).unwrap();
        fs::write(loose_dir.join("test.txt"), b"Loose Override").unwrap();
        create_single_file_big(&archive_dir.join("Data.big")).unwrap();

        let mut local = crate::common::system::local_file_system::LocalFileSystem::new();
        local.add_search_path(&loose_dir);

        let mut big = BigArchiveBackend::new();
        big.add_search_path(&archive_dir);

        let mut fs = FileSystem::new();
        fs.register_backend(Box::new(local));
        fs.register_backend(Box::new(big));
        fs.init().unwrap();

        assert!(fs.does_file_exist("test.txt"));

        let mut file = fs
            .open_file("test.txt", FileAccess::READ.combine(FileAccess::BINARY))
            .expect("loose file should open before archive entry");
        let data = file.read_entire_and_close().unwrap();
        assert_eq!(data, b"Loose Override");

        let info = fs
            .get_file_info(&AsciiString::from("test.txt"))
            .expect("loose file info should win over archive info");
        assert_eq!(info.size_low, "Loose Override".len() as i32);
    }

    #[test]
    fn truncated_loose_ini_falls_through_to_archive_member() {
        let temp_dir = tempfile::tempdir().unwrap();
        let loose_dir = temp_dir.path().join("loose");
        let archive_dir = temp_dir.path().join("archives");
        fs::create_dir_all(loose_dir.join("Data/INI")).unwrap();
        fs::create_dir_all(&archive_dir).unwrap();
        // Unique virtual name: LocalFileSystem::init also mounts this machine's
        // real install, which already contains Data/INI/GameData.ini.
        let virtual_name = "Data/INI/ZzFallbackProbe.ini";
        fs::write(
            loose_dir.join(virtual_name),
            b" effective only against infantry.\r\nEnd\r\n",
        )
        .unwrap();

        let member = b"GameData\r\n  MapName = NoName.map\r\nEnd\r\n";
        let name = b"Data/INI/ZzFallbackProbe.ini\0";
        let header_len = 16 + 8 + name.len();
        let mut big = fs::File::create(archive_dir.join("INIZH.big")).unwrap();
        big.write_all(b"BIGF").unwrap();
        big.write_all(&100u32.to_le_bytes()).unwrap();
        big.write_all(&1u32.to_be_bytes()).unwrap();
        big.write_all(&(header_len as u32).to_be_bytes()).unwrap();
        big.write_all(&(header_len as u32).to_be_bytes()).unwrap();
        big.write_all(&(member.len() as u32).to_be_bytes()).unwrap();
        big.write_all(name).unwrap();
        big.write_all(member).unwrap();
        drop(big);

        let mut local = crate::common::system::local_file_system::LocalFileSystem::new();
        local.add_search_path(&loose_dir);
        let mut big_backend = BigArchiveBackend::new();
        big_backend.add_search_path(&archive_dir);
        let mut fs = FileSystem::new();
        fs.register_backend(Box::new(local));
        fs.register_backend(Box::new(big_backend));
        fs.init().unwrap();

        let mut file = fs
            .open_file(virtual_name, FileAccess::READ.combine(FileAccess::BINARY))
            .expect("archive probe ini");
        let data = file.read_entire_and_close().unwrap();
        assert_eq!(data, member);
    }

    #[test]
    fn file_system_does_file_exist_sees_discovered_inizh_after_local_init() {
        let mut fs = FileSystem::new();
        fs.ensure_backend(crate::common::system::local_file_system::LocalFileSystem::new);
        fs.init().unwrap();
        assert!(
            fs.does_file_exist("INIZH.big"),
            "TheFileSystem must find INIZH.big after local backend init discovers the install"
        );
    }
}
