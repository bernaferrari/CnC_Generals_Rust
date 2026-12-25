////////////////////////////////////////////////////////////////////////////////
//																																						//
//  (c) 2001-2003 Electronic Arts Inc.																				//
//																																						//
////////////////////////////////////////////////////////////////////////////////

//! Archive File System Implementation
//!
//! This module provides the core archive file functionality for the game engine.
//! It handles reading and managing files within archive containers.
//!
//! Bryan Cleveland, August 2002
//! Rust conversion: 2025

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read};

use crate::common::ascii_string::AsciiString;

/// File information for files within archives
#[derive(Debug, Clone)]
pub struct ArchivedFileInfo {
    pub filename: AsciiString,
    pub offset: u64,
    pub size: u64,
    pub compressed_size: Option<u64>,
    pub is_compressed: bool,
}

/// Detailed directory information for archives
#[derive(Debug, Clone)]
pub struct DetailedArchivedDirectoryInfo {
    pub directory_name: AsciiString,
    pub directories: HashMap<AsciiString, DetailedArchivedDirectoryInfo>,
    pub files: HashMap<AsciiString, ArchivedFileInfo>,
}

impl Default for DetailedArchivedDirectoryInfo {
    fn default() -> Self {
        Self {
            directory_name: AsciiString::new(),
            directories: HashMap::new(),
            files: HashMap::new(),
        }
    }
}

impl DetailedArchivedDirectoryInfo {
    pub fn clear(&mut self) {
        self.directory_name.clear();
        self.directories.clear();
        self.files.clear();
    }
}

use crate::common::system::file_system::FilenameList;

/// FileInfo structure for basic file information
#[derive(Debug, Clone)]
pub struct FileInfo {
    pub size: u64,
    pub modified_time: u64,
    pub is_directory: bool,
}

/// Archive file trait defining the interface for archive files
pub trait ArchiveFileTrait {
    /// Fill in the file_info struct with info about the requested file
    fn get_file_info(
        &self,
        filename: &AsciiString,
        file_info: &mut FileInfo,
    ) -> Result<bool, io::Error>;

    /// Open the specified file within the archive file
    fn open_file(&mut self, filename: &str, access: i32)
    -> Result<Box<dyn Read + Send>, io::Error>;

    /// Close all files opened in this archive file
    fn close_all_files(&mut self);

    /// Returns the name of the archive file
    fn get_name(&self) -> AsciiString;

    /// Returns full path and name of archive file
    fn get_path(&self) -> AsciiString;

    /// Set this archive file's search priority
    fn set_search_priority(&mut self, new_priority: i32);

    /// Close this archive file
    fn close(&mut self);
}

