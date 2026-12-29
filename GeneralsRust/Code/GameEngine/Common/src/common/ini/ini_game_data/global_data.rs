//! Core GameData types, constants, struct definition, defaults, and instance handle accessors.

use super::*;

/// Weather enumeration
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Weather {
    Normal,
    Snowy,
}

impl Default for Weather {
    fn default() -> Self {
        Weather::Normal
    }
}

/// Player type enumeration
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PlayerType {
    Human,
    Computer,
    Observer,
}

/// Difficulty enumeration
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Difficulty {
    Easy,
    Normal,
    Hard,
}

/// AI debug options (bitfield)
#[derive(Debug, Clone, Copy)]
pub struct AIDebugOptions {
    pub value: u32,
}

impl AIDebugOptions {
    pub fn new() -> Self {
        Self { value: 0 }
    }

    pub fn has_flag(&self, flag: u32) -> bool {
        (self.value & flag) != 0
    }

    pub fn set_flag(&mut self, flag: u32, enabled: bool) {
        if enabled {
            self.value |= flag;
        } else {
            self.value &= !flag;
        }
    }
}

/// RGB Color representation
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RGBColor {
    pub r: f32,
    pub g: f32,
    pub b: f32,
}

impl RGBColor {
    pub fn new(r: f32, g: f32, b: f32) -> Self {
        Self { r, g, b }
    }

    pub fn black() -> Self {
        Self {
            r: 0.0,
            g: 0.0,
            b: 0.0,
        }
    }

    pub fn white() -> Self {
        Self {
            r: 1.0,
            g: 1.0,
            b: 1.0,
        }
    }

}

impl Default for RGBColor {
    fn default() -> Self {
        Self::black()
    }
}

/// Terrain lighting configuration
#[derive(Debug, Clone)]
pub struct TerrainLighting {
    pub ambient: RGBColor,
    pub diffuse: RGBColor,
    pub light_pos: Coord3D,
}

impl Default for TerrainLighting {
    fn default() -> Self {
        Self {
            ambient: RGBColor::black(),
            diffuse: RGBColor::black(),
            light_pos: Coord3D::new(0.0, 0.0, -1.0),
        }
    }
}

/// Constants
pub const TIME_OF_DAY_COUNT: usize = 5;
pub const TIME_OF_DAY_FIRST: usize = 1;
pub const MAX_GLOBAL_LIGHTS: usize = 3;
pub const PLAYERTYPE_COUNT: usize = 3;
pub const DIFFICULTY_COUNT: usize = 3;
pub const LEVEL_COUNT: usize = 8;
pub const MAX_WATER_GRID_SETTINGS: usize = 4;

/// Weapon bonus entry parsed from GameData.ini
#[derive(Debug, Clone)]
pub struct WeaponBonusEntry {
    pub condition: String,
    pub field: String,
    pub value: f32,
}

include!("global_data_parts.rs");

/// Global data container class
///
/// Defines all global game data used by the system. This contains configuration
/// for rendering, gameplay, audio, networking, and many other systems.
///
/// Note: This is a large structure that grew over time and contains many different
/// types of configuration. In a more modern design, this might be split into
/// multiple specialized configuration structures.
#[derive(Debug, Clone)]
pub struct GlobalData {
    pub files: GamePaths,
    pub markers: UnitMarkers,
    pub use_trees: bool,
    pub use_tree_sway: bool,
    pub use_draw_module_lod: bool,
    pub use_heat_effects: bool,
    pub use_fps_limit: bool,
    pub diagnostics: DiagnosticsOptions,
    pub frames_per_second_limit: i32,
    pub display: GameDisplay,
    pub x_resolution: i32,
    // Terrain and rendering settings
    pub use_cloud_map: bool,
    pub terrain: TerrainQuality,
    pub use_light_map: bool,
    pub enable_dynamic_lod: bool,
    pub enable_static_lod: bool,
    pub controls: runtime_global_data::PlayerControls,
    pub water: WaterOptions,
    pub sky: SkyOptions,
    pub use_shadow_volumes: bool,
    pub use_shadow_decals: bool,
    pub texture_reduction_factor: i32,
    pub enable_behind_building_markers: bool,
    pub show_soft_water_edge: bool,
    pub developer: DevelopmentOptions,
    pub camera: runtime_global_data::CameraOptions,
    pub physics: CollisionOptions,
    pub gravity: f32,
    pub tracks: TrackOptions,
    pub max_tank_track_edges: i32,
    pub max_tank_track_opaque_edges: i32,
    pub max_tank_track_fade_delay: i32,
    pub lighting: LightingOptions,
    pub balance: GameplayTuning,
    pub media: MediaOptions,
    pub audio: runtime_global_data::SoundPreferences,
    pub show_client_physics: bool,
    pub particles: ParticleOptions,
    // Network settings
    pub net_min_players: i32,
    pub connections: runtime_global_data::ConnectionOptions,
    pub economy: runtime_global_data::ProductionOptions,
    pub pending_file: String,
    // Particles
    pub max_particle_count: i32,
    pub shake: runtime_global_data::CameraShakeOptions,
    // UI colors
    pub hot_key_text_color: RGBColor,
    pub hot_key_text_alpha: u8,
    pub hud: InterfaceColors,
    pub debug_map: DebugMapOptions,
    pub mod_dir: String,
}

impl Default for GlobalData {
    fn default() -> Self {
        Self::new()
    }
}

impl GlobalData {
    /// Create a new GlobalData instance with default values
    pub fn new() -> Self {
        Self {
            files: Default::default(),
            markers: Default::default(),
            use_trees: true,
            use_tree_sway: true,
            use_draw_module_lod: true,
            use_heat_effects: true,
            use_fps_limit: false,
            diagnostics: Default::default(),
            frames_per_second_limit: 30,
            display: Default::default(),
            x_resolution: 1024,
            use_cloud_map: true,
            terrain: Default::default(),
            use_light_map: true,
            enable_dynamic_lod: true,
            enable_static_lod: true,
            controls: runtime_global_data::PlayerControls {
                double_click_attack_move: true,
                ..Default::default()
            },
            water: Default::default(),
            sky: Default::default(),
            use_shadow_volumes: true,
            use_shadow_decals: true,
            texture_reduction_factor: 0,
            enable_behind_building_markers: true,
            show_soft_water_edge: true,
            developer: Default::default(),
            camera: runtime_global_data::CameraOptions {
                camera_pitch: std::f32::consts::FRAC_PI_4,
                camera_yaw: std::f32::consts::FRAC_PI_4,
                camera_height: 200.0,
                max_camera_height: 400.0,
                scroll_amount_cutoff: 0.0,
                camera_adjust_speed: 2.0,
                keyboard_camera_rotate_speed: 1.0,
                ..Default::default()
            },
            physics: Default::default(),
            gravity: -9.8,
            tracks: Default::default(),
            max_tank_track_edges: 100,
            max_tank_track_opaque_edges: 25,
            max_tank_track_fade_delay: 300000,
            lighting: LightingOptions {
                time_of_day: TimeOfDay::default(),
                weather: Weather::default(),
                force_models_to_follow_time_of_day: false,
                force_models_to_follow_weather: false,
                // GlobalData.cpp initializes these before GameData.ini overlays.
                terrain_lighting: Default::default(),
                terrain_objects_lighting: Default::default(),
                terrain_ambient: [RGBColor::black(); MAX_GLOBAL_LIGHTS],
                terrain_diffuse: [RGBColor::black(); MAX_GLOBAL_LIGHTS],
                terrain_light_pos: [Coord3D::new(0.0, 0.0, -1.0); MAX_GLOBAL_LIGHTS],
                infantry_light_scale: [1.5; TIME_OF_DAY_COUNT],
                script_override_infantry_light_scale: -1.0,
                num_global_lights: 3,
            },
            balance: Default::default(),
            media: Default::default(),
            audio: Default::default(),
            show_client_physics: true,
            particles: Default::default(),
            net_min_players: 1,
            connections: Default::default(),
            economy: Default::default(),
            pending_file: String::new(),
            max_particle_count: 0,
            shake: Default::default(),
            hot_key_text_color: RGBColor::new(1.0, 1.0, 0.0),
            hot_key_text_alpha: 255,
            hud: InterfaceColors {
                power_bar_base: 7,
                power_bar_intervals: 3.0,
                power_bar_yellow_range: 5,
                shroud_color: RGBColor::white(),
                clear_alpha: 255,
                fog_alpha: 127,
                shroud_alpha: 0,
            },
            debug_map: DebugMapOptions {
                debug_visibility: false,
                debug_visibility_tile_count: 32,
                debug_visibility_tile_width: 0.0,
                debug_visibility_tile_duration: 30,
                debug_threat_map: false,
                max_debug_threat: 5000,
                debug_threat_map_tile_duration: 30,
                debug_cash_value_map: false,
                max_debug_value: 10000,
                debug_cash_value_map_tile_duration: 30,
                debug_visibility_targettable_color: RGBColor::black(),
                debug_visibility_deshroud_color: RGBColor::black(),
                debug_visibility_gap_color: RGBColor::black(),
                debug_projectile_path: false,
                debug_projectile_tile_width: 10.0,
                debug_projectile_tile_duration: 30,
                debug_projectile_tile_color: RGBColor::black(),
            },
            mod_dir: String::new(),
        }
    }

    /// Initialize the global data system
    pub fn init(&mut self) {
        // C++ GlobalData::init is a no-op.
    }

    /// Reset the global data system
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Update the global data system (called per frame)
    pub fn update(&mut self) {
        // Update logic here if needed
    }

    /// Set time of day
    ///
    /// # Arguments
    /// * `tod` - New time of day to set
    ///
    /// # Returns
    /// `true` if successful, `false` otherwise
    pub fn set_time_of_day(&mut self, tod: TimeOfDay) -> bool {
        let index = match tod {
            TimeOfDay::Invalid => return false,
            TimeOfDay::Morning => 1,
            TimeOfDay::Afternoon => 2,
            TimeOfDay::Evening => 3,
            TimeOfDay::Night => 4,
        };

        self.lighting.time_of_day = tod;
        for i in 0..MAX_GLOBAL_LIGHTS {
            self.lighting.terrain_ambient[i] = self.lighting.terrain_lighting[index][i].ambient;
            self.lighting.terrain_diffuse[i] = self.lighting.terrain_lighting[index][i].diffuse;
            self.lighting.terrain_light_pos[i] = self.lighting.terrain_lighting[index][i].light_pos;
        }
        true
    }

    /// Get the user data directory path
    pub fn get_path_user_data(&self) -> &str {
        &self.files.user_data_dir
    }

    /// Set the user data directory path.
    pub fn set_path_user_data(&mut self, path: String) {
        self.files.user_data_dir = path;
    }

    /// Parse GameData definition from INI
    pub fn parse_game_data_definition(ini: &mut INI) -> Result<(), String> {
        let global_data = ensure_global_data();
        {
            let mut data = global_data.write();
            parse_game_data_block(ini, &mut data).map_err(|err| err.to_string())?;
        }

        // GlobalData.cpp:1198-1224 applies OptionPreferences after GameData.ini.
        // Loading the preference resolves the user-data path through this same
        // global, so it must happen without the GameData write lock held.
        let option_pref = load_option_preferences();
        let mut data = global_data.write();
        apply_option_preferences_overlay(&mut data, &option_pref);
        sync_runtime_global_data_from_ini(&data);
        Ok(())
    }
}

use crate::common::system::critical_section::lock_or_recover;

/// Ensure the instance GlobalData exists and return a handle to it.
pub fn ensure_global_data() -> Arc<RwLock<GlobalData>> {
    let services = crate::common::common_services::common_services();
    let mut slot = lock_or_recover(&services.system.global_data);
    if slot.is_none() {
        let mut data = GlobalData::new();
        data.init();
        *slot = Some(Arc::new(RwLock::new(data)));
    }
    slot.as_ref().expect("global_data").clone()
}

/// Initialize the instance GlobalData.
pub fn init_global_data() {
    let global_data = ensure_global_data();
    let mut data = global_data.write();
    *data = GlobalData::new();
    data.init();
}

/// Get a handle to the instance GlobalData (read-only or mutable via locks).
pub fn get_global_data() -> Option<Arc<RwLock<GlobalData>>> {
    let services = crate::common::common_services::common_services();
    lock_or_recover(&services.system.global_data).clone()
}

/// INI parsing function (matches C++ interface)
///
/// This is the main entry point for parsing GameData definitions from INI files
pub fn parse_game_data_definition(ini: &mut INI) -> Result<(), String> {
    GlobalData::parse_game_data_definition(ini)
}

include!("global_data_defaults.rs");
