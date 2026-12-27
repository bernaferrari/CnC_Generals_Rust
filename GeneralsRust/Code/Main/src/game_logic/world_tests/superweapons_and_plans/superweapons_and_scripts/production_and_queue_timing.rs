use super::*;

#[test]
fn ai_production_does_not_spawn_when_player_cannot_afford_unit() {
    let mut game_logic = GameLogic::new();

    let mut war_factory = ThingTemplate::new("WarFactory");
    war_factory
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .set_health(1500.0)
        .set_cost(1000, -2);
    game_logic
        .templates
        .insert("WarFactory".to_string(), war_factory);

    let mut humvee = ThingTemplate::new("USA_Humvee");
    humvee
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(250.0)
        .set_cost(500, 0);
    game_logic
        .templates
        .insert("USA_Humvee".to_string(), humvee);

    let mut player = Player::new(0, Team::USA, "AI", false);
    player.resources.supplies = 250;
    game_logic.add_player(player);

    let factory_id = game_logic
        .create_object("WarFactory", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("war factory should be created");

    game_logic.frame = 600; // AI production pulse
    game_logic
        .update_ai(&[factory_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");

    assert_eq!(
        game_logic.objects.registered_len(),
        1,
        "AI should not spawn units for free when resources are insufficient"
    );
    assert_eq!(
        game_logic
            .get_player(0)
            .expect("player should exist")
            .resources
            .supplies,
        250,
        "resources should remain unchanged when production cannot be afforded"
    );
}

#[test]
fn ai_production_queues_units_instead_of_spawning_immediately() {
    let mut game_logic = GameLogic::new();

    let mut war_factory = ThingTemplate::new("WarFactory");
    war_factory
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::FSWarFactory)
        .set_health(1500.0)
        .set_cost(1000, -2);
    game_logic
        .templates
        .insert("WarFactory".to_string(), war_factory);

    let mut humvee = ThingTemplate::new("USA_Humvee");
    humvee
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(250.0)
        .set_cost(500, 0);
    game_logic
        .templates
        .insert("USA_Humvee".to_string(), humvee);

    let mut player = Player::new(0, Team::USA, "AI", false);
    player.resources.supplies = 1_000;
    game_logic.add_player(player);

    let factory_id = game_logic
        .create_object("WarFactory", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("war factory should be created");

    game_logic.frame = 600; // AI production pulse
    game_logic
        .update_ai(&[factory_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");

    assert_eq!(
        game_logic.objects.registered_len(),
        1,
        "AI production should queue first instead of instantly spawning a unit"
    );
    assert_eq!(
        game_logic
            .get_player(0)
            .expect("player should exist")
            .effective_supplies(),
        500,
        "queued AI production should charge exactly once"
    );
    let queue = &game_logic
        .host_object(factory_id)
        .and_then(|factory| factory.building_data.as_ref())
        .expect("factory should have building data")
        .production_queue;
    assert_eq!(queue.len(), 1);
    assert_eq!(queue[0].template_name, "USA_Humvee");
}

// These Queue tests isolate exit timing at full supplied power. C++ Energy
// returns production when consumption is zero; legacy power_available alone
// does not establish that premise. Keep the supply in this session's objects
// so the ordinary resource fold retains it on subsequent full updates.
fn admit_china_queue_timing_power_supply(logic: &mut GameLogic) {
    use crate::game_logic::{KindOf, ThingTemplate};

    admit_retail_production_energy_rules(logic);
    ensure_test_player_for_team(logic, Team::China);
    let mut generator = ThingTemplate::new("QueueTimingPowerSupply");
    generator
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::PowerPlant)
        .set_health(100.0);
    generator.energy_production = Some(1);
    logic
        .templates
        .insert("QueueTimingPowerSupply".into(), generator);
    logic
        .create_object_for_player("QueueTimingPowerSupply", 1, Vec3::new(300.0, 0.0, 300.0))
        .expect("owned Queue timing power supply");
    // Production precedes the full tick's resource fold. Initialize the same
    // derived grid before admission, without advancing frames or the queue.
    logic.update_player_resources(0.0);
    let player = logic.get_player(1).expect("China Queue owner");
    assert_eq!(player.power_produced, 1);
    assert_eq!(player.power_consumed, 0);
    assert_eq!(logic.production_power_factor_for_player(1), 1.0);
}

#[test]
fn china_barracks_quantity_modifier_spawns_two_redguards() {
    use crate::game_logic::buildings::BuildingType;
    use crate::game_logic::host_production_buildable_command_residual::{
        QUANTITY_MODIFIER_SAMPLE_COUNT, production_quantity_modifier,
    };
    use crate::game_logic::{
        KindOf, ProductionExitMetadata, ProductionExitStyle, Team, ThingTemplate, VeterancyLevel,
    };
    assert_eq!(QUANTITY_MODIFIER_SAMPLE_COUNT, 2);
    assert_eq!(
        production_quantity_modifier("ChinaBarracks", "ChinaInfantryRedguard"),
        2
    );
    assert_eq!(
        production_quantity_modifier("AmericaBarracks", "AmericaInfantryRanger"),
        1
    );

    let mut logic = GameLogic::new();
    admit_china_queue_timing_power_supply(&mut logic);
    let mut bar = ThingTemplate::new("ChinaBarracks");
    bar.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSBarracks)
        .set_health(1000.0);
    bar.production_exit_metadata = Some(ProductionExitMetadata {
        style: ProductionExitStyle::Queue,
        unit_create_point: [0.0, -25.0, 0.0],
        natural_rally_point: [36.0, -25.0, 0.0],
        exit_delay_frames: 9,
        allow_airborne_creation: false,
        initial_burst: 0,
        use_spawn_rally_point: false,
        grant_temporary_stealth_frames: 0,
    });
    logic.templates.insert("ChinaBarracks".into(), bar);
    let mut rg = ThingTemplate::new("ChinaInfantryRedguard");
    rg.add_kind_of(KindOf::Infantry)
        .set_health(100.0)
        .set_cost(100, 0);
    // C++ calcTimeToBuild assigns seconds * 30 to Int. Author two
    // whole frames explicitly; 0.05 seconds truncates to one at full power.
    rg.build_time = 2.0 / 30.0;
    assert_eq!(
        generals_sim::production::build_cost::authored_build_frames(rg.build_time, 1.0, 1.0),
        2,
        "authored full-power build duration is two C++ logic frames"
    );
    logic.templates.insert("ChinaInfantryRedguard".into(), rg);

    let bid = logic
        .create_object(
            "ChinaBarracks",
            Team::China,
            glam::Vec3::new(100.0, 0.0, 100.0),
        )
        .expect("barracks");
    if let Some((o, fixture_partition_o)) = logic.host_object_and_partition_mut(bid) {
        o.building_data = Some(Box::new(crate::game_logic::BuildingData::new(BuildingType::Barracks)));
        // Orient for deterministic natural rally.
        o.set_orientation_with_partition_owner(0.0, fixture_partition_o);
    }
    // One queue entry pays once, QuantityModifier yields two exits.
    assert!(logic.enqueue_production(bid, "ChinaInfantryRedguard".into()));
    let queued = logic
        .host_object(bid)
        .and_then(|object| object.building_data.as_ref())
        .and_then(|building| building.production_queue.first())
        .expect("admitted Red Guard batch");
    assert_eq!(
        generals_sim::production::production_total_logic_frames(queued.total_time, false, 1.0),
        2,
        "queue preserves the authored two-frame integer threshold"
    );
    assert_eq!(queued.construction_frames, 0);
    let qlen = logic
        .host_object(bid)
        .and_then(|o| o.building_data.as_ref())
        .map(|b| b.production_queue.len())
        .unwrap_or(0);
    assert_eq!(qlen, 1, "single queue entry for modifier batch");
    let qty = logic
        .host_object(bid)
        .and_then(|o| o.building_data.as_ref())
        .and_then(|b| b.production_queue.first())
        .map(|i| i.quantity_total)
        .unwrap_or(0);
    assert_eq!(qty, 2, "Redguard quantity_total residual");

    // FactionBuilding.ini ChinaBarracks omits NumDoorAnimations (C++
    // default0). The first frame must retain this unfinished two-frame head;
    // there is no phantom door to open before Queue exit admission.
    logic.update();
    let before_complete = logic
        .host_objects()
        .registered_values()
        .filter(|o| o.template_name == "ChinaInfantryRedguard" && o.is_alive())
        .count();
    assert_eq!(
        before_complete, 0,
        "unfinished build must not release a batch member"
    );
    assert_eq!(
        logic
            .host_object(bid)
            .and_then(|o| o.building_data.as_ref())
            .map(|b| b.production_queue.len()),
        Some(1),
        "unfinished build retains its queued batch"
    );

    // Completing the head admits exactly one member with fresh Queue
    // currentDelay0/currentBurst0, then arms the retail 300ms/9-frame delay.
    logic.update();
    let living = logic
        .host_objects()
        .registered_values()
        .filter(|o| o.template_name.contains("Redguard") && o.is_alive())
        .count();
    assert_eq!(
        living, 1,
        "fresh Queue exit must release one Red Guard before its delay, living={living}"
    );
    let first_state = logic
        .host_object(bid)
        .expect("building after first Queue exit");
    assert_eq!(first_state.production_exit_state.delay_frames, 9);
    assert_eq!(first_state.production_exit_state.burst_remaining, 0);
    assert_eq!(first_state.building_data.as_ref().unwrap().production_queue[0].quantity_produced, 1);

    for _ in 0..8 {
        logic.update();
    }
    let held = logic
        .host_objects()
        .registered_values()
        .filter(|o| o.template_name.contains("Redguard") && o.is_alive())
        .count();
    assert_eq!(held, 1, "Queue must hold the second Red Guard for 8 frames");
    logic.update();
    let released = logic
        .host_objects()
        .registered_values()
        .filter(|o| o.template_name.contains("Redguard") && o.is_alive())
        .count();
    assert_eq!(
        released, 2,
        "9th Queue update releases the second Red Guard"
    );
    let qlen_end = logic
        .host_object(bid)
        .and_then(|o| o.building_data.as_ref())
        .map(|b| b.production_queue.len())
        .unwrap_or(99);
    assert_eq!(qlen_end, 0);
    // Exit path: units should be Moving toward authored natural rally.
    let moving = logic
        .host_objects()
        .registered_values()
        .filter(|o| {
            o.template_name.contains("Redguard")
                && o.is_alive()
                && matches!(o.ai_state(), AIState::Moving)
        })
        .count();
    assert!(
        moving >= 1,
        "at least one Redguard should be on exit path residual, moving={moving}"
    );
    assert!(
        logic.host_objects().registered_values().any(|o| {
            o.template_name.contains("Redguard") && o.is_alive() && !o.can_path_through_units
        }),
        "the direct exit must restore ordinary unit collision"
    );
    let _ = VeterancyLevel::Rookie;
}

#[test]
fn queue_factory_exit_follows_snapped_production_path() {
    use crate::game_logic::buildings::BuildingType;
    use crate::game_logic::{
        KindOf, ProductionExitMetadata, ProductionExitStyle, Team, ThingTemplate,
    };

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::China);
    let mut bar = ThingTemplate::new("ChinaBarracks");
    bar.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSBarracks)
        .set_health(1000.0);
    bar.production_exit_metadata = Some(ProductionExitMetadata {
        style: ProductionExitStyle::Queue,
        unit_create_point: [0.0, -25.0, 0.0],
        natural_rally_point: [36.0, -25.0, 0.0],
        exit_delay_frames: 9,
        allow_airborne_creation: false,
        initial_burst: 0,
        use_spawn_rally_point: false,
        grant_temporary_stealth_frames: 0,
    });
    logic.templates.insert("ChinaBarracks".into(), bar);
    let mut rg = ThingTemplate::new("ChinaInfantryRedguard");
    rg.add_kind_of(KindOf::Infantry).set_health(100.0);
    logic.templates.insert("ChinaInfantryRedguard".into(), rg);

    let bid = logic
        .create_object(
            "ChinaBarracks",
            Team::China,
            glam::Vec3::new(100.0, 15.0, 100.0),
        )
        .expect("barracks");
    if let Some((o, fixture_partition_o)) = logic.host_object_and_partition_mut(bid) {
        o.building_data = Some(Box::new(crate::game_logic::BuildingData::new(BuildingType::Barracks)));
        o.set_orientation_with_partition_owner(0.0, fixture_partition_o);
    }
    let uid = logic
        .create_object(
            "ChinaInfantryRedguard",
            Team::China,
            glam::Vec3::new(100.0, 15.0, 75.0),
        )
        .expect("redguard");

    // An active map normally defers A*. The first exit leg is direct.
    logic.force_map_loaded_for_path_test(true);
    logic.record_production_spawn_completion(
        uid,
        bid,
        "ChinaInfantryRedguard".into(),
        [100.0, 15.0, 75.0],
        None,
    );
    assert_eq!(
        logic
            .host_apply_production_spawn_ready_completions()
            .expect("spawn-ready completion"),
        1
    );

    let (can_path, ai_state, dest, path, index, extra) = {
        let unit = logic.host_object(uid).expect("unit after exit");
        (
            unit.can_path_through_units,
            unit.ai_state().clone(),
            unit.movement.target_position,
            unit.movement.path.clone(),
            unit.movement.path.cursor_ordinal(&unit.movement.path_cursor),
            unit.path_extra_distance,
        )
    };
    assert!(
        !can_path,
        "AIUpdate::computePath clears can_path_through_units after the direct leg"
    );
    assert_eq!(path.len(), 3, "start, natural exit, repeated natural exit");
    assert_eq!(index, 1);
    assert_eq!(dest, Some(path[1]));
    assert!(path[1].z < 100.0, "exit must stay on the authored Y:-25 side");
    let unit = logic.host_object(uid).unwrap();
    assert!(!unit.waiting_for_path && unit.status.moving);
    assert_eq!(unit.ignored_obstacle_id, Some(bid));
    assert!(
        matches!(ai_state, AIState::Moving),
        "exit must start AIFollowExitProductionPath / Moving, got {:?}",
        ai_state
    );
    let dest = dest.expect("exit destination");
    let (producer_pos, forward, exit) = {
        let producer = logic.host_object(bid).expect("producer");
        (
            producer.get_position(),
            producer.thing().get_direction_vector(),
            producer
                .thing()
                .template
                .production_exit_metadata
                .expect("queue metadata"),
        )
    };
    let raw_point = exit.natural_rally_point_with_path_offset(
        generals_sim::pathfinding::PATHFIND_CELL_SIZE_F,
    );
    let raw =
        crate::game_logic::host_production_buildable_command_residual::transform_model_exit_offset(
            producer_pos,
            forward,
            (raw_point[0], raw_point[1], raw_point[2]),
        );
    assert!(
        dest.distance(raw) > 0.5,
        "Queue snapPosition must move the natural rally off the raw model point, dest={dest:?} raw={raw:?}"
    );
    assert!(
        path.len() >= 2,
        "Queue with no custom rally doubles the snapped natural, path={path:?}"
    );
    let last = *path.last().expect("path last");
    let prev = path[path.len() - 2];
    assert!(
        last.distance(prev) < 1.0,
        "doubled Queue natural must repeat the snapped point, prev={prev:?} last={last:?}"
    );
    let expected = if index + 1 < path.len() {
        let goal = path[index];
        let next = path[index + 1];
        let dx = next.x - goal.x;
        let dz = next.z - goal.z;
        let mut seg = (dx * dx + dz * dz).sqrt();
        if index + 2 < path.len() {
            seg += 40.0;
        }
        seg
    } else {
        0.0
    };
    assert!(
        (extra - expected).abs() < 0.01,
        "exit path extra distance must match the points after the current goal, extra={extra} expected={expected} index={index} path={path:?}"
    );
}

#[test]
fn factory_exit_dozer_drives_out_immediately_before_rally_on_a_loaded_map() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::China);
    let mut factory = ThingTemplate::new("Factory");
    factory.add_kind_of(KindOf::Structure).set_health(1000.0);
    logic.templates.insert("Factory".into(), factory);
    let mut vehicle = ThingTemplate::new("FactoryDozer");
    vehicle.add_kind_of(KindOf::Vehicle).set_health(100.0);
    logic.templates.insert("FactoryDozer".into(), vehicle);
    let start = Vec3::new(100.0, 0.0, 100.0);
    let door = Vec3::new(161.0, 0.0, 118.0);
    let rally = Vec3::new(240.0, 0.0, 220.0);
    let producer = logic.create_object("Factory", Team::China, start).unwrap();
    let id = logic
        .create_object("FactoryDozer", Team::China, start)
        .unwrap();
    logic.force_map_loaded_for_path_test(true);
    logic.follow_exit_production_path(id, &[door, rally], Some(producer));

    let unit = logic.host_object(id).unwrap();
    assert!(!unit.waiting_for_path && unit.status.moving);
    assert!(!unit.can_path_through_units);
    assert_eq!(unit.ignored_obstacle_id, Some(producer));
    assert_eq!(unit.movement.target_position, Some(door));
    assert_eq!(unit.movement.path[0], start);
    assert_eq!(unit.movement.path[1], door);
    assert_eq!(unit.movement.path.last(), Some(&rally));
}

#[test]
fn queue_exit_with_a_rally_keeps_the_next_segment() {
    use crate::game_logic::buildings::BuildingType;
    use crate::game_logic::{
        KindOf, ProductionExitMetadata, ProductionExitStyle, Team, ThingTemplate,
    };
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::China);
    let mut bar = ThingTemplate::new("ChinaBarracks");
    bar.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSBarracks)
        .set_health(1000.0);
    bar.production_exit_metadata = Some(ProductionExitMetadata {
        style: ProductionExitStyle::Queue,
        unit_create_point: [0.0, -25.0, 0.0],
        natural_rally_point: [36.0, -25.0, 0.0],
        exit_delay_frames: 9,
        allow_airborne_creation: false,
        initial_burst: 0,
        use_spawn_rally_point: false,
        grant_temporary_stealth_frames: 0,
    });
    logic.templates.insert("ChinaBarracks".into(), bar);
    let mut rg = ThingTemplate::new("ChinaInfantryRedguard");
    rg.add_kind_of(KindOf::Infantry).set_health(100.0);
    logic.templates.insert("ChinaInfantryRedguard".into(), rg);
    let bid = logic
        .create_object(
            "ChinaBarracks",
            Team::China,
            glam::Vec3::new(100.0, 15.0, 100.0),
        )
        .expect("barracks");
    if let Some((o, fixture_partition_o)) = logic.host_object_and_partition_mut(bid) {
        o.building_data = Some(Box::new(crate::game_logic::BuildingData::new(BuildingType::Barracks)));
        o.set_orientation_with_partition_owner(0.0, fixture_partition_o);
    }
    let uid = logic
        .create_object(
            "ChinaInfantryRedguard",
            Team::China,
            glam::Vec3::new(100.0, 15.0, 75.0),
        )
        .expect("redguard");
    logic.record_production_spawn_completion(
        uid,
        bid,
        "ChinaInfantryRedguard".into(),
        [100.0, 15.0, 75.0],
        Some([220.0, 15.0, 100.0]),
    );
    assert_eq!(
        logic
            .host_apply_production_spawn_ready_completions()
            .expect("spawn-ready completion"),
        1
    );
    let unit = logic.host_object(uid).expect("unit");
    assert!(!unit.is_exact_path, "exit production is AIFollowPathState");
    let index = unit.movement.path.cursor_ordinal(&unit.movement.path_cursor);
    let path = unit.movement.path.clone();
    let extra = unit.path_extra_distance;
    assert!(
        index + 1 < path.len(),
        "rally must follow the natural exit, path={path:?}"
    );
    let goal = path[index];
    let next = path[index + 1];
    let dx = next.x - goal.x;
    let dz = next.z - goal.z;
    let seg = (dx * dx + dz * dz).sqrt();
    assert!(
        seg > 1.0,
        "following point must be distinct, seg={seg} path={path:?}"
    );
    let mut expected = seg;
    if index + 2 < path.len() {
        expected += 40.0;
    }
    assert!(
        (extra - expected).abs() < 0.01,
        "extra={extra} expected={expected} index={index} path={path:?}"
    );
}

#[test]
fn factory_spawn_keeps_unit_create_point_without_selection_radius_jitter() {
    use crate::game_logic::buildings::BuildingType;
    use crate::game_logic::{
        KindOf, ProductionExitMetadata, ProductionExitStyle, Team, ThingTemplate,
    };

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::China);
    let mut bar = ThingTemplate::new("ChinaBarracks");
    bar.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSBarracks)
        .set_health(1000.0);
    bar.production_exit_metadata = Some(ProductionExitMetadata {
        style: ProductionExitStyle::Queue,
        unit_create_point: [0.0, -25.0, 0.0],
        natural_rally_point: [36.0, -25.0, 0.0],
        exit_delay_frames: 9,
        allow_airborne_creation: false,
        initial_burst: 0,
        use_spawn_rally_point: false,
        grant_temporary_stealth_frames: 0,
    });
    logic.templates.insert("ChinaBarracks".into(), bar);
    let mut rg = ThingTemplate::new("ChinaInfantryRedguard");
    rg.add_kind_of(KindOf::Infantry).set_health(100.0);
    logic.templates.insert("ChinaInfantryRedguard".into(), rg);

    let bid = logic
        .create_object(
            "ChinaBarracks",
            Team::China,
            glam::Vec3::new(100.0, 15.0, 100.0),
        )
        .expect("barracks");
    if let Some((o, fixture_partition_o)) = logic.host_object_and_partition_mut(bid) {
        o.building_data = Some(Box::new(crate::game_logic::BuildingData::new(BuildingType::Barracks)));
        o.set_orientation_with_partition_owner(0.0, fixture_partition_o);
    }
    let create_pos = glam::Vec3::new(100.0, 15.0, 75.0);
    let uid = logic
        .create_object("ChinaInfantryRedguard", Team::China, create_pos)
        .expect("redguard");
    if let Some(unit) = logic.host_object_mut(uid) {
        unit.selection_radius = 12.0;
    }

    logic.record_production_spawn_completion(
        uid,
        bid,
        "ChinaInfantryRedguard".into(),
        [create_pos.x, create_pos.y, create_pos.z],
        None,
    );
    assert_eq!(
        logic
            .host_apply_production_spawn_ready_completions()
            .expect("spawn-ready completion"),
        1
    );

    let pos = logic
        .host_object(uid)
        .expect("unit after exit")
        .get_position();
    let dxz = ((pos.x - create_pos.x).powi(2) + (pos.z - create_pos.z).powi(2)).sqrt();
    assert!(
        dxz < 0.05,
        "C++ exitObjectViaDoor keeps UnitCreatePoint; selection-radius jitter is gone, pos={pos:?} create={create_pos:?}"
    );
}

#[test]
fn queue_exit_applies_airborne_motive_and_pitch_after_ground_snap() {
    use crate::game_logic::buildings::BuildingType;
    use crate::game_logic::{
        KindOf, MOTIVE_FRAMES_RESIDUAL, ProductionExitMetadata, ProductionExitStyle, Team,
        ThingTemplate,
    };

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::China);
    let w = logic.pathfinding_system.grid.width().max(8) as u32;
    let h = logic.pathfinding_system.grid.height().max(8) as u32;
    let heights = vec![0.0f32; (w * h) as usize];
    assert!(
        logic.restore_terrain_heights_from_grid(w, h, &heights),
        "flat ground cache"
    );

    let mut bar = ThingTemplate::new("ChinaBarracks");
    bar.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSBarracks)
        .set_health(1000.0);
    bar.production_exit_metadata = Some(ProductionExitMetadata {
        style: ProductionExitStyle::Queue,
        unit_create_point: [0.0, -25.0, 15.0],
        natural_rally_point: [36.0, -25.0, 0.0],
        exit_delay_frames: 9,
        allow_airborne_creation: false,
        initial_burst: 0,
        use_spawn_rally_point: false,
        grant_temporary_stealth_frames: 0,
    });
    logic.templates.insert("ChinaBarracks".into(), bar);
    let mut rg = ThingTemplate::new("ChinaInfantryRedguard");
    rg.add_kind_of(KindOf::Infantry).set_health(100.0);
    rg.physics_mass = 5.0;
    rg.center_of_mass_offset = 2.5;
    logic.templates.insert("ChinaInfantryRedguard".into(), rg);

    let bid = logic
        .create_object(
            "ChinaBarracks",
            Team::China,
            glam::Vec3::new(20.0, 0.0, 20.0),
        )
        .expect("barracks");
    let producer_vel = glam::Vec3::new(8.0, 3.0, -2.0);
    if let Some((o, fixture_partition_o)) = logic.host_object_and_partition_mut(bid) {
        o.building_data = Some(Box::new(crate::game_logic::BuildingData::new(BuildingType::Barracks)));
        o.set_orientation_with_partition_owner(0.0, fixture_partition_o);
        o.movement.velocity = producer_vel;
    }
    let create_pos = glam::Vec3::new(20.0, 15.0, 10.0);
    assert_eq!(logic.terrain_height_at(create_pos), Some(0.0));
    let uid = logic
        .create_object("ChinaInfantryRedguard", Team::China, create_pos)
        .expect("redguard");

    logic.record_production_spawn_completion(
        uid,
        bid,
        "ChinaInfantryRedguard".into(),
        [create_pos.x, create_pos.y, create_pos.z],
        None,
    );
    assert_eq!(
        logic
            .host_apply_production_spawn_ready_completions()
            .expect("spawn-ready completion"),
        1
    );

    let unit = logic.host_object(uid).expect("unit after exit");
    assert!(
        (unit.get_position().y - 0.0).abs() < 1e-4,
        "AllowAirborneCreation false still snaps Y, pos={:?}",
        unit.get_position()
    );
    assert!(
        (unit.pending_velocity_change - producer_vel).length() < 1e-4,
        "startingForce = producer vel * mass → accel == vel, accel={:?} vel={:?}",
        unit.pending_velocity_change,
        producer_vel
    );
    assert_eq!(unit.motive_force_expires, MOTIVE_FRAMES_RESIDUAL);
    assert!(
        (unit.shock.pitch_rate - 2.5 * 0.04).abs() < 1e-5,
        "setPitchRate(COM * 0.04), got {}",
        unit.shock.pitch_rate
    );
}

#[test]
fn queue_exit_airborne_kick_keeps_y_when_allow_airborne() {
    use crate::game_logic::buildings::BuildingType;
    use crate::game_logic::{
        KindOf, MOTIVE_FRAMES_RESIDUAL, ProductionExitMetadata, ProductionExitStyle, Team,
        ThingTemplate,
    };

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::China);
    let w = logic.pathfinding_system.grid.width().max(8) as u32;
    let h = logic.pathfinding_system.grid.height().max(8) as u32;
    let heights = vec![0.0f32; (w * h) as usize];
    assert!(logic.restore_terrain_heights_from_grid(w, h, &heights));

    let mut bar = ThingTemplate::new("ChinaBarracks");
    bar.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSBarracks)
        .set_health(1000.0);
    bar.production_exit_metadata = Some(ProductionExitMetadata {
        style: ProductionExitStyle::Queue,
        unit_create_point: [0.0, -25.0, 15.0],
        natural_rally_point: [36.0, -25.0, 0.0],
        exit_delay_frames: 9,
        allow_airborne_creation: true,
        initial_burst: 0,
        use_spawn_rally_point: false,
        grant_temporary_stealth_frames: 0,
    });
    logic.templates.insert("ChinaBarracks".into(), bar);
    let mut rg = ThingTemplate::new("ChinaInfantryRedguard");
    rg.add_kind_of(KindOf::Infantry).set_health(100.0);
    rg.physics_mass = 4.0;
    rg.center_of_mass_offset = -1.25;
    logic.templates.insert("ChinaInfantryRedguard".into(), rg);

    let bid = logic
        .create_object(
            "ChinaBarracks",
            Team::China,
            glam::Vec3::new(20.0, 0.0, 20.0),
        )
        .expect("barracks");
    let producer_vel = glam::Vec3::new(1.0, 6.0, 0.0);
    if let Some(o) = logic.host_object_mut(bid) {
        o.building_data = Some(Box::new(crate::game_logic::BuildingData::new(BuildingType::Barracks)));
        o.movement.velocity = producer_vel;
    }
    let create_pos = glam::Vec3::new(20.0, 15.0, 10.0);
    let uid = logic
        .create_object("ChinaInfantryRedguard", Team::China, create_pos)
        .expect("redguard");

    logic.record_production_spawn_completion(
        uid,
        bid,
        "ChinaInfantryRedguard".into(),
        [create_pos.x, create_pos.y, create_pos.z],
        None,
    );
    assert_eq!(
        logic
            .host_apply_production_spawn_ready_completions()
            .expect("spawn-ready completion"),
        1
    );

    let unit = logic.host_object(uid).expect("unit after exit");
    assert!(
        (unit.get_position().y - 15.0).abs() < 1e-4,
        "AllowAirborneCreation keeps transformed Y, pos={:?}",
        unit.get_position()
    );
    assert!((unit.pending_velocity_change - producer_vel).length() < 1e-4);
    assert_eq!(unit.motive_force_expires, MOTIVE_FRAMES_RESIDUAL);
    assert!((unit.shock.pitch_rate - (-1.25 * 0.04)).abs() < 1e-5);
}

#[test]
fn queue_exit_ground_spawn_skips_airborne_kick() {
    use crate::game_logic::buildings::BuildingType;
    use crate::game_logic::{
        KindOf, ProductionExitMetadata, ProductionExitStyle, Team, ThingTemplate,
    };

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::China);
    let w = logic.pathfinding_system.grid.width().max(8) as u32;
    let h = logic.pathfinding_system.grid.height().max(8) as u32;
    let heights = vec![0.0f32; (w * h) as usize];
    assert!(logic.restore_terrain_heights_from_grid(w, h, &heights));

    let mut bar = ThingTemplate::new("ChinaBarracks");
    bar.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSBarracks)
        .set_health(1000.0);
    bar.production_exit_metadata = Some(ProductionExitMetadata {
        style: ProductionExitStyle::Queue,
        unit_create_point: [0.0, -25.0, 0.0],
        natural_rally_point: [36.0, -25.0, 0.0],
        exit_delay_frames: 9,
        allow_airborne_creation: false,
        initial_burst: 0,
        use_spawn_rally_point: false,
        grant_temporary_stealth_frames: 0,
    });
    logic.templates.insert("ChinaBarracks".into(), bar);
    let mut rg = ThingTemplate::new("ChinaInfantryRedguard");
    rg.add_kind_of(KindOf::Infantry).set_health(100.0);
    rg.center_of_mass_offset = 3.0;
    logic.templates.insert("ChinaInfantryRedguard".into(), rg);

    let bid = logic
        .create_object(
            "ChinaBarracks",
            Team::China,
            glam::Vec3::new(20.0, 0.0, 20.0),
        )
        .expect("barracks");
    if let Some(o) = logic.host_object_mut(bid) {
        o.building_data = Some(Box::new(crate::game_logic::BuildingData::new(BuildingType::Barracks)));
        o.movement.velocity = glam::Vec3::new(9.0, 0.0, 0.0);
    }
    let create_pos = glam::Vec3::new(20.0, 0.0, 10.0);
    let uid = logic
        .create_object("ChinaInfantryRedguard", Team::China, create_pos)
        .expect("redguard");

    logic.record_production_spawn_completion(
        uid,
        bid,
        "ChinaInfantryRedguard".into(),
        [create_pos.x, create_pos.y, create_pos.z],
        None,
    );
    assert_eq!(
        logic
            .host_apply_production_spawn_ready_completions()
            .expect("spawn-ready completion"),
        1
    );

    let unit = logic.host_object(uid).expect("unit after exit");
    assert_eq!(unit.pending_velocity_change, glam::Vec3::ZERO);
    assert_eq!(unit.motive_force_expires, 0);
    assert_eq!(unit.shock.pitch_rate, 0.0);
}

#[test]
fn parsed_queue_exit_runtime_uses_authored_initial_burst_and_delay() {
    use crate::game_logic::buildings::BuildingType;
    use crate::game_logic::{
        KindOf, ProductionExitMetadata, ProductionExitStyle, Team, ThingTemplate,
    };

    let mut logic = GameLogic::new();
    admit_china_queue_timing_power_supply(&mut logic);
    let mut bar = ThingTemplate::new("ChinaBarracks");
    bar.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSBarracks)
        .set_health(1000.0);
    bar.production_exit_metadata = Some(ProductionExitMetadata {
        style: ProductionExitStyle::Queue,
        unit_create_point: [0.0, 0.0, 0.0],
        natural_rally_point: [0.0, 0.0, 0.0],
        exit_delay_frames: 9,
        allow_airborne_creation: false,
        initial_burst: 2,
        use_spawn_rally_point: false,
        grant_temporary_stealth_frames: 0,
    });
    logic.templates.insert("ChinaBarracks".into(), bar);
    let mut rg = ThingTemplate::new("ChinaInfantryRedguard");
    rg.add_kind_of(KindOf::Infantry)
        .set_health(100.0)
        .set_cost(100, 0);
    // Fast build residual for test.
    rg.build_time = 0.05;
    logic.templates.insert("ChinaInfantryRedguard".into(), rg);

    let bid = logic
        .create_object("ChinaBarracks", Team::China, glam::Vec3::ZERO)
        .expect("barracks");
    if let Some(o) = logic.host_object_mut(bid) {
        o.building_data = Some(Box::new(crate::game_logic::BuildingData::new(BuildingType::Barracks)));
    }
    assert!(logic.enqueue_production(bid, "ChinaInfantryRedguard".into()));
    // C++ Queue state begins at InitialBurst and decrements after each success.
    // This one entry deliberately retains the regular two-member modifier.
    if let Some(building) = logic
        .host_object_mut(bid)
        .and_then(|object| object.building_data.as_mut())
    {
        building.production_queue[0].quantity_total = 3;
        building.production_queue[0].construction_frames = 2;
    }
    // Retail ChinaBarracks has no ProductionUpdate door animations; this
    // Queue burst must not depend on a fabricated legacy door scalar.
    logic.update();
    let living = logic
        .host_objects()
        .registered_values()
        .filter(|o| o.template_name.contains("Redguard") && o.is_alive())
        .count();
    assert_eq!(
        living, 2,
        "InitialBurst=2 permits exactly two immediate exits"
    );
    let state = logic
        .host_object(bid)
        .expect("Queue runtime state");
    assert_eq!(state.production_exit_state.delay_frames, 9);
    assert_eq!(state.production_exit_state.burst_remaining, 0);
    for _ in 0..8 {
        logic.update();
    }
    let held = logic
        .host_objects()
        .registered_values()
        .filter(|o| o.template_name.contains("Redguard") && o.is_alive())
        .count();
    assert_eq!(held, 2, "delay blocks the third member for 8 frames");
    logic.update();
    // No retail ChinaBarracks door exists to add a reopen frame after the
    // ninth Queue decrement. Keep the actual ninth-frame spawn assertion.
    let living_end = logic
        .host_objects()
        .registered_values()
        .filter(|o| o.template_name.contains("Redguard") && o.is_alive())
        .count();
    assert_eq!(
        living_end, 3,
        "third redguard releases on the ninth post-exit frame, living={living_end}"
    );
}
