use super::*;

use std::collections::{BTreeMap, HashMap};
use std::io::{self, Cursor, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use log::{info, warn};
use regex::Regex;

use crate::common::ascii_string::AsciiString;
use crate::common::system::archive_file::{ArchiveFileTrait, ArchivedFileInfo};
use crate::common::system::compression::{CompressionEngine, CompressionType};
use crate::common::system::file_system::FilenameList;

fn open_big_archive_at(path: &Path) -> io::Result<BigFile> {
    let mut big_file = BigFile::new();
    big_file.open(path)?;
    Ok(big_file)
}

#[cfg(target_arch = "wasm32")]
fn open_big_archives(paths: &[PathBuf]) -> Vec<io::Result<BigFile>> {
    // Browser WASM cannot spawn native workers; keep the serial fallback.
    paths.iter().map(|path| open_big_archive_at(path)).collect()
}

#[cfg(not(target_arch = "wasm32"))]
fn open_big_archives(paths: &[PathBuf]) -> Vec<io::Result<BigFile>> {
    if paths.len() <= 1 {
        return paths.iter().map(|path| open_big_archive_at(path)).collect();
    }
    let worker_count = std::thread::available_parallelism()
        .map(|count| count.get())
        .unwrap_or(4)
        .min(paths.len());
    let chunk_size = paths.len().div_ceil(worker_count);
    std::thread::scope(|scope| {
        let handles: Vec<_> = paths
            .chunks(chunk_size)
            .map(|chunk| {
                let handle = scope.spawn(move || {
                    chunk
                        .iter()
                        .map(|path| open_big_archive_at(path))
                        .collect::<Vec<_>>()
                });
                (chunk, handle)
            })
            .collect();
        // Join in contiguous candidate-chunk order, then flatten. The caller
        // still performs every archive insertion serially in candidate order.
        handles
            .into_iter()
            .flat_map(|(chunk, handle)| match handle.join() {
                Ok(results) => results,
                Err(_) => {
                    warn!(
                        "BIG archive parse worker panicked while loading {} archive(s)",
                        chunk.len()
                    );
                    chunk
                        .iter()
                        .map(|path| {
                            Err(io::Error::other(format!(
                                "BIG archive parse worker panicked for {}",
                                path.display()
                            )))
                        })
                        .collect()
                }
            })
            .collect()
    })
}

/// Entry metadata maintained for each loaded BIG archive.
pub(super) struct ArchiveEntry {
    name: AsciiString,
    pub(super) path: PathBuf,
    pub(super) big_file: BigFile,
    override_existing: bool,
    load_sequence: u64,
}

#[derive(Clone)]
struct FileLocator {
    archive_index: usize,
    entry_index: usize,
    normalized_path: AsciiString,
    original_path: AsciiString,
}

pub(super) struct PreparedEntry {
    pub(super) entry: BigFileEntry,
    _normalized_path: AsciiString,
    _original_path: AsciiString,
    pub(super) data: Option<Vec<u8>>,
    pub(super) stream: Option<BigFileReader>,
}

/// BIG File System for managing multiple BIG files
pub struct BigFileSystem {
    pub(super) archives: Vec<ArchiveEntry>,
    archive_lookup: HashMap<String, usize>,
    file_index: HashMap<Arc<str>, FileLocator>,
    // A directory query only needs entries with its canonical path prefix.
    // Build this view on demand so mounting-only and point lookup paths stay cheap.
    ordered_paths: OnceLock<Box<[Arc<str>]>>,
    load_counter: u64,
    // Bumped on every mount/unmount mutation of the precedence index so a
    // `BigArchiveReadSnapshot` can detect that its captured view went stale.
    generation: u64,
}

impl Default for BigFileSystem {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Default)]
struct StartupArchiveDirectory {
    subdirectories: Vec<PathBuf>,
    matches: Vec<(String, PathBuf)>,
}

type StartupArchiveDirectories = HashMap<std::ffi::OsString, StartupArchiveDirectory>;

impl BigFileSystem {
    /// Create a new BIG file system
    pub fn new() -> Self {
        Self {
            archives: Vec::new(),
            archive_lookup: HashMap::new(),
            file_index: HashMap::new(),
            ordered_paths: OnceLock::new(),
            load_counter: 0,
            generation: 0,
        }
    }

    /// Initialize BIG file system state.
    ///
    /// C++ parity note:
    /// Archive discovery is driven by `ArchiveFileSystem`/Win32BIGFileSystem init.
    /// Do not scan implicit directories here because that can alter mount order
    /// and shadow files differently than the original engine.
    pub fn init(&mut self) -> io::Result<()> {
        Ok(())
    }

    /// Load BIG files from a directory, optionally overwriting existing mappings.
    pub fn load_big_files_from_directory(
        &mut self,
        dir: &str,
        file_mask: &str,
        overwrite: bool,
    ) -> io::Result<bool> {
        self.load_big_files_from_directory_inner(dir, file_mask, overwrite, false, None)
    }

    pub(in super::super) fn load_startup_big_files(&mut self, paths: &[PathBuf]) {
        // Install discovery can admit one physical root through multiple
        // spellings or symlinks. Canonical identity decides equality, while
        // the first spelling is retained for scanning so archive paths and
        // mount precedence stay stable.
        let scan_roots = dedup_startup_scan_roots(paths);
        let overlapping_roots = scan_roots.iter().enumerate().any(|(index, root)| {
            scan_roots[..index]
                .iter()
                .any(|earlier| root.starts_with(earlier) || earlier.starts_with(root))
        });
        let mut listings = StartupArchiveDirectories::new();
        for path in &scan_roots {
            let _ = self.load_big_files_from_directory_inner(
                path.to_string_lossy().as_ref(),
                "*.big",
                false,
                true,
                overlapping_roots.then_some(&mut listings),
            );
        }
    }

    fn load_big_files_from_directory_inner(
        &mut self,
        dir: &str,
        file_mask: &str,
        overwrite: bool,
        startup_scan: bool,
        mut listings: Option<&mut StartupArchiveDirectories>,
    ) -> io::Result<bool> {
        use std::collections::VecDeque;
        use std::fs;

        // Only the startup batch shares a cache, with a basename-only mask.
        debug_assert!(listings.is_none() || file_mask == "*.big");
        let dir_path = Path::new(dir);
        if !dir_path.exists() {
            return Ok(false);
        }

        let masks: Vec<String> = file_mask
            .split(';')
            .map(|mask| mask.trim().replace('\\', "/").to_lowercase())
            .filter(|mask| !mask.is_empty())
            .collect();

        // Fast-path common basename-only `*.ext` masks (e.g. `*.big`) without
        // allocating a `PathBuf` or lowercased `String` per non-matching file.
        let single_extension_suffix: Option<&str> = match masks.as_slice() {
            [mask]
                if mask.starts_with("*.")
                    && !mask[2..].contains(['/', '*', '?']) =>
            {
                Some(&mask[1..])
            }
            _ => None,
        };

        let is_non_asset_dir = |name: &std::ffi::OsStr, is_cargo_root: bool| -> bool {
            let Some(name) = name.to_str() else {
                return false;
            };
            // A portable profile can live inside the install or working
            // directory. Auto-discovery must not enable every installed mod.
            // Explicit directory mounts still recurse into their own packs.
            if name.starts_with('.') || (startup_scan && name.eq_ignore_ascii_case("Mods")) {
                return true;
            }
            if is_cargo_root
                && matches!(
                    name,
                    "Code" | "src" | "docs" | "scripts" | "tests" | "tools" | "artifacts" | "validation"
                )
            {
                return true;
            }
            matches!(name, "target" | "node_modules" | "Library")
                || name.eq_ignore_ascii_case("target")
                || name.eq_ignore_ascii_case("node_modules")
                || name.eq_ignore_ascii_case("system volume information")
                || name.eq_ignore_ascii_case("$recycle.bin")
        };

        let matches_mask = |entry_path: &Path| {
            if masks.is_empty() {
                return true;
            }

            let file_name = entry_path
                .file_name()
                .map(|name| name.to_string_lossy().to_lowercase());

            let relative = entry_path
                .strip_prefix(dir_path)
                .unwrap_or(entry_path)
                .to_string_lossy()
                .replace('\\', "/")
                .to_lowercase();

            masks.iter().any(|mask| {
                if mask.contains('/') {
                    wildcard_match(&relative, mask)
                } else if let Some(ref file_name) = file_name {
                    wildcard_match(file_name, mask)
                } else {
                    false
                }
            })
        };

        // C++ parity: Win32BIGFileSystem accumulates recursive matches in a
        // case-insensitive set keyed by full path before mounting in-order.
        let mut candidates: BTreeMap<String, PathBuf> = BTreeMap::new();
        let mut pending_dirs = VecDeque::from([dir_path.to_path_buf()]);
        while let Some(current_dir) = pending_dirs.pop_front() {
            // Archive identity preserves spelling, including aliases. OsStr
            // equality also distinguishes separators or `.` in the spelling.
            if let Some(listing) = listings
                .as_deref()
                .and_then(|cache| cache.get(current_dir.as_os_str()))
            {
                pending_dirs.extend(listing.subdirectories.iter().cloned());
                for (key, path) in &listing.matches {
                    candidates.entry(key.clone()).or_insert_with(|| path.clone());
                }
                continue;
            }

            let entries = match fs::read_dir(&current_dir) {
                Ok(entries) => entries,
                Err(err) => {
                    warn!(
                        "Failed to enumerate BIG directory {}: {}",
                        current_dir.display(),
                        err
                    );
                    continue;
                }
            };

            let is_cargo_root = current_dir.join("Cargo.toml").is_file();
            let mut listing = listings.as_ref().map(|_| StartupArchiveDirectory::default());
            for entry in entries.flatten() {
                let Ok(mut file_type) = entry.file_type() else {
                    continue;
                };
                if file_type.is_symlink() {
                    // Preserve the previous target-following behavior for
                    // links, including user-mounted archive and install paths.
                    let entry_path = entry.path();
                    let Ok(target) = fs::metadata(&entry_path) else {
                        continue;
                    };
                    file_type = target.file_type();
                    if file_type.is_dir() {
                        if is_non_asset_dir(&entry.file_name(), is_cargo_root) {
                            continue;
                        }
                        if let Some(listing) = &mut listing {
                            listing.subdirectories.push(entry_path.clone());
                        }
                        pending_dirs.push_back(entry_path);
                        continue;
                    }
                    if file_type.is_file() && matches_mask(&entry_path) {
                        let key = normalize_archive_path_key(&entry_path);
                        if let Some(listing) = &mut listing {
                            listing.matches.push((key.clone(), entry_path.clone()));
                        }
                        candidates.entry(key).or_insert(entry_path);
                    }
                    continue;
                }
                if file_type.is_dir() {
                    if is_non_asset_dir(&entry.file_name(), is_cargo_root) {
                        continue;
                    }
                    let entry_path = entry.path();
                    if let Some(listing) = &mut listing {
                        listing.subdirectories.push(entry_path.clone());
                    }
                    pending_dirs.push_back(entry_path);
                    continue;
                }
                if file_type.is_file() {
                    if let Some(suffix) = single_extension_suffix {
                        let file_name = entry.file_name();
                        let matched = file_name.to_str().map_or_else(
                            || {
                                let lossy = file_name.to_string_lossy();
                                lossy.len() >= suffix.len()
                                    && lossy.is_char_boundary(lossy.len() - suffix.len())
                                    && lossy[lossy.len() - suffix.len()..]
                                        .eq_ignore_ascii_case(suffix)
                            },
                            |name| {
                                name.len() >= suffix.len()
                                    && name.is_char_boundary(name.len() - suffix.len())
                                    && name[name.len() - suffix.len()..]
                                        .eq_ignore_ascii_case(suffix)
                            },
                        );
                        if !matched {
                            continue;
                        }
                    }
                    let entry_path = entry.path();
                    if single_extension_suffix.is_some() || matches_mask(&entry_path) {
                        let key = normalize_archive_path_key(&entry_path);
                        if let Some(listing) = &mut listing {
                            listing.matches.push((key.clone(), entry_path.clone()));
                        }
                        candidates.entry(key).or_insert(entry_path);
                    }
                }
            }
            if let (Some(cache), Some(listing)) = (listings.as_deref_mut(), listing) {
                cache.insert(current_dir.into_os_string(), listing);
            }
        }

        let first_new = self.archives.len();
        let mut registrations = Vec::new();
        for (_, candidate) in candidates {
            let archive_key = normalize_archive_path_key(&candidate);
            let existing = self.archive_lookup.get(&archive_key).copied();
            if !overwrite && existing.is_some() {
                continue;
            }
            registrations.push((candidate, archive_key, existing));
        }

        // BIG headers are independent read-only inputs. Parse contiguous
        // candidate chunks in parallel (serial on wasm), then perform every
        // registry mutation below in the original candidate order.
        let parse_paths: Vec<PathBuf> = registrations
            .iter()
            .map(|(path, _, _)| path.clone())
            .collect();
        let parsed = open_big_archives(&parse_paths);
        debug_assert_eq!(parsed.len(), registrations.len());

        let mut replaced = false;
        for ((candidate, archive_key, existing), parsed) in
            registrations.into_iter().zip(parsed.into_iter())
        {
            match parsed {
                Ok(big_file) => {
                    let index =
                        self.insert_archive(&candidate, archive_key, existing, big_file, overwrite);
                    replaced |= index < first_new;
                }
                Err(err) => {
                    warn!(
                        "Failed to load BIG archive {}: {}",
                        candidate.display(),
                        err
                    );
                }
            }
        }

        let loaded_any = replaced || self.archives.len() != first_new;
        if loaded_any {
            self.update_file_index(first_new, replaced);
        }
        Ok(loaded_any)
    }

    fn register_archive(&mut self, path: &Path, overwrite: bool) -> io::Result<Option<usize>> {
        let archive_key = normalize_archive_path_key(path);
        let existing = self.archive_lookup.get(&archive_key).copied();
        if !overwrite && existing.is_some() {
            return Ok(None);
        }
        let mut big_file = BigFile::new();
        big_file.open(path)?;
        Ok(Some(self.insert_archive(path, archive_key, existing, big_file, overwrite)))
    }

    fn insert_archive(
        &mut self,
        path: &Path,
        archive_key: String,
        existing: Option<usize>,
        big_file: BigFile,
        overwrite: bool,
    ) -> usize {
        self.load_counter = self.load_counter.wrapping_add(1);

        let entry = ArchiveEntry {
            name: AsciiString::from(path.to_string_lossy().as_ref()),
            path: path.to_path_buf(),
            big_file,
            override_existing: overwrite,
            load_sequence: self.load_counter,
        };

        let index = if let Some(index) = existing {
            self.archives[index] = entry;
            index
        } else {
            let index = self.archives.len();
            self.archive_lookup.insert(archive_key, index);
            self.archives.push(entry);
            index
        };

        info!("BigFileSystem loaded archive {}", path.display());
        index
    }

    fn update_file_index(&mut self, first_new: usize, replaced: bool) {
        self.generation = self.generation.wrapping_add(1);

        let (previous, added) = self.archives.split_at(first_new);
        // Replacements can uncover an older entry. A wrapped load counter can
        // also reorder precedence. Only pure appends can keep the old index.
        let append_order = added.first().is_some_and(|first| {
            previous
                .iter()
                .all(|archive| archive.load_sequence <= first.load_sequence)
                && added
                    .windows(2)
                    .all(|pair| pair[0].load_sequence <= pair[1].load_sequence)
        });
        if replaced || !append_order {
            self.rebuild_file_index();
        } else {
            self.ordered_paths.take();
            for index in first_new..self.archives.len() {
                self.index_archive(index);
            }
        }
    }

    fn rebuild_file_index(&mut self) {
        self.ordered_paths.take();
        self.file_index.clear();
        self.generation = self.generation.wrapping_add(1);

        let mut ordered: Vec<(usize, u64)> = self
            .archives
            .iter()
            .enumerate()
            .map(|(idx, archive)| (idx, archive.load_sequence))
            .collect();
        ordered.sort_by_key(|(_, seq)| *seq);

        for (archive_index, _) in ordered {
            self.index_archive(archive_index);
        }
    }

    fn index_archive(&mut self, archive_index: usize) {
        let archive = &self.archives[archive_index];
        let override_existing = archive.override_existing;

        for (entry_index, entry) in archive.big_file.entries().iter().enumerate() {
            let normalized = entry.filename.replace('\\', "/");
            let canonical = Arc::from(member_key(&normalized));
            let locator = || FileLocator {
                archive_index,
                entry_index,
                normalized_path: normalized.into(),
                original_path: AsciiString::from(entry.filename.as_str()),
            };

            if override_existing {
                self.file_index.insert(canonical, locator());
            } else {
                self.file_index.entry(canonical).or_insert_with(locator);
            }
        }
    }

    fn resolve_locator(&self, filename: &str) -> Option<FileLocator> {
        let canonical = member_key(filename);
        self.file_index.get(canonical.as_str()).cloned()
    }

    pub(super) fn prepare_entry(
        &mut self,
        filename: &str,
        streaming: bool,
    ) -> io::Result<Option<PreparedEntry>> {
        let locator = match self.resolve_locator(filename) {
            Some(locator) => locator,
            None => return Ok(None),
        };

        log::trace!(target: "sprite_lite_assets", "BIG member {filename}");
        let archive = self
            .archives
            .get_mut(locator.archive_index)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Archive index out of range"))?;

        let entry = archive
            .big_file
            .entries()
            .get(locator.entry_index)
            .cloned()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Entry index out of range"))?;

        if entry.is_compressed && entry.compression_type != CompressionType::None {
            let data = archive.big_file.extract_file_data(&entry)?;
            Ok(Some(PreparedEntry {
                entry,
                _normalized_path: locator.normalized_path,
                _original_path: locator.original_path,
                data: Some(data),
                stream: None,
            }))
        } else if streaming {
            let file = archive.big_file.clone_reader()?;
            Ok(Some(PreparedEntry {
                entry,
                _normalized_path: locator.normalized_path,
                _original_path: locator.original_path,
                data: None,
                stream: Some(file),
            }))
        } else {
            let data = archive.big_file.extract_file_data(&entry)?;
            Ok(Some(PreparedEntry {
                entry,
                _normalized_path: locator.normalized_path,
                _original_path: locator.original_path,
                data: Some(data),
                stream: None,
            }))
        }
    }

    // C++ ArchiveFileSystem::loadMods mounts a single BIG or a directory
    // after the retail archives, with replacement enabled in both cases.
    pub(in super::super) fn mount_user_mod(&mut self, path: &Path) -> io::Result<()> {
        if path.is_dir() {
            self.load_big_files_from_directory(&path.to_string_lossy(), "*.big", true)?;
            Ok(())
        } else {
            self.open_archive_file(path)
        }
    }

    /// Open a specific archive file
    pub fn open_archive_file<P: AsRef<Path>>(&mut self, filename: P) -> Result<(), io::Error> {
        let first_new = self.archives.len();
        if let Some(index) = self.register_archive(filename.as_ref(), true)? {
            self.update_file_index(first_new, index < first_new);
        }
        Ok(())
    }

    /// Mount an owned, read-only BIG image through the same archive index as
    /// disk files. A failed replacement leaves existing assets reachable.
    pub fn mount_archive_bytes(&mut self, name: &str, bytes: Arc<[u8]>) -> io::Result<()> {
        let path = Path::new(name);
        let archive_key = normalize_archive_path_key(path);
        let existing = self.archive_lookup.get(&archive_key).copied();
        let mut big_file = BigFile::new();
        big_file.open_reader(path, BigFileReader::Memory(Cursor::new(bytes)))?;
        let first_new = self.archives.len();
        let index = self.insert_archive(path, archive_key, existing, big_file, true);
        self.update_file_index(first_new, index < first_new);
        Ok(())
    }

    /// Close a specific archive file
    pub fn close_archive_file(&mut self, filename: &str) {
        let key = filename.replace('\\', "/").to_lowercase();
        if let Some(index) = self.archive_lookup.remove(&key) {
            self.archives.remove(index);

            // Rebuild lookup since indices shifted.
            self.archive_lookup.clear();
            for (idx, archive) in self.archives.iter().enumerate() {
                self.archive_lookup
                    .insert(normalize_archive_path_key(&archive.path), idx);
            }
            self.rebuild_file_index();
        }
    }

    /// Close all archive files
    pub fn close_all_archive_files(&mut self) {
        self.archives.clear();
        self.archive_lookup.clear();
        self.file_index.clear();
        self.ordered_paths.take();
        self.generation = self.generation.wrapping_add(1);
    }

    /// Current mount generation. A snapshot captured at one generation must
    /// not be trusted after the precedence index mutates: late mounts, such
    /// as map archives, can change which archive owns a virtual path.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Capture an immutable concurrent read view of the mounted archive set.
    /// The snapshot copies the precedence-resolved index and entry metadata
    /// and clones every archive reader; reads through it use positional IO
    /// only, so any number of workers may extract entries in parallel without
    /// the owning lock and without racing the seek-based serial path.
    pub fn read_snapshot(&self) -> BigArchiveReadSnapshot {
        let readers = self
            .archives
            .iter()
            .map(|archive| archive.big_file.clone_reader().ok())
            .collect();
        let mut index = HashMap::with_capacity(self.file_index.len());
        for (canonical, locator) in &self.file_index {
            if let Some(entry) = self
                .archives
                .get(locator.archive_index)
                .and_then(|archive| archive.big_file.entries().get(locator.entry_index))
            {
                index.insert(Arc::clone(canonical), (locator.archive_index, entry.clone()));
            }
        }
        BigArchiveReadSnapshot {
            generation: self.generation,
            readers,
            index,
            compression_engine: CompressionEngine::new(),
        }
    }

    /// Close materialized file handles associated with loaded archives without unmounting them.
    pub fn close_all_files(&mut self) {
        for archive in &mut self.archives {
            archive.big_file.close_all_files();
        }
    }

    /// Get a mutable reference to a BIG file by archive name
    pub fn get_big_file(&mut self, filename: &str) -> Option<&mut BigFile> {
        let key = filename.replace('\\', "/").to_lowercase();
        self.archive_lookup
            .get(&key)
            .and_then(|&idx| self.archives.get_mut(idx))
            .map(|entry| &mut entry.big_file)
    }

    /// Retrieve archived file metadata for the given filename.
    pub fn get_archived_file_info(&self, filename: &AsciiString) -> Option<ArchivedFileInfo> {
        let canonical = member_key(filename.as_str());
        let locator = self.file_index.get(canonical.as_str())?;
        let archive = self.archives.get(locator.archive_index)?;
        archive
            .big_file
            .get_archived_file_info(&locator.original_path)
            .cloned()
    }

    /// Resolve the archive filename that currently owns the provided virtual path.
    pub fn resolve_archive_filename(&self, filename: &AsciiString) -> Option<AsciiString> {
        let canonical = member_key(filename.as_str());
        let locator = self.file_index.get(canonical.as_str())?;
        let archive = self.archives.get(locator.archive_index)?;
        Some(archive.name.clone())
    }

    /// Collect files matching the directory/pattern combination.
    pub fn collect_matching_files(
        &self,
        directory: &AsciiString,
        search_name: &AsciiString,
        filename_list: &mut FilenameList,
        _recursive: bool,
    ) {
        let mut dir_prefix = directory
            .as_str()
            .replace('\\', "/")
            .trim_matches('/')
            .to_lowercase();
        if !dir_prefix.is_empty() {
            dir_prefix.push('/');
        }

        let pattern_source = if search_name.is_empty() {
            "*".to_string()
        } else {
            search_name.as_str().to_lowercase()
        };
        // The existing wildcard regex treats a newline as unmatched by '.';
        // retain that behavior for the common extension and all-files queries.
        let suffix = if pattern_source == "*" {
            Some("")
        } else {
            pattern_source
                .strip_prefix("*.")
                .filter(|extension| {
                    !extension.is_empty() && extension.bytes().all(|byte| byte.is_ascii_alphanumeric())
                })
                .map(|_| &pattern_source[1..])
        };
        let pattern = if suffix.is_none() {
            let regex_pattern = pattern_source
                .replace('.', r"\.")
                .replace('*', ".*")
                .replace('?', ".");
            Regex::new(&format!("^{regex_pattern}$")).ok()
        } else {
            None
        };
        let matches = |path: &str| {
            let name = path.rsplit_once('/').map_or(path, |(_, name)| name);
            if let Some(suffix) = suffix {
                name.ends_with(suffix) && !name.contains('\n')
            } else {
                pattern.as_ref().is_none_or(|regex| regex.is_match(name))
            }
        };

        if dir_prefix.is_empty() {
            for (path, locator) in &self.file_index {
                if matches(path) {
                    filename_list.insert(locator.normalized_path.clone());
                }
            }
            return;
        }

        // ArchiveFile::getFileListInDirectory always descends from the selected
        // directory. Sorted paths let us visit just that subtree.
        let paths = self.ordered_paths.get_or_init(|| {
            let mut paths: Vec<_> = self.file_index.keys().cloned().collect();
            paths.sort_unstable();
            paths.into_boxed_slice()
        });
        let first = paths.partition_point(|path| path.as_ref() < dir_prefix.as_str());
        for path in &paths[first..] {
            if !path.starts_with(&dir_prefix) {
                break;
            }
            if matches(path) {
                filename_list.insert(self.file_index[path].normalized_path.clone());
            }
        }
    }

    /// Check if file exists in any BIG file
    pub fn does_file_exist(&self, filename: &str) -> bool {
        self.resolve_locator(filename).is_some()
    }

    /// Open file from any BIG file
    pub fn open_file(
        &mut self,
        filename: &str,
        access: i32,
    ) -> Result<Box<dyn Read + Send>, io::Error> {
        const FILE_READ: i32 = 0x00000001;
        const FILE_WRITE: i32 = 0x00000002;
        const FILE_STREAMING: i32 = 0x00000100;

        if (access & FILE_WRITE) != 0 {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "BIG archive entries are read-only",
            ));
        }
        if (access & FILE_READ) == 0 && access != 0 {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "BIG archive access requires read permission",
            ));
        }

        let streaming = (access & FILE_STREAMING) != 0;

        let prepared = match self.prepare_entry(filename, streaming)? {
            Some(entry) => entry,
            None => {
                return Err(io::Error::new(
                    io::ErrorKind::NotFound,
                    "File not found in any BIG file",
                ));
            }
        };

        if let Some(data) = prepared.data {
            Ok(Box::new(Cursor::new(data)))
        } else if let Some(mut file) = prepared.stream {
            file.seek(SeekFrom::Start(prepared.entry.offset as u64))?;
            Ok(Box::new(file.take(prepared.entry.size as u64)))
        } else {
            Err(io::Error::new(
                io::ErrorKind::Other,
                "Failed to prepare BIG file entry",
            ))
        }
    }

    /// Number of mounted archives.
    pub fn loaded_archive_count(&self) -> usize {
        self.archives.len()
    }

    /// Get list of all loaded BIG files
    pub fn get_loaded_big_files(&self) -> Vec<AsciiString> {
        let mut names: Vec<AsciiString> = self
            .archives
            .iter()
            .map(|entry| entry.name.clone())
            .collect();
        names.sort_by(|a, b| a.as_str().to_lowercase().cmp(&b.as_str().to_lowercase()));
        names
    }

    /// Total number of unique virtual files currently indexed across all archives.
    pub fn total_virtual_files(&self) -> usize {
        self.file_index.len()
    }

    /// Total number of physical files across every loaded archive (duplicates counted per archive).
    pub fn total_physical_files(&self) -> usize {
        self.archives
            .iter()
            .map(|entry| entry.big_file.entries().len())
            .sum()
    }

    /// Snapshot the canonical virtual paths tracked by the archive system.
    pub fn virtual_paths(&self) -> Vec<String> {
        self.file_index.keys().map(|path| path.to_string()).collect()
    }
}
