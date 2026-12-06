//! Authored camera callbacks through Main's receiving and standalone drivers.
use super::*;
use generals_sim::scripting::program::{
    Condition, ConditionType, OrCondition, Parameter, ParameterType, Script, ScriptAction,
    ScriptActionType, ScriptList,
};
use gamelogic::scripting::engine::{ScriptEngine, get_script_engine};
use game_engine::map_data::{MapData, MapWaypoint};
use gamelogic::terrain::TerrainLogic;

fn camera_terrain() -> TerrainLogic {
    let mut map = MapData::new();
    map.width = 64;
    map.height = 64;
    map.boundaries = vec![glam::IVec2::new(64, 64)];
    map.heightmap = vec![16; 64 * 64];
    for (id, name, x, y, z) in [
        (1, "CameraPoint", 310.0, 330.0, 0.0),
        (2, "LookPoint", 410.0, 430.0, 0.0),
    ] {
        map.waypoints.push(MapWaypoint {
            id,
            name: name.into(),
            location: glam::Vec3::new(x, y, z),
            path_label1: String::new(),
            path_label2: String::new(),
            path_label3: String::new(),
            bi_directional: false,
        });
    }
    let mut terrain = TerrainLogic::new();
    terrain.load_map_data(map);
    terrain
}

fn world(x: f32) -> (GameLogic, ObjectId, Vec3) {
    let mut world = GameLogic::new();
    // Camera fixtures need an actual receiving terrain extent; cached host/grid
    // bounds are not W3DView::calcCameraConstraints' map authority.
    let mut map = MapData::new();
    map.width = 64;
    map.height = 64;
    map.boundaries = vec![glam::IVec2::new(64, 64)];
    map.heightmap = vec![0; 64 * 64];
    world
        .world_services
        .terrain()
        .write()
        .unwrap()
        .load_map_data(map);
    world.add_player(Player::new(0, Team::USA, "CameraOwner", true));
    let mut unit = ThingTemplate::new("CameraOwnerUnit");
    unit.add_kind_of(KindOf::Selectable).set_health(100.0);
    world.templates.insert("CameraOwnerUnit".into(), unit);
    let mut home = ThingTemplate::new("AmericaCommandCenter");
    home.add_kind_of(KindOf::Structure).set_health(100.0);
    world.templates.insert("AmericaCommandCenter".into(), home);
    let id = world
        .create_object_for_player("CameraOwnerUnit", 0, Vec3::new(x, 0.0, x + 20.0))
        .unwrap();
    world.host_object_mut(id).unwrap().name = "FocusScout".into();
    world.select_objects(0, vec![id]);
    // Keep authored Home inside the receiving source camera's padded map
    // region. Exact LookAt clamp behavior has its own independent ray test;
    // these action-order assertions must compare the actual admitted Home.
    let home = Vec3::new(x + 200.0, 0.0, x + 220.0);
    world
        .create_object_for_player("AmericaCommandCenter", 0, home)
        .unwrap();
    world.initialize_receiving_named_cache_for_fixture();
    (world, id, home)
}

fn action(kind: ScriptActionType, params: Vec<Parameter>) -> Box<ScriptAction> {
    let mut action = ScriptAction::new(kind);
    for param in params {
        action.add_parameter(param).unwrap();
    }
    Box::new(action)
}
fn s(kind: ScriptActionType, value: &str, ty: ParameterType) -> Box<ScriptAction> {
    action(kind, vec![Parameter::with_string(ty, value.into())])
}
fn reals(kind: ScriptActionType, values: &[f32]) -> Box<ScriptAction> {
    action(
        kind,
        values
            .iter()
            .map(|value| Parameter::with_real(ParameterType::Real, *value))
            .collect(),
    )
}
fn ints(kind: ScriptActionType, values: &[i32]) -> Box<ScriptAction> {
    action(
        kind,
        values
            .iter()
            .map(|value| Parameter::with_int(ParameterType::Int, *value))
            .collect(),
    )
}
fn bools(kind: ScriptActionType, values: &[bool]) -> Box<ScriptAction> {
    action(
        kind,
        values
            .iter()
            .map(|value| Parameter::with_int(ParameterType::Boolean, i32::from(*value)))
            .collect(),
    )
}
fn chain(mut actions: Vec<Box<ScriptAction>>) -> Option<Box<ScriptAction>> {
    let mut next = None;
    while let Some(mut action) = actions.pop() {
        action.next_action = next;
        next = Some(action);
    }
    next
}
fn always_true() -> Option<Box<OrCondition>> {
    let mut condition = OrCondition::new();
    condition.set_first_and_condition(Some(Box::new(Condition::new(ConditionType::ConditionTrue))));
    Some(Box::new(condition))
}
fn script(name: &str, actions: Vec<Box<ScriptAction>>, one_shot: bool) -> Box<Script> {
    let mut script = Script::new();
    script.script_name = name.into();
    script.condition = always_true();
    script.action = chain(actions);
    script.is_one_shot = one_shot;
    Box::new(script)
}
fn engine(hooks: Arc<MissionScriptHooks>, list: ScriptList) -> ScriptEngine {
    let mut engine = ScriptEngine::new_in_published_world().unwrap();
    engine.set_action_handler(Some(Arc::new(MissionScriptActionHandler::new(hooks))));
    engine
        .set_script_list_for_player(0, Some(Box::new(list)))
        .unwrap();
    engine
}
fn run(world: &mut GameLogic, engine: ScriptEngine) -> ScriptEngine {
    run_with_dt(world, engine, 0.0)
}
fn run_with_dt(world: &mut GameLogic, engine: ScriptEngine, dt: f32) -> ScriptEngine {
    world.install_owned_script_engine(engine);
    world.scripts_loaded = true;
    world.evaluate_and_execute_scripts(dt);
    world.take_legacy_script_engine_for_test().unwrap()
}

#[test]
fn authored_sound_and_movies_use_only_the_receiving_presentation() {
    use super::script_execution_driver::HostScriptExecutionDriver;
    use crate::game_logic::{NativeAudioEffects, ScriptPresentationEffects};
    use game_engine::common::audio::{AudioEventRts, AudioSubmissionLocality};

    #[derive(Default)]
    struct Audio(Vec<(String, Option<Vec3>, i32, bool)>);
    impl NativeAudioEffects for Audio {
        fn add_audio_event(&mut self, event: &AudioEventRts, _: &AudioSubmissionLocality) {
            self.0.push((
                event.get_event_name().to_owned(),
                event.get_position().map(|pos| Vec3::new(pos.x, pos.y, pos.z)),
                event.get_player_index(),
                event.get_is_logical_audio(),
            ));
        }
    }

    fn action_list() -> ScriptList {
        use ScriptActionType::*;
        let sound_at = |sound: &str, waypoint: &str| {
            action(
                PlaySoundEffectAt,
                vec![
                    Parameter::with_string(ParameterType::Sound, sound.into()),
                    Parameter::with_string(ParameterType::Waypoint, waypoint.into()),
                ],
            )
        };
        let mut list = ScriptList::new();
        list.append_script(script(
            "ReceivingPresentation",
            vec![
                s(PlaySoundEffect, "PlainSound", ParameterType::Sound),
                sound_at("WaypointSound", "CameraPoint"),
                sound_at("MissingSound", "MissingPoint"),
                s(MoviePlayRadar, "RadarMovie", ParameterType::TextString),
                s(MoviePlayFullscreen, "FullMovie", ParameterType::TextString),
            ],
            true,
        ));
        list
    }

    let (mut first, _, _) = world(120.0);
    let (mut second, _, _) = world(320.0);
    let mut first_audio = Audio::default();
    let mut second_audio = Audio::default();
    let first_engine = engine(Arc::clone(&second.mission_scripts), action_list());
    let second_engine = engine(Arc::clone(&first.mission_scripts), action_list());
    // Map admission takes waypoint height from the flat receiving heightmap.
    let first_waypoint = Vec3::new(102.0, 203.0, 0.0);
    let second_waypoint = Vec3::new(406.0, 502.0, 0.0);
    for (world, interpreter, audio, player, position) in [
        (&mut first, &first_engine, &mut first_audio, 4, first_waypoint),
        (&mut second, &second_engine, &mut second_audio, 7, second_waypoint),
    ] {
        world.add_player(Player::new(player, Team::USA, "LocalReceiver", true));
        world.local_player_id = Some(player);
        let mut map = MapData::new();
        map.width = 2;
        map.height = 2;
        map.heightmap = vec![0; 4];
        map.waypoints.push(MapWaypoint {
            id: 1,
            name: "CameraPoint".into(),
            location: position,
            path_label1: String::new(),
            path_label2: String::new(),
            path_label3: String::new(),
            bi_directional: false,
        });
        world.world_services.terrain().write().unwrap().load_map_data(map);
        HostScriptExecutionDriver::with_test_effects(
            world,
            interpreter,
            ScriptPresentationEffects { audio: Some(audio), ..Default::default() },
        )
        .advance_frame()
        .unwrap();
        assert_eq!(audio.0, [
            ("PlainSound".into(), None, player as i32, true),
            ("WaypointSound".into(), Some(position), player as i32, true),
        ]);
        assert_eq!(world.pending_radar_movie.as_deref(), Some("RadarMovie"));
        assert_eq!(world.pending_movie.as_deref(), Some("FullMovie"));
    }
    for world in [&first, &second] {
        assert!(world.mission_scripts.drain_radar_movie_requests().is_empty());
        assert!(world.mission_scripts.drain_movie_requests().is_empty());
    }
}

fn assert_camera_queues_empty(hooks: &MissionScriptHooks) {
    assert!(hooks.drain_camera_moves().is_empty());
    assert!(hooks.drain_camera_follows().is_empty());
    assert!(hooks.drain_camera_tethers().is_empty());
    assert!(hooks.drain_camera_path_moves().is_empty());
    assert!(hooks.drain_camera_move_to().is_empty());
    assert!(hooks.drain_camera_move_to_selection_requests().is_empty());
    assert!(hooks.drain_camera_move_home_requests().is_empty());
    assert!(hooks.drain_camera_zoom_requests().is_empty());
    assert!(hooks.drain_camera_pitch_requests().is_empty());
    assert!(hooks.drain_camera_rotate_requests().is_empty());
    assert!(hooks.drain_camera_mod_final_zoom_requests().is_empty());
    assert!(hooks.drain_camera_mod_final_pitch_requests().is_empty());
    let timing = hooks.take_camera_timing_requests();
    assert!(!timing.freeze_camera_time);
    assert!(timing.final_speed.is_none());
    assert!(timing.rolling_average.is_none());
    assert!(hooks.drain_camera_mod_freeze_angle_requests().is_empty());
    assert!(hooks.drain_camera_resets().is_empty());
    assert!(hooks.drain_camera_setup_requests().is_empty());
    assert!(hooks.drain_camera_look_toward_object_requests().is_empty());
    assert!(
        hooks
            .drain_camera_look_toward_waypoint_requests()
            .is_empty()
    );
    assert!(hooks.drain_camera_mod_look_toward_requests().is_empty());
    assert!(
        hooks
            .drain_camera_mod_final_look_toward_requests()
            .is_empty()
    );
    assert!(hooks.drain_camera_set_default_requests().is_empty());
    assert!(hooks.drain_camera_slave_mode_enable_requests().is_empty());
    assert!(hooks.drain_camera_slave_mode_disable_requests().is_empty());
    assert!(hooks.drain_letterbox_events().is_empty());
    assert!(hooks.drain_camera_add_shaker_requests().is_empty());
    assert!(hooks.drain_screen_shake_requests().is_empty());
    let view = hooks.take_camera_view_requests();
    assert!(view.guardbands.is_empty());
    assert!(view.bw_modes.is_empty());
    assert!(view.skybox_enabled.is_empty());
    assert!(view.motion_blur.is_empty());
}

fn remaining_camera_actions(x: f32) -> Vec<Box<ScriptAction>> {
    let move_to = action(
        ScriptActionType::MoveCameraTo,
        vec![
            Parameter::with_coord(
                ParameterType::Coord3D,
                glam::Vec3::new(x + 5.0, x + 25.0, 90.0),
            ),
            Parameter::with_real(ParameterType::Real, 0.0),
            Parameter::with_real(ParameterType::Real, 0.0),
            Parameter::with_real(ParameterType::Real, 0.0),
            Parameter::with_real(ParameterType::Real, 0.0),
        ],
    );
    vec![
        move_to,
        action(
            ScriptActionType::MoveCameraAlongWaypointPath,
            vec![
                Parameter::with_string(ParameterType::WaypointPath, "CameraPoint".into()),
                Parameter::with_real(ParameterType::Real, 2.0),
                Parameter::with_real(ParameterType::Real, 0.4),
                Parameter::with_real(ParameterType::Real, 0.3),
                Parameter::with_real(ParameterType::Real, 0.6),
            ],
        ),
        reals(ScriptActionType::RotateCamera, &[0.75, 3.0, 0.2, 0.4]),
        Box::new(ScriptAction::new(ScriptActionType::MoveCameraToSelection)),
        Box::new(ScriptAction::new(ScriptActionType::CameraMoveHome)),
        reals(ScriptActionType::ZoomCamera, &[0.8, 1.5, 0.3, 0.5]),
        reals(ScriptActionType::PitchCamera, &[0.7, 1.5, 0.3, 0.5]),
        Box::new(ScriptAction::new(ScriptActionType::CameraModFreezeTime)),
        Box::new(ScriptAction::new(ScriptActionType::CameraModFreezeAngle)),
        reals(ScriptActionType::CameraModSetFinalZoom, &[0.9, 0.2, 0.4]),
        reals(ScriptActionType::CameraModSetFinalPitch, &[0.6, 0.2, 0.4]),
        ints(ScriptActionType::CameraModSetFinalSpeedMultiplier, &[5]),
        ints(ScriptActionType::CameraModSetRollingAverage, &[9]),
        action(
            ScriptActionType::CameraFollowNamed,
            vec![
                Parameter::with_string(ParameterType::Unit, "FocusScout".into()),
                Parameter::with_int(ParameterType::Boolean, 1),
            ],
        ),
        Box::new(ScriptAction::new(ScriptActionType::CameraStopFollow)),
        action(
            ScriptActionType::CameraTetherNamed,
            vec![
                Parameter::with_string(ParameterType::Unit, "FocusScout".into()),
                Parameter::with_int(ParameterType::Boolean, 1),
                Parameter::with_real(ParameterType::Real, 1.75),
            ],
        ),
        Box::new(ScriptAction::new(ScriptActionType::CameraStopTetherNamed)),
        action(
            ScriptActionType::ResetCamera,
            vec![
                Parameter::with_string(ParameterType::Waypoint, "CameraPoint".into()),
                Parameter::with_real(ParameterType::Real, 2.5),
                Parameter::with_real(ParameterType::Real, 0.25),
                Parameter::with_real(ParameterType::Real, 0.75),
            ],
        ),
        action(
            ScriptActionType::SetupCamera,
            vec![
                Parameter::with_string(ParameterType::Waypoint, "CameraPoint".into()),
                Parameter::with_real(ParameterType::Real, 0.8),
                Parameter::with_real(ParameterType::Real, 0.6),
                Parameter::with_string(ParameterType::Waypoint, "LookPoint".into()),
            ],
        ),
        action(
            ScriptActionType::CameraLookTowardObject,
            vec![
                Parameter::with_string(ParameterType::Unit, "FocusScout".into()),
                Parameter::with_real(ParameterType::Real, 1.0),
                Parameter::with_real(ParameterType::Real, 2.0),
                Parameter::with_real(ParameterType::Real, 0.3),
                Parameter::with_real(ParameterType::Real, 0.4),
            ],
        ),
        action(
            ScriptActionType::CameraLookTowardWaypoint,
            vec![
                Parameter::with_string(ParameterType::Waypoint, "LookPoint".into()),
                Parameter::with_real(ParameterType::Real, 1.1),
                Parameter::with_real(ParameterType::Real, 0.2),
                Parameter::with_real(ParameterType::Real, 0.3),
                Parameter::with_int(ParameterType::Boolean, 1),
            ],
        ),
        s(
            ScriptActionType::CameraModLookToward,
            "LookPoint",
            ParameterType::Waypoint,
        ),
        s(
            ScriptActionType::CameraModFinalLookToward,
            "LookPoint",
            ParameterType::Waypoint,
        ),
        reals(ScriptActionType::CameraSetDefault, &[0.45, 1.25, 700.0]),
        action(
            ScriptActionType::CameraEnableSlaveMode,
            vec![
                Parameter::with_string(ParameterType::TextString, "CameraOwnerUnit".into()),
                Parameter::with_string(ParameterType::TextString, "Turret".into()),
            ],
        ),
        Box::new(ScriptAction::new(ScriptActionType::CameraDisableSlaveMode)),
        Box::new(ScriptAction::new(ScriptActionType::CameraLetterboxBegin)),
        Box::new(ScriptAction::new(ScriptActionType::CameraLetterboxEnd)),
        ints(ScriptActionType::ScreenShake, &[2]),
        action(
            ScriptActionType::CameraAddShakerAt,
            vec![
                Parameter::with_string(ParameterType::Waypoint, "CameraPoint".into()),
                Parameter::with_real(ParameterType::Real, 3.0),
                Parameter::with_real(ParameterType::Real, 1.5),
                Parameter::with_real(ParameterType::Real, 200.0),
            ],
        ),
        reals(ScriptActionType::ResizeViewGuardband, &[0.12, -0.08]),
        ints(ScriptActionType::CameraBwModeBegin, &[17]),
        ints(ScriptActionType::CameraBwModeEnd, &[19]),
        Box::new(ScriptAction::new(ScriptActionType::DrawSkyboxBegin)),
        Box::new(ScriptAction::new(ScriptActionType::DrawSkyboxEnd)),
        bools(ScriptActionType::CameraMotionBlur, &[true, false]),
        action(
            ScriptActionType::CameraMotionBlurJump,
            vec![
                Parameter::with_string(ParameterType::Waypoint, "LookPoint".into()),
                Parameter::with_int(ParameterType::Boolean, 1),
            ],
        ),
        ints(ScriptActionType::CameraMotionBlurFollow, &[23]),
        Box::new(ScriptAction::new(
            ScriptActionType::CameraMotionBlurEndFollow,
        )),
    ]
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn actual_main_all_remaining_camera_view_callbacks_ignore_foreign_retained_handlers() {
    super::sequential_actor_tests::isolated(
        module_path!(),
        "actual_main_all_remaining_camera_view_callbacks_ignore_foreign_retained_handlers",
        || {
            let (mut first, first_id, _) = world(110.0);
            let (mut second, second_id, _) = world(210.0);
            *first.world_services.terrain().write().unwrap() = camera_terrain();
            *second.world_services.terrain().write().unwrap() = camera_terrain();
            assert_eq!(first_id, second_id);
            let first_engine = engine(second.mission_scripts.clone(), {
                let mut list = ScriptList::new();
                list.append_script(script("SameCamera", remaining_camera_actions(100.0), true));
                list
            });
            let second_engine = engine(first.mission_scripts.clone(), {
                let mut list = ScriptList::new();
                list.append_script(script("SameCamera", remaining_camera_actions(200.0), true));
                list
            });

            run(&mut first, first_engine);
            run(&mut second, second_engine);

            // Every request must be translated into its driving world's effect state;
            // the deliberately foreign Arc handler must receive nothing.
            assert_camera_queues_empty(&first.mission_scripts);
            assert_camera_queues_empty(&second.mission_scripts);
            assert!(first.pending_view_guardband.is_some());
            assert!(second.pending_view_guardband.is_some());
            assert!(first.pending_camera_bw_mode.is_some());
            assert!(second.pending_camera_bw_mode.is_some());
            assert!(first.pending_camera_motion_blur.len() >= 4);
            assert!(second.pending_camera_motion_blur.len() >= 4);
            assert!(!first.cinematic_letterbox);
            assert!(!second.cinematic_letterbox);
        },
    );
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn actual_main_nested_tether_then_home_is_flushed_before_parent_continues() {
    super::sequential_actor_tests::isolated(
        module_path!(),
        "actual_main_nested_tether_then_home_is_flushed_before_parent_continues",
        || {
            let (mut first, id, home) = world(110.0);
            let (mut second, second_id, second_home) = world(210.0);
            assert_eq!(id, second_id);
            first.override_world_size(1024., 1024.);
            second.override_world_size(1024., 1024.);
            let mut list = ScriptList::new();
            let mut sub = script(
                "CameraSub",
                vec![
                    action(
                        ScriptActionType::CameraTetherNamed,
                        vec![
                            Parameter::with_string(ParameterType::Unit, "FocusScout".into()),
                            Parameter::with_int(ParameterType::Boolean, 1),
                            Parameter::with_real(ParameterType::Real, 12.0),
                        ],
                    ),
                    Box::new(ScriptAction::new(ScriptActionType::CameraMoveHome)),
                ],
                true,
            );
            sub.is_subroutine = true;
            let caller = script(
                "SameCamera",
                vec![
                    action(
                        ScriptActionType::CallSubroutine,
                        vec![Parameter::with_string(
                            ParameterType::Script,
                            "CameraSub".into(),
                        )],
                    ),
                    Box::new(ScriptAction::new(ScriptActionType::CameraStopFollow)),
                ],
                true,
            );
            list.append_script(caller);
            list.append_script(sub);
            let first_foreign = second.mission_scripts.clone();
            let second_foreign = first.mission_scripts.clone();
            run(&mut first, engine(first_foreign.clone(), list.clone()));
            run(&mut second, engine(second_foreign.clone(), list));

            assert_eq!(first.camera_follow_object_id(), None);
            assert_eq!(first.take_camera_focus_request(), Some(home));
            assert_eq!(second.camera_follow_object_id(), None);
            assert_eq!(second.take_camera_focus_request(), Some(second_home));
            assert!(first_foreign.drain_camera_tethers().is_empty());
            assert!(first_foreign.drain_camera_move_home_requests().is_empty());
            assert!(second_foreign.drain_camera_tethers().is_empty());
            assert!(second_foreign.drain_camera_move_home_requests().is_empty());
            assert!(first.mission_scripts.drain_camera_tethers().is_empty());
            assert!(second.mission_scripts.drain_camera_tethers().is_empty());
        },
    );
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn actual_main_camera_movement_finished_queries_the_driving_world() {
    super::sequential_actor_tests::isolated(
        module_path!(),
        "actual_main_camera_movement_finished_queries_the_driving_world",
        || {
            let (mut first, _, _) = world(110.0);
            let (mut second, _, _) = world(210.0);
            first.mission_scripts.set_camera_movement_finished(false);
            // The first world must not borrow this foreign true value.
            second.mission_scripts.set_camera_movement_finished(true);

            let make_engine = |foreign: Arc<MissionScriptHooks>| {
                let mover = script(
                    "SameCamera",
                    vec![action(
                        ScriptActionType::MoveCameraTo,
                        vec![
                            Parameter::with_coord(
                                ParameterType::Coord3D,
                                glam::Vec3::new(400.0, 0.0, 500.0),
                            ),
                            Parameter::with_real(ParameterType::Real, 3.0),
                            Parameter::with_real(ParameterType::Real, 0.0),
                            Parameter::with_real(ParameterType::Real, 0.0),
                            Parameter::with_real(ParameterType::Real, 0.0),
                        ],
                    )],
                    true,
                );
                let mut observer = script("WaitCamera", vec![message("finished")], true);
                let mut condition = OrCondition::new();
                condition.set_first_and_condition(Some(Box::new(Condition::new(
                    ConditionType::CameraMovementFinished,
                ))));
                observer.condition = Some(Box::new(condition));
                let mut list = ScriptList::new();
                list.append_script(mover);
                list.append_script(observer);
                engine(foreign, list)
            };
            let first_engine = make_engine(second.mission_scripts.clone());
            let second_engine = make_engine(first.mission_scripts.clone());

            let first_engine = run(&mut first, first_engine);
            run(&mut second, second_engine);

            assert!(first.new_script_messages.is_empty());
            assert!(second.new_script_messages.is_empty());
            assert!(!first.mission_scripts.is_camera_movement_finished());
            assert!(!second.mission_scripts.is_camera_movement_finished());
            first.frame = 105;
            let first_engine = run_with_dt(&mut first, first_engine, 3.5);
            assert!(first.new_script_messages.is_empty());
            assert_eq!(
                first.session_view.scripted.motion.elapsed_ms, 0,
                "logic dt does not drive the view"
            );
            let peer_before = second.capture_camera_continuation().unwrap();
            for _ in 0..90 {
                first
                    .headless_camera_view_offer_with_interpreter(33, Some(first_engine.interpreter()))
                    .unwrap();
            }
            assert!(
                first.session_view.scripted.motion.active,
                "2970ms is before source3000ms deadline"
            );
            first
                .headless_camera_view_offer_with_interpreter(33, Some(first_engine.interpreter()))
                .unwrap();
            assert!(!first.session_view.scripted.motion.active);
            assert_eq!(second.capture_camera_continuation().unwrap(), peer_before);
            first.frame = 106;
            let _ = run(&mut first, first_engine);
            assert_eq!(
                first.new_script_messages,
                vec!["Transmission: finished".to_string()]
            );
            assert!(second.new_script_messages.is_empty());
        },
    );
}

fn message(text: &str) -> Box<ScriptAction> {
    action(
        ScriptActionType::DisplayText,
        vec![Parameter::with_string(
            ParameterType::TextString,
            text.into(),
        )],
    )
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn standalone_camera_callback_keeps_retained_handler_fallback() {
    super::sequential_actor_tests::isolated(
        module_path!(),
        "standalone_camera_callback_keeps_retained_handler_fallback",
        || {
            let hooks = MissionScriptHooks::new();
            let mut list = ScriptList::new();
            list.append_script(script(
                "StandaloneCamera",
                vec![reals(
                    ScriptActionType::CameraSetDefault,
                    &[0.45, 1.25, 700.0],
                )],
                true,
            ));
            let mut standalone = engine(hooks.clone(), list);
            standalone.update().unwrap();
            let requests = hooks.drain_camera_set_default_requests();
            assert_eq!(requests.len(), 1);
            assert_eq!(requests[0].pitch, 0.45);
            assert_eq!(requests[0].angle, 1.25);
            assert_eq!(requests[0].max_height, 700.0);
        },
    );
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn standalone_motion_blur_jump_error_keeps_same_handler_move_fallback() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct FallbackProbe(AtomicUsize);
    impl generals_sim::scripting::presentation::ScriptActionHandler for FallbackProbe {
        fn camera_motion_blur_jump(
            &self,
            _x: f32,
            _y: f32,
            _z: f32,
            _saturate: bool,
        ) -> generals_sim::GameLogicResult<()> {
            Err(generals_sim::GameLogicError::Configuration(
                "probe camera backend error".into(),
            ))
        }

        fn move_camera_to(
            &self,
            _x: f32,
            _y: f32,
            _z: f32,
            _seconds: f32,
            _stutter: f32,
            _ease_in: f32,
            _ease_out: f32,
        ) -> generals_sim::GameLogicResult<()> {
            self.0.fetch_add(1, Ordering::Relaxed);
            Ok(())
        }
    }

    super::sequential_actor_tests::isolated(
        module_path!(),
        "standalone_motion_blur_jump_error_keeps_same_handler_move_fallback",
        || {
            let world = gamelogic::system::engine_stores::new_world_services();
            *world.terrain().write().unwrap() = camera_terrain();
            let probe = Arc::new(FallbackProbe(AtomicUsize::new(0)));
            let mut list = ScriptList::new();
            list.append_script(script(
                "StandaloneBlurJump",
                vec![action(
                    ScriptActionType::CameraMotionBlurJump,
                    vec![
                        Parameter::with_string(ParameterType::Waypoint, "LookPoint".into()),
                        Parameter::with_int(ParameterType::Boolean, 1),
                    ],
                )],
                true,
            ));
            let mut standalone = ScriptEngine::new_with_services(&world).unwrap();
            standalone.set_action_handler(Some(probe.clone()));
            standalone
                .set_script_list_for_player(0, Some(Box::new(list)))
                .unwrap();
            standalone.update().unwrap();
            assert_eq!(probe.0.load(Ordering::Relaxed), 1);
        },
    );
}

fn assert_remaining_effect(world: &mut GameLogic, kind: ScriptActionType, id: ObjectId) {
    use ScriptActionType::*;
    let camera_point = Vec3::new(310.0, 10.0, 330.0);
    let look_point = Vec3::new(410.0, 10.0, 430.0);
    match kind {
        CameraFollowNamed => {
            assert_eq!(world.session_view.scripted.camera_follow_target, Some(id));
            assert!(
                world.peek_pending_camera_focus().is_none(),
                "follow sets lock, not LookAt"
            );
            assert!(world.session_view.camera.camera_follow_snap_immediate);
            assert_eq!(
                world.session_view.target,
                Vec3::ZERO,
                "snap awaits admitted View"
            );
            let position = world.objects.get(&id).unwrap().get_position();
            let facts = crate::presentation_frame::follow::FollowTargetFacts {
                id,
                position,
                airborne_orientation: None,
            };
            world
                .session_view
                .admit_camera_follow(Some(id), Some(facts), 10., false)
                .unwrap();
            assert_eq!(
                world.session_view.target,
                Vec3::new(position.x, 0., position.z)
            );
            assert_eq!(
                world
                    .session_view
                    .camera
                    .native_camera
                    .basis()
                    .ground_level(),
                position.y
            );
            assert!(!world.session_view.camera.camera_follow_snap_immediate);
        }
        CameraTetherNamed => {
            assert_eq!(world.session_view.scripted.camera_follow_target, Some(id));
            assert_eq!(world.session_view.scripted.camera_tether_play, Some(1.75));
            assert!(
                world.peek_pending_camera_focus().is_none(),
                "tether sets lock, not LookAt"
            );
            assert!(world.session_view.camera.camera_follow_snap_immediate);
            assert_eq!(
                world.session_view.target,
                Vec3::ZERO,
                "snap awaits admitted View"
            );
            let position = world.objects.get(&id).unwrap().get_position();
            let yaw = world.session_view.camera.camera_yaw_radians;
            let facts = crate::presentation_frame::follow::FollowTargetFacts {
                id,
                position,
                airborne_orientation: Some(2.),
            };
            world
                .session_view
                .admit_camera_follow(Some(id), Some(facts), 10., false)
                .unwrap();
            assert_eq!(
                world.session_view.target,
                Vec3::new(position.x, 0., position.z)
            );
            assert_eq!(
                world.session_view.camera.camera_yaw_radians, yaw,
                "tether never uses airborne follow yaw"
            );
            assert!(!world.session_view.camera.camera_follow_snap_immediate);
        }
        CameraStopFollow | CameraStopTetherNamed => {
            assert_eq!(world.session_view.scripted.camera_follow_target, None);
            assert_eq!(world.session_view.scripted.camera_tether_play, None);
        }
        ResetCamera => {
            let r = &world.session_view.scripted.motion;
            assert!(r.active);
            assert_eq!(
                (r.points[r.num_waypoints].world(), r.total_time_ms),
                (camera_point, 2500)
            );
            assert_eq!(
                (
                    world.pending_camera_zoom_reset_duration,
                    world.pending_camera_zoom_reset_ease_in,
                    world.pending_camera_zoom_reset_ease_out
                ),
                (2.5, 0.25, 0.75)
            );
            assert_eq!(r.angles[2], 0.);
            assert_eq!(world.session_view.camera.camera_pitch_target, Some(1.));
        }
        SetupCamera => {
            let motion = &world.session_view.scripted.motion;
            assert!(motion.active);
            assert_eq!(motion.total_time_ms, 0);
            assert_eq!(motion.points[2].world(), camera_point);
            assert_eq!(world.session_view.camera.camera_pitch_target, Some(0.6));
            assert!(world.session_view.camera.camera_zoom_target.is_some());
            assert!(world.pending_camera_look_toward.is_none());
        }
        CameraLookTowardObject => {
            let r = world.pending_camera_look_toward.as_ref().unwrap();
            assert_eq!(r.position, world.objects.get(&id).unwrap().get_position());
            assert_eq!(
                (r.duration_seconds, r.ease_in_seconds, r.ease_out_seconds),
                (1.0, 0.3, 0.4)
            );
            assert_eq!(
                (
                    world.session_view.camera.rotation_registers.legacy_id(),
                    world.session_view.camera.rotation_registers.hold_frames()
                ),
                (Some(id.0), 60)
            );
        }
        CameraLookTowardWaypoint => {
            let r = world.pending_camera_look_toward.as_ref().unwrap();
            assert_eq!(
                (
                    r.position,
                    r.duration_seconds,
                    r.ease_in_seconds,
                    r.ease_out_seconds,
                    r.reverse_rotation
                ),
                (look_point, 1.1, 0.2, 0.3, true)
            );
        }
        CameraModLookToward | CameraModFinalLookToward => {
            let motion = &world.session_view.scripted.motion;
            assert!(motion.active);
            assert!(world.pending_camera_look_toward.is_none());
            let end = motion.points[motion.num_waypoints].world();
            let direction = look_point - end;
            let length =
                f64::from(direction.x * direction.x + direction.z * direction.z).sqrt() as f32;
            let mut angle = f64::from(direction.x / length).acos() as f32;
            if direction.z < 0. {
                angle = -angle;
            }
            angle -= std::f32::consts::FRAC_PI_2;
            while angle < -std::f32::consts::PI {
                angle += std::f32::consts::TAU;
            }
            while angle > std::f32::consts::PI {
                angle -= std::f32::consts::TAU;
            }
            assert_eq!(
                motion.angles[motion.num_waypoints].to_bits(),
                angle.to_bits()
            );
        }
        CameraSetDefault => assert_eq!(
            (
                world.session_view.scripted.script_default_camera_pitch,
                world.session_view.scripted.script_default_camera_angle,
                world.session_view.scripted.script_default_camera_max_height
            ),
            (0.45, 0.0, 700.0)
        ),
        CameraEnableSlaveMode => {
            let r = world.pending_camera_slave_mode_enable.as_ref().unwrap();
            assert_eq!(
                (r.thing_template_name.as_str(), r.bone_name.as_str()),
                ("CameraOwnerUnit", "Turret")
            );
            assert!(!world.pending_camera_slave_mode_disable);
        }
        CameraDisableSlaveMode => {
            assert!(world.pending_camera_slave_mode_enable.is_none());
            assert!(world.pending_camera_slave_mode_disable);
        }
        CameraLetterboxBegin => assert!(world.cinematic_letterbox),
        CameraLetterboxEnd => assert!(!world.cinematic_letterbox),
        ScreenShake => {
            assert_eq!(
                world.session_view.impulse.intensity, 2.5,
                "source Strong category applied before the next action"
            );
            assert!(
                world.pending_screen_shakes.is_empty(),
                "already-applied shake must not replay in presentation"
            );
        }
        CameraAddShakerAt => {
            let r = world.pending_camera_add_shakers.last().unwrap();
            assert_eq!(
                (r.position, r.amplitude, r.duration_seconds, r.radius),
                (camera_point, 3.0, 1.5, 200.0)
            );
        }
        ResizeViewGuardband => {
            let r = world.pending_view_guardband.as_ref().unwrap();
            assert_eq!((r.x_bias, r.y_bias), (0.12, -0.08));
        }
        CameraBwModeBegin | CameraBwModeEnd => {
            let r = world.pending_camera_bw_mode.as_ref().unwrap();
            assert_eq!(
                (r.enabled, r.frames),
                if kind == CameraBwModeBegin {
                    (true, 17)
                } else {
                    (false, 19)
                }
            );
        }
        DrawSkyboxBegin | DrawSkyboxEnd => {
            assert_eq!(world.script_skybox_enabled, kind == DrawSkyboxBegin)
        }
        CameraMotionBlur => assert!(matches!(
            world.pending_camera_motion_blur.last(),
            Some(CameraMotionBlurRequest::Basic {
                zoom_in: true,
                saturate: false
            })
        )),
        CameraMotionBlurJump => assert!(
            matches!(world.pending_camera_motion_blur.last(),Some(CameraMotionBlurRequest::Jump { position,saturate:true }) if *position==look_point)
        ),
        CameraMotionBlurFollow => assert!(matches!(
            world.pending_camera_motion_blur.last(),
            Some(CameraMotionBlurRequest::Follow { amount: 23 })
        )),
        CameraMotionBlurEndFollow => assert!(matches!(
            world.pending_camera_motion_blur.last(),
            Some(CameraMotionBlurRequest::EndFollow)
        )),
        _ => panic!("missing witness {kind:?}"),
    }
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn actual_main_each_remaining_camera_action_preserves_its_own_effect() {
    super::sequential_actor_tests::isolated(
        module_path!(),
        "actual_main_each_remaining_camera_action_preserves_its_own_effect",
        || {
            for action in remaining_camera_actions(100.0).into_iter().skip(13) {
                let kind = action.action_type;
                let (mut first, id, _) = world(110.0);
                let (mut second, other_id, _) = world(210.0);
                *first.world_services.terrain().write().unwrap() = camera_terrain();
                *second.world_services.terrain().write().unwrap() = camera_terrain();
                assert_eq!(id, other_id);
                let first_hooks = first.mission_scripts.clone();
                let second_hooks = second.mission_scripts.clone();
                for (active, foreign) in [(&mut first, second_hooks), (&mut second, first_hooks)] {
                    if matches!(
                        kind,
                        ScriptActionType::CameraStopFollow
                            | ScriptActionType::CameraStopTetherNamed
                    ) {
                        active.session_view.scripted.camera_follow_target = Some(id);
                        active.session_view.scripted.camera_tether_play = Some(2.0);
                    }
                    active.cinematic_letterbox = kind == ScriptActionType::CameraLetterboxEnd;
                    active.script_skybox_enabled = kind == ScriptActionType::DrawSkyboxEnd;
                    let mut actions = Vec::new();
                    if matches!(
                        kind,
                        ScriptActionType::CameraModLookToward
                            | ScriptActionType::CameraModFinalLookToward
                    ) {
                        actions.push(action_move_for_modifier());
                    }
                    actions.push(action.clone());
                    let mut list = ScriptList::new();
                    list.append_script(script("SameCamera", actions, true));
                    run(active, engine(foreign.clone(), list));
                    assert_camera_queues_empty(&foreign);
                    assert_remaining_effect(active, kind, id);
                }
            }
        },
    );
}
fn action_move_for_modifier() -> Box<ScriptAction> {
    action(
        ScriptActionType::MoveCameraTo,
        vec![
            Parameter::with_coord(
                ParameterType::Coord3D,
                glam::Vec3::new(800.0, 600.0, 0.0),
            ),
            Parameter::with_real(ParameterType::Real, 3.0),
        ],
    )
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn missing_camera_targets_are_no_ops_on_both_worlds() {
    super::sequential_actor_tests::isolated(
        module_path!(),
        "missing_camera_targets_are_no_ops_on_both_worlds",
        || {
            use ScriptActionType::*;
            let (mut first, id, _) = world(110.0);
            *first.world_services.terrain().write().unwrap() = camera_terrain();
            let (second, _, _) = world(210.0);
            let mut actions = remaining_camera_actions(100.0)
                .into_iter()
                .filter(|a| {
                    matches!(
                        a.action_type,
                        CameraFollowNamed
                            | CameraTetherNamed
                            | ResetCamera
                            | SetupCamera
                            | CameraLookTowardObject
                            | CameraLookTowardWaypoint
                            | CameraModLookToward
                            | CameraModFinalLookToward
                            | CameraAddShakerAt
                            | CameraMotionBlurJump
                    )
                })
                .collect::<Vec<_>>();
            assert_eq!(actions.len(), 10);
            for a in &mut actions {
                for parameter in a.parameters.iter_mut().flatten() {
                    if matches!(
                        parameter.param_type,
                        ParameterType::Unit | ParameterType::Waypoint
                    ) {
                        *parameter = Parameter::with_string(
                            parameter.param_type,
                            "AbsentCameraTarget".into(),
                        );
                    }
                }
            }
            first.session_view.scripted.camera_follow_target = Some(id);
            first.session_view.scripted.camera_tether_play = Some(4.0);
            let mut list = ScriptList::new();
            list.append_script(script("MissingTargets", actions, true));
            run(&mut first, engine(second.mission_scripts.clone(), list));
            assert_eq!(
                (
                    first.session_view.scripted.camera_follow_target,
                    first.session_view.scripted.camera_tether_play
                ),
                (Some(id), Some(4.0))
            );
            assert!(!first.session_view.scripted.motion.active);
            assert!(first.pending_camera_look_toward.is_none());
            assert!(first.pending_camera_zoom.is_none());
            assert!(first.pending_camera_pitch.is_none());
            assert!(first.pending_camera_add_shakers.is_empty());
            assert!(first.pending_camera_motion_blur.is_empty());
            assert_camera_queues_empty(&first.mission_scripts);
            assert_camera_queues_empty(&second.mission_scripts);
        },
    );
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn borrowed_blur_error_never_retries_a_foreign_handler() {
    use generals_sim::scripting::driver::ScriptExecutionDriver;
    use generals_sim::scripting::presentation::ScriptActionHandler;
    use generals_sim::scripting::world::ScriptCameraRequest;
    use std::sync::atomic::{AtomicUsize, Ordering};
    struct Foreign(AtomicUsize);
    impl ScriptActionHandler for Foreign {
        fn camera_motion_blur_jump(
            &self,
            _x: f32,
            _y: f32,
            _z: f32,
            _saturate: bool,
        ) -> generals_sim::GameLogicResult<()> {
            self.0.fetch_add(1, Ordering::Relaxed);
            Err(generals_sim::GameLogicError::Configuration(
                "foreign filter failed".into(),
            ))
        }
        fn move_camera_to(
            &self,
            _x: f32,
            _y: f32,
            _z: f32,
            _seconds: f32,
            _stutter: f32,
            _ease_in: f32,
            _ease_out: f32,
        ) -> generals_sim::GameLogicResult<()> {
            self.0.fetch_add(1, Ordering::Relaxed);
            Ok(())
        }
    }
    #[derive(Default)]
    struct Reject {
        calls: usize,
        flushes: usize,
    }
    impl ScriptExecutionDriver for Reject {
        fn camera(
            &mut self,
            request: ScriptCameraRequest<'_>,
        ) -> Option<generals_sim::GameLogicResult<()>> {
            assert_eq!(
                format!("{request:?}"),
                "MotionBlurJump { x: 410.0, y: 430.0, z: 10.0, saturate: true }"
            );
            self.calls += 1;
            Some(Err(generals_sim::GameLogicError::Configuration(
                "driving filter failed".into(),
            )))
        }
        fn after_action(&mut self) -> generals_sim::GameLogicResult<()> {
            self.flushes += 1;
            Ok(())
        }
    }
    super::sequential_actor_tests::isolated(
        module_path!(),
        "borrowed_blur_error_never_retries_a_foreign_handler",
        || {
            let world = gamelogic::system::engine_stores::new_world_services();
            *world.terrain().write().unwrap() = camera_terrain();
            let foreign = Arc::new(Foreign(AtomicUsize::new(0)));
            let mut list = ScriptList::new();
            list.append_script(script(
                "RejectBlur",
                vec![action(
                    ScriptActionType::CameraMotionBlurJump,
                    vec![
                        Parameter::with_string(ParameterType::Waypoint, "LookPoint".into()),
                        Parameter::with_int(ParameterType::Boolean, 1),
                    ],
                )],
                true,
            ));
            let mut engine = ScriptEngine::new_with_services(&world).unwrap();
            engine.set_action_handler(Some(foreign.clone()));
            engine
                .set_script_list_for_player(0, Some(Box::new(list)))
                .unwrap();
            let mut driver = Reject::default();
            engine
                .update_with_driver(
                    generals_sim::scripting::context::ScriptContext::at_frame(0),
                    &mut driver,
                )
                .unwrap();
            assert_eq!((driver.calls, driver.flushes), (1, 1));
            assert_eq!(foreign.0.load(Ordering::Relaxed), 0);
        },
    );
}

#[path = "look_at_owner_tests.rs"]
mod look_at_owner_tests;

#[path = "waypoint_action_owner_tests.rs"]
mod waypoint_action_owner_tests;

#[path = "path_constructor_owner_tests.rs"]
mod path_constructor_owner_tests;

#[path = "receiving_look_at_tests.rs"]
mod receiving_look_at_tests;

#[path = "receiving_tracking_tests.rs"]
mod receiving_tracking_tests;

#[path = "named_camera_owner_tests.rs"]
mod named_camera_owner_tests;

#[path = "letterbox_delivery_tests.rs"]
mod letterbox_delivery_tests;

#[cfg(feature = "game_client")]
#[path = "borrowed_ui_tests.rs"]
mod borrowed_ui_tests;

#[path = "immediate_create_ui_tests.rs"]
mod immediate_create_ui_tests;

#[cfg(feature = "game_client")]
#[path = "team_callback_ui_tests.rs"]
mod team_callback_ui_tests;

#[path = "receiving_default_camera_tests.rs"]
mod receiving_default_camera_tests;

#[path = "receiving_view_effect_tests.rs"]
mod receiving_view_effect_tests;

#[path = "scalar_time_owner_tests.rs"]
mod scalar_time_owner_tests;

#[cfg(test)]
#[path = "persistent_register_owner_tests.rs"]
mod persistent_register_owner_tests;
