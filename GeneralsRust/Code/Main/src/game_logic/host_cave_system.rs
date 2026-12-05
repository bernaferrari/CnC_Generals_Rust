//! The Main cave behavior tests exercise the shared simulation roster.

pub use generals_sim::cave::{CaveCaptureEvent, CaveSystem as HostCaveSystem};

#[cfg(test)]
mod tests {
    use super::*;
    use generals_game_domain::{ObjectId, Team};
#[test]
fn cave_saved_world_continues_in_receiving_capacity_without_touching_same_id_peer() {
    use crate::game_logic::{AIState, GameLogic, ObjectAudio, Player};
    use crate::save_load::snapshot::{ClientDrawableWorldSnapshot, SnapshotBuilder, WorldSnapshot};
    use crate::save_load::{GameDifficulty, SaveFileManager, SaveFileType, SaveGameInfo};
    use glam::Vec3;
    use std::time::{Duration, SystemTime};

    fn world(capacity: i32) -> (GameLogic, ObjectId, ObjectId, ObjectId, ObjectId) {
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
            ],
        );
        let first = logic.create_object("SavedCaveEntrance", Team::Neutral, Vec3::ZERO).unwrap();
        let second = logic.create_object("SavedCaveEntrance", Team::Neutral, Vec3::new(40.0, 0.0, 0.0)).unwrap();
        let neutral = logic.host_default_team_id(3).unwrap();
        assert!(logic.set_host_object_team(first, neutral).unwrap());
        assert!(logic.set_host_object_team(second, neutral).unwrap());
        let a = logic.create_object("SavedCaveInfantry", Team::USA, Vec3::ZERO).unwrap();
        let b = logic.create_object("SavedCaveInfantry", Team::USA, Vec3::ZERO).unwrap();
        (logic, first, second, a, b)
    }

    fn enter(logic: &mut GameLogic, rider: ObjectId, cave: ObjectId) {
        let object = logic.host_object_mut(rider).unwrap();
        object.target = Some(cave);
        object.set_ai_state(AIState::Entering, 0, &mut ObjectAudio::record(&mut Vec::new()));
        logic.try_physics_collide(rider, cave, 1.0).unwrap();
        assert_eq!(logic.host_object(rider).unwrap().contained_by, Some(cave));
    }

    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "cave_saved_world_continues_in_receiving_capacity_without_touching_same_id_peer",
        || {
            let (mut source, first, second, a, b) = world(3);
            let (mut receiving, rf, rs, ra, rb) = world(2);
            let (mut peer, pf, ps, pa, pb) = world(1);
            assert_eq!((first, second, a, b), (rf, rs, ra, rb));
            assert_eq!((first, second, a, b), (pf, ps, pa, pb));
            enter(&mut source, b, second);
            enter(&mut source, a, first);
            enter(&mut peer, a, first);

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
            manager.save_game_with_client_drawable_snapshot(
                "caves", &source, ClientDrawableWorldSnapshot::default(), &info,
            ).unwrap();
            let mut snapshot = manager.load_game_snapshot("caves").unwrap().snapshot;
            assert_eq!(snapshot.cave_system.cave_ids_for_index(5), vec![first, second]);
            assert_eq!(snapshot.cave_system.contained_for_index(5), vec![b, a]);
            assert!(snapshot.cave_system.network(4).is_none());
            // The standalone typed record also preserves cave membership.
            let bytes = snapshot.to_bytes().unwrap();
            let direct = WorldSnapshot::from_bytes(&bytes).unwrap();

            assert_eq!(direct.cave_system.cave_ids_for_index(5), vec![first, second]);
            assert_eq!(direct.cave_system.contained_for_index(5), vec![b, a]);
            SnapshotBuilder::new().restore_from_snapshot(&snapshot, &mut receiving).unwrap();
            assert_eq!(receiving.cave_system_residual().contained_for_index(5), vec![b, a]);
            assert!(!receiving.cave_system_residual().has_capacity(5));
            assert!(!receiving.partition_manager.is_registered(a.0));
            assert!(!receiving.partition_manager.is_registered(b.0));
            assert!(receiving.exit_cave_unit(b, first));
            assert!(receiving.cave_system_residual().has_capacity(5));
            assert_eq!(receiving.cave_system_residual().contained_for_index(5), vec![a]);
            assert_eq!(peer.cave_system_residual().contained_for_index(5), vec![a]);
            assert!(!peer.cave_system_residual().has_capacity(5));
            assert_eq!(peer.host_object(a).unwrap().contained_by, Some(first));
            assert_eq!(peer.host_object(b).unwrap().contained_by, None);
            assert_eq!(source.cave_system_residual().contained_for_index(5), vec![b, a]);
        },
    );
}

    #[test]
    fn saved_cave_maps_are_ordered_without_reordering_tracker_lists() {
        fn populated(reverse: bool) -> HostCaveSystem {
            let mut system = HostCaveSystem::new();
            let indices: Vec<i32> = if reverse { (0..32).rev().collect() } else { (0..32).collect() };
            for index in indices {
                let first = ObjectId(100 + index as u32 * 2);
                let second = ObjectId(first.0 + 1);
                system.register_cave(second, index * 2);
                system.register_cave(first, index * 2);
                assert!(system.record_enter(index * 2, ObjectId(1000 + index as u32), second, Team::USA).0);
                assert!(system.record_enter(index * 2, ObjectId(2000 + index as u32), first, Team::USA).0);
            }
            system
        }

        let first = populated(false);
        let second = populated(true);
        let bytes = bincode_legacy::serialize(&first).unwrap();
        assert_eq!(bytes, bincode_legacy::serialize(&second).unwrap());
        let mut restored: HostCaveSystem = bincode_legacy::deserialize(&bytes).unwrap();
        assert_eq!(restored.cave_ids_for_index(0), vec![ObjectId(101), ObjectId(100)]);
        assert_eq!(restored.contained_for_index(0), vec![ObjectId(1000), ObjectId(2000)]);
        assert!(restored.network(1).is_none());
        let outcome = restored.on_cave_destroyed(ObjectId(101));
        assert_eq!(outcome.remapped_to, Some(ObjectId(100)));
        assert_eq!(restored.record_exit(0, ObjectId(1000), ObjectId(100)).0, Some(ObjectId(100)));
    }

    #[test]
    fn first_occupant_captures_and_last_empty_uncaptures() {
        // C++ CaveContain.cpp:254-336 recalcApparentControllingPlayer.
        let mut sys = HostCaveSystem::new();
        let a = ObjectId(1);
        let b = ObjectId(2);
        let u = ObjectId(10);
        sys.register_cave(a, 3);
        sys.register_cave(b, 3);
        let (ok, ev) = sys.record_enter(3, u, a, Team::USA);
        assert!(ok);
        assert_eq!(ev, CaveCaptureEvent::FirstOccupant(Team::USA));
        assert_eq!(sys.network(3).unwrap().controlling_team, Some(Team::USA));
        let (_, ev) = sys.record_exit(3, u, b);
        assert_eq!(ev, CaveCaptureEvent::LastEmpty);
        assert!(sys.network(3).unwrap().controlling_team.is_none());
    }

    #[test]
    fn same_index_shares_inventory_and_set_cave_index_switches_empty() {
        // C++ CaveContain.cpp:43-47,236-249; ScriptActions.cpp:5063 SET_CAVE_INDEX.
        let mut sys = HostCaveSystem::new();
        let a = ObjectId(1);
        let b = ObjectId(2);
        let u = ObjectId(10);
        sys.register_cave(a, 0);
        sys.register_cave(b, 0);
        assert!(sys.record_enter(0, u, a, Team::GLA).0);
        assert!(sys.is_in_network(0, u));
        assert!(!sys.try_set_cave_index(b, 1));
        assert!(!sys.try_set_cave_index(a, 0));
        let _ = sys.record_exit(0, u, b);
        assert!(sys.try_set_cave_index(a, 0));
        assert_eq!(sys.cave_ids_for_index(0), vec![b, a]);
        assert!(sys.try_set_cave_index(b, 1));
        assert_eq!(sys.index_of(b), Some(1));
        assert_eq!(sys.index_switches, 2);
    }

    #[test]
    fn last_cave_destroy_caves_in() {
        // C++ CaveContain.cpp:197-211 + TunnelTracker.cpp:187-220.
        let mut sys = HostCaveSystem::new();
        let a = ObjectId(1);
        let b = ObjectId(2);
        let u = ObjectId(10);
        sys.register_cave(a, 0);
        sys.register_cave(b, 0);
        assert!(sys.record_enter(0, u, a, Team::USA).0);
        let keep = sys.on_cave_destroyed(a);
        assert!(!keep.cave_in);
        assert_eq!(keep.remapped_to, Some(b));
        let last = sys.on_cave_destroyed(b);
        assert!(last.cave_in);
        assert_eq!(last.cave_in_units, vec![u]);
        assert_eq!(sys.contained_for_index(0), vec![u]);
        assert_eq!(sys.exits, 0);
        sys.finish_cave_in(0);
        assert!(sys.contained_for_index(0).is_empty());
        assert_eq!(sys.exits, 0);
        assert_eq!(sys.cave_ins, 1);
        assert_eq!(sys.cave_in_kills, 1);
    }
}
