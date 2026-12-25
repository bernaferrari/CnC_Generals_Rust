// FILE: map_reader_writer_info.rs
// Ported from: GeneralsMD/Code/GameEngine/Include/Common/MapReaderWriterInfo.h
// Author: John Ahlquist, October 2001
//
// PARITY_NOTE: The C++ header defines version constants for each map chunk
// type (height map, blend tiles, objects, waypoints, triggers, lighting,
// etc.) and abstract I/O classes (OutputStream, InputStream,
// ChunkInputStream, CachedFileInputStream).  We port the version
// constants and I/O traits here.

pub const K_HEIGHT_MAP_VERSION_1: i32 = 1;
pub const K_HEIGHT_MAP_VERSION_3: i32 = 3;
pub const K_HEIGHT_MAP_VERSION_4: i32 = 4;

pub const K_BLEND_TILE_VERSION_8: i32 = 8;

pub const K_OBJECTS_VERSION_2: i32 = 2;
pub const K_OBJECTS_VERSION_3: i32 = 3;
pub const K_TRIGGERS_VERSION_4: i32 = 4;
pub const K_LIGHTING_VERSION_3: i32 = 3;
pub const K_WORLDDICT_VERSION_1: i32 = 1;

pub trait OutputStream {
    fn write(&mut self, data: &[u8]) -> std::io::Result<i32>;
}

pub trait InputStream {
    fn read(&mut self, data: &mut [u8]) -> std::io::Result<i32>;
}

pub trait ChunkInputStream: InputStream {
    fn tell(&self) -> u32;
    fn absolute_seek(&mut self, pos: u32) -> bool;
    fn eof(&self) -> bool;
}

