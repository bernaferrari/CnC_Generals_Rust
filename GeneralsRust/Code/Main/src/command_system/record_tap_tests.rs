//! Host recorder and replay regressions through live command boundaries.

use super::*;

use game_engine::common::recorder::{Recorder, RecorderOwnerInputs};

fn recording(directory: &std::path::Path, map: &str) -> (ReplayPendingState, RecorderOwnerInputs) {
    let inputs = RecorderOwnerInputs {
        map: map.into(),
        seed: 17,
        replay_directory: directory.join("Replays"),
        exe_crc: 0,
        ini_crc: 0,
        save_stats: false,
        stats_directory: directory.join("Stats"),
    };
    let mut state = ReplayPendingState::default();
    state.reset_recorder_owned(inputs.clone());
    state.record_new_game_owned(GameMode::Skirmish, Default::default(), inputs.seed, 1, 0, 30);
    assert!(state.logic_crc_due_owned(0));
    state.flush_owned(0, &mut VecDeque::new(), 0, 2, None);
    assert!(state.recorder_owned().is_recording());
    (state, inputs)
}

fn read_recording(
    state: &mut ReplayPendingState,
    inputs: RecorderOwnerInputs,
    last_frame: u32,
) -> Vec<GameMessage> {
    let recorder = state.recorder_owned();
    let filename = format!(
        "{}{}",
        recorder.last_replay_filename(),
        recorder.replay_extension()
    );
    state.stop_recording_owned();
    let mut reader = Recorder::new_owned(inputs);
    assert!(reader.playback_file_owned(filename, false).unwrap());
    reader.drain_pending_commands(); // Playback admission contributes its own NewGame.
    // Recorder advances only on exact frame matches. Consume and check the
    // initial checksum separately so callers see the orders issued after setup.
    reader.update_owned(0, &[]);
    assert!(matches!(
        reader.drain_pending_commands().as_slice(),
        [message] if matches!(message.get_type(), GameMessageType::LogicCRC(0))
            && message.get_player_index() == 2
    ));
    let mut played = Vec::new();
    for frame in 1..=last_frame {
        reader.update_owned(frame, &[]);
        played.extend(reader.drain_pending_commands());
    }
    played
}

fn move_command(destination: Vec3, player_id: u32) -> GameCommand {
    GameCommand {
        command_type: CommandType::MoveTo {
            destination,
            waypoints: Vec::new(),
        },
        player_id,
        command_id: 7,
        timestamp: SystemTime::now(),
        selected_units: vec![ObjectId(11)],
        modifier_keys: ModifierKeys::default(),
    }
}

#[test]
fn detached_command_processors_record_each_order_to_the_driving_world() {
    let mut first = GameLogic::new();
    let mut second = GameLogic::new();
    let mut first_commands = CommandSystem::new();
    let mut second_commands = CommandSystem::new();
    first_commands.queue_immediate_command(CommandType::Stop, &[], 3, ModifierKeys::default());
    second_commands.queue_command(move_command(Vec3::new(7.0, 0.0, 9.0), 4));

    first.with_own_services(|| {
        assert_eq!(second_commands.process_commands(&mut second).len(), 1);
    });
    assert!(first.timing.replay_pending.recorded_messages.is_empty());
    assert!(matches!(
        second.timing.replay_pending.recorded_messages.as_slice(),
        [message] if message.get_player_index() == 4
            && matches!(message.get_type(), GameMessageType::DoMoveTo(_))
    ));
    second.with_own_services(|| {
        assert_eq!(first_commands.process_commands(&mut first).len(), 1);
        assert!(first_commands.process_commands(&mut first).is_empty());
    });
    assert!(matches!(
        first.timing.replay_pending.recorded_messages.as_slice(),
        [message] if message.get_player_index() == 3
            && matches!(message.get_type(), GameMessageType::DoStop)
    ));
    assert_eq!(second.timing.replay_pending.recorded_messages.len(), 1);
}

#[test]
fn host_move_round_trips_to_do_move_to() {
    // C++ Recorder.cpp:455-492 writes network messages from TheCommandList.
    let command = move_command(Vec3::new(12.0, 0.0, -4.0), 3);
    let message = game_command_to_message(&command).expect("move must be a network message");
    assert!(matches!(
        message.get_type(),
        GameMessageType::DoMoveTo(coord) if (coord.x - 12.0).abs() < f32::EPSILON
    ));
    assert_eq!(message.get_player_index(), 3);

    let restored = game_message_to_host_command(&message).expect("playback must restore MoveTo");
    match restored.command_type {
        CommandType::MoveTo { destination, .. } => {
            assert!((destination.x - 12.0).abs() < f32::EPSILON);
            assert!((destination.z + 4.0).abs() < f32::EPSILON);
        }
        other => panic!("expected MoveTo, got {other:?}"),
    }
    assert_eq!(restored.player_id, 3);
}

#[test]
fn special_power_construction_confirmation_keeps_cpp_message_metadata() {
    let command = GameCommand {
        command_type: CommandType::DoSpecialPowerWithMetadata {
            power_type: SpecialPowerType::SuperweaponNeutronMissile,
            special_power_name: "SupW_SuperweaponNeutronMissile".into(),
            command_button_name: "GLA_Command_SneakAttack".into(),
            options_bits: 0x24,
            source_object_id: 71,
            target: PowerTarget::LocationFacing {
                pos: Vec3::new(12.0, 3.0, -4.0),
                angle: 0.75,
            },
        },
        player_id: 2,
        command_id: 7,
        timestamp: SystemTime::now(),
        selected_units: vec![ObjectId(71)],
        modifier_keys: ModifierKeys::default(),
    };
    let message = game_command_to_message(&command)
        .expect("a confirmed construct power is a recorded gameplay command");
    assert!(matches!(
        message.get_type(),
        GameMessageType::DoSpecialPowerAtLocation(power, _, angle, in_way, options, source)
            if resolve_name(*power) == "SupW_SuperweaponNeutronMissile"
                && (*angle - 0.75).abs() < f32::EPSILON
                && *in_way == 0
                && *options == 0x24
                && *source == 71
    ));
    let replay = game_message_to_host_command(&message).expect("C++ message replays");
    match replay.command_type {
        CommandType::DoSpecialPowerWithMetadata {
            special_power_name,
            options_bits,
            source_object_id,
            target: PowerTarget::LocationFacing { pos, angle },
            ..
        } => {
            assert_eq!(special_power_name, "SupW_SuperweaponNeutronMissile");
            assert_eq!(options_bits, 0x24);
            assert_eq!(source_object_id, 71);
            assert_eq!(pos, Vec3::new(12.0, 3.0, -4.0));
            assert_eq!(angle, 0.75);
        }
        other => panic!("expected metadata-bearing construct power, got {other:?}"),
    }
}

#[test]
fn unknown_host_command_is_fail_closed() {
    let command = GameCommand {
        command_type: CommandType::Invalid,
        player_id: 0,
        command_id: 1,
        timestamp: SystemTime::now(),
        selected_units: Vec::new(),
        modifier_keys: ModifierKeys::default(),
    };
    assert!(game_command_to_message(&command).is_none());
}

#[test]
fn new_game_skirmish_code_matches_cpp() {
    assert_eq!(game_mode_to_new_game_code(GameMode::Skirmish), 2);
    assert_eq!(game_mode_to_new_game_code(GameMode::SinglePlayer), 0);
    assert_eq!(game_mode_to_new_game_code(GameMode::Shell), 4);
}

#[test]
fn set_replay_camera_message_uses_cpp_argument_layout() {
    let mut state = ReplayPendingState::default();
    state.record_camera_owned(ReplayCameraPose {
        pos: Vec3::new(8.0, 1.0, 3.0),
        yaw: 0.25,
        pitch: 0.5,
        zoom: 1.5,
        cursor: 4,
        pixel: (12, 34),
        player_index: 2,
    });
    let camera = state
        .recorded_messages
        .iter()
        .rev()
        .find(|msg| matches!(msg.get_type(), GameMessageType::SetReplayCamera(..)))
        .expect("tap must append MSG_SET_REPLAY_CAMERA");
    match camera.get_argument(0) {
        Some(GameMessageArgumentType::Location(coord)) => {
            assert!((coord.x - 8.0).abs() < f32::EPSILON);
        }
        other => panic!("expected location, got {other:?}"),
    }
    match camera.get_argument(1) {
        Some(GameMessageArgumentType::Real(yaw)) => {
            assert!((yaw - 0.25).abs() < f32::EPSILON);
        }
        other => panic!("expected yaw, got {other:?}"),
    }
    match camera.get_argument(2) {
        Some(GameMessageArgumentType::Real(pitch)) => {
            assert!((pitch - 0.5).abs() < f32::EPSILON);
        }
        other => panic!("expected pitch, got {other:?}"),
    }
    match camera.get_argument(3) {
        Some(GameMessageArgumentType::Real(zoom)) => {
            assert!((zoom - 1.5).abs() < f32::EPSILON);
        }
        other => panic!("expected zoom, got {other:?}"),
    }
    match camera.get_argument(4) {
        Some(GameMessageArgumentType::Integer(cursor)) => assert_eq!(*cursor, 4),
        other => panic!("expected cursor int, got {other:?}"),
    }
    match camera.get_argument(5) {
        Some(GameMessageArgumentType::Pixel(pixel)) => {
            assert_eq!(pixel.x, 12);
            assert_eq!(pixel.y, 34);
        }
        other => panic!("expected pixel, got {other:?}"),
    }
    assert_eq!(camera.get_player_index(), 2);
}

fn host_command(command_type: CommandType) -> GameCommand {
    GameCommand {
        command_type,
        player_id: 2,
        command_id: 1,
        timestamp: SystemTime::now(),
        selected_units: vec![ObjectId(9)],
        modifier_keys: ModifierKeys::default(),
    }
}

#[test]
fn dozer_construct_round_trips_through_replay_tap() {
    // C++ Recorder.cpp:488-492 writes MSG_DOZER_CONSTRUCT from TheCommandList.
    let command = host_command(CommandType::DozerConstruct {
        template_name: "AmericaBarracks".to_string(),
        location: Vec3::new(40.0, 0.0, 8.0),
        orientation: 1.25,
    });
    let message = game_command_to_message(&command).expect("dozer construct must record");
    assert!(matches!(
        message.get_type(),
        GameMessageType::DozerConstruct(_, coord, angle)
            if (coord.x - 40.0).abs() < f32::EPSILON && (*angle - 1.25).abs() < f32::EPSILON
    ));
    match game_message_to_host_command(&message)
        .expect("playback must restore DozerConstruct")
        .command_type
    {
        CommandType::DozerConstruct {
            template_name,
            location,
            orientation,
        } => {
            assert_eq!(template_name, "AmericaBarracks");
            assert!((location.z - 8.0).abs() < f32::EPSILON);
            assert!((orientation - 1.25).abs() < f32::EPSILON);
        }
        other => panic!("expected DozerConstruct, got {other:?}"),
    }
}

#[test]
fn queue_unit_and_special_power_round_trip() {
    // C++ MessageStream.h:462-584 includes queue unit + special power network IDs.
    let queue = host_command(CommandType::QueueUnitCreate {
        template_name: "AmericaInfantryRanger".to_string(),
        quantity: 3,
    });
    let queue_msg = game_command_to_message(&queue).expect("queue unit must record");
    match game_message_to_host_command(&queue_msg)
        .expect("playback must restore QueueUnitCreate")
        .command_type
    {
        CommandType::QueueUnitCreate {
            template_name,
            quantity,
        } => {
            assert_eq!(template_name, "AmericaInfantryRanger");
            assert_eq!(quantity, 3);
        }
        other => panic!("expected QueueUnitCreate, got {other:?}"),
    }

    let power = host_command(CommandType::DoSpecialPower {
        power_type: SpecialPowerType::ParticleCannon,
        target: PowerTarget::Location(Vec3::new(15.0, 0.0, 4.0)),
    });
    let power_msg = game_command_to_message(&power).expect("special power must record");
    match game_message_to_host_command(&power_msg)
        .expect("playback must restore DoSpecialPower")
        .command_type
    {
        CommandType::DoSpecialPowerWithMetadata {
            power_type, target, ..
        } => {
            assert_eq!(power_type, SpecialPowerType::ParticleCannon);
            match target {
                PowerTarget::Location(pos) => {
                    assert!((pos.x - 15.0).abs() < f32::EPSILON);
                }
                other => panic!("expected location target, got {other:?}"),
            }
        }
        other => panic!("expected DoSpecialPowerWithMetadata, got {other:?}"),
    }
}

#[test]
fn special_power_location_facing_round_trip() {
    let power = host_command(CommandType::DoSpecialPower {
        power_type: SpecialPowerType::SneakAttack,
        target: PowerTarget::LocationFacing {
            pos: Vec3::new(15.0, 0.0, 4.0),
            angle: 1.25,
        },
    });
    let power_msg = game_command_to_message(&power).expect("facing special must record");
    match game_message_to_host_command(&power_msg)
        .expect("playback must restore facing")
        .command_type
    {
        CommandType::DoSpecialPowerWithMetadata {
            power_type, target, ..
        } => {
            assert_eq!(power_type, SpecialPowerType::SneakAttack);
            assert!((target.location_pos().unwrap().x - 15.0).abs() < f32::EPSILON);
            assert!((target.location_angle() - 1.25).abs() < 1.0e-5);
        }
        other => panic!("expected DoSpecialPowerWithMetadata, got {other:?}"),
    }
}

#[test]
fn replay_new_game_retains_arguments_at_the_receiving_boundary() {
    let mut state = ReplayPendingState::default();
    let mut message = GameMessage::new(GameMessageType::NewGame);
    for value in [3, 2, 10, 45] {
        message.append_integer_argument(value);
    }
    apply_replay_messages(&mut state, &[message]);
    let commands = state.take_lifecycle_messages_owned();
    let [start] = commands.as_slice() else {
        panic!("expected one NewGame")
    };
    assert!(matches!(start.get_type(), GameMessageType::NewGame));
    for (index, value) in [3, 2, 10, 45].into_iter().enumerate() {
        assert!(
            matches!(start.get_argument(index), Some(GameMessageArgumentType::Integer(actual)) if *actual == value)
        );
    }
    assert!(state.take_lifecycle_messages_owned().is_empty());
}

#[test]
fn tap_create_team_slot_records_object_ids() {
    let mut state = ReplayPendingState::default();
    state.record_team_slot_owned(2, 3, TeamSlotAction::Create(&[ObjectId(11), ObjectId(12)]));
    let [team] = state.recorded_messages.as_slice() else {
        panic!("expected one team message")
    };
    assert!(matches!(
        team.get_type(),
        GameMessageType::CreateTeamSlot(3)
    ));
    assert_eq!(team.get_player_index(), 2);
    assert_eq!(
        object_ids_from_message(team),
        vec![ObjectId(11), ObjectId(12)]
    );
}

#[test]
fn recorded_team_slot_actions_replay_with_the_original_player_and_selection() {
    let mut recording = ReplayPendingState::default();
    let ids = [ObjectId(11), ObjectId(12)];
    recording.record_team_slot_owned(4, 3, TeamSlotAction::Create(&ids));
    recording.record_team_slot_owned(4, 3, TeamSlotAction::Select);
    recording.record_team_slot_owned(4, 3, TeamSlotAction::Add);

    let mut replay = ReplayPendingState::default();
    apply_replay_messages(&mut replay, &recording.recorded_messages);
    assert_eq!(
        replay.take_team_ops(),
        [
            ReplayTeamOp::Create {
                player_index: 4,
                slot: 3,
                ids: ids.into()
            },
            ReplayTeamOp::Select {
                player_index: 4,
                slot: 3
            },
            ReplayTeamOp::Add {
                player_index: 4,
                slot: 3
            },
        ]
    );
}

#[test]
fn playback_move_queues_observer_selection_remirror() {
    // C++ GameLogicDispatch.cpp:1970-1984 remirrors after every network command.
    let mut state = ReplayPendingState::default();
    let message =
        GameMessage::with_player(GameMessageType::DoMoveTo(Coord3D::new(4.0, 0.0, 1.0)), 4);
    apply_replay_messages(&mut state, &[message]);
    assert_eq!(state.take_selection_remirror(), vec![4]);
}

#[test]
fn replay_handoffs_are_isolated_between_game_instances() {
    let mut first = ReplayPendingState::default();
    let mut second = ReplayPendingState::default();
    for (state, player) in [(&mut first, 4), (&mut second, 7)] {
        state.receive_client_messages(vec![GameMessage::with_player(
            GameMessageType::DoMoveTo(Coord3D::new(4.0, 0.0, 1.0)),
            player,
        )]);
    }
    let mut first_orders = VecDeque::new();
    first.flush_owned(100, &mut first_orders, 0, 4, None);
    assert_eq!(first_orders[0].player_id, 4);
    assert_eq!(first.take_selection_remirror(), vec![4]);
    assert_eq!(first.last_recorder_update_frame, Some(100));
    assert!(second.take_selection_remirror().is_empty());
    assert_eq!(second.last_recorder_update_frame, None);
    first.clear();
    assert!(first.take_incoming().is_empty());
    assert_eq!(first.last_recorder_update_frame, None);
    let mut second_orders = VecDeque::new();
    second.flush_owned(30, &mut second_orders, 0, 7, None);
    assert_eq!(second_orders[0].player_id, 7);
    assert_eq!(second.last_recorder_update_frame, Some(30));
}

#[test]
fn set_replay_camera_does_not_queue_selection_remirror() {
    let mut state = ReplayPendingState::default();
    let pose = ReplayCameraPose {
        pos: Vec3::new(1.0, 2.0, 3.0),
        yaw: 0.0,
        pitch: 0.0,
        zoom: 1.0,
        cursor: 0,
        pixel: (0, 0),
        player_index: 3,
    };
    state.record_camera_owned(pose);
    let messages = std::mem::take(&mut state.recorded_messages);
    apply_replay_messages(&mut state, &messages);
    assert!(state.take_selection_remirror().is_empty());
    assert_eq!(state.take_camera(), Some(pose));
}

#[test]
fn live_host_posts_logic_crc_every_replay_interval() {
    let directory = tempfile::tempdir().unwrap();
    let (mut state, inputs) = recording(directory.path(), "Maps/CrcInterval.map");
    let mut queue = VecDeque::new();
    // recording() already flushed frame zero.
    assert!(!state.logic_crc_due_owned(0));
    assert!(state.logic_crc_due_owned(100));
    assert!(!state.logic_crc_due_owned(99));
    assert!(!state.logic_crc_due_owned(101));
    for (frame, crc) in [(99, 1), (100, 0xABCD_0001), (101, 2)] {
        state.flush_owned(frame, &mut queue, crc, 2, None);
        assert!(!state.logic_crc_due_owned(frame));
    }
    let played = read_recording(&mut state, inputs, 101);
    let checks: Vec<_> = played
        .iter()
        .filter_map(|message| match message.get_type() {
            GameMessageType::LogicCRC(crc) => Some((*crc, message)),
            _ => None,
        })
        .collect();
    let [(crc, message)] = checks.as_slice() else {
        panic!("expected one CRC")
    };
    assert_eq!(*crc, 0xABCD_0001);
    assert!(matches!(
        message.get_argument(0),
        Some(GameMessageArgumentType::Boolean(false))
    ));
}

#[test]
fn logic_crc_post_records_supplied_owner_state_unchanged() {
    // GameLogic.cpp:3636-3652 emits the checksum without hashing it again.
    let directory = tempfile::tempdir().unwrap();
    let (mut state, inputs) = recording(directory.path(), "Maps/CrcValue.map");
    state.flush_owned(100, &mut VecDeque::new(), 0xABCD_0001, 2, None);
    state.flush_owned(100, &mut VecDeque::new(), 0xBAD_0002, 2, None);
    let played = read_recording(&mut state, inputs, 101);
    let checks: Vec<_> = played
        .iter()
        .filter_map(|message| match message.get_type() {
            GameMessageType::LogicCRC(crc) => Some(*crc),
            _ => None,
        })
        .collect();
    assert_eq!(checks, [0xABCD_0001]);
}

#[test]
fn main_command_flush_crc_observes_driving_world_with_foreign_core_ai_held() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "main_command_flush_crc_observes_driving_world_with_foreign_core_ai_held",
        || {
            use crate::game_logic::{Player, ThingTemplate};
            let foreign = gamelogic::system::engine_stores::new_for_world();
            let mut foreign_ai = foreign.ai().write().unwrap();
            let group = foreign_ai.create_group();
            let group_id = group.read().unwrap().get_id();
            let mut first = GameLogic::new();
            let mut second = GameLogic::new();
            let mut ids = Vec::new();
            for world in [&mut first, &mut second] {
                world.set_logic_random_seed(0x5EED);
                world.timing.frame = 100;
                world.add_player(Player::new(0, Team::USA, "Human", true));
                world
                    .definitions.templates
                    .insert("CrcUnit".into(), ThingTemplate::new("CrcUnit"));
                ids.push(
                    world
                        .create_object_for_player("CrcUnit", 0, Vec3::ZERO)
                        .unwrap(),
                );
            }
            assert_eq!(ids[0], ids[1], "same admitted identity in distinct owners");
            second.get_object_mut(ids[1]).unwrap().active_body_ledger.health.current = 37.0;
            second.get_player_mut(0).unwrap().resources.supplies = 27;
            let first_crc = first.logic_crc();
            let second_crc = second.logic_crc();
            assert_ne!(
                first_crc, second_crc,
                "CRC sees canonical owner state, not an empty Core registry"
            );
            gamelogic::system::engine_stores::with_active_stores(&foreign, || {
                let first_services = first.services.world_services.clone();
                gamelogic::system::engine_stores::with_world_services(&first_services, || {
                    first.process_commands();
                });
                assert_eq!(
                    first.timing.replay_pending.last_logic_crc,
                    Some((100, first_crc))
                );
                let second_services = second.services.world_services.clone();
                gamelogic::system::engine_stores::with_world_services(&second_services, || {
                    second.process_commands();
                });
                assert_eq!(
                    second.timing.replay_pending.last_logic_crc,
                    Some((100, second_crc))
                );
                assert_eq!(
                    first.logic_crc(),
                    first_crc,
                    "interleaved command flush leaves A intact"
                );
                first.get_object_mut(ids[0]).unwrap().active_body_ledger.health.current = 19.0;
                gamelogic::system::engine_stores::with_world_services(&first_services, || {
                    first.process_commands();
                });
                assert_eq!(
                    first.timing.replay_pending.last_logic_crc,
                    Some((100, first_crc)),
                    "second pass cannot replace the original pre-command checksum"
                );
            });
            assert!(foreign_ai.get_group_by_id(group_id).is_some());
        },
    );
}

#[test]
fn logic_crc_message_carries_local_player_index() {
    let directory = tempfile::tempdir().unwrap();
    let (mut state, inputs) = recording(directory.path(), "Maps/CrcPlayer.map");
    state.flush_owned(300, &mut VecDeque::new(), 0xFEED_F00D, 2, None);
    let played = read_recording(&mut state, inputs, 301);
    let player = played
        .iter()
        .find(|message| matches!(message.get_type(), GameMessageType::LogicCRC(_)))
        .expect("a due frame wrote a checksum")
        .get_player_index();
    assert_eq!(player, 2);
}

#[test]
fn flush_recorder_writes_then_consumes_logic_crc() {
    let directory = tempfile::tempdir().unwrap();
    let (mut state, inputs) = recording(directory.path(), "Maps/FrameCrc.map");
    let mut queue = VecDeque::new();
    state.flush_owned(200, &mut queue, 0xCAFE_0001, 2, None);
    state.flush_owned(201, &mut queue, 0xCAFE_0002, 2, None);
    assert_eq!(state.last_logic_crc, Some((200, 0xCAFE_0001)));
    assert!(queue.is_empty());
    assert!(state.recorded_messages.is_empty());
    let played = read_recording(&mut state, inputs, 201);
    assert_eq!(
        played
            .iter()
            .filter(|message| matches!(message.get_type(), GameMessageType::LogicCRC(0xCAFE_0001)))
            .count(),
        1
    );
}

#[test]
fn recorder_updates_once_even_when_commands_are_processed_twice_in_a_frame() {
    let mut state = ReplayPendingState::default();
    let mut queue = VecDeque::new();
    assert!(
        state
            .admit_command_batch_owned(7, &mut queue, 0, 2, None)
            .is_some()
    );
    assert!(
        state
            .admit_command_batch_owned(7, &mut queue, 0, 2, None)
            .is_none()
    );
    assert!(
        state
            .admit_command_batch_owned(8, &mut queue, 0, 2, None)
            .is_some()
    );
}

#[test]
fn replay_preserves_movement_orders() {
    let directory = tempfile::tempdir().unwrap();
    let (mut state, inputs) = recording(directory.path(), "Maps/Waypoints.map");
    let forced = Vec3::new(12.0, 1.0, 33.0);
    let waypoint = Vec3::new(25.0, 2.0, 47.0);
    state.record_command_owned(&host_command(CommandType::ForceMoveTo {
        destination: forced,
    }));
    state.record_command_owned(&host_command(CommandType::AddWaypoint {
        destination: waypoint,
    }));
    state.flush_owned(1, &mut VecDeque::new(), 0, 2, None);

    let mut played = read_recording(&mut state, inputs, 1);
    // The engine consumes the replay terminator before gameplay dispatch.
    assert!(matches!(played.pop().unwrap().get_type(), GameMessageType::ClearGameData));
    let mut world = GameLogic::new();
    let commands: Vec<_> = played
        .iter()
        .flat_map(|message| world.dispatch_admitted_message_owned(message))
        .collect();
    assert_eq!(commands.len(), 2);
    assert!(commands.iter().all(|command| command.player_id == 2));
    assert!(matches!(
        commands[0].command_type,
        CommandType::ForceMoveTo { destination } if destination == forced
    ));
    assert!(matches!(
        commands[1].command_type,
        CommandType::AddWaypoint { destination } if destination == waypoint
    ));
}

#[test]
fn recorder_preserves_a_direct_order_arriving_after_the_first_flush() {
    let directory = tempfile::tempdir().unwrap();
    let (mut state, inputs) = recording(directory.path(), "Maps/DirectOrder.map");
    let mut queue = VecDeque::new();
    state.flush_owned(7, &mut queue, 0, 2, None);
    state.record_command_owned(&host_command(CommandType::Stop));
    state.flush_owned(7, &mut queue, 0, 2, None);
    assert!(matches!(
        state.recorded_messages[0].get_type(),
        GameMessageType::DoStop
    ));
    state.receive_client_messages(vec![GameMessage::with_player(
        GameMessageType::DoMoveTo(Coord3D::new(3.0, 0.0, 4.0)),
        1,
    )]);
    state.flush_owned(8, &mut queue, 0, 2, None);
    let played = read_recording(&mut state, inputs, 9);
    assert!(matches!(played[0].get_type(), GameMessageType::DoStop));
    assert!(matches!(played[1].get_type(), GameMessageType::DoMoveTo(_)));
    assert!(matches!(
        played[2].get_type(),
        GameMessageType::ClearGameData
    ));
    assert_eq!(played.len(), 3);
    assert_eq!(queue.len(), 1);
}

#[test]
fn recorder_sees_routed_stream_orders_before_same_frame_crc() {
    let directory = tempfile::tempdir().unwrap();
    let (mut state, inputs) = recording(directory.path(), "Maps/RecorderOrder.map");
    state.receive_client_messages(vec![
        GameMessage::with_player(GameMessageType::DoStop, 1),
        GameMessage::with_player(GameMessageType::DoMoveTo(Coord3D::new(7.0, 0.0, 9.0)), 1),
    ]);
    let mut queue = VecDeque::new();
    state.flush_owned(100, &mut queue, 0x1234, 2, None);
    state.flush_owned(100, &mut queue, 0x1234, 2, None);
    assert_eq!(queue.len(), 2, "routed orders execute once");
    let played = read_recording(&mut state, inputs, 101);
    assert!(matches!(played[0].get_type(), GameMessageType::DoStop));
    assert!(matches!(played[1].get_type(), GameMessageType::DoMoveTo(_)));
    assert!(matches!(
        played[2].get_type(),
        GameMessageType::LogicCRC(0x1234)
    ));
    assert!(matches!(
        played[3].get_type(),
        GameMessageType::ClearGameData
    ));
    assert_eq!(played.len(), 4, "duplicate flush must not write twice");
}

#[test]
fn recorded_line_order_survives_the_match_file_and_header_reader() {
    use game_engine::common::recorder::inspect_replay_header;

    let temp = tempfile::tempdir().unwrap();
    let (mut state, inputs) = recording(temp.path(), "Maps/Tournament Desert/Tournament Desert.map");
    let start = Coord3D::new(12.0, 1.0, 17.0);
    let end = Coord3D::new(42.0, 2.0, 24.0);
    state.recorded_messages.push(GameMessage::with_player(
        GameMessageType::DozerConstructLine(123, start, end, -0.75),
        7,
    ));
    state.flush_owned(12, &mut VecDeque::new(), 0, 2, None);
    let recorder = state.recorder_owned();
    let path = inputs.replay_directory.join(format!(
        "{}{}",
        recorder.last_replay_filename(),
        recorder.replay_extension()
    ));
    let mut played = read_recording(&mut state, inputs, 12);
    assert!(matches!(played.pop().unwrap().get_type(), GameMessageType::ClearGameData));
    let header = inspect_replay_header(&path).unwrap();
    assert!(header.game_options.split(';').any(|field| field == "SD=17"));
    assert!(matches!(played.as_slice(), [message] if message.get_player_index() == 7
        && matches!(message.get_type(), GameMessageType::DozerConstructLine(123, a, b, facing)
            if *a == start && *b == end && *facing == -0.75)));
}

#[test]
fn router_batch_arrives_in_the_same_logic_frame() {
    let mut state = ReplayPendingState::default();
    let message =
        GameMessage::with_player(GameMessageType::DoMoveTo(Coord3D::new(7.0, 0.0, 9.0)), 2);
    state.receive_client_messages(vec![message]);
    let mut queue = VecDeque::new();
    state.flush_owned(1, &mut queue, 0, 2, None);
    assert_eq!(queue.len(), 1);
    assert_eq!(queue[0].player_id, 2);
    assert!(matches!(queue[0].command_type, CommandType::MoveTo { .. }));
}

#[test]
fn new_game_starts_one_recording_and_leaves_no_lifecycle_message() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = ReplayPendingState::default();
    let inputs = game_engine::common::recorder::RecorderOwnerInputs {
        map: "Maps/RecorderLifecycle.map".into(),
        seed: 0x5EED_0021,
        replay_directory: temp.path().join("Replays"),
        exe_crc: 0,
        ini_crc: 0,
        save_stats: false,
        stats_directory: temp.path().join("Stats"),
    };
    state.reset_recorder_owned(inputs.clone());
    state.record_new_game_owned(GameMode::Skirmish, Default::default(), inputs.seed, 1, 0, 30);

    let mut queue = VecDeque::new();
    state.flush_owned(0, &mut queue, 0xCAFE_0001, 0, None);
    assert!(state.recorder_owned().is_recording());
    assert_eq!(
        state.recorder_owned().get_game_info().seed,
        0x5EED_0021,
        "the actual Main recorder tap carries the selected owner seed"
    );
    assert!(
        state
            .recorded_messages
            .iter()
            .all(|msg| !matches!(msg.get_type(), GameMessageType::NewGame)),
        "C++ resets TheCommandList after each logic frame, so MSG_NEW_GAME must not start a second recording"
    );
    let recording = state.recorder_owned().last_replay_filename().to_owned();
    // A different frame must execute the recorder again, rather than pass
    // merely because its duplicate-frame guard skipped the second operation.
    state.flush_owned(1, &mut queue, 0xCAFE_0001, 0, None);
    assert!(state.recorder_owned().is_recording());
    assert_eq!(state.recorder_owned().last_replay_filename(), recording);
    state.reset_recorder_owned(inputs);
    assert!(!state.recorder_owned().is_recording());
    state.flush_owned(2, &mut queue, 0xCAFE_0001, 0, None);
    assert!(!state.recorder_owned().is_recording());
}

#[test]
fn slow_client_pump_records_each_logic_crc_exactly_once() {
    let directory = tempfile::tempdir().unwrap();
    let (mut state, inputs) = recording(directory.path(), "Maps/SlowPump.map");
    let interval = state.recorder_owned().get_game_info().get_crc_interval();
    const STEPS_PER_PUMP: u32 = 3;
    let pumps = (3 * interval) / STEPS_PER_PUMP + 2;
    let mut queue = VecDeque::new();
    let mut frame = 0u32;
    for _ in 0..pumps {
        for _ in 0..STEPS_PER_PUMP {
            frame += 1;
            state.flush_owned(frame, &mut queue, 0xFEED_F00D, 2, None);
        }
    }
    let played = read_recording(&mut state, inputs, frame);
    let players: Vec<_> = played
        .iter()
        .filter_map(|message| {
            matches!(message.get_type(), GameMessageType::LogicCRC(0xFEED_F00D))
                .then_some(message.get_player_index())
        })
        .collect();
    assert_eq!(players, [2, 2, 2]);
}

#[test]
#[cfg(all(feature = "game_client", not(target_arch = "wasm32")))]
fn native_client_stream_routes_once_to_receiving_world_without_core_player_queue() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "native_client_stream_routes_once_to_receiving_world_without_core_player_queue",
        || {
            let mut client = game_client::core::GameClient::new().unwrap();
            let mut owner = GameLogic::new();
            let mut peer = GameLogic::new();
            use std::sync::atomic::{AtomicUsize, Ordering};
            let ambient_calls = Arc::new(AtomicUsize::new(0));
            let callback_calls = Arc::clone(&ambient_calls);
            let mut foreign_client = game_client::core::GameClient::new().unwrap();
            foreign_client.set_host_command_authority(Some(Arc::new(move |_| {
                callback_calls.fetch_add(1, Ordering::SeqCst);
            })));
            let first =
                GameMessage::with_player(GameMessageType::DoMoveTo(Coord3D::new(12., 0., 4.)), 0);
            let second = GameMessage::with_player(GameMessageType::DoStop, 3);
            client
                .message_stream_mut()
                .append_message_value(first.clone());
            client
                .message_stream_mut()
                .append_message_value(second.clone());
            let mut deliveries = 0;
            {
                let (recorder, mut receive) = owner.timing.replay_pending.client_message_receiver();
                client
                    .pump_message_stream_to_receiving_owner(
                        recorder,
                        &mut |messages| {
                            deliveries += 1;
                            receive(messages)
                        },
                        0,
                        0,
                    )
                    .unwrap();
            }
            assert_eq!(deliveries, 1);
            assert_eq!(
                ambient_calls.load(Ordering::SeqCst),
                0,
                "explicit native handoff must not select the ambient host callback"
            );
            let batch = owner.timing.replay_pending.take_incoming();
            assert_eq!(batch.len(), 2);
            assert_eq!(batch[0].get_player_index(), 0);
            assert!(matches!(batch[0].get_type(), GameMessageType::DoMoveTo(_)));
            assert_eq!(batch[1].get_player_index(), 3);
            assert!(matches!(batch[1].get_type(), GameMessageType::DoStop));
            assert!(peer.timing.replay_pending.take_incoming().is_empty());
            client
                .pump_message_stream_to_receiving_owner(
                    owner.timing.replay_pending.recorder_owned(),
                    &mut |_| panic!("empty second pump must not redeliver the batch"),
                    0,
                    0,
                )
                .unwrap();
            owner.timing.replay_pending.clear();
            client
                .message_stream_mut()
                .append_message_value(second.clone());
            {
                let (recorder, mut receive) = owner.timing.replay_pending.client_message_receiver();
                client
                    .pump_message_stream_to_receiving_owner(recorder, &mut receive, 0, 0)
                    .unwrap();
            }
            assert_eq!(owner.timing.replay_pending.take_incoming().len(), 1);
            assert!(peer.timing.replay_pending.take_incoming().is_empty());
            client
                .message_stream_mut()
                .append_message_value(first.clone());
            let error = client
                .pump_message_stream_to_receiving_owner(
                    owner.timing.replay_pending.recorder_owned(),
                    &mut |_| {
                        Err(game_client::core::GameClientError::InvalidOperation(
                            "receiving rejection".into(),
                        ))
                    },
                    0,
                    0,
                )
                .unwrap_err();
            assert!(error.to_string().contains("receiving rejection"));
            let legacy_error =
                game_client::message_stream::command_router::route_commands_to_gamelogic(
                    &foreign_client,
                    vec![first],
                    7,
                )
                .unwrap_err();
            assert!(
                legacy_error
                    .to_string()
                    .contains("Player 0 not initialized"),
                "control premise: standalone Core has no initialized player queue"
            );
        },
    );
}

#[test]
#[cfg(all(feature = "game_client", not(target_arch = "wasm32")))]
fn native_world_reset_preserves_foreign_core_callback_and_explicit_command_owner() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "native_world_reset_preserves_foreign_core_callback_and_explicit_command_owner",
        || {
            let foreign_seen = Arc::new(Mutex::new(Vec::new()));
            let callback_seen = Arc::clone(&foreign_seen);
            let mut foreign_client = game_client::core::GameClient::new().unwrap();
            foreign_client.set_host_command_authority(Some(Arc::new(move |messages| {
                callback_seen
                    .lock()
                    .unwrap()
                    .extend(messages.iter().map(|message| message.get_player_index()));
            })));
            let mut client = game_client::core::GameClient::new().unwrap();
            let mut first = GameLogic::new();
            let mut second = GameLogic::new();
            // Constructors and actual resets preserve the
            // foreign standalone callback rather than replace or clear it.
            first.reset();
            second.reset();
            let foreign = GameMessage::with_player(GameMessageType::DoStop, 0);
            let error = game_client::message_stream::command_router::route_commands_to_gamelogic(
                &foreign_client,
                vec![foreign],
                7,
            )
            .unwrap_err();
            assert!(error.to_string().contains("Player 0 not initialized"));
            assert_eq!(
                *foreign_seen.lock().unwrap(),
                vec![0],
                "Main activation must neither overwrite nor clear foreign Core callback"
            );
            assert!(first.timing.replay_pending.take_incoming().is_empty());
            assert!(second.timing.replay_pending.take_incoming().is_empty());
            let native_first = GameMessage::with_player(GameMessageType::DoStop, 3);
            client
                .message_stream_mut()
                .append_message_value(native_first.clone());
            {
                let (recorder, mut receive) = first.timing.replay_pending.client_message_receiver();
                client
                    .pump_message_stream_to_receiving_owner(recorder, &mut receive, 0, 0)
                    .unwrap();
            }
            let first_batch = first.timing.replay_pending.take_incoming();
            assert_eq!(first_batch.len(), 1);
            assert_eq!(first_batch[0].get_player_index(), 3);
            assert!(second.timing.replay_pending.take_incoming().is_empty());
            let native_second = GameMessage::with_player(GameMessageType::DoStop, 4);
            client
                .message_stream_mut()
                .append_message_value(native_second.clone());
            {
                let (recorder, mut receive) = second.timing.replay_pending.client_message_receiver();
                client
                    .pump_message_stream_to_receiving_owner(recorder, &mut receive, 0, 0)
                    .unwrap();
            }
            let second_batch = second.timing.replay_pending.take_incoming();
            assert_eq!(second_batch.len(), 1);
            assert_eq!(second_batch[0].get_player_index(), 4);
            assert!(first.timing.replay_pending.take_incoming().is_empty());
            client
                .pump_message_stream_to_receiving_owner(
                    second.timing.replay_pending.recorder_owned(),
                    &mut |_| panic!("native batch delivered twice"),
                    0,
                    0,
                )
                .unwrap();
            assert_eq!(
                *foreign_seen.lock().unwrap(),
                vec![0],
                "native deliveries must not invoke foreign Core callback"
            );
            // No clear: the process-isolated test retains the foreign callback
            // through completion, just as production preserves its ownership.
        },
    );
}

#[test]
fn native_client_culls_by_actual_receiving_replay_reader_while_global_recorder_is_inactive() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "native_client_culls_by_actual_receiving_replay_reader_while_global_recorder_is_inactive",
        || {
            let directory = tempfile::tempdir().unwrap();
            let inputs = game_engine::common::recorder::RecorderOwnerInputs {
                map: "Maps/Receiving.map".into(),
                seed: 7,
                replay_directory: directory.path().join("Replays"),
                exe_crc: 0,
                ini_crc: 0,
                save_stats: false,
                stats_directory: directory.path().join("Stats"),
            };
            let mut writer = ReplayPendingState::default();
            writer.reset_recorder_owned(inputs.clone());
            writer.record_new_game_owned(GameMode::Skirmish, Default::default(), 7, 1, 0, 30);
            writer.flush_owned(0, &mut VecDeque::new(), 0, 7, None);
            writer.record_camera_owned(ReplayCameraPose {
                pos: Vec3::new(10.0, 2.0, 3.0),
                yaw: 0.25,
                pitch: 0.75,
                zoom: 1.5,
                cursor: 0,
                pixel: (0, 0),
                player_index: 7,
            });
            writer.flush_owned(2, &mut VecDeque::new(), 0, 7, None);
            let filename = format!(
                "{}{}",
                writer.recorder_owned().last_replay_filename(),
                writer.recorder_owned().replay_extension()
            );
            writer.stop_recording_owned();
            let mut receiving = ReplayPendingState::default();
            receiving.reset_recorder_owned(inputs);
            assert!(receiving.playback_file_owned(filename, false).unwrap());
            receiving.take_lifecycle_messages_owned();
            use game_engine::common::recorder::{init_recorder, with_recorder, with_recorder_mut};
            init_recorder();
            with_recorder_mut(|recorder| recorder.reset());
            assert!(!with_recorder(|recorder| recorder.is_playback()).unwrap_or(false));
            let mut client = game_client::core::GameClient::new().unwrap();
            client
                .message_stream_mut()
                .append_message_value(GameMessage::with_player(GameMessageType::DoStop, 7));
            let mut delivered = 0;
            client
                .pump_message_stream_to_receiving_owner(
                    receiving.recorder_owned(),
                    &mut |messages| {
                        delivered += messages
                            .iter()
                            .filter(|message| matches!(message.get_type(), GameMessageType::DoStop))
                            .count();
                        Ok(())
                    },
                    0,
                    0,
                )
                .unwrap();
            assert_eq!(
                delivered, 0,
                "actual receiving Playback must cull live user orders even while foreign global Recorder is inactive"
            );
            receiving.flush_owned(0, &mut VecDeque::new(), 0, 7, None);
            receiving.flush_owned(2, &mut VecDeque::new(), 0, 7, None);
            assert_eq!(
                receiving.take_camera().unwrap().pos,
                Vec3::new(10.0, 2.0, 3.0)
            );
            assert!(
                !with_recorder(|recorder| recorder.is_playback()).unwrap_or(false),
                "receiving reader must not publish its mode"
            );
        },
    );
}

#[test]
fn modern_production_round_trips_file_with_explicit_factory_and_no_network_id() {
    let directory = tempfile::tempdir().unwrap();
    let (mut state, inputs) = recording(directory.path(), "Maps/ModernProduction.map");
    let commands = [
        CommandType::PromoteQueuedUnit {
            index: 2,
            depth: 3,
            earlier: "AmericaInfantryRanger".into(),
            later: "AmericaInfantryMissileDefender".into(),
        },
        CommandType::CancelProductionAtIndex { queue_index: 1 },
        CommandType::SetProductionPaused { paused: true },
    ];
    for cmd in &commands {
        state.record_command_owned(&host_command(cmd.clone()));
    }
    state.flush_owned(1, &mut VecDeque::new(), 0, 2, None);
    let mut played = read_recording(&mut state, inputs, 1);
    // EOF emits its own lifecycle message, after all three commands.
    assert!(matches!(played.pop().unwrap().get_type(), GameMessageType::ClearGameData));
    assert_eq!(played.len(), commands.len());
    for (mut message, expected) in played.into_iter().zip(commands) {
        assert!(!game_engine::common::message_stream::is_network_command_message(message.get_type()));
        assert!(!keep_command_during_playback(&message));
        let decoded = game_message_to_host_command(&message).unwrap();
        assert_eq!(decoded.command_type, expected);
        assert_eq!(decoded.player_id, 2);
        assert_eq!(decoded.selected_units, vec![ObjectId(9)]);
        message.append_integer_argument(0);
        assert!(game_message_to_host_command(&message).is_none());
    }
}

#[test]
fn playback_admits_recorded_rules_before_first_simulation_frame() {
    use generals_sim::world_rules::MotionRules;
    for rules in [MotionRules::Classic, MotionRules::Enhanced] {
        let directory = tempfile::tempdir().unwrap();
        let (mut state, inputs) = recording(directory.path(), "Maps/Rules/Rules.map");
        state.stop_recording_owned();
        state.reset_recorder_owned(inputs.clone());
        state.record_new_game_owned(GameMode::Skirmish, rules, inputs.seed, 1, 0, 30);
        state.flush_owned(0, &mut VecDeque::new(), 0, 2, None);
        let recorder = state.recorder_owned();
        let filename = format!("{}{}", recorder.last_replay_filename(), recorder.replay_extension());
        state.stop_recording_owned();
        let mut receiver = GameLogic::new();
        receiver.timing.replay_pending.reset_recorder_owned(inputs.clone());
        receiver.rules.motion_rules = if rules.enhanced() { MotionRules::Classic } else { MotionRules::Enhanced };
        assert_eq!(receiver.playback_replay_owned(filename).unwrap(), (true, Some(inputs.seed)));
        assert_eq!(receiver.rules.motion_rules, rules);
        assert_eq!(receiver.pathfinding_system.grid.courtesy, rules.enhanced());
    }
}

#[test]
fn first_crc_at_max_frame_is_a_real_frame_after_transient_clear() {
    let directory = tempfile::tempdir().unwrap();
    let mut state = ReplayPendingState::default();
    state.reset_recorder_owned(RecorderOwnerInputs {
        map: "Maps/MaxFrame.map".into(),
        seed: 17,
        replay_directory: directory.path().join("Replays"),
        exe_crc: 0,
        ini_crc: 0,
        save_stats: false,
        stats_directory: directory.path().join("Stats"),
    });
    let mut lobby = game_engine::common::recorder::ReplayGameInfo::new();
    lobby.set_crc_interval(1);
    state.recording_lobby_owned(lobby, 0);
    state.record_new_game_owned(GameMode::Skirmish, Default::default(), 17, 1, 0, 30);
    let mut queue = VecDeque::new();
    state.flush_owned(0, &mut queue, 0, 0, None);
    state.clear();
    assert!(state.logic_crc_due_owned(u32::MAX));
    state.flush_owned(u32::MAX, &mut queue, 77, 0, None);
    state.flush_owned(u32::MAX, &mut queue, 88, 0, None);
    assert_eq!(state.last_logic_crc, Some((u32::MAX, 77)));
}
