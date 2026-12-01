//! Save host particle attachments without client manager handles.
//! A removed owner can remain attached until the next particle update.
use super::WorldSnapshot;
use super::lifecycle_footers::CombatParticleAttachmentsFooterSnapshot;
use crate::game_logic::combat_particles::CombatParticleAttachment;
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CombatParticleAttachmentRow {
    pub particle_id: u32,
    pub owner: ObjectId,
    pub offset_bits: [u32; 3],
    pub lifetime: Option<u32>,
    pub rotation_bits: u32,
}

fn invalid() -> SaveLoadError {
    SaveLoadError::Corrupted("invalid saved particle attachment".into())
}

pub(super) fn capture(
    world: &GameLogic,
) -> SaveLoadResult<CombatParticleAttachmentsFooterSnapshot> {
    let mut rows = Vec::new();
    for particle in world
        .combat_particles()
        .systems_in_id_order()
        .filter(|particle| particle.active)
    {
        let Some(attachment) = &particle.attachment else {
            continue;
        };
        if particle.source_object != Some(attachment.owner) {
            return Err(invalid());
        }
        rows.push(CombatParticleAttachmentRow {
            particle_id: particle.id,
            owner: attachment.owner,
            offset_bits: attachment.local_offset.to_array().map(f32::to_bits),
            lifetime: attachment.lifetime,
            rotation_bits: attachment.local_z_rotation.to_bits(),
        });
    }
    let saved = CombatParticleAttachmentsFooterSnapshot { rows };
    validate(&saved)?;
    Ok(saved)
}

pub(super) fn validate(saved: &CombatParticleAttachmentsFooterSnapshot) -> SaveLoadResult<()> {
    let mut last_id = 0;
    for row in &saved.rows {
        if row.particle_id <= last_id
            || row.owner.0 == 0
            || row
                .offset_bits
                .iter()
                .any(|&bits| !f32::from_bits(bits).is_finite())
            || !f32::from_bits(row.rotation_bits).is_finite()
        {
            return Err(invalid());
        }
        last_id = row.particle_id;
    }
    Ok(())
}

pub(super) fn decode_and_validate(
    snapshot: &WorldSnapshot,
) -> SaveLoadResult<HashMap<u32, CombatParticleAttachment>> {
    let Some(saved) = &snapshot.lifecycle_footers.combat_particle_attachments else {
        return Ok(HashMap::new());
    };
    validate(saved)?;
    let mut particles = HashMap::with_capacity(snapshot.combat_particles.systems.len());
    for particle in &snapshot.combat_particles.systems {
        if particle.id == 0 || particles.insert(particle.id, particle).is_some() {
            return Err(invalid());
        }
    }
    let mut records = HashMap::with_capacity(saved.rows.len());
    for row in &saved.rows {
        let particle = particles.get(&row.particle_id).ok_or_else(invalid)?;
        if !particle.active || particle.source_object != Some(row.owner) {
            return Err(invalid());
        }
        records.insert(
            row.particle_id,
            CombatParticleAttachment {
                owner: row.owner,
                local_offset: Vec3::from_array(row.offset_bits.map(f32::from_bits)),
                lifetime: row.lifetime,
                local_z_rotation: f32::from_bits(row.rotation_bits),
                bone_name: None,
            },
        );
    }
    Ok(records)
}

#[cfg(test)]
#[path = "combat_particle_attachment_persist_tests.rs"]
mod tests;

#[cfg(all(test, feature = "game_client"))]
#[path = "combat_particle_attachment_owner_tests.rs"]
mod owner_lifecycle_tests;
