//! Archive-owned particle companions remain attached to their decoded candidate.
use super::*;
use generals_particles::archive::ParticleSystemManagerArchive;
use game_client::effects::particle_system::{Particle, ParticleInfo};
use game_client::effects::{ParticleSystemManager, ParticleSystemTemplate};
use game_client::system::SubsystemInterface;
use std::sync::Arc;

pub(super) fn local_particle_archive(
    name: &str,
    position: Vec3,
) -> ParticleSystemManagerArchive {
    let mut manager = local_manager(&[name]);
    let template = manager.find_template(name).unwrap();
    let id = manager.create_particle_system(&template, true).unwrap();
    let system = manager.find_particle_system_mut(id).unwrap();
    system.set_position(position);
    manager
        .admit_particle(
            id,
            Particle::new(
                &ParticleInfo {
                    lifetime: 21,
                    ..Default::default()
                },
                17,
                0,
            ),
        )
        .unwrap();
    manager.capture_archive()
}

fn local_manager(names: &[&str]) -> ParticleSystemManager {
    let mut manager = ParticleSystemManager::new();
    for name in names {
        let mut template = ParticleSystemTemplate::new((*name).into());
        template.info_mut().system_lifetime = 1000;
        manager.register_template(Arc::new(template));
    }
    manager
}

fn archive_key(archive: &ParticleSystemManagerArchive) -> Vec<u8> {
    generals_save::codec::encode(archive).expect("typed particle archive is serializable")
}

fn archive(companion: Option<ParticleSystemManagerArchive>) -> Vec<u8> {
    let snapshot = WorldSnapshot::default();
    let save_info = fixture_save_info();
    encode_versioned_save_archive(&SaveArchiveRef {
        drawable_fade_clock: Some(DrawableFadeClock::ElapsedLogicFrames),
        save_info: &save_info,
        snapshot: &snapshot,
        campaign_state: Some(&game_engine::System::CampaignManagerXferState::default()),
        map_admission_intent: MapAdmissionIntent::Authored,
        saved_game_mode: Some(SAVED_GAME_MODE_SINGLE_PLAYER),
        game_client_archive: None,
        terrain_visual_archive: None,
        particle_system_archive: companion.as_ref(),
        map: None,
    })
    .expect("encode particle archive fixture")
}

fn parsed(bytes: &[u8]) -> SaveArchive {
    decode_versioned_archive(bytes)
}

fn assert_loaded(manager: &mut ParticleSystemManager, archive: &SaveArchive, expected: Vec3) {
    let receipt = manager
        .restore_archive(archive.particle_system_archive.as_ref().unwrap())
        .unwrap();
    assert!(receipt.belongs_to(manager));
    assert!(receipt.contains_system(1));
    assert_eq!(manager.active_system_count(), 1);
    let system = manager.find_particle_system(1).unwrap();
    assert_eq!(system.position(), expected);
    assert_eq!(system.particle_count(), 1);
    assert_eq!(system.particles()[0].lifetime, 21);
}

#[test]
fn particle_candidate_archives_interleave_without_stealing_receiving_payloads() {
    let a_position = Vec3::new(12.0, 22.0, 32.0);
    let b_position = Vec3::new(15.0, 25.0, 35.0);
    let a_archive = local_particle_archive("ParticleCandidateA", a_position);
    let b_archive = local_particle_archive("ParticleCandidateB", b_position);
    let a_key = archive_key(&a_archive);
    let b_key = archive_key(&b_archive);
    let a = parsed(&archive(Some(a_archive)));
    let b = parsed(&archive(Some(b_archive)));
    assert_eq!(
        archive_key(a.particle_system_archive.as_ref().unwrap()),
        a_key
    );
    assert_eq!(
        archive_key(b.particle_system_archive.as_ref().unwrap()),
        b_key
    );

    let mut receiving_a = local_manager(&["ParticleCandidateA"]);
    let mut receiving_b = local_manager(&["ParticleCandidateB"]);
    assert_loaded(&mut receiving_a, &a, a_position);
    assert_loaded(&mut receiving_b, &b, b_position);
    receiving_b.reset().unwrap();
    drop(receiving_b);
    assert_loaded(&mut receiving_a, &a, a_position);
    assert_eq!(
        archive_key(b.particle_system_archive.as_ref().unwrap()),
        b_key
    );
}

#[test]
fn particle_candidate_resave_preserves_the_owned_typed_archive() {
    let payload = local_particle_archive("OwnedResave", Vec3::new(7.0, 8.0, 9.0));
    let payload_key = archive_key(&payload);
    let owned = parsed(&archive(Some(payload)));
    let decoded = parsed(&archive(None));
    assert!(decoded.particle_system_archive.is_none());
    let encoded = encode_versioned_archive(&owned);
    let reparsed = parsed(&encoded);
    assert_eq!(
        archive_key(reparsed.particle_system_archive.as_ref().unwrap()),
        payload_key,
        "resaving uses the candidate's exact owned particle archive"
    );
}

#[test]
fn corrupt_particle_candidate_does_not_contaminate_prior_candidate() {
    let payload = local_particle_archive("CandidateSurvives", Vec3::new(3.0, 4.0, 5.0));
    let payload_key = archive_key(&payload);
    let good = parsed(&archive(Some(payload)));
    let mut corrupt = archive(Some(local_particle_archive(
        "FailedCandidate",
        Vec3::ZERO,
    )));
    corrupt[8..12].copy_from_slice(&(generals_save::FORMAT_VERSION + 1).to_le_bytes());
    assert!(decode_versioned_save_archive(&corrupt).is_err());
    assert_eq!(
        archive_key(good.particle_system_archive.as_ref().unwrap()),
        payload_key
    );
    let mut manager = local_manager(&["CandidateSurvives"]);
    assert_loaded(&mut manager, &good, Vec3::new(3.0, 4.0, 5.0));
}
