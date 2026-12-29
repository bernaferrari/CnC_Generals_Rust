use super::*;

#[test]
fn plant_approach_ignores_the_structure() {
    use crate::game_logic::pathfinding::GridPos;
    use crate::game_logic::{KindOf, PendingSpecialAbility, Player, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "P0", true));
    logic.add_player(Player::new(1, Team::GLA, "P1", false));
    logic.get_player_mut(0).unwrap().set_map_relationship(
        1,
        game_engine::common::game_common::Relationship::Enemies,
    );
    let mut inf_t = ThingTemplate::new("PlanterApproach");
    inf_t.add_kind_of(KindOf::Infantry).set_health(100.0);
    logic.definitions.templates.insert("PlanterApproach".into(), inf_t);
    let mut bld_t = ThingTemplate::new("PlantApproachBuilding");
    bld_t
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Attackable)
        .set_health(500.0);
    logic
        .definitions.templates
        .insert("PlantApproachBuilding".into(), bld_t);
    let building = logic
        .create_object_for_player("PlantApproachBuilding", 1, Vec3::new(120.0, 0.0, 0.0))
        .expect("building");
    let planter = logic
        .create_object_for_player("PlanterApproach", 0, Vec3::ZERO)
        .expect("planter");
    logic.special_ops.tactical_powers.pending_special_abilities.insert(
        planter,
        PendingSpecialAbility::PlantTimedDemoCharge {
            target_id: building,
        },
    );
    {
        let ai_entry_frame = logic.timing.frame;
        let (unit, attack_events) = logic
            .host_object_and_attack_events_mut(planter)
            .expect("planter");
        unit.set_ai_state(
            AIState::SpecialAbility,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        unit.set_order_target(
            Some(building),
            attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        unit.motion.blocking.ignored_obstacle_id = None;
    }
    let wall_x = {
        let grid = &logic.pathfinding_system.grid;
        let start = grid.world_to_grid(Vec3::ZERO);
        let goal = grid.world_to_grid(Vec3::new(120.0, 0.0, 0.0));
        (start.x + goal.x) / 2
    };
    let height = logic.pathfinding_system.grid.height();
    for y in 0..height {
        logic.pathfinding_system.grid.set_cell_obstacle_owned(
            GridPos::new(wall_x, y),
            false,
            false,
            building.0,
            None,
            None,
        );
    }
    logic.force_map_loaded_for_path_test(true);
    logic.update_support_states_for_test(&[planter], 1.0 / 30.0);
    let _ = logic.process_pathfind_queue();
    let unit = logic.host_object(planter).expect("planter");
    assert_eq!(unit.ai_state(), AIState::SpecialAbility);
    assert_eq!(unit.motion.blocking.ignored_obstacle_id, Some(building));
    let xs: Vec<i32> = unit
        .movement
        .path
        .iter()
        .map(|wp| logic.pathfinding_system.grid.world_to_grid(*wp).x)
        .collect();
    let crosses = xs.windows(2).any(|w| {
        let lo = w[0].min(w[1]);
        let hi = w[0].max(w[1]);
        lo <= wall_x && wall_x <= hi
    });
    assert!(
        crosses,
        "plant approach must path through the structure, xs={xs:?} wall={wall_x}"
    );
}

#[test]
fn successful_disguise_drops_the_vehicle_ignore() {
    use crate::game_logic::{KindOf, PendingSpecialAbility, Player, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "P0", true));
    logic.add_player(Player::new(1, Team::GLA, "P1", false));
    let mut inf_t = ThingTemplate::new("DisguiseOkInf");
    inf_t.add_kind_of(KindOf::Infantry).set_health(100.0);
    logic.definitions.templates.insert("DisguiseOkInf".into(), inf_t);
    let mut veh_t = ThingTemplate::new("DisguiseOkTruck");
    veh_t
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Attackable)
        .set_health(200.0);
    logic.definitions.templates.insert("DisguiseOkTruck".into(), veh_t);
    let vehicle = logic
        .create_object_for_player("DisguiseOkTruck", 1, Vec3::ZERO)
        .expect("vehicle");
    let infantry = logic
        .create_object_for_player("DisguiseOkInf", 0, Vec3::ZERO)
        .expect("infantry");
    logic.special_ops.tactical_powers.pending_special_abilities.insert(
        infantry,
        PendingSpecialAbility::DisguiseAsVehicle { target_id: vehicle },
    );
    {
        let ai_entry_frame = logic.timing.frame;
        let (unit, attack_events) = logic
            .host_object_and_attack_events_mut(infantry)
            .expect("infantry");
        unit.set_ai_state(
            AIState::SpecialAbility,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        unit.set_order_target(
            Some(vehicle),
            attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        unit.motion.blocking.ignored_obstacle_id = Some(vehicle);
        unit.movement.set_path_coords(vec![Vec3::ZERO]);
        unit.set_status_moving(true);
    }
    logic.update_support_states_for_test(&[infantry], 1.0 / 30.0);
    let unit = logic.host_object(infantry).expect("infantry");
    assert_eq!(
        unit.sensors.disguise.pending_template.as_deref(),
        Some("DisguiseOkTruck")
    );
    assert!(!unit.status.disguised);
    assert!(unit.motion.blocking.ignored_obstacle_id.is_none());
    assert_eq!(unit.ai_state(), AIState::Idle);
    assert!(unit.movement.path.is_empty());
}

#[test]
fn flee_after_plant_ignores_the_structure() {
    use crate::game_logic::{KindOf, Player, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "P0", true));
    let mut inf_t = ThingTemplate::new("Planter");
    inf_t.add_kind_of(KindOf::Infantry).set_health(100.0);
    logic.definitions.templates.insert("Planter".into(), inf_t);
    let mut bld_t = ThingTemplate::new("TrappedBuilding");
    bld_t.add_kind_of(KindOf::Structure).set_health(500.0);
    logic.definitions.templates.insert("TrappedBuilding".into(), bld_t);
    let building = logic
        .create_object_for_player("TrappedBuilding", 0, Vec3::ZERO)
        .expect("building");
    let planter = logic
        .create_object_for_player("Planter", 0, Vec3::ZERO)
        .expect("planter");
    {
        let ai_entry_frame = logic.timing.frame;
        let (unit, fixture_partition_unit) = logic
            .host_object_and_partition_mut(planter)
            .expect("planter");
        unit.motion.blocking.ignored_obstacle_id = None;
        unit.set_ai_state(
            AIState::SpecialAbility,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        unit.set_orientation_with_partition_owner(0.0, fixture_partition_unit);
    }
    use crate::game_logic::pathfinding::GridPos;
    let wall_x = {
        let grid = &logic.pathfinding_system.grid;
        let start = grid.world_to_grid(Vec3::ZERO);
        let goal = grid.world_to_grid(Vec3::new(-40.0, 0.0, 0.0));
        (start.x + goal.x) / 2
    };
    let height = logic.pathfinding_system.grid.height();
    for y in 0..height {
        logic.pathfinding_system.grid.set_cell_obstacle_owned(
            GridPos::new(wall_x, y),
            false,
            false,
            building.0,
            None,
            None,
        );
    }
    logic.force_map_loaded_for_path_test(true);
    logic.flee_after_plant(planter, building, Team::USA, 40.0, false);
    let _ = logic.process_pathfind_queue();
    let unit = logic.host_object(planter).expect("planter");
    assert_eq!(unit.ai_state(), AIState::Moving);
    assert_eq!(unit.motion.blocking.ignored_obstacle_id, Some(building));
    let xs: Vec<i32> = unit
        .movement
        .path
        .iter()
        .map(|wp| logic.pathfinding_system.grid.world_to_grid(*wp).x)
        .collect();
    let crosses = xs.windows(2).any(|w| {
        let lo = w[0].min(w[1]);
        let hi = w[0].max(w[1]);
        lo <= wall_x && wall_x <= hi
    });
    assert!(
        crosses,
        "flee after plant must path through the structure, xs={xs:?} wall={wall_x}"
    );
}

#[test]
fn recrew_enter_ignores_the_empty_vehicle() {
    use crate::game_logic::{KindOf, Player, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "P0", true));
    let mut inf_t = ThingTemplate::new("RecrewInf");
    inf_t.add_kind_of(KindOf::Infantry).set_health(100.0);
    logic.definitions.templates.insert("RecrewInf".into(), inf_t);
    let mut veh_t = ThingTemplate::new("EmptyHusk");
    veh_t.add_kind_of(KindOf::Vehicle).set_health(200.0);
    logic.definitions.templates.insert("EmptyHusk".into(), veh_t);
    let vehicle = logic
        .create_object_for_player("EmptyHusk", 0, Vec3::new(200.0, 0.0, 0.0))
        .expect("vehicle");
    let infantry = logic
        .create_object_for_player("RecrewInf", 0, Vec3::ZERO)
        .expect("infantry");
    logic
        .host_object_mut(vehicle)
        .expect("vehicle")
        .set_status_disabled_unmanned(true);
    {
        let ai_entry_frame = logic.timing.frame;
        let (unit, attack_events) = logic
            .host_object_and_attack_events_mut(infantry)
            .expect("infantry");
        unit.set_order_target(
            Some(vehicle),
            attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        unit.set_ai_state(
            AIState::Entering,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    use crate::game_logic::pathfinding::GridPos;
    let wall_x = {
        let grid = &logic.pathfinding_system.grid;
        let start = grid.world_to_grid(Vec3::ZERO);
        let goal = grid.world_to_grid(Vec3::new(200.0, 0.0, 0.0));
        (start.x + goal.x) / 2
    };
    let height = logic.pathfinding_system.grid.height();
    for y in 0..height {
        logic.pathfinding_system.grid.set_cell_obstacle_owned(
            GridPos::new(wall_x, y),
            false,
            false,
            vehicle.0,
            None,
            None,
        );
    }
    logic.force_map_loaded_for_path_test(true);
    logic.update_support_states_for_test(&[infantry], 1.0 / 30.0);
    let _ = logic.process_pathfind_queue();
    let unit = logic.host_object(infantry).expect("infantry");
    assert_eq!(unit.ai_state(), AIState::Entering);
    assert_eq!(unit.motion.blocking.ignored_obstacle_id, Some(vehicle));
    let xs: Vec<i32> = unit
        .movement
        .path
        .iter()
        .map(|wp| logic.pathfinding_system.grid.world_to_grid(*wp).x)
        .collect();
    let crosses = xs.windows(2).any(|w| {
        let lo = w[0].min(w[1]);
        let hi = w[0].max(w[1]);
        lo <= wall_x && wall_x <= hi
    });
    assert!(
        crosses,
        "recrew enter must path through the vehicle column, xs={xs:?} wall={wall_x}"
    );
}

#[test]
fn water_cell_set_change_falls_back_to_ground_not_the_previous_member() {
    use crate::game_logic::host_upgrade_module::{
        AuthoredLocomotorSet, HostLocomotorSetKind,
    };
    use crate::game_logic::object::LOCO_SURFACE_CLIFF;
    use crate::game_logic::{KindOf, Player, ThingTemplate};
    use generals_sim::pathfinding::PathfindCellType;

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "P0", true));
    let mut template = ThingTemplate::new("WaterBike");
    template.add_kind_of(KindOf::Vehicle);
    template.locomotion.authored_locomotor_sets = Some(vec![AuthoredLocomotorSet {
        kind: HostLocomotorSetKind::Normal,
        members: vec![
            "CombatBikeCliffLocomotor".into(),
            "CombatBikeGroundLocomotor".into(),
        ],
    }]);
    logic.definitions.templates.insert("WaterBike".into(), template);
    let id = logic
        .create_object_for_player("WaterBike", 0, Vec3::ZERO)
        .expect("bike");
    {
        let bike = logic.host_object_mut(id).expect("bike");
        bike.motion.locomotor.locomotor_surfaces = LOCO_SURFACE_CLIFF;
        bike.motion.locomotor.precise_z_pos = true;
    }
    let cell = logic.pathfinding_system.grid.world_to_grid(Vec3::ZERO);
    logic
        .pathfinding_system
        .grid
        .set_cell_type(cell, PathfindCellType::Water);
    assert!(logic.apply_unit_locomotor_set(id, "normal"));
    {
        let bike = logic.host_object(id).expect("bike");
        assert_eq!(
            bike.motion.locomotor.cur_locomotor_name.as_deref(),
            Some("CombatBikeGroundLocomotor"),
            "a cell with no matching member must bind GROUND, not the previous cliff locomotor"
        );
        assert!(!bike.motion.locomotor.precise_z_pos, "changing the member clears precise-z");
    }
    {
        let bike = logic.host_object_mut(id).expect("bike");
        bike.motion.locomotor.precise_z_pos = true;
    }
    assert!(logic.apply_unit_locomotor_set(id, "normal"));
    let bike = logic.host_object(id).expect("bike");
    assert!(bike.motion.locomotor.precise_z_pos, "the same set must not clear precise-z");
    assert_eq!(
        bike.motion.locomotor.cur_locomotor_name.as_deref(),
        Some("CombatBikeGroundLocomotor")
    );
}

#[test]
fn missing_bridge_layer_uses_the_ground_cell_not_clear() {
    use crate::game_logic::host_upgrade_module::{
        AuthoredLocomotorSet, HostLocomotorSetKind,
    };
    use crate::game_logic::{KindOf, Player, ThingTemplate};
    use generals_sim::pathfinding::PathfindCellType;

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "P0", true));
    let mut template = ThingTemplate::new("BridgeBike");
    template.add_kind_of(KindOf::Vehicle);
    template.locomotion.authored_locomotor_sets = Some(vec![AuthoredLocomotorSet {
        kind: HostLocomotorSetKind::Normal,
        members: vec![
            "CombatBikeGroundLocomotor".into(),
            "RaptorJetLocomotor".into(),
        ],
    }]);
    logic.definitions.templates.insert("BridgeBike".into(), template);
    let id = logic
        .create_object_for_player("BridgeBike", 0, Vec3::ZERO)
        .expect("bike");
    {
        let bike = logic.host_object_mut(id).expect("bike");
        // Above LAYER_GROUND, with no deck cell. getCell falls through to the map.
        bike.motion.pathfind_layer = 2;
    }
    let cell = logic.pathfinding_system.grid.world_to_grid(Vec3::ZERO);
    logic
        .pathfinding_system
        .grid
        .set_cell_type(cell, PathfindCellType::Water);
    assert!(logic.apply_unit_locomotor_set(id, "normal"));
    let bike = logic.host_object(id).expect("bike");
    assert_eq!(
        bike.motion.locomotor.cur_locomotor_name.as_deref(),
        Some("RaptorJetLocomotor"),
        "a missing bridge cell must use the water underneath, which only the air member fits"
    );
}

#[test]
fn bridge_deck_locomotor_ignores_the_water_underneath() {
    use crate::game_logic::host_upgrade_module::{
        AuthoredLocomotorSet, HostLocomotorSetKind,
    };
    use crate::game_logic::{KindOf, Player, ThingTemplate};
    use generals_sim::pathfinding::PathfindCellType;

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "P0", true));
    let mut template = ThingTemplate::new("DeckBike");
    template.add_kind_of(KindOf::Vehicle);
    template.locomotion.authored_locomotor_sets = Some(vec![AuthoredLocomotorSet {
        kind: HostLocomotorSetKind::Normal,
        members: vec![
            "CombatBikeGroundLocomotor".into(),
            "RaptorJetLocomotor".into(),
        ],
    }]);
    logic.definitions.templates.insert("DeckBike".into(), template);
    let id = logic
        .create_object_for_player("DeckBike", 0, Vec3::ZERO)
        .expect("bike");
    let cell = logic.pathfinding_system.grid.world_to_grid(Vec3::ZERO);
    logic
        .pathfinding_system
        .grid
        .set_cell_type(cell, PathfindCellType::Water);
    ({
        let ground_owner = logic.services.world_services.terrain();
        let ground_loan = crate::read_or_recover(ground_owner);
        let ground_source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
            ground_loan.geometry(),
            logic.scenario.map_load.map_loaded,
            logic.battle.terrain.as_ref(),
            &logic.pathfinding_system.grid,
        );
        logic.pathfinding_system.grid.stamp_bridge_deck(
            Vec3::new(-30.0, 20.0, -15.0),
            Vec3::new(-30.0, 20.0, 15.0),
            Vec3::new(30.0, 20.0, -15.0),
            Vec3::new(30.0, 20.0, 15.0),
            false,
            &ground_source,
        )
    });
    let layer = logic
        .pathfinding_system
        .grid
        .first_bridge_layer_id()
        .expect("deck layer");
    assert_eq!(
        logic.pathfinding_system.grid.layer_cell_type(layer, cell),
        Some(PathfindCellType::Clear),
        "the deck over the bike must be Clear"
    );
    {
        let bike = logic.host_object_mut(id).expect("bike");
        bike.motion.pathfind_layer = layer;
    }
    assert!(logic.apply_unit_locomotor_set(id, "normal"));
    assert_eq!(
        logic.host_object(id).unwrap().motion.locomotor.cur_locomotor_name.as_deref(),
        Some("CombatBikeGroundLocomotor"),
        "the deck is Clear, so the ground member wins over the air member"
    );
    logic.update();
    assert_eq!(
        logic.host_object(id).unwrap().motion.locomotor.cur_locomotor_name.as_deref(),
        Some("CombatBikeGroundLocomotor"),
        "the movement tick must keep the deck cell, not the water underneath"
    );
}

#[test]
fn queued_infantry_spawns_during_simulation() {
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    if let Some(player) = logic.get_player_mut(0) {
        player.resources.supplies = 50_000;
        player.power_available = 100;
    }
    // Energy.cpp:51-65 and ThingTemplate.cpp:1541-1554 use produced/consumed
    // power, not the legacy power_available scalar. Keep this producer powered
    // through the real object-owned energy fold on every simulation frame.
    let mut power = ThingTemplate::new("InfantryQueueTestPower");
    power.add_kind_of(KindOf::Structure).set_health(1000.0);
    power.power_plant.energy_production = Some(100);
    logic
        .definitions.templates
        .insert("InfantryQueueTestPower".into(), power);
    let power_id = logic
        .create_object_for_player("InfantryQueueTestPower", 0, Vec3::new(-200.0, 0.0, -200.0))
        .expect("completed owner-local power source");
    assert!(logic.host_object(power_id).unwrap().is_constructed());
    logic.restore_player_power();
    assert_eq!(logic.get_player(0).unwrap().power_produced, 100);

    ensure_test_barracks_template(&mut logic);
    ensure_test_infantry_template(&mut logic);
    if let Some(infantry) = logic.definitions.templates.get_mut("TestInfantry") {
        infantry.construction.build_time = 0.05;
    }
    let barracks = logic
        .create_object_for_player("TestBarracks", 0, Vec3::ZERO)
        .expect("barracks");
    if let Some(building) = logic.host_object_mut(barracks) {
        building.work.construction.percent = 1.0;
        building.set_status_under_construction(false);
    }
    assert!(logic.enqueue_production(barracks, "TestInfantry".to_string()));
    for _ in 0..60 {
        logic.update_with_dt_budget(LOGIC_FRAME_TIMESTEP, 1);
    }
    let unit = logic
        .objects
        .registered_values()
        .find(|object| object.identity.template_name == "TestInfantry")
        .expect("spawned infantry");
    assert!(
        unit.get_position().distance(Vec3::ZERO) > 5.0,
        "spawned infantry must walk clear of the barracks, pos={:?} ai={:?} vel={:?} target={:?} path={:?} waiting={}",
        unit.get_position(),
        unit.ai_state(),
        unit.movement.velocity,
        unit.movement.target_position,
        unit.movement.path,
        unit.motion.navigation.waiting_for_path
    );
    assert_eq!(
        unit.owner_player_id,
        Some(0),
        "spawned infantry must belong to the factory owner"
    );
}

#[test]
fn reissued_build_stays_constructing() {
    use crate::game_logic::pathfinding::GridPos;
    use crate::game_logic::{KindOf, Player, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "P0", true));
    let mut pad = ThingTemplate::new("ReissuePad");
    pad.add_kind_of(KindOf::Structure).set_health(1_000.0);
    logic.definitions.templates.insert("ReissuePad".into(), pad);
    let mut dozer_tpl = ThingTemplate::new("ReissueDozer");
    dozer_tpl
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Dozer)
        .set_health(200.0);
    logic.definitions.templates.insert("ReissueDozer".into(), dozer_tpl);
    let from = Vec3::new(10.0, 0.0, 10.0);
    let to = Vec3::new(160.0, 0.0, 10.0);
    let pad_id = logic
        .create_object_for_player("ReissuePad", 0, to)
        .expect("pad");
    let dozer = logic
        .create_object_for_player("ReissueDozer", 0, from)
        .expect("dozer");
    let _ = logic.dozer_new_task_build(dozer, pad_id);
    let wall_x = {
        let grid = &logic.pathfinding_system.grid;
        let start_cell = grid.world_to_grid(from);
        let goal_cell = grid.world_to_grid(to);
        (start_cell.x + goal_cell.x) / 2
    };
    let height = logic.pathfinding_system.grid.height();
    for y in 0..height {
        logic.pathfinding_system.grid.set_cell_obstacle_owned(
            GridPos::new(wall_x, y),
            false,
            false,
            pad_id.0,
            None,
            None,
        );
    }
    {
        let ai_entry_frame = logic.timing.frame;
        let (obj, attack_events) = logic
            .host_object_and_attack_events_mut(dozer)
            .expect("dozer");
        obj.set_order_target(
            Some(pad_id),
            attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        obj.set_ai_state(
            AIState::Constructing,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        obj.motion.navigation.pending_move = Some(to);
        obj.motion.shock.stun_frames = 0;
    }
    logic.force_map_loaded_for_path_test(true);
    let _ = logic.reissue_pending_moves();
    let _ = logic.process_pathfind_queue();
    let (state, path) = {
        let obj = logic.host_object(dozer).expect("installed");
        (obj.ai_state().clone(), obj.movement.path.clone())
    };
    assert_eq!(state, AIState::Constructing);
    let xs: Vec<i32> = path
        .iter()
        .map(|wp| logic.pathfinding_system.grid.world_to_grid(*wp).x)
        .collect();
    let crossed = xs.windows(2).any(|pair| {
        let lo = pair[0].min(pair[1]);
        let hi = pair[0].max(pair[1]);
        (lo..=hi).contains(&wall_x)
    });
    assert!(
        crossed,
        "path must cross the owned obstacle column {wall_x}, cells={xs:?}"
    );
}

#[test]
fn ignored_structure_keeps_its_stored_position() {
    use crate::game_logic::{KindOf, Player, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "P0", true));
    let mut pad = ThingTemplate::new("StampPad");
    pad.add_kind_of(KindOf::Structure).set_health(1_000.0);
    logic.definitions.templates.insert("StampPad".into(), pad);
    let at = Vec3::new(80.0, 0.0, 40.0);
    let pad_id = logic
        .create_object_for_player("StampPad", 0, at)
        .expect("pad");
    let cell = logic.pathfinding_system.grid.world_to_grid(at);
    ({
        let ground_owner = logic.services.world_services.terrain();
        let ground_loan = crate::read_or_recover(ground_owner);
        let ground_source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
            ground_loan.geometry(),
            logic.scenario.map_load.map_loaded,
            logic.battle.terrain.as_ref(),
            &logic.pathfinding_system.grid,
        );
        logic
            .pathfinding_system
            .grid
            // Occupancy is event-driven (Object::setPosition -> Pathfinder::updatePos,
            // AIPathfind.cpp:9921); this raw-grid fixture delivers the creation event.
            .update_dynamic_obstacles_after_creation_events(logic.objects.read(), &ground_source)
    });
    assert_eq!(
        logic.pathfinding_system.grid.ground_position_unit(cell),
        pad_id.0,
        "a live structure stamps its cell"
    );
    ({
        let ground_owner = logic.services.world_services.terrain();
        let ground_loan = crate::read_or_recover(ground_owner);
        let ground_source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
            ground_loan.geometry(),
            logic.scenario.map_load.map_loaded,
            logic.battle.terrain.as_ref(),
            &logic.pathfinding_system.grid,
        );
        logic
            .pathfinding_system
            .grid
            .update_dynamic_obstacles_ignoring(logic.objects.read(), Some(pad_id), &ground_source)
    });
    assert_eq!(
        logic.pathfinding_system.grid.ground_position_unit(cell),
        pad_id.0,
        "an ignore request must not erase the stored occupant"
    );
}

#[test]
fn construction_complete_end_dock_uses_stored_action() {
    // Complete END is ACTION + 5 cells (DozerAIUpdate.cpp:1992-1998
    // stores it at newTask), not the dozer's pose when the build completes
    // (DozerAIUpdate.cpp:628-637 reads getDockPoint(END)).
    use super::super::super::helpers::{
        add_completed_power_plant, admit_retail_production_energy_rules, advance_logic_frames,
        ensure_admitted_dozer_content,
    };
    use crate::game_logic::host_repair::dozer_complete_end_dock;
    let mut logic = GameLogic::new();
    // Enhanced dozers move about while they build, see site_work.rs.
    logic.rules.motion_rules = generals_sim::world_rules::MotionRules::Classic;
    logic.timing.frame = 10;
    admit_retail_production_energy_rules(&mut logic);
    ensure_admitted_dozer_content(&mut logic).expect("authored dozer content admits");
    add_completed_power_plant(&mut logic, 0);
    let pad_id = logic
        .create_object_for_player("TestBuilding", 0, Vec3::ZERO)
        .expect("pad");
    let dozer = logic
        .create_object_for_player("TestDozer", 0, Vec3::new(200.0, 0.0, 0.0))
        .expect("dozer");
    {
        let obj = logic.host_object_mut(pad_id).expect("pad");
        obj.template_mut().construction.build_time = 0.5; // 15 frames
        obj.set_status_under_construction(true);
        obj.work.construction.percent = 0.0;
    }
    assert!(logic.resume_construction(&[dozer], pad_id).expect("resume"));
    let action = logic
        .host_object(dozer)
        .and_then(|d| d.dozer_dock_action())
        .expect("ACTION");
    let off_line = Vec3::new(0.0, 0.0, 80.0);
    let mut moved = false;
    let mut done = false;
    for _ in 0..300 {
        advance_logic_frames(&mut logic, 1);
        let pad = logic.host_object(pad_id).expect("pad");
        done = !pad.status.under_construction && pad.work.construction.percent >= 1.0;
        if done {
            break;
        }
        if !moved && pad.work.construction.percent > 0.0 {
            // Mid-build the dozer stands off the stored ACTION line.
            let (obj, _attack_events, _audio, partition_obj) = logic
                .host_object_attack_audio_partition_mut(dozer)
                .expect("dozer");
            obj.set_position_with_partition_owner(
                off_line,
                0,
                &mut Default::default(),
                partition_obj,
            );
            moved = true;
        }
    }
    assert!(moved && done, "build progressed (moved={moved}) and finished (done={done})");
    // The exit order reaches the unit on the frames right after completion.
    let mut dest = None;
    for _ in 0..40 {
        let unit = logic.host_object(dozer).expect("dozer");
        dest = unit.movement.path.last().copied().or(unit.motion.navigation.requested_destination);
        if dest.is_some() {
            break;
        }
        advance_logic_frames(&mut logic, 1);
    }
    let dest = dest.expect("END destination");
    let building_pos = logic.host_object(pad_id).expect("pad").get_position();
    let expected = dozer_complete_end_dock(Some(action), off_line, building_pos);
    assert!(
        dest.distance(expected) < 15.0,
        "hq-pogoh: END must come from stored ACTION, dest={dest:?} expected={expected:?}"
    );
}

#[test]
fn selected_general_start_binds_exact_template_and_rejects_late_invalid_identity() {
    let selected = PlayerTemplateIdentity::from_exact_name("FactionAmericaAirForceGeneral")
        .expect("retail Air Force General PlayerTemplate");
    game_engine::common::ini::ensure_player_templates_loaded();
    let (air_force_index, tank_index) = {
        let store = game_engine::common::rts::player_template::get_player_template_store();
        (
            store
                .find_template_index("FactionAmericaAirForceGeneral")
                .expect("retail Air Force General template") as i32,
            store
                .find_template_index("FactionChinaTankGeneral")
                .expect("retail Tank General template") as i32,
        )
    };
    assert!(
        PlayerTemplateIdentity::from_exact_indexed_name(
            "FactionAmericaAirForceGeneral",
            air_force_index,
        )
        .is_some()
    );
    assert!(
        PlayerTemplateIdentity::from_exact_indexed_name(
            "FactionAmericaAirForceGeneral",
            tank_index,
        )
        .is_none(),
        "a Challenge index is part of the selected General identity"
    );
    let mut logic = GameLogic::new();
    logic.admit_object_ini_sources(std::iter::empty()).unwrap();

    assert!(
        logic.start_new_game_with_player_template(GameMode::SinglePlayer, 0, selected.clone(),).unwrap()
    );
    let player = logic.get_player(0).expect("bound local player");
    assert_eq!(player.team, Team::USA);
    assert!(player.has_unlocked_science("SCIENCE_AMERICA"));
    assert_eq!(player.color_rgb, (0, 0, 255));
    assert_eq!(
        logic
            .player_template_identity(0)
            .map(|identity| identity.template_name.as_str()),
        Some(selected.template_name.as_str())
    );

    let invalid = PlayerTemplateIdentity {
        template_name: "MissingExactPlayerTemplate".to_string(),
        template_index: None,
    };
    assert!(
        !logic.start_new_game_with_player_template(GameMode::SinglePlayer, 0, invalid).unwrap(),
        "a late missing identity must not fall back to a USA/China/GLA team"
    );
    assert!(logic.get_player(0).is_none());
    assert!(logic.player_template_identity(0).is_none());

    let stale_index_pair = PlayerTemplateIdentity {
        template_name: "FactionChinaTankGeneral".to_string(),
        template_index: Some(air_force_index),
    };
    assert!(
        !logic.start_new_game_with_player_template(GameMode::SinglePlayer, 0, stale_index_pair).unwrap(),
        "GameLogic must independently reject a stale index/name pair before map load"
    );
    assert!(logic.get_player(0).is_none());
    assert!(logic.player_template_identity(0).is_none());
}
