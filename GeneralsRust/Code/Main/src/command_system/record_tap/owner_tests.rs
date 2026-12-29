use super::*;

fn inputs(path: &std::path::Path, map: &str, seed: u32) -> RecorderOwnerInputs {
    RecorderOwnerInputs {
        map: map.into(),
        seed,
        replay_directory: path.join("Replays"),
        exe_crc: 0,
        ini_crc: 0,
        save_stats: false,
        stats_directory: path.join("Stats"),
    }
}
fn pose(player: i32, x: f32) -> ReplayCameraPose {
    ReplayCameraPose {
        pos: Vec3::new(x, 2.0, 3.0),
        yaw: 0.25,
        pitch: 0.75,
        zoom: 1.5,
        cursor: 0,
        pixel: (0, 0),
        player_index: player,
    }
}
fn write_file(state: &mut ReplayPendingState, player: i32, x: f32) -> String {
    let seed = state.recorder_owned().owner_inputs().unwrap().seed;
    state.record_new_game_owned(GameMode::Skirmish, Default::default(), seed, 1, 0, 30);
    state.flush_owned(0, &mut VecDeque::new(), 0, player, None);
    assert!(state.recorder_owned().is_recording());
    state.record_camera_owned(pose(player, x));
    state.flush_owned(2, &mut VecDeque::new(), 0, player, None);
    state.record_camera_owned(pose(player, x + 10.0));
    state.flush_owned(4, &mut VecDeque::new(), 0, player, None);
    let filename = format!(
        "{}{}",
        state.recorder_owned().last_replay_filename(),
        state.recorder_owned().replay_extension()
    );
    state.recorder.stop_recording();
    filename
}

#[test]
fn real_replay_reader_moves_with_world_and_transient_clear_preserves_future_camera() {
    let directory = tempfile::tempdir().unwrap();
    let mut writer = ReplayPendingState::default();
    let owner = inputs(&directory.path().join("A"), "Maps/A.map", 37);
    writer.reset_recorder_owned(owner.clone());
    let filename = write_file(&mut writer, 7, 100.0);
    let mut world = GameLogic::new();
    world.timing.replay_pending.reset_recorder_owned(owner);
    assert!(
        world
            .timing.replay_pending
            .playback_file_owned(filename, false)
            .unwrap()
    );
    assert!(
        matches!(world.timing.replay_pending.take_lifecycle_messages_owned().as_slice(), [message] if matches!(message.get_type(), GameMessageType::NewGame))
    );
    world
        .timing.replay_pending
        .flush_owned(0, &mut VecDeque::new(), 0, 7, None);
    assert!(world.timing.replay_pending.take_camera().is_none());
    world
        .timing.replay_pending
        .flush_owned(2, &mut VecDeque::new(), 0, 7, None);
    assert_eq!(world.timing.replay_pending.take_camera(), Some(pose(7, 100.0)));
    // Moving the actual GameLogic moves the open reader, with no frame callback rebind.
    let mut installed_world = world;
    installed_world.timing.replay_pending.clear();
    installed_world
        .timing.replay_pending
        .flush_owned(4, &mut VecDeque::new(), 0, 7, None);
    assert_eq!(
        installed_world.timing.replay_pending.take_camera(),
        Some(pose(7, 110.0))
    );
    assert_eq!(
        installed_world.timing.replay_pending.recorder_owned().get_mode(),
        game_engine::common::recorder::RecorderMode::Playback
    );
    assert!(
        matches!(installed_world.timing.replay_pending.take_lifecycle_messages_owned().as_slice(), [message] if matches!(message.get_type(), GameMessageType::ClearGameData))
    );
}

#[cfg(feature = "game_client")]
#[test]
fn real_playback_seeds_receiving_streams_without_mutating_peer() {
    let directory = tempfile::tempdir().unwrap();
    let owner = inputs(directory.path(), "Maps/Replay.map", 0x1234_5678);
    let mut writer = ReplayPendingState::default();
    writer.reset_recorder_owned(owner.clone());
    let filename = write_file(&mut writer, 7, 100.0);

    let mut world = GameLogic::new();
    let mut peer = GameLogic::new();
    world.seed_fx_random(91);
    peer.seed_fx_random(73);
    peer.set_logic_random_seed(73);
    let peer_client = peer.view.session_view.client_random.seed_words();
    let peer_audio = peer.view.session_view.audio_random.seed_words();
    let peer_logic = peer.timing.logic_random.seed_words();
    world.timing.replay_pending.reset_recorder_owned(owner.clone());
    assert_eq!(world.playback_replay_owned(filename.clone()).unwrap(), (true, Some(0x1234_5678)));

    let mut expected = game_engine::common::random_value::RandomState::default();
    expected.seed_random(0x1234_5678);
    assert_eq!(world.view.session_view.client_random.seed_words(), expected.seed_words());
    assert_eq!(world.view.session_view.audio_random.seed_words(), expected.seed_words());
    assert_eq!(world.timing.logic_random.seed_words(), expected.seed_words());
    let mut menu_world = GameLogic::new();
    menu_world.timing.replay_pending.reset_recorder_owned(owner);
    let admission = menu_world.timing.replay_pending.prepare_playback_owned(filename, false);
    assert_eq!(menu_world.admit_prepared_replay_owned(admission).unwrap(), (true, Some(0x1234_5678)));
    assert_eq!(menu_world.view.session_view.client_random.seed_words(), expected.seed_words());
    assert_eq!(menu_world.view.session_view.audio_random.seed_words(), expected.seed_words());
    let _ = world.view.session_view.client_random.next_u32();
    let _ = world.view.session_view.audio_random.next_u32();
    let client_continuation = world.view.session_view.client_random.seed_words();
    let audio_continuation = world.view.session_view.audio_random.seed_words();
    world.reset();
    assert_eq!(world.view.session_view.client_random.seed_words(), client_continuation);
    assert_eq!(world.view.session_view.audio_random.seed_words(), audio_continuation);
    assert_eq!(peer.view.session_view.client_random.seed_words(), peer_client);
    assert_eq!(peer.view.session_view.audio_random.seed_words(), peer_audio);
    assert_eq!(peer.timing.logic_random.seed_words(), peer_logic);
}

#[test]
fn two_world_recorders_do_not_rebind_each_other_on_reset_or_failed_header() {
    let directory = tempfile::tempdir().unwrap();
    let a_inputs = inputs(&directory.path().join("A"), "Maps\\A\\A.map", 37);
    let b_inputs = inputs(&directory.path().join("B"), "Maps\\B\\B.map", 91);
    let mut a = ReplayPendingState::default();
    let mut b = ReplayPendingState::default();
    a.reset_recorder_owned(a_inputs.clone());
    b.reset_recorder_owned(b_inputs.clone());
    let a_file = write_file(&mut a, 7, 100.0);
    let b_file = write_file(&mut b, 7, 900.0);
    a.reset_recorder_owned(a_inputs);
    b.reset_recorder_owned(b_inputs.clone());
    assert!(a.playback_file_owned(a_file, false).unwrap());
    assert!(b.playback_file_owned(b_file, false).unwrap());
    a.take_lifecycle_messages_owned();
    b.take_lifecycle_messages_owned();
    a.flush_owned(0, &mut VecDeque::new(), 0, 7, None);
    b.flush_owned(0, &mut VecDeque::new(), 0, 7, None);
    a.flush_owned(2, &mut VecDeque::new(), 0, 7, None);
    b.flush_owned(2, &mut VecDeque::new(), 0, 7, None);
    assert_eq!(a.take_camera(), Some(pose(7, 100.0)));
    assert_eq!(b.take_camera(), Some(pose(7, 900.0)));
    b.reset_recorder_owned(b_inputs.clone());
    std::fs::write(b_inputs.replay_directory.join("invalid.rep"), b"BADREP").unwrap();
    assert!(!b.playback_file_owned("invalid.rep".into(), false).unwrap());
    assert!(b.take_lifecycle_messages_owned().is_empty());
    b.stop_playback_owned();
    b.reset_recorder_owned(b_inputs);
    drop(b);
    a.flush_owned(4, &mut VecDeque::new(), 0, 7, None);
    assert_eq!(a.take_camera(), Some(pose(7, 110.0)));
    assert_eq!(a.recorder_owned().get_game_info().map, "Maps\\A\\A.map");
}

#[test]
fn receiving_playback_continuation_clears_actual_world_before_mode_or_header_admission() {
    let directory = tempfile::tempdir().unwrap();
    let owner = inputs(directory.path(), "Maps/BeforeClear.map", 37);
    std::fs::create_dir_all(&owner.replay_directory).unwrap();
    let mut world = GameLogic::new();
    world.timing.replay_pending.reset_recorder_owned(owner.clone());
    world.admit_object_ini_sources([("ReplayFixture.ini".into(), "Object USA_Ranger\n KindOf = INFANTRY SELECTABLE\n Body = ActiveBody Body\n  MaxHealth = 100\n  InitialHealth = 100\n End\nEnd\n".into())]).unwrap();
    world.start_new_game_for_restore(GameMode::Skirmish).unwrap();
    // Restore-mode startup deliberately leaves player admission to its caller.
    // This old match needs an actual non-neutral owner for factory creation.
    world.add_player(crate::game_logic::Player::new(0, Team::USA, "ReplayFixture", true));
    world.force_map_loaded_for_path_test(true);
    let unit = world
        .create_object_for_player("USA_Ranger", 0, Vec3::ZERO)
        .expect("actual receiving factory must create old-world object");
    assert!(world.get_object(unit).is_some());
    assert!(world.isInGame());
    // The file does not exist yet: preparation cannot perform header I/O.
    let admission = world
        .timing.replay_pending
        .prepare_playback_owned("after-clear.rep".into(), true);
    assert!(admission.requires_clear());
    assert_eq!(
        world.timing.replay_pending.recorder_owned().get_mode(),
        game_engine::common::recorder::RecorderMode::None,
        "Playback mode/header admission must not precede source clearGameData"
    );
    assert!(
        world.isInGame(),
        "preparation must release a continuation before clearing its receiver"
    );
    world.clearGameData();
    world
        .timing.replay_pending
        .reset_recorder_for_match_owned(String::new(), world.timing.logic_base_seed);
    assert!(!world.isInGame());
    assert!(world.get_current_map_name().is_empty());
    assert!(
        world.get_object(unit).is_none(),
        "actual clear must remove the old-world object before header admission"
    );
    // This is the real failed-header path after the actual world was cleared.
    std::fs::write(owner.replay_directory.join("after-clear.rep"), b"BADREP").unwrap();
    assert!(
        !world
            .timing.replay_pending
            .admit_prepared_playback_owned(admission)
            .unwrap()
    );
    assert!(
        !world.isInGame(),
        "failed admission cannot restore the old running world"
    );
    assert!(world.get_current_map_name().is_empty());
    assert!(
        world.get_object(unit).is_none(),
        "actual clear must remove the old-world object before header admission"
    );
    assert_eq!(
        world.timing.replay_pending.recorder_owned().get_mode(),
        game_engine::common::recorder::RecorderMode::Playback
    );
    assert!(
        world
            .timing.replay_pending
            .take_lifecycle_messages_owned()
            .is_empty(),
        "clear already executed synchronously, never enqueue another late reset"
    );
}

#[test]
fn recorded_missing_map_cannot_admit_a_different_match() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "recorded_missing_map_cannot_admit_a_different_match",
        || {
            let directory = tempfile::tempdir().unwrap();
            let missing = "Maps\\MissingRecordedMission\\MissingRecordedMission.map".to_string();
            let policy = inputs(directory.path(), &missing, 37);
            let mut writer = ReplayPendingState::default();
            writer.reset_recorder_owned(policy.clone());
            let filename = write_file(&mut writer, 0, 100.0);
            let mut receiver = GameLogic::new();
            receiver.timing.replay_pending.reset_recorder_owned(policy);
            assert!(
                receiver
                    .timing.replay_pending
                    .playback_file_owned(filename, false)
                    .unwrap()
            );
            let requested = receiver
                .timing.replay_pending
                .recorder_owned()
                .get_game_info()
                .map
                .clone();
            assert_eq!(requested, missing);
            receiver.admit_object_ini_sources(std::iter::empty()).unwrap();
            receiver.start_new_game_with_recorder_payload(GameMode::Replay, 1, 0, 30).unwrap();
            assert_eq!(
                receiver.load_recorded_map_with_progress(&requested, |_, _| {}),
                None
            );
            assert!(
                !receiver.isInGame(),
                "missing recorded map cannot become a playable default match"
            );
            assert_eq!(
                receiver.timing.replay_pending.recorder_owned().get_game_info().map,
                missing
            );
            assert!(receiver.timing.replay_pending.recorder_owned().is_playback());
        },
    );
}

#[test]
fn actual_shell_and_match_clear_before_valid_or_failed_replay_header() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "actual_shell_and_match_clear_before_valid_or_failed_replay_header",
        || {
            let directory = tempfile::tempdir().unwrap();
            let policy = inputs(directory.path(), "Maps/ReceivingReplay.map", 37);
            let mut writer = ReplayPendingState::default();
            writer.reset_recorder_owned(policy.clone());
            let valid = write_file(&mut writer, 0, 100.0);
            let invalid = policy.replay_directory.join("invalid.rep");
            std::fs::write(&invalid, b"BADREP").unwrap();
            for mode in [GameMode::Shell, GameMode::Skirmish] {
                for (filename, expected) in [
                    (valid.clone(), true),
                    (invalid.to_string_lossy().into_owned(), false),
                ] {
                    let mut world = GameLogic::new();
                    world.timing.replay_pending.reset_recorder_owned(policy.clone());
                    world.admit_object_ini_sources(std::iter::empty()).unwrap();
                    world.start_new_game_for_restore(mode).unwrap();
                    // In particular Shell is active for source clear although no map is loaded.
                    assert_ne!(world.game_mode(), GameMode::None);
                    let active = world.game_mode() != GameMode::None;
                    let token = world
                        .timing.replay_pending
                        .prepare_playback_owned(filename, active);
                    assert!(token.requires_clear());
                    assert!(!world.timing.replay_pending.recorder_owned().is_playback());
                    world.clearGameData();
                    world
                        .timing.replay_pending
                        .reset_recorder_for_match_owned(String::new(), world.timing.logic_base_seed);
                    assert_eq!(world.game_mode(), GameMode::None);
                    let admitted = world
                        .timing.replay_pending
                        .admit_prepared_playback_owned(token)
                        .unwrap();
                    assert_eq!(admitted, expected);
                    assert_eq!(
                        world.game_mode(),
                        GameMode::None,
                        "header admission cannot start or resurrect a world"
                    );
                    assert!(!world.isInGame());
                    let lifecycle = world.timing.replay_pending.take_lifecycle_messages_owned();
                    assert_eq!(lifecycle.len(), usize::from(expected));
                    if expected {
                        assert!(matches!(lifecycle[0].get_type(), GameMessageType::NewGame));
                    }
                    assert!(world.timing.replay_pending.recorder_owned().is_playback());
                }
            }
        },
    );
}

#[test]
fn receiving_freeze_peek_preserves_batch_order_and_reset_clears_pending_input() {
    let mut state = ReplayPendingState::default();
    state
        .receive_client_messages(vec![
            GameMessage::new(GameMessageType::ClearGameData),
            GameMessage::new(GameMessageType::NewGame),
        ]);
    assert!(state.receiving_clear_command_pending());
    assert!(state.receiving_clear_command_pending());
    let messages = state.take_incoming();
    assert_eq!(messages.len(), 2);
    assert!(matches!(
        messages[0].get_type(),
        GameMessageType::ClearGameData
    ));
    assert!(matches!(messages[1].get_type(), GameMessageType::NewGame));
    assert!(state.take_incoming().is_empty());
    state
        .receive_client_messages(vec![GameMessage::new(GameMessageType::ClearGameData)]);
    assert!(state.receiving_clear_command_pending());
    state.clear();
    assert!(!state.receiving_clear_command_pending());
    assert!(state.take_incoming().is_empty());
}

#[test]
fn replay_production_uses_issuing_players_selection_at_dispatch() {
    use crate::game_logic::{Player, Team};
    let mut world = GameLogic::new();
    for (id, center) in [(0, 263), (1, 265)] {
        let mut player = Player::new(id, Team::USA, "Producer", id == 0);
        player.selected_objects = vec![ObjectId(center)];
        world.add_player(player);
    }
    let production = GameMessage::with_player(GameMessageType::QueueUnitCreate(2665, 1), 1);
    let commands = world.dispatch_admitted_message_owned(&production);
    assert_eq!(commands[0].selected_units, vec![ObjectId(265)]);
    world.get_player_mut(1).unwrap().selected_objects.clear();
    assert!(world.dispatch_admitted_message_owned(&production)[0].selected_units.is_empty());
}

#[test]
fn replay_production_round_trips_catalog_template_id_across_worlds() {
    fn load_world() -> GameLogic {
        let mut world = GameLogic::new();
        world
            .admit_object_ini_sources([(
                "production.ini".to_owned(),
                "Object AmericaVehicleDozer\nKindOf = VEHICLE\nBody = ActiveBody BodyTag\nMaxHealth = 40\nInitialHealth = 40\nEnd\nEnd\n".to_owned(),
            )])
            .unwrap();
        world
    }
    let mut writer = load_world();
    let mut reader = load_world();
    let id = writer
        .definitions.object_content.receiving_module_content
        .as_ref()
        .unwrap()
        .master_template("AmericaVehicleDozer")
        .unwrap()
        .template_id();
    let command = GameCommand {
        command_type: CommandType::QueueUnitCreate {
            template_name: "AmericaVehicleDozer".to_owned(),
            quantity: 1,
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::UNIX_EPOCH,
        selected_units: vec![ObjectId(263)],
        modifier_keys: ModifierKeys::default(),
    };
    writer.queue_command(command);
    let message = writer.timing.replay_pending.recorded_messages.pop().unwrap();
    assert_eq!(message.get_type(), &GameMessageType::QueueUnitCreate(u32::from(id), 1));
    let commands = reader.dispatch_admitted_message_owned(&message);
    assert!(matches!(
        &commands[0].command_type,
        CommandType::QueueUnitCreate { template_name, quantity: 1 }
            if template_name == "AmericaVehicleDozer"
    ));
}

#[test]
fn replay_ai_power_uses_loaded_template_and_original_caster() {
    let mut world = GameLogic::new();
    let mut content = crate::assets::ReceivingObjectContent::from_sources([]).unwrap();
    content.admit_command_source(
        "SpecialPower SpecialPowerSpySatellite\nReloadTime = 3000\nEnd\n",
    ).unwrap();
    world.admit_receiving_module_content(content).unwrap();
    let command = GameCommand {
        command_type: CommandType::DoSpecialPower {
            power_type: SpecialPowerType::SpySatellite,
            target: PowerTarget::Location(Vec3::new(30., 0., 48.)),
        },
        player_id: 1,
        selected_units: vec![ObjectId(265)],
        command_id: 0,
        timestamp: std::time::UNIX_EPOCH,
        modifier_keys: ModifierKeys::default(),
    };
    world.queue_command(command);
    let message = world.timing.replay_pending.recorded_messages.pop().unwrap();
    let decoded = world.dispatch_admitted_message_owned(&message);
    assert_eq!(decoded[0].selected_units, [ObjectId(265)]);
    assert!(matches!(&decoded[0].command_type, CommandType::DoSpecialPowerWithMetadata {
        power_type: SpecialPowerType::SpySatellite, source_object_id: 265, ..
    }));
}

#[cfg(feature = "game_client")]
#[test]
fn replay_seek_reopens_without_disturbing_the_visible_reader() {
    let directory = tempfile::tempdir().unwrap();
    let owner = inputs(directory.path(), "Maps/Rewind.map", 73);
    let mut writer = ReplayPendingState::default();
    writer.reset_recorder_owned(owner.clone());
    let filename = write_file(&mut writer, 7, 100.0);
    let mut live = ReplayPendingState::default();
    live.reset_recorder_owned(owner.clone());
    assert!(live.playback_file_owned(filename.clone(), false).unwrap());
    assert_eq!(live.recorder_owned().current_replay_frame_count(), 4);
    live.take_lifecycle_messages_owned();
    live.flush_owned(0, &mut VecDeque::new(), 0, 7, None);
    live.flush_owned(2, &mut VecDeque::new(), 0, 7, None);
    assert_eq!(live.take_camera(), Some(pose(7, 100.0)));
    let mut rewind = live.reopen_for_seek().unwrap();
    assert!(live.take_lifecycle_messages_owned().is_empty());
    assert!(
        matches!(rewind.take_lifecycle_messages_owned().as_slice(), [message]
        if matches!(message.get_type(), GameMessageType::NewGame))
    );
    rewind.flush_owned(0, &mut VecDeque::new(), 0, 7, None);
    rewind.flush_owned(2, &mut VecDeque::new(), 0, 7, None);
    assert_eq!(rewind.take_camera(), Some(pose(7, 100.0)));
    std::fs::remove_file(owner.replay_directory.join(filename)).unwrap();
    assert!(live.reopen_for_seek().is_err());
    live.flush_owned(4, &mut VecDeque::new(), 0, 7, None);
    assert_eq!(live.take_camera(), Some(pose(7, 110.0)));
    live.reset_recorder_owned(owner);
    assert_eq!(live.recorder_owned().current_replay_frame_count(), 0);
    assert_eq!(live.recorder_owned().get_current_replay_filename(), "");
}

#[cfg(gpui_menu_native)]
#[test]
fn replay_indexing_scans_a_second_file_handle_without_moving_visible_camera() {
    let directory = tempfile::tempdir().unwrap();
    let owner = inputs(directory.path(), "Maps/Index.map", 37);
    let mut writer = ReplayPendingState::default();
    writer.reset_recorder_owned(owner.clone());
    let filename = write_file(&mut writer, 7, 100.);
    let mut live = ReplayPendingState::default();
    live.reset_recorder_owned(owner);
    assert!(live.playback_file_owned(filename, false).unwrap());
    live.take_lifecycle_messages_owned();
    let mut index = live.replay_index_reader().unwrap();
    let mut cameras = Vec::new();
    for frame in 0..=4 {
        index.update_owned(frame, &[]);
        for message in index.drain_pending_commands() {
            if matches!(message.get_type(), GameMessageType::SetReplayCamera(..)) {
                cameras.push((frame, message.get_player_index()));
            }
        }
    }
    assert_eq!(cameras, [(2, 7), (4, 7)]);
    assert!(live.take_camera().is_none());
    assert!(live.take_lifecycle_messages_owned().is_empty());
    live.flush_owned(0, &mut VecDeque::new(), 0, 7, None);
    live.flush_owned(2, &mut VecDeque::new(), 0, 7, None);
    assert_eq!(live.take_camera(), Some(pose(7, 100.)));
}
