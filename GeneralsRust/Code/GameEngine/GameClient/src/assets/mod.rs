//! # Complete Asset Loading System
//!
//! Production-ready asset pipeline supporting the full Command & Conquer Generals experience:
//! - Complete .big archive support with real game data
//! - W3D model loading with all chunk types
//! - Advanced texture and audio systems
//! - Asset streaming and memory management
//! - Hot-reload and development tools
//! - Error recovery and fallback systems
//! - Localization support
//! - Zero memory leaks, bulletproof reliability

use bytemuck::{Pod, Zeroable};
use dashmap::DashMap;
use once_cell::sync::OnceCell;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{File, OpenOptions, metadata};
use std::io::{self, BufRead, BufReader, Cursor, Read, Seek, SeekFrom};
use std::mem::size_of;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock, Weak};
use std::time::{Duration, Instant};
use thiserror::Error;
use async_lock::Semaphore;

use crate::audio::*;
use crate::display::texture_system::{TextureHandle, TextureManager};
use crate::drawable::drawable_draw_pipeline::{
    DecodedTexturePixels, DrawableDrawPipeline, MeshTextureRange, MeshVertex,
};
use crate::system::SubsystemInterface;
use glam::Vec3;
use image::GenericImageView;

// Re-export sub-modules
pub mod audio_bridge;
pub mod audio_loader;
pub mod big_archive;
pub mod hot_reload;
mod worker;
pub mod localization;
pub mod streaming;
pub mod validation;
pub mod w3d_loader;

pub use audio_bridge::*;
pub use audio_loader::*;
pub use big_archive::*;
pub use hot_reload::*;
pub use localization::*;
pub use streaming::*;
pub use validation::*;
pub use w3d_loader::*;

/// Asset system errors
#[derive(Error, Debug)]
pub enum AssetError {
    #[error("Asset not found: {path}")]
    NotFound { path: String },
    #[error("Archive format invalid: {archive} - {error}")]
    InvalidArchive { archive: String, error: String },
    #[error("Asset loading failed: {path} - {error}")]
    LoadingFailed { path: String, error: String },
    #[error("Asset corrupted: {path} - expected {expected_size} bytes, got {actual_size}")]
    Corrupted {
        path: String,
        expected_size: u64,
        actual_size: u64,
    },
    #[error("Memory allocation failed: {size} bytes")]
    OutOfMemory { size: u64 },
    #[error("IO error: {0}")]
    Io(#[from] io::Error),
    #[error("Validation failed: {path} - {reason}")]
    ValidationFailed { path: String, reason: String },
    #[error("Unsupported format: {format} for asset {path}")]
    UnsupportedFormat { path: String, format: String },
    #[error("Dependency missing: {asset} requires {dependency}")]
    MissingDependency { asset: String, dependency: String },
    #[error("Archive locked: {archive}")]
    ArchiveLocked { archive: String },
    #[error("Hot reload failed: {path} - {error}")]
    HotReloadFailed { path: String, error: String },
}

/// Asset types supported by the system
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AssetType {
    Unknown,
    Texture,
    Model,
    Audio,
    Video,
    Script,
    Config,
    Localization,
    Shader,
    Font,
    Map,
    Animation,
    Particles,
    Material,
}

impl AssetType {
    pub fn from_extension(ext: &str) -> Self {
        match ext.to_lowercase().as_str() {
            "w3d" => Self::Model,
            "tga" | "png" | "jpg" | "jpeg" | "bmp" | "dds" => Self::Texture,
            "wav" | "mp3" | "ogg" | "flac" | "mp4a" => Self::Audio,
            "bik" | "avi" | "mp4" | "webm" => Self::Video,
            "ini" | "cfg" | "xml" | "json" => Self::Config,
            "txt" | "str" | "loc" => Self::Localization,
            "wgsl" | "hlsl" | "glsl" | "spv" => Self::Shader,
            "ttf" | "otf" | "woff" => Self::Font,
            "map" => Self::Map,
            "ani" => Self::Animation,
            "ptc" | "fx" => Self::Particles,
            "mat" => Self::Material,
            _ => Self::Unknown,
        }
    }

    pub fn is_binary(self) -> bool {
        matches!(
            self,
            Self::Texture | Self::Model | Self::Audio | Self::Video | Self::Font | Self::Shader
        )
    }

    pub fn typical_size_mb(self) -> f32 {
        match self {
            Self::Texture => 2.0,
            Self::Model => 0.5,
            Self::Audio => 1.0,
            Self::Video => 10.0,
            Self::Map => 5.0,
            _ => 0.1,
        }
    }
}

/// Asset priority levels
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default,
)]
pub enum AssetPriority {
    Critical = 0, // UI, core game assets
    High = 1,     // Currently visible/audible
    #[default]
    Normal = 2, // Near player, likely to be used soon
    Low = 3,      // Background preloading
    Lowest = 4,   // Optional assets
}

/// Asset handle for efficient referencing
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AssetHandle(pub u64);

impl AssetHandle {
    pub const INVALID: AssetHandle = AssetHandle(0);

    pub fn new() -> Self {
        // Ownerless constructor (no receiving client): wall-clock nanoseconds.
        let id = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(1);
        Self(id)
    }

    pub fn is_valid(self) -> bool {
        self.0 != 0
    }
}

impl Default for AssetHandle {
    fn default() -> Self {
        Self::INVALID
    }
}

/// Asset descriptor containing metadata
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssetDescriptor {
    pub handle: AssetHandle,
    pub path: PathBuf,
    pub asset_type: AssetType,
    pub size_bytes: u64,
    pub checksum: u64,
    pub dependencies: Vec<AssetHandle>,
    pub priority: AssetPriority,
    pub last_modified: Option<std::time::SystemTime>,
    pub compression: CompressionType,
    pub tags: Vec<String>,
}

/// Compression types supported
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CompressionType {
    None,
    Lz4,
    Zlib,
    Custom,
}

/// Asset data container
#[derive(Debug)]
pub struct AssetData {
    pub descriptor: AssetDescriptor,
    pub data: Vec<u8>,
    pub load_time: Duration,
    pub model: Option<Arc<W3DModel>>,
}

impl AssetData {
    pub fn new(descriptor: AssetDescriptor, data: Vec<u8>, load_time: Duration) -> Self {
        Self {
            descriptor,
            data,
            load_time,
            model: None,
        }
    }
}

/// Asset loading configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssetConfig {
    pub base_path: PathBuf,
    /// Archives in lookup order. The first mount containing a member wins.
    pub archive_paths: Vec<PathBuf>,
    pub cache_size_mb: u32,
    pub max_concurrent_loads: usize,
    pub enable_streaming: bool,
    pub enable_hot_reload: bool,
    pub enable_validation: bool,
    pub enable_compression: bool,
    pub fallback_assets: HashMap<AssetType, PathBuf>,
    pub memory_pressure_threshold: f32,
    pub preload_patterns: Vec<String>,
    pub localization_language: String,
}

impl Default for AssetConfig {
    fn default() -> Self {
        let mut fallback_assets = HashMap::new();
        fallback_assets.insert(AssetType::Texture, "fallback/missing_texture.tga".into());
        fallback_assets.insert(AssetType::Model, "fallback/missing_model.w3d".into());
        fallback_assets.insert(AssetType::Audio, "fallback/silence.wav".into());

        Self {
            base_path: PathBuf::from("."),
            archive_paths: Vec::new(),
            cache_size_mb: 512,
            max_concurrent_loads: 8,
            enable_streaming: true,
            enable_hot_reload: cfg!(debug_assertions),
            enable_validation: cfg!(debug_assertions),
            enable_compression: true,
            fallback_assets,
            memory_pressure_threshold: 0.85,
            preload_patterns: vec!["ui/**".to_string(), "common/**".to_string()],
            localization_language: "english".to_string(),
        }
    }
}

/// Complete Asset Management System
pub struct AssetManager {
    config: AssetConfig,

    // Core storage
    cache: RwLock<AssetCache>,

    // Archive management
    big_archives: Arc<RwLock<Vec<Arc<BigArchive>>>>,

    // Loading system
    loading_semaphore: Semaphore,

    // Specialized loaders
    w3d_loader: Arc<W3DLoader>,
    audio_loader: OnceCell<Arc<AudioLoader>>,
    texture_manager: Option<Arc<RwLock<TextureManager>>>,
    /// Exact Display pipeline owned by this GameClient, bound after display init.
    drawable_pipeline: Mutex<DrawablePipelineOwner>,

    // Streaming system
    streaming_manager: Arc<StreamingManager>,

    // Hot reload system
    hot_reload: Option<Arc<HotReloadManager>>,

    // Validation system
    validator: Arc<AssetValidator>,

    // Localization system
    localization: Arc<LocalizationManager>,

    memory_budget: u64,

}

// An in-flight load owns its references until it publishes the model. If the
// future is cancelled while waiting for another texture, release the earlier ones.
struct ModelDependencies<'a> {
    manager: &'a AssetManager,
    handles: Vec<AssetHandle>,
}

impl ModelDependencies<'_> {
    fn into_handles(mut self) -> Vec<AssetHandle> {
        std::mem::take(&mut self.handles)
    }
}

impl Drop for ModelDependencies<'_> {
    fn drop(&mut self) {
        if self.handles.is_empty() {
            return;
        }
        let mut cache = self
            .manager
            .cache
            .write()
            .unwrap_or_else(|error| error.into_inner());
        for &handle in &self.handles {
            cache.release(handle);
        }
    }
}

#[derive(Default)]
struct AssetCache {
    assets: HashMap<AssetHandle, CachedAsset>,
    by_path: HashMap<PathBuf, AssetHandle>,
    stats: AssetStats,
    last_handle: u64,
}

struct CachedAsset {
    payload: Arc<AssetData>,
    used_fallback: bool,
    references: u32,
    idle_since: Option<Instant>,
}

impl AssetCache {
    fn acquire(&mut self, path: &Path, allow_fallback: bool) -> Option<AssetHandle> {
        let handle = *self.by_path.get(path)?;
        let asset = self.assets.get_mut(&handle)?;
        if asset.used_fallback && !allow_fallback {
            return None;
        }
        asset.references += 1;
        asset.idle_since = None;
        self.stats.cache_hits += 1;
        Some(handle)
    }

    fn record_load(&mut self, size: u64, replaced_size: u64, elapsed: Duration) {
        let stats = &mut self.stats;
        stats.memory_used = stats.memory_used - replaced_size + size;
        stats.peak_memory_usage = stats.peak_memory_usage.max(stats.memory_used);
        let total = stats.average_load_time_ms * stats.loads_completed as f32;
        stats.loads_completed += 1;
        stats.average_load_time_ms =
            (total + elapsed.as_millis() as f32) / stats.loads_completed as f32;
    }

    fn release(&mut self, handle: AssetHandle) {
        if let Some(asset) = self.assets.get_mut(&handle) {
            if asset.references > 0 {
                asset.references -= 1;
                if asset.references == 0 {
                    asset.idle_since = Some(Instant::now());
                }
            }
        }
    }

    fn remove(&mut self, handle: AssetHandle) -> Option<u64> {
        let asset = self.assets.remove(&handle)?;
        for &dependency in &asset.payload.descriptor.dependencies {
            self.release(dependency);
        }
        let path = &asset.payload.descriptor.path;
        if self.by_path.get(path) == Some(&handle) {
            self.by_path.remove(path);
        }
        self.stats.memory_used -= asset.payload.descriptor.size_bytes;
        Some(asset.payload.descriptor.size_bytes)
    }
}

enum DrawablePipelineRegistration {
    Mesh {
        keys: Vec<String>,
        vertices: Vec<MeshVertex>,
        indices: Vec<u32>,
        draws: Arc<[MeshTextureRange]>,
    },
    Texture {
        keys: Vec<String>,
        pixels: Arc<DecodedTexturePixels>,
    },
}

#[derive(Default)]
struct DrawablePipelineOwner {
    pipeline: Option<Weak<Mutex<DrawableDrawPipeline>>>,
    /// CPU-side registrations survive Display replacement and are replayed
    /// into the next receiving pipeline when it binds.
    registrations: Vec<(AssetHandle, Vec<DrawablePipelineRegistration>)>,
}

impl DrawablePipelineRegistration {
    fn keys(&self) -> &[String] {
        match self {
            Self::Mesh { keys, .. } | Self::Texture { keys, .. } => keys,
        }
    }

    fn is_texture(&self) -> bool {
        matches!(self, Self::Texture { .. })
    }

    fn apply(&self, pipeline: &mut DrawableDrawPipeline, only: Option<&HashSet<(bool, String)>>) {
        let keys: Vec<_> = self.keys().iter().filter(|key| {
            only.is_none_or(|keys| keys.contains(&(self.is_texture(), key.to_lowercase())))
        }).map(String::as_str).collect();
        if keys.is_empty() {
            return;
        }
        match self {
            Self::Mesh { vertices, indices, draws, .. } => {
                pipeline.replace_mesh_with_materials(&keys, vertices, indices, Arc::clone(draws));
            }
            Self::Texture { pixels, .. } => {
                if !pipeline.upload_texture_aliases(&keys, pixels) {
                    log::warn!("Drawable pipeline could not upload texture {}", keys[0]);
                }
            }
        }
    }
}

#[cfg(all(
    target_arch = "wasm32",
    target_os = "unknown",
    not(target_feature = "atomics")
))]
// SAFETY: The build script limits wasm to the non-shared-memory browser
// target. JS-backed handles stay on their owning browser thread.
unsafe impl Send for AssetManager {}
#[cfg(all(
    target_arch = "wasm32",
    target_os = "unknown",
    not(target_feature = "atomics")
))]
// SAFETY: The same non-shared-memory build prevents concurrent access to
// JS-backed handles through &AssetManager.
unsafe impl Sync for AssetManager {}

/// Asset loading statistics
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct AssetStats {
    pub total_assets: u64,
    pub memory_used: u64,
    pub cache_hits: u64,
    pub cache_misses: u64,
    pub loads_completed: u64,
    pub loads_failed: u64,
    pub validation_failures: u64,
    pub hot_reloads: u64,
    pub fallback_uses: u64,
    pub average_load_time_ms: f32,
    pub peak_memory_usage: u64,
    pub archives_loaded: u32,
}

impl AssetManager {
    /// Create new asset manager
    pub fn new(config: AssetConfig) -> Result<Self, AssetError> {
        let memory_budget = (config.cache_size_mb as u64) * 1024 * 1024;

        let w3d_loader = Arc::new(W3DLoader::default());
        let streaming_manager = Arc::new(StreamingManager::new(config.clone())?);
        let validator = Arc::new(AssetValidator::new());
        let localization = Arc::new(LocalizationManager::new(
            config.localization_language.clone(),
        )?);

        let hot_reload = if config.enable_hot_reload {
            Some(Arc::new(HotReloadManager::new(config.base_path.clone())?))
        } else {
            None
        };

        let manager = Self {
            config: config.clone(),
            cache: RwLock::new(AssetCache::default()),
            big_archives: Arc::new(RwLock::new(Vec::new())),
            loading_semaphore: Semaphore::new(config.max_concurrent_loads),
            w3d_loader,
            audio_loader: OnceCell::new(),
            texture_manager: None,
            drawable_pipeline: Mutex::new(DrawablePipelineOwner::default()),
            streaming_manager,
            hot_reload,
            validator,
            localization,
            memory_budget,
        };

        Ok(manager)
    }

    pub fn base_path(&self) -> &Path {
        &self.config.base_path
    }

    /// Bind this client's model/texture post-processing to its owning Display.
    pub fn bind_drawable_pipeline(&self, pipeline: Arc<Mutex<DrawableDrawPipeline>>) {
        let mut owner = self
            .drawable_pipeline
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let mut guard = pipeline.lock().unwrap_or_else(|error| error.into_inner());
        for (_, registrations) in &owner.registrations {
            for registration in registrations {
                registration.apply(&mut guard, None);
            }
        }
        owner.pipeline = Some(Arc::downgrade(&pipeline));
    }

    fn register_drawable_pipeline_data(
        &self,
        handle: AssetHandle,
        registrations: Vec<DrawablePipelineRegistration>,
    ) {
        if registrations.is_empty() {
            return;
        }
        let mut owner = self
            .drawable_pipeline
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        owner
            .registrations
            .retain(|(registered, _)| *registered != handle);
        if let Some(pipeline) = owner.pipeline.as_ref().and_then(Weak::upgrade) {
            let mut pipeline = pipeline.lock().unwrap_or_else(|e| e.into_inner());
            for registration in &registrations {
                registration.apply(&mut pipeline, None);
            }
        }
        owner.registrations.push((handle, registrations));
    }

    fn forget_drawable_registrations(&self, handles: &[AssetHandle]) {
        if handles.is_empty() {
            return;
        }
        let handles: HashSet<_> = handles.iter().copied().collect();
        let mut owner = self.drawable_pipeline.lock().unwrap_or_else(|e| e.into_inner());
        let mut removed = HashSet::new();
        owner.registrations.retain(|(handle, registrations)| {
            if !handles.contains(handle) {
                return true;
            }
            for registration in registrations {
                removed.extend(registration.keys().iter().map(|key| {
                    (registration.is_texture(), key.to_lowercase())
                }));
            }
            false
        });

        if !removed.is_empty()
            && let Some(pipeline) = owner.pipeline.as_ref().and_then(Weak::upgrade)
        {
            let mut pipeline = pipeline.lock().unwrap_or_else(|e| e.into_inner());
            for (is_texture, key) in &removed {
                if *is_texture {
                    pipeline.remove_cached_texture(key);
                } else {
                    pipeline.remove_cached_mesh(key);
                }
            }
            for (_, registrations) in &owner.registrations {
                for registration in registrations {
                    registration.apply(&mut pipeline, Some(&removed));
                }
            }
        }
    }

    /// Start the asset playback fallback on demand. The host can use its own
    /// audio backend while this asset manager handles non-audio assets.
    pub fn audio_loader(&self) -> Result<&Arc<AudioLoader>, AudioError> {
        self.audio_loader
            .get_or_try_init(|| AudioLoader::new().map(Arc::new))
    }

    fn audio_loader_for_instance(&self) -> Result<&AudioLoader, AudioError> {
        self.audio_loader
            .get()
            .map(Arc::as_ref)
            .ok_or_else(|| AudioError::EngineError("Sound instance not found".to_string()))
    }

    pub async fn play_audio_asset(
        &self,
        handle: AssetHandle,
        volume: Option<f32>,
        pitch: Option<f32>,
        position: Option<Vec3>,
    ) -> Result<u64, AudioError> {
        let decoded = self.decode_audio_asset(handle).await?;
        self.play_decoded_audio_asset(decoded, volume, pitch, position)
    }

    pub(super) async fn decode_audio_asset(
        &self,
        handle: AssetHandle,
    ) -> Result<AssetHandle, AudioError> {
        // Hold the generation in place until the decoder has published its
        // path entry. Reload and eviction invalidate it under the write lock.
        let cache = self.cache.read().unwrap_or_else(|error| error.into_inner());
        let asset = cache.assets.get(&handle)
            .map(|entry| &entry.payload)
            .filter(|asset| asset.descriptor.asset_type == AssetType::Audio)
            .ok_or_else(|| AudioError::EngineError("Asset not found".into()))?;
        self.audio_loader()?.decode_and_cache_audio(
            &asset.data,
            &asset.descriptor.path,
            AudioLoadSettings::default(),
        )
    }

    fn forget_decoded_audio(&self, descriptor: &AssetDescriptor) {
        if descriptor.asset_type == AssetType::Audio
            && let Some(loader) = self.audio_loader.get()
        {
            loader.forget_decoded_audio(&descriptor.path);
        }
    }

    pub(super) fn play_decoded_audio_asset(
        &self,
        decoded: AssetHandle,
        volume: Option<f32>,
        pitch: Option<f32>,
        position: Option<Vec3>,
    ) -> Result<u64, AudioError> {
        self.audio_loader_for_instance()?
            .play_decoded_sound(decoded, volume, pitch, position)
    }

    pub fn stop_audio_instance(&self, instance_id: u64) -> Result<(), AudioError> {
        self.audio_loader_for_instance()?.stop_sound(instance_id)
    }

    pub fn pause_audio_instance(&self, instance_id: u64) -> Result<(), AudioError> {
        self.audio_loader_for_instance()?.pause_sound(instance_id)
    }

    pub fn resume_audio_instance(&self, instance_id: u64) -> Result<(), AudioError> {
        self.audio_loader_for_instance()?.resume_sound(instance_id)
    }

    pub fn is_audio_instance_playing(&self, instance_id: u64) -> bool {
        self.audio_loader
            .get()
            .is_some_and(|loader| loader.is_sound_playing(instance_id))
    }

    pub fn set_audio_instance_volume(
        &self,
        instance_id: u64,
        volume: f32,
    ) -> Result<(), AudioError> {
        self.audio_loader_for_instance()?
            .set_sound_volume(instance_id, volume)
    }

    /// Initialize asset manager with texture system integration
    pub async fn initialize(
        &mut self,
        texture_manager: Arc<RwLock<TextureManager>>,
    ) -> Result<(), AssetError> {
        log::info!("Initializing Asset Manager...");

        self.texture_manager = Some(texture_manager);

        // Load BIG archives
        self.load_archives()?;

        // Initialize localization
        self.localization.initialize().await?;

        // Start streaming system
        self.streaming_manager.start().await?;

        // Start hot reload if enabled
        if let Some(hot_reload) = &self.hot_reload {
            hot_reload.start().await?;
        }

        // Preload critical assets
        self.preload_configured_assets().await?;

        log::info!("Asset Manager initialized successfully");
        Ok(())
    }

    /// Load BIG archives from configured paths
    pub(crate) fn load_archives(&self) -> Result<(), AssetError> {
        let mut mounted = Vec::new();
        let mut seen = HashSet::new();
        for path in &self.config.archive_paths {
            if !seen.insert(path) {
                continue;
            }
            match BigArchive::open(path) {
                Ok(archive) => mounted.push(Arc::new(archive)),
                Err(big_archive::BigError::Io(error))
                    if error.kind() == std::io::ErrorKind::NotFound =>
                {
                    log::warn!("Archive not found: {}", path.display());
                }
                Err(error) => return Err(AssetError::InvalidArchive {
                    archive: path.display().to_string(),
                    error: error.to_string(),
                }),
            }
        }
        let count = mounted.len() as _;
        *self.big_archives.write().unwrap_or_else(|e| e.into_inner()) = mounted;
        self.cache.write().unwrap_or_else(|e| e.into_inner()).stats.archives_loaded = count;
        Ok(())
    }

    /// Preload critical assets based on patterns
    pub async fn preload_configured_assets(&self) -> Result<(), AssetError> {
        log::info!("Preloading critical assets...");

        let mut seen = HashSet::new();
        for pattern in &self.config.preload_patterns {
            let mut paths = self.find_assets_matching_pattern(pattern).await?;
            paths.sort_unstable();
            for path in paths {
                if seen.insert(path.clone()) {
                    let handle = self.load_asset(path, AssetPriority::High).await?;
                    self.release_asset(handle);
                }
            }
        }

        Ok(())
    }

    /// Find assets matching a glob pattern
    async fn find_assets_matching_pattern(
        &self,
        pattern: &str,
    ) -> Result<Vec<PathBuf>, AssetError> {
        let mut matching_assets = Vec::new();

        // Search in BIG archives
        let archives = self.big_archives.read().unwrap_or_else(|e| e.into_inner()).clone();
        for archive in archives {
            let archive_matches = archive.find_matching_entries(pattern).await?;
            matching_assets.extend(archive_matches);
        }

        // Search in file system
        if let Ok(walker) = walkdir::WalkDir::new(&self.config.base_path)
            .into_iter()
            .collect::<Result<Vec<_>, _>>()
        {
            for entry in walker {
                let path = entry.path();
                if path.is_file() {
                    if let Ok(relative) = path.strip_prefix(&self.config.base_path) {
                        if glob_match::glob_match(pattern, &relative.to_string_lossy()) {
                            matching_assets.push(relative.to_path_buf());
                        }
                    }
                }
            }
        }

        Ok(matching_assets)
    }

    /// Load asset synchronously
    pub async fn load_asset<P: AsRef<Path>>(
        &self,
        path: P,
        priority: AssetPriority,
    ) -> Result<AssetHandle, AssetError> {
        self.load_asset_path(path.as_ref(), priority, true).await
    }

    async fn load_asset_path(
        &self,
        path: &Path,
        priority: AssetPriority,
        allow_fallback: bool,
    ) -> Result<AssetHandle, AssetError> {
        if let Some(handle) = self
            .cache
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .acquire(path, allow_fallback)
        {
            return Ok(handle);
        }

        self.load_asset_internal(path, priority, allow_fallback).await
    }

    /// Load asset asynchronously with callback
    pub async fn load_asset_async<P: AsRef<Path>>(
        &self,
        path: P,
        priority: AssetPriority,
        callback: Option<Box<dyn Fn(Result<AssetHandle, AssetError>) + Send + Sync>>,
    ) -> Result<(), AssetError> {
        let result = self.load_asset(path, priority).await;
        if let Some(callback) = callback {
            callback(result);
            Ok(())
        } else {
            match result {
                Ok(handle) => {
                    self.release_asset(handle);
                    Ok(())
                }
                Err(error) => Err(error),
            }
        }
    }

    /// Internal asset loading implementation
    async fn load_asset_internal(
        &self,
        path: &Path,
        priority: AssetPriority,
        allow_fallback: bool,
    ) -> Result<AssetHandle, AssetError> {
        let path = path.to_path_buf();
        let load_start = Instant::now();

        let permit = self.loading_semaphore.acquire().await;

        // Determine asset type
        let asset_type =
            AssetType::from_extension(path.extension().and_then(|s| s.to_str()).unwrap_or(""));

        // Try to load from archives first, then file system
        let (data, used_fallback, last_modified, compression) = self.load_raw_data(&path, allow_fallback).await?;

        self.validate_loaded_asset(&path, &data, asset_type).await?;

        let model = self.decode_model(asset_type, &path, &data).await?;
        let texture = Self::decode_texture(asset_type, &path, &data)?;
        drop(permit);
        let dependencies = self.load_model_textures(model.as_deref(), &path).await;
        let checksum = self.calculate_checksum(&data);
        let load_time = load_start.elapsed();
        let (handle, asset_data) = {
            let mut cache = self.cache.write().unwrap_or_else(|e| e.into_inner());
            // Another request may have published the same path during I/O.
            if let Some(handle) = cache.acquire(&path, used_fallback) {
                drop(cache);
                return Ok(handle);
            }
            cache.last_handle = AssetHandle::new().0.max(cache.last_handle + 1);
            let handle = AssetHandle(cache.last_handle);
            let descriptor = AssetDescriptor {
                handle,
                path: path.clone(),
                asset_type,
                size_bytes: data.len() as u64,
                checksum,
                dependencies: dependencies.into_handles(),
                priority,
                last_modified,
                compression,
                tags: Vec::new(),
            };
            let mut asset = AssetData::new(descriptor, data, load_time);
            asset.model = model;
            let asset = Arc::new(asset);
            cache.assets.insert(
                handle,
                CachedAsset {
                    payload: Arc::clone(&asset),
                    used_fallback,
                    references: 1,
                    idle_since: None,
                },
            );
            cache.by_path.insert(path.clone(), handle);
            cache.stats.cache_misses += 1;
            cache.stats.total_assets += 1;
            cache.record_load(asset.descriptor.size_bytes, 0, load_time);
            if let Some(hot_reload) = &self.hot_reload {
                hot_reload.register_asset_path(handle, path.clone());
                if path.is_relative() {
                    hot_reload.register_asset_path(handle, self.config.base_path.join(&path));
                }
            }
            self.publish_drawable_data(&asset, texture);
            (handle, asset)
        };

        if let Some(hot_reload) = &self.hot_reload {
            hot_reload.record_asset_load(hot_reload::LoadProfile {
                asset_path: path.clone(),
                asset_type,
                load_time,
                memory_used: asset_data.descriptor.size_bytes,
                timestamp: std::time::SystemTime::now(),
                success: true,
                error: None,
            });
        }

        // Check memory pressure and trigger GC if needed
        self.check_memory_pressure().await;

        log::debug!(
            "Loaded asset: {} ({} bytes, {} ms)",
            path.display(),
            asset_data.descriptor.size_bytes,
            load_time.as_millis()
        );

        Ok(handle)
    }

    async fn validate_loaded_asset(
        &self,
        path: &Path,
        data: &[u8],
        asset_type: AssetType,
    ) -> Result<(), AssetError> {
        if !self.config.enable_validation {
            return Ok(());
        }
        let verdict = self.validator.validate_asset(path, data, asset_type).await?;
        if verdict.is_valid {
            return Ok(());
        }

        Err(AssetError::ValidationFailed {
            path: path.display().to_string(),
            reason: verdict.issues.iter()
                .filter(|issue| issue.severity >= validation::ValidationSeverity::Error)
                .map(|issue| issue.message.as_str())
                .collect::<Vec<_>>()
                .join(", "),
        })
    }

    /// Reload an already loaded asset in place
    pub async fn reload_asset(&self, handle: AssetHandle, path: &Path) -> Result<(), AssetError> {
        let existing = self.get_asset(handle).ok_or_else(|| AssetError::NotFound {
            path: path.display().to_string(),
        })?;
        let load_start = Instant::now();
        let asset_type = existing.descriptor.asset_type;

        let (data, used_fallback, last_modified, compression) = self.load_raw_data(path, true).await?;
        self.validate_loaded_asset(path, &data, asset_type).await?;

        let model = self.decode_model(asset_type, path, &data).await?;
        let texture = Self::decode_texture(asset_type, path, &data)?;
        let dependencies = self.load_model_textures(model.as_deref(), path).await;
        let mut descriptor = existing.descriptor.clone();
        descriptor.size_bytes = data.len() as u64;
        descriptor.checksum = self.calculate_checksum(&data);
        descriptor.last_modified = last_modified;
        descriptor.compression = compression;
        descriptor.dependencies = dependencies.into_handles();
        let new_size = descriptor.size_bytes;
        let load_time = load_start.elapsed();
        let mut asset_data = AssetData::new(descriptor, data, load_time);
        asset_data.model = model;
        let asset_data = Arc::new(asset_data);

        {
            let mut cache = self.cache.write().unwrap_or_else(|e| e.into_inner());
            let Some(entry) = cache
                .assets
                .get_mut(&handle)
                .filter(|entry| Arc::ptr_eq(&entry.payload, &existing))
            else {
                for &dependency in &asset_data.descriptor.dependencies {
                    cache.release(dependency);
                }
                return Err(AssetError::HotReloadFailed {
                    path: path.display().to_string(),
                    error: "asset changed or was evicted during reload".into(),
                });
            };
            entry.payload = Arc::clone(&asset_data);
            entry.used_fallback = used_fallback;
            self.forget_decoded_audio(&existing.descriptor);
            for &dependency in &existing.descriptor.dependencies {
                cache.release(dependency);
            }
            cache.stats.hot_reloads += 1;
            cache.record_load(new_size, existing.descriptor.size_bytes, load_time);
            self.forget_drawable_registrations(&[handle]);
            self.publish_drawable_data(&asset_data, texture);
        }

        if let Some(hot_reload) = &self.hot_reload {
            hot_reload.record_asset_load(hot_reload::LoadProfile {
                asset_path: path.to_path_buf(),
                asset_type,
                load_time,
                memory_used: new_size,
                timestamp: std::time::SystemTime::now(),
                success: true,
                error: None,
            });
        }

        log::info!(
            "Reloaded asset: {} ({} bytes, {} ms)",
            path.display(),
            new_size,
            load_time.as_millis()
        );

        Ok(())
    }

    fn decode_texture(
        asset_type: AssetType,
        path: &Path,
        data: &[u8],
    ) -> Result<Option<Arc<DecodedTexturePixels>>, AssetError> {
        if asset_type != AssetType::Texture {
            return Ok(None);
        }
        let mut reader = image::ImageReader::new(Cursor::new(data))
            .with_guessed_format()
            .map_err(AssetError::Io)?;
        if reader.format().is_none() {
            if let Some(format) = path
                .extension()
                .and_then(image::ImageFormat::from_extension)
            {
                reader.set_format(format);
            }
        }
        let pool = reader
            .decode()
            .map_err(|error| AssetError::LoadingFailed {
                path: path.display().to_string(),
                error: error.to_string(),
            })?
            .into_rgba8();
        let (width, height) = pool.dimensions();
        Ok(Some(Arc::new(DecodedTexturePixels {
            rgba: pool.into_raw(),
            width,
            height,
        })))
    }

    // Called with the receiving cache write lock, before other requests can
    // acquire the asset. Display attachment replays these same registrations.
    fn publish_drawable_data(
        &self,
        asset: &Arc<AssetData>,
        texture: Option<Arc<DecodedTexturePixels>>,
    ) {
        if let Some(model) = &asset.model {
            self.register_drawable_model_meshes(model, asset);
        }
        if let Some(pixels) = texture {
            let path = &asset.descriptor.path;
            if let Some(manager) = &self.texture_manager {
                if let (Some(name), Ok(manager)) = (
                    path.file_name().and_then(|name| name.to_str()),
                    manager.read(),
                ) {
                    if let Err(error) = manager.create_texture_from_rgba(
                        name,
                        pixels.width,
                        pixels.height,
                        &pixels.rgba,
                    ) {
                        log::warn!("Texture upload failed for {name}: {error}");
                    }
                }
            }
            let keys = [path.file_name(), path.file_stem()]
                .into_iter()
                .flatten()
                .filter_map(|name| name.to_str().map(str::to_owned))
                .collect();
            self.register_drawable_pipeline_data(
                asset.descriptor.handle,
                vec![DrawablePipelineRegistration::Texture { keys, pixels }],
            );
        }
    }

    fn register_drawable_model_meshes(
        &self,
        model: &w3d_loader::W3DModel,
        asset_data: &Arc<AssetData>,
    ) {
        let path = &asset_data.descriptor.path;
        if model.meshes.is_empty() {
            return;
        }

        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        let mut draws: Vec<MeshTextureRange> = Vec::new();

        for mesh in &model.meshes {
            let stage = mesh.material_passes.first()
                .and_then(|pass| pass.texture_stages.first());
            let Ok(base_vertex) = u32::try_from(vertices.len()) else {
                return;
            };
            vertices.extend(mesh.vertices.iter().enumerate().map(|(index, position)| {
                let normal = mesh.normals.get(index).copied().unwrap_or(Vec3::Z);
                let uv = mesh
                    .tex_coords
                    .get(index)
                    .copied()
                    .or_else(|| {
                        stage?.tex_coords
                            .get(index)
                            .copied()
                    })
                    .unwrap_or_default();
                MeshVertex {
                    position: position.to_array(),
                    normal: normal.to_array(),
                    uv: uv.to_array(),
                    color: [1.0; 4],
                }
            }));
            for (polygon, triangle) in mesh.triangles.iter().enumerate() {
                let texture_id = match stage.map(|stage| stage.texture_ids.as_slice()) {
                    Some([only]) => Some(*only),
                    Some(ids) if !ids.is_empty() => ids.get(polygon).copied(),
                    _ => Some(0),
                };
                let texture = texture_id.and_then(|id| mesh.textures.get(id as usize))
                    .map(|texture| &texture.name);
                let Ok(index_start) = u32::try_from(indices.len()) else {
                    return;
                };
                let Some(index_end) = index_start.checked_add(3) else {
                    return;
                };
                if let Some(draw) = draws.last_mut()
                    && draw.texture.as_ref() == texture
                {
                    draw.indices.end = index_end;
                } else {
                    draws.push(MeshTextureRange {
                        indices: index_start..index_end,
                        texture: texture.cloned(),
                    });
                }
                for &index in triangle {
                    if index as usize >= mesh.vertices.len() {
                        return;
                    }
                    let Some(adjusted) = base_vertex.checked_add(index) else {
                        return;
                    };
                    indices.push(adjusted);
                }
            }
        }

        if vertices.is_empty() || indices.is_empty() {
            return;
        }

        let keys = [path.file_name(), path.file_stem()]
            .into_iter()
            .flatten()
            .filter_map(|key| key.to_str().map(str::to_owned))
            .collect();
        self.register_drawable_pipeline_data(
            asset_data.descriptor.handle,
            vec![DrawablePipelineRegistration::Mesh {
                keys,
                vertices,
                indices,
                draws: draws.into(),
            }],
        );
    }

    async fn decode_model(
        &self,
        asset_type: AssetType,
        path: &Path,
        data: &[u8],
    ) -> Result<Option<Arc<W3DModel>>, AssetError> {
        if asset_type == AssetType::Model {
            self.w3d_loader.load_model(data, path).await.map(Some)
        } else {
            Ok(None)
        }
    }

    async fn load_model_textures<'a>(
        &'a self,
        model: Option<&W3DModel>,
        path: &Path,
    ) -> ModelDependencies<'a> {
        let base_dir = path.parent().unwrap_or_else(|| Path::new(""));
        let mut dependencies = ModelDependencies {
            manager: self,
            handles: Vec::new(),
        };
        'texture: for name in model.into_iter().flat_map(|model| &model.textures) {
            let normalized = name.trim().replace('\\', "/");
            let filename = Path::new(&normalized);
            if filename.as_os_str().is_empty()
                || filename
                    .components()
                    .any(|component| !matches!(component, std::path::Component::Normal(_)))
            {
                continue;
            }

            // The authored texture name takes priority. Sibling loose files
            // remain supported, followed by the original texture directories.
            let mut names = vec![filename.to_path_buf()];
            match filename.extension().and_then(|ext| ext.to_str()) {
                Some(ext) if ext.eq_ignore_ascii_case("tga") => {
                    names.push(filename.with_extension("dds"))
                }
                Some(ext) if ext.eq_ignore_ascii_case("dds") => {
                    names.push(filename.with_extension("tga"))
                }
                None => {
                    names = ["tga", "dds", "png"]
                        .map(|ext| filename.with_extension(ext))
                        .into()
                }
                _ => {}
            }

            let localized = PathBuf::from("Data")
                .join(&self.config.localization_language)
                .join("Art/Textures");
            let mut seen = HashSet::new();
            for directory in [
                base_dir,
                Path::new(""),
                &localized,
                Path::new("Art/Textures"),
            ] {
                for candidate in &names {
                    if AssetType::from_extension(
                        candidate
                            .extension()
                            .and_then(|ext| ext.to_str())
                            .unwrap_or(""),
                    ) != AssetType::Texture
                    {
                        continue;
                    }
                    let candidate_path = directory.join(candidate);
                    if !seen.insert(candidate_path.clone()) {
                        continue;
                    }
                    let result =
                        Box::pin(self.load_asset_path(&candidate_path, AssetPriority::Low, false)).await;
                    if let Ok(handle) = result {
                        if dependencies.handles.contains(&handle) {
                            self.release_asset(handle);
                        } else {
                            dependencies.handles.push(handle);
                        }
                        continue 'texture;
                    }
                }
            }
            if let Some(candidate) = names.first()
                && self.config.fallback_assets.contains_key(&AssetType::Texture)
                && let Ok(handle) =
                    Box::pin(self.load_asset_path(&base_dir.join(candidate), AssetPriority::Low, true)).await
            {
                if dependencies.handles.contains(&handle) {
                    self.release_asset(handle);
                } else {
                    dependencies.handles.push(handle);
                }
            }
        }
        dependencies
    }

    /// Wire hot reload callbacks to this asset manager
    pub fn register_hot_reload_callbacks(self: &Arc<Self>) {
        let Some(hot_reload) = &self.hot_reload else {
            return;
        };

        let asset_manager = Arc::downgrade(self);
        hot_reload.register_reload_callback(AssetType::Unknown, move |handle, path| {
            let asset_manager = asset_manager.clone();
            Box::pin(async move {
                let manager = asset_manager
                    .upgrade()
                    .ok_or_else(|| AssetError::NotFound {
                        path: path.display().to_string(),
                    })?;
                manager.reload_asset(handle, &path).await
            })
        });

        let asset_manager = Arc::downgrade(self);
        hot_reload.register_memory_snapshot_provider(move || {
            let Some(asset_manager) = asset_manager.upgrade() else {
                return MemorySnapshotData::default();
            };
            let cache = asset_manager
                .cache
                .read()
                .unwrap_or_else(|e| e.into_inner());
            let assets = &cache.assets;
            let stats = &cache.stats;
            let mut texture_memory = 0u64;
            let mut audio_memory = 0u64;
            let mut model_memory = 0u64;

            for entry in assets.values() {
                let asset = &entry.payload;
                match asset.descriptor.asset_type {
                    AssetType::Texture => texture_memory += asset.descriptor.size_bytes,
                    AssetType::Audio => audio_memory += asset.descriptor.size_bytes,
                    AssetType::Model => model_memory += asset.descriptor.size_bytes,
                    _ => {}
                }
            }

            hot_reload::MemorySnapshotData {
                total_memory: stats.memory_used,
                asset_memory: stats.memory_used,
                texture_memory,
                audio_memory,
                model_memory,
                cached_assets: assets.len() as u32,
            }
        });
    }

    /// Wire streaming callbacks to this asset manager
    pub fn register_streaming_callbacks(self: &Arc<Self>) {
        let streaming_manager = Arc::clone(&self.streaming_manager);
        let asset_manager = Arc::downgrade(self);

        streaming_manager.register_load_handler(move |request| {
            let asset_manager = asset_manager.clone();
            Box::pin(async move {
                let asset_manager = asset_manager.upgrade().ok_or_else(|| {
                    streaming::StreamingError::TaskFailed("asset manager was dropped".into())
                })?;
                let handle = asset_manager
                    .load_asset(&request.path, request.priority)
                    .await
                    .map_err(|err| streaming::StreamingError::TaskFailed(err.to_string()))?;
                let asset = asset_manager.get_asset(handle);
                let (size_bytes, asset_type) = if let Some(asset) = asset {
                    (asset.descriptor.size_bytes, asset.descriptor.asset_type)
                } else {
                    let inferred_type = AssetType::from_extension(
                        request
                            .path
                            .extension()
                            .and_then(|s| s.to_str())
                            .unwrap_or(""),
                    );
                    (0, inferred_type)
                };
                // A streaming record is eligible for eviction. Only callers
                // that acquire the asset themselves retain a cache reference.
                asset_manager.release_asset(handle);
                Ok(streaming::StreamingLoadResult {
                    handle,
                    size_bytes,
                    asset_type,
                })
            })
        });

        let asset_manager = Arc::downgrade(self);
        streaming_manager.register_evict_handler(move |handle| {
            let asset_manager = asset_manager.clone();
            Box::pin(async move {
                let Some(asset_manager) = asset_manager.upgrade() else {
                    return Ok(0);
                };
                asset_manager
                    .evict_asset(handle)
                    .await
                    .map_err(|err| streaming::StreamingError::TaskFailed(err.to_string()))
            })
        });
    }

    /// Load raw data by exact path without falling back to substitute assets.
    pub async fn load_raw_data_exact(&self, path: &Path) -> Result<Vec<u8>, AssetError> {
        self.load_raw_data(path, false).await.map(|(data, _, _, _)| data)
    }

    /// Enumerate known asset paths with a given extension across archives and filesystem.
    pub fn list_asset_paths_with_extension(&self, extension: &str) -> Vec<PathBuf> {
        let ext = extension.trim_start_matches('.').to_ascii_lowercase();
        if ext.is_empty() {
            return Vec::new();
        }

        let mut seen = HashSet::<String>::new();
        let mut paths: Vec<PathBuf> = Vec::new();

        let archives: Vec<_> = {
            let guard = self.big_archives.read().unwrap_or_else(|e| e.into_inner());
            guard.clone()
        };

        for archive in &archives {
            for file in archive.list_files() {
                let Some(file_ext) = Path::new(&file).extension().and_then(|e| e.to_str()) else {
                    continue;
                };
                if !file_ext.eq_ignore_ascii_case(&ext) {
                    continue;
                }

                let normalized = file.replace('\\', "/");
                let key = normalized.to_ascii_lowercase();
                if seen.insert(key) {
                    paths.push(PathBuf::from(normalized));
                }
            }
        }

        for entry in walkdir::WalkDir::new(&self.config.base_path)
            .into_iter()
            .flatten()
        {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Some(file_ext) = path.extension().and_then(|e| e.to_str()) else {
                continue;
            };
            if !file_ext.eq_ignore_ascii_case(&ext) {
                continue;
            }

            let relative = path
                .strip_prefix(&self.config.base_path)
                .map(|p| p.to_path_buf())
                .unwrap_or_else(|_| path.to_path_buf());
            let normalized = relative.to_string_lossy().replace('\\', "/");
            let key = normalized.to_ascii_lowercase();
            if seen.insert(key) {
                paths.push(PathBuf::from(normalized));
            }
        }

        paths.sort_by(|a, b| a.to_string_lossy().cmp(&b.to_string_lossy()));
        paths
    }

    /// Load raw data from archives or file system
    async fn load_raw_data(
        &self,
        path: &Path,
        allow_fallback: bool,
    ) -> Result<(Vec<u8>, bool, Option<std::time::SystemTime>, CompressionType), AssetError> {
        use std::collections::HashSet;

        let mut visited = HashSet::new();
        let mut current = path.to_path_buf();
        let original_display = path.to_string_lossy().to_string();

        loop {
            if !visited.insert(current.clone()) {
                return Err(AssetError::LoadingFailed {
                    path: original_display,
                    error: "fallback resolution cycle detected".to_string(),
                });
            }

            // Loose files take precedence over registered archives.
            let full_path = self.config.base_path.join(&current);
            match std::fs::read(&full_path) {
                Ok(data) => {
                    let last_modified = std::fs::metadata(&full_path).ok()
                        .and_then(|metadata| metadata.modified().ok());
                    return Ok((data, current != path, last_modified, CompressionType::None));
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(AssetError::LoadingFailed {
                    path: current.display().to_string(),
                    error: error.to_string(),
                }),
            }

            let archives = self.big_archives.read().unwrap_or_else(|e| e.into_inner()).clone();
            for archive in &archives {
                if let Some(info) = archive.get_file_info(&current)
                    && let Ok(data) = archive.extract_file(&current).await
                {
                    let last_modified = std::fs::metadata(archive.archive_path()).ok()
                        .and_then(|metadata| metadata.modified().ok());
                    return Ok((data, current != path, last_modified, info.compression));
                }
            }

            let asset_type = current
                .extension()
                .and_then(|s| s.to_str())
                .map(AssetType::from_extension)
                .unwrap_or(AssetType::Unknown);

            if allow_fallback
                && let Some(fallback_path) = self.config.fallback_assets.get(&asset_type)
            {
                if log::log_enabled!(log::Level::Warn) {
                    log::warn!(
                        "Asset not found, using fallback: {} -> {}",
                        current.display(),
                        fallback_path.display()
                    );
                }

                {
                    let mut cache = self.cache.write().unwrap_or_else(|e| e.into_inner());
                    cache.stats.fallback_uses += 1;
                }

                current = fallback_path.clone();
                continue;
            }

            return Err(AssetError::NotFound {
                path: current.to_string_lossy().to_string(),
            });
        }
    }

    /// Get asset by handle
    pub fn get_asset(&self, handle: AssetHandle) -> Option<Arc<AssetData>> {
        self.cache
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .assets
            .get(&handle)
            .map(|asset| Arc::clone(&asset.payload))
    }

    /// Release asset reference
    pub fn release_asset(&self, handle: AssetHandle) {
        self.cache
            .write()
            .unwrap_or_else(|error| error.into_inner())
            .release(handle);
    }

    /// Check memory pressure and perform cleanup
    async fn check_memory_pressure(&self) {
        let memory_used = self.get_stats().memory_used;
        let pressure = memory_used as f32 / self.memory_budget as f32;

        if pressure > self.config.memory_pressure_threshold {
            log::info!(
                "Memory pressure detected ({:.1}%), performing cleanup",
                pressure * 100.0
            );
            self.garbage_collect().await;
        }
    }

    /// Perform garbage collection
    pub async fn garbage_collect(&self) {
        self.collect_unused_before(Instant::now() - Duration::from_secs(30));
    }

    fn collect_unused_before(&self, cutoff: Instant) {
        let mut cache = self.cache.write().unwrap_or_else(|e| e.into_inner());
        let expired: Vec<_> = cache
            .assets
            .iter()
            .filter(|(_, asset)| asset.idle_since.is_some_and(|since| since < cutoff))
            .map(|(&handle, _)| handle)
            .collect();
        let freed: u64 = expired
            .iter()
            .filter_map(|&handle| {
                self.forget_decoded_audio(&cache.assets.get(&handle)?.payload.descriptor);
                cache.remove(handle)
            })
            .sum();
        self.retire_registrations(&expired);
        if !expired.is_empty() {
            log::info!(
                "Garbage collected {} assets, freed {} bytes",
                expired.len(),
                freed
            );
        }
    }

    /// Get asset statistics
    pub fn get_stats(&self) -> AssetStats {
        self.cache
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .stats
            .clone()
    }

    /// Calculate checksum for data validation
    fn calculate_checksum(&self, data: &[u8]) -> u64 {
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash, Hasher};

        let mut hasher = DefaultHasher::new();
        data.hash(&mut hasher);
        hasher.finish()
    }

    /// Shutdown the asset manager
    pub async fn shutdown(&self) {
        log::info!("Shutting down Asset Manager...");

        if let Some(hot_reload) = &self.hot_reload {
            hot_reload.shutdown().await;
        }

        self.streaming_manager.shutdown().await;

        // Final garbage collection
        self.garbage_collect().await;

        log::info!("Asset Manager shutdown complete");
    }

    /// Evict an asset from memory if it is no longer referenced
    pub async fn evict_asset(&self, handle: AssetHandle) -> Result<u64, AssetError> {
        let mut cache = self.cache.write().unwrap_or_else(|e| e.into_inner());
        if let Some(asset) = cache.assets.get(&handle) {
            if asset.references != 0 {
                return Err(AssetError::LoadingFailed {
                    path: asset.payload.descriptor.path.display().to_string(),
                    error: "asset still referenced".to_string(),
                });
            }
        }
        if let Some(asset) = cache.assets.get(&handle) {
            self.forget_decoded_audio(&asset.payload.descriptor);
        }
        let Some(bytes) = cache.remove(handle) else {
            return Ok(0);
        };
        self.retire_registrations(&[handle]);
        Ok(bytes)
    }

    // Called under the cache write lock so a load cannot republish a retired handle.
    fn retire_registrations(&self, handles: &[AssetHandle]) {
        self.forget_drawable_registrations(handles);
        if let Some(hot_reload) = &self.hot_reload {
            hot_reload.unregister_asset_paths(handles);
        }
    }
}

impl SubsystemInterface for AssetManager {
    fn init(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        log::info!("Initializing AssetManager subsystem");
        log::info!("Base path: {}", self.config.base_path.display());
        log::info!("Cache size: {} MB", self.config.cache_size_mb);
        log::info!("Archives: {}", self.config.archive_paths.len());
        log::info!("Hot reload: {}", self.config.enable_hot_reload);
        Ok(())
    }

    fn reset(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        log::info!("Resetting AssetManager subsystem");

        let cache = self.cache.get_mut().unwrap_or_else(|e| e.into_inner());
        if let Some(hot_reload) = &self.hot_reload {
            let handles: Vec<_> = cache.assets.keys().copied().collect();
            hot_reload.unregister_asset_paths(&handles);
        }
        let last_handle = cache.last_handle;
        *cache = AssetCache {
            last_handle,
            ..AssetCache::default()
        };
        self.drawable_pipeline
            .get_mut()
            .unwrap_or_else(|e| e.into_inner())
            .registrations
            .clear();

        Ok(())
    }

    fn update(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        // Process any pending load requests
        // This is handled by async tasks, so just update streaming
        if let Err(e) = pollster::block_on(self.streaming_manager.update()) {
            log::error!("Streaming update failed: {}", e);
        }
        Ok(())
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod audio_tests {
    use super::*;

    #[test]
    fn collection_and_concurrent_eviction_preserve_the_live_cache_entry() {
        use std::sync::{Barrier, mpsc};

        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("unit.dat"), b"cpu payload").unwrap();
        let manager = Arc::new(
            AssetManager::new(AssetConfig {
                base_path: root.path().into(),
                enable_hot_reload: false,
                enable_validation: false,
                ..AssetConfig::default()
            })
            .unwrap(),
        );
        let load =
            || pollster::block_on(manager.load_asset("unit.dat", AssetPriority::Normal)).unwrap();
        let barrier = Arc::new(Barrier::new(2));
        let (command, requests) = mpsc::channel();
        let (finished, completion) = mpsc::channel();
        let worker = std::thread::spawn({
            let manager = Arc::clone(&manager);
            let barrier = Arc::clone(&barrier);
            move || {
                for () in requests {
                    barrier.wait();
                    manager.collect_unused_before(Instant::now() + Duration::from_secs(1));
                    finished.send(()).unwrap();
                }
            }
        });

        for _ in 0..64 {
            let handle = load();
            manager.release_asset(handle);
            command.send(()).unwrap();
            barrier.wait();
            let live = load();
            completion.recv_timeout(Duration::from_secs(5)).unwrap();
            assert_eq!(manager.get_asset(live).unwrap().data, b"cpu payload");
            assert_eq!(manager.get_stats().memory_used, 11);
            manager.release_asset(live);
        }
        drop(command);
        worker.join().unwrap();

        let handle = load();
        manager.release_asset(handle);
        for _ in 0..4 {
            let asset = manager.get_asset(handle).unwrap();
            manager.register_drawable_pipeline_data(
                asset.descriptor.handle,
                vec![DrawablePipelineRegistration::Texture {
                    keys: vec!["unit".into()],
                    pixels: Arc::new(DecodedTexturePixels {
                        rgba: vec![0; 4],
                        width: 1,
                        height: 1,
                    }),
                }],
            );
        }
        assert_eq!(
            manager
                .drawable_pipeline
                .lock()
                .unwrap()
                .registrations
                .len(),
            1
        );

        let evict = || {
            barrier.wait();
            pollster::block_on(manager.evict_asset(handle)).unwrap()
        };
        let (a, b) = std::thread::scope(|scope| {
            let one = scope.spawn(evict);
            let two = scope.spawn(evict);
            (one.join().unwrap(), two.join().unwrap())
        });
        assert!(matches!((a, b), (11, 0) | (0, 11)));
        assert_eq!(manager.get_stats().memory_used, 0);
        assert!(
            manager
                .drawable_pipeline
                .lock()
                .unwrap()
                .registrations
                .is_empty()
        );
        assert!(manager.get_asset(handle).is_none());
    }

    #[test]
    fn garbage_collection_ages_assets_from_the_final_release() {
        pollster::block_on(async {
            let root = tempfile::tempdir().unwrap();
            std::fs::write(root.path().join("unit.dat"), b"payload").unwrap();
            let manager = AssetManager::new(AssetConfig {
                base_path: root.path().into(),
                enable_hot_reload: false,
                enable_validation: false,
                ..AssetConfig::default()
            }).unwrap();
            let handle = manager.load_asset("unit.dat", AssetPriority::Normal).await.unwrap();
            let cutoff = Instant::now();
            manager.release_asset(handle);
            manager.collect_unused_before(cutoff);
            assert_eq!(manager.get_asset(handle).unwrap().data, b"payload");

            assert_eq!(manager.load_asset("unit.dat", AssetPriority::Normal).await.unwrap(), handle);
            manager.collect_unused_before(Instant::now() + Duration::from_secs(1));
            assert!(manager.get_asset(handle).is_some());

            manager.release_asset(handle);
            manager.collect_unused_before(Instant::now() + Duration::from_secs(1));
            assert!(manager.get_asset(handle).is_none());
            assert_eq!(manager.get_stats().memory_used, 0);
        });
    }

    #[test]
    fn retail_model_preload_decodes_the_hierarchy_and_rejects_truncation() {
        pollster::block_on(async {
            let root = tempfile::tempdir().unwrap();
            let bytes = include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../../../GeneralsMD/Code/Libraries/Source/WWVegas/WW3D2/RequiredAssets/ShatterPlanes0.w3d"
            ));
            let path = "ShatterPlanes0.w3d";
            std::fs::write(root.path().join(path), bytes).unwrap();
            let manager = AssetManager::new(AssetConfig {
                base_path: root.path().into(),
                enable_hot_reload: false,
                enable_validation: true,
                preload_patterns: vec!["*.w3d".into()],
                ..AssetConfig::default()
            })
            .unwrap();
            manager.preload_configured_assets().await.unwrap();
            assert_eq!(manager.get_stats().loads_completed, 1);

            let calls = Arc::new(Mutex::new(Vec::new()));
            let records = Arc::clone(&calls);
            manager
                .load_asset_async(
                    path,
                    AssetPriority::Normal,
                    Some(Box::new(move |result| {
                        records.lock().unwrap().push(result.unwrap());
                    })),
                )
                .await
                .unwrap();
            let calls = calls.lock().unwrap();
            assert_eq!(calls.len(), 1);
            let handle = calls[0];
            let asset = manager.get_asset(handle).unwrap();
            let model = asset.model.as_ref().unwrap();
            let hierarchy = model.find_hierarchy("SHATTERPLANES0").unwrap();
            assert_eq!(hierarchy.num_pivots(), 22);
            assert_eq!(hierarchy.pivots[1].name, "PLANE00");
            assert_eq!(hierarchy.pivots[0].rotation, glam::Quat::IDENTITY);

            std::fs::write(root.path().join(path), &bytes[..24]).unwrap();
            assert!(manager.reload_asset(handle, Path::new(path)).await.is_err());
            assert!(Arc::ptr_eq(&asset, &manager.get_asset(handle).unwrap()));
            std::fs::write(root.path().join("invalid.w3d"), &bytes[..24]).unwrap();
            assert!(
                manager
                    .load_asset("invalid.w3d", AssetPriority::Normal)
                    .await
                    .is_err()
            );
            assert_eq!(manager.get_stats().loads_completed, 1);
            manager.release_asset(handle);
        });
    }

    #[test]
    fn invalid_asset_cannot_enter_or_replace_the_cache() {
        pollster::block_on(async {
            let root = tempfile::tempdir().unwrap();
            let path = Path::new("unit.ini");
            let full_path = root.path().join(path);
            std::fs::write(&full_path, b"").unwrap();
            let manager = AssetManager::new(AssetConfig {
                base_path: root.path().into(),
                enable_hot_reload: false,
                enable_validation: true,
                ..AssetConfig::default()
            }).unwrap();
            assert!(matches!(
                manager.load_asset(path, AssetPriority::Normal).await,
                Err(AssetError::ValidationFailed { .. })
            ));

            let valid = b"Object Test\nEnd\n";
            std::fs::write(&full_path, valid).unwrap();
            let handle = manager.load_asset(path, AssetPriority::Normal).await.unwrap();
            std::fs::write(&full_path, b"").unwrap();
            assert!(matches!(
                manager.reload_asset(handle, path).await,
                Err(AssetError::ValidationFailed { .. })
            ));
            assert_eq!(manager.get_asset(handle).unwrap().data, valid);
        });
    }

    #[test]
    fn archive_reads_share_configured_precedence() {
        pollster::block_on(async {
            let root = tempfile::tempdir().unwrap();
            let name = b"Art\\Example.dat\0";
            let offset = 24 + name.len() as u32;
            let archives = [("first.big", b"first"), ("second.big", b"other")]
                .map(|(archive, contents)| {
                    let mut bytes = b"BIGF".to_vec();
                    bytes.extend_from_slice(&(offset + contents.len() as u32).to_le_bytes());
                    for value in [1, offset, offset, contents.len() as u32] {
                        bytes.extend_from_slice(&value.to_be_bytes());
                    }
                    bytes.extend_from_slice(name);
                    bytes.extend_from_slice(contents);
                    let path = root.path().join(archive);
                    std::fs::write(&path, bytes).unwrap();
                    path
                });
            let manager = AssetManager::new(AssetConfig {
                base_path: root.path().into(),
                archive_paths: archives.into(),
                enable_hot_reload: false,
                enable_validation: false,
                ..AssetConfig::default()
            }).unwrap();
            manager.load_archives().unwrap();
            let member = Path::new("art/example.dat");
            assert_eq!(manager.load_raw_data_exact(member).await.unwrap(), b"first");
            let handle = manager.load_asset(member, AssetPriority::Normal).await.unwrap();
            assert_eq!(manager.get_asset(handle).unwrap().data, b"first");
            manager.release_asset(handle);
            manager.evict_asset(handle).await.unwrap();
            std::fs::create_dir(root.path().join("art")).unwrap();
            std::fs::write(root.path().join(member), b"loose").unwrap();
            assert_eq!(manager.load_raw_data_exact(member).await.unwrap(), b"loose");
            let handle = manager.load_asset(member, AssetPriority::Normal).await.unwrap();
            assert_eq!(manager.get_asset(handle).unwrap().data, b"loose");
        });
    }

    #[test]
    fn textured_model_updates_the_bound_and_rebound_display() {
        pollster::block_on(async {
            use ww3d_core::W3DChunkType;

            fn chunk(kind: W3DChunkType, data: &[u8]) -> Vec<u8> {
                [
                    kind.as_u32().to_le_bytes().as_slice(),
                    (data.len() as u32).to_le_bytes().as_slice(),
                    data,
                ]
                .concat()
            }
            fn model(triangles: u32, texture_name: &[u8]) -> Vec<u8> {
                let mut header = [0; 120];
                header[40..44].copy_from_slice(&triangles.to_le_bytes());
                header[44..48].copy_from_slice(&3u32.to_le_bytes());
                let vertices = [0f32, 0., 0., 1., 0., 0., 0., 1., 0.];
                let face = [0u32, 1, 2, 0, 0, 0, 0, 0];
                let triangles = face.repeat(triangles as usize);
                chunk(
                    W3DChunkType::Mesh,
                    &[
                        chunk(W3DChunkType::MeshHeader3, &header),
                        chunk(W3DChunkType::Vertices, bytemuck::cast_slice(&vertices)),
                        chunk(W3DChunkType::Triangles, bytemuck::cast_slice(&triangles)),
                        chunk(
                            W3DChunkType::Textures,
                            &chunk(
                                W3DChunkType::Texture,
                                &chunk(W3DChunkType::TextureName, texture_name),
                            ),
                        ),
                    ]
                    .concat(),
                )
            }
            let instance = wgpu::Instance::default();
            let adapter = instance.request_adapter(&Default::default()).await.unwrap();
            let (device, queue) = adapter.request_device(&Default::default()).await.unwrap();
            let device = Arc::new(device);
            let queue = Arc::new(queue);
            let pipeline = || {
                Arc::new(Mutex::new(
                    DrawableDrawPipeline::new(
                        Arc::clone(&device),
                        Arc::clone(&queue),
                        wgpu::TextureFormat::Rgba8UnormSrgb,
                    )
                    .unwrap(),
                ))
            };
            let root = tempfile::tempdir().unwrap();
            let path = Path::new("unit.w3d");
            let full_path = root.path().join(path);
            std::fs::write(
                &full_path,
                [model(1, b"skin.png\0"), model(2, b"detail.png\0")].concat(),
            ).unwrap();
            let texture_dir = root.path().join("Art/Textures");
            std::fs::create_dir_all(&texture_dir).unwrap();
            image::RgbaImage::from_pixel(1, 1, image::Rgba([100, 230, 30, 255]))
                .save(texture_dir.join("skin.png"))
                .unwrap();
            image::RgbaImage::from_pixel(1, 1, image::Rgba([25, 64, 255, 255]))
                .save(texture_dir.join("detail.png"))
                .unwrap();
            image::RgbaImage::from_pixel(1, 1, image::Rgba([255; 4]))
                .save(root.path().join("fallback.png"))
                .unwrap();
            let manager = AssetManager::new(AssetConfig {
                base_path: root.path().into(),
                max_concurrent_loads: 1,
                enable_hot_reload: false,
                fallback_assets: HashMap::from([(AssetType::Texture, "fallback.png".into())]),
                ..AssetConfig::default()
            })
            .unwrap();
            let first = pipeline();
            manager.bind_drawable_pipeline(Arc::clone(&first));
            let handle = manager
                .load_asset(path, AssetPriority::Normal)
                .await
                .unwrap();
            let asset = manager.get_asset(handle).unwrap();
            let mut paths = asset.descriptor.dependencies.iter()
                .map(|&handle| manager.get_asset(handle).unwrap().descriptor.path.clone())
                .collect::<Vec<_>>();
            paths.sort_unstable();
            assert_eq!(paths, [
                PathBuf::from("Art/Textures/detail.png"),
                PathBuf::from("Art/Textures/skin.png"),
            ]);
            {
                let owner = manager.drawable_pipeline.lock().unwrap();
                let (_, registrations) = owner.registrations.iter()
                    .find(|(registered, _)| *registered == handle)
                    .unwrap();
                let [DrawablePipelineRegistration::Mesh { draws, .. }] = registrations.as_slice()
                    else { panic!("expected a mesh registration") };
                assert_eq!(draws.len(), 2);
                assert_eq!(draws[0].indices, 0..3);
                assert_eq!(draws[0].texture.as_deref(), Some("skin.png"));
                assert_eq!(draws[1].indices, 3..9);
                assert_eq!(draws[1].texture.as_deref(), Some("detail.png"));
            }
            assert_eq!(
                first.lock().unwrap().textured_mesh_index_count("unit"),
                Some(9)
            );

            std::fs::write(&full_path, model(2, b"skin.png\0")).unwrap();
            manager.reload_asset(handle, path).await.unwrap();
            assert_eq!(
                first.lock().unwrap().textured_mesh_index_count("unit"),
                Some(6)
            );
            let rebound = pipeline();
            manager.bind_drawable_pipeline(Arc::clone(&rebound));
            assert_eq!(
                rebound.lock().unwrap().textured_mesh_index_count("unit"),
                Some(6)
            );

            manager.release_asset(handle);
            assert!(manager.evict_asset(handle).await.unwrap() > 0);
            assert!(!rebound.lock().unwrap().has_mesh("unit"));
            let after_eviction = pipeline();
            manager.bind_drawable_pipeline(Arc::clone(&after_eviction));
            assert!(!after_eviction.lock().unwrap().has_mesh("unit"));
        });
    }

    #[test]
    fn non_audio_work_and_unknown_sounds_leave_the_fallback_unstarted() {
        pollster::block_on(async {
            let root = tempfile::tempdir().unwrap();
            std::fs::write(root.path().join("plain.dat"), b"asset data").unwrap();
            let manager = AssetManager::new(AssetConfig {
                base_path: root.path().into(),
                enable_hot_reload: false,
                enable_validation: false,
                ..AssetConfig::default()
            })
            .unwrap();

            assert!(manager.audio_loader.get().is_none());
            let handle = manager
                .load_asset("plain.dat", AssetPriority::Normal)
                .await
                .unwrap();
            assert_eq!(&manager.get_asset(handle).unwrap().data[..], b"asset data");
            assert!(matches!(
                manager
                    .load_asset("missing.dat", AssetPriority::Normal)
                    .await,
                Err(AssetError::NotFound { .. })
            ));
            assert!(matches!(
                manager.play_audio_asset(handle, None, None, None).await,
                Err(AudioError::EngineError(message)) if message == "Asset not found"
            ));
            for result in [
                manager.stop_audio_instance(1),
                manager.pause_audio_instance(1),
                manager.resume_audio_instance(1),
                manager.set_audio_instance_volume(1, 0.5),
            ] {
                assert!(matches!(
                    result,
                    Err(AudioError::EngineError(message)) if message == "Sound instance not found"
                ));
            }
            assert!(!manager.is_audio_instance_playing(1));
            assert!(manager.audio_loader.get().is_none());
        });
    }
}

// Add glob_match functionality
mod glob_match {
    pub fn glob_match(pattern: &str, text: &str) -> bool {
        // Simple glob matching - in production would use a proper glob library
        if pattern == "**" || pattern == "*" {
            return true;
        }

        if pattern.contains("**") {
            let parts: Vec<&str> = pattern.split("**").collect();
            if parts.len() == 2 {
                return text.starts_with(parts[0]) && text.ends_with(parts[1]);
            }
        }

        if pattern.contains('*') {
            let parts: Vec<&str> = pattern.split('*').collect();
            if parts.len() == 2 {
                return text.starts_with(parts[0]) && text.ends_with(parts[1]);
            }
        }

        pattern == text
    }
}
