use super::*;

use std::io::{self, Cursor, Read, Seek, SeekFrom};

use crate::common::ascii_string::AsciiString;
use crate::common::system::file::{BaseFile, File as GameFile, FileAccess};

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

pub(super) struct BigArchiveFile {
    base: BaseFile,
    source: BigArchiveSource,
}

impl BigArchiveFile {
    pub(super) fn from_data(name: &str, data: Vec<u8>) -> io::Result<Self> {
        let mut base = BaseFile::new();
        base.open_base(name, FileAccess::READ)?;
        Ok(Self {
            base,
            source: BigArchiveSource::Memory(Cursor::new(data)),
        })
    }

    pub(super) fn from_stream(name: &str, file: BigFileReader, offset: u64, size: u64) -> io::Result<Self> {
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
