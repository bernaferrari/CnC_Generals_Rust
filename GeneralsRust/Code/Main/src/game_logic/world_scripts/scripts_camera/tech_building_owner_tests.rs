//! C++ ScriptConditions.cpp:2233: live tech search and persistent result latch.
use super::script_execution_driver::HostScriptExecutionDriver;
use super::*;
use game_engine::common::game_common::Relationship;
use generals_sim::scripting::program::{
    Condition, ConditionType, OrCondition, Parameter, ParameterType, Script, ScriptAction,
    ScriptActionType, ScriptList,
};
use gamelogic::scripting::engine::ScriptEngine;

fn condition(player: &str, area: &str, distance: f32) -> Condition {
    let mut condition = Condition::new(ConditionType::SkirmishTechBuildingWithinDistance);
    condition
        .add_parameter(Parameter::with_string(ParameterType::Side, player.into()))
        .unwrap();
    condition
        .add_parameter(Parameter::with_real(ParameterType::Real, distance))
        .unwrap();
    condition
        .add_parameter(Parameter::with_string(
            ParameterType::TriggerArea,
            area.into(),
        ))
        .unwrap();
    condition
}

fn observing_engine(condition: Condition, side: usize) -> ScriptEngine {
    let mut branch = OrCondition::new();
    branch.set_first_and_condition(Some(Box::new(condition)));
    let mut action = ScriptAction::new(ScriptActionType::IncrementCounter);
    // CPP ScriptActions::addCounter: amount first, counter name second.
    action
        .add_parameter(Parameter::with_int(ParameterType::Int, 1))
        .unwrap();
    action
        .add_parameter(Parameter::with_string(
            ParameterType::Counter,
            "ObservedTech".into(),
        ))
        .unwrap();
    let mut script = Script::new();
    script.script_name = "ObserveOwnedTech".into();
    script.is_one_shot = false;
    script.condition = Some(Box::new(branch));
    script.action = Some(Box::new(action));
    let mut list = ScriptList::new();
    list.append_script(Box::new(script));
    let mut engine = ScriptEngine::new_in_published_world().unwrap();
    engine.set_counter("ObservedTech", 0).unwrap();
    engine
        .set_script_list_for_player(side, Some(Box::new(list)))
        .unwrap();
    engine
}

fn tick(engine: &ScriptEngine, world: &mut GameLogic) -> i32 {
    let context = world.script_context();
    engine
        .update_with_driver(
            context,
            &mut HostScriptExecutionDriver::with_interpreter(world, engine),
        )
        .unwrap();
    world.timing.frame += 1;
    engine.get_counter("ObservedTech").unwrap().value
}

fn world() -> (GameLogic, ObjectId) {
    let mut world = GameLogic::new();
    world.battle.bounds.world_min = Vec3::ZERO;
    world.battle.bounds.world_max = Vec3::splat(1000.0);
    world.add_player(Player::new(1, Team::USA, "Viewer", true).with_script_identity("Viewer"));
    world.add_player(Player::new(2, Team::USA, "Other", false).with_script_identity("Other"));
    world
        .roster.players
        .get_mut(&1)
        .unwrap()
        .set_map_relationship(2, Relationship::Enemies);
    let trigger = game_engine::polygon_trigger::PolygonTrigger::new(
        1,
        "HomeBase".into(),
        vec![
            glam::IVec3::new(0, 0, 0),
            glam::IVec3::new(20, 20, 0),
        ],
    );
    world
        .host_trigger_world
        .lock()
        .unwrap()
        .set_trigger_areas(&[trigger.clone()]);
    world
        .services.world_services
        .terrain()
        .write()
        .unwrap()
        .regions_mut().replace_triggers([trigger]);
    let mut template = ThingTemplate::new("OwnedTech");
    template
        .add_kind_of(KindOf::TechBuilding)
        .add_kind_of(KindOf::Structure)
        .set_health(100.0);
    world.definitions.templates.insert(template.name.clone(), template);
    let id = world
        .create_object_for_player("OwnedTech", 2, Vec3::new(10.0, 500.0, 10.0))
        .unwrap();
    world.host_object_mut(id).unwrap().identity.team_instance_name = "OtherTechTeam".into();
    (world, id)
}

fn admitted_world(mode: GameMode, relationship: Relationship) -> (GameLogic, ObjectId) {
    let mut config = crate::skirmish_config::golden_skirmish_config("OwnedTechAdmission.map");
    config.slots[1].slot_index = 3;
    let mut closed_slot = config.slots[1].clone();
    closed_slot.slot_index = 1;
    closed_slot.is_active = false;
    config.slots.insert(1, closed_slot);

    let mut world = crate::skirmish_config::lobby_definition_tests::slot_world_with_objects(&[
        crate::fixture_content::FixtureObject::new("OwnedTech")
            .kind_of("TECH_BUILDING STRUCTURE")
            .health(100.0),
    ]);
    let config = crate::skirmish_config::lobby_definition_tests::slot_config(&world, &config);
    crate::skirmish_config::apply_skirmish_config_for_mode(&mut world, &config, mode).unwrap();
    assert_eq!(world.roster.players[&0].map_side.map_player_name, "player0");
    assert_eq!(world.roster.players[&3].map_side.map_player_name, "player3");
    world
        .roster.players
        .get_mut(&0)
        .unwrap()
        .set_map_relationship(3, relationship);
    world.battle.bounds.world_min = Vec3::ZERO;
    world.battle.bounds.world_max = Vec3::splat(1000.0);
    let trigger = game_engine::polygon_trigger::PolygonTrigger::new(
        1,
        "HomeBase".into(),
        vec![
            glam::IVec3::new(0, 0, 0),
            glam::IVec3::new(20, 20, 0),
        ],
    );
    world
        .host_trigger_world
        .lock()
        .unwrap()
        .set_trigger_areas(&[trigger]);

    let mut civilian = Dict::new();
    civilian.set_ascii_string(
        game_engine::common::well_known_keys::key_player_name(),
        "PlyrCivilian",
    );
    civilian.set_ascii_string(
        game_engine::common::well_known_keys::key_player_faction(),
        "FactionCivilian",
    );
    let mut faction = Dict::new();
    faction.set_ascii_string(
        game_engine::common::well_known_keys::key_player_name(),
        "MapFactionSource",
    );
    faction.set_ascii_string(
        game_engine::common::well_known_keys::key_player_faction(),
        "FactionGLA",
    );
    let team_definitions =
        world.sync_legacy_sides_list_from_dicts(&[civilian, faction], &[], &[], &[], None);
    assert!(world.sync_legacy_team_factory_from_team_dicts(&team_definitions));
    assert_eq!(
        world.definitions.player_setup.prepared_map_sides.find_side_info(
            "player0",
            game_engine::common::well_known_keys::key_player_name
        ),
        Some(1)
    );
    assert_eq!(
        world.definitions.player_setup.prepared_map_sides.find_side_info(
            "player3",
            game_engine::common::well_known_keys::key_player_name
        ),
        Some(2)
    );

    let id = world
        .create_object_for_player("OwnedTech", 3, Vec3::new(10.0, 0.0, 10.0))
        .unwrap();
    (world, id)
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn live_tech_condition_ignores_foreign_registry_and_world_lifecycle() {
    super::sequential_actor_tests::isolated(
        module_path!(),
        "live_tech_condition_ignores_foreign_registry_and_world_lifecycle",
        || {
            let (mut first, id) = world();
            let (mut second, other) = world();
            assert_eq!(id, other);
            first.rules.match_rules.game_mode = GameMode::Skirmish;
            second.rules.match_rules.game_mode = GameMode::Skirmish;
            second
                .roster.players
                .get_mut(&1)
                .unwrap()
                .set_map_relationship(2, Relationship::Allies);
            let foreign = Arc::new(RwLock::new(gamelogic::object::Object::new_for_xfer_load(
                id.0, 100.0,
            )));
            gamelogic::object::registry::OBJECT_REGISTRY.register_object(id.0, &foreign);
            let first_engine = observing_engine(condition("Viewer", "HomeBase", 0.0), 1);
            let second_engine = observing_engine(condition("Viewer", "HomeBase", 0.0), 1);
            assert_eq!(
                tick(&first_engine, &mut first),
                1,
                "live owner is authoritative despite a foreign Core registry member"
            );
            assert_eq!(tick(&second_engine, &mut second), 0);
            // Completed searches latch independently, including a false search.
            first.set_fixture_object_position(id, Vec3::splat(900.0));
            second
                .roster.players
                .get_mut(&1)
                .unwrap()
                .set_map_relationship(2, Relationship::Enemies);
            assert_eq!(tick(&first_engine, &mut first), 2);
            assert_eq!(tick(&second_engine, &mut second), 0);
            second.reset();
            assert_eq!(tick(&first_engine, &mut first), 3);
            let viewer = first.roster.players.remove(&1).unwrap();
            assert_eq!(
                tick(&first_engine, &mut first),
                3,
                "missing player takes precedence over a cached true result"
            );
            first.add_player(viewer);
            assert_eq!(tick(&first_engine, &mut first), 4);
            assert!(Arc::ptr_eq(
                &gamelogic::object::registry::OBJECT_REGISTRY
                    .get_object(id.0)
                    .unwrap(),
                &foreign
            ));
        },
    );
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn admitted_sparse_lobby_and_replay_names_drive_tech_queries_after_restore() {
    super::sequential_actor_tests::isolated(
        module_path!(),
        "admitted_sparse_lobby_and_replay_names_drive_tech_queries_after_restore",
        || {
            use crate::save_load::SnapshotBuilder;

            for mode in [GameMode::Skirmish, GameMode::Replay] {
                let (mut enemy_world, id) = admitted_world(mode, Relationship::Enemies);
                let (mut ally_world, peer_id) = admitted_world(mode, Relationship::Allies);
                assert_eq!(id, peer_id, "same-ID worlds use independent admissions");
                assert_eq!(enemy_world.roster.players[&3].map_side.map_player_name, "player3");
                assert_eq!(
                    enemy_world
                        .definitions.player_setup.prepared_map_sides
                        .get_side_info(2)
                        .unwrap()
                        .get_dict()
                        .get_ascii_string(game_engine::common::well_known_keys::key_player_name()),
                    "player3",
                    "the authored dictionary's side ordinal differs from the host ID"
                );

                // ScriptConditions.cpp:2240-2242 latches the search in the
                // Condition's custom data, so each world owns its own engine.
                let engine = observing_engine(condition("player0", "HomeBase", 0.0), 1);
                let ally_engine = observing_engine(condition("player0", "HomeBase", 0.0), 1);
                assert_eq!(tick(&engine, &mut enemy_world), 1);
                assert_eq!(tick(&ally_engine, &mut ally_world), 0);

                let snapshotter = SnapshotBuilder::new();
                let snapshot = snapshotter.create_world_snapshot(&enemy_world).unwrap();
                let encoded = generals_save::codec::encode(&snapshot).unwrap();
                let decoded =
                    crate::save_load::snapshot::decode_bincode_world_snapshot(&encoded).unwrap();
                let (mut restored, restored_id) = admitted_world(mode, Relationship::Neutral);
                assert_eq!(restored_id, id);
                snapshotter
                    .restore_from_snapshot(&decoded, &mut restored)
                    .unwrap();
                assert_eq!(restored.roster.players[&0].map_side.map_player_name, "player0");
                assert_eq!(restored.roster.players[&3].map_side.map_player_name, "player3");
                assert_eq!(
                    restored.definitions.player_setup.prepared_map_sides.find_side_info(
                        "player3",
                        game_engine::common::well_known_keys::key_player_name
                    ),
                    Some(2)
                );
                assert_eq!(
                    tick(
                        &observing_engine(condition("player0", "HomeBase", 0.0), 1),
                        &mut restored
                    ),
                    1,
                    "restored identity and relationship still select the receiving world"
                );
            }
        },
    );
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn live_tech_condition_retries_missing_trigger_but_latches_empty_search() {
    super::sequential_actor_tests::isolated(
        module_path!(),
        "live_tech_condition_retries_missing_trigger_but_latches_empty_search",
        || {
            let (mut world, id) = world();
            let engine = observing_engine(condition("Viewer", "LaterArea", 0.0), 1);
            assert_eq!(tick(&engine, &mut world), 0);
            let trigger = game_engine::polygon_trigger::PolygonTrigger::new(
                2,
                "LaterArea".into(),
                vec![
                    glam::IVec3::new(0, 0, 0),
                    glam::IVec3::new(20, 20, 0),
                ],
            );
            world
                .host_trigger_world
                .lock()
                .unwrap()
                .set_trigger_areas(&[trigger]);
            assert_eq!(
                tick(&engine, &mut world),
                1,
                "missing trigger must not cache false"
            );
            world.objects.remove(&id);
            let empty = observing_engine(condition("Viewer", "LaterArea", 0.0), 1);
            assert_eq!(tick(&empty, &mut world), 0);
            world
                .create_object_for_player("OwnedTech", 2, Vec3::new(10.0, 0.0, 10.0))
                .unwrap();
            assert_eq!(
                tick(&empty, &mut world),
                0,
                "a valid empty search caches false"
            );
        },
    );
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn live_tech_search_preserves_center_distance_and_team_affiliation() {
    super::sequential_actor_tests::isolated(
        module_path!(),
        "live_tech_search_preserves_center_distance_and_team_affiliation",
        || {
            let (mut world, id) = world();
            let observed = |world: &mut GameLogic, distance| {
                tick(
                    &observing_engine(condition("Viewer", "HomeBase", distance), 1),
                    world,
                )
            };
            assert_eq!(
                observed(&mut world, 0.0),
                1,
                "altitude does not affect FROM_CENTER_2D"
            );
            world.roster.players.get_mut(&1).unwrap().is_alive = false;
            world.roster.players.get_mut(&2).unwrap().is_alive = false;
            world
                .roster.players
                .get_mut(&1)
                .unwrap()
                .set_map_relationship(2, Relationship::Allies);
            assert_eq!(
                observed(&mut world, 0.0),
                0,
                "defeat does not erase stored affiliation"
            );
            world.roster.players.get_mut(&1).unwrap().is_alive = true;
            world.roster.players.get_mut(&2).unwrap().is_alive = true;
            world
                .roster.players
                .get_mut(&1)
                .unwrap()
                .set_map_relationship(2, Relationship::Enemies);
            world.host_object_mut(id).unwrap().status.effectively_dead = true;
            assert_eq!(
                observed(&mut world, 0.0),
                1,
                "C++ tech filters do not reject dead objects"
            );
            world.host_object_mut(id).unwrap().status.effectively_dead = false;
            let target_team = world.host_object(id).unwrap().identity.team_instance_id.unwrap();
            world
                .roster.players
                .get_mut(&1)
                .unwrap()
                .set_team_relationship_override(target_team, Relationship::Allies);
            assert_eq!(
                observed(&mut world, 0.0),
                0,
                "team override precedes player relation"
            );
            world
                .roster.players
                .get_mut(&1)
                .unwrap()
                .set_team_relationship_override(target_team, Relationship::Neutral);
            assert_eq!(
                observed(&mut world, 0.0),
                1,
                "neutral tech passes the not-allies filter"
            );
            world.host_object_mut(id).unwrap().owner_player_id = Some(1);
            assert_eq!(
                observed(&mut world, 0.0),
                0,
                "self ownership is excluded independently of affiliation"
            );
            world.host_object_mut(id).unwrap().owner_player_id = Some(2);
            // Radius sqrt(200) + extra =5 exactly. C++ uses strict center distance.
            let extra = 5.0 - 200.0_f32.sqrt();
            world.set_fixture_object_position(id, Vec3::new(15.0, 500.0, 10.0));
            assert_eq!(observed(&mut world, extra), 0);
            world.set_fixture_object_position(id, Vec3::new(14.0, 500.0, 10.0));
            assert_eq!(
                observed(&mut world, extra),
                1,
                "negative extra distance shrinks the positive search radius"
            );
            world.set_fixture_object_position(id, Vec3::new(-1.0, 0.0, 10.0));
            assert_eq!(observed(&mut world, 100.0), 0, "off-map tech is excluded");
        },
    );
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn owned_tech_aliases_use_explicit_current_player_and_enemy_perimeter() {
    super::sequential_actor_tests::isolated(
        module_path!(),
        "owned_tech_aliases_use_explicit_current_player_and_enemy_perimeter",
        || {
            use generals_sim::scripting::program::{LOCAL_PLAYER, THIS_PLAYER, THIS_PLAYER_ENEMY};
            use generals_sim::scripting::driver::ScriptExecutionDriver;
            use generals_sim::scripting::world::ScriptOwnerQuery;
            let (mut world, id) = world();
            world.roster.players.get_mut(&1).unwrap().start_position = 2;
            world.roster.players.get_mut(&2).unwrap().start_position = 5;
            world.roster.players.get_mut(&1).unwrap().map_side.is_skirmish_ai = true;
            world
                .behavior.ai_manager
                .add_ai_player(1, Team::USA, crate::ai::AIDifficulty::Easy);
            world
                .behavior.ai_manager
                .ai_players
                .get_mut(&1)
                .unwrap()
                .enemy_player_id = Some(2);
            let areas = ["InnerPerimeter3", "OuterPerimeter6", THIS_PLAYER].map(|name| {
                game_engine::polygon_trigger::PolygonTrigger::new(
                    3,
                    name.into(),
                    vec![
                        glam::IVec3::new(0, 0, 0),
                        glam::IVec3::new(20, 20, 0),
                    ],
                )
            });
            world
                .host_trigger_world
                .lock()
                .unwrap()
                .set_trigger_areas(&areas);
            // Query capability receives the executing player explicitly. The
            // broader prepared-side -> host-player admission is a separate
            // migration; this fixture must not assume side index == host ID.
            let query = |world: &mut GameLogic, player: &str, area: &str, current: Option<&str>| {
                let mut driver = HostScriptExecutionDriver::new(world);
                let ScriptOwnerQuery::Present(owner) = driver.condition_player_id(player, 0, current) else {
                    return ScriptOwnerQuery::Missing;
                };
                driver.tech_building_within_distance(owner, 0.0, area, current)
            };
            for player in [THIS_PLAYER, LOCAL_PLAYER] {
                assert_eq!(
                    query(
                        &mut world,
                        player,
                        "[Skirmish]MyInnerPerimeter",
                        Some("Viewer")
                    ),
                    ScriptOwnerQuery::Present(true)
                );
            }
            assert_eq!(
                query(&mut world, "Viewer", THIS_PLAYER, Some("Viewer")),
                ScriptOwnerQuery::Present(true),
                "location names remain literal"
            );
            assert_eq!(
                query(
                    &mut world,
                    "Viewer",
                    "[Skirmish]EnemyOuterPerimeter",
                    Some("Viewer")
                ),
                ScriptOwnerQuery::Present(true)
            );
            // SIDE determines affiliation; perimeter still uses CURRENT player.
            world.host_object_mut(id).unwrap().owner_player_id = Some(1);
            world
                .roster.players
                .get_mut(&2)
                .unwrap()
                .set_map_relationship(1, Relationship::Enemies);
            assert_eq!(
                query(
                    &mut world,
                    THIS_PLAYER_ENEMY,
                    "[Skirmish]MyInnerPerimeter",
                    Some("Viewer")
                ),
                ScriptOwnerQuery::Present(true)
            );
            assert_eq!(
                query(&mut world, THIS_PLAYER_ENEMY, "InnerPerimeter3", None),
                ScriptOwnerQuery::Missing
            );
            assert_eq!(
                query(&mut world, "PlyrUSA", "InnerPerimeter3", Some("Viewer")),
                ScriptOwnerQuery::Missing,
                "faction is not a player identity"
            );
            world.host_object_mut(id).unwrap().owner_player_id = Some(2);
            world.roster.players.get_mut(&1).unwrap().map_side.map_player_name = "AuthoredViewer".into();
            assert_eq!(
                query(
                    &mut world,
                    THIS_PLAYER,
                    "InnerPerimeter3",
                    Some("AuthoredViewer")
                ),
                ScriptOwnerQuery::Present(true)
            );
            assert_eq!(
                query(
                    &mut world,
                    "Viewer",
                    "InnerPerimeter3",
                    Some("AuthoredViewer")
                ),
                ScriptOwnerQuery::Missing,
                "display label is not an authored name key"
            );
            // Exact authored names resolve through receiving Players, not by
            // parsing a player suffix as a host ID.
            world.roster.players.get_mut(&2).unwrap().map_side.map_player_name = "AuthoredOther".into();
            let mut sparse_viewer = world.roster.players.remove(&1).unwrap();
            sparse_viewer.id = 3;
            world.roster.players.insert(3, sparse_viewer);
            for mode in [
                GameMode::Skirmish,
                GameMode::Multiplayer,
                GameMode::Lan,
                GameMode::Internet,
                GameMode::Replay,
            ] {
                world.rules.match_rules.game_mode = mode;
                let mut driver = HostScriptExecutionDriver::new(&mut world);
                assert_eq!(
                    driver.condition_player_id("AuthoredViewer", 0, Some("AuthoredViewer")),
                    ScriptOwnerQuery::Present(3)
                );
                assert_eq!(
                    driver.tech_building_within_distance(
                        3,
                        0.0,
                        "InnerPerimeter3",
                        Some("AuthoredViewer")
                    ),
                    ScriptOwnerQuery::Present(true)
                );
            }
        },
    );
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn true_condition_calibrates_runtime_counter_witness() {
    super::sequential_actor_tests::isolated(
        module_path!(),
        "true_condition_calibrates_runtime_counter_witness",
        || {
            let (mut world, _) = world();
            let engine = observing_engine(Condition::new(ConditionType::ConditionTrue), 1);
            assert_eq!(tick(&engine, &mut world), 1);
            assert_eq!(tick(&engine, &mut world), 2);
        },
    );
}

#[test]
fn warehouse_condition_values_receiving_signed_boxes_and_current_price() {
    use game_engine::common::ini::ini_game_data::ProductionEnergyRules;

    let make_world = |price| {
        let mut world = GameLogic::new();
        world.admit_object_ini_sources([("SupplyCondition.ini".into(), "Object ConditionWarehouse\nKindOf = STRUCTURE SUPPLY_SOURCE\nBody = ActiveBody Body\nMaxHealth = 100\nInitialHealth = 100\nEnd\nBehavior = SupplyWarehouseDockUpdate Dock\nStartingBoxes = 1\nEnd\nEnd\n".into())]).unwrap();
        world.admit_production_energy_base(ProductionEnergyRules { value_per_supply_box: price, ..Default::default() });
        world.add_player(Player::new(1, Team::USA, "Viewer", true).with_script_identity("Viewer"));
        let trigger = game_engine::polygon_trigger::PolygonTrigger::new(
            1, "PriceTest".into(),
            vec![glam::IVec3::new(0, 0, 0), glam::IVec3::new(20, 20, 0)],
        );
        world.host_trigger_world.lock().unwrap().set_trigger_areas(&[trigger]);
        let warehouse = world.create_object("ConditionWarehouse", Team::Neutral, Vec3::new(10.0, 0.0, 10.0)).unwrap();
        (world, warehouse)
    };
    let check = |world: &mut GameLogic, threshold| {
        let mut c = Condition::new(ConditionType::SkirmishSuppliesValueWithinDistance);
        c.add_parameter(Parameter::with_string(ParameterType::Side, "Viewer".into())).unwrap();
        c.add_parameter(Parameter::with_real(ParameterType::Real, 0.0)).unwrap();
        c.add_parameter(Parameter::with_string(ParameterType::TriggerArea, "PriceTest".into())).unwrap();
        c.add_parameter(Parameter::with_real(ParameterType::Real, threshold)).unwrap();
        let mut branch = OrCondition::new();
        branch.set_first_and_condition(Some(Box::new(c)));
        let mut script = Script::new();
        script.condition = Some(Box::new(branch));
        world.with_owned_script_engine(|engine, owner| {
            owner.evaluate_owned_script_conditions(owner.script_execution_for(engine), &mut script, Some("Viewer"))
        }).unwrap()
    };
    let (mut custom, warehouse) = make_world(125);
    let (mut stock, peer) = make_world(75);
    assert_eq!(warehouse, peer);
    assert!(check(&mut custom, 100.0));
    assert!(!check(&mut stock, 100.0));
    assert!(!check(&mut custom, 125.0));
    custom.host_object_mut(warehouse).unwrap().set_warehouse_boxes(-1);
    assert!(check(&mut custom, 1_000_000.0));
    custom.host_object_mut(warehouse).unwrap().status.off_map = true;
    assert!(!check(&mut custom, 1_000_000.0));
}
