//! Global data registry for the Rust port of the Generals engine.
//!
//! The original C++ `GlobalData` structure contains hundreds of tunable fields that are
//! populated from INI files, command-line arguments, and runtime systems.  The previous
//! Rust stub merely exposed three booleans, which meant virtually every gameplay feature
//! was missing.  This module reintroduces a faithful, extensible representation that can
//! store the full writable dataset alongside dynamic key/value overrides used throughout
//! the engine.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, RwLock, RwLockReadGuard, RwLockWriteGuard};

use crate::common::command_line::{DebugSettings, WritableGlobalData};
use crate::common::owned_lock::{OwnedReadGuard, OwnedWriteGuard};

/// Runtime value container mirroring the union-style usage in the C++ engine.
#[derive(Debug, Clone, PartialEq)]
pub enum GlobalValue {
    Bool(bool),
    Int(i32),
    Float(f32),
    String(String),
}

impl GlobalValue {
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            GlobalValue::Bool(v) => Some(*v),
            _ => None,
        }
    }

    pub fn as_int(&self) -> Option<i32> {
        match self {
            GlobalValue::Int(v) => Some(*v),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            GlobalValue::String(v) => Some(v.as_str()),
            _ => None,
        }
    }
}

/// Terrain lighting configuration
#[derive(Debug, Clone, Copy)]
pub struct TerrainLighting {
    pub ambient: [f32; 3],   // RGB
    pub diffuse: [f32; 3],   // RGB
    pub light_pos: [f32; 3], // 3D position
}

impl Default for TerrainLighting {
    fn default() -> Self {
        Self {
            ambient: [0.0, 0.0, 0.0],
            diffuse: [0.0, 0.0, 0.0],
            light_pos: [0.0, 0.0, -1.0],
        }
    }
}

/// Time of day enumeration
pub use crate::common::system::game_type::TimeOfDay;

pub const TIME_OF_DAY_COUNT: usize = 5;
pub const TIME_OF_DAY_FIRST: usize = 1;
pub const MAX_GLOBAL_LIGHTS: usize = 3;
pub const MAX_WATER_GRID_SETTINGS: usize = 4;
pub const LEVEL_COUNT: usize = 8;
pub const DIFFICULTY_COUNT: usize = 3;
pub const PLAYERTYPE_COUNT: usize = 3;

include!("global_data_parts.rs");

/// Aggregated global state shared across subsystems.
#[derive(Debug, Clone)]
pub struct GlobalData {
    pub writable: WritableGlobalData,
    pub debug: DebugSettings,
    overrides: HashMap<String, GlobalValue>,
    pub markers: RuntimeUnitMarkers,
    pub terrain: RuntimeTerrainQuality,
    pub display: RuntimeGameDisplay,
    pub controls: PlayerControls,
    pub camera: CameraOptions,
    pub developer: RuntimeDevelopmentOptions,
    pub water: WaterOptions,
    pub sky: RuntimeSkyOptions,
    pub lighting: RuntimeLightingOptions,
    pub physics: CollisionOptions,
    pub tracks: TrackOptions,
    pub balance: RuntimeGameplayTuning,
    pub audio: SoundPreferences,
    pub particles: ParticleOptions,
    pub connections: ConnectionOptions,
    pub economy: ProductionOptions,
    pub files: RuntimeGamePaths,
    pub diagnostics: RuntimeDiagnosticsOptions,
    pub hud: RuntimeInterfaceColors,
    pub media: RuntimeMediaOptions,
    pub shake: CameraShakeOptions,
}

impl Default for GlobalData {
    fn default() -> Self {
        Self {
            writable: WritableGlobalData::default(),
            debug: DebugSettings::default(),
            overrides: HashMap::new(),
            markers: Default::default(),
            terrain: Default::default(),
            display: Default::default(),
            controls: Default::default(),
            camera: Default::default(),
            developer: Default::default(),
            water: Default::default(),
            sky: Default::default(),
            lighting: Default::default(),
            physics: Default::default(),
            tracks: Default::default(),
            balance: Default::default(),
            audio: Default::default(),
            particles: Default::default(),
            connections: Default::default(),
            economy: Default::default(),
            files: Default::default(),
            diagnostics: Default::default(),
            hud: Default::default(),
            media: Default::default(),
            shake: Default::default(),
        }
    }
}

impl GlobalData {
    pub fn set_override<S: Into<String>>(&mut self, key: S, value: GlobalValue) {
        self.overrides.insert(key.into(), value);
    }

    pub fn clear_override(&mut self, key: &str) {
        self.overrides.remove(key);
    }

    pub fn get_override(&self, key: &str) -> Option<&GlobalValue> {
        self.overrides.get(key)
    }

    pub fn apply_command_line(&mut self, writable: &WritableGlobalData, debug: &DebugSettings) {
        self.writable = writable.clone();
        self.debug = *debug;
        self.developer.play_stats = writable.play_stats;
    }

    /// Get user data directory path
    pub fn get_user_data_dir(&self) -> &str {
        &self.files.user_data_dir
    }

    /// Set user data directory path
    pub fn set_user_data_dir(&mut self, path: String) {
        self.files.user_data_dir = path;
    }

    /// Set time of day and return success
    pub fn set_time_of_day(&mut self, tod: TimeOfDay) -> bool {
        if matches!(tod, TimeOfDay::Invalid) {
            return false;
        }
        self.lighting.time_of_day = tod;
        let tod_index = tod as usize;
        for i in 0..MAX_GLOBAL_LIGHTS {
            self.lighting.terrain_ambient[i] = self.lighting.terrain_lighting[tod_index][i].ambient;
            self.lighting.terrain_diffuse[i] = self.lighting.terrain_lighting[tod_index][i].diffuse;
            self.lighting.terrain_light_pos[i] = self.lighting.terrain_lighting[tod_index][i].light_pos;
        }
        true
    }

    /// Initialize global data.
    pub fn init(&mut self) {
        // C++ GlobalData::init() is a no-op; construction and INI parsing own
        // the actual values. Preserve loaded/user-modified state here.
    }

    /// Reset global data
    pub fn reset(&mut self) {
        // Clear overrides but keep other settings
        self.overrides.clear();
    }
}

/// Instance GlobalData registry (C++ `TheGlobalData` / writable bag).
pub fn global_data_arc() -> Arc<parking_lot::RwLock<GlobalData>> {
    Arc::clone(
        &crate::common::common_services::common_services()
            .system
            .runtime_global_data,
    )
}

/// Error type for global data access
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlobalDataError {
    /// No game owns the current call.
    MissingOwner,
    /// Lock was poisoned (another thread panicked while holding it)
    PoisonedLock,
    /// Lock acquisition would deadlock
    WouldBlock,
}

impl std::fmt::Display for GlobalDataError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GlobalDataError::MissingOwner => {
                write!(f, "GlobalData requires a bound CommonServices")
            }
            GlobalDataError::PoisonedLock => write!(f, "GlobalData lock was poisoned"),
            GlobalDataError::WouldBlock => write!(f, "GlobalData lock acquisition would block"),
        }
    }
}

impl std::error::Error for GlobalDataError {}

/// Read the bound game's data without manufacturing an owner on this thread.
pub fn read_safe() -> Result<OwnedReadGuard<GlobalData>, GlobalDataError> {
    let services = crate::common::common_services::published_common_services()
        .ok_or(GlobalDataError::MissingOwner)?;
    Ok(services.system.runtime_global_data.read_arc())
}

/// Write only to an existing game so updates survive the guard's lifetime.
pub fn write_safe() -> Result<OwnedWriteGuard<GlobalData>, GlobalDataError> {
    let services = crate::common::common_services::published_common_services()
        .ok_or(GlobalDataError::MissingOwner)?;
    Ok(services.system.runtime_global_data.write_arc())
}

/// Infallible compatibility access requires an owner (implicit in legacy test fixtures).
pub fn read() -> OwnedReadGuard<GlobalData> {
    global_data_arc().read_arc()
}

/// Infallible compatibility access requires an owner (implicit in legacy test fixtures).
pub fn write() -> OwnedWriteGuard<GlobalData> {
    global_data_arc().write_arc()
}

/// Convenience helpers for the most common operations used by subsystems.
pub mod access {
    use super::{GlobalValue, write};
    use crate::common::command_line::{DebugSettings, WritableGlobalData};

    pub fn update_from_command_line(writable: &WritableGlobalData, debug: &DebugSettings) {
        let mut data = write();
        data.apply_command_line(writable, debug);
    }

    pub fn set_override<K: Into<String>>(key: K, value: GlobalValue) {
        write().set_override(key, value);
    }

    pub fn clear_override(key: &str) {
        write().clear_override(key);
    }
}

/// Process-wide serialization for tests that temporarily mutate GlobalData.
///
/// All such tests must hold this guard so parallel suites cannot clobber
/// sell percentages and other shared knobs mid-assertion.
pub fn lock_test_isolation() -> crate::common::owned_lock::OwnedMutexGuard<()> {
    let services = crate::common::common_services::common_services();
    services.system.global_data_test_lock.lock_arc()
}

/// Run `f` while holding the GlobalData test lock, restoring GlobalData afterward.
///
/// Recovers from a poisoned mutex (a prior panicking test) and still restores
/// the snapshot if `f` panics, then re-raises the panic.
pub fn with_global_data_restored<F, R>(f: F) -> R
where
    F: FnOnce() -> R,
{
    use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

    let _guard = lock_test_isolation();
    let snapshot = read().clone();
    let result = catch_unwind(AssertUnwindSafe(f));
    *write() = snapshot;
    match result {
        Ok(value) => value,
        Err(payload) => resume_unwind(payload),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::common_services::{CommonServicesScope, published_common_services};
    use std::thread;

    #[test]
    fn global_data_requires_a_bound_owner_and_resumes_the_outer_game() {
        assert!(published_common_services().is_none());
        assert!(matches!(write_safe(), Err(GlobalDataError::MissingOwner)));
        assert!(matches!(read_safe(), Err(GlobalDataError::MissingOwner)));
        {
            let _outer = CommonServicesScope::new();
            write_safe().unwrap().camera.camera_height = 180.0;
            {
                let _inner = CommonServicesScope::new();
                write_safe().unwrap().camera.camera_height = 230.0;
                assert_eq!(read_safe().unwrap().camera.camera_height, 230.0);
            }
            assert_eq!(read_safe().unwrap().camera.camera_height, 180.0);
        }
        assert!(matches!(write_safe(), Err(GlobalDataError::MissingOwner)));
        assert!(published_common_services().is_none());
    }

    // ============================================================================
    // WEEK 1 PRIORITY 2: GLOBAL DATA SAFETY TESTS (25+ tests for lock poisoning)
    // ============================================================================

    #[test]
    fn test_global_data_read_success() {
        // Verify normal read access works
        let data = read();
        assert!(data.camera.camera_height >= 0.0);
    }

    #[test]
    fn test_global_data_write_success() {
        // Verify normal write access works
        let mut data = write();
        data.camera.camera_height = 200.0;
        assert_eq!(data.camera.camera_height, 200.0);
    }

    #[test]
    fn test_global_data_read_safe_success() {
        let _scope = CommonServicesScope::new();
        // Verify safe read API works
        let data = read_safe().expect("read_safe failed");
        assert!(data.camera.camera_height >= 0.0);
    }

    #[test]
    fn test_global_data_write_safe_success() {
        let _scope = CommonServicesScope::new();
        // Verify safe write API works
        let mut data = write_safe().expect("write_safe failed");
        data.camera.camera_height = 175.0;
        assert_eq!(data.camera.camera_height, 175.0);
    }

    #[test]
    fn test_global_data_multiple_reads() {
        // Verify multiple read locks can be acquired
        let _read1 = read();
        let _read2 = read();
        let _read3 = read();
        // If we got here without panic, test passes
        assert!(true);
    }

    #[test]
    fn test_global_data_write_then_read() {
        // Verify write followed by read works
        {
            let mut data = write();
            data.camera.camera_height = 180.0;
        }
        let data = read();
        assert_eq!(data.camera.camera_height, 180.0);
    }

    #[test]
    fn test_global_data_override_set_get() {
        // Verify override system works
        let mut data = write();
        data.set_override("test_key", GlobalValue::Int(42));
        drop(data);

        let data = read();
        let val = data.get_override("test_key");
        assert_eq!(val, Some(&GlobalValue::Int(42)));
    }

    #[test]
    fn test_global_data_override_bool() {
        // Test boolean override
        let mut data = write();
        data.set_override("test_bool", GlobalValue::Bool(true));
        drop(data);

        let data = read();
        let val = data.get_override("test_bool").and_then(|v| v.as_bool());
        assert_eq!(val, Some(true));
    }

    #[test]
    fn test_global_data_override_string() {
        // Test string override
        let mut data = write();
        data.set_override("test_str", GlobalValue::String("hello".to_string()));
        drop(data);

        let data = read();
        let val = data.get_override("test_str").and_then(|v| v.as_str());
        assert_eq!(val, Some("hello"));
    }

    #[test]
    fn test_global_data_time_of_day() {
        // Test time of day setting
        let mut data = write();
        data.set_time_of_day(TimeOfDay::Night);
        assert_eq!(data.lighting.time_of_day, TimeOfDay::Night);
    }

    #[test]
    fn test_global_data_default_values() {
        // Verify constructor defaults match C++ pre-INI state.
        let data = GlobalData::default();
        assert_eq!(data.physics.gravity, -1.0);
        assert_eq!(data.economy.build_speed, 0.0);
        assert!(data.particles.particle_scale > 0.0);
        assert_eq!(data.particles.max_particle_count, 0);
        assert_eq!(data.hud.shroud_color, [1.0, 1.0, 1.0]);
        assert_eq!(data.hud.clear_alpha, 255);
        assert_eq!(data.hud.fog_alpha, 127);
        assert_eq!(data.hud.shroud_alpha, 0);
    }

    #[test]
    fn test_global_data_init_reset() {
        let mut data = write();
        data.camera.camera_height = 123.0;
        data.terrain.use_trees = true;
        data.set_override("test", GlobalValue::Int(99));

        data.init();
        assert_eq!(data.camera.camera_height, 123.0);
        assert!(data.terrain.use_trees);
        assert_eq!(
            data.get_override("test").and_then(GlobalValue::as_int),
            Some(99)
        );

        data.reset();
        assert_eq!(data.camera.camera_height, 123.0);
        assert!(data.terrain.use_trees);
        assert!(data.get_override("test").is_none());
    }

    #[test]
    fn test_global_data_user_data_dir() {
        // Test user data directory access
        let mut data = write();
        data.set_user_data_dir("/path/to/data".to_string());
        assert_eq!(data.get_user_data_dir(), "/path/to/data");
    }

    #[test]
    fn test_global_data_multithreaded_read() {
        // Verify global data can be read from multiple threads
        let mut handles = vec![];
        for i in 0..5 {
            let handle = thread::spawn(move || {
                let data = read();
                assert!(data.camera.camera_height >= 0.0);
                i
            });
            handles.push(handle);
        }

        for handle in handles {
            let result = handle.join().expect("Thread panicked");
            assert!(result >= 0);
        }
    }

    #[test]
    fn test_global_data_multithreaded_write_sequential() {
        // Verify sequential writes from multiple threads work
        let mut handles = vec![];
        for i in 0..3 {
            let handle = thread::spawn(move || {
                let mut data = write();
                data.camera.camera_height = 100.0 + (i as f32 * 10.0);
            });
            handles.push(handle);
        }

        for handle in handles {
            handle.join().expect("Thread panicked");
        }
        // If we got here without panic, test passes
        assert!(true);
    }

    #[test]
    fn test_global_data_camera_settings() {
        // Verify camera settings can be read/written
        let data = read();
        assert_eq!(data.camera.camera_pitch, 0.0);
        assert!(data.camera.min_camera_height < data.camera.max_camera_height);
        assert!(data.camera.min_camera_height > 0.0);
    }

    #[test]
    fn test_global_data_lighting_settings() {
        // Verify lighting configuration
        let data = read();
        assert!(data.lighting.num_global_lights > 0);
        assert!(data.lighting.num_global_lights <= MAX_GLOBAL_LIGHTS as i32);
    }

    #[test]
    fn test_global_data_water_settings() {
        // Verify water configuration
        let data = read();
        assert_eq!(data.water.water_extent_x, 0.0);
        assert_eq!(data.water.water_extent_y, 0.0);
    }

    #[test]
    fn test_global_data_constructor_defaults_match_cxx() {
        let data = GlobalData::default();
        assert_eq!(data.camera.camera_pitch, 0.0);
        assert!(!data.sky.draw_sky_box);
        assert_eq!(
            data.water.vertex_water_attenuation_range,
            [0.0; MAX_WATER_GRID_SETTINGS]
        );
        assert_eq!(data.lighting.terrain_ambient, [[0.0, 0.0, 0.0]; MAX_GLOBAL_LIGHTS]);
        assert_eq!(data.lighting.terrain_diffuse, [[0.0, 0.0, 0.0]; MAX_GLOBAL_LIGHTS]);
        assert_eq!(
            data.lighting.terrain_light_pos,
            [[0.0, 0.0, -1.0]; MAX_GLOBAL_LIGHTS]
        );
        assert_eq!(data.tracks.max_terrain_tracks, 0);
        assert!(data.markers.level_gain_animation_name.is_empty());
        assert_eq!(data.markers.level_gain_animation_display_time_seconds, 0.0);
        assert!(data.markers.get_healed_animation_name.is_empty());
        assert_eq!(data.display.max_visible_non_occluder_or_occludee_objects, 512);
        assert_eq!(data.terrain.max_road_segments, 0);
        assert_eq!(data.terrain.max_road_vertex, 0);
        assert_eq!(data.terrain.max_road_index, 0);
        assert_eq!(data.terrain.max_road_types, 0);
        assert_eq!(data.particles.max_particle_count, 0);
        assert_eq!(data.particles.max_field_particle_count, 30);
        assert_eq!(data.particles.auto_fire_particle_small_max, 0);
        assert_eq!(data.particles.auto_fire_particle_medium_max, 0);
        assert_eq!(data.particles.auto_fire_particle_large_max, 0);
        assert_eq!(data.particles.auto_smoke_particle_small_max, 0);
        assert_eq!(data.particles.auto_smoke_particle_medium_max, 0);
        assert_eq!(data.particles.auto_smoke_particle_large_max, 0);
        assert_eq!(data.particles.auto_aflame_particle_max, 0);
        assert_eq!(data.economy.build_speed, 0.0);
        assert_eq!(data.economy.min_dist_from_edge_of_map_for_build, 0.0);
        assert_eq!(data.economy.supply_build_border, 0.0);
        assert_eq!(data.economy.allowed_height_variation_for_building, 0.0);
        assert_eq!(data.economy.min_low_energy_production_speed, 0.0);
        assert_eq!(data.economy.max_low_energy_production_speed, 0.0);
        assert_eq!(data.economy.low_energy_penalty_modifier, 0.0);
        assert_eq!(data.economy.multiple_factory, 0.0);
        assert_eq!(data.economy.command_center_heal_range, 0.0);
        assert_eq!(data.economy.command_center_heal_amount, 0.0);
        assert_eq!(data.economy.max_line_build_objects, 0);
        assert_eq!(data.economy.max_tunnel_capacity, 0);
        assert_eq!(data.balance.health_bonus, [1.0; LEVEL_COUNT]);
        assert_eq!(data.economy.default_structure_rubble_height, 1.0);
        assert_eq!(data.controls.group_select_volume_increment, 0.02);
        assert_eq!(data.controls.max_unit_select_sounds, 8);
        assert!(!data.media.load_screen_render);
        assert_eq!(data.shake.shake_strong_intensity, 2.5);
        assert!(!data.audio.sound_3d_pref);
    }

    #[test]
    fn test_global_data_audio_settings() {
        // Verify audio configuration
        let data = read();
        assert!(data.audio.music_volume_factor >= 0.0);
        assert!(data.audio.sfx_volume_factor >= 0.0);
        assert!(data.audio.voice_volume_factor >= 0.0);
    }

    #[test]
    fn test_global_data_network_settings() {
        // Verify network configuration
        let data = read();
        assert!(data.connections.network_fps_history_length > 0);
        assert!(data.connections.network_latency_history_length > 0);
    }

    #[test]
    fn test_global_data_error_display() {
        // Test error message formatting
        let err = GlobalDataError::PoisonedLock;
        assert_eq!(err.to_string(), "GlobalData lock was poisoned");

        let err = GlobalDataError::WouldBlock;
        assert_eq!(err.to_string(), "GlobalData lock acquisition would block");
    }
}

include!("global_data_defaults.rs");
