use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;

use crate::{CompressionLevel, calc_max_compressed_size_raw, compress_raw, decompress_raw};

pub type Bool = bool;
pub type Int = i32;
pub type UnsignedInt = u32;

pub const MAP_EXTENSION: &str = ".map";

