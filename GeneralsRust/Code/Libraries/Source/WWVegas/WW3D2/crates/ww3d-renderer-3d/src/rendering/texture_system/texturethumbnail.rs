use crate::lock_or_recover;
use crate::rendering::texture_system::texture_base::TextureClass;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::cell::RefCell;
use std::path::Path;
use std::sync::Arc;

// Constants
pub const THUMB_FILE_HEADER: &[u8; 4] = b"THU6";
pub const THUMBNAIL_SIZE: usize = 64;
const THUMB_COMPRESS_RAW: &[u8; 4] = b"RAW0";
const THUMB_COMPRESS_RLE: &[u8; 4] = b"RLE1";

/// Thumbnail data structure
pub struct ThumbnailClass {
    name: String,
    bitmap: Option<Vec<u8>>,
    allocated: bool,
    width: u32,
    height: u32,
    original_texture_width: u32,
    original_texture_height: u32,
    original_texture_mip_level_count: u32,
    original_texture_format: u32, // Stored WW3DFormat discriminator
    date_time: u32,
}

impl ThumbnailClass {
    /// Create new thumbnail
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        manager: &mut ThumbnailManagerClass,
        name: &str,
        bitmap: Option<Vec<u8>>,
        width: u32,
        height: u32,
        original_width: u32,
        original_height: u32,
        original_mip_levels: u32,
        original_format: u32,
        allocated: bool,
        date_time: u32,
    ) -> Self {
        let thumbnail = Self {
            name: name.to_string(),
            bitmap,
            allocated,
            width,
            height,
            original_texture_width: original_width,
            original_texture_height: original_height,
            original_texture_mip_level_count: original_mip_levels,
            original_texture_format: original_format,
            date_time,
        };

        // Add to manager's hash
        manager.insert_to_hash(&thumbnail);

        thumbnail
    }

    /// Get thumbnail name
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Get bitmap data
    pub fn bitmap(&self) -> Option<&[u8]> {
        self.bitmap.as_deref()
    }

    /// Get width
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Get height
    pub fn height(&self) -> u32 {
        self.height
    }

    /// Get original texture width
    pub fn original_texture_width(&self) -> u32 {
        self.original_texture_width
    }

    /// Get original texture height
    pub fn original_texture_height(&self) -> u32 {
        self.original_texture_height
    }

    /// Get original texture mip level count
    pub fn original_texture_mip_level_count(&self) -> u32 {
        self.original_texture_mip_level_count
    }

    /// Get original texture format
    pub fn original_texture_format(&self) -> u32 {
        self.original_texture_format
    }

    /// Get date/time
    pub fn date_time(&self) -> u32 {
        self.date_time
    }

}

/// Thumbnail manager class
pub struct ThumbnailManagerClass {
    thumbnails: HashMap<String, Arc<ThumbnailClass>>,
    create_thumbnail_if_not_found: bool,
}

impl ThumbnailManagerClass {
    /// Create new thumbnail manager
    pub fn new() -> Self {
        Self {
            thumbnails: HashMap::new(),
            create_thumbnail_if_not_found: false,
        }
    }

    /// Insert thumbnail into hash
    pub fn insert_to_hash(&mut self, thumbnail: &ThumbnailClass) {
        self.thumbnails.insert(
            thumbnail.name().to_string(),
            Arc::new(ThumbnailClass {
                name: thumbnail.name.clone(),
                bitmap: thumbnail.bitmap.clone(),
                allocated: thumbnail.allocated,
                width: thumbnail.width,
                height: thumbnail.height,
                original_texture_width: thumbnail.original_texture_width,
                original_texture_height: thumbnail.original_texture_height,
                original_texture_mip_level_count: thumbnail.original_texture_mip_level_count,
                original_texture_format: thumbnail.original_texture_format,
                date_time: thumbnail.date_time,
            }),
        );
    }

    /// Load thumbnail from file
    pub fn load_thumbnail(&mut self, filename: &str) -> Option<Arc<ThumbnailClass>> {
        let path = Path::new(filename);
        let mut file = File::open(path).ok()?;
        let mut data = Vec::new();
        file.read_to_end(&mut data).ok()?;
        if data.len() < 40 || &data[0..4] != THUMB_FILE_HEADER {
            return None;
        }

        let mut offset = 4usize;
        let read_u32 = |bytes: &[u8], at: &mut usize| -> Option<u32> {
            let end = at.checked_add(4)?;
            if end > bytes.len() {
                return None;
            }
            let value = u32::from_le_bytes(bytes[*at..end].try_into().ok()?);
            *at = end;
            Some(value)
        };

        let width = read_u32(&data, &mut offset)?;
        let height = read_u32(&data, &mut offset)?;
        let original_width = read_u32(&data, &mut offset)?;
        let original_height = read_u32(&data, &mut offset)?;
        let original_mips = read_u32(&data, &mut offset)?;
        let original_format = read_u32(&data, &mut offset)?;
        let date_time = read_u32(&data, &mut offset)?;
        let bitmap_len = read_u32(&data, &mut offset)? as usize;

        let bitmap_end = offset.checked_add(bitmap_len)?;
        if bitmap_end > data.len() {
            return None;
        }
        let bitmap = decompress_thumbnail_data(&data[offset..bitmap_end]);
        let expected_bitmap_len = width
            .checked_mul(height)
            .and_then(|pixels| pixels.checked_mul(4))
            .map(|bytes| bytes as usize)?;
        if bitmap.len() != expected_bitmap_len {
            return None;
        }

        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(filename)
            .to_string();
        let thumbnail = Arc::new(ThumbnailClass {
            name: name.clone(),
            bitmap: Some(bitmap),
            allocated: true,
            width,
            height,
            original_texture_width: original_width,
            original_texture_height: original_height,
            original_texture_mip_level_count: original_mips,
            original_texture_format: original_format,
            date_time,
        });
        self.thumbnails.insert(name, thumbnail.clone());
        Some(thumbnail)
    }

    /// Save thumbnail to file
    pub fn save_thumbnail(&self, thumbnail: &ThumbnailClass, filename: &str) -> bool {
        let Some(bitmap) = thumbnail.bitmap.as_ref() else {
            return false;
        };

        let mut payload = Vec::new();
        payload.extend_from_slice(THUMB_FILE_HEADER);
        payload.extend_from_slice(&thumbnail.width.to_le_bytes());
        payload.extend_from_slice(&thumbnail.height.to_le_bytes());
        payload.extend_from_slice(&thumbnail.original_texture_width.to_le_bytes());
        payload.extend_from_slice(&thumbnail.original_texture_height.to_le_bytes());
        payload.extend_from_slice(&thumbnail.original_texture_mip_level_count.to_le_bytes());
        payload.extend_from_slice(&thumbnail.original_texture_format.to_le_bytes());
        payload.extend_from_slice(&thumbnail.date_time.to_le_bytes());

        let compressed = compress_thumbnail_data(bitmap);
        payload.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
        payload.extend_from_slice(&compressed);

        if let Some(parent) = Path::new(filename).parent() {
            if !parent.as_os_str().is_empty() && fs::create_dir_all(parent).is_err() {
                return false;
            }
        }

        match File::create(filename) {
            Ok(mut file) => file.write_all(&payload).is_ok(),
            Err(_) => false,
        }
    }

    /// Get current time as Unix timestamp seconds.
    fn get_current_time(&self) -> u32 {
        use std::time::{SystemTime, UNIX_EPOCH};
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as u32
    }

    /// Clear all thumbnails
    pub fn clear(&mut self) {
        self.thumbnails.clear();
    }

    /// Get number of thumbnails
    pub fn count(&self) -> usize {
        self.thumbnails.len()
    }
}

impl Clone for ThumbnailManagerClass {
    fn clone(&self) -> Self {
        Self {
            thumbnails: self.thumbnails.clone(),
            create_thumbnail_if_not_found: self.create_thumbnail_if_not_found,
        }
    }
}

/// Compress thumbnail data
pub fn compress_thumbnail_data(data: &[u8]) -> Vec<u8> {
    let mut rle = Vec::with_capacity(data.len() / 2 + 8);
    rle.extend_from_slice(THUMB_COMPRESS_RLE);
    rle.extend_from_slice(&(data.len() as u32).to_le_bytes());

    let mut index = 0usize;
    while index < data.len() {
        let value = data[index];
        let mut run_len: u8 = 1;
        while index + (run_len as usize) < data.len()
            && run_len < u8::MAX
            && data[index + (run_len as usize)] == value
        {
            run_len = run_len.saturating_add(1);
        }
        rle.push(run_len);
        rle.push(value);
        index += run_len as usize;
    }

    let mut raw = Vec::with_capacity(data.len() + 8);
    raw.extend_from_slice(THUMB_COMPRESS_RAW);
    raw.extend_from_slice(&(data.len() as u32).to_le_bytes());
    raw.extend_from_slice(data);

    if rle.len() < raw.len() { rle } else { raw }
}

/// Decompress thumbnail data
pub fn decompress_thumbnail_data(data: &[u8]) -> Vec<u8> {
    if data.len() < 8 {
        return data.to_vec();
    }

    let magic = &data[0..4];
    let expected_len = u32::from_le_bytes([data[4], data[5], data[6], data[7]]) as usize;
    let payload = &data[8..];

    if magic == THUMB_COMPRESS_RAW {
        if payload.len() == expected_len {
            return payload.to_vec();
        }
        return Vec::new();
    }

    if magic == THUMB_COMPRESS_RLE {
        let mut output = Vec::with_capacity(expected_len);
        let mut cursor = 0usize;
        while cursor + 1 < payload.len() {
            let run_len = payload[cursor] as usize;
            let value = payload[cursor + 1];
            output.extend(std::iter::repeat_n(value, run_len));
            cursor += 2;
            if output.len() > expected_len {
                return Vec::new();
            }
        }
        if output.len() == expected_len {
            return output;
        }
        return Vec::new();
    }

    // Legacy uncompressed payload path.
    data.to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_and_load_thumbnail_round_trip() {
        let mut manager = ThumbnailManagerClass {
            thumbnails: HashMap::new(),
            create_thumbnail_if_not_found: false,
        };

        let thumbnail = ThumbnailClass {
            name: "test_thumb".to_string(),
            bitmap: Some(vec![7u8; THUMBNAIL_SIZE * THUMBNAIL_SIZE * 4]),
            allocated: true,
            width: THUMBNAIL_SIZE as u32,
            height: THUMBNAIL_SIZE as u32,
            original_texture_width: 128,
            original_texture_height: 128,
            original_texture_mip_level_count: 1,
            original_texture_format: 2,
            date_time: 12345,
        };

        let path = std::env::temp_dir().join(format!(
            "ww3d_thumbnail_{}_{}.thu",
            std::process::id(),
            thumbnail.date_time
        ));

        assert!(manager.save_thumbnail(&thumbnail, path.to_string_lossy().as_ref()));
        let loaded = manager
            .load_thumbnail(path.to_string_lossy().as_ref())
            .expect("thumbnail should load");
        assert_eq!(loaded.width(), THUMBNAIL_SIZE as u32);
        assert_eq!(loaded.height(), THUMBNAIL_SIZE as u32);
        assert_eq!(loaded.original_texture_width(), 128);
        assert_eq!(loaded.original_texture_height(), 128);
        assert_eq!(
            loaded.bitmap().expect("bitmap"),
            vec![7u8; THUMBNAIL_SIZE * THUMBNAIL_SIZE * 4]
        );

        let _ = fs::remove_file(path);
    }

    #[test]
    fn thumbnail_compression_round_trip_preserves_pixels() {
        let mut source = vec![0u8; THUMBNAIL_SIZE * THUMBNAIL_SIZE * 4];
        for (index, value) in source.iter_mut().enumerate() {
            *value = (index % 11) as u8;
        }

        let compressed = compress_thumbnail_data(&source);
        let restored = decompress_thumbnail_data(&compressed);
        assert_eq!(restored, source);
    }
}
