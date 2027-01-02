use super::*;
use crate::game_logic::Team;
use game_client::effects::particle_system::{Particle, ParticleInfo};
use game_client::effects::{ParticleSystemManager, ParticleSystemTemplate};
use game_client::system::SubsystemInterface;
use std::sync::Arc;

fn entry(id: u32, template: &str) -> CombatParticleSystemEntry {
    CombatParticleSystemEntry {
        id,
        kind: CombatParticleKind::DeathExplosion,
        template_name: template.into(),
        position: Vec3::new(2.0, 3.0, 4.0),
        source_object: None,
        target_object: None,
        spawned_frame: 0,
        active: true,
        client_system_id: None,
        fx_list_name: String::new(),
        ocl_list_name: String::new(),
        attach_offset: Vec3::ZERO,
        attachment: None,
    }
}
fn make_registry(entries: Vec<CombatParticleSystemEntry>) -> CombatParticleHost {
    let mut registry = CombatParticleHost::new();
    registry.restore_from_snapshot(1, entries).unwrap();
    registry
}
fn manager(name: &str) -> ParticleSystemManager {
    let mut manager = ParticleSystemManager::new();
    let mut template = ParticleSystemTemplate::new(name.into());
    template.info_mut().system_lifetime = 10;
    manager.register_template(Arc::new(template));
    manager
}

/// C++ FXList ParticleSystemFXNugget::doFXPos (FXList.cpp:580-584) creates the
/// client system at the authored source point, or nothing when the template
/// is missing. A system is never backfilled later from logic rows.
fn source(
    registry: &mut CombatParticleHost,
    template: &str,
    particles: &mut ParticleSystemManager,
) -> u32 {
    registry.spawn_named(
        CombatParticleKind::DeathExplosion,
        template,
        Vec3::new(2.0, 3.0, 4.0),
        0,
        None,
        None,
        particles,
    )
}
fn client_id(registry: &CombatParticleHost, id: u32) -> u32 {
    registry
        .get(id)
        .unwrap()
        .client_system_id
        .expect("source point created the client system")
}

#[test]
fn sweep_without_a_manager_respects_existing_receipts_but_not_saved_ids() {
    let mut manager = manager("OwnedSweep");
    let mut live = CombatParticleHost::new();
    let host = source(&mut live, "OwnedSweep", &mut manager);
    let id = client_id(&live, host);
    let mut copy = live.clone();
    copy.sweep_expired_systems(2);
    live.sweep_expired_systems(2);
    assert!(!copy.get(host).unwrap().active);
    assert!(live.get(host).unwrap().active);
    assert!(!live.try_deactivate(host, &mut ()));
    assert!(live.get(host).unwrap().active);
    assert!(!manager.find_particle_system(id).unwrap().is_destroyed());
    assert!(live.try_deactivate(host, &mut manager));
    assert!(manager.find_particle_system(id).unwrap().is_destroyed());
}

#[test]
fn emp_spark_delay_cannot_follow_a_reused_id_into_a_peer_manager() {
    // EMPUpdate.cpp:288–312 sets lifetime and delay on the very system just
    // created. Simulate a receiver switching managers between those operations.
    struct Alternating {
        creation: ParticleSystemManager,
        peer: ParticleSystemManager,
        next_is_peer: bool,
    }
    impl ParticleBindingAccess for Alternating {
        fn particle_systems_mut(&mut self) -> Option<&mut ParticleSystemManager> {
            let peer = self.next_is_peer;
            self.next_is_peer = !peer;
            Some(if peer { &mut self.peer } else { &mut self.creation })
        }
    }

    let mut world = crate::game_logic::GameLogic::new();
    let mut template = crate::game_logic::ThingTemplate::new("EmpSparkVictim");
    template.set_health(200.);
    world.definitions.templates.insert("EmpSparkVictim".into(), template);
    let victim = world.create_object("EmpSparkVictim", Team::China, Vec3::ZERO).unwrap();
    let name = crate::game_logic::host_emp_pulse::EMP_SPHEROID_DISABLE_FX;
    let mut owner = Alternating {
        creation: manager(name),
        peer: manager(name),
        next_is_peer: false,
    };
    let collision = owner.peer.create_particle_system_at(name, Vec3::ZERO).unwrap();
    owner.peer.find_particle_system_mut(collision).unwrap().set_initial_delay(123);
    world.spawn_emp_sparks_on_victim(victim, 150, &mut owner);
    assert!(owner.creation.active_system_count() >= 15);
    assert!(owner.creation.find_particle_system(collision).is_some());
    assert_eq!(owner.peer.active_system_count(), 1);
    assert_eq!(owner.peer.find_particle_system(collision).unwrap().initial_delay_left(), 123);
}

#[test]
fn emp_delay_requires_the_original_receipt_even_after_clone_and_reset() {
    let name = "EmpReceipt";
    let mut particles = manager(name);
    let mut host = CombatParticleHost::new();
    let id = source(&mut host, name, &mut particles);
    let client = client_id(&host, id);
    host.set_emp_spark_delay(id, 63, &mut particles);
    let delay = |manager: &ParticleSystemManager| {
        manager.find_particle_system(client).unwrap().initial_delay_left()
    };
    assert_eq!(delay(&particles), 63);
    host.clone().set_emp_spark_delay(id, 12, &mut particles);
    assert_eq!(delay(&particles), 63, "a saved numeric ID is not a receipt");
    particles.reset().unwrap();
    assert_eq!(particles.create_particle_system_at(name, Vec3::ZERO).unwrap(), client);
    particles.find_particle_system_mut(client).unwrap().set_initial_delay(44);
    host.set_emp_spark_delay(id, 99, &mut particles);
    assert_eq!(delay(&particles), 44, "reset issued a new manager namespace");
}

#[test]
fn projectile_position_updates_only_the_receiving_generation() {
    let name = "ExhaustPosition";
    let mut first = manager(name);
    let mut peer = manager(name);
    let mut host = CombatParticleHost::new();
    let projectile = ObjectId(8);
    let shooter = ObjectId(5);
    let id = host
        .spawn_projectile_exhaust(Vec3::ZERO, 1, shooter, Some(projectile), name, &mut first)
        .unwrap();
    let client = client_id(&host, id);
    let peer_id = peer.create_particle_system_at(name, Vec3::ZERO).unwrap();
    assert_eq!(client, peer_id);
    let moved = Vec3::new(11., 22., 33.);
    let updates = [(projectile, shooter, moved, name.to_owned())];
    host.sync_projectile_exhausts(2, &updates, &mut peer);
    assert_eq!(host.get(id).unwrap().position, moved);
    assert_eq!(peer.find_particle_system(peer_id).unwrap().position(), Vec3::ZERO);
    assert_eq!(first.find_particle_system(client).unwrap().position(), Vec3::ZERO);
    host.sync_projectile_exhausts(3, &updates, &mut first);
    assert_eq!(
        first.find_particle_system(client).unwrap().position(),
        Vec3::new(11., 33., 22.)
    );
    first.reset().unwrap();
    let reused = first.create_particle_system_at(name, Vec3::ZERO).unwrap();
    assert_eq!(client, reused);
    host.sync_projectile_exhausts(4, &updates, &mut first);
    assert_eq!(first.find_particle_system(reused).unwrap().position(), Vec3::ZERO);
}

#[test]
fn source_point_systems_keep_distinct_ids_across_observation_frames() {
    let mut particles = manager("ReceivingSource");
    let mut registry = CombatParticleHost::new();
    let hosts = [
        source(&mut registry, "ReceivingSource", &mut particles),
        source(&mut registry, "ReceivingSource", &mut particles),
    ];
    let ids = hosts.map(|host| client_id(&registry, host));
    assert_ne!(
        ids[0], ids[1],
        "same name and position are two distinct canonical systems"
    );
    for _ in 0..3 {
        let frame_rows: Vec<_> = registry
            .active_systems()
            .map(crate::presentation_frame::PresentationParticleSystem::from_combat_entry)
            .collect();
        assert_eq!(frame_rows.len(), 2);
        assert_eq!(particles.active_system_count(), 2);
        assert_eq!(client_id(&registry, hosts[0]), ids[0]);
        assert_eq!(client_id(&registry, hosts[1]), ids[1]);
    }
}

#[test]
fn receiving_particle_actual_frames_are_observations_after_canonical_admission() {
    let mut world = crate::game_logic::GameLogic::new();
    let mut particles = manager("FrameOwnedParticle");
    let host = source(world.combat_particles_mut(), "FrameOwnedParticle", &mut particles);
    let client = world.combat_particles().get(host).unwrap().client_system_id;
    assert!(client.is_some());
    let first = crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    let second = crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    assert_eq!(first.effects.particle_systems[0].client_system_id, client);
    assert_eq!(second.effects.particle_systems[0].client_system_id, client);
    assert_eq!(
        particles.active_system_count(),
        1,
        "observation frames never emit systems"
    );
    world
        .combat_particles_mut()
        .clear_with_client_manager(&mut particles);
    let host = source(world.combat_particles_mut(), "FrameOwnedParticle", &mut particles);
    let new_id = world.combat_particles().get(host).unwrap().client_system_id;
    assert_ne!(new_id, client);
    // Reading the earlier same-host-ID snapshot cannot admit its old binding.
    assert_eq!(first.effects.particle_systems[0].client_system_id, client);
    assert_eq!(
        world.combat_particles().get(host).unwrap().client_system_id,
        new_id
    );
}

#[test]
fn attached_source_point_without_template_creates_nothing_and_never_retries() {
    let mut particles = ParticleSystemManager::new();
    let mut registry = CombatParticleHost::new();
    let attach = |registry: &mut CombatParticleHost, particles: &mut ParticleSystemManager| {
        registry
            .attach_named_to_object_local(
                ObjectId(77),
                Vec3::ZERO,
                0.0,
                Vec3::new(1.0, 2.0, 3.0),
                0,
                "DelayedAttached",
                CombatParticleKind::ParticleSysBone,
                Some(3),
                particles,
            )
            .expect("attached host entry")
    };
    let missing = attach(&mut registry, &mut particles);
    assert!(registry.get(missing).unwrap().client_system_id.is_none());
    let mut template = ParticleSystemTemplate::new("DelayedAttached".into());
    template.info_mut().system_lifetime = 10;
    particles.register_template(Arc::new(template));
    assert!(
        registry.get(missing).unwrap().client_system_id.is_none(),
        "a later template never retroactively creates the missed system"
    );
    assert_eq!(particles.active_system_count(), 0);
    let host = attach(&mut registry, &mut particles);
    let id = client_id(&registry, host);
    let actual = particles.find_particle_system(id).unwrap();
    assert_eq!(actual.attached_object(), Some(77));
    assert_eq!(actual.position(), Vec3::new(1.0, 3.0, 2.0));
    assert_eq!(particles.active_system_count(), 1);
    assert!(!particles.find_particle_system(id).unwrap().should_remove());
    for frame in 1..=3 {
        particles.integrate_particle_system(id, frame).unwrap();
    }
    assert!(
        particles.find_particle_system(id).unwrap().should_remove(),
        "receiving actual system retains the explicit three-frame override"
    );
}

#[test]
fn receiving_particle_bindings_reject_peer_reset_clone_and_historical_ownership() {
    let mut first = manager("OwnedNamespace");
    let mut peer = manager("OwnedNamespace");
    let mut registry = CombatParticleHost::new();
    let host = source(&mut registry, "OwnedNamespace", &mut first);
    let first_id = client_id(&registry, host);
    let peer_id = peer
        .create_particle_system_at("OwnedNamespace", Vec3::ZERO)
        .unwrap();
    assert_eq!(first_id, peer_id);
    let mut query = registry.clone();
    query.clear_with_client_manager(&mut first);
    assert!(!first.find_particle_system(first_id).unwrap().is_destroyed());
    let saved = registry.systems_snapshot();
    let mut restored = make_registry(saved);
    restored.deactivate_with_client_manager(host, &mut peer);
    assert!(
        !peer.find_particle_system(peer_id).unwrap().is_destroyed(),
        "historical numeric ID cannot claim an unrelated receiving system"
    );
    registry.deactivate_with_client_manager(host, &mut peer);
    assert!(!peer.find_particle_system(peer_id).unwrap().is_destroyed());
    assert!(!first.find_particle_system(first_id).unwrap().is_destroyed());
    assert!(registry.get(host).unwrap().active);
    assert_eq!(registry.get(host).unwrap().client_system_id, Some(first_id));
    let second = source(&mut registry, "OwnedNamespace", &mut peer);
    assert!(
        registry.get(second).unwrap().client_system_id.is_none(),
        "a wrong peer cannot split source rows into another live manager"
    );
    assert_eq!(peer.active_system_count(), 1, "only the peer's own system exists");
    registry.clear_with_client_manager(&mut peer);
    assert!(
        registry.get(host).unwrap().active,
        "clear preflight rejects the wrong live owner without partial mutation"
    );
    registry.clear_with_client_manager(&mut first);
    assert_eq!(registry.system_count(), 0);
    assert!(
        first.find_particle_system(first_id).unwrap().is_destroyed(),
        "correct owner still has the retained receipt and retires it"
    );
    assert!(!peer.find_particle_system(peer_id).unwrap().is_destroyed());

    first.reset().unwrap();
    let mut live = CombatParticleHost::new();
    let live_host = source(&mut live, "OwnedNamespace", &mut first);
    let old_owner = first.runtime_owner();
    first.reset().unwrap();
    assert_ne!(old_owner, first.runtime_owner());
    assert!(
        !old_owner.is_live(),
        "receipts cannot keep a reset namespace alive"
    );
    let reused = first
        .create_particle_system_at("OwnedNamespace", Vec3::ZERO)
        .unwrap();
    live.deactivate_with_client_manager(live_host, &mut first);
    assert!(!first.find_particle_system(reused).unwrap().is_destroyed());
}

#[test]
fn last_current_receipt_releases_namespace_even_with_historical_rows() {
    let name = "CurrentReceipt";
    let mut receiving = manager(name);
    let mut peer = manager(name);
    let mut registry = CombatParticleHost::new();
    let historical = source(&mut registry, name, &mut receiving);
    let historical_client = client_id(&registry, historical);
    receiving.reset().unwrap();

    let first = source(&mut registry, name, &mut receiving);
    let second = source(&mut registry, name, &mut receiving);
    let first_client = client_id(&registry, first);
    assert_eq!(first_client, historical_client);
    registry.deactivate(first, &mut receiving);
    assert!(!registry.can_clear_with_client_manager(&peer));
    let blocked = source(&mut registry, name, &mut peer);
    assert_eq!(registry.get(blocked).unwrap().client_system_id, None);
    assert_eq!(peer.system_count(), 0);

    registry.deactivate(second, &mut receiving);
    assert!(registry.can_clear(), "only an expired receipt remains");
    let admitted = source(&mut registry, name, &mut peer);
    let admitted_client = client_id(&registry, admitted);
    assert_eq!(admitted_client, historical_client);
    assert!(!registry.can_clear_with_client_manager(&receiving));
    registry.deactivate(historical, &mut peer);
    assert!(
        !peer.find_particle_system(admitted_client).unwrap().is_destroyed(),
        "retiring an expired receipt must leave its reused client ID alone"
    );
}

#[test]
fn receiving_particle_manager_reset_stale_receipt_never_claims_reused_id() {
    let mut particles = manager("ResetActual");
    let mut registry = CombatParticleHost::new();
    let host = source(&mut registry, "ResetActual", &mut particles);
    let old_id = client_id(&registry, host);
    particles.reset().unwrap();
    let occupant = particles
        .create_particle_system_at("ResetActual", Vec3::ZERO)
        .unwrap();
    assert_eq!(occupant, old_id);
    let next = source(&mut registry, "ResetActual", &mut particles);
    let admitted = client_id(&registry, next);
    assert_ne!(admitted, occupant);
    registry.clear_with_client_manager(&mut particles);
    assert!(
        !particles
            .find_particle_system(occupant)
            .unwrap()
            .is_destroyed()
    );
    assert!(
        particles
            .find_particle_system(admitted)
            .unwrap()
            .is_destroyed()
    );
}

#[test]
fn receiving_particle_retirement_keeps_existing_particles_until_normal_fade() {
    let mut particles = manager("RetiringActual");
    let mut registry = CombatParticleHost::new();
    let host = source(&mut registry, "RetiringActual", &mut particles);
    let id = client_id(&registry, host);
    let mut info = ParticleInfo::default();
    info.lifetime = 3;
    particles
        .admit_particle(id, Particle::new(&info, 0, 0))
        .unwrap();
    registry.deactivate_with_client_manager(host, &mut particles);
    let actual = particles.find_particle_system(id).unwrap();
    assert!(actual.is_destroyed());
    assert_eq!(actual.particle_count(), 1);
    for frame in 1..=4 {
        particles.update(0, frame);
    }
    assert!(particles.find_particle_system(id).is_none());
    assert!(registry.get(host).unwrap().client_system_id.is_none());
}

#[test]
fn receiving_particle_fx_notification_does_not_fabricate_a_system() {
    let particles = manager("OnlyFxListNotification");
    let mut registry = CombatParticleHost::new();
    let id = registry.spawn_fx_list_marker(
        CombatParticleKind::WeaponMuzzleFlash,
        "OnlyFxListNotification",
        Vec3::ZERO,
        0,
        None,
        None,
    );
    assert!(registry.get(id).unwrap().client_system_id.is_none());
    assert_eq!(particles.active_system_count(), 0);
}

#[test]
fn receiving_particle_retirement_cascades_to_the_actual_slave() {
    let mut particles = manager("ReceivingSlave");
    let mut master_template = ParticleSystemTemplate::new("ReceivingMaster".into());
    master_template.info_mut().slave_system_name = "ReceivingSlave".into();
    particles.register_template(Arc::new(master_template));
    let mut registry = CombatParticleHost::new();
    let host = source(&mut registry, "ReceivingMaster", &mut particles);
    let master_id = client_id(&registry, host);
    // Exercise retirement of a real linked pair. Automatic authored slave
    // construction is an independent factory gap, not assumed by this test.
    let slave_id = particles
        .create_particle_system_at("ReceivingSlave", Vec3::ZERO)
        .unwrap();
    particles
        .find_particle_system_mut(master_id)
        .unwrap()
        .set_slave(Some(slave_id));
    particles
        .find_particle_system_mut(slave_id)
        .unwrap()
        .set_master(Some(master_id));
    assert_ne!(master_id, slave_id);
    registry.deactivate_with_client_manager(host, &mut particles);
    assert!(
        particles
            .find_particle_system(master_id)
            .unwrap()
            .is_destroyed()
    );
    assert!(
        particles
            .find_particle_system(slave_id)
            .unwrap()
            .is_destroyed()
    );
}

#[test]
fn receiving_particle_wrong_owner_restore_rejects_before_mutating_registry() {
    let mut particles = manager("RestoreOwner");
    let mut registry = CombatParticleHost::new();
    let host = source(&mut registry, "RestoreOwner", &mut particles);
    let actual_id = client_id(&registry, host);
    let before = registry.systems_snapshot();
    let next = registry.next_id();
    assert!(
        registry
            .restore_from_snapshot(100, [entry(99, "Replacement")])
            .is_err()
    );
    assert_eq!(registry.systems_snapshot(), before);
    assert_eq!(registry.next_id(), next);
    assert_eq!(registry.receipts.host_id(&particles.runtime_owner(), actual_id), Some(host));
    assert!(
        !particles
            .find_particle_system(actual_id)
            .unwrap()
            .is_destroyed()
    );
    registry.clear_with_client_manager(&mut particles);
    assert!(
        particles
            .find_particle_system(actual_id)
            .unwrap()
            .is_destroyed()
    );
    registry
        .restore_from_snapshot(100, [entry(99, "Replacement")])
        .unwrap();
    assert!(registry.get(host).is_none());
    assert!(registry.get(99).is_some());
    assert_eq!(registry.next_id(), 100);
}

#[test]
fn receiving_particle_wrong_owner_world_reset_rejects_before_world_mutation() {
    let mut particles = manager("ResetGuardOwner");
    let mut world = crate::game_logic::GameLogic::new();
    world.add_object(crate::game_logic::Object::new(
        crate::game_logic::ThingTemplate::new("ResetGuardObject"),
        ObjectId(77),
        Team::USA,
    ));
    world.timing.frame = 123;
    source(world.combat_particles_mut(), "ResetGuardOwner", &mut particles);
    let before = world.combat_particles().systems_snapshot();
    let actual_id = before[0].client_system_id.unwrap();
    let empty = crate::game_logic::GameLogic::new();
    let builder = crate::save_load::SnapshotBuilder::new();
    let replacement = builder.create_world_snapshot(&empty).unwrap();
    assert!(
        builder
            .restore_from_snapshot(&replacement, &mut world)
            .is_err()
    );
    assert_eq!(world.timing.frame, 123);
    assert!(world.host_object(ObjectId(77)).is_some());
    assert_eq!(world.combat_particles().systems_snapshot(), before);
    let reset = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| world.reset()));
    assert!(
        reset.is_err(),
        "void compatibility reset explicitly rejects a different live owner"
    );
    assert_eq!(world.timing.frame, 123);
    assert!(world.host_object(ObjectId(77)).is_some());
    assert_eq!(world.combat_particles().systems_snapshot(), before);
    assert!(
        !particles
            .find_particle_system(actual_id)
            .unwrap()
            .is_destroyed()
    );
    world
        .combat_particles_mut()
        .clear_with_client_manager(&mut particles);
    assert!(
        particles
            .find_particle_system(actual_id)
            .unwrap()
            .is_destroyed()
    );
    world.reset();
    assert_eq!(world.timing.frame, 0);
    assert!(world.host_object(ObjectId(77)).is_none());
}

#[test]
fn receiving_particle_loaded_receipt_rejects_peer_without_mutating_host_bindings() {
    let mut first = manager("AdoptLoaded");
    let mut peer = manager("AdoptLoaded");
    let id = first
        .create_particle_system_at("AdoptLoaded", Vec3::ZERO)
        .unwrap();
    peer.create_particle_system_at("AdoptLoaded", Vec3::ZERO)
        .unwrap();
    let archive = first.capture_archive();
    let receipt = first.restore_archive(&archive).unwrap();
    let mut saved = entry(1, "AdoptLoaded");
    saved.client_system_id = Some(id);
    let mut registry = make_registry(vec![saved]);
    let before = registry.systems_snapshot();
    assert!(
        registry
            .adopt_loaded_client_systems(&peer, &receipt)
            .is_err()
    );
    assert_eq!(registry.systems_snapshot(), before);
    assert!(registry.can_clear());
    assert!(!registry.receipts.sink(&mut ()).has_receipt(1));
    assert_eq!(
        registry
            .adopt_loaded_client_systems(&first, &receipt)
            .unwrap(),
        1
    );
    registry.clear_with_client_manager(&mut first);
    assert!(first.find_particle_system(id).unwrap().is_destroyed());
    assert!(!peer.find_particle_system(id).unwrap().is_destroyed());
}

#[test]
fn paired_particle_sav_companion_adopts_actual_loaded_ids_without_replaying_omissions() {
    use crate::save_load::SaveFileManager;
    use crate::save_load::snapshot::ClientDrawableWorldSnapshot;
    use game_client::core::game_client::GameClient;
    use game_client::effects::particle_manager::{GameClientRandomVariable, ParticlePriorityType};
    let directory = tempfile::tempdir().unwrap();
    let mut saves = SaveFileManager::with_save_directory(directory.path());
    saves.init().unwrap();
    let mut world = crate::game_logic::GameLogic::new();
    let mut client = GameClient::new().expect("CPU-only GameClient");
    let manager = client.particle_systems_mut();
    let mut template = ParticleSystemTemplate::new("PairedArchiveParticle".into());
    let info = template.info_mut();
    info.system_lifetime = 1000;
    info.priority = ParticlePriorityType::AlwaysRender;
    info.start_size = GameClientRandomVariable::new(3.0, 3.0);
    info.start_size_rate = GameClientRandomVariable::new(2.0, 2.0);
    info.size_rate = GameClientRandomVariable::new(0.0, 0.0);
    info.burst_count = GameClientRandomVariable::new(1.0, 1.0);
    info.burst_delay = GameClientRandomVariable::new(0.0, 0.0);
    info.initial_delay = GameClientRandomVariable::new(0.0, 0.0);
    info.lifetime = GameClientRandomVariable::new(100.0, 100.0);
    for key in &mut info.alpha_keys[..2] {
        key.min_value = 1.0;
        key.max_value = 1.0;
    }
    info.alpha_keys[1].frame = 100;
    let template = Arc::new(template);
    manager.register_template(template.clone());
    for _ in 0..3 {
        source(world.combat_particles_mut(), "PairedArchiveParticle", &mut *manager);
    }
    let saved_ids: Vec<_> = (1..=3)
        .map(|id| {
            world
                .combat_particles()
                .get(id)
                .unwrap()
                .client_system_id
                .unwrap()
        })
        .collect();
    manager.update(0, 1);
    let particle = &manager.find_particle_system(saved_ids[0]).unwrap().particles()[0];
    assert_eq!((particle.size, particle.personality), (3.0, 0));
    assert_eq!(particle.create_timestamp, 1);
    manager.destroy_particle_system(saved_ids[1]);
    manager
        .find_particle_system_mut(saved_ids[2])
        .unwrap()
        .set_saveable(false);

    let save_info = crate::save_load::SaveGameInfo {
        pristine_map_name: None,
        filename: "quicksave".into(),
        display_name: "Quick Save".into(),
        description: "Quick save".into(),
        map_name: "Unknown".into(),
        campaign_side: None,
        mission_number: None,
        save_date: std::time::SystemTime::now(),
        game_version: env!("CARGO_PKG_VERSION").into(),
        play_time: std::time::Duration::from_secs(0),
        difficulty: crate::save_load::GameDifficulty::Medium,
        save_type: crate::save_load::SaveFileType::QuickSave,
    };
    saves
        .save(
            crate::save_load::SaveRequest::new("quicksave", &world, &save_info)
                .with_client_drawables(ClientDrawableWorldSnapshot::default())
                .with_client(&mut client),
        )
        .unwrap();

    let mut restored = crate::game_logic::GameLogic::new();
    let decoded = saves.load_game_snapshot("quicksave").unwrap();
    saves
        .restore_game_snapshot(&decoded.snapshot, &mut restored)
        .unwrap();
    let mut receiving_client = GameClient::new().expect("receiving GameClient");
    // ParticleSystemManager::xfer re-creates each saved system from the
    // receiving manager's own templates, loaded from ParticleSystem.ini at
    // init (ParticleSys.cpp:3292 ParticleSystemManager::xfer findTemplate).
    receiving_client
        .particle_systems_mut()
        .register_template(template);
    // The load adopts the companion's receipt into the restored world, as
    // the staged load does after ParticleSystemManager::restore_archive.
    let archive = decoded
        .particle_system_archive
        .as_ref()
        .expect("paired save carries the ParticleSystemManager companion");
    let receipt = receiving_client
        .particle_systems_mut()
        .restore_archive(archive)
        .unwrap();
    restored
        .combat_particles_mut()
        .adopt_loaded_client_systems(receiving_client.particle_systems_mut(), &receipt)
        .unwrap();
    let manager = receiving_client.particle_systems_mut();
    assert!(manager.find_particle_system(saved_ids[0]).is_some());
    assert!(manager.find_particle_system(saved_ids[1]).is_none());
    assert!(manager.find_particle_system(saved_ids[2]).is_none());
    assert_eq!(
        restored.combat_particles().get(1).unwrap().client_system_id,
        Some(saved_ids[0])
    );
    assert!(!restored.combat_particles().get(2).unwrap().active);
    assert!(!restored.combat_particles().get(3).unwrap().active);
    let particle = &manager
        .find_particle_system(saved_ids[0])
        .unwrap()
        .particles()[0];
    assert_eq!((particle.size, particle.personality), (3.0, 0));
    assert_eq!(particle.create_timestamp, 1);
    manager.update(0, 2);
    let system = manager.find_particle_system(saved_ids[0]).unwrap();
    assert_eq!(system.particle_count(), 2);
    let next = &system.particles()[1];
    assert_eq!((next.size, next.personality), (7.0, 2));
    assert_eq!(next.create_timestamp, 2);
    restored
        .combat_particles_mut()
        .deactivate_with_client_manager(1, manager);
    assert!(
        manager
            .find_particle_system(saved_ids[0])
            .unwrap()
            .is_destroyed()
    );
}

#[test]
fn receiving_particle_native_companion_adopts_exact_loaded_namespace_and_omissions() {
    let mut source = manager("OwnedNativeCompanion");
    let mut registry = CombatParticleHost::new();
    for _ in 0..3 {
        self::source(&mut registry, "OwnedNativeCompanion", &mut source);
    }
    let ids: Vec<_> = (1..=3)
        .map(|id| registry.get(id).unwrap().client_system_id.unwrap())
        .collect();
    let mut particle = ParticleInfo::default();
    particle.lifetime = 20;
    source
        .admit_particle(ids[0], Particle::new(&particle, 0, 0))
        .unwrap();
    source.destroy_particle_system(ids[1]);
    source
        .find_particle_system_mut(ids[2])
        .unwrap()
        .set_saveable(false);
    let archive = source.capture_archive();
    let mut receiving = manager("OwnedNativeCompanion");
    receiving
        .create_particle_system_at("OwnedNativeCompanion", Vec3::ZERO)
        .unwrap();
    let previous_owner = receiving.runtime_owner();
    let owner = receiving.restore_archive(&archive).unwrap();
    assert!(!previous_owner.is_live());
    assert!(owner.belongs_to(&receiving));
    assert!(!owner.belongs_to(&source));
    let mut restored = make_registry(registry.systems_snapshot());
    let before = restored.systems_snapshot();
    assert!(
        restored
            .adopt_loaded_client_systems(&source, &owner)
            .is_err()
    );
    assert_eq!(restored.systems_snapshot(), before);
    assert_eq!(
        restored
            .adopt_loaded_client_systems(&receiving, &owner)
            .unwrap(),
        1
    );
    assert_eq!(restored.get(1).unwrap().client_system_id, Some(ids[0]));
    assert!(!restored.get(2).unwrap().active);
    assert!(!restored.get(3).unwrap().active);
    assert_eq!(receiving.active_system_count(), 1);
    assert_eq!(receiving.active_system_count(), 1);
    assert_eq!(
        receiving
            .find_particle_system(ids[0])
            .unwrap()
            .particle_count(),
        1
    );
    restored.deactivate_with_client_manager(1, &mut receiving);
    assert!(
        receiving
            .find_particle_system(ids[0])
            .unwrap()
            .is_destroyed()
    );
    assert_eq!(
        receiving
            .find_particle_system(ids[0])
            .unwrap()
            .particle_count(),
        1,
        "adopted system retirement retains saved particles for fade"
    );
    assert!(!source.find_particle_system(ids[0]).unwrap().is_destroyed());
}

#[test]
fn receiving_particle_companion_receipt_rejects_later_created_omitted_id() {
    let mut source = manager("ReceiptMembership");
    let mut registry = CombatParticleHost::new();
    for _ in 0..2 {
        self::source(&mut registry, "ReceiptMembership", &mut source);
    }
    let first_id = registry.get(1).unwrap().client_system_id.unwrap();
    let omitted_id = registry.get(2).unwrap().client_system_id.unwrap();
    source
        .find_particle_system_mut(omitted_id)
        .unwrap()
        .set_saveable(false);
    let archive = source.capture_archive();
    let mut receiving = manager("ReceiptMembership");
    let receipt = receiving.restore_archive(&archive).unwrap();
    assert!(receipt.contains_system(first_id));
    assert!(!receipt.contains_system(omitted_id));
    let template = receiving.find_template("ReceiptMembership").unwrap();
    receiving
        .create_particle_system_with_id(&template, omitted_id, false)
        .unwrap();
    let mut restored = make_registry(registry.systems_snapshot());
    assert_eq!(
        restored
            .adopt_loaded_client_systems(&receiving, &receipt)
            .unwrap(),
        1
    );
    assert!(!restored.get(2).unwrap().active);
    assert_eq!(receiving.active_system_count(), 2);
    restored.clear_with_client_manager(&mut receiving);
    assert!(
        receiving
            .find_particle_system(first_id)
            .unwrap()
            .is_destroyed()
    );
    assert!(
        !receiving
            .find_particle_system(omitted_id)
            .unwrap()
            .is_destroyed(),
        "a later same-numeric-ID occupant is not part of the loaded receipt"
    );
}

#[test]
fn receiving_particle_companion_rejects_same_id_wrong_template_before_mutation() {
    let mut source = manager("LoadedEffect");
    let mut source_registry = CombatParticleHost::new();
    for _ in 0..2 {
        self::source(&mut source_registry, "LoadedEffect", &mut source);
    }
    let id = source_registry.get(1).unwrap().client_system_id.unwrap();
    let archive = source.capture_archive();
    let mut receiving = manager("LoadedEffect");
    receiving.register_template(Arc::new(ParticleSystemTemplate::new("OtherEffect".into())));
    let receipt = receiving.restore_archive(&archive).unwrap();
    assert!(receipt.contains_system(id));

    let mut wrong_entry = entry(1, "OtherEffect");
    wrong_entry.client_system_id = Some(id);
    let mut wrong = make_registry(vec![wrong_entry]);
    let before = wrong.systems_snapshot();
    let next = wrong.next_id();
    assert!(
        wrong
            .adopt_loaded_client_systems(&receiving, &receipt)
            .is_err()
    );
    assert_eq!(wrong.systems_snapshot(), before);
    assert_eq!(wrong.next_id(), next);
    assert!(wrong.can_clear());
    assert!(!wrong.receipts.sink(&mut ()).has_receipt(1));
    assert_eq!(receiving.active_system_count(), 2);
    assert!(!receiving.find_particle_system(id).unwrap().is_destroyed());
    wrong.clear_with_client_manager(&mut receiving);
    assert!(
        !receiving.find_particle_system(id).unwrap().is_destroyed(),
        "rejected adoption grants no retirement authority"
    );

    let mut valid = make_registry(source_registry.systems_snapshot());
    assert_eq!(
        valid
            .adopt_loaded_client_systems(&receiving, &receipt)
            .unwrap(),
        2
    );
    let second_id = valid.get(2).unwrap().client_system_id.unwrap();
    valid.get_mut(2).unwrap().template_name = "OtherEffect".into();
    let before = valid.systems_snapshot();
    assert!(
        valid
            .adopt_loaded_client_systems(&receiving, &receipt)
            .is_err()
    );
    assert_eq!(valid.systems_snapshot(), before);
    let owner = receiving.runtime_owner();
    assert_eq!(valid.receipts.host_id(&owner, id), Some(1));
    assert_eq!(valid.receipts.host_id(&owner, second_id), Some(2));
    valid.get_mut(2).unwrap().template_name = "MissingEffect".into();
    let before = valid.systems_snapshot();
    assert!(
        valid
            .adopt_loaded_client_systems(&receiving, &receipt)
            .is_err()
    );
    assert_eq!(valid.systems_snapshot(), before);
    assert_eq!(valid.receipts.host_id(&owner, id), Some(1));
    assert_eq!(valid.receipts.host_id(&owner, second_id), Some(2));
    valid.get_mut(2).unwrap().template_name = "LoadedEffect".into();
    assert_eq!(receiving.active_system_count(), 2);
    valid.deactivate_with_client_manager(1, &mut receiving);
    assert!(receiving.find_particle_system(id).unwrap().is_destroyed());
    assert!(!receiving.find_particle_system(second_id).unwrap().is_destroyed());
    assert!(!valid.can_clear());
    valid.deactivate_with_client_manager(2, &mut receiving);
    assert!(receiving.find_particle_system(second_id).unwrap().is_destroyed());
    assert!(valid.can_clear());
    assert!(!source.find_particle_system(id).unwrap().is_destroyed());
}
