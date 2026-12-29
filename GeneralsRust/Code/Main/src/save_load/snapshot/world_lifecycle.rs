//! World lifecycle records and receiving-world identity fixups.

use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use super::WorldSnapshot;

pub(crate) fn apply_world_lifecycle(
    snapshot: &WorldSnapshot,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    let mut candidates = Vec::with_capacity(snapshot.objects.len());
    // Preserve receiving registration order for lifecycle commits and rider
    // rebinding after all Objects have been installed.
    for (id, object) in game_logic.host_objects().registered() {
        if let Some(saved) = snapshot.objects.get(id) {
            let mut candidate = object.clone();
            candidate.apply_object_lifecycle(&saved.lifecycle).map_err(|err| {
                SaveLoadError::Corrupted(format!("apply lifecycle for object {id}: {err}"))
            })?;
            candidate.status.destroyed = saved.status.destroyed;
            candidate.set_status_stealthed(saved.status.stealthed);
            candidate.set_status_detected(saved.status.detected);
            candidates.push((*id, candidate));
        }
    }
    generals_sim::railroad::HostRailroadRegistry::validate_continuations(
        &snapshot.railroad_cars,
        |id| game_logic.host_objects().lookup(&id).is_some(),
    )
    .map_err(SaveLoadError::Corrupted)?;
    let railroad = generals_sim::railroad::HostRailroadRegistry::from_car_continuations(
        &snapshot.railroad_cars,
    );
    super::spawn_behavior_persist::restore(&snapshot.objects, game_logic, &mut candidates)?;
    validate_overlord_containment_candidates(game_logic, &candidates)?;
    let restored: Vec<_> = candidates.iter().map(|(id, _)| *id).collect();
    commit_lifecycle_candidates(game_logic, candidates)?;
    game_logic.economy.infrastructure.railroad = railroad;
    rebind_helix_portable_structures(game_logic);
    for id in restored {
        game_logic.railed_dock_rebind_after_load(id);
    }
    Ok(())
}

/// Restore continuation values without admitting a new Object lifetime or
/// changing C++ registration order. This restore-only clone path runs before
/// paired native resource adoption; it is not a live callback replacement API.
fn commit_lifecycle_candidates(
    game_logic: &mut GameLogic,
    candidates: Vec<(ObjectId, crate::game_logic::Object)>,
) -> SaveLoadResult<()> {
    // Validate the complete batch before any write. Duplicate saved envelopes
    // retain their existing ordered last-value-wins policy.
    for (id, candidate) in &candidates {
        let existing = game_logic.objects.get(id).ok_or_else(|| {
            SaveLoadError::Corrupted(format!("lifecycle continuation missing object {}", id.0))
        })?;
        if candidate.id != *id
            || existing.id != *id
            || candidate.display.visual_object_generation != existing.display.visual_object_generation
            || !std::sync::Arc::ptr_eq(
                &candidate.display.visual_draw_identity_token,
                &existing.display.visual_draw_identity_token,
            )
        {
            return Err(SaveLoadError::Corrupted(format!(
                "lifecycle continuation changed object lifetime {}",
                id.0
            )));
        }
    }
    for (id, mut candidate) in candidates {
        let existing = game_logic
            .objects
            .get_mut(&id)
            .ok_or_else(|| SaveLoadError::Corrupted(format!("lifecycle continuation missing object {}", id.0)))?;
        candidate
            .take_restored_runtime_attachments_from(existing)
            .map_err(|error| SaveLoadError::Corrupted(error.to_owned()))?;
        let expiry = candidate.effects.area_effect.emp_pulse_spheroid
            .then_some(candidate.effects.area_effect.emp_pulse_spheroid_expires_frame)
            .flatten();
        *existing = candidate;
        game_logic.note_emp_spheroid_expiry(expiry);
    }
    Ok(())
}

/// Validate payload identity against the receiving Object rosters before
/// committing the detached behavior candidates.
fn validate_overlord_containment_candidates(
    game_logic: &GameLogic,
    candidates: &[(ObjectId, crate::game_logic::Object)],
) -> SaveLoadResult<()> {
    let candidates: std::collections::HashMap<_, _> =
        candidates.iter().map(|(id, object)| (*id, object)).collect();
    let object = |id: ObjectId| {
        candidates.get(&id).copied().or_else(|| game_logic.host_object(id))
    };
    let ordinary_passengers: std::collections::HashSet<_> = game_logic
        .host_objects()
        .registered_values()
        .flat_map(|owner| owner.transit.occupants.iter().copied())
        .collect();
    let mut helix_portables = std::collections::HashSet::new();
    for (&id, registered) in game_logic.host_objects().registered() {
        let owner = candidates.get(&id).copied().unwrap_or(registered);
        if owner.transit.passengers.is_helix_transport {
            if let Some(child_id) = owner.transit.passengers.overlord_portable_occupant {
                let valid = child_id != id && helix_portables.insert(child_id)
                    && object(child_id).is_some_and(|child| {
                        child.is_kind_of(crate::game_logic::KindOf::PortableStructure)
                    })
                    && !ordinary_passengers.contains(&child_id);
                if !valid {
                    return Err(SaveLoadError::Corrupted(format!(
                        "Helix {} has invalid portable structure ID", id.0
                    )));
                }
            }
            continue;
        }
        if !owner.transit.passengers.overlord_redirection_active {
            // Inactive-but-installed payload is an original onDie phase.
            continue;
        }
        let valid = owner
            .transit.passengers.overlord_portable_occupant
            .filter(|child_id| *child_id != id)
            .and_then(|child_id| object(child_id).map(|child| (child_id, child)))
            .is_some_and(|(child_id, child)| {
                child.transit.contained_by == Some(id) && owner.transit.occupants.contains(&child_id)
            });
        if !valid {
            return Err(SaveLoadError::Corrupted(format!(
                "active Overlord {} has invalid portable containment owner",
                id.0
            )));
        }
    }
    Ok(())
}

fn rebind_helix_portable_structures(game_logic: &mut GameLogic) {
    // HelixContain::xfer stores its portable ID separately from the
    // TransportContain list. Restore only friend_setContainedBy; this is not
    // an OpenContain insertion and must not affect the passenger roster.
    let portable_links: Vec<_> = game_logic.host_objects().registered_values()
        .filter(|host| host.transit.passengers.is_helix_transport)
        .filter_map(|host| host.transit.passengers.overlord_portable_occupant.map(|child| (host.id, child)))
        .collect();
    for (host, child) in portable_links {
        if let Some(object) = game_logic.host_object_mut(child) {
            object.transit.contained_by = Some(host);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn spawn_point_invalid_occupant_and_missing_template_fail_before_world_replacement() {
        use crate::game_logic::Team;
        use crate::save_load::snapshot::SnapshotBuilder;
        // Retail GLAStingerSite authors SpawnBehavior (its Stinger soldiers)
        // and a production exit, all admitted before NewGame.
        fn world() -> GameLogic {
            use crate::fixture_content::{admit_fixture_objects, FixtureObject};
            let mut world = GameLogic::new();
            admit_fixture_objects(
                &mut world,
                &[
                    FixtureObject::new("GLAStingerSite")
                        .kind_of("STRUCTURE SPAWNS_ARE_THE_WEAPONS")
                        .health(1000.0)
                        .module("Behavior = SpawnBehavior SpawnTag\n SpawnNumber = 1\n SpawnReplaceDelay = 1000\n SpawnTemplateName = GLAInfantryStingerSoldier\n SpawnTemplateName = GLAInfantryStingerSoldier\n InitialBurst = 1\nEnd")
                        .module("Behavior = DefaultProductionExitUpdate Exit\nEnd"),
                    FixtureObject::new("GLAInfantryStingerSoldier")
                        .kind_of("INFANTRY")
                        .health(100.0),
                    FixtureObject::new("Sentinel").health(100.0),
                ],
            );
            world
        }
        let mut source = world();
        let parent = source.create_object("GLAStingerSite", Team::GLA, glam::Vec3::ZERO).unwrap();
        // SpawnBehavior creates its first child on update (SpawnBehavior.cpp:186-247).
        source.timing.frame = 1;
        source
            .update_spawn_behavior_with_effects(&mut Default::default())
            .unwrap();
        {
            let object = source.host_object_mut(parent).unwrap();
            assert_eq!(object.life.spawn_behavior.schedule.spawn_count, 1);
            assert_eq!(object.life.spawn_behavior.schedule.template_index, 1);
            object.life.spawn_behavior.schedule.initial_burst_remaining = 0;
            object.life.spawn_behavior.schedule.first_batch_count = -7;
            object.life.spawn_behavior.schedule.self_tasking_spawn_count = 3;
            object.life.spawn_behavior.schedule.aggregate_health = true;
            object.life.spawn_behavior.schedule.active = false;
        }
        let builder = SnapshotBuilder::new();
        let captured = builder.create_world_snapshot(&source).unwrap();
        let valid_snapshot =
            super::super::WorldSnapshot::from_bytes(&captured.to_bytes().unwrap()).unwrap();
        let runtime = &valid_snapshot.objects[&parent].spawn_behavior.as_deref().unwrap().runtime;
        assert_eq!(runtime.initial_times_inited, true);
        assert_eq!(runtime.spawn_template_name, "GLAInfantryStingerSoldier");
        assert_eq!(runtime.oneshot_countdown, -1);
        assert_eq!(runtime.frames_to_wait, 15);
        assert_eq!(runtime.first_batch_count, -7);
        assert_eq!(runtime.active, false);
        assert_eq!(runtime.aggregate_health, true);
        assert_eq!(runtime.spawn_count, 1);
        assert_eq!(runtime.self_tasking_spawn_count, 3);
        let mut valid_receiver = world();
        builder.restore_from_snapshot(&valid_snapshot, &mut valid_receiver).unwrap();
        let restored = valid_receiver.host_object(parent).unwrap();
        assert_eq!(restored.life.spawn_behavior.template_name, "GLAInfantryStingerSoldier");
        assert_eq!(restored.life.spawn_behavior.schedule.oneshot_remaining, -1);
        assert_eq!(restored.life.spawn_behavior.schedule.first_batch_count, -7);
        assert!(!restored.life.spawn_behavior.schedule.active);
        assert!(restored.life.spawn_behavior.schedule.aggregate_health);
        assert_eq!(restored.life.spawn_behavior.schedule.spawn_count, 1);
        assert_eq!(restored.life.spawn_behavior.schedule.self_tasking_spawn_count, 3);
        // SpawnBehavior.cpp:1071-1125 never transfers the template iterator
        // or m_initialBurstCountdown. Both return to constructor state even
        // though the source had advanced/consumed them.
        assert_eq!(restored.life.spawn_behavior.schedule.template_index, 0);
        assert_eq!(restored.life.spawn_behavior.schedule.initial_burst_remaining, 1);
        assert_eq!(restored.life.spawn_behavior.child_births().len(), 1);

        let mut missing_snapshot = builder.create_world_snapshot(&source).unwrap();
        missing_snapshot.objects.get_mut(&parent).unwrap().spawn_behavior.as_deref_mut().unwrap()
            .runtime
            .spawn_template_name = "MissingSpawnTemplate".into();
        let mut missing_receiver = world();
        let missing_sentinel = missing_receiver.create_object("Sentinel", Team::USA, glam::Vec3::X).unwrap();
        let missing_before = missing_receiver.host_object(missing_sentinel).unwrap().get_position();
        assert!(builder.restore_from_snapshot(&missing_snapshot, &mut missing_receiver).is_err());
        assert_eq!(missing_receiver.host_object(missing_sentinel).unwrap().get_position(), missing_before);

        let mut snapshot = builder.create_world_snapshot(&source).unwrap();
        snapshot.objects.get_mut(&parent).unwrap().spawn_behavior.as_deref_mut().unwrap().door_state = vec![Some(ObjectId(u32::MAX))];
        let mut receiver = world();
        let sentinel = receiver.create_object("Sentinel", Team::USA, glam::Vec3::X).unwrap();
        let before = receiver.host_object(sentinel).unwrap().get_position();
        assert!(builder.restore_from_snapshot(&snapshot, &mut receiver).is_err());
        assert_eq!(receiver.host_object(sentinel).unwrap().get_position(), before);
    }

    #[test]
    fn restored_fallback_emp_spheroid_expires_at_its_saved_frame() {
        use crate::game_logic::{Team, ThingTemplate};
        let make_world = || {
            let mut world = GameLogic::new();
            world.definitions.templates.insert("FallbackSpheroid".into(), ThingTemplate::new("FallbackSpheroid"));
            let id = world.create_object("FallbackSpheroid", Team::Neutral, glam::Vec3::ZERO).unwrap();
            (world, id)
        };
        let (mut original, id) = make_world();
        let object = original.host_object_mut(id).unwrap();
        object.effects.area_effect.emp_pulse_spheroid = true;
        object.effects.area_effect.emp_pulse_spheroid_expires_frame = Some(42);
        let snapshot = crate::save_load::SnapshotBuilder::new().create_world_snapshot(&original).unwrap();

        let (mut restored, restored_id) = make_world();
        assert_eq!(id, restored_id);
        apply_world_lifecycle(&snapshot, &mut restored).unwrap();
        restored.timing.frame = 41;
        restored.update_emp_pulse_spheroids().unwrap();
        assert!(restored.host_object(id).unwrap().effects.area_effect.emp_pulse_spheroid);
        restored.timing.frame = 42;
        restored.update_emp_pulse_spheroids().unwrap();
        assert!(restored.host_object(id).is_none_or(|object| !object.effects.area_effect.emp_pulse_spheroid));
    }

    #[test]
    fn restore_resets_only_driving_railroad_and_restores_saved_conductor() {
        use crate::game_logic::{HostConductorState, HostRailroadCar};
        let mut owner = GameLogic::new();
        let mut peer = GameLogic::new();
        let mut stale = HostRailroadCar::new_carriage(ObjectId(99));
        stale.speed = 9.0;
        owner.restore_railroad_car(stale.clone());
        peer.restore_railroad_car(stale);
        apply_world_lifecycle(&WorldSnapshot::default(), &mut owner).unwrap();
        assert!(owner.railroad_car(ObjectId(99)).is_none());
        assert_eq!(peer.railroad_car(ObjectId(99)).unwrap().speed, 9.0);
        let mut car = HostRailroadCar::new_locomotive(ObjectId(7));
        car.conductor_state = HostConductorState::WaitAtStation;
        car.track_distance = 55.0;
        car.wait_at_station_timer = 12;
        car.held = true;
        let object = crate::game_logic::Object::new(
            crate::game_logic::ThingTemplate::new("CivilianTrainEngine"),
            ObjectId(7),
            crate::game_logic::Team::USA,
        );
        owner.objects.insert(ObjectId(7), object);
        owner.restore_railroad_car(car);
        let saved = WorldSnapshot {
            railroad_cars: owner.economy.infrastructure.railroad.capture_continuations_in_order(
                owner.host_objects().registered_values().map(|object| object.id),
            ),
            ..WorldSnapshot::default()
        };
        apply_world_lifecycle(&saved, &mut owner).unwrap();
        let restored = owner.railroad_car(ObjectId(7)).unwrap();
        assert_eq!(restored.conductor_state, HostConductorState::WaitAtStation);
        assert_eq!(restored.track_distance, 55.0);
        assert_eq!(restored.wait_at_station_timer, 12);
        assert!(restored.held);
        assert_eq!(peer.railroad_car(ObjectId(99)).unwrap().speed, 9.0);
    }

    #[test]
    fn world_restore_preflights_typed_railroad_owners_before_replacing_the_receiver() {
        use crate::game_logic::{Team, ThingTemplate};
        use crate::save_load::snapshot::{SnapshotBuilder, WorldSnapshot};

        let make_world = || {
            let mut world = GameLogic::new();
            world.definitions.templates.insert(
                "CivilianTrainEngine".into(),
                ThingTemplate::new("CivilianTrainEngine"),
            );
            let id = world.create_object("CivilianTrainEngine", Team::USA, glam::Vec3::ZERO).unwrap();
            (world, id)
        };
        let (mut source, id) = make_world();
        let (mut receiver, receiver_id) = make_world();
        assert_eq!(id, receiver_id);
        source.set_railroad_held(id, true);
        receiver.set_railroad_held(receiver_id, false);

        let builder = SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).unwrap();
        assert_eq!(snapshot.railroad_cars.len(), 1);
        let encoded = generals_save::codec::encode(&snapshot).unwrap();
        let mut restored: WorldSnapshot = generals_save::codec::decode_exact(&encoded).unwrap();

        let car = restored.railroad_cars[0].clone();
        let mut missing = car.clone();
        missing.object_id = ObjectId(999_999);
        for invalid in [car, missing] {
            restored.railroad_cars.push(invalid);
            let error = builder.restore_from_snapshot(&restored, &mut receiver).unwrap_err();
            assert!(error.to_string().contains("invalid railroad continuation owner"));
            assert!(receiver.host_object(receiver_id).is_some());
            assert!(!receiver.railroad_car(receiver_id).unwrap().held);
            restored.railroad_cars.pop();
        }
        let mut invalid_count = restored.railroad_cars[0].clone();
        invalid_count.unpulled_updates = -1;
        let mut invalid_distance = restored.railroad_cars[0].clone();
        invalid_distance.puller_distance = Some(f32::INFINITY);
        for invalid in [invalid_count, invalid_distance] {
            let continuation = std::mem::replace(&mut restored.railroad_cars[0], invalid);
            let error = builder.restore_from_snapshot(&restored, &mut receiver).unwrap_err();
            assert!(error.to_string().contains("invalid railroad pull continuation"));
            assert!(!receiver.railroad_car(receiver_id).unwrap().held);
            restored.railroad_cars[0] = continuation;
        }
        builder.restore_from_snapshot(&restored, &mut receiver).unwrap();
        assert!(receiver.railroad_car(receiver_id).unwrap().held);
    }

    #[test]
    fn producer_id_survives_restore_after_the_producer_is_destroyed() {
        use crate::game_logic::{Team, ThingTemplate};
        use crate::save_load::{SnapshotBuilder, WorldSnapshot};

        const TEMPLATE: &str = "SavedProducerIdentity";
        let session = || {
            let mut world = GameLogic::new();
            world
                .definitions.templates
                .insert(TEMPLATE.into(), ThingTemplate::new(TEMPLATE));
            let ids = std::array::from_fn(|_| {
                world
                    .create_object(TEMPLATE, Team::USA, glam::Vec3::ZERO)
                    .unwrap()
            });
            (world, ids)
        };
        let (mut source, [live, retired, first, second]) = session();
        source.host_object_mut(first).unwrap().work.producer_id = Some(live);
        source.host_object_mut(second).unwrap().work.producer_id = Some(retired);
        source.destroy_object(retired).unwrap();
        source.process_destroy_list();
        assert!(source.host_object(retired).is_none());
        assert_eq!(
            source.host_object(second).unwrap().work.producer_id,
            Some(retired)
        );

        let (mut receiver, peer_ids) = session();
        assert_eq!(peer_ids, [live, retired, first, second]);
        receiver.host_object_mut(second).unwrap().work.producer_id = Some(live);
        let builder = SnapshotBuilder::new();
        let saved = builder.create_world_snapshot(&source).unwrap();
        let decoded = WorldSnapshot::from_bytes(&saved.to_bytes().unwrap()).unwrap();
        assert_eq!(decoded.objects[&second].producer_id, Some(retired));
        builder
            .restore_from_snapshot(&decoded, &mut receiver)
            .unwrap();

        assert!(receiver.host_object(retired).is_none());
        assert_eq!(receiver.host_object(first).unwrap().work.producer_id, Some(live));
        assert_eq!(
            receiver.host_object(second).unwrap().work.producer_id,
            Some(retired)
        );
    }

    fn continuation_owner() -> GameLogic {
        use crate::game_logic::{Object, Team, ThingTemplate};
        let mut owner = GameLogic::new();
        for id in [7, 8] {
            owner.add_object(Object::new(
                ThingTemplate::new("Continuation"),
                ObjectId(id),
                Team::USA,
            ));
        }
        owner
    }

    #[test]
    fn continuation_commit_preserves_lifetime_registration_and_peer() {
        let mut owner = continuation_owner();
        let peer = continuation_owner();
        let order = owner.objects.ordered_ids().to_vec();
        {
            let installed = owner.objects.get_mut(&ObjectId(7)).unwrap();
            installed.active_body_ledger.kill_experience_awarded = true;
            installed.life.demise.kill_score_phase = crate::game_logic::kill_credit::KillScorePhase::Complete;
            installed.veterancy.experience.current = 173.25;
            installed.veterancy.experience_sink = Some(ObjectId(8));
            installed.veterancy.experience_scalar = 1.75;
            installed.life.native_die_runtime.completed.extend([2, 9]);
            installed.life.native_die_runtime.ai_dead = true;
            installed.life.native_die_runtime.pending_create = Some(13);
            installed
                .unit_ai_runtime
                .enter_guard_return(glam::Vec3::new(1.0, 2.0, 3.0), 87);
            installed.unit_ai_runtime.set_guard_updated_frame(Some(44));
            installed
                .unit_ai_runtime
                .set_guard_anchor(Some(glam::Vec3::splat(5.0)));
            installed.unit_ai_runtime.set_hunt_scan_deadline(Some(91));
            installed.unit_ai_runtime.set_quick_exit_deadline(Some(93));
        }
        let original = owner.objects[&ObjectId(7)].clone();
        let mut first = original.clone();
        first.work.producer_id = Some(ObjectId(81));
        let mut last = original.clone();
        last.work.producer_id = Some(ObjectId(82));
        commit_lifecycle_candidates(&mut owner, vec![(ObjectId(7), first), (ObjectId(7), last)])
            .unwrap();
        let restored = &owner.objects[&ObjectId(7)];
        assert_eq!(restored.work.producer_id, Some(ObjectId(82)));
        assert!(restored.active_body_ledger.kill_experience_awarded);
        assert_eq!(
            restored.life.demise.kill_score_phase,
            crate::game_logic::kill_credit::KillScorePhase::Complete
        );
        assert_eq!(restored.veterancy.experience.current, 173.25);
        assert_eq!(restored.veterancy.experience_sink, Some(ObjectId(8)));
        assert_eq!(restored.veterancy.experience_scalar, 1.75);
        assert_eq!(
            restored
                .life.native_die_runtime
                .completed
                .iter()
                .copied()
                .collect::<Vec<_>>(),
            vec![2, 9]
        );
        assert!(restored.life.native_die_runtime.ai_dead);
        assert_eq!(restored.life.native_die_runtime.pending_create, Some(13));
        assert_eq!(
            restored.unit_ai_runtime.guard_phase(),
            Some(
                generals_sim::object::ai::GuardPhase::Return {
                    goal: glam::Vec3::new(1.0, 2.0, 3.0)
                }
            )
        );
        assert_eq!(restored.unit_ai_runtime.guard_scan_deadline(), Some(87));
        assert_eq!(restored.unit_ai_runtime.guard_updated_frame(), Some(44));
        assert_eq!(
            restored.unit_ai_runtime.guard_anchor(),
            Some(glam::Vec3::splat(5.0))
        );
        assert_eq!(restored.unit_ai_runtime.hunt_scan_deadline(), Some(91));
        assert_eq!(restored.unit_ai_runtime.quick_exit_deadline(), Some(93));
        assert_eq!(
            restored.display.visual_object_generation,
            original.display.visual_object_generation
        );
        assert!(std::sync::Arc::ptr_eq(
            &restored.display.visual_draw_identity_token,
            &original.display.visual_draw_identity_token
        ));
        assert_eq!(owner.objects.ordered_ids(), order);
        assert_eq!(peer.objects[&ObjectId(7)].work.producer_id, None);
        assert!(!std::sync::Arc::ptr_eq(
            &restored.display.visual_draw_identity_token,
            &peer.objects[&ObjectId(7)].display.visual_draw_identity_token
        ));
    }

    #[test]
    fn malformed_continuation_batch_never_partially_commits() {
        for defect in 0..4 {
            let mut owner = continuation_owner();
            let peer = continuation_owner();
            let order = owner.objects.ordered_ids().to_vec();
            let mut first = owner.objects[&ObjectId(7)].clone();
            first.work.producer_id = Some(ObjectId(81));
            let mut invalid = owner.objects[&ObjectId(8)].clone();
            let key = if defect == 0 {
                ObjectId(99)
            } else {
                ObjectId(8)
            };
            match defect {
                1 => invalid.id = ObjectId(99),
                2 => {
                    invalid.display.visual_object_generation =
                        invalid.display.visual_object_generation.wrapping_add(1)
                }
                3 => {
                    invalid.display.visual_draw_identity_token = peer.objects[&ObjectId(8)]
                        .display.visual_draw_identity_token
                        .clone()
                }
                _ => {}
            }
            assert!(matches!(
                commit_lifecycle_candidates(&mut owner, vec![(ObjectId(7), first), (key, invalid)]),
                Err(SaveLoadError::Corrupted(_))
            ));
            assert_eq!(owner.objects[&ObjectId(7)].work.producer_id, None);
            assert_eq!(owner.objects[&ObjectId(8)].work.producer_id, None);
            assert_eq!(owner.objects.ordered_ids(), order);
            assert!(!owner.objects.contains_key(&ObjectId(99)));
            assert_eq!(peer.objects[&ObjectId(8)].work.producer_id, None);
        }
    }
}
