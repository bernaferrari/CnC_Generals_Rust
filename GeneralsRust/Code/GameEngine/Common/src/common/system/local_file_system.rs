//! Local file system backend implementation
//!
//! This module provides a file system backend that works with the local file system,
//! implementing the FileSystemBackend trait for standard file operations.

use std::any::Any;
use std::cell::RefCell;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use super::archive_file_system::ArchiveFileSystem;
use crate::common::common_services::ApplicationChannels;
use crate::common::owned_lock::OwnedMutexGuard;

use crate::common::ascii_string::AsciiString;
use crate::common::system::{
    big_file_system::BigArchiveReadSnapshot,
    file::{File, FileAccess},
    file_system::{FileInfo, FileSystemBackend, FilenameList},
    local_file::LocalFile,
    subsystem_interface::{SubsystemInterface, SubsystemResult, SubsystemState},
};

fn wildcard_match_case_insensitive(candidate: &str, mask: &str) -> bool {
    let candidate = candidate.to_ascii_lowercase();
    let mask = mask.to_ascii_lowercase();
    let candidate_bytes = candidate.as_bytes();
    let mask_bytes = mask.as_bytes();

    let mut candidate_index = 0usize;
    let mut mask_index = 0usize;
    let mut star_index: Option<usize> = None;
    let mut match_index = 0usize;

    while candidate_index < candidate_bytes.len() {
        if mask_index < mask_bytes.len()
            && (mask_bytes[mask_index] == candidate_bytes[candidate_index]
                || mask_bytes[mask_index] == b'?')
        {
            candidate_index += 1;
            mask_index += 1;
        } else if mask_index < mask_bytes.len() && mask_bytes[mask_index] == b'*' {
            star_index = Some(mask_index);
            match_index = candidate_index;
            mask_index += 1;
        } else if let Some(star) = star_index {
            mask_index = star + 1;
            match_index += 1;
            candidate_index = match_index;
        } else {
            return false;
        }
    }

    while mask_index < mask_bytes.len() && mask_bytes[mask_index] == b'*' {
        mask_index += 1;
    }

    mask_index == mask_bytes.len()
}

/// Local file system backend implementation
///
/// This backend provides access to files on the local file system using
/// standard filesystem operations.
pub struct LocalFileSystem {
    /// Subsystem name
    _name: String,
    /// Subsystem state
    state: SubsystemState,
    /// Base paths to search for files
    search_paths: Vec<PathBuf>,
    /// Whether the file system has been initialized
    initialized: bool,
    archives: Option<Arc<parking_lot::Mutex<ArchiveFileSystem>>>,
}

/// Which input owner would serve one read through the local backend. The
/// backend has two nested sources — loose files first, then this application's
/// archive index — so the filesystem facade needs this tri-state probe to
/// preserve exact backend precedence before it chooses a concurrent snapshot.
pub(crate) enum LocalArchiveReadProbe {
    Loose,
    Archive(Arc<BigArchiveReadSnapshot>),
    Missing,
}

// A miss on a case-folding volume is definitive. Test the directory
// containing the missing component, since a search root may cross mounts.
#[cfg(target_os = "macos")]
pub fn folds_case(dir: &Path) -> bool {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;

    let Ok(path) = CString::new(dir.as_os_str().as_bytes()) else { return false };
    // SAFETY: path owns a NUL-terminated string for this synchronous call.
    // Unknown capabilities (-1) retain the component scan.
    unsafe { libc::pathconf(path.as_ptr(), libc::_PC_CASE_SENSITIVE) == 0 }
}

impl LocalFileSystem {
    /// Resolve loose assets without relying on application services or caching
    /// misses. A loose override installed after an archive read must still win.
    pub fn resolve_existing_path_case_insensitive(path: &Path) -> Option<PathBuf> {
        Self::resolve_with_fallback(path, |dir, part| {
            fs::read_dir(dir).ok()?.filter_map(Result::ok).find_map(|entry| {
                entry.file_name().to_string_lossy().eq_ignore_ascii_case(part)
                    .then(|| entry.path())
            })
        })
    }

    /// Indexed asset readers can supply their own lookup for a missed component.
    pub fn resolve_with_fallback(
        path: &Path,
        mut lookup: impl FnMut(&Path, &str) -> Option<PathBuf>,
    ) -> Option<PathBuf> {
        if path.exists() {
            return Some(path.to_path_buf());
        }

        // A texture lookup can miss several loose roots before hitting a BIG.
        // Walk up to the *nearest* existing directory, so a long install prefix
        // costs no per-component stats. Never assume all mounts fold case or
        // remember a miss after this lookup (mods can add loose files).
        #[cfg(target_os = "macos")]
        if !path.components().any(|part| matches!(part, Component::ParentDir)) {
            for parent in path.ancestors().skip(1) {
                let dir = if parent.as_os_str().is_empty() { Path::new(".") } else { parent };
                match dir.try_exists() {
                    Ok(false) => continue,
                    Ok(true) if folds_case(dir) => return None,
                    _ => break,
                }
            }
        }

        let mut resolved = PathBuf::new();

        for component in path.components() {
            match component {
                Component::Prefix(prefix) => resolved.push(prefix.as_os_str()),
                Component::RootDir => resolved.push(component.as_os_str()),
                Component::CurDir => {}
                Component::ParentDir => {
                    if !resolved.pop() {
                        return None;
                    }
                }
                Component::Normal(part) => {
                    let exact = resolved.join(part);
                    if exact.exists() {
                        resolved = exact;
                        continue;
                    }

                    let search_dir = if resolved.as_os_str().is_empty() {
                        Path::new(".")
                    } else {
                        resolved.as_path()
                    };
                    #[cfg(target_os = "macos")]
                    if folds_case(search_dir) {
                        return None;
                    }
                    resolved = lookup(search_dir, &part.to_string_lossy())?;
                }
            }
        }

        resolved.exists().then_some(resolved)
    }

    /// Create a new local file system backend
    pub fn new() -> Self {
        Self {
            _name: "LocalFileSystem".to_string(),
            state: SubsystemState::Uninitialized,
            search_paths: Vec::new(),
            initialized: false,
            archives: None,
        }
    }

    /// Bind disk-miss lookups and BIG discovery to the same application as
    /// the FileSystem containing this backend. Independently constructed
    /// legacy backends still use their caller's published archive registry.
    pub fn bind_archives(&mut self, application: &ApplicationChannels) {
        let index = application.archives.get_or_init(Default::default);
        if !self.archives.as_ref().is_some_and(|old| Arc::ptr_eq(old, index)) {
            self.archives = Some(Arc::clone(index));
            self.initialized = false;
        }
    }

    fn archive_index(&self) -> Option<OwnedMutexGuard<ArchiveFileSystem>> {
        match &self.archives {
            Some(index) => Some(index.lock_arc()),
            None => super::archive_file_system::get_archive_file_system(),
        }
    }

    /// Probe the exact ownership decision `open_file` makes for a read, then
    /// expose a generation-validated archive snapshot only when the nested
    /// application archive index is the owner. Loose files are opened and
    /// immediately dropped here because openability (not mere existence) is
    /// what lets them win in the serial path; callers that receive `Loose`
    /// must use the normal serial read so no bytes or errors are duplicated.
    pub(crate) fn archive_read_snapshot_if_serving_read(
        &mut self,
        filename: &str,
    ) -> LocalArchiveReadProbe {
        let access = FileAccess::READ.combine(FileAccess::BINARY);
        if self.open_local_file(filename, access, true).is_some() {
            return LocalArchiveReadProbe::Loose;
        }
        let Some(mut archive) = self.archive_index() else {
            return LocalArchiveReadProbe::Missing;
        };
        if !archive.does_file_exist(filename) {
            return LocalArchiveReadProbe::Missing;
        }
        LocalArchiveReadProbe::Archive(archive.archive_read_snapshot())
    }

    pub(super) fn mount_user_mod(&mut self, path: &Path) -> std::io::Result<()> {
        let index = self.archives.as_ref().ok_or_else(|| {
            std::io::Error::other("Mod selection requires a bound application archive")
        })?;
        index.lock().mount_user_mod(path)?;
        if path.is_dir() {
            for root in [path.join("Data"), path.to_owned()] {
                if root.is_dir() {
                    let canonical = fs::canonicalize(&root).unwrap_or(root);
                    self.search_paths.retain(|old| *old != canonical);
                    self.search_paths.insert(0, canonical);
                }
            }
        }
        Ok(())
    }

    /// Add a search path for file lookups
    ///
    /// Files will be searched in the order paths were added.
    pub fn add_search_path<P: AsRef<Path>>(&mut self, path: P) {
        let incoming = path.as_ref();
        let path_buf = if let Ok(canonical) = fs::canonicalize(incoming) {
            canonical
        } else {
            incoming.to_path_buf()
        };

        if !self
            .search_paths
            .iter()
            .any(|existing| existing == &path_buf)
        {
            self.search_paths.push(path_buf);
        }
    }

    /// Remove a search path
    pub fn remove_search_path<P: AsRef<Path>>(&mut self, path: P) {
        let path_buf = path.as_ref().to_path_buf();
        self.search_paths.retain(|p| p != &path_buf);
    }

    /// Get all search paths
    pub fn search_paths(&self) -> &[PathBuf] {
        &self.search_paths
    }

    /// Find a file in the search paths
    fn find_file_path(&self, filename: &str, allow_current_directory: bool) -> Option<PathBuf> {
        // C++ engine paths are Win32 (`Data\\Scripts\\SkirmishScripts.scb`);
        // Win32LocalFileSystem hands them to the OS where `\\` is a separator.
        // On other hosts `\\` is an ordinary filename byte, so treat it as the
        // separator here or every loose retail file under a subdirectory is
        // invisible.
        let separated;
        let filename = if filename.contains('\\') && std::path::MAIN_SEPARATOR != '\\' {
            separated = filename.replace('\\', "/");
            separated.as_str()
        } else {
            filename
        };
        let requests_ini = Path::new(filename)
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("ini"));
        let accept = |path: PathBuf| -> Option<PathBuf> {
            if requests_ini
                && !crate::common::system::install_layout::ini_loose_override_is_authoritative(
                    &path,
                )
            {
                None
            } else {
                Some(path)
            }
        };

        // First try the filename as-is (absolute path or relative to current directory).
        // A truncated extract must not win; later search paths and the archive
        // backend still get a chance.
        let direct_path = Path::new(filename);
        if (allow_current_directory || direct_path.is_absolute())
            && let Some(path) = Self::resolve_existing_path_case_insensitive(direct_path)
            && let Some(path) = accept(path)
        {
            return Some(path);
        }

        for search_path in &self.search_paths {
            let full_path = search_path.join(filename);
            if let Some(path) = Self::resolve_existing_path_case_insensitive(&full_path) {
                if let Some(path) = accept(path) {
                    return Some(path);
                }
            }
        }

        None
    }

    fn open_local_file(
        &self,
        filename: &str,
        access: FileAccess,
        allow_current_directory: bool,
    ) -> Option<Box<dyn File>> {
        let path = self.find_file_path(filename, allow_current_directory)?;
        let mut file = LocalFile::new();
        file.open(path.to_string_lossy().as_ref(), access).ok()?;
        Some(Box::new(file))
    }

    /// Convert filesystem metadata to FileInfo
    fn metadata_to_file_info(metadata: &fs::Metadata) -> FileInfo {
        let size = metadata.len();
        let timestamp = metadata
            .modified()
            .or_else(|_| metadata.created())
            .map(|t| {
                t.duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs()
            })
            .unwrap_or(0) as u64;

        FileInfo {
            size_high: ((size >> 32) & 0xFFFFFFFF) as i32,
            size_low: (size & 0xFFFFFFFF) as i32,
            timestamp_high: ((timestamp >> 32) & 0xFFFFFFFF) as i32,
            timestamp_low: (timestamp & 0xFFFFFFFF) as i32,
        }
    }

    /// Check if a path matches a search pattern
    fn matches_pattern(filename: &str, pattern: &str) -> bool {
        wildcard_match_case_insensitive(filename, pattern)
    }

    /// Recursively search directory for matching files
    fn search_directory(
        &self,
        dir_path: &Path,
        search_pattern: &str,
        filename_list: &mut FilenameList,
        search_subdirectories: bool,
        base_path: &Path,
    ) {
        if let Ok(entries) = fs::read_dir(dir_path) {
            for entry in entries.flatten() {
                let path = entry.path();

                if path.is_file() {
                    if let Some(filename) = path.file_name().and_then(|n| n.to_str()) {
                        if Self::matches_pattern(filename, search_pattern) {
                            // Create relative path from base path
                            let relative_path = path
                                .strip_prefix(base_path)
                                .unwrap_or(&path)
                                .to_string_lossy();
                            filename_list.insert(AsciiString::from(relative_path.as_ref()));
                        }
                    }
                } else if path.is_dir() && search_subdirectories {
                    self.search_directory(&path, search_pattern, filename_list, true, base_path);
                }
            }
        }
    }
}

fn load_common_archives_from_search_paths(archive: &mut ArchiveFileSystem, search_paths: &[PathBuf]) {
    if archive.total_virtual_files() > 0 {
        return;
    }
    for dir in search_paths {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let is_big = path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("big"));
            if is_big {
                let _ = archive.open_archive_file(path.to_string_lossy().as_ref());
            }
        }
    }
}

impl Default for LocalFileSystem {
    fn default() -> Self {
        Self::new()
    }
}

impl FileSystemBackend for LocalFileSystem {
    fn identifier(&self) -> &'static str {
        "local"
    }

    fn init(&mut self) {
        if !self.initialized {
            if self.search_paths.is_empty() {
                self.search_paths.push(PathBuf::from("."));
            }

            if let Ok(current_dir) = std::env::current_dir() {
                self.add_search_path(current_dir.join("Data"));
                self.add_search_path(current_dir.join("Data").join("English"));
                self.add_search_path(current_dir.join("Data").join("Windows"));
                self.add_search_path(current_dir.join("Art"));
                self.add_search_path(current_dir.join("Maps"));
            }

            for install in crate::common::system::install_layout::zh_install_roots() {
                // Win32LocalFileSystem opens `Data\\...` relative to the game
                // root (the process cwd). When the archives were discovered in
                // `<root>/Data`, that root is the parent.
                if install
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.eq_ignore_ascii_case("Data"))
                {
                    if let Some(root) = install.parent() {
                        self.add_search_path(root);
                    }
                }
                self.add_search_path(&install);
                self.add_search_path(install.join("Data"));
                self.add_search_path(install.join("Data").join("English"));
                self.add_search_path(install.join("Data").join("Windows"));
            }
            for extracted in crate::common::system::install_layout::extracted_asset_roots() {
                self.add_search_path(extracted);
            }
            if self.archives.is_none() && self.archive_index().is_none() {
                super::archive_file_system::init_archive_file_system();
            }
            if let Some(mut archive) = self.archive_index() {
                load_common_archives_from_search_paths(&mut archive, &self.search_paths);
            }
            self.initialized = true;
        }
        self.state = SubsystemState::Running;
    }

    fn reset(&mut self) {
        self.initialized = false;
        self.state = SubsystemState::Uninitialized;
    }

    fn update(&mut self) {
        // No ongoing updates needed for local file system
    }

    fn open_mounted_file(&mut self, filename: &str, access: FileAccess) -> Option<Box<dyn File>> {
        self.open_local_file(filename, access, false)
    }

    fn open_file(&mut self, filename: &str, access: FileAccess) -> Option<Box<dyn File>> {
        if let Some(file) = self.open_local_file(filename, access, true) {
            return Some(file);
        }
        if access.contains(FileAccess::WRITE) || !access.contains(FileAccess::READ) {
            return None;
        }

        let mut archive = self.archive_index()?;
        let mut reader = archive.open_file(filename, 1).ok()?;
        let mut bytes = Vec::new();
        use std::io::Read;
        reader.read_to_end(&mut bytes).ok()?;
        let ram = crate::common::system::ram_file::RAMFile::from_bytes(filename, bytes)?;
        Some(Box::new(ram))
    }

    fn does_file_exist(&self, filename: &str) -> bool {
        if self.find_file_path(filename, true).is_some() {
            return true;
        }
        self.archive_index()
            .is_some_and(|archive| archive.does_file_exist(filename))
    }

    fn get_file_list_in_directory(
        &self,
        base_path: &AsciiString,
        directory: &AsciiString,
        search_name: &AsciiString,
        filename_list: &mut FilenameList,
        search_subdirectories: bool,
    ) {
        let base = if base_path.is_empty() {
            Path::new(".")
        } else {
            Path::new(base_path.as_str())
        };

        let search_dir = if directory.is_empty() {
            base.to_path_buf()
        } else {
            base.join(directory.as_str())
        };

        // Also search in all configured search paths
        for search_path in &self.search_paths {
            let full_search_dir = if directory.is_empty() {
                search_path.clone()
            } else {
                search_path.join(directory.as_str())
            };

            if let Some(full_search_dir) =
                Self::resolve_existing_path_case_insensitive(&full_search_dir)
            {
                if full_search_dir.is_dir() {
                    self.search_directory(
                        &full_search_dir,
                        search_name.as_str(),
                        filename_list,
                        search_subdirectories,
                        search_path,
                    );
                }
            }
        }

        // Search in the specified directory
        if let Some(search_dir) = Self::resolve_existing_path_case_insensitive(&search_dir) {
            if search_dir.is_dir() {
                self.search_directory(
                    &search_dir,
                    search_name.as_str(),
                    filename_list,
                    search_subdirectories,
                    base,
                );
            }
        }
    }

    fn get_file_info(&self, filename: &AsciiString) -> Option<FileInfo> {
        if let Some(file_path) = self.find_file_path(filename.as_str(), true) {
            if let Ok(metadata) = fs::metadata(file_path) {
                return Some(Self::metadata_to_file_info(&metadata));
            }
        }
        if let Some(archive) = self.archive_index()
        {
            let mut archived = crate::common::system::archive_file::FileInfo {
                size: 0,
                modified_time: 0,
                is_directory: false,
            };
            if archive.get_file_info(filename, &mut archived).ok() == Some(true) {
                return Some(FileInfo {
                    size_low: (archived.size & 0xFFFF_FFFF) as i32,
                    size_high: ((archived.size >> 32) & 0xFFFF_FFFF) as i32,
                    timestamp_low: 0,
                    timestamp_high: 0,
                });
            }
        }
        None
    }

    fn create_directory(&mut self, directory: AsciiString) -> bool {
        let path = Path::new(directory.as_str());

        // Try to create in each search path
        for search_path in &self.search_paths {
            let full_path = search_path.join(&path);
            if fs::create_dir_all(&full_path).is_ok() {
                return true;
            }
        }

        // Try to create directory as-is
        fs::create_dir_all(path).is_ok()
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

impl SubsystemInterface for LocalFileSystem {
    fn name(&self) -> &str {
        "LocalFileSystem"
    }

    fn init(&mut self) -> SubsystemResult<()> {
        FileSystemBackend::init(self);
        Ok(())
    }

    fn reset(&mut self) -> SubsystemResult<()> {
        FileSystemBackend::reset(self);
        Ok(())
    }

    fn update(&mut self, _delta_time: std::time::Duration) -> SubsystemResult<()> {
        FileSystemBackend::update(self);
        Ok(())
    }

    fn shutdown(&mut self) -> SubsystemResult<()> {
        FileSystemBackend::reset(self);
        self.state = SubsystemState::Shutdown;
        Ok(())
    }

    fn state(&self) -> crate::common::system::subsystem_interface::SubsystemState {
        if self.initialized {
            crate::common::system::subsystem_interface::SubsystemState::Running
        } else {
            crate::common::system::subsystem_interface::SubsystemState::Uninitialized
        }
    }

    fn as_any(&self) -> &(dyn Any + Send + Sync) {
        self
    }

    fn as_any_mut(&mut self) -> &mut (dyn Any + Send + Sync) {
        self
    }
}

/// Run `body` with the instance local file system (C++ `TheLocalFileSystem`).
pub fn with_local_file_system<R>(f: impl FnOnce(&mut LocalFileSystem) -> R) -> R {
    let services = crate::common::common_services::common_services();
    f(&mut services
        .system
        .local_file_system
        .lock())
}

pub fn get_local_file_system() -> crate::common::owned_lock::OwnedMutexGuard<LocalFileSystem> {
    let services = crate::common::common_services::common_services();
    services.system.local_file_system.lock_arc()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::Write;

    #[test]
    fn test_local_file_system_creation() {
        let fs = LocalFileSystem::new();
        assert!(!fs.initialized);
        assert_eq!(fs.search_paths().len(), 0);
    }

    #[test]
    fn init_discovers_install_marker_bigs() {
        let mut fs = LocalFileSystem::new();
        super::super::file_system::FileSystemBackend::init(&mut fs);
        assert!(
            fs.does_file_exist("INIZH.big"),
            "LocalFileSystem must see INIZH.big after install discovery"
        );
        assert!(
            fs.does_file_exist("GensecZH.big"),
            "LocalFileSystem must see GensecZH.big after install discovery"
        );
    }

    #[test]
    fn win32_separators_find_loose_files_in_subdirectories() {
        let root = std::env::temp_dir().join(format!("lfs_win32_sep_{}", std::process::id()));
        let scripts = root.join("Data").join("Scripts");
        fs::create_dir_all(&scripts).unwrap();
        fs::write(scripts.join("SkirmishScripts.scb"), b"CkMp").unwrap();
        let mut fs_backend = LocalFileSystem::new();
        fs_backend.add_search_path(&root);
        let found = fs_backend.find_file_path("Data\\Scripts\\SkirmishScripts.scb", true);
        let _ = fs::remove_dir_all(&root);
        assert_eq!(
            found.map(|p| p.file_name().map(|n| n.to_os_string())),
            Some(Some("SkirmishScripts.scb".into()))
        );
    }

    #[test]
    fn test_search_path_management() {
        let mut fs = LocalFileSystem::new();

        fs.add_search_path("/test/path1");
        fs.add_search_path("/test/path2");

        assert_eq!(fs.search_paths().len(), 2);

        // Adding the same path twice should not duplicate it
        fs.add_search_path("/test/path1");
        assert_eq!(fs.search_paths().len(), 2);

        fs.remove_search_path("/test/path1");
        assert_eq!(fs.search_paths().len(), 1);
    }

    #[test]
    fn test_pattern_matching() {
        assert!(LocalFileSystem::matches_pattern("test.txt", "*.txt"));
        assert!(LocalFileSystem::matches_pattern("file.ini", "*.ini"));
        assert!(LocalFileSystem::matches_pattern("file.ini", "*.INI"));
        assert!(LocalFileSystem::matches_pattern(
            "AmericaVehicle.INI",
            "america*.ini"
        ));
        assert!(LocalFileSystem::matches_pattern("foo.bar", "f?o.*"));
        assert!(LocalFileSystem::matches_pattern("anything", "*"));
        assert!(!LocalFileSystem::matches_pattern("test.txt", "*.ini"));
        assert!(LocalFileSystem::matches_pattern("test.txt", "test.txt"));
    }

    #[test]
    fn test_file_operations() -> Result<(), Box<dyn std::error::Error>> {
        // Create a temporary test file
        let test_file = "test_local_fs.txt";
        let test_content = "Hello, LocalFileSystem!";

        {
            let mut file = fs::File::create(test_file)?;
            file.write_all(test_content.as_bytes())?;
        }

        let mut fs = LocalFileSystem::new();
        FileSystemBackend::init(&mut fs);

        // Test file existence
        assert!(fs.does_file_exist(test_file));
        assert!(!fs.does_file_exist("nonexistent.txt"));

        // Test file info
        let file_info = fs.get_file_info(&AsciiString::from(test_file));
        assert!(file_info.is_some());

        let info = file_info.unwrap();
        assert!(info.size_low > 0);

        // Test opening file
        let file_handle = fs.open_file(test_file, FileAccess::READ);
        assert!(file_handle.is_some());

        // Clean up
        fs::remove_file(test_file)?;

        Ok(())
    }

    #[test]
    fn test_directory_operations() -> Result<(), Box<dyn std::error::Error>> {
        // Create a temporary test directory structure
        let test_dir = "test_dir";
        let test_subdir = "test_dir/subdir";

        fs::create_dir_all(test_subdir)?;

        // Create test files
        fs::File::create("test_dir/file1.txt")?;
        fs::File::create("test_dir/file2.ini")?;
        fs::File::create("test_dir/subdir/file3.txt")?;

        let fs = LocalFileSystem::new();
        let mut filename_list = FilenameList::new();

        // Test file listing without subdirectories
        fs.get_file_list_in_directory(
            &AsciiString::from(""),
            &AsciiString::from(test_dir),
            &AsciiString::from("*.txt"),
            &mut filename_list,
            false,
        );

        assert_eq!(filename_list.len(), 1);

        filename_list.clear();

        // Test file listing with subdirectories
        fs.get_file_list_in_directory(
            &AsciiString::from(""),
            &AsciiString::from(test_dir),
            &AsciiString::from("*.txt"),
            &mut filename_list,
            true,
        );

        assert_eq!(filename_list.len(), 2);

        // Clean up
        fs::remove_dir_all(test_dir)?;

        Ok(())
    }

    #[test]
    fn test_metadata_conversion() {
        // This test uses a file that should exist in most systems
        if let Ok(metadata) = fs::metadata(".") {
            let file_info = LocalFileSystem::metadata_to_file_info(&metadata);

            // Basic sanity checks
            assert!(file_info.size_high >= 0);
            assert!(file_info.size_low >= 0);
            assert!(file_info.timestamp_high >= 0);
            assert!(file_info.timestamp_low >= 0);
        }
    }

    #[test]
    fn test_directory_creation() {
        let mut fs = LocalFileSystem::new();
        FileSystemBackend::init(&mut fs);

        let test_dir = "test_create_dir";

        // Test creating a directory
        assert!(fs.create_directory(AsciiString::from(test_dir)));
        assert!(Path::new(test_dir).exists());

        // Clean up
        let _ = fs::remove_dir(test_dir);
    }

    #[test]
    fn test_initialization() {
        let mut fs = LocalFileSystem::new();
        assert!(!fs.initialized);

        FileSystemBackend::init(&mut fs);
        assert!(fs.initialized);
        assert!(!fs.search_paths().is_empty());

        let path_count = fs.search_paths().len();

        FileSystemBackend::reset(&mut fs);
        assert!(!fs.initialized);
        assert_eq!(fs.search_paths().len(), path_count);

        FileSystemBackend::init(&mut fs);
        assert!(fs.initialized);
    }

    #[test]
    fn missing_asset_subtree_can_be_installed_after_a_probe() -> std::io::Result<()> {
        let root = tempfile::tempdir()?;
        let request = root.path().join("Art/Textures/Marine.tga");
        assert!(LocalFileSystem::resolve_existing_path_case_insensitive(&request).is_none());
        let actual = root.path().join("art/textures/MARINE.tga");
        fs::create_dir_all(actual.parent().unwrap())?;
        fs::write(&actual, b"override")?;
        let found = LocalFileSystem::resolve_existing_path_case_insensitive(&request).unwrap();
        assert_eq!(fs::read(found)?, b"override");
        Ok(())
    }

    #[test]
    fn loose_miss_only_scans_when_case_folding_is_needed() -> std::io::Result<()> {
        let root = tempfile::tempdir()?;
        let dir = root.path().join("Art");
        fs::create_dir(&dir)?;
        let request = dir.join("Foam.tga");
        let mut scans = 0;
        let missing = LocalFileSystem::resolve_with_fallback(&request, |parent, name| {
            assert_eq!(parent, dir);
            assert_eq!(name, "Foam.tga");
            scans += 1;
            None
        });
        assert!(missing.is_none());
        fs::write(&request, b"new override")?;
        #[cfg(target_os = "macos")]
        assert_eq!(scans, usize::from(!dir.join("foam.TGA").exists()));
        #[cfg(not(target_os = "macos"))]
        assert_eq!(scans, 1);
        let found = LocalFileSystem::resolve_with_fallback(&request, |_, _| {
            panic!("exact hits should not scan")
        });
        assert_eq!(found, Some(request));
        Ok(())
    }

    #[test]
    fn test_find_file_path_matches_case_insensitive_search_path_entries()
    -> Result<(), Box<dyn std::error::Error>> {
        let test_root = tempfile::tempdir()?;
        let actual_path = test_root
            .path()
            .join("Art")
            .join("Textures")
            .join("mainmenuruleruserinterface.tga");
        fs::create_dir_all(actual_path.parent().expect("asset parent"))?;
        fs::write(&actual_path, b"test")?;

        let mut fs_backend = LocalFileSystem::new();
        fs_backend.add_search_path(test_root.path());
        let request = "art/textures/MainMenuRuleruserinterface.tga";
        let resolved = fs_backend
            .find_file_path(request, true)
            .expect("case-insensitive local lookup should resolve");

        // Win32LocalFileSystem.cpp:21-54 opens the requested file through the
        // OS. Its contract does not prescribe a resolved path's spelling.
        // Existing Rust search roots are canonicalized; case-sensitive hosts
        // must still resolve every differently cased component of this request.
        assert_eq!(
            fs::canonicalize(&resolved)?,
            fs::canonicalize(&actual_path)?
        );
        let mut file = fs_backend
            .open_file(request, FileAccess::READ.combine(FileAccess::BINARY))
            .expect("actual LocalFileSystem backend opens the resolved fixture");
        assert_eq!(file.read_entire_and_close()?, b"test");

        // TempDir owns cleanup on success, returned errors, and unwinding.
        Ok(())
    }

    #[test]
    fn test_directory_listing_matches_case_insensitive_directories()
    -> Result<(), Box<dyn std::error::Error>> {
        let test_root = PathBuf::from("test_case_insensitive_listing");
        let actual_dir = test_root.join("Art").join("Textures");
        fs::create_dir_all(&actual_dir)?;
        fs::write(actual_dir.join("mainmenuruleruserinterface.tga"), b"test")?;

        let mut fs_backend = LocalFileSystem::new();
        fs_backend.add_search_path(&test_root);

        let mut filenames = FilenameList::new();
        fs_backend.get_file_list_in_directory(
            &AsciiString::from(""),
            &AsciiString::from("art/textures"),
            &AsciiString::from("*.tga"),
            &mut filenames,
            false,
        );

        assert_eq!(filenames.len(), 1);

        fs::remove_dir_all(test_root)?;
        Ok(())
    }

    #[test]
    fn test_directory_listing_matches_case_insensitive_masks()
    -> Result<(), Box<dyn std::error::Error>> {
        let test_root = PathBuf::from("test_case_insensitive_mask_listing");
        let actual_dir = test_root.join("Data").join("INI").join("Object");
        fs::create_dir_all(&actual_dir)?;
        fs::write(actual_dir.join("AmericaVehicle.ini"), b"test")?;
        fs::write(actual_dir.join("AmericaInfantry.INI"), b"test")?;
        fs::write(actual_dir.join("Readme.txt"), b"test")?;

        let mut fs_backend = LocalFileSystem::new();
        fs_backend.add_search_path(&test_root);

        let mut filenames = FilenameList::new();
        fs_backend.get_file_list_in_directory(
            &AsciiString::from(""),
            &AsciiString::from("data/ini/object"),
            &AsciiString::from("*.INI"),
            &mut filenames,
            false,
        );

        let listed = filenames
            .iter()
            .map(|name| name.as_str().replace('\\', "/").to_lowercase())
            .collect::<Vec<_>>();

        assert_eq!(
            listed,
            vec![
                "data/ini/object/americainfantry.ini".to_string(),
                "data/ini/object/americavehicle.ini".to_string()
            ]
        );

        fs::remove_dir_all(test_root)?;
        Ok(())
    }

    #[test]
    fn bound_archive_reads_ignore_the_published_application() -> Result<(), Box<dyn std::error::Error>> {
        use crate::common::common_services::CommonServicesScope;
        use std::io::Write;

        fn mount(value: &[u8]) -> Result<(tempfile::TempDir, LocalFileSystem), Box<dyn std::error::Error>> {
            let root = tempfile::tempdir()?;
            let name = "trace-owner.bin";
            let offset = (24 + name.len() + 1) as u32;
            let mut big = fs::File::create(root.path().join("owner.big"))?;
            big.write_all(b"BIGF")?;
            big.write_all(&(offset + value.len() as u32).to_le_bytes())?;
            big.write_all(&1u32.to_be_bytes())?;
            big.write_all(&offset.to_be_bytes())?;
            big.write_all(&offset.to_be_bytes())?;
            big.write_all(&(value.len() as u32).to_be_bytes())?;
            big.write_all(name.as_bytes())?;
            big.write_all(&[0])?;
            big.write_all(value)?;
            drop(big);
            let mut local = LocalFileSystem::new();
            local.bind_archives(&ApplicationChannels::new());
            local.add_search_path(root.path());
            FileSystemBackend::init(&mut local);
            Ok((root, local))
        }

        let (_a_root, mut a) = mount(b"a")?;
        let (b_root, mut b) = mount(b"BBB")?;
        let _foreign = CommonServicesScope::new();
        fn read(local: &mut LocalFileSystem) -> Vec<u8> {
            let name = "trace-owner.bin";
            assert!(local.does_file_exist(name));
            let size = local.get_file_info(&AsciiString::from(name)).unwrap().size_low as usize;
            let mut file = local.open_file(name, FileAccess::READ).unwrap();
            let mut bytes = vec![0; size];
            assert_eq!(file.read(&mut bytes).unwrap(), size);
            bytes
        }
        assert_eq!(read(&mut b), b"BBB");
        assert_eq!(read(&mut a), b"a");
        fs::write(b_root.path().join("trace-owner.bin"), b"loose")?;
        assert_eq!(read(&mut b), b"loose");
        assert_eq!(read(&mut a), b"a");
        Ok(())
    }

    #[test]
    fn disk_miss_opens_file_from_common_archive() -> Result<(), Box<dyn std::error::Error>> {
        use crate::common::system::archive_file_system::{
            get_archive_file_system, init_archive_file_system,
        };
        use std::io::{Seek, Write};

        let _application = crate::common::common_services::CommonServicesScope::new();
        let dir = std::env::temp_dir().join(format!("generals-local-archive-miss-{}", std::process::id()));
        fs::create_dir(&dir)?;
        let big_path = dir.join("probe.big");
        let name = "zh-local-miss-probe.txt";
        {
            let mut file = fs::File::create(&big_path)?;
            file.write_all(b"BIGF")?;
            file.write_all(&100u32.to_le_bytes())?;
            file.write_all(&1u32.to_be_bytes())?;
            file.write_all(&50u32.to_be_bytes())?;
            file.write_all(&50u32.to_be_bytes())?;
            file.write_all(&11u32.to_be_bytes())?;
            file.write_all(name.as_bytes())?;
            file.write_all(&[0])?;
            let pos = file.stream_position()? as usize;
            file.write_all(&vec![0u8; 50 - pos])?;
            file.write_all(b"Hello World")?;
        }

        if get_archive_file_system().is_none() {
            init_archive_file_system();
        }
        get_archive_file_system()
            .expect("archive singleton")
            .open_archive_file(big_path.to_string_lossy().as_ref())?;

        let mut receiving = crate::common::system::file_system::FileSystem::new();
        receiving.ensure_backend(LocalFileSystem::new);
        assert!(receiving.open_mounted_file(name, FileAccess::READ).is_none());
        // This test's real cwd contains Cargo.toml. A caller with no CWD
        // mount must not accidentally pick it up through a relative path.
        assert!(Path::new("Cargo.toml").is_file());
        assert!(receiving.open_mounted_file("Cargo.toml", FileAccess::READ).is_none());
        receiving.ensure_backend(LocalFileSystem::new).add_search_path(".");
        assert!(receiving.open_mounted_file("Cargo.toml", FileAccess::READ).is_some());

        let mut backend = LocalFileSystem::new();
        assert!(backend.does_file_exist(name));
        let mut opened = backend
            .open_file(name, FileAccess::READ)
            .expect("archive file after disk miss");
        let mut buf = [0u8; 11];
        assert_eq!(opened.read(&mut buf)?, 11);
        assert_eq!(&buf, b"Hello World");

        fs::remove_dir_all(dir)?;
        Ok(())
    }
}
