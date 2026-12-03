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
        local_offset: Vec3::new(2.5, -3.25, -0.0),
        lifetime: Some(45),
        local_z_rotation: 0.75,
        bone_name: None,
    };
    let registry = world.combat_particles_mut();
    let mut saved = registry.systems_snapshot();
    saved.iter_mut().find(|entry| entry.id == id).unwrap().attachment =
        Some(attachment.clone());
    registry.restore_from_snapshot(registry.next_id(), saved).unwrap();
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
    let attachments = decode_and_validate(&decoded).unwrap();
    assert_eq!(attachments[&id], expected);
    assert_eq!(
        attachments[&id].local_offset.z.to_bits(),
        (-0.0f32).to_bits()
    );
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
fn combat_particle_attachment_absent_rows_keep_unattached_semantics() {
    let (world, _, _) = fixture();
    let mut snapshot = SnapshotBuilder::new()
        .create_world_snapshot(&world)
        .unwrap();
    snapshot.lifecycle_footers.combat_particle_attachments = None;
    assert!(decode_and_validate(&snapshot).unwrap().is_empty());
}

#[test]
fn combat_particle_attachment_rejects_malformed_keyed_descriptors_before_restore() {
    let (world, _, _) = fixture();
    let baseline = SnapshotBuilder::new()
        .create_world_snapshot(&world)
        .unwrap();
    let changes: [fn(&mut CombatParticleAttachmentRow); 4] = [
        |row| row.particle_id = u32::MAX,
        |row| row.owner = ObjectId(u32::MAX),
        |row| row.offset_bits[0] = f32::NAN.to_bits(),
        |row| row.rotation_bits = f32::INFINITY.to_bits(),
    ];
    for change in changes {
        let mut snapshot = copied_snapshot(&baseline);
        let rows = &mut snapshot
            .lifecycle_footers
            .combat_particle_attachments
            .as_mut()
            .unwrap()
            .rows;
        change(&mut rows[0]);
        assert!(decode_and_validate(&snapshot).is_err());
    }
    let mut duplicate_entry = copied_snapshot(&baseline);
    duplicate_entry
        .combat_particles
        .systems
        .push(duplicate_entry.combat_particles.systems[0].clone());
    assert!(decode_and_validate(&duplicate_entry).is_err());
}

#[test]
fn combat_particle_attachment_rejects_duplicate_records() {
    let (world, _, _) = fixture();
    let mut baseline = SnapshotBuilder::new()
        .create_world_snapshot(&world)
        .unwrap();
    let rows = &mut baseline
        .lifecycle_footers
        .combat_particle_attachments
        .as_mut()
        .unwrap()
        .rows;
    rows.push(rows[0].clone());
    assert!(decode_and_validate(&baseline).is_err());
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
