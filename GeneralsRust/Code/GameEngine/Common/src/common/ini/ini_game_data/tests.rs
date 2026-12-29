use super::*;

#[test]
fn game_data_colors_preserve_order_and_optional_alpha() {
    let mut data = GlobalData::new();
    let mut ini = INI::new();
    ini.with_inline_source(
        "GameData\n HotKeyTextColor = R:64 G:128 B:255 A:32\n PrisonBountyTextColor = R:1 G:2 B:3\nEnd\n",
        |ini| {
            ini.read_line()?;
            parse_game_data_block(ini, &mut data)
        },
    )
    .unwrap();
    assert_eq!(data.hot_key_text_alpha, 32);
    assert_eq!(data.balance.prison_bounty_text_alpha, 255);
    let mut alpha_ini = INI::new();
    alpha_ini
        .with_inline_source(
            "GameData\n PrisonBountyTextColor = R:1 G:2 B:3 A:77\nEnd\n",
            |ini| {
                ini.read_line()?;
                parse_game_data_block(ini, &mut data)
            },
        )
        .unwrap();
    assert_eq!(data.balance.prison_bounty_text_alpha, 77);
    let mut alpha_runtime = runtime_global_data::GlobalData::default();
    apply_to_runtime_global_data(&data, &mut alpha_runtime);
    assert_eq!(alpha_runtime.balance.prison_bounty_text_alpha, 77);
    assert_eq!(
        data.hot_key_text_color,
        RGBColor::new(64.0 / 255.0, 128.0 / 255.0, 1.0)
    );
    let mut runtime = runtime_global_data::GlobalData::default();
    apply_to_runtime_global_data(&data, &mut runtime);
    assert_eq!(runtime.hud.hot_key_text_color[3], 32.0 / 255.0);
    assert!(parse_color_int(&["G:1", "R:2", "B:3"]).is_err());
    assert!(parse_color_int(&["R:1", "G:2", "B:3", "A:256"]).is_err());
    assert!(parse_color_int(&["R:1", "G:2", "B:3", "X:4"]).is_err());
    assert_eq!(
        parse_color_int(&["R", "1", "G:", "2", "B:3", "a:4"])
            .unwrap()
            .1,
        4
    );
}

#[test]
fn default_starting_cash_uses_unsigned_scan_without_defaulting_failures() {
    let mut data = GlobalData::new();
    let mut ini = INI::new();
    ini.with_inline_source("GameData\n DefaultStartingCash = -1tail\nEnd\n", |ini| {
        ini.read_line()?;
        parse_game_data_block(ini, &mut data)
    })
    .expect("C++ %u accepts the in-range signed decimal prefix");
    assert_eq!(data.balance.default_starting_cash, u32::MAX);

    data.balance.default_starting_cash = 77;
    let result = ini.with_inline_source(
        "GameData\n DefaultStartingCash = 4294967296\nEnd\n",
        |ini| {
            ini.read_line()?;
            parse_game_data_block(ini, &mut data)
        },
    );
    assert!(result.is_err(), "out-of-range input remains a parse error");
    assert_eq!(data.balance.default_starting_cash, 77);
}

#[test]
fn sell_percentage_rules_follow_order_default_and_common_percent_syntax() {
    let base = SellPercentageRules::default();
    assert_eq!(base.percentage, 1.0);
    let ordered = base
        .overlay_ini_text("GameData\n SellPercentage = 25%\n SellPercentage = 40%\nEnd\n")
        .unwrap()
        .overlay_ini_text("GameData\n SellPercentage = 75%\nEnd\n")
        .unwrap();
    assert_eq!(ordered.percentage, 0.75);
    assert!(
        base.overlay_ini_text("GameData\n SellPercentage = invalid\nEnd\n")
            .is_err()
    );
}

#[test]
fn test_global_data_creation() {
    let global_data = GlobalData::new();
    assert_eq!(global_data.x_resolution, 1024);
    assert_eq!(global_data.display.y_resolution, 768);
    assert_eq!(global_data.frames_per_second_limit, 30);
    assert!(global_data.use_trees);
    assert!(global_data.media.audio_on);
    assert!(global_data.media.play_intro);
    assert!(global_data.media.play_sizzle);
    assert!(!global_data.media.after_intro);
    assert!(!global_data.media.allow_exit_out_of_movies);
}

#[test]
fn global_data_constructor_matches_cpp_gameplay_feedback_defaults() {
    let data = GlobalData::new();

    assert_eq!(data.media.shell_map_name, "Maps\\ShellMap1\\ShellMap1.map");
    assert!(data.media.shell_map_on);
    assert_eq!(data.audio.music_volume_factor, 0.5);
    assert_eq!(data.audio.sfx_volume_factor, 0.5);
    assert_eq!(data.audio.voice_volume_factor, 0.5);
    assert!(!data.audio.sound_3d_pref);
    assert_eq!(data.net_min_players, 1);
    assert_eq!(data.economy.base_value_per_supply_box, 100);
    assert_eq!(data.economy.build_speed, 0.0);
    assert_eq!(data.economy.max_line_build_objects, 0);
    assert_eq!(data.economy.max_tunnel_capacity, 0);
    assert!(!data.files.build_map_cache);
    assert_eq!(data.max_particle_count, 0);
    assert_eq!(data.particles.max_field_particle_count, 30);
    assert_eq!(data.balance.health_bonus, [1.0; LEVEL_COUNT]);
    assert_eq!(data.economy.default_structure_rubble_height, 1.0);

    assert_eq!(data.controls.group_select_min_select_size, 5);
    assert_eq!(data.controls.group_select_volume_base, 0.5);
    assert_eq!(data.controls.group_select_volume_increment, 0.02);
    assert_eq!(data.controls.max_unit_select_sounds, 8);
    assert_eq!(data.controls.selection_flash_saturation_factor, 0.5);
    assert_eq!(data.camera.camera_audible_radius, 500.0);
    assert_eq!(data.controls.group_move_click_to_gather_factor, 1.0);
    assert!(data.developer.language_filter_pref);

    assert_eq!(data.shake.shake_subtle_intensity, 0.5);
    assert_eq!(data.shake.shake_normal_intensity, 1.0);
    assert_eq!(data.shake.shake_strong_intensity, 2.5);
    assert_eq!(data.shake.shake_severe_intensity, 5.0);
    assert_eq!(data.shake.shake_cine_extreme_intensity, 8.0);
    assert_eq!(data.shake.shake_cine_insane_intensity, 12.0);
    assert_eq!(data.shake.max_shake_intensity, 10.0);
    assert_eq!(data.shake.max_shake_range, 150.0);
    assert_eq!(data.economy.sell_percentage, 1.0);

    assert_eq!(data.hot_key_text_color, RGBColor::new(1.0, 1.0, 0.0));
    assert_eq!(data.hud.power_bar_base, 7);
    assert_eq!(data.hud.power_bar_intervals, 3.0);
    assert_eq!(data.hud.power_bar_yellow_range, 5);
    assert_eq!(data.balance.unlook_persist_duration, 30);
    assert_eq!(data.hud.shroud_color, RGBColor::white());

    assert_eq!(data.connections.network_fps_history_length, 30);
    assert_eq!(data.connections.network_latency_history_length, 200);
    assert_eq!(data.connections.network_cushion_history_length, 10);
    assert_eq!(data.connections.network_run_ahead_metrics_time, 500);
    assert_eq!(data.connections.network_keep_alive_delay, 20);
    assert_eq!(data.connections.network_disconnect_time, 5000);
    assert_eq!(data.connections.network_player_timeout_time, 60000);
    assert_eq!(data.connections.network_disconnect_screen_notify_time, 15000);
    assert!(!data.diagnostics.show_team_dot);
}

#[test]
fn test_apply_game_data_copies_startup_movie_runtime_flags() {
    let mut data = GlobalData::new();
    data.media.play_intro = false;
    data.media.play_sizzle = true;
    data.media.after_intro = true;
    data.media.allow_exit_out_of_movies = true;
    data.media.shell_map_name = "ShellMap".to_string();
    data.media.shell_map_on = false;

    let mut runtime = runtime_global_data::GlobalData::default();
    apply_to_runtime_global_data(&data, &mut runtime);

    assert!(!runtime.writable.play_intro);
    assert!(runtime.writable.play_sizzle);
    assert!(runtime.writable.after_intro);
    assert!(runtime.writable.allow_exit_out_of_movies);
    assert_eq!(runtime.writable.shell_map_name, "ShellMap");
    assert!(!runtime.writable.shell_map_on);
}

#[test]
fn alternate_mouse_options_overlay_matches_cpp_yes_only_semantics() {
    assert_eq!(alternate_mouse_preference_value(None), None);
    assert_eq!(alternate_mouse_preference_value(Some("yes")), Some(true));
    assert_eq!(alternate_mouse_preference_value(Some("YES")), Some(true));
    assert_eq!(alternate_mouse_preference_value(Some("true")), Some(false));
    assert_eq!(alternate_mouse_preference_value(Some("no")), Some(false));

    let mut data = GlobalData::new();
    data.controls.use_alternate_mouse = true;
    apply_alternate_mouse_preference(&mut data, None);
    assert!(data.controls.use_alternate_mouse);

    apply_alternate_mouse_preference(&mut data, Some(false));
    assert!(!data.controls.use_alternate_mouse);
}

#[test]
fn apply_game_data_copies_alternate_mouse_to_runtime_global_data() {
    let mut data = GlobalData::new();
    data.controls.use_alternate_mouse = true;

    let mut runtime = runtime_global_data::GlobalData::default();
    apply_to_runtime_global_data(&data, &mut runtime);

    assert!(runtime.controls.use_alternate_mouse);
}

#[test]
fn scroll_factor_missing_key_uses_default_not_gamedata_speed() {
    let pref = UserPreferences::new();
    assert!((scroll_factor_from_preferences(&pref, 0.5) - 0.5).abs() < f32::EPSILON);
    let mut pref = UserPreferences::new();
    pref.set_int("ScrollFactor", 25);
    assert!((scroll_factor_from_preferences(&pref, 0.5) - 0.25).abs() < f32::EPSILON);
    pref.set_int("ScrollFactor", 200);
    assert!((scroll_factor_from_preferences(&pref, 0.5) - 1.0).abs() < f32::EPSILON);

    pref.set_string("ScrollFactor", "25suffix".into());
    assert!((scroll_factor_from_preferences(&pref, 0.5) - 0.25).abs() < f32::EPSILON);
    pref.set_string("ScrollFactor", "  +12.5".into());
    assert!((scroll_factor_from_preferences(&pref, 0.5) - 0.12).abs() < f32::EPSILON);
    pref.set_string("ScrollFactor", "-25tail".into());
    assert_eq!(scroll_factor_from_preferences(&pref, 0.5), 0.0);
    pref.set_string("ScrollFactor", "not-an-int".into());
    assert_eq!(scroll_factor_from_preferences(&pref, 0.5), 0.0);
}

#[test]
fn display_gamma_slider_maps_like_cpp_and_leaves_50_alone() {
    assert_eq!(display_gamma_from_slider(50), None);
    assert_eq!(display_gamma_from_slider(0), Some(0.6));
    assert_eq!(display_gamma_from_slider(100), Some(2.0));
    let darker = display_gamma_from_slider(25).unwrap();
    assert!((darker - 0.8).abs() < 0.001);
}

#[test]
fn option_overlay_applies_scroll_retaliation_double_click_gamma() {
    let mut pref = UserPreferences::new();
    pref.set_int("ScrollFactor", 30);
    pref.set_string("Retaliation", "no".to_string());
    pref.set_string("UseDoubleClickAttackMove", "yes".to_string());
    pref.set_int("Gamma", 100);

    let mut data = GlobalData::new();
    data.camera.keyboard_scroll_factor = 2.0;
    data.camera.keyboard_default_scroll_factor = 0.5;
    data.controls.client_retaliation_mode_enabled = true;
    data.controls.double_click_attack_move = false;
    data.display.display_gamma = 1.0;
    apply_option_preferences_overlay(&mut data, &pref);

    assert!((data.camera.keyboard_scroll_factor - 0.3).abs() < f32::EPSILON);
    assert!(!data.controls.client_retaliation_mode_enabled);
    assert!(data.controls.double_click_attack_move);
    assert!((data.display.display_gamma - 2.0).abs() < 0.001);
}

#[test]
fn apply_game_data_copies_boot_option_prefs_to_runtime() {
    let mut data = GlobalData::new();
    data.controls.client_retaliation_mode_enabled = false;
    data.controls.double_click_attack_move = true;
    data.display.display_gamma = 1.6;
    data.camera.keyboard_scroll_factor = 0.3;

    let mut runtime = runtime_global_data::GlobalData::default();
    apply_to_runtime_global_data(&data, &mut runtime);

    assert!(!runtime.controls.client_retaliation_mode_enabled);
    assert!(runtime.controls.double_click_attack_move);
    assert!((runtime.display.display_gamma - 1.6).abs() < f32::EPSILON);
    assert!((runtime.camera.keyboard_scroll_factor - 0.3).abs() < f32::EPSILON);
}

#[test]
fn test_time_of_day() {
    let mut global_data = GlobalData::new();
    assert_eq!(global_data.lighting.time_of_day, TimeOfDay::Afternoon);

    assert!(global_data.set_time_of_day(TimeOfDay::Night));
    assert_eq!(global_data.lighting.time_of_day, TimeOfDay::Night);
}

#[test]
fn test_coordinates() {
    let coord3d = Coord3D::new(10.0, 20.0, 30.0);
    assert_eq!(coord3d.x, 10.0);
    assert_eq!(coord3d.y, 20.0);
    assert_eq!(coord3d.z, 30.0);

    let coord2d = Coord2D::new(100.0, 200.0);
    assert_eq!(coord2d.x, 100.0);
    assert_eq!(coord2d.y, 200.0);
}

#[test]
fn test_rgb_color() {
    let red = RGBColor::new(1.0, 0.0, 0.0);
    assert_eq!(red.r, 1.0);
    assert_eq!(red.g, 0.0);
    assert_eq!(red.b, 0.0);

    let white = RGBColor::white();
    assert_eq!(white.r, 1.0);
    assert_eq!(white.g, 1.0);
    assert_eq!(white.b, 1.0);
}

#[test]
fn test_terrain_lighting() {
    let data = GlobalData::new();
    let black = RGBColor::black();
    let down = |point: Coord3D| assert_eq!([point.x, point.y, point.z], [0.0, 0.0, -1.0]);
    for row in data
        .lighting.terrain_lighting
        .iter()
        .chain(&data.lighting.terrain_objects_lighting)
        .flatten()
    {
        assert_eq!(row.ambient, black);
        assert_eq!(row.diffuse, black);
        down(row.light_pos);
    }
    assert_eq!(data.lighting.terrain_ambient, [black; 3]);
    assert_eq!(data.lighting.terrain_diffuse, [black; 3]);
    data.lighting.terrain_light_pos.into_iter().for_each(down);
    assert_eq!(&data.lighting.infantry_light_scale[TIME_OF_DAY_FIRST..], &[1.5; 4]);
    assert_eq!(data.lighting.script_override_infantry_light_scale, -1.0);
    assert_eq!(data.lighting.num_global_lights, 3);

    let rules = LightingContentRules::from_global_data(&data)
        .overlay_ini_text("GameData\n NumberGlobalLights = 2\n End\n")
        .unwrap();
    assert_eq!(rules.num_global_lights, 2);
    assert_eq!(rules.terrain[TimeOfDay::Afternoon as usize][2].diffuse, black);
}

#[test]
fn test_ai_debug_options() {
    let mut debug = AIDebugOptions::new();
    assert_eq!(debug.value, 0);

    debug.set_flag(1, true);
    assert!(debug.has_flag(1));
    assert!(!debug.has_flag(2));

    debug.set_flag(1, false);
    assert!(!debug.has_flag(1));
}

#[test]
fn test_global_instance() {
    init_global_data();
    let handle = ensure_global_data();

    {
        let mut global_data = handle.write();
        global_data.x_resolution = 1920;
    }

    let global_data = handle.read();
    assert_eq!(global_data.x_resolution, 1920);
}

#[test]
fn test_enumerations() {
    assert_eq!(TimeOfDay::default(), TimeOfDay::Afternoon);
    assert_eq!(Weather::default(), Weather::Normal);

    let tod = TimeOfDay::Morning;
    let weather = Weather::Snowy;
    assert_ne!(tod, TimeOfDay::default());
    assert_ne!(weather, Weather::default());
}
