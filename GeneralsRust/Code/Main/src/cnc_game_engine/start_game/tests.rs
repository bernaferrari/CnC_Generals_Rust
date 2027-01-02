use glam::Vec3;

use super::super::mouse::{
    SHAKE_AXIS_PITCH, SHAKE_AXIS_ROLL, SHAKE_AXIS_YAW, SHAKE_MAX_OMEGA, SHAKE_MIN_OMEGA,
};
use super::super::{CnCGameEngine, GameLogic, ScriptCameraShaker};
use super::camera::{
    apply_scripted_camera_constraint_widen, constrain_camera_target_to_map,
    script_camera_shaker_rotations, widen_scripted_camera_constraint,
};
use super::map_bootstrap::resolve_map_activation_lighting;
use super::roster_admission::{
    HOST_SYNTHESIZED_SKIRMISH_MIN_SLOTS, admitted_human_camera_start,
    host_base_faction_from_map_side, host_synthesize_skirmish_slots,
};
#[cfg(feature = "game_client")]
use super::roster_admission::{admit_challenge_player_fields, resolve_challenge_slot_randomness};
use super::world_overlays::{
    STRUCTURE_PLACEMENT_GHOST_OPACITY, structure_placement_bib_transform,
    structure_placement_ghost_tint, structure_placement_model_transform,
};
use crate::presentation_frame::{PresentationPrimaryGlobalLight, PresentationWorldEnv};
use game_engine::common::global_data as runtime_global_data;
use game_engine::common::ini::INI;
use game_engine::common::ini::ini_game_data::ensure_global_data;

#[test]
fn replay_start_camera_uses_recorded_human_not_synthetic_observer() {
    let mut world = GameLogic::new();
    let mut config = crate::skirmish_config::golden_skirmish_config("recorded.map");
    config.slots[0].start_position = 2;
    config.slots[1].is_human = true;
    config.slots[1].start_position = 5;
    world.definitions.player_setup.initial_skirmish_admission = Some(Box::new(
        crate::skirmish_config::saved_admission::SavedSkirmishAdmission {
            config,
            source: None,
            local_slot: Some(1),
            local_slot_from_client: false,
        },
    ));
    world.apply_replay_observer_as_local_player();
    assert_ne!(world.local_player_id(), Some(1));
    assert_eq!(admitted_human_camera_start(&world), Some(5));
    let peer = GameLogic::new();
    assert_eq!(admitted_human_camera_start(&peer), None);
    assert_eq!(admitted_human_camera_start(&world), Some(5));
}

#[cfg(feature = "game_client")]
#[test]
fn challenge_random_slot_feeds_receiving_player_and_presentation() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "challenge_random_slot_feeds_receiving_player_and_presentation",
        || {
            let mut world = GameLogic::new();
            let mut settings =
                game_engine::common::ini::ini_multiplayer::MultiplayerSettings::default();
            for (day, night) in [(0x123456, 0x112233), (0x789abc, 0x445566)] {
                let entry = settings.new_multiplayer_color_definition("fixture".into());
                entry.set_color(day);
                entry.set_night_color(night);
            }
            world.definitions.player_setup.multiplayer_definitions = Some(std::sync::Arc::new(settings));
            world.add_player(crate::game_logic::Player::new(
                0,
                crate::game_logic::Team::USA,
                "Local",
                true,
            ));
            world.set_logic_random_seed(55);
            let mut oracle = game_engine::common::random_value::RandomState::default();
            oracle.seed_random(55);
            let expected_color = oracle.next_int(0, 1);
            let expected_start = oracle.next_int(0, 7);
            let mut slots =
                crate::skirmish_config::golden_skirmish_config("missing-challenge-map").slots;
            slots.truncate(1);
            slots[0].start_position = -1;
            let mut colors = [-1];
            resolve_challenge_slot_randomness(
                &mut slots,
                &mut colors,
                2,
                "missing-challenge-map",
                &world.timing.logic_random,
            )
            .unwrap();
            assert_eq!(
                (colors[0], slots[0].start_position),
                (expected_color, expected_start)
            );
            assert_eq!(world.timing.logic_random.seed_words(), oracle.seed_words());
            admit_challenge_player_fields(&mut world, 0, slots[0].start_position, colors[0])
                .unwrap();
            let (day, night) = if expected_color == 0 {
                ((0x12, 0x34, 0x56), (0x11, 0x22, 0x33))
            } else {
                ((0x78, 0x9a, 0xbc), (0x44, 0x55, 0x66))
            };
            let player = world.get_player(0).unwrap();
            assert_eq!(
                (
                    player.start_position,
                    player.color_rgb,
                    player.color_night_rgb
                ),
                (expected_start, day, night)
            );
            let frame =
                crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut world, 0)
                    .unwrap();
            assert_eq!(
                frame
                    .players
                    .iter()
                    .find(|player| player.id == 0)
                    .unwrap()
                    .color_rgb,
                day
            );
        },
    );
}

fn primary(
    ambient: [f32; 3],
    diffuse: [f32; 3],
    light_pos: [f32; 3],
    object_light_active: bool,
) -> PresentationPrimaryGlobalLight {
    PresentationPrimaryGlobalLight {
        ambient,
        diffuse,
        light_pos,
        object_light_active,
    }
}

#[test]
fn w3d_global_lighting_parser_freezes_distinct_primary_records_for_renderer() {
    // Exercise the actual `GameData` block parser, then freeze its exact
    // active-TOD index-zero values into a presentation-shaped record.
    let authored_handle = ensure_global_data();
    let previous_authored = authored_handle.read().clone();
    let (parse_result, frozen) = runtime_global_data::with_global_data_restored(|| {
        let mut ini = INI::new();
        let parse_result = ini.with_inline_source(
            r#"
GameData
  TimeOfDay = AFTERNOON
  NumberGlobalLights = 1
  TerrainObjectsLightingAfternoonAmbient = R:25 G:50 B:75
  TerrainObjectsLightingAfternoonDiffuse = R:100 G:125 B:150
  TerrainObjectsLightingAfternoonLightPos = X:1.0 Y:2.0 Z:3.0
  TerrainLightingAfternoonAmbient = R:10 G:20 B:30
  TerrainLightingAfternoonDiffuse = R:40 G:80 B:120
  TerrainLightingAfternoonLightPos = X:4.0 Y:5.0 Z:6.0
End
"#,
            |ini| ini.parse_current_file(),
        );
        let frozen =
            crate::presentation_frame::freeze_primary_game_data_lighting(&authored_handle.read());
        (parse_result, frozen)
    });
    *authored_handle.write() = previous_authored;

    parse_result.expect("inline GameData lighting must parse");
    let (object, terrain) = frozen.expect("valid authored time of day freezes lighting");
    assert_eq!(object.ambient, [25.0 / 255.0, 50.0 / 255.0, 75.0 / 255.0]);
    assert_eq!(
        object.diffuse,
        [100.0 / 255.0, 125.0 / 255.0, 150.0 / 255.0]
    );
    assert_eq!(object.light_pos, [1.0, 2.0, 3.0]);
    assert_eq!(object.render_light_pos(), [1.0, 3.0, 2.0]);
    assert!(object.object_light_active);

    assert_eq!(terrain.ambient, [10.0 / 255.0, 20.0 / 255.0, 30.0 / 255.0]);
    assert_eq!(terrain.diffuse, [40.0 / 255.0, 80.0 / 255.0, 120.0 / 255.0]);
    assert_eq!(terrain.light_pos, [4.0, 5.0, 6.0]);
    assert_eq!(terrain.render_light_pos(), [4.0, 6.0, 5.0]);

    let env = PresentationWorldEnv {
        primary_object_lighting: Some(object),
        primary_terrain_lighting: Some(terrain),
        ..Default::default()
    };
    let resolved = resolve_map_activation_lighting(Some(&env));
    assert_eq!(
        resolved
            .object
            .as_ref()
            .expect("active object light reaches Forward/Graphics")
            .sun_direction,
        Some([1.0, 3.0, 2.0])
    );
    assert_eq!(
        resolved
            .terrain
            .as_ref()
            .expect("terrain record reaches TerrainVisual")
            .sun_direction,
        Some([4.0, 6.0, 5.0])
    );
}

#[test]
fn w3d_global_lighting_renderer_resolver_preserves_map_overrides_and_zero_light_fallback() {
    let env = PresentationWorldEnv {
        primary_object_lighting: Some(primary(
            [0.10, 0.20, 0.30],
            [0.40, 0.50, 0.60],
            [1.0, 2.0, 3.0],
            true,
        )),
        primary_terrain_lighting: Some(primary(
            [0.70, 0.80, 0.90],
            [0.11, 0.12, 0.13],
            [4.0, 5.0, 6.0],
            true,
        )),
        // Explicit map fields override the matching GameData channels but
        // do not collapse the distinct authored object/terrain diffuse
        // values into a single lighting record.
        ambient_color: Some([0.91, 0.92, 0.93]),
        sun_direction: Some([-1.0, -2.0, -3.0]),
        ..Default::default()
    };
    let resolved = resolve_map_activation_lighting(Some(&env));
    let object = resolved.object.expect("object lighting");
    let terrain = resolved.terrain.expect("terrain lighting");
    assert_eq!(object.ambient_color, Some([0.91, 0.92, 0.93]));
    assert_eq!(terrain.ambient_color, Some([0.91, 0.92, 0.93]));
    assert_eq!(object.sun_direction, Some([-1.0, -2.0, -3.0]));
    assert_eq!(terrain.sun_direction, Some([-1.0, -2.0, -3.0]));
    assert_eq!(object.sun_color, Some([0.40, 0.50, 0.60]));
    assert_eq!(terrain.sun_color, Some([0.11, 0.12, 0.13]));

    let zero_object_light_env = PresentationWorldEnv {
        primary_object_lighting: Some(primary(
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
            false,
        )),
        primary_terrain_lighting: Some(primary(
            [0.2, 0.3, 0.4],
            [0.5, 0.6, 0.7],
            [7.0, 8.0, 9.0],
            false,
        )),
        ..Default::default()
    };
    let zero_light = resolve_map_activation_lighting(Some(&zero_object_light_env));
    assert!(
        zero_light.object.is_none(),
        "NumberGlobalLights=0 must preserve existing Forward/Graphics lighting"
    );
    assert_eq!(
        zero_light
            .terrain
            .expect("terrain primary remains independently authored")
            .sun_direction,
        Some([7.0, 9.0, 8.0])
    );
}

#[test]
fn initial_camera_target_near_map_edge_uses_w3d_viewport_inset() {
    let world_min = Vec3::new(0.0, 0.0, 0.0);
    let world_max = Vec3::new(3_500.0, 0.0, 3_500.0);
    let target = Vec3::new(50.0, 12.5, 3_450.0);
    let constrained = constrain_camera_target_to_map(target, world_min, world_max, 200.0, None);
    assert_eq!(constrained, Vec3::new(200.0, 12.5, 3_300.0));
    assert_eq!(
        constrain_camera_target_to_map(
            Vec3::new(477.0, 12.5, 1_714.0),
            world_min,
            world_max,
            200.0,
            None,
        ),
        Vec3::new(477.0, 12.5, 1_714.0),
    );
}

#[test]
fn structure_placement_ghost_matches_cpp_ingameui_opacity_and_illegal_tint() {
    // C++ InGameUI.cpp:77-78 placementOpacity / illegalBuildColor.
    assert!((STRUCTURE_PLACEMENT_GHOST_OPACITY - 0.45).abs() < f32::EPSILON);
    assert_eq!(structure_placement_ghost_tint(false), None);
    assert_eq!(structure_placement_ghost_tint(true), Some([1.0, 0.0, 0.0]));
}

#[test]
fn structure_placement_model_transform_matches_unit_hull_yaw() {
    let m = structure_placement_model_transform(10.0, 4.0, 20.0, 0.0);
    let p = m.transform_point3(Vec3::new(1.0, 0.0, 0.0));
    assert!((p.x - 11.0).abs() < 1e-4);
    assert!((p.y - 4.0).abs() < 1e-4);
    assert!((p.z - 20.0).abs() < 1e-4);
}

#[test]
fn structure_placement_bib_transform_maps_cpp_xy_ground_to_y_up_xz() {
    // C++ addFactionBibDrawable local (-10, -5, 0) at (100, 200) identity yaw.
    let t = structure_placement_bib_transform(100.0, 200.0, 0.0);
    let p = t.transform_point3(Vec3::new(-10.0, -5.0, 0.0));
    assert!((p.x - 90.0).abs() < 1e-4);
    assert!((p.z - 195.0).abs() < 1e-4);

    for angle in [-0.8, 1.3] {
        let bib = structure_placement_bib_transform(100., 200., angle);
        let hull = structure_placement_model_transform(100., 0., 200., angle);
        let corner = bib.transform_point3(Vec3::new(-10., -5., 0.));
        assert!(corner.abs_diff_eq(hull.transform_point3(Vec3::new(-10., 0., -5.)), 1e-5));
    }
}

#[test]
fn script_camera_shakers_rotate_not_translate() {
    let mut shaker = ScriptCameraShaker::new(Vec3::ZERO, 500., 2., 15.);
    shaker.elapsed_seconds = 0.25;
    shaker.phi = Vec3::splat(std::f32::consts::FRAC_PI_2);
    shaker.omega = Vec3::splat(SHAKE_MIN_OMEGA);
    let rotation = script_camera_shaker_rotations(&shaker, Vec3::new(0., 50., 0.));
    assert!(rotation.is_finite() && rotation.length_squared() > 0.);
}

#[test]
fn script_camera_shaker_steps_one_thirtieth_per_actual_build() {
    let (mut intensity, mut cosine, mut sine) = (4., 1., 0.);
    assert_eq!(
        crate::cnc_game_engine::camera_view_effects::step_view_impulse(
            &mut intensity,
            &mut cosine,
            &mut sine,
            false
        ),
        None
    );
    assert_eq!(intensity, 4.);
    assert_eq!(
        crate::cnc_game_engine::camera_view_effects::step_view_impulse(
            &mut intensity,
            &mut cosine,
            &mut sine,
            true
        ),
        Some(Vec3::new(4., 0., 0.))
    );
    assert_eq!(intensity, 3.);
}

#[test]
fn script_camera_pitch_writes_fx_pitch_not_orbit() {
    use crate::cnc_game_engine::camera_motion::{AxisKind, AxisMotion, MotionAdmission, step_axis};

    let mut camera = crate::presentation_frame::camera::SessionCamera::default();
    camera.camera_pitch_radians = 0.73;
    camera.camera_fx_pitch = 1.25;
    camera.camera_pitch_frame = 17;
    camera.install_pitch(2., 0., 0., 0.);
    assert_eq!(camera.camera_pitch_radians, 0.73);
    assert_eq!(camera.camera_fx_pitch, 1.25);
    assert_eq!(camera.camera_pitch_start, 1.25);
    assert_eq!(camera.camera_pitch_target, Some(2.));
    assert_eq!(camera.camera_pitch_frame, 0);
    assert_eq!(camera.camera_pitch_duration, 0.001);

    let (mut fx_pitch, mut target, mut elapsed) =
        (1., Some(CnCGameEngine::script_pitch_is_fx_pitch(2.)), 0);
    let rejected = step_axis(
        AxisMotion {
            value: &mut fx_pitch,
            target: &mut target,
            frame: &mut elapsed,
            start: 1.,
            duration_seconds: 0.,
            ease_in_seconds: 0.,
            ease_out_seconds: 0.,
        },
        AxisKind::ZoomPitch,
        MotionAdmission {
            update_views: false,
            fast_camera_only: false,
            paused: false,
            debug_frozen: false,
            disable_camera_movement: false,
        },
    );
    assert!(rejected.was_active && !rejected.changed);
    assert_eq!((fx_pitch, target, elapsed), (1., Some(2.), 0));
    let admitted = step_axis(
        AxisMotion {
            value: &mut fx_pitch,
            target: &mut target,
            frame: &mut elapsed,
            start: 1.,
            duration_seconds: 0.,
            ease_in_seconds: 0.,
            ease_out_seconds: 0.,
        },
        AxisKind::ZoomPitch,
        MotionAdmission {
            update_views: true,
            fast_camera_only: false,
            paused: false,
            debug_frozen: false,
            disable_camera_movement: false,
        },
    );
    assert!(admitted.was_active && admitted.completed && admitted.changed);
    assert_eq!((fx_pitch, target, elapsed), (2., None, 1));
}

#[test]
fn shaker_uses_cpp_intensity_and_omega_band() {
    let shaker = ScriptCameraShaker::new(Vec3::ZERO, 500.0, 2.0, 15.0);
    assert!((shaker.intensity - 15.0_f32.to_radians()).abs() < 1e-5);
    for axis in [shaker.omega.x, shaker.omega.y, shaker.omega.z] {
        assert!(
            axis >= SHAKE_MIN_OMEGA - 1e-4 && axis <= SHAKE_MAX_OMEGA + 1e-4,
            "omega {axis} must be in 12.5-15Hz"
        );
    }
    let mut shaker = shaker;
    shaker.elapsed_seconds = 0.1;
    shaker.phi = Vec3::ZERO;
    let rot = script_camera_shaker_rotations(&shaker, Vec3::new(0.0, 50.0, 0.0));
    let rot = Vec3::new(
        rot.x.clamp(-SHAKE_AXIS_PITCH, SHAKE_AXIS_PITCH),
        rot.y.clamp(-SHAKE_AXIS_YAW, SHAKE_AXIS_YAW),
        rot.z.clamp(-SHAKE_AXIS_ROLL, SHAKE_AXIS_ROLL),
    );
    assert!(rot.length_squared() > 0.0);
}

#[test]
fn shaker_uses_3d_eye_to_epicenter_distance() {
    let mut shaker = ScriptCameraShaker::new(Vec3::ZERO, 350.0, 2.0, 15.0);
    shaker.elapsed_seconds = 0.0;
    shaker.phi = Vec3::splat(std::f32::consts::FRAC_PI_2);
    shaker.omega = Vec3::splat(SHAKE_MIN_OMEGA);
    // 2D (x,z) would treat (0,400,0) as on-epicenter; C++ 3D is out of radius.
    let rot = script_camera_shaker_rotations(&shaker, Vec3::new(0.0, 400.0, 0.0));
    assert_eq!(rot, Vec3::ZERO);
    let on_epicenter = script_camera_shaker_rotations(&shaker, Vec3::ZERO);
    assert!(on_epicenter.length_squared() > 0.0);
}

#[test]
fn scripted_camera_constraint_widens_like_cpp() {
    let first = widen_scripted_camera_constraint(None, -50.0, 900.0);
    assert_eq!(first, (-50.0, -50.0, 900.0, 900.0));
    let second = widen_scripted_camera_constraint(Some(first), 10.0, -20.0);
    assert_eq!(second, (-50.0, 10.0, -20.0, 900.0));
    let (lo_x, hi_x, lo_z, hi_z) =
        apply_scripted_camera_constraint_widen(0.0, 100.0, 0.0, 100.0, Some(second));
    assert_eq!((lo_x, hi_x, lo_z, hi_z), (-50.0, 100.0, -20.0, 900.0));
    assert_eq!((-80.0_f32).clamp(lo_x, hi_x), -50.0);
    assert_eq!(900.0_f32.clamp(lo_z, hi_z), 900.0);
}

#[test]
fn scripted_zoom_pitch_yaw_pause_with_game() {
    use crate::cnc_game_engine::camera_motion::{AxisKind, AxisMotion, MotionAdmission, step_axis};

    for paused in [true, false] {
        let (mut value, mut target, mut elapsed) = (0., Some(1.), 0);
        let step = step_axis(
            AxisMotion {
                value: &mut value,
                target: &mut target,
                frame: &mut elapsed,
                start: 0.,
                duration_seconds: 1.,
                ease_in_seconds: 0.,
                ease_out_seconds: 0.,
            },
            AxisKind::ZoomPitch,
            MotionAdmission {
                update_views: true,
                fast_camera_only: false,
                paused,
                debug_frozen: false,
                disable_camera_movement: false,
            },
        );
        assert!(step.was_active);
        assert_eq!(step.changed, !paused);
        assert_eq!(elapsed, if paused { 0 } else { 1 });
        assert_eq!(value, if paused { 0. } else { 1. / 30. });
    }
}

#[test]
fn synthesized_skirmish_slots_follow_map_player_count_sides_and_difficulty() {
    // One slot per authored player start: slot 0 is the human on the
    // requested faction, the rest are Medium AIs on the map sides with
    // one free-for-all alliance team and one map start each.
    let slots = host_synthesize_skirmish_slots(&[0, 1, 2, 3], &["USA", "GLA", "China"], "China");
    assert_eq!(slots.len(), 4);
    assert_eq!(slots.iter().filter(|s| s.is_active).count(), 4);
    let (human, ais) = slots.split_first().expect("slots");
    assert!(human.is_human);
    assert_eq!(human.faction, "China");
    assert_eq!(human.team, 0);
    assert_eq!(human.start_position, 0);
    assert_eq!(human.player_name, "Player");
    assert!(human.ai_difficulty.is_none());
    for (offset, ai) in ais.iter().enumerate() {
        let slot = offset + 1;
        assert!(!ai.is_human, "slot {slot}");
        assert_eq!(ai.ai_difficulty.as_deref(), Some("Medium"), "slot {slot}");
        assert_eq!(ai.team, slot as i32, "slot {slot}");
        assert_eq!(ai.start_position, slot as i32, "slot {slot}");
    }
    assert_eq!(ais[0].faction, "USA");
    assert_eq!(ais[1].faction, "GLA");
    assert_eq!(ais[2].faction, "China");

    // Map side faction names accept both SidesList spellings and skip
    // civilians/observers entirely.
    assert_eq!(
        host_base_faction_from_map_side("FactionAmerica"),
        Some("USA")
    );
    assert_eq!(host_base_faction_from_map_side("PlyrGLA"), Some("GLA"));
    assert_eq!(
        host_base_faction_from_map_side("FactionChina"),
        Some("China")
    );
    assert_eq!(host_base_faction_from_map_side("FactionCivilian"), None);
    assert_eq!(host_base_faction_from_map_side("FactionObserver"), None);
    assert_eq!(host_base_faction_from_map_side(""), None);
}

#[test]
fn synthesized_skirmish_slots_cycle_sides_and_floor_at_two() {
    // Five starts against one map side: the remaining AI slots cycle the
    // base sides rather than repeating the single map side.
    let slots = host_synthesize_skirmish_slots(&[0, 1, 2, 3, 4], &["China"], "USA");
    assert_eq!(slots.len(), 5);
    let factions: Vec<&str> = slots[1..].iter().map(|s| s.faction.as_str()).collect();
    assert_eq!(factions, vec!["China", "USA", "GLA", "China"]);

    // Unknown map shape keeps the golden two-slot floor (human plus one
    // AI) instead of a zero-opponent match.
    let degenerate = host_synthesize_skirmish_slots(&[], &[], "Random");
    assert_eq!(degenerate.len(), HOST_SYNTHESIZED_SKIRMISH_MIN_SLOTS);
    assert_eq!(degenerate[0].faction, "Random");
    assert!(
        matches!(
            degenerate[0].player_template,
            crate::skirmish_config::SkirmishPlayerTemplateSelection::Random
        ),
        "a Random human keeps PLAYERTEMPLATE_RANDOM resolution semantics"
    );
    assert_eq!(degenerate[1].ai_difficulty.as_deref(), Some("Medium"));
    assert_eq!(degenerate[1].faction, "USA");

    // A 10-start map is capped at the C++ MAX_SLOTS slot set.
    let wide = host_synthesize_skirmish_slots(
        &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9],
        &[
            "USA", "GLA", "China", "USA", "GLA", "China", "USA", "GLA", "China",
        ],
        "USA",
    );
    assert_eq!(wide.len(), game_engine::common::system::skirmish_game_info::SKIRMISH_MAX_SLOTS);
}

#[test]
fn synthesized_skirmish_config_registers_ai_opponents_and_sets_cash() {
    // The contract a plain runtime-host `start_game` must observe after
    // this synthesis: N players registered, N-1 of them real registered
    // AI opponents carrying their difficulty, and the default starting
    // cash applied by the production authority path.
    let slots = host_synthesize_skirmish_slots(&[0, 1, 2], &["GLA", "China"], "USA");
    let config = crate::skirmish_config::SkirmishMatchConfig {
        source_game_info: None,
        recorded_palette: None,
        map: "SynthMap".to_string(),
        random_seed: 0,
        old_factions_only: false,
        rules: crate::skirmish_config::GameRulesSnapshot::default_rules(),
        slots,
    };
    assert_eq!(config.rules.starting_cash, 10_000);

    // The receiving world owns the three sides' PlayerTemplates and their
    // StartingBuildings before NewGame (GameEngine.cpp:428-458); each slot
    // selects its template by index in that catalog (GameLogic.cpp:1318-1319).
    use crate::skirmish_config::lobby_definition_tests as slots_fixture;
    let mut definitions = slots_fixture::slot_definitions();
    definitions
        .apply_source(
            "PlayerTemplate FactionChina\n Side = China\n BaseSide = China\n StartingBuilding = ChinaCommandCenter\nEnd\n",
            game_engine::common::ini::INILoadType::Overwrite,
        )
        .expect("China PlayerTemplate");
    let mut logic = GameLogic::new();
    slots_fixture::admit_slot_world_with_objects(
        &mut logic,
        &definitions,
        &[
            crate::fixture_content::FixtureObject::new("ChinaCommandCenter")
                .kind_of("STRUCTURE COMMANDCENTER")
                .health(5000.0),
        ],
    );
    let config = slots_fixture::slot_config(&logic, &config);
    crate::skirmish_config::apply_skirmish_config(&mut logic, &config)
        .expect("synthesized config applies through the skirmish authority");

    let active = config.slots.iter().filter(|s| s.is_active).count();
    assert!(
        logic.get_players().len() >= active,
        "every synthesized slot must register a player (got {})",
        logic.get_players().len()
    );
    assert_eq!(
        logic.host_ai_player_count(),
        active - 1,
        "every computer slot must become a registered AI opponent"
    );
    let human = logic.get_player(0).expect("human registered");
    assert_eq!(human.resources.supplies, 10_000);
    for slot in config.slots.iter().filter(|s| !s.is_human) {
        let player = logic
            .get_player(slot.slot_index as u32)
            .expect("ai player registered");
        assert!(
            player.resources.supplies >= 10_000,
            "slot {} cash must come from the synthesized rules",
            slot.slot_index
        );
        assert_eq!(
            logic.host_ai_difficulty(slot.slot_index as u32),
            Some(crate::ai::AIDifficulty::Medium)
        );
    }
}

#[test]
fn map_shadow_tint_survives_release_and_older_environments_omit_it() {
    let mut world = GameLogic::new();
    let mut peer = GameLogic::new();
    world.set_fixture_shadow_tint(Some(0x7f_11_33_55));
    peer.set_fixture_shadow_tint(Some(0));
    let frozen = PresentationWorldEnv::from_logic(&world);
    world.set_fixture_shadow_tint(None);
    assert_eq!(PresentationWorldEnv::from_logic(&peer).shadow_color_argb, Some(0));
    assert_eq!(PresentationWorldEnv::from_logic(&world).shadow_color_argb, None);
    drop(world);
    drop(peer);
    let mut archive = serde_json::to_value(&frozen).unwrap();
    let decoded: PresentationWorldEnv = serde_json::from_value(archive.clone()).unwrap();
    assert_eq!(decoded.shadow_color_argb, Some(0x7f_11_33_55));
    archive.as_object_mut().unwrap().remove("shadow_color_argb");
    let legacy: PresentationWorldEnv = serde_json::from_value(archive).unwrap();
    assert_eq!(legacy.shadow_color_argb, None);
}
