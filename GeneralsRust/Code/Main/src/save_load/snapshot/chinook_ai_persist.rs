//! Persist ChinookAI flight status + combat-drop (C++ ChinookAIUpdate).
//!
//! C++ `ChinookAIUpdate::xfer` v2 (`ChinookAIUpdate.cpp:1338-1361`) writes
//! SupplyTruckAI base, pending command, `m_flightStatus`,
//! `m_airfieldForHealing`, and `m_originalPos`. A Chinook mid combat-drop,
//! landing, or evac-pending takeoff keeps that pose after load. Live
//! `Object.chinook_ai` was left `None` on restore — only Listening Outpost
//! was reinstalled — so a mid-drop Chinook lost ropes/stagger and the next
//! combat-drop started from Flying.
//!
//! CHNK v3 stores flight continuation. Carried boxes are in the actor inventory.

use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use generals_sim::chinook::{ChinookAi, ChinookAiState, ChinookFlightStatus};
use serde::{Deserialize, Serialize};

const CHNK_MAGIC: &[u8; 4] = b"CHNK";
const CHNK_VERSION: u32 = 3;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct ChinookAiPersistPayload {
    objects: Vec<ObjectChinookAiPersist>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ObjectChinookAiPersist {
    object_id: u32,
    combat: bool,
    ai: ChinookAi,
}

pub fn append_to_lifecycle_tail(bytes: &mut Vec<u8>, game_logic: &GameLogic) {
    let payload = capture(game_logic);
    if payload.objects.is_empty() {
        return;
    }
    let Ok(encoded) = bincode_legacy::serialize(&payload) else {
        return;
    };
    bytes.extend_from_slice(CHNK_MAGIC);
    append_u32(bytes, CHNK_VERSION);
    append_u32(bytes, encoded.len() as u32);
    bytes.extend_from_slice(&encoded);
}

pub(super) fn apply(
    records: &LifecycleRecords<'_>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    let Some(record) = records.get(CHNK_MAGIC) else {
        let object_ids: Vec<_> = game_logic
            .host_objects()
            .registered_keys()
            .copied()
            .collect();
        for id in object_ids {
            if let Some(object) = game_logic.host_object_mut(id) {
                object.chinook_ai = None;
                object.is_combat_chinook_transport = false;
            }
        }
        return Ok(());
    };
    let payload: ChinookAiPersistPayload = match record.typed_payload() {
        Some(LifecycleRecordPayload::ChinookAis(row)) => {
            if record.version() != CHNK_VERSION {
                return Err(corrupted("invalid typed ChinookAI version"));
            }
            let encoded = encode_typed_payload(row)?;
            let (payload, used): (ChinookAiPersistPayload, usize) =
                bincode::serde::decode_from_slice(&encoded, bincode::config::legacy())
                    .map_err(corrupted)?;
            if used != encoded.len() {
                return Err(corrupted("trailing payload or duplicate frame"));
            }
            payload
        }
        Some(_) => return Err(corrupted("invalid typed ChinookAI representation")),
        None => record.decode(CHNK_VERSION)?,
    };
    apply_payload(game_logic, payload);
    Ok(())
}

/// Schema-96 typed ChinookAI continuation. Positional bincode framing and
/// f32 representation are not wire state; finite floats retain exact IEEE bits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ChinookAiRecordSnapshot {
    pub objects: Vec<ChinookAiObjectSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChinookAiObjectSnapshot {
    pub object_id: u32,
    pub combat: bool,
    pub ai: ChinookAiStateSnapshot,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ChinookAiStateSnapshot {
    pub flight_status: ChinookFlightStatus,
    pub state: ChinookAiState,
    pub pos_bits: [u32; 3],
    pub dest_bits: [u32; 3],
    pub original_pos_bits: [u32; 3],
    pub preferred_height_bits: u32,
    pub min_drop_height_bits: u32,
    pub rappel_speed_bits: u32,
    pub layer_is_ground: bool,
    pub pad_search_applied: bool,
    pub rider8: bool,
    pub destroyed: bool,
    pub healee: bool,
    pub airfield_id: Option<u32>,
    pub parent_idle: bool,
    pub wanting_enter_or_exit: bool,
    pub kind_of_can_attack: bool,
    pub passengers_allowed_to_fire: bool,
    pub combat_drop_dest_z_bits: u32,
    pub move_to_bldg_old_preferred_bits: u32,
    pub contained_count: u32,
    pub map_lo_bits: [u32; 2],
    pub map_hi_bits: [u32; 2],
    pub combat_drop_next_release_frame: u32,
    pub combat_drop_releases: u32,
    pub combat_drop_target: Option<u32>,
    pub pending_evac_dest_bits: Option<[u32; 3]>,
    pub pending_evac_and_exit: bool,
    pub pending_ai_idle: bool,
    pub rappel_into_jobs: Vec<ChinookRappelJobSnapshot>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChinookRappelJobSnapshot {
    pub rappeller: u32,
    pub building: Option<u32>,
    pub dest_y_bits: u32,
}

#[derive(Serialize, Deserialize)]
struct LegacyChinookAiPersistPayload {
    objects: Vec<LegacyObjectChinookAiPersist>,
}

#[derive(Serialize, Deserialize)]
struct LegacyObjectChinookAiPersist {
    object_id: u32,
    combat: bool,
    ai: LegacyChinookAi,
}

#[derive(Serialize, Deserialize)]
struct LegacyChinookAi {
    flight_status: ChinookFlightStatus,
    state: ChinookAiState,
    pos: [f32; 3],
    dest: [f32; 3],
    original_pos: [f32; 3],
    preferred_height: f32,
    min_drop_height: f32,
    rappel_speed: f32,
    layer_is_ground: bool,
    pad_search_applied: bool,
    rider8: bool,
    destroyed: bool,
    healee: bool,
    airfield_id: Option<u32>,
    parent_idle: bool,
    wanting_enter_or_exit: bool,
    kind_of_can_attack: bool,
    passengers_allowed_to_fire: bool,
    combat_drop_dest_z: f32,
    move_to_bldg_old_preferred: f32,
    contained_count: u32,
    map_lo: [f32; 2],
    map_hi: [f32; 2],
    combat_drop_next_release_frame: u32,
    combat_drop_releases: u32,
    combat_drop_target: Option<u32>,
    pending_evac_dest: Option<[f32; 3]>,
    pending_evac_and_exit: bool,
    pending_ai_idle: bool,
    rappel_into_jobs: Vec<LegacyRappelJob>,
}

#[derive(Serialize, Deserialize)]
struct LegacyRappelJob {
    rappeller: u32,
    building: Option<u32>,
    dest_y: f32,
}

pub(crate) fn encode_typed_payload(row: &ChinookAiRecordSnapshot) -> SaveLoadResult<Vec<u8>> {
    validate_typed_payload(row)?;
    let legacy = typed_to_legacy(row);
    bincode_legacy::serialize(&legacy).map_err(corrupted)
}

pub(crate) fn decode_legacy_payload(bytes: &[u8]) -> SaveLoadResult<ChinookAiRecordSnapshot> {
    let (legacy, used): (LegacyChinookAiPersistPayload, usize) =
        bincode::serde::decode_from_slice(bytes, bincode::config::legacy()).map_err(corrupted)?;
    if used != bytes.len() {
        return Err(corrupted("trailing payload or duplicate frame"));
    }
    let row = legacy_to_typed(legacy);
    validate_typed_payload(&row)?;
    Ok(row)
}

pub(crate) fn validate_typed_payload(row: &ChinookAiRecordSnapshot) -> SaveLoadResult<()> {
    let mut seen = std::collections::HashSet::new();
    for object in &row.objects {
        if object.object_id == 0 || !seen.insert(object.object_id) {
            return Err(corrupted("invalid or duplicate ChinookAI object row"));
        }
        let ai = &object.ai;
        let mut scalar_bits = vec![
            ai.preferred_height_bits,
            ai.min_drop_height_bits,
            ai.rappel_speed_bits,
            ai.combat_drop_dest_z_bits,
            ai.move_to_bldg_old_preferred_bits,
        ];
        scalar_bits.extend(ai.pos_bits);
        scalar_bits.extend(ai.dest_bits);
        scalar_bits.extend(ai.original_pos_bits);
        scalar_bits.extend(ai.map_lo_bits);
        scalar_bits.extend(ai.map_hi_bits);
        if let Some(dest) = ai.pending_evac_dest_bits {
            scalar_bits.extend(dest);
        }
        if scalar_bits
            .iter()
            .any(|bits| !f32::from_bits(*bits).is_finite())
        {
            return Err(corrupted("non-finite ChinookAI floating-point state"));
        }
        if ai.pending_ai_idle && (ai.pending_evac_dest_bits.is_some() || ai.pending_evac_and_exit) {
            return Err(corrupted("conflicting ChinookAI pending commands"));
        }
        if ai.airfield_id == Some(0) || ai.combat_drop_target == Some(0) {
            return Err(corrupted("invalid ChinookAI object reference"));
        }
        let mut rappellers = std::collections::HashSet::new();
        for job in &ai.rappel_into_jobs {
            if job.rappeller == 0 || job.building == Some(0) || !rappellers.insert(job.rappeller) {
                return Err(corrupted("invalid or duplicate rappel job"));
            }
            if !f32::from_bits(job.dest_y_bits).is_finite() {
                return Err(corrupted("non-finite rappel destination"));
            }
        }
    }
    Ok(())
}

fn legacy_to_typed(legacy: LegacyChinookAiPersistPayload) -> ChinookAiRecordSnapshot {
    ChinookAiRecordSnapshot {
        objects: legacy
            .objects
            .into_iter()
            .map(|object| ChinookAiObjectSnapshot {
                object_id: object.object_id,
                combat: object.combat,
                ai: ai_to_typed(object.ai),
            })
            .collect(),
    }
}

fn typed_to_legacy(row: &ChinookAiRecordSnapshot) -> LegacyChinookAiPersistPayload {
    LegacyChinookAiPersistPayload {
        objects: row
            .objects
            .iter()
            .map(|object| LegacyObjectChinookAiPersist {
                object_id: object.object_id,
                combat: object.combat,
                ai: ai_to_legacy(&object.ai),
            })
            .collect(),
    }
}

fn ai_to_typed(ai: LegacyChinookAi) -> ChinookAiStateSnapshot {
    ChinookAiStateSnapshot {
        flight_status: ai.flight_status,
        state: ai.state,
        pos_bits: bits3(ai.pos),
        dest_bits: bits3(ai.dest),
        original_pos_bits: bits3(ai.original_pos),
        preferred_height_bits: ai.preferred_height.to_bits(),
        min_drop_height_bits: ai.min_drop_height.to_bits(),
        rappel_speed_bits: ai.rappel_speed.to_bits(),
        layer_is_ground: ai.layer_is_ground,
        pad_search_applied: ai.pad_search_applied,
        rider8: ai.rider8,
        destroyed: ai.destroyed,
        healee: ai.healee,
        airfield_id: ai.airfield_id,
        parent_idle: ai.parent_idle,
        wanting_enter_or_exit: ai.wanting_enter_or_exit,
        kind_of_can_attack: ai.kind_of_can_attack,
        passengers_allowed_to_fire: ai.passengers_allowed_to_fire,
        combat_drop_dest_z_bits: ai.combat_drop_dest_z.to_bits(),
        move_to_bldg_old_preferred_bits: ai.move_to_bldg_old_preferred.to_bits(),
        contained_count: ai.contained_count,
        map_lo_bits: bits2(ai.map_lo),
        map_hi_bits: bits2(ai.map_hi),
        combat_drop_next_release_frame: ai.combat_drop_next_release_frame,
        combat_drop_releases: ai.combat_drop_releases,
        combat_drop_target: ai.combat_drop_target,
        pending_evac_dest_bits: ai.pending_evac_dest.map(bits3),
        pending_evac_and_exit: ai.pending_evac_and_exit,
        pending_ai_idle: ai.pending_ai_idle,
        rappel_into_jobs: ai
            .rappel_into_jobs
            .into_iter()
            .map(|job| ChinookRappelJobSnapshot {
                rappeller: job.rappeller,
                building: job.building,
                dest_y_bits: job.dest_y.to_bits(),
            })
            .collect(),
    }
}

fn ai_to_legacy(ai: &ChinookAiStateSnapshot) -> LegacyChinookAi {
    LegacyChinookAi {
        flight_status: ai.flight_status,
        state: ai.state,
        pos: floats3(ai.pos_bits),
        dest: floats3(ai.dest_bits),
        original_pos: floats3(ai.original_pos_bits),
        preferred_height: f32::from_bits(ai.preferred_height_bits),
        min_drop_height: f32::from_bits(ai.min_drop_height_bits),
        rappel_speed: f32::from_bits(ai.rappel_speed_bits),
        layer_is_ground: ai.layer_is_ground,
        pad_search_applied: ai.pad_search_applied,
        rider8: ai.rider8,
        destroyed: ai.destroyed,
        healee: ai.healee,
        airfield_id: ai.airfield_id,
        parent_idle: ai.parent_idle,
        wanting_enter_or_exit: ai.wanting_enter_or_exit,
        kind_of_can_attack: ai.kind_of_can_attack,
        passengers_allowed_to_fire: ai.passengers_allowed_to_fire,
        combat_drop_dest_z: f32::from_bits(ai.combat_drop_dest_z_bits),
        move_to_bldg_old_preferred: f32::from_bits(ai.move_to_bldg_old_preferred_bits),
        contained_count: ai.contained_count,
        map_lo: floats2(ai.map_lo_bits),
        map_hi: floats2(ai.map_hi_bits),
        combat_drop_next_release_frame: ai.combat_drop_next_release_frame,
        combat_drop_releases: ai.combat_drop_releases,
        combat_drop_target: ai.combat_drop_target,
        pending_evac_dest: ai.pending_evac_dest_bits.map(floats3),
        pending_evac_and_exit: ai.pending_evac_and_exit,
        pending_ai_idle: ai.pending_ai_idle,
        rappel_into_jobs: ai
            .rappel_into_jobs
            .iter()
            .map(|job| LegacyRappelJob {
                rappeller: job.rappeller,
                building: job.building,
                dest_y: f32::from_bits(job.dest_y_bits),
            })
            .collect(),
    }
}

fn bits2(value: [f32; 2]) -> [u32; 2] {
    [value[0].to_bits(), value[1].to_bits()]
}
fn bits3(value: [f32; 3]) -> [u32; 3] {
    [value[0].to_bits(), value[1].to_bits(), value[2].to_bits()]
}
fn floats2(bits: [u32; 2]) -> [f32; 2] {
    [f32::from_bits(bits[0]), f32::from_bits(bits[1])]
}
fn floats3(bits: [u32; 3]) -> [f32; 3] {
    [
        f32::from_bits(bits[0]),
        f32::from_bits(bits[1]),
        f32::from_bits(bits[2]),
    ]
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("ChinookAI lifecycle record: {error}"))
}

fn capture(game_logic: &GameLogic) -> ChinookAiPersistPayload {
    let mut object_ids: Vec<ObjectId> = game_logic
        .host_objects()
        .registered_keys()
        .copied()
        .collect();
    object_ids.sort();
    let mut objects = Vec::new();
    for id in object_ids {
        let Some(object) = game_logic.host_object(id) else {
            continue;
        };
        let Some(ai) = object.chinook_ai.clone() else {
            continue;
        };
        objects.push(ObjectChinookAiPersist {
            object_id: id.0,
            combat: object.is_combat_chinook_style_container(),
            ai,
        });
    }
    ChinookAiPersistPayload { objects }
}

fn apply_payload(game_logic: &mut GameLogic, payload: ChinookAiPersistPayload) {
    let frame = game_logic.get_current_frame() as u32;
    for entry in payload.objects {
        let Some(object) = game_logic.host_object_mut(ObjectId(entry.object_id)) else {
            continue;
        };
        if object.chinook_ai.is_none() {
            if entry.combat {
                object.install_combat_chinook_transport(frame);
            } else {
                object.install_chinook_transport();
            }
        }
        object.chinook_ai = Some(entry.ai);
        if entry.combat {
            object.is_combat_chinook_transport = true;
        }
    }
}

fn append_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{Player, Team, ThingTemplate};
    use generals_sim::chinook::{ChinookAiState, ChinookFlightStatus, RappelJob};
    use glam::Vec3;

    #[test]
    fn snapshot_round_trips_chinook_combat_drop() {
        let mut source = GameLogic::new();
        let mut combat = ThingTemplate::new("AirF_AmericaVehicleChinook");
        crate::game_logic::host_combat_chinook::author_combat_chinook_contain(&mut combat);
        source
            .templates
            .insert("AirF_AmericaVehicleChinook".to_string(), combat);
        source.add_player(Player::new(0, Team::USA, "USA", true));
        let bird = source
            .create_object(
                "AirF_AmericaVehicleChinook",
                Team::USA,
                Vec3::new(40.0, 80.0, 24.0),
            )
            .expect("chinook");
        {
            let frame = source.get_current_frame() as u32;
            let obj = source.host_object_mut(bird).expect("chinook");
            obj.install_combat_chinook_transport(frame);
            let ai = obj.chinook_ai.as_mut().expect("ai");
            ai.flight_status = ChinookFlightStatus::DoingCombatDrop;
            ai.state = ChinookAiState::DoCombatDrop;
            ai.original_pos = [40.0, 80.0, 24.0];
            ai.combat_drop_next_release_frame = 90;
            ai.combat_drop_releases = 2;
            ai.combat_drop_target = Some(55);
            ai.pending_evac_dest = Some([10.0, 0.0, 12.0]);
            ai.airfield_id = Some(8);
            ai.rappel_into_jobs = vec![RappelJob {
                rappeller: 101,
                building: Some(55),
                dest_y: 12.0,
            }];
        }

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            LifecycleRecords::from_typed(&snapshot.lifecycle_records)
                .unwrap()
                .get(CHNK_MAGIC)
                .is_some(),
            "CHNK suffix must be appended to lifecycle tail"
        );

        let mut restored = GameLogic::new();
        restored.add_player(Player::new(0, Team::USA, "USA", true));
        restored.templates = source.templates.clone();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");

        let loaded = restored.host_object(bird).expect("restored chinook");
        assert!(
            loaded.chinook_ai.is_some(),
            "chinook_ai must be reinstalled"
        );
        let ai = loaded.chinook_ai.as_ref().expect("ai");
        assert_eq!(ai.flight_status, ChinookFlightStatus::DoingCombatDrop);
        assert_eq!(ai.state, ChinookAiState::DoCombatDrop);
        assert_eq!(ai.original_pos, [40.0, 80.0, 24.0]);
        assert_eq!(ai.combat_drop_next_release_frame, 90);
        assert_eq!(ai.combat_drop_releases, 2);
        assert_eq!(ai.combat_drop_target, Some(55));
        assert_eq!(ai.pending_evac_dest, Some([10.0, 0.0, 12.0]));
        assert_eq!(ai.airfield_id, Some(8));
        assert_eq!(ai.rappel_into_jobs.len(), 1);
        assert_eq!(ai.rappel_into_jobs[0].rappeller, 101);
        assert!(loaded.is_combat_chinook_style_container());
    }

    #[test]
    fn absent_suffix_is_ignored() {
        assert!(
            LifecycleRecords::parse(&[])
                .unwrap()
                .get(CHNK_MAGIC)
                .is_none()
        );
        apply(
            &LifecycleRecords::parse(&[]).unwrap(),
            &mut GameLogic::new(),
        )
        .expect("apply");
    }
}

#[cfg(test)]
mod derived_ai_idle_native_tests {
    use super::*;
    #[test]
    fn native_v2_round_trips_pending_ai_idle_and_rejects_v1_without_mutation() {
        use crate::game_logic::{Player, Team, ThingTemplate};
        let mut source = GameLogic::new();
        source.add_player(Player::new(1, Team::USA, "Owner", true));
        source
            .templates
            .insert("IdleNative".into(), ThingTemplate::new("IdleNative"));
        let id = source
            .create_object_for_player("IdleNative", 1, glam::Vec3::ZERO)
            .expect("object");
        let object = source.host_object_mut(id).unwrap();
        object.install_chinook_transport();
        object.chinook_ai.as_mut().unwrap().pending_ai_idle = true;
        let mut bytes = Vec::new();
        append_to_lifecycle_tail(&mut bytes, &source);
        let mut restored = GameLogic::new();
        restored.add_player(Player::new(1, Team::USA, "Owner", true));
        restored
            .templates
            .insert("IdleNative".into(), ThingTemplate::new("IdleNative"));
        let restored_id = restored
            .create_object_for_player("IdleNative", 1, glam::Vec3::ZERO)
            .expect("object");
        assert_eq!(id, restored_id);
        restored.host_object_mut(id).unwrap().chinook_ai = None;
        apply(&LifecycleRecords::parse(&bytes).unwrap(), &mut restored).unwrap();
        assert!(
            restored
                .host_object(id)
                .unwrap()
                .chinook_ai
                .as_ref()
                .unwrap()
                .pending_ai_idle
        );
        let prior = restored
            .host_object(id)
            .unwrap()
            .chinook_ai
            .as_ref()
            .unwrap()
            .pending_ai_idle;
        bytes[4..8].copy_from_slice(&1u32.to_le_bytes());
        assert!(
            LifecycleRecords::parse(&bytes)
                .and_then(|records| apply(&records, &mut restored))
                .is_err()
        );
        assert_eq!(
            restored
                .host_object(id)
                .unwrap()
                .chinook_ai
                .as_ref()
                .unwrap()
                .pending_ai_idle,
            prior
        );
    }
}

#[cfg(test)]
mod typed_wire_tests {
    use super::*;

    fn sample() -> ChinookAiRecordSnapshot {
        ChinookAiRecordSnapshot {
            objects: vec![ChinookAiObjectSnapshot {
                object_id: 9,
                combat: true,
                ai: ChinookAiStateSnapshot {
                    flight_status: ChinookFlightStatus::DoingCombatDrop,
                    state: ChinookAiState::DoCombatDrop,
                    pos_bits: [(-0.0f32).to_bits(), 2.0f32.to_bits(), 30.0f32.to_bits()],
                    preferred_height_bits: f32::MIN_POSITIVE.to_bits(),
                    combat_drop_target: Some(12),
                    rappel_into_jobs: vec![ChinookRappelJobSnapshot {
                        rappeller: 13,
                        building: Some(12),
                        dest_y_bits: 4.5f32.to_bits(),
                    }],
                    ..Default::default()
                },
            }],
        }
    }

    #[test]
    fn legacy_payload_round_trips_exact_ieee_bits_and_rejects_trailing_bytes() {
        let typed = sample();
        let legacy = encode_typed_payload(&typed).unwrap();
        let decoded = decode_legacy_payload(&legacy).unwrap();
        assert_eq!(decoded, typed);
        assert_eq!(encode_typed_payload(&decoded).unwrap(), legacy);
        let mut trailing = legacy.clone();
        trailing.push(0);
        assert!(decode_legacy_payload(&trailing).is_err());
    }

    #[test]
    fn malformed_rows_reject_duplicates_nonfinite_floats_and_conflicting_commands() {
        let mut duplicate = sample();
        duplicate.objects.push(duplicate.objects[0].clone());
        assert!(validate_typed_payload(&duplicate).is_err());
        let mut nonfinite = sample();
        nonfinite.objects[0].ai.pos_bits[1] = f32::INFINITY.to_bits();
        assert!(validate_typed_payload(&nonfinite).is_err());
        let mut conflict = sample();
        conflict.objects[0].ai.pending_ai_idle = true;
        conflict.objects[0].ai.pending_evac_and_exit = true;
        assert!(validate_typed_payload(&conflict).is_err());
        let mut duplicate_rappel = sample();
        let job = duplicate_rappel.objects[0].ai.rappel_into_jobs[0];
        duplicate_rappel.objects[0].ai.rappel_into_jobs.push(job);
        assert!(validate_typed_payload(&duplicate_rappel).is_err());
    }
}
