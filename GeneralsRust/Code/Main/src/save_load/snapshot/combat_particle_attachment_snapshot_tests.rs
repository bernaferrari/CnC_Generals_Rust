use crate::game_logic::combat_particles::CombatParticleRegistryMainExt;
use crate::game_logic::{CombatParticleKind, GameLogic, ObjectId, Team, ThingTemplate};
use crate::save_load::{SnapshotBuilder, WorldSnapshot};
use generals_sim::combat_particles::{
    CombatParticleAttachment, CombatParticleAttachmentRow, CombatParticleAttachmentsFooterSnapshot,
};
use glam::Vec3;
use std::collections::HashMap;

fn decode_and_validate(
    snapshot: &WorldSnapshot,
) -> Result<HashMap<u32, CombatParticleAttachment>, String> {
    CombatParticleAttachmentsFooterSnapshot::decode_and_validate(
        &snapshot.combat_particles.systems,
        snapshot
            .lifecycle_footers
            .combat_particle_attachments
            .as_ref(),
    )
}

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
    saved
        .iter_mut()
        .find(|entry| entry.id == id)
        .unwrap()
        .attachment = Some(attachment.clone());
    registry
        .restore_from_snapshot(registry.next_id(), saved)
        .unwrap();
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
    let (world, id, expected) = fixture();
    let mut snapshot = SnapshotBuilder::new()
        .create_world_snapshot(&world)
        .unwrap();
    let bytes = snapshot.to_bytes().unwrap();
    let mut restored = crate::save_load::WorldSnapshot::from_bytes(&bytes).unwrap();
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

#[test]
fn combat_particle_world_snapshot_wire_bytes_match_pre_move_golden() {
    use crate::game_logic::CombatParticleSystemEntry;
    use generals_sim::combat_particles::CombatParticleAttachmentRow;
    use std::time::UNIX_EPOCH;

    const GOLDEN_HEX: &str = "000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000010000000000000000011027000001010000001027000000000000000000000000000000000000000000000006000000000000006e6f726d616c0000000000000000000000000100000000000000000000000000000000010000000000000000000000010000000000000000000000000000000000000000000000010000000000000000000000000000000000000000000000010000000000000000000000000000000000000001000000000000000000000000000000000000000000000001000000000000000000000000000000000000000000000008000000010000000000000003000000000000000e00000000000000476f6c64656e5061727469636c650000b6420000b8420000ba42010700000000070000000101130000000c00000000000000476f6c64656e4669726546580900000000000000476f6c64656e4f434c0000803f0000004000004040000000000000000000000000010000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000010000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000e803000000000000000000000101010000000000000000000000000100000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000ffffffff0000000000000000000000000000000000000000000000000000000000000000803f000000000000000000000000000000000000000000000000000000000000000000560e2df2e92631882fdd24c69cc402077d3f359e643bdf6f0100000000000000000000000000000000000000a08601000000000000000000000000000000000000010000803f0000803f0000803f0000803f000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000010000000001000000000000000000010100000000000000030000000700000000002040000050c000000080012d0000000000403f000000";

    let owner = ObjectId(7);
    let attachment = CombatParticleAttachment {
        owner,
        local_offset: Vec3::new(2.5, -3.25, -0.0),
        lifetime: Some(45),
        local_z_rotation: 0.75,
        bone_name: Some("FIRE01".to_string()),
    };
    let mut snapshot = WorldSnapshot::default();
    snapshot.timestamp = UNIX_EPOCH;
    snapshot.combat_particles.next_id = 8;
    snapshot.combat_particles.systems = vec![CombatParticleSystemEntry {
        id: 3,
        kind: CombatParticleKind::DeathExplosion,
        template_name: "GoldenParticle".to_string(),
        position: Vec3::new(91.0, 92.0, 93.0),
        source_object: Some(owner),
        target_object: None,
        spawned_frame: 7,
        active: true,
        client_system_id: Some(19),
        fx_list_name: "GoldenFireFX".to_string(),
        ocl_list_name: "GoldenOCL".to_string(),
        attach_offset: Vec3::new(1.0, 2.0, 3.0),
        attachment: Some(attachment.clone()),
    }];
    snapshot.lifecycle_footers.combat_particle_attachments =
        Some(CombatParticleAttachmentsFooterSnapshot {
            rows: vec![CombatParticleAttachmentRow {
                particle_id: 3,
                owner,
                offset_bits: attachment.local_offset.to_array().map(f32::to_bits),
                lifetime: attachment.lifetime,
                rotation_bits: attachment.local_z_rotation.to_bits(),
            }],
        });
    let bytes = bincode_legacy::serialize(&snapshot).unwrap();
    let golden = hex::decode(GOLDEN_HEX).unwrap();
    assert_eq!(bytes.len(), golden.len(), "wire length drifted");
    assert_eq!(bytes, golden, "wire bytes drifted");
}
