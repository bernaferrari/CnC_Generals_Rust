//! Persist live Helix / HistoricBonus Firestorm DoT geometry.
//!
//! C++ `FirestormDynamicGeometryInfoUpdate::xfer` writes countdown/started,
//! radii/direction, particle ids, `m_effectsFired`, `m_scorchPlaced`, and
//! `m_lastDamageFrame`. Restore replaces the live registry and never re-drops.

use crate::game_logic::GameLogic;
use crate::game_logic::host_helix_napalm::HostHelixNapalmRegistry;
use crate::save_load::{SaveLoadError, SaveLoadResult};
pub use generals_sim::helix_napalm::{HelixFirestormSnapshot, HelixNapalmRecordSnapshot};
use std::collections::HashSet;

pub(super) fn capture_record(
    game_logic: &GameLogic,
) -> SaveLoadResult<Option<HelixNapalmRecordSnapshot>> {
    let payload = game_logic.weapons.bombs.helix_napalm.snapshot();
    if payload.active.is_empty() && payload.drops == 0 && payload.zones_spawned == 0 {
        return Ok(None);
    }
    validate_typed_payload(&payload)?;
    Ok(Some(payload))
}

pub(super) fn apply(
    saved: Option<&HelixNapalmRecordSnapshot>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    game_logic.weapons.bombs.helix_napalm = if let Some(payload) = saved {
        validate_typed_payload(payload)?;
        HostHelixNapalmRegistry::from_snapshot(payload)
    } else {
        HostHelixNapalmRegistry::new()
    };
    #[cfg(feature = "game_client")]
    { game_logic.weapons.bombs.firestorm_particles = Default::default(); }
    Ok(())
}

/// Validate typed shape before any receiving world is mutated.
pub(super) fn validate_typed_payload(payload: &HelixNapalmRecordSnapshot) -> SaveLoadResult<()> {
    if !f32::from_bits(payload.blast_damage_dealt_bits).is_finite()
        || f32::from_bits(payload.blast_damage_dealt_bits) < 0.0
        || !f32::from_bits(payload.total_fire_damage_applied_bits).is_finite()
        || f32::from_bits(payload.total_fire_damage_applied_bits) < 0.0
    {
        return Err(corrupted("invalid helix-napalm damage total"));
    }
    let mut seen = HashSet::with_capacity(payload.active.len());
    for zone in &payload.active {
        if zone.source_object.0 == 0 || !seen.insert(zone.id) {
            return Err(corrupted("invalid or duplicate helix-napalm row"));
        }
        let position = zone.position_bits.map(f32::from_bits);
        let radius = f32::from_bits(zone.radius_bits);
        let damage_per_tick = f32::from_bits(zone.damage_per_tick_bits);
        let total_damage = f32::from_bits(zone.total_damage_applied_bits);
        if position.iter().any(|component| !component.is_finite())
            || !radius.is_finite()
            || radius < 0.0
            || !damage_per_tick.is_finite()
            || damage_per_tick < 0.0
            || !total_damage.is_finite()
            || total_damage < 0.0
            || zone.expires_frame < zone.activate_frame
        {
            return Err(corrupted("invalid helix-napalm row state"));
        }
    }
    Ok(())
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("helix-napalm continuation: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{ObjectId, Team};
    use generals_sim::helix_napalm::FIRESTORM_SYSTEMS;
    use glam::Vec3;

    fn sample_payload() -> HelixNapalmRecordSnapshot {
        HelixNapalmRecordSnapshot {
            next_id: 1,
            active: vec![HelixFirestormSnapshot {
                id: 0,
                source_object: ObjectId(7),
                source_team: Team::China,
                position_bits: [120.0_f32, 0.0, 40.0].map(f32::to_bits),
                radius_bits: 45.0f32.to_bits(),
                damage_per_tick_bits: 100.0f32.to_bits(),
                activate_frame: 30,
                expires_frame: 210,
                next_tick_frame: 60,
                black_napalm: false,
                total_damage_applied_bits: 25.0f32.to_bits(),
                damage_applications: 1,
                objects_destroyed: 0,
                switched_directions: true,
                scorch_placed: false,
                leftover_particle_system_ids: [0; FIRESTORM_SYSTEMS],
                leftover_effects_fired: true,
            }],
            drops: 1,
            projectile_spawns: 1,
            blast_hits: 2,
            blast_damage_dealt_bits: 150.0f32.to_bits(),
            zones_spawned: 1,
            expirations: 0,
            total_fire_damage_applied_bits: 25.0f32.to_bits(),
            fire_damage_applications: 1,
            objects_destroyed: 0,
            black_napalm_drops: 0,
        }
    }

    fn seed_source() -> GameLogic {
        let mut source = GameLogic::new();
        source.weapons.bombs.helix_napalm.record_drop_and_spawn_firestorm(
            ObjectId(7),
            Team::China,
            Vec3::new(120.0, 0.0, 40.0),
            30,
            false,
            2,
            150.0,
        );
        let zone = &mut source.weapons.bombs.helix_napalm.active_zones_mut()[0];
        zone.radius = 45.0;
        zone.next_tick_frame = 60;
        zone.switched_directions = true;
        zone.total_damage_applied = 25.0;
        zone.damage_applications = 1;
        source
    }

    #[test]
    fn snapshot_round_trips_firestorm_dot_geometry() {
        let source = seed_source();
        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(snapshot.lifecycle_records.helix_napalm.is_some());
        let mut restored = GameLogic::new();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");
        assert_eq!(
            restored.weapons.bombs.helix_napalm.snapshot(),
            source.weapons.bombs.helix_napalm.snapshot()
        );
        let zone = &restored.weapons.bombs.helix_napalm.active_zones()[0];
        assert_eq!(zone.radius.to_bits(), 45.0f32.to_bits());
        assert_eq!(zone.next_tick_frame, 60);
        assert!(zone.switched_directions);
        assert_eq!(zone.total_damage_applied.to_bits(), 25.0f32.to_bits());
    }

    #[test]
    fn absent_suffix_clears_stale_firestorm() {
        let mut logic = seed_source();
        apply(None, &mut logic).expect("apply");
        assert_eq!(logic.weapons.bombs.helix_napalm.active_count(), 0);
    }

    #[test]
    fn malformed_typed_helix_napalm_rejects_before_receiver_mutation() {
        let source = seed_source();
        let builder = super::super::SnapshotBuilder::new();
        let mut snapshot = builder.create_world_snapshot(&source).unwrap();
        let payload = snapshot.lifecycle_records.helix_napalm.as_mut().unwrap();
        payload.active[0].position_bits[0] = f32::NAN.to_bits();
        let mut receiving = seed_source();
        let error = builder
            .restore_from_snapshot(&snapshot, &mut receiving)
            .unwrap_err();
        assert!(
            error.to_string().contains("invalid helix-napalm row state"),
            "{error}"
        );
        assert_eq!(receiving.weapons.bombs.helix_napalm.active_count(), 1);
    }

    #[test]
    fn duplicate_typed_helix_napalm_ids_are_rejected() {
        let mut payload = sample_payload();
        let duplicate = payload.active[0].clone();
        payload.active.push(duplicate);
        let error = validate_typed_payload(&payload).unwrap_err();
        assert!(error.to_string().contains("duplicate"), "{error}");
    }

    #[cfg(feature = "game_client")]
    mod particle_companion {
        use super::*;
        use crate::game_logic::ScriptPresentationEffects;
        use game_client::effects::{ParticleSystemManager, ParticleSystemTemplate};

        fn manager() -> ParticleSystemManager {
            let mut manager = ParticleSystemManager::new();
            manager.register_template(ParticleSystemTemplate::new("SavedFire".into()).into());
            manager
        }

        fn world() -> GameLogic {
            let mut world = GameLogic::new();
            world
                .admit_object_ini_sources([(
                    "SavedFire.ini".into(),
                    "Object FirestormSmall
  KindOf = IMMOBILE
  Body = ActiveBody ModuleTag_Body
    MaxHealth = 1
  End
  Behavior = FirestormDynamicGeometryInfoUpdate ModuleTag_Firestorm
    ParticleSystem1 = SavedFire
    ParticleSystem16 = SavedFire
  End
End"
                    .into(),
                )])
                .unwrap();
            world
        }

        fn draw(world: &mut GameLogic, manager: &mut ParticleSystemManager) {
            world.update_helix_firestorm_visuals(&mut ScriptPresentationEffects {
                headless_particles: Some(manager),
                ..Default::default()
            });
        }

        fn firestorm() -> (GameLogic, ParticleSystemManager, HelixNapalmRecordSnapshot) {
            let mut source = world();
            let mut particles = manager();
            source
                .weapons
                .bombs
                .helix_napalm
                .record_drop_and_spawn_firestorm(
                    ObjectId(7),
                    Team::China,
                    Vec3::new(120., 0., 40.),
                    0,
                    false,
                    0,
                    0.,
                );
            draw(&mut source, &mut particles);
            let saved = capture_record(&source).unwrap().unwrap();
            let ids = saved.active[0].leftover_particle_system_ids;
            assert_ne!(ids[0], 0);
            assert_ne!(ids[15], 0);
            assert_ne!(ids[0], ids[15]);
            (source, particles, saved)
        }

        fn paired_ids(
            world: &GameLogic,
            particles: &ParticleSystemManager,
        ) -> [u32; FIRESTORM_SYSTEMS] {
            let mut saved = capture_record(world).unwrap().unwrap();
            world.filter_saved_firestorm_particles(particles, &mut saved);
            saved.active[0].leftover_particle_system_ids
        }

        #[test]
        fn firestorm_rebinds_only_to_the_receiving_particle_companion() {
            let (source, particles, saved) = firestorm();
            let ids = saved.active[0].leftover_particle_system_ids;
            let archive = particles.capture_archive();
            let mut receiving = manager();
            let receipt = receiving.restore_archive(&archive).unwrap();
            let mut peer = manager();
            let peer_receipt = peer.restore_archive(&archive).unwrap();
            assert_eq!(paired_ids(&source, &particles), ids);
            assert_eq!(paired_ids(&source, &peer), [0; FIRESTORM_SYSTEMS]);

            let mut restored = world();
            apply(Some(&saved), &mut restored).unwrap();
            assert!(
                restored
                    .adopt_loaded_firestorm_particle_systems(&receiving, &peer_receipt)
                    .is_err()
            );
            assert_eq!(paired_ids(&restored, &receiving), [0; FIRESTORM_SYSTEMS]);
            restored
                .adopt_loaded_firestorm_particle_systems(&receiving, &receipt)
                .unwrap();
            draw(&mut restored, &mut peer);
            draw(&mut restored, &mut receiving);
            assert_eq!(paired_ids(&restored, &receiving), ids);
            assert_eq!(paired_ids(&restored, &peer), [0; FIRESTORM_SYSTEMS]);
            assert_eq!(receiving.active_system_count(), 2, "must not fire again");
        }

        #[test]
        fn unpaired_firestorm_load_drops_authority_even_when_ids_match() {
            let (mut source, mut particles, saved) = firestorm();
            apply(Some(&saved), &mut source).unwrap();
            draw(&mut source, &mut particles);
            assert_eq!(paired_ids(&source, &particles), [0; FIRESTORM_SYSTEMS]);
            let mut fresh = manager();
            let id = fresh
                .create_particle_system_at("SavedFire", Vec3::new(120., 40., 0.))
                .unwrap();
            assert_eq!(id, saved.active[0].leftover_particle_system_ids[0]);
            draw(&mut source, &mut fresh);
            assert_eq!(paired_ids(&source, &fresh), [0; FIRESTORM_SYSTEMS]);
            let unpaired = capture_record(&source).unwrap().unwrap();
            assert_eq!(
                unpaired.active[0].leftover_particle_system_ids,
                saved.active[0].leftover_particle_system_ids
            );
            assert_eq!(fresh.active_system_count(), 1);
        }

        #[test]
        fn firestorm_receipt_excludes_omitted_system_recreated_after_load() {
            let (source, mut particles, saved) = firestorm();
            let mut expected = saved.active[0].leftover_particle_system_ids;
            let omitted = std::mem::take(&mut expected[15]);
            particles
                .find_particle_system_mut(omitted)
                .unwrap()
                .set_saveable(false);
            assert_eq!(paired_ids(&source, &particles), expected);
            let mut receiving = manager();
            let receipt = receiving
                .restore_archive(&particles.capture_archive())
                .unwrap();
            assert!(!receipt.contains_system(omitted));
            let template = receiving.find_template("SavedFire").unwrap();
            receiving
                .create_particle_system_with_id(&template, omitted, false)
                .unwrap();
            receiving
                .find_particle_system_mut(omitted)
                .unwrap()
                .set_position(Vec3::new(120., 40., 0.));

            // Older world records can still name systems omitted from ParticleSys.cpp:3261–65.
            let mut restored = world();
            apply(Some(&saved), &mut restored).unwrap();
            restored
                .adopt_loaded_firestorm_particle_systems(&receiving, &receipt)
                .unwrap();
            draw(&mut restored, &mut receiving);
            let record = capture_record(&restored).unwrap().unwrap();
            assert_eq!(record.active[0].leftover_particle_system_ids, expected);
            assert_eq!(paired_ids(&restored, &receiving), expected);
        }
    }
}
