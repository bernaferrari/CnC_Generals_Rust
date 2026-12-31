////////////////////////////////////////////////////////////////////////////////
//                                                                            //
//  (c) 2001-2003 Electronic Arts Inc.                                       //
//                                                                            //
////////////////////////////////////////////////////////////////////////////////

// Texture loading system for real C&C assets

use crate::assets::archive::ArchiveFileSystem;
use anyhow::{Result, anyhow};
use log::{debug, warn};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::Weak;
use ww3d_assets::image::dds::{
    DdsCompression, DdsTextureType, decode_dxt1, decode_dxt3, decode_dxt5, load_dds_from_memory,
};
use ww3d_assets::image::tga::load_tga_from_memory;
#[cfg(test)]
use ww3d_renderer_3d::rendering::texture_system::image_upload_format::image_format_to_wgpu;

/// Texture formats supported by C&C Generals
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy)]
pub enum TextureFormat {
    TGA,
    DDS,
    BMP,
    JPG,
    PNG,
    Unknown,
}

impl TextureFormat {
    pub fn from_filename(filename: &str) -> Self {
        let filename_lower = filename.to_lowercase();
        if filename_lower.ends_with(".tga") {
            TextureFormat::TGA
        } else if filename_lower.ends_with(".dds") {
            TextureFormat::DDS
        } else if filename_lower.ends_with(".bmp") {
            TextureFormat::BMP
        } else if filename_lower.ends_with(".jpg") || filename_lower.ends_with(".jpeg") {
            TextureFormat::JPG
        } else if filename_lower.ends_with(".png") {
            TextureFormat::PNG
        } else {
            TextureFormat::Unknown
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub struct RawTexture {
    pub name: String,
    pub width: u32,
    pub height: u32,
    #[serde(with = "serde_bytes")]
    pub data: Vec<u8>,
    pub format: TextureFormat,
    pub has_alpha: bool,
    pub dds_compression: Option<DdsCompression>,
    /// Byte ranges of authored DDS levels in `data`.
    pub dds_levels: Vec<(u32, u32)>,
}

impl RawTexture {
    /// Borrow one authored compressed mip level.
    pub fn dds_level(&self, level: u32) -> Option<&[u8]> {
        let &(offset, size) = self.dds_levels.get(level as usize)?;
        let start = offset as usize;
        self.data.get(start..start.checked_add(size as usize)?)
    }

    pub fn new(name: String) -> Self {
        Self {
            name,
            width: 0,
            height: 0,
            data: Vec::new(),
            format: TextureFormat::Unknown,
            has_alpha: false,
            dds_compression: None,
            dds_levels: Vec::new(),
        }
    }

    /// Create a solid color texture
    pub fn solid_color(name: String, width: u32, height: u32, color: [u8; 4]) -> Self {
        let pixel_count = (width * height) as usize;
        let mut data = Vec::with_capacity(pixel_count * 4);

        for _ in 0..pixel_count {
            data.extend_from_slice(&color);
        }

        Self {
            name,
            width,
            height,
            data,
            format: TextureFormat::Unknown,
            has_alpha: color[3] < 255,
            dds_compression: None,
            dds_levels: Vec::new(),
        }
    }

    /// Create checkerboard pattern texture
    pub fn checkerboard(
        name: String,
        width: u32,
        height: u32,
        color1: [u8; 4],
        color2: [u8; 4],
    ) -> Self {
        let mut data = Vec::with_capacity((width * height * 4) as usize);
        let square_size = 8;

        for y in 0..height {
            for x in 0..width {
                let square_x = x / square_size;
                let square_y = y / square_size;
                let color = if (square_x + square_y) % 2 == 0 {
                    color1
                } else {
                    color2
                };
                data.extend_from_slice(&color);
            }
        }

        Self {
            name,
            width,
            height,
            data,
            format: TextureFormat::Unknown,
            has_alpha: color1[3] < 255 || color2[3] < 255,
            dds_compression: None,
            dds_levels: Vec::new(),
        }
    }
}

/// GPU texture resource (wgpu handles: clones share one GPU resource)
#[derive(Clone)]
pub struct GPUTexture {
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
    pub sampler: wgpu::Sampler,
    pub width: u32,
    pub height: u32,
}

const MISSING_TEXTURE: &str = "default_white";

// The archive catalogue can outlive every renderer. Index the active devices
// weakly so retaining decoded files cannot pin an old device or its uploads.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Default)]
pub(super) struct SharedUploads {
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
struct DeviceTextures {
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
}

/// Texture manager for loading and caching textures.
pub struct TextureManager {
    localized_root: String,
    packages: super::models::packages::Packages,
    /// Cache of loaded raw textures
    raw_cache: HashMap<String, Arc<RawTexture>>,
    /// Host-shared archive textures; None when no host channel is installed.
    shared: Option<crate::assets::ww3d_asset_manager::SharedRetailContent>,
    /// texture key -> shared archive-entry key for textures adopted/published.
    shared_keys: HashMap<String, String>,
    gpu: Option<DeviceTextures>,
    /// Instance-owned missing-texture diagnostics (release-candidate path).
    pub missing_assets: crate::release_candidate::MissingAssetDiagnostics,
    /// Compact diagnostics for unresolved texture lookups.
    missing_texture_total: usize,
    missing_texture_counts: HashMap<String, usize>,
    /// Negative lookup keys with the original texture request names.
    known_missing_textures: HashMap<String, String>,
}

/// Standalone conversion uses the default retail language.
pub fn texture_candidate_paths(requested_name: &str) -> Vec<String> {
    texture_paths_in(requested_name, "Data/English/Art/Textures/")
}

fn texture_paths_in(requested_name: &str, localized_root: &str) -> Vec<String> {
    fn push_unique_case_insensitive(
        items: &mut Vec<String>,
        seen: &mut HashSet<String>,
        value: String,
    ) {
        if seen.insert(value.to_ascii_lowercase()) {
            items.push(value);
        }
    }

    let normalized = requested_name
        .trim()
        .replace('\\', "/")
        .trim_start_matches("./")
        .to_string();
    if normalized.is_empty() {
        return Vec::new();
    }

    let file_part = match normalized.rsplit_once('/') {
        Some((_, file)) if !file.is_empty() => file,
        _ => normalized.as_str(),
    };

    let ext_hint = match file_part.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => Some(ext.to_ascii_lowercase()),
        _ => None,
    };

    fn swap_texture_extension(path: &str) -> Option<String> {
        let (stem, ext) = path.rsplit_once('.')?;
        if stem.is_empty() {
            return None;
        }
        if ext.eq_ignore_ascii_case("tga") {
            return Some(format!("{stem}.dds"));
        }
        if ext.eq_ignore_ascii_case("dds") {
            return Some(format!("{stem}.tga"));
        }
        None
    }

    let mut candidates = Vec::new();
    let mut seen_candidates = HashSet::new();

    // C++ parity: always probe the authored name first.
    push_unique_case_insensitive(&mut candidates, &mut seen_candidates, normalized.clone());
    if let Some(swapped) = swap_texture_extension(&normalized) {
        push_unique_case_insensitive(&mut candidates, &mut seen_candidates, swapped);
    }

    let is_known_texture_ext = matches!(
        ext_hint.as_deref(),
        Some("dds") | Some("tga") | Some("bmp") | Some("jpg") | Some("jpeg") | Some("png")
    );
    if is_known_texture_ext {
        for prefix in [localized_root, "Art/Textures/"] {
            let candidate = format!("{prefix}{normalized}");
            push_unique_case_insensitive(&mut candidates, &mut seen_candidates, candidate);
            if let Some(swapped) = swap_texture_extension(&format!("{prefix}{normalized}")) {
                push_unique_case_insensitive(&mut candidates, &mut seen_candidates, swapped);
            }
        }
    }

    candidates
}

impl Default for TextureManager {
    fn default() -> Self {
        Self::new()
    }
}

impl TextureManager {
    pub(crate) fn for_game() -> Self {
        Self { packages: super::models::packages::Packages::discover(), ..Self::new() }
    }

    /// Bind the immutable search root before any raw or GPU textures are cached.
    pub(super) fn for_game_language(language: &str) -> Self {
        let mut manager = Self::for_game();
        if !language.trim().is_empty() {
            manager.localized_root = format!("Data/{}/Art/Textures/", language.trim());
        }
        manager
    }

    #[cfg(any(test, gpui_menu_native))]
    pub(super) fn menu_texture_paths(&self, stem: &str) -> [(String, image::ImageFormat); 4] {
        use image::ImageFormat::{Dds, Tga};
        // Menu pages prefer the localized TGA, then localized DDS. The
        // base-game fallback keeps the existing DDS-first order.
        [
            (format!("{}{stem}.tga", self.localized_root), Tga),
            (format!("{}{stem}.dds", self.localized_root), Dds),
            (format!("Art/Textures/{stem}.dds"), Dds),
            (format!("Art/Textures/{stem}.tga"), Tga),
        ]
    }

    fn normalize_texture_lookup_key(texture_name: &str) -> String {
        texture_name.trim().to_ascii_lowercase()
    }

    pub fn new() -> Self {
        Self {
            localized_root: "Data/English/Art/Textures/".into(),
            packages: Default::default(),
            raw_cache: HashMap::new(),
            shared: crate::assets::ww3d_asset_manager::SharedRetailContent::for_current_application(),
            shared_keys: HashMap::new(),
            gpu: None,
            missing_assets: Default::default(),
            missing_texture_total: 0,
            missing_texture_counts: HashMap::new(),
            known_missing_textures: HashMap::new(),
        }
    }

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
    pub(super) fn prepare_texture_upload(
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
        if self.gpu.as_ref().is_some_and(|gpu| gpu.target.device != *device) {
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
        let raw = self.raw_cache.get(entry.key())
            .ok_or_else(|| anyhow!("Raw texture '{}' not cached after load", entry.key()))?;
        #[cfg(not(target_arch = "wasm32"))]
        let shared = self.shared.as_ref().zip(self.shared_keys.get(entry.key()))
            .map(|(content, id)| (content.texture_uploads.for_device(device), id.clone()));
        Ok(entry.insert(Arc::new(TextureUpload {
            target: gpu.target.clone(),
            raw: raw.clone(),
            #[cfg(not(target_arch = "wasm32"))]
            shared,
            resident: Default::default(),
        })))
    }

    pub fn prime_raw_texture_sync(
        &mut self,
        archive_system: &mut ArchiveFileSystem,
        texture_name: &str,
    ) -> Result<()> {
        let _ = self.ensure_raw_texture_cached_sync(archive_system, texture_name, None)?;
        Ok(())
    }

    pub(super) fn ensure_raw_texture_cached_sync(
        &mut self,
        archive_system: &mut ArchiveFileSystem,
        texture_name: &str,
        mut dirs: Option<&mut super::archive::TextureDirectories>,
    ) -> Result<String> {
        let requested_name = texture_name.trim();
        if requested_name.is_empty() || requested_name.eq_ignore_ascii_case("none") {
            return Ok(MISSING_TEXTURE.to_owned());
        }

        let texture_key = Self::normalize_texture_lookup_key(requested_name);
        if self.raw_cache.contains_key(&texture_key)
            || self.known_missing_textures.contains_key(&texture_key)
        {
            return Ok(texture_key);
        }

        debug!("Loading raw texture from archive: {}", requested_name);
        let mut last_error = None;
        let candidates = texture_paths_in(requested_name, &self.localized_root);
        let package = self.packages.entry("texture", &texture_key, || {
            // Share directory probes with the subsequent read on a package miss.
            super::models::packages::origin_with_local(archive_system, &candidates, |name| {
                match dirs.as_deref_mut() {
                    Some(dirs) => archive_system.resolve_texture(name, dirs),
                    None => archive_system.resolve_local_file(name),
                }
            })
        });
        if let Some(raw) = package.as_ref().and_then(|entry| entry.read::<RawTexture>()) {
            self.raw_cache.insert(texture_key.clone(), Arc::new(raw));
            return Ok(texture_key);
        }
        if self.packages.offline {
            // Bulk conversion stores physical filenames. An effect can ask
            // for a TGA when the shipped file is a DDS (and vice versa).
            let mut tried = HashSet::from([texture_key.clone()]);
            for path in &candidates {
                let key = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
                if !tried.insert(key.clone()) {
                    continue;
                }
                if let Some(mut raw) = self.packages.entry("texture", &key, || None)
                    .and_then(|entry| entry.read::<RawTexture>())
                {
                    raw.name = requested_name.to_owned();
                    self.raw_cache.insert(texture_key.clone(), Arc::new(raw));
                    return Ok(texture_key);
                }
            }
            debug!("GLB texture missing: {requested_name}");
            self.cache_missing_fallback(&texture_key, requested_name);
            return Ok(texture_key);
        }
        for candidate in candidates {
            let shared_key = self.shared.as_ref().and_then(|_| {
                archive_system
                    .get_archive_filename_for_file(&candidate)
                    .map(|archive| format!("{archive}\u{0}{candidate}\u{0}{requested_name}"))
            });
            if let (Some(shared), Some(key)) = (self.shared.as_ref(), shared_key.as_ref())
                && let Some(raw) = shared.retail_texture_raw(key)
            {
                self.raw_cache.insert(texture_key.clone(), raw);
                self.shared_keys.insert(texture_key.clone(), key.clone());
                self.known_missing_textures.remove(&texture_key);
                return Ok(texture_key);
            }
            let read = match dirs.as_deref_mut() {
                Some(dirs) => archive_system.open_texture(&candidate, dirs),
                None => archive_system.open_file_sync(&candidate),
            };
            let texture_data = match read {
                Ok(data) => data,
                Err(err) => {
                    last_error = Some((candidate, err));
                    continue;
                }
            };

            let format = TextureFormat::from_filename(&candidate);
            let parse_result = match format {
                TextureFormat::TGA => self.parse_tga(&texture_data, requested_name.to_string()),
                TextureFormat::DDS => self.parse_dds(&texture_data, requested_name.to_string()),
                TextureFormat::BMP => self.parse_bmp(&texture_data, requested_name.to_string()),
                _ => {
                    warn!(
                        "Unsupported texture format for '{}', using fallback",
                        requested_name
                    );
                    self.cache_missing_fallback(&texture_key, requested_name);
                    return Ok(texture_key);
                }
            };

            match parse_result {
                Ok(raw_texture) => {
                    if let Some(entry) = package.as_ref() {
                        entry.store(&raw_texture);
                    }
                    let mut raw_texture = Arc::new(raw_texture);
                    if let (Some(shared), Some(key)) = (self.shared.as_ref(), shared_key) {
                        raw_texture = shared.publish_retail_texture_raw(&key, raw_texture);
                        self.shared_keys.insert(texture_key.clone(), key);
                    }
                    self.raw_cache.insert(texture_key.clone(), raw_texture);
                    self.known_missing_textures.remove(&texture_key);
                    return Ok(texture_key);
                }
                Err(err) => {
                    warn!(
                        "Texture parse failed for '{}' from '{}': {}",
                        requested_name, candidate, err
                    );
                    last_error = Some((candidate, anyhow!("{}", err)));
                }
            }
        }

        if let Some((candidate, err)) = last_error {
            warn!(
                "Texture '{}' could not be loaded from '{}': {}",
                requested_name, candidate, err
            );
        }
        self.cache_missing_fallback(&texture_key, requested_name);
        Ok(texture_key)
    }

    fn cache_missing_fallback(&mut self, texture_key: &str, requested_name: &str) {
        if !self.known_missing_textures.contains_key(texture_key) {
            self.known_missing_textures
                .insert(texture_key.to_owned(), requested_name.to_owned());
            self.record_missing_texture(requested_name);
        }
    }

    fn record_missing_texture(&mut self, requested_name: &str) {
        self.missing_texture_total += 1;
        let key = requested_name.to_ascii_lowercase();
        let entry = self.missing_texture_counts.entry(key.clone()).or_insert(0);
        *entry += 1;

        // Production missing-asset diagnostic (no silent gameplay assumption).
        self.missing_assets.note_missing_texture(requested_name);

        // Keep logs compact: emit detailed misses only for first occurrences.
        if self.missing_texture_total <= 16 {
            warn!(
                "Missing texture fallback: '{}' (total_misses={}, unique={})",
                requested_name,
                self.missing_texture_total,
                self.missing_texture_counts.len()
            );
            return;
        }

        // Periodic compact summary for long runs.
        if self.missing_texture_total.is_multiple_of(64) {
            let mut top: Vec<(&String, &usize)> = self.missing_texture_counts.iter().collect();
            top.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
            let summary: Vec<String> = top
                .into_iter()
                .take(8)
                .map(|(name, count)| format!("{name}({count})"))
                .collect();
            warn!(
                "Missing texture summary: total_misses={}, unique={}, top={:?}",
                self.missing_texture_total,
                self.missing_texture_counts.len(),
                summary
            );
        }
    }

    /// C++ parity: texture lookup is resolved per request using exact candidate paths.
    /// This method remains as a compatibility hook and does not prebuild an archive index.
    pub fn warmup_texture_path_index(&mut self, archive_system: &ArchiveFileSystem) -> usize {
        let _ = archive_system;
        0
    }

    /// The missing-art marker is available after initialization or the first fallback.
    pub fn get_default_texture(&self) -> Option<&GPUTexture> {
        self.gpu
            .as_ref()?
            .textures
            .get(MISSING_TEXTURE)?
            .resident.get().map(Arc::as_ref)
    }

    /// Get cached raw texture data if available.
    pub fn get_raw_texture(&self, texture_name: &str) -> Option<&RawTexture> {
        let texture_key = Self::normalize_texture_lookup_key(texture_name);
        self.raw_cache.get(&texture_key).map(|raw| &**raw)
    }

    /// The cached raw texture handle (shared across engines when adopted).
    pub fn get_raw_texture_shared(&self, texture_name: &str) -> Option<Arc<RawTexture>> {
        let texture_key = Self::normalize_texture_lookup_key(texture_name);
        self.raw_cache.get(&texture_key).cloned()
    }

    pub fn is_known_missing_texture(&self, texture_name: &str) -> bool {
        let texture_key = Self::normalize_texture_lookup_key(texture_name);
        self.known_missing_textures.contains_key(&texture_key)
    }

    pub(crate) fn known_missing_texture_names(&self) -> impl Iterator<Item = &str> {
        self.known_missing_textures.values().map(String::as_str)
    }

    /// Total times a missing texture fallback was recorded (production diagnostic).
    pub fn missing_texture_total(&self) -> usize {
        self.missing_texture_total
    }

    /// Record a missing texture via the same production fallback path (for verification).
    pub fn record_missing_texture_for_verification(&mut self, requested_name: &str) {
        let key = requested_name.to_ascii_lowercase();
        self.cache_missing_fallback(&key, requested_name);
    }

    fn prepare_device<'a>(
        gpu: &'a mut Option<DeviceTextures>,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> &'a mut DeviceTextures {
        if gpu.as_ref().is_some_and(|cache| cache.target.device != *device) {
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
                device, queue, &raw.name, raw.width, raw.height, raw.dds_levels.len() as u32,
                compression, |level| raw.dds_level(level),
            ).map_err(|e| anyhow!("DDS upload for '{}': {e}", raw.name))?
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

    fn parse_tga(&self, data: &[u8], name: String) -> Result<RawTexture> {
        debug!("Parsing TGA texture: {}", name);

        let tga = load_tga_from_memory(data).map_err(|e| anyhow!("TGA parse error: {}", e))?;

        Ok(RawTexture {
            name,
            width: tga.width,
            height: tga.height,
            data: tga.data,
            format: TextureFormat::TGA,
            has_alpha: tga.bits_per_pixel == 32,
            dds_compression: None,
            dds_levels: Vec::new(),
        })
    }

    fn parse_dds(&self, data: &[u8], name: String) -> Result<RawTexture> {
        debug!("Parsing DDS texture: {}", name);

        let dds = load_dds_from_memory(data).map_err(|e| anyhow!("DDS parse error: {}", e))?;

        if dds.texture_type != DdsTextureType::Texture2D {
            return Err(anyhow!("DDS is not a 2D texture"));
        }

        let has_alpha = dds
            .compression
            .is_some_and(|c| matches!(c, DdsCompression::Dxt3 | DdsCompression::Dxt5));

        Ok(RawTexture {
            name,
            width: dds.width,
            height: dds.height,
            data: dds.data,
            format: TextureFormat::DDS,
            has_alpha,
            dds_compression: dds.compression,
            dds_levels: dds.level_offsets.into_iter().zip(dds.level_sizes).collect(),
        })
    }

    /// Decode Windows BMP textures, retaining the game's uncompressed pixel conventions.
    fn parse_bmp(&self, data: &[u8], name: String) -> Result<RawTexture> {
        use image::ImageDecoder;

        let decoder = image::codecs::bmp::BmpDecoder::new(std::io::Cursor::new(data))?;
        let (width, height) = decoder.dimensions();
        image::Limits::default().reserve_buffer(width, height, image::ColorType::Rgba8)?;
        anyhow::ensure!(width > 0 && height > 0, "Empty BMP texture");
        let header = data.get(..54).ok_or_else(|| anyhow!("Missing BMP info header"))?;
        let info_size = u32::from_le_bytes(header[14..18].try_into()?);
        let offset = u32::from_le_bytes(header[10..14].try_into()?) as usize;
        let depth = u16::from_le_bytes(header[28..30].try_into()?);
        anyhow::ensure!(info_size >= 40 && offset >= 14 + info_size as usize, "Invalid BMP layout");
        anyhow::ensure!(header[30..34] == [0; 4], "Compressed BMP texture");

        let rgba = match depth {
            8 | 24 => image::DynamicImage::from_decoder(decoder)?.into_rgba8(),
            // BI_RGB defaults to RGB555 or opaque BGRX in image. The existing
            // material path expects RGB565 (zero low bits) or authored BGRA.
            16 | 32 => {
                let step = usize::from(depth / 8);
                let row_len = width as usize * step;
                let stride = row_len.next_multiple_of(4);
                let needed = (height as usize - 1) * stride + row_len;
                let pixels = data
                    .get(offset..)
                    .and_then(|bytes| bytes.get(..needed))
                    .ok_or_else(|| anyhow!("Truncated BMP texture"))?;
                let top_down = i32::from_le_bytes(header[22..26].try_into()?) < 0;
                image::RgbaImage::from_fn(width, height, |x, y| {
                    let row = if top_down { y } else { height - 1 - y };
                    let start = row as usize * stride + x as usize * step;
                    let p = &pixels[start..start + step];
                    if depth == 32 {
                        image::Rgba([p[2], p[1], p[0], p[3]])
                    } else {
                        let rgb = u16::from_le_bytes([p[0], p[1]]);
                        image::Rgba([
                            ((rgb & 0xf800) >> 8) as u8,
                            ((rgb & 0x07e0) >> 3) as u8,
                            ((rgb & 0x001f) << 3) as u8,
                            255,
                        ])
                    }
                })
            }
            _ => return Err(anyhow!("Unsupported BMP texture depth {depth}")),
        };
        Ok(RawTexture {
            name,
            width,
            height,
            data: rgba.into_raw(),
            format: TextureFormat::BMP,
            has_alpha: depth == 32,
            dds_compression: None,
            dds_levels: Vec::new(),
        })
    }

    /// Clear texture cache
    pub fn clear_cache(&mut self) {
        self.raw_cache
            .retain(|name, _| name.starts_with("default_"));
        self.shared_keys
            .retain(|name, _| self.raw_cache.contains_key(name));
        if let Some(gpu) = &mut self.gpu {
            gpu.textures.retain(|name, _| name.starts_with("default_"));
        }
        self.known_missing_textures.clear();
        self.missing_texture_total = 0;
        self.missing_texture_counts.clear();
    }

    /// Get cache statistics
    pub fn get_cache_stats(&self) -> (usize, usize) {
        (
            self.raw_cache.len(),
            self.gpu.as_ref().map_or(0, |gpu| gpu.textures.values().filter(|entry| entry.resident.get().is_some()).count()),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presentation_regression_bmp_preserves_material_channels_and_row_order() {
        fn bmp(depth: u16, height: i32, palette: &[u8], pixels: &[u8]) -> Vec<u8> {
            let mut data = vec![0; 54];
            data[..2].copy_from_slice(b"BM");
            data[10..14].copy_from_slice(&(54 + palette.len() as u32).to_le_bytes());
            data[14..18].copy_from_slice(&40_u32.to_le_bytes());
            data[18..22].copy_from_slice(&1_i32.to_le_bytes());
            data[22..26].copy_from_slice(&height.to_le_bytes());
            data[26..28].copy_from_slice(&1_u16.to_le_bytes());
            data[28..30].copy_from_slice(&depth.to_le_bytes());
            data[46..50].copy_from_slice(&(palette.len() as u32 / 4).to_le_bytes());
            data.extend_from_slice(palette);
            data.extend_from_slice(pixels);
            let size = data.len() as u32;
            data[2..6].copy_from_slice(&size.to_le_bytes());
            data
        }
        let manager = TextureManager::new();
        let decode = |data: Vec<u8>| manager.parse_bmp(&data, "panel.bmp".into());
        let palette = [0, 0, 0, 0, 3, 2, 1, 0];
        let indexed = decode(bmp(8, 1, &palette, &[1, 0, 0, 0])).unwrap();
        assert_eq!(indexed.data, [1, 2, 3, 255]);
        let rgb = decode(bmp(24, 2, &[], &[6, 5, 4, 0, 3, 2, 1, 0])).unwrap();
        assert_eq!(rgb.data, [1, 2, 3, 255, 4, 5, 6, 255]);
        let rgb565 = decode(bmp(16, 2, &[], &[0xe0, 7, 0, 0, 0x1f, 0xf8, 0, 0])).unwrap();
        assert_eq!(rgb565.data, [248, 0, 248, 255, 0, 252, 0, 255]);
        assert!(!rgb565.has_alpha);
        let bgra = decode(bmp(32, -2, &[], &[3, 2, 1, 64, 6, 5, 4, 0])).unwrap();
        assert_eq!(bgra.data, [1, 2, 3, 64, 4, 5, 6, 0]);
        assert!(bgra.has_alpha);
        assert!(decode(bmp(32, 2, &[], &[0; 4])).is_err());
        assert!(decode(bmp(4, 1, &[0; 64], &[0; 4])).is_err());
    }

    fn build_dds(width: u32, height: u32, four_cc: [u8; 4], payload: &[u8]) -> Vec<u8> {
        let mut dds = vec![0u8; 128];
        dds[0..4].copy_from_slice(b"DDS ");
        dds[4..8].copy_from_slice(&124u32.to_le_bytes()); // header size
        dds[8..12].copy_from_slice(&0x0002_1007u32.to_le_bytes()); // caps|height|width|pixelformat|linearsize
        dds[12..16].copy_from_slice(&height.to_le_bytes());
        dds[16..20].copy_from_slice(&width.to_le_bytes());
        dds[20..24].copy_from_slice(&(payload.len() as u32).to_le_bytes()); // linear size
        dds[76..80].copy_from_slice(&32u32.to_le_bytes()); // pixel format size
        dds[80..84].copy_from_slice(&0x0000_0004u32.to_le_bytes()); // DDPF_FOURCC
        dds[84..88].copy_from_slice(&four_cc);
        dds[108..112].copy_from_slice(&0x1000u32.to_le_bytes()); // DDSCAPS_TEXTURE
        dds.extend_from_slice(payload);
        dds
    }

    fn rgba_at(data: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * width + x) * 4) as usize;
        [data[i], data[i + 1], data[i + 2], data[i + 3]]
    }

    #[test]
    fn decode_dxt1_writes_row_major_across_blocks() {
        let mut data = Vec::new();
        // Block 0 (left): solid red (index 0 for all pixels).
        data.extend_from_slice(&0xF800u16.to_le_bytes());
        data.extend_from_slice(&0x0000u16.to_le_bytes());
        data.extend_from_slice(&0u32.to_le_bytes());
        // Block 1 (right): solid green (index 0 for all pixels).
        data.extend_from_slice(&0x07E0u16.to_le_bytes());
        data.extend_from_slice(&0x0000u16.to_le_bytes());
        data.extend_from_slice(&0u32.to_le_bytes());

        let decoded = decode_dxt1(&data, 8, 4).expect("DXT1 decode should succeed");

        assert_eq!(rgba_at(&decoded, 8, 0, 0), [255, 0, 0, 255]);
        assert_eq!(rgba_at(&decoded, 8, 3, 3), [255, 0, 0, 255]);
        assert_eq!(rgba_at(&decoded, 8, 4, 0), [0, 255, 0, 255]);
        assert_eq!(rgba_at(&decoded, 8, 7, 3), [0, 255, 0, 255]);
    }

    #[test]
    fn decode_dxt3_uses_explicit_4bit_alpha() {
        let mut alpha_bits = 0u64;
        alpha_bits |= 0xF << 4; // pixel 1 -> full alpha
        alpha_bits |= 0x8 << 8; // pixel 2 -> mid alpha (8 * 17 = 136)

        let mut data = Vec::new();
        data.extend_from_slice(&alpha_bits.to_le_bytes());
        data.extend_from_slice(&0xFFFFu16.to_le_bytes()); // white
        data.extend_from_slice(&0x0000u16.to_le_bytes());
        data.extend_from_slice(&0u32.to_le_bytes());

        let decoded = decode_dxt3(&data, 4, 4).expect("DXT3 decode should succeed");

        assert_eq!(rgba_at(&decoded, 4, 0, 0), [255, 255, 255, 0]);
        assert_eq!(rgba_at(&decoded, 4, 1, 0), [255, 255, 255, 255]);
        assert_eq!(rgba_at(&decoded, 4, 2, 0), [255, 255, 255, 136]);
    }

    #[test]
    fn geometry_glb_resolves_physical_texture_without_source_archive() {
        use crate::assets::models::packages::Packages;
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("laser.dds");
        std::fs::write(&source, b"source").unwrap();
        let pixels = RawTexture::solid_color("laser.dds".into(), 2, 2, [1, 2, 3, 4]);
        Packages::fixture(dir.path(), false)
            .entry("texture", "laser.dds", || Some(source.clone()))
            .unwrap()
            .store(&pixels);
        std::fs::remove_file(source).unwrap();
        let mut manager = TextureManager::new();
        manager.packages = Packages::fixture(dir.path(), true);
        let mut archive = ArchiveFileSystem::new();
        manager.prime_raw_texture_sync(&mut archive, "Laser.tga").unwrap();
        let raw = manager.get_raw_texture("laser.tga").unwrap();
        assert_eq!(raw.data, pixels.data);
        assert_eq!(raw.name, "Laser.tga");
        assert!(!manager.is_known_missing_texture("Laser.tga"));
    }

    #[test]
    fn presentation_regression_texture_search_keeps_each_games_language_and_base_fallback() {
        let root = tempfile::tempdir().unwrap();
        for (prefix, red) in [
            ("Art/Textures", 1),
            ("Data/English/Art/Textures", 2),
            ("Data/French/Art/Textures", 3),
        ] {
            let dir = root.path().join(prefix);
            std::fs::create_dir_all(&dir).unwrap();
            let mut tga = vec![0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 1, 0, 24, 0x20];
            tga.extend_from_slice(&[0, 0, red]);
            std::fs::write(dir.join("BoundLanguageTest.tga"), tga).unwrap();
        }
        for (language, expected) in [("French", 3), ("German", 1), ("English", 2)] {
            let mut manager = TextureManager::for_game_language(language);
            manager.packages = Default::default();
            let mut archive = ArchiveFileSystem::new();
            archive.set_local_search_roots([root.path().to_owned()]);
            manager.prime_raw_texture_sync(&mut archive, "BoundLanguageTest.tga").unwrap();
            let texture = manager.get_raw_texture("BoundLanguageTest.tga").unwrap();
            assert_eq!(texture.data, [expected, 0, 0, 255]);
            let paths = manager.menu_texture_paths("Panel");
            assert_eq!(paths[0].0, format!("Data/{language}/Art/Textures/Panel.tga"));
            assert_eq!(paths[1].0, format!("Data/{language}/Art/Textures/Panel.dds"));
            assert_eq!(paths[2].0, "Art/Textures/Panel.dds");
            assert_eq!(paths[3].0, "Art/Textures/Panel.tga");
        }
    }

    #[test]
    fn texture_candidate_paths_have_cpp_roots_only() {
        let candidates = texture_candidate_paths("  PTPalm02a.tga ");

        assert_eq!(candidates[0], "PTPalm02a.tga");
        assert_eq!(candidates[1], "PTPalm02a.dds");
        assert_eq!(candidates[2], "Data/English/Art/Textures/PTPalm02a.tga");
        assert_eq!(candidates[3], "Data/English/Art/Textures/PTPalm02a.dds");
        assert_eq!(candidates[4], "Art/Textures/PTPalm02a.tga");
        assert_eq!(candidates[5], "Art/Textures/PTPalm02a.dds");
    }

    #[test]
    fn texture_candidate_paths_ignore_terrain_w3d_aliases() {
        let candidates = texture_candidate_paths("PTPalm02a.tga");

        assert!(candidates.iter().all(|path| !path.contains("Terrain")));
        assert!(candidates.iter().all(|path| !path.contains("W3D/")));
    }

    #[test]
    fn texture_candidate_paths_normalize_backslashes() {
        let candidates = texture_candidate_paths("Art\\W3D\\PTXBIRCH05.tga");

        assert_eq!(candidates[0], "Art/W3D/PTXBIRCH05.tga");
        assert_eq!(candidates[1], "Art/W3D/PTXBIRCH05.dds");
        assert_eq!(
            candidates[2],
            "Data/English/Art/Textures/Art/W3D/PTXBIRCH05.tga"
        );
        assert_eq!(
            candidates[3],
            "Data/English/Art/Textures/Art/W3D/PTXBIRCH05.dds"
        );
        assert_eq!(candidates[4], "Art/Textures/Art/W3D/PTXBIRCH05.tga");
        assert_eq!(candidates[5], "Art/Textures/Art/W3D/PTXBIRCH05.dds");
    }

    #[test]
    fn normalized_key_preserves_request_path() {
        assert_eq!(
            TextureManager::normalize_texture_lookup_key("  Art/Textures/PTPalm02a.tga  "),
            "art/textures/ptpalm02a.tga"
        );
        assert_eq!(
            TextureManager::normalize_texture_lookup_key("PTPalm02a.tga"),
            "ptpalm02a.tga"
        );
    }

    #[test]
    fn decode_dxt5_uses_interpolated_alpha_table() {
        let alpha_indices = [0u64, 1, 2, 3, 4, 5, 6, 7];
        let mut alpha_index_bits = 0u64;
        for (i, idx) in alpha_indices.iter().enumerate() {
            alpha_index_bits |= *idx << (3 * i);
        }

        let mut data = vec![0u8; 16];
        data[0] = 0;
        data[1] = 255;
        for i in 0..6usize {
            data[2 + i] = ((alpha_index_bits >> (8 * i)) & 0xFF) as u8;
        }
        data[8..10].copy_from_slice(&0xFFFFu16.to_le_bytes()); // white
        data[10..12].copy_from_slice(&0x0000u16.to_le_bytes());
        data[12..16].copy_from_slice(&0u32.to_le_bytes());

        let decoded = decode_dxt5(&data, 4, 4).expect("DXT5 decode should succeed");

        assert_eq!(rgba_at(&decoded, 4, 0, 0)[3], 0);
        assert_eq!(rgba_at(&decoded, 4, 1, 0)[3], 255);
        assert_eq!(rgba_at(&decoded, 4, 2, 0)[3], 51);
        assert_eq!(rgba_at(&decoded, 4, 3, 0)[3], 102);
        assert_eq!(rgba_at(&decoded, 4, 0, 1)[3], 153);
        assert_eq!(rgba_at(&decoded, 4, 1, 1)[3], 204);
        assert_eq!(rgba_at(&decoded, 4, 2, 1)[3], 0);
        assert_eq!(rgba_at(&decoded, 4, 3, 1)[3], 255);
    }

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

    #[test]
    fn parse_dds_dxt1_keeps_compressed_payload_for_gpu_upload() {
        let manager = TextureManager::new();
        let payload = vec![0x00, 0xF8, 0x00, 0x00, 0, 0, 0, 0];
        let dds = build_dds(4, 4, *b"DXT1", &payload);

        let raw = manager
            .parse_dds(&dds, "test_dxt1.dds".to_string())
            .expect("DDS parse should succeed");

        assert_eq!(raw.width, 4);
        assert_eq!(raw.height, 4);
        assert!(matches!(raw.format, TextureFormat::DDS));
        assert_eq!(raw.dds_compression, Some(DdsCompression::Dxt1));
        assert_eq!(raw.data, payload);
    }

    #[test]
    fn archive_dds_retains_each_cpp_visible_authored_level() {
        let mut payload = vec![1; 128];
        payload.extend_from_slice(&[2; 32]);
        payload.extend_from_slice(&[3; 8]);
        payload.extend_from_slice(&[4; 8]);
        payload.extend_from_slice(&[5; 8]);
        let mut bytes = build_dds(16, 16, *b"DXT1", &payload);
        bytes[8..12].copy_from_slice(&0x000a_1007u32.to_le_bytes());
        bytes[28..32].copy_from_slice(&5u32.to_le_bytes());
        let raw = TextureManager::new().parse_dds(&bytes, "chain.dds".into()).unwrap();
        assert_eq!(raw.dds_levels, [(0, 128), (128, 32), (160, 8)]);
        assert_eq!(raw.dds_level(0), Some(&[1; 128][..]));
        assert_eq!(raw.dds_level(1), Some(&[2; 32][..]));
        assert_eq!(raw.dds_level(2), Some(&[3; 8][..]));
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
            Arc::downgrade(manager.gpu.as_ref().unwrap().textures[NAME].resident.get().unwrap())
        };
        let mut first = manager();
        let mut second = manager();
        let mut third = manager();
        let on_a = upload(&mut first, &a, &qa);
        let pool_a = Arc::downgrade(&first.gpu.as_ref().unwrap().textures[NAME].shared.as_ref().unwrap().0);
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
        let old = manager.prepare_texture_upload(&a, &qa, " UNIT.TGA ").unwrap();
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
        assert_eq!(old.resolve().unwrap().texture, same.resolve().unwrap().texture);

        let other = manager.prepare_texture_upload(&b, &qb, key).unwrap();
        assert_eq!(manager.get_cache_stats(), (1, 0));
        drop(manager);
        assert_ne!(current.resolve().unwrap().texture, other.resolve().unwrap().texture);
        assert_ne!(current.resolve().unwrap().sampler, other.resolve().unwrap().sampler);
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
        let first = manager.gpu_texture_for_cached_raw(&device, &queue, "skin.dds").unwrap().texture.clone();
        let second = &manager.gpu_texture_for_cached_raw(&device, &queue, "SKIN.DDS").unwrap().texture;
        assert_eq!(&first, second);
        assert_eq!(first.mip_level_count(), 2);
        assert_eq!(first.format(), wgpu::TextureFormat::Rgba8Unorm);
        assert_eq!(manager.raw_cache["skin.dds"].data.as_ptr(), blocks);
        assert_eq!(manager.get_cache_stats().1, 1);
        let sampler = manager.gpu.as_ref().unwrap().textures["skin.dds"]
            .resolve().unwrap().sampler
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
        assert!(manager.gpu_texture_for_cached_raw(&device, &queue, "missing.dds").is_err());
    }
}
