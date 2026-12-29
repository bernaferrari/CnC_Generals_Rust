//! C++ GameLogic::destroyObject is a synchronous deletion request, not body death.
//! Physical storage remains visible until processDestroyList finishes the frame.
use super::*;

fn world_with_owner() -> (GameLogic, ObjectId) {
    let mut world = GameLogic::new();
    let mut template = ThingTemplate::new("DirectDestroyOwnerVehicle");
    template.add_kind_of(KindOf::Vehicle).set_health(100.0);
    world.definitions.templates.insert(template.name.clone(), template);
    let id = world
        .create_object("DirectDestroyOwnerVehicle", Team::USA, Vec3::ZERO)
        .unwrap();
    let owner = world.host_object_mut(id).unwrap();
    owner.active_body_ledger.health.current = 40.0;
    owner.active_body_ledger.previous_health = 50.0;
    world.feedback.health_events.clear_damage();
    world.feedback.health_events.clear_heal();
    (world, id)
}

#[test]
fn direct_destroy_preserves_body_and_does_not_enter_die() {
    use crate::presentation_frame::PresentationFrame;

    let (mut world, id) = world_with_owner();
    world.destroy_object(id).unwrap();
    let object = world.host_object(id).unwrap();
    assert!(object.status.destroyed);
    assert!(!object.is_alive());
    assert!(
        !object.status.on_die_started,
        "destroyObject never implicitly calls onDie"
    );
    assert_eq!(
        (object.active_body_ledger.health.current, object.active_body_ledger.previous_health),
        (40.0, 50.0)
    );
    assert!(world.feedback.health_events.snapshot_damage().is_empty());
    world.destroy_object(id).unwrap();
    assert_eq!(
        world
            .objects_to_destroy
            .iter()
            .filter(|e| e.id == id)
            .count(),
        1
    );
    world.complete_presentation_observations();
    let pending = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    let actor = pending.objects.iter().find(|row| row.id == id).unwrap();
    assert!(actor.destroyed);
    assert_eq!(actor.health_current, 40.0);
    assert_eq!(world.host_object(id).unwrap().active_body_ledger.previous_health, 50.0);
    assert!(world.has_pending_destroy_work());
    assert!(world.objects.ordered_ids().contains(&id));

    world.process_destroy_list();
    assert!(world.host_object(id).is_none());
    let retired = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    assert!(retired.objects.iter().all(|row| row.id != id));
    assert_eq!(actor.health_current, 40.0);
    world.process_destroy_list();
    assert!(world.host_object(id).is_none());
    assert!(world.feedback.health_events.snapshot_damage().is_empty());
}

#[test]
fn direct_destroy_clears_goal_and_path_before_physical_removal() {
    let (mut world, id) = world_with_owner();
    let object = world.host_object_mut(id).unwrap();
    object.set_locomotor_goal_position_on_path();
    object.movement.set_path_coords(vec![Vec3::new(10.0, 0.0, 0.0)]);
    world.destroy_object(id).unwrap();
    let object = world.host_object(id).unwrap();
    assert_eq!(object.motion.locomotor.locomotor_goal_type, LocoGoalType::None);
    assert!(object.movement.path.is_empty());
    assert_eq!(
        world.host_objects().registered_len(),
        1,
        "lookup lifetime ends at the physical drain"
    );
}

#[test]
fn direct_destroy_final_drain_does_not_invent_death_particles() {
    let (mut world, id) = world_with_owner();
    let before = world.weapons.combat_particles.system_count();
    world.destroy_object(id).unwrap();
    world.process_destroy_list();
    assert_eq!(
        world.weapons.combat_particles.system_count(),
        before,
        "direct cleanup has no death FX"
    );
}

#[test]
fn frenzy_deletion_update_preserves_marker_hp_and_emits_no_damage() {
    let mut world = GameLogic::new();
    let id = world
        .spawn_frenzy_invisible_marker(
            Team::China,
            Vec3::ZERO,
            crate::game_logic::host_frenzy::HostFrenzyLevel::One,
            None,
        )
        .unwrap();
    let hp = world.host_object(id).unwrap().active_body_ledger.health.current;
    assert!(hp > 0.0);
    world.feedback.health_events.clear_damage();
    let _ = world.update_frenzy_invisible_markers();
    assert!(!world.host_object(id).unwrap().status.destroyed);
    let _ = world.update_frenzy_invisible_markers();
    let object = world.host_object(id).unwrap();
    assert!(object.status.destroyed);
    assert_eq!(
        object.active_body_ledger.health.current, hp,
        "DeletionUpdate explicitly destroys, not kills"
    );
    assert!(!object.status.on_die_started);
    assert!(world.feedback.health_events.snapshot_damage().is_empty());
    world.process_destroy_list();
    assert!(world.host_object(id).is_none());
}

#[test]
fn direct_destroy_queue_and_reset_do_not_touch_same_id_in_another_world() {
    let (mut first, id) = world_with_owner();
    let (mut second, other) = world_with_owner();
    assert_eq!(id, other);
    second.host_object_mut(other).unwrap().active_body_ledger.health.current = 73.0;
    first.destroy_object(id).unwrap();
    first.reset();
    first.process_destroy_list();
    let object = second.host_object(other).unwrap();
    assert_eq!(object.active_body_ledger.health.current, 73.0);
    assert!(!object.status.destroyed && !object.status.on_die_started);
    second.destroy_object(other).unwrap();
    second.process_destroy_list();
    assert!(second.host_object(other).is_none());
}

#[test]
fn snapshot_round_trips_a_pending_physical_removal_and_drains_it_once() {
    let (mut world, id) = world_with_owner();
    let peer = world_with_owner().0;
    let second_id = world
        .create_object(
            "DirectDestroyOwnerVehicle",
            Team::USA,
            Vec3::new(8.0, 0.0, 0.0),
        )
        .unwrap();
    world.destroy_object(id).unwrap();
    world.destroy_object(second_id).unwrap();
    let source_order = world.objects.ordered_ids().to_vec();
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder
        .create_world_snapshot(&world)
        .expect("pending removals serialize after callbacks return");
    let encoded = generals_save::codec::encode(&snapshot).unwrap();
    let decoded = crate::save_load::snapshot::decode_bincode_world_snapshot(&encoded).unwrap();
    let mut receiving = GameLogic::new();
    receiving.definitions.templates.insert(
        "DirectDestroyOwnerVehicle".into(),
        world.definitions.templates["DirectDestroyOwnerVehicle"].clone(),
    );
    builder
        .restore_from_snapshot(&decoded, &mut receiving)
        .expect("pending removals should restore into an empty receiver");
    assert_eq!(receiving.objects.ordered_ids(), source_order);
    let queued = receiving.pending_object_removal_snapshot();
    assert_eq!(queued.len(), 2);
    assert_eq!(
        queued.iter().map(|record| record.id).collect::<Vec<_>>(),
        [id, second_id]
    );
    assert!(queued.iter().all(|record| !record.needs_death_effects()));
    for queued_id in [id, second_id] {
        let restored = receiving
            .host_object(queued_id)
            .expect("queued object remains installed");
        assert!(restored.status.destroyed);
        assert!(!restored.status.on_die_started);
        let source = world.host_object(queued_id).unwrap();
        assert!(source.active_body_ledger.health.current > 0.0);
        assert_eq!(restored.active_body_ledger.health.current, source.active_body_ledger.health.current);
    }

    receiving.process_destroy_list();
    assert!(receiving.host_object(id).is_none());
    assert!(receiving.host_object(second_id).is_none());
    assert!(receiving.pending_object_removal_snapshot().is_empty());
    let audio_events = receiving.queued_audio_events.len();
    receiving.process_destroy_list();
    assert!(receiving.pending_object_removal_snapshot().is_empty());
    assert_eq!(receiving.queued_audio_events.len(), audio_events);
    assert!(
        peer.host_object(id)
            .is_some_and(|object| { object.active_body_ledger.health.current == 40.0 && !object.status.destroyed })
    );
}

#[test]
fn victory_kill_commits_body_damage_before_owner_death() {
    let (mut world, id) = world_with_owner();
    world.add_player(Player::new(0, Team::USA, "Owner", true));
    let _ = world.kill_player_for_victory(0);
    let object = world.host_object(id).unwrap();
    assert_eq!(
        object.active_body_ledger.health.current, 0.0,
        "Team::killTeam uses Object::kill, not destroyObject"
    );
    assert_eq!(object.active_body_ledger.previous_health, 40.0);
    assert!(object.status.on_die_started);
    assert!(
        world
            .feedback.health_events
            .snapshot_damage()
            .iter()
            .any(|e| e.target == id)
    );
}

#[test]
fn victory_kill_respects_indestructible_body_instead_of_directly_deleting_it() {
    let (mut world, id) = world_with_owner();
    world.add_player(Player::new(0, Team::USA, "Owner", true));
    world.host_object_mut(id).unwrap().active_body_ledger.indestructible = true;
    let _ = world.kill_player_for_victory(0);
    let object = world.host_object(id).unwrap();
    assert_eq!(object.active_body_ledger.health.current, 40.0);
    assert!(!object.status.destroyed && !object.status.on_die_started);
    world.process_destroy_list();
    assert!(world.host_object(id).is_some());
}

#[test]
fn local_open_contain_direct_delete_cascades_in_list_order_before_removal() {
    let (mut world, child) = world_with_owner();
    let mut template = ThingTemplate::new("DirectDeleteTransport");
    template.add_kind_of(KindOf::Vehicle).set_health(100.0);
    template.transport.contain_module.kind = ContainModuleKind::Transport;
    template.transport.contain_module.slots = Some(3);
    world.definitions.templates.insert(template.name.clone(), template);
    let parent = world
        .create_object("DirectDeleteTransport", Team::USA, Vec3::ZERO)
        .unwrap();
    let second = world
        .create_object("DirectDestroyOwnerVehicle", Team::USA, Vec3::ZERO)
        .unwrap();
    for id in [second, child] {
        assert!(world.host_object_mut(parent).unwrap().add_occupant(id));
        world.set_fixture_object_contained_by(id, Some(parent));
    }
    world.destroy_object(parent).unwrap();
    assert_eq!(
        world
            .objects_to_destroy
            .iter()
            .map(|e| e.id)
            .collect::<Vec<_>>(),
        vec![parent, second, child]
    );
    assert!(
        world
            .host_object(parent)
            .unwrap()
            .contained_units()
            .is_empty()
    );
    for id in [second, child] {
        let object = world.host_object(id).unwrap();
        assert!(object.status.destroyed && !object.status.on_die_started);
        assert!(object.active_body_ledger.health.current > 0.0);
        assert_eq!(object.transit.contained_by, None);
    }
    world.process_destroy_list();
    assert!(world.host_objects().registered_is_empty());
}

#[test]
fn forced_penalty_kill_overrides_scalar_and_keeps_cpp_extra4_ordinal() {
    let (mut world, id) = world_with_owner();
    let object = world.host_object_mut(id).unwrap();
    object.active_body_ledger.health.current = 80.0;
    object.armament.bonuses.battle_plan_hold_the_line = true;
    let _ = world.apply_owned_kill(
        id,
        crate::game_logic::combat::DamageType::Penalty,
        crate::game_logic::host_usa_pilot::HostDeathType::Extra4,
    );
    let object = world.host_object(id).unwrap();
    assert_eq!((object.active_body_ledger.health.current, object.active_body_ledger.previous_health), (0.0, 80.0));
    assert!(object.status.on_die_started);
    assert_eq!(object.status.death_type.ordinal(), 15);
    assert_eq!(
        crate::game_logic::host_usa_pilot::HostDeathType::from_ordinal(15),
        object.status.death_type
    );
    assert_eq!(
        crate::game_logic::host_usa_pilot::HostDeathType::from_store(
            generals_sim::damage::DeathType::Extra4
        ),
        object.status.death_type
    );
    let events = world.feedback.health_events.snapshot_damage();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].amount, 80.0);
    assert_eq!(events[0].source, None);
}

#[test]
fn direct_tunnel_delete_remaps_then_directly_deletes_last_shared_pool() {
    let mut world = GameLogic::new();
    world.add_player(Player::new(2, Team::GLA, "Owner", true));
    let first = create_test_tunnel_network(&mut world, Vec3::ZERO);
    let second = create_test_tunnel_network(&mut world, Vec3::new(20.0, 0.0, 0.0));
    let key = world.host_object(first).unwrap().tunnel_system_key();
    world.economy.infrastructure.tunnel_network.on_tunnel_created(key, first);
    world.economy.infrastructure.tunnel_network.on_tunnel_created(key, second);
    ensure_test_infantry_template(&mut world);
    let child = world
        .create_object("TestInfantry", Team::GLA, Vec3::ZERO)
        .unwrap();
    assert!(world.economy.infrastructure.tunnel_network.record_enter(key, child, first));
    world.set_fixture_object_contained_by(child, Some(first));
    let hp = world.host_object(child).unwrap().active_body_ledger.health.current;
    // Retail OneShot SpawnBehavior admits defenders independently; RequiresSpawner
    // is false. Direct tunnel deletion must leave those unrelated units intact.
    let mut unrelated: Vec<_> = world
        .host_objects()
        .registered_keys()
        .copied()
        .filter(|id| ![first, second, child].contains(id))
        .collect();
    unrelated.sort_by_key(|id| id.0);
    world.destroy_object(first).unwrap();
    assert_eq!(world.host_object(child).unwrap().transit.contained_by, Some(second));
    assert!(!world.host_object(child).unwrap().status.destroyed);
    assert_eq!(world.economy.infrastructure.tunnel_network.contain_count(key), 1);
    world.destroy_object(second).unwrap();
    let object = world.host_object(child).unwrap();
    assert!(object.status.destroyed && !object.status.on_die_started);
    assert_eq!(object.active_body_ledger.health.current, hp);
    assert_eq!(object.transit.contained_by, None);
    assert_eq!(world.economy.infrastructure.tunnel_network.contain_count(key), 0);
    assert_eq!(
        world
            .objects_to_destroy
            .iter()
            .map(|e| e.id)
            .collect::<Vec<_>>(),
        vec![first, second, child]
    );
    world.process_destroy_list();
    for id in [first, second, child] {
        assert!(world.host_object(id).is_none());
    }
    let mut remaining: Vec<_> = world.host_objects().registered_keys().copied().collect();
    remaining.sort_by_key(|id| id.0);
    assert_eq!(remaining, unrelated);
}

#[test]
fn unregistered_tunnel_delete_does_not_consume_a_live_shared_pool() {
    let mut world = GameLogic::new();
    world.add_player(Player::new(2, Team::GLA, "Owner", true));
    let tunnel = create_test_tunnel_network(&mut world, Vec3::ZERO);
    let key = world.host_object(tunnel).unwrap().tunnel_system_key();
    ensure_test_infantry_template(&mut world);
    let child = world
        .create_object("TestInfantry", Team::GLA, Vec3::ZERO)
        .unwrap();
    assert!(world.economy.infrastructure.tunnel_network.record_enter(key, child, tunnel));
    world.economy.infrastructure.tunnel_network.network_mut(key).tunnel_ids.clear();
    let before = world.economy.infrastructure.tunnel_network.tunnels_destroyed;
    world.destroy_object(tunnel).unwrap();
    assert_eq!(world.economy.infrastructure.tunnel_network.tunnels_destroyed, before);
    assert!(world.economy.infrastructure.tunnel_network.is_in_network(key, child));
    assert!(!world.host_object(child).unwrap().status.destroyed);
}

#[test]
fn invalid_physics_motion_uses_receiving_direct_delete_without_body_death() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "invalid_physics_motion_uses_receiving_direct_delete_without_body_death",
        || {
            let (mut finite, finite_id) = world_with_owner();
            finite.host_object_mut(finite_id).unwrap().motion.physics_motion.allow_to_fall = true;
            finite
                .host_object_mut(finite_id)
                .unwrap()
                .movement
                .velocity
                .x = 1.0;
            let _ = finite.integrate_owned_physics_motion_with_effects(&mut Default::default());
            assert!(!finite.has_pending_object_removals());
            assert_eq!(finite.host_object(finite_id).unwrap().active_body_ledger.health.current, 40.0);
            assert!(!finite.host_object(finite_id).unwrap().status.destroyed);
            // NaN is the original PhysicsUpdate.cpp665 deletion branch.
            // Infinity preserves Main's existing broader safety rejection.
            for (velocity, ordinary_tick) in [
                (Vec3::new(f32::NAN, 0.0, 0.0), true),
                (Vec3::new(0.0, f32::NAN, 0.0), true),
                (Vec3::new(0.0, 0.0, f32::NAN), true),
                (Vec3::new(f32::INFINITY, 0.0, 0.0), false),
                (Vec3::new(f32::NEG_INFINITY, 0.0, 0.0), false),
            ] {
                let (mut world, id) = world_with_owner();
                let (peer, peer_id) = world_with_owner();
                assert_eq!(id, peer_id);
                let before_particles = world.weapons.combat_particles.system_count();
                let before_pose = world.host_object(id).unwrap().get_position();
                let object = world.host_object_mut(id).unwrap();
                object.motion.physics_motion.allow_to_fall = true;
                object.movement.velocity = velocity;
                object.active_body_ledger.indestructible = true;
                if ordinary_tick {
                    // Actual ordinary movement producer, including friction and
                    // acceleration, enters this same contact continuation.
                    let _ = world.integrate_owned_physics_motion_with_effects(&mut Default::default());
                } else {
                    // Feed infinity directly to the production contact driver:
                    // friction can turn infinity*0 into NaN before this branch.
                    assert_eq!(
                        world
                            .drive_owned_contact_with_effects(
                                id,
                                crate::game_logic::object::MotionContact::Start(0.0),
                                Object::step_motion_contact_with_effects,
                                &mut Default::default(),
                            )
                            .unwrap(),
                        Some(false)
                    );
                }
                let object = world
                    .host_object(id)
                    .expect("queued actor remains resident");
                assert_eq!(
                    (object.active_body_ledger.health.current, object.active_body_ledger.previous_health),
                    (40.0, 50.0)
                );
                assert!(object.status.destroyed);
                assert!(!object.status.on_die_started);
                assert!(!object.status.effectively_dead);
                assert_eq!(
                    object.get_position(),
                    before_pose,
                    "invalid pose is not published"
                );
                assert!(world.feedback.health_events.snapshot_damage().is_empty());
                assert!(world.feedback.health_events.snapshot_heal().is_empty());
                assert_eq!(world.weapons.combat_particles.system_count(), before_particles);
                let pending = world.pending_object_removal_snapshot();
                assert_eq!(pending.len(), 1);
                assert_eq!(pending[0].id, id);
                assert!(
                    !pending[0].needs_death_effects(),
                    "direct deletion carries no death effects"
                );
                let other = peer.host_object(peer_id).unwrap();
                assert_eq!((other.active_body_ledger.health.current, other.active_body_ledger.previous_health), (40.0, 50.0));
                assert!(!other.status.destroyed && !other.status.on_die_started);
                assert!(!peer.has_pending_object_removals());
                world.process_destroy_list();
                world.process_destroy_list();
                assert!(world.host_object(id).is_none());
                assert!(world.pending_object_removal_snapshot().is_empty());
                assert!(peer.host_object(peer_id).is_some());
            }
        },
    );
}

#[test]
fn invalid_physics_contact_runs_transport_delete_callbacks_before_physical_retirement() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "invalid_physics_contact_runs_transport_delete_callbacks_before_physical_retirement",
        || {
            let (mut world, first) = world_with_owner();
            let mut template = ThingTemplate::new("InvalidContactTransport");
            template.add_kind_of(KindOf::Vehicle).set_health(100.0);
            template.transport.contain_module.kind = ContainModuleKind::Transport;
            template.transport.contain_module.slots = Some(3);
            world.definitions.templates.insert(template.name.clone(), template);
            let parent = world
                .create_object("InvalidContactTransport", Team::USA, Vec3::ZERO)
                .unwrap();
            let second = world
                .create_object("DirectDestroyOwnerVehicle", Team::USA, Vec3::ZERO)
                .unwrap();
            for child in [second, first] {
                assert!(world.host_object_mut(parent).unwrap().add_occupant(child));
                world.set_fixture_object_contained_by(child, Some(parent));
            }
            let object = world.host_object_mut(parent).unwrap();
            object.motion.physics_motion.allow_to_fall = true;
            object.movement.velocity.x = f32::NAN;
            let _ = world.integrate_owned_physics_motion_with_effects(&mut Default::default());
            let pending = world.pending_object_removal_snapshot();
            assert_eq!(
                pending.iter().map(|entry| entry.id).collect::<Vec<_>>(),
                [parent, second, first]
            );
            assert!(pending.iter().all(|entry| !entry.needs_death_effects()));
            assert!(
                world
                    .host_object(parent)
                    .unwrap()
                    .contained_units()
                    .is_empty()
            );
            for child in [second, first] {
                let object = world.host_object(child).unwrap();
                assert!(object.status.destroyed && !object.status.on_die_started);
                assert!(object.active_body_ledger.health.current > 0.0);
                assert_eq!(object.transit.contained_by, None);
            }
            assert!(world.feedback.health_events.snapshot_damage().is_empty());
            world.process_destroy_list();
            assert!(world.host_objects().registered_is_empty());
            // A new admission after physical retirement is not owned by the
            // completed old contact operation or its direct-delete request.
            let replacement = world
                .create_object("InvalidContactTransport", Team::USA, Vec3::ZERO)
                .unwrap();
            world.process_destroy_list();
            assert!(world.host_object(replacement).is_some());
            assert!(!world.host_object(replacement).unwrap().status.destroyed);
        },
    );
}
