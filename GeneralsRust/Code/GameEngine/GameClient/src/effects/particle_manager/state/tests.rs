use super::*;
use crate::effects::particle_archive::ParticleSystemManagerArchive;
use crate::effects::particle_system::{Particle, ParticleInfo};

fn populated() -> ParticleSystemManager {
    let mut manager = ParticleSystemManager::new();
    let template = Arc::new(ParticleSystemTemplate::new("SavedParticles".into()));
    manager
        .templates
        .insert(template.name().into(), template.clone());
    for id in [19, 3] {
        manager
            .create_particle_system_with_id_and_random(&template, id, false, &mut |lo, _| lo)
            .unwrap();
        let system = manager.find_particle_system_mut(id).unwrap();
        system.set_position(Vec3::new(id as f32, 2.0, 4.0));
        let info = ParticleInfo {
            lifetime: 24,
            ..Default::default()
        };
        manager
            .admit_particle(id, Particle::new(&info, id, 0))
            .unwrap();
    }
    manager
}

fn assert_unchanged_on_error(archive: &ParticleSystemManagerArchive) {
    let mut live = populated();
    let owner = live.runtime_owner();
    let before = bincode_legacy::serialize(&live.capture_archive()).unwrap();
    let counts = (live.next_system_id, live.particle_count, live.system_count);

    assert!(live.restore_archive(archive).is_err());

    assert_eq!(
        bincode_legacy::serialize(&live.capture_archive()).unwrap(),
        before
    );
    assert_eq!(live.runtime_owner(), owner);
    assert_eq!(
        (live.next_system_id, live.particle_count, live.system_count),
        counts
    );
    assert_eq!(live.active_system_ids_in_order(), [19, 3]);
}

#[test]
fn late_unknown_template_or_duplicate_id_cannot_partially_admit_a_particle_list() {
    crate::test_support::ensure_ambient_host();
    let mut archive = populated().capture_archive();
    archive.next_system_id = 999;
    archive.random_seed = [42; 6];
    let template_name = std::mem::replace(
        &mut archive.systems[1].template_name,
        "MissingSavedTemplate".into(),
    );
    assert_unchanged_on_error(&archive);
    archive.systems[1].template_name = template_name;
    archive.systems[1].system_id = archive.systems[0].system_id;
    assert_unchanged_on_error(&archive);
}

fn saved_particle_rows(archive: &ParticleSystemManagerArchive) -> Vec<Vec<u8>> {
    archive
        .systems
        .iter()
        .map(|system| bincode_legacy::serialize(&system.particles).unwrap())
        .collect()
}

#[test]
fn particle_archive_admits_complete_systems_in_creation_order() {
    crate::test_support::ensure_ambient_host();
    let archive = populated().capture_archive();
    let mut destination = populated();
    let owner = destination.runtime_owner();
    destination.restore_archive(&archive).unwrap();
    assert_ne!(destination.runtime_owner(), owner);
    assert_eq!(destination.active_system_ids_in_order(), [19, 3]);
    assert_eq!(destination.particle_count, 2);
    assert_eq!(destination.system_count, 2);
    // Force creation advances the personality counter while each saved row
    // restores its particle's attributes.
    for id in [19, 3] {
        let system = destination.find_particle_system(id).unwrap();
        assert_eq!(system.personality_counter(), 2);
        let particle = &system.particles()[0];
        assert_eq!(particle.personality, id);
        assert_eq!(particle.lifetime, 24);
        assert_eq!(particle.create_timestamp, 0);
    }
    let restored = destination.capture_archive();
    assert_eq!(restored.random_seed, archive.random_seed);
    for (restored, saved) in restored.systems.iter().zip(&archive.systems) {
        assert_eq!(restored.random_seed, saved.random_seed);
    }
    assert_eq!(
        saved_particle_rows(&restored),
        saved_particle_rows(&archive)
    );
}

#[test]
fn native_load_receipt_covers_only_its_admitted_ids_and_live_namespace() {
    crate::test_support::ensure_ambient_host();
    let archive = populated().capture_archive();
    let mut destination = populated();
    let receipt = destination.restore_archive(&archive).unwrap();
    assert!(receipt.belongs_to(&destination));
    assert!(receipt.contains_system(19));
    assert!(receipt.contains_system(3));
    let template = destination.find_template("SavedParticles").unwrap();
    destination
        .create_particle_system_with_id_and_random(&template, 42, false, &mut |lo, _| lo)
        .unwrap();
    assert!(
        !receipt.contains_system(42),
        "later-created systems were not loaded by this receipt"
    );
    assert!(
        !receipt.belongs_to(&populated()),
        "same IDs in a peer are not the loaded owner"
    );
    destination.reset().unwrap();
    assert!(
        !receipt.belongs_to(&destination),
        "reset invalidates the receipt before IDs are reused"
    );
}

fn exhausted_particle_keys() -> ParticleSystemManager {
    let mut source = populated();
    for id in source.active_system_ids_in_order() {
        for particle in source.find_particle_system_mut(id).unwrap().particles_mut() {
            particle.alpha_target_key = MAX_KEYFRAMES;
            particle.color_target_key = MAX_KEYFRAMES;
            particle.alpha = 1.0;
            particle.alpha_rate = 0.0;
            particle.color = [0.3, 0.4, 0.5];
            particle.color_rate = [0.0; 3];
            particle.color_scale = 0.0;
        }
    }
    source
}

#[test]
fn particle_archive_preserves_exhausted_keys_and_future_interpolation() {
    crate::test_support::ensure_ambient_host();
    let archive = exhausted_particle_keys().capture_archive();
    let mut destination = populated();
    destination.restore_archive(&archive).unwrap();
    assert_eq!(
        saved_particle_rows(&destination.capture_archive()),
        saved_particle_rows(&archive)
    );
    for id in destination.active_system_ids_in_order() {
        for particle in destination
            .find_particle_system_mut(id)
            .unwrap()
            .particles_mut()
        {
            assert_eq!(particle.alpha_target_key, MAX_KEYFRAMES);
            assert_eq!(particle.color_target_key, MAX_KEYFRAMES);
            assert!(particle.update(Vec3::ZERO, 1, ParticleShaderType::Alpha));
            assert_eq!(particle.alpha_target_key, MAX_KEYFRAMES);
            assert_eq!(particle.color_target_key, MAX_KEYFRAMES);
            assert_eq!(particle.alpha, 1.0);
            assert_eq!(particle.color, [0.3, 0.4, 0.5]);
            assert!(!particle.is_invisible(ParticleShaderType::Additive));
        }
    }
}

#[test]
fn particle_archive_rejects_late_malformed_keys_without_admission() {
    crate::test_support::ensure_ambient_host();
    let archive = exhausted_particle_keys().capture_archive();
    for invalid in [MAX_KEYFRAMES as u32 + 1, u32::MAX] {
        let mut malformed = archive.clone();
        malformed.systems[1].particles[0].alpha_target_key = invalid;
        assert_unchanged_on_error(&malformed);
        let mut malformed = archive.clone();
        malformed.systems[1].particles[0].color_target_key = invalid;
        assert_unchanged_on_error(&malformed);
    }
}
