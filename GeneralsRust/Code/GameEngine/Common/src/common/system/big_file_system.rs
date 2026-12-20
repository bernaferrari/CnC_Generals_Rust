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

use std::any::Any;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{File, OpenOptions};
use std::io::{self, BufRead, Cursor, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use log::{debug, info, warn};
use regex::Regex;

use crate::common::ascii_string::AsciiString;
use crate::common::system::archive_file::{
    ArchiveFileTrait, ArchivedFileInfo, DetailedArchivedDirectoryInfo, FileInfo,
};
use crate::common::system::compression::{
    CompressionEngine, CompressionInterface, CompressionType,
};
use crate::common::system::file::{BaseFile, File as GameFile, FileAccess};
use crate::common::system::file_system::{
    FileInfo as SystemFileInfo, FileSystemBackend, FilenameList,
};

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

/// BIG file format magic bytes
pub const BIG_FILE_IDENTIFIER: &[u8; 4] = b"BIGF";

/// BIG file header structure
#[derive(Debug, Clone)]
pub struct BigFileHeader {
    pub magic: [u8; 4],
    pub archive_size: u32,
    pub file_count: u32,
    pub first_file_offset: u32,
}

/// BIG file entry structure
#[derive(Debug, Clone)]
pub struct BigFileEntry {
    pub offset: u32,
    pub size: u32,
    pub filename: String,
    pub is_compressed: bool,
    pub compression_type: CompressionType,
}

enum BigFileReader {
    Disk(File),
    Memory(Cursor<Arc<[u8]>>),
}

impl BigFileReader {
    fn try_clone(&self) -> io::Result<Self> {
        match self {
            Self::Disk(file) => file.try_clone().map(Self::Disk),
            Self::Memory(cursor) => Ok(Self::Memory(cursor.clone())),
        }
    }

    /// Positional read that never mutates the underlying Unix open-file offset,
    /// so cloned handles remain 100% race-free across concurrent world threads.
    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        match self {
            Self::Disk(file) => read_positional_exact(file, offset, buf),
            Self::Memory(cursor) => {
                let bytes = cursor.get_ref().as_ref();
                let start = usize::try_from(offset)
                    .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "BIG offset overflow"))?;
                let end = start
                    .checked_add(buf.len())
                    .ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "BIG read overflow"))?;
                let slice = bytes
                    .get(start..end)
                    .ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "BIG memory EOF"))?;
                buf.copy_from_slice(slice);
                Ok(())
            }
        }
    }
}

impl Read for BigFileReader {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Disk(file) => file.read(buffer),
            Self::Memory(cursor) => cursor.read(buffer),
        }
    }
}

impl Seek for BigFileReader {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        match self {
            Self::Disk(file) => file.seek(position),
            Self::Memory(cursor) => cursor.seek(position),
        }
    }
}

/// BIG file implementation
pub struct BigFile {
    name: AsciiString,
    path: AsciiString,
    file: Option<BigFileReader>,
    header: Option<BigFileHeader>,
    entries: Vec<BigFileEntry>,
    root_directory: DetailedArchivedDirectoryInfo,
    search_priority: i32,
    compression_engine: CompressionEngine,
}

impl Default for BigFile {
    fn default() -> Self {
        Self::new()
    }
}

/// Read `buf` completely at absolute `offset` without using or mutating the
/// shared file offset. Cloned `File` handles share one open file description
/// on Unix, so seek-based concurrent reads race on the offset; positional
/// reads never touch it and are race-free on any number of cloned handles.
#[cfg(unix)]
fn read_positional_exact(file: &File, offset: u64, buf: &mut [u8]) -> io::Result<()> {
    use std::os::unix::fs::FileExt;
    let mut filled = 0usize;
    while filled < buf.len() {
        let count = file.read_at(&mut buf[filled..], offset + filled as u64)?;
        if count == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "BIG entry read reached end of archive",
            ));
        }
        filled += count;
    }
    Ok(())
}

#[cfg(windows)]
fn read_positional_exact(file: &File, offset: u64, buf: &mut [u8]) -> io::Result<()> {
    use std::os::windows::fs::FileExt;
    let mut filled = 0usize;
    while filled < buf.len() {
        let count = file.seek_read(&mut buf[filled..], offset + filled as u64)?;
        if count == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "BIG entry read reached end of archive",
            ));
        }
        filled += count;
    }
    Ok(())
}
#[cfg(not(any(unix, windows)))]
fn read_positional_exact(_file: &File, _offset: u64, _buf: &mut [u8]) -> io::Result<()> {
    // Positional reads serve the concurrent snapshot path, which the wasm32
    // serial boot never uses; memory-backed archives never reach this branch.
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "positional archive reads are unsupported on this target",
    ))
}


/// Extract one archive entry through positional reads only, then decompress
/// exactly as the seek-based extraction does, including the legacy fallback
/// that returns the raw bytes when decompression fails.
fn extract_entry_positional(
    reader: &BigFileReader,
    entry: &BigFileEntry,
    compression_engine: &CompressionEngine,
) -> Result<Vec<u8>, io::Error> {
    let mut data = vec![0u8; entry.size as usize];
    match reader {
        BigFileReader::Disk(file) => {
            read_positional_exact(file, entry.offset as u64, &mut data)?;
        }
        BigFileReader::Memory(cursor) => {
            let bytes = cursor.get_ref();
            let start = entry.offset as usize;
            let end = start + entry.size as usize;
            if end > bytes.len() {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "BIG entry exceeds archive length",
                ));
            }
            data.copy_from_slice(&bytes[start..end]);
        }
    }
    if entry.is_compressed && entry.compression_type != CompressionType::None {
        match compression_engine.decompress(&data, entry.compression_type, None) {
            Ok(decompressed) => Ok(decompressed),
            Err(e) => {
                warn!("Failed to decompress {}: {}", entry.filename, e);
                Ok(data)
            }
        }
    } else {
        Ok(data)
    }
}

impl BigFile {
    /// Create a new BIG file instance
    pub fn new() -> Self {
        Self {
            name: AsciiString::new(),
            path: AsciiString::new(),
            file: None,
            header: None,
            entries: Vec::new(),
            root_directory: DetailedArchivedDirectoryInfo::default(),
            search_priority: 0,
            compression_engine: CompressionEngine::new(),
        }
    }

    /// Return an iterator over the raw file entries contained in this BIG archive.
    pub fn entries(&self) -> &[BigFileEntry] {
        &self.entries
    }

    /// Return the archived metadata for the provided filename, if present.
    pub fn archived_file_info(&self, filename: &AsciiString) -> Option<ArchivedFileInfo> {
        let mut path = filename.clone();
        path.to_lower();

        let mut dir_info = &self.root_directory;
        let parts: Vec<AsciiString> = path
            .as_str()
            .split(['/', '\\'])
            .filter(|s| !s.is_empty())
            .map(AsciiString::from)
            .collect();

        if parts.is_empty() {
            return None;
        }

        for (idx, segment) in parts.iter().enumerate() {
            if idx == parts.len() - 1 {
                return dir_info.files.get(segment).cloned();
            }

            if let Some(next) = dir_info.directories.get(segment) {
                dir_info = next;
            } else {
                return None;
            }
        }

        None
    }

    /// Sort internal entry list using case-insensitive ordering for deterministic iteration.
    pub fn sort_entries(&mut self) {
        self.entries
            .sort_by(|a, b| a.filename.to_lowercase().cmp(&b.filename.to_lowercase()));
        self.build_directory_tree();
    }

    /// Clone the underlying disk handle. Memory archives have no OS handle.
    pub fn clone_underlying_file(&self) -> io::Result<File> {
        match &self.file {
            Some(BigFileReader::Disk(file)) => file.try_clone(),
            Some(BigFileReader::Memory(_)) => Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "BIG file is backed by memory",
            )),
            None => Err(io::Error::new(
                io::ErrorKind::NotConnected,
                "BIG file not open",
            )),
        }
    }

    fn clone_reader(&self) -> io::Result<BigFileReader> {
        self.file
            .as_ref()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotConnected, "BIG file not open"))?
            .try_clone()
    }

    /// Open and parse a BIG file.
    pub fn open<P: AsRef<Path>>(&mut self, filename: P) -> io::Result<()> {
        let path = filename.as_ref();
        let file = OpenOptions::new().read(true).open(path)?;
        self.open_reader(path, BigFileReader::Disk(file))
    }

    fn open_reader(&mut self, path: &Path, mut file: BigFileReader) -> io::Result<()> {
        let mut parsed = Self::new();
        parsed.search_priority = self.search_priority;
        parsed.path = AsciiString::from(path.to_string_lossy().as_ref());
        parsed.name = AsciiString::from(
            path.file_name().unwrap_or_default().to_string_lossy().as_ref(),
        );

        let header = parsed.parse_header(&mut file)?;
        parsed.parse_entries(&mut file, &header)?;
        if let BigFileReader::Memory(cursor) = &file {
            let length = cursor.get_ref().len() as u64;
            if parsed.entries.iter().any(|entry| {
                u64::from(entry.offset) + u64::from(entry.size) > length
            }) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "BIG entry exceeds archive length",
                ));
            }
        }
        parsed.header = Some(header);
        parsed.build_directory_tree();
        parsed.file = Some(file);
        debug!(
            "BigFile::open - opened BIG file {} with {} files",
            parsed.name.as_str(),
            parsed.entries.len(),
        );
        *self = parsed;
        Ok(())
    }

    /// Parse BIG file header
    fn parse_header(&mut self, file: &mut BigFileReader) -> Result<BigFileHeader, io::Error> {
        // Read magic bytes
        let mut magic = [0u8; 4];
        file.read_exact(&mut magic)?;

        // Verify magic
        if magic != *BIG_FILE_IDENTIFIER {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("Invalid BIG file magic: {:?}", magic),
            ));
        }

        // Read archive size (little endian)
        let mut size_bytes = [0u8; 4];
        file.read_exact(&mut size_bytes)?;
        let archive_size = u32::from_le_bytes(size_bytes);

        // Read file count (big endian)
        let mut count_bytes = [0u8; 4];
        file.read_exact(&mut count_bytes)?;
        let file_count = u32::from_be_bytes(count_bytes);

        // Read first file offset (big endian)
        let mut offset_bytes = [0u8; 4];
        file.read_exact(&mut offset_bytes)?;
        let first_file_offset = u32::from_be_bytes(offset_bytes);

        debug!(
            "BigFile::parse_header - archive size: {}, file count: {}, first offset: {}",
            archive_size, file_count, first_file_offset
        );

        Ok(BigFileHeader {
            magic,
            archive_size,
            file_count,
            first_file_offset,
        })
    }

    /// Parse file entries from BIG file directory
    fn parse_entries(&mut self, file: &mut BigFileReader, header: &BigFileHeader) -> Result<(), io::Error> {
        // Seek to directory start (after header)
        file.seek(SeekFrom::Start(0x10))?;
        // The directory is read field by field (and filenames byte by byte):
        // buffer it so each archive costs a few reads instead of one syscall
        // per byte. Later reads always seek explicitly.
        let mut file = io::BufReader::with_capacity(1 << 16, &mut *file);

        self.entries.clear();
        let mut filename_bytes = Vec::new();

        for i in 0..header.file_count {
            // Read file offset (big endian)
            let mut offset_bytes = [0u8; 4];
            file.read_exact(&mut offset_bytes)?;
            let file_offset = u32::from_be_bytes(offset_bytes);

            // Read file size (big endian)
            let mut size_bytes = [0u8; 4];
            file.read_exact(&mut size_bytes)?;
            let file_size = u32::from_be_bytes(size_bytes);

            // Read a complete null-terminated filename and reuse the buffer.
            filename_bytes.clear();
            file.read_until(0, &mut filename_bytes)?;
            if filename_bytes.pop() != Some(0) {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "unterminated BIG directory filename",
                ));
            }
            let filename = String::from_utf8_lossy(&filename_bytes).into_owned();
            let is_compressed = self.detect_compression(&filename);
            let compression_type = if is_compressed {
                self.detect_compression_type(&filename)
            } else {
                CompressionType::None
            };

            debug!(
                "BigFile::parse_entries - file {}: {} (offset: {}, size: {})",
                i, filename, file_offset, file_size
            );

            let entry = BigFileEntry {
                offset: file_offset,
                size: file_size,
                filename,
                is_compressed,
                compression_type,
            };
            self.entries.push(entry);
        }

        Ok(())
    }

    /// Build internal directory tree for fast lookups
    fn build_directory_tree(&mut self) {
        self.root_directory.clear();

        for entry in &self.entries {
            let (directory, name) = entry
                .filename
                .rsplit_once(['/', '\\'])
                .unwrap_or(("", entry.filename.as_str()));
            let mut dir_info = &mut self.root_directory;
            let directory = directory.to_lowercase();
            for component in directory.split(['/', '\\']).filter(|part| !part.is_empty()) {
                let key = AsciiString::from(component);
                dir_info = dir_info.directories.entry(key.clone()).or_insert_with(|| {
                    DetailedArchivedDirectoryInfo {
                        directory_name: key,
                        ..Default::default()
                    }
                });
            }

            let filename = AsciiString::from(name.to_lowercase().as_str());
            dir_info.files.insert(
                filename.clone(),
                ArchivedFileInfo {
                    filename,
                    offset: entry.offset as u64,
                    size: entry.size as u64,
                    compressed_size: None,
                    is_compressed: entry.is_compressed,
                },
            );
        }
    }

    /// Detect if a file is compressed.
    ///
    /// Generals BIG entries do not expose a per-entry compression flag in the table of contents.
    /// Older parity code guessed compression from extensions, which caused valid raw assets
    /// (DDS/TGA/WAV/MP3) to be incorrectly decompressed and corrupted at load time.
    ///
    /// Keep archive entries uncompressed by default and let higher-level format parsers consume
    /// the raw payload exactly as stored in the BIG.
    fn detect_compression(&self, _filename: &str) -> bool {
        false
    }

    /// Detect compression type for a file entry.
    fn detect_compression_type(&self, _filename: &str) -> CompressionType {
        CompressionType::None
    }

    /// Extract file data from BIG archive
    pub fn extract_file_data(&mut self, entry: &BigFileEntry) -> Result<Vec<u8>, io::Error> {
        if let Some(ref mut file) = self.file {
            // Seek to file data
            file.seek(SeekFrom::Start(entry.offset as u64))?;

            // Read file data
            let mut data = vec![0u8; entry.size as usize];
            file.read_exact(&mut data)?;

            // Decompress if necessary
            if entry.is_compressed && entry.compression_type != CompressionType::None {
                match self
                    .compression_engine
                    .decompress(&data, entry.compression_type, None)
                {
                    Ok(decompressed) => Ok(decompressed),
                    Err(e) => {
                        warn!("Failed to decompress {}: {}", entry.filename, e);
                        // Return raw data if decompression fails
                        Ok(data)
                    }
                }
            } else {
                Ok(data)
            }
        } else {
            Err(io::Error::new(
                io::ErrorKind::NotConnected,
                "BIG file not open",
            ))
        }
    }

    /// Extract one entry through positional reads only. Unlike the seek-based
    /// extraction, concurrent calls never race: cloned disk handles share one
    /// open file description, and positional reads never touch its offset.
    /// The returned bytes and the decompression failure fallback are exactly
    /// the ones the seek-based extraction produces.
    pub fn extract_file_data_positional(&self, entry: &BigFileEntry) -> Result<Vec<u8>, io::Error> {
        let reader = self
            .file
            .as_ref()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotConnected, "BIG file not open"))?;
        extract_entry_positional(reader, entry, &self.compression_engine)
    }

    /// Find file entry by filename
    fn find_entry(&self, filename: &str) -> Option<&BigFileEntry> {
        let search_name = member_key(filename);
        self.entries
            .iter()
            .find(|entry| member_key(&entry.filename) == search_name)
    }

    /// Get archived file info for a specific file
    pub fn get_archived_file_info(&self, filename: &AsciiString) -> Option<&ArchivedFileInfo> {
        let mut path = filename.clone();
        path.to_lower();

        let mut dir_info = &self.root_directory;

        // Parse path to navigate to the file
        let path_parts: Vec<AsciiString> = path
            .as_str()
            .split(['/', '\\'])
            .filter(|s| !s.is_empty())
            .map(|s| AsciiString::from(s))
            .collect();

        if path_parts.is_empty() {
            return None;
        }

        // Navigate through directories
        for (i, token) in path_parts.iter().enumerate() {
            if i == path_parts.len() - 1 {
                // This is the filename, look it up
                return dir_info.files.get(token);
            }

            // Check if token has a dot (might be a filename)
            if token.contains(".") && !path_parts[i..].iter().any(|t| !t.contains(".")) {
                // This looks like a filename
                return dir_info.files.get(token);
            }

            // Navigate to subdirectory
            if let Some(sub_dir) = dir_info.directories.get(token) {
                dir_info = sub_dir;
            } else {
                return None;
            }
        }

        None
    }
}

/// Read-only file implementation backed by data extracted from a BIG archive.
enum BigArchiveSource {
    Memory(Cursor<Vec<u8>>),
    Stream {
        file: BigFileReader,
        offset: u64,
        size: u64,
        position: u64,
    },
}

struct BigArchiveFile {
    base: BaseFile,
    source: BigArchiveSource,
}

impl BigArchiveFile {
    fn from_data(name: &str, data: Vec<u8>) -> io::Result<Self> {
        let mut base = BaseFile::new();
        base.open_base(name, FileAccess::READ)?;
        Ok(Self {
            base,
            source: BigArchiveSource::Memory(Cursor::new(data)),
        })
    }

    fn from_stream(name: &str, file: BigFileReader, offset: u64, size: u64) -> io::Result<Self> {
        let mut base = BaseFile::new();
        base.open_base(name, FileAccess::READ)?;
        Ok(Self {
            base,
            source: BigArchiveSource::Stream {
                file,
                offset,
                size,
                position: 0,
            },
        })
    }

    fn ensure_memory(&mut self) -> io::Result<()> {
        if matches!(self.source, BigArchiveSource::Memory(_)) {
            return Ok(());
        }

        if let BigArchiveSource::Stream {
            file,
            offset,
            size,
            position,
        } = std::mem::replace(
            &mut self.source,
            BigArchiveSource::Memory(Cursor::new(Vec::new())),
        ) {
            let mut data = vec![0u8; size as usize];
            file.read_exact_at(offset, &mut data)?;
            let mut cursor = Cursor::new(data);
            cursor.set_position(position.min(size) as u64);
            self.source = BigArchiveSource::Memory(cursor);
        }

        Ok(())
    }

    fn with_cursor_mut<F, R>(&mut self, f: F) -> io::Result<R>
    where
        F: FnOnce(&mut Cursor<Vec<u8>>) -> io::Result<R>,
    {
        self.ensure_memory()?;
        if let BigArchiveSource::Memory(cursor) = &mut self.source {
            f(cursor)
        } else {
            unreachable!("BigArchiveFile source must be memory after ensure_memory")
        }
    }
}

impl GameFile for BigArchiveFile {
    fn open(&mut self, _filename: &str, _access: FileAccess) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "BigArchiveFile instances are immutable",
        ))
    }

    fn close(&mut self) {
        match &mut self.source {
            BigArchiveSource::Memory(cursor) => cursor.set_position(0),
            BigArchiveSource::Stream { position, .. } => *position = 0,
        }
        self.base.close_base();
    }

    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        match &mut self.source {
            BigArchiveSource::Memory(cursor) => cursor.read(buffer),
            BigArchiveSource::Stream {
                file,
                offset,
                size,
                position,
            } => {
                if *position >= *size {
                    return Ok(0);
                }

                let max_len = std::cmp::min(buffer.len() as u64, *size - *position) as usize;
                file.read_exact_at(*offset + *position, &mut buffer[..max_len])?;
                *position += max_len as u64;
                Ok(max_len)
            }
        }
    }

    fn write(&mut self, _buffer: &[u8]) -> io::Result<usize> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "Archive files are read-only",
        ))
    }

    fn seek(&mut self, pos: i32, mode: crate::common::system::file::SeekMode) -> io::Result<i32> {
        match &mut self.source {
            BigArchiveSource::Memory(cursor) => {
                let target = match mode {
                    crate::common::system::file::SeekMode::Start => {
                        SeekFrom::Start(pos.max(0) as u64)
                    }
                    crate::common::system::file::SeekMode::Current => SeekFrom::Current(pos as i64),
                    crate::common::system::file::SeekMode::End => SeekFrom::End(pos as i64),
                };
                let new_pos = cursor.seek(target)?;
                Ok(new_pos as i32)
            }
            BigArchiveSource::Stream { size, position, .. } => {
                let new_pos = match mode {
                    crate::common::system::file::SeekMode::Start => pos.max(0) as u64,
                    crate::common::system::file::SeekMode::Current => {
                        let current = (*position as i64).saturating_add(pos as i64);
                        if current < 0 { 0 } else { current as u64 }
                    }
                    crate::common::system::file::SeekMode::End => {
                        let end = (*size as i64).saturating_add(pos as i64);
                        if end < 0 { 0 } else { end as u64 }
                    }
                };
                *position = new_pos.min(*size);
                Ok(*position as i32)
            }
        }
    }

    fn next_line(&mut self, buf: Option<&mut Vec<u8>>, buf_size: Option<usize>) {
        if self.ensure_memory().is_err() {
            if let Some(buffer) = buf {
                buffer.clear();
            }
            return;
        }

        if self
            .with_cursor_mut(|cursor| {
                let data = cursor.get_ref();
                let position = cursor.position() as usize;

                if position >= data.len() {
                    if let Some(buffer) = buf {
                        buffer.clear();
                    }
                    return Ok(());
                }

                let mut end = position;
                while end < data.len() && data[end] != b'\n' {
                    end += 1;
                }

                if let Some(buffer) = buf {
                    buffer.clear();
                    let mut slice = &data[position..end];
                    if let Some(last) = slice.last() {
                        if *last == b'\r' {
                            slice = &slice[..slice.len() - 1];
                        }
                    }
                    let max_len = buf_size.unwrap_or(slice.len());
                    buffer.extend_from_slice(&slice[..slice.len().min(max_len)]);
                }

                let new_pos = if end < data.len() { end + 1 } else { end };
                cursor.set_position(new_pos as u64);
                Ok(())
            })
            .is_err()
        {}
    }

    fn scan_int(&mut self) -> io::Result<i32> {
        self.with_cursor_mut(|cursor| {
            let (value, new_pos) = {
                let data = cursor.get_ref();
                let mut idx = cursor.position() as usize;
                while idx < data.len() {
                    let ch = data[idx] as char;
                    if ch.is_ascii_digit() || ch == '-' {
                        break;
                    }
                    idx += 1;
                }

                if idx >= data.len() {
                    return Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "EOF while scanning int",
                    ));
                }

                let start = idx;
                idx += 1;
                while idx < data.len() && (data[idx] as char).is_ascii_digit() {
                    idx += 1;
                }

                let slice = &data[start..idx];
                let number = std::str::from_utf8(slice)
                    .map_err(|_| {
                        io::Error::new(
                            io::ErrorKind::InvalidData,
                            "Invalid UTF-8 while parsing int",
                        )
                    })?
                    .parse::<i32>()
                    .map_err(|_| {
                        io::Error::new(io::ErrorKind::InvalidData, "Invalid integer format")
                    })?;

                (number, idx as u64)
            };

            cursor.set_position(new_pos);
            Ok(value)
        })
    }

    fn scan_real(&mut self) -> io::Result<f32> {
        self.with_cursor_mut(|cursor| {
            let (value, new_pos) = {
                let data = cursor.get_ref();
                let mut idx = cursor.position() as usize;
                while idx < data.len() {
                    let ch = data[idx] as char;
                    if ch.is_ascii_digit() || ch == '-' || ch == '.' {
                        break;
                    }
                    idx += 1;
                }

                if idx >= data.len() {
                    return Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "EOF while scanning real",
                    ));
                }

                let start = idx;
                idx += 1;
                while idx < data.len() {
                    let ch = data[idx] as char;
                    if !ch.is_ascii_digit() && ch != '.' {
                        break;
                    }
                    idx += 1;
                }

                let slice = &data[start..idx];
                let number = std::str::from_utf8(slice)
                    .map_err(|_| {
                        io::Error::new(
                            io::ErrorKind::InvalidData,
                            "Invalid UTF-8 while parsing real",
                        )
                    })?
                    .parse::<f32>()
                    .map_err(|_| {
                        io::Error::new(io::ErrorKind::InvalidData, "Invalid real format")
                    })?;

                (number, idx as u64)
            };

            cursor.set_position(new_pos);
            Ok(value)
        })
    }

    fn scan_string(&mut self) -> io::Result<AsciiString> {
        self.with_cursor_mut(|cursor| {
            let (value, new_pos) = {
                let data = cursor.get_ref();
                let mut idx = cursor.position() as usize;

                while idx < data.len() && data[idx].is_ascii_whitespace() {
                    idx += 1;
                }

                if idx >= data.len() {
                    return Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "EOF while scanning string",
                    ));
                }

                let start = idx;
                idx += 1;
                while idx < data.len() && !data[idx].is_ascii_whitespace() {
                    idx += 1;
                }

                let slice = &data[start..idx];
                let string = AsciiString::from(std::str::from_utf8(slice).map_err(|_| {
                    io::Error::new(io::ErrorKind::InvalidData, "Invalid UTF-8 in string")
                })?);

                (string, idx as u64)
            };

            cursor.set_position(new_pos);
            Ok(value)
        })
    }

    fn print(&mut self, _text: &str) -> io::Result<bool> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "Archive files are read-only",
        ))
    }

    fn size(&self) -> i32 {
        match &self.source {
            BigArchiveSource::Memory(cursor) => cursor.get_ref().len() as i32,
            BigArchiveSource::Stream { size, .. } => *size as i32,
        }
    }

    fn position(&self) -> i32 {
        match &self.source {
            BigArchiveSource::Memory(cursor) => cursor.position() as i32,
            BigArchiveSource::Stream { position, .. } => *position as i32,
        }
    }

    fn eof(&self) -> bool {
        match &self.source {
            BigArchiveSource::Memory(cursor) => {
                cursor.position() as usize >= cursor.get_ref().len()
            }
            BigArchiveSource::Stream { position, size, .. } => position >= size,
        }
    }

    fn get_name(&self) -> &str {
        self.base.get_name()
    }

    fn set_name(&mut self, name: &str) {
        self.base.set_name(name);
    }

    fn get_access(&self) -> FileAccess {
        self.base.get_access()
    }

    fn read_entire_and_close(&mut self) -> Result<Vec<u8>, io::Error> {
        let data = self.with_cursor_mut(|cursor| {
            cursor.set_position(0);
            let mut buffer = Vec::new();
            cursor.read_to_end(&mut buffer)?;
            Ok(buffer)
        })?;
        self.close();
        Ok(data)
    }
}

impl Read for BigArchiveFile {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        GameFile::read(self, buf)
    }
}

impl ArchiveFileTrait for BigFile {
    fn get_file_info(
        &self,
        filename: &AsciiString,
        file_info: &mut FileInfo,
    ) -> Result<bool, io::Error> {
        if let Some(archived_info) = self.get_archived_file_info(filename) {
            file_info.size = archived_info.size;
            file_info.modified_time = 0; // BIG files don't store modification time
            file_info.is_directory = false;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    fn open_file(
        &mut self,
        filename: &str,
        _access: i32,
    ) -> Result<Box<dyn Read + Send>, io::Error> {
        let entry = self
            .find_entry(filename)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "File entry not found"))?
            .clone();

        if entry.is_compressed && entry.compression_type != CompressionType::None {
            let data = self.extract_file_data(&entry)?;
            let archive_file = BigArchiveFile::from_data(filename, data)?;
            Ok(Box::new(archive_file))
        } else {
            let file_handle = self.clone_reader()?;
            let archive_file = BigArchiveFile::from_stream(
                filename,
                file_handle,
                entry.offset as u64,
                entry.size as u64,
            )?;
            Ok(Box::new(archive_file))
        }
    }

    fn close_all_files(&mut self) {
        // In this implementation, files are read into memory, so no cleanup needed
    }

    fn get_name(&self) -> AsciiString {
        self.name.clone()
    }

    fn get_path(&self) -> AsciiString {
        self.path.clone()
    }

    fn set_search_priority(&mut self, new_priority: i32) {
        self.search_priority = new_priority;
    }

    fn close(&mut self) {
        if let Some(_) = self.file.take() {
            // File will be automatically closed when dropped
        }
        self.entries.clear();
        self.root_directory.clear();
        self.header = None;
    }
}

impl Drop for BigFile {
    fn drop(&mut self) {
        self.close();
    }
}

/// Entry metadata maintained for each loaded BIG archive.
struct ArchiveEntry {
    name: AsciiString,
    path: PathBuf,
    big_file: BigFile,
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

struct PreparedEntry {
    entry: BigFileEntry,
    _normalized_path: AsciiString,
    _original_path: AsciiString,
    data: Option<Vec<u8>>,
    stream: Option<BigFileReader>,
}

/// BIG File System for managing multiple BIG files
pub struct BigFileSystem {
    archives: Vec<ArchiveEntry>,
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

    pub(super) fn load_startup_big_files(&mut self, paths: &[PathBuf]) {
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

    fn prepare_entry(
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
    pub(super) fn mount_user_mod(&mut self, path: &Path) -> io::Result<()> {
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

/// Immutable concurrent read view over the mounted BIG archive set. Captured
/// by [`BigFileSystem::read_snapshot`]; validated against late mounts through
/// the generation counter. Precedence replication is exact: the index is
/// copied from the same precedence-resolved file index the serial path
/// consults, not rebuilt with parallel rules.
pub struct BigArchiveReadSnapshot {
    generation: u64,
    readers: Vec<Option<BigFileReader>>,
    index: HashMap<Arc<str>, (usize, BigFileEntry)>,
    compression_engine: CompressionEngine,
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
    search_paths: Vec<PathBuf>,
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

    pub(super) fn mount_user_mod(&mut self, path: &Path) -> io::Result<()> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::Write;

    #[test]
    fn archive_member_belongs_to_the_named_receiving_mount() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("retail.big");
        create_test_big_file(path.to_str().unwrap()).unwrap();
        let bytes: Arc<[u8]> = std::fs::read(&path).unwrap().into();
        let mut receiving = BigArchiveBackend::new();
        let peer = BigArchiveBackend::new();
        receiving
            .mount_archive_bytes("archives/Retail.big", bytes)
            .unwrap();
        assert!(receiving.archive_contains("retail.big", "TEST.TXT"));
        assert!(!receiving.archive_contains("other.big", "test.txt"));
        assert!(!receiving.archive_contains("retail.big", "absent.txt"));
        assert!(!peer.archive_contains("retail.big", "test.txt"));
    }

    #[cfg(unix)]
    #[test]
    fn big_backend_search_paths_dedup_canonical_aliases_first_spelling() {
        use std::os::unix::fs::symlink;

        let fixture = tempfile::tempdir().unwrap();
        let real = fixture.path().join("RealInstall");
        fs::create_dir(&real).unwrap();
        let alias = fixture.path().join("AliasInstall");
        symlink(&real, &alias).unwrap();

        for (first, second) in [(real.clone(), alias.clone()), (alias.clone(), real.clone())] {
            let mut backend = BigArchiveBackend::new();
            backend.add_search_path(&first);
            backend.add_search_path(&second);
            assert_eq!(backend.search_paths, vec![first]);
        }
    }

    #[test]
    fn memory_big_mount_supports_streams_and_rejects_invalid_replacement() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("retail.big");
        create_test_big_file(path.to_str().unwrap()).unwrap();
        let bytes: Arc<[u8]> = std::fs::read(&path).unwrap().into();

        let mut disk = BigFileSystem::new();
        disk.open_archive_file(&path).unwrap();
        let mut expected = Vec::new();
        disk.open_file("test.txt", 1).unwrap().read_to_end(&mut expected).unwrap();

        let mut owner = BigFileSystem::new();
        let peer = BigFileSystem::new();
        owner.mount_archive_bytes("retail.big", bytes.clone()).unwrap();
        assert!(!peer.does_file_exist("test.txt"));
        let mut streaming = owner.open_file("TEST.TXT", 0x101).unwrap();

        assert!(
            owner.mount_archive_bytes("RETAIL.BIG", bytes[..bytes.len() - 1].into()).is_err()
        );
        assert_eq!(owner.loaded_archive_count(), 1);
        let mut actual = Vec::new();
        owner.open_file("test.txt", 1).unwrap().read_to_end(&mut actual).unwrap();
        assert_eq!(actual, expected);

        owner.close_all_archive_files();
        actual.clear();
        streaming.read_to_end(&mut actual).unwrap();
        assert_eq!(actual, expected);
    }

    fn create_test_big_file(path: &str) -> Result<(), io::Error> {
        let mut file = fs::File::create(path)?;

        // Write BIG file header
        file.write_all(BIG_FILE_IDENTIFIER)?; // Magic
        file.write_all(&100u32.to_le_bytes())?; // Archive size
        file.write_all(&1u32.to_be_bytes())?; // File count
        file.write_all(&50u32.to_be_bytes())?; // First file offset

        // Write file entry
        file.write_all(&50u32.to_be_bytes())?; // File offset
        file.write_all(&11u32.to_be_bytes())?; // File size
        file.write_all(b"test.txt\0")?; // Filename

        // Pad to offset 50
        let current_pos = file.seek(SeekFrom::Current(0))? as usize;
        let padding = 50 - current_pos;
        file.write_all(&vec![0u8; padding])?;

        // Write file content
        file.write_all(b"Hello World")?;

        Ok(())
    }

    #[test]
    fn test_big_file_header_parsing() {
        let test_file = "test_header.big";
        create_test_big_file(test_file).unwrap();

        let mut big_file = BigFile::new();
        assert!(big_file.open(test_file).is_ok());

        assert!(big_file.header.is_some());
        let header = big_file.header.as_ref().unwrap();
        assert_eq!(header.magic, *BIG_FILE_IDENTIFIER);
        assert_eq!(header.file_count, 1);

        // Cleanup
        let _ = fs::remove_file(test_file);
    }

    #[test]
    fn test_big_file_extraction() {
        let test_file = "test_extract.big";
        create_test_big_file(test_file).unwrap();

        let mut big_file = BigFile::new();
        big_file.open(test_file).unwrap();

        let mut reader = big_file.open_file("test.txt", 0).unwrap();
        let mut content = String::new();
        reader.read_to_string(&mut content).unwrap();

        assert_eq!(content, "Hello World");

        // Cleanup
        let _ = fs::remove_file(test_file);
    }

    #[test]
    fn test_big_file_system() {
        let test_file = "test_system.big";
        create_test_big_file(test_file).unwrap();

        let mut big_system = BigFileSystem::new();
        big_system.open_archive_file(test_file).unwrap();

        assert!(big_system.does_file_exist("test.txt"));
        assert!(!big_system.does_file_exist("nonexistent.txt"));

        let loaded_files = big_system.get_loaded_big_files();
        assert_eq!(loaded_files.len(), 1);

        // Cleanup
        let _ = fs::remove_file(test_file);
    }

    #[test]
    fn wildcard_matching_covers_common_patterns() {
        assert!(super::wildcard_match("music.big", "music.big"));
        assert!(super::wildcard_match("music.big", "*.big"));
        assert!(super::wildcard_match("music.big", "m?sic.*"));
        assert!(super::wildcard_match("data/audio/mix.big", "data/*/*.big"));
        assert!(!super::wildcard_match("music.big", "*.mix"));
        assert!(!super::wildcard_match("voice.big", "music.*"));
    }

    #[test]
    fn directory_masks_respect_exact_matches() {
        use tempfile::tempdir;

        let dir = tempdir().unwrap();
        let music_path = dir.path().join("Music.big");
        let support_path = dir.path().join("Support.big");
        create_test_big_file(music_path.to_str().unwrap()).unwrap();
        create_test_big_file(support_path.to_str().unwrap()).unwrap();

        let mut system = BigFileSystem::new();
        system
            .load_big_files_from_directory(dir.path().to_str().unwrap(), "Music.big", false)
            .unwrap();

        assert!(system.does_file_exist("test.txt"));
        assert_eq!(system.get_loaded_big_files().len(), 1);

        let mut system_case = BigFileSystem::new();
        system_case
            .load_big_files_from_directory(dir.path().to_str().unwrap(), "support.BIG", false)
            .unwrap();
        assert_eq!(system_case.get_loaded_big_files().len(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn directory_mount_keeps_linked_files_and_nested_install_dirs() {
        use std::os::unix::fs::symlink;

        let install = tempfile::tempdir().unwrap();
        let archive_dir = tempfile::tempdir().unwrap();
        let linked_archive = archive_dir.path().join("Content.big");
        create_test_big_file(linked_archive.to_str().unwrap()).unwrap();
        symlink(&linked_archive, install.path().join("Linked.big")).unwrap();
        symlink(archive_dir.path(), install.path().join("Data")).unwrap();
        symlink(archive_dir.path().join("missing"), install.path().join("Broken.big")).unwrap();

        let mut system = BigFileSystem::new();
        assert!(system
            .load_big_files_from_directory(install.path().to_str().unwrap(), "*.big", false)
            .unwrap());
        let loaded = system.get_loaded_big_files();
        assert_eq!(loaded.len(), 2);
        assert!(loaded.iter().any(|path| path.as_str().ends_with("/Linked.big")));
        assert!(loaded.iter().any(|path| path.as_str().ends_with("/Data/Content.big")));
    }

    #[cfg(unix)]
    #[test]
    fn startup_scan_roots_dedup_canonical_aliases_preserving_first_spelling() {
        use std::os::unix::fs::symlink;

        let fixture = tempfile::tempdir().unwrap();
        let real = fixture.path().join("RealInstall");
        fs::create_dir(&real).unwrap();
        create_test_big_file(real.join("Root.big").to_str().unwrap()).unwrap();
        let alias = fixture.path().join("AliasInstall");
        symlink(&real, &alias).unwrap();

        for (first, second) in [(real.clone(), alias.clone()), (alias.clone(), real.clone())] {
            let mut system = BigFileSystem::new();
            system.load_startup_big_files(&[first.clone(), second]);
            assert_eq!(system.archives.len(), 1);
            assert!(system.archives[0].path.starts_with(&first));
        }
    }

    #[cfg(unix)]
    #[test]
    fn startup_directory_reuse_preserves_mount_order_aliases_and_later_mods() {
        use std::os::unix::fs::symlink;

        let install = tempfile::tempdir().unwrap();
        let root = install.path();
        let data = root.join("Data");
        let nested = data.join("Nested");
        fs::create_dir_all(&nested).unwrap();
        let nested_big = nested.join("Content.BIG");
        create_test_big_file(nested_big.to_str().unwrap()).unwrap();
        let mut nested_file = fs::OpenOptions::new()
            .write(true)
            .open(&nested_big)
            .unwrap();
        nested_file.seek(SeekFrom::Start(50)).unwrap();
        nested_file.write_all(b"Nested Data").unwrap();
        drop(nested_file);
        create_test_big_file(root.join("a-root.big").to_str().unwrap()).unwrap();
        create_test_big_file(root.join("ignored.mix").to_str().unwrap()).unwrap();
        fs::write(nested.join("invalid.big"), b"invalid archive").unwrap();
        symlink(&nested_big, root.join("Linked.big")).unwrap();
        symlink(&data, root.join("LinkedData")).unwrap();
        symlink(root.join("missing"), root.join("Broken.big")).unwrap();

        // An invalid path at the parent can claim the same normalized spelling
        // as a valid descendant during its first enumeration. The explicit
        // descendant root must still get its own subsequent mount attempt.
        let collision = root.join("Collision");
        fs::create_dir(&collision).unwrap();
        fs::write(root.join(r"Collision\Retry.big"), b"invalid archive").unwrap();
        create_test_big_file(collision.join("Retry.big").to_str().unwrap()).unwrap();

        let roots = [
            data,
            root.to_path_buf(),
            root.join("LinkedData"),
            root.join("Data/./Nested"),
            collision.clone(),
        ];
        let mut direct = BigFileSystem::new();
        for path in &roots {
            direct
                .load_big_files_from_directory(path.to_str().unwrap(), "*.big", false)
                .unwrap();
        }
        let mut startup = BigFileSystem::new();
        startup.load_startup_big_files(&roots);
        let archive_order = |system: &BigFileSystem| {
            system
                .archives
                .iter()
                .map(|archive| archive.path.as_os_str().to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(archive_order(&startup), archive_order(&direct));
        assert!(
            startup
                .archives
                .iter()
                .any(|archive| archive.path == collision.join("Retry.big"))
        );
        let known_virtual_paths = |system: &BigFileSystem| {
            let mut paths = system.virtual_paths();
            paths.sort_unstable();
            paths
        };
        assert_eq!(known_virtual_paths(&startup), known_virtual_paths(&direct));
        let read_member = |files: &mut BigFileSystem| {
            let mut content = String::new();
            files
                .open_file("test.txt", 0)
                .unwrap()
                .read_to_string(&mut content)
                .unwrap();
            content
        };
        assert_eq!(read_member(&mut startup), "Nested Data");
        assert_eq!(read_member(&mut direct), "Nested Data");
        assert_eq!(
            startup.resolve_archive_filename(&AsciiString::from("test.txt")),
            direct.resolve_archive_filename(&AsciiString::from("test.txt")),
        );

        // A root-relative mod mask still discovers a file created after startup
        // and intentionally overrides the original declared winner.
        let mod_path = nested.join("mod.big");
        create_test_big_file(mod_path.to_str().unwrap()).unwrap();
        let mut mod_file = fs::OpenOptions::new().write(true).open(&mod_path).unwrap();
        mod_file.seek(SeekFrom::Start(50)).unwrap();
        mod_file.write_all(b"Modded Data").unwrap();
        drop(mod_file);
        assert!(
            startup
                .load_big_files_from_directory(
                    root.to_str().unwrap(),
                    " Data\\Nested\\Mod.BIG ; absent.big ",
                    true,
                )
                .unwrap()
        );
        assert_eq!(read_member(&mut startup), "Modded Data");
        assert!(
            startup
                .resolve_archive_filename(&AsciiString::from("test.txt"))
                .unwrap()
                .as_str()
                .ends_with("/Data/Nested/mod.big")
        );
    }

    #[test]
    fn directory_mount_indexes_successes_in_order_despite_invalid_archive() {
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("first.big");
        let last = dir.path().join("third.big");
        create_test_big_file(first.to_str().unwrap()).unwrap();
        create_test_big_file(last.to_str().unwrap()).unwrap();
        fs::write(dir.path().join("second.big"), b"invalid archive").unwrap();
        let mut file = fs::OpenOptions::new().write(true).open(&last).unwrap();
        file.seek(SeekFrom::Start(50)).unwrap();
        file.write_all(b"Last Loaded").unwrap();
        drop(file);

        for (overwrite, expected) in [(false, "Hello World"), (true, "Last Loaded")] {
            let mut system = BigFileSystem::new();
            assert!(
                system
                    .load_big_files_from_directory(
                        dir.path().to_str().unwrap(),
                        "*.big",
                        overwrite,
                    )
                    .unwrap()
            );
            assert_eq!(system.get_loaded_big_files().len(), 2);
            let mut content = String::new();
            system
                .open_file("test.txt", 0)
                .unwrap()
                .read_to_string(&mut content)
                .unwrap();
            assert_eq!(content, expected);
        }
    }

    fn create_multi_entry_big_file(path: &str, entries: &[(&str, Vec<u8>)]) -> Result<(), io::Error> {
        // Same mixed-endian layout create_test_big_file produces: LE magic
        // header fields for size, BE table fields the parser expects.
        let mut table_len = 0usize;
        for (name, _) in entries {
            table_len += 8 + name.len() + 1;
        }
        let data_start = 16 + table_len;
        let mut offsets = Vec::new();
        let mut cursor = data_start;
        for (_, bytes) in entries {
            offsets.push(cursor);
            cursor += bytes.len();
        }

        let mut file = fs::File::create(path)?;
        file.write_all(BIG_FILE_IDENTIFIER)?;
        file.write_all(&(cursor as u32).to_le_bytes())?;
        file.write_all(&(entries.len() as u32).to_be_bytes())?;
        file.write_all(&(data_start as u32).to_be_bytes())?;
        for ((name, bytes), offset) in entries.iter().zip(offsets.iter()) {
            let _ = bytes;
            file.write_all(&(*offset as u32).to_be_bytes())?;
            file.write_all(&(entries.iter().find(|(n, _)| n == name).unwrap().1.len() as u32).to_be_bytes())?;
            file.write_all(name.as_bytes())?;
            file.write_all(&[0u8])?;
        }
        for (_, bytes) in entries {
            file.write_all(bytes)?;
        }
        Ok(())
    }

    fn read_serial(system: &mut BigFileSystem, virtual_path: &str) -> Vec<u8> {
        let mut bytes = Vec::new();
        system
            .open_file(virtual_path, 0)
            .unwrap()
            .read_to_end(&mut bytes)
            .unwrap();
        bytes
    }

    #[test]
    fn localized_mission_speech_resolves_with_the_original_event_spelling() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("SpeechEnglishZH.big");
        let member = r"Data\Audio\Speech\English\xg1hu106.wav";
        let event = r"Data\Audio\Speech\English\\xg1hu106.wav";
        create_multi_entry_big_file(path.to_str().unwrap(), &[(member, b"speech".to_vec())]).unwrap();
        let mut archive = BigFileSystem::new();
        archive.open_archive_file(&path).unwrap();
        assert!(archive.does_file_exist(event));
        assert_eq!(read_serial(&mut archive, event), b"speech");
        assert!(archive.resolve_archive_filename(&event.into()).is_some());
        let snapshot = archive.read_snapshot();
        assert!(snapshot.contains(event));
        assert_eq!(snapshot.read_file(event).unwrap().unwrap(), b"speech");
        assert!(!snapshot.contains(r"Data\Audio\Speech\xg1hu106.wav"));
    }

    #[test]
    fn startup_scan_skips_unselected_mods_but_explicit_pack_still_mounts() {
        let root = tempfile::tempdir().unwrap();
        let pack = root.path().join("Profile/Mods/Pack");
        std::fs::create_dir_all(&pack).unwrap();
        create_test_big_file(pack.join("Custom.big").to_str().unwrap()).unwrap();
        let mut system = BigFileSystem::new();
        system.load_startup_big_files(&[root.path().to_owned()]);
        assert_eq!(system.loaded_archive_count(), 0);
        system.mount_user_mod(&pack).unwrap();
        assert_eq!(system.loaded_archive_count(), 1);
    }

    #[test]
    fn read_snapshot_matches_serial_extraction_bytes_for_disk_and_memory() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("multi.big");
        let entries: Vec<(&str, Vec<u8>)> = vec![
            ("alpha.txt", b"alpha-bytes".to_vec()),
            ("nested/beta.txt", b"beta".repeat(2048)),
            ("gamma.txt", vec![7u8; 50_000]),
        ];
        create_multi_entry_big_file(path.to_str().unwrap(), &entries).unwrap();

        let mut disk = BigFileSystem::new();
        disk.open_archive_file(&path).unwrap();
        let snapshot = disk.read_snapshot();
        assert!(snapshot.is_current_for(&disk));
        for (name, expected) in &entries {
            assert_eq!(&read_serial(&mut disk, name), expected, "serial {name}");
            assert_eq!(
                snapshot.read_file(name).unwrap().as_deref(),
                Some(expected.as_slice()),
                "snapshot {name}"
            );
        }
        assert!(snapshot.read_file("absent.txt").unwrap().is_none());
        assert!(snapshot.contains("ALPHA.TXT"));
        assert!(!snapshot.contains("absent.txt"));

        let bytes: Arc<[u8]> = std::fs::read(&path).unwrap().into();
        let mut memory = BigFileSystem::new();
        memory.mount_archive_bytes("multi.big", bytes).unwrap();
        let memory_snapshot = memory.read_snapshot();
        for (name, expected) in &entries {
            assert_eq!(
                memory_snapshot.read_file(name).unwrap().as_deref(),
                Some(expected.as_slice()),
                "memory snapshot {name}"
            );
        }
    }

    #[test]
    fn read_snapshot_replicates_override_precedence_and_detects_late_mounts() {
        let folder = tempfile::tempdir().unwrap();
        let first = folder.path().join("first.big");
        let last = folder.path().join("last.big");
        create_test_big_file(first.to_str().unwrap()).unwrap();
        create_test_big_file(last.to_str().unwrap()).unwrap();
        let mut rewrite = fs::OpenOptions::new().write(true).open(&last).unwrap();
        rewrite.seek(SeekFrom::Start(50)).unwrap();
        rewrite.write_all(b"Last Loaded").unwrap();
        drop(rewrite);

        for (overwrite, expected) in [(false, b"Hello World".to_vec()), (true, b"Last Loaded".to_vec())] {
            let mut system = BigFileSystem::new();
            system
                .load_big_files_from_directory(folder.path().to_str().unwrap(), "*.big", overwrite)
                .unwrap();
            let serial = read_serial(&mut system, "test.txt");
            assert_eq!(serial, expected);
            let snapshot = system.read_snapshot();
            assert_eq!(snapshot.read_file("test.txt").unwrap().as_deref(), Some(expected.as_slice()));

            // A late mount invalidates the captured view exactly once.
            assert!(snapshot.is_current_for(&system));
            let extra = folder.path().join("extra.big");
            create_test_big_file(extra.to_str().unwrap()).unwrap();
            system.open_archive_file(&extra).unwrap();
            assert!(!snapshot.is_current_for(&system));
            let recaptured = system.read_snapshot();
            assert!(recaptured.is_current_for(&system));
            std::fs::remove_file(&extra).unwrap();
        }
    }

    #[test]
    fn read_snapshot_concurrent_reads_match_serial_bytes() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("concurrent.big");
        let entries: Vec<(String, Vec<u8>)> = (0..6)
            .map(|index| {
                let mut bytes = vec![0u8; 96 * 1024];
                for (byte_index, byte) in bytes.iter_mut().enumerate() {
                    *byte = (index as u8).wrapping_mul(31).wrapping_add(byte_index as u8);
                }
                (format!("entry{index}.bin"), bytes)
            })
            .collect();
        let borrowed: Vec<(&str, Vec<u8>)> = entries
            .iter()
            .map(|(name, bytes)| (name.as_str(), bytes.clone()))
            .collect();
        create_multi_entry_big_file(path.to_str().unwrap(), &borrowed).unwrap();

        let mut system = BigFileSystem::new();
        system.open_archive_file(&path).unwrap();
        let expected: Vec<Vec<u8>> = entries.iter().map(|(name, _)| read_serial(&mut system, name)).collect();
        let snapshot = system.read_snapshot();

        // Cloned disk handles share one open file description on Unix; only
        // positional reads keep this fan-out race-free. Every thread hammers
        // every entry so seeks would corrupt most reads if any crept back in.
        std::thread::scope(|scope| {
            for worker in 0..8 {
                let snapshot = &snapshot;
                let entries = &entries;
                let expected = &expected;
                scope.spawn(move || {
                    for round in 0..120 {
                        for (index, (name, _)) in entries.iter().enumerate() {
                            if (index + round + worker) % 2 == 0 {
                                let bytes = snapshot.read_file(name).unwrap().unwrap();
                                assert_eq!(bytes, expected[index], "worker {worker} round {round} {name}");
                            }
                        }
                    }
                });
            }
        });
    }
}
