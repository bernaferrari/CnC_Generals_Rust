//! Real authored accepted fire -> owned materialization -> snapshot continuation.
//! The parent fixture binds parsed named weapons through actual world admission.
use super::*;
use crate::game_logic::combat::live_projectileless_delayed_count_for_test;
use crate::save_load::snapshot::{SnapshotBuilder, WorldSnapshot};

fn encoded_snapshot(world: &GameLogic) -> WorldSnapshot {
    let captured = SnapshotBuilder::new()
        .create_world_snapshot(world)
        .expect("capture actual driving world");
    let wire = generals_save::codec::encode(&captured).expect("serialize actual schema");
    generals_save::codec::decode_exact(&wire).expect("decode actual schema")
}

fn apply_due(world: &mut GameLogic) {
    apply_ready_projectileless_delayed_damage(
        &mut world.weapons.combat_system,
        &mut world.objects,
        world.timing.frame,
        Some(&world.roster.players),
        &mut world.feedback.health_events,
        &mut world.events.ownership_events,
    );
}

fn fire_children(world: &GameLogic) -> Vec<(ObjectId, String, Option<ObjectId>)> {
    let mut children: Vec<_> = world
        .objects
        .registered()
        .filter(|(_, child)| {
            matches!(
                child.identity.template_name.as_str(),
                "AcceptedFireFirstChild" | "AcceptedFireSecondChild"
            )
        })
        .map(|(id, child)| {
            (
                *id,
                child.identity.template_name.clone(),
                child
                    .work.producer_id
                    .filter(|producer| world.objects.contains_key(producer)),
            )
        })
        .collect();
    children.sort_by_key(|(id, _, _)| id.0);
    children
}

#[test]
fn encoded_pending_missile_keeps_accepted_launch_pose_after_shooter_is_destroyed() {
    let (mut source_world, source, target) = world(FLIGHT_FIRST);
    let target_pos = source_world.objects[&target].get_position();
    let (_, shot) = source_world.objects.get_mut(&source).unwrap()
        .prepare_passive_weapon_shot(
            0, target, 10.0, false, source_world.timing.frame, target_pos,
            &mut source_world.weapons.combat_system.fire_sound_loop_events,
            &mut source_world.events.attack_events,
            Some(&source_world.rules.combat_rules.projectile_definitions),
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        ).unwrap();
    let transform = shot.source_context.as_ref().unwrap().launch_transform.unwrap();
    crate::game_logic::combat::queue_projectile(&mut source_world.weapons.combat_system, shot);
    source_world.set_fixture_object_position(source, Vec3::new(35.0, 0.0, 20.0));
    source_world.destroy_object(source).unwrap();
    source_world.process_destroy_list_if_needed();

    let mut original = SnapshotBuilder::new().create_world_snapshot(&source_world).unwrap();
    let expected_pending = generals_save::codec::encode(&original.pending_combat).unwrap();
    let captured = encoded_snapshot(&source_world);
    let bytes = original.to_bytes().unwrap();
    let direct = WorldSnapshot::from_bytes(&bytes).unwrap();
    for saved in [&captured, &direct] {
        assert_eq!(generals_save::codec::encode(&saved.pending_combat).unwrap(), expected_pending);
        let (mut destination, _, _) = world(FLIGHT_FIRST);
        SnapshotBuilder::new().restore_from_snapshot(saved, &mut destination).unwrap();
        assert!(!destination.objects.contains_key(&source));
        destination.materialize_owned_queued_projectiles_with_effects(&mut Default::default()).unwrap();
        let projectiles = destination.weapons.combat_system.projectiles_snapshot();
        assert_eq!(projectiles.len(), 1);
        assert_eq!(projectiles[0].position, transform.w_axis.truncate());
        assert_eq!(destination.objects[&projectiles[0].id].get_position(), transform.w_axis.truncate());
    }
}

#[test]
fn nonfinite_queued_launch_is_rejected_before_encoded_or_world_restore() {
    let (mut source_world, source, target) = world(FLIGHT_FIRST);
    let target_pos = source_world.objects[&target].get_position();
    let (_, mut shot) = source_world.objects.get_mut(&source).unwrap()
        .prepare_passive_weapon_shot(
            0, target, 10.0, false, source_world.timing.frame, target_pos,
            &mut source_world.weapons.combat_system.fire_sound_loop_events,
            &mut source_world.events.attack_events,
            Some(&source_world.rules.combat_rules.projectile_definitions),
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        ).unwrap();
    let mut captured = SnapshotBuilder::new().create_world_snapshot(&source_world).unwrap();
    shot.source_context.as_mut().unwrap().launch_transform =
        Some(glam::Mat4::from_cols_array(&[f32::INFINITY; 16]));
    crate::game_logic::combat::queue_projectile(&mut source_world.weapons.combat_system, shot);
    assert!(SnapshotBuilder::new().create_world_snapshot(&source_world).is_err());
    // Model an encoded corrupt record without bypassing capture validation.
    captured.pending_combat = source_world.weapons.combat_system.pending_combat_snapshot();
    let wire = generals_save::codec::encode(&captured).unwrap();
    assert!(crate::save_load::snapshot::decode_bincode_world_snapshot(&wire).is_err());
    assert!(captured.to_bytes().is_err());
    let (mut destination, receiver, _) = world(FLIGHT_FIRST);
    let position = destination.objects[&receiver].get_position();
    assert!(SnapshotBuilder::new().restore_from_snapshot(&captured, &mut destination).is_err());
    assert_eq!(destination.objects[&receiver].get_position(), position);
}

#[test]
fn pending_combat_snapshot_accepted_fifo_replaces_in_place_queue_and_keeps_retired_source() {
    let (mut source_world, source, target) = world(FLIGHT_FIRST);
    {
        let (source_object, fixture_partition_source_object) =
            source_world.host_object_and_partition_mut(source).unwrap();
        source_object.set_orientation_with_partition_owner(1.25, fixture_partition_source_object);
        source_object.movement.velocity = Vec3::new(2.0, 0.0, 3.0);
    }
    let other = armed_shooter(
        &mut source_world,
        FLIGHT_SECOND,
        Team::USA,
        Vec3::new(0.0, 0.0, 1.0),
    );
    let victim_pos = source_world.objects[&target].get_position();
    source_world
        .objects
        .get_mut(&other)
        .unwrap()
        .set_prev_victim_pos(Some(victim_pos));
    accept(&mut source_world, source, target, 10.0);
    accept(&mut source_world, other, target, 10.0);
    // DelayBetweenShots = 1000 is 30 logic frames (Weapon.cpp:1003-1010).
    source_world.set_current_frame(u64::from(source_world.timing.frame) + 30);
    accept(&mut source_world, source, target, 12.0);
    assert_eq!(source_world.weapons.combat_system.projectile_count(), 3);
    let children = fire_children(&source_world);
    assert_eq!(
        children
            .iter()
            .map(|(_, name, producer)| (name.as_str(), *producer))
            .collect::<Vec<_>>(),
        vec![
            ("AcceptedFireFirstChild", Some(source)),
            ("AcceptedFireSecondChild", Some(other)),
            ("AcceptedFireFirstChild", Some(source))
        ]
    );
    assert!(source_world.weapons.combat_system.take_fire_ocl().is_empty());
    source_world.destroy_object(source).unwrap();
    source_world.process_destroy_list_if_needed();
    assert!(!source_world.objects.contains_key(&source));
    // C++ getProducer resolves through the current roster. The original
    // producer was present at fire time and is absent at the save boundary.
    let children = fire_children(&source_world);
    assert_eq!(source_world.objects[&target].active_body_ledger.health.current, 100.0);
    let captured = encoded_snapshot(&source_world);
    assert!(!captured.objects.contains_key(&source));
    assert_eq!(
        source_world.weapons.combat_system.projectile_count(),
        3,
        "snapshot capture must not consume real flight"
    );
    let (mut destination, reused_source, reused_target) = world(FLIGHT_SECOND);
    assert_eq!((source, target), (reused_source, reused_target));
    accept(&mut destination, reused_source, reused_target, 10.0);
    assert_eq!(destination.weapons.combat_system.projectile_count(), 1);
    finish_accepted_flight(&mut source_world);
    assert_eq!(source_world.objects[&target].active_body_ledger.health.current, 53.0);
    destination.definitions.templates = source_world.definitions.templates.clone();
    SnapshotBuilder::new()
        .restore_from_snapshot(&captured, &mut destination)
        .expect("replace receiving destination flight, not append its prior shot");
    assert!(!destination.objects.contains_key(&source));
    assert_eq!(destination.objects[&target].active_body_ledger.health.current, 100.0);
    assert_eq!(destination.weapons.combat_system.projectile_count(), 3);
    assert_eq!(
        fire_children(&destination),
        children,
        "acceptance effects were already created and saved, never replayed"
    );
    finish_accepted_flight(&mut destination);
    assert_eq!(destination.objects[&target].active_body_ledger.health.current, 53.0);
    assert_eq!(source_world.objects[&target].active_body_ledger.health.current, 53.0);
    finish_accepted_flight(&mut destination);
    assert_eq!(destination.objects[&target].active_body_ledger.health.current, 53.0);
    assert_eq!(fire_children(&destination), children);
    assert!(destination.weapons.combat_system.take_fire_ocl().is_empty());
}

const SLOW_FIRST: &str = "SnapshotFiniteFirstWeapon";
const SLOW_SECOND: &str = "SnapshotFiniteSecondWeapon";

#[test]
fn pending_combat_snapshot_finite_deadline_survives_fresh_and_in_place_same_id_loads() {
    let (mut first, source, target) = world(SLOW_FIRST);
    let (mut second, other_source, other_target) = world(SLOW_SECOND);
    assert_eq!((source, target), (other_source, other_target));
    assert_eq!(first.timing.frame, 100);
    assert_eq!(
        first.objects[&source]
            .selected_native_weapon_rule(0)
            .unwrap()
            .weapon_speed
            .to_bits(),
        0x4120_0001
    );
    accept(&mut first, source, target, 10.0);
    accept(&mut second, other_source, other_target, 10.0);
    first.drain_pending_projectiles_into_combat();
    second.drain_pending_projectiles_into_combat();
    assert_eq!(
        live_projectileless_delayed_count_for_test(&first.weapons.combat_system),
        1
    );
    assert_eq!(
        live_projectileless_delayed_count_for_test(&second.weapons.combat_system),
        1
    );
    assert_eq!(first.objects[&target].active_body_ledger.health.current, 100.0);
    assert_eq!(second.objects[&other_target].active_body_ledger.health.current, 100.0);
    assert_eq!(first.weapons.combat_system.projectile_count(), 0);
    first.destroy_object(source).unwrap();
    first.process_destroy_list_if_needed();
    assert!(!first.objects.contains_key(&source));
    let first_save = encoded_snapshot(&first);
    let second_save = encoded_snapshot(&second);

    let mut fresh = new_owned_world();
    fresh.definitions.templates = first.definitions.templates.clone();
    SnapshotBuilder::new()
        .restore_from_snapshot(&first_save, &mut fresh)
        .expect("fresh continuation");
    SnapshotBuilder::new()
        .restore_from_snapshot(&first_save, &mut first)
        .expect("same-owner in-place continuation");
    SnapshotBuilder::new()
        .restore_from_snapshot(&second_save, &mut second)
        .expect("other same-ID in-place continuation");
    for world in [&mut fresh, &mut first, &mut second] {
        assert_eq!(
            live_projectileless_delayed_count_for_test(&world.weapons.combat_system),
            1
        );
        world.set_current_frame(102);
        apply_due(world);
        assert_eq!(
            world.objects[&target].active_body_ledger.health.current, 100.0,
            "absolute frame103 deadline must still wait"
        );
    }
    fresh.set_current_frame(103);
    apply_due(&mut fresh);
    assert_eq!(fresh.objects[&target].active_body_ledger.health.current, 83.0);
    assert_eq!(first.objects[&target].active_body_ledger.health.current, 100.0);
    assert_eq!(second.objects[&other_target].active_body_ledger.health.current, 100.0);
    first.set_current_frame(103);
    second.set_current_frame(103);
    apply_due(&mut first);
    apply_due(&mut second);
    assert_eq!(first.objects[&target].active_body_ledger.health.current, 83.0);
    assert_eq!(second.objects[&other_target].active_body_ledger.health.current, 87.0);
    for world in [&mut fresh, &mut first, &mut second] {
        assert_eq!(
            live_projectileless_delayed_count_for_test(&world.weapons.combat_system),
            0
        );
        apply_due(world);
    }
    assert_eq!(fresh.objects[&target].active_body_ledger.health.current, 83.0);
    assert_eq!(first.objects[&target].active_body_ledger.health.current, 83.0);
    assert_eq!(second.objects[&other_target].active_body_ledger.health.current, 87.0);
}

#[test]
fn pending_combat_snapshot_explicit_empty_state_replaces_both_dirty_destination_queues() {
    let (empty, source, target) = world(SLOW_FIRST);
    let captured = encoded_snapshot(&empty);
    let (mut destination, same_source, same_target) = world(SLOW_SECOND);
    assert_eq!((source, target), (same_source, same_target));
    accept(&mut destination, same_source, same_target, 10.0);
    destination.drain_pending_projectiles_into_combat();
    assert_eq!(
        live_projectileless_delayed_count_for_test(&destination.weapons.combat_system),
        1
    );
    // DelayBetweenShots = 1000 is 30 logic frames (Weapon.cpp:1003-1010).
    destination.set_current_frame(u64::from(destination.timing.frame) + 30);
    accept(&mut destination, same_source, same_target, 12.0);
    SnapshotBuilder::new()
        .restore_from_snapshot(&captured, &mut destination)
        .expect("replace exact empty captured state");
    assert_eq!(
        live_projectileless_delayed_count_for_test(&destination.weapons.combat_system),
        0
    );
    destination.set_current_frame(110);
    destination.drain_pending_projectiles_into_combat();
    assert_eq!(destination.objects[&target].active_body_ledger.health.current, 100.0);
    assert_eq!(destination.weapons.combat_system.projectile_count(), 0);
    assert!(destination.weapons.combat_system.take_fire_ocl().is_empty());
    assert_eq!(destination.objects[&target].active_body_ledger.health.current, 100.0);
}

#[test]
fn pending_combat_snapshot_rejects_malformed_snapshot_before_mutating_live_owner() {
    let (mut source, shooter, target) = world(FLIGHT_FIRST);
    accept(&mut source, shooter, target, 10.0);
    let mut captured = encoded_snapshot(&source);
    captured.audio_policy.policy.volumes.sound = f32::NAN;
    captured.frame_number = 999;
    let (mut destination, own_shooter, own_target) = world(FLIGHT_SECOND);
    accept(&mut destination, own_shooter, own_target, 10.0);
    let observe = |world: &GameLogic| {
        let mut snapshot = encoded_snapshot(world);
        snapshot.timestamp = std::time::UNIX_EPOCH;
        serde_json::to_value(snapshot).expect("canonical serialized simulation observation")
    };
    let before = observe(&destination);
    let result = SnapshotBuilder::new().restore_from_snapshot(&captured, &mut destination);
    assert!(result.is_err());
    assert_eq!(
        observe(&destination),
        before,
        "failed version admission must leave actual receiving state untouched"
    );
    assert_eq!(destination.timing.frame, 100);
    assert_eq!(destination.objects[&own_target].active_body_ledger.health.current, 100.0);
    assert_eq!(destination.weapons.combat_system.projectile_count(), 1);
    finish_accepted_flight(&mut destination);
    assert_eq!(destination.objects[&own_target].active_body_ledger.health.current, 87.0);
    assert_eq!(source.objects[&target].active_body_ledger.health.current, 100.0);
    assert_eq!(source.weapons.combat_system.projectile_count(), 1);
    finish_accepted_flight(&mut source);
    assert_eq!(source.objects[&target].active_body_ledger.health.current, 83.0);
}

fn save_info(slot: &str) -> crate::save_load::SaveGameInfo {
    crate::save_load::SaveGameInfo {
        pristine_map_name: None,
        filename: slot.to_string(),
        display_name: "Typed pending combat".to_string(),
        description: "actual authored accepted and finite damage continuation".to_string(),
        map_name: "SnapshotCombatMap".to_string(),
        campaign_side: None,
        mission_number: None,
        save_date: std::time::SystemTime::now(),
        game_version: env!("CARGO_PKG_VERSION").to_string(),
        play_time: std::time::Duration::ZERO,
        difficulty: crate::save_load::GameDifficulty::Medium,
        save_type: crate::save_load::SaveFileType::Normal,
    }
}

#[test]
fn pending_combat_snapshot_common_save_load_continues_both_real_queues() {
    let (mut source, shooter, target) = world(SLOW_FIRST);
    accept(&mut source, shooter, target, 10.0);
    assert_eq!(
        live_projectileless_delayed_count_for_test(&source.weapons.combat_system),
        1
    );
    let fast = armed_shooter(
        &mut source,
        FLIGHT_SECOND,
        Team::USA,
        Vec3::ZERO,
    );
    let victim_pos = source.objects[&target].get_position();
    source
        .objects
        .get_mut(&fast)
        .unwrap()
        .set_prev_victim_pos(Some(victim_pos));
    accept(&mut source, fast, target, 10.0);
    assert_eq!(source.weapons.combat_system.projectile_count(), 1);
    assert_eq!(source.objects[&target].active_body_ledger.health.current, 100.0);
    let children = fire_children(&source);
    assert_eq!(children.len(), 1);
    let dir = tempfile::TempDir::new().expect("owned save directory");
    let mut manager = crate::save_load::SaveFileManager::with_save_directory(dir.path());
    manager.init().expect("real manager init");
    manager
        .save_game("both_queues", &source, &save_info("both_queues"))
        .expect("actual Common named-chunk writer");
    let crate::save_load::DecodedGameSave {
        snapshot: decoded, ..
    } = manager
        .load_game_snapshot("both_queues")
        .expect("actual current decoder");
    let mut restored = new_owned_world();
    restored.definitions.templates = source.definitions.templates.clone();
    manager
        .restore_game_snapshot(&decoded, &mut restored)
        .expect("actual staging restore route");
    assert_eq!(restored.weapons.combat_system.projectile_count(), 1);
    assert_eq!(
        live_projectileless_delayed_count_for_test(&restored.weapons.combat_system),
        1
    );
    assert_eq!(fire_children(&restored), children);
    for _ in 0..40 {
        source.timing.frame += 1;
        restored.timing.frame += 1;
        source.update_owned_projectile_impacts(LOGIC_FRAME_TIMESTEP).unwrap();
        restored.update_owned_projectile_impacts(LOGIC_FRAME_TIMESTEP).unwrap();
        source.apply_owned_projectileless_delayed_damage().unwrap();
        restored.apply_owned_projectileless_delayed_damage().unwrap();
        assert_eq!(restored.timing.frame, source.timing.frame);
        assert_eq!(
            restored.objects[&target].active_body_ledger.health.current,
            source.objects[&target].active_body_ledger.health.current
        );
        assert_eq!(
            restored.weapons.combat_system.projectile_count(),
            source.weapons.combat_system.projectile_count()
        );
        assert_eq!(
            live_projectileless_delayed_count_for_test(&restored.weapons.combat_system),
            live_projectileless_delayed_count_for_test(&source.weapons.combat_system)
        );
        assert_eq!(fire_children(&restored), children);
        assert!(restored.weapons.combat_system.take_fire_ocl().is_empty());
        assert!(source.weapons.combat_system.take_fire_ocl().is_empty());
        if source.weapons.combat_system.projectile_count() == 0
            && live_projectileless_delayed_count_for_test(&source.weapons.combat_system) == 0
        {
            break;
        }
    }
    assert_eq!(source.objects[&target].active_body_ledger.health.current, 70.0);
    assert_eq!(restored.objects[&target].active_body_ledger.health.current, 70.0);
    assert_eq!(restored.weapons.combat_system.projectile_count(), 0);
    assert_eq!(
        live_projectileless_delayed_count_for_test(&restored.weapons.combat_system),
        0
    );
    finish_accepted_flight(&mut restored);
    restored.apply_owned_projectileless_delayed_damage().unwrap();
    assert_eq!(restored.objects[&target].active_body_ledger.health.current, 70.0);
    assert_eq!(fire_children(&restored), children);
}

#[test]
fn pending_combat_snapshot_typed_world_continues_real_queue() {
    let (mut source, shooter, target) = world(SLOW_FIRST);
    accept(&mut source, shooter, target, 10.0);
    let mut captured = SnapshotBuilder::new()
        .create_world_snapshot(&source)
        .unwrap();
    let wire = captured.to_bytes().unwrap();
    let decoded = WorldSnapshot::from_bytes(&wire).unwrap();

    let mut restored = new_owned_world();
    restored.definitions.templates = source.definitions.templates.clone();
    SnapshotBuilder::new()
        .restore_from_snapshot(&decoded, &mut restored)
        .unwrap();
    assert_eq!(
        live_projectileless_delayed_count_for_test(&source.weapons.combat_system),
        1,
        "direct capture is observational"
    );
    assert_eq!(
        live_projectileless_delayed_count_for_test(&restored.weapons.combat_system),
        1
    );
    restored.timing.frame = 102;
    restored.apply_owned_projectileless_delayed_damage().unwrap();
    assert_eq!(restored.objects[&target].active_body_ledger.health.current, 100.0);
    restored.timing.frame = 103;
    restored.apply_owned_projectileless_delayed_damage().unwrap();
    assert_eq!(restored.objects[&target].active_body_ledger.health.current, 83.0);
    restored.apply_owned_projectileless_delayed_damage().unwrap();
    assert_eq!(restored.objects[&target].active_body_ledger.health.current, 83.0);
    assert_eq!(
        live_projectileless_delayed_count_for_test(&restored.weapons.combat_system),
        0
    );
    assert_eq!(source.objects[&target].active_body_ledger.health.current, 100.0);
}

#[test]
fn pending_combat_snapshot_current_wire_has_exact_schema_and_end_boundary() {
    let (mut source, shooter, target) = world(SLOW_FIRST);
    accept(&mut source, shooter, target, 10.0);
    source.drain_pending_projectiles_into_combat();
    assert_eq!(
        live_projectileless_delayed_count_for_test(&source.weapons.combat_system),
        1
    );
    let snapshot = SnapshotBuilder::new()
        .create_world_snapshot(&source)
        .unwrap();
    let wire = generals_save::codec::encode(&snapshot).unwrap();
    let decoded = crate::save_load::snapshot::decode_bincode_world_snapshot(&wire).unwrap();
    let mut decoded_combat = crate::game_logic::combat::CombatSystem::new();
    decoded_combat.restore_pending_combat(&decoded.pending_combat);
    assert_eq!(
        live_projectileless_delayed_count_for_test(&decoded_combat),
        1
    );
    assert_eq!(
        generals_save::codec::encode(&decoded.pending_combat).unwrap(),
        generals_save::codec::encode(&snapshot.pending_combat).unwrap(),
        "typed queues retain their body"
    );
    for cut in [0, 3, 4, wire.len() - 1] {
        assert!(
            crate::save_load::snapshot::decode_bincode_world_snapshot(&wire[..cut]).is_err(),
            "truncated positional record {cut}"
        );
    }
    let mut trailing = wire.clone();
    trailing.extend_from_slice(b"unframed data");
    assert!(crate::save_load::snapshot::decode_bincode_world_snapshot(&trailing).is_err());
    assert_eq!(source.objects[&target].active_body_ledger.health.current, 100.0);
    // C++ ceil(30 / (300 * rounded_f32(1/30))) schedules frame 103.
    source.timing.frame = 102;
    apply_due(&mut source);
    assert_eq!(source.objects[&target].active_body_ledger.health.current, 100.0);
    source.timing.frame = 103;
    apply_due(&mut source);
    assert_eq!(source.objects[&target].active_body_ledger.health.current, 83.0);
    assert_eq!(
        live_projectileless_delayed_count_for_test(&source.weapons.combat_system),
        0
    );
}
