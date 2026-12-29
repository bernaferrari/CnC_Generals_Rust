#[derive(Debug, Clone)]
pub struct RuntimeUnitMarkers {
    // Map and rendering settings
    pub move_hint_name: String,
    pub stealth_friendly_opacity: f32,
    pub default_occlusion_delay: u32,
    // Ammo and container pips
    pub ammo_pip_world_offset: [f32; 3],
    pub container_pip_world_offset: [f32; 3],
    pub ammo_pip_screen_offset: [f32; 2],
    pub container_pip_screen_offset: [f32; 2],
    pub ammo_pip_scale_factor: f32,
    pub container_pip_scale_factor: f32,
    // Animations
    pub level_gain_animation_name: String,
    pub level_gain_animation_z_rise_per_second: f32,
    pub get_healed_animation_name: String,
    pub get_healed_animation_z_rise_per_second: f32,
    pub hide_garrison_flags: bool,
    pub level_gain_animation_display_time_seconds: f32,
    pub get_healed_animation_display_time_seconds: f32,
}

#[derive(Debug, Clone)]
pub struct RuntimeTerrainQuality {
    pub use_trees: bool,
    pub use_tree_sway: bool,
    pub use_draw_module_lod: bool,
    pub use_heat_effects: bool,
    pub use_cloud_map: bool,
    pub use_3way_terrain_blends: i32,
    pub use_light_map: bool,
    pub bilinear_terrain_tex: bool,
    pub trilinear_terrain_tex: bool,
    pub adjust_cliff_textures: bool,
    pub stretch_terrain: bool,
    pub use_half_height_map: bool,
    pub draw_entire_terrain: bool,
    pub terrain_lod_target_time_ms: i32,
    // Physics and gameplay
    pub terrain_height_at_edge_of_map: f32,
    // Roads
    pub max_road_segments: i32,
    pub max_road_vertex: i32,
    pub max_road_index: i32,
    pub max_road_types: i32,
    pub multi_pass_terrain: bool,
}

#[derive(Debug, Clone)]
pub struct RuntimeGameDisplay {
    pub max_shell_screens: i32,
    pub texture_reduction_factor: i32,
    pub enable_behind_building_markers: bool,
    // Visibility and rendering limits
    pub max_visible_translucent_objects: i32,
    pub max_visible_occluder_objects: i32,
    pub max_visible_occludee_objects: i32,
    pub max_visible_non_occluder_or_occludee_objects: i32,
    pub occluded_luminance_scale: f32,
    // Graphics options
    pub anti_alias_box_value: i32,
    pub disable_render: bool,
    pub display_gamma: f32,
}

#[derive(Debug, Clone)]
pub struct PlayerControls {
    // Camera and mouse settings
    pub use_alternate_mouse: bool,
    pub client_retaliation_mode_enabled: bool,
    pub double_click_attack_move: bool,
    pub right_mouse_always_scrolls: bool,
    // Selection and audio
    pub group_select_min_select_size: i32,
    pub group_select_volume_base: f32,
    pub group_select_volume_increment: f32,
    pub max_unit_select_sounds: i32,
    pub selection_flash_saturation_factor: f32,
    pub selection_flash_house_color: bool,
    pub group_move_click_to_gather_factor: f32,
    // Timing
    pub double_click_time_ms: u32,
}

#[derive(Debug, Clone, Copy)]
pub struct CameraOptions {
    pub camera_pitch: f32,
    pub camera_yaw: f32,
    pub camera_height: f32,
    pub max_camera_height: f32,
    pub min_camera_height: f32,
    pub horizontal_scroll_speed_factor: f32,
    pub vertical_scroll_speed_factor: f32,
    pub scroll_amount_cutoff: f32,
    pub camera_adjust_speed: f32,
    pub enforce_max_camera_height: bool,
    pub keyboard_scroll_factor: f32,
    pub keyboard_default_scroll_factor: f32,
    pub camera_audible_radius: f32,
    pub save_camera_in_replay: bool,
    pub use_camera_in_replay: bool,
    pub keyboard_camera_rotate_speed: f32,
}

#[derive(Debug, Clone)]
pub struct RuntimeDevelopmentOptions {
    pub language_filter_pref: bool,
    pub play_stats: i32,
}

#[derive(Debug, Clone)]
pub struct WaterOptions {
    // Water and sky settings
    pub use_water_plane: bool,
    pub water_position_x: f32,
    pub water_position_y: f32,
    pub water_position_z: f32,
    pub water_extent_x: f32,
    pub water_extent_y: f32,
    pub water_type: i32,
    pub show_soft_water_edge: bool,
    pub feather_water: i32,
    // Vertex water settings (for WATER_TYPE_3)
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
pub struct RuntimeSkyOptions {
    pub use_cloud_plane: bool,
    pub downwind_angle: f32,
    pub sky_box_position_z: f32,
    pub draw_sky_box: bool,
    pub sky_box_scale: f32,
}

#[derive(Debug, Clone)]
pub struct RuntimeLightingOptions {
    // Time and weather
    pub time_of_day: TimeOfDay,
    pub weather: i32, // Weather enum would be defined elsewhere
    pub force_models_to_follow_time_of_day: bool,
    pub force_models_to_follow_weather: bool,
    // Lighting
    pub terrain_lighting: [[TerrainLighting; MAX_GLOBAL_LIGHTS]; TIME_OF_DAY_COUNT],
    pub terrain_objects_lighting: [[TerrainLighting; MAX_GLOBAL_LIGHTS]; TIME_OF_DAY_COUNT],
    pub terrain_ambient: [[f32; 3]; MAX_GLOBAL_LIGHTS],
    pub terrain_diffuse: [[f32; 3]; MAX_GLOBAL_LIGHTS],
    pub terrain_light_pos: [[f32; 3]; MAX_GLOBAL_LIGHTS],
    pub infantry_light_scale: [f32; TIME_OF_DAY_COUNT],
    pub script_override_infantry_light_scale: f32,
    pub num_global_lights: i32,
}

#[derive(Debug, Clone)]
pub struct CollisionOptions {
    pub unit_damaged_thresh: f32,
    pub unit_really_damaged_thresh: f32,
    pub ground_stiffness: f32,
    pub structure_stiffness: f32,
    pub gravity: f32,
    pub partition_cell_size: f32,
    pub historic_damage_limit: u32,
}

#[derive(Debug, Clone)]
pub struct TrackOptions {
    // Terrain tracks
    pub max_terrain_tracks: i32,
    pub max_tank_track_edges: i32,
    pub max_tank_track_opaque_edges: i32,
    pub max_tank_track_fade_delay: i32,
    pub make_track_marks: bool,
}

#[derive(Debug, Clone)]
pub struct RuntimeGameplayTuning {
    // Player bonuses
    pub solo_player_health_bonus_for_difficulty: [[f32; DIFFICULTY_COUNT]; PLAYERTYPE_COUNT],
    // Veterancy and health
    pub health_bonus: [f32; LEVEL_COUNT],
    // Movement penalties
    pub movement_penalty_damage_state: i32, // BodyDamageType would be an enum
    pub prison_bounty_multiplier: f32,
    pub prison_bounty_text_color: [f32; 3],
    /// Alpha of C++ `m_prisonBountyTextColor` (`GameMakeColor` A channel).
    pub prison_bounty_text_alpha: u8,
    pub special_power_view_object_name: String,
    pub standard_public_bones: Vec<String>,
    pub standard_minefield_density: f32,
    pub standard_minefield_distance: f32,
    pub default_starting_cash: i32, // Money type would be defined elsewhere
    pub unlook_persist_duration: u32,
}

#[derive(Debug, Clone)]
pub struct SoundPreferences {
    // 3D audio settings
    pub sounds_3d_on: bool,
    // Volume settings
    pub music_volume_factor: f32,
    pub sfx_volume_factor: f32,
    pub voice_volume_factor: f32,
    pub sound_3d_pref: bool,
}

#[derive(Debug, Clone)]
pub struct ParticleOptions {
    // Particles
    pub particle_scale: f32,
    // Auto fire/smoke particles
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
    pub max_particle_count: i32,
    pub max_field_particle_count: i32,
}

#[derive(Debug, Clone)]
pub struct ConnectionOptions {
    // Network settings
    pub default_ip: u32,
    pub firewall_behavior: u32,
    pub firewall_send_delay: bool,
    pub firewall_port_override: u32,
    pub firewall_port_allocation_delta: i16,
    pub network_fps_history_length: u32,
    pub network_latency_history_length: u32,
    pub network_cushion_history_length: u32,
    pub network_run_ahead_metrics_time: u32,
    pub network_keep_alive_delay: u32,
    pub network_run_ahead_slack: u32,
    pub network_disconnect_time: u32,
    pub network_player_timeout_time: u32,
    pub network_disconnect_screen_notify_time: u32,
}

#[derive(Debug, Clone, Copy)]
pub struct ProductionOptions {
    // Economy and building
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
    pub command_center_heal_range: f32,
    pub command_center_heal_amount: f32,
    pub max_line_build_objects: i32,
    pub max_tunnel_capacity: i32,
    pub default_structure_rubble_height: f32,
    // Base regeneration
    pub sell_percentage: f32,
    pub base_regen_health_percent_per_second: f32,
    pub base_regen_delay: u32,
}

#[derive(Debug, Clone)]
pub struct RuntimeGamePaths {
    // Special settings
    pub pending_file: String,
    // CRC values
    pub ini_crc: u32,
    pub exe_crc: u32,
    // User data directory (read-only)
    user_data_dir: String,
}

#[derive(Debug, Clone)]
pub struct RuntimeDiagnosticsOptions {
    pub show_metrics: bool,
    pub debug_show_graphical_framerate: bool,
}

#[derive(Debug, Clone)]
pub struct RuntimeInterfaceColors {
    // Colors
    pub hot_key_text_color: [f32; 4], // RGBA
    // Power bar
    pub power_bar_base: i32,
    pub power_bar_intervals: f32,
    pub power_bar_yellow_range: i32,
    // Shroud and fog
    pub shroud_color: [f32; 3],
    pub clear_alpha: u8,
    pub fog_alpha: u8,
    pub shroud_alpha: u8,
}

#[derive(Debug, Clone)]
pub struct RuntimeMediaOptions {
    pub allow_exit_out_of_movies: bool,
    pub load_screen_render: bool,
    // TiVO fast mode
    pub tivo_fast_mode: bool,
    // Movies
    pub is_breakable_movie: bool,
    pub break_the_movie: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct CameraShakeOptions {
    // Camera shake
    pub shake_subtle_intensity: f32,
    pub shake_normal_intensity: f32,
    pub shake_strong_intensity: f32,
    pub shake_severe_intensity: f32,
    pub shake_cine_extreme_intensity: f32,
    pub shake_cine_insane_intensity: f32,
    pub max_shake_intensity: f32,
    pub max_shake_range: f32,
}
