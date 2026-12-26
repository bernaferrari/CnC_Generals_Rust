// game_lod.rs - Game Level of Detail system
// Loads GameLOD.ini and exposes dynamic LOD parameters used by gameplay systems.

use crate::common::ini::ini_game_data::{GlobalData, get_global_data};
use crate::common::ini::ini_game_lod::{
    DynamicGameLODLevel, StaticGameLODInfo, StaticGameLODLevel,
    get_game_lod_manager, get_game_lod_manager_mut, set_dynamic_lod_level,
};
use crate::common::ini::{INI, INILoadType};
use crate::common::user_preferences::UserPreferences;

fn set_lod_hook(slot: &std::sync::Mutex<Option<fn()>>, hook: fn()) {
    *slot.lock().unwrap_or_else(|p| p.into_inner()) = Some(hook);
}

/// Terrain/Shadow slices register these; Common only invokes them.
pub fn register_rebuild_shadows(hook: fn()) {
    let services = crate::common::common_services::common_services();
    set_lod_hook(&services.system.rebuild_shadows, hook);
}
pub fn register_rebuild_shoreline(hook: fn()) {
    let services = crate::common::common_services::common_services();
    set_lod_hook(&services.system.rebuild_shoreline, hook);
}
pub fn register_rebuild_tank_tracks(hook: fn()) {
    let services = crate::common::common_services::common_services();
    set_lod_hook(&services.system.rebuild_tank_tracks, hook);
}
pub fn register_adjust_client_lod(hook: fn(i32)) {
    let services = crate::common::common_services::common_services();
    *services
        .system
        .adjust_client_lod
        .lock()
        .unwrap_or_else(|p| p.into_inner()) = Some(hook);
}

/// C++ `TheGlobalData->m_useShadowDecals` (Options "2D Shadows").
///
/// Options writes `writable.use_shadow_decals`; LOD / GameData.ini write
/// `GlobalData.use_shadow_decals`. Live addShadow / blob collect read this
/// helper so both stores stay one C++ field.
pub fn use_shadow_decals() -> bool {
    if let Ok(runtime) = crate::common::global_data::read_safe() {
        return runtime.writable.use_shadow_decals;
    }
    get_global_data()
        .map(|global| global.read().use_shadow_decals)
        .unwrap_or(true)
}

/// C++ `TheGlobalData->m_useShadowVolumes` (Options "3D Shadows"), read the
/// same way as [`use_shadow_decals`].
pub fn use_shadow_volumes() -> bool {
    if let Ok(runtime) = crate::common::global_data::read_safe() {
        return runtime.writable.use_shadow_volumes;
    }
    get_global_data()
        .map(|global| global.read().use_shadow_volumes)
        .unwrap_or(true)
}

fn sync_writable_shadow_decals(use_volumes: bool, use_decals: bool) {
    if let Ok(mut runtime) = crate::common::global_data::write_safe() {
        runtime.writable.use_shadow_volumes = use_volumes;
        runtime.writable.use_shadow_decals = use_decals;
    }
}

/// LOD levels
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LodLevel {
    High = 0,
    Medium = 1,
    Low = 2,
}

/// LOD manager
pub struct GameLod {
    current_level: LodLevel,
}

impl Default for GameLod {
    fn default() -> Self {
        Self::new()
    }
}

impl GameLod {
    pub fn new() -> Self {
        Self {
            current_level: LodLevel::High,
        }
    }

    pub fn set_level(&mut self, level: LodLevel) {
        self.current_level = level;
    }

    pub fn get_level(&self) -> LodLevel {
        self.current_level
    }
}

// Remaining classic probe/cache adapters; live level authority is on GameLODManager.
/// The receiving session effects of an application LOD request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionStaticLodResult {
    /// Apply these preset-owned track controls to the receiving session.
    Apply {
        level: StaticGameLODLevel,
        rules: crate::common::ini::ini_game_data::TerrainTrackRules,
        /// Effective receiver-facing tree choice after this preset or Custom
        /// preference has been applied to GameData.
        use_trees: bool,
    },
    /// Static LOD is disabled. C++ changes current level to Custom without
    /// applying settings or rebuilding tracks, so update only the owner marker.
    MarkerOnly { level: StaticGameLODLevel, use_trees: bool },
}

fn canonical_static_lod_name(value: &str) -> Option<&'static str> {
    match value.trim().to_ascii_lowercase().as_str() {
        "low" => Some("Low"),
        "medium" => Some("Medium"),
        "high" => Some("High"),
        "custom" => Some("Custom"),
        "unknown" => Some("Unknown"),
        _ => None,
    }
}

pub fn set_dynamic_lod(name: &str) {
    if let Some(level) = DynamicGameLODLevel::from_str(name) {
        set_dynamic_lod_level(level);
    }
}

pub fn set_dynamic_lod_from_string(value: &str) {
    let normalized = value.trim().to_ascii_lowercase();
    let mapped = match normalized.as_str() {
        "veryhigh" | "very_high" | "very high" => "VeryHigh",
        "high" => "High",
        "medium" => "Medium",
        "low" => "Low",
        _ => value.trim(),
    };
    if mapped.is_empty() {
        return;
    }
    set_dynamic_lod(mapped);
}

pub fn get_dynamic_lod() -> String {
    get_game_lod_manager()
        .get_dynamic_lod_level()
        .to_str()
        .to_owned()
}

pub fn set_static_lod_from_string(value: &str) {
    apply_static_lod_from_string(value, None);
}

/// Return the receiving session effect to a compatibility caller. Custom
/// carries a reapply signal so the caller can preserve its owned track rules.
pub fn set_static_lod_from_string_for_session(value: &str) -> Option<SessionStaticLodResult> {
    let mut effect = None;
    set_static_lod_from_string_for_session_with(value, |result| effect = Some(result));
    effect
}

/// Deliver track detail to the receiving session after applying the rules and
/// before committing the application's current static LOD.
pub fn set_static_lod_from_string_for_session_with(
    value: &str,
    mut receive: impl FnMut(SessionStaticLodResult),
) {
    apply_static_lod_from_string(value, Some(&mut receive));
}

fn apply_static_lod_from_string(
    value: &str,
    receive: Option<&mut dyn FnMut(SessionStaticLodResult)>,
) {
    let Some(mapped) = canonical_static_lod_name(value) else {
        return;
    };
    let level = StaticGameLODLevel::from_str(mapped).expect("canonical StaticGameLOD level");
    let Some(global_data) = get_global_data() else {
        return;
    };
    if !global_data.read().enable_static_lod {
        get_game_lod_manager_mut().set_current_static_lod_level(StaticGameLODLevel::Custom);
        if let Some(receive) = receive {
            let use_trees = global_data.read().use_trees;
            receive(SessionStaticLodResult::MarkerOnly {
                level: StaticGameLODLevel::Custom,
                use_trees,
            });
        }
        return;
    }
    if level == StaticGameLODLevel::Unknown {
        return;
    }

    let apply = level == StaticGameLODLevel::Custom
        || get_game_lod_manager().get_static_lod_level() != level;
    if apply && apply_static_lod_level(level, receive.is_none()).is_none() {
        return;
    }
    // An application preset may already be active in another session. The
    // receiving owner performs its own same-level check without a manager loan.
    if let Some(receive) = receive
        && let Some(rules) = resolve_session_track_rules(level)
    {
        let use_trees = global_data.read().use_trees;
        receive(SessionStaticLodResult::Apply {
            level,
            rules,
            use_trees,
        });
    }
    if apply {
        get_game_lod_manager_mut().set_current_static_lod_level(level);
    }
}

/// Extract only preset-owned track edge controls. The receiving session keeps
/// its own MaxTerrainTracks/MakeTrackMarks values. Custom returns a signal
/// payload; Main deliberately ignores those placeholder fields and reapplies
/// its current receiving rules.
fn resolve_session_track_rules(
    level: StaticGameLODLevel,
) -> Option<crate::common::ini::ini_game_data::TerrainTrackRules> {
    use crate::common::ini::ini_game_data::TerrainTrackRules;
    if level == StaticGameLODLevel::Custom {
        return Some(TerrainTrackRules::default());
    }
    let index = level.to_index()?;
    let preset = get_game_lod_manager().static_game_lod_info[index].clone();
    let mut rules = TerrainTrackRules::default();
    rules.max_tank_track_edges = preset.max_tank_track_edges;
    rules.max_tank_track_opaque_edges = preset.max_tank_track_opaque_edges;
    rules.max_tank_track_fade_delay = preset.max_tank_track_fade_delay;
    Some(rules)
}

/// Apply StaticGameLOD settings to GlobalData.
/// Matches C++ GameLODManager::applyStaticLODLevel().
fn apply_static_lod_level(
    level: StaticGameLODLevel,
    legacy_terrain_tracks: bool,
) -> Option<()> {
    let index = level.to_index()?;

    if level == StaticGameLODLevel::Custom {
        refresh_custom_static_lod_level(legacy_terrain_tracks);
    }

    let lod_info = get_game_lod_manager().static_game_lod_info[index].clone();
    let requested_trees = level != StaticGameLODLevel::Custom || lod_info.use_trees;

    let Some(global_data) = get_global_data() else {
        return None;
    };
    let mut global = global_data.write();

    let prev_shadow_volumes = global.use_shadow_volumes;
    let prev_shadow_decals = global.use_shadow_decals;
    let prev_soft_water = global.show_soft_water_edge;

    let prev_texture = global.texture_reduction_factor;
    let requested_texture_reduction = lod_info.texture_reduction;

    global.max_particle_count = lod_info.max_particle_count;
    global.use_shadow_volumes = lod_info.use_shadow_volumes;
    global.use_shadow_decals = lod_info.use_shadow_decals;
    global.use_cloud_map = lod_info.use_cloud_map;
    global.use_light_map = lod_info.use_light_map;
    global.show_soft_water_edge = lod_info.show_soft_water_edge;
    if legacy_terrain_tracks {
        global.max_tank_track_edges = lod_info.max_tank_track_edges;
        global.max_tank_track_opaque_edges = lod_info.max_tank_track_opaque_edges;
        global.max_tank_track_fade_delay = lod_info.max_tank_track_fade_delay;
    }
    global.texture_reduction_factor = requested_texture_reduction;
    global.use_tree_sway = lod_info.use_tree_sway;
    global.use_draw_module_lod = !lod_info.use_buildup_scaffolds;
    global.use_heat_effects = lod_info.use_heat_effects;
    global.enable_dynamic_lod = lod_info.enable_dynamic_lod;
    global.use_fps_limit = lod_info.use_fps_limit;
    global.use_trees = requested_trees;
    drop(global);
    sync_writable_shadow_decals(lod_info.use_shadow_volumes, lod_info.use_shadow_decals);

    // C++ GameLODManager::applyStaticLODLevel client/terrain side effects.
    if requested_texture_reduction != prev_texture {
        let services = crate::common::common_services::common_services();
        let hook = *services.system.adjust_client_lod.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(hook) = hook {
            hook(0);
        }
    }
    if lod_info.use_shadow_volumes != prev_shadow_volumes
        || lod_info.use_shadow_decals != prev_shadow_decals
    {
        let services = crate::common::common_services::common_services();
        let hook = *services.system.rebuild_shadows.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(hook) = hook {
            hook();
        }
    }
    if lod_info.show_soft_water_edge != prev_soft_water {
        let services = crate::common::common_services::common_services();
        let hook = *services.system.rebuild_shoreline.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(hook) = hook {
            hook();
        }
    }
    if legacy_terrain_tracks {
        let services = crate::common::common_services::common_services();
        let hook = *services.system.rebuild_tank_tracks.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(hook) = hook {
            hook();
        }
    }
    Some(())
}

/// Mirrors C++ `GameLODManager::refreshCustomStaticLODLevel`.
///
/// The options menu writes custom display settings into GlobalData before selecting
/// `STATIC_GAME_LOD_CUSTOM`; the C++ manager snapshots those live values into the
/// Custom LOD slot before applying it.
fn refresh_custom_static_lod_level(legacy_terrain_tracks: bool) {
    let Some(global_data) = get_global_data() else {
        return;
    };
    let global = global_data.read();
    let mut manager = get_game_lod_manager_mut();
    if let Some(index) = StaticGameLODLevel::Custom.to_index() {
        refresh_custom_static_lod_info_from_global(
            &mut manager.static_game_lod_info[index],
            &global,
            legacy_terrain_tracks,
        );
    }
}

fn refresh_custom_static_lod_info_from_global(
    lod_info: &mut StaticGameLODInfo,
    global: &GlobalData,
    legacy_terrain_tracks: bool,
) {
    lod_info.max_particle_count = global.max_particle_count;
    lod_info.use_shadow_volumes = global.use_shadow_volumes;
    lod_info.use_shadow_decals = global.use_shadow_decals;
    lod_info.use_cloud_map = global.use_cloud_map;
    lod_info.use_light_map = global.use_light_map;
    lod_info.show_soft_water_edge = global.show_soft_water_edge;
    if legacy_terrain_tracks {
        lod_info.max_tank_track_edges = global.max_tank_track_edges;
        lod_info.max_tank_track_opaque_edges = global.max_tank_track_opaque_edges;
        lod_info.max_tank_track_fade_delay = global.max_tank_track_fade_delay;
    }
    lod_info.use_buildup_scaffolds = !global.use_draw_module_lod;
    lod_info.use_heat_effects = global.use_heat_effects;
    lod_info.use_tree_sway = lod_info.use_buildup_scaffolds;
    lod_info.texture_reduction = global.texture_reduction_factor;
    lod_info.use_fps_limit = global.use_fps_limit;
    lod_info.enable_dynamic_lod = global.enable_dynamic_lod;
    lod_info.use_trees = global.use_trees;
}

pub fn get_static_lod() -> String {
    get_game_lod_manager()
        .get_static_lod_level()
        .to_str()
        .to_owned()
}

pub fn set_ideal_static_lod_from_string(value: &str) {
    let Some(mapped) = canonical_static_lod_name(value) else {
        return;
    };
    get_game_lod_manager_mut().set_ideal_static_lod_level(
        StaticGameLODLevel::from_str(mapped).expect("canonical ideal StaticGameLOD level"),
    );
}

pub fn get_ideal_static_lod() -> String {
    get_game_lod_manager()
        .get_ideal_static_lod_level()
        .to_str()
        .to_owned()
}

/// What draws the picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum GraphicsChip {
    /// The processor pretends to be one.
    Software,
    /// A small chip that borrows the processor's memory.
    Shared,
    /// A graphics card, or an Apple chip.
    Fast,
}

/// The detail a machine starts with until its player chooses.
fn suitable_detail(chip: Option<GraphicsChip>, cores: usize) -> StaticGameLODLevel {
    match (chip, cores) {
        (Some(GraphicsChip::Software), _) => StaticGameLODLevel::Low,
        (Some(GraphicsChip::Fast), 4..) => StaticGameLODLevel::High,
        (Some(GraphicsChip::Fast), _) | (_, 4..) => StaticGameLODLevel::Medium,
        _ => StaticGameLODLevel::Low,
    }
}

fn recommend_detail(chip: Option<GraphicsChip>) -> StaticGameLODLevel {
    let cores = std::thread::available_parallelism().map_or(4, |cores| cores.get());
    let level = suitable_detail(chip, cores);
    get_game_lod_manager_mut().set_ideal_static_lod_level(level);
    level
}

/// The detail recommended for this machine. A recommendation is never written
/// to the player's options: a better machine or a better guess counts at once.
pub fn recommended_static_lod() -> String {
    let known = get_game_lod_manager().get_ideal_static_lod_level();
    let level = if known == StaticGameLODLevel::Unknown { recommend_detail(None) } else { known };
    level.to_str().to_owned()
}

/// Earlier versions wrote their own guess, nearly always Low, as if the player
/// had chosen it. Take that guess back once; a real choice stays.
fn forget_guessed_detail(prefs: &mut UserPreferences) {
    let Some(guess) = prefs.remove("IdealStaticGameLOD") else {
        return;
    };
    if prefs.get_string("StaticGameLOD").is_some_and(|level| level.eq_ignore_ascii_case(&guess)) {
        prefs.remove("StaticGameLOD");
    }
    let _ = prefs.write();
}

#[doc(hidden)]
pub fn reset_static_lod_state_for_tests() {
    let mut manager = get_game_lod_manager_mut();
    manager.set_current_static_lod_level(StaticGameLODLevel::Unknown);
    manager.set_ideal_static_lod_level(StaticGameLODLevel::Unknown);
}

/// Give a machine without a chosen level its recommended one.
pub fn ensure_static_lod_applied() {
    let unknown = get_game_lod_manager().get_static_lod_level() == StaticGameLODLevel::Unknown;
    if unknown {
        let level = recommended_static_lod();
        set_static_lod_from_string(&level);
    }
}

/// Load GameLOD.ini and the player's options and apply the chosen detail. Only
/// a player who never chose has `graphics` looked at.
pub fn load_game_lod_ini_and_options(graphics: impl FnOnce() -> Option<GraphicsChip>) {
    let services = crate::common::common_services::common_services();
    {
        let mut loaded = services
            .system
            .game_lod_ini_loaded
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if *loaded {
            return;
        }
        *loaded = true;
    }

    crate::common::ini::ini_game_lod::init_game_lod_manager();

    let mut ini = INI::new();
    if let Some(path) = crate::common::system::install_layout::resolve_data_ini_file("Data/INI/GameLOD.ini")
        && let Err(err) = ini.load(&path, INILoadType::Overwrite)
    {
        eprintln!("Failed to load GameLOD INI '{}': {err}", path.display());
    }

    refresh_custom_static_lod_level(true);

    let mut prefs = UserPreferences::new();
    let _ = prefs.load("Options.ini");
    forget_guessed_detail(&mut prefs);
    let user_detail = prefs
        .get_string("StaticGameLOD")
        .cloned()
        .unwrap_or_else(|| "Unknown".to_string());

    if user_detail.eq_ignore_ascii_case("Custom") {
        if let Some(global_data) = get_global_data() {
            let mut global = global_data.write();
            if let Some(v) = prefs.get_int("TextureReduction") {
                if v >= 0 {
                    global.texture_reduction_factor = v;
                }
            }
            if let Some(v) = prefs.get_bool("UseShadowVolumes") {
                global.use_shadow_volumes = v;
            }
            if let Some(v) = prefs.get_bool("UseShadowDecals") {
                global.use_shadow_decals = v;
            }
            if let Some(v) = prefs.get_int("MaxParticleCount") {
                global.max_particle_count = v;
            }
            if let Some(v) = prefs.get_bool("UseLightMap") {
                global.use_light_map = v;
            }
            if let Some(v) = prefs.get_bool("UseCloudMap") {
                global.use_cloud_map = v;
            }
            if let Some(v) = prefs.get_bool("ShowSoftWaterEdge") {
                global.show_soft_water_edge = v;
            }
            // C++ OptionPreferences keys (OptionsMenu.cpp), not GameLOD.ini names.
            if let Some(v) = prefs.get_bool("HeatEffects") {
                global.use_heat_effects = v;
            }
            if let Some(v) = prefs.get_bool("ShowTrees") {
                global.use_trees = v;
            }
            if let Some(v) = prefs.get_bool("DynamicLOD") {
                global.enable_dynamic_lod = v;
            }
            if let Some(v) = prefs.get_bool("FPSLimit") {
                global.use_fps_limit = v;
            }
            if let Some(v) = prefs.get_bool("BuildingOcclusion") {
                global.enable_behind_building_markers = v;
            }
            if let Some(v) = prefs.get_bool("ExtraAnimations") {
                // ExtraAnimations=yes → extra enabled → useDrawModuleLOD false
                global.use_draw_module_lod = !v;
                global.use_tree_sway = !global.use_draw_module_lod;
            }
        }
        if let Some(global_data) = get_global_data() {
            let global = global_data.read();
            sync_writable_shadow_decals(global.use_shadow_volumes, global.use_shadow_decals);
        }
    }

    if user_detail.eq_ignore_ascii_case("Unknown") {
        recommend_detail(graphics());
        ensure_static_lod_applied();
    } else {
        set_static_lod_from_string(&user_detail);
    }
}

pub fn get_slow_death_scale() -> f32 {
    // C++ TheGameLODManager->getSlowDeathScale() reads the live field
    // copied by setDynamicLODLevel / applyDynamicLODLevel.
    get_game_lod_manager().get_slow_death_scale()
}

#[cfg(test)]
#[path = "game_lod/tests.rs"]
mod tests;

#[cfg(test)]
#[path = "game_lod/level_authority_tests.rs"]
mod lod_level_acceptance_controls;

#[cfg(test)]
#[path = "game_lod/static_request_tests.rs"]
mod static_request_controls;
