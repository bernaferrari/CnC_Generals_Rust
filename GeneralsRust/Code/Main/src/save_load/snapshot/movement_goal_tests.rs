//! TMAI object-goal identity and continuation, independent of snapshot pose copies.
use super::*;
use crate::game_logic::{AIState, Player, Team};
use crate::save_load::snapshot::SnapshotBuilder;

fn ranger_logic() -> GameLogic {
    let mut world = GameLogic::new();
    crate::fixture_content::admit_fixture_objects(
        &mut world,
        &[crate::fixture_content::FixtureObject::new("Ranger")
            .kind_of("INFANTRY")
            .health(100.0)
            .walker()],
    );
    world.add_player(Player::new(0, Team::USA, "USA", false));
    world
}

#[test]
fn movement_goal_round_trip_retains_missing_target_and_future_goal() {
    let mut source = ranger_logic();
    let id = source
        .create_object("Ranger", Team::USA, Vec3::ZERO)
        .unwrap();
    let target = source
        .create_object("Ranger", Team::USA, Vec3::new(80.0, 0.0, 20.0))
        .unwrap();
    let goal = source.host_object(target).unwrap().get_position();
    let frame = source.frame;
    {
        let object = source.host_object_mut(id).unwrap();
        object.set_ai_state(
            AIState::Moving,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        object.set_movement_goal_object(Some(target));
        object.requested_destination = Some(goal);
    }
    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    // Decode the actual append envelope, rather than merely cloning Object.
    let record = LifecycleRecords::from_typed(&snapshot.lifecycle_records)
        .unwrap()
        .get(TMAI_MAGIC)
        .unwrap();
    assert_eq!(record.version(), TMAI_VERSION);
    assert!(matches!(
        record.typed_payload(),
        Some(LifecycleRecordPayload::AiTeams(AiTeamRecordSnapshot::V19(_)))
    ));
    let mut restored = ranger_logic();
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    assert_eq!(
        restored.host_object(id).unwrap().movement_goal_object(),
        Some(target)
    );
    let future = Vec3::new(190.0, 0.0, 30.0);
    restored.set_fixture_object_position(target, future);
    restored.refresh_movement_goal_objects(&[id]);
    assert_eq!(
        restored.host_object(id).unwrap().requested_destination,
        Some(future)
    );
    restored.objects.remove(&target);
    let mut bytes = Vec::new();
    append_to_lifecycle_tail(&mut bytes, &restored);
    apply_from_lifecycle_tail(&bytes, &mut restored).unwrap();
    restored.refresh_movement_goal_objects(&[id]);
    assert_eq!(
        restored.host_object(id).unwrap().movement_goal_object(),
        Some(target)
    );
    assert_eq!(
        restored.host_object(id).unwrap().requested_destination,
        Some(future)
    );
}

#[test]
fn invalid_movement_runtime_rows_reject_before_mutation() {
    let mut world = ranger_logic();
    let id = world
        .create_object("Ranger", Team::USA, Vec3::ZERO)
        .unwrap();
    world
        .host_object_mut(id)
        .unwrap()
        .set_movement_goal_object(Some(ObjectId(999)));
    world.host_object_mut(id).unwrap().path_goal_position = Some(Vec3::new(10.0, 0.0, 20.0));
    world.host_object_mut(id).unwrap().path_timestamp = 37;
    let row = |receiver, goal_object| MovementRuntimePersist {
        receiver,
        goal_object,
        path_goal_position: None,
        path_timestamp: 0,
        wander_width_override: None,
    };
    for goals in [
        vec![row(id.0, Some(999)), row(id.0, Some(998))],
        vec![row(0, Some(999))],
        vec![row(u32::MAX, Some(999))],
        vec![row(id.0, Some(0))],
        vec![MovementRuntimePersist {
            path_goal_position: Some([f32::NAN, 0.0, 0.0]),
            ..row(id.0, None)
        }],
        vec![MovementRuntimePersist {
            wander_width_override: Some(f32::INFINITY),
            ..row(id.0, None)
        }],
    ] {
        world
            .host_object_mut(id)
            .unwrap()
            .set_movement_goal_object(Some(ObjectId(777)));
        let mut payload = current_tmai_payload(&world);
        payload.orders_mut().previous.movement_runtime = goals;
        let bytes = encode_tmai_owner(&payload);
        assert!(apply_from_lifecycle_tail(&bytes, &mut world).is_err());
        assert_eq!(
            world.host_object(id).unwrap().movement_goal_object(),
            Some(ObjectId(777))
        );
    }
}

#[test]
fn ordinary_positional_movement_runtime_round_trips_exact_prior_path_goal() {
    let mut world = ranger_logic();
    let id = world
        .create_object("Ranger", Team::USA, Vec3::ZERO)
        .unwrap();
    let frame = world.frame;
    {
        let mover = world.host_object_mut(id).unwrap();
        mover.set_ai_state(
            AIState::Moving,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        mover.requested_destination = Some(Vec3::new(90.0, 0.0, 50.0));
        mover.path_goal_position = Some(Vec3::new(70.0, 0.0, 40.0));
        mover.path_timestamp = 123;
    }
    let mut bytes = Vec::new();
    append_to_lifecycle_tail(&mut bytes, &world);
    world.host_object_mut(id).unwrap().path_goal_position = None;
    world.host_object_mut(id).unwrap().path_timestamp = 0;
    apply_from_lifecycle_tail(&bytes, &mut world).unwrap();
    let mover = world.host_object(id).unwrap();
    assert_eq!(mover.movement_goal_object(), None);
    assert_eq!(
        mover.requested_destination,
        Some(Vec3::new(90.0, 0.0, 50.0))
    );
    assert_eq!(mover.path_goal_position, Some(Vec3::new(70.0, 0.0, 40.0)));
    assert_eq!(mover.path_timestamp, 123);
}
