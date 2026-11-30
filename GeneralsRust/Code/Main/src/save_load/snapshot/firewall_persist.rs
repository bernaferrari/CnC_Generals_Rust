//! Persist live Dragon Tank FireWall burn registry.
//!
//! C++ FireWallSegment objects persist via `DeletionUpdate::xfer` `m_dieFrame`
//! plus `FireWeaponUpdate::xfer` weapon + `m_initialDelayFrame`. Leftover
//! `deletion_update.rs` / `fire_weapon_update.rs` already match those tables.
//! Live stores activate/expires/next_tick/segments on `GameLogic.fire_walls`.
//! Restore replaces the live registry and never re-runs `activate`.

use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::host_firewall::HostFireWallRegistry;
use crate::game_logic::{GameLogic, ObjectId, Team};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

const FWAL_MAGIC: &[u8; 4] = b"FWAL";
const FWAL_VERSION: u32 = 1;

/// Schema-79 typed FireWall registry state. All floats retain exact IEEE bits;
/// positional bincode framing is migration representation, not typed state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FireWallRecordSnapshot {
    pub next_id: u32,
    pub active: Vec<FireWallSnapshot>,
    pub activations: u32,
    pub upgraded_activations: u32,
    pub crawl_steps: u32,
    pub expirations: u32,
    pub total_damage_applied_bits: u32,
    pub damage_applications: u32,
    pub objects_destroyed: u32,
    pub segments_spawned: u32,
}

impl FireWallRecordSnapshot {
    fn total_damage_applied(&self) -> f32 {
        f32::from_bits(self.total_damage_applied_bits)
    }
}

/// One typed FireWall activation row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FireWallSnapshot {
    pub id: u32,
    pub source_object: ObjectId,
    pub source_team: Team,
    pub upgraded: bool,
    pub dir_x_bits: u32,
    pub dir_z_bits: u32,
    pub target_position_bits: [u32; 3],
    pub activate_frame: u32,
    pub expires_frame: u32,
    pub next_tick_frame: u32,
    pub segments: Vec<FireWallSegmentSnapshot>,
    pub total_damage_applied_bits: u32,
    pub damage_applications: u32,
    pub objects_destroyed: u32,
}

impl FireWallSnapshot {
    fn target_position(&self) -> Vec3 {
        Vec3::new(
            f32::from_bits(self.target_position_bits[0]),
            f32::from_bits(self.target_position_bits[1]),
            f32::from_bits(self.target_position_bits[2]),
        )
    }

    fn total_damage_applied(&self) -> f32 {
        f32::from_bits(self.total_damage_applied_bits)
    }
}

/// One typed FireWall damage-segment row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FireWallSegmentSnapshot {
    pub position_bits: [u32; 3],
    pub radius_bits: u32,
}

impl FireWallSegmentSnapshot {
    fn position(&self) -> Vec3 {
        Vec3::new(
            f32::from_bits(self.position_bits[0]),
            f32::from_bits(self.position_bits[1]),
            f32::from_bits(self.position_bits[2]),
        )
    }

    fn radius(&self) -> f32 {
        f32::from_bits(self.radius_bits)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct FireWallPersistPayload {
    registry: HostFireWallRegistry,
}

// Exact serde-order mirror of the private registry owner. Bincode carries no
// field names, so this is the legacy byte shape used for conversion.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct FireWallLegacyPayload {
    registry: FireWallLegacyRegistry,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct FireWallLegacyRegistry {
    next_id: u32,
    active: Vec<FireWallLegacyWall>,
    activations: u32,
    upgraded_activations: u32,
    crawl_steps: u32,
    expirations: u32,
    total_damage_applied: f32,
    damage_applications: u32,
    objects_destroyed: u32,
    segments_spawned: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct FireWallLegacyWall {
    id: u32,
    source_object: ObjectId,
    source_team: Team,
    upgraded: bool,
    dir_x: f32,
    dir_z: f32,
    target_position: Vec3,
    activate_frame: u32,
    expires_frame: u32,
    next_tick_frame: u32,
    segments: Vec<FireWallLegacySegment>,
    total_damage_applied: f32,
    damage_applications: u32,
    objects_destroyed: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct FireWallLegacySegment {
    position: Vec3,
    radius: f32,
}

pub fn append_to_lifecycle_tail(bytes: &mut Vec<u8>, game_logic: &GameLogic) {
    let Some(payload) = capture(game_logic) else {
        return;
    };
    if payload.active.is_empty() && payload.activations == 0 {
        return;
    }
    let Ok(encoded) = encode_typed_payload(&payload) else {
        return;
    };
    bytes.extend_from_slice(FWAL_MAGIC);
    append_u32(bytes, FWAL_VERSION);
    append_u32(bytes, encoded.len() as u32);
    bytes.extend_from_slice(&encoded);
}

pub(super) fn apply(
    records: &LifecycleRecords<'_>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    game_logic.fire_walls.clear();
    let Some(record) = records.get(FWAL_MAGIC) else {
        return Ok(());
    };
    if record.version() != FWAL_VERSION {
        return Err(SaveLoadError::Corrupted(format!(
            "unknown FWAL suffix version {}",
            record.version()
        )));
    }
    let typed = match record.typed_payload() {
        Some(LifecycleRecordPayload::FireWalls(payload)) => payload.clone(),
        Some(_) => return Err(corrupted("invalid typed firewall representation")),
        None => decode_legacy_payload(record.payload())?,
    };
    validate_typed_payload(&typed)?;
    let encoded = encode_typed_payload(&typed)?;
    let (payload, used): (FireWallPersistPayload, usize) =
        bincode::serde::decode_from_slice(&encoded, bincode::config::legacy())
            .map_err(corrupted)?;
    if used != encoded.len() {
        return Err(corrupted("typed re-encode length mismatch"));
    }
    game_logic.fire_walls = payload.registry;
    Ok(())
}

fn capture(game_logic: &GameLogic) -> Option<FireWallRecordSnapshot> {
    let legacy = FireWallPersistPayload {
        registry: game_logic.fire_walls.clone(),
    };
    let encoded = bincode_legacy::serialize(&legacy).ok()?;
    decode_legacy_payload(&encoded).ok()
}

/// Re-encode typed state in the exact legacy bincode body used by positional
/// migration and the direct-Xfer mirror.
pub(super) fn encode_typed_payload(payload: &FireWallRecordSnapshot) -> SaveLoadResult<Vec<u8>> {
    let legacy = FireWallLegacyPayload {
        registry: FireWallLegacyRegistry {
            next_id: payload.next_id,
            active: payload.active.iter().map(legacy_wall).collect(),
            activations: payload.activations,
            upgraded_activations: payload.upgraded_activations,
            crawl_steps: payload.crawl_steps,
            expirations: payload.expirations,
            total_damage_applied: payload.total_damage_applied(),
            damage_applications: payload.damage_applications,
            objects_destroyed: payload.objects_destroyed,
            segments_spawned: payload.segments_spawned,
        },
    };
    bincode_legacy::serialize(&legacy).map_err(corrupted)
}

/// Decode exact legacy bytes; trailing bytes cannot belong to the registry.
pub(super) fn decode_legacy_payload(payload: &[u8]) -> SaveLoadResult<FireWallRecordSnapshot> {
    let (decoded, used): (FireWallLegacyPayload, usize) =
        bincode::serde::decode_from_slice(payload, bincode::config::legacy()).map_err(corrupted)?;
    if used != payload.len() {
        return Err(corrupted("trailing payload or duplicate frame"));
    }
    Ok(FireWallRecordSnapshot {
        next_id: decoded.registry.next_id,
        active: decoded
            .registry
            .active
            .into_iter()
            .map(typed_wall)
            .collect(),
        activations: decoded.registry.activations,
        upgraded_activations: decoded.registry.upgraded_activations,
        crawl_steps: decoded.registry.crawl_steps,
        expirations: decoded.registry.expirations,
        total_damage_applied_bits: decoded.registry.total_damage_applied.to_bits(),
        damage_applications: decoded.registry.damage_applications,
        objects_destroyed: decoded.registry.objects_destroyed,
        segments_spawned: decoded.registry.segments_spawned,
    })
}

/// Validate typed shape before any receiving world is mutated.
pub(super) fn validate_typed_payload(payload: &FireWallRecordSnapshot) -> SaveLoadResult<()> {
    if !payload.total_damage_applied().is_finite() || payload.total_damage_applied() < 0.0 {
        return Err(corrupted("invalid firewall damage total"));
    }
    let mut seen = HashSet::with_capacity(payload.active.len());
    for wall in &payload.active {
        if wall.source_object.0 == 0 || !seen.insert(wall.id) {
            return Err(corrupted("invalid or duplicate firewall row"));
        }
        if !f32::from_bits(wall.dir_x_bits).is_finite()
            || !f32::from_bits(wall.dir_z_bits).is_finite()
            || !wall.target_position().is_finite()
            || !wall.total_damage_applied().is_finite()
            || wall.total_damage_applied() < 0.0
            || wall.expires_frame < wall.activate_frame
        {
            return Err(corrupted("invalid firewall row state"));
        }
        for segment in &wall.segments {
            if !segment.position().is_finite()
                || !segment.radius().is_finite()
                || segment.radius() < 0.0
            {
                return Err(corrupted("invalid firewall segment state"));
            }
        }
    }
    Ok(())
}

fn legacy_wall(wall: &FireWallSnapshot) -> FireWallLegacyWall {
    FireWallLegacyWall {
        id: wall.id,
        source_object: wall.source_object,
        source_team: wall.source_team,
        upgraded: wall.upgraded,
        dir_x: f32::from_bits(wall.dir_x_bits),
        dir_z: f32::from_bits(wall.dir_z_bits),
        target_position: wall.target_position(),
        activate_frame: wall.activate_frame,
        expires_frame: wall.expires_frame,
        next_tick_frame: wall.next_tick_frame,
        segments: wall
            .segments
            .iter()
            .map(|segment| FireWallLegacySegment {
                position: segment.position(),
                radius: segment.radius(),
            })
            .collect(),
        total_damage_applied: wall.total_damage_applied(),
        damage_applications: wall.damage_applications,
        objects_destroyed: wall.objects_destroyed,
    }
}

fn typed_wall(wall: FireWallLegacyWall) -> FireWallSnapshot {
    FireWallSnapshot {
        id: wall.id,
        source_object: wall.source_object,
        source_team: wall.source_team,
        upgraded: wall.upgraded,
        dir_x_bits: wall.dir_x.to_bits(),
        dir_z_bits: wall.dir_z.to_bits(),
        target_position_bits: [
            wall.target_position.x.to_bits(),
            wall.target_position.y.to_bits(),
            wall.target_position.z.to_bits(),
        ],
        activate_frame: wall.activate_frame,
        expires_frame: wall.expires_frame,
        next_tick_frame: wall.next_tick_frame,
        segments: wall
            .segments
            .into_iter()
            .map(|segment| FireWallSegmentSnapshot {
                position_bits: [
                    segment.position.x.to_bits(),
                    segment.position.y.to_bits(),
                    segment.position.z.to_bits(),
                ],
                radius_bits: segment.radius.to_bits(),
            })
            .collect(),
        total_damage_applied_bits: wall.total_damage_applied.to_bits(),
        damage_applications: wall.damage_applications,
        objects_destroyed: wall.objects_destroyed,
    }
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("firewall continuation: {error}"))
}

fn append_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_payload() -> FireWallRecordSnapshot {
        FireWallRecordSnapshot {
            next_id: 1,
            active: vec![FireWallSnapshot {
                id: 0,
                source_object: ObjectId(1),
                source_team: Team::China,
                upgraded: false,
                dir_x_bits: 1.0f32.to_bits(),
                dir_z_bits: 0.0f32.to_bits(),
                target_position_bits: [80.0f32.to_bits(), 0.0f32.to_bits(), 0.0f32.to_bits()],
                activate_frame: 5,
                expires_frame: 125,
                next_tick_frame: 5,
                segments: vec![FireWallSegmentSnapshot {
                    position_bits: [20.0f32.to_bits(), 0.0f32.to_bits(), 0.0f32.to_bits()],
                    radius_bits: 10.0f32.to_bits(),
                }],
                total_damage_applied_bits: 4.0f32.to_bits(),
                damage_applications: 1,
                objects_destroyed: 0,
            }],
            activations: 1,
            upgraded_activations: 0,
            crawl_steps: 0,
            expirations: 0,
            total_damage_applied_bits: 4.0f32.to_bits(),
            damage_applications: 1,
            objects_destroyed: 0,
            segments_spawned: 1,
        }
    }

    fn seed_source() -> GameLogic {
        let mut source = GameLogic::new();
        source.fire_walls.activate(
            ObjectId(1),
            Team::China,
            Vec3::ZERO,
            Vec3::new(80.0, 0.0, 0.0),
            5,
            false,
        );
        source
    }

    #[test]
    fn snapshot_round_trips_firewall() {
        let source = seed_source();
        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            LifecycleRecords::from_typed(&snapshot.lifecycle_records)
                .unwrap()
                .get(FWAL_MAGIC)
                .is_some()
        );
        let mut restored = GameLogic::new();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");
        assert_eq!(restored.fire_walls.active_count(), 1);
        let wall = &restored.fire_walls.active_walls()[0];
        assert_eq!(wall.activate_frame, 5);
        assert_eq!(wall.expires_frame, 125);
        assert!(!wall.segments.is_empty());
    }

    #[test]
    fn absent_suffix_clears_stale_firewall() {
        let mut logic = seed_source();
        apply(&LifecycleRecords::default(), &mut logic).expect("apply");
        assert_eq!(logic.fire_walls.active_count(), 0);
    }

    #[test]
    fn typed_firewall_payload_round_trips_exact_legacy_bits() {
        let typed = sample_payload();
        let expected = encode_typed_payload(&typed).unwrap();
        assert_eq!(decode_legacy_payload(&expected).unwrap(), typed);
        assert!(decode_legacy_payload(&expected[..expected.len() - 1]).is_err());
        let snapshot =
            crate::save_load::snapshot::LifecycleRecordSnapshot::fire_walls(FWAL_VERSION, typed);
        let mut legacy_body = FWAL_VERSION.to_le_bytes().to_vec();
        legacy_body.extend_from_slice(&(expected.len() as u32).to_le_bytes());
        legacy_body.extend_from_slice(&expected);
        assert_eq!(snapshot.legacy_body().unwrap(), legacy_body);
    }

    #[test]
    fn legacy_firewall_payload_rejects_trailing_bytes() {
        let mut trailing = encode_typed_payload(&sample_payload()).unwrap();
        trailing.push(0);
        assert!(decode_legacy_payload(&trailing).is_err());
    }

    #[test]
    fn malformed_typed_firewall_rejects_before_receiver_mutation() {
        let source = seed_source();
        let builder = super::super::SnapshotBuilder::new();
        let mut snapshot = builder.create_world_snapshot(&source).unwrap();
        let LifecycleRecordPayload::FireWalls(payload) = &mut snapshot
            .lifecycle_records
            .firewall
            .as_mut()
            .unwrap()
            .payload
        else {
            panic!("schema-79 FWAL payload must be typed state");
        };
        payload.active[0].target_position_bits[0] = f32::NAN.to_bits();
        let mut receiving = seed_source();
        receiving.fire_walls.active_walls()[0].source_object;
        let error = builder
            .restore_from_snapshot(&snapshot, &mut receiving)
            .unwrap_err();
        assert!(
            error.to_string().contains("invalid firewall row state"),
            "{error}"
        );
        assert_eq!(receiving.fire_walls.active_count(), 1);
    }

    #[test]
    fn duplicate_typed_firewall_ids_are_rejected() {
        let mut payload = sample_payload();
        let duplicate = payload.active[0].clone();
        payload.active.push(duplicate);
        let error = validate_typed_payload(&payload).unwrap_err();
        assert!(error.to_string().contains("duplicate"), "{error}");
    }

    #[test]
    fn firewall_payload_on_wrong_record_is_rejected() {
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot
            .lifecycle_records
            .combat_projectile
            .as_mut()
            .unwrap()
            .payload = LifecycleRecordPayload::FireWalls(sample_payload());
        let error = match LifecycleRecords::from_typed(&snapshot.lifecycle_records) {
            Ok(_) => panic!("semantic FWAL payload on CPRJ must be rejected"),
            Err(error) => error,
        };
        assert!(
            error
                .to_string()
                .contains("semantic payload on the wrong record"),
            "{error}"
        );
    }
}
