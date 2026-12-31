use crate::game_logic::host_helix_napalm::HELIX_FIRESTORM_TRANSITION_FRAMES;
use crate::game_logic::{GameLogic, ObjectId, ScriptPresentationEffects, Team};
use glam::Vec3;

use game_client::effects::particle_manager::{
    EmissionVolume, EmissionVolumeType, GameClientRandomVariable,
};
use game_client::effects::{ParticleSystemManager, ParticleSystemTemplate};
use std::sync::Arc;

fn firestorm_world() -> GameLogic {
    let mut world = GameLogic::new();
    world
        .admit_object_ini_sources([(
            "FirestormFixture.ini".into(),
            "Object FirestormSmall
  KindOf = IMMOBILE
  Body = ActiveBody ModuleTag_Body
MaxHealth = 1
  End
  Behavior = FirestormDynamicGeometryInfoUpdate ModuleTag_Firestorm
ParticleOffsetZ = 13
ParticleSystem1 = ReceivingFire
ParticleSystem16 = ReceivingFlare
  End
End"
            .into(),
        )])
        .unwrap();
    world
        .weapons
        .bombs
        .helix_napalm
        .record_drop_and_spawn_firestorm(
            ObjectId(1),
            Team::China,
            Vec3::new(2.0, 91.0, 8.0),
            0,
            false,
            0,
            0.0,
        );

    world
}

fn emitters() -> ParticleSystemManager {
    let mut particles = ParticleSystemManager::new();
    let mut fire = ParticleSystemTemplate::new("ReceivingFire".into());
    let info = fire.info_mut();
    info.emission_volume_type = EmissionVolumeType::Cylinder;
    info.emission_volume = EmissionVolume::Cylinder {
        radius: 17.0,
        length: 0.0,
    };
    info.is_emission_volume_hollow = true;
    info.burst_count = GameClientRandomVariable::new(1.0, 1.0);
    info.burst_delay = GameClientRandomVariable::new(0.0, 0.0);
    info.initial_delay = GameClientRandomVariable::new(0.0, 0.0);
    particles.register_template(Arc::new(fire));
    let mut flare = ParticleSystemTemplate::new("ReceivingFlare".into());
    flare.info_mut().emission_volume_type = EmissionVolumeType::Point;
    particles.register_template(Arc::new(flare));
    particles
}

fn advance(world: &mut GameLogic, particles: &mut ParticleSystemManager, frame: u32) {
    world.timing.frame = frame;
    world
        .update_helix_napalm_firestorms_with_effects(&mut ScriptPresentationEffects {
            headless_particles: Some(particles),
            ..Default::default()
        })
        .unwrap();
}

// Measure the real instance override, not the immutable template. A hollow
// cylinder emits on the circumference for every sampled angle (ParticleSys.cpp:1534).
fn assert_radius(world: &GameLogic, particles: &mut ParticleSystemManager, id: u32, expected: f32) {
    game_engine::common::common_services::with_common_services(
        world.services.world_services.common(),
        || {
            let system = particles.find_particle_system_mut(id).unwrap();
            assert_eq!(
                system.get_emission_volume_type(),
                EmissionVolumeType::Cylinder
            );
            let mut random = game_engine::common::random_value::RandomState::default();
            system.begin_frame_emit(0, world.timing.frame, &mut random);
            let emitted = system.take_pending_emissions();
            assert_eq!(emitted.len(), 1);
            let radius = emitted[0].position.distance(emitted[0].emitter_position);
            assert!(
                (radius - expected).abs() < 0.001,
                "expected {expected}, emitted at {radius}"
            );
        },
    );
}

#[test]
fn helix_firestorm_rejects_a_peer_without_losing_its_live_particle_receipts() {
    let mut world = firestorm_world();
    let mut owner = emitters();
    advance(&mut world, &mut owner, 0);
    let ids = world.weapons.bombs.helix_napalm.active_zones()[0].leftover_particle_system_ids;
    assert_radius(&world, &mut owner, ids[0], 1.0);

    // Same name, position and numeric ID. Slot 16 is absent in the peer.
    let mut peer = emitters();
    let position = owner.find_particle_system(ids[0]).unwrap().position();
    let id = peer
        .create_particle_system_at("ReceivingFire", position)
        .unwrap();
    assert_eq!(id, ids[0]);
    assert_ne!(ids[15], 0);
    assert!(peer.find_particle_system(ids[15]).is_none());
    advance(&mut world, &mut peer, HELIX_FIRESTORM_TRANSITION_FRAMES / 2);
    assert_radius(&world, &mut peer, id, 17.0);
    assert_eq!(
        world.weapons.bombs.helix_napalm.active_zones()[0].leftover_particle_system_ids,
        ids
    );

    advance(&mut world, &mut owner, HELIX_FIRESTORM_TRANSITION_FRAMES);
    assert_radius(&world, &mut owner, id, 90.0);
    assert_eq!(
        world.weapons.bombs.helix_napalm.active_zones()[0].leftover_particle_system_ids,
        ids
    );
}

#[test]
fn helix_firestorm_rejects_recycled_particle_ids_after_manager_reset() {
    let mut world = firestorm_world();
    let mut owner = emitters();
    advance(&mut world, &mut owner, 0);
    let id = world.weapons.bombs.helix_napalm.active_zones()[0].leftover_particle_system_ids[0];
    let position = owner.find_particle_system(id).unwrap().position();
    owner.reset_runtime();
    let replacement = owner
        .create_particle_system_at("ReceivingFire", position)
        .unwrap();
    assert_eq!(replacement, id);
    advance(&mut world, &mut owner, HELIX_FIRESTORM_TRANSITION_FRAMES);
    assert_radius(&world, &mut owner, replacement, 17.0);
}

#[test]
fn helix_firestorm_only_resizes_sphere_or_cylinder_emitters() {
    // FirestormDynamicGeometryInfoUpdate.cpp:161-166 leaves a Point unchanged.
    let mut world = firestorm_world();
    let mut owner = emitters();
    advance(&mut world, &mut owner, 0);
    let id = world.weapons.bombs.helix_napalm.active_zones()[0].leftover_particle_system_ids[15];
    assert_eq!(
        owner
            .find_particle_system(id)
            .unwrap()
            .get_emission_volume_type(),
        EmissionVolumeType::Point
    );
}

#[test]
fn helix_firestorm_updates_only_the_receiving_particle_owner() {
    let mut world = firestorm_world();
    let mut particles = emitters();
    let mut other_world = GameLogic::new();
    other_world
        .weapons
        .bombs
        .helix_napalm
        .record_drop_and_spawn_firestorm(
            ObjectId(1),
            Team::China,
            Vec3::new(51.0, 0.0, 33.0),
            0,
            false,
            0,
            0.0,
        );
    let mut other_particles = ParticleSystemManager::new();
    let mut unrelated = ParticleSystemTemplate::new("PeerPoint".into());
    unrelated.info_mut().emission_volume_type = EmissionVolumeType::Point;
    other_particles.register_template(Arc::new(unrelated));
    let peer_id = other_particles
        .create_particle_system_at("PeerPoint", Vec3::ZERO)
        .unwrap();

    world
        .update_helix_napalm_firestorms_with_effects(&mut ScriptPresentationEffects {
            headless_particles: Some(&mut particles),
            ..Default::default()
        })
        .unwrap();
    let zone = &world.weapons.bombs.helix_napalm.active_zones()[0];
    assert!(zone.leftover_effects_fired);
    assert_eq!(zone.leftover_particle_system_ids[0], peer_id);
    let flare = zone.leftover_particle_system_ids[15];
    assert_ne!(flare, 0);
    assert_ne!(flare, peer_id);
    for id in [peer_id, flare] {
        let system = particles.find_particle_system(id).unwrap();
        assert_eq!(system.position(), Vec3::new(2.0, 8.0, 13.0));
    }
    assert_eq!(
        other_particles
            .find_particle_system(peer_id)
            .unwrap()
            .get_emission_volume_type(),
        EmissionVolumeType::Point,
    );
    assert!(!other_world.weapons.bombs.helix_napalm.active_zones()[0].leftover_effects_fired);

    world.timing.frame = HELIX_FIRESTORM_TRANSITION_FRAMES;
    world
        .update_helix_napalm_firestorms_with_effects(&mut ScriptPresentationEffects {
            headless_particles: Some(&mut particles),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(
        world.weapons.bombs.helix_napalm.active_zones()[0].leftover_particle_system_ids[15],
        flare
    );
    assert_eq!(
        other_particles
            .find_particle_system(peer_id)
            .unwrap()
            .get_emission_volume_type(),
        EmissionVolumeType::Point,
    );
}
