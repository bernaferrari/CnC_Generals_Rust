////////////////////////////////////////////////////////////////////////////////
//                                                                            //
//  (c) 2001-2003 Electronic Arts Inc.                                       //
//                                                                            //
////////////////////////////////////////////////////////////////////////////////

//! Device-local texture residency and uploads of decoded archive entries.

use super::{MISSING_TEXTURE, RawTexture, TextureManager};
use crate::assets::archive::ArchiveFileSystem;
use anyhow::{Result, anyhow};
use std::collections::HashMap;
use std::sync::Arc;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::Weak;

/// GPU texture resource (wgpu handles: clones share one GPU resource)
#[derive(Clone)]
pub struct GPUTexture {
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
    pub sampler: wgpu::Sampler,
    pub width: u32,
    pub height: u32,
}

// The archive catalogue can outlive every renderer. Index the active devices
// weakly so retaining decoded files cannot pin an old device or its uploads.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Default)]
pub(in crate::assets) struct SharedUploads {
    devices: Arc<parking_lot::Mutex<Vec<Weak<DeviceUploads>>>>,
}

#[cfg(not(target_arch = "wasm32"))]
impl SharedUploads {
    fn for_device(&self, device: &wgpu::Device) -> Arc<DeviceUploads> {
        let mut devices = self.devices.lock();
        devices.retain(|owner| owner.strong_count() > 0);
        if let Some(pool) = devices
            .iter()
            .filter_map(Weak::upgrade)
            .find(|pool| pool.device == *device)
        {
            return pool;
        }
        let pool = Arc::new(DeviceUploads {
            device: device.clone(),
            textures: Default::default(),
        });
        devices.push(Arc::downgrade(&pool));
        pool
    }
}

#[cfg(not(target_arch = "wasm32"))]
struct DeviceUploads {
    device: wgpu::Device,
    // WW3DAssetManager::Release_Unused_Textures releases unreferenced entries.
    // Here the last manager clearing its local cache drops the resident texture.
    textures: parking_lot::Mutex<HashMap<String, Weak<GPUTexture>>>,
}

#[cfg(not(target_arch = "wasm32"))]
impl DeviceUploads {
    fn get_or_upload(
        &self,
        key: &str,
        upload: impl FnOnce() -> Result<GPUTexture>,
    ) -> Result<Arc<GPUTexture>> {
        if let Some(texture) = self.textures.lock().get(key).and_then(Weak::upgrade) {
            return Ok(texture);
        }
        // Never hold the index across a GPU call. Concurrent publishers adopt
        // the same winner, even if both began uploading before it was ready.
        let texture = Arc::new(upload()?);
        let mut textures = self.textures.lock();
        let slot = textures.entry(key.to_owned()).or_default();
        if let Some(winner) = slot.upgrade() {
            return Ok(winner);
        }
        *slot = Arc::downgrade(&texture);
        Ok(texture)
    }
}

/// Device resources used by all uploads admitted on this renderer. Even
/// sampler creation happens outside the application asset lock on first use.
struct UploadDevice {
    device: wgpu::Device,
    queue: wgpu::Queue,
    sampler: std::sync::OnceLock<wgpu::Sampler>,
}

impl UploadDevice {
    fn sampler(&self) -> &wgpu::Sampler {
        self.sampler.get_or_init(|| {
            self.device.create_sampler(&wgpu::SamplerDescriptor {
                address_mode_u: wgpu::AddressMode::Repeat,
                address_mode_v: wgpu::AddressMode::Repeat,
                address_mode_w: wgpu::AddressMode::Repeat,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Nearest,
                mipmap_filter: wgpu::MipmapFilterMode::Nearest,
                ..Default::default()
            })
        })
    }
}

/// One selected payload and device, analogous to the WW3D texture load task.
/// Clear or device replacement detaches the handle. A late result can only
/// fill this entry, never a new entry with the same requested name.
pub(crate) struct TextureUpload {
    target: Arc<UploadDevice>,
    raw: Arc<RawTexture>,
    #[cfg(not(target_arch = "wasm32"))]
    shared: Option<(Arc<DeviceUploads>, String)>,
    resident: once_cell::sync::OnceCell<Arc<GPUTexture>>,
}

impl TextureUpload {
    pub(crate) fn resolve(&self) -> Result<&GPUTexture> {
        let texture = self.resident.get_or_try_init(|| {
            let upload = || {
                TextureManager::create_gpu_texture(
                    &self.target.device,
                    &self.target.queue,
                    &self.raw,
                    self.target.sampler(),
                )
            };
            #[cfg(not(target_arch = "wasm32"))]
            if let Some((pool, key)) = &self.shared {
                return pool.get_or_upload(key, upload);
            }
            upload().map(Arc::new)
        })?;
        Ok(texture.as_ref())
    }
}

/// Switching devices drops this manager's handles together, leaving decoded
/// archive data and other managers' live uploads available for reuse.
pub(super) struct DeviceTextures {
    target: Arc<UploadDevice>,
    textures: HashMap<String, Arc<TextureUpload>>,
}

impl DeviceTextures {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        Self {
            target: Arc::new(UploadDevice {
                device: device.clone(),
                queue: queue.clone(),
                sampler: Default::default(),
            }),
            textures: HashMap::new(),
        }
    }

    pub(super) fn clear_non_defaults(&mut self) {
        self.textures.retain(|name, _| name.starts_with("default_"));
    }

    pub(super) fn resident_count(&self) -> usize {
        self.textures
            .values()
            .filter(|entry| entry.resident.get().is_some())
            .count()
    }
}

impl TextureManager {
    /// Initialize with default textures
    pub fn init(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) -> Result<()> {
        let gpu = Self::prepare_device(&mut self.gpu, device, queue);
        // The historical default_white key holds the conspicuous magenta
        // missing-art marker from WW3D2/missingtexture.cpp.
        for raw in [
            RawTexture::solid_color(MISSING_TEXTURE.into(), 64, 64, [255, 0, 255, 255]),
            RawTexture::solid_color("default_green".into(), 64, 64, [100, 150, 50, 255]),
            RawTexture::checkerboard(
                "default_checkerboard".into(),
                64,
                64,
                [200, 200, 200, 255],
                [100, 100, 100, 255],
            ),
        ] {
            let raw = Arc::new(raw);
            let upload = Arc::new(TextureUpload {
                target: gpu.target.clone(),
                raw: raw.clone(),
                #[cfg(not(target_arch = "wasm32"))]
                shared: None,
                resident: Default::default(),
            });
            upload.resolve()?;
            gpu.textures.insert(raw.name.clone(), upload);
            self.raw_cache.insert(raw.name.clone(), raw);
        }
        Ok(())
    }

    /// Load texture from BIG archive - C++ WW3DAssetManager::Get_Texture equivalent
    pub async fn load_texture(
        &mut self,
        archive_system: &mut ArchiveFileSystem,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        texture_name: &str,
    ) -> Result<&GPUTexture> {
        self.load_texture_sync(archive_system, device, queue, texture_name)
    }

    pub fn load_texture_sync(
        &mut self,
        archive_system: &mut ArchiveFileSystem,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        texture_name: &str,
    ) -> Result<&GPUTexture> {
        let key = self.ensure_raw_texture_cached_sync(archive_system, texture_name, None)?;
        if key == MISSING_TEXTURE || self.known_missing_textures.contains_key(&key) {
            if self.gpu.as_ref().is_none_or(|gpu| {
                gpu.target.device != *device || !gpu.textures.contains_key(MISSING_TEXTURE)
            }) {
                self.init(device, queue)?;
            }
            return self
                .get_default_texture()
                .ok_or_else(|| anyhow!("Missing fallback texture"));
        }
        self.upload_cached(device, queue, key)
    }

    /// Upload a cached raw texture once. Strict callers never receive a fallback.
    pub fn gpu_texture_for_cached_raw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        texture_name: &str,
    ) -> Result<&GPUTexture> {
        let key = self.cached_key(texture_name)?;
        self.upload_cached(device, queue, key)
    }

    fn cached_key(&self, name: &str) -> Result<String> {
        let key = Self::normalize_texture_lookup_key(name);
        if self.known_missing_textures.contains_key(&key) || !self.raw_cache.contains_key(&key) {
            return Err(anyhow!("Raw texture '{name}' is not cached"));
        }
        Ok(key)
    }

    /// Select a cache entry without issuing GPU work. Resolve after dropping
    /// the asset manager guard, even when another consumer is uploading it.
    pub(in crate::assets) fn prepare_texture_upload(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        name: &str,
    ) -> Result<Arc<TextureUpload>> {
        let key = self.cached_key(name)?;
        self.upload_entry(device, queue, key).cloned()
    }

    fn upload_cached(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        key: String,
    ) -> Result<&GPUTexture> {
        if self
            .gpu
            .as_ref()
            .is_some_and(|gpu| gpu.target.device != *device)
        {
            self.init(device, queue)?;
        }
        self.upload_entry(device, queue, key)?.resolve()
    }

    fn upload_entry(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        key: String,
    ) -> Result<&Arc<TextureUpload>> {
        use std::collections::hash_map::Entry;
        let gpu = Self::prepare_device(&mut self.gpu, device, queue);
        let entry = match gpu.textures.entry(key) {
            Entry::Occupied(hit) => return Ok(hit.into_mut()),
            Entry::Vacant(entry) => entry,
        };
        let raw = self
            .raw_cache
            .get(entry.key())
            .ok_or_else(|| anyhow!("Raw texture '{}' not cached after load", entry.key()))?;
        #[cfg(not(target_arch = "wasm32"))]
        let shared = self
            .shared
            .as_ref()
            .zip(self.shared_keys.get(entry.key()))
            .map(|(content, id)| (content.texture_uploads.for_device(device), id.clone()));
        Ok(entry.insert(Arc::new(TextureUpload {
            target: gpu.target.clone(),
            raw: raw.clone(),
            #[cfg(not(target_arch = "wasm32"))]
            shared,
            resident: Default::default(),
        })))
    }

    /// The missing-art marker is available after initialization or the first fallback.
    pub fn get_default_texture(&self) -> Option<&GPUTexture> {
        self.gpu
            .as_ref()?
            .textures
            .get(MISSING_TEXTURE)?
            .resident
            .get()
            .map(Arc::as_ref)
    }

    fn prepare_device<'a>(
        gpu: &'a mut Option<DeviceTextures>,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> &'a mut DeviceTextures {
        if gpu
            .as_ref()
            .is_some_and(|cache| cache.target.device != *device)
        {
            *gpu = None;
        }
        gpu.get_or_insert_with(|| DeviceTextures::new(device, queue))
    }

    fn create_gpu_texture(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        raw: &RawTexture,
        sampler: &wgpu::Sampler,
    ) -> Result<GPUTexture> {
        let texture = if let Some(compression) = raw.dds_compression {
            ww3d_renderer_3d::texture_system::upload_dds_levels(
                device,
                queue,
                &raw.name,
                raw.width,
                raw.height,
                raw.dds_levels.len() as u32,
                compression,
                |level| raw.dds_level(level),
            )
            .map_err(|e| anyhow!("DDS upload for '{}': {e}", raw.name))?
        } else {
            Self::upload_rgba(device, queue, &raw.name, raw.width, raw.height, &raw.data)?
        };
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        Ok(GPUTexture {
            texture,
            view,
            sampler: sampler.clone(),
            width: raw.width,
            height: raw.height,
        })
    }

    fn upload_rgba(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        name: &str,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Result<wgpu::Texture> {
        let expected_size = (width as usize)
            .saturating_mul(height as usize)
            .saturating_mul(4);
        if rgba.len() < expected_size {
            return Err(anyhow!(
                "Texture '{}' RGBA payload too small: expected {}, got {}",
                name,
                expected_size,
                rgba.len()
            ));
        }

        let texture_size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };

        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(name),
            size: texture_size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });

        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                aspect: wgpu::TextureAspect::All,
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
            },
            &rgba[..expected_size],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * width),
                rows_per_image: Some(height),
            },
            texture_size,
        );

        Ok(texture)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ww3d_assets::image::dds::DdsCompression;
    use ww3d_renderer_3d::rendering::texture_system::image_upload_format::image_format_to_wgpu;

    #[test]
    fn dds_compression_maps_to_bc_formats() {
        assert_eq!(
            image_format_to_wgpu(DdsCompression::Dxt1.format()),
            wgpu::TextureFormat::Bc1RgbaUnorm
        );
        assert_eq!(
            image_format_to_wgpu(DdsCompression::Dxt3.format()),
            wgpu::TextureFormat::Bc2RgbaUnorm
        );
        assert_eq!(
            image_format_to_wgpu(DdsCompression::Dxt5.format()),
            wgpu::TextureFormat::Bc3RgbaUnorm
        );
    }

    fn texture_device(instance: &wgpu::Instance) -> (wgpu::Device, wgpu::Queue) {
        let adapter =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
                .expect("texture cache regression requires a GPU adapter");
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
            .expect("texture cache regression requires a device")
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn overlapping_uploads_adopt_the_first_published_texture() {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::all(),
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let (device, queue) = texture_device(&instance);
        let pool = SharedUploads::default().for_device(&device);
        let mut manager = TextureManager::new();
        manager.init(&device, &queue).unwrap();
        let texture = manager.get_default_texture().unwrap();
        // Interleave the two publishers deterministically during the GPU call.
        let mut winner = None;
        let late = pool
            .get_or_upload("same", || {
                winner = Some(pool.get_or_upload("same", || Ok(texture.clone()))?);
                Ok(texture.clone())
            })
            .unwrap();
        assert!(Arc::ptr_eq(&late, &winner.unwrap()));
        let hit = pool
            .get_or_upload("same", || panic!("repeated upload"))
            .unwrap();
        assert!(Arc::ptr_eq(&late, &hit));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn archive_uploads_follow_each_live_device_and_release_unused_textures() {
        const NAME: &str = "skin.dds";
        const KEY: &str = "retail.big\0Art/Textures/skin.dds\0skin.dds";
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::all(),
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let (a, qa) = texture_device(&instance);
        let (b, qb) = texture_device(&instance);
        let content = crate::assets::ww3d_asset_manager::SharedRetailContent::default();
        let raw = Arc::new(RawTexture::solid_color(
            NAME.into(),
            4,
            4,
            [10, 20, 30, 255],
        ));
        content.publish_retail_texture_raw(KEY, raw.clone());
        let manager = || {
            let mut manager = TextureManager::new();
            manager.shared = Some(content.clone());
            manager
                .raw_cache
                .insert(NAME.into(), content.retail_texture_raw(KEY).unwrap());
            manager.shared_keys.insert(NAME.into(), KEY.into());
            manager
        };
        let upload = |manager: &mut TextureManager, device: &wgpu::Device, queue: &wgpu::Queue| {
            manager
                .gpu_texture_for_cached_raw(device, queue, "SKIN.DDS")
                .unwrap();
            Arc::downgrade(
                manager.gpu.as_ref().unwrap().textures[NAME]
                    .resident
                    .get()
                    .unwrap(),
            )
        };
        let mut first = manager();
        let mut second = manager();
        let mut third = manager();
        let on_a = upload(&mut first, &a, &qa);
        let pool_a = Arc::downgrade(
            &first.gpu.as_ref().unwrap().textures[NAME]
                .shared
                .as_ref()
                .unwrap()
                .0,
        );
        let on_b = upload(&mut second, &b, &qb);
        assert_ne!(
            on_a.upgrade().unwrap().texture,
            on_b.upgrade().unwrap().texture
        );
        // An intervening upload on B must not evict A's live entry.
        assert!(on_a.ptr_eq(&upload(&mut third, &a, &qa)));
        assert!(on_b.ptr_eq(&upload(&mut first, &b, &qb)));
        assert!(on_a.upgrade().is_some());
        third.clear_cache();
        assert!(on_a.upgrade().is_none());
        drop(third);
        assert!(pool_a.upgrade().is_none());

        // A fresh loose-file load must not pick up the old BIG binding.
        first.clear_cache();
        first.raw_cache.insert(
            NAME.into(),
            Arc::new(RawTexture::solid_color(NAME.into(), 4, 4, [0, 0, 0, 255])),
        );
        assert!(!on_b.ptr_eq(&upload(&mut first, &b, &qb)));
        assert!(on_b.upgrade().is_some());
        second.clear_cache();
        assert!(on_b.upgrade().is_none());
        assert!(Arc::ptr_eq(&raw, &content.retail_texture_raw(KEY).unwrap()));
    }

    #[test]
    fn detached_upload_follows_its_payload_across_clear_and_device_change() {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::all(),
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let (a, qa) = texture_device(&instance);
        let (b, qb) = texture_device(&instance);
        let key = "unit.tga";
        let mut manager = TextureManager::new();
        let raw = Arc::new(RawTexture::solid_color(key.into(), 4, 4, [1, 2, 3, 4]));
        manager.raw_cache.insert(key.into(), raw.clone());
        let old = manager
            .prepare_texture_upload(&a, &qa, " UNIT.TGA ")
            .unwrap();
        let same = manager.prepare_texture_upload(&a, &qa, key).unwrap();
        assert!(Arc::ptr_eq(&old, &same));
        assert!(Arc::ptr_eq(&raw, &old.raw));
        assert!(old.target.sampler.get().is_none());
        assert_eq!(manager.get_cache_stats(), (1, 0));

        manager.clear_cache();
        assert!(manager.prepare_texture_upload(&a, &qa, key).is_err());
        let new = RawTexture::solid_color(key.into(), 8, 4, [5, 6, 7, 8]);
        manager.raw_cache.insert(key.into(), Arc::new(new));
        let current = manager.prepare_texture_upload(&a, &qa, key).unwrap();
        assert_eq!(old.resolve().unwrap().width, 4);
        assert_eq!(manager.get_cache_stats(), (1, 0));
        assert_eq!(current.resolve().unwrap().width, 8);
        assert_eq!(manager.get_cache_stats(), (1, 1));
        assert_eq!(
            old.resolve().unwrap().texture,
            same.resolve().unwrap().texture
        );

        let other = manager.prepare_texture_upload(&b, &qb, key).unwrap();
        assert_eq!(manager.get_cache_stats(), (1, 0));
        drop(manager);
        assert_ne!(
            current.resolve().unwrap().texture,
            other.resolve().unwrap().texture
        );
        assert_ne!(
            current.resolve().unwrap().sampler,
            other.resolve().unwrap().sampler
        );
    }

    #[test]
    fn cached_dds_upload_is_shared_without_copying_raw_levels() {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::all(),
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let (device, queue) = texture_device(&instance);
        let mut cold = TextureManager::new();
        let mut archive = ArchiveFileSystem::new();
        assert!(cold.get_default_texture().is_none());
        let fallback = cold
            .load_texture_sync(&mut archive, &device, &queue, "None")
            .unwrap()
            .texture
            .clone();
        assert_eq!(cold.get_default_texture().unwrap().texture, fallback);
        assert_eq!(cold.get_cache_stats(), (3, 3));
        assert_eq!(
            cold.load_texture_sync(&mut archive, &device, &queue, "absent-test.dds")
                .unwrap()
                .texture,
            fallback
        );
        assert!(
            cold.gpu_texture_for_cached_raw(&device, &queue, "absent-test.dds")
                .is_err()
        );

        let mut manager = TextureManager::new();
        let mut raw = RawTexture::new("skin.dds".into());
        raw.width = 8;
        raw.height = 8;
        raw.dds_compression = Some(DdsCompression::Dxt1);
        raw.data = vec![0; 40];
        raw.dds_levels = vec![(0, 32), (32, 8)];
        let blocks = raw.data.as_ptr();
        manager.raw_cache.insert("skin.dds".into(), Arc::new(raw));
        let first = manager
            .gpu_texture_for_cached_raw(&device, &queue, "skin.dds")
            .unwrap()
            .texture
            .clone();
        let second = &manager
            .gpu_texture_for_cached_raw(&device, &queue, "SKIN.DDS")
            .unwrap()
            .texture;
        assert_eq!(&first, second);
        assert_eq!(first.mip_level_count(), 2);
        assert_eq!(first.format(), wgpu::TextureFormat::Rgba8Unorm);
        assert_eq!(manager.raw_cache["skin.dds"].data.as_ptr(), blocks);
        assert_eq!(manager.get_cache_stats().1, 1);
        let sampler = manager.gpu.as_ref().unwrap().textures["skin.dds"]
            .resolve()
            .unwrap()
            .sampler
            .clone();
        manager.init(&device, &queue).unwrap();
        assert_eq!(sampler, manager.get_default_texture().unwrap().sampler);
        assert_ne!(first, manager.get_default_texture().unwrap().texture);
        let (other, other_queue) = texture_device(&instance);
        let rebuilt = manager
            .gpu_texture_for_cached_raw(&other, &other_queue, "skin.dds")
            .unwrap();
        assert_ne!(first, rebuilt.texture);
        assert_ne!(sampler, manager.get_default_texture().unwrap().sampler);
        assert_eq!(manager.raw_cache["skin.dds"].data.as_ptr(), blocks);
        assert!(
            manager
                .gpu_texture_for_cached_raw(&device, &queue, "missing.dds")
                .is_err()
        );
    }
}
