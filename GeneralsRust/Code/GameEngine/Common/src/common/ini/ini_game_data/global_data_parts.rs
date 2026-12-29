#[derive(Debug, Clone)]
pub struct GamePaths {
    // Basic game settings
    pub map_name: String,
    // Asset loading
    pub preload_assets: bool,
    pub preload_everything: bool,
    pub preload_report: bool,
    // Files
    pub build_map_cache: bool,
    pub initial_file: String,
    // File integrity
    pub ini_crc: u32,
    pub exe_crc: u32,
    pub mod_big: String,
    // User data path
    user_data_dir: String,
}

#[derive(Debug, Clone)]
pub struct UnitMarkers {
    pub move_hint_name: String,
    pub stealth_friendly_opacity: f32,
    pub default_occlusion_delay: u32,
    // UI positioning
    pub ammo_pip_world_offset: Coord3D,
    pub container_pip_world_offset: Coord3D,
    pub ammo_pip_screen_offset: Coord2D,
    pub container_pip_screen_offset: Coord2D,
    pub ammo_pip_scale_factor: f32,
    pub container_pip_scale_factor: f32,
    // Animations
    pub level_gain_animation_name: String,
    pub level_gain_animation_display_time_in_seconds: f32,
    pub level_gain_animation_z_rise_per_second: f32,
    pub get_healed_animation_name: String,
    pub get_healed_animation_display_time_in_seconds: f32,
    pub get_healed_animation_z_rise_per_second: f32,
    pub hide_garrison_flags: bool,
}

#[derive(Debug, Clone)]
pub struct DiagnosticsOptions {
    pub dump_asset_usage: bool,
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
    // Metrics
    pub show_metrics: bool,
    // Debug
    pub debug_show_graphical_framerate: bool,
    pub benchmark_timer: i32,
    pub check_for_leaks: bool,
    pub v_tune: bool,
    pub debug_camera: bool,
    pub debug_ignore_asserts: bool,
    pub debug_ignore_stack_trace: bool,
    pub show_collision_extents: bool,
    pub show_audio_locations: bool,
    pub save_stats: bool,
    pub save_all_stats: bool,
    pub extra_logging: bool,
}

#[derive(Debug, Clone)]
pub struct GameDisplay {
    pub chipset_type: i32,
    pub windowed: bool,
    pub y_resolution: i32,
    pub max_shell_screens: i32,
    // Rendering limits
    pub max_visible_translucent_objects: i32,
    pub max_visible_occluder_objects: i32,
    pub max_visible_occludee_objects: i32,
    pub max_visible_non_occluder_or_occludee_objects: i32,
    pub occluded_luminance_scale: f32,
    // UI
    pub animate_windows: bool,
    pub incremental_agp_buf: bool,
    // Graphics options
    pub anti_alias_box_value: i32,
    pub disable_render: bool,
    pub display_gamma: f32,
    // Asset update
    pub should_update_tga_to_dds: bool,
}

#[derive(Debug, Clone)]
pub struct TerrainQuality {
    pub use_3way_terrain_blends: i32,
    pub bilinear_terrain_tex: bool,
    pub trilinear_terrain_tex: bool,
    pub multipass_terrain: bool,
    pub adjust_cliff_textures: bool,
    pub stretch_terrain: bool,
    pub use_half_height_map: bool,
    pub draw_entire_terrain: bool,
    pub terrain_lod: i32, // TerrainLOD enum
    pub terrain_lod_target_time_ms: i32,
    // Physics and gameplay
    pub terrain_height_at_edge_of_map: f32,
    pub max_road_segments: i32,
    pub max_road_vertex: i32,
    pub max_road_index: i32,
    pub max_road_types: i32,
}

#[derive(Debug, Clone)]
pub struct WaterOptions {
    // Water and effects settings
    pub use_water_plane: bool,
    pub water_position_x: f32,
    pub water_position_y: f32,
    pub water_position_z: f32,
    pub water_extent_x: f32,
    pub water_extent_y: f32,
    pub water_type: i32,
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
}

#[derive(Debug, Clone)]
pub struct SkyOptions {
    pub use_cloud_plane: bool,
    // Environment settings
    pub downwind_angle: f32,
    pub sky_box_position_z: f32,
    pub draw_sky_box: f32,
    pub sky_box_scale: f32,
}

#[derive(Debug, Clone)]
pub struct DevelopmentOptions {
    pub using_water_track_editor: bool,
    pub is_world_builder: bool,
    pub language_filter_pref: bool,
    pub play_stats: i32,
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
    pub use_local_motd: bool,
    pub base_stats_dir: String,
    pub motd_path: String,
    pub latency_average: i32,
    pub latency_amplitude: i32,
    pub latency_period: i32,
    pub latency_noise: i32,
    pub packet_loss: i32,
}

#[derive(Debug, Clone)]
pub struct CollisionOptions {
    pub unit_damaged_thresh: f32,
    pub unit_really_damaged_thresh: f32,
    pub ground_stiffness: f32,
    pub structure_stiffness: f32,
    // Partitioning
    pub partition_cell_size: f32,
    // Damage tracking
    pub historic_damage_limit: u32,
}

#[derive(Debug, Clone)]
pub struct TrackOptions {
    // Terrain tracks
    pub max_terrain_tracks: i32,
    pub make_track_marks: bool,
}

#[derive(Debug, Clone)]
pub struct LightingOptions {
    // Time and weather
    pub time_of_day: TimeOfDay,
    pub weather: Weather,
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
    // Lighting and roads
    pub num_global_lights: i32,
}

#[derive(Debug, Clone)]
pub struct GameplayTuning {
    // Difficulty bonuses
    pub solo_player_health_bonus_for_difficulty: [[f32; DIFFICULTY_COUNT]; PLAYERTYPE_COUNT],
    // Health and veterancy
    pub health_bonus: [f32; LEVEL_COUNT],
    // Damage states
    pub movement_penalty_damage_state: BodyDamageType,
    // Prison system (conditional compilation)
    pub prison_bounty_multiplier: f32,
    pub prison_bounty_text_color: RGBColor,
    pub prison_bounty_text_alpha: u8,
    // Special powers
    pub special_power_view_object_name: String,
    pub weapon_bonus_entries: Vec<WeaponBonusEntry>,
    // Bones
    pub standard_public_bones: Vec<String>,
    // Minefields
    pub standard_minefield_density: f32,
    pub standard_minefield_distance: f32,
    pub default_starting_cash: u32, // Money type
    // Unlook
    pub unlook_persist_duration: u32,
    // Special powers (debug)
    pub special_power_uses_delay: bool,
}

#[derive(Debug, Clone)]
pub struct MediaOptions {
    // Audio settings
    pub audio_on: bool,
    pub music_on: bool,
    pub sounds_on: bool,
    pub speech_on: bool,
    pub video_on: bool,
    pub disable_camera_movement: bool,
    // Debug and development settings
    pub use_fx: bool,
    // Shell map
    pub shell_map_name: String,
    pub shell_map_on: bool,
    pub play_intro: bool,
    pub play_sizzle: bool,
    pub after_intro: bool,
    pub allow_exit_out_of_movies: bool,
    // Loading
    pub load_screen_render: bool,
    pub load_screen_demo: bool,
    pub tivo_fast_mode: bool,
    // Movie control
    pub is_breakable_movie: bool,
    pub break_the_movie: bool,
}

#[derive(Debug, Clone)]
pub struct ParticleOptions {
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
    pub max_field_particle_count: i32,
}

#[derive(Debug, Clone)]
pub struct InterfaceColors {
    // Power bar
    pub power_bar_base: i32,
    pub power_bar_intervals: f32,
    pub power_bar_yellow_range: i32,
    // Shroud and fog
    pub shroud_color: RGBColor,
    pub clear_alpha: u8,
    pub fog_alpha: u8,
    pub shroud_alpha: u8,
}

#[derive(Debug, Clone)]
pub struct DebugMapOptions {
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
}
