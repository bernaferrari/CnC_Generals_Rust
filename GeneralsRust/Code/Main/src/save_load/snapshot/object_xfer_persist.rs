//! Persist leftover Object / Weapon / TurretAI / Stealth / OpenContain / AIUpdate clocks.
//!
//! C++ `Object::xfer` writes vision/shroud ranges, DISABLED_HELD,
//! `m_singleUseCommandUsed`, `m_indicatorColor`, `m_weaponBonusCondition`,
//! `m_smcUntil`, `m_isReceivingDifficultyBonus`, v9 `m_safeOcclusionFrame`,
//! and `m_healthBoxOffset`. `Weapon::xfer` writes `m_whenPreAttackFinished`,
//! `m_maxShotCount`, `m_scatterTargetsUnused`, and `m_lastFireFrame`.
//! `TurretAI::xfer` v2 writes angle/pitch/target/hold/enabled/state.
//! `StealthUpdate::xfer` v2 writes `m_framesGranted`. `OpenContain::xfer` v2
//! writes `m_whichExitPath` and `m_passengerAllowedToFire`. `AIUpdateInterface::xfer` writes
//! `m_isRecruitable`, `m_nextEnemyScanTime`, `m_ignoreCollisionsUntil`,
//! `m_ignoreObstacleID`, `m_finalPosition`/`m_doFinalPosition`,
//! `m_canPathThroughUnits`, and `m_lastCommandSource`. Leftover xfer
//! already matches those tables. Live stores the same residual on host
//! `Object` / `GameLogic` scan maps but ObjectSnapshot never wrote
//! cheer/`SPECIAL_CHEERING`, mid-clip scatter unused, HORDE/ENTHUSIASTIC/
//! SUBLIMINAL bits, `safe_occlusion_frame`, `health_box_offset`,
//! `last_fire_frame`, per-object `is_recruitable`, guard/hunt scan clocks,
//! `ignore_collisions_until_frame`, `do_final_position`/`final_position`,
//! `ignored_obstacle_id`, `can_path_through_units`, or `last_command_source`
//! — load snapped the Angry Mob bar to the nexus, recloaked a frame early,
//! unlocked script-locked recruits, re-scanned every guard/hunt unit,
//! re-blocked mid-bump movers, left mid-settle units short of the leftover
//! cell, collided enter/dozer units with the building they should ignore,
//! wedged mid-exit units in the factory hull, and re-armed CommandButtonHunt
//! after a player/script cancel.
//!
//! Append a tagged suffix after the historical v9 contain/producer payload
//! in a versioned payload. World version 39 requires the permission records.
//! Restore writes clocks/flags only; it never re-runs create/apply.

use crate::game_logic::HUNT_CMD_FROM_AI;
use crate::game_logic::object::TurretSubState;
use crate::game_logic::{GameLogic, KindOf, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use super::lifecycle_records::LifecycleRecordPayload;
use serde::{de::DeserializeOwned, Deserialize, Serialize};

const OXOB_MAGIC: &[u8; 4] = b"OXOB";
/// v28 saves Object::m_isSelectable alongside other per-object flags.
const OXOB_VERSION: u32 = 28;
/// v27 has the same object payload and omits selectability from the flags.
const OXOB_VERSION_WITHOUT_SELECTABILITY: u32 = 27;

/// Typed OXOB payload indexed by its exact legacy positional body shape.
/// v27 stores the object payload plus a compact morale table without
/// selectability; v28 stores the same payload plus full object flags.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ObjectXferRecordSnapshot {
    V27(ObjectXferPersistPayloadV27),
    V28(ObjectXferPersistWire),
}

// Lifecycle equality is bit equality, not partial floating-point equality.
// Compare exact serde encodings so -0.0 and subnormals remain distinct.
impl PartialEq for ObjectXferRecordSnapshot {
    fn eq(&self, other: &Self) -> bool {
        bincode_legacy::serialize(self).ok() == bincode_legacy::serialize(other).ok()
    }
}
impl Eq for ObjectXferRecordSnapshot {}

fn decode_exact<T: DeserializeOwned + Serialize>(bytes: &[u8]) -> SaveLoadResult<T> {
    use bincode_legacy::Options;
    let value: T = bincode_legacy::DefaultOptions::new()
        .deserialize(bytes)
        .map_err(|error| SaveLoadError::Corrupted(format!("invalid OXOB payload: {error}")))?;
    let encoded = bincode_legacy::serialize(&value)
        .map_err(|error| SaveLoadError::Corrupted(format!("encoding OXOB payload: {error}")))?;
    if encoded != bytes {
        return Err(SaveLoadError::Corrupted(
            "trailing bytes after OXOB payload".into(),
        ));
    }
    Ok(value)
}

fn validate_version(version: u32) -> SaveLoadResult<()> {
    if matches!(version, OXOB_VERSION_WITHOUT_SELECTABILITY | OXOB_VERSION) {
        Ok(())
    } else {
        Err(SaveLoadError::Corrupted(format!(
            "unknown OXOB suffix version {version}"
        )))
    }
}

fn correct_shape(version: u32, snapshot: &ObjectXferRecordSnapshot) -> bool {
    match version {
        OXOB_VERSION_WITHOUT_SELECTABILITY => {
            matches!(snapshot, ObjectXferRecordSnapshot::V27(_))
        }
        OXOB_VERSION => matches!(snapshot, ObjectXferRecordSnapshot::V28(_)),
        _ => false,
    }
}

pub(super) fn decode_legacy_payload(
    version: u32,
    bytes: &[u8],
) -> SaveLoadResult<ObjectXferRecordSnapshot> {
    validate_version(version)?;
    let snapshot = match version {
        OXOB_VERSION_WITHOUT_SELECTABILITY => {
            let (prior, morale): (ObjectXferPersistPayload, Vec<(u32, bool, bool)>) =
                decode_exact(bytes)?;
            ObjectXferRecordSnapshot::V27(ObjectXferPersistPayloadV27 { prior, morale })
        }
        OXOB_VERSION => ObjectXferRecordSnapshot::V28(decode_exact(bytes)?),
        _ => unreachable!("validated OXOB version"),
    };
    validate_typed_payload(version, &snapshot)?;
    Ok(snapshot)
}

pub(super) fn validate_typed_payload(
    version: u32,
    snapshot: &ObjectXferRecordSnapshot,
) -> SaveLoadResult<()> {
    validate_version(version)?;
    if !correct_shape(version, snapshot) {
        return Err(SaveLoadError::Corrupted(
            "wrong OXOB payload shape for record version".into(),
        ));
    }
    if version == OXOB_VERSION
        && match snapshot {
            ObjectXferRecordSnapshot::V28(wire) => {
                wire.flags.iter().any(|flags| flags.selectable.is_none())
            }
            ObjectXferRecordSnapshot::V27(_) => unreachable!("shape checked"),
        }
    {
        return Err(SaveLoadError::Corrupted(
            "missing saved object selectability".into(),
        ));
    }
    validate_finite_wire(&typed_to_canonical_wire(version, snapshot))
}

pub(super) fn encode_typed_payload(
    version: u32,
    snapshot: &ObjectXferRecordSnapshot,
) -> SaveLoadResult<Vec<u8>> {
    validate_typed_payload(version, snapshot)?;
    let result = match snapshot {
        ObjectXferRecordSnapshot::V27(payload) => bincode_legacy::serialize(payload),
        ObjectXferRecordSnapshot::V28(wire) => bincode_legacy::serialize(wire),
    };
    result.map_err(|error| SaveLoadError::Corrupted(format!("encoding OXOB payload: {error}")))
}

fn typed_to_canonical_wire(
    version: u32,
    snapshot: &ObjectXferRecordSnapshot,
) -> ObjectXferPersistWire {
    match snapshot {
        ObjectXferRecordSnapshot::V27(payload) => ObjectXferPersistWire {
            prior: payload.prior.clone(),
            flags: payload
                .morale
                .iter()
                .map(|(object_id, nationalism, fanaticism)| ObjectFlagsPersist {
                    object_id: *object_id,
                    nationalism: *nationalism,
                    fanaticism: *fanaticism,
                    selectable: None,
                })
                .collect(),
            wire_version: version,
        },
        ObjectXferRecordSnapshot::V28(wire) => {
            let mut wire = wire.clone();
            wire.wire_version = version;
            wire
        }
    }
}

fn validate_finite_wire(wire: &ObjectXferPersistWire) -> SaveLoadResult<()> {
    let payload = &wire.prior;
    let finite_objects = payload.objects.iter().all(|row| {
        [
            row.vision_range,
            row.shroud_clearing_range,
            row.shroud_range,
            row.pre_attack_ready_at,
            row.turret_angle_deg,
            row.turret_pitch_deg,
            row.turret_idle_scan_desired_angle_deg,
            row.cheer_timer,
            row.braking,
            row.max_lift,
            row.braking_factor,
            row.preferred_height,
            row.preferred_height_damping,
            row.wander_angle_offset,
            row.wander_offset_increment,
        ]
        .into_iter()
        .all(f32::is_finite)
            && row.health_box_offset.iter().all(|value| value.is_finite())
            && row.final_position.iter().all(|value| value.is_finite())
            && row
                .close_enough_dist
                .is_none_or(|value| value.is_finite())
            && row
                .maintain_pos
                .is_none_or(|value| value.iter().all(|value| value.is_finite()))
            && row.turret_substate <= TurretSubState::Recenter.ordinal()
    });
    if !finite_objects {
        return Err(SaveLoadError::Corrupted(
            "non-finite runtime scalar in OXOB payload".into(),
        ));
    }

    // Nested table owners, finite transport/structure/body values, and roster
    // completeness already have receiver-specific pre-mutation validation with
    // legacy error wording. The core object/flag rows do not, so reject exact
    // duplicates here before any receiver state is touched.
    for ids in [
        wire.flags.iter().map(|row| row.object_id).collect::<Vec<_>>(),
        payload.objects.iter().map(|row| row.object_id).collect::<Vec<_>>(),
    ] {
        let mut seen = std::collections::HashSet::new();
        if !ids.into_iter().all(|id| seen.insert(id)) {
            return Err(SaveLoadError::Corrupted(
                "duplicate owner row in OXOB payload".into(),
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub(crate) struct ObjectXferPersistPayload {
    objects: Vec<ObjectXferPersist>,
    script_status: Vec<ObjectScriptStatusPersist>,
    structures: Vec<StructureTopplePersist>,
    damage_info: Vec<ObjectDamageInfoPersist>,
    transport: Vec<TransportMovementPersist>,
    body_history: Vec<body_damage_history_persist::BodyDamageHistoryPersist>,
    open_contain_rallies: Vec<OpenContainRallyPersist>,
    passenger_fire_permissions: Vec<(u32, bool)>,
    weapon_activity: Vec<(u32, bool, bool)>,
    target_positions: Vec<(u32, bool, [f32; 3])>,
    body_fx_throttles: Vec<(u32, u32, Option<crate::game_logic::combat::DamageType>)>,
    /// Owners whose ActiveBody last-damage record has been cleared for retaliation.
    cleared_last_attackers: Vec<u32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ObjectXferPersistPayloadV27 {
    prior: ObjectXferPersistPayload,
    morale: Vec<(u32, bool, bool)>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ObjectXferPersistWire {
    prior: ObjectXferPersistPayload,
    flags: Vec<ObjectFlagsPersist>,
    #[serde(skip)]
    wire_version: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ObjectFlagsPersist {
    object_id: u32,
    nationalism: bool,
    fanaticism: bool,
    selectable: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct OpenContainRallyPersist {
    object_id: u32,
    point: [f32; 3],
}

#[path = "body_damage_history_persist.rs"]
mod body_damage_history_persist;

#[path = "transport_movement_persist.rs"]
mod transport_movement_persist;
use transport_movement_persist::TransportMovementPersist;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ObjectDamageInfoPersist {
    object_id: u32,
    last_damage_type: Option<crate::game_logic::combat::DamageType>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StructureTopplePersist {
    object_id: u32,
    matrix: [f32; 16],
    runtime: crate::game_logic::host_structure_topple::HostStructureToppleData,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ObjectScriptStatusPersist {
    object_id: u32,
    script_targetable: bool,
    masked: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct ObjectXferPersist {
    object_id: u32,
    pilot_find_vehicle: Option<crate::game_logic::PilotFindVehicleState>,
    disabled_held: bool,
    single_use_command_used: bool,
    ai_attitude: i8,
    custom_indicator_color: Option<u32>,
    vision_range: f32,
    shroud_clearing_range: f32,
    shroud_range: f32,
    pre_attack_ready_at: f32,
    pre_attack_target: Option<u32>,
    consecutive_shot_target: Option<u32>,
    max_shots_to_fire: i32,
    turret_angle_deg: f32,
    turret_pitch_deg: f32,
    turret_idle_scan_next_frame: u32,
    turret_idle_scanning: bool,
    turret_idle_scan_desired_angle_deg: f32,
    turret_idle_scan_index: u32,
    turret_holding: bool,
    turret_hold_until_frame: u32,
    turret_idle_recentering: bool,
    turret_mood_target: bool,
    turret_target_id: Option<u32>,
    turret_force_attacking: bool,
    turret_enabled: bool,
    turret_substate: u8,
    turret_rotating: bool,
    // Retired absolute deadline slot. STLG owns the StealthUpdate countdown.
    temporary_stealth_expires_frame: u32,
    weapon_bonus_solo: u8,
    which_exit_path: u8,
    cheer_timer: f32,
    special_cheering: bool,
    weapon_scatter_targets_unused: [Vec<i32>; 3],
    weapon_scatter_targets_inited: [bool; 3],
    weapon_bonus_horde: bool,
    weapon_bonus_enthusiastic: bool,
    weapon_bonus_subliminal: bool,
    safe_occlusion_frame: u32,
    health_box_offset: [f32; 3],
    last_fire_frame: u32,
    is_recruitable: bool,
    ignore_collisions_until_frame: u32,
    do_final_position: bool,
    final_position: [f32; 3],
    ignored_obstacle_id: Option<u32>,
    can_path_through_units: bool,
    last_command_source: u32,
    /// C++ `m_upgradedLocomotors`.
    locomotor_upgrade: bool,
    /// C++ `m_curLocomotorSet` token (`SET_NORMAL`, `SET_TAXIING`, ...).
    cur_locomotor_set: Option<String>,
    /// C++ Drawable::xfer `m_conditionState` MODELCONDITION_PANICKING
    /// (Drawable.cpp:4927), set by AIPanicState/chooseLocomotorSet(PANIC).
    #[serde(default)]
    is_panicking: bool,
    /// Main's effective braking in host sec²; preserve explicit saved values.
    braking: f32,
    /// C++ `Locomotor::m_maxLift`.
    max_lift: f32,
    /// C++ `Locomotor::m_brakingFactor`.
    braking_factor: f32,
    /// C++ `Locomotor::m_closeEnoughDist` (None = leave the create-time value).
    close_enough_dist: Option<f32>,
    /// C++ close-enough-is-3D flag.
    close_enough_dist_3d: bool,
    /// C++ `Locomotor::m_donutTimer`.
    donut_timer: u32,
    /// C++ `Locomotor::m_preferredHeight`.
    preferred_height: f32,
    /// C++ `Locomotor::m_preferredHeightDamping`.
    preferred_height_damping: f32,
    /// C++ `Locomotor::m_flags` (`LocoFlag` bit order).
    loco_flags: u32,
    /// C++ `Locomotor::m_maintainPos` (None = invalid / unset).
    maintain_pos: Option<[f32; 3]>,
    /// C++ `Locomotor::m_angleOffset`.
    wander_angle_offset: f32,
    /// C++ `Locomotor::m_offsetIncrement`.
    wander_offset_increment: f32,
    /// C++ `Locomotor::getTemplateName`, reloaded by `LocomotorSet::xfer`.
    cur_locomotor_name: Option<String>,
    /// C++ `LocomotorSet::m_validLocomotorSurfaces`.
    valid_locomotor_surfaces: u32,
    /// C++ `LocomotorSet::m_downhillOnly`.
    downhill_only: bool,
}

pub(super) fn capture_record(
    game_logic: &GameLogic,
) -> SaveLoadResult<Option<super::LifecycleRecordSnapshot>> {
    let prior = capture(game_logic);
    if prior.objects.is_empty() {
        return Ok(None);
    }
    let flags = game_logic
        .host_objects()
        .registered()
        .map(|(id, object)| ObjectFlagsPersist {
            object_id: id.0,
            nationalism: object.weapon_bonus_nationalism,
            fanaticism: object.weapon_bonus_fanaticism,
            selectable: Some(object.selectable),
        })
        .collect();
    let payload = ObjectXferPersistWire {
        prior,
        flags,
        wire_version: OXOB_VERSION,
    };
    let payload = ObjectXferRecordSnapshot::V28(payload);
    validate_typed_payload(OXOB_VERSION, &payload)?;
    Ok(Some(super::LifecycleRecordSnapshot::object_xfer(OXOB_VERSION, payload)))
}

#[cfg(test)]
fn append_u32(bytes: &mut Vec<u8>, value: u32) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

#[cfg(test)]
fn append_to_lifecycle_tail(bytes: &mut Vec<u8>, game_logic: &GameLogic) -> SaveLoadResult<()> {
    let Some(record) = capture_record(game_logic)? else {
        return Ok(());
    };
    let LifecycleRecordPayload::ObjectXfer(payload) = record.payload else {
        unreachable!("capture_record builds an OXOB record");
    };
    let encoded = encode_typed_payload(record.version, &payload)?;
    bytes.extend_from_slice(OXOB_MAGIC);
    append_u32(bytes, record.version);
    append_u32(bytes, encoded.len() as u32);
    bytes.extend_from_slice(&encoded);
    Ok(())
}

pub(super) fn prepare(
    records: &super::lifecycle_records::LifecycleRecords<'_>,
) -> SaveLoadResult<Option<ObjectXferPersistWire>> {
    let Some(record) = records.get(OXOB_MAGIC) else {
        return Ok(None);
    };
    let version = record.version();
    let snapshot = if let Some(LifecycleRecordPayload::ObjectXfer(snapshot)) =
        record.typed_payload()
    {
        validate_typed_payload(version, snapshot)?;
        snapshot.clone()
    } else {
        decode_legacy_payload(version, record.payload())?
    };
    Ok(Some(typed_to_canonical_wire(version, &snapshot)))
}

#[cfg(test)]
pub(super) fn decode_lifecycle_tail(bytes: &[u8]) -> SaveLoadResult<Option<ObjectXferPersistWire>> {
    prepare(&super::lifecycle_records::LifecycleRecords::parse(bytes)?)
}

/// Validate owned object continuations before replacing the receiving session.
pub(super) fn validate_owned_object_continuations_before_restore(
    wire: Option<&ObjectXferPersistWire>,
    snapshot: &super::WorldSnapshot,
) -> SaveLoadResult<()> {
    if snapshot.objects.is_empty() {
        return Ok(());
    }
    let wire =
        wire.ok_or_else(|| SaveLoadError::Corrupted("missing passenger-fire continuation".into()))?;
    let mut ids = std::collections::HashSet::new();
    for flags in &wire.flags {
        let id = ObjectId(flags.object_id);
        if !ids.insert(id) || !snapshot.objects.contains_key(&id) {
            return Err(SaveLoadError::Corrupted(
                "invalid object flags continuation owner".into(),
            ));
        }
    }
    if ids.len() != snapshot.objects.len() {
        return Err(SaveLoadError::Corrupted(
            "incomplete object flags continuation owners".into(),
        ));
    }
    let payload = &wire.prior;
    let mut ids = std::collections::HashSet::new();
    for (id, _) in &payload.passenger_fire_permissions {
        if !ids.insert(*id) || !snapshot.objects.contains_key(&ObjectId(*id)) {
            return Err(SaveLoadError::Corrupted(
                "invalid passenger-fire continuation owner".into(),
            ));
        }
    }
    if ids.len() != snapshot.objects.len() {
        return Err(SaveLoadError::Corrupted(
            "incomplete passenger-fire continuation".into(),
        ));
    }
    let mut activity_ids = std::collections::HashSet::new();
    for (id, _, _) in &payload.weapon_activity {
        if !activity_ids.insert(*id) || !snapshot.objects.contains_key(&ObjectId(*id)) {
            return Err(SaveLoadError::Corrupted(
                "invalid weapon-activity continuation owner".into(),
            ));
        }
    }
    if activity_ids.len() != snapshot.objects.len() {
        return Err(SaveLoadError::Corrupted(
            "incomplete weapon-activity continuation".into(),
        ));
    }
    let mut target_ids = std::collections::HashSet::new();
    for (id, _, position) in &payload.target_positions {
        if !target_ids.insert(*id)
            || !snapshot.objects.contains_key(&ObjectId(*id))
            || position.iter().any(|value| !value.is_finite())
        {
            return Err(SaveLoadError::Corrupted(
                "invalid target-position continuation".into(),
            ));
        }
    }
    if target_ids.len() != snapshot.objects.len() {
        return Err(SaveLoadError::Corrupted(
            "incomplete target-position continuation".into(),
        ));
    }
    let mut owners = std::collections::HashSet::new();
    for (id, _, _) in &payload.body_fx_throttles {
        if !owners.insert(*id) || !snapshot.objects.contains_key(&ObjectId(*id)) {
            return Err(SaveLoadError::Corrupted(
                "invalid body FX throttle owner".into(),
            ));
        }
    }
    if owners.len() != snapshot.objects.len() {
        return Err(SaveLoadError::Corrupted(
            "incomplete body FX throttle owners".into(),
        ));
    }
    let mut cleared = std::collections::HashSet::new();
    for id in &payload.cleared_last_attackers {
        if !cleared.insert(*id) || !snapshot.objects.contains_key(&ObjectId(*id)) {
            return Err(SaveLoadError::Corrupted(
                "invalid cleared last-attacker owner".into(),
            ));
        }
    }
    Ok(())
}

/// Inspect the historical XP-only receipt before any receiving-world mutation.
pub(super) fn saved_kill_experience_receipts(
    wire: Option<&ObjectXferPersistWire>,
) -> std::collections::HashSet<ObjectId> {
    wire.into_iter()
        .flat_map(|wire| &wire.prior.body_history)
        .filter(|record| record.kill_experience_awarded)
        .map(|record| ObjectId(record.object_id))
        .collect()
}

#[cfg(test)]
fn apply_from_lifecycle_tail(bytes: &[u8], game_logic: &mut GameLogic) -> SaveLoadResult<()> {
    apply(decode_lifecycle_tail(bytes)?, game_logic).map(|_| ())
}

pub(super) struct AppliedTransportProjection(Vec<TransportMovementPersist>);

impl AppliedTransportProjection {
    /// Check the projection after native14 and the physical data have been restored.
    pub(super) fn validate(&self, game_logic: &GameLogic) -> SaveLoadResult<()> {
        transport_movement_persist::validate_base_ai_projection_after_restore(game_logic, &self.0)
    }
}

pub(super) fn apply(
    wire: Option<ObjectXferPersistWire>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<AppliedTransportProjection> {
    let Some(ObjectXferPersistWire {
        prior: payload,
        flags,
        ..
    }) = wire
    else {
        reset_object_xfer(game_logic);
        return Ok(AppliedTransportProjection(Vec::new()));
    };
    let mut flag_owners = std::collections::HashSet::new();
    for entry in &flags {
        let id = ObjectId(entry.object_id);
        if !flag_owners.insert(id) || game_logic.host_object(id).is_none() {
            return Err(SaveLoadError::Corrupted(
                "invalid saved object flags owner".into(),
            ));
        }
    }
    if flag_owners.len() != game_logic.host_objects().registered_len() {
        return Err(SaveLoadError::Corrupted(
            "incomplete saved object flags owners".into(),
        ));
    }
    body_damage_history_persist::validate(game_logic, &payload.body_history)?;
    let mut cleared = std::collections::HashSet::new();
    for id in &payload.cleared_last_attackers {
        if !cleared.insert(*id) || game_logic.host_object(ObjectId(*id)).is_none() {
            return Err(SaveLoadError::Corrupted(
                "invalid saved cleared last-attacker owner".into(),
            ));
        }
    }
    validate_open_contain_rallies(game_logic, &payload.open_contain_rallies)?;
    let mut ids = std::collections::HashSet::new();
    for (id, _) in &payload.passenger_fire_permissions {
        if !ids.insert(*id) || game_logic.host_object(ObjectId(*id)).is_none() {
            return Err(SaveLoadError::Corrupted(
                "invalid saved passenger-fire permission owner".into(),
            ));
        }
    }
    if ids.len() != game_logic.host_objects().registered_len() {
        return Err(SaveLoadError::Corrupted(
            "incomplete saved passenger-fire permission owners".into(),
        ));
    }
    let mut ids = std::collections::HashSet::new();
    for (id, _, _) in &payload.weapon_activity {
        if !ids.insert(*id) || game_logic.host_object(ObjectId(*id)).is_none() {
            return Err(SaveLoadError::Corrupted(
                "invalid saved weapon-activity owner".into(),
            ));
        }
    }
    if ids.len() != game_logic.host_objects().registered_len() {
        return Err(SaveLoadError::Corrupted(
            "incomplete saved weapon-activity owners".into(),
        ));
    }
    let mut ids = std::collections::HashSet::new();
    for (id, _, position) in &payload.target_positions {
        if !ids.insert(*id)
            || game_logic.host_object(ObjectId(*id)).is_none()
            || position.iter().any(|value| !value.is_finite())
        {
            return Err(SaveLoadError::Corrupted(
                "invalid saved target-position owner or coordinates".into(),
            ));
        }
    }
    if ids.len() != game_logic.host_objects().registered_len() {
        return Err(SaveLoadError::Corrupted(
            "incomplete saved target-position owners".into(),
        ));
    }
    let mut owners = std::collections::HashSet::new();
    for (id, _, _) in &payload.body_fx_throttles {
        if !owners.insert(*id) || game_logic.host_object(ObjectId(*id)).is_none() {
            return Err(SaveLoadError::Corrupted(
                "invalid saved body FX throttle owner".into(),
            ));
        }
    }
    if owners.len() != game_logic.host_objects().registered_len() {
        return Err(SaveLoadError::Corrupted(
            "incomplete saved body FX throttle owners".into(),
        ));
    }
    if payload.body_history.len() != game_logic.host_objects().registered_len() {
        return Err(SaveLoadError::Corrupted(
            "incomplete saved body history owners".into(),
        ));
    }
    transport_movement_persist::validate(game_logic, &payload.transport)?;
    if payload.transport.len() != game_logic.host_objects().registered_len() {
        return Err(SaveLoadError::Corrupted(
            "incomplete saved transport movement owners".into(),
        ));
    }
    validate_structure_records(game_logic, &payload.structures)?;
    let mut damage_ids = std::collections::HashSet::new();
    for entry in &payload.damage_info {
        if !damage_ids.insert(entry.object_id)
            || game_logic.host_object(ObjectId(entry.object_id)).is_none()
        {
            return Err(SaveLoadError::Corrupted(
                "invalid saved body damage-info owner".into(),
            ));
        }
    }
    if damage_ids.len() != game_logic.host_objects().registered_len() {
        return Err(SaveLoadError::Corrupted(
            "incomplete saved body damage-info owners".into(),
        ));
    }
    for entry in &payload.objects {
        let receiving_pilot = game_logic
            .host_object(ObjectId(entry.object_id))
            .is_some_and(|object| object.status.pilot_find_vehicle.is_some());
        if entry.pilot_find_vehicle.is_some() != receiving_pilot {
            return Err(SaveLoadError::Corrupted(format!(
                "saved object {} does not match the receiving PilotFindVehicleUpdate module",
                entry.object_id
            )));
        }
        if game_logic.locomotor_definitions.is_admitted()
            && let Some(name) = entry.cur_locomotor_name.as_deref()
            && game_logic.resolve_receiving_locomotor(name).is_none()
        {
            return Err(SaveLoadError::Corrupted(format!(
                "saved object {} references an unavailable receiving locomotor {name}",
                entry.object_id
            )));
        }
    }
    // Only reset receiving clocks and script state after validation succeeds.
    reset_object_xfer(game_logic);
    let transport = apply_payload(game_logic, payload);
    for entry in flags {
        let object = game_logic
            .host_object_mut(ObjectId(entry.object_id))
            .expect("validated object flags owner");
        object.weapon_bonus_nationalism = entry.nationalism;
        object.weapon_bonus_fanaticism = entry.fanaticism;
        if let Some(selectable) = entry.selectable {
            object.selectable = selectable;
        }
    }
    Ok(AppliedTransportProjection(transport))
}

fn capture(game_logic: &GameLogic) -> ObjectXferPersistPayload {
    // C++ Object::xfer always writes vision/shroud. Restore constructs via
    // new_with_logic_frame, which zeros those ranges, so every host object
    // must be captured — residual-only would drop hijack/S&D/shroud overrides.
    let mut objects = Vec::new();
    for (id, object) in game_logic.host_objects().registered() {
        objects.push(ObjectXferPersist {
            object_id: id.0,
            pilot_find_vehicle: object.status.pilot_find_vehicle,
            disabled_held: object.status.disabled_held,
            single_use_command_used: object.single_use_command_used,
            ai_attitude: object.ai_attitude,
            custom_indicator_color: object.custom_indicator_color,
            vision_range: object.vision_range,
            shroud_clearing_range: object.shroud_clearing_range,
            shroud_range: object.shroud_range,
            pre_attack_ready_at: object.pre_attack_ready_at,
            pre_attack_target: object.pre_attack_target.map(|id| id.0),
            consecutive_shot_target: object.consecutive_shot_target.map(|id| id.0),
            max_shots_to_fire: object.max_shots_to_fire,
            turret_angle_deg: object.turret_ai.turret_angle_deg,
            turret_pitch_deg: object.turret_ai.turret_pitch_deg,
            turret_idle_scan_next_frame: object.turret_ai.turret_idle_scan_next_frame,
            turret_idle_scanning: object.turret_ai.turret_idle_scanning,
            turret_idle_scan_desired_angle_deg: object.turret_ai.turret_idle_scan_desired_angle_deg,
            turret_idle_scan_index: object.turret_ai.turret_idle_scan_index,
            turret_holding: object.turret_ai.turret_holding,
            turret_hold_until_frame: object.turret_ai.turret_hold_until_frame,
            turret_idle_recentering: object.turret_ai.turret_idle_recentering,
            turret_mood_target: object.turret_ai.turret_mood_target,
            turret_target_id: object.turret_ai.turret_target_id.map(|id| id.0),
            turret_force_attacking: object.turret_ai.turret_force_attacking,
            turret_enabled: object.turret_ai.turret_enabled,
            turret_substate: object.turret_ai.turret_substate.ordinal(),
            turret_rotating: object.turret_ai.turret_rotating,
            temporary_stealth_expires_frame: 0,
            weapon_bonus_solo: object.weapon_bonus_solo,
            which_exit_path: object.which_exit_path,
            cheer_timer: object.cheer_timer,
            special_cheering: object_has_special_cheering(object),
            weapon_scatter_targets_unused: object.weapon_scatter_targets_unused.clone(),
            weapon_scatter_targets_inited: object.weapon_scatter_targets_inited,
            weapon_bonus_horde: object.weapon_bonus_horde,
            weapon_bonus_enthusiastic: object.weapon_bonus_enthusiastic,
            weapon_bonus_subliminal: object.weapon_bonus_subliminal,
            safe_occlusion_frame: object.safe_occlusion_frame,
            health_box_offset: object.health_box_offset,
            last_fire_frame: object.last_fire_frame,
            is_recruitable: object.is_recruitable,
            ignore_collisions_until_frame: object.ignore_collisions_until_frame,
            do_final_position: object.do_final_position,
            final_position: object.final_position.to_array(),
            ignored_obstacle_id: object.ignored_obstacle_id.map(|id| id.0),
            can_path_through_units: object.can_path_through_units,
            last_command_source: object.last_command_source,
            locomotor_upgrade: object.locomotor_upgrade,
            cur_locomotor_set: object.jet_ai.cur_locomotor_set.clone(),
            is_panicking: object.is_panicking,
            braking: object.braking,
            max_lift: object.max_lift,
            braking_factor: object.braking_factor,
            close_enough_dist: object.close_enough_dist,
            close_enough_dist_3d: object.close_enough_dist_3d,
            donut_timer: object.donut_timer,
            preferred_height: object.loco_preferred_height,
            preferred_height_damping: object.loco_preferred_height_damping,
            loco_flags: pack_loco_flags(object),
            maintain_pos: object.maintain_pos.map(|p| [p.x, p.y, p.z]),
            wander_angle_offset: object.wander_angle_offset,
            wander_offset_increment: object.wander_offset_increment,
            cur_locomotor_name: object.cur_locomotor_name.clone(),
            valid_locomotor_surfaces: object.locomotor_surfaces,
            downhill_only: object.downhill_only,
        });
    }
    let script_status = game_logic
        .host_objects()
        .registered()
        .map(|(id, object)| ObjectScriptStatusPersist {
            object_id: id.0,
            script_targetable: object.script_targetable,
            masked: object.status.masked,
        })
        .collect();
    let structures = game_logic
        .host_objects()
        .registered()
        .filter_map(|(id, object)| {
            object
                .structure_topple_data
                .as_ref()
                .map(|runtime| StructureTopplePersist {
                    object_id: id.0,
                    matrix: object.get_transform_matrix().to_cols_array(),
                    runtime: runtime.clone(),
                })
        })
        .collect();
    let mut damage_info: Vec<_> = game_logic
        .host_objects()
        .registered()
        .map(|(id, object)| ObjectDamageInfoPersist {
            object_id: id.0,
            last_damage_type: object.last_damage_info_type,
        })
        .collect();
    damage_info.sort_by_key(|entry| entry.object_id);
    let mut open_contain_rallies: Vec<_> = game_logic
        .host_objects()
        .registered()
        .filter_map(|(id, object)| {
            object
                .open_contain_rally_point
                .map(|point| OpenContainRallyPersist {
                    object_id: id.0,
                    point: point.to_array(),
                })
        })
        .collect();
    open_contain_rallies.sort_by_key(|entry| entry.object_id);
    let mut passenger_fire_permissions: Vec<_> = game_logic
        .host_objects()
        .registered()
        .map(|(id, object)| (id.0, object.passengers_allowed_to_fire))
        .collect();
    passenger_fire_permissions.sort_by_key(|entry| entry.0);
    let mut weapon_activity: Vec<_> = game_logic
        .host_objects()
        .registered()
        .map(|(id, object)| {
            (
                id.0,
                object.status.is_aiming_weapon,
                object.status.is_firing_weapon,
            )
        })
        .collect();
    weapon_activity.sort_by_key(|entry| entry.0);
    let mut target_positions: Vec<_> = game_logic
        .host_objects()
        .registered()
        .map(|(id, object)| {
            (
                id.0,
                object.target_location.is_some(),
                object
                    .target_location
                    .unwrap_or(glam::Vec3::ZERO)
                    .to_array(),
            )
        })
        .collect();
    target_positions.sort_by_key(|entry| entry.0);
    let mut body_fx_throttles: Vec<_> = game_logic
        .host_objects()
        .registered()
        .map(|(id, object)| (id.0, object.next_damage_fx_time, object.last_damage_fx_done))
        .collect();
    body_fx_throttles.sort_by_key(|entry| entry.0);
    let mut cleared_last_attackers: Vec<_> = game_logic
        .host_objects()
        .registered()
        .filter_map(|(id, object)| object.last_damage_cleared.then_some(id.0))
        .collect();
    cleared_last_attackers.sort_unstable();
    ObjectXferPersistPayload {
        objects,
        script_status,
        structures,
        damage_info,
        transport: transport_movement_persist::capture(game_logic),
        body_history: body_damage_history_persist::capture(game_logic),
        open_contain_rallies,
        passenger_fire_permissions,
        weapon_activity,
        target_positions,
        body_fx_throttles,
        cleared_last_attackers,
    }
}

fn validate_structure_records(
    game_logic: &GameLogic,
    records: &[StructureTopplePersist],
) -> SaveLoadResult<()> {
    let mut ids = std::collections::HashSet::new();
    for entry in records {
        let data = &entry.runtime;
        let object = game_logic
            .host_object(ObjectId(entry.object_id))
            .ok_or_else(|| {
                SaveLoadError::Corrupted("saved StructureTopple owner is absent".into())
            })?;
        let values = [
            data.dir_x,
            data.dir_y,
            data.topple_velocity,
            data.accumulated_angle,
            data.structural_integrity,
            data.structural_decay,
            data.lean_radians,
            data.last_crushed_location,
            data.building_height,
            data.facing_width,
            data.crush_damage,
            data.crush_radius,
            data.major_radius,
            data.minor_radius,
            data.orientation,
            data.building_x,
            data.building_y,
            data.building_z,
            data.delay_burst_x,
            data.delay_burst_y,
            data.delay_burst_z,
            data.last_polled_angle,
        ];
        if !ids.insert(entry.object_id)
            || !object.thing().template.authored_structure_topple
            || object
                .thing()
                .template
                .structure_topple_definition
                .as_ref()
                .is_some_and(Result::is_err)
            || !entry.matrix.iter().all(|value| value.is_finite())
            || !values.iter().all(|value| value.is_finite())
            || !data.angle_fx.iter().all(|(angle, _)| angle.is_finite())
            || !data.pending_fx.iter().all(|effect| {
                [effect.x, effect.y, effect.z]
                    .iter()
                    .all(|value| value.is_finite())
            })
        {
            return Err(SaveLoadError::Corrupted(
                "invalid saved StructureTopple state or receiving module".into(),
            ));
        }
    }
    Ok(())
}

fn validate_open_contain_rallies(
    game_logic: &GameLogic,
    records: &[OpenContainRallyPersist],
) -> SaveLoadResult<()> {
    let mut ids = std::collections::HashSet::new();
    for entry in records {
        let object = game_logic
            .host_object(ObjectId(entry.object_id))
            .ok_or_else(|| {
                SaveLoadError::Corrupted("saved OpenContain rally owner is absent".into())
            })?;
        if object.thing().template.contain_module.kind == crate::game_logic::ContainModuleKind::None
        {
            return Err(SaveLoadError::Corrupted(
                "saved OpenContain rally owner has no receiving contain module".into(),
            ));
        }
        if !ids.insert(entry.object_id) {
            return Err(SaveLoadError::Corrupted(
                "duplicate saved OpenContain rally owner".into(),
            ));
        }
    }
    Ok(())
}

fn reset_object_xfer(game_logic: &mut GameLogic) {
    transport_movement_persist::reset(game_logic);
    body_damage_history_persist::apply(game_logic, Vec::new());
    let ids: Vec<ObjectId> = game_logic
        .host_objects()
        .registered_keys()
        .copied()
        .collect();
    for id in ids {
        let Some(object) = game_logic.host_objects_mut().get_mut(&id) else {
            continue;
        };
        object.script_targetable = false;
        object.status.masked = false;
        object.structure_topple_data = None;
        object.last_damage_info_type = None;
        object.last_damage_fx_done = None;
        object.next_damage_fx_time = 0;
        object.set_held_mask_without_callbacks(false);
        object.single_use_command_used = false;
        object.ai_attitude = 0;
        object.custom_indicator_color = None;
        object.pre_attack_ready_at = 0.0;
        object.pre_attack_target = None;
        object.consecutive_shot_target = None;
        object.max_shots_to_fire = -1;
        object.turret_ai.turret_idle_scan_next_frame = 0;
        object.turret_ai.turret_idle_scanning = false;
        object.turret_ai.turret_holding = false;
        object.turret_ai.turret_hold_until_frame = 0;
        object.turret_ai.turret_idle_recentering = false;
        object.turret_ai.turret_mood_target = false;
        object.turret_ai.turret_target_id = None;
        object.turret_ai.turret_force_attacking = false;
        object.turret_ai.turret_substate = TurretSubState::Idle;
        object.turret_ai.turret_rotating = false;
        object.weapon_bonus_solo = 0;
        object.is_receiving_difficulty_bonus = false;
        object.which_exit_path = 0;
        object.open_contain_rally_point = None;
        object.cheer_timer = 0.0;
        set_object_special_cheering(object, false);
        object.weapon_scatter_targets_unused = Default::default();
        object.weapon_scatter_targets_inited = [false; 3];
        object.weapon_bonus_horde = false;
        object.weapon_bonus_nationalism = false;
        object.weapon_bonus_fanaticism = false;
        object.weapon_bonus_enthusiastic = false;
        object.weapon_bonus_subliminal = false;
        object.health_box_offset = [0.0; 3];
        object.last_fire_frame = 0;
        object.is_recruitable = true;
        object.selectable = object.is_kind_of(KindOf::Selectable);
        object.ignore_collisions_until_frame = 0;
        object.do_final_position = false;
        object.final_position = glam::Vec3::ZERO;
        object.ignored_obstacle_id = None;
        object.can_path_through_units = false;
        object.last_command_source = HUNT_CMD_FROM_AI;
        object.locomotor_upgrade = false;
        object.jet_ai.cur_locomotor_set = None;
        object.is_panicking = false;
    }
}

fn apply_payload(
    game_logic: &mut GameLogic,
    payload: ObjectXferPersistPayload,
) -> Vec<TransportMovementPersist> {
    for (id, deadline, damage_type) in payload.body_fx_throttles {
        if let Some(object) = game_logic.host_objects_mut().get_mut(&ObjectId(id)) {
            object.next_damage_fx_time = deadline;
            object.last_damage_fx_done = damage_type;
        }
    }
    for (id, present, position) in payload.target_positions {
        if let Some(object) = game_logic.host_objects_mut().get_mut(&ObjectId(id)) {
            object.target_location = present.then(|| glam::Vec3::from_array(position));
        }
    }
    for (id, aiming, firing) in payload.weapon_activity {
        if let Some(object) = game_logic.host_objects_mut().get_mut(&ObjectId(id)) {
            object.status.is_aiming_weapon = aiming;
            object.status.is_firing_weapon = firing;
        }
    }
    for (id, allowed) in payload.passenger_fire_permissions {
        if let Some(object) = game_logic.host_objects_mut().get_mut(&ObjectId(id)) {
            object.passengers_allowed_to_fire = allowed;
        }
    }
    transport_movement_persist::apply(game_logic, &payload.transport);
    body_damage_history_persist::apply(game_logic, payload.body_history);
    for id in payload.cleared_last_attackers {
        game_logic
            .host_object_mut(ObjectId(id))
            .expect("validated cleared last-attacker owner")
            .last_damage_cleared = true;
    }
    let object_ids: Vec<ObjectId> = game_logic
        .host_objects()
        .registered_keys()
        .copied()
        .collect();
    for id in object_ids {
        if let Some(object) = game_logic.host_objects_mut().get_mut(&id) {
            object.open_contain_rally_point = None;
        }
    }
    for entry in payload.open_contain_rallies {
        if let Some(object) = game_logic
            .host_objects_mut()
            .get_mut(&ObjectId(entry.object_id))
        {
            object.open_contain_rally_point = Some(glam::Vec3::from_array(entry.point));
        }
    }
    // Original Object::xfer restores raw status; it does not replay mask or
    // script commands. The receiving world already owns these exact objects.
    for entry in payload.damage_info {
        if let Some(object) = game_logic
            .host_objects_mut()
            .get_mut(&ObjectId(entry.object_id))
        {
            object.last_damage_info_type = entry.last_damage_type;
        }
    }
    for entry in payload.structures {
        if let Some(object) = game_logic
            .host_objects_mut()
            .get_mut(&ObjectId(entry.object_id))
        {
            object.restore_owned_structure_topple(
                entry.runtime,
                glam::Mat4::from_cols_array(&entry.matrix),
            );
        }
    }
    for entry in payload.script_status {
        if let Some(object) = game_logic
            .host_objects_mut()
            .get_mut(&ObjectId(entry.object_id))
        {
            object.script_targetable = entry.script_targetable;
            object.status.masked = entry.masked;
        }
    }
    for entry in payload.objects {
        let id = ObjectId(entry.object_id);
        let selected_locomotor = entry
            .cur_locomotor_name
            .as_deref()
            .and_then(|name| game_logic.resolve_receiving_locomotor(name));
        if let Some(object) = game_logic.objects.get_mut(&id) {
            object.status.pilot_find_vehicle = entry.pilot_find_vehicle;
            object.set_held_mask_without_callbacks(entry.disabled_held);
            object.single_use_command_used = entry.single_use_command_used;
            object.ai_attitude = entry.ai_attitude;
            object.custom_indicator_color = entry.custom_indicator_color;
            object.vision_range = entry.vision_range;
            object.shroud_clearing_range = entry.shroud_clearing_range;
            object.shroud_range = entry.shroud_range;
            object.pre_attack_ready_at = entry.pre_attack_ready_at;
            object.pre_attack_target = entry.pre_attack_target.map(ObjectId);
            object.consecutive_shot_target = entry.consecutive_shot_target.map(ObjectId);
            object.max_shots_to_fire = entry.max_shots_to_fire;
            object.turret_ai.turret_angle_deg = entry.turret_angle_deg;
            object.turret_ai.turret_pitch_deg = entry.turret_pitch_deg;
            object.turret_ai.turret_idle_scan_next_frame = entry.turret_idle_scan_next_frame;
            object.turret_ai.turret_idle_scanning = entry.turret_idle_scanning;
            object.turret_ai.turret_idle_scan_desired_angle_deg = entry.turret_idle_scan_desired_angle_deg;
            object.turret_ai.turret_idle_scan_index = entry.turret_idle_scan_index;
            object.turret_ai.turret_holding = entry.turret_holding;
            object.turret_ai.turret_hold_until_frame = entry.turret_hold_until_frame;
            object.turret_ai.turret_idle_recentering = entry.turret_idle_recentering;
            object.turret_ai.turret_mood_target = entry.turret_mood_target;
            object.turret_ai.turret_target_id = entry.turret_target_id.map(ObjectId);
            object.turret_ai.turret_force_attacking = entry.turret_force_attacking;
            object.turret_ai.turret_enabled = entry.turret_enabled;
            object.turret_ai.turret_substate = TurretSubState::from_ordinal(entry.turret_substate);
            object.turret_ai.turret_rotating = entry.turret_rotating;
            object.weapon_bonus_solo = entry.weapon_bonus_solo;
            object.is_receiving_difficulty_bonus = entry.weapon_bonus_solo != 0;
            object.which_exit_path = entry.which_exit_path;
            object.cheer_timer = entry.cheer_timer;
            set_object_special_cheering(object, entry.special_cheering);
            object.weapon_scatter_targets_unused = entry.weapon_scatter_targets_unused;
            object.weapon_scatter_targets_inited = entry.weapon_scatter_targets_inited;
            object.weapon_bonus_horde = entry.weapon_bonus_horde;
            object.weapon_bonus_enthusiastic = entry.weapon_bonus_enthusiastic;
            object.weapon_bonus_subliminal = entry.weapon_bonus_subliminal;
            object.safe_occlusion_frame = entry.safe_occlusion_frame;
            object.health_box_offset = entry.health_box_offset;
            object.last_fire_frame = entry.last_fire_frame;
            object.is_recruitable = entry.is_recruitable;
            object.ignore_collisions_until_frame = entry.ignore_collisions_until_frame;
            object.do_final_position = entry.do_final_position;
            object.final_position = glam::Vec3::from_array(entry.final_position);
            object.ignored_obstacle_id = entry.ignored_obstacle_id.map(ObjectId);
            object.can_path_through_units = entry.can_path_through_units;
            object.last_command_source = entry.last_command_source;
            object.selected_locomotor_definition = None;
            object.cur_locomotor_name = entry.cur_locomotor_name;
            // Definition facts come from the receiving world; transferred
            // motion, arrival, and pose remain runtime state below.
            if let Some(binding) = selected_locomotor {
                // Guard/panic capsules restored their explicit wander width
                // first; keep it through this definition reconstruction.
                let saved_width = (object.panic_runtime.is_some()
                    || object.unit_ai_runtime.guard_phase().is_some())
                .then_some(object.wander_width_factor);
                crate::game_logic::locomotor_bootstrap::apply_host_locomotor_template_facts(
                    object, &binding,
                );
                if let Some(width) = saved_width {
                    object.wander_width_factor = width;
                }
            }
            object.restore_saved_locomotor(entry.locomotor_upgrade, entry.cur_locomotor_set);
            object.is_panicking = entry.is_panicking;
            object.braking = entry.braking;
            object.max_lift = entry.max_lift;
            object.braking_factor = entry.braking_factor;
            object.close_enough_dist = entry.close_enough_dist;
            object.close_enough_dist_3d = entry.close_enough_dist_3d;
            object.donut_timer = entry.donut_timer;
            object.loco_preferred_height = entry.preferred_height;
            object.loco_preferred_height_damping = entry.preferred_height_damping;
            apply_loco_flags(object, entry.loco_flags);
            object.maintain_pos = entry.maintain_pos.map(glam::Vec3::from_array);
            object.wander_angle_offset = entry.wander_angle_offset;
            object.wander_offset_increment = entry.wander_offset_increment;
            object.locomotor_surfaces = entry.valid_locomotor_surfaces;
            object.downhill_only = entry.downhill_only;
        }
    }
    payload.transport
}

fn pack_loco_flags(object: &crate::game_logic::Object) -> u32 {
    let mut flags = 0u32;
    let mut set = |bit: u32, on: bool| {
        if on {
            flags |= 1 << bit;
        }
    };
    // C++ LocoFlag order (Locomotor.h:397-408).
    set(0, object.is_braking);
    set(1, object.allow_invalid_position);
    set(2, object.maintain_pos_valid);
    set(3, object.precise_z_pos);
    set(4, object.no_slow_down_as_approaching_dest);
    set(5, object.over_water);
    set(6, object.ultra_accurate);
    set(7, object.moving_backwards);
    set(8, object.doing_three_point_turn);
    set(9, object.is_climbing);
    set(10, object.close_enough_dist_3d);
    set(11, object.wander_offset_increasing);
    flags
}

fn apply_loco_flags(object: &mut crate::game_logic::Object, flags: u32) {
    let on = |bit: u32| flags & (1 << bit) != 0;
    object.is_braking = on(0);
    object.allow_invalid_position = on(1);
    object.maintain_pos_valid = on(2);
    object.precise_z_pos = on(3);
    object.no_slow_down_as_approaching_dest = on(4);
    object.over_water = on(5);
    object.ultra_accurate = on(6);
    object.moving_backwards = on(7);
    object.doing_three_point_turn = on(8);
    object.is_climbing = on(9);
    object.close_enough_dist_3d = on(10);
    object.wander_offset_increasing = on(11);
}

fn special_cheering_mask() -> u128 {
    1u128 << crate::game_logic::host_enum_table_residual::special_cheering_model_bit()
}

fn object_has_special_cheering(object: &crate::game_logic::Object) -> bool {
    object.model_condition_bits & special_cheering_mask() != 0
}

fn set_object_special_cheering(object: &mut crate::game_logic::Object, on: bool) {
    let mask = special_cheering_mask();
    if on {
        object.model_condition_bits |= mask;
    } else {
        object.model_condition_bits &= !mask;
    }
}

#[cfg(test)]
#[path = "locomotor_restore_tests.rs"]
mod locomotor_restore_tests;

pub(super) fn validate_base_ai_projection_before_restore(
    wire: Option<&ObjectXferPersistWire>,
    snapshot: &super::WorldSnapshot,
) -> SaveLoadResult<()> {
    let Some(wire) = wire else {
        return Ok(());
    };
    transport_movement_persist::validate_base_ai_projection_before_restore(
        &wire.prior.transport,
        snapshot,
    )
}
