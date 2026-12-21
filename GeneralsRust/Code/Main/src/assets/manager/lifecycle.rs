////////////////////////////////////////////////////////////////////////////////
//                                                                            //
//  (c) 2001-2003 Electronic Arts Inc.                                       //
//                                                                            //
////////////////////////////////////////////////////////////////////////////////

//! `AssetManager` construction, initialization, search paths, caches, and global accessors.

use super::prototypes::W3dRenderObjectPrototypeRegistry;
use super::{AssetManager, AssetSearchResults, AssetStatistics};
use crate::assets::{
    archive::{ArchiveFileSystem, ArchiveStatistics},
    audio::AudioManager,
    models::W3DLoader,
    textures::TextureManager,
    ww3d_asset_manager::WW3DAssetManager,
};
use crate::localization;
use crate::lock_or_recover;
use anyhow::{Result, anyhow};
use log::{debug, info, warn};
use std::collections::{HashMap, HashSet};
use std::env;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;
#[cfg(target_arch = "wasm32")]
use web_time::Instant;

impl AssetManager {
    /// Create new asset manager
    pub fn new() -> Result<Self> {
        debug!("Creating AssetManager");

        let (language, active_mod_path) = Self::runtime_overrides();

        Ok(Self {
            mesh_resolve: Default::default(),
            archive_system: ArchiveFileSystem::new(),
            audio_manager: AudioManager::new()?,
            model_loader: W3DLoader::for_game(),
            texture_manager: TextureManager::for_game(),
            ww3d_manager: WW3DAssetManager::new(),
            weapon_definitions: Default::default(),
            upgrade_definitions: None,
            science_definitions: None,
            model_cache: HashMap::new(),
            w3d_render_object_prototypes: W3dRenderObjectPrototypeRegistry::default(),
            weapon_barrel_count_cache: HashMap::new(),
            pristine_poses: Default::default(),
            gun_shapes: HashMap::new(),
            companion_animation_cache: HashMap::new(),
            missing_model_keys: HashMap::new(),
            initialized: false,
            language,
            active_mod_path,
            manual_big_files: Vec::new(),
        })
    }

    /// Initialize archive/content data without creating graphics resources.
    /// Used by the headless campaign runner's exact source-bone queries.
    pub(crate) async fn init_cpu_content(&mut self) -> Result<()> {
        self.init_content(None).await
    }

    /// Initialize the asset manager and its receiving graphics resources.
    pub async fn init(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) -> Result<()> {
        self.init_content(Some((device, queue))).await
    }

    async fn init_content(
        &mut self,
        graphics: Option<(&wgpu::Device, &wgpu::Queue)>,
    ) -> Result<()> {
        debug!("Initializing AssetManager");

        // Add asset search paths before initializing
        // Try to find the assets directory relative to the executable
        let mut asset_paths = vec![
            PathBuf::from("assets"),
            PathBuf::from("Code/Main/assets"),
            PathBuf::from("./Code/Main/assets"),
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets"),
        ];

        // Also try relative to current exe directory
        if let Ok(exe_path) = env::current_exe() {
            if let Some(exe_dir) = exe_path.parent() {
                asset_paths.push(exe_dir.join("assets"));
                asset_paths.push(exe_dir.join("../Code/Main/assets"));
                asset_paths.push(exe_dir.join("Data"));
            }
        }

        for language_path in self.language_specific_paths() {
            asset_paths.insert(0, language_path);
        }

        let default_roots = crate::assets::resolver::default_asset_roots();
        self.archive_system.set_local_search_roots(
            crate::assets::resolver::prepend_roots(&default_roots, &asset_paths),
        );

        self.register_search_paths(asset_paths);

        // Initialize archive system (loads BIG files). This manager must own
        // its scan — resolver roots, mod/manual mounts and the asset-path
        // scan extras above all differ from the shared startup reader, so
        // the mounted index cannot be shared without changing precedence.
        // The default probe portion of the scan input is identical for every
        // owner in this boot though: replay the ordered search paths the
        // shared system already computed instead of re-walking the install
        // layout. Recomputing (None) is the exact previous behavior.
        let probe_replay = crate::assets::archive::shared_fresh_scan_probe();
        if let Err(e) = self
            .archive_system
            .init_with_images_probe(&[], probe_replay.as_deref())
        {
            warn!(
                "Failed to initialize archive system: {}. Continuing without archives.",
                e
            );
        }

        if let Err(e) = self.load_manual_archives() {
            warn!(
                "Failed to load manual archives: {}. Continuing without them.",
                e
            );
        }
        // CommandLine.cpp loads mods after the base archive set. Mount them
        // on this manager before any asset definitions are read, so starting
        // another application cannot modify a previously initialized owner.
        if let Some(path) = self.active_mod_path.clone() {
            if let Err(error) = self.archive_system.mount_selected_mod(&path) {
                warn!("Failed to load mod archive '{}': {}", path.display(), error);
            }
        }
        if let Err(e) = self.run_startup_maintenance() {
            warn!("Startup maintenance failed: {}. Continuing.", e);
        }

        // Pristine bone sampling uses the exact mounted source W3D model and
        // does not need a texture device. Normal application startup still
        // initializes textures at this exact point in its ordered setup.
        if let Some((device, queue)) = graphics {
            if let Err(e) = self.texture_manager.init(device, queue) {
                warn!(
                    "Failed to initialize texture manager: {}. Continuing without GPU textures.",
                    e
                );
            }
        }

        // Initialize WW3D Asset Manager - Load object definitions from INIZH.big
        // This matches C++ WW3DAssetManager initialization
        info!("🎮 Initializing WW3D Asset Manager for object definitions and texture lookup");
        let init_start = Instant::now();
        if let Err(e) = self.ww3d_manager.initialize(&mut self.archive_system).await {
            warn!(
                "Failed to initialize WW3D asset manager: {}. Continuing without object definitions.",
                e
            );
        }
        let init_elapsed = init_start.elapsed();
        info!(
            "✅ WW3D Asset Manager initialized in {:.2}s with {} object definitions",
            init_elapsed.as_secs_f64(),
            self.ww3d_manager.object_count()
        );

        // Initialize GameLogic weapon store so templates can be registered
        // This must happen before INI template loading below.
        if let Err(e) = gamelogic::initialize_weapon_store() {
            warn!("Failed to initialize GameLogic weapon store: {}", e);
        }

        // Load weapon, upgrade, and science templates from BIG archives.
        // Matches C++ INI loading order: weapons, upgrades, sciences.
        info!("📋 Loading INI templates (weapons, upgrades, sciences) from BIG archives");
        let template_load_start = Instant::now();
        match crate::assets::ini_template_loader::load_all_ini_templates(&mut self.archive_system)
            .await
        {
            Ok(stats) => {
                self.weapon_definitions = stats.weapon_definitions;
                self.upgrade_definitions = stats.upgrade_definitions;
                self.science_definitions = stats.science_definitions;
                let elapsed = template_load_start.elapsed();
                info!(
                    "✅ INI templates loaded in {:.2}s: {} weapons, {} upgrades, {} sciences",
                    elapsed.as_secs_f64(),
                    stats.weapons_loaded,
                    stats.upgrades_loaded,
                    stats.sciences_loaded
                );
            }
            Err(e) => {
                warn!("INI template loading failed: {}", e);
            }
        }

        self.initialized = true;

        // Print statistics
        let stats = self.get_statistics();
        info!("AssetManager initialized successfully!");
        info!("  Archives: {}", stats.archive_stats.total_archives);
        info!("  Total files: {}", stats.archive_stats.total_files);
        info!("  Unique files: {}", stats.archive_stats.unique_files);
        info!("  Textures cached: {}", stats.textures_cached);
        info!("  Models cached: {}", stats.models_cached);

        Ok(())
    }

    fn runtime_overrides() -> (String, Option<PathBuf>) {
        let mut language = "English".to_string();
        let mut mod_path = None;

        let global = game_engine::common::global_data::read();
        if let Some(lang) = global.get_override("language").and_then(|v| v.as_str()) {
            if !lang.trim().is_empty() {
                language = lang.to_string();
            }
        }
        if let Some(mod_str) = global.get_override("active_mod").and_then(|v| v.as_str()) {
            if !mod_str.trim().is_empty() {
                let candidate = PathBuf::from(mod_str);
                mod_path = std::fs::canonicalize(&candidate).ok().or(Some(candidate));
            }
        }

        (language, mod_path)
    }

    fn language_specific_paths(&self) -> Vec<PathBuf> {
        let lang = self.language.trim();
        if lang.is_empty() {
            return Vec::new();
        }

        let mut candidates = Vec::new();
        let lang_normalized = lang.replace('\\', "/");

        candidates.push(PathBuf::from("Data").join(&lang_normalized));
        candidates.push(PathBuf::from("Data").join(lang_normalized.to_lowercase()));

        if let Ok(cwd) = env::current_dir() {
            candidates.push(cwd.join("Data").join(&lang_normalized));
            candidates.push(cwd.join("Data").join(lang_normalized.to_lowercase()));
        }

        if let Some(mod_path) = &self.active_mod_path {
            candidates.push(mod_path.join("Data").join(&lang_normalized));
        }

        candidates
    }

    fn register_search_paths(&mut self, paths: Vec<PathBuf>) {
        let mut seen = HashSet::new();
        let mut localization_dirs = Vec::new();
        for path in paths {
            // A language subdirectory may also be underneath the mod pack.
            // Keep its loose-file lookup but leave all pack BIGs for the
            // final override pass, once the base scan is complete.
            if self.active_mod_path.as_ref().is_some_and(|root| path.starts_with(root)) {
                continue;
            }
            let key = path.to_string_lossy().to_string();
            if !seen.insert(key.clone()) {
                continue;
            }
            if path.is_file() {
                self.add_manual_big_file(&path);
            } else {
                self.add_search_path_if_exists(&path);
                localization_dirs.extend(Self::discover_localization_dirs(&path));
            }
        }

        if let Some(root) = self.active_mod_path.as_ref().filter(|path| path.is_dir()) {
            localization_dirs.splice(..0, Self::discover_localization_dirs(root));
        }
        if localization_dirs.is_empty() {
            localization_dirs.push(PathBuf::from("Data/Localization"));
            localization_dirs.push(PathBuf::from("Localization"));
        }
        localization::set_search_paths(&localization_dirs);
    }

    fn add_search_path_if_exists<P: AsRef<Path>>(&mut self, path: P) {
        let path = path.as_ref();
        if path.exists() {
            debug!("📂 Adding asset search path: {}", path.display());
            self.archive_system.add_search_path(path);
        } else {
            debug!("Skipping missing asset path: {}", path.display());
        }
    }

    fn add_manual_big_file<P: AsRef<Path>>(&mut self, path: P) {
        let path = path.as_ref();
        let ext_is_big = path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("big"));

        if !ext_is_big {
            warn!(
                "Ignoring manual archive '{}': unsupported extension",
                path.display()
            );
            return;
        }

        if path.exists() {
            debug!("🗃️ Queuing BIG file for manual load: {}", path.display());
            self.manual_big_files.push(path.to_path_buf());
        } else {
            warn!("Manual BIG file not found, skipping: {}", path.display());
        }
    }

    fn load_manual_archives(&mut self) -> Result<()> {
        for big in std::mem::take(&mut self.manual_big_files) {
            debug!("🗃️ Loading BIG archive {}", big.display());
            self.archive_system
                .load_big_file(&big)
                .map_err(|e| anyhow!("Failed to load {}: {}", big.display(), e))?;
        }
        Ok(())
    }

    fn discover_localization_dirs(base: &Path) -> Vec<PathBuf> {
        let mut dirs = Vec::new();
        let primary = base.join("Localization");
        if primary.exists() && primary.is_dir() {
            dirs.push(primary);
        }

        let data_loc = base.join("Data").join("Localization");
        if data_loc.exists() && data_loc.is_dir() {
            dirs.push(data_loc);
        }

        dirs
    }

    /// Update asset manager (cleanup, etc.)
    pub fn update(&mut self) {
        if self.initialized {
            self.audio_manager.update();
        }
    }

    /// Get asset statistics
    pub fn get_statistics(&self) -> AssetStatistics {
        let archive_stats = if self.initialized {
            self.archive_system.get_statistics()
        } else {
            ArchiveStatistics {
                total_archives: 0,
                total_files: 0,
                unique_files: 0,
            }
        };

        let (textures_raw, textures_gpu) = if self.initialized {
            self.texture_manager.get_cache_stats()
        } else {
            (0, 0)
        };

        AssetStatistics {
            archive_stats,
            models_cached: self.model_cache.len(),
            textures_cached: textures_gpu,
            textures_raw_cached: textures_raw,
            initialized: self.initialized,
        }
    }

    /// Clear caches to free memory
    pub fn clear_caches(&mut self) {
        info!("Clearing asset caches");
        self.model_cache.clear();
        self.gun_shapes.clear();
        self.pristine_poses.clear();
        self.w3d_render_object_prototypes = W3dRenderObjectPrototypeRegistry::default();
        self.companion_animation_cache.clear();
        self.missing_model_keys.clear();
        self.texture_manager.clear_cache();
    }

    /// Clear only the known-missing negative model cache.
    ///
    /// Late-provider recovery: archive providers can finish mounting after
    /// early startup load attempts already failed (RenderPipeline::initialize
    /// installs the archive pass-texture provider late). Dropping the
    /// negative cache lets those keys re-attempt resolution through the real
    /// loader without evicting the positive model cache.
    pub fn clear_missing_model_cache(&mut self) {
        self.missing_model_keys.clear();
    }

    /// Search for specific assets
    pub fn search_assets(&self, pattern: &str) -> AssetSearchResults {
        if !self.initialized {
            return AssetSearchResults::default();
        }

        let pattern_lower = pattern.to_lowercase();
        let all_files = self.archive_system.list_all_files();

        let mut models = Vec::new();
        let mut textures = Vec::new();
        let mut audio = Vec::new();
        let mut other = Vec::new();

        for file in all_files {
            let file_lower = file.to_lowercase();
            if !file_lower.contains(&pattern_lower) {
                continue;
            }

            if file_lower.ends_with(".w3d") {
                models.push(file);
            } else if file_lower.ends_with(".tga")
                || file_lower.ends_with(".dds")
                || file_lower.ends_with(".bmp")
                || file_lower.ends_with(".jpg")
                || file_lower.ends_with(".png")
            {
                textures.push(file);
            } else if file_lower.ends_with(".mp3")
                || file_lower.ends_with(".ogg")
                || file_lower.ends_with(".wav")
            {
                audio.push(file);
            } else {
                other.push(file);
            }
        }

        AssetSearchResults {
            models,
            textures,
            audio,
            other,
        }
    }

    /// Is the asset manager initialized?
    pub fn is_initialized(&self) -> bool {
        self.initialized
    }
}

/// Global asset manager instance

/// Initialize the global asset manager
pub async fn init_asset_manager(device: &wgpu::Device, queue: &wgpu::Queue) -> Result<()> {
    init_asset_manager_with_sources(device, queue, &[], None, |_| Ok(()))
        .await
        .map(|_| ())
}

/// Transfer immutable CPU inputs while initialization still exclusively owns
/// the actual mounted manager, before render/audio borrowers can race it.
pub(crate) async fn init_asset_manager_with_sources<T>(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    archive_images: &[crate::assets::archive::ArchiveImage],
    selected_mod: Option<&Path>,
    capture: impl FnOnce(&mut AssetManager) -> Result<T>,
) -> Result<(T, Arc<Mutex<AssetManager>>)> {
    let manager_create_start = Instant::now();
    info!("📂 Creating asset manager and loading BIG archives...");

    let mut manager = AssetManager::new()?;
    if let Some(path) = selected_mod {
        manager.active_mod_path = Some(path.to_owned());
    }
    manager.archive_system.mount_images(archive_images)?;
    let manager_create_duration = manager_create_start.elapsed();
    info!(
        "📂 BIG archives loaded in {:.2}s",
        manager_create_duration.as_secs_f32()
    );

    let wgpu_init_start = Instant::now();
    info!("🖥️ Initializing WGPU asset resources...");
    manager.init(device, queue).await?;
    let wgpu_init_duration = wgpu_init_start.elapsed();
    info!(
        "🖥️ WGPU asset resources initialized in {:.2}s",
        wgpu_init_duration.as_secs_f32()
    );

    let sources = capture(&mut manager)?;

    let application_assets = Arc::new(Mutex::new(manager));
    {
        let services = crate::main_services::main_services();
        let mut slot = lock_or_recover(&services.asset_manager);
        if slot.is_some() {
            return Err(anyhow!("Asset manager already initialized"));
        }
        *slot = Some(Arc::clone(&application_assets));
    }

    // Start music on this task (has CommonServices/MainServices TLS). A
    // spawn_blocking worker has empty TLS and panics inside TheAudio.
    {
        let mut manager = lock_or_recover(&application_assets);
        if let Err(err) = manager.start_background_music().await {
            warn!("Failed to start background music: {}", err);
        }
    }

    info!(
        "Global asset manager initialized (Total: {:.2}s)",
        (manager_create_duration + wgpu_init_duration).as_secs_f32()
    );
    Ok((sources, application_assets))
}

/// Get reference to global asset manager
pub fn get_asset_manager() -> Option<Arc<Mutex<AssetManager>>> {
    // Callers treat None as "no catalogue"; never panic on unbound MainServices.
    let services = crate::main_services::try_main_services()?;
    lock_or_recover(&services.asset_manager).clone()
}

/// Convenience functions for common operations
pub async fn load_cnc_unit_model(unit_name: &str) -> Result<()> {
    let manager = get_asset_manager().ok_or_else(|| anyhow!("Asset manager not initialized"))?;
    #[cfg(not(target_arch = "wasm32"))]
    {
        let unit_name = unit_name.to_owned();
        blocking::unblock(move || -> Result<()> {
            let mut manager = lock_or_recover(&manager);
            manager.load_cnc_model_sync(&unit_name)?;
            Ok(())
        })
        .await?;
    }
    #[cfg(target_arch = "wasm32")]
    lock_or_recover(&manager).load_cnc_model_sync(unit_name)?;

    info!("Loaded C&C unit model: {}", unit_name);
    Ok(())
}
