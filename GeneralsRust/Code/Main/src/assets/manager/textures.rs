////////////////////////////////////////////////////////////////////////////////
//                                                                            //
//  (c) 2001-2003 Electronic Arts Inc.                                       //
//                                                                            //
////////////////////////////////////////////////////////////////////////////////

//! Texture loading, caching, and priming methods on `AssetManager`.

use super::AssetManager;
use crate::assets::textures::RawTexture;
#[cfg(feature = "game_client")]
use crate::assets::textures::GPUTexture;
#[cfg(feature = "game_client")]
use anyhow::{Result, anyhow};
use std::collections::HashSet;
#[cfg(feature = "game_client")]
use std::path::Path;

impl AssetManager {
    #[cfg(gpui_menu_native)]
    pub(crate) fn menu_texture_paths(&self, stem: &str) -> [(String, image::ImageFormat); 4] {
        self.texture_manager.menu_texture_paths(stem)
    }

    #[cfg(feature = "game_client")]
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
    #[cfg(feature = "game_client")]
    pub async fn load_texture(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        texture_name: &str,
    ) -> Result<&GPUTexture> {
        self.load_texture_sync(device, queue, texture_name)
    }

    #[cfg(feature = "game_client")]
    pub fn load_texture_sync(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        texture_name: &str,
    ) -> Result<&GPUTexture> {
        if !self.initialized {
            return Err(anyhow!("AssetManager not initialized"));
        }

        let lookup_name = if Self::should_resolve_object_texture_name(texture_name) {
            self.ww3d_manager
                .get_texture_for_object(texture_name)
                .unwrap_or_else(|| texture_name.to_string())
        } else {
            texture_name.to_string()
        };

        self.texture_manager.load_texture_sync(
            &mut self.archive_system,
            device,
            queue,
            &lookup_name,
        )
    }

    /// Prime only raw texture data synchronously (no GPU texture upload).
    pub fn prime_texture_raw_blocking(&mut self, texture_name: &str) -> String {
        let _ = self
            .texture_manager
            .prime_raw_texture_sync(&mut self.archive_system, texture_name);
        texture_name.to_string()
    }

    pub(crate) fn prefetch_frame_textures<'a>(&mut self, names: impl Iterator<Item = &'a str>) {
        #[cfg(not(target_arch = "wasm32"))]
        self.texture_manager.prefetch_frame_textures(&mut self.archive_system, names);
        #[cfg(target_arch = "wasm32")]
        let _ = names;
    }

    pub(crate) fn try_prime_frame_texture(
        &mut self,
        name: &str,
        dirs: &mut crate::assets::archive::TextureDirectories,
    ) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        return self.texture_manager.try_prime_frame_texture(&mut self.archive_system, name, dirs);
        #[cfg(target_arch = "wasm32")]
        {
            self.prime_frame_texture(name, dirs);
            true
        }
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
    #[cfg(feature = "game_client")]
    pub fn get_default_texture(&self) -> Option<&GPUTexture> {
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

    #[cfg(feature = "game_client")]
    pub(crate) fn prepare_texture_upload(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        name: &str,
    ) -> Result<std::sync::Arc<crate::assets::TextureUpload>> {
        self.texture_manager.prepare_texture_upload(device, queue, name)
    }

    /// Upload an already cached raw texture through this manager's GPU cache.
    /// Unlike the general loader this never substitutes a missing texture.
    #[cfg(feature = "game_client")]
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

}
