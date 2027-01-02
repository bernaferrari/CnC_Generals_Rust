use super::*;

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn challenge_checkpoint_preserves_typed_lobby_record() {
    use game_engine::System::{CampaignManagerXferState, ChallengeGameInfoXfer, ChallengeSlotXfer};

    let root = tempfile::tempdir().expect("checkpoint directory");
    let manager = SaveFileManager::with_save_directory(root.path().to_path_buf());
    let mut lobby = ChallengeGameInfoXfer {
        preorder_mask: 0x1234_5678,
        crc_interval: 77,
        in_game: true,
        game_id: -17,
        map_name: "Maps/Challenge/Challenge.map".into(),
        map_crc: 91,
        map_size: 123,
        map_mask: -2,
        seed: -3,
        superweapon_restriction: 1,
        starting_cash: 50_000,
        ..Default::default()
    };
    lobby.slots[0] = ChallengeSlotXfer {
        state: 5,
        name: "AΩ".into(),
        is_accepted: true,
        is_muted: false,
        color: 3,
        start_pos: 2,
        player_template: 6,
        team_number: -1,
        orig_color: 4,
        orig_start_pos: -1,
        orig_player_template: -1,
    };
    lobby.slots[7].name = "Peer".into();
    lobby.slots[7].is_muted = true;
    let state = CampaignManagerXferState {
        campaign: "Challenge".into(),
        campaign_label: "Generals Challenge".into(),
        mission: "ChallengeFixture".into(),
        mission_number: Some(3),
        rank_points: 40,
        difficulty: 2,
        is_challenge: true,
        challenge_info: Some(lobby),
        generals_template: 6,
    };

    let (path, saved) = manager.save_campaign_checkpoint(
        "Maps/Challenge/Challenge.map",
        "Challenge checkpoint",
        &state,
    );
    saved.expect("write the typed campaign archive");
    assert_eq!(path, manager.get_save_path("00000000"));
    let (info, restored) = manager
        .read_mission_checkpoint("00000000")
        .expect("decode the saved campaign");
    assert_eq!(info.filename, "00000000");
    assert_eq!(info.map_name, "Maps/Challenge/Challenge.map");
    assert_eq!(restored.campaign, state.campaign);
    assert_eq!(restored.campaign_label, state.campaign_label);
    assert_eq!(restored.mission, state.mission);
    assert_eq!(restored.mission_number, state.mission_number);
    assert_eq!(restored.rank_points, state.rank_points);
    assert_eq!(restored.difficulty, state.difficulty);
    assert!(restored.is_challenge);
    assert_eq!(restored.challenge_info, state.challenge_info);
    assert_eq!(restored.generals_template, state.generals_template);

    // An intact list entry must never authorize a restart with missing progress.
    let mut bytes = std::fs::read(&path).unwrap();
    bytes.truncate(bytes.len() - 4);
    std::fs::write(&path, bytes).unwrap();
    assert_eq!(manager.get_save_info("00000000").unwrap().save_type, SaveFileType::Mission);
    assert!(manager.read_mission_checkpoint("00000000").is_err());
}

#[cfg(target_os = "macos")]
#[test]
fn archive_decoder_fits_a_constrained_native_stack() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "archive_decoder_fits_a_constrained_native_stack",
        || {
            let bytes = encode_snapshot_archive(&WorldSnapshot::default(), &fixture_save_info());
            let frame = std::thread::Builder::new()
                .stack_size(768 * 1024)
                .spawn(move || {
                    decode_versioned_save_archive(&bytes)
                        .unwrap()
                        .snapshot
                        .frame_number
                })
                .expect("spawn constrained archive decoder")
                .join()
                .expect("decode on constrained stack");
            assert_eq!(frame, 0);
        },
    );
}

#[test]
fn save_slot_path_uses_the_saved_games_directory_and_extension() {
    let manager = SaveFileManager::new();
    let save_path = manager.get_save_path("test_save");
    assert_eq!(
        save_path.file_stem().and_then(std::ffi::OsStr::to_str),
        Some("test_save")
    );
    assert_eq!(
        save_path.extension().and_then(std::ffi::OsStr::to_str),
        Some(SAVE_EXTENSION)
    );
    assert_eq!(save_path.parent(), Some(manager.save_directory.as_path()));
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn profile_slot_operations_cannot_target_an_external_archive() {
    let directory = tempfile::tempdir().unwrap();
    let mut manager = SaveFileManager::with_save_directory(directory.path().join("profile"));
    manager.init().unwrap();
    let external = directory.path().join("outside.sav");
    let info = fixture_save_info();
    let original = encode_snapshot_archive(&WorldSnapshot::default(), &info);
    std::fs::write(&external, &original).unwrap();
    let world = GameLogic::new();
    let absolute = directory.path().join("outside");
    for name in ["../outside", r"..\outside", absolute.to_str().unwrap()] {
        assert!(!manager.save_exists(name));
        assert!(matches!(
            manager.save_game(name, &world, &info),
            Err(SaveLoadError::InvalidFormat)
        ));
        assert!(matches!(
            manager.load_game_snapshot(name),
            Err(SaveLoadError::InvalidFormat)
        ));
        assert!(matches!(
            manager.get_save_info(name),
            Err(SaveLoadError::InvalidFormat)
        ));
        assert!(matches!(
            manager.read_mission_checkpoint(name),
            Err(SaveLoadError::InvalidFormat)
        ));
        assert!(manager.rename_save(name, "outside").is_err());
        assert!(manager.delete_existing_save(name).is_err());
    }
    assert_eq!(std::fs::read(&external).unwrap(), original);
    let imported = SaveFileManager::get_save_info_from_path(&external).unwrap();
    assert_eq!(imported.description, info.description);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn rename_updates_both_save_labels_and_keeps_the_slot_time_and_preview() {
    let directory = tempfile::tempdir().unwrap();
    let manager = SaveFileManager::with_save_directory(directory.path());
    let path = manager.get_save_path("00000001");
    let info = fixture_save_info();
    let original = encode_snapshot_archive(&WorldSnapshot::default(), &info);
    std::fs::write(&path, &original).unwrap();
    let preview = crate::cnc_game_engine::save_preview::image_path(&path, info.save_date);
    let metadata = path.with_extension("preview.json");
    let payload = serde_json::to_vec(&serde_json::json!({
        "save_date": info.save_date,
        "preview": { "elapsed_seconds": 17, "mode": "Skirmish", "faction": "USA" }
    })).unwrap();
    std::fs::write(&preview, b"thumbnail").unwrap();
    std::fs::write(&metadata, &payload).unwrap();

    assert!(manager.rename_save("../00000001", "Outside").is_err());
    for invalid in [" ", "two\nlines", &"é".repeat(65)] {
        assert!(manager.rename_save("00000001", invalid).is_err());
    }
    assert_eq!(std::fs::read(&path).unwrap(), original);

    manager.rename_save("00000001", "  São Paulo  ").unwrap();
    let rows = manager.list_saves().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].filename, "00000001");
    assert_eq!(rows[0].save_info.description, "São Paulo");
    assert_eq!(rows[0].save_info.save_date, info.save_date);
    #[cfg(feature = "game_client")]
    assert_eq!(save_list_label(&rows[0].save_info).0, "São Paulo");
    let mut archive = SaveFileManager::read_archive(&path).unwrap();
    assert_eq!(archive.save_info.display_name, "São Paulo");
    assert_eq!(archive.save_info.description, "São Paulo");
    archive.save_info = info;
    assert_eq!(encode_versioned_archive(&archive), original);
    assert_eq!(std::fs::read(&preview).unwrap(), b"thumbnail");
    assert_eq!(std::fs::read(&metadata).unwrap(), payload);
    let capture = crate::cnc_game_engine::save_preview::read(&path, &rows[0].save_info).unwrap();
    assert_eq!(capture.image.as_deref(), Some(preview.as_path()));
    assert_eq!(capture.elapsed_seconds, 17);

    manager.delete_existing_save("00000001").unwrap();
    assert!(!path.exists() && !preview.exists() && !metadata.exists());
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn failed_rename_leaves_a_damaged_slot_untouched() {
    let directory = tempfile::tempdir().unwrap();
    let manager = SaveFileManager::with_save_directory(directory.path());
    let path = manager.get_save_path("damaged");
    std::fs::write(&path, b"broken save").unwrap();
    assert!(manager.rename_save("damaged", "New title").is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"broken save");
}

#[test]
fn save_list_sorts_slots_and_ignores_slots_without_metadata() {
    let directory = tempfile::tempdir().unwrap();
    let manager = SaveFileManager::with_save_directory(directory.path());
    let snapshot = WorldSnapshot::default();
    let mut info = fixture_save_info();
    info.pristine_map_name = Some("Maps/Example/Example.map".into());
    let older = encode_snapshot_archive(&snapshot, &info);
    std::fs::write(manager.get_save_path("older"), &older).unwrap();
    let payload = generals_save::decompress_payload(&older).unwrap();
    let compressed = zstd::bulk::compress(&payload, generals_save::ZSTD_LEVEL).unwrap();
    let without_metadata = generals_save::frame_compressed(payload.len(), &compressed);
    std::fs::write(manager.get_save_path("no-metadata"), without_metadata).unwrap();
    assert!(manager.get_save_info("no-metadata").is_err());

    info.save_date += std::time::Duration::from_secs(60);
    let current = encode_snapshot_archive(&snapshot, &info);
    std::fs::write(manager.get_save_path("newer"), current).unwrap();

    let saves = manager.list_saves().unwrap();
    assert_eq!(saves.len(), 2);
    assert_eq!(saves[0].filename, "newer");
    assert_eq!(saves[1].filename, "older");
    for slot in saves {
        assert_eq!(
            slot.save_info.pristine_map_name.as_deref(),
            info.pristine_map_name.as_deref()
        );
        assert_eq!(slot.save_info.description, info.description);
    }
}

#[test]
fn oversized_slots_are_rejected_without_removing_scratch_maps() {
    let directory = tempfile::tempdir().unwrap();
    let manager = SaveFileManager::with_save_directory(directory.path());
    let scratch = directory.path().join("in-use.map");
    std::fs::write(&scratch, b"current map").unwrap();
    let mut file = File::create(manager.get_save_path("oversized")).unwrap();
    file.write_all(&generals_save::frame_compressed(4, &[]))
        .unwrap();
    file.set_len(128 * 1024).unwrap();
    drop(file);

    assert!(matches!(
        manager.load_game_snapshot("oversized"),
        Err(SaveLoadError::Corrupted(_))
    ));
    assert!(matches!(
        manager.get_save_info("oversized"),
        Err(SaveLoadError::Corrupted(_))
    ));
    assert!(matches!(
        manager.read_mission_checkpoint("oversized"),
        Err(SaveLoadError::Corrupted(_))
    ));
    assert_eq!(std::fs::read(scratch).unwrap(), b"current map");
}

#[test]
fn extensionless_map_source_round_trips_with_a_valid_scratch_name() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("Extensionless Map");
    std::fs::write(&source, b"map fixture").unwrap();
    let save_dir = directory.path().join("slots");
    let mut manager = SaveFileManager::with_save_directory(&save_dir);
    manager.init().unwrap();
    let mut info = fixture_save_info();
    info.map_name = source.to_string_lossy().into_owned();

    manager
        .save_game("candidate", &GameLogic::new(), &info)
        .unwrap();
    let stale_scratch = save_dir.join("stale.MAP");
    std::fs::write(&stale_scratch, b"previous map fixture").unwrap();
    let slot = manager.get_save_path("candidate");
    let original_slot = std::fs::read(&slot).unwrap();

    let decoded = manager.load_game_snapshot("candidate").unwrap();

    let scratch = Path::new(&decoded.save_info.map_name);
    assert!(scratch.starts_with(save_dir.join(".maps")));
    assert_eq!(scratch.file_name().unwrap(), "embedded.map");
    assert_eq!(std::fs::read(scratch).unwrap(), b"map fixture");
    assert_eq!(
        std::fs::read(stale_scratch).unwrap(),
        b"previous map fixture"
    );
    assert_eq!(std::fs::read(slot).unwrap(), original_slot);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn concurrent_map_extraction_publishes_complete_bytes_and_repairs_stale_cache() {
    let directory = tempfile::tempdir().unwrap();
    let map = SaveMapArchive {
        save_game_map: "Save\\Same.map".into(),
        portable_pristine_map_name: "Maps\\Same\\Same.map".into(),
        game_mode: SAVED_GAME_MODE_SINGLE_PLAYER,
        map_bytes: (0..=255).cycle().take(128 * 1024 + 17).collect(),
        source_game_info: None,
    };
    let ready = std::sync::Barrier::new(4);
    let paths = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..4)
            .map(|_| {
                scope.spawn(|| {
                    ready.wait();
                    let (path, _) = extract_archived_map(&map, directory.path(), "")
                        .unwrap()
                        .unwrap();
                    assert_eq!(std::fs::read(&path).unwrap(), map.map_bytes);
                    path
                })
            })
            .collect();
        workers
            .into_iter()
            .map(|w| w.join().unwrap())
            .collect::<Vec<_>>()
    });
    assert!(paths.iter().all(|path| path == &paths[0]));
    std::fs::write(&paths[0], vec![0; map.map_bytes.len()]).unwrap();
    let (repaired, _) = extract_archived_map(&map, directory.path(), "")
        .unwrap()
        .unwrap();
    assert_eq!(repaired, paths[0]);
    assert_eq!(std::fs::read(repaired).unwrap(), map.map_bytes);
}

#[test]
fn archive_cannot_extract_its_map_over_another_save() {
    let directory = tempfile::tempdir().unwrap();
    let mut manager = SaveFileManager::with_save_directory(directory.path());
    manager
        .save_game("candidate", &GameLogic::new(), &fixture_save_info())
        .unwrap();
    let other = manager.get_save_path("other");
    std::fs::write(&other, b"existing save").unwrap();
    rewrite_versioned_save_archive(&manager.get_save_path("candidate"), |archive| {
        let map = archive.map.as_mut().unwrap();
        map.save_game_map = "Save\\other.sav".into();
        map.map_bytes = b"embedded map".to_vec();
    });

    assert!(matches!(
        manager.load_game_snapshot("candidate"),
        Err(SaveLoadError::Corrupted(_))
    ));
    assert_eq!(std::fs::read(other).unwrap(), b"existing save");
}

#[test]
fn archives_from_unknown_formats_are_refused() {
    let valid = encode_snapshot_archive(&WorldSnapshot::default(), &fixture_save_info());
    for unsupported in [0_u32, generals_save::FORMAT_VERSION + 1, u32::MAX] {
        let mut wrong_version = valid.clone();
        wrong_version[8..12].copy_from_slice(&unsupported.to_le_bytes());
        assert!(matches!(
            decode_versioned_save_archive(&wrong_version),
            Err(SaveLoadError::VersionMismatch {
                expected,
                actual,
            }) if expected == generals_save::FORMAT_VERSION && actual == unsupported
        ));
    }
}

#[test]
fn default_save_directory_is_user_data_save_like_popup() {
    let host = crate::subsystem_manager::resolve_save_directory();
    let popup = crate::subsystem_manager::resolve_save_directory();
    assert_eq!(
        host, popup,
        "host SaveFileManager and Popup TheGameState must share UserData/Save"
    );
    assert_eq!(host.file_name().and_then(|s| s.to_str()), Some("Save"));
    let manager = SaveFileManager::new();
    assert_eq!(manager.save_directory(), host.as_path());
}

#[test]
fn host_save_kind_survives_listing_and_versioned_archive_decode() {
    let directory = tempfile::tempdir().unwrap();
    let mut manager = SaveFileManager::with_save_directory(directory.path());
    let world = GameLogic::new();
    for (filename, save_type) in [
        ("ordinary", SaveFileType::Normal),
        ("quick", SaveFileType::QuickSave),
        ("automatic", SaveFileType::AutoSave),
    ] {
        let info = SaveGameInfo {
            save_type,
            ..fixture_save_info()
        };
        manager.save_game(filename, &world, &info).unwrap();

        let data = std::fs::read(manager.get_save_path(filename)).unwrap();
        assert_eq!(
            &data[..VERSIONED_SAVE_MAGIC.len()],
            VERSIONED_SAVE_MAGIC,
            "production saves use the versioned serde container"
        );

        let reported = manager
            .list_saves()
            .unwrap()
            .into_iter()
            .find(|save| save.filename == filename)
            .unwrap();
        assert_eq!(reported.save_info.save_type, save_type);
        let loaded = manager.load_game_snapshot(filename).unwrap();
        assert_eq!(loaded.save_info.save_type, save_type);
    }
}

#[test]
fn mission_save_round_trip_does_not_restore_or_require_gameplay_cash() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "mission_save_round_trip_does_not_restore_or_require_gameplay_cash",
        || {
            let directory = tempfile::tempdir().unwrap();
            let mut manager = SaveFileManager::with_save_directory(directory.path());
            manager.init().unwrap();
            let source = GameLogic::new();
            let mut info = fixture_save_info();
            info.save_type = SaveFileType::Mission;
            info.filename = "cash_mission".into();
            manager.save_game("cash_mission", &source, &info).unwrap();
            let bytes = std::fs::read(manager.get_save_path("cash_mission")).unwrap();
            assert_eq!(
                &bytes[..VERSIONED_SAVE_MAGIC.len()],
                VERSIONED_SAVE_MAGIC,
                "mission checkpoints use the same versioned archive container"
            );
            let mut receiving = GameLogic::new();
            let mut player = Player::new(3, Team::USA, "Existing match", true);
            player.resources.supplies = 987;
            receiving.add_player(player);
            let restored = manager.load_game("cash_mission", &mut receiving).unwrap();
            assert_eq!(restored.save_type, SaveFileType::Mission);
            assert_eq!(receiving.get_players().len(), 1);
            assert_eq!(receiving.get_player(3).unwrap().resources.supplies, 987);
        },
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn autosave_rotation_protects_manual_overwrites_and_unreadable_files() {
    let directory = tempfile::tempdir().unwrap();
    let mut manager = SaveFileManager::with_save_directory(directory.path());
    let world = GameLogic::new();
    for (number, seconds) in [(1, 9), (2, 5), (3, 7)] {
        let slot = manager.next_autosave_slot(3).unwrap();
        assert_eq!(slot, format!("autosave_{number:02}"));
        let info = SaveGameInfo {
            filename: slot.clone(),
            save_type: SaveFileType::AutoSave,
            save_date: UNIX_EPOCH + std::time::Duration::from_secs(seconds),
            ..fixture_save_info()
        };
        manager.save_game(&slot, &world, &info).unwrap();
    }
    assert_eq!(manager.next_autosave_slot(3).unwrap(), "autosave_02");
    manager.save_game("autosave_02", &world, &fixture_save_info()).unwrap();
    assert_eq!(manager.next_autosave_slot(3).unwrap(), "autosave_03");
    let bad = manager.get_save_path("autosave_01");
    std::fs::write(&bad, b"protected").unwrap();
    assert_eq!(manager.next_autosave_slot(2), None);
    assert_eq!(std::fs::read(bad).unwrap(), b"protected");
    assert_eq!(manager.load_game_snapshot("autosave_02").unwrap().save_info.save_type, SaveFileType::Normal);
    assert_eq!(manager.load_game_snapshot("autosave_03").unwrap().save_info.save_type, SaveFileType::AutoSave);
}

#[test]
fn drawable_fade_clock_distinguishes_new_archives_without_relabeling_old_saves() {
    let mut world = GameLogic::new();
    let id = spawn_saved_crate(&mut world, "FadingCrate");
    world.set_current_frame(1010);
    world.host_object_mut(id).unwrap().start_drawable_fade_in(30, 1000);
    let snapshot = crate::save_load::snapshot::SnapshotBuilder::default()
        .create_world_snapshot(&world)
        .unwrap();
    let bytes = encode_snapshot_archive(&snapshot, &fixture_save_info());
    let mut archive = decode_versioned_archive(&bytes);
    assert_eq!(archive.drawable_fade_clock, Some(DrawableFadeClock::ElapsedLogicFrames));
    assert_eq!(archive.snapshot.world_runtime.drawable_xfer[0].time_elapsed_fade, 10);

    archive.drawable_fade_clock = None;
    let unmarked = decode_versioned_archive(&encode_versioned_archive(&archive));
    assert_eq!(unmarked.drawable_fade_clock, None);
    assert_eq!(unmarked.snapshot.world_runtime.drawable_xfer, archive.snapshot.world_runtime.drawable_xfer);
}
