use game_engine::common::common_services::{CommonServices, install_common_services};
use game_engine::common::ini::ini_locomotor::{LocomotorStore, LocomotorSurfaceTypeMask};
use game_engine::common::system::DataChunkOutput;
use generals_main::game_logic::{GameLogic, GameMode, ObjectId, Player, Team};
use generals_main::save_load::SnapshotBuilder;
use generals_sim::time::LOGIC_FRAME_TIMESTEP;

fn base_catalog(speed: u32, pitch: u32) -> LocomotorStore {
    let mut catalog = LocomotorStore::new_owned();
    catalog
        .apply_source(&format!(
            "Locomotor SharedOwnerLoco\n Surfaces = GROUND\n Speed = {speed}\n Acceleration = 60\n Braking = 80\n TurnRate = 120\n Appearance = TWO_LEGS\n PitchStiffness = {pitch}\n WanderWidthFactor = 2\n StickToGround = Yes\nEnd\n\
             Locomotor CliffOwnerLoco\n Surfaces = CLIFF\n Speed = {speed}\n Acceleration = 60\n TurnRate = 120\n Appearance = TWO_LEGS\nEnd\n\
             Locomotor GroundOwnerLoco\n Surfaces = GROUND\n Speed = {}\n Acceleration = 60\n TurnRate = 120\n Appearance = TWO_LEGS\nEnd\n\
             Locomotor PanicOwnerLoco\n Surfaces = GROUND\n Speed = {}\n Acceleration = 60\n TurnRate = 120\n Appearance = TWO_LEGS\nEnd\n\
             Locomotor UpgradedOwnerLoco\n Surfaces = GROUND\n Speed = {}\n Acceleration = 60\n TurnRate = 120\n Appearance = TWO_LEGS\nEnd\n\
             Locomotor AirOwnerLoco\n Surfaces = AIR\n Speed = {}\n Acceleration = 60\n TurnRate = 120\n Appearance = WINGS\n MinSpeed = 10\nEnd\n\
             Locomotor TaxiOwnerLoco\n Surfaces = GROUND\n Speed = {}\n Acceleration = 60\n TurnRate = 120\n Appearance = FOUR_WHEELS\nEnd\n\
             Locomotor ThresholdOwnerLoco\n Surfaces = GROUND\n Speed = 20\n Acceleration = 60\n TurnRate = 120\n Appearance = TWO_LEGS\nEnd\n",
            speed + 10,
            speed + 5,
            speed + 30,
            speed + 100,
            speed + 4,
        ))
        .unwrap();
    catalog
}

fn world(map: &std::path::Path, base_speed: u32, pitch: u32) -> GameLogic {
    world_with_catalog(map, base_catalog(base_speed, pitch))
}

fn world_with_catalog(map: &std::path::Path, catalog: LocomotorStore) -> GameLogic {
    let mut world = GameLogic::new();
    world.admit_locomotor_definitions(catalog).unwrap();
    world
        .admit_object_ini_sources([(
            "Owner.ini".into(),
            "Object OwnerMover\n KindOf = SELECTABLE VEHICLE\n Locomotor = SET_NORMAL SharedOwnerLoco\n Body = ActiveBody BodyTag\n MaxHealth = 100\n InitialHealth = 100\n End\nEnd\n\
             Object OwnerSwitcher\n KindOf = SELECTABLE VEHICLE\n Locomotor = SET_NORMAL CliffOwnerLoco GroundOwnerLoco\n Locomotor = SET_PANIC PanicOwnerLoco\n Body = ActiveBody BodyTag\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = AIUpdateInterface Brain\n End\nEnd\n\
             Object OwnerUpgrader\n KindOf = SELECTABLE VEHICLE\n Locomotor = SET_NORMAL GroundOwnerLoco\n Locomotor = SET_NORMAL_UPGRADED UpgradedOwnerLoco\n Body = ActiveBody BodyTag\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = AIUpdateInterface Brain\n End\n Behavior = LocomotorSetUpgrade Bonus\n TriggeredBy = Upgrade_GLAWorkerShoes\n End\nEnd\n\
             Object OwnerVeteran\n KindOf = SELECTABLE VEHICLE\n IsTrainable = Yes\n ExperienceRequired = 0 60 150 300\n Locomotor = SET_NORMAL GroundOwnerLoco\n Locomotor = SET_NORMAL_UPGRADED UpgradedOwnerLoco\n Body = ActiveBody BodyTag\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = AIUpdateInterface Brain\n End\n Behavior = LocomotorSetUpgrade Bonus\n TriggeredBy = Upgrade_Veterancy_VETERAN\n End\nEnd\n\
             Object OwnerBornVeteran\n KindOf = SELECTABLE VEHICLE\n IsTrainable = Yes\n ExperienceRequired = 0 60 150 300\n Locomotor = SET_NORMAL GroundOwnerLoco\n Locomotor = SET_NORMAL_UPGRADED UpgradedOwnerLoco\n Body = ActiveBody BodyTag\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = AIUpdateInterface Brain\n End\n Behavior = LocomotorSetUpgrade Bonus\n TriggeredBy = Upgrade_Veterancy_VETERAN\n End\n Behavior = VeterancyGainCreate Rank\n StartingLevel = VETERAN\n End\nEnd\n\
             Object OwnerNoUpgrade\n KindOf = SELECTABLE VEHICLE\n Locomotor = SET_NORMAL GroundOwnerLoco\n Locomotor = SET_NORMAL_UPGRADED UpgradedOwnerLoco\n Body = ActiveBody BodyTag\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = AIUpdateInterface Brain\n End\nEnd\n\
             Object GLAInfantryWorker\n KindOf = SELECTABLE INFANTRY\n Locomotor = SET_NORMAL GroundOwnerLoco\n Locomotor = SET_NORMAL_UPGRADED UpgradedOwnerLoco\n Body = ActiveBody BodyTag\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = AIUpdateInterface Brain\n End\n Behavior = LocomotorSetUpgrade Bonus\n TriggeredBy = Upgrade_GLAWorkerShoes\n End\nEnd\n\
             Object OwnerBike\n KindOf = SELECTABLE VEHICLE\n Locomotor = SET_NORMAL CliffOwnerLoco GroundOwnerLoco\n Locomotor = SET_NORMAL_UPGRADED UpgradedOwnerLoco\n Body = ActiveBody BodyTag\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = RiderChangeContain RiderTag\n Slots = 1\n Rider1 = OwnerRider RIDER1 WEAPON_RIDER1 STATUS_RIDER1 BikeSet SET_NORMAL\n End\n Behavior = LocomotorSetUpgrade Bonus\n TriggeredBy = Upgrade_Veterancy_VETERAN\n End\nEnd\n\
             Object OwnerRider\n KindOf = SELECTABLE INFANTRY\n IsTrainable = Yes\n ExperienceRequired = 0 60 150 300\n TransportSlotCount = 1\n Body = ActiveBody BodyTag\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = AIUpdateInterface Brain\n End\nEnd\n\
             Object OwnerJet\n KindOf = SELECTABLE AIRCRAFT\n Locomotor = SET_NORMAL AirOwnerLoco\n Locomotor = SET_TAXIING TaxiOwnerLoco\n Body = ActiveBody BodyTag\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = JetAIUpdate JetBrain\n End\nEnd\n\
             Object OwnerAirfield\n KindOf = STRUCTURE FS_AIRFIELD\n Body = ActiveBody BodyTag\n MaxHealth = 1000\n InitialHealth = 1000\n End\n Behavior = ParkingPlaceBehavior Parking\n NumRows = 1\n NumCols = 1\n HasRunways = No\n ParkInHangars = No\n End\nEnd\n\
             Object OwnerFastJet\n KindOf = SELECTABLE AIRCRAFT\n Locomotor = SET_NORMAL AirOwnerLoco\n Locomotor = SET_TAXIING TaxiOwnerLoco\n Locomotor = SET_SUPERSONIC AirOwnerLoco\n Body = ActiveBody BodyTag\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = JetAIUpdate JetBrain\n AttackLocomotorType = SET_SUPERSONIC\n AttackLocomotorPersistTime = 200\n End\nEnd\n\
             Object OwnerTargetProbe\n KindOf = SELECTABLE VEHICLE\n Locomotor = SET_NORMAL ThresholdOwnerLoco\n Body = ActiveBody BodyTag\n MaxHealth = 100\n InitialHealth = 100\n End\nEnd\n\
             Object NoLocoActor\n KindOf = SELECTABLE VEHICLE\n Body = ActiveBody BodyTag\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = AIUpdateInterface Brain\n End\nEnd\n".into(),
        )])
        .unwrap();
    world.start_new_game(GameMode::SinglePlayer).unwrap();
    assert!(world.load_map(map.to_str().unwrap()));
    world.add_player(Player::new(42, Team::USA, "Owner", true));
    world
}

#[test]
fn ordinary_updates_stamp_locomotor_maintain_deadlines_from_each_world_frame() {
    let mut map = DataChunkOutput::new();
    map.open_data_chunk("HeightMapData", 3);
    for value in [21, 21, 1, 441] {
        map.write_int(value);
    }
    for _ in 0..441 {
        map.write_byte(8);
    }
    map.close_data_chunk();
    map.open_data_chunk("ObjectsList", 3);
    map.close_data_chunk();
    let root = tempfile::tempdir().unwrap();
    let map_path = root.path().join("Maintain.map");
    std::fs::write(&map_path, map.into_ckmp_bytes()).unwrap();

    let mut owner = world(&map_path, 20, 3);
    let mut peer = world(&map_path, 60, 7);
    // Give each receiver a different live frame before the ordinary locomotor
    // callback. The object IDs intentionally collide across the two worlds.
    for _ in 0..7 {
        owner.update_with_dt(LOGIC_FRAME_TIMESTEP);
    }
    for _ in 0..19 {
        peer.update_with_dt(LOGIC_FRAME_TIMESTEP);
    }
    let owner_id = owner
        .create_object_for_player("OwnerMover", 42, glam::Vec3::new(80.0, 0.0, 80.0))
        .unwrap();
    let peer_id = peer
        .create_object_for_player("OwnerMover", 42, glam::Vec3::new(80.0, 0.0, 80.0))
        .unwrap();
    assert_eq!(owner_id, peer_id);

    for (logic, id) in [(&mut owner, owner_id), (&mut peer, peer_id)] {
        let unit = logic.host_object_mut(id).unwrap();
        assert_eq!(unit.motion.locomotor.cur_locomotor_name.as_deref(), Some("SharedOwnerLoco"));
        unit.motion.locomotor.donut_timer = 0;
        unit.motion.locomotor.is_braking = true;
        let position = unit.get_position();
        // Public Object operation admits the coincident explicit position
        // goal; the next Main update reaches maintainCurrentPosition through
        // the ordinary admitted-locomotor movement pass.
        unit.set_locomotor_goal_position_explicit(position);
    }

    let owner_frame = owner.get_frame();
    let peer_frame = peer.get_frame();
    assert_ne!(owner_frame, peer_frame);
    assert_eq!(owner.update_with_dt(LOGIC_FRAME_TIMESTEP).steps_run, 1);
    assert_eq!(peer.update_with_dt(LOGIC_FRAME_TIMESTEP).steps_run, 1);

    for (logic, id, frame) in [
        (&owner, owner_id, owner_frame),
        (&peer, peer_id, peer_frame),
    ] {
        let unit = logic.host_object(id).unwrap();
        assert_eq!(logic.get_frame(), frame.wrapping_add(1));
        assert_eq!(unit.motion.locomotor.donut_timer, frame.wrapping_add(75));
        assert!(!unit.motion.locomotor.is_braking);
    }
}

#[test]
fn accepted_path_and_ai_state_entry_stamp_the_receiving_frame() {
    let mut map = DataChunkOutput::new();
    map.open_data_chunk("HeightMapData", 3);
    for value in [21, 21, 1, 441] {
        map.write_int(value);
    }
    for _ in 0..441 {
        map.write_byte(8);
    }
    map.close_data_chunk();
    map.open_data_chunk("ObjectsList", 3);
    map.close_data_chunk();
    let root = tempfile::tempdir().unwrap();
    let map_path = root.path().join("MoveEntry.map");
    std::fs::write(&map_path, map.into_ckmp_bytes()).unwrap();

    let mut owner = world(&map_path, 20, 3);
    let mut peer = world(&map_path, 60, 7);
    for _ in 0..7 {
        owner.update_with_dt(LOGIC_FRAME_TIMESTEP);
    }
    for _ in 0..19 {
        peer.update_with_dt(LOGIC_FRAME_TIMESTEP);
    }
    let owner_id = owner
        .create_object_for_player("OwnerMover", 42, glam::Vec3::new(80.0, 0.0, 80.0))
        .unwrap();
    let peer_id = peer
        .create_object_for_player("OwnerMover", 42, glam::Vec3::new(80.0, 0.0, 80.0))
        .unwrap();
    assert_eq!(owner_id, peer_id);

    let owner_frame = owner.get_frame();
    let peer_frame = peer.get_frame();
    assert_ne!(owner_frame, peer_frame);
    for (logic, id, offset) in [(&mut owner, owner_id, 0.0), (&mut peer, peer_id, 10.0)] {
        let goal = glam::Vec3::new(120.0 + offset, 0.0, 80.0);
        assert!(logic.assign_unit_path_exact(id, goal, &[goal]));
    }
    assert_eq!(
        owner.host_object(owner_id).unwrap().motion.locomotor.donut_timer,
        owner_frame.wrapping_add(75)
    );
    assert_eq!(
        peer.host_object(peer_id).unwrap().motion.locomotor.donut_timer,
        peer_frame.wrapping_add(75)
    );
}

#[test]
fn no_selected_locomotor_keeps_source_physics_options_and_blocked_order() {
    use generals_main::game_logic::object::LocoGoalType;
    let mut map = DataChunkOutput::new();
    map.open_data_chunk("HeightMapData", 3);
    for value in [21, 21, 1, 441] {
        map.write_int(value);
    }
    for _ in 0..441 {
        map.write_byte(8);
    }
    map.close_data_chunk();
    map.open_data_chunk("ObjectsList", 3);
    map.close_data_chunk();
    let root = tempfile::tempdir().unwrap();
    let map_path = root.path().join("NoLoco.map");
    std::fs::write(&map_path, map.into_ckmp_bytes()).unwrap();

    let mut logic = world(&map_path, 20, 3);
    let id = logic
        .create_object_for_player("NoLocoActor", 42, glam::Vec3::new(80.0, 0.0, 80.0))
        .unwrap();
    let angle_id = logic
        .create_object_for_player("NoLocoActor", 42, glam::Vec3::new(100.0, 0.0, 80.0))
        .unwrap();
    for (object_id, angle_goal) in [(id, false), (angle_id, true)] {
        let actor = logic.host_object_mut(object_id).unwrap();
        assert!(actor.has_ai_update_interface());
        assert!(actor.motion.locomotor.cur_locomotor_name.is_none());
        actor.motion.physics_motion.extra_friction = 3.5;
        actor.motion.physics_motion.apply_friction_2d_when_airborne = true;
        actor.motion.blocking.is_blocked = true;
        actor.motion.blocking.num_frames_blocked = 2;
        if angle_goal {
            actor.motion.locomotor.locomotor_goal_type = LocoGoalType::Angle;
            actor.motion.locomotor.locomotor_goal_angle = 1.0;
        }
    }
    let poses = [
        logic.host_object(id).unwrap().get_position(),
        logic.host_object(angle_id).unwrap().get_position(),
    ];

    assert_eq!(logic.update_with_dt(LOGIC_FRAME_TIMESTEP).steps_run, 1);
    // Movement registrations first wake at source frame 1; the first update
    // only advances frame 0. The second drives doLocomotor itself.
    assert_eq!(logic.host_object(id).unwrap().motion.blocking.num_frames_blocked, 2);
    assert_eq!(logic.host_object(angle_id).unwrap().motion.blocking.num_frames_blocked, 2);
    // The preceding physics phase clears the transient collision flag. Model
    // a fresh collision immediately before the registered movement callback.
    for object_id in [id, angle_id] {
        logic.host_object_mut(object_id).unwrap().motion.blocking.is_blocked = true;
    }
    assert_eq!(logic.update_with_dt(LOGIC_FRAME_TIMESTEP).steps_run, 1);
    for (object_id, position) in [(id, poses[0]), (angle_id, poses[1])] {
        let actor = logic.host_object(object_id).unwrap();
        assert_eq!(actor.motion.physics_motion.extra_friction, 3.5);
        assert!(actor.motion.physics_motion.apply_friction_2d_when_airborne);
        assert_eq!(actor.motion.blocking.num_frames_blocked, 3);
        assert!(!actor.motion.blocking.is_blocked);
        // Physics may reconcile terrain height independently of doLocomotor.
        assert_eq!(actor.get_position().x, position.x);
        assert_eq!(actor.get_position().z, position.z);
    }
}

// Player::addUpgrade marks research in progress. The world's research
// timer drives completion and the resulting LocomotorSetUpgrade callbacks.
fn queue_worker_shoes(world: &mut GameLogic) {
    const SHOES: &str = "Upgrade_GLAWorkerShoes";
    let player = world.get_player_mut(42).unwrap();
    assert!(player.queued_upgrades.insert(SHOES.into()));
    let team = player.team;
    world.record_host_upgrade_queued(42, team, SHOES, None);
    world
        .host_upgrades_mut()
        .set_resolved_research_frames(SHOES, 42, 1);
}

fn enter(world: &mut GameLogic, unit: ObjectId, target_id: ObjectId, command_id: u32) {
    use generals_main::command_system::{CommandType, GameCommand, ModifierKeys};
    world.queue_command(GameCommand {
        command_type: CommandType::Enter { target_id },
        player_id: 42,
        command_id,
        timestamp: std::time::UNIX_EPOCH,
        selected_units: vec![unit],
        modifier_keys: ModifierKeys::default(),
    });
    world.process_commands();
}

#[test]
fn locomotors_follow_the_receiving_world_through_map_reset_and_restore() {
    use game_engine::common::name_key_generator::NameKeyGenerator;
    let before = NameKeyGenerator::name_to_key("LocomotorOwnerProbeBefore");
    let mut independent = LocomotorStore::new_owned();
    independent
        .apply_source("Locomotor IsolatedProbe\n Surfaces = GROUND\n Speed = 1\nEnd\n")
        .unwrap();
    assert!(independent.find_template("IsolatedProbe").is_some());
    assert!(independent.find_template("MissingProbe").is_none());
    let after = NameKeyGenerator::name_to_key("LocomotorOwnerProbeAfter");
    assert_eq!(
        after,
        before + 1,
        "owned admission and lookup must not publish name keys"
    );
    let mut unadmitted = GameLogic::new();
    assert!(
        unadmitted
            .admit_locomotor_definitions(LocomotorStore::new())
            .is_err()
    );
    // A mixed map source contains an Object field named Locomotor; it is not
    // itself a Locomotor definition. Overrides retain unspecified base fields.
    let mut parser = base_catalog(20, 3);
    let mixed = "Object Decoy\n Locomotor = SET_NORMAL Wrong\n Behavior = AIUpdateInterface Brain\n End\nEnd\nLocomotor SharedOwnerLoco\n Speed = 40\n Surfaces = +RUBBLE\nEnd\n";
    assert_eq!(parser.apply_source(mixed).unwrap(), 1);
    let row = parser.find_template("SharedOwnerLoco").unwrap();
    assert_eq!(row.pitch_stiffness, 3.0);
    assert_eq!(row.max_speed * 30.0, 40.0);
    assert_eq!(
        row.surfaces.0,
        LocomotorSurfaceTypeMask::GROUND | LocomotorSurfaceTypeMask::RUBBLE
    );
    let expected_surfaces = row.surfaces.0;
    assert!(parser.find_template("=").is_none());
    assert!(
        parser
            .apply_source("Locomotor SharedOwnerLoco\n Surfaces = +AIR GROUND\nEnd\n")
            .is_err()
    );
    assert_eq!(
        parser.find_template("SharedOwnerLoco").unwrap().surfaces.0,
        expected_surfaces
    );

    // A same-name foreign engine published on this thread must never select
    // either world's data (C++ each GameEngine reads its own TheLocomotorStore).
    let foreign_engine = std::sync::Arc::new(CommonServices::new());
    let _ = install_common_services(std::sync::Arc::clone(&foreign_engine));
    {
        let foreign_loco = foreign_engine.ini.locomotor_handle();
        let mut foreign = foreign_loco.write();
        foreign.apply_source("Locomotor SharedOwnerLoco\n Surfaces = GROUND\n Speed = 999\n PitchStiffness = 99\n AirborneTargetingHeight = 0\nEnd\n\
            Locomotor CliffOwnerLoco\n Surfaces = GROUND\n Speed = 999\nEnd\n\
            Locomotor GroundOwnerLoco\n Surfaces = GROUND\n Speed = 999\nEnd\n\
            Locomotor PanicOwnerLoco\n Surfaces = GROUND\n Speed = 999\nEnd\n\
            Locomotor UpgradedOwnerLoco\n Surfaces = GROUND\n Speed = 999\nEnd\n\
            Locomotor AirOwnerLoco\n Surfaces = AIR\n Speed = 999\nEnd\n\
            Locomotor TaxiOwnerLoco\n Surfaces = GROUND\n Speed = 999\nEnd\n\
            Locomotor ThresholdOwnerLoco\n Surfaces = GROUND\n Speed = 999\n AirborneTargetingHeight = 0\nEnd\n").unwrap();
    }
    let mut map = DataChunkOutput::new();
    map.open_data_chunk("HeightMapData", 3);
    for value in [21, 21, 1, 441] {
        map.write_int(value);
    }
    for _ in 0..441 {
        map.write_byte(8);
    }
    map.close_data_chunk();
    map.open_data_chunk("ObjectsList", 3);
    map.close_data_chunk();
    let bytes = map.into_ckmp_bytes();
    let root = tempfile::tempdir().unwrap();
    let make_map = |name: &str, speed: u32| {
        let directory = root.path().join(name);
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("Owner.map");
        std::fs::write(&path, &bytes).unwrap();
        std::fs::write(
            directory.join("Map.ini"),
            format!("Locomotor SharedOwnerLoco\n Speed = {speed}\nEnd\n"),
        )
        .unwrap();
        path
    };
    let first_map = make_map("first", 40);
    let peer_map = make_map("peer", 75);
    let mut first = world(&first_map, 20, 3);
    let mut peer = world(&peer_map, 60, 7);
    let first_id = first
        .create_object_for_player("OwnerMover", 42, glam::Vec3::ZERO)
        .unwrap();
    let peer_id = peer
        .create_object_for_player("OwnerMover", 42, glam::Vec3::ZERO)
        .unwrap();
    assert_eq!(first_id, peer_id);
    assert!(
        first
            .admit_locomotor_definitions(LocomotorStore::new_owned())
            .is_err()
    );
    assert!(first.admit_locomotor_companion_sources(&[]).is_err());
    assert_eq!(
        first.host_object(first_id).unwrap().movement.max_speed,
        40.0
    );
    assert!((peer.host_object(peer_id).unwrap().movement.max_speed - 75.0).abs() < 0.001);
    assert_eq!(
        first.host_object(first_id).unwrap().motion.locomotor.wander_width_factor,
        2.0
    );
    let first_switcher = first
        .create_object_for_player("OwnerSwitcher", 42, glam::Vec3::new(50., 0., 50.))
        .unwrap();
    let peer_switcher = peer
        .create_object_for_player("OwnerSwitcher", 42, glam::Vec3::new(50., 0., 50.))
        .unwrap();
    assert_eq!(first_switcher, peer_switcher);
    assert!(first.move_object_to(first_switcher, glam::Vec3::new(100., 0., 50.)));
    assert!(peer.move_object_to(peer_switcher, glam::Vec3::new(100., 0., 50.)));
    let first_tick = first.update_with_dt(LOGIC_FRAME_TIMESTEP);
    let peer_tick = peer.update_with_dt(LOGIC_FRAME_TIMESTEP);
    assert_eq!((first_tick.steps_run, peer_tick.steps_run), (1, 1));
    // The source movement update first wakes at logic frame 1; the first
    // step above advances frame 0 to that wake boundary.
    assert_eq!(first.update_with_dt(LOGIC_FRAME_TIMESTEP).steps_run, 1);
    assert_eq!(peer.update_with_dt(LOGIC_FRAME_TIMESTEP).steps_run, 1);
    for (world, id, expected) in [(&first, first_switcher, 30.0), (&peer, peer_switcher, 70.0)] {
        let object = world.host_object(id).unwrap();
        assert_eq!(
            object.motion.locomotor.cur_locomotor_name.as_deref(),
            Some("GroundOwnerLoco"),
            "frame {}: position {:?}, goal {:?}, path {:?}, waiting {}, moving {}",
            world.get_frame(),
            object.get_position(),
            object.movement.target_position,
            object.movement.path,
            object.motion.navigation.waiting_for_path,
            object.status.moving
        );
        assert!((object.movement.max_speed - expected).abs() < 0.001);
    }
    assert!(first.apply_unit_locomotor_set(first_switcher, "panic"));
    assert!(peer.apply_unit_locomotor_set(peer_switcher, "panic"));
    for (world, id, expected) in [(&first, first_switcher, 25.0), (&peer, peer_switcher, 65.0)] {
        let object = world.host_object(id).unwrap();
        assert_eq!(object.motion.locomotor.cur_locomotor_name.as_deref(), Some("PanicOwnerLoco"));
        assert!((object.movement.max_speed - expected).abs() < 0.001);
    }
    first
        .host_object_mut(first_switcher)
        .unwrap()
        .motion.movement_yield
        .move_away_frames = 1;
    peer.host_object_mut(peer_switcher)
        .unwrap()
        .motion.movement_yield
        .move_away_frames = 1;
    assert_eq!(first.update_with_dt(LOGIC_FRAME_TIMESTEP).steps_run, 1);
    assert_eq!(peer.update_with_dt(LOGIC_FRAME_TIMESTEP).steps_run, 1);
    for (world, id, expected) in [(&first, first_switcher, 30.0), (&peer, peer_switcher, 70.0)] {
        let object = world.host_object(id).unwrap();
        assert!(!object.orders.is_panicking);
        assert_eq!(
            object.motion.locomotor.cur_locomotor_name.as_deref(),
            Some("GroundOwnerLoco")
        );
        assert!((object.movement.max_speed - expected).abs() < 0.001);
    }
    let first_upgrade = first
        .create_object_for_player("OwnerUpgrader", 42, glam::Vec3::new(120., 0., 120.))
        .unwrap();
    let peer_upgrade = peer
        .create_object_for_player("OwnerUpgrader", 42, glam::Vec3::new(120., 0., 120.))
        .unwrap();
    let no_module = first
        .create_object_for_player("OwnerNoUpgrade", 42, glam::Vec3::new(150., 0., 120.))
        .unwrap();
    let peer_no_module = peer
        .create_object_for_player("OwnerNoUpgrade", 42, glam::Vec3::new(150., 0., 120.))
        .unwrap();
    let first_worker = first
        .create_object_for_player("GLAInfantryWorker", 42, glam::Vec3::new(170., 0., 120.))
        .unwrap();
    let peer_worker = peer
        .create_object_for_player("GLAInfantryWorker", 42, glam::Vec3::new(170., 0., 120.))
        .unwrap();
    assert_eq!(first_upgrade, peer_upgrade);
    assert_eq!(no_module, peer_no_module);
    assert_eq!(first_worker, peer_worker);
    assert!((first.host_object(first_worker).unwrap().movement.max_speed - 30.0).abs() < 0.001);
    assert!((peer.host_object(peer_worker).unwrap().movement.max_speed - 70.0).abs() < 0.001);
    queue_worker_shoes(&mut first);
    assert_eq!(first.update_with_dt(LOGIC_FRAME_TIMESTEP).steps_run, 1);
    let upgraded = first.host_object(first_upgrade).unwrap();
    assert!(upgraded.armament.upgrades.locomotor_upgrade);
    assert_eq!(
        upgraded.motion.locomotor.cur_locomotor_name.as_deref(),
        Some("UpgradedOwnerLoco")
    );
    assert!((upgraded.movement.max_speed - 50.0).abs() < 0.001);
    assert!(!first.host_object(no_module).unwrap().armament.upgrades.locomotor_upgrade);
    assert!(!peer.host_object(peer_upgrade).unwrap().armament.upgrades.locomotor_upgrade);
    assert!((first.host_object(first_worker).unwrap().movement.max_speed - 50.0).abs() < 0.001);
    queue_worker_shoes(&mut peer);
    assert_eq!(peer.update_with_dt(LOGIC_FRAME_TIMESTEP).steps_run, 1);
    let upgraded = peer.host_object(peer_upgrade).unwrap();
    assert!(upgraded.armament.upgrades.locomotor_upgrade);
    assert_eq!(
        upgraded.motion.locomotor.cur_locomotor_name.as_deref(),
        Some("UpgradedOwnerLoco")
    );
    assert!((upgraded.movement.max_speed - 90.0).abs() < 0.001);
    assert!((peer.host_object(peer_worker).unwrap().movement.max_speed - 90.0).abs() < 0.001);
    for (world, expected) in [(&mut first, 50.0), (&mut peer, 90.0)] {
        let worker = world
            .create_object_for_player("GLAInfantryWorker", 42, glam::Vec3::new(190., 0., 120.))
            .unwrap();
        let worker = world.host_object(worker).unwrap();
        assert!(worker.armament.upgrades.locomotor_upgrade);
        assert_eq!(
            worker.motion.locomotor.cur_locomotor_name.as_deref(),
            Some("UpgradedOwnerLoco")
        );
        assert!((worker.movement.max_speed - expected).abs() < 0.001);
    }
    let first_veteran = first
        .create_object_for_player("OwnerVeteran", 42, glam::Vec3::new(210., 0., 120.))
        .unwrap();
    let peer_veteran = peer
        .create_object_for_player("OwnerVeteran", 42, glam::Vec3::new(210., 0., 120.))
        .unwrap();
    assert_eq!(first_veteran, peer_veteran);
    assert!(first.host_object(first_veteran).unwrap().is_trainable());
    first.award_experience(first_veteran, 60.0);
    let veteran = first.host_object(first_veteran).unwrap();
    assert!(veteran.armament.upgrades.locomotor_upgrade);
    assert_eq!(
        veteran.motion.locomotor.cur_locomotor_name.as_deref(),
        Some("UpgradedOwnerLoco")
    );
    assert!((veteran.movement.max_speed - 50.0).abs() < 0.001);
    assert!(!peer.host_object(peer_veteran).unwrap().armament.upgrades.locomotor_upgrade);
    peer.award_experience(peer_veteran, 60.0);
    assert!((peer.host_object(peer_veteran).unwrap().movement.max_speed - 90.0).abs() < 0.001);
    let first_born = first
        .create_object_for_player("OwnerBornVeteran", 42, glam::Vec3::new(220., 0., 120.))
        .unwrap();
    let peer_born = peer
        .create_object_for_player("OwnerBornVeteran", 42, glam::Vec3::new(220., 0., 120.))
        .unwrap();
    assert_eq!(first_born, peer_born);
    for (world, id, expected) in [(&first, first_born, 50.0), (&peer, peer_born, 90.0)] {
        let object = world.host_object(id).unwrap();
        assert!(object.armament.upgrades.locomotor_upgrade);
        assert_eq!(
            object.motion.locomotor.cur_locomotor_name.as_deref(),
            Some("UpgradedOwnerLoco")
        );
        assert!((object.movement.max_speed - expected).abs() < 0.001);
    }
    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&first).unwrap();
    let first_jet = first
        .create_object_for_player("OwnerJet", 42, glam::Vec3::new(80., 0., 120.))
        .unwrap();
    let peer_jet = peer
        .create_object_for_player("OwnerJet", 42, glam::Vec3::new(80., 0., 120.))
        .unwrap();
    assert_eq!(first_jet, peer_jet);
    // JetAIUpdate::getProducerLocation enables flight for unreserved jets.
    // Dock at the single stall so each world selects its own taxi locomotor.
    for (world, jet) in [(&mut first, first_jet), (&mut peer, peer_jet)] {
        let position = world.host_object(jet).unwrap().get_position();
        let airfield = world
            .create_object_for_player("OwnerAirfield", 42, position)
            .unwrap();
        enter(world, jet, airfield, 1);
        assert_eq!(world.airfield_parking_occupied_or_queued(airfield), 1);
        assert_eq!(world.host_object(jet).unwrap().transit.contained_by, Some(airfield));
    }
    let first_probe = first
        .create_object_for_player("OwnerTargetProbe", 42, glam::Vec3::new(0., 100., 0.))
        .unwrap();
    let peer_probe = peer
        .create_object_for_player("OwnerTargetProbe", 42, glam::Vec3::new(0., 100., 0.))
        .unwrap();
    assert_eq!(first_probe, peer_probe);
    for (world, id) in [(&mut first, first_probe), (&mut peer, peer_probe)] {
        let unit = world.host_object_mut(id).unwrap();
        assert!(unit.get_position().y > 10.0);
        unit.motion.surface.ground_height = 0.0;
        unit.stamp_airborne_target_from_locomotor();
        assert!(!unit.status.airborne_target);
    }
    assert_eq!(first.update_with_dt(LOGIC_FRAME_TIMESTEP).steps_run, 1);
    assert_eq!(peer.update_with_dt(LOGIC_FRAME_TIMESTEP).steps_run, 1);
    assert_eq!(first.update_with_dt(LOGIC_FRAME_TIMESTEP).steps_run, 1);
    assert_eq!(peer.update_with_dt(LOGIC_FRAME_TIMESTEP).steps_run, 1);
    for (world, id, expected) in [(&first, first_jet, 24.0), (&peer, peer_jet, 64.0)] {
        let jet = world.host_object(id).unwrap();
        assert_eq!(jet.motion.locomotor.cur_locomotor_name.as_deref(), Some("TaxiOwnerLoco"));
        assert!((jet.movement.max_speed - expected).abs() < 0.001);
    }
    let aircraft_snapshot = builder.create_world_snapshot(&first).unwrap();
    let mut aircraft_restored = world(&first_map, 20, 3);
    builder
        .restore_from_snapshot(&aircraft_snapshot, &mut aircraft_restored)
        .unwrap();
    let restored_jet = aircraft_restored.host_object(first_jet).unwrap();
    assert_eq!(
        restored_jet.motion.locomotor.cur_locomotor_name.as_deref(),
        Some("TaxiOwnerLoco")
    );
    assert!((restored_jet.movement.max_speed - 24.0).abs() < 0.001);
    let first_bike = first
        .create_object_for_player("OwnerBike", 42, glam::Vec3::new(80., 0., 80.))
        .unwrap();
    let peer_bike = peer
        .create_object_for_player("OwnerBike", 42, glam::Vec3::new(80., 0., 80.))
        .unwrap();
    assert_eq!(first_bike, peer_bike);
    for (world, id) in [(&first, first_bike), (&peer, peer_bike)] {
        let bike = world.host_object(id).unwrap();
        assert!(bike.supports_authored_rider_change_normal_enter());
        let rider = bike
            .get_template()
            .transport.contain_module
            .rider_change_riders
            .iter()
            .find(|row| row.template_name == "OwnerRider")
            .unwrap();
        assert_eq!(
            rider.active_locomotor_names,
            ["CliffOwnerLoco", "GroundOwnerLoco"]
        );
        assert_eq!(
            rider.active_locomotor_surfaces,
            generals_main::game_logic::object::LOCO_SURFACE_CLIFF
                | generals_main::game_logic::object::LOCO_SURFACE_GROUND
        );
    }
    let first_rider = first
        .create_object_for_player("OwnerRider", 42, glam::Vec3::new(81., 0., 80.))
        .unwrap();
    let peer_rider = peer
        .create_object_for_player("OwnerRider", 42, glam::Vec3::new(81., 0., 80.))
        .unwrap();
    assert_eq!(first_rider, peer_rider);
    first.award_experience(first_rider, 60.0);
    peer.award_experience(peer_rider, 60.0);
    for (world, bike, rider, expected_speed) in [
        (&mut first, first_bike, first_rider, 50.0),
        (&mut peer, peer_bike, peer_rider, 90.0),
    ] {
        assert!(world.can_unit_enter_normal_target(rider, bike));
        enter(world, rider, bike, 2);
        for _ in 0..4 {
            world.update_with_dt(LOGIC_FRAME_TIMESTEP);
        }
        assert_eq!(world.host_object(rider).unwrap().transit.contained_by, Some(bike));
        let bike = world.host_object(bike).unwrap();
        assert_eq!(
            bike.motion.locomotor.cur_locomotor_name.as_deref(),
            Some("UpgradedOwnerLoco")
        );
        assert!((bike.movement.max_speed - expected_speed).abs() < 0.001);
    }
    peer.reset();
    let mut restored = world(&first_map, 20, 3);
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    let restored_switcher = restored.host_object(first_switcher).unwrap();
    assert_eq!(
        restored_switcher.motion.locomotor.cur_locomotor_name.as_deref(),
        Some("GroundOwnerLoco")
    );
    assert!((restored_switcher.movement.max_speed - 30.0).abs() < 0.001);
    for id in [first_upgrade, first_worker, first_veteran, first_born] {
        let object = restored.host_object(id).unwrap();
        assert!(object.armament.upgrades.locomotor_upgrade);
        assert_eq!(
            object.motion.locomotor.cur_locomotor_name.as_deref(),
            Some("UpgradedOwnerLoco")
        );
        assert!((object.movement.max_speed - 50.0).abs() < 0.001);
    }
    let restored = restored.host_object(first_id).unwrap();
    assert_eq!(restored.movement.max_speed, 40.0);
    assert_eq!(restored.motion.locomotor.wander_width_factor, 2.0);
    assert!(restored.motion.physics_motion.stick_to_ground);
    let mut missing = world_with_catalog(&first_map, LocomotorStore::new_owned());
    assert!(
        builder
            .restore_from_snapshot(&snapshot, &mut missing)
            .is_err()
    );
    assert_eq!(
        first.host_object(first_id).unwrap().movement.max_speed,
        40.0
    );
}

#[test]
fn public_move_object_to_stamps_each_receiving_world_frame() {
    let mut map = DataChunkOutput::new();
    map.open_data_chunk("HeightMapData", 3);
    for value in [21, 21, 1, 441] {
        map.write_int(value);
    }
    for _ in 0..441 {
        map.write_byte(8);
    }
    map.close_data_chunk();
    map.open_data_chunk("ObjectsList", 3);
    map.close_data_chunk();
    let root = tempfile::tempdir().unwrap();
    let map_path = root.path().join("MoveObjectToOwner.map");
    std::fs::write(&map_path, map.into_ckmp_bytes()).unwrap();

    let mut owner = world(&map_path, 20, 3);
    let mut peer = world(&map_path, 60, 7);
    for _ in 0..7 {
        owner.update_with_dt(LOGIC_FRAME_TIMESTEP);
    }
    for _ in 0..19 {
        peer.update_with_dt(LOGIC_FRAME_TIMESTEP);
    }
    let owner_id = owner
        .create_object_for_player("OwnerMover", 42, glam::Vec3::new(80.0, 0.0, 80.0))
        .unwrap();
    let peer_id = peer
        .create_object_for_player("OwnerMover", 42, glam::Vec3::new(80.0, 0.0, 80.0))
        .unwrap();
    assert_eq!(owner_id, peer_id);
    let owner_frame = owner.get_frame();
    let peer_frame = peer.get_frame();
    assert_ne!(owner_frame, peer_frame);

    for (logic, id, offset) in [(&mut owner, owner_id, 0.0), (&mut peer, peer_id, 12.0)] {
        logic.host_object_mut(id).unwrap().motion.locomotor.donut_timer = 0;
        assert!(logic.move_object_to(id, glam::Vec3::new(120.0 + offset, 0.0, 80.0),));
    }
    assert_eq!(
        owner.host_object(owner_id).unwrap().motion.locomotor.donut_timer,
        owner_frame.wrapping_add(75)
    );
    assert_eq!(
        peer.host_object(peer_id).unwrap().motion.locomotor.donut_timer,
        peer_frame.wrapping_add(75)
    );
}

#[test]
fn jet_attack_uses_authored_default_normal_in_each_world() {
    let mut map = DataChunkOutput::new();
    map.open_data_chunk("HeightMapData", 3);
    for value in [21, 21, 1, 441] {
        map.write_int(value);
    }
    for _ in 0..441 {
        map.write_byte(8);
    }
    map.close_data_chunk();
    map.open_data_chunk("ObjectsList", 3);
    map.close_data_chunk();
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("Jet.map");
    std::fs::write(&path, map.into_ckmp_bytes()).unwrap();
    let mut first = world(&path, 20, 3);
    let mut peer = world(&path, 60, 7);
    let one = first
        .create_object_for_player("OwnerJet", 42, glam::Vec3::new(80., 0., 120.))
        .unwrap();
    let two = peer
        .create_object_for_player("OwnerFastJet", 42, glam::Vec3::new(80., 0., 120.))
        .unwrap();
    assert_eq!(one, two);
    for (world, id) in [(&mut first, one), (&mut peer, two)] {
        let jet = world.host_object_mut(id).unwrap();
        jet.aircraft.jet_ai.allow_air_loco = true;
        jet.aircraft.jet_ai.attack_loco_expire_frame = 100;
    }
    assert_eq!(first.update_with_dt(LOGIC_FRAME_TIMESTEP).steps_run, 1);
    assert_eq!(peer.update_with_dt(LOGIC_FRAME_TIMESTEP).steps_run, 1);
    assert_eq!(
        first
            .host_object(one)
            .unwrap()
            .get_cur_locomotor_set_token(),
        Some("SET_NORMAL")
    );
    assert_eq!(
        peer.host_object(two).unwrap().get_cur_locomotor_set_token(),
        Some("SET_SUPERSONIC")
    );
    assert_eq!(
        first
            .host_object(one)
            .unwrap()
            .jet_attack_loco_persist_frames(),
        0
    );
    assert_eq!(
        peer.host_object(two)
            .unwrap()
            .jet_attack_loco_persist_frames(),
        6
    );
}
