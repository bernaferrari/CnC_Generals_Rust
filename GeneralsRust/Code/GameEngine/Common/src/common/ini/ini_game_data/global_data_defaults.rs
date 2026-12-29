// Component defaults used when constructing the owning type.

impl Default for GameDisplay {
    fn default() -> Self {
        Self {
            chipset_type: 0,
            windowed: false,
            y_resolution: 768,
            max_shell_screens: 8,
            max_visible_translucent_objects: 500,
            max_visible_occluder_objects: 200,
            max_visible_occludee_objects: 800,
            max_visible_non_occluder_or_occludee_objects: 1000,
            occluded_luminance_scale: 0.5,
            animate_windows: true,
            incremental_agp_buf: false,
            anti_alias_box_value: 0,
            disable_render: false,
            display_gamma: 1.0,
            should_update_tga_to_dds: false,
        }
    }
}

impl Default for TerrainQuality {
    fn default() -> Self {
        Self {
            use_3way_terrain_blends: 1,
            bilinear_terrain_tex: true,
            trilinear_terrain_tex: false,
            multipass_terrain: true,
            adjust_cliff_textures: true,
            stretch_terrain: false,
            use_half_height_map: false,
            draw_entire_terrain: false,
            terrain_lod: 0,
            terrain_lod_target_time_ms: 33,
            terrain_height_at_edge_of_map: 0.0,
            max_road_segments: 1000,
            max_road_vertex: 10000,
            max_road_index: 30000,
            max_road_types: 4,
        }
    }
}

impl Default for WaterOptions {
    fn default() -> Self {
        Self {
            use_water_plane: true,
            water_position_x: 0.0,
            water_position_y: 0.0,
            water_position_z: 0.0,
            water_extent_x: 100.0,
            water_extent_y: 100.0,
            water_type: 0,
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
        }
    }
}

impl Default for SkyOptions {
    fn default() -> Self {
        Self {
            use_cloud_plane: true,
            downwind_angle: 45.0,
            sky_box_position_z: 0.0,
            draw_sky_box: 1.0,
            sky_box_scale: 1.0,
        }
    }
}

impl Default for CollisionOptions {
    fn default() -> Self {
        Self {
            unit_damaged_thresh: 0.5,
            unit_really_damaged_thresh: 0.1,
            ground_stiffness: 0.8,
            structure_stiffness: 1.0,
            partition_cell_size: 100.0,
            historic_damage_limit: 8,
        }
    }
}

impl Default for UnitMarkers {
    fn default() -> Self {
        Self {
            move_hint_name: String::new(),
            stealth_friendly_opacity: 0.3,
            default_occlusion_delay: 5000,
            ammo_pip_world_offset: Coord3D::default(),
            container_pip_world_offset: Coord3D::default(),
            ammo_pip_screen_offset: Coord2D::default(),
            container_pip_screen_offset: Coord2D::default(),
            ammo_pip_scale_factor: 1.0,
            container_pip_scale_factor: 1.0,
            level_gain_animation_name: String::new(),
            level_gain_animation_display_time_in_seconds: 2.0,
            level_gain_animation_z_rise_per_second: 15.0,
            get_healed_animation_name: String::new(),
            get_healed_animation_display_time_in_seconds: 2.0,
            get_healed_animation_z_rise_per_second: 15.0,
            hide_garrison_flags: false,
        }
    }
}

impl Default for TrackOptions {
    fn default() -> Self {
        Self {
            max_terrain_tracks: 250,
            make_track_marks: true,
        }
    }
}

impl Default for MediaOptions {
    fn default() -> Self {
        Self {
            audio_on: true,
            music_on: true,
            sounds_on: true,
            speech_on: true,
            video_on: true,
            disable_camera_movement: false,
            use_fx: true,
            shell_map_name: "Maps\\ShellMap1\\ShellMap1.map".to_string(),
            shell_map_on: true,
            play_intro: true,
            play_sizzle: true,
            after_intro: false,
            allow_exit_out_of_movies: false,
            load_screen_render: true,
            load_screen_demo: false,
            tivo_fast_mode: false,
            is_breakable_movie: false,
            break_the_movie: false,
        }
    }
}

impl Default for ParticleOptions {
    fn default() -> Self {
        Self {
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
            max_field_particle_count: 30,
        }
    }
}

impl Default for GameplayTuning {
    fn default() -> Self {
        Self {
            solo_player_health_bonus_for_difficulty: [[1.0; DIFFICULTY_COUNT]; PLAYERTYPE_COUNT],
            health_bonus: [1.0; LEVEL_COUNT],
            movement_penalty_damage_state: BodyDamageType::ReallyDamaged,
            prison_bounty_multiplier: 1.0,
            prison_bounty_text_color: RGBColor::new(1.0, 1.0, 1.0),
            prison_bounty_text_alpha: 255,
            special_power_view_object_name: String::new(),
            weapon_bonus_entries: Vec::new(),
            standard_public_bones: Vec::new(),
            standard_minefield_density: 0.01,
            standard_minefield_distance: 40.0,
            default_starting_cash: 5000,
            unlook_persist_duration: 30,
            special_power_uses_delay: true,
        }
    }
}

impl Default for GamePaths {
    fn default() -> Self {
        Self {
            // Initialize all fields with sensible defaults
            map_name: String::new(),
            preload_assets: false,
            preload_everything: false,
            preload_report: false,
            build_map_cache: false,
            initial_file: String::new(),
            ini_crc: 0,
            exe_crc: 0,
            mod_big: String::new(),
            user_data_dir: String::new(),
        }
    }
}

impl Default for DiagnosticsOptions {
    fn default() -> Self {
        Self {
            dump_asset_usage: false,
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
            show_metrics: false,
            debug_show_graphical_framerate: false,
            benchmark_timer: -1,
            check_for_leaks: true,
            v_tune: false,
            debug_camera: false,
            debug_ignore_asserts: false,
            debug_ignore_stack_trace: false,
            show_collision_extents: false,
            show_audio_locations: false,
            save_stats: false,
            save_all_stats: false,
            extra_logging: false,
        }
    }
}

impl Default for DevelopmentOptions {
    fn default() -> Self {
        Self {
            using_water_track_editor: false,
            is_world_builder: false,
            language_filter_pref: true,
            play_stats: 0,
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
            use_local_motd: false,
            base_stats_dir: ".\\".to_string(),
            motd_path: "MOTD.txt".to_string(),
            latency_average: 0,
            latency_amplitude: 0,
            latency_period: 0,
            latency_noise: 0,
            packet_loss: 0,
        }
    }
}
