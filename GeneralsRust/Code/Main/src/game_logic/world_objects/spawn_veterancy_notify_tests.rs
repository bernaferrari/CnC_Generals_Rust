//! C++ SpawnBehavior::computeAggregateStates (SpawnBehavior.cpp:855-897):
//! `vetLevel` is captured once; each spawn in m_spawnIDs order is compared to
//! that captured rank and the exact `setVeterancyLevel` (provideFeedback=TRUE)
//! notifies whichever side is lower.
use crate::game_logic::{GameLogic, ObjectId, Player, Team, VeterancyLevel};
use glam::Vec3;

fn session() -> (GameLogic, ObjectId, Vec<ObjectId>) {
    let mut world = GameLogic::new();
    world.admit_object_ini_sources([("SpawnVet.ini".into(),
        "Object Nest\n KindOf = STRUCTURE SELECTABLE\n Body = ActiveBody Body\n MaxHealth = 500\n InitialHealth = 500\n End\n Behavior = DefaultProductionExitUpdate Exit\n End\n Behavior = SpawnBehavior Spawn\n OneShot = Yes\n AggregateHealth = Yes\n SpawnNumber = 2\n SpawnTemplateName = Child\n End\nEnd\nObject Child\n KindOf = INFANTRY SELECTABLE\n Body = ActiveBody Body\n MaxHealth = 100\n InitialHealth = 100\n End\nEnd\n".into())]).unwrap();
    world.add_player(Player::new(1, Team::GLA, "Owner", true));
    let parent = world
        .create_object_for_player("Nest", 1, Vec3::ZERO)
        .unwrap();
    // SpawnBehavior::createSpawn needs the parent's ExitInterface. Without
    // InitialBurst the replacement times are the list indices (0, 1), polled
    // every SPAWN_UPDATE_RATE frames: frame 1 creates the first child and the
    // next sparse update (frame 16) the second (SpawnBehavior.cpp:186-247).
    for frame in 1..=16 {
        world.timing.frame = frame;
        world.update_spawn_behavior_with_effects(&mut Default::default()).unwrap();
    }
    let children: Vec<ObjectId> = world
        .host_object(parent)
        .unwrap()
        .life.spawn_behavior.child_births()
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    assert_eq!(children.len(), 2);
    assert_eq!(world.host_object(parent).unwrap().life.spawn_behavior.schedule.spawn_count, 2);
    assert_eq!(world.host_object(parent).unwrap().life.spawn_behavior.schedule.oneshot_remaining, 0);
    assert_eq!(world.host_object(parent).unwrap().life.spawn_behavior.template_name, "Child");
    (world, parent, children)
}

fn level(world: &GameLogic, id: ObjectId) -> VeterancyLevel {
    world.host_object(id).unwrap().veterancy.experience.level
}

#[test]
fn spawn_veterancy_compares_each_child_to_captured_parent_rank_like_cpp() {
    let (mut world, parent, children) = session();
    world
        .objects
        .get_mut(&children[0])
        .unwrap()
        .veterancy.experience
        .level = VeterancyLevel::Elite;
    world.compute_spawn_behavior_aggregate(parent);
    assert_eq!(level(&world, parent), VeterancyLevel::Elite);
    // Rookie child equals the captured Rookie vetLevel: untouched this pass.
    assert_eq!(level(&world, children[1]), VeterancyLevel::Rookie);
    // Next aggregate pass captures Elite and promotes the lagging child.
    world.compute_spawn_behavior_aggregate(parent);
    assert_eq!(level(&world, children[1]), VeterancyLevel::Elite);
}

#[test]
fn spawn_veterancy_uses_exact_setter_in_roster_order_like_cpp() {
    let (mut world, parent, children) = session();
    world
        .objects
        .get_mut(&children[0])
        .unwrap()
        .veterancy.experience
        .level = VeterancyLevel::Elite;
    world
        .objects
        .get_mut(&children[1])
        .unwrap()
        .veterancy.experience
        .level = VeterancyLevel::Veteran;
    world.compute_spawn_behavior_aggregate(parent);
    // Both exceed captured Rookie: Elite then exact setVeterancyLevel(Veteran).
    assert_eq!(level(&world, parent), VeterancyLevel::Veteran);
}

#[test]
fn aggregate_health_and_offset_use_ordinary_authored_children() {
    let (mut world, parent, children) = session();
    world.objects.get_mut(&children[0]).unwrap().active_body_ledger.health.current = 50.0;
    world.compute_spawn_behavior_aggregate(parent);
    let parent_object = world.host_object(parent).unwrap();
    assert!(parent_object.status.masked);
    assert_eq!(parent_object.active_body_ledger.health.current, 375.0);
    let mean = (world.host_object(children[0]).unwrap().get_position()
        + world.host_object(children[1]).unwrap().get_position()) / 2.0;
    let expected = mean - parent_object.get_position();
    assert_eq!(parent_object.display.appearance.health_box_offset, [expected.x, expected.y, expected.z]);
}

#[test]
fn aggregate_selection_and_self_tasking_are_instance_scoped() {
    let (mut world_a, parent_a, children_a) = session();
    let (world_b, parent_b, children_b) = session();
    assert_eq!(parent_a, parent_b);
    assert_eq!(children_a, children_b);

    assert!(world_a.admit_spawn_aggregate_drawable_selection(children_a[0]));
    world_a
        .objects
        .get_mut(&children_a[1])
        .unwrap()
        .squad.mob_member_self_tasking = true;
    world_a.compute_spawn_behavior_aggregate(parent_a);

    // SpawnBehavior.cpp:877-897: unselected spawns are selected in roster
    // order, then the parent. InGameUI::selectDrawable push_front ordering is
    // therefore parent, second child, originally selected first child.
    for id in [parent_a, children_a[0], children_a[1]] {
        assert!(world_a.host_object(id).unwrap().status.selected, "{id:?} selected");
    }
    assert_eq!(
        world_a.selection.selected_objects,
        vec![parent_a, children_a[1], children_a[0]]
    );
    assert_eq!(
        world_a.host_object(parent_a).unwrap().life.spawn_behavior.schedule.self_tasking_spawn_count,
        1
    );

    for id in [parent_b, children_b[0], children_b[1]] {
        assert!(!world_b.host_object(id).unwrap().status.selected, "{id:?} isolated");
    }
    assert!(world_b.selection.selected_objects.is_empty());
    assert_eq!(
        world_b.host_object(parent_b).unwrap().life.spawn_behavior.schedule.self_tasking_spawn_count,
        0
    );
}

#[test]
fn self_tasking_count_recounts_first_slaved_flag_and_missing_children() {
    let (mut world, parent, children) = session();
    for child in &children {
        world.objects.get_mut(child).unwrap().squad.mob_member_self_tasking = true;
    }
    world.compute_spawn_behavior_aggregate(parent);
    assert_eq!(
        world.host_object(parent).unwrap().life.spawn_behavior.schedule.self_tasking_spawn_count,
        2
    );

    world.objects.get_mut(&children[0]).unwrap().squad.mob_member_self_tasking = false;
    world.compute_spawn_behavior_aggregate(parent);
    assert_eq!(
        world.host_object(parent).unwrap().life.spawn_behavior.schedule.self_tasking_spawn_count,
        1
    );

    // A stale roster id is skipped, matching the C++ findObjectByID null
    // branch; the count is recomputed rather than decrementing a cached total.
    world.objects.remove(&children[1]);
    world.compute_spawn_behavior_aggregate(parent);
    assert_eq!(
        world.host_object(parent).unwrap().life.spawn_behavior.schedule.self_tasking_spawn_count,
        0
    );
}
