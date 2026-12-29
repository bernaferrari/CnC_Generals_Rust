use super::codec::{CPP_MSG_CLEAR_GAME_DATA, CPP_MSG_CREATE_TEAM0, CPP_MSG_NEW_GAME, decode_replay_type_id, replay_type_id, set_replay_camera_file_args};
use super::*;
use crate::common::ini::ini_game_data::ensure_global_data;
use crate::common::message_stream::{
    GameMessageArgumentDataType, GameMessageArgumentType, get_message_stream,
};
use crate::common::random_value::{get_game_logic_random_seed, init_game_logic_random};
use crate::common::version::get_version;
use std::io::Seek;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

#[test]
fn cpp_default_stats_directory_uses_native_current_directory() {
    assert_eq!(stats_directory_from_config(".\\"), PathBuf::from("."));
    assert_eq!(
        stats_directory_from_config("  Other/Stats  "),
        PathBuf::from("Other/Stats")
    );
    assert!(stats_directory_from_config("").as_os_str().is_empty());
}

fn read_utf16_z_end(bytes: &[u8], mut offset: usize) -> usize {
    loop {
        assert!(
            offset + 1 < bytes.len(),
            "Malformed replay header while reading UTF-16 string"
        );
        let code_unit = u16::from_le_bytes([bytes[offset], bytes[offset + 1]]);
        offset += 2;
        if code_unit == 0 {
            return offset;
        }
    }
}

fn replay_version_offsets(bytes: &[u8]) -> (usize, usize, usize, usize, usize) {
    // Magic + fixed replay stats block
    let mut offset = REPLAY_PLAYER_DISCONNECTS_OFFSET as usize + 8;
    // Replay name
    offset = read_utf16_z_end(bytes, offset);
    // Timestamp
    offset += REPLAY_SYSTEM_TIME_BYTES;
    let version_string_start = offset;
    let version_string_end = read_utf16_z_end(bytes, offset);
    let version_time_start = version_string_end;
    let version_time_end = read_utf16_z_end(bytes, version_time_start);
    let version_number_offset = version_time_end;
    (
        version_string_start,
        version_string_end,
        version_time_start,
        version_number_offset,
        version_number_offset + 8, // ini CRC offset
    )
}

fn mutate_utf16_first_code_unit(bytes: &mut [u8], start: usize, end: usize, field_name: &str) {
    // Non-empty UTF-16 z-string has at least one code unit plus terminator.
    assert!(
        end >= start + 4,
        "Replay {field_name} field is unexpectedly empty"
    );
    let current = u16::from_le_bytes([bytes[start], bytes[start + 1]]);
    let next = current.wrapping_add(1).max(1);
    bytes[start..start + 2].copy_from_slice(&next.to_le_bytes());
}

fn write_variant(
    base_path: &Path,
    replays_dir: &Path,
    variant_name: &str,
    mutate: impl FnOnce(&mut Vec<u8>),
) -> PathBuf {
    let mut bytes = std::fs::read(base_path).expect("base replay should be readable");
    mutate(&mut bytes);
    let variant_path = replays_dir.join(variant_name);
    std::fs::write(&variant_path, bytes).expect("variant replay should be writable");
    variant_path
}

#[test]
fn test_recorder_init() {
    super::legacy_fixture_isolation::run(module_path!(), "test_recorder_init", || {
        let recorder = Recorder::new();
        assert_eq!(recorder.get_mode(), RecorderMode::None);
        assert!(!recorder.is_recording());
        assert!(!recorder.is_playback());
    });
}

#[test]
fn test_recorder_modes() {
    super::legacy_fixture_isolation::run(module_path!(), "test_recorder_modes", || {
        let mut recorder = Recorder::new();

        // Test mode changes
        recorder.mode = RecorderMode::Record;
        assert!(recorder.is_recording());
        assert!(!recorder.is_playback());

        recorder.mode = RecorderMode::Playback;
        assert!(!recorder.is_recording());
        assert!(recorder.is_playback());

        recorder.mode = RecorderMode::None;
        assert!(!recorder.is_recording());
        assert!(!recorder.is_playback());
    });
}

#[test]
fn test_crc_info() {
    let mut crc = CrcInfo::new();
    assert_eq!(crc.get_local_player(), u32::MAX);
    assert!(!crc.saw_crc_mismatch());

    crc.set_local_player(2);
    assert_eq!(crc.get_local_player(), 2);

    crc.add_crc(0x12345678);
    crc.add_crc(0xABCDEF00);

    assert_eq!(crc.read_crc(), 0x12345678);
    assert_eq!(crc.read_crc(), 0xABCDEF00);
    assert_eq!(crc.read_crc(), 0); // Empty returns 0
}

#[test]
fn test_replay_game_info() {
    let mut info = ReplayGameInfo::new();

    assert_eq!(info.get_map(), "");
    assert_eq!(info.get_seed(), 0);
    assert_eq!(info.get_crc_interval(), 100);

    info.set_map("Maps/Tournament Desert".to_string());
    info.set_seed(12345);
    info.set_crc_interval(200);

    assert_eq!(info.get_map(), "Maps/Tournament Desert");
    assert_eq!(info.get_seed(), 12345);
    assert_eq!(info.get_crc_interval(), 200);
}

#[test]
fn test_is_multiplayer_uses_game_mode_provider() {
    super::legacy_fixture_isolation::run(
        module_path!(),
        "test_is_multiplayer_uses_game_mode_provider",
        || {
            let mut recorder = Recorder::new();

            recorder.set_game_mode_provider(Some(Arc::new(|| GAME_SINGLE_PLAYER)));
            assert!(!recorder.is_multiplayer());

            recorder.set_game_mode_provider(Some(Arc::new(|| GAME_SHELL)));
            assert!(!recorder.is_multiplayer());

            recorder.set_game_mode_provider(Some(Arc::new(|| 2)));
            assert!(recorder.is_multiplayer());

            recorder.set_game_mode_provider(Some(Arc::new(|| GAME_NONE)));
            assert!(!recorder.is_multiplayer());
        },
    );
}

#[test]
fn test_local_slot_index_resolution_matches_replay_expectations() {
    super::legacy_fixture_isolation::run(
        module_path!(),
        "test_local_slot_index_resolution_matches_replay_expectations",
        || {
            let mut recorder = Recorder::new();

            recorder.game_info.slots[3].is_occupied = true;
            recorder.game_info.slots[3].ip = 0x0102_0304;
            recorder.game_info.set_local_ip(0x0102_0304);
            assert_eq!(recorder.resolve_local_slot_index(), 3);

            recorder.game_info.set_local_ip(0);
            assert_eq!(recorder.resolve_local_slot_index(), 0);

            recorder.game_info.clear_slot_list();
            assert_eq!(recorder.resolve_local_slot_index(), -1);
        },
    );
}

#[test]
fn test_replay_dir_and_playback_updates_pending_map_from_header() {
    super::legacy_fixture_isolation::run(
        module_path!(),
        "test_replay_dir_and_playback_updates_pending_map_from_header",
        || {
            let temp = tempfile::tempdir().unwrap();
            let map_name = "Maps\\TestPlayback\\TestPlayback.map".to_string();
            let expected_seed = 0x1357_9BDF;
            let (sink_types, captured_types_rx) = std::sync::mpsc::channel::<GameMessageType>();

            {
                let global = ensure_global_data();
                let mut data = global.write();
                data.set_path_user_data(temp.path().to_string_lossy().to_string());
                data.files.map_name = map_name.clone();
                data.pending_file.clear();
            }

            init_game_logic_random(expected_seed);

            let mut writer = Recorder::new();
            assert_eq!(writer.replay_dir(), temp.path().join("Replays"));

            writer.start_recording(1, 2, 3, 60).unwrap();

            writer.set_current_frame(3);
            let crc_message = GameMessage::new(GameMessageType::LogicCRC(0xDEADBEEF));
            writer.write_to_file(&crc_message).unwrap();

            writer.stop_recording();

            let replay_name = format!(
                "{}{}",
                writer.last_replay_filename(),
                writer.replay_extension()
            );
            assert!(temp.path().join("Replays").join(&replay_name).exists());

            {
                let global = ensure_global_data();
                global.write().pending_file = "OldPending.map".to_string();
            }

            let mut reader = Recorder::new();
            reader.set_game_mode_provider(Some(Arc::new(|| 2)));
            reader.set_command_sink(Some(std::sync::Arc::new(move |msg| {
                sink_types
                    .send(msg.get_type().clone())
                    .expect("test observation receiver remains alive");
            })));
            assert!(reader.playback_file(replay_name).unwrap());
            assert_eq!(get_game_logic_random_seed(), expected_seed);

            let pending = ensure_global_data().read().pending_file.clone();
            assert_eq!(pending, map_name);
            let mut captured_types: Vec<GameMessageType> =
                captured_types_rx.try_iter().collect();
            assert_eq!(
                captured_types.as_slice(),
                &[GameMessageType::ClearGameData, GameMessageType::NewGame,]
            );

            reader.stop_playback();
            captured_types.extend(captured_types_rx.try_iter());
            assert_eq!(
                captured_types.as_slice(),
                &[
                    GameMessageType::ClearGameData,
                    GameMessageType::NewGame,
                    GameMessageType::ClearGameData,
                ]
            );
        },
    );
}

#[test]
fn test_playback_file_clears_shell_map_like_cpp_is_in_game() {
    super::legacy_fixture_isolation::run(
        module_path!(),
        "test_playback_file_clears_shell_map_like_cpp_is_in_game",
        || {
            // C++ GameLogic.h:375 isInGame() is true for GAME_SHELL.
            let temp = tempfile::tempdir().unwrap();

            {
                let global = ensure_global_data();
                let mut data = global.write();
                data.set_path_user_data(temp.path().to_string_lossy().to_string());
                data.files.map_name = "Maps/PlaybackShellClear.map".to_string();
                data.pending_file.clear();
            }

            let mut writer = Recorder::new();
            writer.start_recording(1, 2, 3, 60).unwrap();
            writer.set_current_frame(2);
            writer
                .write_to_file(&GameMessage::new(GameMessageType::LogicCRC(0x0BAD_F00D)))
                .unwrap();
            writer.stop_recording();

            let replay_name = format!(
                "{}{}",
                writer.last_replay_filename(),
                writer.replay_extension()
            );

            let (sink_types, captured_types_rx) = std::sync::mpsc::channel::<GameMessageType>();
            let mut reader = Recorder::new();
            reader.set_game_mode_provider(Some(Arc::new(|| GAME_SHELL)));
            reader.set_command_sink(Some(std::sync::Arc::new(move |msg| {
                sink_types
                    .send(msg.get_type().clone())
                    .expect("test observation receiver remains alive");
            })));

            assert!(reader.playback_file(replay_name).unwrap());
            let captured_types: Vec<GameMessageType> = captured_types_rx.try_iter().collect();
            assert_eq!(
                captured_types.as_slice(),
                &[GameMessageType::ClearGameData, GameMessageType::NewGame,]
            );
        },
    );
}

#[test]
fn test_playback_file_skips_clear_game_data_when_not_in_game() {
    super::legacy_fixture_isolation::run(
        module_path!(),
        "test_playback_file_skips_clear_game_data_when_not_in_game",
        || {
            let temp = tempfile::tempdir().unwrap();

            {
                let global = ensure_global_data();
                let mut data = global.write();
                data.set_path_user_data(temp.path().to_string_lossy().to_string());
                data.files.map_name = "Maps/PlaybackNoClear.map".to_string();
                data.pending_file.clear();
            }

            let mut writer = Recorder::new();
            writer.start_recording(1, 2, 3, 60).unwrap();
            writer.set_current_frame(2);
            writer
                .write_to_file(&GameMessage::new(GameMessageType::LogicCRC(0x0BAD_F00D)))
                .unwrap();
            writer.stop_recording();

            let replay_name = format!(
                "{}{}",
                writer.last_replay_filename(),
                writer.replay_extension()
            );

            let (sink_types, captured_types_rx) = std::sync::mpsc::channel::<GameMessageType>();
            let mut reader = Recorder::new();
            reader.set_game_mode_provider(Some(Arc::new(|| GAME_NONE)));
            reader.set_command_sink(Some(std::sync::Arc::new(move |msg| {
                sink_types
                    .send(msg.get_type().clone())
                    .expect("test observation receiver remains alive");
            })));

            assert!(reader.playback_file(replay_name).unwrap());
            let captured_types: Vec<GameMessageType> = captured_types_rx.try_iter().collect();
            assert_eq!(captured_types.as_slice(), &[GameMessageType::NewGame,]);
        },
    );
}

#[test]
fn test_recorder_init_prefers_pending_file_over_map_name() {
    super::legacy_fixture_isolation::run(
        module_path!(),
        "test_recorder_init_prefers_pending_file_over_map_name",
        || {
            let global = ensure_global_data();
            let snapshot = global.read().clone();
            {
                let mut data = global.write();
                data.pending_file = "Maps/PendingOverride.map".to_string();
                data.files.map_name = "Maps/MapNameFallback.map".to_string();
            }

            let mut recorder = Recorder::new();
            recorder.init();

            assert_eq!(
                recorder.get_game_info().get_map(),
                "Maps/PendingOverride.map"
            );

            *global.write() = snapshot;
        },
    );
}

#[test]
fn test_version_playback_detects_header_mismatch_matrix() {
    super::legacy_fixture_isolation::run(
        module_path!(),
        "test_version_playback_detects_header_mismatch_matrix",
        || {
            let temp = tempfile::tempdir().unwrap();

            {
                let global = ensure_global_data();
                let mut data = global.write();
                data.set_path_user_data(temp.path().to_string_lossy().to_string());
                data.files.map_name = "Maps/VersionMatrixReplay.map".to_string();
                data.pending_file.clear();
                data.files.exe_crc = 0x1122_3344;
                data.files.ini_crc = 0x5566_7788;
            }

            let mut writer = Recorder::new();
            writer.start_recording(1, 2, 3, 60).unwrap();
            writer.set_current_frame(1);
            writer
                .write_to_file(&GameMessage::new(GameMessageType::LogicCRC(0xA1B2C3D4)))
                .unwrap();
            writer.stop_recording();

            let base_name = format!(
                "{}{}",
                writer.last_replay_filename(),
                writer.replay_extension()
            );
            let replays_dir = temp.path().join("Replays");
            let base_path = replays_dir.join(&base_name);
            assert!(base_path.exists());

            let (
                version_string_start,
                version_string_end,
                version_time_start,
                version_number_offset,
                ini_crc_offset,
            ) = replay_version_offsets(
                &std::fs::read(&base_path)
                    .expect("base replay should be readable for offset parsing"),
            );
            let exe_crc_offset = version_number_offset + 4;

            // Baseline: no differences => FALSE (matches C++).
            assert!(
                !Recorder::new()
                    .test_version_playback(base_name.clone())
                    .unwrap()
            );

            let ext = writer.replay_extension();
            let version_string_name = format!("version_string_diff{ext}");
            write_variant(&base_path, &replays_dir, &version_string_name, |bytes| {
                mutate_utf16_first_code_unit(
                    bytes,
                    version_string_start,
                    version_string_end,
                    "version string",
                );
            });
            assert!(
                Recorder::new()
                    .test_version_playback(version_string_name)
                    .unwrap()
            );

            let version_time_name = format!("version_time_diff{ext}");
            write_variant(&base_path, &replays_dir, &version_time_name, |bytes| {
                mutate_utf16_first_code_unit(
                    bytes,
                    version_time_start,
                    version_number_offset,
                    "version build-time string",
                );
            });
            assert!(
                Recorder::new()
                    .test_version_playback(version_time_name)
                    .unwrap()
            );

            let version_number_name = format!("version_number_diff{ext}");
            write_variant(&base_path, &replays_dir, &version_number_name, |bytes| {
                let current = u32::from_le_bytes(
                    bytes[version_number_offset..version_number_offset + 4]
                        .try_into()
                        .expect("version number slice should be 4 bytes"),
                );
                bytes[version_number_offset..version_number_offset + 4]
                    .copy_from_slice(&current.wrapping_add(1).to_le_bytes());
            });
            assert!(
                Recorder::new()
                    .test_version_playback(version_number_name)
                    .unwrap()
            );

            let exe_crc_name = format!("exe_crc_diff{ext}");
            write_variant(&base_path, &replays_dir, &exe_crc_name, |bytes| {
                let current = u32::from_le_bytes(
                    bytes[exe_crc_offset..exe_crc_offset + 4]
                        .try_into()
                        .expect("exe CRC slice should be 4 bytes"),
                );
                bytes[exe_crc_offset..exe_crc_offset + 4]
                    .copy_from_slice(&current.wrapping_add(1).to_le_bytes());
            });
            assert!(Recorder::new().test_version_playback(exe_crc_name).unwrap());

            let ini_crc_name = format!("ini_crc_diff{ext}");
            write_variant(&base_path, &replays_dir, &ini_crc_name, |bytes| {
                let current = u32::from_le_bytes(
                    bytes[ini_crc_offset..ini_crc_offset + 4]
                        .try_into()
                        .expect("ini CRC slice should be 4 bytes"),
                );
                bytes[ini_crc_offset..ini_crc_offset + 4]
                    .copy_from_slice(&current.wrapping_add(1).to_le_bytes());
            });
            assert!(Recorder::new().test_version_playback(ini_crc_name).unwrap());
        },
    );
}

#[test]
fn test_global_recorder() {
    super::legacy_fixture_isolation::run(module_path!(), "test_global_recorder", || {
        let recorder = init_recorder();
        assert!(recorder.lock().is_ok());

        // Test with_recorder
        let mode = with_recorder(|r| r.get_mode());
        assert_eq!(mode, Some(RecorderMode::None));

        // Test with_recorder_mut
        let result = with_recorder_mut(|r| {
            r.mode = RecorderMode::Record;
            r.get_mode()
        });
        assert_eq!(result, Some(RecorderMode::Record));
    });
}

#[test]
fn replay_selection_survives_file_before_production_order() {
    use GameMessageType::*;
    let mut recorder = Recorder::new_owned(RecorderOwnerInputs {
        map: String::new(),
        seed: 0,
        replay_directory: PathBuf::new(),
        exe_crc: 0,
        ini_crc: 0,
        save_stats: false,
        stats_directory: PathBuf::new(),
    });
    recorder.file = Some(tempfile::tempfile().unwrap());
    let messages = [
        CreateSelectedGroup(true, vec![263]),
        QueueUnitCreate(2665, 1),
        CreateSelectedGroupNoSound(false, vec![264, 265]),
        RemoveFromSelectedGroup(vec![263, 265]),
        SelectedGroupCommand(3),
        DestroySelectedGroup(3),
    ];
    for ty in &messages {
        recorder
            .write_to_file(&GameMessage::with_player(ty.clone(), 0))
            .unwrap();
    }
    recorder.file.as_mut().unwrap().rewind().unwrap();
    for ty in messages {
        recorder.read_next_frame();
        recorder.append_next_command();
        let decoded = recorder.drain_pending_commands();
        assert_eq!(decoded.len(), 1);
        assert_eq!(decoded[0].get_type(), &ty);
        assert!(decoded[0].get_arguments().is_empty());
    }
}

#[test]
fn test_pixel_region_writes_lo_hi_not_xywh() {
    // C++ BaseType.h IRegion2D { lo, hi }; Recorder.cpp writeArgument PIXELREGION.
    let region = crate::common::message_stream::game_message::IRegion2D {
        x: 100,
        y: 100,
        width: 100,
        height: 100,
    };
    let mut buf = Vec::new();
    Recorder::write_argument(
        &mut buf,
        &GameMessageArgumentType::PixelRegion(region.clone()),
    )
    .unwrap();
    assert_eq!(
        buf,
        [
            100i32.to_le_bytes(),
            100i32.to_le_bytes(),
            200i32.to_le_bytes(),
            200i32.to_le_bytes()
        ]
        .concat()
    );
    let decoded = Recorder::read_argument(
        &mut buf.as_slice(),
        GameMessageArgumentDataType::PixelRegion,
    )
    .unwrap();
    match decoded {
        GameMessageArgumentType::PixelRegion(got) => {
            assert_eq!(got.x, 100);
            assert_eq!(got.y, 100);
            assert_eq!(got.width, 100);
            assert_eq!(got.height, 100);
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn test_start_recording_preserves_lobby_slots() {
    super::legacy_fixture_isolation::run(
        module_path!(),
        "test_start_recording_preserves_lobby_slots",
        || {
            let temp = tempfile::tempdir().unwrap();
            {
                let global = ensure_global_data();
                let mut data = global.write();
                data.set_path_user_data(temp.path().to_string_lossy().to_string());
                data.files.map_name = "Maps/LobbySlots.map".to_string();
                data.pending_file.clear();
            }

            let mut lobby = ReplayGameInfo::new();
            lobby.set_map("Maps/LobbySlots.map".to_string());
            lobby.set_seed(42);
            lobby.set_crc_interval(100);
            lobby.slots[0] = ReplaySlot {
                name: "Host".to_string(),
                ip: 0x0A00_0001,
                is_human: true,
                is_observer: false,
                is_occupied: true,
                color: 3,
                player_template: 4,
                start_pos: 1,
                team: 0,
                nat: 2,
                port: 8086,
                accepted: true,
                has_map: true,
                ai_difficulty: 0,
                is_open: false,
            };
            lobby.slots[1] = ReplaySlot {
                name: String::new(),
                ip: 0,
                is_human: false,
                is_observer: false,
                is_occupied: true,
                color: 1,
                player_template: 2,
                start_pos: 2,
                team: 1,
                nat: 0,
                port: 0,
                accepted: false,
                has_map: false,
                ai_difficulty: 2,
                is_open: false,
            };

            let mut writer = Recorder::new();
            writer.set_recording_lobby(lobby, 0);
            // Zero is a selected match seed, not an absent value that may inherit
            // the lobby/process seed (42) during Recorder::reset.
            writer.set_recording_match(0, false);
            writer.start_recording(1, 2, 0, 30).unwrap();
            assert_eq!(writer.get_game_info().seed, 0);
            writer.stop_recording();

            let replay_name = format!(
                "{}{}",
                writer.last_replay_filename(),
                writer.replay_extension()
            );
            let mut reader = Recorder::new();
            assert!(reader.playback_file(replay_name).unwrap());
            assert_eq!(
                reader.get_game_info().seed,
                0,
                "recorded owner seed survives the native replay header"
            );
            let slot0 = reader.get_game_info().get_slot(0).unwrap();
            assert_eq!(slot0.name, "Host");
            assert_eq!(slot0.color, 3);
            assert_eq!(slot0.player_template, 4);
            assert_eq!(slot0.start_pos, 1);
            assert_eq!(slot0.team, 0);
            assert_eq!(slot0.nat, 2);
            let slot1 = reader.get_game_info().get_slot(1).unwrap();
            assert!(slot1.is_occupied);
            assert!(!slot1.is_human);
            assert_eq!(slot1.color, 1);
            assert_eq!(slot1.start_pos, 2);
            assert_eq!(slot1.team, 1);
        },
    );
}

#[test]
fn test_logic_crc_from_file_reaches_handle_crc_message() {
    super::legacy_fixture_isolation::run(
        module_path!(),
        "test_logic_crc_from_file_reaches_handle_crc_message",
        || {
            let temp = tempfile::tempdir().unwrap();
            {
                let global = ensure_global_data();
                let mut data = global.write();
                data.set_path_user_data(temp.path().to_string_lossy().to_string());
                data.files.map_name = "Maps/CrcPath.map".to_string();
                data.pending_file.clear();
            }

            let mut writer = Recorder::new();
            writer.start_recording(1, 2, 0, 30).unwrap();
            writer.set_current_frame(5);
            writer
                .write_to_file(&GameMessage::new(GameMessageType::LogicCRC(0xCAFE_BABE)))
                .unwrap();
            writer.stop_recording();

            let replay_name = format!(
                "{}{}",
                writer.last_replay_filename(),
                writer.replay_extension()
            );
            let mut reader = Recorder::new();
            reader.set_current_frame(5);
            assert!(reader.playback_file(replay_name).unwrap());
            reader.update();
            assert!(!reader.saw_crc_mismatch());
            reader.notify_logic_crc(0xCAFE_BABE, 0);
            assert!(!reader.saw_crc_mismatch());
            reader.set_current_frame(6);
            reader.notify_logic_crc(0xDEAD_BEEF, 0);
            assert!(reader.saw_crc_mismatch());
        },
    );
}

#[test]
fn set_replay_camera_file_args_match_cpp_six_layout() {
    let coord = Coord3D {
        x: 8.0,
        y: 1.0,
        z: 3.0,
    };
    let mut msg = GameMessage::new(GameMessageType::SetReplayCamera(coord.clone(), 0.25, 1.5));
    msg.append_location_argument(coord.clone());
    msg.append_real_argument(0.25);
    msg.append_real_argument(0.5);
    msg.append_real_argument(1.5);
    msg.append_integer_argument(2);
    msg.append_pixel_argument(ICoord2D { x: 10, y: 20 });

    let args = set_replay_camera_file_args(&msg, &coord, 0.25, 1.5);
    assert_eq!(args.len(), 6);
    match &args[0] {
        GameMessageArgumentType::Location(loc) => assert!((loc.x - 8.0).abs() < f32::EPSILON),
        other => panic!("expected location, got {other:?}"),
    }
    match &args[1] {
        GameMessageArgumentType::Real(angle) => assert!((*angle - 0.25).abs() < f32::EPSILON),
        other => panic!("expected angle, got {other:?}"),
    }
    match &args[2] {
        GameMessageArgumentType::Real(pitch) => assert!((*pitch - 0.5).abs() < f32::EPSILON),
        other => panic!("expected pitch, got {other:?}"),
    }
    match &args[3] {
        GameMessageArgumentType::Real(zoom) => assert!((*zoom - 1.5).abs() < f32::EPSILON),
        other => panic!("expected zoom, got {other:?}"),
    }
    match &args[4] {
        GameMessageArgumentType::Integer(cursor) => assert_eq!(*cursor, 2),
        other => panic!("expected cursor int, got {other:?}"),
    }
    match &args[5] {
        GameMessageArgumentType::Pixel(pixel) => {
            assert_eq!(pixel.x, 10);
            assert_eq!(pixel.y, 20);
        }
        other => panic!("expected pixel, got {other:?}"),
    }
}

#[test]
fn playback_file_appends_new_game_to_the_message_stream() {
    super::legacy_fixture_isolation::run(
        module_path!(),
        "playback_file_appends_new_game_to_the_message_stream",
        || {
            // C++ Recorder.cpp:1123-1134 appends MSG_NEW_GAME to TheMessageStream
            // (not TheCommandList). stopPlayback :447 appends MSG_CLEAR_GAME_DATA.
            let temp = tempfile::tempdir().unwrap();
            {
                let global = ensure_global_data();
                let mut data = global.write();
                data.set_path_user_data(temp.path().to_string_lossy().to_string());
                data.files.map_name = "Maps/PlaybackStream.map".to_string();
                data.pending_file.clear();
            }

            let mut writer = Recorder::new();
            writer.start_recording(1, 2, 3, 60).unwrap();
            writer.set_current_frame(2);
            writer
                .write_to_file(&GameMessage::new(GameMessageType::LogicCRC(0x0BAD_F00D)))
                .unwrap();
            writer.stop_recording();
            let replay_name = format!(
                "{}{}",
                writer.last_replay_filename(),
                writer.replay_extension()
            );

            {
                let stream = get_message_stream();
                stream
                    .write()
                    .expect("MessageStream RwLock poisoned")
                    .clear_messages();
            }

            let mut reader = Recorder::new();
            reader.set_game_mode_provider(Some(Arc::new(|| GAME_NONE)));
            assert!(reader.playback_file(replay_name).unwrap());

            {
                let stream = get_message_stream();
                let guard = stream.read().expect("MessageStream RwLock poisoned");
                let types: Vec<_> = guard
                    .get_messages()
                    .iter()
                    .map(|msg| msg.get_type().clone())
                    .collect();
                assert!(
                    types
                        .iter()
                        .any(|ty| matches!(ty, GameMessageType::NewGame)),
                    "playbackFile must append MSG_NEW_GAME to TheMessageStream, got {types:?}"
                );
            }

            reader.stop_playback();
            {
                let stream = get_message_stream();
                let guard = stream.read().expect("MessageStream RwLock poisoned");
                let types: Vec<_> = guard
                    .get_messages()
                    .iter()
                    .map(|msg| msg.get_type().clone())
                    .collect();
                assert!(
                    types
                        .iter()
                        .any(|ty| matches!(ty, GameMessageType::ClearGameData)),
                    "stopPlayback must append MSG_CLEAR_GAME_DATA to TheMessageStream, got {types:?}"
                );
            }
        },
    );
}
