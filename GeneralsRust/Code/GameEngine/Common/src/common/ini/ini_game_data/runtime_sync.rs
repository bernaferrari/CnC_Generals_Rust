//! OptionPreferences overlay and runtime GlobalData synchronization after INI parsing.

use super::*;

/// Mirrors OptionPreferences::getAlternateMouseModeEnabled in OptionsMenu.cpp:
/// an absent entry leaves GameData's value intact, while only `yes` enables it.
pub(super) fn alternate_mouse_preference_value(value: Option<&str>) -> Option<bool> {
    value.map(|value| value.eq_ignore_ascii_case("yes"))
}

pub(super) fn apply_alternate_mouse_preference(data: &mut GlobalData, preference: Option<bool>) {
    if let Some(enabled) = preference {
        data.controls.use_alternate_mouse = enabled;
    }
}

pub(super) fn load_option_preferences() -> UserPreferences {
    let mut preferences = UserPreferences::new();
    let _ = preferences.load("Options.ini");
    preferences
}

fn apply_replay_camera_preferences(data: &mut GlobalData, (save_camera, use_camera): (bool, bool)) {
    data.camera.save_camera_in_replay = save_camera;
    data.camera.use_camera_in_replay = use_camera;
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
        data.controls.client_retaliation_mode_enabled = enabled;
    }
    if let Some(enabled) = alternate_mouse_preference_value(
        pref.get_string("UseDoubleClickAttackMove")
            .map(String::as_str),
    ) {
        data.controls.double_click_attack_move = enabled;
    }
    data.camera.keyboard_scroll_factor =
        scroll_factor_from_preferences(pref, data.camera.keyboard_default_scroll_factor);
    apply_replay_camera_preferences(data, load_replay_camera_from_pref(pref));
    let gamma_slider = pref
        .get_string("Gamma")
        .map(|raw| raw.parse::<i32>().unwrap_or(0))
        .unwrap_or(50);
    if let Some(gamma) = display_gamma_from_slider(gamma_slider) {
        data.display.display_gamma = gamma;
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
    runtime.camera = data.camera;
    runtime.shake = data.shake;
    runtime.economy = data.economy;

    runtime.markers.move_hint_name = data.markers.move_hint_name.clone();
    runtime.terrain.use_trees = data.use_trees;
    runtime.terrain.use_cloud_map = data.use_cloud_map;
    runtime.terrain.use_3way_terrain_blends = data.terrain.use_3way_terrain_blends;
    runtime.terrain.use_light_map = data.use_light_map;
    runtime.terrain.bilinear_terrain_tex = data.terrain.bilinear_terrain_tex;
    runtime.terrain.trilinear_terrain_tex = data.terrain.trilinear_terrain_tex;
    runtime.terrain.multi_pass_terrain = data.terrain.multipass_terrain;
    runtime.terrain.adjust_cliff_textures = data.terrain.adjust_cliff_textures;
    runtime.terrain.stretch_terrain = data.terrain.stretch_terrain;
    runtime.terrain.use_half_height_map = data.terrain.use_half_height_map;
    runtime.terrain.draw_entire_terrain = data.terrain.draw_entire_terrain;
    runtime.terrain.terrain_lod_target_time_ms = data.terrain.terrain_lod_target_time_ms;
    runtime.controls.use_alternate_mouse = data.controls.use_alternate_mouse;
    runtime.controls.client_retaliation_mode_enabled = data.controls.client_retaliation_mode_enabled;
    runtime.controls.double_click_attack_move = data.controls.double_click_attack_move;
    runtime.controls.right_mouse_always_scrolls = data.controls.right_mouse_always_scrolls;
    runtime.water.use_water_plane = data.water.use_water_plane;
    runtime.sky.use_cloud_plane = data.sky.use_cloud_plane;
    runtime.writable.use_shadow_volumes = data.use_shadow_volumes;
    runtime.writable.use_shadow_decals = data.use_shadow_decals;
    runtime.display.texture_reduction_factor = data.texture_reduction_factor;
    runtime.display.enable_behind_building_markers = data.enable_behind_building_markers;
    runtime.water.water_position_x = data.water.water_position_x;
    runtime.water.water_position_y = data.water.water_position_y;
    runtime.water.water_position_z = data.water.water_position_z;
    runtime.water.water_extent_x = data.water.water_extent_x;
    runtime.water.water_extent_y = data.water.water_extent_y;
    runtime.water.water_type = data.water.water_type;
    runtime.water.feather_water = data.water.feather_water;
    runtime.water.show_soft_water_edge = data.show_soft_water_edge;
    runtime.sky.downwind_angle = data.sky.downwind_angle;
    runtime.sky.sky_box_position_z = data.sky.sky_box_position_z;
    runtime.sky.draw_sky_box = data.sky.draw_sky_box != 0.0;
    runtime.sky.sky_box_scale = data.sky.sky_box_scale;
    runtime.terrain.terrain_height_at_edge_of_map = data.terrain.terrain_height_at_edge_of_map;
    runtime.physics.unit_damaged_thresh = data.physics.unit_damaged_thresh;
    runtime.physics.unit_really_damaged_thresh = data.physics.unit_really_damaged_thresh;
    runtime.physics.ground_stiffness = data.physics.ground_stiffness;
    runtime.physics.structure_stiffness = data.physics.structure_stiffness;
    runtime.physics.gravity = data.gravity;
    runtime.markers.stealth_friendly_opacity = data.markers.stealth_friendly_opacity;
    runtime.markers.default_occlusion_delay = data.markers.default_occlusion_delay;
    runtime.physics.partition_cell_size = data.physics.partition_cell_size;
    runtime.markers.ammo_pip_world_offset = [
        data.markers.ammo_pip_world_offset.x,
        data.markers.ammo_pip_world_offset.y,
        data.markers.ammo_pip_world_offset.z,
    ];
    runtime.markers.container_pip_world_offset = [
        data.markers.container_pip_world_offset.x,
        data.markers.container_pip_world_offset.y,
        data.markers.container_pip_world_offset.z,
    ];
    runtime.markers.ammo_pip_screen_offset = [data.markers.ammo_pip_screen_offset.x, data.markers.ammo_pip_screen_offset.y];
    runtime.markers.container_pip_screen_offset = [
        data.markers.container_pip_screen_offset.x,
        data.markers.container_pip_screen_offset.y,
    ];
    runtime.markers.ammo_pip_scale_factor = data.markers.ammo_pip_scale_factor;
    runtime.markers.container_pip_scale_factor = data.markers.container_pip_scale_factor;
    runtime.physics.historic_damage_limit = data.physics.historic_damage_limit;
    runtime.tracks.max_terrain_tracks = data.tracks.max_terrain_tracks;
    runtime.markers.level_gain_animation_name = data.markers.level_gain_animation_name.clone();
    runtime.markers.level_gain_animation_display_time_seconds =
        data.markers.level_gain_animation_display_time_in_seconds;
    runtime.markers.level_gain_animation_z_rise_per_second = data.markers.level_gain_animation_z_rise_per_second;
    runtime.markers.get_healed_animation_name = data.markers.get_healed_animation_name.clone();
    runtime.markers.get_healed_animation_display_time_seconds =
        data.markers.get_healed_animation_display_time_in_seconds;
    runtime.markers.get_healed_animation_z_rise_per_second = data.markers.get_healed_animation_z_rise_per_second;
    runtime.tracks.make_track_marks = data.tracks.make_track_marks;
    runtime.markers.hide_garrison_flags = data.markers.hide_garrison_flags;
    runtime.lighting.force_models_to_follow_time_of_day = data.lighting.force_models_to_follow_time_of_day;
    runtime.lighting.force_models_to_follow_weather = data.lighting.force_models_to_follow_weather;
    runtime.lighting.num_global_lights = data.lighting.num_global_lights;
    runtime.display.max_visible_translucent_objects = data.display.max_visible_translucent_objects;
    runtime.display.occluded_luminance_scale = data.display.occluded_luminance_scale;
    runtime.terrain.max_road_segments = data.terrain.max_road_segments;
    runtime.terrain.max_road_vertex = data.terrain.max_road_vertex;
    runtime.terrain.max_road_index = data.terrain.max_road_index;
    runtime.terrain.max_road_types = data.terrain.max_road_types;
    runtime.particles.particle_scale = data.particles.particle_scale;
    runtime.particles.auto_fire_particle_small_prefix = data.particles.auto_fire_particle_small_prefix.clone();
    runtime.particles.auto_fire_particle_small_system = data.particles.auto_fire_particle_small_system.clone();
    runtime.particles.auto_fire_particle_small_max = data.particles.auto_fire_particle_small_max;
    runtime.particles.auto_fire_particle_medium_prefix = data.particles.auto_fire_particle_medium_prefix.clone();
    runtime.particles.auto_fire_particle_medium_system = data.particles.auto_fire_particle_medium_system.clone();
    runtime.particles.auto_fire_particle_medium_max = data.particles.auto_fire_particle_medium_max;
    runtime.particles.auto_fire_particle_large_prefix = data.particles.auto_fire_particle_large_prefix.clone();
    runtime.particles.auto_fire_particle_large_system = data.particles.auto_fire_particle_large_system.clone();
    runtime.particles.auto_fire_particle_large_max = data.particles.auto_fire_particle_large_max;
    runtime.particles.auto_smoke_particle_small_prefix = data.particles.auto_smoke_particle_small_prefix.clone();
    runtime.particles.auto_smoke_particle_small_system = data.particles.auto_smoke_particle_small_system.clone();
    runtime.particles.auto_smoke_particle_small_max = data.particles.auto_smoke_particle_small_max;
    runtime.particles.auto_smoke_particle_medium_prefix = data.particles.auto_smoke_particle_medium_prefix.clone();
    runtime.particles.auto_smoke_particle_medium_system = data.particles.auto_smoke_particle_medium_system.clone();
    runtime.particles.auto_smoke_particle_medium_max = data.particles.auto_smoke_particle_medium_max;
    runtime.particles.auto_smoke_particle_large_prefix = data.particles.auto_smoke_particle_large_prefix.clone();
    runtime.particles.auto_smoke_particle_large_system = data.particles.auto_smoke_particle_large_system.clone();
    runtime.particles.auto_smoke_particle_large_max = data.particles.auto_smoke_particle_large_max;
    runtime.particles.auto_aflame_particle_prefix = data.particles.auto_aflame_particle_prefix.clone();
    runtime.particles.auto_aflame_particle_system = data.particles.auto_aflame_particle_system.clone();
    runtime.particles.auto_aflame_particle_max = data.particles.auto_aflame_particle_max;
    runtime.balance.standard_minefield_density = data.balance.standard_minefield_density;
    runtime.balance.standard_minefield_distance = data.balance.standard_minefield_distance;
    runtime.particles.max_particle_count = data.max_particle_count;
    runtime.particles.max_field_particle_count = data.particles.max_field_particle_count;
    runtime.balance.movement_penalty_damage_state = match data.balance.movement_penalty_damage_state {
        BodyDamageType::Pristine => 0,
        BodyDamageType::Damaged => 1,
        BodyDamageType::ReallyDamaged => 2,
        BodyDamageType::Rubble => 3,
    };
    // Copy every veterancy slot. Regular ([0]) stays 1.0 unless an override wrote it.
    for i in 0..LEVEL_COUNT.min(runtime_global_data::LEVEL_COUNT) {
        runtime.balance.health_bonus[i] = data.balance.health_bonus[i];
    }
    for player in 0..runtime_global_data::PLAYERTYPE_COUNT {
        for difficulty in 0..runtime_global_data::DIFFICULTY_COUNT {
            runtime.balance.solo_player_health_bonus_for_difficulty[player][difficulty] =
                data.balance.solo_player_health_bonus_for_difficulty[player][difficulty];
        }
    }
    runtime.writable.fixed_seed = data.diagnostics.fixed_seed;
    runtime.writable.shell_map_name = data.media.shell_map_name.clone();
    runtime.writable.shell_map_on = data.media.shell_map_on;
    runtime.writable.play_intro = data.media.play_intro;
    runtime.writable.play_sizzle = data.media.play_sizzle;
    runtime.writable.after_intro = data.media.after_intro;
    runtime.writable.allow_exit_out_of_movies = data.media.allow_exit_out_of_movies;
    runtime.controls.group_select_min_select_size = data.controls.group_select_min_select_size;
    runtime.controls.group_select_volume_base = data.controls.group_select_volume_base;
    runtime.controls.group_select_volume_increment = data.controls.group_select_volume_increment;
    runtime.controls.max_unit_select_sounds = data.controls.max_unit_select_sounds;
    runtime.controls.selection_flash_saturation_factor = data.controls.selection_flash_saturation_factor;
    runtime.controls.selection_flash_house_color = data.controls.selection_flash_house_color;
    runtime.controls.group_move_click_to_gather_factor = data.controls.group_move_click_to_gather_factor;
    runtime.balance.prison_bounty_multiplier = data.balance.prison_bounty_multiplier;
    runtime.balance.prison_bounty_text_color = [
        data.balance.prison_bounty_text_color.r,
        data.balance.prison_bounty_text_color.g,
        data.balance.prison_bounty_text_color.b,
    ];
    runtime.balance.prison_bounty_text_alpha = data.balance.prison_bounty_text_alpha;
    runtime.balance.special_power_view_object_name = data.balance.special_power_view_object_name.clone();
    runtime.balance.standard_public_bones = data.balance.standard_public_bones.clone();
    runtime.diagnostics.show_metrics = data.diagnostics.show_metrics;
    runtime.balance.default_starting_cash = data.balance.default_starting_cash as i32;
    runtime.hud.shroud_color = [
        data.hud.shroud_color.r,
        data.hud.shroud_color.g,
        data.hud.shroud_color.b,
    ];
    runtime.hud.clear_alpha = data.hud.clear_alpha;
    runtime.hud.fog_alpha = data.hud.fog_alpha;
    runtime.hud.shroud_alpha = data.hud.shroud_alpha;
    runtime.hud.hot_key_text_color = [
        data.hot_key_text_color.r,
        data.hot_key_text_color.g,
        data.hot_key_text_color.b,
        f32::from(data.hot_key_text_alpha) / 255.0,
    ];
    runtime.hud.power_bar_base = data.hud.power_bar_base;
    runtime.hud.power_bar_intervals = data.hud.power_bar_intervals;
    runtime.hud.power_bar_yellow_range = data.hud.power_bar_yellow_range;
    runtime.display.display_gamma = data.display.display_gamma;
    runtime.balance.unlook_persist_duration = data.balance.unlook_persist_duration;
    runtime.connections.network_fps_history_length = data.connections.network_fps_history_length;
    runtime.connections.network_latency_history_length = data.connections.network_latency_history_length;
    runtime.connections.network_run_ahead_metrics_time = data.connections.network_run_ahead_metrics_time;
    runtime.connections.network_cushion_history_length = data.connections.network_cushion_history_length;
    runtime.connections.network_run_ahead_slack = data.connections.network_run_ahead_slack;
    runtime.connections.network_keep_alive_delay = data.connections.network_keep_alive_delay;
    runtime.connections.network_disconnect_time = data.connections.network_disconnect_time;
    runtime.connections.network_player_timeout_time = data.connections.network_player_timeout_time;
    runtime.connections.network_disconnect_screen_notify_time = data.connections.network_disconnect_screen_notify_time;
    runtime.developer.play_stats = data.developer.play_stats;

    runtime.lighting.time_of_day = data.lighting.time_of_day;
    runtime.lighting.weather = match data.lighting.weather {
        Weather::Normal => 0,
        Weather::Snowy => 1,
    };

    for time_index in 0..TIME_OF_DAY_COUNT.min(runtime_global_data::TIME_OF_DAY_COUNT) {
        for light_index in 0..MAX_GLOBAL_LIGHTS {
            let src = &data.lighting.terrain_lighting[time_index][light_index];
            runtime.lighting.terrain_lighting[time_index][light_index] =
                runtime_global_data::TerrainLighting {
                    ambient: [src.ambient.r, src.ambient.g, src.ambient.b],
                    diffuse: [src.diffuse.r, src.diffuse.g, src.diffuse.b],
                    light_pos: [src.light_pos.x, src.light_pos.y, src.light_pos.z],
                };
            let src_obj = &data.lighting.terrain_objects_lighting[time_index][light_index];
            runtime.lighting.terrain_objects_lighting[time_index][light_index] =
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
        runtime.lighting.terrain_ambient[i] = [
            data.lighting.terrain_ambient[i].r,
            data.lighting.terrain_ambient[i].g,
            data.lighting.terrain_ambient[i].b,
        ];
        runtime.lighting.terrain_diffuse[i] = [
            data.lighting.terrain_diffuse[i].r,
            data.lighting.terrain_diffuse[i].g,
            data.lighting.terrain_diffuse[i].b,
        ];
        runtime.lighting.terrain_light_pos[i] = [
            data.lighting.terrain_light_pos[i].x,
            data.lighting.terrain_light_pos[i].y,
            data.lighting.terrain_light_pos[i].z,
        ];
    }

    for i in 0..TIME_OF_DAY_COUNT.min(runtime_global_data::TIME_OF_DAY_COUNT) {
        runtime.lighting.infantry_light_scale[i] = data.lighting.infantry_light_scale[i];
    }
    runtime.lighting.script_override_infantry_light_scale = data.lighting.script_override_infantry_light_scale;
    runtime.lighting.num_global_lights = data.lighting.num_global_lights;
}
