////////////////////////////////////////////////////////////////////////////////
//                                                                            //
//  (c) 2001-2003 Electronic Arts Inc.                                       //
//                                                                            //
////////////////////////////////////////////////////////////////////////////////

// Asset manager - coordinates all asset loading systems

mod audio;
mod barrel_counts;
mod catalog;
mod lifecycle;
mod maintenance;
mod models;
mod presentation;
mod prototypes;
mod textures;

use crate::assets::{
    archive::{ArchiveFileSystem, ArchiveStatistics},
    audio::AudioManager,
    models::{W3DLoader, W3DModel, W3dAnimation},
    textures::TextureManager,
    ww3d_asset_manager::WW3DAssetManager,
};
use barrel_counts::WeaponBarrelCountCacheKey;
use models::CompanionAnimationCacheKey;
use prototypes::W3dRenderObjectPrototypeRegistry;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

// Retained for `splash_damage_completion_tests.rs`, which imports `super::*`.
#[cfg(all(test, not(target_arch = "wasm32")))]
use std::fs::File;
#[cfg(all(test, not(target_arch = "wasm32")))]
use std::io::{Read, Write};
#[cfg(all(test, not(target_arch = "wasm32")))]
use std::path::Path;
#[cfg(all(test, not(target_arch = "wasm32")))]
use std::process::{Command, Stdio};
#[cfg(all(test, not(target_arch = "wasm32")))]
use std::sync::Mutex;

pub use audio::{play_cnc_sound_effect, play_cnc_sound_effect_scaled, toggle_cnc_music};
pub(crate) use lifecycle::init_asset_manager_with_sources;
pub use lifecycle::{get_asset_manager, init_asset_manager, load_cnc_unit_model};
pub(crate) use presentation::{
    apply_live_draw_transition_playback_for_object,
    select_presentation_draw_models_for_conditions,
};
pub use presentation::{
    resolve_presentation_draw_models_for_conditions,
    resolve_presentation_model_key_for_conditions,
};
pub use prototypes::{W3dRenderObjectPrototype, W3dRenderObjectPrototypeKind};

/// Complete asset management system for C&C Generals
pub struct AssetManager {
    /// Instance-owned mesh-resolve honesty + missing-W3D diagnostics.
    pub mesh_resolve: crate::assets::mesh_asset_resolve::MeshResolveState,
    /// Archive file system for reading BIG files
    archive_system: ArchiveFileSystem,
    /// Audio manager for music and sound effects
    audio_manager: AudioManager,
    /// W3D model loader
    model_loader: W3DLoader,
    /// Texture manager
    texture_manager: TextureManager,
    /// WW3D Asset Manager for object definitions and texture lookup
    ww3d_manager: WW3DAssetManager,
    /// Effective native weapons parsed from the same archive content load.
    weapon_definitions: generals_sim::weapon::WeaponCatalog,
    /// Effective upgrades and mask allocation from this application's archives.
    upgrade_definitions: Option<game_engine::common::system::upgrade::UpgradeCenter>,
    /// Science identities and effective definitions from this application's archives.
    science_definitions: Option<game_engine::common::rts::science::ScienceStore>,
    /// Cache of loaded models
    model_cache: HashMap<String, W3DModel>,
    /// C++ `WW3DAssetManager`-style source records for render-object names.
    ///
    /// This deliberately remains separate from `model_cache`: ordinary whole-file
    /// model loads are allowed to use presentation aliases, whereas an external
    /// HLOD child must resolve only a source-authored full prototype identity.
    w3d_render_object_prototypes: W3dRenderObjectPrototypeRegistry,
    /// Validated C++ `Drawable::getBarrelCount` answers keyed by the exact
    /// Object INI identity and active ModelCondition bit bank.  Entries are
    /// populated only from models which are already resident in
    /// [`Self::model_cache`]; combat callers must never turn a barrel lookup
    /// into archive I/O or a renderer-to-GameLogic mutation.
    weapon_barrel_count_cache: HashMap<WeaponBarrelCountCacheKey, [Option<u8>; 3]>,
    pub(super) pristine_poses: super::pristine_bones::PristinePoses,
    pub(super) gun_shapes: HashMap<super::pristine_bones::GunBinding, Option<super::models::Barrel>>,
    /// Exact raw-animation companions keyed by the full frozen Draw identity
    /// and the compatible source hierarchy. `None` memoizes a failed exact
    /// prewarm so render collection neither retries archive I/O nor selects a
    /// local clip by ordinal.
    companion_animation_cache: HashMap<CompanionAnimationCacheKey, Option<Arc<W3dAnimation>>>,
    /// Negative lookup keys and their attempted W3D names. Aliases can refer to the same miss.
    missing_model_keys: HashMap<String, Arc<str>>,
    /// Initialization status
    initialized: bool,
    /// Active localization language
    language: String,
    /// Active mod root (if any)
    active_mod_path: Option<PathBuf>,
    /// Explicit BIG files to mount after core init
    manual_big_files: Vec<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum W3dAssetSource {
    Extracted(PathBuf),
    Archive,
}

#[cfg(all(
    target_arch = "wasm32",
    target_os = "unknown",
    not(target_feature = "atomics")
))]
// SAFETY: wasm32-only. The loader/manager members (`TextureManager`,
// `W3DLoader`, `WW3DAssetManager`, the `W3DModel` cache) own `Rc`-backed wgpu
// texture handles, which are `!Send` on the web backend — but wasm32 has no
// threads, so they can never reach another thread. The impl only satisfies
// the `Send` bounds of the wasm plumbing owning the manager.
unsafe impl Send for AssetManager {}

/// Summary of a model warmup pass.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct ModelPrewarmStats {
    pub requested: usize,
    pub cache_hits: usize,
    pub resolved: usize,
    pub missing: usize,
}

/// Asset manager statistics
#[derive(Debug)]
pub struct AssetStatistics {
    pub archive_stats: ArchiveStatistics,
    pub models_cached: usize,
    pub textures_cached: usize,
    pub textures_raw_cached: usize,
    pub initialized: bool,
}

/// Asset search results
#[derive(Debug, Default)]
pub struct AssetSearchResults {
    pub models: Vec<String>,
    pub textures: Vec<String>,
    pub audio: Vec<String>,
    pub other: Vec<String>,
}

impl AssetSearchResults {
    pub fn total_results(&self) -> usize {
        self.models.len() + self.textures.len() + self.audio.len() + self.other.len()
    }
}

#[cfg(test)]
mod tests;

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "splash_damage_completion_tests.rs"]
mod splash_damage_completion_tests;
