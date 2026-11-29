use super::super::Snapshot;
use super::*;
use crate::game_logic::{CombatParticleKind, Team, ThingTemplate};
use crate::save_load::SnapshotBuilder;

fn fixture() -> (GameLogic, u32, CombatParticleAttachment) {
    let mut world = GameLogic::new();
    let mut template = ThingTemplate::new("AttachmentOwner");
    template.set_health(100.0);
    world.templates.insert(template.name.clone(), template);
    let owner = world
        .create_object("AttachmentOwner", Team::USA, Vec3::new(11.0, 12.0, 13.0))
        .unwrap();
    let id = world.combat_particles_mut().spawn(
        CombatParticleKind::DeathExplosion,
        Vec3::new(91.0, 92.0, 93.0),
        7,
        Some(owner),
        None,
    );
    let attachment = CombatParticleAttachment {
        owner,
        local_offset: Vec3::new(2.5, -3.25, 8.0),
        lifetime: Some(45),
        local_z_rotation: 0.75,
        bone_name: None,
    };
    world.combat_particles_mut().get_mut(id).unwrap().attachment = Some(attachment.clone());
    (world, id, attachment)
}

fn copied_snapshot(snapshot: &WorldSnapshot) -> WorldSnapshot {
    bincode_legacy::deserialize(&bincode_legacy::serialize(snapshot).unwrap()).unwrap()
}

#[test]
fn combat_particle_attachment_native_and_serde_round_trip_preserve_exact_descriptor() {
    let (world, id, expected) = fixture();
    let snapshot = SnapshotBuilder::new()
        .create_world_snapshot(&world)
        .unwrap();
    let bytes = bincode_legacy::serialize(&snapshot).unwrap();
    let decoded: WorldSnapshot = bincode_legacy::deserialize(&bytes).unwrap();
    assert!(
        decoded
            .combat_particles
            .systems
            .iter()
            .find(|entry| entry.id == id)
            .unwrap()
            .attachment
            .is_none(),
        "nested positional entry must retain historical shape"
    );
    assert_eq!(decode_and_validate(&decoded).unwrap()[&id], expected);
    let mut restored = GameLogic::new();
    restored.templates = world.templates.clone();
    SnapshotBuilder::new()
        .restore_from_snapshot(&decoded, &mut restored)
        .unwrap();
    let entry = restored.combat_particles().get(id).unwrap();
    assert_eq!(entry.attachment, Some(expected.clone()));
    assert_eq!(
        entry.position,
        Vec3::new(91.0, 92.0, 93.0),
        "world XYZ is independent from the saved local attachment"
    );
    // Logic never recreates client systems after a load: the client's
    // ParticleSystemManager::xfer restores its own systems (ParticleSys.cpp),
    // adopted through adopt_loaded_client_systems.
}

#[test]
fn combat_particle_attachment_absent_historical_capsule_keeps_unattached_semantics() {
    let (world, _, _) = fixture();
    let mut legacy_tail = Vec::new();
    append(&mut legacy_tail, &world).unwrap();
    super::super::construction_completion_persist::append_to_lifecycle_tail(
        &mut legacy_tail,
        &world,
    );
    let range = {
        let footers =
            super::super::lifecycle_records::LifecycleFooters::parse(&legacy_tail).unwrap();
        let footer = footers.get(super::MAGIC).expect("explicit legacy CPAT footer");
        footer.start..footer.end
    };
    legacy_tail.drain(range);

    let mut snapshot = SnapshotBuilder::new()
        .create_world_snapshot(&world)
        .unwrap();
    snapshot.lifecycle_footers.combat_particle_attachments = None;
    snapshot.lifecycle_footers.construction_completion = None;
    snapshot.lifecycle_tail = legacy_tail;
    assert!(decode_and_validate(&snapshot).unwrap().is_empty());
    assert!(
        super::super::lifecycle_records::LifecycleFooters::parse(&snapshot.lifecycle_tail)
            .unwrap()
            .get(b"CPAD")
            .is_some()
    );
}

#[test]
fn combat_particle_attachment_rejects_malformed_keyed_descriptors_before_restore() {
    let (world, _, _) = fixture();
    let mut baseline = SnapshotBuilder::new()
        .create_world_snapshot(&world)
        .unwrap();
    let mut legacy_tail = Vec::new();
    append(&mut legacy_tail, &world).unwrap();
    baseline.lifecycle_footers.combat_particle_attachments = None;
    baseline.lifecycle_tail = legacy_tail;
    let start = super::super::lifecycle_records::LifecycleFooters::parse(&baseline.lifecycle_tail)
        .unwrap()
        .get(super::MAGIC)
        .expect("explicit legacy CPAT footer")
        .start;
    // Host id, owner id, nonfinite offset, invalid optional lifetime, nonfinite rotation.
    for (offset, value) in [
        (4, u32::MAX),
        (8, u32::MAX),
        (12, f32::NAN.to_bits()),
        (24, 2),
        (32, f32::INFINITY.to_bits()),
    ] {
        let mut snapshot = copied_snapshot(&baseline);
        snapshot.lifecycle_tail[start + offset..start + offset + 4]
            .copy_from_slice(&value.to_le_bytes());
        assert!(
            decode_and_validate(&snapshot).is_err(),
            "accepted offset {offset}"
        );
    }
    let mut duplicate_entry = copied_snapshot(&baseline);
    duplicate_entry
        .combat_particles
        .systems
        .push(duplicate_entry.combat_particles.systems[0].clone());
    assert!(decode_and_validate(&duplicate_entry).is_err());
}

#[test]
fn combat_particle_attachment_rejects_duplicate_records_and_footer_corruption() {
    let (world, _, _) = fixture();
    let mut baseline = SnapshotBuilder::new()
        .create_world_snapshot(&world)
        .unwrap();
    let mut legacy_tail = Vec::new();
    append(&mut legacy_tail, &world).unwrap();
    baseline.lifecycle_footers.combat_particle_attachments = None;
    baseline.lifecycle_tail = legacy_tail;
    let (start, footer) = {
        let footers = super::super::lifecycle_records::LifecycleFooters::parse(
            &baseline.lifecycle_tail,
        )
        .unwrap();
        let frame = footers
            .get(super::MAGIC)
            .expect("explicit legacy CPAT footer");
        (frame.start, frame.end - 12)
    };
    let mut duplicate = copied_snapshot(&baseline);
    let record = duplicate.lifecycle_tail[start + 4..footer].to_vec();
    duplicate.lifecycle_tail.splice(footer..footer, record);
    duplicate.lifecycle_tail[start..start + 4].copy_from_slice(&2u32.to_le_bytes());
    duplicate.lifecycle_tail[footer + RECORD_BYTES + 4..footer + RECORD_BYTES + 8]
        .copy_from_slice(&(4u32 + 2 * RECORD_BYTES as u32).to_le_bytes());
    assert!(decode_and_validate(&duplicate).is_err());
    for (offset, value) in [(footer, 99u32), (footer + 4, u32::MAX)] {
        let mut malformed = copied_snapshot(&baseline);
        malformed.lifecycle_tail[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        assert!(decode_and_validate(&malformed).is_err());
    }
}

#[test]
fn combat_particle_attachment_positional_xfer_preserves_tail_descriptor_not_runtime_handle() {
    use crate::save_load::{XferLoad, XferSave};
    use std::io::Cursor;
    let (world, id, expected) = fixture();
    let mut snapshot = SnapshotBuilder::new()
        .create_world_snapshot(&world)
        .unwrap();
    let mut bytes = Cursor::new(Vec::new());
    snapshot.xfer(&mut XferSave::new(&mut bytes)).unwrap();
    let mut restored = WorldSnapshot::default();
    restored
        .xfer(&mut XferLoad::new(Cursor::new(bytes.into_inner())))
        .unwrap();
    assert_eq!(decode_and_validate(&restored).unwrap()[&id], expected);
    assert!(
        restored
            .combat_particles
            .systems
            .iter()
            .find(|entry| entry.id == id)
            .unwrap()
            .attachment
            .is_none()
    );
}
