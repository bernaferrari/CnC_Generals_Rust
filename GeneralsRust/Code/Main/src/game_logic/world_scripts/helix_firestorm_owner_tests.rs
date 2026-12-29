use crate::game_logic::host_helix_napalm::HELIX_FIRESTORM_TRANSITION_FRAMES;
use crate::game_logic::{GameLogic, ObjectId, ScriptPresentationEffects, Team};
use glam::Vec3;

#[test]
fn helix_firestorm_updates_only_the_receiving_particle_owner() {
    use game_client::effects::particle_manager::EmissionVolumeType;
    use game_client::effects::{ParticleSystemManager, ParticleSystemTemplate};
    use std::sync::Arc;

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
    world.weapons.bombs.helix_napalm.record_drop_and_spawn_firestorm(
        ObjectId(1),
        Team::China,
        Vec3::new(2.0, 91.0, 8.0),
        0,
        false,
        0,
        0.0,
    );

    let mut particles = ParticleSystemManager::new();
    for name in ["ReceivingFire", "ReceivingFlare"] {
        particles.register_template(Arc::new(ParticleSystemTemplate::new(name.into())));
    }
    let mut other_world = GameLogic::new();
    other_world.weapons.bombs.helix_napalm.record_drop_and_spawn_firestorm(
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
