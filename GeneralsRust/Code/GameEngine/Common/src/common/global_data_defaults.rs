// Component defaults used when constructing the owning type.

impl Default for RuntimeGameDisplay {
    fn default() -> Self {
        Self {
            // C++ line 581: true
            max_shell_screens: 0,
            // Visibility and rendering limits (parity: GlobalData.cpp constructor)
            max_visible_translucent_objects: 512,
            // C++ line 742: 512
            max_visible_occluder_objects: 512,
            // C++ line 743: 512
            max_visible_occludee_objects: 512,
            // C++ line 744: 512
            max_visible_non_occluder_or_occludee_objects: 512,
            occluded_luminance_scale: 0.5,
            texture_reduction_factor: -1,
            // C++ line 609: -1
            enable_behind_building_markers: true,
            display_gamma: 1.0,
            // Graphics options
            anti_alias_box_value: 0,
            disable_render: false,
        }
    }
}

impl Default for RuntimeTerrainQuality {
    fn default() -> Self {
        Self {
            use_trees: false,
            // C++ line 578: false
            use_tree_sway: true,
            // C++ line 579: true
            use_draw_module_lod: false,
            // C++ line 580: false
            use_heat_effects: true,
            // C++ line 589: 0
            use_cloud_map: false,
            // C++ line 590: false
            use_3way_terrain_blends: 1,
            use_light_map: false,
            // C++ line 592: false
            bilinear_terrain_tex: false,
            // C++ line 593: false
            trilinear_terrain_tex: false,
            // C++ line 594: false
            multi_pass_terrain: false,
            // C++ line 595: false
            adjust_cliff_textures: false,
            // C++ line 596: false
            stretch_terrain: false,
            use_half_height_map: false,
            draw_entire_terrain: false,
            terrain_lod_target_time_ms: 0,
            // Physics and gameplay (parity: GlobalData.cpp constructor)
            terrain_height_at_edge_of_map: 0.0,
            // Roads
            max_road_segments: 0,
            max_road_vertex: 0,
            max_road_index: 0,
            max_road_types: 0,
        }
    }
}

impl Default for PlayerControls {
    fn default() -> Self {
        Self {
            // C++ line 600: 0

            // Camera and mouse settings (parity: GlobalData.cpp constructor)
            use_alternate_mouse: false,
            client_retaliation_mode_enabled: true,
            // C++ line 1060: true
            double_click_attack_move: false,
            right_mouse_always_scrolls: false,
            // C++ line 905: 30

            // Timing
            double_click_time_ms: 250,
            // Selection and audio (parity: GlobalData.cpp constructor)
            group_select_min_select_size: 5,
            // C++ line 840: 5
            group_select_volume_base: 0.5,
            // C++ line 841: 0.5
            group_select_volume_increment: 0.02,
            max_unit_select_sounds: 8,
            selection_flash_saturation_factor: 0.5,
            // C++ line 845: 0.5
            selection_flash_house_color: false,
            // C++ line 846: false
            group_move_click_to_gather_factor: 1.0,
        }
    }
}

impl Default for WaterOptions {
    fn default() -> Self {
        Self {
            // Water and sky settings (parity: GlobalData.cpp constructor)
            use_water_plane: false,
            // C++ line 605: false
            water_position_x: 0.0,
            water_position_y: 0.0,
            water_position_z: 0.0,
            water_extent_x: 0.0,
            // C++ line 624: 0.0
            water_extent_y: 0.0,
            // C++ line 625: 0.0
            water_type: 0,
            show_soft_water_edge: true,
            feather_water: 0,
            // C++ line 657: 4.5

            // Vertex water settings (parity: GlobalData.cpp constructor)
            vertex_water_available_maps: Default::default(),
            vertex_water_height_clamp_low: [0.0; MAX_WATER_GRID_SETTINGS],
            vertex_water_height_clamp_hi: [0.0; MAX_WATER_GRID_SETTINGS],
            // C++ line 638: 0.0
            vertex_water_angle: [0.0; MAX_WATER_GRID_SETTINGS],
            vertex_water_x_position: [0.0; MAX_WATER_GRID_SETTINGS],
            vertex_water_y_position: [0.0; MAX_WATER_GRID_SETTINGS],
            vertex_water_z_position: [0.0; MAX_WATER_GRID_SETTINGS],
            vertex_water_x_grid_cells: [0; MAX_WATER_GRID_SETTINGS],
            // C++ line 643: 0
            vertex_water_y_grid_cells: [0; MAX_WATER_GRID_SETTINGS],
            // C++ line 644: 0
            vertex_water_grid_size: [0.0; MAX_WATER_GRID_SETTINGS],
            // C++ line 645: 0.0
            vertex_water_attenuation_a: [0.0; MAX_WATER_GRID_SETTINGS],
            // C++ line 646: 0.0
            vertex_water_attenuation_b: [0.0; MAX_WATER_GRID_SETTINGS],
            vertex_water_attenuation_c: [0.0; MAX_WATER_GRID_SETTINGS],
            vertex_water_attenuation_range: [0.0; MAX_WATER_GRID_SETTINGS],
        }
    }
}

impl Default for RuntimeSkyOptions {
    fn default() -> Self {
        Self {
            // C++ line 604: false
            use_cloud_plane: false,
            downwind_angle: -0.785,
            // C++ line 606: -0.785 (northeast)
            sky_box_position_z: 0.0,
            draw_sky_box: false,
            sky_box_scale: 4.5,
        }
    }
}

impl Default for CameraOptions {
    fn default() -> Self {
        Self {
            camera_pitch: 0.0,
            camera_yaw: 0.0,
            camera_height: 0.0,
            // C++ line 801: 0.0
            max_camera_height: 300.0,
            min_camera_height: 100.0,
            // C++ line 802: 100.0
            horizontal_scroll_speed_factor: 1.0,
            vertical_scroll_speed_factor: 1.0,
            scroll_amount_cutoff: 10.0,
            // C++ line 956: 10.0
            camera_adjust_speed: 0.1,
            // C++ line 957: 0.1
            enforce_max_camera_height: true,
            keyboard_scroll_factor: 0.5,
            // C++ line 955: 0.5
            keyboard_default_scroll_factor: 0.5,
            // C++ line 955: 0.5
            keyboard_camera_rotate_speed: 0.1,
            // C++ line 574: -1
            camera_audible_radius: 500.0,
            // C++ line 848: 500.0
            // C++ ctor is FALSE then OptionPreferences (missing key → TRUE) copies
            // at init (GlobalData.cpp:1210-1211). Live never applies Options.ini,
            // so default to the player-visible retail boot state.
            save_camera_in_replay: true,
            use_camera_in_replay: true,
        }
    }
}

impl Default for CollisionOptions {
    fn default() -> Self {
        Self {
            unit_damaged_thresh: 0.5,
            unit_really_damaged_thresh: 0.1,
            // C++ line 807: 0.1
            ground_stiffness: 0.5,
            // C++ line 808: 0.5
            structure_stiffness: 0.5,
            // C++ line 809: 0.5
            gravity: -1.0,
            // C++ line 812: LOGICFRAMES_PER_SECOND * 3 = 90
            partition_cell_size: 0.0,
            historic_damage_limit: 0,
        }
    }
}

impl Default for RuntimeUnitMarkers {
    fn default() -> Self {
        Self {
            // Map and rendering settings (parity: GeneralsMD/Source/Common/GlobalData.cpp constructor)
            move_hint_name: String::new(),
            stealth_friendly_opacity: 0.5,
            default_occlusion_delay: 90,
            // C++ line 679: 0.0

            // Ammo and container pips (parity: GlobalData.cpp constructor)
            ammo_pip_world_offset: [0.0, 0.0, 0.0],
            // C++ line 682: zero()
            container_pip_world_offset: [0.0, 0.0, 0.0],
            // C++ line 683: zero()
            ammo_pip_screen_offset: [0.0, 0.0],
            container_pip_screen_offset: [0.0, 0.0],
            ammo_pip_scale_factor: 1.0,
            container_pip_scale_factor: 1.0,
            // C++ line 670: 300000

            // Animations
            level_gain_animation_name: String::new(),
            level_gain_animation_display_time_seconds: 0.0,
            level_gain_animation_z_rise_per_second: 0.0,
            get_healed_animation_name: String::new(),
            get_healed_animation_display_time_seconds: 0.0,
            get_healed_animation_z_rise_per_second: 0.0,
            // C++ line 674: false
            hide_garrison_flags: false,
        }
    }
}

impl Default for TrackOptions {
    fn default() -> Self {
        Self {
            // Terrain tracks (parity: GlobalData.cpp constructor)
            max_terrain_tracks: 0,
            max_tank_track_edges: 100,
            // C++ line 668: 100
            max_tank_track_opaque_edges: 25,
            max_tank_track_fade_delay: 300000,
            make_track_marks: false,
        }
    }
}

impl Default for RuntimeLightingOptions {
    fn default() -> Self {
        Self {
            // Lighting (parity: GlobalData.cpp constructor)
            terrain_lighting: [[TerrainLighting::default(); MAX_GLOBAL_LIGHTS]; TIME_OF_DAY_COUNT],
            terrain_objects_lighting: [[TerrainLighting::default(); MAX_GLOBAL_LIGHTS];
                TIME_OF_DAY_COUNT],
            terrain_ambient: [[0.0, 0.0, 0.0]; MAX_GLOBAL_LIGHTS],
            terrain_diffuse: [[0.0, 0.0, 0.0]; MAX_GLOBAL_LIGHTS],
            terrain_light_pos: [[0.0, 0.0, -1.0]; MAX_GLOBAL_LIGHTS],
            infantry_light_scale: [1.5; TIME_OF_DAY_COUNT],
            // C++ line 723: 1.5
            script_override_infantry_light_scale: -1.0,
            num_global_lights: 3,
            // Time and weather (parity: GlobalData.cpp constructor)
            time_of_day: TimeOfDay::Afternoon,
            weather: 0,
            force_models_to_follow_time_of_day: true,
            // C++ line 676: true
            force_models_to_follow_weather: true,
        }
    }
}

impl Default for SoundPreferences {
    fn default() -> Self {
        Self {
            // 3D audio settings
            sounds_3d_on: true,
            // Volume settings (parity: GlobalData.cpp constructor)
            music_volume_factor: 0.5,
            // C++ line 950: 0.5
            sfx_volume_factor: 0.5,
            // C++ line 951: 0.5
            voice_volume_factor: 0.5,
            // C++ line 952: 0.5
            sound_3d_pref: false,
        }
    }
}

impl Default for RuntimeMediaOptions {
    fn default() -> Self {
        Self {
            // C++ line 889: true
            load_screen_render: false,
            // Movies
            is_breakable_movie: false,
            break_the_movie: false,
            allow_exit_out_of_movies: false,
            // TiVO fast mode
            tivo_fast_mode: false,
        }
    }
}

impl Default for ParticleOptions {
    fn default() -> Self {
        Self {
            // Particles
            particle_scale: 1.0,
            max_particle_count: 0,
            max_field_particle_count: 30,
            // Auto fire/smoke particles
            auto_fire_particle_small_prefix: String::new(),
            auto_fire_particle_small_system: String::new(),
            auto_fire_particle_small_max: 0,
            auto_fire_particle_medium_prefix: String::new(),
            auto_fire_particle_medium_system: String::new(),
            auto_fire_particle_medium_max: 0,
            auto_fire_particle_large_prefix: String::new(),
            auto_fire_particle_large_system: String::new(),
            auto_fire_particle_large_max: 0,
            auto_smoke_particle_small_prefix: String::new(),
            auto_smoke_particle_small_system: String::new(),
            auto_smoke_particle_small_max: 0,
            auto_smoke_particle_medium_prefix: String::new(),
            auto_smoke_particle_medium_system: String::new(),
            auto_smoke_particle_medium_max: 0,
            auto_smoke_particle_large_prefix: String::new(),
            auto_smoke_particle_large_system: String::new(),
            auto_smoke_particle_large_max: 0,
            auto_aflame_particle_prefix: String::new(),
            auto_aflame_particle_system: String::new(),
            auto_aflame_particle_max: 0,
        }
    }
}

impl Default for ConnectionOptions {
    fn default() -> Self {
        Self {
            // Network settings (parity: GlobalData.cpp constructor)
            default_ip: 0,
            firewall_behavior: 0,
            firewall_send_delay: false,
            firewall_port_override: 0,
            firewall_port_allocation_delta: 0,
            network_fps_history_length: 30,
            // C++ line 910: 30
            network_latency_history_length: 200,
            // C++ line 911: 200
            network_cushion_history_length: 10,
            // C++ line 913: 10
            network_run_ahead_metrics_time: 500,
            // C++ line 912: 500
            network_keep_alive_delay: 20,
            // C++ line 915: 20
            network_run_ahead_slack: 10,
            network_disconnect_time: 5000,
            // C++ line 916: 5000
            network_player_timeout_time: 60000,
            network_disconnect_screen_notify_time: 15000,
        }
    }
}

impl Default for ProductionOptions {
    fn default() -> Self {
        Self {
            // C++ line 918: 15000

            // Economy and building (parity: GlobalData.cpp constructor)
            base_value_per_supply_box: 100,
            // C++ line 733: 100
            build_speed: 0.0,
            min_dist_from_edge_of_map_for_build: 0.0,
            supply_build_border: 0.0,
            allowed_height_variation_for_building: 0.0,
            min_low_energy_production_speed: 0.0,
            max_low_energy_production_speed: 0.0,
            low_energy_penalty_modifier: 0.0,
            multiple_factory: 0.0,
            refund_percent: 0.0,
            // C++ line 830: 0.0
            command_center_heal_range: 0.0,
            command_center_heal_amount: 0.0,
            max_line_build_objects: 0,
            max_tunnel_capacity: 0,
            default_structure_rubble_height: 1.0,
            // C++ line 858: 150.0

            // Base regeneration (parity: GlobalData.cpp constructor)
            sell_percentage: 1.0,
            // C++ line 860: 1.0
            base_regen_health_percent_per_second: 0.0,
            base_regen_delay: 0,
        }
    }
}

impl Default for RuntimeGameplayTuning {
    fn default() -> Self {
        Self {
            // C++ line 677: true

            // Player bonuses
            solo_player_health_bonus_for_difficulty: [[1.0; DIFFICULTY_COUNT]; PLAYERTYPE_COUNT],
            // Veterancy and health
            health_bonus: [1.0; LEVEL_COUNT],
            special_power_view_object_name: String::new(),
            standard_public_bones: Vec::new(),
            standard_minefield_density: 0.01,
            // C++ line 837: 0.01
            standard_minefield_distance: 40.0,
            default_starting_cash: 10000,
            unlook_persist_duration: 30,
            prison_bounty_multiplier: 1.0,
            prison_bounty_text_color: [1.0, 1.0, 1.0],
            prison_bounty_text_alpha: 255,
            // Movement penalties
            movement_penalty_damage_state: 1,
        }
    }
}

impl Default for RuntimeInterfaceColors {
    fn default() -> Self {
        Self {
            // Power bar (parity: GlobalData.cpp constructor)
            power_bar_base: 7,
            // C++ line 879: 7
            power_bar_intervals: 3.0,
            // C++ line 880: 3
            power_bar_yellow_range: 5,
            // Shroud and fog
            // GlobalData.cpp:874 initializes the multiplicative shroud tint to
            // RGB 0x00FFFFFF.  Black here would make every projected level
            // multiply to black before GameData.ini has been applied.
            shroud_color: [1.0, 1.0, 1.0],
            clear_alpha: 255,
            fog_alpha: 127,
            shroud_alpha: 0,
            // Colors
            hot_key_text_color: [1.0, 1.0, 0.0, 1.0],
        }
    }
}

impl Default for CameraShakeOptions {
    fn default() -> Self {
        Self {
            // Camera shake (parity: GlobalData.cpp constructor)
            shake_subtle_intensity: 0.5,
            shake_normal_intensity: 1.0,
            shake_strong_intensity: 2.5,
            shake_severe_intensity: 5.0,
            // C++ line 854: 5.0
            shake_cine_extreme_intensity: 8.0,
            // C++ line 855: 8.0
            shake_cine_insane_intensity: 12.0,
            // C++ line 856: 12.0
            max_shake_intensity: 10.0,
            // C++ line 857: 10.0
            max_shake_range: 150.0,
        }
    }
}

impl Default for RuntimeGamePaths {
    fn default() -> Self {
        Self {
            // Special settings (parity: GlobalData.cpp constructor)
            pending_file: String::new(),
            // CRC values
            ini_crc: 0,
            exe_crc: 0,
            // User data directory
            user_data_dir: String::new(),
        }
    }
}

impl Default for RuntimeDiagnosticsOptions {
    fn default() -> Self {
        Self {
            // C++ line 838: 40.0
            show_metrics: false,
            debug_show_graphical_framerate: false,
        }
    }
}

impl Default for RuntimeDevelopmentOptions {
    fn default() -> Self {
        Self {
            play_stats: -1,
            language_filter_pref: true,
        }
    }
}
