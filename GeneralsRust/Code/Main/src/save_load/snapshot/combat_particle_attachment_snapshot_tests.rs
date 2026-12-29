use crate::game_logic::combat_particles::CombatParticleRegistryMainExt;
use crate::game_logic::{CombatParticleKind, GameLogic, ObjectId, Team, ThingTemplate};
use crate::save_load::{SnapshotBuilder, WorldSnapshot};
use generals_sim::combat_particles::{CombatParticleAttachment, CombatParticleSystemEntry};
use glam::Vec3;

fn fixture() -> (GameLogic, u32, CombatParticleAttachment) {
    let mut world = GameLogic::new();
    let mut template = ThingTemplate::new("AttachmentOwner");
    template.set_health(100.0);
    world.definitions.templates.insert(template.name.clone(), template);
    let owner = world
        .create_object("AttachmentOwner", Team::USA, Vec3::new(11.0, 12.0, 13.0))
        .unwrap();
    let id = world.combat_particles_mut().spawn(
        CombatParticleKind::ParticleSysBone,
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
        bone_name: Some("SMOKE01".into()),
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

#[test]
fn combat_particle_attachment_roundtrip_preserves_authored_bone_and_local_pose() {
    let (world, id, expected) = fixture();
    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&world).unwrap();
    let decoded = WorldSnapshot::from_bytes(&snapshot.to_bytes().unwrap()).unwrap();
    let mut restored = GameLogic::new();
    restored.definitions.templates = world.definitions.templates.clone();
    builder.restore_from_snapshot(&decoded, &mut restored).unwrap();

    let entry = restored.combat_particles().get(id).unwrap();
    let attachment = entry.attachment.as_ref().unwrap();
    assert_eq!(attachment, &expected);
    assert_eq!(attachment.local_offset.z.to_bits(), (-0.0f32).to_bits());
    assert_eq!(
        entry.position,
        Vec3::new(91.0, 92.0, 93.0),
        "world XYZ is independent from the saved local attachment"
    );
}

#[test]
fn combat_particle_without_attachment_roundtrips_as_unattached() {
    let (world, _, _) = fixture();
    let mut snapshot = SnapshotBuilder::new().create_world_snapshot(&world).unwrap();
    snapshot.combat_particles.systems[0].attachment = None;
    let decoded = WorldSnapshot::from_bytes(&snapshot.to_bytes().unwrap()).unwrap();
    assert!(decoded.combat_particles.systems[0].attachment.is_none());
}

#[test]
fn malformed_combat_particle_save_leaves_the_receiving_world_unchanged() {
    let (world, _, _) = fixture();
    let (mut receiver, peer_id, peer_attachment) = fixture();
    receiver.set_current_frame(77);
    let builder = SnapshotBuilder::new();
    let changes: [fn(&mut CombatParticleSystemEntry); 6] = [
        |entry| entry.id = 0,
        |entry| entry.active = false,
        |entry| entry.source_object = None,
        |entry| entry.attachment.as_mut().unwrap().owner = ObjectId(0),
        |entry| entry.attachment.as_mut().unwrap().local_offset.x = f32::NAN,
        |entry| entry.attachment.as_mut().unwrap().local_z_rotation = f32::INFINITY,
    ];
    for change in changes {
        let mut corrupt = builder.create_world_snapshot(&world).unwrap();
        change(&mut corrupt.combat_particles.systems[0]);
        assert!(corrupt.to_bytes().is_err());
        let encoded = generals_save::codec::encode(&corrupt).unwrap();
        assert!(WorldSnapshot::from_bytes(&encoded).is_err());
        assert!(builder.restore_from_snapshot(&corrupt, &mut receiver).is_err());
        assert_eq!(receiver.get_current_frame(), 77);
        assert_eq!(
            receiver.combat_particles().get(peer_id).unwrap().attachment.as_ref(),
            Some(&peer_attachment),
        );
    }
    let mut duplicate = builder.create_world_snapshot(&world).unwrap();
    let entries = &mut duplicate.combat_particles.systems;
    entries.push(entries[0].clone());
    assert!(duplicate.to_bytes().is_err());
    assert!(builder.restore_from_snapshot(&duplicate, &mut receiver).is_err());
}

#[test]
fn combat_particle_save_rejects_a_live_attachment_with_a_different_owner() {
    let (mut world, _, _) = fixture();
    let mut particles = world.combat_particles_mut();
    let mut entries = particles.systems_snapshot();
    entries[0].attachment.as_mut().unwrap().owner = ObjectId(u32::MAX);
    let next_id = particles.next_id();
    particles.restore_from_snapshot(next_id, entries).unwrap();
    assert!(SnapshotBuilder::new().create_world_snapshot(&world).is_err());
}
