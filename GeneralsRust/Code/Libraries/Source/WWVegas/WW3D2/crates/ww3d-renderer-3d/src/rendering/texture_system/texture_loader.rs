//! Texture Loader System
//!
//! This module provides texture loading and management functionality,
//! equivalent to the original texture loading system.

use crate::core::error::{Error, RendererResult};
use crate::core::ww3dformat::{FormatManager, WW3DFormat};
use crate::rendering::texture_decode::{
    TextureData, TextureDataKind, TextureMipLevel, decode_texture_file,
};
use crate::rendering::texture_quality;
use crate::rendering::texture_system::texture_base::{
    MISSING_TEXTURE_NAME, PoolType, TextureBaseClass, TextureUsagePolicy,
};
use log::warn;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use wgpu::{Device, Queue};
use ww3d_core::W3dTextureStruct;

/// Texture loading priority
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TextureLoadPriority {
    Low,
    Medium,
    High,
    Critical,
}

#[derive(Debug, Clone)]
struct PendingTextureLoad {
    filename: String,
    priority: TextureLoadPriority,
}

/// Texture loader class
pub struct TextureLoader {
    device: Arc<Device>,
    queue: Arc<Queue>,
    loaded_textures: HashMap<String, Box<TextureBaseClass>>,
    pending_loads: Vec<PendingTextureLoad>,
    format_manager: Arc<FormatManager>,
}

impl TextureLoader {
    /// Create new texture loader
    pub fn new(device: Arc<Device>, queue: Arc<Queue>) -> RendererResult<Self> {
        let format_manager = Arc::new(FormatManager::from_device(&device));

        Ok(Self {
            device,
            queue,
            loaded_textures: HashMap::new(),
            pending_loads: Vec::new(),
            format_manager,
        })
    }

    /// Load texture from file
    pub fn load_texture(
        &mut self,
        filename: &str,
        _format: wgpu::TextureFormat,
        _mip_count: u32,
        pool: PoolType,
    ) -> RendererResult<&TextureBaseClass> {
        // Check if already loaded
        if self.loaded_textures.contains_key(filename) {
            let texture = &self.loaded_textures[filename];
            return Ok(texture);
        }

        // Load texture from file
        let mut texture = self.load_texture_from_file_internal(filename, pool)?;
        texture.set_name(filename);
        texture.set_full_path(filename);

        self.loaded_textures
            .insert(filename.to_string(), Box::new(texture));

        // Get the texture after insertion to avoid borrowing conflict
        self.loaded_textures
            .get(filename)
            .map(AsRef::as_ref)
            .ok_or_else(|| {
                Error::Generic(format!(
                    "Texture '{filename}' missing immediately after cache insert"
                ))
            })
    }

    /// Get loaded texture
    pub fn get_texture(&self, filename: &str) -> Option<&TextureBaseClass> {
        self.loaded_textures.get(filename).map(|t| t.as_ref())
    }

    /// Get memory usage
    pub fn memory_usage(&self) -> usize {
        self.loaded_textures.len() * 512 * 512 * 4 // Rough estimate
    }

    /// Get device reference
    pub fn device(&self) -> &Arc<Device> {
        &self.device
    }

    /// Get queue reference
    pub fn queue(&self) -> &Arc<Queue> {
        &self.queue
    }

    /// Load texture from file path (for ModernTextureManager compatibility)
    pub fn load_texture_from_path(&mut self, path: &Path) -> RendererResult<TextureBaseClass> {
        let filename = path.to_string_lossy().to_string();

        // Check if already loaded
        if let Some(texture) = self.loaded_textures.get(&filename) {
            return Ok((**texture).clone());
        }

        // Load texture from file
        let mut texture = self.load_texture_from_file_internal(&filename, PoolType::Managed)?;
        texture.set_name(&filename);
        texture.set_full_path(&filename);

        let result = texture.clone();
        self.loaded_textures.insert(filename, Box::new(texture));
        Ok(result)
    }

    /// Internal method to load texture from file
    fn load_texture_from_file_internal(
        &self,
        filename: &str,
        pool: PoolType,
    ) -> RendererResult<TextureBaseClass> {
        self.load_texture_from_file_internal_with_request(
            filename,
            pool,
            &TextureDescriptorRequest::default(),
        )
    }

    fn load_texture_from_file_internal_with_request(
        &self,
        filename: &str,
        pool: PoolType,
        request: &TextureDescriptorRequest,
    ) -> RendererResult<TextureBaseClass> {
        let path = Path::new(filename);
        let mut decode_error: Option<Error> = None;
        for candidate in self.get_possible_texture_paths(path) {
            if candidate.exists() {
                match decode_texture_file(&candidate) {
                    Ok(mut data) => {
                        let asset_type = match data.kind {
                            TextureDataKind::Texture2D => crate::rendering::texture_system::texture_base::TexAssetType::Regular,
                            TextureDataKind::CubeMap => crate::rendering::texture_system::texture_base::TexAssetType::Cubemap,
                            TextureDataKind::Volume => crate::rendering::texture_system::texture_base::TexAssetType::Volume,
                        };

                        let allow_compression = true;
                        let decision = self.format_manager.decide(
                            data.format,
                            request.desired_format,
                            allow_compression,
                        );
                        data = data.convert_to_format(&decision)?;

                        if let Some(target) = request.requested_mip_levels {
                            if target > data.mip_levels && request.generate_mipmaps {
                                if let Err(err) = data.ensure_mip_levels(target) {
                                    warn!("Failed to generate mipmaps for {}: {}", filename, err);
                                }
                            }
                        } else if request.generate_mipmaps {
                            let desired = data.max_possible_mip_levels();
                            if desired > data.mip_levels {
                                if let Err(err) = data.ensure_mip_levels(desired) {
                                    warn!(
                                        "Failed to generate full mip chain for {}: {}",
                                        filename, err
                                    );
                                }
                            }
                        }

                        if matches!(data.kind, TextureDataKind::Texture2D)
                            && request.allow_reduction
                        {
                            let r3d = crate::process_state::Renderer3dState::new();
                            let mut reduction = texture_quality::compute_effective_reduction(
                                &r3d,
                                data.width,
                                data.height,
                                data.mip_levels,
                            );
                            if let Some(target) = request.requested_mip_levels {
                                let max_drop = data.mip_levels.saturating_sub(target.max(1));
                                reduction = reduction.min(max_drop);
                            }
                            if reduction > 0 {
                                data = data.drop_mip_levels(reduction);
                            }
                        }

                        if let Some(target) = request.requested_mip_levels {
                            data = data.truncate_to_mip_count(target.max(1));
                        }

                        let full_path = candidate.to_string_lossy().to_string();
                        let mut texture_base = TextureBaseClass::new(
                            data.width,
                            data.height,
                            data.mip_levels,
                            pool,
                            asset_type,
                        );
                        texture_base.apply_texture_data(&data);
                        texture_base.set_usage_policy(TextureUsagePolicy::new(
                            true,
                            request.allow_reduction,
                            request.requested_mip_levels,
                        ));
                        texture_base.ensure_gpu_texture(&self.device, &self.queue)?;
                        texture_base.set_full_path(&full_path);
                        return Ok(texture_base);
                    }
                    Err(err) => {
                        decode_error = Some(err);
                    }
                }
            }
        }

        if let Some(err) = decode_error {
            return Err(err);
        }

        Err(Error::FileNotFound(format!(
            "Texture not found on filesystem: {}",
            filename
        )))
    }
    fn get_possible_texture_paths(&self, path: &Path) -> Vec<PathBuf> {
        let mut paths = Vec::new();
        paths.push(path.to_path_buf());

        if path.extension().is_none() {
            let stem = path.file_stem().unwrap_or_default();
            let parent = path.parent().unwrap_or(Path::new(""));
            paths.push(parent.join(format!("{}.dds", stem.to_string_lossy())));
            paths.push(parent.join(format!("{}.tga", stem.to_string_lossy())));
            paths.push(parent.join(format!("{}.png", stem.to_string_lossy())));
            paths.push(parent.join(format!("{}.jpg", stem.to_string_lossy())));
        } else {
            let stem = path.file_stem().unwrap_or_default();
            let parent = path.parent().unwrap_or(Path::new(""));
            if path.extension() != Some(std::ffi::OsStr::new("dds")) {
                paths.push(parent.join(format!("{}.dds", stem.to_string_lossy())));
            }
            if path.extension() != Some(std::ffi::OsStr::new("tga")) {
                paths.push(parent.join(format!("{}.tga", stem.to_string_lossy())));
            }
            if path.extension() != Some(std::ffi::OsStr::new("png")) {
                paths.push(parent.join(format!("{}.png", stem.to_string_lossy())));
            }
            if path.extension() != Some(std::ffi::OsStr::new("jpg")) {
                paths.push(parent.join(format!("{}.jpg", stem.to_string_lossy())));
            }
        }

        paths
    }

    /// Create the shared missing-texture fallback.
    ///
    /// C++ binds `MissingTexture::_Get_Missing_Texture()` (`w3d_missing_texture.tga`).
    /// Every failed load shares this identity so `is_missing_texture()` is true.
    pub fn create_missing_texture(
        &self,
        _filename: &str,
        pool: PoolType,
    ) -> RendererResult<TextureBaseClass> {
        let mut texture_base = if let Some(data) = Self::load_retail_missing_texture() {
            let mut texture_base = TextureBaseClass::new(
                data.width,
                data.height,
                1,
                pool,
                crate::rendering::texture_system::texture_base::TexAssetType::Regular,
            );
            texture_base.apply_texture_data(&data);
            texture_base
        } else {
            // Magenta/black 2x2 matches the retail TGA palette if the file is absent.
            let width = 2;
            let height = 2;
            let data = vec![
                255, 0, 255, 255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 0, 255, 255,
            ];
            let texture_data = TextureData {
                width,
                height,
                depth: 1,
                mip_levels: 1,
                format: WW3DFormat::A8R8G8B8,
                kind: TextureDataKind::Texture2D,
                data,
                mip_layout: vec![TextureMipLevel {
                    offset: 0,
                    size: 4 * width as usize * height as usize,
                    width,
                    height,
                    depth_or_layers: 1,
                    slice_stride: 4 * width as usize * height as usize,
                }],
                format_decision: None,
            };
            let mut texture_base = TextureBaseClass::new(
                width,
                height,
                1,
                pool,
                crate::rendering::texture_system::texture_base::TexAssetType::Regular,
            );
            texture_base.apply_texture_data(&texture_data);
            texture_base
        };

        if let Err(err) = texture_base.ensure_gpu_texture(&self.device, &self.queue) {
            warn!("Failed to upload missing fallback texture to GPU: {err}");
        }
        texture_base.set_name(MISSING_TEXTURE_NAME);
        texture_base.set_full_path(MISSING_TEXTURE_NAME);
        Ok(texture_base)
    }

    fn load_retail_missing_texture() -> Option<TextureData> {
        let mut candidates = Vec::new();
        if let Ok(manifest) = std::env::var("CARGO_MANIFEST_DIR") {
            candidates.push(
                PathBuf::from(manifest)
                    .join("assets")
                    .join(MISSING_TEXTURE_NAME),
            );
        }
        candidates.push(PathBuf::from("assets").join(MISSING_TEXTURE_NAME));
        candidates.push(
            PathBuf::from("GeneralsMD/Code/Libraries/Source/WWVegas/WW3D2/RequiredAssets")
                .join(MISSING_TEXTURE_NAME),
        );
        for path in candidates {
            if let Ok(data) = decode_texture_file(&path) {
                return Some(data);
            }
        }
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TextureDescriptorRequest {
    requested_mip_levels: Option<u32>,
    generate_mipmaps: bool,
    allow_reduction: bool,
    desired_format: Option<WW3DFormat>,
    address_u: crate::rendering::texture_system::texture_base::TextureAddressMode,
    address_v: crate::rendering::texture_system::texture_base::TextureAddressMode,
}

impl Default for TextureDescriptorRequest {
    fn default() -> Self {
        Self {
            requested_mip_levels: None,
            generate_mipmaps: false,
            allow_reduction: true,
            desired_format: None,
            address_u: crate::rendering::texture_system::texture_base::TextureAddressMode::Wrap,
            address_v: crate::rendering::texture_system::texture_base::TextureAddressMode::Wrap,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{PendingTextureLoad, TextureDescriptorRequest, TextureLoadPriority, TextureLoader};
    use crate::core::WW3DFormat;
    use crate::rendering::texture_system::texture_base::TextureAddressMode;
    use ww3d_core::{W3dTextureInfoStruct, W3dTextureStruct};

    fn descriptor(name: &str, attrs: u16) -> W3dTextureStruct {
        let mut raw = [0u8; 256];
        raw[..name.len()].copy_from_slice(name.as_bytes());
        W3dTextureStruct {
            name: raw,
            texture_info: W3dTextureInfoStruct {
                attributes: attrs,
                animation_type: 0,
                frame_count: 0,
                frame_rate: 0.0,
            },
        }
    }

}
