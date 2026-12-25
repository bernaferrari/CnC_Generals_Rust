use crate::lock_or_recover;
use crate::rendering::texture_system::texture_base::TextureClass;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::cell::RefCell;
use std::path::Path;
use std::sync::Arc;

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

