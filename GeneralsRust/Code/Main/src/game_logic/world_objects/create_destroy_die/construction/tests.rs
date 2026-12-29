use super::*;

fn construction_world(cash: u32, boxes: i32) -> (GameLogic, ObjectId) {
    let mut logic = GameLogic::new();
    let mut player = Player::new(0, Team::USA, "USA", true);
    player.resources.supplies = cash;
    player.did_preorder = true;
    logic.add_player(player);
    let mut builder = ThingTemplate::new("OwnedDozer");
    builder.add_kind_of(KindOf::Dozer).set_health(200.0);
    logic.definitions.templates.insert("OwnedDozer".into(), builder);
    let constructor = logic
        .create_object_for_player("OwnedDozer", 0, Vec3::ZERO)
        .unwrap();
    let mut template = ThingTemplate::new("OwnedScaffold");
    template
        .add_kind_of(KindOf::Structure)
        .set_health(900.0)
        .set_cost(300, -15);
    // A real onCreate effect: SupplyWarehouseCreate registers and seeds stores.
    template.modules.has_supply_warehouse_create = true;
    template.modules.has_preorder_create = true;
    template.modules.has_supply_center_create = true;
    template.docking.dock_kind = crate::game_logic::DockKind::SupplyWarehouse;
    template.docking.dock_starting_boxes = Some(boxes);
    logic.definitions.templates.insert("OwnedScaffold".into(), template);
    (logic, constructor)
}

#[test]
fn ordinary_scaffold_factory_observes_cpp_birth_before_payment_and_placement() {
    let (mut logic, constructor) = construction_world(1000, 7);
    let before_power = logic.get_player(0).unwrap().power_available;
    let cost = Resources {
        supplies: 300,
        power: -15,
    };
    let position = Vec3::new(45.0, 0.0, 70.0);
    let mut witnessed = false;
    let id = logic
        .create_scaffold(
            BuildSite::new("OwnedScaffold", position, 0.7),
            Team::USA,
            Some(0),
            Construction::Dozer { constructor, cost },
            |world, id| {
                witnessed = true;
                let object = world.host_object(id).unwrap();
                assert!(object.status.under_construction);
                assert!(!object.work.construction.power_admitted);
                assert_eq!(object.active_body_ledger.health.current, 900.0);
                assert_eq!(object.work.construction.percent, 1.0);
                assert_eq!(object.work.producer_id, None);
                assert_eq!(object.work.construction.builder_id, None);
                assert_eq!(object.get_position(), Vec3::ZERO);
                assert_eq!(object.warehouse_boxes(), 7);
                assert!(
                    !crate::game_logic::host_preorder_create::has_preorder_model_bit(
                        object.model_condition_bits
                    )
                );
                assert_eq!(world.observations.construction.supply_create_warehouse_registers, 1);
                assert_eq!(world.get_player(0).unwrap().effective_supplies(), 1000);
            },
            &mut Default::default(),
        )
        .unwrap().expect("ObjectId");
    assert!(witnessed);
    let object = logic.host_object(id).unwrap();
    assert_eq!(object.work.producer_id, Some(constructor));
    assert_eq!(object.work.construction.builder_id, Some(constructor));
    assert_eq!(object.active_body_ledger.health.current, 1.0);
    assert_eq!(object.work.construction.percent, 0.0);
    assert_eq!(object.get_position(), position);
    assert_eq!(object.get_orientation(), 0.7);
    assert_eq!(logic.get_player(0).unwrap().effective_supplies(), 700);
    assert_eq!(logic.get_player(0).unwrap().power_available, before_power);
    assert_eq!(
        logic.get_player(0).unwrap().statistics.structures_built(),
        0
    );
}

#[test]
fn same_id_construction_worlds_keep_factory_resources_and_builders_isolated() {
    let (mut first, first_builder) = construction_world(1000, 3);
    let (mut second, second_builder) = construction_world(600, 9);
    assert_eq!(first_builder, second_builder);
    let cost = Resources {
        supplies: 300,
        power: -15,
    };
    let a = first
        .create_dozer_scaffold(
            "OwnedScaffold",
            0,
            first_builder,
            Vec3::new(20.0, 0.0, 30.0),
            0.2,
            cost,
        )
        .unwrap().expect("ObjectId");
    let b = second
        .create_dozer_scaffold(
            "OwnedScaffold",
            0,
            second_builder,
            Vec3::new(80.0, 0.0, 90.0),
            0.9,
            cost,
        )
        .unwrap().expect("ObjectId");
    assert_eq!(a, b);
    second.destroy_object(b).unwrap();
    assert_eq!(
        first.host_object(a).unwrap().warehouse_boxes(),
        3
    );
    assert_eq!(
        first.host_object(a).unwrap().get_position(),
        Vec3::new(20.0, 0.0, 30.0)
    );
    assert_eq!(
        first.host_object(a).unwrap().work.construction.builder_id,
        Some(first_builder)
    );
    assert_eq!(first.get_player(0).unwrap().effective_supplies(), 700);
}

#[test]
fn completion_refreshes_only_its_current_footprint_in_the_receiving_world() {
    use crate::game_logic::pathfinding::{GridPos, PathfindingSystem};
    use generals_sim::pathfinding::PathfindCellType;

    fn setup() -> (GameLogic, ObjectId, ObjectId, GridPos) {
        let (mut world, _) = construction_world(1000, 0);
        let template = world.definitions.templates.get_mut("OwnedScaffold").unwrap();
        template.geometry.geometry_info.geom_type = crate::game_logic::HostGeometryType::Sphere;
        template.geometry.geometry_info.major_radius = 18.0;
        template.geometry.geometry_info.authored = true;
        world.pathfinding_system = PathfindingSystem::new(400.0, 400.0);
        let position = Vec3::new(45.0, 0.0, 45.0);
        let site = world.create_object_for_player("OwnedScaffold", 0, position).unwrap();
        let other = world.create_object_for_player("OwnedScaffold", 0, position).unwrap();
        let cell = world.pathfinding_system.grid.world_to_grid(position);
        let grid = &mut world.pathfinding_system.grid;
        grid.set_cell_type(cell, PathfindCellType::Rubble);
        grid.set_cell_obstacle_owned(GridPos::new(cell.x + 1, cell.y), false, false, other.0, Some(0), Some(Team::USA));
        grid.set_cell_obstacle_owned(GridPos::new(cell.x + 5, cell.y), false, false, site.0, Some(0), Some(Team::USA));
        (world, site, other, cell)
    }

    let (mut owner, site, other, cell) = setup();
    let (mut peer, peer_site, peer_other, peer_cell) = setup();
    assert_eq!((site, other, cell), (peer_site, peer_other, peer_cell));
    owner.timing.frame = 17;
    owner.notify_structure_construction_complete(site).unwrap();
    assert_eq!(
        owner
            .script_interpreter()
            .unwrap()
            .object_count_changed_frame(),
        17
    );
    assert_ne!(
        peer.script_interpreter()
            .unwrap()
            .object_count_changed_frame(),
        17
    );

    let grid = &mut owner.pathfinding_system.grid;
    assert_eq!(grid.cell_type(cell), PathfindCellType::Obstacle);
    assert!(!grid.clear_cell_obstacle_owned(cell, other.0));
    assert!(grid.clear_cell_obstacle_owned(cell, site.0));
    let overlap = GridPos::new(cell.x + 1, cell.y);
    assert!(!grid.clear_cell_obstacle_owned(overlap, site.0));
    assert!(grid.clear_cell_obstacle_owned(overlap, other.0));
    assert!(grid.clear_cell_obstacle_owned(GridPos::new(cell.x + 5, cell.y), site.0));

    let grid = &mut peer.pathfinding_system.grid;
    assert_eq!(grid.cell_type(peer_cell), PathfindCellType::Rubble);
    assert!(grid.clear_cell_obstacle_owned(GridPos::new(peer_cell.x + 1, peer_cell.y), peer_other.0));
}

#[test]
fn ordinary_scaffold_defers_create_module_completion_until_real_completion() {
    use crate::game_logic::host_preorder_create::has_preorder_model_bit;
    let (mut logic, constructor) = construction_world(1000, 7);
    let id = logic
        .create_dozer_scaffold(
            "OwnedScaffold",
            0,
            constructor,
            Vec3::new(45.0, 0.0, 70.0),
            0.7,
            Resources {
                supplies: 300,
                power: -15,
            },
        )
        .unwrap().expect("ObjectId");
    assert!(!has_preorder_model_bit(
        logic.host_object(id).unwrap().model_condition_bits
    ));
    let object = logic.host_object_mut(id).unwrap();
    object.work.construction.percent = 1.0;
    object.set_status_under_construction(false);
    logic.notify_structure_construction_complete(id).unwrap();
    assert!(has_preorder_model_bit(
        logic.host_object(id).unwrap().model_condition_bits
    ));
}

fn prime_ai_completion(world: &mut GameLogic, expected: ObjectId) {
    use crate::ai::{AIBuildingInfo, AIDifficulty};
    world
        .behavior.ai_manager
        .add_ai_player(0, Team::USA, AIDifficulty::Medium);
    let ai = world.behavior.ai_manager.ai_players.get_mut(&0).unwrap();
    ai.building_queue.clear();
    ai.next_team_queue_time = 500.0;
    ai.next_building_time = 700.0;
    let mut pad = AIBuildingInfo::new("OwnedScaffold".into(), Vec3::ZERO, 1);
    pad.object_id = Some(expected);
    ai.building_queue.push(pad);
    ai.building_queue
        .push(AIBuildingInfo::new("OwnedScaffold".into(), Vec3::ZERO, 1));
}

fn assert_owned_completion(world: &GameLogic, id: ObjectId) {
    let ai = &world.behavior.ai_manager.ai_players[&0];
    assert_eq!(ai.next_building_time, 0.0);
    assert_eq!(ai.next_team_queue_time, 0.0);
    assert!(ai.building_queue[0].is_built);
    assert!(!ai.building_queue[1].is_built);
    assert_eq!(
        world
            .script_interpreter()
            .unwrap()
            .object_count_changed_frame(),
        8
    );
    assert!(world.host_object(id).unwrap().work.construction.power_admitted);
}

#[test]
fn ordinary_player_completion_reaches_owned_ai_script_and_power_before_modules() {
    let (mut world, builder) = construction_world(1000, 7);
    world
        .definitions.templates
        .get_mut("OwnedScaffold")
        .unwrap()
        .power_plant.energy_production = Some(-15);
    let id = world
        .create_dozer_scaffold(
            "OwnedScaffold",
            0,
            builder,
            Vec3::ZERO,
            0.0,
            Resources {
                supplies: 300,
                power: 0,
            },
        )
        .unwrap().expect("ObjectId");
    prime_ai_completion(&mut world, id);
    world.timing.frame = 8;
    let _ = world.dozer_new_task_build(builder, id);
    let frame = world.timing.frame;
    world.host_object_mut(builder).unwrap().set_ai_state(
        AIState::Constructing,
        frame,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    let object = world.host_object_mut(id).unwrap();
    assert_eq!(object.active_body_ledger.health.maximum, 900.0);
    // CPP ActiveBody::internalChangeHealth updates canonical state before
    // construction completion observes this partially repaired scaffold.
    object.internal_change_health(450.0 - object.active_body_ledger.health.current);
    assert_eq!(object.active_body_ledger.health.current, 450.0);
    assert_eq!(
        object.active_body_ledger.body_damage_state,
        generals_sim::object::BodyDamageType::Damaged
    );
    let mut observed = false;
    world.notify_structure_construction_complete_with_prepared_observer(id, |world, id| {
        observed = true;
        let object = world.host_object(id).unwrap();
        assert!(!object.status.under_construction);
        assert_eq!(
            object.active_body_ledger.health.current, 450.0,
            "completion preserves scaffold damage"
        );
        assert_eq!(object.work.construction.percent, 1.0);
        assert_eq!(
            object.active_body_ledger.body_damage_state,
            generals_sim::object::BodyDamageType::Damaged
        );
        assert_eq!(object.work.construction.builder_id, Some(builder));
        assert_eq!(
            world.host_object(builder).unwrap().dozer_task_build_target(),
            Some(id)
        );
        assert!(!object.work.construction.power_admitted);
        assert_eq!(world.get_player(0).unwrap().statistics.resources_spent(), 0);
        assert_eq!(world.get_player(0).unwrap().power_consumed, 0);
        assert_eq!(world.observations.construction.supply_create_center_registers, 0);
        assert_eq!(world.behavior.ai_manager.ai_players[&0].next_building_time, 700.0);
        assert!(
            !crate::game_logic::host_preorder_create::has_preorder_model_bit(
                object.model_condition_bits
            )
        );
    })
    .unwrap();
    assert!(observed);
    assert_owned_completion(&world, id);
    assert_eq!(world.get_player(0).unwrap().power_consumed, 15);
    assert!(
        crate::game_logic::host_preorder_create::has_preorder_model_bit(
            world.host_object(id).unwrap().model_condition_bits
        )
    );
    assert_eq!(
        world.get_player(0).unwrap().statistics.resources_spent(),
        300
    );
    assert_eq!(world.observations.construction.supply_create_center_registers, 1);
    world.notify_structure_construction_complete(id).unwrap();
    assert_eq!(world.get_player(0).unwrap().power_consumed, 15);
    assert_eq!(
        world.get_player(0).unwrap().statistics.resources_spent(),
        300
    );
    assert_eq!(world.observations.construction.supply_create_center_registers, 1);
}

#[test]
fn instant_build_player_completion_admits_power_and_owned_ai_synchronously() {
    let (mut world, builder) = construction_world(1000, 7);
    let expected = ObjectId(builder.0 + 1);
    prime_ai_completion(&mut world, expected);
    world.timing.frame = 8;
    let id = world
        .create_instant_line_build_object_for_player(
            "OwnedScaffold",
            0,
            Vec3::new(40.0, 0.0, 50.0),
            0.4,
            builder,
        )
        .unwrap();
    assert_eq!(id, expected);
    assert_owned_completion(&world, id);
    assert!(world.host_object(id).unwrap().status.under_construction);
    assert!(
        crate::game_logic::host_preorder_create::has_preorder_model_bit(
            world.host_object(id).unwrap().model_condition_bits
        )
    );
    assert_eq!(world.get_player(0).unwrap().effective_supplies(), 1000);
    let admitted_power = world.get_player(0).unwrap().power_available;
    world.update_player_resources(0.0);
    assert_eq!(world.get_player(0).unwrap().power_available, admitted_power);
    let (mut foreign, _) = construction_world(400, 2);
    let assert_census_frame = |world: &mut GameLogic, expected| {
        world
            .with_owned_script_engine(|engine, world| {
                world.update_local_script_engine_with_owner(engine).unwrap();
                assert_eq!(engine.interpreter().object_count_changed_frame(), expected);
            })
            .unwrap();
    };
    assert_census_frame(&mut world, 8);
    assert_census_frame(&mut foreign, 0);
    assert_census_frame(&mut world, 8);
}

#[test]
fn structure_player_completion_replaces_only_its_owned_footprint() {
    let (mut world, builder) = construction_world(1000, 7);
    let old_pos = Vec3::new(40.0, 0.0, 40.0);
    let new_pos = Vec3::new(150.0, 0.0, 150.0);
    let id = world
        .create_dozer_scaffold(
            "OwnedScaffold",
            0,
            builder,
            old_pos,
            0.0,
            Resources {
                supplies: 300,
                power: 0,
            },
        )
        .unwrap().expect("ObjectId");
    let old_cell = world.pathfinding_system.grid.world_to_grid(old_pos);
    let new_cell = world.pathfinding_system.grid.world_to_grid(new_pos);
    let foreign_cell = crate::game_logic::pathfinding::GridPos::new(old_cell.x + 6, old_cell.y);
    world.pathfinding_system.grid.set_cell_obstacle_owned(
        foreign_cell,
        false,
        false,
        999,
        Some(0),
        Some(Team::USA),
    );
    assert!(world.pathfinding_system.grid.is_static_blocked(old_cell));
    let (object, fixture_partition_object) = world.host_object_and_partition_mut(id).unwrap();
    object.set_position_with_partition_owner(
        new_pos,
        0,
        &mut Default::default(),
        fixture_partition_object,
    );
    object.set_status_under_construction(false);
    object.work.construction.percent = 1.0;
    world.complete_owned_structure_player(id, 0, false).unwrap();
    // Player.cpp:1644-1645 removes then re-adds at the live position
    // (AIPathfind.cpp:4175-4230 rasterizes obj->getPosition()); a raw
    // setPosition never touches the obstacle map, so the old cells stay.
    assert!(world.pathfinding_system.grid.is_static_blocked(old_cell));
    assert!(world.pathfinding_system.grid.is_static_blocked(new_cell));
    assert!(
        world
            .pathfinding_system
            .grid
            .is_static_blocked(foreign_cell)
    );
}

fn attached_completion_scripts() -> generals_sim::scripting::program::ScriptList {
    use generals_sim::scripting::program::{
        Condition, ConditionType, OrCondition, Parameter, ParameterType, Script, ScriptAction,
        ScriptActionType, ScriptList,
    };
    let mut condition = OrCondition::new();
    condition.set_first_and_condition(Some(Box::new(Condition::new(ConditionType::ConditionTrue))));
    let mut outer = Script::new();
    outer.script_name = "AuthoredCompletion".into();
    outer.is_subroutine = true;
    outer.is_one_shot = false;
    outer.condition = Some(Box::new(condition.clone()));
    let mut call = ScriptAction::new(ScriptActionType::CallSubroutine);
    call.add_parameter(Parameter::with_string(
        ParameterType::Script,
        "NestedCompletion".into(),
    ))
    .unwrap();
    outer.action = Some(Box::new(call));
    let mut nested = Script::new();
    nested.script_name = "NestedCompletion".into();
    nested.is_subroutine = true;
    nested.is_one_shot = false;
    nested.condition = Some(Box::new(condition));
    let mut text = ScriptAction::new(ScriptActionType::DisplayText);
    text.add_parameter(Parameter::with_string(
        ParameterType::TextString,
        "attached:done".into(),
    ))
    .unwrap();
    nested.action = Some(Box::new(text));
    let mut list = ScriptList::new();
    list.append_script(Box::new(outer));
    list.append_script(Box::new(nested));
    list
}

fn attached_completion_engine() -> gamelogic::scripting::engine::ScriptEngine {
    let engine = gamelogic::scripting::engine::ScriptEngine::new_in_published_world().unwrap();
    engine
        .set_script_list_for_player(0, Some(Box::new(attached_completion_scripts())))
        .unwrap();
    engine
}

#[test]
fn authored_ai_completion_applies_metadata_and_nested_script_to_its_owner() {
    let (mut first, builder) = construction_world(1000, 7);
    first.definitions.templates.get_mut("OwnedScaffold").unwrap().docking.dock_kind =
        crate::game_logic::DockKind::SupplyCenter;
    let (mut foreign, foreign_builder) = construction_world(2000, 11);
    let make = |world: &mut GameLogic, builder| {
        world
            .create_dozer_scaffold(
                "OwnedScaffold",
                0,
                builder,
                Vec3::ZERO,
                0.0,
                Resources {
                    supplies: 300,
                    power: 0,
                },
            )
            .unwrap().expect("ObjectId")
    };
    let id = make(&mut first, builder);
    let foreign_id = make(&mut foreign, foreign_builder);
    assert_eq!(id, foreign_id);
    prime_ai_completion(&mut first, id);
    prime_ai_completion(&mut foreign, foreign_id);
    first.install_owned_script_engine(attached_completion_engine());
    foreign.install_owned_script_engine(attached_completion_engine());
    first
        .behavior.ai_manager
        .ai_players
        .get_mut(&0)
        .unwrap()
        .building_queue[0]
        .completion = Some(crate::ai::AuthoredStructureCompletion {
        name: "AuthoredStructure".into(),
        script: "AuthoredCompletion".into(),
        health_percent: 25,
        unsellable: true,
    });
    first.timing.frame = 9000;
    first.notify_structure_construction_complete(id).unwrap();
    let object = first.host_object(id).unwrap();
    assert_eq!(object.identity.name, "AuthoredStructure");
    assert_eq!(object.active_body_ledger.health.current, 225.0);
    assert!(object.is_script_unsellable());
    assert!(!object.status.under_construction);
    assert_eq!(first.scenario.scripting.new_script_messages, ["attached:done"]);
    assert!(
        first.scenario.scripting.session_scripts.is_some(),
        "interpreter remains callback visible"
    );
    assert!(
        crate::game_logic::host_preorder_create::has_preorder_model_bit(
            object.model_condition_bits
        )
    );
    let pad = &first.behavior.ai_manager.ai_players[&0].building_queue[0];
    assert!(pad.supply_building);
    assert_eq!(pad.current_gatherers, -1);
    assert!(pad.desired_gatherers >= 1);
    assert!(
        !foreign
            .host_object(foreign_id)
            .unwrap()
            .is_script_unsellable()
    );
    assert_eq!(foreign.host_object(foreign_id).unwrap().active_body_ledger.health.current, 1.0);
    assert!(foreign.scenario.scripting.new_script_messages.is_empty());
    assert_eq!(foreign.behavior.ai_manager.ai_players[&0].next_building_time, 700.0);
    first.notify_structure_construction_complete(id).unwrap();
    assert_eq!(
        first.scenario.scripting.new_script_messages.len(),
        1,
        "completion must not replay attachment"
    );
}

#[test]
fn ordinary_completion_records_canonical_academy_exactly_once() {
    let (mut world, builder) = construction_world(1000, 7);
    world
        .definitions.templates
        .get_mut("OwnedScaffold")
        .unwrap()
        .add_kind_of(KindOf::FSSupplyCenter)
        .add_kind_of(KindOf::FSBarracks);
    let id = world
        .create_dozer_scaffold(
            "OwnedScaffold",
            0,
            builder,
            Vec3::ZERO,
            0.0,
            Resources {
                supplies: 300,
                power: 0,
            },
        )
        .unwrap().expect("ObjectId");
    world.timing.frame = 9000;
    assert!(
        !world
            .get_player(0)
            .unwrap()
            .academy_stats
            .had_a_supply_center()
    );
    world.notify_structure_construction_complete(id).unwrap();
    assert!(
        world
            .get_player(0)
            .unwrap()
            .academy_stats
            .had_a_supply_center()
    );
    let expected = world.get_player(0).unwrap().academy_stats.serialize();
    world.notify_structure_construction_complete(id).unwrap();
    assert_eq!(
        world.get_player(0).unwrap().academy_stats.serialize(),
        expected
    );
}

#[test]
fn completion_callback_executes_attachment_with_already_borrowed_interpreter() {
    use crate::game_logic::ScriptExecution;
    use game_engine::common::name_key_generator::NameKeyNamespace;
    use generals_sim::scripting::interpreter::ScriptInterpreter;

    let (mut world, builder) = construction_world(1000, 7);
    let id = world
        .create_dozer_scaffold(
            "OwnedScaffold",
            0,
            builder,
            Vec3::ZERO,
            0.0,
            Resources {
                supplies: 300,
                power: 0,
            },
        )
        .unwrap().expect("ObjectId");
    prime_ai_completion(&mut world, id);
    world
        .behavior.ai_manager
        .ai_players
        .get_mut(&0)
        .unwrap()
        .building_queue[0]
        .completion = Some(crate::ai::AuthoredStructureCompletion {
        name: "BorrowedCompletion".into(),
        script: "AuthoredCompletion".into(),
        health_percent: 75,
        unsellable: true,
    });
    let detached = world.scenario.scripting.session_scripts.take().unwrap();
    let detached_frame = detached.interpreter().object_count_changed_frame();
    let runtime = ScriptInterpreter::new(1, &mut NameKeyNamespace::default());
    runtime
        .install_script_list(
            0,
            Some(Box::new(attached_completion_scripts())),
            |_, _| panic!("attached scripts do not draw during admission"),
            |_| None,
        )
        .unwrap();
    world
        .notify_structure_construction_complete_with_interpreter(id, ScriptExecution(&runtime))
        .unwrap();
    assert_eq!(world.scenario.scripting.new_script_messages, ["attached:done"]);
    assert_eq!(world.host_object(id).unwrap().active_body_ledger.health.current, 675.0);
    assert_eq!(runtime.object_count_changed_frame(), world.timing.frame);
    assert_eq!(detached.interpreter().object_count_changed_frame(), detached_frame);
    assert!(world.scenario.scripting.session_scripts.is_none());

    world.scenario.scripting.session_scripts = Some(detached);
    world.notify_structure_construction_complete(id).unwrap();
    assert_eq!(world.scenario.scripting.new_script_messages.len(), 1);
}

#[test]
fn rebuilt_structure_callback_rebinds_only_exact_owned_hole_successor() {
    let (mut world, builder) = construction_world(1000, 7);
    let structure = world
        .create_dozer_scaffold(
            "OwnedScaffold",
            0,
            builder,
            Vec3::ZERO,
            0.0,
            Resources {
                supplies: 300,
                power: 0,
            },
        )
        .unwrap().expect("ObjectId");
    let hole = world
        .create_object_for_player("OwnedDozer", 0, Vec3::ZERO)
        .unwrap();
    let unrelated_hole = world
        .create_object_for_player("OwnedDozer", 0, Vec3::ZERO)
        .unwrap();
    world
        .host_object_mut(hole)
        .unwrap()
        .life.rebuild_hole
        .present = true;
    world
        .host_object_mut(hole)
        .unwrap()
        .life.rebuild_hole
        .reconstructing_id = Some(structure);
    world
        .host_object_mut(unrelated_hole)
        .unwrap()
        .life.rebuild_hole
        .present = true;
    prime_ai_completion(&mut world, structure);
    let ai = world.behavior.ai_manager.ai_players.get_mut(&0).unwrap();
    let mut unrelated = ai.building_queue[0].clone();
    unrelated.object_id = Some(unrelated_hole);
    ai.building_queue[0].object_id = Some(hole);
    ai.building_queue[0].completion = Some(crate::ai::AuthoredStructureCompletion {
        name: "MustNotApply".into(),
        script: "AuthoredCompletion".into(),
        health_percent: 25,
        unsellable: true,
    });
    ai.building_queue.insert(0, unrelated);
    world.install_owned_script_engine(attached_completion_engine());
    world.notify_owned_ai_structure_produced(structure);
    let ai = &world.behavior.ai_manager.ai_players[&0];
    assert_eq!(ai.building_queue[0].object_id, Some(unrelated_hole));
    assert_eq!(ai.building_queue[1].object_id, Some(structure));
    assert_eq!(ai.next_building_time, 0.0);
    assert_eq!(ai.next_team_queue_time, 0.0);
    assert_ne!(world.host_object(structure).unwrap().identity.name, "MustNotApply");
    assert_eq!(world.host_object(structure).unwrap().active_body_ledger.health.current, 1.0);
    assert!(
        world
            .host_object(structure)
            .unwrap()
            .status
            .under_construction
    );
    assert!(world.scenario.scripting.new_script_messages.is_empty());
}

#[test]
fn retiring_wall_drops_the_deck_without_splatting_its_occupant() {
    use generals_sim::pathfinding::{PathfindCellType, PathfindLayerEnum};

    let deck = Vec3::new(85.0, 12.0, 85.0);
    let fixture = || {
        let (mut world, _) = construction_world(1000, 0);
        let mut wall = ThingTemplate::new("RetiringWall");
        wall.add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::Immobile)
            .add_kind_of(KindOf::WalkOnTopOfWall)
            .set_health(500.0);
        wall.geometry.geometry_info.authored = true;
        wall.geometry.geometry_info.geom_type = crate::game_logic::HostGeometryType::Box;
        wall.geometry.geometry_info.major_radius = 35.0;
        wall.geometry.geometry_info.minor_radius = 35.0;
        wall.destruction.authored_instant_death = Some(vec![Default::default()]);
        world.definitions.templates.insert("RetiringWall".into(), wall);

        let mut infantry = ThingTemplate::new("WallOccupant");
        infantry.add_kind_of(KindOf::Infantry).set_health(100.0);
        world.definitions.templates.insert("WallOccupant".into(), infantry);

        let ground = Vec3::new(deck.x, 0.0, deck.z);
        let wall = world.create_object_for_player("RetiringWall", 0, ground).unwrap();
        let occupant = world.create_object_for_player("WallOccupant", 0, deck).unwrap();
        world.host_object_mut(occupant).unwrap().motion.pathfind_layer = PathfindLayerEnum::Wall as u8;
        world.pathfinding_system.sync_wall_pieces_from_objects(world.objects.read(), deck.y);
        assert!(world.pathfinding_system.is_point_on_wall(deck));
        (world, wall, occupant)
    };
    let (mut world, wall, occupant) = fixture();
    let (mut peer, peer_wall, peer_occupant) = fixture();
    assert_eq!((wall, occupant), (peer_wall, peer_occupant));

    let hit = world.apply_owned_kill(
        wall,
        crate::game_logic::combat::DamageType::Unresistable,
        crate::game_logic::host_usa_pilot::HostDeathType::Normal,
    ).unwrap().unwrap();
    assert!(hit.destroyed);
    assert!(world.pending_object_removal_snapshot().iter().any(|removal| {
        removal.id == wall && removal.needs_death_effects()
    }));
    peer.destroy_object(peer_wall).unwrap();

    let deck_cell = world.pathfinding_system.grid.world_to_grid(deck);
    for world in [&world, &peer] {
        // GameLogic.cpp:3971 compacts membership immediately. The raw Wall
        // allocation keeps its classified deck until Object.cpp:584.
        assert!(world.host_object(wall).is_some());
        assert_eq!(world.pathfinding_system.grid.wall_piece_count(), 0);
        assert_eq!(
            world.pathfinding_system.grid.layer_cell_type(PathfindLayerEnum::Wall as u8, deck_cell),
            Some(PathfindCellType::Clear),
        );
    }

    world.process_destroy_list();
    assert!(peer.host_object(wall).is_some());
    assert_eq!(
        peer.pathfinding_system.grid.layer_cell_type(PathfindLayerEnum::Wall as u8, deck_cell),
        Some(PathfindCellType::Clear),
    );
    peer.process_destroy_list();

    for world in [&world, &peer] {
        assert!(world.host_object(wall).is_none());
        assert_eq!(
            world.pathfinding_system.grid.layer_cell_type(PathfindLayerEnum::Wall as u8, deck_cell),
            None,
        );
        // GameLogic.cpp:2498-2505 unlinks the retired piece before the
        // destructor. AIPathfind.cpp:3733 cannot resolve its impact footprint.
        assert_eq!(
            world.host_object(occupant).map(|object| object.active_body_ledger.health.current),
            Some(100.0),
        );
    }
}

#[test]
fn last_dozer_frame_splats_the_live_wall_layer_before_leaving_the_site() {
    use crate::game_logic::host_usa_pilot::HostDeathType;
    use generals_sim::pathfinding::PathfindLayerEnum;

    let (mut world, builder) = construction_world(1000, 0);
    let wall_template = world.definitions.templates.get_mut("OwnedScaffold").unwrap();
    wall_template
        .add_kind_of(KindOf::Immobile)
        .add_kind_of(KindOf::WalkOnTopOfWall);
    wall_template.geometry.geometry_info.authored = true;
    wall_template.geometry.geometry_info.geom_type = crate::game_logic::HostGeometryType::Box;
    wall_template.geometry.geometry_info.major_radius = 30.0;
    wall_template.geometry.geometry_info.minor_radius = 30.0;
    wall_template.construction.build_time = 1.0;

    let site_position = Vec3::new(105.0, 0.0, 105.0);
    let site = world.create_dozer_scaffold(
        "OwnedScaffold", 0, builder, site_position, 0.0,
        Resources { supplies: 0, power: 0 },
    ).unwrap().expect("wall scaffold");
    world.host_object_mut(site).unwrap().work.construction.percent = 0.9999;

    let mut infantry = ThingTemplate::new("WallBuildOccupant");
    infantry.add_kind_of(KindOf::Infantry).set_health(100.0);
    world.definitions.templates.insert("WallBuildOccupant".into(), infantry);
    // C++ checks the actual layer, independently of height above the terrain.
    let wall_position = Vec3::new(site_position.x, 4.0, site_position.z);
    let ground_position = Vec3::new(site_position.x, 12.0, site_position.z);
    let victim = world.create_object_for_player("WallBuildOccupant", 0, wall_position).unwrap();
    let ground = world.create_object_for_player("WallBuildOccupant", 0, ground_position).unwrap();
    world.host_object_mut(victim).unwrap().motion.pathfind_layer = PathfindLayerEnum::Wall as u8;
    world.host_object_mut(ground).unwrap().motion.pathfind_layer = PathfindLayerEnum::Ground as u8;
    world.pathfinding_system.sync_wall_pieces_from_objects(world.objects.read(), 12.0);
    assert!(world.pathfinding_system.is_point_on_wall(site_position));

    let mut observed_completion = false;
    let completed = world.fixture_dozer_build_frame_with_completion_observer(
        builder, site, &mut Default::default(),
        |live, seen_builder, seen_site| {
            observed_completion = true;
            assert_eq!((seen_builder, seen_site), (builder, site));
            assert!(!live.host_object(site).unwrap().status.under_construction);
            let affected = live.host_object(victim).unwrap();
            assert_eq!(affected.active_body_ledger.health.current, 0.0);
            assert_eq!(affected.status.death.kind, HostDeathType::Splatted);
            assert_eq!(affected.condition.damage.last_damage_source, Some(victim));
            assert_eq!(live.host_object(ground).unwrap().active_body_ledger.health.current, 100.0);
            assert!(!live.pathfinding_system.is_point_on_wall(site_position));
        },
    ).expect("last dozer contribution");
    assert!(completed);
    assert!(observed_completion);
}
