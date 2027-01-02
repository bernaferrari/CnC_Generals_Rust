//! Production request/phase boundaries with admitted Dozer module identity.
//! These fixtures never assign current-task or AI/action state directly.
use crate::game_logic::TeamFactoryFixture as _;
use super::super::*;
use crate::command_executor::CommandExecutor;
use crate::command_system::{CommandResult, CommandType, GameCommand, ModifierKeys};
use game_engine::common::thing::update_module::DisabledType;
use generals_sim::dozer::{ActionState, DozerTask};

fn world() -> (GameLogic, ObjectId, ObjectId) {
    world_with_repair_rate("2")
}
fn world_with_repair_rate(rate: &str) -> (GameLogic, ObjectId, ObjectId) {
    let mut world = GameLogic::new();
    world.timing.frame = 10;
    world.add_player(Player::new(0, Team::USA, "DozerOwner", true));
    world.admit_receiving_module_content(crate::assets::ReceivingObjectContent::from_sources([(
        "dozer-request-phase.ini".into(),
        "Object PhaseDozer\nKindOf = VEHICLE DOZER SELECTABLE\nBody = ActiveBody Body\nMaxHealth = 100\nInitialHealth = 100\nEnd\nBehavior = DozerAIUpdate DozerTaskSource\nRepairHealthPercentPerSecond = RATE\nEnd\nEnd\nObject PhaseSite\nKindOf = STRUCTURE\nBuildCost = 0\nBuildTime = 10\nBody = ActiveBody Body\nMaxHealth = 500\nInitialHealth = 500\nEnd\nEnd\nObject PhasePaidSite\nKindOf = STRUCTURE\nBuildCost = 300\nBuildTime = 10\nBody = ActiveBody Body\nMaxHealth = 500\nInitialHealth = 500\nEnd\nBehavior = SupplyWarehouseCreate WarehouseBirth\nEnd\nEnd\nObject PhaseDamaged\nKindOf = STRUCTURE\nBody = ActiveBody Body\nMaxHealth = 500\nInitialHealth = 200\nEnd\nEnd\n".replace("RATE", rate),
    )]).expect("authored content")).expect("admission");
    let actor = world
        .create_object_for_player_with_effects_checked(
            "PhaseDozer",
            0,
            Vec3::ZERO,
            None,
            &mut Default::default(),
        )
        .expect("factory")
        .expect("actor");
    let target = world
        .create_object_for_player_with_effects_checked(
            "PhaseDamaged",
            0,
            Vec3::new(20.0, 0.0, 0.0),
            None,
            &mut Default::default(),
        )
        .expect("factory")
        .expect("target");
    assert!(
        world
            .host_object(actor)
            .unwrap()
            .thing()
            .template
            .draw.receiving_client_template
            .as_ref()
            .and_then(|d| d.dozer_ai_identity())
            .is_some()
    );
    (world, actor, target)
}
fn command(world: &mut GameLogic, id: ObjectId, kind: CommandType) -> CommandResult {
    CommandExecutor::new(world, 0)
        .execute_command(GameCommand {
            command_type: kind,
            player_id: 0,
            command_id: 1,
            timestamp: std::time::SystemTime::now(),
            selected_units: vec![id],
            modifier_keys: ModifierKeys::default(),
        })
        .expect("dozer command")
}
fn drive(world: &mut GameLogic, id: ObjectId, frame: u32) {
    world.timing.frame = frame;
    world
        .update_ai(&[id], 1.0 / 30.0)
        .expect("actual AI/support boundary");
}
#[test]
fn authored_repair_command_records_request_then_enters_action_on_original_phases() {
    let (mut world, id, target) = world();
    let hp = world.host_object(target).unwrap().active_body_ledger.health.current;
    assert!(command(&mut world, id, CommandType::Repair { target_id: target }) == CommandResult::Success);
    let actor = world.host_object(id).unwrap();
    assert_eq!(actor.work.dozer_tasks.current, DozerTask::Invalid);
    assert_eq!(actor.work.dozer_tasks.requests[1].target, Some(target));
    assert!(actor.work.dozer_tasks.docks[1].iter().all(|point| point.valid));
    assert_eq!(world.host_object(target).unwrap().active_body_ledger.health.current, hp);
    drive(&mut world, id, 11);
    assert_eq!(
        world.host_object(id).unwrap().work.dozer_tasks.current,
        DozerTask::Repair
    );
    assert!(matches!(
        world.host_object(id).unwrap().work.dozer_tasks.primary.actions[1].state,
        ActionState::PickPosition { .. }
    ));
    assert_eq!(world.host_object(target).unwrap().active_body_ledger.health.current, hp);
    drive(&mut world, id, 12);
    assert!(matches!(
        world.host_object(id).unwrap().work.dozer_tasks.primary.actions[1].state,
        ActionState::MoveToPosition
    ));
    drive(&mut world, id, 13);
    assert!(matches!(
        world.host_object(id).unwrap().work.dozer_tasks.primary.actions[1].state,
        ActionState::DoAction { enter_frame: 13 }
    ));
    assert_eq!(
        world.host_object(target).unwrap().active_body_ledger.health.current,
        hp,
        "DoAction onEnter is not its update"
    );
    drive(&mut world, id, 14);
    assert!(
        (world.host_object(target).unwrap().active_body_ledger.health.current - (hp + 500.0 * 0.02 / 30.0))
            .abs()
            < 0.001,
        "DoAction heals exactly one authored repair contribution per logic frame"
    );
}

#[test]
fn emp_cancels_the_receiving_authored_dozers_entered_repair() {
    let (mut owner, id, target) = world();
    let (mut peer, peer_id, peer_target) = world();
    assert_eq!((id, target), (peer_id, peer_target));
    let constructing = 1u128 << crate::game_logic::host_enum_table_residual::actively_constructing_model_bit();
    for receiver in [&mut owner, &mut peer] {
        assert_eq!(
            command(receiver, id, CommandType::Repair { target_id: target }),
            CommandResult::Success
        );
        for frame in 11..=14 {
            drive(receiver, id, frame);
        }
        let dozer = receiver.host_object(id).unwrap();
        assert_eq!(dozer.work.dozer_tasks.current, DozerTask::Repair);
        assert_eq!(dozer.dozer_task_repair_target(), Some(target));
        assert_ne!(dozer.model_condition_bits & constructing, 0);
    }

    assert!(owner.apply_emp_pulse_disable_field_at(0, Vec3::ZERO, None));
    let dozer = owner.host_object(id).unwrap();
    assert!(dozer.status.disabled.emp);
    assert_eq!(dozer.work.dozer_tasks.current, DozerTask::Invalid);
    assert_eq!(dozer.dozer_task_repair_target(), None);
    assert_eq!(dozer.model_condition_bits & constructing, 0);

    let peer_dozer = peer.host_object(peer_id).unwrap();
    assert!(!peer_dozer.status.disabled.emp);
    assert_eq!(peer_dozer.work.dozer_tasks.current, DozerTask::Repair);
    assert_eq!(peer_dozer.dozer_task_repair_target(), Some(peer_target));

    let (mut queued, queued_id, queued_target) = world();
    assert_eq!(
        command(&mut queued, queued_id, CommandType::Repair { target_id: queued_target }),
        CommandResult::Success
    );
    assert_eq!(queued.host_object(queued_id).unwrap().work.dozer_tasks.current, DozerTask::Invalid);
    assert!(queued.apply_emp_pulse_disable_field_at(0, Vec3::ZERO, None));
    let queued_dozer = queued.host_object(queued_id).unwrap();
    assert!(queued_dozer.status.disabled.emp);
    assert_eq!(queued_dozer.dozer_task_repair_target(), Some(queued_target));
}

#[test]
fn repair_action_uses_each_worlds_authored_ai_rate() {
    let (mut first, actor, target) = world_with_repair_rate("7");
    let (mut peer, peer_actor, peer_target) = world_with_repair_rate("2");
    assert_eq!((actor, target), (peer_actor, peer_target));
    let first_health = first.host_object(target).unwrap().active_body_ledger.health.current;
    let peer_health = peer.host_object(target).unwrap().active_body_ledger.health.current;
    for game in [&mut first, &mut peer] {
        assert_eq!(command(game, actor, CommandType::Repair { target_id: target }), CommandResult::Success);
        for frame in 11..=14 {
            drive(game, actor, frame);
        }
    }
    let first_gain = first.host_object(target).unwrap().active_body_ledger.health.current - first_health;
    let peer_gain = peer.host_object(target).unwrap().active_body_ledger.health.current - peer_health;
    assert!((first_gain - 500.0 * 0.07 / 30.0).abs() < 0.001);
    assert!((peer_gain - 500.0 * 0.02 / 30.0).abs() < 0.001);
}
#[test]
fn frame_zero_pending_request_is_not_selected_and_same_positive_frame_tie_is_build() {
    let (mut world, id, target) = world();
    world.timing.frame = 0;
    world.dozer_new_task_repair(id, target).unwrap();
    drive(&mut world, id, 0);
    assert_eq!(
        world.host_object(id).unwrap().work.dozer_tasks.current,
        DozerTask::Invalid
    );
    world.timing.frame = 10;
    // Both public original newTask endpoints accept the same supplied object;
    // neither task can be inferred from that shared target identity.
    world.dozer_new_task_build(id, target).unwrap();
    world.dozer_new_task_repair(id, target).unwrap();
    drive(&mut world, id, 11);
    let actor = world.host_object(id).unwrap();
    assert_eq!(
        actor.work.dozer_tasks.current,
        DozerTask::Build,
        "CPP2244 strict > scans BUILD before REPAIR; hq-ylhfz title is stale"
    );
    assert_eq!(actor.work.dozer_tasks.requests[0].target, Some(target));
    assert_eq!(actor.work.dozer_tasks.requests[1].target, Some(target));
}
#[test]
fn native32_same_target_pending_requests_restore_without_legacy_repair_activation() {
    let (mut source, id, target) = world();
    source.dozer_new_task_build(id, target).unwrap();
    source.dozer_new_task_repair(id, target).unwrap();
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).expect("save");
    let (mut restored, _, _) = world();
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .expect("receiving restore");
    let actor = restored.host_object(id).unwrap();
    assert_eq!(
        actor.work.dozer_tasks.current,
        DozerTask::Invalid,
        "DZRP must not invent active Repair"
    );
    assert_eq!(actor.work.dozer_tasks.requests[0].target, Some(target));
    assert_eq!(actor.work.dozer_tasks.requests[1].target, Some(target));
    drive(&mut restored, id, 11);
    assert_eq!(
        restored.host_object(id).unwrap().work.dozer_tasks.current,
        DozerTask::Build
    );
}

#[test]
fn supplied_build_request_does_not_interrupt_busy_motion_but_repair_invalid_current_does() {
    let (mut world, id, target) = world();
    assert!(
        command(
            &mut world,
            id,
            CommandType::Move {
                destination: Vec3::new(500.0, 0.0, 0.0)
            }
        ) == CommandResult::Success);
    let before = world.host_object(id).unwrap().movement.target_position;
    assert_eq!(world.host_object(id).unwrap().ai_state(), AIState::Moving);
    let site = world
        .create_object_under_construction_for_player(
            "PhaseSite",
            0,
            Vec3::new(200.0, 0.0, 0.0),
            0.0,
        )
        .expect("factory").expect("ObjectId");
    world.dozer_new_task_build(id, site).unwrap();
    let actor = world.host_object(id).unwrap();
    assert_eq!(actor.work.dozer_tasks.current, DozerTask::Invalid);
    assert_eq!(
        actor.ai_state(),
        AIState::Moving,
        "newTask resets only primary"
    );
    assert_eq!(actor.movement.target_position, before);
    drive(&mut world, id, 11);
    assert_eq!(
        world.host_object(id).unwrap().work.dozer_tasks.current,
        DozerTask::Invalid,
        "primary Idle waits for inherited AI Idle"
    );
    let retained_path = world.host_object(id).unwrap().movement.path.clone();
    assert!(
        command(&mut world, id, CommandType::Repair { target_id: target }) == CommandResult::Success);
    let actor = world.host_object(id).unwrap();
    assert_eq!(actor.ai_state(),
        AIState::Idle,
        "CPP2359 preamble only for INVALID current"
    );
    assert_eq!(
        actor.movement.path, retained_path,
        "CPP AIMoveToState::onExit marks movement complete without destroying its path"
    );
    assert_eq!(actor.work.dozer_tasks.current, DozerTask::Invalid);
    assert!(
        actor.work.dozer_tasks.requests[0].target.is_some(),
        "BUILD remains parked"
    );
}
#[test]
fn native32_entered_repair_continues_on_the_next_tick() {

    let (mut source, id, target) = world();
    assert!(
        command(&mut source, id, CommandType::Repair { target_id: target }) == CommandResult::Success);
    for frame in 11..14 {
        drive(&mut source, id, frame);
    }
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let mut snapshot = builder
        .create_world_snapshot(&source)
        .expect("save entered action");
    let bytes = snapshot.to_bytes().expect("encode");
    let mut decoded = crate::save_load::WorldSnapshot::from_bytes(&bytes).expect("decode");
    let (mut restored, _, _) = world();
    builder
        .restore_from_snapshot(&decoded, &mut restored)
        .expect("restore entered action");
    let actor = restored.host_object(id).unwrap();
    assert_eq!(actor.work.dozer_tasks.current, DozerTask::Repair);
    assert!(
        matches!(
            actor.work.dozer_tasks.primary.actions[1].state,
            ActionState::DoAction { enter_frame: 13 }
        )
    );
    assert_eq!(actor.work.dozer_tasks.primary.actions[1].control.goal_object, target.0);
    let hp = restored.host_object(target).unwrap().active_body_ledger.health.current;
    drive(&mut restored, id, 14);
    assert_eq!(source.host_object(target).unwrap().active_body_ledger.health.current, hp);
    drive(&mut source, id, 14);
    let expected = source.host_object(target).unwrap().active_body_ledger.health.current;
    assert!(expected > hp);
    assert_eq!(
        restored.host_object(target).unwrap().active_body_ledger.health.current,
        expected
    );
}
#[test]
fn resume_query_uses_recorded_current_owner_even_for_the_same_actor() {
    let (mut source, id, _) = world();
    let site = source
        .create_object_under_construction_for_player("PhaseSite", 0, Vec3::new(20.0, 0.0, 0.0), 0.0)
        .expect("scaffold factory").expect("ObjectId");
    assert_eq!(source.resume_construction(&[id], site).unwrap(), true);
    drive(&mut source, id, 11);
    assert_eq!(
        source.host_object(id).unwrap().work.dozer_tasks.current,
        DozerTask::Build
    );
    assert!(
        !source.can_resume_construction_of(id, site),
        "ActionManager463 has no self-builder exception"
    );
    assert_eq!(source.resume_construction(&[id], site).unwrap(), false);
    assert_eq!(source.host_object(site).unwrap().work.construction.builder_id, Some(id));
    assert_eq!(
        source.host_object(id).unwrap().work.dozer_tasks.current,
        DozerTask::Build
    );
}

#[test]
fn admitted_same_name_worker_kind_and_dock_end_are_receiving_world_values() {
    fn make(class: &str) -> (GameLogic, ObjectId, ObjectId) {
        let mut owner = GameLogic::new();
        owner.timing.frame = 20;
        owner.add_player(Player::new(0, Team::USA, "ClassOwner", true));
        let source = format!(
            "Object SameNameTaskActor\nKindOf = INFANTRY DOZER HARVESTER SELECTABLE\nBody = ActiveBody Body\nMaxHealth = 100\nInitialHealth = 100\nEnd\nBehavior = {class} TaskAI\nEnd\nEnd\nObject SameNameTaskTarget\nKindOf = STRUCTURE\nBody = ActiveBody Body\nMaxHealth = 500\nInitialHealth = 200\nEnd\nEnd\n"
        );
        owner
            .admit_receiving_module_content(
                crate::assets::ReceivingObjectContent::from_sources([(
                    "class-owner.ini".into(),
                    source,
                )])
                .unwrap(),
            )
            .unwrap();
        let id = owner
            .create_object_for_player_with_effects_checked(
                "SameNameTaskActor",
                0,
                Vec3::ZERO,
                None,
                &mut Default::default(),
            )
            .unwrap()
            .unwrap();
        let target = owner
            .create_object_for_player_with_effects_checked(
                "SameNameTaskTarget",
                0,
                Vec3::new(20.0, 0.0, 0.0),
                None,
                &mut Default::default(),
            )
            .unwrap()
            .unwrap();
        (owner, id, target)
    }
    let (mut dozer, id, target) = make("DozerAIUpdate");
    let (mut worker, peer, peer_target) = make("WorkerAIUpdate");
    assert_eq!((id, target), (peer, peer_target));
    assert!(!dozer.host_object(id).unwrap().orders.worker_ai_update);
    assert!(
        worker.host_object(peer).unwrap().orders.worker_ai_update,
        "actual admitted definition, not ambient same-name lookup"
    );
    dozer.dozer_new_task_build(id, target).unwrap();
    worker.dozer_new_task_build(peer, peer_target).unwrap();
    let a = &dozer.host_object(id).unwrap().work.dozer_tasks.docks[0];
    let b = &worker.host_object(peer).unwrap().work.dozer_tasks.docks[0];
    assert_ne!(a[1], a[2], "Dozer END is five cells beyond ACTION");
    assert_eq!(b[1], b[2], "Worker.cpp638 END equals ACTION");
    let _inert = GameLogic::new();
    assert!(!dozer.host_object(id).unwrap().orders.worker_ai_update);
    assert!(worker.host_object(peer).unwrap().orders.worker_ai_update);
}

#[test]
fn untouched_admitted_dozer_initial_primary_roundtrips_typed_world() {
    let (source, id, target) = world();
    let actor = source.host_object(id).unwrap();
    assert!(actor.work.dozer_tasks.primary.control.initialized);
    let source_primary = serde_json::to_value(&actor.work.dozer_tasks.primary).unwrap();
    assert!(actor.test_weapon_condition(8));
    let hp = source.host_object(target).unwrap().active_body_ledger.health.current;
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let mut snapshot = builder
        .create_world_snapshot(&source)
        .expect("untouched source save");
    let encoded = snapshot.to_bytes().expect("typed world save");
    let mut decoded = crate::save_load::WorldSnapshot::from_bytes(&encoded).expect("typed world load");
    let (mut restored, _, _) = world();
    builder
        .restore_from_snapshot(&decoded, &mut restored)
        .expect("receiving restore");
    let actor = restored.host_object(id).unwrap();
    assert_eq!(actor.work.dozer_tasks.current, DozerTask::Invalid);
    assert_eq!(
        serde_json::to_value(&actor.work.dozer_tasks.primary).unwrap(),
        source_primary
    );
    assert!(actor.work.dozer_tasks.primary.control.initialized);
    assert!(actor.test_weapon_condition(8));
    assert_eq!(restored.host_object(target).unwrap().active_body_ledger.health.current, hp);
}

#[test]
fn actual_player_move_cancels_only_the_receiving_dozer_same_id_task() {
    let (mut first, first_id, _) = world();
    let (mut peer, peer_id, _) = world();
    assert_eq!(first_id, peer_id);

    for world in [&mut first, &mut peer] {
        let target = world
            .create_object_for_player_with_effects_checked(
                "PhaseDamaged",
                0,
                Vec3::new(20.0, 0.0, 13.0),
                None,
                &mut Default::default(),
            )
            .expect("repair target factory")
            .expect("repair target");
        assert!(world.dozer_new_task_repair(first_id, target).unwrap());
        drive(world, first_id, 11);
        assert_eq!(
            world.host_object(first_id).unwrap().work.dozer_tasks.current,
            DozerTask::Repair
        );
    }
    let peer_request = peer.host_object(peer_id).unwrap().work.dozer_tasks.requests[1].target;

    assert!(
        system_command(
            &mut first,
            first_id,
            CommandType::Move {
                destination: Vec3::new(500.0, 0.0, 0.0),
            },
        ) == CommandResult::Success);
    assert_eq!(first.host_object(first_id).unwrap().work.dozer_tasks.current,
        DozerTask::Invalid,
        "the checked Dozer aiDoCommand cancel runs before the new move"
    );
    assert_eq!(
        first.host_object(first_id).unwrap().ai_state(),
        AIState::Moving
    );
    assert_eq!(
        peer.host_object(peer_id).unwrap().work.dozer_tasks.current,
        DozerTask::Repair
    );
    assert_eq!(
        peer.host_object(peer_id).unwrap().work.dozer_tasks.requests[1].target,
        peer_request,
        "same numeric ObjectId in a peer world retains its task"
    );

    let snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
        .create_world_snapshot(&first)
        .expect("cancelled construction source snapshot");
    let (mut restored, _, _) = world();
    crate::save_load::snapshot::SnapshotBuilder::new()
        .restore_from_snapshot(&snapshot, &mut restored)
        .expect("cancelled construction restore");
    assert_eq!(
        restored.host_object(first_id).unwrap().work.dozer_tasks.current,
        DozerTask::Invalid
    );
}

#[test]
fn request_cancel_preserves_invalid_dock_raw_coordinates_through_native_wire() {
    let (mut source, id, _) = world();
    let target = source
        .create_object_for_player_with_effects_checked(
            "PhaseDamaged",
            0,
            Vec3::new(20.0, 7.0, 13.0),
            None,
            &mut Default::default(),
        )
        .expect("target factory")
        .expect("target");
    source.dozer_new_task_repair(id, target).unwrap();
    let original = source.host_object(id).unwrap().work.dozer_tasks.docks[1];
    assert!(original.iter().all(|point| point.valid));
    assert!(original.iter().any(|point| point.location != Vec3::ZERO));
    drive(&mut source, id, 11);
    source.dozer_cancel_current_task_from_player(id).unwrap();
    let cancelled = source.host_object(id).unwrap().work.dozer_tasks.docks[1];
    for (before, after) in original.iter().zip(cancelled) {
        assert!(!after.valid, "original cancel clears validity only");
        assert_eq!(after.location, before.location);
    }
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let mut snapshot = builder
        .create_world_snapshot(&source)
        .expect("cancelled source save");
    let bytes = snapshot.to_bytes().expect("native cancelled dock save");
    let mut decoded = crate::save_load::WorldSnapshot::from_bytes(&bytes).expect("native cancelled dock load");
    let (mut restored, _, _) = world();
    builder
        .restore_from_snapshot(&decoded, &mut restored)
        .expect("receiving restore");
    let actor = restored.host_object(id).unwrap();
    assert_eq!(actor.work.dozer_tasks.current, DozerTask::Invalid);
    assert!(actor.work.dozer_tasks.requests[1].target.is_none());
    assert_eq!(
        actor.work.dozer_tasks.docks[1], cancelled,
        "invalid raw locations must survive both coordinate conversions"
    );
}

#[test]
fn direct_snapshot_rejects_foreign_action_definition_before_receiving_mutation() {
    let (mut source, id, target) = world();
    source.dozer_new_task_repair(id, target).unwrap();
    drive(&mut source, id, 11);
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let mut snapshot = builder
        .create_world_snapshot(&source)
        .expect("entered source save");
    let saved = snapshot
        .objects
        .get_mut(&id)
        .unwrap()
        .modules
        .dozer_tasks
        .as_mut()
        .expect("actual source task payload");
    // Corrupt only detached input, never live task/action state.
    let mut value = serde_json::to_value(&*saved).unwrap();
    value["action"]["task"] = serde_json::to_value(DozerTask::Fortify).unwrap();
    *saved = serde_json::from_value(value).unwrap();
    let (mut receiving, _, _) = world();
    receiving.timing.frame = 77;
    let error = builder
        .restore_from_snapshot(&snapshot, &mut receiving)
        .expect_err("foreign nested task definition must be rejected");
    assert!(error.to_string().contains("invalid active action continuation"));
    assert_eq!(receiving.timing.frame, 77);
    assert_eq!(
        receiving.host_object(id).unwrap().work.dozer_tasks.current,
        DozerTask::Invalid
    );
    assert_eq!(receiving.host_object(target).unwrap().active_body_ledger.health.current, 200.0);
}

fn system_command(world: &mut GameLogic, id: ObjectId, kind: CommandType) -> CommandResult {
    crate::command_system::CommandSystem::new()
        .execute_command(
            &GameCommand {
                command_type: kind,
                player_id: 0,
                command_id: 81,
                timestamp: std::time::SystemTime::now(),
                selected_units: vec![id],
                modifier_keys: ModifierKeys::default(),
            },
            world,
        )
}

#[test]
fn fresh_scaffold_admission_rejects_foreign_birth_without_refunding_committed_factory() {
    let (mut world, id, _) = world();
    world.get_player_mut(0).unwrap().resources.supplies = 1000;
    let site = world
        .create_dozer_scaffold(
            "PhasePaidSite",
            0,
            id,
            Vec3::new(200.0, 0.0, 0.0),
            0.0,
            Resources {
                supplies: 300,
                power: 0,
            },
        )
        .expect("factory")
        .expect("site");
    // Exact lifetime mismatch; this is not numeric-ID authority or callback injection.
    let foreign_birth = std::sync::Arc::new(());
    let result = world.dozer_admit_constructed_scaffold_owned(id, &foreign_birth, site);
    assert!(matches!(
        result,
        Err(generals_sim::GameLogicError::Configuration(_))
    ));
    assert_eq!(world.get_player(0).unwrap().effective_supplies(), 700);
    assert!(world.host_object(site).unwrap().status.under_construction);
    assert_eq!(
        world.host_object(id).unwrap().work.dozer_tasks.requests[0].target,
        None
    );
}

#[test]
fn actual_command_system_kindof_dozer_with_base_ai_cannot_admit_a_dozer_task() {
    let mut world = GameLogic::new();
    world.timing.frame = 10;
    world.add_player(Player::new(0, Team::USA, "WrongVirtualConstructor", true));
    world.get_player_mut(0).unwrap().resources.supplies = 1000;
    world.admit_receiving_module_content(crate::assets::ReceivingObjectContent::from_sources([(
        "base-ai-is-not-dozer.ini".into(),
        "Object FalseDozer\nKindOf = VEHICLE DOZER SELECTABLE\nBody = ActiveBody Body\nMaxHealth = 100\nInitialHealth = 100\nEnd\nBehavior = AIUpdateInterface BaseAI\nEnd\nEnd\nObject FalseDozerSite\nKindOf = STRUCTURE\nBuildCost = 300\nBody = ActiveBody Body\nMaxHealth = 500\nInitialHealth = 500\nEnd\nEnd\n".into(),
    )]).expect("authored base AI")).expect("admit base AI");
    let id = world
        .create_object_for_player_with_effects_checked(
            "FalseDozer",
            0,
            Vec3::ZERO,
            None,
            &mut Default::default(),
        )
        .expect("factory")
        .expect("actor");
    let birth = std::sync::Arc::clone(&world.host_object(id).unwrap().display.visual_draw_identity_token);
    assert!(
        system_command(
            &mut world,
            id,
            CommandType::Build {
                template_name: "FalseDozerSite".into(),
                location: Vec3::new(200.0, 0.0, 0.0),
            }
        ) == CommandResult::InvalidCommand);
    assert_eq!(world.get_player(0).unwrap().effective_supplies(), 1000);
    assert_eq!(
        world.host_object(id).unwrap().work.dozer_tasks.requests[0].target,
        None
    );
    let site = world
        .create_object_under_construction_for_player(
            "FalseDozerSite",
            0,
            Vec3::new(200.0, 0.0, 0.0),
            0.0,
        )
        .expect("factory").expect("ObjectId");
    assert!(matches!(
        world.dozer_admit_constructed_scaffold_owned(id, &birth, site),
        Err(generals_sim::GameLogicError::Configuration(_))
    ));
    assert_eq!(
        world.host_object(id).unwrap().work.dozer_tasks.requests[0].target,
        None
    );
}

fn action_build_world() -> (GameLogic, ObjectId, ObjectId) {
    use crate::assets::ReceivingObjectContent;
    use crate::game_logic::{AIState, Player, Resources};

    let mut logic = GameLogic::new();
    // CPP newTask records the current frame; mostRecent selects only a
    // strictly positive order frame, as checked by the frame-zero control.
    logic.timing.frame = 10;
    logic.add_player(Player::new(0, Team::USA, "OwnedBuilder", true));
    logic
        .admit_receiving_module_content(ReceivingObjectContent::from_sources([(
            "wave715-dozer-phase.ini".into(),
            "Object SfDozer\nKindOf = VEHICLE DOZER SELECTABLE\nEnergyProduction = 1\nLocomotor = SET_NORMAL AmericaVehicleDozerLocomotor\nBody = ActiveBody Body\nMaxHealth = 200\nInitialHealth = 200\nEnd\nBehavior = DozerAIUpdate DozerTaskSource\nRepairHealthPercentPerSecond = 2\nEnd\nEnd\nObject SfBarracks\nKindOf = STRUCTURE SELECTABLE FS_SUPPLY_CENTER\nEnergyProduction = 20\nBuildCost = 0\nBuildTime = 10\nBody = ActiveBody Body\nMaxHealth = 1000\nInitialHealth = 1000\nEnd\nBehavior = LockWeaponCreate CompletionLock\nSlotToLock = PRIMARY\nEnd\nEnd\nObject SfRebuildSite\nKindOf = STRUCTURE SELECTABLE FS_SUPPLY_CENTER SCORE_CREATE\nEnergyProduction = 20\nBuildCost = 400\nBuildTime = 10\nBody = ActiveBody Body\nMaxHealth = 1000\nInitialHealth = 1000\nEnd\nWeaponSet\nConditions = None\nWeapon = PRIMARY RebuildFixtureWeapon\nEnd\nBehavior = LockWeaponCreate CompletionLock\nSlotToLock = PRIMARY\nEnd\nEnd\n".into(),
        )])
        .expect("authored Dozer and structure content"))
        .expect("receiving module admission");
    let mut definitions = std::collections::HashMap::new();
    assert_eq!(
        crate::assets::ini_template_loader::parse_weapon_definitions_ini_into(
            &mut definitions,
            "Weapon RebuildFixtureWeapon\nPrimaryDamage = 10\nAttackRange = 100\nEnd\n",
            crate::assets::ini_template_loader::WeaponDefinitionLoadType::Normal,
        ),
        1
    );
    logic
        .admit_weapon_content_snapshot(
            definitions.into_values().map(|weapon| (weapon.name.clone(), weapon)).collect(),
            &[],
        )
        .expect("authored rebuild weapon");
    let dozer = logic
        .create_object_for_player_with_effects_checked(
            "SfDozer",
            0,
            Vec3::ZERO,
            None,
            &mut Default::default(),
        )
        .expect("Dozer factory")
        .expect("admitted Dozer");
    let id = logic
        .create_dozer_scaffold(
            "SfBarracks",
            0,
            dozer,
            Vec3::ZERO,
            0.0,
            Resources::default(),
        )
        .expect("Dozer scaffold factory")
        .expect("admitted structure scaffold");

    // This is the real build request. Place the fixture at its authored
    // dock, then let the admitted DozerAIUpdate enter its construction
    // phase instead of writing target/current/AI state by hand.
    logic.dozer_new_task_build(dozer, id).unwrap();
    (logic, dozer, id)
}
fn action_build_first_piece(world: &mut GameLogic, builder: ObjectId, site: ObjectId, before: f32) {
    for _ in 0..600 {
        world.update_with_dt(1. / 30.);
        if world.host_object(site).unwrap().work.construction.percent > before {
            break;
        }
    }
    assert!(
        world.host_object(site).unwrap().work.construction.percent > before,
        "real full-World BUILD action contributes in its first arrived frame"
    );
    assert_eq!(
        world
            .host_object(builder)
            .unwrap()
            .work.dozer_tasks
            .build_sub_task,
        generals_sim::dozer::DozerBuildSubTask::DoBuildAtDock
    );
}

#[test]
fn owned_dozer_phase_completes_structure_without_ready_writeback() {
    use crate::game_logic::AIState;
    let (mut logic, dozer, id) = action_build_world();
    // Drive both inherited AI and movement. Updating only AI cannot finish
    // the approach to the selected ACTION dock, even if the initial fixture
    // position happened to match the previous dock candidate.
    for _ in 0..600 {
        logic.update_with_dt(1.0 / 30.0);
        let builder = logic.host_object(dozer).expect("live builder");
        if builder.work.dozer_tasks.build_sub_task
            == generals_sim::dozer::DozerBuildSubTask::DoBuildAtDock
        {
            break;
        }
    }
    let builder = logic.host_object(dozer).expect("live builder");
    assert_eq!(builder.work.dozer_tasks.current, DozerTask::Build);
    assert_eq!(
        builder.work.dozer_tasks.build_sub_task,
        generals_sim::dozer::DozerBuildSubTask::DoBuildAtDock,
        "real approach must reach the selected build dock"
    );
    assert_eq!(
        builder.ai_state(),
        AIState::Idle,
        "CPP uses idle inherited AI while building"
    );
    assert_ne!(
        builder.model_condition_bits
            & (1u128
                << crate::game_logic::host_enum_table_residual::actively_constructing_model_bit()),
        0,
        "the actual Dozer action marks its builder actively constructing"
    );
    assert!(logic.host_object(id).unwrap().work.construction.percent > 0.0);
    assert!(logic.host_object(id).unwrap().status.under_construction);
    assert_eq!(logic.host_object(id).unwrap().work.construction.builder_id, Some(dozer));
    // Preserve the original near-complete precondition, but reach the
    // construction phase through admitted Dozer AI before its next action
    // callbacks perform the final increments.
    logic.host_object_mut(id).unwrap().work.construction.percent = 0.99;
    assert_eq!(logic.host_object(id).unwrap().work.construction.percent, 0.99);

    for _ in 0..6 {
        logic.update_with_dt(1.0 / 30.0);
    }
    assert_eq!(logic.host_object(id).unwrap().work.construction.percent, 1.0);
    assert!(!logic.host_object(id).unwrap().status.under_construction);
    assert_eq!(
        logic.host_object(dozer).unwrap().work.dozer_tasks.requests[0].target,
        None
    );
}

#[test]
fn actual_build_native_mid_action_resumes_progress_without_production_timer_contribution() {
    let (mut source, builder, site) = action_build_world();
    action_build_first_piece(&mut source, builder, site, 0.);
    let before = source.host_object(site).unwrap().work.construction.percent;
    source
        .update_construction(&[site, builder], 1.)
        .expect("independent timer/door tick");
    assert_eq!(
        source.host_object(site).unwrap().work.construction.percent,
        before,
        "timer batch no longer contributes"
    );
    let factory = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = factory.create_world_snapshot(&source).unwrap();
    let decoded: crate::save_load::snapshot::WorldSnapshot =
        generals_save::codec::decode_exact(&generals_save::codec::encode(&snapshot).unwrap()).unwrap();
    let (mut restored, restored_builder, restored_site) = action_build_world();
    assert_eq!((builder, site), (restored_builder, restored_site));
    factory
        .restore_from_snapshot(&decoded, &mut restored)
        .unwrap();
    assert_eq!(
        restored.host_object(site).unwrap().work.construction.percent,
        before
    );
    action_build_first_piece(&mut restored, builder, site, before);
    assert_eq!(
        source.host_object(site).unwrap().work.construction.percent,
        before,
        "sameID source remains at saved piece"
    );
    assert_eq!(
        restored.host_object(site).unwrap().work.producer_id,
        Some(builder)
    );
}

#[test]
fn scheduled_build_restore_and_same_id_peer_remain_world_owned() {
    let (mut source, builder, site) = action_build_world();
    let (mut peer, peer_builder, peer_site) = action_build_world();
    assert_eq!((builder, site), (peer_builder, peer_site));
    let peer_initial = peer.host_object(site).unwrap().work.construction.percent;

    action_build_first_piece(&mut source, builder, site, 0.0);
    let saved_progress = source.host_object(site).unwrap().work.construction.percent;
    assert_eq!(peer.host_object(site).unwrap().work.construction.percent, peer_initial);

    let factory = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = factory.create_world_snapshot(&source).unwrap();
    let decoded: crate::save_load::snapshot::WorldSnapshot =
        generals_save::codec::decode_exact(&generals_save::codec::encode(&snapshot).unwrap()).unwrap();
    let (mut restored, restored_builder, restored_site) = action_build_world();
    assert_eq!((builder, site), (restored_builder, restored_site));
    factory.restore_from_snapshot(&decoded, &mut restored).unwrap();

    action_build_first_piece(&mut restored, builder, site, saved_progress);
    assert_eq!(source.host_object(site).unwrap().work.construction.percent, saved_progress);
    assert_eq!(peer.host_object(site).unwrap().work.construction.percent, peer_initial);

    action_build_first_piece(&mut peer, builder, site, peer_initial);
    assert_eq!(source.host_object(site).unwrap().work.construction.percent, saved_progress);
    assert!(restored.host_object(site).unwrap().work.construction.percent > saved_progress);
    assert_eq!(peer.host_object(site).unwrap().work.construction.builder_id, Some(peer_builder));
}
#[test]
fn actual_construct_latch_is_builder_owned_survives_resume_and_is_omitted_from_original_native_wire()
 {
    fn bytes(world: &GameLogic) -> Vec<u8> {
        let mut snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(world)
            .unwrap();
        snapshot.to_bytes().unwrap()
    }
    fn dozer_bytes(world: &GameLogic, builder: ObjectId) -> Vec<u8> {
        let snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(world)
            .unwrap();
        let object = snapshot.objects.get(&builder).unwrap();
        let module = object.modules.dozer_tasks.as_ref().unwrap();
        generals_save::codec::encode(module).unwrap()
    }
    let (mut source, builder, site) = action_build_world();
    let (peer, peer_builder, _) = action_build_world();
    assert_eq!(builder, peer_builder);
    let birth = std::sync::Arc::clone(
        &source
            .host_object(builder)
            .unwrap()
            .display.visual_draw_identity_token,
    );
    let foreign = std::sync::Arc::clone(
        &peer
            .host_object(peer_builder)
            .unwrap()
            .display.visual_draw_identity_token,
    );
    assert!(
        source
            .dozer_record_construct_kind_owned(builder, &foreign, true)
            .is_err()
    );
    assert!(
        !source
            .host_object(builder)
            .unwrap()
            .work.dozer_tasks
            .construct_is_rebuild
    );
    source
        .host_object_mut(site)
        .unwrap()
        .set_status_reconstructing(true);
    let original = bytes(&source);
    let original_dozer = dozer_bytes(&source, builder);
    // Same operation is called before RebuildHole's actual construct factory.
    source
        .dozer_record_construct_kind_owned(builder, &birth, true)
        .unwrap();
    assert!(
        source
            .host_object(builder)
            .unwrap()
            .work.dozer_tasks
            .construct_is_rebuild
    );
    assert_eq!(
        dozer_bytes(&source, builder),
        original_dozer,
        "CPP Dozer/Worker Xfer omits m_isRebuild: no invented current-native field"
    );
    source.dozer_internal_task_complete(builder, false);
    source.dozer_primary_reset_owned(builder);
    source
        .host_object_mut(site)
        .unwrap()
        .set_status_reconstructing(false);
    assert_eq!(source.resume_construction(&[builder], site).unwrap(), true);
    assert!(
        source
            .host_object(builder)
            .unwrap()
            .work.dozer_tasks
            .construct_is_rebuild,
        "aiResumeConstruction/newTask preserve previous construct latch even on ordinary scaffold"
    );
    source
        .dozer_prepare_construct_owned_with_effects(builder, &mut Default::default())
        .unwrap()
        .unwrap();
    assert!(
        !source
            .host_object(builder)
            .unwrap()
            .work.dozer_tasks
            .construct_is_rebuild,
        "next fresh construct entry resets false before factory"
    );
    let mut decoded = crate::save_load::WorldSnapshot::from_bytes(&original).unwrap();
    let (mut receiving, _, _) = action_build_world();
    crate::save_load::snapshot::SnapshotBuilder::new()
        .restore_from_snapshot(&decoded, &mut receiving)
        .unwrap();
    assert!(receiving.host_object(site).unwrap().status.reconstructing);
    assert!(
        !receiving
            .host_object(builder)
            .unwrap()
            .work.dozer_tasks
            .construct_is_rebuild,
        "fresh receiving constructor retains false; site status never repairs an omitted source latch"
    );
    assert!(
        !peer
            .host_object(peer_builder)
            .unwrap()
            .work.dozer_tasks
            .construct_is_rebuild
    );
}

#[test]
fn actual_entered_build_rejects_changed_controller_without_canceling_pending_request() {
    let (mut world, builder, site) = action_build_world();
    action_build_first_piece(&mut world, builder, site, 0.);
    world.add_player(Player::new(1, Team::China, "OtherController", false));
    let team = {
        let mut factory = world.team_factory.lock().unwrap();
        factory
            .init_team_owned(
                "ForeignBuildController".into(),
                "OtherController".into(),
                false,
                None,
                Some(1),
            )
            .unwrap();
        let team = factory.create_team("ForeignBuildController").unwrap();
        let id = team.read().unwrap().get_id();
        id
    };
    assert!(world.set_host_object_team(site, team).unwrap());
    let before = (
        world.host_object(site).unwrap().work.construction.percent,
        world.host_object(site).unwrap().active_body_ledger.health.current,
    );
    world.timing.frame = world.timing.frame.wrapping_add(1);
    world
        .dozer_update_primary_owned(builder).unwrap();
    assert_eq!(
        (
            world.host_object(site).unwrap().work.construction.percent,
            world.host_object(site).unwrap().active_body_ledger.health.current
        ),
        before
    );
    assert_eq!(
        world.host_object(builder).unwrap().work.dozer_tasks.current,
        DozerTask::Invalid
    );
    assert_eq!(
        world.host_object(builder).unwrap().work.dozer_tasks.requests[0].target,
        Some(site),
        "STATE_FAILURE resets primary; it does not invent internalTaskComplete/cancel for the pending request"
    );
}

#[test]
fn actual_rebuild_construct_supplies_birth_flags_before_factory_and_uses_builder_latch_for_completion()
 {
    let (mut world, builder, abandoned) = action_build_world();
    world
        .destroy_object(abandoned).unwrap();
    world.process_destroy_list();
    world.set_scoring_enabled(true);
    let available = world.get_player(0).unwrap().effective_supplies();
    let mut economy_events = std::mem::take(&mut world.events.economy_events);
    world
        .get_player_mut(0)
        .unwrap()
        .withdraw_construction_money(available, &mut economy_events);
    world.events.economy_events = economy_events;
    let cash = world.get_player(0).unwrap().effective_supplies();
    assert_eq!(
        cash, 0,
        "rebuild is admitted despite unaffordable authored400 cost"
    );
    let power = world.get_player(0).unwrap().power_produced;
    let mut observed = false;
    let site = world
        .fixture_create_rebuild_scaffold_observing(
            "SfRebuildSite",
            Team::USA,
            Some(0),
            builder,
            Vec3::new(100., 0., 100.),
            |world, site| {
                observed = true;
                assert!(
                    world
                        .host_object(builder)
                        .unwrap()
                        .work.dozer_tasks
                        .construct_is_rebuild,
                    "actual construct entry precedes ThingFactory callbacks"
                );
                let target = world.host_object(site).unwrap();
                assert!(target.status.under_construction);
                assert!(
                    target.status.reconstructing,
                    "CPP1667 supplies both bits before onCreate"
                );
                assert_eq!(
                    target.work.construction.percent, 1.,
                    "authored initial factory state before construct tail"
                );
                assert_eq!(target.active_body_ledger.health.current, 1000.);
                assert_eq!(target.work.construction.builder_id, None);
                assert_eq!(target.work.producer_id, None);
                assert!(target.armament.slot(0).is_some(), "authored PRIMARY exists before completion");
                assert_eq!(
                    target.armament.firing.weapon_lock_type,
                    crate::game_logic::WeaponLockType::NotLocked,
                    "onBuildComplete has not run at birth"
                );
                assert!(!target.work.construction.power_admitted);
                assert_eq!(
                    world.get_player(0).unwrap().power_produced,
                    power,
                    "no premature constructor power then late status correction"
                );
            },
        )
        .expect("actual rebuild construct")
        .expect("rebuild bypasses normal cost/prerequisite refusal");
    assert!(observed);
    assert_eq!(world.host_object(site).unwrap().work.construction.percent, 0.);
    assert_eq!(world.host_object(site).unwrap().active_body_ledger.health.current, 1.);
    assert_eq!(world.host_object(site).unwrap().work.construction.builder_id, Some(builder));
    assert_eq!(
        world.host_object(builder).unwrap().work.dozer_tasks.requests[0].target,
        Some(site)
    );
    assert_eq!(
        world.get_player(0).unwrap().effective_supplies(),
        cash,
        "rebuild never withdraws400 authored cost"
    );
    action_build_first_piece(&mut world, builder, site, 0.);
    world.host_object_mut(site).unwrap().work.construction.percent = 0.9999;
    assert!(
        world
            .dozer_build_action_frame_owned(builder, site, &mut Default::default())
            .expect("actual rebuilding completion")
    );
    assert!(!world.host_object(site).unwrap().status.reconstructing);
    assert_eq!(
        world.get_player(0).unwrap().statistics.structures_built(),
        0,
        "captured builder construct latch survives site status clear and skips rebuild score"
    );
    assert_eq!(
        world.host_object(site).unwrap().armament.firing.weapon_lock_type,
        crate::game_logic::WeaponLockType::LockedPermanently
    );
    assert_eq!(world.get_player(0).unwrap().power_produced, power + 20);
    assert!(
        world
            .host_object(builder)
            .unwrap()
            .work.dozer_tasks
            .construct_is_rebuild,
        "internalTaskComplete does not reset the construct latch"
    );
}

#[test]
fn begin_construct_routes_to_the_stored_rotated_work_dock_without_axis_swap() {
    use crate::game_logic::{HostGeometryInfo, HostGeometryType};
    let (mut logic, actor, site) = action_build_world();
    let yaw = std::f32::consts::FRAC_PI_4;
    let forward = glam::Mat4::from_rotation_y(yaw).transform_vector3(Vec3::X);
    let center = forward * 100.0;
    let shape = HostGeometryInfo {
        geom_type: HostGeometryType::Box,
        major_radius: 35.0,
        minor_radius: 15.0,
        height: 20.0,
        authored: true,
        is_small: false,
    };
    {
        let (building, partition) = logic.host_object_and_partition_mut(site).unwrap();
        building.set_position_with_partition_owner(center, 0, &mut Default::default(), partition);
        building.set_orientation_with_partition_owner(yaw, partition);
        building.set_geometry_info_with_partition_owner(shape.to_host_geometry(), partition);
    }
    {
        let (builder, partition) = logic.host_object_and_partition_mut(actor).unwrap();
        let vehicle = HostGeometryInfo {
            major_radius: 12.0,
            minor_radius: 5.0,
            ..shape
        };
        builder.set_geometry_info_with_partition_owner(vehicle.to_host_geometry(), partition);
        builder.targeting.target = Some(site);
    }
    assert!(logic.unit_command_begin_construct(actor, center).unwrap());
    let builder = logic.host_object(actor).unwrap();
    let dock = builder.dozer_dock_action().unwrap();
    assert!(dock.distance(center - forward * (35.0 + 13.0 + 5.0 + 10.0)) < 0.01, "{dock:?}");
    assert_eq!(builder.motion.navigation.requested_destination, Some(dock));
    assert_eq!(builder.work.dozer_tasks.docks[0][0].point(), Some(dock));
    assert_eq!(builder.work.dozer_tasks.requests[0].target, Some(site));
    assert_eq!(logic.host_object(site).unwrap().work.construction.builder_id, Some(actor));
}
