//! Actual receiving launch -> flight -> encoded save -> Body continuation.
//! This does not certify equal-priority C++ scheduling.
use super::tests::world;
use crate::game_logic::GameLogic;
use crate::game_logic::host_health_log::HostHealthEvent;
use crate::save_load::snapshot::{SnapshotBuilder, WorldSnapshot};
use glam::Vec3;

fn arena_bytes(world: &GameLogic) -> Vec<u8> {
    // State comparison only; never impose this sorting on gameplay visitation.
    let mut projectiles = world.weapons.combat_system.projectiles_snapshot();
    projectiles.sort_by_key(|projectile| projectile.id.0);
    generals_save::codec::encode(&projectiles).unwrap()
}

fn encoded_snapshot(world: &GameLogic) -> WorldSnapshot {
    let snapshot = SnapshotBuilder::new().create_world_snapshot(world).unwrap();
    let encoded = generals_save::codec::encode(&snapshot).unwrap();
    crate::save_load::snapshot::decode_bincode_world_snapshot(&encoded).unwrap()
}

fn launch(delay: u32) -> (GameLogic, super::super::ObjectId, super::super::ObjectId) {
    let (mut world, source, target) = world(delay);
    world.set_fixture_object_position(target, Vec3::new(150.0, 0.0, 0.0));
    assert!(world.fire_owned_passive_weapon(source, target, 0, Vec3::ZERO));
    assert_eq!(world.weapons.combat_system.projectile_count(), 1);
    world.timing.frame += 1;
    assert!(world.update_owned_projectile_impacts(1.0 / 30.0).unwrap().is_empty());
    assert_eq!(
        world.weapons.combat_system.projectile_count(),
        1,
        "save must interrupt real flight"
    );
    (world, source, target)
}

#[derive(Debug, PartialEq)]
struct FrameObservation {
    frame: u32,
    retired: Vec<super::super::ObjectId>,
    projectiles: Vec<u8>,
    health: u32,
    body: Vec<HostHealthEvent>,
}

fn continue_flight(world: &mut GameLogic, target: super::super::ObjectId) -> Vec<FrameObservation> {
    let mut observations = Vec::new();
    for _ in 0..40 {
        world.timing.frame += 1;
        let retired = world.update_owned_projectile_impacts(1.0 / 30.0).unwrap();
        observations.push(FrameObservation {
            frame: world.timing.frame,
            retired,
            projectiles: arena_bytes(world),
            health: world.host_object(target).unwrap().active_body_ledger.health.current.to_bits(),
            body: world.feedback.health_events.drain_ordered(),
        });
        if world.weapons.combat_system.projectile_count() == 0 {
            break;
        }
    }
    assert_eq!(
        world.weapons.combat_system.projectile_count(),
        0,
        "real missile must retire"
    );
    observations
}

#[test]
fn encoded_live_missile_restores_exact_flight_and_real_body_future() {
    let (mut original, source, target) = launch(0);
    let saved_arena = arena_bytes(&original);
    let saved = encoded_snapshot(&original);
    let (mut restored, _, _) = world(1000);
    SnapshotBuilder::new()
        .restore_from_snapshot(&saved, &mut restored)
        .unwrap();
    assert_eq!(
        arena_bytes(&restored),
        saved_arena,
        "receiver definition cannot rewrite launched state"
    );
    let (peer, _, peer_target) = world(2000);
    let peer_health = peer.host_object(peer_target).unwrap().active_body_ledger.health.current;
    let before = original.host_object(target).unwrap().active_body_ledger.health.current;
    let expected = continue_flight(&mut original, target);
    assert_eq!(continue_flight(&mut restored, target), expected);
    let damage: Vec<_> = expected
        .iter()
        .flat_map(|frame| &frame.body)
        .filter_map(|event| {
            if let HostHealthEvent::Damage(event) = event {
                Some(event)
            } else {
                None
            }
        })
        .collect();
    assert!(
        damage.iter().any(|event| event.target == target
            && event.source == Some(source)
            && event.amount > 0.0)
    );
    assert!(
        original.host_object(target).unwrap().active_body_ledger.health.current < before,
        "flight must reach actual Body damage"
    );
    assert_eq!(
        peer.host_object(peer_target).unwrap().active_body_ledger.health.current,
        peer_health
    );
}

#[test]
fn encoded_wrong_template_missile_is_rejected_without_touching_receiver_or_peer() {
    let (original, _, _) = launch(0);
    let id = original.weapons.combat_system.projectiles_snapshot()[0].id;
    let mut corrupted = encoded_snapshot(&original);
    assert_eq!(corrupted.objects[&id].template_name, "SameMissile");
    // ProfileTarget is another real authored receiving template, not a missing
    // template that would fail the generic Object factory preflight.
    corrupted.objects.get_mut(&id).unwrap().template_name = "ProfileTarget".into();
    let bytes = generals_save::codec::encode(&corrupted).unwrap();
    assert!(crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes).is_err());

    let (mut receiving, _, _) = launch(1000);
    let (peer, _, _) = launch(2000);
    assert_eq!(receiving.weapons.combat_system.projectiles_snapshot()[0].id, id);
    assert_eq!(peer.weapons.combat_system.projectiles_snapshot()[0].id, id);
    let receiver_before = (receiving.timing.frame, arena_bytes(&receiving),
        receiving.host_object(id).unwrap().get_position(),
        receiving.host_object(id).unwrap().identity.template_name.clone());
    let peer_before = (peer.timing.frame, arena_bytes(&peer),
        peer.host_object(id).unwrap().get_position(),
        peer.host_object(id).unwrap().identity.template_name.clone());
    assert!(SnapshotBuilder::new().restore_from_snapshot(&corrupted, &mut receiving).is_err());
    assert_eq!((receiving.timing.frame, arena_bytes(&receiving),
        receiving.host_object(id).unwrap().get_position(),
        receiving.host_object(id).unwrap().identity.template_name.clone()), receiver_before);
    assert_eq!((peer.timing.frame, arena_bytes(&peer),
        peer.host_object(id).unwrap().get_position(),
        peer.host_object(id).unwrap().identity.template_name.clone()), peer_before);
}

#[test]
fn corrupted_projectile_template_cannot_rebind_a_live_actor() {
    let (mut original, _, _) = launch(0);
    let id = original.weapons.combat_system.projectiles_snapshot()[0].id;
    let mut saved = encoded_snapshot(&original);
    let flights = &mut saved.combat_projectile.flights;
    let flight = flights.projectiles.iter_mut().find(|shot| shot.id == id).unwrap();
    assert_eq!(flight.projectile_object_name, "SameMissile");
    flight.projectile_object_name = "OtherMissil".into();
    let bytes = generals_save::codec::encode(&saved).unwrap();
    assert!(crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes).is_err());
    let (mut receiving, _, _) = launch(1000);
    let before = arena_bytes(&receiving);
    assert!(SnapshotBuilder::new().restore_from_snapshot(&saved, &mut receiving).is_err());
    assert_eq!(arena_bytes(&receiving), before);

    original.weapons.combat_system.projectile_mut(id).unwrap().projectile_object_name = "OtherMissil".into();
    assert!(SnapshotBuilder::new().create_world_snapshot(&original).is_err());
}

#[test]
fn restored_live_flight_survives_missing_launcher_and_keeps_allocation_cursor() {
    let (mut original, source, target) = launch(0);
    original.destroy_object(source).unwrap();
    original.process_destroy_list();
    assert!(original.host_object(source).is_none());
    assert_eq!(
        original.weapons.combat_system.projectile_count(),
        1,
        "launcher retirement must not retire its live missile"
    );
    let saved = encoded_snapshot(&original);
    let (mut restored, _, _) = world(1000);
    SnapshotBuilder::new()
        .restore_from_snapshot(&saved, &mut restored)
        .unwrap();
    assert!(restored.host_object(source).is_none());
    assert_eq!(arena_bytes(&restored), arena_bytes(&original));
    assert_eq!(
        continue_flight(&mut restored, target),
        continue_flight(&mut original, target)
    );
    let mut fresh_ids = Vec::new();
    for receiver in [&mut original, &mut restored] {
        let fresh = receiver
            .create_object_for_player("ProfileSource", 0, Vec3::ZERO)
            .unwrap();
        fresh_ids.push(fresh);
        assert!(receiver.fire_owned_passive_weapon(fresh, target, 0, Vec3::ZERO));
    }
    let a = original.weapons.combat_system.projectiles_snapshot()[0].id;
    let b = restored.weapons.combat_system.projectiles_snapshot()[0].id;
    assert_eq!(a, b);
    // Missiles are real Objects: the launch id follows the next Object id
    // right after the freshly created launcher, so load neither replayed the
    // launch nor reset the allocation cursor.
    assert_eq!(fresh_ids[0], fresh_ids[1]);
    assert_eq!(
        a.0,
        fresh_ids[0].0 + 1,
        "load must not replay launch or reset the allocation cursor"
    );
}

#[test]
fn projectile_effect_names_cannot_spoof_legacy_tail_tags() {
    let (mut original, _, _) = launch(0);
    let id = original.weapons.combat_system.projectiles_snapshot()[0].id;
    let projectile = original.weapons.combat_system.projectile_mut(id).unwrap();
    projectile.detonation_fx_name = "PJST_SPCD_APRO_CPAD".into();
    let saved = encoded_snapshot(&original);
    let (mut restored, _, _) = world(1000);
    SnapshotBuilder::new()
        .restore_from_snapshot(&saved, &mut restored)
        .unwrap();
    assert_eq!(arena_bytes(&restored), arena_bytes(&original));
}

#[test]
fn encoded_empty_arena_keeps_the_next_launch_identity() {
    let (mut original, source, target) = launch(0);
    continue_flight(&mut original, target);
    let saved = encoded_snapshot(&original);
    let (mut restored, _, _) = world(1000);
    SnapshotBuilder::new()
        .restore_from_snapshot(&saved, &mut restored)
        .unwrap();
    assert_eq!(restored.weapons.combat_system.projectile_count(), 0);
    // Missiles are real Objects: the next launch identity is the world's
    // Object id cursor, which the save keeps (the retired missile's id is
    // never reused) and which the unsaved original advances identically.
    assert!(restored.fire_owned_passive_weapon(source, target, 0, Vec3::ZERO));
    assert!(original.fire_owned_passive_weapon(source, target, 0, Vec3::ZERO));
    let next = restored.weapons.combat_system.projectiles_snapshot()[0].id;
    assert_eq!(next, original.weapons.combat_system.projectiles_snapshot()[0].id);
    assert!(
        next.0 > target.0 && restored.host_object(next).is_some(),
        "the restored cursor continues past every earlier Object id"
    );
}

#[test]
fn encoded_missing_target_keeps_actual_missile_retirement_without_body_damage() {
    let (mut original, source, target) = launch(0);
    original.destroy_object(target).unwrap();
    original.process_destroy_list();
    assert!(original.host_object(target).is_none());
    assert_eq!(
        original.weapons.combat_system.projectile_count(),
        1,
        "target retirement leaves the missile to resolve its missing reference"
    );
    let saved = encoded_snapshot(&original);
    let (mut restored, _, _) = world(1000);
    SnapshotBuilder::new()
        .restore_from_snapshot(&saved, &mut restored)
        .unwrap();
    assert!(restored.host_object(target).is_none());
    assert_eq!(arena_bytes(&restored), arena_bytes(&original));
    let original_health = original.host_object(source).unwrap().active_body_ledger.health.current;
    for _ in 0..100 {
        original.timing.frame += 1;
        restored.timing.frame += 1;
        assert_eq!(
            restored.update_owned_projectile_impacts(1.0 / 30.0).unwrap(),
            original.update_owned_projectile_impacts(1.0 / 30.0).unwrap()
        );
        assert_eq!(arena_bytes(&restored), arena_bytes(&original));
        assert!(original.feedback.health_events.drain_ordered().is_empty());
        assert!(restored.feedback.health_events.drain_ordered().is_empty());
        if original.weapons.combat_system.projectile_count() == 0 {
            break;
        }
    }
    assert_eq!(original.weapons.combat_system.projectile_count(), 0);
    assert_eq!(
        original.host_object(source).unwrap().active_body_ledger.health.current,
        original_health
    );
    assert_eq!(
        restored.host_object(source).unwrap().active_body_ledger.health.current,
        original_health
    );
}

#[test]
fn corrupt_present_projectile_frame_rejects_before_receiver_mutation() {
    let (original, _, _) = launch(0);
    let mut saved = encoded_snapshot(&original);
    let shots = &mut saved.combat_projectile.flights.projectiles;
    shots.push(shots[0].clone());
    let (mut receiver, _, target) = launch(1000);
    let before = arena_bytes(&receiver);
    let frame = receiver.timing.frame;
    let health = receiver.host_object(target).unwrap().active_body_ledger.health.current;
    let objects = receiver.objects.registered_len();
    assert!(
        SnapshotBuilder::new()
            .restore_from_snapshot(&saved, &mut receiver)
            .is_err()
    );
    assert_eq!(arena_bytes(&receiver), before);
    assert_eq!(receiver.timing.frame, frame);
    assert_eq!(receiver.objects.registered_len(), objects);
    assert_eq!(receiver.host_object(target).unwrap().active_body_ledger.health.current, health);
}
