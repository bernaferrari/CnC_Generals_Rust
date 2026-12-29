use super::*;
use generals_sim::scripting::program::ScriptActionType;

fn map(directory: &std::path::Path, delay_seconds: i32) -> std::path::PathBuf {
    write_map(directory, delay_seconds, None)
}

fn write_map(
    directory: &std::path::Path,
    delay_seconds: i32,
    grouped: Option<bool>,
) -> std::path::PathBuf {
    let mut out = game_engine::common::system::DataChunkOutput::new();
    out.open_data_chunk("HeightMapData", 3);
    for value in [8, 8, 0, 64] {
        out.write_int(value);
    }
    for _ in 0..64 {
        out.write_byte(40);
    }
    out.close_data_chunk();
    if grouped == Some(true) {
        out.open_data_chunk("SidesList", 2);
        out.write_int(0);
        out.write_int(0);
    }
    out.open_data_chunk("PlayerScriptsList", 1);
    out.open_data_chunk("ScriptList", 1);
    if grouped.is_some() {
        out.open_data_chunk("ScriptGroup", 2);
        out.write_ascii_string("Authored group");
        out.write_byte(1);
        out.write_byte(0);
    }
    out.open_data_chunk("Script", 2);
    for text in ["Retained authored script", "", "", ""] {
        out.write_ascii_string(text);
    }
    for value in [0, 0, 1, 1, 1, 0] {
        out.write_byte(value);
    }
    out.write_int(delay_seconds);
    if grouped.is_some() {
        use game_engine::common::name_key_generator::NameKeyGenerator;
        use gamelogic::system::engine_stores::{new_world_services, with_world_services};

        with_world_services(&new_world_services(), || {
            for (chunk, stored, name) in [
                ("ScriptAction", ScriptActionType::NoOp, "VICTORY"),
                (
                    "ScriptActionFalse",
                    ScriptActionType::Victory,
                    "UNREGISTERED_GROUPED_MAP_ACTION",
                ),
            ] {
                out.open_data_chunk(chunk, 2);
                out.write_int(stored as i32);
                out.write_name_key(NameKeyGenerator::name_to_key(name));
                out.write_int(0);
                out.close_data_chunk();
            }
        });
    }
    let chunks = 3 + usize::from(grouped.is_some()) + usize::from(grouped == Some(true));
    for _ in 0..chunks {
        out.close_data_chunk();
    }
    let path = directory.join("ReceivingScriptOwner.map");
    std::fs::write(&path, out.into_ckmp_bytes()).unwrap();
    path
}

#[test]
fn both_map_routes_allocate_authored_groups_in_the_receiving_world() {
    use gamelogic::system::engine_stores::with_world_services;
    use std::sync::atomic::Ordering;

    let directory = tempfile::tempdir().unwrap();
    let mut owner = GameLogic::new();
    let peer = GameLogic::new();
    let services = owner.services.world_services.clone();
    let owner_id = &services.session_flags().script_group_name_id;
    let peer_id = &peer.services.world_services.session_flags().script_group_name_id;
    owner_id.store(10, Ordering::Relaxed);
    peer_id.store(40, Ordering::Relaxed);

    for (sides, next_id) in [(false, 11), (true, 12)] {
        let path = write_map(directory.path(), 0, Some(sides));
        with_world_services(&peer.services.world_services, || {
            assert!(owner.admit_map_script_definitions_with_difficulty(path.to_str().unwrap(), None, None));
        });
        assert_eq!(owner_id.load(Ordering::Relaxed), next_id);
        assert_eq!(peer_id.load(Ordering::Relaxed), 40);
        let group = owner.scenario.scripting.loaded_script_lists[0].first_group.as_ref().unwrap();
        assert_eq!(group.group_name, "Authored group");
        let script = group.first_script.as_ref().unwrap();
        assert_eq!(script.script_name, "Retained authored script");
        assert_eq!(
            script.action.as_ref().unwrap().action_type,
            ScriptActionType::Victory
        );
        assert_eq!(
            script.action_false.as_ref().unwrap().action_type,
            ScriptActionType::NoOp
        );

        let has_unknown_map_action = |services: &gamelogic::system::engine_stores::WorldServices| {
            services
                .common()
                .name_key_namespace
                .lock()
                .unwrap()
                .key_for_name("UNREGISTERED_GROUPED_MAP_ACTION")
                .is_some()
        };
        assert!(has_unknown_map_action(&owner.services.world_services));
        assert!(!has_unknown_map_action(&peer.services.world_services));
    }
}

#[test]
fn successful_chunky_map_retains_receiving_debug_templates_and_authored_script_lists() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "successful_chunky_map_retains_receiving_debug_templates_and_authored_script_lists",
        || {
            let directory = tempfile::tempdir().unwrap();
            let path = map(directory.path(), 0);
            let mut owner = GameLogic::new();
            let mut peer = GameLogic::new();
            {
                let interpreter = owner.script_interpreter().unwrap();
                interpreter.frame_mut().freeze_by_debug = true;
                interpreter.frame_mut().difficulty = generals_game_domain::AIDifficulty::Hard;
                let labels = "ScriptAction\nInternalName = SET_FLAG\nHelpText = \"Receiving custom label\"\nEnd\n";
                owner
                    .script_interpreter_mut()
                    .unwrap()
                    .templates_mut()
                    .parse_labels(labels)
                    .unwrap();
            }
            let before = owner
                .script_interpreter()
                .unwrap()
                .templates()
                .actions()
                .get(ScriptActionType::SetFlag as usize)
                .cloned()
                .unwrap();
            assert_eq!(before.base.help_text, "Receiving custom label");
            assert!(owner.load_map(path.to_str().unwrap()));
            assert!(owner.scenario.scripts_loaded);
            assert!(owner.script_debug_frozen(None).unwrap());
            assert_eq!(
                owner.script_interpreter().unwrap().frame().difficulty,
                generals_game_domain::AIDifficulty::Hard
            );
            let after = owner
                .script_interpreter()
                .unwrap()
                .templates()
                .actions()
                .get(ScriptActionType::SetFlag as usize)
                .unwrap();
            assert_eq!(after.base.help_text, before.base.help_text);
            assert_eq!(after.base.internal_name_key, before.base.internal_name_key);
            assert!(owner.scenario.scripting.loaded_script_lists.iter().any(|list| {
                list.get_script()
                    .is_some_and(|script| script.get_name() == "Retained authored script")
            }));
            assert!(peer.load_map(path.to_str().unwrap()));
            assert!(!peer.script_debug_frozen(None).unwrap());
            assert!(owner.script_debug_frozen(None).unwrap());
            owner.view.session_view.camera.camera_zoom_start = 1.0;
            owner.view.session_view.camera.camera_zoom_target = Some(2.0);
            owner.view.session_view.camera.camera_zoom_duration = 1.0;
            owner.view.session_view.camera.camera_zoom_frame = 0;
            let before_frame = owner.view.session_view.camera.camera_zoom_frame;
            owner
                .advance_receiving_camera_view(true, false, false, false, 33, None)
                .unwrap();
            assert_eq!(owner.view.session_view.camera.camera_zoom_frame, before_frame);
        },
    );
}

#[test]
fn map_script_definition_admission_rejects_an_outstanding_actual_interpreter_loan() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "map_script_definition_admission_rejects_an_outstanding_actual_interpreter_loan",
        || {
            let mut owner = GameLogic::new();
            let before_lists = owner.scenario.scripting.loaded_script_lists.len();
            owner
                .script_interpreter()
                .unwrap()
                .frame_mut()
                .freeze_by_debug = true;
            owner
                .with_owned_script_engine(|engine, world| {
                    assert!(!world.admit_map_script_definitions_with_difficulty(
                        "unused.map",
                        None,
                        None
                    ));
                    assert!(world.scenario.scripting.session_scripts.is_none());
                    assert_eq!(world.scenario.scripting.loaded_script_lists.len(), before_lists);
                    assert!(engine.is_time_frozen_debug());
                })
                .unwrap();
            assert!(owner.script_debug_frozen(None).unwrap());
            // Direct definition admission preserves the receiving interpreter policy.
            let directory = tempfile::tempdir().unwrap();
            let path = map(directory.path(), 0);
            owner
                .script_interpreter()
                .unwrap()
                .frame_mut()
                .objects_should_receive_difficulty_bonus = false;
            assert!(owner.admit_map_script_definitions_with_difficulty(
                path.to_str().unwrap(),
                None,
                None
            ));
            assert!(
                !owner
                    .script_interpreter()
                    .unwrap()
                    .frame()
                    .objects_should_receive_difficulty_bonus
            );
            assert!(owner.script_debug_frozen(None).unwrap());
        },
    );
}

#[test]
fn periodic_map_scripts_draw_from_the_receiving_world_during_admission() {
    use game_engine::common::random_value::{SessionRandom, with_session_random};
    use gamelogic::system::engine_stores::with_world_services;

    let directory = tempfile::tempdir().unwrap();
    let path = map(directory.path(), 2);
    let mut owner = GameLogic::new();
    let peer = GameLogic::new();
    owner.timing.logic_random.seed_random(81);
    peer.timing.logic_random.seed_random(19);
    let expected = SessionRandom::from_state(owner.timing.logic_random.snapshot());
    let deadline = expected.next_int(0, 60) as u32;
    let peer_before = peer.timing.logic_random.seed_words();

    with_world_services(&peer.services.world_services, || with_session_random(&peer.timing.logic_random, || {
        assert!(owner.admit_map_script_definitions_with_difficulty(path.to_str().unwrap(), None, None));
    }));

    let script = owner
        .script_interpreter()
        .unwrap()
        .find_script_clone_by_name("Retained authored script")
        .unwrap();
    assert_eq!(script.frame_to_evaluate_at, deadline);
    assert_eq!(owner.timing.logic_random.seed_words(), expected.seed_words());
    assert_eq!(peer.timing.logic_random.seed_words(), peer_before);
}
