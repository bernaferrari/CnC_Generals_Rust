use super::*;

use std::fs::{File, OpenOptions};
use std::io::{self, BufRead, Cursor, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Arc;

use log::{debug, warn};

use crate::common::ascii_string::AsciiString;
use crate::common::system::archive_file::{
    ArchiveFileTrait, ArchivedFileInfo, DetailedArchivedDirectoryInfo, FileInfo,
};
use crate::common::system::compression::{
    CompressionEngine, CompressionInterface, CompressionType,
};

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

pub(super) enum BigFileReader {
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
    pub(super) fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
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
    pub(super) header: Option<BigFileHeader>,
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
pub(super) fn extract_entry_positional(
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

    pub(super) fn clone_reader(&self) -> io::Result<BigFileReader> {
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

    pub(super) fn open_reader(&mut self, path: &Path, mut file: BigFileReader) -> io::Result<()> {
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
    pub(super) fn find_entry(&self, filename: &str) -> Option<&BigFileEntry> {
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
