use super::*;

#[test]
fn failed_map_admission_keeps_receiving_interpreter_for_display_and_logic() {
    let directory = tempfile::tempdir().unwrap();
    let missing = directory.path().join("Missing.map");
    let malformed = directory.path().join("Malformed.map");
    std::fs::write(&malformed, b"not a Chunky map").unwrap();
    let mut world = GameLogic::new();
    let mut peer = GameLogic::new();
    for (owner, difficulty) in [
        (&world, generals_game_domain::AIDifficulty::Hard),
        (&peer, generals_game_domain::AIDifficulty::Easy),
    ] {
        let mut frame = owner.script_interpreter().unwrap().frame_mut();
        frame.difficulty = difficulty;
        frame.freeze_by_debug = true;
    }
    for map in [&missing, &malformed] {
        assert!(!world.load_map(map.to_str().unwrap()));
        assert!(!world.scenario.map_load.map_loaded);
        assert!(world.scenario.scripting.session_scripts.is_some());
        assert_eq!(
            world.script_interpreter().unwrap().frame().difficulty,
            generals_game_domain::AIDifficulty::Hard
        );
        assert!(world.script_debug_frozen(None).unwrap());
        assert!(world.simulation_frozen_with_interpreter(None).unwrap());
        assert!(peer.script_debug_frozen(None).unwrap());
        assert_eq!(
            peer.script_interpreter().unwrap().frame().difficulty,
            generals_game_domain::AIDifficulty::Easy
        );
    }
    world.force_script_debug_continue(None).unwrap();
    world.rules.match_rules.game_mode = GameMode::Shell;
    let before = world.timing.frame;
    world.update_with_dt_budget(1.0 / 30.0, 1);
    assert_eq!(
        world.timing.frame,
        before.wrapping_add(1),
        "ordinary Menu/Shell logic must retain its real interpreter after failed map admission"
    );
    world
        .advance_receiving_camera_view(true, false, false, false, 33, None)
        .unwrap();
    assert!(!world.script_debug_frozen(None).unwrap());
    assert!(peer.script_debug_frozen(None).unwrap());
}

#[test]
fn map_admission_rejects_unreturned_interpreter_before_mutating_world() {
    let mut world = GameLogic::new();
    world.scenario.map_load.map_name = "Existing map".into();
    world.scenario.map_load.map_loaded = true;
    let engine = world.scenario.scripting.session_scripts.take().unwrap();
    let before = world.timing.frame;
    assert!(!world.load_map("unavailable-owner.map"));
    assert_eq!(world.scenario.map_load.map_name, "Existing map");
    assert!(world.scenario.map_load.map_loaded);
    assert_eq!(world.timing.frame, before);
    assert!(
        world.scenario.scripting.session_scripts.is_none(),
        "admission cannot fabricate a replacement for an outstanding loan"
    );
    world.scenario.scripting.session_scripts = Some(engine);
    assert!(world.script_debug_frozen(None).is_ok());
}

fn exercise_receiving_map_filesystems(first_map: &[u8], second_map: &[u8]) {
    use std::path::Path;
    use std::sync::{Arc, Mutex};

    fn owner(root: &Path) -> Arc<Mutex<crate::assets::AssetManager>> {
        let mut manager = crate::assets::AssetManager::new().unwrap();
        manager.archive_file_system_mut().set_local_search_roots([root.to_path_buf()]);
        Arc::new(Mutex::new(manager))
    }
    fn copy_map(root: &Path, source: &[u8], cash: u32) {
        let directory = root.join("Maps/Shared");
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(directory.join("Shared.map"), source).unwrap();
        std::fs::write(directory.join("map.ini"), "GameData\n DefaultStartingCash = 111\nEnd\n").unwrap();
        std::fs::write(directory.join("solo.ini"), format!("GameData\n DefaultStartingCash = {cash}\nEnd\n")).unwrap();
    }
    let first_root = tempfile::tempdir().unwrap();
    let second_root = tempfile::tempdir().unwrap();
    copy_map(first_root.path(), first_map, 1234);
    copy_map(second_root.path(), second_map, 5678);
    let mut first = GameLogic::new();
    let mut second = GameLogic::new();
    // GameData.ini supplies this required PartitionManager rule in application
    // startup; GameLogic::new deliberately has no admitted application rules.
    let movement = game_engine::common::ini::ini_game_data::CameraMovementRules::default()
        .overlay_ini_text("GameData\n PartitionCellSize = 40\nEnd\n")
        .unwrap();
    first.admit_camera_application_movement(movement);
    second.admit_camera_application_movement(movement);
    first.admit_new_game_starting_cash(None, 10_000);
    second.admit_new_game_starting_cash(None, 10_000);
    first.bind_application_assets(owner(first_root.path()));
    second.bind_application_assets(owner(second_root.path()));
    let name = "Maps/Shared/Shared.map";
    let mut phase = String::new();
    assert!(
        first.load_map_with_progress(name, |_, current| phase = current.to_owned()),
        "first map admission failed after phase {phase}"
    );
    let first_bounds = first.world_bounds();
    assert_eq!(first.rules.match_rules.skirmish_rules.starting_cash, 1234);
    phase.clear();
    assert!(
        second.load_map_with_progress(name, |_, current| phase = current.to_owned()),
        "second map admission failed after phase {phase}"
    );
    assert_eq!(second.rules.match_rules.skirmish_rules.starting_cash, 5678);
    assert_ne!(first_bounds, second.world_bounds(), "distinct map geometry must not resolve to one owner");
    assert_eq!(first.world_bounds(), first_bounds);
    assert_eq!(first.rules.match_rules.skirmish_rules.starting_cash, 1234);
    phase.clear();
    assert!(
        first.load_map_with_progress(name, |_, current| phase = current.to_owned()),
        "first map readmission failed after phase {phase}"
    );
    assert_eq!(first.world_bounds(), first_bounds);
    assert_eq!(first.rules.match_rules.skirmish_rules.starting_cash, 1234);
    assert_eq!(second.rules.match_rules.skirmish_rules.starting_cash, 5678);
}

#[test]
fn interleaved_maps_and_companions_use_the_receiving_filesystem() {
    fn map(size: i32, height: u8) -> Vec<u8> {
        let mut out = game_engine::common::system::DataChunkOutput::new();
        out.open_data_chunk("HeightMapData", 3);
        for value in [size, size, 1, size * size] {
            out.write_int(value);
        }
        for _ in 0..size * size {
            out.write_byte(height);
        }
        out.close_data_chunk();
        out.open_data_chunk("SidesList", 2);
        out.write_int(2);
        for name in ["", "FixtureCivilian"] {
            let mut side = game_engine::common::dict::Dict::new();
            side.set_ascii_string(game_engine::common::well_known_keys::key_player_name(), name);
            side.set_ascii_string(game_engine::common::well_known_keys::key_player_faction(), "FactionCivilian");
            out.write_dict(&side);
            out.write_int(0);
        }
        out.write_int(0);
        out.close_data_chunk();
        out.into_ckmp_bytes()
    }
    exercise_receiving_map_filesystems(&map(21, 3), &map(31, 7));
}

#[test]
#[ignore = "requires extracted retail maps"]
fn interleaved_real_maps_and_companions_use_the_receiving_filesystem() {
    fn retail_map(relative: &str) -> Vec<u8> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .map(|root| root.join("windows_game/extracted_big_files/MapsZH/Maps").join(relative))
            .find(|path| path.is_file())
            .expect("extracted retail maps required for this explicit retail test");
        std::fs::read(path).unwrap()
    }
    exercise_receiving_map_filesystems(
        &retail_map("Lone Eagle/Lone Eagle.map"),
        &retail_map("ShellMapMD/ShellMapMD.map"),
    );
}
