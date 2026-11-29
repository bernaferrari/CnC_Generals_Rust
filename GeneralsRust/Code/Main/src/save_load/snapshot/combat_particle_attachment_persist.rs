//! Native continuation for host particle attachment descriptors. The historical
//! positional registry entry stays unchanged; no client manager token is saved.
//! Original ParticleSys.cpp2395 transfers the raw attachment ObjectID. An owner
//! physically removed since the preceding particle update remains a valid pending
//! descriptor until the NEXT admitted update detaches/destroys it (1877-1904).
//! Capture is immutable and never performs that lifecycle update early.
use super::WorldSnapshot;
use crate::game_logic::combat_particles::CombatParticleAttachment;
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use glam::Vec3;
use std::collections::{HashMap, HashSet};

const MAGIC: &[u8; 4] = b"CPAT";
const RECORD_BYTES: usize = 32;
fn invalid() -> SaveLoadError {
    SaveLoadError::Corrupted("invalid CPAT particle attachments".into())
}

pub(super) fn append(bytes: &mut Vec<u8>, world: &GameLogic) -> SaveLoadResult<()> {
    let records = world
        .combat_particles()
        .systems_in_id_order()
        .filter(|entry| entry.active && entry.attachment.is_some())
        .collect::<Vec<_>>();
    let count = u32::try_from(records.len()).map_err(|_| invalid())?;
    let length = count
        .checked_mul(RECORD_BYTES as u32)
        .and_then(|n| n.checked_add(4))
        .ok_or_else(invalid)?;
    let mut payload = Vec::with_capacity(length as usize);
    payload.extend_from_slice(&count.to_le_bytes());
    for entry in records {
        let value = entry.attachment.as_ref().unwrap();
        if entry.id == 0
            || value.owner.0 == 0
            || entry.source_object != Some(value.owner)
            || !value.local_offset.is_finite()
            || !value.local_z_rotation.is_finite()
        {
            return Err(SaveLoadError::Corrupted(format!(
                "invalid CPAT particle attachments: live particle={} kind={:?} template={:?} owner={} present={} offset={:?} rotation={} active={}",
                entry.id,
                entry.kind,
                entry.template_name,
                value.owner.0,
                world.host_object(value.owner).is_some(),
                value.local_offset,
                value.local_z_rotation,
                entry.active,
            )));
        }
        for word in [
            entry.id,
            value.owner.0,
            value.local_offset.x.to_bits(),
            value.local_offset.y.to_bits(),
            value.local_offset.z.to_bits(),
            u32::from(value.lifetime.is_some()),
            value.lifetime.unwrap_or(0),
            value.local_z_rotation.to_bits(),
        ] {
            payload.extend_from_slice(&word.to_le_bytes());
        }
    }
    bytes.extend_from_slice(&payload);
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&length.to_le_bytes());
    bytes.extend_from_slice(MAGIC);
    Ok(())
}

fn decode_rows(payload: &[u8]) -> SaveLoadResult<Vec<(u32, CombatParticleAttachment)>> {
    if payload.len() < 4 {
        return Err(invalid());
    }
    let read = |offset: usize| u32::from_le_bytes(payload[offset..offset + 4].try_into().unwrap());
    let count = read(0) as usize;
    if count
        .checked_mul(RECORD_BYTES)
        .and_then(|n| n.checked_add(4))
        != Some(payload.len())
    {
        return Err(invalid());
    }
    let mut rows = Vec::with_capacity(count);
    for index in 0..count {
        let offset = 4 + index * RECORD_BYTES;
        let id = read(offset);
        let owner = ObjectId(read(offset + 4));
        let local_offset = Vec3::new(
            f32::from_bits(read(offset + 8)),
            f32::from_bits(read(offset + 12)),
            f32::from_bits(read(offset + 16)),
        );
        let has_lifetime = read(offset + 20);
        let lifetime = read(offset + 24);
        let local_z_rotation = f32::from_bits(read(offset + 28));
        if id == 0
            || owner.0 == 0
            || !local_offset.is_finite()
            || !local_z_rotation.is_finite()
            || has_lifetime > 1
            || (has_lifetime == 0 && lifetime != 0)
            || rows.iter().any(|(existing, _)| *existing == id)
        {
            return Err(invalid());
        }
        rows.push((
            id,
            CombatParticleAttachment {
                owner,
                local_offset,
                lifetime: (has_lifetime == 1).then_some(lifetime),
                local_z_rotation,
                bone_name: None,
            },
        ));
    }
    Ok(rows)
}

/// Validate the schema-66 typed representation before restore. The payload
/// remains the module-owned CPAT row capsule; only the tag, length, and byte
/// position are removed from wire state.
pub(super) fn validate_typed_capsule(frame_version: u32, payload: &[u8]) -> SaveLoadResult<()> {
    if frame_version != 1 {
        return Err(invalid());
    }
    decode_rows(payload).map(|_| ())
}

fn payload_from_snapshot(snapshot: &WorldSnapshot) -> SaveLoadResult<Option<&[u8]>> {
    let footers = super::lifecycle_records::LifecycleFooters::parse(&snapshot.lifecycle_tail)?;
    let legacy = footers.get(MAGIC);
    if let Some(typed) = snapshot
        .lifecycle_footers
        .combat_particle_attachments
        .as_ref()
    {
        if legacy.is_some() {
            return Err(SaveLoadError::Serialization(
                "duplicate legacy and typed particle attachment footer".to_string(),
            ));
        }
        super::lifecycle_footers::validate_combat_particle_attachments(typed)?;
        return Ok(Some(&typed.payload));
    }
    Ok(legacy.map(|footer| footer.payload))
}

pub(super) fn decode_and_validate(
    snapshot: &WorldSnapshot,
) -> SaveLoadResult<HashMap<u32, CombatParticleAttachment>> {
    let mut records = HashMap::new();
    let Some(payload) = payload_from_snapshot(snapshot)? else {
        return Ok(records);
    };
    let rows = decode_rows(payload)?;
    let mut ids = HashSet::new();
    for entry in &snapshot.combat_particles.systems {
        if entry.id == 0 || !ids.insert(entry.id) {
            return Err(invalid());
        }
    }
    for (id, value) in rows {
        if !ids.contains(&id)
            || !snapshot
                .combat_particles
                .systems
                .iter()
                .any(|entry| entry.id == id && entry.source_object == Some(value.owner))
            || !snapshot
                .combat_particles
                .systems
                .iter()
                .any(|entry| entry.id == id && entry.active)
        {
            return Err(invalid());
        }
        records.insert(id, value);
    }
    Ok(records)
}

#[cfg(test)]
#[path = "combat_particle_attachment_persist_tests.rs"]
mod tests;

#[cfg(all(test, feature = "game_client"))]
#[path = "combat_particle_attachment_owner_tests.rs"]
mod owner_lifecycle_tests;
