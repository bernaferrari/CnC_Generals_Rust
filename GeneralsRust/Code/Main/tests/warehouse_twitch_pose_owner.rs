#[path = "common/player_slots.rs"]
mod player_slots;

use game_engine::common::system::DataChunkOutput;
use generals_main::game_logic::{
    AIState, DockKind, GameLogic, GameMode, HostGeometryInfo, HostGeometryType, ObjectId, Player,
    SupplyTruckMetadata, SupplyTruckState, Team,
};
use generals_main::save_load::SnapshotBuilder;
use glam::Vec3;
use std::path::Path;

const TRUCK_START: Vec3 = Vec3::new(120.0, 0.0, 100.0);
const WAREHOUSE_STOCK: i32 = 10;

fn map_file(root: &Path, area: (f32, f32), area_name: &str) -> std::path::PathBuf {
    let mut out = DataChunkOutput::new();
    out.open_data_chunk("HeightMapData", 3);
    for value in [41, 41, 1, 1681] {
        out.write_int(value);
    }
    for _ in 0..1681 {
        out.write_byte(0);
    }
    out.close_data_chunk();

    let (x, z) = area;
    let lo_x = (x.floor() as i32) - 1;
    let hi_x = (x.ceil() as i32) + 1;
    let lo_z = (z.floor() as i32) - 1;
    let hi_z = (z.ceil() as i32) + 1;
    out.open_data_chunk("PolygonTriggers", 4);
    out.write_int(1);
    out.write_ascii_string(area_name);
    out.write_ascii_string("WarehouseTwitchLayer");
    out.write_int(2901);
    out.write_byte(1);
    out.write_byte(0);
    out.write_int(0);
    out.write_int(4);
    for (px, pz) in [(lo_x, lo_z), (hi_x, lo_z), (hi_x, hi_z), (lo_x, hi_z)] {
        out.write_int(px);
        out.write_int(pz);
        out.write_int(0);
    }
    out.close_data_chunk();

    out.open_data_chunk("ObjectsList", 3);
    out.close_data_chunk();
    let path = root.join(format!("{area_name}.map"));
    std::fs::write(&path, out.into_ckmp_bytes()).unwrap();
    path
}

fn prepare_world(map: &Path) -> (GameLogic, ObjectId) {
    let mut world = GameLogic::new();
    // The live AI state must come from an admitted source so the actual
    // world snapshot can validate and preserve its continuation.
    world
        .admit_object_ini_sources([(
            "WarehouseTwitch.ini".into(),
            "Object TwitchTruck\n KindOf = VEHICLE HARVESTER\n Body = ActiveBody BodyTag\n MaxHealth = 200\n InitialHealth = 200\n End\n Behavior = AIUpdateInterface BaseAI\n End\nEnd\nObject TwitchWarehouse\n KindOf = STRUCTURE SUPPLY_SOURCE\n Body = ActiveBody BodyTag\n MaxHealth = 1000\n InitialHealth = 1000\n End\nEnd\n".into(),
        )])
        .expect("receiving truck AI source");
    world.start_new_game(GameMode::SinglePlayer).unwrap();
    assert!(world.load_map(map.to_str().unwrap()));
    let [owner] = player_slots::free_player_ids(&world);
    world.add_player(
        Player::new(owner, Team::USA, "Warehouse Owner", true).with_script_identity("Warehouse Owner"),
    );

    let geometry = HostGeometryInfo {
        geom_type: HostGeometryType::Sphere,
        is_small: false,
        height: 1.0,
        major_radius: 0.1,
        minor_radius: 0.1,
        authored: true,
    };
    let truck = world
        .definitions.templates
        .get_mut("TwitchTruck")
        .expect("truck template");
    truck.geometry.geometry_info = geometry;
    truck.docking.supply_truck_metadata = Some(SupplyTruckMetadata {
        max_boxes: 4,
        warehouse_scan_distance: 100.0,
        warehouse_delay_frames: 0,
        center_delay_frames: 0,
        upgraded_supply_boost: 0,
    });
    let warehouse = world
        .definitions.templates
        .get_mut("TwitchWarehouse")
        .expect("warehouse template");
    warehouse.geometry.geometry_info = geometry;
    warehouse.docking.dock_kind = DockKind::SupplyWarehouse;
    warehouse.docking.dock_starting_boxes = Some(WAREHOUSE_STOCK);

    let warehouse = world
        .create_object(
            "TwitchWarehouse",
            Team::Neutral,
            Vec3::new(100.0, 0.0, 100.0),
        )
        .unwrap();
    let truck = world
        .create_object_for_player("TwitchTruck", owner, TRUCK_START)
        .unwrap();
    assert_eq!((warehouse, truck), (ObjectId(1), ObjectId(2)));
    world
        .unit_command_set_ai_state(truck, AIState::Gathering)
        .unwrap();
    let frame = world.get_frame();
    {
        let object = world.host_object_mut(truck).unwrap();
        object.targeting.target = Some(warehouse);
        object.work.supply.truck_state = SupplyTruckState::DockingWarehouse;
        // The authored action delay makes the first tick wait; the step
        // runs at the pre-increment frame, so frame + 1 is due on the
        // second update.
        object.work.supply.next_dock_action_frame = frame + 1;
    }
    world.host_object_mut(warehouse).unwrap().work.docking.active_docker = Some(truck);
    (world, truck)
}

#[test]
fn live_warehouse_twitch_updates_only_the_receiving_world_trigger() {
    let root = tempfile::tempdir().unwrap();

    // An identical fixture on a neutral map exposes the exact logic
    // stream position the due action consumes: polygon coordinates
    // draw nothing, so every prepared world shares the same stream.
    let reference_map = map_file(root.path(), (0.0, 0.0), "ReferenceArea");
    let (mut reference, _) = prepare_world(&reference_map);
    assert_eq!(reference.update_with_dt(1.0 / 30.0).steps_run, 1);
    let initial = SnapshotBuilder::new()
        .create_world_snapshot(&reference)
        .unwrap()
        .logic_rng_seed_words;
    let mut random = game_engine::common::random_value::RandomState::default();
    random.set_seed_words(initial);
    let expected = (
        TRUCK_START.x + random.next_int(-4, 4) as f32,
        TRUCK_START.z + random.next_int(-4, 4) as f32,
    );
    // The failed dock action exhausts this fixture's accessible sources.
    // Regrouping enters AIIdleState::onEnter (AIStates.cpp:1304), which
    // draws its initial sleep offset after the two warehouse offsets.
    random.next_int(0, 60);
    let expected_words = random.seed_words();

    let owner_map = map_file(root.path(), expected, "OwnerWarehouseTwitchArea");
    let peer_map = map_file(
        root.path(),
        (expected.0 + 70.0, expected.1 + 70.0),
        "PeerWarehouseTwitchArea",
    );
    let mut owner = prepare_world(&owner_map);
    let mut peer = prepare_world(&peer_map);
    assert_eq!(owner.1, peer.1);

    for (logic, truck) in [(&mut owner.0, owner.1), (&mut peer.0, peer.1)] {
        // The authored delay consumes one tick before the dock action:
        // the holder stays put, no box transfers, and the logic stream
        // is untouched.
        assert_eq!(logic.update_with_dt(1.0 / 30.0).steps_run, 1);
        assert_eq!(
            logic.host_object(truck).unwrap().get_position(),
            TRUCK_START
        );
        assert_eq!(
            logic
                .host_object(ObjectId(1))
                .unwrap()
                .work.supply.drawable_boxes,
            WAREHOUSE_STOCK
        );
        assert_eq!(logic.host_object(truck).unwrap().work.supply.drawable_boxes, 0);
        let snapshot = SnapshotBuilder::new().create_world_snapshot(logic).unwrap();
        assert_eq!(
            snapshot.logic_rng_seed_words, initial,
            "the waiting action delay must not draw from the logic stream"
        );
    }

    for (logic, truck) in [(&mut owner.0, owner.1), (&mut peer.0, peer.1)] {
        // The due action is out of range: exactly two inclusive integer
        // draws twitch the docker on x then z, release its claim, and
        // leave every box with the warehouse.
        assert_eq!(logic.update_with_dt(1.0 / 30.0).steps_run, 1);
        assert_eq!(
            logic.host_object(ObjectId(1)).unwrap().work.docking.active_docker,
            None,
            "the failed dock action must release the holder claim"
        );
        let unit = logic.host_object(truck).unwrap();
        assert_eq!(unit.ai_state(), AIState::Idle);
        assert_eq!(unit.work.supply.truck_state, SupplyTruckState::Regrouping);
        let position = unit.get_position();
        assert!(
            (position.x - expected.0).abs() < 0.001,
            "{position:?} {expected:?}"
        );
        assert!(
            (position.z - expected.1).abs() < 0.001,
            "{position:?} {expected:?}"
        );
        assert_eq!(
            logic
                .host_object(ObjectId(1))
                .unwrap()
                .work.supply.drawable_boxes,
            WAREHOUSE_STOCK
        );
        assert_eq!(logic.host_object(truck).unwrap().work.supply.drawable_boxes, 0);
        let snapshot = SnapshotBuilder::new().create_world_snapshot(logic).unwrap();
        assert_eq!(
            snapshot.logic_rng_seed_words, expected_words,
            "two dock offsets and one idle entry must consume exactly three draws"
        );
    }

    let owner_snapshot = SnapshotBuilder::new()
        .create_world_snapshot(&owner.0)
        .unwrap();
    let owner_trigger = owner_snapshot.objects[&owner.1].triggers.as_ref().unwrap();
    assert!(owner_trigger.slots.iter().any(|slot| {
        slot.trigger_name == "OwnerWarehouseTwitchArea" && slot.entered && slot.is_inside
    }));

    let peer_snapshot = SnapshotBuilder::new()
        .create_world_snapshot(&peer.0)
        .unwrap();
    let peer_trigger = peer_snapshot.objects[&peer.1].triggers.as_ref().unwrap();
    assert!(
        !peer_trigger
            .slots
            .iter()
            .any(|slot| slot.trigger_name == "PeerWarehouseTwitchArea" && slot.is_inside)
    );
}
