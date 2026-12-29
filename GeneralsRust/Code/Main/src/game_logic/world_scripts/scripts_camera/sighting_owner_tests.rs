//! Actual Main script walks: CPP ScriptConditions1029/1086, PartitionManager738.
use super::script_execution_driver::HostScriptExecutionDriver;
use super::*;
use game_engine::common::game_common::Relationship;
use generals_sim::scripting::program::{
    Condition, ConditionType, OrCondition, Parameter, ParameterType, Script, ScriptAction,
    ScriptActionType, ScriptList,
};
use gamelogic::scripting::engine::ScriptEngine;

const OBSERVER: &str = "OwnedSightingObserver";
const TARGET: &str = "OwnedSightingTarget";
const TYPE: &str = "OwnedSightingInfantry";
const TYPES: &str = "OwnedSightingTypes";

// Each fixture owns its thread's compatibility namespace. No serialization
// lock or process-wide engine/player installation is needed by these walks.
fn isolated(run: impl FnOnce() + Send + 'static) {
    std::thread::spawn(run).join().unwrap();
}

fn world() -> (GameLogic, ObjectId, ObjectId) {
    let mut world = GameLogic::new();
    world.override_world_size(2000.0, 2000.0);
    world.add_player(Player::new(1, Team::USA, "Viewer", true).with_script_identity("Viewer"));
    world.add_player(
        Player::new(2, Team::China, "Opponent", false).with_script_identity("Opponent"),
    );
    world
        .roster.players
        .get_mut(&1)
        .unwrap()
        .set_map_relationship(2, Relationship::Enemies);
    world
        .roster.players
        .get_mut(&1)
        .unwrap()
        .set_map_relationship(1, Relationship::Allies);
    let mut template = ThingTemplate::new(TYPE);
    template.add_kind_of(KindOf::Infantry).set_health(100.0);
    world.definitions.templates.insert(TYPE.into(), template);
    let observer = world
        .create_object_for_player(TYPE, 1, Vec3::new(50.0, 0.0, 50.0))
        .unwrap();
    let target = world
        .create_object_for_player(TYPE, 2, Vec3::new(60.0, 900.0, 50.0))
        .unwrap();
    world.host_object_mut(observer).unwrap().identity.name = OBSERVER.into();
    world.host_object_mut(observer).unwrap().sensors.vision.vision_range = 20.0;
    world.host_object_mut(target).unwrap().identity.name = TARGET.into();
    world.initialize_receiving_named_cache_for_fixture();
    (world, observer, target)
}

fn enemy(unit: &str, alliance: i32, player: &str) -> Condition {
    let mut condition = Condition::new(ConditionType::EnemySighted);
    condition
        .add_parameter(Parameter::with_string(ParameterType::Unit, unit.into()))
        .unwrap();
    condition
        .add_parameter(Parameter::with_int(ParameterType::Int, alliance))
        .unwrap();
    condition
        .add_parameter(Parameter::with_string(ParameterType::Side, player.into()))
        .unwrap();
    condition
}

fn types(unit: &str, list: &str, player: &str) -> Condition {
    let mut condition = Condition::new(ConditionType::TypeSighted);
    for (kind, name) in [
        (ParameterType::Unit, unit),
        (ParameterType::ObjectType, list),
        (ParameterType::Side, player),
    ] {
        condition
            .add_parameter(Parameter::with_string(kind, name.into()))
            .unwrap();
    }
    condition
}

fn engine(condition: Condition) -> ScriptEngine {
    let mut branch = OrCondition::new();
    branch.set_first_and_condition(Some(Box::new(condition)));
    let mut action = ScriptAction::new(ScriptActionType::IncrementCounter);
    action
        .add_parameter(Parameter::with_int(ParameterType::Int, 1))
        .unwrap();
    action
        .add_parameter(Parameter::with_string(
            ParameterType::Counter,
            "Seen".into(),
        ))
        .unwrap();
    let mut script = Script::new();
    script.script_name = "ObserveSighting".into();
    script.is_one_shot = false;
    script.condition = Some(Box::new(branch));
    script.action = Some(Box::new(action));
    let mut list = ScriptList::new();
    list.append_script(Box::new(script));
    let engine = ScriptEngine::new_in_published_world().unwrap();
    engine.set_counter("Seen", 0).unwrap();
    engine
        .set_script_list_for_player(0, Some(Box::new(list)))
        .unwrap();
    engine
}

fn tick(engine: &ScriptEngine, world: &mut GameLogic) -> i32 {
    engine
        .update_with_driver(
            generals_sim::scripting::context::ScriptContext::at_frame(world.timing.frame),
            &mut HostScriptExecutionDriver::with_interpreter(world, engine),
        )
        .unwrap();
    world.timing.frame += 1;
    engine.get_counter("Seen").unwrap().value
}

fn observed(world: &mut GameLogic, condition: Condition) -> bool {
    tick(&engine(condition), world) == 1
}

fn both(world: &mut GameLogic, expected: bool) {
    assert_eq!(
        observed(world, enemy(OBSERVER, 0, "Opponent")),
        expected,
        "EnemySighted"
    );
    assert_eq!(
        observed(world, types(OBSERVER, TYPE, "Opponent")),
        expected,
        "TypeSighted"
    );
}

#[test]
fn sighting_action_walk_calibration() {
    isolated(|| {
        let (mut world, _, _) = world();
        assert_eq!(
            tick(
                &engine(Condition::new(ConditionType::ConditionTrue)),
                &mut world
            ),
            1
        );
    });
}

#[test]
fn sighting_uses_driving_world_despite_foreign_registry_and_same_ids() {
    isolated(|| {
        let (mut first, observer, target) = world();
        let (mut second, other_observer, other_target) = world();
        assert_eq!((observer, target), (other_observer, other_target));
        second.set_fixture_object_position(other_target, Vec3::new(500.0, 0.0, 500.0));
        // Existing publication is deliberately hostile input, not the query owner.
        second.inject_host_script_query_snapshot();
        let foreign = std::sync::Arc::new(std::sync::RwLock::new(
            gamelogic::object::Object::new_for_xfer_load(0xfe42_1001, 100.0),
        ));
        let registry = &gamelogic::object::registry::OBJECT_REGISTRY;
        registry.register_object(0xfe42_1001, &foreign);
        both(&mut first, true);
        both(&mut second, false);
        second.reset();
        drop(second);
        let _inert = GameLogic::new();
        both(&mut first, true);
        first.set_fixture_object_position(target, Vec3::new(500.0, 0.0, 500.0));
        both(&mut first, false);
        // Never clear a foreign fixture's registry or unregister a replacement.
        if registry
            .get_object(0xfe42_1001)
            .is_some_and(|live| std::sync::Arc::ptr_eq(&live, &foreign))
        {
            registry.unregister_object(0xfe42_1001);
        }
    });
}

#[test]
fn sighting_strict_planar_range_and_same_map_status() {
    isolated(|| {
        let (mut world, observer, target) = world();
        both(&mut world, true); // altitude ignored
        for (x, expected) in [(69.99, true), (70.0, false), (70.01, false)] {
            world.set_fixture_object_position(target, Vec3::new(x, 900.0, 50.0));
            both(&mut world, expected);
        }
        world.set_fixture_object_position(observer, Vec3::new(995.0, 0.0, 50.0));
        world.set_fixture_object_position(target, Vec3::new(1005.0, 0.0, 50.0));
        both(&mut world, false);
        world.set_fixture_object_position(observer, Vec3::new(1001.0, 0.0, 50.0));
        both(&mut world, true); // both off map is allowed
        world.set_fixture_object_position(target, Vec3::new(1000.0, 0.0, 50.0));
        both(&mut world, true); // extent edge is off map
        world.set_fixture_object_position(target, Vec3::new(999.99, 0.0, 50.0));
        both(&mut world, false);
    });
}

#[test]
fn sighting_candidate_flags_and_observer_lifetime_match_cpp_filters() {
    isolated(|| {
        let (mut world, observer, target) = world();
        world.host_object_mut(target).unwrap().status.stealthed = true;
        both(&mut world, false);
        world.host_object_mut(target).unwrap().status.detected = true;
        both(&mut world, true);
        world.host_object_mut(target).unwrap().status.detected = false;
        world.host_object_mut(target).unwrap().status.disguised = true;
        world.host_object_mut(target).unwrap().sensors.disguise.shown_template =
            Some("ForeignDisguise".into());
        both(&mut world, true); // actual type/controller, not disguise
        world
            .host_object_mut(target)
            .unwrap()
            .status
            .effectively_dead = true;
        both(&mut world, false);
        world
            .host_object_mut(target)
            .unwrap()
            .status
            .effectively_dead = false;
        world
            .host_object_mut(observer)
            .unwrap()
            .status
            .effectively_dead = true;
        world.host_object_mut(observer).unwrap().active_body_ledger.health.current = 0.0;
        both(&mut world, true); // original filter applies only to candidates
        world.host_object_mut(target).unwrap().status.destroyed = true;
        both(&mut world, true); // queued destruction has not unregistered it
        world.host_object_mut(target).unwrap().status.destroyed = false;
        world.host_object_mut(target).unwrap().active_body_ledger.health.current = 0.0;
        both(&mut world, true); // health alone is not the effectively-dead bit
        world.host_object_mut(target).unwrap().owner_player_id = Some(1);
        assert!(!observed(&mut world, types(OBSERVER, TYPE, "Opponent")));
        world.objects.remove(&target);
        assert!(
            !observed(&mut world, types(OBSERVER, TYPE, "Viewer")),
            "self excluded"
        );
    });
}

#[test]
fn sighting_respects_enclosing_containment_and_non_enclosing_ancestors() {
    isolated(|| {
        let (mut world, _, target) = world();
        let carrier = world
            .create_object_for_player(TYPE, 1, Vec3::new(55.0, 0.0, 50.0))
            .unwrap();
        world.host_object_mut(target).unwrap().transit.contained_by = Some(carrier);
        both(&mut world, false); // OpenContain removes enclosed riders
        world.host_object_mut(carrier).unwrap().effects.payload.paradrop_parachute = true;
        both(&mut world, true); // non-enclosing riders remain registered
        let outer = world
            .create_object_for_player(TYPE, 1, Vec3::new(55.0, 0.0, 50.0))
            .unwrap();
        world.host_object_mut(carrier).unwrap().transit.contained_by = Some(outer);
        both(&mut world, false); // enclosing ancestor also removes descendants
        world.host_object_mut(outer).unwrap().effects.payload.paradrop_parachute = true;
        both(&mut world, true);
        world.host_object_mut(outer).unwrap().transit.contained_by = Some(carrier);
        both(&mut world, false); // malformed cycle does not hang the query
        world.host_object_mut(outer).unwrap().transit.contained_by = None;
        world.host_object_mut(target).unwrap().transit.contained_by = None;
        both(&mut world, true); // restored partition membership
    });
}

#[test]
fn sighting_reads_live_exact_object_types_and_authoritative_absence() {
    isolated(|| {
        let (mut world, _, target) = world();
        let engine = engine(types(OBSERVER, TYPES, "Opponent"));
        let mut list = generals_sim::scripting::object_types::ObjectTypes::new();
        list.add_object_type(TYPE.into());
        engine.set_object_types(TYPES.into(), list);
        assert_eq!(tick(&engine, &mut world), 1);
        engine.set_object_types(
            TYPES.into(),
            generals_sim::scripting::object_types::ObjectTypes::new(),
        );
        assert_eq!(
            tick(&engine, &mut world),
            1,
            "registered empty is authoritative"
        );
        // A candidate whose template equals the list name must not turn an
        // empty registered list into the singleton fallback.
        world.host_object_mut(target).unwrap().identity.template_name = TYPES.into();
        assert_eq!(tick(&engine, &mut world), 1);
        let mut list = generals_sim::scripting::object_types::ObjectTypes::new();
        list.add_object_type(TYPES.into());
        engine.set_object_types(TYPES.into(), list);
        assert_eq!(tick(&engine, &mut world), 2, "live list mutation observed");
        assert!(!observed(
            &mut world,
            types(OBSERVER, &TYPES.to_ascii_lowercase(), "Opponent")
        ));
        assert!(!observed(
            &mut world,
            types("MissingObserver", TYPES, "Opponent")
        ));
        assert!(!observed(
            &mut world,
            types(OBSERVER, TYPES, "MissingPlayer")
        ));
        // Local-player resolution belongs to Main even when the standalone
        // global player list is empty or belongs to another fixture.
        world.host_object_mut(target).unwrap().owner_player_id = Some(1);
        assert!(observed(
            &mut world,
            types(OBSERVER, TYPES, generals_sim::scripting::program::LOCAL_PLAYER)
        ));
    });
}

#[test]
fn sighting_relationship_precedence_and_defection_use_owned_maps() {
    isolated(|| {
        let (mut world, observer, target) = world();
        world.host_object_mut(observer).unwrap().identity.team_instance_name = "LookerTeam".into();
        world.host_object_mut(target).unwrap().identity.team_instance_name = "TargetTeam".into();
        let target_team = world.host_object(target).unwrap().identity.team_instance_id.unwrap();
        let source_team = world
            .host_object(observer)
            .unwrap()
            .identity.team_instance_id
            .unwrap();
        let source = world
            .team_factory
            .lock()
            .unwrap()
            .instances()
            .find_by_id(source_team)
            .unwrap();
        world.roster.players.get_mut(&2).unwrap().is_alive = false;
        both(&mut world, true); // defeated player still has relationships
        world
            .roster.players
            .get_mut(&1)
            .unwrap()
            .set_team_relationship_override(target_team, Relationship::Allies);
        assert!(!observed(&mut world, enemy(OBSERVER, 0, "Opponent")));
        assert!(observed(&mut world, enemy(OBSERVER, 2, "Opponent")));
        assert!(
            observed(&mut world, types(OBSERVER, TYPE, "Opponent")),
            "type query ignores relation"
        );
        source
            .write()
            .unwrap()
            .set_override_player_relationship(2, Relationship::Neutral);
        assert!(observed(&mut world, enemy(OBSERVER, 1, "Opponent")));
        source
            .write()
            .unwrap()
            .set_override_team_relationship(target_team, Relationship::Enemies);
        assert!(observed(&mut world, enemy(OBSERVER, 0, "Opponent")));
        let mut defector =
            crate::game_logic::host_defection_helper::HostDefectionHelperData::default();
        defector.set_undetected_defector(true);
        world.host_object_mut(target).unwrap().abilities.interactions.defection_helper = Some(defector.clone());
        assert!(observed(&mut world, enemy(OBSERVER, 2, "Opponent")));
        world.host_object_mut(observer).unwrap().abilities.interactions.defection_helper = Some(defector);
        assert!(
            observed(&mut world, enemy(OBSERVER, 1, "Opponent")),
            "observer defection wins"
        );
        world.host_object_mut(observer).unwrap().abilities.interactions.defection_helper = None;
        world.host_object_mut(target).unwrap().abilities.interactions.defection_helper = None;
        world
            .roster.players
            .get_mut(&1)
            .unwrap()
            .map_side
            .relations
            .clear();
        world.roster.players.get_mut(&1).unwrap().team_relations.clear();
        // A different raw player token selects absence rather than a foreign
        // Core player. Invalid relation ordinals never match a candidate.
        assert!(!observed(&mut world, enemy(OBSERVER, 99, "Opponent")));
    });
}

#[test]
fn sighting_owned_factory_overrides_precede_host_player_maps() {
    isolated(|| {
        let (mut world, observer, target) = world();
        world.host_object_mut(observer).unwrap().identity.team_instance_name = "FactoryLooker".into();
        world.host_object_mut(target).unwrap().identity.team_instance_name = "FactoryTarget".into();
        let (source, destination) = {
            let mut factory = world.team_factory.lock().unwrap();
            for name in ["FactoryLooker", "FactoryTarget"] {
                factory.replace_team_prototype(generals_sim::team::TeamPrototype::new(name.into()));
            }
            (
                factory.create_inactive_team("FactoryLooker").unwrap(),
                factory.create_inactive_team("FactoryTarget").unwrap(),
            )
        };
        // The retained factory constructor reads a Core controller; explicitly
        // admitted owners below replace it. No global player installation.
        source.write().unwrap().set_controlling_player_id(Some(1));
        destination
            .write()
            .unwrap()
            .set_controlling_player_id(Some(2));
        let target_id = destination.read().unwrap().get_id();
        world.host_object_mut(observer).unwrap().identity.team_instance_id =
            Some(source.read().unwrap().get_id());
        world.host_object_mut(target).unwrap().identity.team_instance_id = Some(target_id);
        world
            .roster.players
            .get_mut(&1)
            .unwrap()
            .set_team_relationship_override(target_id, Relationship::Enemies);
        source
            .write()
            .unwrap()
            .set_override_player_relationship(2, Relationship::Neutral);
        source
            .write()
            .unwrap()
            .set_override_team_relationship(target_id, Relationship::Allies);
        assert!(observed(&mut world, enemy(OBSERVER, 2, "Opponent")));
        assert!(observed(&mut world, types(OBSERVER, TYPE, "Opponent")));
        source
            .write()
            .unwrap()
            .remove_override_team_relationship(target_id);
        assert!(observed(&mut world, enemy(OBSERVER, 1, "Opponent")));
        source
            .write()
            .unwrap()
            .remove_override_player_relationship(2);
        assert!(observed(&mut world, enemy(OBSERVER, 0, "Opponent")));
    });
}

#[test]
fn sighting_default_team_uses_authored_player_name() {
    isolated(|| {
        let (mut world, observer, target) = world();
        world
            .host_object_mut(observer)
            .unwrap()
            .identity.team_instance_name
            .clear();
        world
            .host_object_mut(target)
            .unwrap()
            .identity.team_instance_name
            .clear();
        world.roster.players.get_mut(&2).unwrap().map_side.map_player_name = "AuthoredOpponent".into();
        let target_team = world.host_object(target).unwrap().identity.team_instance_id.unwrap();
        world
            .roster.players
            .get_mut(&1)
            .unwrap()
            .set_team_relationship_override(target_team, Relationship::Allies);
        assert!(observed(&mut world, enemy(OBSERVER, 2, "AuthoredOpponent")));
        assert!(!observed(
            &mut world,
            enemy(OBSERVER, 0, "AuthoredOpponent")
        ));
        assert!(
            !observed(&mut world, types(OBSERVER, TYPE, "Opponent")),
            "display name is not authored identity"
        );
    });
}

#[test]
fn sighting_supplied_this_object_and_current_player_are_owned_identities() {
    isolated(|| {
        use generals_sim::scripting::program::{THIS_OBJECT, THIS_PLAYER};
        use generals_sim::scripting::driver::ScriptExecutionDriver;
        use generals_sim::scripting::world::{ScriptOwnerQuery, ScriptSightingFilter};
        let (mut first, observer, _) = world();
        let (mut foreign, foreign_observer, foreign_target) = world();
        assert_eq!(observer, foreign_observer);
        foreign.set_fixture_object_position(foreign_target, Vec3::splat(900.0));
        foreign.inject_host_script_query_snapshot();
        let names = [TYPE.into()];
        let mut driver = HostScriptExecutionDriver::new(&mut first);
        assert_eq!(
            driver.sighting_observer(THIS_OBJECT, Some(observer.0)),
            ScriptOwnerQuery::Present(observer.0)
        );
        for (player, expected) in [("Opponent", true), ("Viewer", false)] {
            let ScriptOwnerQuery::Present(id) =
                driver.condition_player_id(THIS_PLAYER, 0, Some(player))
            else {
                panic!("missing player {player}");
            };
            assert_eq!(
                driver.any_sighted_object(observer.0, id, ScriptSightingFilter::Types(&names)),
                expected
            );
        }
        for id in [None, Some(u32::MAX)] {
            assert_eq!(
                driver.sighting_observer(THIS_OBJECT, id),
                ScriptOwnerQuery::Missing
            );
        }
        assert_eq!(
            driver.condition_player_id(THIS_PLAYER, 0, None),
            ScriptOwnerQuery::Missing
        );
    });
}

#[test]
fn sighting_caches_side_only_after_resolving_the_observer() {
    isolated(|| {
        let (mut session, observer, _) = world();
        let judge = engine(enemy(OBSERVER, 0, "Later"));
        let mut before_observer = judge.find_script_clone_by_name("ObserveSighting").unwrap();
        let mut absent_player = before_observer.clone();

        session.scenario.scripting.named_script_cache.clear();
        assert!(!session.evaluate_owned_script_conditions(session.script_execution_for(&judge), &mut before_observer, None));
        let side_mask = |script: &Script| {
            script.condition.as_ref().unwrap().first_and.as_ref().unwrap()
                .get_parameter(2).unwrap().get_int() as u32
        };
        assert_eq!(side_mask(&before_observer), 0, "no observer leaves SIDE untouched");

        assert!(session.add_receiving_named_script_object(observer));
        assert!(!session.evaluate_owned_script_conditions(session.script_execution_for(&judge), &mut absent_player, None));

        session.roster.players.get_mut(&2).unwrap().map_side.map_player_name = "Later".into();
        assert!(!session.evaluate_owned_script_conditions(session.script_execution_for(&judge), &mut absent_player, None),
            "an already-failed SIDE is inert even after its player is admitted");
        assert_eq!(side_mask(&absent_player), 0xffff_0000);

        assert!(session.evaluate_owned_script_conditions(session.script_execution_for(&judge), &mut before_observer, None));
        assert_eq!(side_mask(&before_observer), 1 << 2);
        session.roster.players.get_mut(&2).unwrap().map_side.map_player_name = "Renamed".into();
        assert!(session.evaluate_owned_script_conditions(session.script_execution_for(&judge), &mut before_observer, None),
            "the cached SIDE still selects the exact player slot");
    });
}

#[test]
fn typed_sparse_slot_names_resolve_in_live_script_sighting() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "typed_sparse_slot_names_resolve_in_live_script_sighting",
        || {
            let mut config =
                crate::skirmish_config::golden_skirmish_config("OwnedSlotAdmission.map");
            config.slots[1].slot_index = 3;
            let mut world = crate::skirmish_config::lobby_definition_tests::slot_world_with_objects(
                &[crate::fixture_content::FixtureObject::new(TYPE).kind_of("INFANTRY").health(100.0)],
            );
            let config = crate::skirmish_config::lobby_definition_tests::slot_config(&world, &config);
            crate::skirmish_config::apply_skirmish_config(&mut world, &config).unwrap();
            world.override_world_size(2000.0, 2000.0);
            let observer = world
                .create_object_for_player(TYPE, 0, Vec3::new(50.0, 0.0, 50.0))
                .unwrap();
            world.host_object_mut(observer).unwrap().identity.name = OBSERVER.into();
            world.host_object_mut(observer).unwrap().sensors.vision.vision_range = 20.0;
            world
                .create_object_for_player(TYPE, 3, Vec3::new(60.0, 0.0, 50.0))
                .unwrap();
            assert!(
                observed(&mut world, types(OBSERVER, TYPE, "player3")),
                "CPP authored slot name must reach the canonical host player"
            );
            assert!(
                !observed(&mut world, types(OBSERVER, TYPE, "player1")),
                "unoccupied slot cannot alias the second occupied player"
            );
            assert!(
                !observed(&mut world, types(OBSERVER, TYPE, "GLA AI")),
                "display label is not an admitted authored player identity"
            );
        },
    );
}
