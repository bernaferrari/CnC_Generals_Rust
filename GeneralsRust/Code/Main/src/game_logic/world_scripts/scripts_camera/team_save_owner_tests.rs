//! Real snapshot -> owned roster -> ScriptEngine TeamGuard continuation.
use crate::game_logic::TeamFactoryFixture as _;
use super::named_command_test_support::world;
use super::*;
use crate::save_load::SnapshotBuilder;

fn definition(world: &GameLogic, singleton: bool) {
    world
        .team_factory
        .lock()
        .unwrap()
        .init_team("SavedRoster".into(), "".into(), singleton, None)
        .unwrap();
}

/// Takes both objects out of their default teams.
fn release_members(world: &mut GameLogic, first: ObjectId, second: ObjectId) {
    // Explicit instance admission transfers the real objects out of their
    // automatically admitted default teams before assigning saved instances.
    for member in [first, second] {
        if let Some(object) = world.host_object_mut(member) {
            object.identity.team_instance_name = "SavedRoster".into();
        }
    }
    let factory = world.team_factory.lock().unwrap();
    for prototype in factory.list_team_prototypes() {
        for team in factory.instances().snapshot_for_prototype(prototype.get_name().as_str()) {
            let mut team = team.write().unwrap();
            team.remove_member(first.0);
            team.remove_member(second.0);
        }
    }
}

fn roster(world: &mut GameLogic, first: ObjectId, second: ObjectId, reversed: bool, active: bool) {
    release_members(world, first, second);
    let mut factory = world.team_factory.lock().unwrap();
    for (id, member) in [
        (90, if reversed { second } else { first }),
        (10, if reversed { first } else { second }),
    ] {
        factory.set_next_team_id(id);
        let team = factory.create_inactive_team("SavedRoster").unwrap();
        let mut team = team.write().unwrap();
        team.add_member(member.0);
        if active {
            team.set_active();
        }
    }
}

fn assert_guarded(world: &GameLogic, selected: ObjectId, untouched: ObjectId) {
    let unit = world.host_object(selected).unwrap();
    assert_eq!(unit.active_guard_position(), Some(unit.get_position()));
    assert_eq!(unit.ai_state(), AIState::GuardingArea);
    assert_eq!(
        unit.orders.last_command_source,
        crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_SCRIPT
    );
    assert_eq!(
        world
            .host_object(untouched)
            .unwrap()
            .active_guard_position(),
        None
    );
}

#[test]
fn team_save_walk_calibration_restores_objects_without_a_roster() {
    let (source, first, _) = world();
    let snapshot = SnapshotBuilder::new()
        .create_world_snapshot(&source)
        .unwrap();
    let (mut loaded, _, _) = world();
    SnapshotBuilder::new()
        .restore_from_snapshot(&snapshot, &mut loaded)
        .unwrap();
    assert_eq!(
        loaded.host_object(first).unwrap().get_position(),
        source.host_object(first).unwrap().get_position()
    );
    loaded.execute_team_guard_script_for_test("MissingRoster");
    assert_eq!(
        loaded.host_object(first).unwrap().active_guard_position(),
        None
    );
}

#[test]
fn a_loaded_game_keeps_its_team_instances_in_their_order() {
    let (mut source, first, second) = world();
    definition(&source, false);
    roster(&mut source, first, second, false, true);
    let snapshot = SnapshotBuilder::new()
        .create_world_snapshot(&source)
        .unwrap();
    let (mut loaded, _, _) = world();
    definition(&loaded, false);
    SnapshotBuilder::new()
        .restore_from_snapshot(&snapshot, &mut loaded)
        .unwrap();
    let factory = loaded.team_factory.lock().unwrap();
    assert_eq!(
        factory
            .instances()
            .snapshot_for_prototype("SavedRoster")
            .iter()
            .map(|t| t.read().unwrap().get_id())
            .collect::<Vec<_>>(),
        [10, 90]
    );
    assert_eq!(
        factory
            .instances()
            .find_by_id(10)
            .unwrap()
            .read()
            .unwrap()
            .get_members(),
        [second.0]
    );
    drop(factory);
    assert_eq!(
        loaded.host_object(first).unwrap().identity.team_instance_id,
        Some(90)
    );
    assert_eq!(
        loaded.host_object(second).unwrap().identity.team_instance_id,
        Some(10)
    );
    // Re-admission of the older sibling must not resolve the newer sibling by name.
    loaded.activate_team_for_host_object(second);
    assert_eq!(
        loaded.host_object(second).unwrap().identity.team_instance_id,
        Some(10)
    );
    let factory = loaded.team_factory.lock().unwrap();
    assert_eq!(
        factory
            .instances()
            .find_by_id(90)
            .unwrap()
            .read()
            .unwrap()
            .get_members(),
        &[first.0]
    );
    assert_eq!(
        factory
            .instances()
            .find_by_id(10)
            .unwrap()
            .read()
            .unwrap()
            .get_members(),
        &[second.0]
    );
    drop(factory);
    loaded.execute_team_guard_script_for_test("SavedRoster");
    assert_guarded(&loaded, second, first);
    source.execute_team_guard_script_for_test("SavedRoster");
    assert_guarded(&source, second, first);
    assert_eq!(
        loaded.host_object(second).unwrap().identity.team_instance_name,
        "SavedRoster"
    );
}

#[test]
fn retained_snapshots_restore_their_own_rosters_in_either_order() {
    for reverse_restore in [false, true] {
        let (mut source_a, first, second) = world();
        definition(&source_a, false);
        roster(&mut source_a, first, second, false, true);
        let a = SnapshotBuilder::new()
            .create_world_snapshot(&source_a)
            .unwrap();
        let (mut source_b, first_b, second_b) = world();
        assert_eq!((first, second), (first_b, second_b));
        definition(&source_b, false);
        roster(&mut source_b, first_b, second_b, true, true);
        let b = SnapshotBuilder::new()
            .create_world_snapshot(&source_b)
            .unwrap();
        let (mut loaded_a, _, _) = world();
        definition(&loaded_a, false);
        let (mut loaded_b, _, _) = world();
        definition(&loaded_b, false);
        let builder = SnapshotBuilder::new();
        if reverse_restore {
            builder.restore_from_snapshot(&b, &mut loaded_b).unwrap();
            builder.restore_from_snapshot(&a, &mut loaded_a).unwrap();
        } else {
            builder.restore_from_snapshot(&a, &mut loaded_a).unwrap();
            builder.restore_from_snapshot(&b, &mut loaded_b).unwrap();
        }
        loaded_a.execute_team_guard_script_for_test("SavedRoster");
        loaded_b.execute_team_guard_script_for_test("SavedRoster");
        assert_guarded(&loaded_a, second, first);
        assert_guarded(&loaded_b, first, second);
        drop(loaded_b);
        drop(source_b);
        loaded_a.execute_team_guard_script_for_test("SavedRoster");
        assert_guarded(&loaded_a, second, first);
    }
}

#[test]
fn inactive_singleton_keeps_its_saved_head_and_does_not_activate_on_restore() {
    let (mut source, first, second) = world();
    // Defining a singleton team creates its only instance.
    source.team_factory.lock().unwrap().set_next_team_id(10);
    definition(&source, true);
    release_members(&mut source, first, second);
    {
        let mut factory = source.team_factory.lock().unwrap();
        let team = factory.find_team("SavedRoster").unwrap();
        team.write().unwrap().add_member(second.0);
    }
    let snapshot = SnapshotBuilder::new()
        .create_world_snapshot(&source)
        .unwrap();
    let (mut loaded, _, _) = world();
    definition(&loaded, true);
    SnapshotBuilder::new()
        .restore_from_snapshot(&snapshot, &mut loaded)
        .unwrap();
    loaded.execute_team_guard_script_for_test("SavedRoster");
    assert_eq!(
        loaded.host_object(second).unwrap().active_guard_position(),
        None
    );
    let factory = loaded.team_factory.lock().unwrap();
    let instance = factory
        .instances()
        .find_by_id(10)
        .expect("inactive saved instance");
    let instance = instance.read().unwrap();
    assert!(!instance.is_active());
    assert!(!instance.is_created());
    assert_eq!(instance.get_members(), [second.0]);
}

#[test]
fn missing_secondary_member_rejects_capture_instead_of_saving_a_partial_roster() {
    let (mut source, first, _) = world();
    definition(&source, false);
    roster(&mut source, first, ObjectId(999999), false, true);
    assert!(
        SnapshotBuilder::new()
            .create_world_snapshot(&source)
            .is_err()
    );
}

#[test]
fn membership_cannot_belong_to_two_saved_instances() {
    let (mut source, first, _) = world();
    definition(&source, false);
    roster(&mut source, first, first, false, true);
    assert!(
        SnapshotBuilder::new()
            .create_world_snapshot(&source)
            .is_err()
    );
}

#[test]
fn existing_instances_are_not_relinked_when_saved_data_is_applied() {
    let (mut source, first, second) = world();
    definition(&source, false);
    roster(&mut source, first, second, false, true);
    let snapshot = SnapshotBuilder::new()
        .create_world_snapshot(&source)
        .unwrap();
    let (mut loaded, _, _) = world();
    definition(&loaded, false);
    roster(&mut loaded, first, second, true, false);
    SnapshotBuilder::new()
        .restore_from_snapshot(&snapshot, &mut loaded)
        .unwrap();
    loaded.execute_team_guard_script_for_test("SavedRoster");
    assert_guarded(&loaded, second, first);
    let factory = loaded.team_factory.lock().unwrap();
    assert_eq!(
        factory
            .instances()
            .snapshot_for_prototype("SavedRoster")
            .iter()
            .map(|t| t.read().unwrap().get_id())
            .collect::<Vec<_>>(),
        [10, 90]
    );
}

#[test]
fn rejected_missing_map_definition_leaves_running_owner_unchanged() {
    let (mut source, first, second) = world();
    definition(&source, false);
    roster(&mut source, first, second, false, true);
    let snapshot = SnapshotBuilder::new()
        .create_world_snapshot(&source)
        .unwrap();
    let (mut live, _, _) = world();
    live.timing.frame = 543;
    live.set_fixture_object_position(first, Vec3::new(123.0, 0.0, 456.0));
    let before = live.host_object(first).unwrap().get_position();
    assert!(
        SnapshotBuilder::new()
            .restore_from_snapshot(&snapshot, &mut live)
            .is_err()
    );
    assert_eq!(live.timing.frame, 543);
    assert_eq!(live.host_object(first).unwrap().get_position(), before);
    assert!(
        live.team_factory
            .lock()
            .unwrap()
            .instances()
            .snapshot_for_prototype("SavedRoster")
            .is_empty()
    );
}
