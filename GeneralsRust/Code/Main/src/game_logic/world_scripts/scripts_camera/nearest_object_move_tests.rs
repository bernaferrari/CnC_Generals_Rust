//! Real script action -> owned trigger selection -> checked object-goal movement.
use super::named_command_test_support::{named_infantry, world, world_with};
use super::script_execution_driver::HostScriptExecutionDriver;
use super::*;
use generals_sim::scripting::program::{
    Condition, ConditionType, OrCondition, Parameter, ParameterType, Script, ScriptAction,
    ScriptActionType, ScriptList,
};
use gamelogic::scripting::engine::ScriptEngine;

// A distant tracking target must have a distinct authored type: CPP's
// Coord3D closest query permits the receiver itself when its type matches.
fn tracking_world() -> (GameLogic, ObjectId, ObjectId) {
    let (mut world, unit, _) = world_with(&[named_infantry("OwnedNearestTarget")], &[], "");
    let target = world
        .create_object_for_player("OwnedNearestTarget", 2, Vec3::new(70.0, 0.0, 70.0))
        .unwrap();
    world.initialize_receiving_named_cache_for_fixture();
    (world, unit, target)
}

fn trigger(world: &GameLogic) {
    let polygon = game_engine::polygon_trigger::PolygonTrigger::new(
        9901,
        "NearestOwned".into(),
        vec![
            glam::IVec3::new(0, 0, 0),
            glam::IVec3::new(1000, 0, 0),
            glam::IVec3::new(1000, 1000, 0),
            glam::IVec3::new(0, 1000, 0),
        ],
    );
    world
        .services.world_services
        .terrain()
        .write()
        .unwrap()
        .regions_mut().replace_triggers([polygon]);
}

fn execute(world: &mut GameLogic, team: bool, recipient: &str) {
    world.execute_nearest_object_script_for_test(
        team,
        recipient,
        "OwnedNearestTarget",
        "NearestOwned",
    );
}

fn nearest_move_action(
    team: bool,
    recipient: &str,
    object_type: &str,
    trigger: &str,
) -> ScriptAction {
    let mut action = ScriptAction::new(if team {
        ScriptActionType::TeamMoveTowardsNearestObjectType
    } else {
        ScriptActionType::UnitMoveTowardsNearestObjectType
    });
    for (kind, value) in [
        (
            if team {
                ParameterType::Team
            } else {
                ParameterType::Unit
            },
            recipient,
        ),
        (ParameterType::ObjectType, object_type),
        (ParameterType::TriggerArea, trigger),
    ] {
        action
            .add_parameter(Parameter::with_string(kind, value.into()))
            .unwrap();
    }
    action
}

impl GameLogic {
    pub(crate) fn execute_nearest_object_script_for_test(
        &mut self,
        team: bool,
        recipient: &str,
        object_type: &str,
        trigger: &str,
    ) {
        let world = self;
        let action = nearest_move_action(team, recipient, object_type, trigger);
        let mut condition = OrCondition::new();
        condition
            .set_first_and_condition(Some(Box::new(Condition::new(ConditionType::ConditionTrue))));
        let mut script = Script::new();
        script.script_name = "OwnedNearest".into();
        script.is_one_shot = true;
        script.condition = Some(Box::new(condition));
        script.action = Some(Box::new(action));
        let mut list = ScriptList::new();
        list.append_script(Box::new(script));
        let mut engine = ScriptEngine::new_in_published_world().unwrap();
        engine
            .set_script_list_for_player(0, Some(Box::new(list)))
            .unwrap();
        engine
            .update_with_driver(
                generals_sim::scripting::context::ScriptContext::at_frame(world.timing.frame),
                &mut HostScriptExecutionDriver::with_interpreter(world, &engine),
            )
            .unwrap();
    }
}

#[test]
fn nearest_actual_script_tracks_selected_identity_and_preserves_missing_goal() {
    let (mut world, unit, target) = tracking_world();
    trigger(&world);
    execute(&mut world, false, "NamedUnit");
    let destination = world.host_object(target).unwrap().get_position();
    let mover = world.host_object(unit).unwrap();
    assert_eq!(mover.movement_goal_object(), Some(target));
    assert_eq!(mover.motion.navigation.requested_destination, Some(destination));
    assert_eq!(
        mover.orders.last_command_source,
        crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_SCRIPT
    );
    assert_eq!(
        mover.motion.locomotor.cur_locomotor_name.as_deref(),
        Some("BasicHumanLocomotor")
    );
    // C++ AIIdleState::doInitIdleState (AIStates.cpp:1346-1350) snaps an idle
    // Object to its pathfind goal cell while getFrame() <= 1; move the target
    // only after its idle state has initialised.
    for _ in 0..2 {
        world.update_with_dt(1.0 / 30.0);
    }
    let moved = Vec3::new(180.0, 0.0, 170.0);
    world.set_fixture_object_position(target, moved);
    let before_frame = world.timing.frame;
    for _ in 0..12 {
        world.update_with_dt(1.0 / 30.0);
    }
    assert_eq!(world.timing.frame, before_frame + 12);
    // The armed enemy target is itself live after placement at `moved`; the
    // mover tracks the goal object's current position each update.
    let live_goal = world.host_object(target).unwrap().get_position();
    assert_eq!(
        world.host_object(unit).unwrap().motion.navigation.requested_destination,
        Some(live_goal),
        "goal placed at {moved:?}"
    );
    world.objects.remove(&target);
    world.refresh_movement_goal_objects(None);
    assert_eq!(
        world.host_object(unit).unwrap().motion.navigation.requested_destination,
        Some(live_goal)
    );
    assert_eq!(
        world.host_object(unit).unwrap().movement_goal_object(),
        Some(target)
    );
    assert_eq!(
        world
            .host_object(unit)
            .unwrap()
            .clone()
            .movement_goal_object(),
        Some(target)
    );
    assert_eq!(world.unit_command_stop(unit).expect("result"), true);
    assert_eq!(
        world.host_object(unit).unwrap().movement_goal_object(),
        None
    );
}

#[test]
fn nearest_script_team_uses_owned_roster_and_foreign_world_cannot_move_goal() {
    let (mut world, unit, target) = tracking_world();
    trigger(&world);
    {
        let mut factory = world.team_factory.lock().unwrap();
        factory
            .init_team("NearestRoster".into(), "".into(), false, None)
            .unwrap();
        factory
            .create_team("NearestRoster")
            .unwrap()
            .write()
            .unwrap()
            .add_member(unit.0);
    }
    let (mut foreign, foreign_unit, foreign_target) = tracking_world();
    assert_eq!(unit, foreign_unit);
    assert_eq!(target, foreign_target);
    foreign.set_fixture_object_position(foreign_target, Vec3::splat(900.0));
    execute(&mut world, true, "NearestRoster");
    assert_eq!(
        world.host_object(unit).unwrap().movement_goal_object(),
        Some(target)
    );
    assert_eq!(
        world.host_object(unit).unwrap().motion.navigation.requested_destination,
        Some(world.host_object(target).unwrap().get_position())
    );
    world.refresh_movement_goal_objects(Some(&[unit]));
    assert_ne!(
        world.host_object(unit).unwrap().motion.navigation.requested_destination,
        Some(foreign.host_object(foreign_target).unwrap().get_position())
    );
    assert!(world.unit_command_move_to(unit, Vec3::new(100.0, 0.0, 100.0)));
    assert_eq!(
        world.host_object(unit).unwrap().movement_goal_object(),
        None
    );
}

#[test]
fn nearest_actual_script_snapshot_preserves_moving_goal_continuation() {
    use crate::save_load::snapshot::SnapshotBuilder;
    let (mut source, unit, target) = tracking_world();
    trigger(&source);
    source.update_with_dt(1.0 / 30.0);
    execute(&mut source, false, "NamedUnit");
    for _ in 0..3 {
        source.update_with_dt(1.0 / 30.0);
    }
    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let (mut restored, restored_unit, restored_target) = tracking_world();
    assert_eq!((unit, target), (restored_unit, restored_target));
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    assert_eq!(
        restored
            .host_object(unit)
            .unwrap()
            .motion.locomotor.selected_locomotor_definition,
        source
            .host_object(unit)
            .unwrap()
            .motion.locomotor.selected_locomotor_definition,
        "restored mover must retain the exact admitted locomotor definition"
    );
    let future = Vec3::new(160.0, 0.0, 140.0);
    source.set_fixture_object_position(target, future);
    restored.set_fixture_object_position(target, future);
    let initial = source.host_object(unit).unwrap().get_position();
    for _ in 0..18 {
        source.update_with_dt(1.0 / 30.0);
        restored.update_with_dt(1.0 / 30.0);
        let original = source.host_object(unit).unwrap();
        let loaded = restored.host_object(unit).unwrap();
        assert_eq!(original.movement_goal_object(), Some(target));
        assert_eq!(
            loaded.movement_goal_object(),
            original.movement_goal_object()
        );
        assert_eq!(loaded.motion.navigation.requested_destination, original.motion.navigation.requested_destination);
        assert_eq!(loaded.motion.navigation.path_goal_position, original.motion.navigation.path_goal_position);
        assert_eq!(loaded.movement.path, original.movement.path);
        assert_eq!(
            loaded.movement.path.cursor_ordinal(&loaded.movement.path_cursor),
            original.movement.path.cursor_ordinal(&original.movement.path_cursor)
        );
        assert_eq!(loaded.get_position(), original.get_position());
    }
    assert_ne!(
        source.host_object(unit).unwrap().get_position(),
        initial,
        "admitted locomotor must advance the real mover"
    );
    // CPP AIInternalMoveToState re-goals on the goal object's live position;
    // the armed enemy target may itself move after being placed at `future`.
    let live_goal = source.host_object(target).unwrap().get_position();
    assert_eq!(
        source.host_object(unit).unwrap().motion.navigation.requested_destination,
        Some(live_goal),
        "goal placed at {future:?}"
    );
    assert_eq!(source.unit_command_stop(unit).expect("result"), true);
    assert_eq!(restored.unit_command_stop(unit).expect("result"), true);
    for world in [&source, &restored] {
        let mover = world.host_object(unit).unwrap();
        assert_eq!(mover.movement_goal_object(), None);
        assert!(mover.movement.path.is_empty());
    }
}

#[test]
fn nearest_cpp_coordinate_query_can_select_receiver_itself() {
    let (mut world, unit, _) = world();
    trigger(&world);
    let own_position = world.host_object(unit).unwrap().get_position();
    world.execute_nearest_object_script_for_test(
        false,
        "NamedUnit",
        "OwnedNamedInfantry",
        "NearestOwned",
    );
    assert_eq!(
        world.host_object(unit).unwrap().movement_goal_object(),
        Some(unit)
    );
    assert_eq!(
        world.host_object(unit).unwrap().motion.navigation.requested_destination,
        Some(own_position)
    );
}

#[test]
fn nearest_cpp_filters_allow_dead_and_queued_bodies_until_physical_removal() {
    let (mut world, unit, target) = tracking_world();
    trigger(&world);
    // Inside the default 512x512 map: PartitionFilterSameMapStatus rejects an
    // off-map body for an on-map receiver, independent of the alive filter.
    let farther = world
        .create_object_for_player("OwnedNearestTarget", 2, Vec3::new(200.0, 0.0, 200.0))
        .unwrap();
    world.host_object_mut(target).unwrap().active_body_ledger.health.current = 0.0;
    execute(&mut world, false, "NamedUnit");
    assert_eq!(
        world.host_object(unit).unwrap().movement_goal_object(),
        Some(target)
    );
    assert_eq!(world.unit_command_stop(unit).expect("result"), true);
    world.host_object_mut(target).unwrap().status.destroyed = true;
    execute(&mut world, false, "NamedUnit");
    assert_eq!(
        world.host_object(unit).unwrap().movement_goal_object(),
        Some(target)
    );
    assert_eq!(world.unit_command_stop(unit).expect("result"), true);
    world.objects.remove(&target);
    execute(&mut world, false, "NamedUnit");
    assert_eq!(
        world.host_object(unit).unwrap().movement_goal_object(),
        Some(farther)
    );
}

#[test]
fn nearest_action_uses_receiving_object_lists_and_ignores_ambient_lists() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "nearest_action_uses_receiving_object_lists_and_ignores_ambient_lists",
        || {
            let (mut owner, source, target) = tracking_world();
            trigger(&owner);
            let foreign = ScriptEngine::new_in_published_world().unwrap();
            let mut foreign_list = generals_sim::scripting::object_types::ObjectTypes::new();
            foreign_list.add_object_type("OwnedNearestTarget".into());
            foreign.set_object_types("EmptyList".into(), foreign_list.clone());
            foreign.set_object_types("AbsentList".into(), foreign_list);
            *gamelogic::scripting::engine::get_script_engine()
                .write()
                .unwrap() = Some(foreign);
            owner
                .with_owned_script_engine(|engine, receiving| {
                    let mut list = generals_sim::scripting::object_types::ObjectTypes::new();
                    list.add_object_type("OwnedNearestTarget".into());
                    engine.set_object_types("OwnList".into(), list);
                    engine.set_object_types(
                        "EmptyList".into(),
                        generals_sim::scripting::object_types::ObjectTypes::new(),
                    );
                    let run = |world: &mut GameLogic, list| {
                        let action = nearest_move_action(false, "NamedUnit", list, "NearestOwned");
                        let context =
                            generals_sim::scripting::context::ScriptContext::at_frame(world.timing.frame);
                        let mut driver = HostScriptExecutionDriver::with_interpreter(world, engine);
                        engine
                            .friend_execute_action_with_driver_checked(
                                &action,
                                None,
                                context,
                                &mut driver,
                            )
                            .unwrap();
                        world.host_object(source).unwrap().movement_goal_object()
                    };
                    assert_eq!(run(receiving, "OwnList"), Some(target));
                    assert!(receiving.unit_command_stop(source).unwrap());
                    assert_eq!(run(receiving, "EmptyList"), None);
                    assert_eq!(run(receiving, "AbsentList"), None);
                    engine.set_object_types(
                        "OwnList".into(),
                        generals_sim::scripting::object_types::ObjectTypes::new(),
                    );
                    assert_eq!(run(receiving, "OwnList"), None);
                })
                .unwrap();
            assert_eq!(
                gamelogic::scripting::engine::get_script_engine()
                    .read()
                    .unwrap()
                    .as_ref()
                    .unwrap()
                    .get_object_types("EmptyList")
                    .unwrap()
                    .list_size(),
                1
            );
        },
    );
}
