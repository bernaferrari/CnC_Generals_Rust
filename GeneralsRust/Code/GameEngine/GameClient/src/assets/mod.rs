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
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fs::{File, OpenOptions, metadata};
use std::io::{self, BufRead, BufReader, Cursor, Read, Seek, SeekFrom};
use std::mem::size_of;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock, Weak};
use std::time::{Duration, Instant};
use thiserror::Error;
use tokio::sync::{Notify, RwLock as AsyncRwLock, Semaphore};

use crate::audio::*;
use crate::display::texture_system::{TextureHandle, TextureManager};
use crate::drawable::drawable_draw_pipeline::{DrawableDrawPipeline, MeshVertex};
use crate::system::SubsystemInterface;
use glam::Vec3;
use image::GenericImageView;

// Re-export sub-modules
pub mod audio_bridge;
pub mod audio_loader;
pub mod big_archive;
pub mod hot_reload;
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
}

impl AssetData {
    pub fn new(descriptor: AssetDescriptor, data: Vec<u8>, load_time: Duration) -> Self {
        Self {
            descriptor,
            data,
            load_time,
        }
    }
}

/// Asset loading configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssetConfig {
    pub base_path: PathBuf,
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

/// Asset loading request
struct AssetLoadRequest {
    handle: AssetHandle,
    path: PathBuf,
    asset_type: AssetType,
    priority: AssetPriority,
    callback: Option<Box<dyn Fn(Result<AssetHandle, AssetError>) + Send + Sync>>,
    submitted_time: Instant,
}

impl std::fmt::Debug for AssetLoadRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AssetLoadRequest")
            .field("handle", &self.handle)
            .field("path", &self.path)
            .field("asset_type", &self.asset_type)
            .field("priority", &self.priority)
            .field("submitted_time", &self.submitted_time)
            .field(
                "has_callback",
                &self.callback.as_ref().map(|_| true).unwrap_or(false),
            )
            .finish()
    }
}

/// Complete Asset Management System
pub struct AssetManager {
    config: AssetConfig,

    // Core storage
    cache: RwLock<AssetCache>,

    // Archive management
    big_archives: Arc<RwLock<HashMap<PathBuf, Arc<BigArchive>>>>,

    // Loading system
    load_queue: Arc<Mutex<VecDeque<AssetLoadRequest>>>,
    loading_semaphore: Arc<Semaphore>,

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

    // Shutdown signal
    shutdown_notify: Arc<Notify>,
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
    references: u32,
    idle_since: Option<Instant>,
}

impl AssetCache {
    fn acquire(&mut self, path: &Path) -> Option<AssetHandle> {
        let handle = *self.by_path.get(path)?;
        let asset = self.assets.get_mut(&handle)?;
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

    fn remove(&mut self, handle: AssetHandle) -> Option<u64> {
        let asset = self.assets.remove(&handle)?;
        self.by_path.remove(&asset.payload.descriptor.path);
        self.stats.memory_used -= asset.payload.descriptor.size_bytes;
        Some(asset.payload.descriptor.size_bytes)
    }
}

enum DrawablePipelineRegistration {
    Mesh {
        key: String,
        vertices: Vec<MeshVertex>,
        indices: Vec<u32>,
        texture: Option<String>,
    },
    Texture {
        label: String,
        asset: Arc<AssetData>,
    },
}

#[derive(Default)]
struct DrawablePipelineOwner {
    pipeline: Option<Weak<Mutex<DrawableDrawPipeline>>>,
    /// CPU-side registrations survive Display replacement and are replayed
    /// into the next receiving pipeline when it binds.
    registrations: Vec<(AssetHandle, Vec<DrawablePipelineRegistration>)>,
}

fn apply_drawable_registration(
    pipeline: &mut DrawableDrawPipeline,
    registration: &DrawablePipelineRegistration,
) {
    match registration {
        DrawablePipelineRegistration::Mesh {
            key,
            vertices,
            indices,
            texture,
        } => pipeline.insert_mesh_with_texture(
            key,
            vertices.clone(),
            indices.clone(),
            texture.clone(),
        ),
        DrawablePipelineRegistration::Texture { label, asset } => {
            if let Err(error) = pipeline.load_texture(label, &asset.data) {
                log::warn!(
                    "Drawable pipeline could not materialize cached texture {label}: {error}"
                );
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

        let w3d_loader = Arc::new(W3DLoader::new()?);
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
            big_archives: Arc::new(RwLock::new(HashMap::new())),
            load_queue: Arc::new(Mutex::new(VecDeque::new())),
            loading_semaphore: Arc::new(Semaphore::new(config.max_concurrent_loads)),
            w3d_loader,
            audio_loader: OnceCell::new(),
            texture_manager: None,
            drawable_pipeline: Mutex::new(DrawablePipelineOwner::default()),
            streaming_manager,
            hot_reload,
            validator,
            localization,
            memory_budget,
            shutdown_notify: Arc::new(Notify::new()),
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
                apply_drawable_registration(&mut guard, registration);
            }
        }
        owner.pipeline = Some(Arc::downgrade(&pipeline));
    }

    fn register_drawable_pipeline_data(
        &self,
        asset: &Arc<AssetData>,
        registrations: Vec<DrawablePipelineRegistration>,
    ) {
        let handle = asset.descriptor.handle;
        let cache = self.cache.read().unwrap_or_else(|e| e.into_inner());
        if !cache
            .assets
            .get(&handle)
            .is_some_and(|current| Arc::ptr_eq(&current.payload, asset))
        {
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
                apply_drawable_registration(&mut pipeline, registration);
            }
        }
        owner.registrations.push((handle, registrations));
    }

    fn forget_drawable_registrations(&self, handles: &[AssetHandle]) {
        if !handles.is_empty() {
            let handles: HashSet<_> = handles.iter().copied().collect();
            self.drawable_pipeline
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .registrations
                .retain(|(handle, _)| !handles.contains(handle));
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
        self.audio_loader
            .get()
            .ok_or_else(|| AudioError::EngineError("Asset not found".to_string()))?
            .play_sound(handle, volume, pitch, position)
            .await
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
        self.load_archives().await?;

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
    async fn load_archives(&self) -> Result<(), AssetError> {
        let archive_paths = self.config.archive_paths.clone();
        let mut archives = self.big_archives.write().unwrap_or_else(|e| e.into_inner());

        for archive_path in archive_paths {
            if archive_path.exists() {
                log::info!("Loading BIG archive: {}", archive_path.display());

                let archive = BigArchive::load(&archive_path).await.map_err(|e| {
                    AssetError::InvalidArchive {
                        archive: archive_path.to_string_lossy().to_string(),
                        error: e.to_string(),
                    }
                })?;

                archives.insert(archive_path.clone(), Arc::new(archive));

                // Update stats
                let mut cache = self.cache.write().unwrap_or_else(|e| e.into_inner());
                cache.stats.archives_loaded += 1;
            } else {
                log::warn!("Archive not found: {}", archive_path.display());
            }
        }

        Ok(())
    }

    /// Preload critical assets based on patterns
    pub async fn preload_configured_assets(&self) -> Result<(), AssetError> {
        log::info!("Preloading critical assets...");

        for pattern in &self.config.preload_patterns {
            // Find matching assets in archives and file system
            let assets_to_preload = self.find_assets_matching_pattern(pattern).await?;

            for asset_path in assets_to_preload {
                // Load with high priority but don't wait
                let _ = self
                    .load_asset_async(asset_path, AssetPriority::High, None)
                    .await;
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
        let archives = self.big_archives.read().unwrap_or_else(|e| e.into_inner());
        for archive in archives.values() {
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
        let path = path.as_ref().to_path_buf();

        if let Some(handle) = self
            .cache
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .acquire(&path)
        {
            return Ok(handle);
        }

        // Load the asset
        self.load_asset_internal(path, priority).await
    }

    /// Load asset asynchronously with callback
    pub async fn load_asset_async<P: AsRef<Path>>(
        &self,
        path: P,
        priority: AssetPriority,
        callback: Option<Box<dyn Fn(Result<AssetHandle, AssetError>) + Send + Sync>>,
    ) -> Result<(), AssetError> {
        let path = path.as_ref().to_path_buf();
        let handle = AssetHandle::new();

        let asset_type =
            AssetType::from_extension(path.extension().and_then(|s| s.to_str()).unwrap_or(""));

        let request = AssetLoadRequest {
            handle,
            path,
            asset_type,
            priority,
            callback,
            submitted_time: Instant::now(),
        };

        self.load_queue
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push_back(request);
        Ok(())
    }

    /// Internal asset loading implementation
    async fn load_asset_internal<P: AsRef<Path>>(
        &self,
        path: P,
        priority: AssetPriority,
    ) -> Result<AssetHandle, AssetError> {
        let path = path.as_ref().to_path_buf();
        let load_start = Instant::now();

        // Acquire loading semaphore
        let _permit = self.loading_semaphore.acquire().await.unwrap();

        // Determine asset type
        let asset_type =
            AssetType::from_extension(path.extension().and_then(|s| s.to_str()).unwrap_or(""));

        // Try to load from archives first, then file system
        let (data, source_size, last_modified, compression) = self.load_raw_data(&path).await?;

        // Validate if enabled
        if self.config.enable_validation {
            self.validator
                .validate_asset(&path, &data, asset_type)
                .await?;
        }

        let checksum = self.calculate_checksum(&data);
        let load_time = load_start.elapsed();
        let (handle, asset_data) = {
            let mut cache = self.cache.write().unwrap_or_else(|e| e.into_inner());
            // Another request may have published the same path during I/O.
            if let Some(handle) = cache.acquire(&path) {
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
                dependencies: Vec::new(),
                priority,
                last_modified,
                compression,
                tags: Vec::new(),
            };
            let asset = Arc::new(AssetData::new(descriptor, data, load_time));
            cache.assets.insert(handle, CachedAsset {
                payload: Arc::clone(&asset),
                references: 1,
                idle_since: None,
            });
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

        self.post_process_loaded_asset(&asset_data).await;

        Ok(handle)
    }

    /// Reload an already loaded asset in place
    pub async fn reload_asset(&self, handle: AssetHandle, path: &Path) -> Result<(), AssetError> {
        let existing = self.get_asset(handle).ok_or_else(|| AssetError::NotFound {
            path: path.display().to_string(),
        })?;
        let load_start = Instant::now();
        let asset_type = existing.descriptor.asset_type;

        let (data, _source_size, last_modified, compression) = self.load_raw_data(path).await?;
        if self.config.enable_validation {
            self.validator
                .validate_asset(path, &data, asset_type)
                .await?;
        }

        let mut descriptor = existing.descriptor.clone();
        descriptor.size_bytes = data.len() as u64;
        descriptor.checksum = self.calculate_checksum(&data);
        descriptor.last_modified = last_modified;
        descriptor.compression = compression;
        let new_size = descriptor.size_bytes;
        let load_time = load_start.elapsed();
        let asset_data = Arc::new(AssetData::new(descriptor, data, load_time));

        {
            let mut cache = self.cache.write().unwrap_or_else(|e| e.into_inner());
            let Some(entry) = cache
                .assets
                .get_mut(&handle)
                .filter(|entry| Arc::ptr_eq(&entry.payload, &existing))
            else {
                return Err(AssetError::HotReloadFailed {
                    path: path.display().to_string(),
                    error: "asset changed or was evicted during reload".into(),
                });
            };
            entry.payload = Arc::clone(&asset_data);
            cache.stats.hot_reloads += 1;
            cache.record_load(new_size, existing.descriptor.size_bytes, load_time);
            self.forget_drawable_registrations(&[handle]);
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

        self.post_process_loaded_asset(&asset_data).await;

        Ok(())
    }

    async fn post_process_loaded_asset(&self, asset_data: &Arc<AssetData>) {
        match asset_data.descriptor.asset_type {
            AssetType::Texture => {
                if let Some(texture_manager) = &self.texture_manager {
                    if let Ok(image) = image::load_from_memory(&asset_data.data) {
                        let rgba = image.to_rgba8();
                        let (width, height) = image.dimensions();
                        let label = asset_data
                            .descriptor
                            .path
                            .file_name()
                            .and_then(|p| p.to_str())
                            .unwrap_or("texture");
                        if let Ok(manager) = texture_manager.read() {
                            if let Err(err) =
                                manager.create_texture_from_rgba(label, width, height, &rgba)
                            {
                                log::warn!("Texture upload failed for {}: {}", label, err);
                            }
                        }

                        if let Some(stem) = asset_data
                            .descriptor
                            .path
                            .file_stem()
                            .and_then(|p| p.to_str())
                        {
                            // Particle assets are admitted by the receiving
                            // manager's authored preload names on its own GPU
                            // frame. Loader work never chooses a live renderer.

                            let registrations = [label.to_string(), stem.to_string()]
                                .into_iter()
                                .map(|label| DrawablePipelineRegistration::Texture {
                                    label,
                                    asset: Arc::clone(asset_data),
                                })
                                .collect::<Vec<_>>();
                            self.register_drawable_pipeline_data(asset_data, registrations);
                        }
                    } else {
                        log::warn!(
                            "Texture decode failed for {}",
                            asset_data.descriptor.path.display()
                        );
                    }
                }
            }
            AssetType::Model => {
                match self
                    .w3d_loader
                    .load_model(&asset_data.data, &asset_data.descriptor.path)
                    .await
                {
                    Ok(model) => {
                        self.register_drawable_model_meshes(&model, asset_data);
                        self.queue_texture_loads_for_model(&model, &asset_data.descriptor.path)
                            .await;
                    }
                    Err(err) => {
                        log::warn!(
                            "W3D parse failed for {}: {}",
                            asset_data.descriptor.path.display(),
                            err
                        );
                    }
                }
            }
            AssetType::Audio => {
                let path = &asset_data.descriptor.path;
                let result = match self.audio_loader() {
                    Ok(loader) => {
                        loader
                            .load_audio_asset(&asset_data.data, path, AudioLoadSettings::default())
                            .await
                    }
                    Err(err) => Err(err),
                };
                if let Err(err) = result {
                    log::warn!("Audio decode failed for {}: {}", path.display(), err);
                }
            }
            _ => {}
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
        let texture_name = model
            .textures
            .iter()
            .map(|texture| texture.name.trim())
            .find(|name| !name.is_empty())
            .map(str::to_string);

        for mesh in &model.meshes {
            let Ok(base_vertex) = u32::try_from(vertices.len()) else {
                log::warn!(
                    "Drawable mesh registration skipped for {}: vertex count exceeds u32 indices",
                    path.display()
                );
                return;
            };
            vertices.extend(mesh.vertices.iter().map(|vertex| {
                MeshVertex {
                    position: [vertex.position.x, vertex.position.y, vertex.position.z],
                    normal: [vertex.normal.x, vertex.normal.y, vertex.normal.z],
                    uv: [vertex.uv.x, vertex.uv.y],
                    color: vertex
                        .color
                        .map(|color| [color.x, color.y, color.z, color.w])
                        .unwrap_or([1.0, 1.0, 1.0, 1.0]),
                }
            }));
            for index in &mesh.indices {
                let Some(adjusted_index) = base_vertex.checked_add(*index) else {
                    log::warn!(
                        "Drawable mesh registration skipped for {}: index exceeds u32 range",
                        path.display()
                    );
                    return;
                };
                indices.push(adjusted_index);
            }
        }

        if vertices.is_empty() || indices.is_empty() {
            return;
        }

        let mut model_keys = Vec::new();
        if !model.name.is_empty() {
            model_keys.push(model.name.as_str());
        }
        if let Some(file_name) = path.file_name().and_then(|name| name.to_str()) {
            model_keys.push(file_name);
        }
        if let Some(file_stem) = path.file_stem().and_then(|name| name.to_str()) {
            model_keys.push(file_stem);
        }

        let registrations = model_keys
            .iter()
            .map(|key| DrawablePipelineRegistration::Mesh {
                key: (*key).to_string(),
                vertices: vertices.clone(),
                indices: indices.clone(),
                texture: texture_name.clone(),
            })
            .collect::<Vec<_>>();
        self.register_drawable_pipeline_data(asset_data, registrations);
    }

    async fn queue_texture_loads_for_model(&self, model: &w3d_loader::W3DModel, path: &Path) {
        let base_dir = path.parent().unwrap_or_else(|| Path::new(""));
        for texture in &model.textures {
            let name = texture.name.trim();
            if name.is_empty() {
                continue;
            }

            let mut candidates = Vec::new();
            if name.contains('.') {
                candidates.push(PathBuf::from(name));
            } else {
                candidates.push(PathBuf::from(format!("{name}.dds")));
                candidates.push(PathBuf::from(format!("{name}.tga")));
                candidates.push(PathBuf::from(format!("{name}.png")));
            }

            for candidate in candidates {
                let candidate_path = if candidate.is_absolute() {
                    candidate
                } else {
                    base_dir.join(candidate)
                };
                let _ = self.load_asset_async(candidate_path, AssetPriority::Low, None);
            }
        }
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
        let archives: Vec<_> = {
            let guard = self.big_archives.read().unwrap_or_else(|e| e.into_inner());
            guard.values().cloned().collect()
        };

        for archive in &archives {
            if archive.get_file_info(path).is_some() {
                if let Ok(data) = archive.extract_file(path).await {
                    return Ok(data);
                }
            }
        }

        let full_path = if path.is_absolute() {
            path.to_path_buf()
        } else {
            self.config.base_path.join(path)
        };
        if full_path.exists() {
            return std::fs::read(&full_path).map_err(|e| AssetError::LoadingFailed {
                path: path.to_string_lossy().to_string(),
                error: e.to_string(),
            });
        }

        Err(AssetError::NotFound {
            path: path.to_string_lossy().to_string(),
        })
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
            guard.values().cloned().collect()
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
    ) -> Result<(Vec<u8>, u64, Option<std::time::SystemTime>, CompressionType), AssetError> {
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

            let archives: Vec<_> = {
                let guard = self.big_archives.read().unwrap_or_else(|e| e.into_inner());
                guard.values().cloned().collect()
            };

            for archive in &archives {
                if let Some(info) = archive.get_file_info(&current) {
                    if let Ok(data) = archive.extract_file(&current).await {
                        let size = info.size;
                        let last_modified = std::fs::metadata(archive.archive_path())
                            .ok()
                            .and_then(|m| m.modified().ok());
                        return Ok((data, size, last_modified, info.compression));
                    }
                }
            }

            let full_path = self.config.base_path.join(&current);
            if full_path.exists() {
                let data = std::fs::read(&full_path).map_err(|e| AssetError::LoadingFailed {
                    path: current.to_string_lossy().to_string(),
                    error: e.to_string(),
                })?;
                let metadata = std::fs::metadata(&full_path).ok();
                let last_modified = metadata.and_then(|m| m.modified().ok());
                let size = data.len() as u64;
                return Ok((data, size, last_modified, CompressionType::None));
            }

            let asset_type = current
                .extension()
                .and_then(|s| s.to_str())
                .map(AssetType::from_extension)
                .unwrap_or(AssetType::Unknown);

            if let Some(fallback_path) = self.config.fallback_assets.get(&asset_type) {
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
        let mut cache = self.cache.write().unwrap_or_else(|e| e.into_inner());
        if let Some(asset) = cache.assets.get_mut(&handle) {
            if asset.references > 0 {
                asset.references -= 1;
                if asset.references == 0 {
                    asset.idle_since = Some(Instant::now());
                }
            }
        }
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
            .filter_map(|&handle| cache.remove(handle))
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

        self.shutdown_notify.notify_waiters();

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
                &asset,
                vec![DrawablePipelineRegistration::Texture {
                    label: "unit".into(),
                    asset: Arc::clone(&asset),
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

    #[tokio::test]
    async fn garbage_collection_ages_assets_from_the_final_release() {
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
    }

    #[tokio::test]
    async fn non_audio_work_and_unknown_sounds_leave_the_fallback_unstarted() {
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
