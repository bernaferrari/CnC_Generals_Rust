use crate::game_logic::{AIState, GameLogic, ObjectAudio, Player};
use crate::save_load::snapshot::{
    ClientDrawableWorldSnapshot, ModuleSnapshot, SnapshotBuilder, WorldSnapshot,
};
use crate::save_load::{GameDifficulty, SaveFileManager, SaveFileType, SaveGameInfo, SaveLoadError};
use generals_game_domain::{ObjectId, Team};
use glam::Vec3;
use std::time::{Duration, SystemTime};

fn cave_world(capacity: i32) -> (GameLogic, ObjectId, ObjectId, ObjectId, ObjectId) {
    let mut logic = GameLogic::new();
    logic.admit_tunnel_capacity_baseline(capacity);
    for (id, team, name) in [(0, Team::USA, "CaveUSA"), (3, Team::Neutral, "CaveNeutral")] {
        logic.add_player(Player::new(id, team, name, true).with_script_identity(name));
    }
    // C++ loads Object INI before NewGame: the entrance authors CaveContain
    // and the rider an AIUpdateInterface and Locomotor.
    crate::fixture_content::admit_fixture_objects(
        &mut logic,
        &[
            crate::fixture_content::FixtureObject::new("SavedCaveEntrance")
                .kind_of("STRUCTURE SELECTABLE")
                .health(500.0)
                .module("Behavior = CaveContain CaveTag\n CaveIndex = 5\nEnd"),
            crate::fixture_content::FixtureObject::new("SavedCaveInfantry")
                .kind_of("INFANTRY SELECTABLE")
                .health(100.0)
                .walker(),
            crate::fixture_content::FixtureObject::new("SavedNonCaveTransport")
                .kind_of("VEHICLE SELECTABLE")
                .health(200.0)
                .module("Behavior = TransportContain FixtureContain\n Slots = 2\nEnd"),
        ],
    );
    let first = logic
        .create_object("SavedCaveEntrance", Team::Neutral, Vec3::ZERO)
        .unwrap();
    let second = logic
        .create_object(
            "SavedCaveEntrance",
            Team::Neutral,
            Vec3::new(40.0, 0.0, 0.0),
        )
        .unwrap();
    let neutral = logic.host_default_team_id(3).unwrap();
    assert!(
        logic
            .set_host_object_team_with_effects(first, neutral, &mut Default::default())
            .unwrap()
    );
    assert!(
        logic
            .set_host_object_team_with_effects(second, neutral, &mut Default::default())
            .unwrap()
    );
    let a = logic
        .create_object("SavedCaveInfantry", Team::USA, Vec3::ZERO)
        .unwrap();
    let b = logic
        .create_object("SavedCaveInfantry", Team::USA, Vec3::ZERO)
        .unwrap();
    (logic, first, second, a, b)
}

fn enter_cave(logic: &mut GameLogic, rider: ObjectId, cave: ObjectId) {
    let object = logic.host_object_mut(rider).unwrap();
    object.target = Some(cave);
    object.set_ai_state(
        AIState::Entering,
        0,
        &mut ObjectAudio::record(&mut Vec::new()),
    );
    logic.try_physics_collide(rider, cave, 1.0).unwrap();
    assert_eq!(logic.host_object(rider).unwrap().contained_by, Some(cave));
}

fn occupied_cave_source() -> (GameLogic, ObjectId, ObjectId, ObjectId, ObjectId) {
    let (mut source, first, second, a, b) = cave_world(3);
    enter_cave(&mut source, b, second);
    enter_cave(&mut source, a, first);
    (source, first, second, a, b)
}

#[test]
fn cave_saved_world_continues_in_receiving_capacity_without_touching_same_id_peer() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "cave_saved_world_continues_in_receiving_capacity_without_touching_same_id_peer",
        || {
            let (source, first, second, a, b) = occupied_cave_source();
            let (mut receiving, rf, rs, ra, rb) = cave_world(2);
            let (mut peer, pf, ps, pa, pb) = cave_world(1);
            assert_eq!((first, second, a, b), (rf, rs, ra, rb));
            assert_eq!((first, second, a, b), (pf, ps, pa, pb));
            enter_cave(&mut peer, a, first);

            let dir = tempfile::TempDir::new().unwrap();
            let mut manager = SaveFileManager::with_save_directory(dir.path());
            manager.init().unwrap();
            let info = SaveGameInfo {
                pristine_map_name: None,
                filename: "caves".into(),
                display_name: "Caves".into(),
                description: String::new(),
                map_name: "CaveMap".into(),
                campaign_side: None,
                mission_number: None,
                save_date: SystemTime::now(),
                game_version: env!("CARGO_PKG_VERSION").into(),
                play_time: Duration::ZERO,
                difficulty: GameDifficulty::Medium,
                save_type: SaveFileType::Normal,
            };
            manager
                .save_game_with_client_drawable_snapshot(
                    "caves",
                    &source,
                    ClientDrawableWorldSnapshot::default(),
                    &info,
                )
                .unwrap();
            let mut snapshot = manager.load_game_snapshot("caves").unwrap().snapshot;
            assert_eq!(
                snapshot.cave_system.cave_ids_for_index(5),
                vec![first, second]
            );
            assert_eq!(snapshot.cave_system.contained_for_index(5), vec![b, a]);
            assert!(snapshot.cave_system.network(4).is_none());
            // The standalone typed record also preserves cave membership.
            let bytes = snapshot.to_bytes().unwrap();
            let direct = WorldSnapshot::from_bytes(&bytes).unwrap();

            assert_eq!(
                direct.cave_system.cave_ids_for_index(5),
                vec![first, second]
            );
            assert_eq!(direct.cave_system.contained_for_index(5), vec![b, a]);
            SnapshotBuilder::new()
                .restore_from_snapshot(&snapshot, &mut receiving)
                .unwrap();
            assert_eq!(
                receiving.cave_system_residual().contained_for_index(5),
                vec![b, a]
            );
            assert!(!receiving.cave_system_residual().has_capacity(5));
            let (_, partition) = receiving.host_objects_and_partition_mut();
            assert!(!partition.is_registered(a.0));
            assert!(!partition.is_registered(b.0));
            assert!(receiving.exit_cave_unit(b, first));
            assert!(receiving.cave_system_residual().has_capacity(5));
            assert_eq!(
                receiving.cave_system_residual().contained_for_index(5),
                vec![a]
            );
            assert_eq!(peer.cave_system_residual().contained_for_index(5), vec![a]);
            assert!(!peer.cave_system_residual().has_capacity(5));
            assert_eq!(peer.host_object(a).unwrap().contained_by, Some(first));
            assert_eq!(peer.host_object(b).unwrap().contained_by, None);
            assert_eq!(
                source.cave_system_residual().contained_for_index(5),
                vec![b, a]
            );
        },
    );
}

#[test]
fn cave_snapshot_rejects_mismatched_registered_tracker_index() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "cave_snapshot_rejects_mismatched_registered_tracker_index",
        || {
            let (source, first, _, _, _) = occupied_cave_source();
            let builder = SnapshotBuilder::new();
            let mut snapshot = builder.create_world_snapshot(&source).unwrap();
            let module = snapshot
                .objects
                .get_mut(&first)
                .unwrap()
                .modules
                .get_mut("CaveContain")
                .unwrap();
            let ModuleSnapshot::CaveContain(payload) = module else {
                panic!("CaveContain module must use its cave payload");
            };
            payload.cave_index = 4;

            let (mut receiving, _, _, _, _) = cave_world(2);
            let error = builder
                .restore_from_snapshot(&snapshot, &mut receiving)
                .unwrap_err();
            assert!(
                matches!(&error, SaveLoadError::Corrupted(message) if message == "CaveContain index disagrees with its registered tracker"),
                "unexpected error: {error}"
            );
        },
    );
}

#[test]
fn cave_snapshot_rejects_cave_contain_on_non_cave_template() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "cave_snapshot_rejects_cave_contain_on_non_cave_template",
        || {
            let (source, first, _, _, _) = occupied_cave_source();
            let builder = SnapshotBuilder::new();
            let mut snapshot = builder.create_world_snapshot(&source).unwrap();
            snapshot.objects.get_mut(&first).unwrap().template_name =
                "SavedNonCaveTransport".to_string();

            let (mut receiving, _, _, _, _) = cave_world(2);
            let error = builder
                .restore_from_snapshot(&snapshot, &mut receiving)
                .unwrap_err();
            assert!(
                matches!(&error, SaveLoadError::Corrupted(message) if message == "CaveContain state is attached to a non-cave template"),
                "unexpected error: {error}"
            );
        },
    );
}

#[test]
fn cave_snapshot_rejects_cave_contain_payload_under_wrong_key() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "cave_snapshot_rejects_cave_contain_payload_under_wrong_key",
        || {
            let (source, first, _, _, _) = occupied_cave_source();
            let builder = SnapshotBuilder::new();
            let mut snapshot = builder.create_world_snapshot(&source).unwrap();
            let modules = &mut snapshot.objects.get_mut(&first).unwrap().modules;
            let payload = modules.remove("CaveContain").unwrap();
            modules.insert("NotCaveContain".to_string(), payload);

            let (mut receiving, _, _, _, _) = cave_world(2);
            let error = builder
                .restore_from_snapshot(&snapshot, &mut receiving)
                .unwrap_err();
            assert!(
                matches!(&error, SaveLoadError::Corrupted(message) if message == "Invalid CaveContain module owner"),
                "unexpected error: {error}"
            );
        },
    );
}

#[test]
fn cave_snapshot_rejects_wrong_payload_under_cave_contain_key() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "cave_snapshot_rejects_wrong_payload_under_cave_contain_key",
        || {
            let (source, first, _, _, _) = occupied_cave_source();
            let builder = SnapshotBuilder::new();
            let mut snapshot = builder.create_world_snapshot(&source).unwrap();
            snapshot.objects.get_mut(&first).unwrap().modules.insert(
                "CaveContain".to_string(),
                ModuleSnapshot::FollowPath(7),
            );

            let (mut receiving, _, _, _, _) = cave_world(2);
            let error = builder
                .restore_from_snapshot(&snapshot, &mut receiving)
                .unwrap_err();
            assert!(
                matches!(&error, SaveLoadError::Corrupted(message) if message == "Invalid CaveContain module owner"),
                "unexpected error: {error}"
            );
        },
    );
}
