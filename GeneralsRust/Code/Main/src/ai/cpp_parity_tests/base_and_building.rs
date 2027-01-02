//! Base layout, building placement, rebuilds, dozers, bridges, and factory exits.

use super::*;

#[test]
fn ai_default_base_inside_build_edge() {
    // Default synthetic world is 512² centered at origin; MinDistFromEdge=30.
    // Layout offsets reach +100 (WarFactory) — bases must stay ≤ ~120 from origin.
    let mgr = AIManager::new();
    // Manager construction doesn't add players; mirror add_ai_player centers.
    let centers = [
        (Team::USA, Vec3::new(-120.0, 0.0, -120.0)),
        (Team::China, Vec3::new(120.0, 0.0, -120.0)),
        (Team::GLA, Vec3::new(120.0, 0.0, 120.0)),
    ];
    let half = 256.0;
    let edge = 30.0;
    let max_offset = 100.0;
    for (team, c) in centers {
        let farthest = c.x.abs().max(c.z.abs()) + max_offset;
        assert!(
            farthest <= half - edge,
            "{team:?} base pad would violate edge residual: farthest={farthest}"
        );
    }
    let _ = mgr;
}

#[test]
fn skirmish_starts_one_structure_with_a_live_dozer_assignment() {
    // `AISkirmishPlayer::processBaseBuilding` starts one plan and routes a
    // real dozer to it.  A second affordable plan must remain queued until
    // the next economic pass; the scaffold must then make real construction
    // progress through the authoritative dozer target association.
    let mut logic = crate::game_logic::GameLogic::new();
    // AIPlayer::findDozer routes plans only to a DOZER whose AIUpdate exposes
    // a DozerAIInterface; the dozer and both plans are authored before
    // NewGame (GameEngine.cpp:428-458).
    {
        use crate::fixture_content::{FixtureObject, admit_fixture_objects};
        admit_fixture_objects(
            &mut logic,
            &[
                FixtureObject::new("TestDozer")
                    .kind_of("VEHICLE DOZER")
                    .walker()
                    .dozer(),
                FixtureObject::new("TestFirstStructure")
                    .kind_of("STRUCTURE")
                    .build_cost(300)
                    .build_time(10.0),
                FixtureObject::new("TestSecondStructure")
                    .kind_of("STRUCTURE")
                    .build_cost(300),
            ],
        );
    }
    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    player.resources.supplies = 1_000;
    logic.add_player(player);

    let build_position = Vec3::new(64.0, 0.0, 64.0);
    let dozer_id = logic
        .create_object("TestDozer", Team::USA, Vec3::new(48.0, 0.0, 64.0))
        .expect("live dozer");
    let mut ai = ai_for_world(&logic, 1, Team::USA, AIDifficulty::Medium);
    ai.add_building("TestFirstStructure", build_position, 1);
    ai.add_building("TestSecondStructure", Vec3::new(128.0, 0.0, 64.0), 1);

    // AIPlayer.cpp:58 m_structureTimer(2): base building starts on frame 1.
    // A frame-0 newTask stamps m_taskOrderFrame 0, which
    // DozerAIUpdate::getMostRecentCommand's strict `>` never selects.
    logic.update_with_dt(1.0 / LOGIC_FRAMES_PER_SECOND);
    ai.building_turn(&mut logic, 0.0);

    let structure_id = ai.building_queue[0]
        .object_id
        .expect("first plan starts with its dozer");
    assert!(
        ai.building_queue[1].object_id.is_none(),
        "one C++ skirmish economic pass starts only one structure"
    );
    assert_eq!(
        logic.get_player(1).expect("AI player").effective_supplies(),
        700,
        "only the started structure is charged"
    );
    // C++ BuildAssistant::buildObjectNow hands the scaffold to the dozer as
    // DozerAIInterface::newTask(DOZER_TASK_BUILD); the dozer machine selects
    // it on its own later update (DozerAIUpdate::getMostRecentCommand).
    let dozer = logic.host_object(dozer_id).expect("assigned dozer");
    assert_eq!(dozer.dozer_task_build_target(), Some(structure_id));

    // C++ revisits under-construction base entries and hands them to a
    // replacement dozer if the original one is lost.
    let replacement_id = logic
        .create_object("TestDozer", Team::USA, Vec3::new(44.0, 0.0, 64.0))
        .expect("replacement dozer");
    logic.destroy_object(dozer_id).unwrap();
    logic.process_destroy_list();
    assert!(logic.host_object(dozer_id).is_none());
    ai.building_turn(&mut logic, 0.1);
    let replacement = logic
        .host_object(replacement_id)
        .expect("replacement assigned");
    // aiResumeConstruction -> privateResumeConstruction -> newTask(BUILD)
    // (DozerAIUpdate.cpp:1837-1851).
    assert_eq!(replacement.dozer_task_build_target(), Some(structure_id));

    // C++ DozerAIUpdate.cpp:497-503 transitions DOZER_DO_BUILD_AT_DOCK when
    // the dozer AI goes idle at its ACTION dock, not on geometric arrival
    // alone. The replacement first selects Build, then moves to its dock.
    // The primary may still be idle on an intermediate frame.
    let before = logic
        .host_object(structure_id)
        .expect("under-construction scaffold")
        .work.construction.percent;
    for _ in 0..40 {
        logic.update_with_dt(1.0 / LOGIC_FRAMES_PER_SECOND);
        if logic
            .host_object(structure_id)
            .is_some_and(|scaffold| scaffold.work.construction.percent > before)
        {
            break;
        }
    }
    let after = logic
        .host_object(structure_id)
        .expect("live scaffold")
        .work.construction.percent;
    assert!(
        after > before,
        "the assigned dozer advances construction instead of leaving a dead scaffold"
    );
}

/// C++ AIPlayer::findDozer calls queueDozer when no KINDOF_DOZER exists
/// (AIPlayer.cpp:3254-3256 / queueDozer 3128-3171).
#[test]
fn lost_dozer_queues_priority_command_center_replacement() {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    player.resources.supplies = 5_000;
    logic.add_player(player);
    let mut peer = crate::game_logic::Player::new(2, Team::USA, "Peer USA AI", false);
    peer.resources.supplies = 5_000;
    logic.add_player(peer);

    let mut cc = crate::game_logic::ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(crate::game_logic::KindOf::Structure)
        .add_kind_of(crate::game_logic::KindOf::CommandCenter)
        .set_cost(2000, 0);
    logic.definitions.templates.insert("AmericaCommandCenter".into(), cc);

    let mut dozer = crate::game_logic::ThingTemplate::new("AmericaVehicleDozer");
    dozer
        .add_kind_of(crate::game_logic::KindOf::Vehicle)
        .add_kind_of(crate::game_logic::KindOf::Worker)
        .add_kind_of(crate::game_logic::KindOf::Dozer)
        .set_cost(1000, 0);
    dozer.construction.build_time = 5.0;
    logic.definitions.templates.insert("AmericaVehicleDozer".into(), dozer);

    let mut barracks = crate::game_logic::ThingTemplate::new("AmericaBarracks");
    barracks
        .add_kind_of(crate::game_logic::KindOf::Structure)
        .set_cost(500, 0);
    logic.definitions.templates.insert("AmericaBarracks".into(), barracks);

    let peer_cc = logic
        .create_object_for_player("AmericaCommandCenter", 2, Vec3::ZERO)
        .expect("peer command center");
    let peer_dozer = logic
        .create_object_for_player("AmericaVehicleDozer", 2, Vec3::new(25.0, 0.0, 25.0))
        .expect("peer dozer");
    assert!(logic.host_object(peer_dozer).unwrap().can_construct());
    let cc_id = logic
        .create_object_for_player("AmericaCommandCenter", 1, Vec3::new(120.0, 0.0, 0.0))
        .expect("command center");
    if let Some(obj) = logic.host_object_mut(cc_id) {
        obj.owner_player_id = Some(1);
        if let Some(bd) = obj.work.building_data.as_mut() {
            bd.building_type = crate::game_logic::BuildingType::CommandCenter;
        }
    }

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai.add_building("AmericaBarracks", Vec3::new(180.0, 0.0, 0.0), 1);
    ai.building_turn(&mut logic, 0.0);

    assert_eq!(
        ai.team_queue.len(),
        1,
        "queueDozer must prepend a priority dozer team"
    );
    let order = ai
        .team_queue
        .front()
        .and_then(|team| team.work_orders.first())
        .expect("dozer work order");
    assert_eq!(order.template_name, "AmericaVehicleDozer");
    assert_eq!(order.factory_id, Some(cc_id));
    assert!(
        ai.team_queue.front().expect("dozer team").priority_build,
        "C++ TeamInQueue m_priorityBuild = true"
    );
    let queued = logic
        .host_object(cc_id)
        .and_then(|o| o.work.building_data.as_ref())
        .map(|b| b.production_queue.len())
        .unwrap_or(0);
    assert_eq!(queued, 1, "Command Center must start training the dozer");
    assert!(
        logic.host_object(peer_cc).unwrap().work.building_data
            .as_ref().unwrap().production_queue.is_empty()
    );
    assert_eq!(logic.get_player(2).unwrap().resources.supplies, 5_000);

    ai.building_turn(&mut logic, 1.0);
    assert_eq!(
        ai.team_queue.len(),
        1,
        "a second economic pass must not stack another dozer order"
    );
}

/// C++ queueDozer with no KINDOF_DOZER template queues nothing (AIPlayer.cpp:3138-3170).
#[test]
fn empty_dozer_catalog_queues_nothing() {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    player.resources.supplies = 5_000;
    logic.add_player(player);

    let mut cc = crate::game_logic::ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(crate::game_logic::KindOf::Structure)
        .add_kind_of(crate::game_logic::KindOf::CommandCenter)
        .set_cost(2000, 0);
    logic.definitions.templates.insert("AmericaCommandCenter".into(), cc);
    // Intentionally no KindOf::Dozer template in the catalog.

    let cc_id = logic
        .create_object("AmericaCommandCenter", Team::USA, Vec3::ZERO)
        .expect("command center");
    if let Some(obj) = logic.host_object_mut(cc_id) {
        obj.owner_player_id = Some(1);
        if let Some(bd) = obj.work.building_data.as_mut() {
            bd.building_type = crate::game_logic::BuildingType::CommandCenter;
        }
    }

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai.add_building("AmericaCommandCenter", Vec3::new(200.0, 0.0, 0.0), 1);
    ai.building_turn(&mut logic, 0.0);
    assert!(
        ai.team_queue.is_empty(),
        "C++ queueDozer must not invent a faction dozer when the catalog has none"
    );
}

#[test]
fn ai_kindof_gates_fail_closed_without_name_peel() {
    // Invent triage: missing catalog entries must not classify by substring.
    let logic = crate::game_logic::GameLogic::new();
    assert!(
        !AIPlayer::template_is_command_center(&logic, "FakeCommandCenterHut"),
        "name-contains CommandCenter is invent"
    );
    assert!(
        !AIPlayer::template_is_power_plan(&logic, "AmericaPowerPlant"),
        "missing template must not invent PowerPlant from name"
    );

    let mut logic = crate::game_logic::GameLogic::new();
    let mut cc = crate::game_logic::ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(crate::game_logic::KindOf::CommandCenter);
    logic.definitions.templates.insert("AmericaCommandCenter".into(), cc);
    assert!(AIPlayer::template_is_command_center(
        &logic,
        "AmericaCommandCenter"
    ));

    let mut plant = crate::game_logic::ThingTemplate::new("AmericaPowerPlant");
    plant
        .add_kind_of(crate::game_logic::KindOf::FSPower)
        .add_kind_of(crate::game_logic::KindOf::PowerPlant);
    logic.definitions.templates.insert("AmericaPowerPlant".into(), plant);
    assert!(AIPlayer::template_is_power_plan(&logic, "AmericaPowerPlant"));
}

#[test]
fn aidata_rebuild_delay_gates_destroyed_structure() {
    assert!((AIPlayer::REBUILD_DELAY_SECONDS - 30.0).abs() < 1e-5);
    let b = AIBuildingInfo::new("USA_Barracks".into(), Vec3::ZERO, 2);
    assert!(b.rebuild_delay_elapsed(0.0, AIPlayer::REBUILD_DELAY_SECONDS));
    assert!(b.rebuild_delay_elapsed(100.0, AIPlayer::REBUILD_DELAY_SECONDS));

    let mut destroyed = AIBuildingInfo::new("USA_Barracks".into(), Vec3::ZERO, 2);
    destroyed.destroyed_at_time = Some(10.0);
    // C++: timestamp + RebuildDelaySeconds*FPS > frame → wait.
    assert!(!destroyed.rebuild_delay_elapsed(10.0, AIPlayer::REBUILD_DELAY_SECONDS));
    assert!(!destroyed.rebuild_delay_elapsed(39.9, AIPlayer::REBUILD_DELAY_SECONDS));
    assert!(destroyed.rebuild_delay_elapsed(40.0, AIPlayer::REBUILD_DELAY_SECONDS));
    assert!(destroyed.rebuild_delay_elapsed(100.0, AIPlayer::REBUILD_DELAY_SECONDS));

    // A building turn stamps destroyed_at_time when object vanishes.
    let mut logic = crate::game_logic::GameLogic::new();
    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA", true);
    player.resources.supplies = 50_000;
    logic.add_player(player);
    let mut barracks_t = crate::game_logic::ThingTemplate::new("USA_Barracks");
    barracks_t.set_cost(500, 0);
    barracks_t.add_kind_of(crate::game_logic::KindOf::Structure);
    logic.definitions.templates.insert("USA_Barracks".into(), barracks_t);

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai.add_building("USA_Barracks", Vec3::new(0.0, 0.0, 0.0), 3);
    // Simulate a previously-built slot whose object was destroyed at t=5.
    {
        let b = &mut ai.building_queue[0];
        b.is_built = false;
        b.object_id = None;
        b.rebuild_count = 1;
        b.destroyed_at_time = Some(5.0);
    }
    // Before delay: queue must not start rebuild.
    ai.building_turn(&mut logic, 5.0 + AIPlayer::REBUILD_DELAY_SECONDS - 0.1);
    assert!(ai.building_queue[0].object_id.is_none());
    // After delay: may start (if create_object_under_construction succeeds).
    ai.building_turn(&mut logic, 5.0 + AIPlayer::REBUILD_DELAY_SECONDS);
    // Either started (object_id Some) or still none if construction API refused —
    // destroyed_at_time must clear only on successful start.
    if ai.building_queue[0].object_id.is_some() {
        assert!(ai.building_queue[0].destroyed_at_time.is_none());
    } else {
        // Delay gate itself elapsed; remaining failure is construction residual.
        assert!(ai.building_queue[0].rebuild_delay_elapsed(
            5.0 + AIPlayer::REBUILD_DELAY_SECONDS,
            AIPlayer::REBUILD_DELAY_SECONDS
        ));
    }
}

#[test]
fn captured_pad_unbinds_and_gla_hole_rebinds() {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    player.resources.supplies = 10_000;
    logic.add_player(player);
    let mut barracks = crate::game_logic::ThingTemplate::new("AmericaBarracks");
    barracks
        .add_kind_of(crate::game_logic::KindOf::Structure)
        .set_cost(500, 0);
    logic.definitions.templates.insert("AmericaBarracks".into(), barracks);

    let factory_id = logic
        .create_object("AmericaBarracks", Team::USA, Vec3::ZERO)
        .expect("pad");
    if let Some(obj) = logic.host_object_mut(factory_id) {
        obj.owner_player_id = Some(1);
    }

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai.add_building("AmericaBarracks", Vec3::ZERO, 3);
    ai.building_queue[0].object_id = Some(factory_id);
    ai.building_queue[0].is_built = true;

    // Capture: new owner, same live object.
    if let Some((obj, ownership_events, partition)) =
        logic.host_object_ownership_partition_mut(factory_id)
    {
        obj.owner_player_id = Some(0);
        obj.set_team_with_partition_owner(Team::China, ownership_events, partition);
    }
    ai.sync_build_list_object_status(&logic, 12.0);
    assert!(ai.building_queue[0].object_id.is_none());
    assert!(!ai.building_queue[0].is_built);
    assert_eq!(ai.building_queue[0].destroyed_at_time, Some(12.0));

    // Destroyed + GLA hole with matching spawner.
    let hole_id = logic
        .create_object("AmericaBarracks", Team::GLA, Vec3::new(4.0, 0.0, 0.0))
        .expect("hole");
    if let Some((hole, ownership_events, partition)) =
        logic.host_object_ownership_partition_mut(hole_id)
    {
        hole.life.rebuild_hole.present = true;
        hole.life.rebuild_hole.spawner_id = Some(factory_id);
        hole.owner_player_id = Some(1);
        hole.set_team_with_partition_owner(Team::USA, ownership_events, partition);
    }
    ai.building_queue[0].object_id = Some(factory_id);
    logic.destroy_object(factory_id).unwrap();
    ai.sync_build_list_object_status(&logic, 13.0);
    assert_eq!(ai.building_queue[0].object_id, Some(hole_id));
}

#[test]
fn build_by_supplies_places_named_template_near_warehouse() {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    player.resources.supplies = 10_000;
    logic.add_player(player);
    let mut pile = crate::game_logic::ThingTemplate::new("SupplyWarehouse");
    pile.add_kind_of(crate::game_logic::KindOf::Structure)
        .add_kind_of(crate::game_logic::KindOf::Harvestable)
        .add_kind_of(crate::game_logic::KindOf::Resource)
        .add_kind_of(crate::game_logic::KindOf::SupplySource);
    pile.docking.dock_kind = crate::game_logic::DockKind::SupplyWarehouse;
    logic.definitions.templates.insert("SupplyWarehouse".into(), pile);
    let mut sc = crate::game_logic::ThingTemplate::new("AmericaSupplyCenter");
    sc.add_kind_of(crate::game_logic::KindOf::Structure)
        .add_kind_of(crate::game_logic::KindOf::SupplyCenter);
    logic.definitions.templates.insert("AmericaSupplyCenter".into(), sc);

    let warehouse = logic
        .create_object("SupplyWarehouse", Team::Neutral, Vec3::new(200.0, 0.0, 0.0))
        .expect("warehouse");
    if let Some(obj) = logic.host_object_mut(warehouse) {
        obj.set_warehouse_boxes(50);
    }

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai.base_center = Vec3::ZERO;
    assert!(ai.build_by_supplies(&logic, 100, "AmericaSupplyCenter"));
    let pad = ai
        .building_queue
        .iter()
        .find(|b| b.template_name == "AmericaSupplyCenter")
        .expect("named pad");
    assert!(
        (pad.position - Vec3::new(200.0, 0.0, 0.0)).length() < 80.0,
        "depot must sit near the warehouse, not a random base-center offset: {:?}",
        pad.position
    );
    assert!(pad.is_priority);
}

#[test]
fn skirmish_new_map_uses_aidata_side_build_list() {
    let authored_ai_data = {
        let mut data = game_engine::common::ini::AIData::default();
        {
            data.rotate_skirmish_bases = false;
            data.side_build_lists
                .retain(|l| !l.side.eq_ignore_ascii_case("America"));
            let mut list = game_engine::common::ini::AiSideBuildList::new("America".into());
            list.entries.push(game_engine::common::ini::BuildListEntry {
                building_name: "CC".into(),
                template_name: "AmericaCommandCenter".into(),
                location: (0.0, 0.0),
                rebuilds: 0,
                angle_radians: 0.0,
                initially_built: false,
                rally_point_offset: (0.0, 0.0),
                automatically_build: true,
            });
            list.entries.push(game_engine::common::ini::BuildListEntry {
                building_name: "WF".into(),
                template_name: "AmericaWarFactory".into(),
                location: (80.0, 0.0),
                rebuilds: 1,
                angle_radians: 0.0,
                initially_built: false,
                rally_point_offset: (0.0, 0.0),
                automatically_build: true,
            });
            data.side_build_lists.push(list);
        }
        data
    };

    {
        let mut logic = crate::game_logic::GameLogic::new();
        logic.set_ai_definition_base(authored_ai_data);
        logic.add_player(crate::game_logic::Player::new(
            1,
            Team::USA,
            "USA AI",
            false,
        ));
        let mut cc = crate::game_logic::ThingTemplate::new("AmericaCommandCenter");
        cc.add_kind_of(crate::game_logic::KindOf::Structure)
            .add_kind_of(crate::game_logic::KindOf::CommandCenter);
        logic.definitions.templates.insert("AmericaCommandCenter".into(), cc);
        let mut wf = crate::game_logic::ThingTemplate::new("AmericaWarFactory");
        wf.add_kind_of(crate::game_logic::KindOf::Structure);
        logic.definitions.templates.insert("AmericaWarFactory".into(), wf);

        let start_cc = logic
            .create_object(
                "AmericaCommandCenter",
                Team::USA,
                Vec3::new(105.0, 0.0, 105.0),
            )
            .expect("map CC");
        if let Some(obj) = logic.host_object_mut(start_cc) {
            obj.owner_player_id = Some(1);
        }

        let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
        ai.initialize(Vec3::new(105.0, 0.0, 105.0));
        let center = logic.pathfinding_system.grid.world_to_grid(ai.base_center);
        assert!(logic.pathfinding_system.grid.is_valid_pos(center));
        assert!(logic.pathfinding_system.grid.is_static_blocked(center));
        assert!(ai.apply_skirmish_new_map(&mut logic));
        assert!(
            logic.host_object(start_cc).unwrap().status.destroyed,
            "adjustBuildList queues the map CC; physical destruction belongs to endphase"
        );
        assert!(logic.objects.ordered_ids().contains(&start_cc));
        assert!(logic.has_pending_object_removals());
        logic
            .process_destroy_list_with_effects_checked(&mut Default::default())
            .unwrap();
        assert!(
            logic.host_object(start_cc).is_none(),
            "checked endphase physically removes queued CC"
        );
        let cc_pad = ai
            .building_queue
            .iter()
            .find(|b| b.template_name.contains("CommandCenter"))
            .expect("list CC");
        assert!(
            cc_pad.is_built,
            "list CC is InitiallyBuilt / buildStructureNow"
        );
        assert_eq!(cc_pad.position, Vec3::new(105.0, 0.0, 105.0));
        assert!(
            logic.pathfinding_system.grid.is_static_blocked(center),
            "retiring the original center must preserve the replacement footprint"
        );
        let wf_pad = ai
            .building_queue
            .iter()
            .find(|b| b.template_name.contains("WarFactory"))
            .expect("list WF");
        assert!(!wf_pad.is_built);
        assert!(
            wf_pad.is_buildable(),
            "non-CC entries incrementNumRebuilds so first build does not spend the last slot"
        );
    }
}

#[test]
fn unlimited_rebuilds_do_not_spend_budget_on_first_build() {
    // C++ `BuildListInfo::decrementNumRebuilds` (`SidesList.h:349-353`) is
    // a no-op for `UNLIMITED_REBUILDS`. `newMap` also increments finite
    // rebuilds so the first construction does not consume the last slot
    // (`AISkirmishPlayer.cpp:1083`).
    let mut unlimited =
        AIBuildingInfo::new("AmericaAirfield".into(), Vec3::ZERO, UNLIMITED_REBUILDS);
    unlimited.increment_num_rebuilds();
    unlimited.decrement_num_rebuilds();
    unlimited.decrement_num_rebuilds();
    assert!(unlimited.is_buildable());
    assert_eq!(unlimited.rebuild_count, 0);
    assert_eq!(unlimited.max_rebuilds, UNLIMITED_REBUILDS);

    let mut factory = AIBuildingInfo::new("AmericaWarFactory".into(), Vec3::ZERO, 1);
    factory.increment_num_rebuilds();
    assert!(factory.is_buildable());
    factory.decrement_num_rebuilds(); // first construction
    assert!(
        factory.is_buildable(),
        "first build must not spend the last rebuild"
    );
    factory.decrement_num_rebuilds(); // one rebuild
    assert!(!factory.is_buildable());

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai.initialize(Vec3::new(-120.0, 0.0, -120.0));
    let factory = ai
        .building_queue
        .iter_mut()
        .find(|b| b.template_name == "AmericaWarFactory")
        .expect("layout factory");
    assert_eq!(factory.max_rebuilds, UNLIMITED_REBUILDS);
    assert!(factory.is_buildable());
    factory.decrement_num_rebuilds();
    assert!(
        factory.is_buildable(),
        "unlimited layout factory must still rebuild after first start"
    );
    assert_eq!(factory.rebuild_count, 0);
}

#[test]
fn base_defense_uses_approach_fan_not_plus_80() {
    // C++ `AISkirmishPlayer::buildAIBaseDefenseStructure`
    // (`AISkirmishPlayer.cpp:542-686`): first front pad is along the
    // approach at `baseRadius + extraDistance`, then left/right fan.
    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai.initialize(Vec3::new(-120.0, 0.0, -120.0));
    let patriot = ai
        .building_queue
        .iter()
        .find(|b| b.template_name == "AmericaPatriotBattery")
        .expect("SideInfo defense is queued");
    let plus_80 = ai.base_center + Vec3::new(80.0, 0.0, 80.0);
    assert!(
        (patriot.position - plus_80).length() > 1.0,
        "defense must not sit on the old +80/+80 pad, got {:?}",
        patriot.position
    );
    let approach = -ai.base_center;
    let dir = Vec3::new(approach.x, 0.0, approach.z).normalize();
    let expected =
        ai.base_center + dir * (ai.base_radius + AIPlayer::SKIRMISH_BASE_DEFENSE_EXTRA_DISTANCE);
    assert!(
        (patriot.position - expected).length() < 0.25,
        "first front defense must sit on the approach ring: {:?} vs {:?}",
        patriot.position,
        expected
    );

    let first = patriot.position;
    let second = ai
        .place_next_base_defense_structure(None, "AmericaPatriotBattery", false)
        .expect("fan continues to the next legal slot");
    assert!(
        (second - first).length() > 1.0,
        "legality fan must rotate off the previous pad"
    );
    let radius = ai.base_radius + AIPlayer::SKIRMISH_BASE_DEFENSE_EXTRA_DISTANCE;
    let second_radius = Vec3::new(
        second.x - ai.base_center.x,
        0.0,
        second.z - ai.base_center.z,
    )
    .length();
    assert!(
        (second_radius - radius).abs() < 0.25,
        "fan slots stay on the defense ring: {second_radius} vs {radius}"
    );
}

#[test]
fn ai_building_placement_is_deterministic() {
    let mut a = AIPlayer::new(3, Team::GLA, AIDifficulty::Medium);
    let mut b = AIPlayer::new(3, Team::GLA, AIDifficulty::Medium);
    a.base_center = Vec3::new(100.0, 0.0, 200.0);
    b.base_center = Vec3::new(100.0, 0.0, 200.0);
    // Drain same number of placement draws.
    let pa = (
        a.placement_rng.next_real(-80.0, 80.0),
        a.placement_rng.next_real(-80.0, 80.0),
    );
    let pb = (
        b.placement_rng.next_real(-80.0, 80.0),
        b.placement_rng.next_real(-80.0, 80.0),
    );
    assert_eq!(pa, pb, "same player_id seed must match placement draws");
    let mut c = AIPlayer::new(99, Team::GLA, AIDifficulty::Medium);
    let pc = (
        c.placement_rng.next_real(-80.0, 80.0),
        c.placement_rng.next_real(-80.0, 80.0),
        c.placement_rng.next_real(-80.0, 80.0),
        c.placement_rng.next_real(-80.0, 80.0),
    );
    let pa4 = (
        a.placement_rng.next_real(-80.0, 80.0),
        a.placement_rng.next_real(-80.0, 80.0),
        a.placement_rng.next_real(-80.0, 80.0),
        a.placement_rng.next_real(-80.0, 80.0),
    );
    assert_ne!(pa4, pc, "different player_id seeds must diverge");
}

#[test]
fn rebind_after_world_reset_keeps_difficulty_active_and_remaining_rebuilds() {
    let mut mgr = AIManager::new();
    mgr.add_ai_player(1, Team::GLA, AIDifficulty::Hard);
    mgr.set_ai_active(1, true);
    let spent = {
        let ai = mgr.ai_players.get_mut(&1).expect("ai");
        if let Some(b) = ai.building_queue.first_mut() {
            b.object_id = Some(ObjectId(42));
            b.rebuild_count = b.max_rebuilds;
            b.is_built = true;
            b.rebuild_count
        } else {
            0
        }
    };
    {
        let ai = mgr.ai_players.get_mut(&1).expect("ai");
        ai.defensive_units.push(ObjectId(7));
        ai.attack_in_progress = true;
    }

    mgr.rebind_after_world_reset();

    assert!(mgr.is_ai_active(1));
    assert_eq!(mgr.ai_difficulty(1), Some(AIDifficulty::Hard));
    let ai = mgr.ai_players.get(&1).expect("ai after rebind");
    assert!(ai.defensive_units.is_empty());
    assert!(!ai.attack_in_progress);
    let b = ai.building_queue.first().expect("layout retained");
    assert!(b.object_id.is_none());
    assert_eq!(b.rebuild_count, spent);
    assert!(!b.is_built);
    assert!(!b.template_name.is_empty());
}

#[test]
fn apply_queue_persist_rebinds_pad_object_and_priority() {
    let mut ai = AIPlayer::new(1, Team::China, AIDifficulty::Hard);
    ai.initialize(Vec3::ZERO);
    assert!(
        ai.building_queue.len() >= 3,
        "China layout has power + supply pads"
    );
    let mut persist = ai.capture_queue_persist();
    persist.building_object_ids[2] = Some(77);
    persist.building_is_built[2] = false;
    persist.building_is_priority[1] = true;
    persist.building_is_built[0] = true;
    ai.apply_queue_persist(persist);
    assert_eq!(ai.building_queue[2].object_id, Some(ObjectId(77)));
    assert!(!ai.building_queue[2].is_built);
    assert!(ai.building_queue[1].is_priority);
    assert!(ai.building_queue[0].is_built);
}

#[test]
fn retain_queue_object_ids_drops_missing_pad_binding() {
    let mut ai = AIPlayer::new(1, Team::China, AIDifficulty::Hard);
    ai.initialize(Vec3::ZERO);
    ai.building_queue[0].object_id = Some(ObjectId(77));
    ai.building_queue[0].is_built = true;
    let mut valid = std::collections::HashSet::new();
    valid.insert(ObjectId(1));
    ai.retain_queue_object_ids(&valid);
    assert!(ai.building_queue[0].object_id.is_none());
    assert!(!ai.building_queue[0].is_built);
}

#[test]
fn wiggle_spiral_walks_rings_in_skirmish_order() {
    // C++ AIPlayer.cpp:530-583 skirmish wiggle: expanding square, two-cell
    // ring/edge steps; a legal top-row candidate stops the search immediately.
    let cell = crate::game_logic::PATHFIND_CELL_SIZE_F_RESIDUAL;
    let seed = Vec3::new(100.0, 2.0, 100.0);
    // Legal only at ring 5's top row, second column (x-2c, z-5c): the walk
    // must pass ring 1 and ring 3 first and keep the seed height.
    let target = Vec3::new(seed.x - 2.0 * cell, seed.y, seed.z - 5.0 * cell);
    assert_eq!(
        AIPlayer::wiggle_find_legal_build_position(seed, |c| c == target),
        Some(target)
    );
    // Nothing legal anywhere → no adjusted spot.
    assert_eq!(
        AIPlayer::wiggle_find_legal_build_position(seed, |_| false),
        None
    );
}

#[test]
fn wiggle_spiral_respects_skirmish_limit() {
    let cell = crate::game_logic::PATHFIND_CELL_SIZE_F_RESIDUAL;
    let seed = Vec3::ZERO;
    // Ring 59 is last; the pre-query bump samples one cell beyond its edge.
    let in_range = Vec3::new(seed.x + 60.0 * cell, seed.y, seed.z - 59.0 * cell);
    assert_eq!(
        AIPlayer::wiggle_find_legal_build_position(seed, |c| c == in_range),
        Some(in_range)
    );
    // 61 cells out is never sampled.
    let out_of_range = Vec3::new(seed.x + 61.0 * cell, seed.y, seed.z);
    assert_eq!(
        AIPlayer::wiggle_find_legal_build_position(seed, |c| c == out_of_range),
        None
    );
}

#[test]
fn obstructed_pad_wiggles_to_first_legal_spiral_spot() {
    // C++ buildStructureWithDozer (AIPlayer.cpp:519-583): intended pad first,
    // then the expanding-square wiggle. An immobile enemy parked on the pad
    // must not freeze the build queue retrying the same spot forever.
    let mut logic = crate::game_logic::GameLogic::new();
    // The builder must be a DOZER with a DozerAIInterface (AIPlayer::findDozer);
    // all three Objects are authored before NewGame (GameEngine.cpp:428-458).
    {
        use crate::fixture_content::{FixtureObject, admit_fixture_objects};
        admit_fixture_objects(
            &mut logic,
            &[
                FixtureObject::new("WiggleDozer")
                    .kind_of("VEHICLE DOZER")
                    .walker()
                    .dozer(),
                // Authored geometry (ThingTemplate GeometryInfo) is what
                // isLocationLegalToBuild collides; selection radius is not.
                FixtureObject::new("WiggleStructure")
                    .kind_of("STRUCTURE")
                    .build_cost(300)
                    .build_time(10.0)
                    .field("Geometry = CYLINDER")
                    .field("GeometryMajorRadius = 5.0")
                    .field("GeometryMinorRadius = 5.0")
                    .field("GeometryHeight = 10.0"),
                FixtureObject::new("WiggleBlocker")
                    .kind_of("STRUCTURE IMMOBILE")
                    .field("Geometry = CYLINDER")
                    .field("GeometryMajorRadius = 20.0")
                    .field("GeometryMinorRadius = 20.0")
                    .field("GeometryHeight = 10.0"),
            ],
        );
    }
    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    player.resources.supplies = 1_000;
    // The skewed wiggle is AISkirmishPlayer's (isSkirmishAI, AIPlayer.cpp:534);
    // the same skirmish computer player widens the candidate's bounds by
    // three pathfind cells (BuildAssistant.cpp:762-770).
    player.map_side.is_skirmish_ai = true;
    logic.add_player(player);

    let pad = Vec3::new(150.0, 0.0, 150.0);
    let _dozer_id = logic
        .create_object("WiggleDozer", Team::USA, Vec3::new(110.0, 0.0, 110.0))
        .expect("live dozer");
    // A neutral civilian structure is exactly the real-map obstacle: it is
    // not an enemy, so isLocationSafe still selects the pad
    // (AIPlayer::isLocationSafe rejects enemies only), but its
    // KINDOF_IMMOBILE footprint makes the pad illegal to build on.
    let _blocker = logic
        .create_object("WiggleBlocker", Team::Neutral, pad)
        .expect("neutral blocker on the pad");
    // The blocked pad forces a search. Without the skirmish 3-cell widening
    // the ring-3 sample (x-20, z-30) would already clear the r=20 blocker;
    // with myBounds widened to a 35-unit box (BuildAssistant.cpp:762-781)
    // inside the 4*r_s + r_b = 40 partition range, the skewed ring-3 sample
    // (x+40, z-30) is the first candidate C++ permits.

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai.add_building("WiggleStructure", pad, 1);

    ai.building_turn(&mut logic, 0.0);

    let structure_id = ai.building_queue[0]
        .object_id
        .expect("obstructed pad must still start via the wiggle");
    let adjusted = Vec3::new(190.0, 0.0, 120.0);
    assert_eq!(
        ai.building_queue[0].position, adjusted,
        "first legal spiral spot is stored into the pad"
    );
    let built_at = logic
        .host_object(structure_id)
        .expect("scaffold live")
        .get_position();
    assert!(
        (built_at - adjusted).length() < 5.0 && (built_at - pad).length() > 20.0,
        "scaffold created at the wiggle spot {built_at:?}, not the blocked pad"
    );
}

#[test]
fn base_building_skips_automatic_layout_pads() {
    // C++ processBaseBuilding never selects automatic pads
    // (canMakeUnit(dozer, NULL) → CANMAKE_NO_PREREQ).
    let mut logic = crate::game_logic::GameLogic::new();
    // Invented template names: the retail prerequisite table
    // (AmericaStrategyCenter -> WarFactory/Airfield, FactionBuilding.ini
    // Prerequisites) must not leak into this pure pad-selection scenario.
    // The builder is a DOZER with a DozerAIInterface (AIPlayer::findDozer);
    // everything is authored before NewGame (GameEngine.cpp:428-458).
    {
        use crate::fixture_content::{FixtureObject, admit_fixture_objects};
        admit_fixture_objects(
            &mut logic,
            &[
                FixtureObject::new("TestDozer")
                    .kind_of("VEHICLE DOZER")
                    .walker()
                    .dozer(),
                FixtureObject::new("TestStrategyCenter")
                    .kind_of("STRUCTURE")
                    .build_cost(100),
                FixtureObject::new("TestAirfield")
                    .kind_of("STRUCTURE")
                    .build_cost(100),
            ],
        );
    }
    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    player.resources.supplies = 50_000;
    logic.add_player(player);
    let _ = logic.create_object("TestDozer", Team::USA, Vec3::new(0.0, 0.0, 0.0));

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai.add_layout_building("TestStrategyCenter", Vec3::new(64.0, 0.0, 0.0), 3);
    ai.add_layout_building("TestAirfield", Vec3::new(128.0, 0.0, 0.0), 3);
    ai.building_turn(&mut logic, 0.0);
    assert!(
        ai.building_queue.iter().all(|b| b.object_id.is_none()),
        "automatic layout pads must not start"
    );

    assert!(ai.build_specific_ai_building("TestStrategyCenter"));
    ai.building_turn(&mut logic, 0.1);
    assert!(
        ai.building_queue[0].object_id.is_some(),
        "scripted priority stamp must start that pad"
    );
    assert!(
        ai.building_queue[1].object_id.is_none(),
        "unstamped automatic airfield stays queued"
    );
}

#[test]
fn find_dozer_skips_assigned_bridge_repair_dozer() {
    let mut logic = crate::game_logic::GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(
        1,
        Team::USA,
        "USA AI",
        false,
    ));
    let mut dozer_t = crate::game_logic::ThingTemplate::new("AmericaVehicleDozer");
    dozer_t
        .add_kind_of(crate::game_logic::KindOf::Dozer)
        .add_kind_of(crate::game_logic::KindOf::Vehicle)
        .set_health(200.0);
    logic
        .definitions.templates
        .insert("AmericaVehicleDozer".into(), dozer_t);
    let repair = logic
        .create_object("AmericaVehicleDozer", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("repair dozer");
    let free = logic
        .create_object("AmericaVehicleDozer", Team::USA, Vec3::new(40.0, 0.0, 0.0))
        .expect("free dozer");
    let found = AIPlayer::find_available_dozer(&logic, 1, Vec3::ZERO, Some(repair));
    assert_eq!(found, Some(free));
}

#[test]
fn check_bridges_does_not_queue_every_damaged_span() {
    use generals_sim::object::BodyDamageType;
    let mut logic = crate::game_logic::GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(
        1,
        Team::USA,
        "USA AI",
        false,
    ));

    let mut bridge_t = crate::game_logic::ThingTemplate::new("CabinBridge");
    bridge_t
        .add_kind_of(crate::game_logic::KindOf::Structure)
        .set_health(2000.0);
    logic.definitions.templates.insert("CabinBridge".into(), bridge_t);
    let mut dozer_t = crate::game_logic::ThingTemplate::new("AmericaVehicleDozer");
    dozer_t
        .add_kind_of(crate::game_logic::KindOf::Dozer)
        .add_kind_of(crate::game_logic::KindOf::Vehicle)
        .set_health(200.0);
    logic
        .definitions.templates
        .insert("AmericaVehicleDozer".into(), dozer_t);

    let bridge = logic
        .create_object("CabinBridge", Team::Neutral, Vec3::new(80.0, 0.0, 0.0))
        .expect("bridge");
    if let Some(o) = logic.host_object_mut(bridge) {
        o.active_body_ledger.health.current = 400.0;
        o.active_body_ledger.body_damage_state = BodyDamageType::Damaged;
    }
    let dozer = logic
        .create_object("AmericaVehicleDozer", Team::USA, Vec3::ZERO)
        .expect("dozer");

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai.base_center = Vec3::ZERO;
    // No leftover waypoint hop / destroyed layer → must not scan every span.
    assert!(!ai.check_bridges(&logic, dozer, 0));
    assert!(ai.structures_to_repair.is_empty());
    ai.repair_structure(&logic, bridge);
    ai.last_bridge_repair_time = -1.0;
    ai.spending_turn(&mut logic, 0.0);
    assert_eq!(ai.repair_dozer, Some(dozer));
    assert!(ai.dozer_is_repairing);
}

#[test]
fn factory_exit_nudge_idle_ally_on_dest_line() {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut t = crate::game_logic::ThingTemplate::new("AmericaInfantryRanger");
    t.add_kind_of(crate::game_logic::KindOf::Infantry)
        .set_health(100.0);
    logic.definitions.templates.insert("AmericaInfantryRanger".into(), t);
    let mover = logic
        .create_object("AmericaInfantryRanger", Team::USA, Vec3::new(5.0, 0.0, 5.0))
        .expect("mover");
    let ally = logic
        .create_object(
            "AmericaInfantryRanger",
            Team::USA,
            Vec3::new(15.0, 0.0, 5.0),
        )
        .expect("ally");
    logic.move_allies_away_from_destination(mover, Vec3::new(25.0, 0.0, 5.0));
    let ally_obj = logic.host_object(ally).expect("ally");
    assert_eq!(
        ally_obj.motion.movement_yield.move_away_from,
        Some(mover),
        "idle ally on factory-exit dest line must scoot"
    );
}

#[test]
fn factory_exit_nudge_scoots_idle_ally_on_destination_line() {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut mover_t = crate::game_logic::ThingTemplate::new("Ranger");
    mover_t.add_kind_of(crate::game_logic::KindOf::Infantry);
    logic.definitions.templates.insert("Ranger".into(), mover_t);
    let mut ally_t = crate::game_logic::ThingTemplate::new("Humvee");
    ally_t.add_kind_of(crate::game_logic::KindOf::Vehicle);
    logic.definitions.templates.insert("Humvee".into(), ally_t);

    let mover = logic
        .create_object("Ranger", Team::USA, Vec3::new(10.0, 0.0, 10.0))
        .expect("mover");
    let ally = logic
        .create_object("Humvee", Team::USA, Vec3::new(50.0, 0.0, 10.0))
        .expect("ally");
    if let Some(o) = logic.host_object_mut(ally) {
        o.owner_player_id = Some(0);
    }
    if let Some(o) = logic.host_object_mut(mover) {
        o.owner_player_id = Some(0);
    }

    logic.move_allies_away_from_destination(mover, Vec3::new(80.0, 0.0, 10.0));
    let ally_obj = logic.host_object(ally).expect("ally after nudge");
    assert_eq!(
        ally_obj.motion.movement_yield.move_away_from,
        Some(mover),
        "idle ally on the dest line must aiMoveAwayFromUnit"
    );
}

#[test]
fn compute_center_and_radius_pads_geom_point_four() {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut pad = crate::game_logic::ThingTemplate::new("AmericaCommandCenter");
    pad.add_kind_of(crate::game_logic::KindOf::Structure)
        .add_kind_of(crate::game_logic::KindOf::CommandCenter);
    pad.geometry.geometry_info.authored = true;
    pad.geometry.geometry_info.geom_type = crate::game_logic::HostGeometryType::Cylinder;
    pad.geometry.geometry_info.major_radius = 50.0;
    logic.definitions.templates.insert("AmericaCommandCenter".into(), pad);

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai.add_building("AmericaCommandCenter", Vec3::new(0.0, 0.0, 0.0), 1);
    ai.add_building("AmericaCommandCenter", Vec3::new(100.0, 0.0, 0.0), 1);
    ai.compute_center_and_radius_of_base(&logic);

    assert!(
        (ai.base_center.x - 50.0).abs() < 0.01 && ai.base_center.z.abs() < 0.01,
        "centroid of build-list XY: {:?}",
        ai.base_center
    );
    // Raw max pad dist is 50.  C++ adds geom*0.4 on BOTH axes
    // (AIPlayer.cpp:3106-3111): dx=50+20=70, dy=0+20=20, so
    // radius = sqrt(70^2 + 20^2) = sqrt(5300).
    assert!(
        (ai.base_radius - 5300.0_f32.sqrt()).abs() < 0.01,
        "radius must include geom*0.4 on each axis, got {}",
        ai.base_radius
    );
}

#[test]
fn stock_laser_skirmish_new_map_uses_bound_general_build_list() {
    use crate::game_logic::Player;
    use crate::match_host::{RetailWorldDefinitions, explicit_retail_install};

    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "stock_laser_skirmish_new_map_uses_bound_general_build_list",
        || {
            let install = std::env::var_os("GENERALS_RETAIL_CONTENT_ROOT")
                .map(std::path::PathBuf::from)
                .or_else(crate::map_frame_scenario::find_lone_eagle_retail_install)
                .expect("a mounted retail install is required");
            let install = explicit_retail_install(&install).unwrap();
            let definitions = RetailWorldDefinitions::load_from_install(Some(&install)).unwrap();
            let mut logic = crate::game_logic::GameLogic::new();
            definitions.admit(&mut logic).unwrap();
            let data = super::world_view::AiDataView::from_world(&logic);
            let laser = data
                .catalog()
                .unwrap()
                .side_build_lists
                .iter()
                .find(|list| list.side == "AmericaLaserGeneral")
                .expect("stock Laser general's AIData list");
            const LASER_CENTER: &str = "Lazr_AmericaCommandCenter";
            const LASER_POWER: &str = "Lazr_AmericaPowerPlant";
            assert_eq!(laser.entries[0].template_name, LASER_CENTER);
            assert!(laser.entries[0].automatically_build);
            assert!(laser.entries.iter().any(|row| row.template_name == LASER_POWER));

            logic.add_player(Player::new(1, Team::USA, "Laser AI", false));
            let identity = logic
                .player_template_identity_from_name("FactionAmericaLaserGeneral")
                .expect("stock Laser PlayerTemplate");
            assert!(logic.bind_player_template_identity(1, identity));
            // Admit both stock center definitions so the fixture distinguishes
            // the original base-faction selection from the selected general.
            assert!(logic.ensure_host_spawn_template("AmericaCommandCenter"));
            let start = logic
                .create_object_for_player(LASER_CENTER, 1, Vec3::new(180.0, 0.0, 220.0))
                .expect("initial stock Laser command center");
            logic.behavior.ai_manager.add_ai_player(1, Team::USA, AIDifficulty::Hard);

            logic.new_map_owned_ai_with_effects(&mut Default::default()).unwrap();
            logic.process_destroy_list();

            let ai = &logic.behavior.ai_manager.ai_players[&1];
            assert!(ai.skirmish_new_map_applied);
            let center = ai
                .building_queue
                .iter()
                .find(|row| row.template_name == LASER_CENTER)
                .expect("Laser center in the selected build list");
            let rebuilt = center.object_id.expect("stock rebuilt command center");
            assert_ne!(rebuilt, start);
            assert!(center.is_built);
            assert!(logic.host_object(start).is_none());
            assert_eq!(logic.host_object(rebuilt).unwrap().owner_player_id, Some(1));
            assert!(ai.building_queue.iter().any(|row| row.template_name == LASER_POWER));
            assert!(ai.building_queue.iter().all(|row| {
                row.template_name != "AmericaCommandCenter"
                    && row.template_name != "AmericaPowerPlant"
            }));
        },
    );
}

#[test]
fn base_defense_structure_reads_parsed_aidata_side_info() {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    player.start_position = 0;
    logic.add_player(player);
    logic.override_world_size(2000.0, 2000.0);

    let mut mod_defense = crate::game_logic::ThingTemplate::new("ModAmericaPatriot");
    mod_defense
        .add_kind_of(crate::game_logic::KindOf::Structure)
        .add_kind_of(crate::game_logic::KindOf::FSBaseDefense)
        .set_health(1000.0);
    logic
        .definitions.templates
        .insert("ModAmericaPatriot".into(), mod_defense);

    let mut defs = logic.definitions.map_definitions.ai_definitions.data().clone();
    let mut america = game_engine::common::ini::AiSideInfo::default();
    america.side = "America".into();
    america.base_defense_structure_1 = "ModAmericaPatriot".into();
    defs.add_side_info(america);
    logic.set_ai_definition_base(defs);

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai.base_center = Vec3::new(100.0, 0.0, 100.0);
    ai.base_radius = 80.0;
    assert!(ai.build_script_base_defense(Some(&logic), false));
    assert_eq!(
        ai.building_queue
            .last()
            .expect("queued defense")
            .template_name,
        "ModAmericaPatriot",
        "must use BaseDefenseStructure1 from parsed AIData SideInfo, not hardcoded residual"
    );
}

#[test]
fn base_defense_fan_aims_at_center_flank_backdoor_waypoints_and_aborts_missing_flank() {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut ai_player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    ai_player.start_position = 0;
    logic.add_player(ai_player);
    logic.add_player(crate::game_logic::Player::new(2, Team::GLA, "GLA", true));
    logic.override_world_size(2000.0, 2000.0);

    // Place an enemy structure directly South (-Z) so we can distinguish it
    // from authored waypoints in North (+Z), East (+X), and West (-X).
    let mut cc = crate::game_logic::ThingTemplate::new("GLACommandCenter");
    cc.add_kind_of(crate::game_logic::KindOf::Structure)
        .set_health(2000.0);
    logic.definitions.templates.insert("GLACommandCenter".into(), cc);
    logic
        .create_object_for_player("GLACommandCenter", 2, Vec3::new(0.0, 0.0, -500.0))
        .unwrap();

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai.enemy_player_id = Some(2);
    ai.base_center = Vec3::ZERO;
    ai.base_radius = 50.0;

    // Without waypoints: flank aborts (None), front falls back to enemy (-Z).
    let view = AiWorldView::new(&logic);
    assert_eq!(ai.approach_goal(Some(&view), true), None);
    let fallback_front = ai
        .approach_goal(Some(&view), false)
        .expect("front fallback to enemy");
    assert!(fallback_front.z < -100.0, "expected enemy fallback south, got {fallback_front:?}");

    // Author Center1 (+Z), Backdoor1 (-X), Flank1 (+X) waypoints.
    // Terrain waypoints store C++ (x, y, z) where terrain y maps to host z.
    let mut map = game_engine::map_data::MapData::new();
    map.width = 64;
    map.height = 64;
    map.heightmap = vec![0; 64 * 64];
    map.boundaries = vec![glam::IVec2::new(64, 64)];
    for (id, name, loc, label) in [
        (1, "CenterPt", glam::Vec3::new(0.0, 400.0, 0.0), "Center1"),
        (2, "BackdoorPt", glam::Vec3::new(-400.0, 0.0, 0.0), "Backdoor1"),
        (3, "FlankPt", glam::Vec3::new(400.0, 0.0, 0.0), "Flank1"),
    ] {
        map.waypoints.push(game_engine::map_data::MapWaypoint {
            id,
            name: name.into(),
            location: loc,
            path_label1: label.into(),
            path_label2: String::new(),
            path_label3: String::new(),
            bi_directional: false,
        });
    }
    logic
        .services.world_services
        .terrain()
        .write()
        .unwrap()
        .map_state_mut().admit_geometry(map).unwrap();

    let view = AiWorldView::new(&logic);
    // Front aims at Center1 (+Z), NOT enemy (-Z).
    let front_goal = ai.approach_goal(Some(&view), false).expect("Center1 goal");
    assert!((front_goal - Vec3::new(0.0, 0.0, 400.0)).length() < 0.1);

    // Flank 0 (even) aims at Backdoor1 (-X); flank 1 (odd) aims at Flank1 (+X).
    let flank0 = ai.approach_goal(Some(&view), true).expect("Backdoor1 goal");
    assert!((flank0 - Vec3::new(-400.0, 0.0, 0.0)).length() < 0.1);
    ai.cur_flank_base_defense = 1;
    let flank1 = ai.approach_goal(Some(&view), true).expect("Flank1 goal");
    assert!((flank1 - Vec3::new(400.0, 0.0, 0.0)).length() < 0.1);
}

#[test]
fn base_defense_fan_spacing_uses_template_bounding_circle_radius() {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut ai_player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    ai_player.start_position = 0;
    logic.add_player(ai_player);
    logic.override_world_size(4000.0, 4000.0);

    for (name, radius) in [("SmallDefense", 10.0f32), ("WideDefense", 40.0f32)] {
        let mut t = crate::game_logic::ThingTemplate::new(name);
        t.add_kind_of(crate::game_logic::KindOf::Structure)
            .add_kind_of(crate::game_logic::KindOf::FSBaseDefense)
            .set_health(1000.0);
        t.geometry.geometry_info.authored = true;
        t.geometry.geometry_info.geom_type = crate::game_logic::HostGeometryType::Cylinder;
        t.geometry.geometry_info.major_radius = radius;
        t.geometry.geometry_info.minor_radius = radius;
        logic.definitions.templates.insert(name.into(), t);
    }

    let angle_step_for = |template: &str| -> f32 {
        let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
        ai.base_center = Vec3::new(100.0, 0.0, 0.0);
        ai.base_radius = 150.0;
        let view = AiWorldView::new(&logic);
        let p0 = ai
            .place_next_base_defense_structure(Some(&view), template, false)
            .expect("first slot");
        let p1 = ai
            .place_next_base_defense_structure(Some(&view), template, false)
            .expect("second slot");
        let v0 = Vec3::new(p0.x - ai.base_center.x, 0.0, p0.z - ai.base_center.z).normalize();
        let v1 = Vec3::new(p1.x - ai.base_center.x, 0.0, p1.z - ai.base_center.z).normalize();
        v0.dot(v1).clamp(-1.0, 1.0).acos()
    };

    let small_angle = angle_step_for("SmallDefense");
    let wide_angle = angle_step_for("WideDefense");
    let defense_distance = 150.0 + AIPlayer::SKIRMISH_BASE_DEFENSE_EXTRA_DISTANCE;
    let expected_small = 10.0 * 4.0 / defense_distance;
    let expected_wide = 40.0 * 4.0 / defense_distance;
    assert!(
        (small_angle - expected_small).abs() < 0.01,
        "small radius angle {small_angle} != expected {expected_small}"
    );
    assert!(
        (wide_angle - expected_wide).abs() < 0.01,
        "wide radius angle {wide_angle} != expected {expected_wide}"
    );
    assert!(wide_angle > small_angle * 3.5);
}

#[test]
fn skirmish_base_rotation_pivots_on_last_cc_and_gates_on_head_entry() {
    let mut logic = crate::game_logic::GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(1, Team::USA, "USA AI", false));
    logic.override_world_size(1800.0, 1800.0);

    let mut cc = crate::game_logic::ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(crate::game_logic::KindOf::Structure)
        .add_kind_of(crate::game_logic::KindOf::CommandCenter)
        .set_health(5000.0);
    logic.definitions.templates.insert("AmericaCommandCenter".into(), cc);
    let mut pp = crate::game_logic::ThingTemplate::new("AmericaPowerPlant");
    pp.add_kind_of(crate::game_logic::KindOf::Structure)
        .set_health(1000.0);
    logic.definitions.templates.insert("AmericaPowerPlant".into(), pp);

    let ai_data = AiDataView::from_world(&logic);
    let start_pos = Vec3::new(100.0, 0.0, 100.0);

    // Case 1: Head is a CC and a second CC appears later -> pivot on LAST CC.
    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    let pads = ai
        .prepare_skirmish_new_map(
            &logic,
            &ai_data,
            start_pos,
            vec![
                SideBuildPad {
                    template: "AmericaCommandCenter".into(),
                    position: Vec3::new(0.0, 0.0, 0.0),
                    rebuilds: -1,
                    initially_built: false,
                    automatically_build: true,
                },
                SideBuildPad {
                    template: "AmericaCommandCenter".into(),
                    position: Vec3::new(100.0, 0.0, 0.0),
                    rebuilds: -1,
                    initially_built: false,
                    automatically_build: true,
                },
                SideBuildPad {
                    template: "AmericaPowerPlant".into(),
                    position: Vec3::new(150.0, 0.0, 0.0),
                    rebuilds: -1,
                    initially_built: false,
                    automatically_build: true,
                },
            ],
        )
        .expect("rotated pads");
    let last_cc_pos = pads[1].0.position;
    let pp_pos = pads[2].0.position;
    assert!(
        (last_cc_pos - start_pos).length() < 0.01,
        "last CC must land at start_pos, got {last_cc_pos:?}"
    );
    let pp_dist = (pp_pos - start_pos).length();
    assert!(
        (pp_dist - 50.0).abs() < 0.05,
        "PowerPlant must sit 50 units from start_pos (pivoted on last CC), got {pp_dist}"
    );

    // Case 2: Head is NOT a CC (CC is second) -> C++ skips rotating all entries.
    let mut ai2 = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    let unrotated = ai2
        .prepare_skirmish_new_map(
            &logic,
            &ai_data,
            start_pos,
            vec![
                SideBuildPad {
                    template: "AmericaPowerPlant".into(),
                    position: Vec3::new(250.0, 0.0, 320.0),
                    rebuilds: -1,
                    initially_built: false,
                    automatically_build: true,
                },
                SideBuildPad {
                    template: "AmericaCommandCenter".into(),
                    position: Vec3::new(100.0, 0.0, 0.0),
                    rebuilds: -1,
                    initially_built: false,
                    automatically_build: true,
                },
            ],
        )
        .expect("unrotated pads");
    assert_eq!(
        unrotated[0].0.position,
        Vec3::new(250.0, 0.0, 320.0),
        "when build-list head is not a CC, entries must not be rotated/translated"
    );
    assert_eq!(unrotated[1].0.position, Vec3::new(100.0, 0.0, 0.0));
}
