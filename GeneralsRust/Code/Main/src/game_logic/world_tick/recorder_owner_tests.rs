//! The actual match tick must not post CRCs through another Recorder's cadence.
use super::*;
use game_engine::common::message_stream::GameMessageType;
use game_engine::common::recorder::{Recorder, RecorderOwnerInputs, ReplayGameInfo};

#[test]
fn actual_tick_records_receiving_crc_cadence_without_touching_global_command_list() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "actual_tick_records_receiving_crc_cadence_without_touching_global_command_list",
        || {
            let directory = tempfile::tempdir().unwrap();
            // Deliberately foreign compatibility state, isolated from other tests.
            game_engine::common::ini::ini_game_data::ensure_global_data()
                .write()
                .set_path_user_data(directory.path().join("Foreign").to_string_lossy().into());
            game_engine::common::crc_debug::set_replay_crc_interval(1);
            let list = game_client::message_stream::command_list::get_command_list();
            list.write().unwrap().retain_messages(|_| false);
            let inputs = RecorderOwnerInputs {
                map: "Maps/OwnedCrc.map".into(),
                seed: 23,
                replay_directory: directory.path().join("Receiving"),
                exe_crc: 0,
                ini_crc: 0,
                save_stats: false,
                stats_directory: directory.path().join("Stats"),
            };
            let mut world = crate::skirmish_config::lobby_definition_tests::slot_world();
            let config = crate::skirmish_config::golden_skirmish_config(&inputs.map);
            let config = crate::skirmish_config::lobby_definition_tests::slot_config(&world, &config);
            crate::skirmish_config::apply_skirmish_config(&mut world, &config).unwrap();
            world.timing.replay_pending.reset_recorder_owned(inputs.clone());
            let mut lobby = ReplayGameInfo::new();
            lobby.set_map(inputs.map.clone());
            lobby.set_crc_interval(7);
            world.timing.replay_pending.recording_lobby_owned(lobby, 0);
            world
                .timing.replay_pending
                .record_new_game_owned(GameMode::Skirmish, Default::default(), 23, 1, 0, 30);
            let initial_crc = world.logic_crc();
            world.process_commands();
            assert!(world.timing.replay_pending.recorder_owned().is_recording());
            let filename = format!(
                "{}{}",
                world.timing.replay_pending.recorder_owned().last_replay_filename(),
                world.timing.replay_pending.recorder_owned().replay_extension()
            );
            let mut tick = |frame| {
                world.timing.frame = frame;
                if frame == 7 {
                    // A stale frame-zero CRC must not pass a cadence-only check.
                    world.set_logic_random_seed(0x1234_5678);
                }
                let expected = world.logic_crc();
                world.update();
                assert_eq!(world.timing.frame, frame + 1, "actual tick must complete");
                assert!(
                    list.read().unwrap().snapshot_messages().is_empty(),
                    "receiving tick must not post a foreign CRC into global CommandList"
                );
                expected
            };
            tick(1);
            let frame_seven_crc = tick(7);
            assert_ne!(initial_crc, frame_seven_crc);
            world.timing.replay_pending.stop_recording_owned();
            let mut reader = Recorder::new_owned(inputs);
            assert!(reader.playback_file_owned(filename, false).unwrap());
            reader.drain_pending_commands();
            assert_eq!(reader.get_game_info().get_crc_interval(), 7);
            // Frame 0 writes the initial LogicCRC (GameLogic.cpp:3629), and
            // update_playback() advances only on exact frame matches.
            let read_crcs = |reader: &mut Recorder, frame| {
                reader.update_owned(frame, &[]);
                reader
                    .drain_pending_commands()
                    .into_iter()
                    .filter_map(|message| match message.get_type() {
                        GameMessageType::LogicCRC(crc) => Some(*crc),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            };
            assert_eq!(read_crcs(&mut reader, 0), [initial_crc]);
            reader.update_owned(1, &[]);
            assert!(
                reader.drain_pending_commands().is_empty(),
                "foreign frame-one cadence must not be recorded"
            );
            assert_eq!(read_crcs(&mut reader, 7), [frame_seven_crc]);
        },
    );
}
