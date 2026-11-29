//! Persist live GPS Scrambler GrantStealth grow-radius pulse.
//!
//! C++ `GrantStealthBehavior::xfer` (`GrantStealthBehavior.cpp:201-218`)
//! writes v1 UpdateModule base plus `m_radiusParticleSystemID` and
//! `m_currentScanRadius`. Leftover `GrantStealthBehavior::xfer` already
//! writes the particle-system id and `current_scan_radius`. Live GPS is
//! `GameLogic.gps_scramblers` (`HostGpsScrambler`: grow_index, growing,
//! marker_id). Those records were live-only — a mid-GPS save kept already-
//! granted stealth but dropped the remaining grow pulse so units between
//! the current radius and 100wu never received stealth.
//!
//! Append a tagged suffix after the historical v9 contain/producer payload
//! so older decoders ignore the extra bytes. No WorldSnapshot version bump.

use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::host_gps_scrambler::HostGpsScramblerRegistry;
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

const GPSG_MAGIC: &[u8; 4] = b"GPSG";
const GPSG_VERSION: u32 = 1;

/// Schema-77 typed GPS Scrambler registry state. Positional bincode framing is
/// not typed state; location and radius values retain exact IEEE bits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GpsScramblerRecordSnapshot {
    pub next_id: u32,
    pub activations: Vec<GpsScramblerSnapshot>,
    pub activation_count: u32,
    pub grant_count: u32,
    pub grow_pulses: u32,
    pub markers_spawned: u32,
}

/// One typed GPS Scrambler grow-radius activation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct GpsScramblerSnapshot {
    pub id: u32,
    pub player_id: u32,
    pub location_bits: [u32; 3],
    pub radius_bits: u32,
    pub activate_frame: u32,
    pub caster_id: Option<ObjectId>,
    pub grants: u32,
    pub grow_index: u32,
    pub growing: bool,
    pub marker_id: Option<ObjectId>,
}

impl GpsScramblerSnapshot {
    fn location(&self) -> Vec3 {
        Vec3::new(
            f32::from_bits(self.location_bits[0]),
            f32::from_bits(self.location_bits[1]),
            f32::from_bits(self.location_bits[2]),
        )
    }

    fn radius(&self) -> f32 {
        f32::from_bits(self.radius_bits)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct GpsScramblerPersistPayload {
    registry: HostGpsScramblerRegistry,
}

// Mirror of the registry's serde field order. Bincode encodes no field names,
// so this is the exact legacy byte shape while allowing conversion without
// reaching across the owner's private fields.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct GpsScramblerLegacyPayload {
    registry: GpsScramblerLegacyRegistry,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct GpsScramblerLegacyRegistry {
    next_id: u32,
    activations: Vec<GpsScramblerLegacyActivation>,
    activation_count: u32,
    grant_count: u32,
    grow_pulses: u32,
    markers_spawned: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct GpsScramblerLegacyActivation {
    id: u32,
    player_id: u32,
    location: Vec3,
    radius: f32,
    activate_frame: u32,
    caster_id: Option<ObjectId>,
    grants: u32,
    grow_index: u32,
    growing: bool,
    marker_id: Option<ObjectId>,
}

pub fn append_to_lifecycle_tail(bytes: &mut Vec<u8>, game_logic: &GameLogic) {
    let Some(payload) = capture(game_logic) else {
        return;
    };
    if payload.activations.is_empty() && payload.activation_count == 0 {
        return;
    }
    let Ok(encoded) = encode_typed_payload(&payload) else {
        return;
    };
    bytes.extend_from_slice(GPSG_MAGIC);
    append_u32(bytes, GPSG_VERSION);
    append_u32(bytes, encoded.len() as u32);
    bytes.extend_from_slice(&encoded);
}

pub(super) fn apply(
    records: &LifecycleRecords<'_>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    // Fail-closed: a reused GameLogic must not keep pre-load grow pulses.
    game_logic.gps_scramblers.clear();
    let Some(record) = records.get(GPSG_MAGIC) else {
        return Ok(());
    };
    if record.version() != GPSG_VERSION {
        return Err(SaveLoadError::Corrupted(format!(
            "unknown GPSG suffix version {}",
            record.version()
        )));
    }
    let typed = match record.typed_payload() {
        Some(LifecycleRecordPayload::GpsScramblers(payload)) => payload.clone(),
        Some(_) => return Err(corrupted("invalid typed GPS-scrambler representation")),
        None => decode_legacy_payload(record.payload())?,
    };
    validate_typed_payload(&typed)?;
    // Serde can construct the registry owner's private fields. Encoding the
    // validated typed state first keeps one conversion path for typed and
    // detached-legacy input while preserving the exact legacy byte shape.
    let encoded = encode_typed_payload(&typed)?;
    let (payload, used): (GpsScramblerPersistPayload, usize) =
        bincode::serde::decode_from_slice(&encoded, bincode::config::legacy())
            .map_err(corrupted)?;
    if used != encoded.len() {
        return Err(corrupted("typed re-encode length mismatch"));
    }
    game_logic.gps_scramblers = payload.registry;
    Ok(())
}

fn capture(game_logic: &GameLogic) -> Option<GpsScramblerRecordSnapshot> {
    // The registry owns its activation vector and next id privately. Round-
    // tripping the small registry through its existing serde representation
    // captures the exact same state without weakening that ownership boundary.
    let legacy = GpsScramblerPersistPayload {
        registry: game_logic.gps_scramblers.clone(),
    };
    let encoded = bincode_legacy::serialize(&legacy).ok()?;
    decode_legacy_payload(&encoded).ok()
}

/// Re-encode typed state in the exact legacy bincode body used by the
/// positional migration boundary and the direct-Xfer mirror.
pub(super) fn encode_typed_payload(
    payload: &GpsScramblerRecordSnapshot,
) -> SaveLoadResult<Vec<u8>> {
    let legacy = GpsScramblerLegacyPayload {
        registry: GpsScramblerLegacyRegistry {
            next_id: payload.next_id,
            activations: payload
                .activations
                .iter()
                .map(|activation| GpsScramblerLegacyActivation {
                    id: activation.id,
                    player_id: activation.player_id,
                    location: activation.location(),
                    radius: activation.radius(),
                    activate_frame: activation.activate_frame,
                    caster_id: activation.caster_id,
                    grants: activation.grants,
                    grow_index: activation.grow_index,
                    growing: activation.growing,
                    marker_id: activation.marker_id,
                })
                .collect(),
            activation_count: payload.activation_count,
            grant_count: payload.grant_count,
            grow_pulses: payload.grow_pulses,
            markers_spawned: payload.markers_spawned,
        },
    };
    bincode_legacy::serialize(&legacy).map_err(corrupted)
}

/// Decode exact legacy bytes; trailing bytes cannot belong to the registry.
pub(super) fn decode_legacy_payload(payload: &[u8]) -> SaveLoadResult<GpsScramblerRecordSnapshot> {
    let (decoded, used): (GpsScramblerLegacyPayload, usize) =
        bincode::serde::decode_from_slice(payload, bincode::config::legacy()).map_err(corrupted)?;
    if used != payload.len() {
        return Err(corrupted("trailing payload or duplicate frame"));
    }
    Ok(GpsScramblerRecordSnapshot {
        next_id: decoded.registry.next_id,
        activations: decoded
            .registry
            .activations
            .into_iter()
            .map(|activation| GpsScramblerSnapshot {
                id: activation.id,
                player_id: activation.player_id,
                location_bits: [
                    activation.location.x.to_bits(),
                    activation.location.y.to_bits(),
                    activation.location.z.to_bits(),
                ],
                radius_bits: activation.radius.to_bits(),
                activate_frame: activation.activate_frame,
                caster_id: activation.caster_id,
                grants: activation.grants,
                grow_index: activation.grow_index,
                growing: activation.growing,
                marker_id: activation.marker_id,
            })
            .collect(),
        activation_count: decoded.registry.activation_count,
        grant_count: decoded.registry.grant_count,
        grow_pulses: decoded.registry.grow_pulses,
        markers_spawned: decoded.registry.markers_spawned,
    })
}

/// Validate typed shape before any receiving world is mutated.
pub(super) fn validate_typed_payload(payload: &GpsScramblerRecordSnapshot) -> SaveLoadResult<()> {
    let mut seen = HashSet::with_capacity(payload.activations.len());
    for activation in &payload.activations {
        if !seen.insert(activation.id)
            || activation.caster_id.is_some_and(|id| id.0 == 0)
            || activation.marker_id.is_some_and(|id| id.0 == 0)
        {
            return Err(corrupted("invalid or duplicate GPS-scrambler activation"));
        }
        if !activation.location().is_finite()
            || !activation.radius().is_finite()
            || activation.radius() < 0.0
        {
            return Err(corrupted("invalid GPS-scrambler activation state"));
        }
    }
    Ok(())
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("GPS-scrambler continuation: {error}"))
}

fn append_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::host_gps_scrambler::{GPS_SCRAMBLER_START_RADIUS, HostGpsScrambler};

    fn sample_activation(id: u32) -> GpsScramblerSnapshot {
        GpsScramblerSnapshot {
            id,
            player_id: 1,
            location_bits: [80.0f32.to_bits(), 0.0f32.to_bits(), 20.0f32.to_bits()],
            radius_bits: (GPS_SCRAMBLER_START_RADIUS + 30.0).to_bits(),
            activate_frame: 40,
            caster_id: Some(ObjectId(5)),
            grants: 3,
            grow_index: 3,
            growing: true,
            marker_id: Some(ObjectId(9)),
        }
    }

    fn sample_payload() -> GpsScramblerRecordSnapshot {
        GpsScramblerRecordSnapshot {
            next_id: 1,
            activations: vec![sample_activation(0)],
            activation_count: 1,
            grant_count: 3,
            grow_pulses: 1,
            markers_spawned: 1,
        }
    }

    fn seed_source() -> GameLogic {
        let mut source = GameLogic::new();
        let id = source.gps_scramblers.alloc_id();
        source.gps_scramblers.record_activation(HostGpsScrambler {
            id,
            player_id: 1,
            location: Vec3::new(80.0, 0.0, 20.0),
            radius: GPS_SCRAMBLER_START_RADIUS + 30.0,
            activate_frame: 40,
            caster_id: Some(ObjectId(5)),
            grants: 3,
            grow_index: 3,
            growing: true,
            marker_id: Some(ObjectId(9)),
        });
        source.gps_scramblers.record_marker_spawn();
        source.gps_scramblers.record_grow_pulse();
        source
    }

    #[test]
    fn snapshot_round_trips_gps_grow_pulse() {
        let source = seed_source();
        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            LifecycleRecords::from_typed(&snapshot.lifecycle_records)
                .unwrap()
                .get(GPSG_MAGIC)
                .is_some(),
            "GPSG suffix must be appended to lifecycle tail"
        );

        let mut restored = GameLogic::new();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");
        let reg = restored.gps_scramblers();
        assert_eq!(reg.activation_count(), 1);
        assert_eq!(reg.grant_count(), 3);
        let pulse = &reg.activations()[0];
        assert_eq!(pulse.grow_index, 3);
        assert!(pulse.growing);
        assert_eq!(pulse.marker_id, Some(ObjectId(9)));
        assert_eq!(pulse.caster_id, Some(ObjectId(5)));
        assert_eq!(
            pulse.radius.to_bits(),
            (GPS_SCRAMBLER_START_RADIUS + 30.0).to_bits()
        );
    }

    #[test]
    fn absent_suffix_clears_stale_gps_pulses() {
        let mut logic = seed_source();
        apply(&LifecycleRecords::default(), &mut logic).expect("apply");
        assert!(logic.gps_scramblers.activations().is_empty());
        assert_eq!(logic.gps_scramblers.activation_count(), 0);
    }

    #[test]
    fn typed_gps_scrambler_payload_round_trips_exact_legacy_bits() {
        let typed = sample_payload();
        let legacy = GpsScramblerLegacyPayload {
            registry: GpsScramblerLegacyRegistry {
                next_id: 1,
                activations: vec![GpsScramblerLegacyActivation {
                    id: 0,
                    player_id: 1,
                    location: Vec3::new(80.0, 0.0, 20.0),
                    radius: GPS_SCRAMBLER_START_RADIUS + 30.0,
                    activate_frame: 40,
                    caster_id: Some(ObjectId(5)),
                    grants: 3,
                    grow_index: 3,
                    growing: true,
                    marker_id: Some(ObjectId(9)),
                }],
                activation_count: 1,
                grant_count: 3,
                grow_pulses: 1,
                markers_spawned: 1,
            },
        };
        let expected = bincode_legacy::serialize(&legacy).unwrap();
        assert_eq!(encode_typed_payload(&typed).unwrap(), expected);
        assert_eq!(decode_legacy_payload(&expected).unwrap(), typed);
        assert!(decode_legacy_payload(&expected[..expected.len() - 1]).is_err());
        let snapshot = crate::save_load::snapshot::LifecycleRecordSnapshot::gps_scramblers(
            GPSG_VERSION,
            typed,
        );
        let mut legacy_body = GPSG_VERSION.to_le_bytes().to_vec();
        legacy_body.extend_from_slice(&(expected.len() as u32).to_le_bytes());
        legacy_body.extend_from_slice(&expected);
        assert_eq!(snapshot.legacy_body().unwrap(), legacy_body);
    }

    #[test]
    fn legacy_gps_scrambler_payload_rejects_trailing_bytes() {
        let mut trailing = encode_typed_payload(&sample_payload()).unwrap();
        trailing.push(0);
        assert!(decode_legacy_payload(&trailing).is_err());
    }

    #[test]
    fn malformed_typed_gps_scrambler_rejects_before_receiver_mutation() {
        let source = seed_source();
        let builder = super::super::SnapshotBuilder::new();
        let mut snapshot = builder.create_world_snapshot(&source).unwrap();
        let LifecycleRecordPayload::GpsScramblers(payload) = &mut snapshot
            .lifecycle_records
            .gps_scrambler
            .as_mut()
            .unwrap()
            .payload
        else {
            panic!("schema-77 GPSG payload must be typed state");
        };
        payload.activations[0].radius_bits = f32::NAN.to_bits();

        let mut receiving = seed_source();
        receiving.gps_scramblers.clear();
        let error = builder
            .restore_from_snapshot(&snapshot, &mut receiving)
            .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("invalid GPS-scrambler activation state"),
            "{error}"
        );
        assert!(receiving.gps_scramblers.activations().is_empty());
    }

    #[test]
    fn duplicate_typed_gps_scrambler_activation_ids_are_rejected() {
        let mut payload = sample_payload();
        payload.activations.push(sample_activation(0));
        payload.activations[1].caster_id = Some(ObjectId(8));
        let error = validate_typed_payload(&payload).unwrap_err();
        assert!(error.to_string().contains("duplicate"), "{error}");
    }

    #[test]
    fn gps_scrambler_payload_on_wrong_record_is_rejected() {
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot
            .lifecycle_records
            .combat_projectile
            .as_mut()
            .unwrap()
            .payload = LifecycleRecordPayload::GpsScramblers(sample_payload());
        let error = match LifecycleRecords::from_typed(&snapshot.lifecycle_records) {
            Ok(_) => panic!("semantic GPSG payload on CPRJ must be rejected"),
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
