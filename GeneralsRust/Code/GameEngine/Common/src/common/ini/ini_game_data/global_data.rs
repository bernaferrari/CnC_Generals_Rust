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

    /// C++ `RGBColor::getAsInt` (`r`/`g`/`b` are the INI field names).
    pub fn get_as_int(&self) -> i32 {
        ((self.r * 255.0) as i32) << 16 | ((self.g * 255.0) as i32) << 8 | ((self.b * 255.0) as i32)
    }

    /// C++ `RGBColor::setFromInt`.
    pub fn set_from_int(&mut self, c: i32) {
        self.r = ((c >> 16) & 0xff) as f32 / 255.0;
        self.g = ((c >> 8) & 0xff) as f32 / 255.0;
        self.b = (c & 0xff) as f32 / 255.0;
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
    // Basic game settings
    pub map_name: String,
    pub move_hint_name: String,
    pub use_trees: bool,
    pub use_tree_sway: bool,
    pub use_draw_module_lod: bool,
    pub use_heat_effects: bool,
    pub use_fps_limit: bool,
    pub dump_asset_usage: bool,
    pub frames_per_second_limit: i32,
    pub chipset_type: i32,
    pub windowed: bool,
    pub x_resolution: i32,
    pub y_resolution: i32,
    pub max_shell_screens: i32,

    // Terrain and rendering settings
    pub use_cloud_map: bool,
    pub use_3way_terrain_blends: i32,
    pub use_light_map: bool,
    pub bilinear_terrain_tex: bool,
    pub trilinear_terrain_tex: bool,
    pub multipass_terrain: bool,
    pub adjust_cliff_textures: bool,
    pub stretch_terrain: bool,
    pub use_half_height_map: bool,
    pub draw_entire_terrain: bool,
    pub terrain_lod: i32, // TerrainLOD enum
    pub enable_dynamic_lod: bool,
    pub enable_static_lod: bool,
    pub terrain_lod_target_time_ms: i32,

    // Input and UI settings
    pub use_alternate_mouse: bool,
    pub client_retaliation_mode_enabled: bool,
    pub double_click_attack_move: bool,
    pub right_mouse_always_scrolls: bool,

    // Water and effects settings
    pub use_water_plane: bool,
    pub use_cloud_plane: bool,
    pub use_shadow_volumes: bool,
    pub use_shadow_decals: bool,
    pub texture_reduction_factor: i32,
    pub enable_behind_building_markers: bool,
    pub water_position_x: f32,
    pub water_position_y: f32,
    pub water_position_z: f32,
    pub water_extent_x: f32,
    pub water_extent_y: f32,
    pub water_type: i32,
    pub show_soft_water_edge: bool,
    pub using_water_track_editor: bool,
    pub is_world_builder: bool,
    pub feather_water: i32,

    // Vertex water settings (for water type 3)
    pub vertex_water_available_maps: [String; MAX_WATER_GRID_SETTINGS],
    pub vertex_water_height_clamp_low: [f32; MAX_WATER_GRID_SETTINGS],
    pub vertex_water_height_clamp_hi: [f32; MAX_WATER_GRID_SETTINGS],
    pub vertex_water_angle: [f32; MAX_WATER_GRID_SETTINGS],
    pub vertex_water_x_position: [f32; MAX_WATER_GRID_SETTINGS],
    pub vertex_water_y_position: [f32; MAX_WATER_GRID_SETTINGS],
    pub vertex_water_z_position: [f32; MAX_WATER_GRID_SETTINGS],
    pub vertex_water_x_grid_cells: [i32; MAX_WATER_GRID_SETTINGS],
    pub vertex_water_y_grid_cells: [i32; MAX_WATER_GRID_SETTINGS],
    pub vertex_water_grid_size: [f32; MAX_WATER_GRID_SETTINGS],
    pub vertex_water_attenuation_a: [f32; MAX_WATER_GRID_SETTINGS],
    pub vertex_water_attenuation_b: [f32; MAX_WATER_GRID_SETTINGS],
    pub vertex_water_attenuation_c: [f32; MAX_WATER_GRID_SETTINGS],
    pub vertex_water_attenuation_range: [f32; MAX_WATER_GRID_SETTINGS],

    // Environment settings
    pub downwind_angle: f32,
    pub sky_box_position_z: f32,
    pub draw_sky_box: f32,
    pub sky_box_scale: f32,

    // Camera settings
    pub camera_pitch: f32,
    pub camera_yaw: f32,
    pub camera_height: f32,
    pub max_camera_height: f32,
    pub min_camera_height: f32,

    // Physics and gameplay
    pub terrain_height_at_edge_of_map: f32,
    pub unit_damaged_thresh: f32,
    pub unit_really_damaged_thresh: f32,
    pub ground_stiffness: f32,
    pub structure_stiffness: f32,
    pub gravity: f32,
    pub stealth_friendly_opacity: f32,
    pub default_occlusion_delay: u32,

    // Asset loading
    pub preload_assets: bool,
    pub preload_everything: bool,
    pub preload_report: bool,

    // Partitioning
    pub partition_cell_size: f32,

    // UI positioning
    pub ammo_pip_world_offset: Coord3D,
    pub container_pip_world_offset: Coord3D,
    pub ammo_pip_screen_offset: Coord2D,
    pub container_pip_screen_offset: Coord2D,
    pub ammo_pip_scale_factor: f32,
    pub container_pip_scale_factor: f32,

    // Damage tracking
    pub historic_damage_limit: u32,

    // Terrain tracks
    pub max_terrain_tracks: i32,
    pub max_tank_track_edges: i32,
    pub max_tank_track_opaque_edges: i32,
    pub max_tank_track_fade_delay: i32,

    // Animations
    pub level_gain_animation_name: String,
    pub level_gain_animation_display_time_in_seconds: f32,
    pub level_gain_animation_z_rise_per_second: f32,
    pub get_healed_animation_name: String,
    pub get_healed_animation_display_time_in_seconds: f32,
    pub get_healed_animation_z_rise_per_second: f32,

    // Time and weather
    pub time_of_day: TimeOfDay,
    pub weather: Weather,
    pub make_track_marks: bool,
    pub hide_garrison_flags: bool,
    pub force_models_to_follow_time_of_day: bool,
    pub force_models_to_follow_weather: bool,

    // Lighting
    pub terrain_lighting: [[TerrainLighting; MAX_GLOBAL_LIGHTS]; TIME_OF_DAY_COUNT],
    pub terrain_objects_lighting: [[TerrainLighting; MAX_GLOBAL_LIGHTS]; TIME_OF_DAY_COUNT],
    pub terrain_ambient: [RGBColor; MAX_GLOBAL_LIGHTS],
    pub terrain_diffuse: [RGBColor; MAX_GLOBAL_LIGHTS],
    pub terrain_light_pos: [Coord3D; MAX_GLOBAL_LIGHTS],
    pub infantry_light_scale: [f32; TIME_OF_DAY_COUNT],
    pub script_override_infantry_light_scale: f32,

    // Difficulty bonuses
    pub solo_player_health_bonus_for_difficulty: [[f32; DIFFICULTY_COUNT]; PLAYERTYPE_COUNT],

    // Rendering limits
    pub max_visible_translucent_objects: i32,
    pub max_visible_occluder_objects: i32,
    pub max_visible_occludee_objects: i32,
    pub max_visible_non_occluder_or_occludee_objects: i32,
    pub occluded_luminance_scale: f32,

    // Lighting and roads
    pub num_global_lights: i32,
    pub max_road_segments: i32,
    pub max_road_vertex: i32,
    pub max_road_index: i32,
    pub max_road_types: i32,

    // Audio settings
    pub audio_on: bool,
    pub music_on: bool,
    pub sounds_on: bool,
    pub sounds_3d_on: bool,
    pub speech_on: bool,
    pub video_on: bool,
    pub disable_camera_movement: bool,

    // Debug and development settings
    pub use_fx: bool,
    pub show_client_physics: bool,
    pub show_terrain_normals: bool,
    pub no_draw: u32,
    pub debug_ai: AIDebugOptions,
    pub debug_supply_center_placement: bool,
    pub debug_ai_obstacles: bool,
    pub show_object_health: bool,
    pub script_debug: bool,
    pub particle_edit: bool,
    pub display_debug: bool,
    pub win_cursors: bool,
    pub constant_debug_update: bool,
    pub show_team_dot: bool,

    // Performance
    pub dump_performance_statistics: bool,
    pub dump_stats_at_interval: bool,
    pub stats_interval: i32,
    pub force_benchmark: bool,

    // Random seed
    pub fixed_seed: i32,

    // Particles
    pub particle_scale: f32,

    // Auto particles
    pub auto_fire_particle_small_prefix: String,
    pub auto_fire_particle_small_system: String,
    pub auto_fire_particle_small_max: i32,
    pub auto_fire_particle_medium_prefix: String,
    pub auto_fire_particle_medium_system: String,
    pub auto_fire_particle_medium_max: i32,
    pub auto_fire_particle_large_prefix: String,
    pub auto_fire_particle_large_system: String,
    pub auto_fire_particle_large_max: i32,
    pub auto_smoke_particle_small_prefix: String,
    pub auto_smoke_particle_small_system: String,
    pub auto_smoke_particle_small_max: i32,
    pub auto_smoke_particle_medium_prefix: String,
    pub auto_smoke_particle_medium_system: String,
    pub auto_smoke_particle_medium_max: i32,
    pub auto_smoke_particle_large_prefix: String,
    pub auto_smoke_particle_large_system: String,
    pub auto_smoke_particle_large_max: i32,
    pub auto_aflame_particle_prefix: String,
    pub auto_aflame_particle_system: String,
    pub auto_aflame_particle_max: i32,

    // Network settings
    pub net_min_players: i32,
    pub default_ip: u32,
    pub firewall_behavior: u32,
    pub firewall_send_delay: bool,
    pub firewall_port_override: u32,
    pub firewall_port_allocation_delta: i16,

    // Game economy
    pub base_value_per_supply_box: i32,
    pub build_speed: f32,
    pub min_dist_from_edge_of_map_for_build: f32,
    pub supply_build_border: f32,
    pub allowed_height_variation_for_building: f32,
    pub min_low_energy_production_speed: f32,
    pub max_low_energy_production_speed: f32,
    pub low_energy_penalty_modifier: f32,
    pub multiple_factory: f32,
    pub refund_percent: f32,

    // Command center
    pub command_center_heal_range: f32,
    pub command_center_heal_amount: f32,
    pub max_line_build_objects: i32,
    pub max_tunnel_capacity: i32,

    // Camera controls
    pub horizontal_scroll_speed_factor: f32,
    pub vertical_scroll_speed_factor: f32,
    pub scroll_amount_cutoff: f32,
    pub camera_adjust_speed: f32,
    pub enforce_max_camera_height: bool,

    // Files
    pub build_map_cache: bool,
    pub initial_file: String,
    pub pending_file: String,

    // Particles
    pub max_particle_count: i32,
    pub max_field_particle_count: i32,

    // Health and veterancy
    pub health_bonus: [f32; LEVEL_COUNT],
    pub default_structure_rubble_height: f32,

    // Shell map
    pub shell_map_name: String,
    pub shell_map_on: bool,
    pub play_intro: bool,
    pub play_sizzle: bool,
    pub after_intro: bool,
    pub allow_exit_out_of_movies: bool,

    // Loading
    pub load_screen_render: bool,

    // Input
    pub keyboard_scroll_factor: f32,
    pub keyboard_default_scroll_factor: f32,

    // Audio volume
    pub music_volume_factor: f32,
    pub sfx_volume_factor: f32,
    pub voice_volume_factor: f32,
    pub sound_3d_pref: bool,

    // UI
    pub animate_windows: bool,
    pub incremental_agp_buf: bool,

    // File integrity
    pub ini_crc: u32,
    pub exe_crc: u32,

    // Damage states
    pub movement_penalty_damage_state: BodyDamageType,

    // Audio feedback
    pub group_select_min_select_size: i32,
    pub group_select_volume_base: f32,
    pub group_select_volume_increment: f32,
    pub max_unit_select_sounds: i32,

    // Selection effects
    pub selection_flash_saturation_factor: f32,
    pub selection_flash_house_color: bool,

    // Audio
    pub camera_audible_radius: f32,
    pub group_move_click_to_gather_factor: f32,

    // Graphics options
    pub anti_alias_box_value: i32,
    pub language_filter_pref: bool,
    pub load_screen_demo: bool,
    pub disable_render: bool,

    // Replay
    pub save_camera_in_replay: bool,
    pub use_camera_in_replay: bool,

    // Screen shake
    pub shake_subtle_intensity: f32,
    pub shake_normal_intensity: f32,
    pub shake_strong_intensity: f32,
    pub shake_severe_intensity: f32,
    pub shake_cine_extreme_intensity: f32,
    pub shake_cine_insane_intensity: f32,
    pub max_shake_intensity: f32,
    pub max_shake_range: f32,

    // Economy
    pub sell_percentage: f32,
    pub base_regen_health_percent_per_second: f32,
    pub base_regen_delay: u32,

    // Prison system (conditional compilation)
    pub prison_bounty_multiplier: f32,
    pub prison_bounty_text_color: RGBColor,
    pub prison_bounty_text_alpha: u8,

    // UI colors
    pub hot_key_text_color: RGBColor,
    pub hot_key_text_alpha: u8,

    // Special powers
    pub special_power_view_object_name: String,
    pub weapon_bonus_entries: Vec<WeaponBonusEntry>,

    // Bones
    pub standard_public_bones: Vec<String>,

    // Minefields
    pub standard_minefield_density: f32,
    pub standard_minefield_distance: f32,

    // Metrics
    pub show_metrics: bool,
    pub default_starting_cash: u32, // Money type

    // Debug
    pub debug_show_graphical_framerate: bool,

    // Power bar
    pub power_bar_base: i32,
    pub power_bar_intervals: f32,
    pub power_bar_yellow_range: i32,
    pub display_gamma: f32,

    // Unlook
    pub unlook_persist_duration: u32,

    // Asset update
    pub should_update_tga_to_dds: bool,

    // Input timing
    pub double_click_time_ms: u32,

    // Shroud and fog
    pub shroud_color: RGBColor,
    pub clear_alpha: u8,
    pub fog_alpha: u8,
    pub shroud_alpha: u8,

    // Network timing
    pub network_fps_history_length: u32,
    pub network_latency_history_length: u32,
    pub network_cushion_history_length: u32,
    pub network_run_ahead_metrics_time: u32,
    pub network_keep_alive_delay: u32,
    pub network_run_ahead_slack: u32,
    pub network_disconnect_time: u32,
    pub network_player_timeout_time: u32,
    pub network_disconnect_screen_notify_time: u32,

    // Camera
    pub keyboard_camera_rotate_speed: f32,
    pub play_stats: i32,

    // Special powers (debug)
    pub special_power_uses_delay: bool,
    pub tivo_fast_mode: bool,

    // Development flags
    pub wireframe: bool,
    pub state_machine_debug: bool,
    pub use_camera_constraints: bool,
    pub shroud_on: bool,
    pub fog_of_war_on: bool,
    pub jabber_on: bool,
    pub munkee_on: bool,
    pub allow_unselectable_selection: bool,
    pub disable_camera_fade: bool,
    pub disable_scripted_input_disabling: bool,
    pub disable_military_caption: bool,
    pub benchmark_timer: i32,
    pub check_for_leaks: bool,
    pub v_tune: bool,
    pub debug_camera: bool,
    pub debug_visibility: bool,
    pub debug_visibility_tile_count: i32,
    pub debug_visibility_tile_width: f32,
    pub debug_visibility_tile_duration: i32,
    pub debug_threat_map: bool,
    pub max_debug_threat: u32,
    pub debug_threat_map_tile_duration: i32,
    pub debug_cash_value_map: bool,
    pub max_debug_value: u32,
    pub debug_cash_value_map_tile_duration: i32,
    pub debug_visibility_targettable_color: RGBColor,
    pub debug_visibility_deshroud_color: RGBColor,
    pub debug_visibility_gap_color: RGBColor,
    pub debug_projectile_path: bool,
    pub debug_projectile_tile_width: f32,
    pub debug_projectile_tile_duration: i32,
    pub debug_projectile_tile_color: RGBColor,
    pub debug_ignore_asserts: bool,
    pub debug_ignore_stack_trace: bool,
    pub show_collision_extents: bool,
    pub show_audio_locations: bool,
    pub save_stats: bool,
    pub save_all_stats: bool,
    pub use_local_motd: bool,
    pub base_stats_dir: String,
    pub motd_path: String,
    pub latency_average: i32,
    pub latency_amplitude: i32,
    pub latency_period: i32,
    pub latency_noise: i32,
    pub packet_loss: i32,
    pub extra_logging: bool,

    // Movie control
    pub is_breakable_movie: bool,
    pub break_the_movie: bool,
    pub mod_dir: String,
    pub mod_big: String,

    // User data path
    user_data_dir: String,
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
            // Initialize all fields with sensible defaults
            map_name: String::new(),
            move_hint_name: String::new(),
            use_trees: true,
            use_tree_sway: true,
            use_draw_module_lod: true,
            use_heat_effects: true,
            use_fps_limit: false,
            dump_asset_usage: false,
            frames_per_second_limit: 30,
            chipset_type: 0,
            windowed: false,
            x_resolution: 1024,
            y_resolution: 768,
            max_shell_screens: 8,

            use_cloud_map: true,
            use_3way_terrain_blends: 1,
            use_light_map: true,
            bilinear_terrain_tex: true,
            trilinear_terrain_tex: false,
            multipass_terrain: true,
            adjust_cliff_textures: true,
            stretch_terrain: false,
            use_half_height_map: false,
            draw_entire_terrain: false,
            terrain_lod: 0,
            enable_dynamic_lod: true,
            enable_static_lod: true,
            terrain_lod_target_time_ms: 33,

            use_alternate_mouse: false,
            client_retaliation_mode_enabled: true,
            double_click_attack_move: true,
            right_mouse_always_scrolls: false,

            use_water_plane: true,
            use_cloud_plane: true,
            use_shadow_volumes: true,
            use_shadow_decals: true,
            texture_reduction_factor: 0,
            enable_behind_building_markers: true,
            water_position_x: 0.0,
            water_position_y: 0.0,
            water_position_z: 0.0,
            water_extent_x: 100.0,
            water_extent_y: 100.0,
            water_type: 0,
            show_soft_water_edge: true,
            using_water_track_editor: false,
            is_world_builder: false,
            feather_water: 4,

            // Initialize arrays with default values
            vertex_water_available_maps: Default::default(),
            vertex_water_height_clamp_low: [0.0; MAX_WATER_GRID_SETTINGS],
            vertex_water_height_clamp_hi: [10.0; MAX_WATER_GRID_SETTINGS],
            vertex_water_angle: [0.0; MAX_WATER_GRID_SETTINGS],
            vertex_water_x_position: [0.0; MAX_WATER_GRID_SETTINGS],
            vertex_water_y_position: [0.0; MAX_WATER_GRID_SETTINGS],
            vertex_water_z_position: [0.0; MAX_WATER_GRID_SETTINGS],
            vertex_water_x_grid_cells: [32; MAX_WATER_GRID_SETTINGS],
            vertex_water_y_grid_cells: [32; MAX_WATER_GRID_SETTINGS],
            vertex_water_grid_size: [10.0; MAX_WATER_GRID_SETTINGS],
            vertex_water_attenuation_a: [1.0; MAX_WATER_GRID_SETTINGS],
            vertex_water_attenuation_b: [0.0; MAX_WATER_GRID_SETTINGS],
            vertex_water_attenuation_c: [0.0; MAX_WATER_GRID_SETTINGS],
            vertex_water_attenuation_range: [100.0; MAX_WATER_GRID_SETTINGS],

            downwind_angle: 45.0,
            sky_box_position_z: 0.0,
            draw_sky_box: 1.0,
            sky_box_scale: 1.0,

            camera_pitch: std::f32::consts::FRAC_PI_4,
            camera_yaw: std::f32::consts::FRAC_PI_4,
            camera_height: 200.0,
            max_camera_height: 400.0,
            min_camera_height: 100.0,

            terrain_height_at_edge_of_map: 0.0,
            unit_damaged_thresh: 0.5,
            unit_really_damaged_thresh: 0.1,
            ground_stiffness: 0.8,
            structure_stiffness: 1.0,
            gravity: -9.8,
            stealth_friendly_opacity: 0.3,
            default_occlusion_delay: 5000,

            preload_assets: false,
            preload_everything: false,
            preload_report: false,

            partition_cell_size: 100.0,

            ammo_pip_world_offset: Coord3D::default(),
            container_pip_world_offset: Coord3D::default(),
            ammo_pip_screen_offset: Coord2D::default(),
            container_pip_screen_offset: Coord2D::default(),
            ammo_pip_scale_factor: 1.0,
            container_pip_scale_factor: 1.0,

            historic_damage_limit: 8,

            max_terrain_tracks: 250,
            max_tank_track_edges: 100,
            max_tank_track_opaque_edges: 25,
            max_tank_track_fade_delay: 300000,

            level_gain_animation_name: String::new(),
            level_gain_animation_display_time_in_seconds: 2.0,
            level_gain_animation_z_rise_per_second: 15.0,
            get_healed_animation_name: String::new(),
            get_healed_animation_display_time_in_seconds: 2.0,
            get_healed_animation_z_rise_per_second: 15.0,

            time_of_day: TimeOfDay::default(),
            weather: Weather::default(),
            make_track_marks: true,
            hide_garrison_flags: false,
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

            solo_player_health_bonus_for_difficulty: [[1.0; DIFFICULTY_COUNT]; PLAYERTYPE_COUNT],

            max_visible_translucent_objects: 500,
            max_visible_occluder_objects: 200,
            max_visible_occludee_objects: 800,
            max_visible_non_occluder_or_occludee_objects: 1000,
            occluded_luminance_scale: 0.5,

            num_global_lights: 3,
            max_road_segments: 1000,
            max_road_vertex: 10000,
            max_road_index: 30000,
            max_road_types: 4,

            audio_on: true,
            music_on: true,
            sounds_on: true,
            sounds_3d_on: true,
            speech_on: true,
            video_on: true,
            disable_camera_movement: false,

            use_fx: true,
            show_client_physics: true,
            show_terrain_normals: false,
            no_draw: 0,
            debug_ai: AIDebugOptions::new(),
            debug_supply_center_placement: false,
            debug_ai_obstacles: false,
            show_object_health: false,
            script_debug: false,
            particle_edit: false,
            display_debug: false,
            win_cursors: false,
            constant_debug_update: false,
            show_team_dot: false,

            dump_performance_statistics: false,
            dump_stats_at_interval: false,
            stats_interval: 3000,
            force_benchmark: false,

            fixed_seed: -1,

            particle_scale: 1.0,

            // Initialize particle strings
            auto_fire_particle_small_prefix: String::new(),
            auto_fire_particle_small_system: String::new(),
            auto_fire_particle_small_max: 50,
            auto_fire_particle_medium_prefix: String::new(),
            auto_fire_particle_medium_system: String::new(),
            auto_fire_particle_medium_max: 30,
            auto_fire_particle_large_prefix: String::new(),
            auto_fire_particle_large_system: String::new(),
            auto_fire_particle_large_max: 20,
            auto_smoke_particle_small_prefix: String::new(),
            auto_smoke_particle_small_system: String::new(),
            auto_smoke_particle_small_max: 50,
            auto_smoke_particle_medium_prefix: String::new(),
            auto_smoke_particle_medium_system: String::new(),
            auto_smoke_particle_medium_max: 30,
            auto_smoke_particle_large_prefix: String::new(),
            auto_smoke_particle_large_system: String::new(),
            auto_smoke_particle_large_max: 20,
            auto_aflame_particle_prefix: String::new(),
            auto_aflame_particle_system: String::new(),
            auto_aflame_particle_max: 30,

            net_min_players: 1,
            default_ip: 0,
            firewall_behavior: 0,
            firewall_send_delay: false,
            firewall_port_override: 0,
            firewall_port_allocation_delta: 0,

            base_value_per_supply_box: 100,
            build_speed: 0.0,
            min_dist_from_edge_of_map_for_build: 0.0,
            supply_build_border: 0.0,
            allowed_height_variation_for_building: 0.0,
            min_low_energy_production_speed: 0.0,
            max_low_energy_production_speed: 0.0,
            low_energy_penalty_modifier: 0.0,
            multiple_factory: 0.0,
            refund_percent: 0.0,

            command_center_heal_range: 0.0,
            command_center_heal_amount: 0.0,
            max_line_build_objects: 0,
            max_tunnel_capacity: 0,

            horizontal_scroll_speed_factor: 1.0,
            vertical_scroll_speed_factor: 1.0,
            scroll_amount_cutoff: 0.0,
            camera_adjust_speed: 2.0,
            enforce_max_camera_height: true,

            build_map_cache: false,
            initial_file: String::new(),
            pending_file: String::new(),

            max_particle_count: 0,
            max_field_particle_count: 30,

            health_bonus: [1.0; LEVEL_COUNT],
            default_structure_rubble_height: 1.0,

            shell_map_name: "Maps\\ShellMap1\\ShellMap1.map".to_string(),
            shell_map_on: true,
            play_intro: true,
            play_sizzle: true,
            after_intro: false,
            allow_exit_out_of_movies: false,

            load_screen_render: true,

            keyboard_scroll_factor: 0.5,
            keyboard_default_scroll_factor: 0.5,

            music_volume_factor: 0.5,
            sfx_volume_factor: 0.5,
            voice_volume_factor: 0.5,
            sound_3d_pref: false,

            animate_windows: true,
            incremental_agp_buf: false,

            ini_crc: 0,
            exe_crc: 0,

            movement_penalty_damage_state: BodyDamageType::ReallyDamaged,

            group_select_min_select_size: 5,
            group_select_volume_base: 0.5,
            group_select_volume_increment: 0.02,
            max_unit_select_sounds: 8,

            selection_flash_saturation_factor: 0.5,
            selection_flash_house_color: false,

            camera_audible_radius: 500.0,
            group_move_click_to_gather_factor: 1.0,

            anti_alias_box_value: 0,
            language_filter_pref: true,
            load_screen_demo: false,
            disable_render: false,

            // OptionPreferences missing key → TRUE (OptionsMenu.cpp:361-382).
            save_camera_in_replay: true,
            use_camera_in_replay: true,

            shake_subtle_intensity: 0.5,
            shake_normal_intensity: 1.0,
            shake_strong_intensity: 2.5,
            shake_severe_intensity: 5.0,
            shake_cine_extreme_intensity: 8.0,
            shake_cine_insane_intensity: 12.0,
            max_shake_intensity: 10.0,
            max_shake_range: 150.0,

            sell_percentage: 1.0,
            base_regen_health_percent_per_second: 0.0,
            base_regen_delay: 0,

            prison_bounty_multiplier: 1.0,
            prison_bounty_text_color: RGBColor::new(1.0, 1.0, 1.0),
            prison_bounty_text_alpha: 255,

            hot_key_text_color: RGBColor::new(1.0, 1.0, 0.0),
            hot_key_text_alpha: 255,

            special_power_view_object_name: String::new(),
            weapon_bonus_entries: Vec::new(),

            standard_public_bones: Vec::new(),

            standard_minefield_density: 0.01,
            standard_minefield_distance: 40.0,

            show_metrics: false,
            default_starting_cash: 5000,

            debug_show_graphical_framerate: false,

            power_bar_base: 7,
            power_bar_intervals: 3.0,
            power_bar_yellow_range: 5,
            display_gamma: 1.0,

            unlook_persist_duration: 30,

            should_update_tga_to_dds: false,

            double_click_time_ms: 250,

            shroud_color: RGBColor::white(),
            clear_alpha: 255,
            fog_alpha: 127,
            shroud_alpha: 0,

            network_fps_history_length: 30,
            network_latency_history_length: 200,
            network_cushion_history_length: 10,
            network_run_ahead_metrics_time: 500,
            network_keep_alive_delay: 20,
            network_run_ahead_slack: 10,
            network_disconnect_time: 5000,
            network_player_timeout_time: 60000,
            network_disconnect_screen_notify_time: 15000,

            keyboard_camera_rotate_speed: 1.0,
            play_stats: 0,

            special_power_uses_delay: true,
            tivo_fast_mode: false,

            // Debug flags (only in debug builds)
            wireframe: false,
            state_machine_debug: false,
            use_camera_constraints: true,
            shroud_on: true,
            fog_of_war_on: false,
            jabber_on: false,
            munkee_on: false,
            allow_unselectable_selection: false,
            disable_camera_fade: false,
            disable_scripted_input_disabling: false,
            disable_military_caption: false,
            benchmark_timer: -1,
            check_for_leaks: true,
            v_tune: false,
            debug_camera: false,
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
            debug_ignore_asserts: false,
            debug_ignore_stack_trace: false,
            show_collision_extents: false,
            show_audio_locations: false,
            save_stats: false,
            save_all_stats: false,
            use_local_motd: false,
            base_stats_dir: ".\\".to_string(),
            motd_path: "MOTD.txt".to_string(),
            latency_average: 0,
            latency_amplitude: 0,
            latency_period: 0,
            latency_noise: 0,
            packet_loss: 0,
            extra_logging: false,

            is_breakable_movie: false,
            break_the_movie: false,
            mod_dir: String::new(),
            mod_big: String::new(),

            user_data_dir: String::new(),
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

        self.time_of_day = tod;
        for i in 0..MAX_GLOBAL_LIGHTS {
            self.terrain_ambient[i] = self.terrain_lighting[index][i].ambient;
            self.terrain_diffuse[i] = self.terrain_lighting[index][i].diffuse;
            self.terrain_light_pos[i] = self.terrain_lighting[index][i].light_pos;
        }
        true
    }

    /// Get the user data directory path
    pub fn get_path_user_data(&self) -> &str {
        &self.user_data_dir
    }

    /// Set the user data directory path.
    pub fn set_path_user_data(&mut self, path: String) {
        self.user_data_dir = path;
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

#[inline]
fn lock_or_recover<T: ?Sized>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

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
