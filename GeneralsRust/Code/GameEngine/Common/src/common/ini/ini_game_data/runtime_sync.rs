//! OptionPreferences overlay and runtime GlobalData synchronization after INI parsing.

use super::*;

/// Mirrors OptionPreferences::getAlternateMouseModeEnabled in OptionsMenu.cpp:
/// an absent entry leaves GameData's value intact, while only `yes` enables it.
pub(super) fn alternate_mouse_preference_value(value: Option<&str>) -> Option<bool> {
    value.map(|value| value.eq_ignore_ascii_case("yes"))
}

pub(super) fn apply_alternate_mouse_preference(data: &mut GlobalData, preference: Option<bool>) {
    if let Some(enabled) = preference {
        data.use_alternate_mouse = enabled;
    }
}

pub(super) fn load_option_preferences() -> UserPreferences {
    let mut preferences = UserPreferences::new();
    let _ = preferences.load("Options.ini");
    preferences
}

#[allow(dead_code)]
fn load_alternate_mouse_preference() -> Option<bool> {
    let preferences = load_option_preferences();
    alternate_mouse_preference_value(
        preferences
            .get_string("UseAlternateMouse")
            .map(|value| value.as_str()),
    )
}

/// C++ OptionsMenu.cpp:361-382 missing SaveCameraInReplays / UseCameraInReplays → TRUE.
/// GlobalData.cpp:1210-1211 copies those into TheWritableGlobalData at init.
#[allow(dead_code)]
fn load_replay_camera_preferences() -> (bool, bool) {
    let preferences = load_option_preferences();
    (
        preferences.get_bool_or("SaveCameraInReplays", true),
        preferences.get_bool_or("UseCameraInReplays", true),
    )
}

fn apply_replay_camera_preferences(data: &mut GlobalData, (save_camera, use_camera): (bool, bool)) {
    data.save_camera_in_replay = save_camera;
    data.use_camera_in_replay = use_camera;
}

/// C++ OptionPreferences::getScrollFactor — missing key uses Default, not GameData 2.0.
pub(super) fn scroll_factor_from_preferences(pref: &UserPreferences, default_factor: f32) -> f32 {
    match pref.get_string("ScrollFactor") {
        Some(raw) => {
            super::super::parse_decimal_integer_prefix(&raw)
                .unwrap_or(0)
                .clamp(0, 100) as f32
                / 100.0
        }
        None => default_factor,
    }
}

/// C++ GlobalData.cpp:1213-1224 — slider 50 leaves GameData gamma; else 0.6..=2.0.
pub(super) fn display_gamma_from_slider(val: i32) -> Option<f32> {
    if val < 50 {
        if val <= 0 {
            Some(0.6)
        } else {
            Some(1.0 - 0.4 * (50 - val) as f32 / 50.0)
        }
    } else if val > 50 {
        Some(1.0 + (val - 50) as f32 / 50.0)
    } else {
        None
    }
}

/// GlobalData.cpp:1198-1224 OptionPreferences overlay after GameData.ini.
pub(super) fn apply_option_preferences_overlay(data: &mut GlobalData, pref: &UserPreferences) {
    apply_alternate_mouse_preference(
        data,
        alternate_mouse_preference_value(pref.get_string("UseAlternateMouse").map(String::as_str)),
    );
    if let Some(enabled) =
        alternate_mouse_preference_value(pref.get_string("Retaliation").map(String::as_str))
    {
        data.client_retaliation_mode_enabled = enabled;
    }
    if let Some(enabled) = alternate_mouse_preference_value(
        pref.get_string("UseDoubleClickAttackMove")
            .map(String::as_str),
    ) {
        data.double_click_attack_move = enabled;
    }
    data.keyboard_scroll_factor =
        scroll_factor_from_preferences(pref, data.keyboard_default_scroll_factor);
    apply_replay_camera_preferences(data, load_replay_camera_from_pref(pref));
    let gamma_slider = pref
        .get_string("Gamma")
        .map(|raw| raw.parse::<i32>().unwrap_or(0))
        .unwrap_or(50);
    if let Some(gamma) = display_gamma_from_slider(gamma_slider) {
        data.display_gamma = gamma;
    }
}

fn load_replay_camera_from_pref(pref: &UserPreferences) -> (bool, bool) {
    (
        pref.get_bool_or("SaveCameraInReplays", true),
        pref.get_bool_or("UseCameraInReplays", true),
    )
}

pub(super) fn sync_runtime_global_data_from_ini(data: &GlobalData) {
    let Ok(mut runtime) = runtime_global_data::write_safe() else {
        return;
    };

    apply_to_runtime_global_data(data, &mut runtime);
}

pub(super) fn apply_to_runtime_global_data(
    data: &GlobalData,
    runtime: &mut runtime_global_data::GlobalData,
) {
    runtime.move_hint_name = data.move_hint_name.clone();
    runtime.use_trees = data.use_trees;
    runtime.use_cloud_map = data.use_cloud_map;
    runtime.use_3way_terrain_blends = data.use_3way_terrain_blends;
    runtime.use_light_map = data.use_light_map;
    runtime.bilinear_terrain_tex = data.bilinear_terrain_tex;
    runtime.trilinear_terrain_tex = data.trilinear_terrain_tex;
    runtime.multi_pass_terrain = data.multipass_terrain;
    runtime.adjust_cliff_textures = data.adjust_cliff_textures;
    runtime.stretch_terrain = data.stretch_terrain;
    runtime.use_half_height_map = data.use_half_height_map;
    runtime.draw_entire_terrain = data.draw_entire_terrain;
    runtime.terrain_lod_target_time_ms = data.terrain_lod_target_time_ms;
    runtime.use_alternate_mouse = data.use_alternate_mouse;
    runtime.client_retaliation_mode_enabled = data.client_retaliation_mode_enabled;
    runtime.double_click_attack_move = data.double_click_attack_move;
    runtime.save_camera_in_replay = data.save_camera_in_replay;
    runtime.use_camera_in_replay = data.use_camera_in_replay;
    runtime.right_mouse_always_scrolls = data.right_mouse_always_scrolls;
    runtime.use_water_plane = data.use_water_plane;
    runtime.use_cloud_plane = data.use_cloud_plane;
    runtime.writable.use_shadow_volumes = data.use_shadow_volumes;
    runtime.writable.use_shadow_decals = data.use_shadow_decals;
    runtime.texture_reduction_factor = data.texture_reduction_factor;
    runtime.enable_behind_building_markers = data.enable_behind_building_markers;
    runtime.water_position_x = data.water_position_x;
    runtime.water_position_y = data.water_position_y;
    runtime.water_position_z = data.water_position_z;
    runtime.water_extent_x = data.water_extent_x;
    runtime.water_extent_y = data.water_extent_y;
    runtime.water_type = data.water_type;
    runtime.feather_water = data.feather_water;
    runtime.show_soft_water_edge = data.show_soft_water_edge;
    runtime.downwind_angle = data.downwind_angle;
    runtime.sky_box_position_z = data.sky_box_position_z;
    runtime.draw_sky_box = data.draw_sky_box != 0.0;
    runtime.sky_box_scale = data.sky_box_scale;
    runtime.camera_pitch = data.camera_pitch;
    runtime.camera_yaw = data.camera_yaw;
    runtime.camera_height = data.camera_height;
    runtime.max_camera_height = data.max_camera_height;
    runtime.min_camera_height = data.min_camera_height;
    runtime.terrain_height_at_edge_of_map = data.terrain_height_at_edge_of_map;
    runtime.unit_damaged_thresh = data.unit_damaged_thresh;
    runtime.unit_really_damaged_thresh = data.unit_really_damaged_thresh;
    runtime.ground_stiffness = data.ground_stiffness;
    runtime.structure_stiffness = data.structure_stiffness;
    runtime.gravity = data.gravity;
    runtime.stealth_friendly_opacity = data.stealth_friendly_opacity;
    runtime.default_occlusion_delay = data.default_occlusion_delay;
    runtime.partition_cell_size = data.partition_cell_size;
    runtime.ammo_pip_world_offset = [
        data.ammo_pip_world_offset.x,
        data.ammo_pip_world_offset.y,
        data.ammo_pip_world_offset.z,
    ];
    runtime.container_pip_world_offset = [
        data.container_pip_world_offset.x,
        data.container_pip_world_offset.y,
        data.container_pip_world_offset.z,
    ];
    runtime.ammo_pip_screen_offset = [data.ammo_pip_screen_offset.x, data.ammo_pip_screen_offset.y];
    runtime.container_pip_screen_offset = [
        data.container_pip_screen_offset.x,
        data.container_pip_screen_offset.y,
    ];
    runtime.ammo_pip_scale_factor = data.ammo_pip_scale_factor;
    runtime.container_pip_scale_factor = data.container_pip_scale_factor;
    runtime.historic_damage_limit = data.historic_damage_limit;
    runtime.max_terrain_tracks = data.max_terrain_tracks;
    runtime.level_gain_animation_name = data.level_gain_animation_name.clone();
    runtime.level_gain_animation_display_time_seconds =
        data.level_gain_animation_display_time_in_seconds;
    runtime.level_gain_animation_z_rise_per_second = data.level_gain_animation_z_rise_per_second;
    runtime.get_healed_animation_name = data.get_healed_animation_name.clone();
    runtime.get_healed_animation_display_time_seconds =
        data.get_healed_animation_display_time_in_seconds;
    runtime.get_healed_animation_z_rise_per_second = data.get_healed_animation_z_rise_per_second;
    runtime.make_track_marks = data.make_track_marks;
    runtime.hide_garrison_flags = data.hide_garrison_flags;
    runtime.force_models_to_follow_time_of_day = data.force_models_to_follow_time_of_day;
    runtime.force_models_to_follow_weather = data.force_models_to_follow_weather;
    runtime.num_global_lights = data.num_global_lights;
    runtime.max_visible_translucent_objects = data.max_visible_translucent_objects;
    runtime.occluded_luminance_scale = data.occluded_luminance_scale;
    runtime.max_road_segments = data.max_road_segments;
    runtime.max_road_vertex = data.max_road_vertex;
    runtime.max_road_index = data.max_road_index;
    runtime.max_road_types = data.max_road_types;
    runtime.base_value_per_supply_box = data.base_value_per_supply_box;
    runtime.particle_scale = data.particle_scale;
    runtime.auto_fire_particle_small_prefix = data.auto_fire_particle_small_prefix.clone();
    runtime.auto_fire_particle_small_system = data.auto_fire_particle_small_system.clone();
    runtime.auto_fire_particle_small_max = data.auto_fire_particle_small_max;
    runtime.auto_fire_particle_medium_prefix = data.auto_fire_particle_medium_prefix.clone();
    runtime.auto_fire_particle_medium_system = data.auto_fire_particle_medium_system.clone();
    runtime.auto_fire_particle_medium_max = data.auto_fire_particle_medium_max;
    runtime.auto_fire_particle_large_prefix = data.auto_fire_particle_large_prefix.clone();
    runtime.auto_fire_particle_large_system = data.auto_fire_particle_large_system.clone();
    runtime.auto_fire_particle_large_max = data.auto_fire_particle_large_max;
    runtime.auto_smoke_particle_small_prefix = data.auto_smoke_particle_small_prefix.clone();
    runtime.auto_smoke_particle_small_system = data.auto_smoke_particle_small_system.clone();
    runtime.auto_smoke_particle_small_max = data.auto_smoke_particle_small_max;
    runtime.auto_smoke_particle_medium_prefix = data.auto_smoke_particle_medium_prefix.clone();
    runtime.auto_smoke_particle_medium_system = data.auto_smoke_particle_medium_system.clone();
    runtime.auto_smoke_particle_medium_max = data.auto_smoke_particle_medium_max;
    runtime.auto_smoke_particle_large_prefix = data.auto_smoke_particle_large_prefix.clone();
    runtime.auto_smoke_particle_large_system = data.auto_smoke_particle_large_system.clone();
    runtime.auto_smoke_particle_large_max = data.auto_smoke_particle_large_max;
    runtime.auto_aflame_particle_prefix = data.auto_aflame_particle_prefix.clone();
    runtime.auto_aflame_particle_system = data.auto_aflame_particle_system.clone();
    runtime.auto_aflame_particle_max = data.auto_aflame_particle_max;
    runtime.build_speed = data.build_speed;
    runtime.min_dist_from_edge_of_map_for_build = data.min_dist_from_edge_of_map_for_build;
    runtime.supply_build_border = data.supply_build_border;
    runtime.allowed_height_variation_for_building = data.allowed_height_variation_for_building;
    runtime.min_low_energy_production_speed = data.min_low_energy_production_speed;
    runtime.max_low_energy_production_speed = data.max_low_energy_production_speed;
    runtime.low_energy_penalty_modifier = data.low_energy_penalty_modifier;
    runtime.multiple_factory = data.multiple_factory;
    runtime.refund_percent = data.refund_percent;
    runtime.command_center_heal_range = data.command_center_heal_range;
    runtime.command_center_heal_amount = data.command_center_heal_amount;
    runtime.standard_minefield_density = data.standard_minefield_density;
    runtime.standard_minefield_distance = data.standard_minefield_distance;
    runtime.max_line_build_objects = data.max_line_build_objects;
    runtime.max_tunnel_capacity = data.max_tunnel_capacity;
    runtime.max_particle_count = data.max_particle_count;
    runtime.max_field_particle_count = data.max_field_particle_count;
    runtime.horizontal_scroll_speed_factor = data.horizontal_scroll_speed_factor;
    runtime.vertical_scroll_speed_factor = data.vertical_scroll_speed_factor;
    runtime.scroll_amount_cutoff = data.scroll_amount_cutoff;
    runtime.camera_adjust_speed = data.camera_adjust_speed;
    runtime.enforce_max_camera_height = data.enforce_max_camera_height;
    runtime.keyboard_scroll_factor = data.keyboard_scroll_factor;
    runtime.keyboard_default_scroll_factor = data.keyboard_default_scroll_factor;
    runtime.movement_penalty_damage_state = match data.movement_penalty_damage_state {
        BodyDamageType::Pristine => 0,
        BodyDamageType::Damaged => 1,
        BodyDamageType::ReallyDamaged => 2,
        BodyDamageType::Rubble => 3,
    };
    // Copy every veterancy slot. Regular ([0]) stays 1.0 unless an override wrote it.
    for i in 0..LEVEL_COUNT.min(runtime_global_data::LEVEL_COUNT) {
        runtime.health_bonus[i] = data.health_bonus[i];
    }
    for player in 0..runtime_global_data::PLAYERTYPE_COUNT {
        for difficulty in 0..runtime_global_data::DIFFICULTY_COUNT {
            runtime.solo_player_health_bonus_for_difficulty[player][difficulty] =
                data.solo_player_health_bonus_for_difficulty[player][difficulty];
        }
    }
    runtime.default_structure_rubble_height = data.default_structure_rubble_height;
    runtime.writable.fixed_seed = data.fixed_seed;
    runtime.writable.shell_map_name = data.shell_map_name.clone();
    runtime.writable.shell_map_on = data.shell_map_on;
    runtime.writable.play_intro = data.play_intro;
    runtime.writable.play_sizzle = data.play_sizzle;
    runtime.writable.after_intro = data.after_intro;
    runtime.writable.allow_exit_out_of_movies = data.allow_exit_out_of_movies;
    runtime.group_select_min_select_size = data.group_select_min_select_size;
    runtime.group_select_volume_base = data.group_select_volume_base;
    runtime.group_select_volume_increment = data.group_select_volume_increment;
    runtime.max_unit_select_sounds = data.max_unit_select_sounds;
    runtime.selection_flash_saturation_factor = data.selection_flash_saturation_factor;
    runtime.selection_flash_house_color = data.selection_flash_house_color;
    runtime.camera_audible_radius = data.camera_audible_radius;
    runtime.group_move_click_to_gather_factor = data.group_move_click_to_gather_factor;
    runtime.shake_subtle_intensity = data.shake_subtle_intensity;
    runtime.shake_normal_intensity = data.shake_normal_intensity;
    runtime.shake_strong_intensity = data.shake_strong_intensity;
    runtime.shake_severe_intensity = data.shake_severe_intensity;
    runtime.shake_cine_extreme_intensity = data.shake_cine_extreme_intensity;
    runtime.shake_cine_insane_intensity = data.shake_cine_insane_intensity;
    runtime.max_shake_intensity = data.max_shake_intensity;
    runtime.max_shake_range = data.max_shake_range;
    runtime.sell_percentage = data.sell_percentage;
    runtime.base_regen_health_percent_per_second = data.base_regen_health_percent_per_second;
    runtime.base_regen_delay = data.base_regen_delay;
    runtime.prison_bounty_multiplier = data.prison_bounty_multiplier;
    runtime.prison_bounty_text_color = [
        data.prison_bounty_text_color.r,
        data.prison_bounty_text_color.g,
        data.prison_bounty_text_color.b,
    ];
    runtime.prison_bounty_text_alpha = data.prison_bounty_text_alpha;
    runtime.special_power_view_object_name = data.special_power_view_object_name.clone();
    runtime.standard_public_bones = data.standard_public_bones.clone();
    runtime.show_metrics = data.show_metrics;
    runtime.default_starting_cash = data.default_starting_cash as i32;
    runtime.shroud_color = [
        data.shroud_color.r,
        data.shroud_color.g,
        data.shroud_color.b,
    ];
    runtime.clear_alpha = data.clear_alpha;
    runtime.fog_alpha = data.fog_alpha;
    runtime.shroud_alpha = data.shroud_alpha;
    runtime.hot_key_text_color = [
        data.hot_key_text_color.r,
        data.hot_key_text_color.g,
        data.hot_key_text_color.b,
        f32::from(data.hot_key_text_alpha) / 255.0,
    ];
    runtime.power_bar_base = data.power_bar_base;
    runtime.power_bar_intervals = data.power_bar_intervals;
    runtime.power_bar_yellow_range = data.power_bar_yellow_range;
    runtime.display_gamma = data.display_gamma;
    runtime.unlook_persist_duration = data.unlook_persist_duration;
    runtime.network_fps_history_length = data.network_fps_history_length;
    runtime.network_latency_history_length = data.network_latency_history_length;
    runtime.network_run_ahead_metrics_time = data.network_run_ahead_metrics_time;
    runtime.network_cushion_history_length = data.network_cushion_history_length;
    runtime.network_run_ahead_slack = data.network_run_ahead_slack;
    runtime.network_keep_alive_delay = data.network_keep_alive_delay;
    runtime.network_disconnect_time = data.network_disconnect_time;
    runtime.network_player_timeout_time = data.network_player_timeout_time;
    runtime.network_disconnect_screen_notify_time = data.network_disconnect_screen_notify_time;
    runtime.keyboard_camera_rotate_speed = data.keyboard_camera_rotate_speed;
    runtime.play_stats = data.play_stats;

    runtime.time_of_day = data.time_of_day;
    runtime.weather = match data.weather {
        Weather::Normal => 0,
        Weather::Snowy => 1,
    };

    for time_index in 0..TIME_OF_DAY_COUNT.min(runtime_global_data::TIME_OF_DAY_COUNT) {
        for light_index in 0..MAX_GLOBAL_LIGHTS {
            let src = &data.terrain_lighting[time_index][light_index];
            runtime.terrain_lighting[time_index][light_index] =
                runtime_global_data::TerrainLighting {
                    ambient: [src.ambient.r, src.ambient.g, src.ambient.b],
                    diffuse: [src.diffuse.r, src.diffuse.g, src.diffuse.b],
                    light_pos: [src.light_pos.x, src.light_pos.y, src.light_pos.z],
                };
            let src_obj = &data.terrain_objects_lighting[time_index][light_index];
            runtime.terrain_objects_lighting[time_index][light_index] =
                runtime_global_data::TerrainLighting {
                    ambient: [src_obj.ambient.r, src_obj.ambient.g, src_obj.ambient.b],
                    diffuse: [src_obj.diffuse.r, src_obj.diffuse.g, src_obj.diffuse.b],
                    light_pos: [
                        src_obj.light_pos.x,
                        src_obj.light_pos.y,
                        src_obj.light_pos.z,
                    ],
                };
        }
    }

    for i in 0..MAX_GLOBAL_LIGHTS {
        runtime.terrain_ambient[i] = [
            data.terrain_ambient[i].r,
            data.terrain_ambient[i].g,
            data.terrain_ambient[i].b,
        ];
        runtime.terrain_diffuse[i] = [
            data.terrain_diffuse[i].r,
            data.terrain_diffuse[i].g,
            data.terrain_diffuse[i].b,
        ];
        runtime.terrain_light_pos[i] = [
            data.terrain_light_pos[i].x,
            data.terrain_light_pos[i].y,
            data.terrain_light_pos[i].z,
        ];
    }

    for i in 0..TIME_OF_DAY_COUNT.min(runtime_global_data::TIME_OF_DAY_COUNT) {
        runtime.infantry_light_scale[i] = data.infantry_light_scale[i];
    }
    runtime.script_override_infantry_light_scale = data.script_override_infantry_light_scale;
    runtime.num_global_lights = data.num_global_lights;
}
