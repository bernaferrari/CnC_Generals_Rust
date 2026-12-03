//! Typed world transfer for callers of the snapshot trait.

use super::{
    ObjectGarrisonOriginalTeamSnapshot, Snapshot, WorldSnapshot, object_module_xfer_persist,
    validate_direct_world_snapshot_version,
};
use crate::save_load::{SaveLoadError, SaveLoadResult, Xfer, XferData, XferMode};
use serde::{Deserialize, Serialize};

const TYPED_WORLD: [u8; 4] = *b"WSNP";

#[derive(Serialize, Deserialize)]
struct TransferCompanions {
    // Schema-119 direct transfers originally repeated these rows after the
    // world body. Keep the slot so those transfers still decode.
    legacy_garrison_rows: Vec<ObjectGarrisonOriginalTeamSnapshot>,
    projectile_team_ids: Vec<Option<u32>>,
    projectileless_weapon_details: Vec<(Option<[f32; 3]>, Option<bool>)>,
}

impl Snapshot for WorldSnapshot {
    fn crc(&mut self, xfer: &mut dyn Xfer) -> SaveLoadResult<()> {
        self.version.xfer(xfer)?;
        self.frame_number.xfer(xfer)?;
        self.random_seed.xfer(xfer)?;
        Ok(())
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> SaveLoadResult<()> {
        if xfer.get_mode() == XferMode::Load {
            let mut version = 0;
            xfer.xfer_u32(&mut version)?;
            validate_direct_world_snapshot_version(version)?;
            let mut tag = [0; 4];
            xfer.xfer_raw(&mut tag)?;
            if tag != TYPED_WORLD {
                return Err(SaveLoadError::Corrupted(
                    "invalid typed world transfer marker".into(),
                ));
            }
            let mut remaining = 0;
            xfer.xfer_u32(&mut remaining)?;
            validate_payload_length(remaining as usize)?;
            let mut payload = Vec::new();
            let mut block = [0; 4096];
            while remaining != 0 {
                let count = (remaining as usize).min(block.len());
                xfer.xfer_raw(&mut block[..count])?;
                payload.extend_from_slice(&block[..count]);
                remaining -= count as u32;
            }
            let (mut snapshot, companions): (WorldSnapshot, TransferCompanions) =
                super::world_codec::decode_exact(&payload)?;
            if !companions.legacy_garrison_rows.is_empty()
                && companions.legacy_garrison_rows.as_slice()
                    != super::garrison_team_identity_persist::rows_from_snapshot(&snapshot)?
            {
                return Err(SaveLoadError::Corrupted(
                    "direct transfer repeats conflicting Garrison Team identities".into(),
                ));
            }
            snapshot
                .pending_combat
                .restore_projectile_team_ids(&companions.projectile_team_ids)
                .map_err(SaveLoadError::Corrupted)?;
            snapshot
                .pending_combat
                .restore_projectileless_weapon_details(&companions.projectileless_weapon_details)
                .map_err(SaveLoadError::Corrupted)?;
            validate_transfer(&snapshot)?;
            *self = snapshot;
        } else {
            validate_transfer(self)?;
            let companions = TransferCompanions {
                legacy_garrison_rows: Vec::new(),
                projectile_team_ids: self.pending_combat.projectile_team_ids(),
                projectileless_weapon_details: self.pending_combat.projectileless_weapon_details(),
            };
            let mut payload = bincode_legacy::serialize(&(&*self, companions))
                .map_err(|error| SaveLoadError::Serialization(error.to_string()))?;
            let mut length = u32::try_from(payload.len())
                .map_err(|error| SaveLoadError::Serialization(error.to_string()))?;
            validate_payload_length(payload.len())?;
            let mut version = self.version;
            let mut tag = TYPED_WORLD;
            xfer.xfer_u32(&mut version)?;
            xfer.xfer_raw(&mut tag)?;
            xfer.xfer_u32(&mut length)?;
            xfer.xfer_raw(&mut payload)?;
        }
        Ok(())
    }

    fn load_post_process(&mut self) -> SaveLoadResult<()> {
        Ok(())
    }
}

fn validate_payload_length(length: usize) -> SaveLoadResult<()> {
    if length > generals_save::MAX_SAVE_BYTES {
        return Err(SaveLoadError::Corrupted(
            "typed world transfer exceeds maximum save size".into(),
        ));
    }
    Ok(())
}

fn validate_transfer(snapshot: &WorldSnapshot) -> SaveLoadResult<()> {
    validate_direct_world_snapshot_version(snapshot.version)?;
    if snapshot.lifecycle_footers.garrison_team_identity.is_none() {
        return Err(SaveLoadError::Corrupted(
            "world transfer is missing its original Garrison Team identity continuation".into(),
        ));
    }
    super::world_codec::validate_decoded_world_snapshot(snapshot)?;
    snapshot.audio_policy.validate()?;
    object_module_xfer_persist::validate_transfer_record(&snapshot.lifecycle_records)
}
