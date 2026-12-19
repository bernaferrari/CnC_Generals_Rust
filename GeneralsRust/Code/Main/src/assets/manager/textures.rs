////////////////////////////////////////////////////////////////////////////////
//                                                                            //
//  (c) 2001-2003 Electronic Arts Inc.                                       //
//                                                                            //
////////////////////////////////////////////////////////////////////////////////

//! Texture loading, caching, and priming methods on `AssetManager`.

use super::AssetManager;
use crate::assets::textures::{GPUTexture, RawTexture};
use anyhow::{Result, anyhow};
use log::error;
use std::collections::HashSet;
use std::path::Path;

impl AssetManager {
    fn should_resolve_object_texture_name(name: &str) -> bool {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return false;
        }

        let has_path = trimmed.contains('/') || trimmed.contains('\\');
        let has_extension = Path::new(trimmed).extension().is_some();
        !has_path && !has_extension
    }

    /// GameFileClass::Set_Name checks localized images before base texture art.
    #[cfg(feature = "game_client")]
    pub(crate) fn read_terrain_wake_texture(&mut self, filename: &str) -> Option<Vec<u8>> {
        use game_engine::common::system::file_system::paths::TGA_DIR_PATH;

        let path = format!("{TGA_DIR_PATH}{filename}");
        let language = self.language.trim();
        if !language.is_empty()
            && let Ok(bytes) = self
                .archive_system
                .open_file_sync(&format!("Data/{language}/{path}"))
        {
            return Some(bytes);
        }
        self.archive_system.open_file_sync(&path).ok()
    }

    /// Load texture from BIG archives
    pub async fn load_texture(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        texture_name: &str,
    ) -> &GPUTexture {
        self.load_texture_sync(device, queue, texture_name)
    }

    pub fn load_texture_sync(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        texture_name: &str,
    ) -> &GPUTexture {
        if !self.initialized {
            error!("AssetManager not initialized, returning default texture");
            return self.texture_manager.get_default_texture();
        }

        let lookup_name = if Self::should_resolve_object_texture_name(texture_name) {
            self.ww3d_manager
                .get_texture_for_object(texture_name)
                .unwrap_or_else(|| texture_name.to_string())
        } else {
            texture_name.to_string()
        };

        self.texture_manager.get_texture_or_default_sync(
            &mut self.archive_system,
            device,
            queue,
            &lookup_name,
        )
    }

    /// Load texture synchronously - blocks until loaded, returns texture name for cache lookup
    pub fn load_texture_blocking(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        texture_name: &str,
    ) -> String {
        let _ = self.load_texture_sync(device, queue, texture_name);
        texture_name.to_string()
    }

    /// Prime only raw texture data synchronously (no GPU texture upload).
    pub fn prime_texture_raw_blocking(&mut self, texture_name: &str) -> String {
        let _ = self
            .texture_manager
            .prime_raw_texture_sync(&mut self.archive_system, texture_name);
        texture_name.to_string()
    }

    pub(crate) fn prime_frame_texture(
        &mut self,
        name: &str,
        dirs: &mut crate::assets::archive::TextureDirectories,
    ) {
        let _ = self.texture_manager.ensure_raw_texture_cached_sync(
            &mut self.archive_system,
            name,
            Some(dirs),
        );
    }

    /// Prime a batch of raw texture payloads synchronously (no GPU upload).
    pub fn prime_textures_raw_blocking<I, S>(&mut self, texture_names: I)
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let unique: Vec<String> = {
            let mut seen = HashSet::new();
            texture_names
                .into_iter()
                .filter_map(|name| {
                    let trimmed = name.as_ref().trim();
                    if trimmed.is_empty() {
                        return None;
                    }
                    let key = trimmed.to_ascii_lowercase();
                    if seen.insert(key) {
                        Some(trimmed.to_string())
                    } else {
                        None
                    }
                })
                .collect()
        };

        if unique.is_empty() {
            return;
        }

        for name in unique {
            let _ = self
                .texture_manager
                .prime_raw_texture_sync(&mut self.archive_system, &name);
        }
    }

    /// Get default texture
    pub fn get_default_texture(&self) -> &GPUTexture {
        self.texture_manager.get_default_texture()
    }

    /// Get raw texture data if it's cached.
    pub fn get_raw_texture(&self, texture_name: &str) -> Option<&RawTexture> {
        self.texture_manager.get_raw_texture(texture_name)
    }

    /// The cached raw texture handle (shared across engines when adopted).
    pub fn get_raw_texture_shared(
        &self,
        texture_name: &str,
    ) -> Option<std::sync::Arc<RawTexture>> {
        self.texture_manager.get_raw_texture_shared(texture_name)
    }

    /// Upload an already cached raw texture through this manager's GPU cache.
    /// Unlike the general loader this never substitutes a missing texture.
    pub fn gpu_texture_for_cached_raw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        texture_name: &str,
    ) -> Result<&GPUTexture> {
        self.texture_manager
            .gpu_texture_for_cached_raw(device, queue, texture_name)
    }

    pub fn is_known_missing_texture(&self, texture_name: &str) -> bool {
        self.texture_manager.is_known_missing_texture(texture_name)
    }

    /// Get colored default texture (for indicating different states)
    pub fn get_colored_default_texture(&self, color_name: &str) -> &GPUTexture {
        self.texture_manager.get_colored_default_texture(color_name)
    }

    /// Get all texture filenames from WW3D Asset Manager for preloading
    pub fn get_all_texture_filenames(&self) -> Vec<String> {
        self.ww3d_manager.get_all_texture_filenames()
    }

    /// Load a texture (returns a reference to the GPU texture)
    /// This is the actual async method that loads from archives
    pub async fn load_texture_async(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        texture_name: &str,
    ) -> Result<&GPUTexture> {
        if !self.initialized {
            return Err(anyhow!("AssetManager not initialized"));
        }

        // This calls the low-level texture manager load_texture with archive system access
        self.texture_manager
            .load_texture(&mut self.archive_system, device, queue, texture_name)
            .await
    }

    /// List available textures
    pub fn list_available_textures(&self) -> Vec<String> {
        if !self.initialized {
            return Vec::new();
        }
        self.texture_manager
            .list_available_textures(&self.archive_system)
    }

    /// Check if a texture is already loaded in cache
    pub fn get_cached_texture(&self, texture_name: &str) -> Option<&GPUTexture> {
        if !self.initialized {
            return None;
        }
        self.texture_manager.get_cached_texture(texture_name)
    }
}
