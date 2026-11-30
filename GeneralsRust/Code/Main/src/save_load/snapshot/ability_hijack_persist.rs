//! Persist mid-channel SpecialAbilityUpdate + hijacker-in-vehicle linkage.
//!
//! C++ `SpecialAbilityUpdate::xfer` (`SpecialAbilityUpdate.cpp:1987-2048`) writes
//! `m_active` / `m_prepFrames` / `m_animFrames` / `m_targetID` / packing state so
//! a Ranger still raising the flag or Burton still planting C4 continues after
//! load. C++ `HijackerUpdate::xfer` (`HijackerUpdate.cpp:196-221`) writes
//! `m_targetID` / `m_ejectPos` / `m_update` / `m_isInVehicle` /
//! `m_wasTargetAirborne` so the hidden hijacker stays bound to the stolen
//! vehicle. Schema 106 stores those rows as typed lifecycle state with exact
//! finite IEEE bits.

use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::host_hero_abilities::{LeftoverSaChannel, LeftoverSaKind, LeftoverSaPhase};
use crate::game_logic::{
    CaptureChannelPhase, CaptureChannelState, GameLogic, ObjectId, PendingSpecialAbility,
};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

const SABL_MAGIC: &[u8; 4] = b"SABL";
const SABL_VERSION: u32 = 2;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct AbilityHijackPersistPayload {
    abilities: Vec<ObjectAbilityPersist>,
    hijackers: Vec<ObjectHijackPersist>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ObjectAbilityPersist {
    object_id: u32,
    capture: Option<CaptureChannelState>,
    capture_flash_phase: f32,
    charge_plant_unpack_remaining_seconds: Option<f32>,
    leftover: Option<LeftoverSaChannel>,
    pending_plant_kind: Option<u8>,
    pending_plant_target_id: u32,
    using_ability: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ObjectHijackPersist {
    object_id: u32,
    hijack_vehicle_id: u32,
    hijacker_in_vehicle: bool,
    hijacker_update_active: bool,
    hijacker_was_airborne: bool,
    hijacker_eject_pos: Option<[f32; 3]>,
}

/// Schema-106 typed SABL continuation. Positional bincode framing is not wire
/// state; finite f32 values retain exact IEEE bits, including -0.0 and
/// subnormals.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AbilityHijackRecordSnapshot {
    pub abilities: Vec<AbilityRowSnapshot>,
    pub hijackers: Vec<HijackRowSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AbilityRowSnapshot {
    pub object_id: ObjectId,
    pub capture: Option<CaptureChannelSnapshot>,
    pub capture_flash_phase_bits: u32,
    pub charge_plant_unpack_remaining_seconds_bits: Option<u32>,
    pub leftover: Option<LeftoverSaChannelSnapshot>,
    pub pending_plant_kind: Option<u8>,
    pub pending_plant_target_id: u32,
    pub using_ability: bool,
}

impl AbilityRowSnapshot {
    fn capture_flash_phase(&self) -> f32 {
        f32::from_bits(self.capture_flash_phase_bits)
    }
    fn charge_plant_unpack_remaining_seconds(&self) -> Option<f32> {
        self.charge_plant_unpack_remaining_seconds_bits.map(f32::from_bits)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptureChannelSnapshot {
    pub phase: CaptureChannelPhase,
    pub remaining_seconds_bits: u32,
}

impl CaptureChannelSnapshot {
    fn remaining_seconds(&self) -> f32 {
        f32::from_bits(self.remaining_seconds_bits)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeftoverSaChannelSnapshot {
    pub target_id: ObjectId,
    pub kind: LeftoverSaKind,
    pub phase: LeftoverSaPhase,
    pub remaining_seconds_bits: u32,
    pub unstealthed: bool,
    pub special_object_id: Option<ObjectId>,
    pub do_disable_fx_particles: bool,
}

impl LeftoverSaChannelSnapshot {
    fn remaining_seconds(&self) -> f32 {
        f32::from_bits(self.remaining_seconds_bits)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HijackRowSnapshot {
    pub object_id: ObjectId,
    pub hijack_vehicle_id: u32,
    pub hijacker_in_vehicle: bool,
    pub hijacker_update_active: bool,
    pub hijacker_was_airborne: bool,
    pub hijacker_eject_pos_bits: Option<[u32; 3]>,
}

impl HijackRowSnapshot {
    fn hijacker_eject_pos(&self) -> Option<[f32; 3]> {
        self.hijacker_eject_pos_bits.map(|bits| bits.map(f32::from_bits))
    }
}

pub fn append_to_lifecycle_tail(bytes: &mut Vec<u8>, game_logic: &GameLogic) {
    let payload = capture(game_logic);
    if payload.abilities.is_empty() && payload.hijackers.is_empty() {
        return;
    }
    let Ok(encoded) = encode_typed_payload(&payload) else {
        return;
    };
    bytes.extend_from_slice(SABL_MAGIC);
    append_u32(bytes, SABL_VERSION);
    append_u32(bytes, encoded.len() as u32);
    bytes.extend_from_slice(&encoded);
}

pub(super) fn apply(
    records: &LifecycleRecords<'_>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    let Some(record) = records.get(SABL_MAGIC) else {
        clear_absent(game_logic);
        return Ok(());
    };
    if record.version() != SABL_VERSION {
        return Err(SaveLoadError::Corrupted(format!(
            "unknown SABL suffix version {}",
            record.version()
        )));
    }
    let payload = match record.typed_payload() {
        Some(LifecycleRecordPayload::AbilityHijacks(payload)) => payload.clone(),
        Some(_) => return Err(corrupted("invalid typed ability-hijack representation")),
        None => decode_legacy_payload(record.payload())?,
    };
    validate_typed_payload(record.version(), &payload)?;
    apply_payload(game_logic, payload);
    Ok(())
}

fn clear_absent(game_logic: &mut GameLogic) {
    let object_ids: Vec<ObjectId> = game_logic
        .host_objects()
        .registered_keys()
        .copied()
        .collect();
    for object_id in object_ids {
        if let Some(object) = game_logic.host_object_mut(object_id) {
            object.capture_channel = None;
            object.capture_flash_phase = 0.0;
            object.charge_plant_unpack_remaining_seconds = None;
            object.set_status_using_ability(false);
            object.hijack_vehicle_id = None;
            object.hijacker_in_vehicle = false;
            object.hijacker_update_active = false;
            object.hijacker_was_airborne = false;
            object.hijacker_eject_pos = None;
        }
        if matches!(
            game_logic.pending_special_ability(object_id),
            Some(PendingSpecialAbility::PlantTimedDemoCharge { .. })
                | Some(PendingSpecialAbility::PlantRemoteDemoCharge { .. })
        ) {
            game_logic.clear_pending_special_ability(object_id);
        }
        if game_logic
            .hero_abilities()
            .leftover_channel(object_id)
            .is_some_and(|channel| matches!(channel.kind, LeftoverSaKind::PlantTimed | LeftoverSaKind::PlantRemote))
        {
            game_logic.hero_abilities_mut().take_leftover_channel(object_id);
        }
    }
}

fn capture(game_logic: &GameLogic) -> AbilityHijackRecordSnapshot {
    let mut object_ids: Vec<ObjectId> = game_logic
        .host_objects()
        .registered_keys()
        .copied()
        .collect();
    object_ids.sort();
    let mut abilities = Vec::new();
    let mut hijackers = Vec::new();
    for id in object_ids {
        let Some(object) = game_logic.host_object(id) else {
            continue;
        };
        let leftover = game_logic
            .hero_abilities()
            .leftover_channel(id)
            .copied()
            .filter(|channel| {
                matches!(
                    channel.kind,
                    LeftoverSaKind::PlantTimed | LeftoverSaKind::PlantRemote
                )
            });
        let (pending_plant_kind, pending_plant_target_id) =
            match game_logic.pending_special_ability(id) {
                Some(PendingSpecialAbility::PlantTimedDemoCharge { target_id }) => {
                    (Some(0), target_id.0)
                }
                Some(PendingSpecialAbility::PlantRemoteDemoCharge { target_id }) => {
                    (Some(1), target_id.0)
                }
                _ => (None, 0),
            };
        let mut charge_plant = object.charge_plant_unpack_remaining_seconds;
        if charge_plant.is_none() {
            if let Some(channel) = leftover {
                if channel.phase == LeftoverSaPhase::Unpacking {
                    charge_plant = Some(channel.remaining_seconds);
                }
            }
        }
        if object.capture_channel.is_some()
            || object.capture_flash_phase != 0.0
            || charge_plant.is_some()
            || leftover.is_some()
            || pending_plant_kind.is_some()
        {
            abilities.push(AbilityRowSnapshot {
                object_id: id,
                capture: object.capture_channel.map(|channel| CaptureChannelSnapshot {
                    phase: channel.phase,
                    remaining_seconds_bits: channel.remaining_seconds.to_bits(),
                }),
                capture_flash_phase_bits: object.capture_flash_phase.to_bits(),
                charge_plant_unpack_remaining_seconds_bits: charge_plant.map(f32::to_bits),
                leftover: leftover.map(|channel| LeftoverSaChannelSnapshot {
                    target_id: channel.target_id,
                    kind: channel.kind,
                    phase: channel.phase,
                    remaining_seconds_bits: channel.remaining_seconds.to_bits(),
                    unstealthed: channel.unstealthed,
                    special_object_id: channel.special_object_id,
                    do_disable_fx_particles: channel.do_disable_fx_particles,
                }),
                pending_plant_kind,
                pending_plant_target_id,
                using_ability: object.status.using_ability,
            });
        }
        if object.hijack_vehicle_id.is_some()
            || object.hijacker_in_vehicle
            || object.hijacker_update_active
            || object.hijacker_was_airborne
            || object.hijacker_eject_pos.is_some()
        {
            hijackers.push(HijackRowSnapshot {
                object_id: id,
                hijack_vehicle_id: object.hijack_vehicle_id.map(|vid| vid.0).unwrap_or(0),
                hijacker_in_vehicle: object.hijacker_in_vehicle,
                hijacker_update_active: object.hijacker_update_active,
                hijacker_was_airborne: object.hijacker_was_airborne,
                hijacker_eject_pos_bits: object
                    .hijacker_eject_pos
                    .map(|p| [p.x.to_bits(), p.y.to_bits(), p.z.to_bits()]),
            });
        }
    }
    AbilityHijackRecordSnapshot {
        abilities,
        hijackers,
    }
}

fn typed_to_legacy(payload: &AbilityHijackRecordSnapshot) -> AbilityHijackPersistPayload {
    AbilityHijackPersistPayload {
        abilities: payload
            .abilities
            .iter()
            .map(|entry| ObjectAbilityPersist {
                object_id: entry.object_id.0,
                capture: entry.capture.map(|channel| CaptureChannelState {
                    phase: channel.phase,
                    remaining_seconds: channel.remaining_seconds(),
                }),
                capture_flash_phase: entry.capture_flash_phase(),
                charge_plant_unpack_remaining_seconds: entry.charge_plant_unpack_remaining_seconds(),
                leftover: entry.leftover.map(|channel| LeftoverSaChannel {
                    target_id: channel.target_id,
                    kind: channel.kind,
                    phase: channel.phase,
                    remaining_seconds: channel.remaining_seconds(),
                    unstealthed: channel.unstealthed,
                    special_object_id: channel.special_object_id,
                    do_disable_fx_particles: channel.do_disable_fx_particles,
                }),
                pending_plant_kind: entry.pending_plant_kind,
                pending_plant_target_id: entry.pending_plant_target_id,
                using_ability: entry.using_ability,
            })
            .collect(),
        hijackers: payload
            .hijackers
            .iter()
            .map(|entry| ObjectHijackPersist {
                object_id: entry.object_id.0,
                hijack_vehicle_id: entry.hijack_vehicle_id,
                hijacker_in_vehicle: entry.hijacker_in_vehicle,
                hijacker_update_active: entry.hijacker_update_active,
                hijacker_was_airborne: entry.hijacker_was_airborne,
                hijacker_eject_pos: entry.hijacker_eject_pos(),
            })
            .collect(),
    }
}

fn legacy_to_typed(payload: AbilityHijackPersistPayload) -> AbilityHijackRecordSnapshot {
    AbilityHijackRecordSnapshot {
        abilities: payload
            .abilities
            .into_iter()
            .map(|entry| AbilityRowSnapshot {
                object_id: ObjectId(entry.object_id),
                capture: entry.capture.map(|channel| CaptureChannelSnapshot {
                    phase: channel.phase,
                    remaining_seconds_bits: channel.remaining_seconds.to_bits(),
                }),
                capture_flash_phase_bits: entry.capture_flash_phase.to_bits(),
                charge_plant_unpack_remaining_seconds_bits: entry
                    .charge_plant_unpack_remaining_seconds
                    .map(f32::to_bits),
                leftover: entry.leftover.map(|channel| LeftoverSaChannelSnapshot {
                    target_id: channel.target_id,
                    kind: channel.kind,
                    phase: channel.phase,
                    remaining_seconds_bits: channel.remaining_seconds.to_bits(),
                    unstealthed: channel.unstealthed,
                    special_object_id: channel.special_object_id,
                    do_disable_fx_particles: channel.do_disable_fx_particles,
                }),
                pending_plant_kind: entry.pending_plant_kind,
                pending_plant_target_id: entry.pending_plant_target_id,
                using_ability: entry.using_ability,
            })
            .collect(),
        hijackers: payload
            .hijackers
            .into_iter()
            .map(|entry| HijackRowSnapshot {
                object_id: ObjectId(entry.object_id),
                hijack_vehicle_id: entry.hijack_vehicle_id,
                hijacker_in_vehicle: entry.hijacker_in_vehicle,
                hijacker_update_active: entry.hijacker_update_active,
                hijacker_was_airborne: entry.hijacker_was_airborne,
                hijacker_eject_pos_bits: entry
                    .hijacker_eject_pos
                    .map(|p| [p[0].to_bits(), p[1].to_bits(), p[2].to_bits()]),
            })
            .collect(),
    }
}

/// Re-encode the exact legacy SABL bincode payload.
pub(crate) fn encode_typed_payload(
    payload: &AbilityHijackRecordSnapshot,
) -> SaveLoadResult<Vec<u8>> {
    validate_rows(payload)?;
    bincode_legacy::serialize(&typed_to_legacy(payload)).map_err(corrupted)
}

/// Decode exact legacy SABL bytes; trailing bytes cannot belong to this record.
pub(crate) fn decode_legacy_payload(bytes: &[u8]) -> SaveLoadResult<AbilityHijackRecordSnapshot> {
    let (legacy, used): (AbilityHijackPersistPayload, usize) =
        bincode::serde::decode_from_slice(bytes, bincode::config::legacy()).map_err(corrupted)?;
    if used != bytes.len() {
        return Err(corrupted("trailing payload or duplicate frame"));
    }
    let typed = legacy_to_typed(legacy);
    validate_rows(&typed)?;
    Ok(typed)
}

pub(crate) fn validate_typed_payload(
    version: u32,
    payload: &AbilityHijackRecordSnapshot,
) -> SaveLoadResult<()> {
    if version != SABL_VERSION {
        return Err(SaveLoadError::Corrupted(format!(
            "unknown SABL suffix version {version}"
        )));
    }
    validate_rows(payload)
}

fn validate_rows(payload: &AbilityHijackRecordSnapshot) -> SaveLoadResult<()> {
    let mut abilities = HashSet::with_capacity(payload.abilities.len());
    for entry in &payload.abilities {
        if entry.object_id.0 == 0 || !abilities.insert(entry.object_id) {
            return Err(corrupted("invalid or duplicate SABL ability object"));
        }
        if !entry.capture_flash_phase().is_finite() {
            return Err(corrupted("SABL capture flash phase is not finite"));
        }
        if let Some(channel) = entry.capture {
            if !channel.remaining_seconds().is_finite() || channel.remaining_seconds() < 0.0 {
                return Err(corrupted("invalid SABL capture channel"));
            }
        }
        if let Some(remaining) = entry.charge_plant_unpack_remaining_seconds() {
            if !remaining.is_finite() || remaining < 0.0 {
                return Err(corrupted("invalid SABL charge-plant unpack"));
            }
        }
        if let Some(channel) = entry.leftover {
            if channel.target_id.0 == 0
                || !channel.remaining_seconds().is_finite()
                || channel.remaining_seconds() < 0.0
            {
                return Err(corrupted("invalid SABL leftover channel"));
            }
        }
        if let Some(kind) = entry.pending_plant_kind {
            if kind > 1 || entry.pending_plant_target_id == 0 {
                return Err(corrupted("invalid SABL pending plant"));
            }
        }
    }
    let mut hijackers = HashSet::with_capacity(payload.hijackers.len());
    for entry in &payload.hijackers {
        if entry.object_id.0 == 0 || !hijackers.insert(entry.object_id) {
            return Err(corrupted("invalid or duplicate SABL hijacker object"));
        }
        if let Some(pos) = entry.hijacker_eject_pos() {
            if pos.iter().any(|value| !value.is_finite()) {
                return Err(corrupted("invalid SABL hijacker eject position"));
            }
        }
    }
    Ok(())
}

fn apply_payload(game_logic: &mut GameLogic, payload: AbilityHijackRecordSnapshot) {
    for entry in payload.abilities {
        let object_id = entry.object_id;
        if let Some(object) = game_logic.host_object_mut(object_id) {
            object.capture_flash_phase = entry.capture_flash_phase();
            if let Some(channel) = entry.capture {
                object.capture_channel = Some(CaptureChannelState {
                    phase: channel.phase,
                    remaining_seconds: channel.remaining_seconds(),
                });
            }
            if let Some(remaining) = entry.charge_plant_unpack_remaining_seconds() {
                object.charge_plant_unpack_remaining_seconds = Some(remaining);
            }
        }
        if let Some(kind) = entry.pending_plant_kind {
            let target_id = ObjectId(entry.pending_plant_target_id);
            let ability = match kind {
                0 => Some(PendingSpecialAbility::PlantTimedDemoCharge { target_id }),
                1 => Some(PendingSpecialAbility::PlantRemoteDemoCharge { target_id }),
                _ => None,
            };
            if let Some(ability) = ability {
                game_logic.restore_pending_special_ability(object_id, ability);
            }
        }
        if let Some(channel) = entry.leftover {
            let leftover = LeftoverSaChannel {
                target_id: channel.target_id,
                kind: channel.kind,
                phase: channel.phase,
                remaining_seconds: channel.remaining_seconds(),
                unstealthed: channel.unstealthed,
                special_object_id: channel.special_object_id,
                do_disable_fx_particles: channel.do_disable_fx_particles,
            };
            game_logic
                .hero_abilities_mut()
                .set_leftover_channel(object_id, leftover);
            if leftover.phase == LeftoverSaPhase::Unpacking {
                if let Some(object) = game_logic.host_object_mut(object_id) {
                    if object.charge_plant_unpack_remaining_seconds.is_none() {
                        object.charge_plant_unpack_remaining_seconds =
                            Some(leftover.remaining_seconds);
                    }
                }
            }
        }
        if let Some(object) = game_logic.host_object_mut(object_id) {
            object.set_status_using_ability(entry.using_ability);
        }
    }

    for entry in payload.hijackers {
        let object_id = entry.object_id;
        let vehicle_id =
            (entry.hijack_vehicle_id != 0).then_some(ObjectId(entry.hijack_vehicle_id));
        let vehicle_alive = vehicle_id.is_some_and(|vid| {
            game_logic
                .host_object(vid)
                .is_some_and(|vehicle| vehicle.is_alive())
        });
        let frame = game_logic.frame;
        let eject_pos = entry
            .hijacker_eject_pos()
            .map(|p| glam::Vec3::new(p[0], p[1], p[2]));
        let Some((object, _, audio, partition)) =
            game_logic.host_object_attack_audio_partition_mut(object_id)
        else {
            continue;
        };
        if entry.hijacker_in_vehicle {
            if let Some(vehicle_id) = vehicle_id.filter(|_| vehicle_alive) {
                object.begin_hijacker_in_vehicle_with_partition_owner(
                    vehicle_id,
                    frame,
                    &mut crate::game_logic::ObjectAudio::queue(audio),
                    partition,
                );
                object.hijacker_update_active = entry.hijacker_update_active;
                object.hijacker_was_airborne = entry.hijacker_was_airborne;
                object.hijacker_eject_pos = eject_pos;
            }
            continue;
        }
        object.hijack_vehicle_id = vehicle_id;
        object.hijacker_in_vehicle = false;
        object.hijacker_update_active = entry.hijacker_update_active;
        object.hijacker_was_airborne = entry.hijacker_was_airborne;
        object.hijacker_eject_pos = eject_pos;
    }
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("ability-hijack continuation: {error}"))
}

fn append_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::host_hero_abilities::{
        LeftoverSaChannel, LeftoverSaKind, LeftoverSaPhase,
    };
    use crate::game_logic::{
        AIState, CaptureChannelPhase, CaptureChannelState, Player, Team, ThingTemplate,
    };
    use glam::Vec3;

    #[test]
    fn absent_suffix_is_ignored() {
        assert!(
            LifecycleRecords::parse(&[])
                .unwrap()
                .get(SABL_MAGIC)
                .is_none()
        );
    }

    /// Ranger, Burton and the barracks come from authored INI in every world;
    /// the infantry own AIUpdateInterface so their AI state is saved and restored.
    fn admit_ability_owners(world: &mut GameLogic) {
        use crate::fixture_content::{admit_fixture_objects, FixtureObject};
        admit_fixture_objects(
            world,
            &[
                FixtureObject::new("USARanger")
                    .kind_of("INFANTRY SELECTABLE")
                    .health(100.0)
                    .walker(),
                FixtureObject::new("AmericaColonelBurton")
                    .kind_of("INFANTRY SELECTABLE")
                    .health(100.0)
                    .walker(),
                FixtureObject::new("AmericaBarracks")
                    .kind_of("STRUCTURE")
                    .health(1000.0),
            ],
        );
    }

    #[test]
    fn snapshot_round_trips_capture_channel_and_c4_unpack() {
        let mut source = GameLogic::new();
        admit_ability_owners(&mut source);
        source.add_player(Player::new(0, Team::USA, "USA", true));

        let ranger_id = source
            .create_object("USARanger", Team::USA, Vec3::new(10.0, 0.0, 8.0))
            .expect("ranger");
        let burton_id = source
            .create_object("AmericaColonelBurton", Team::USA, Vec3::new(14.0, 0.0, 8.0))
            .expect("burton");
        let barracks_id = source
            .create_object("AmericaBarracks", Team::USA, Vec3::new(40.0, 0.0, 8.0))
            .expect("barracks");
        let idle_ranger_id = source
            .create_object("USARanger", Team::USA, Vec3::new(8.0, 0.0, 16.0))
            .expect("idle ranger");
        source.host_object_mut(idle_ranger_id).unwrap().capture_flash_phase = 0.75;

        let frame = source.frame;
        {
            let (ranger, audio) = source
                .host_object_and_audio_events_mut(ranger_id)
                .expect("ranger");
            ranger.capture_channel = Some(CaptureChannelState {
                phase: CaptureChannelPhase::Preparing,
                remaining_seconds: 1.25,
            });
            ranger.capture_flash_phase = 1.75;
            ranger.set_ai_state(
                AIState::Capturing,
                frame,
                &mut crate::game_logic::ObjectAudio::queue(audio),
            );
            ranger.set_status_using_ability(true);
            ranger.target = Some(barracks_id);
        }
        {
            let (burton, audio) = source
                .host_object_and_audio_events_mut(burton_id)
                .expect("burton");
            burton.charge_plant_unpack_remaining_seconds = Some(2.2);
            burton.set_ai_state(
                AIState::SpecialAbility,
                frame,
                &mut crate::game_logic::ObjectAudio::queue(audio),
            );
            burton.set_status_using_ability(true);
            burton.target = Some(barracks_id);
        }
        source.queue_pending_special_ability(
            burton_id,
            PendingSpecialAbility::PlantTimedDemoCharge {
                target_id: barracks_id,
            },
        );
        source.hero_abilities_mut().set_leftover_channel(
            burton_id,
            LeftoverSaChannel::new(
                LeftoverSaKind::PlantTimed,
                barracks_id,
                LeftoverSaPhase::Unpacking,
                2_200,
            ),
        );

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            LifecycleRecords::from_typed(&snapshot.lifecycle_records)
                .unwrap()
                .get(SABL_MAGIC)
                .is_some(),
            "SABL suffix must be appended to lifecycle tail"
        );

        let mut restored = GameLogic::new();
        admit_ability_owners(&mut restored);
        restored.add_player(Player::new(0, Team::USA, "USA", true));
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");

        let loaded_ranger = restored.host_object(ranger_id).expect("restored ranger");
        assert_eq!(
            loaded_ranger.capture_channel,
            Some(CaptureChannelState {
                phase: CaptureChannelPhase::Preparing,
                remaining_seconds: 1.25,
            }),
            "capture_channel must survive load"
        );
        assert!(
            loaded_ranger.status.using_ability,
            "IS_USING_ABILITY must survive with the capture channel"
        );
        assert_eq!(loaded_ranger.ai_state(), AIState::Capturing);
        assert_eq!(loaded_ranger.capture_flash_phase, 1.75);
        let idle_ranger = restored.host_object(idle_ranger_id).unwrap();
        assert!(idle_ranger.capture_channel.is_none());
        assert_eq!(idle_ranger.capture_flash_phase, 0.75);

        let loaded_burton = restored.host_object(burton_id).expect("restored burton");
        assert_eq!(
            loaded_burton.charge_plant_unpack_remaining_seconds,
            Some(2.2),
            "m_animFrames charge-plant unpack must survive load"
        );
        let leftover = restored
            .hero_abilities()
            .leftover_channel(burton_id)
            .copied()
            .expect("leftover plant channel");
        assert_eq!(leftover.kind, LeftoverSaKind::PlantTimed);
        assert_eq!(leftover.phase, LeftoverSaPhase::Unpacking);
        assert!((leftover.remaining_seconds - 2.2).abs() < 1e-3);
        assert_eq!(leftover.target_id, barracks_id);
        assert_eq!(
            restored.pending_special_ability(burton_id),
            Some(PendingSpecialAbility::PlantTimedDemoCharge {
                target_id: barracks_id,
            }),
            "pending plant must remain so SpecialAbility tick continues"
        );
    }

    #[test]
    fn snapshot_round_trips_hijacker_in_vehicle_linkage() {
        let mut source = GameLogic::new();
        let mut hijacker = ThingTemplate::new("GLAHijacker");
        hijacker
            .add_kind_of(crate::game_logic::KindOf::Infantry)
            .add_kind_of(crate::game_logic::KindOf::Selectable);
        source.templates.insert("GLAHijacker".to_string(), hijacker);
        let mut tank = ThingTemplate::new("AmericaTankCrusader");
        tank.add_kind_of(crate::game_logic::KindOf::Vehicle)
            .add_kind_of(crate::game_logic::KindOf::Selectable);
        source
            .templates
            .insert("AmericaTankCrusader".to_string(), tank);
        source.add_player(Player::new(0, Team::GLA, "GLA", true));

        let hid = source
            .create_object("GLAHijacker", Team::GLA, Vec3::new(4.0, 0.0, 6.0))
            .expect("hijacker");
        let vid = source
            .create_object("AmericaTankCrusader", Team::GLA, Vec3::new(8.0, 0.0, 6.0))
            .expect("tank");
        let frame = source.frame;
        {
            let (tank, _, audio, partition) = source
                .host_object_attack_audio_partition_mut(vid)
                .expect("tank");
            tank.apply_hijacked_from_with_partition_owner(
                None,
                frame,
                &mut crate::game_logic::ObjectAudio::queue(audio),
                partition,
            );
        }
        {
            let (hijacker, _, audio, partition) = source
                .host_object_attack_audio_partition_mut(hid)
                .expect("hijacker");
            hijacker.begin_hijacker_in_vehicle_with_partition_owner(
                vid,
                frame,
                &mut crate::game_logic::ObjectAudio::queue(audio),
                partition,
            );
        }
        {
            let rider = source.host_object_mut(hid).expect("hijacker");
            rider.hijacker_was_airborne = true;
            rider.hijacker_eject_pos = Some(Vec3::new(8.0, 4.0, 6.0));
        }

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            LifecycleRecords::from_typed(&snapshot.lifecycle_records)
                .unwrap()
                .get(SABL_MAGIC)
                .is_some(),
            "SABL suffix must be appended to lifecycle tail"
        );

        let mut restored = GameLogic::new();
        restored.add_player(Player::new(0, Team::GLA, "GLA", true));
        restored.templates = source.templates.clone();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");

        let loaded = restored.host_object(hid).expect("restored hijacker");
        assert_eq!(loaded.hijack_vehicle_id, Some(vid));
        assert!(loaded.hijacker_in_vehicle);
        assert!(loaded.hijacker_update_active);
        assert!(loaded.hijacker_was_airborne);
        assert_eq!(loaded.hijacker_eject_pos, Some(Vec3::new(8.0, 4.0, 6.0)));
        assert!(
            loaded.status.masked && loaded.drawable_hidden,
            "hidden rider residual must be reapplied after load"
        );
        let tank = restored.host_object(vid).expect("restored tank");
        assert!(tank.status.hijacked);
    }
}

#[cfg(test)]
mod typed_contract_tests {
    use super::*;

    fn payload() -> AbilityHijackRecordSnapshot {
        AbilityHijackRecordSnapshot {
            abilities: vec![AbilityRowSnapshot {
                object_id: ObjectId(7),
                capture: Some(CaptureChannelSnapshot {
                    phase: CaptureChannelPhase::Preparing,
                    remaining_seconds_bits: f32::MIN_POSITIVE.to_bits(),
                }),
                capture_flash_phase_bits: (-0.0f32).to_bits(),
                charge_plant_unpack_remaining_seconds_bits: Some(1.0e-42f32.to_bits()),
                leftover: Some(LeftoverSaChannelSnapshot {
                    target_id: ObjectId(8),
                    kind: LeftoverSaKind::PlantTimed,
                    phase: LeftoverSaPhase::Unpacking,
                    remaining_seconds_bits: 2.5f32.to_bits(),
                    unstealthed: true,
                    special_object_id: Some(ObjectId(9)),
                    do_disable_fx_particles: true,
                }),
                pending_plant_kind: Some(0),
                pending_plant_target_id: 8,
                using_ability: true,
            }],
            hijackers: vec![HijackRowSnapshot {
                object_id: ObjectId(7),
                hijack_vehicle_id: 8,
                hijacker_in_vehicle: true,
                hijacker_update_active: true,
                hijacker_was_airborne: false,
                hijacker_eject_pos_bits: Some([(-0.0f32).to_bits(), 1.0e-42f32.to_bits(), 3.0f32.to_bits()]),
            }],
        }
    }

    #[test]
    fn typed_payload_round_trips_exact_ieee_bits_and_rejects_edges() {
        let typed = payload();
        let bytes = encode_typed_payload(&typed).unwrap();
        assert_eq!(decode_legacy_payload(&bytes).unwrap(), typed);
        assert!(decode_legacy_payload(&bytes[..bytes.len() - 1]).is_err());
        let mut trailing = bytes.clone();
        trailing.push(0);
        assert!(decode_legacy_payload(&trailing).is_err());
        let mut duplicate = typed.clone();
        duplicate.abilities.push(duplicate.abilities[0].clone());
        assert!(encode_typed_payload(&duplicate).is_err());
        let mut nan = typed.clone();
        nan.abilities[0].capture_flash_phase_bits = f32::NAN.to_bits();
        assert!(encode_typed_payload(&nan).is_err());
        assert!(validate_typed_payload(1, &typed).is_err());
    }
}
