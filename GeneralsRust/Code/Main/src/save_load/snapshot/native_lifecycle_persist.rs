//! Native authored module identity and continuation, at a structural tail boundary.
//! None is legacy/unbound; Some(empty) is an explicitly empty native roster.
use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use super::ObjectSnapshot;
use crate::game_logic::native_lifecycle::{EmpUpdateState, NativeLifecycleRuntime, NativeLifecycleState};
use crate::game_logic::native_lifecycle_definition::{EmpUpdateDefinition, FireOclAfterCooldownDefinition, FireWeaponUpdateDefinition, HeightDieDefinition, NativeLifecycleDefinition, NativeLifecycleKind};
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

const TAG: &[u8; 4] = b"NLFC";
const VERSION: u32 = 3;

#[derive(Serialize, Deserialize)]
pub(super) struct Record {
    object_id: u32,
    runtime: Option<NativeLifecycleRuntime>,
    initial_transport_payload_created: bool,
}
/// Exact positional predecessor: old Main admitted initial payload at creation,
/// so importing its absent latch must not manufacture a second passenger set.
#[derive(Serialize, Deserialize)]
struct RecordV1 {
    object_id: u32,
    runtime: Option<NativeLifecycleRuntime>,
}
#[derive(Serialize, Deserialize)]
struct PayloadV1 {
    hulk_max_lifetime_override: i32,
    records: Vec<RecordV1>,
}
#[derive(Serialize, Deserialize)]
struct Payload {
    hulk_max_lifetime_override: i32,
    records: Vec<Record>,
}
/// Typed schema representation is defined before the decoded live-owner form.

/// Schema-100 typed native lifecycle continuation. Positional bincode framing
/// is not wire state; HeightDie/EMP floats retain exact IEEE bits. A `None`
/// transport latch is the v1 outer shape, not a semantic payload-created value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NativeLifecycleRecordSnapshot {
    pub hulk_max_lifetime_override: i32,
    pub records: Vec<NativeLifecycleObjectSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NativeLifecycleObjectSnapshot {
    pub object_id: u32,
    pub runtime: Option<NativeLifecycleRuntimeSnapshot>,
    pub initial_transport_payload_created: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NativeLifecycleRuntimeSnapshot {
    pub definitions: Vec<NativeLifecycleDefinitionSnapshot>,
    pub states: Vec<NativeLifecycleStateSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NativeLifecycleDefinitionSnapshot {
    pub module_tag: Option<String>,
    pub kind: NativeLifecycleKindSnapshot,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum NativeLifecycleKindSnapshot {
    Lifetime(generals_sim::object::lifetime::LifetimeFrameRange),
    Deletion(generals_sim::object::lifetime::LifetimeFrameRange),
    HeightDie(HeightDieDefinitionSnapshot),
    FireWeapon(FireWeaponUpdateDefinition),
    Emp(EmpUpdateDefinitionSnapshot),
    FireOclAfterCooldown(FireOclAfterCooldownDefinition),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeightDieDefinitionSnapshot {
    pub target_height_bits: u32,
    pub target_height_includes_structures: bool,
    pub only_when_moving_down: bool,
    pub destroy_attached_particles_at_height_bits: u32,
    pub snap_to_ground_on_death: bool,
    pub initial_delay: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmpUpdateDefinitionSnapshot {
    pub lifetime_frames: u32,
    pub start_fade_frames: u32,
    pub disabled_duration_frames: u32,
    pub start_scale_bits: u32,
    pub target_scale_min_bits: u32,
    pub target_scale_max_bits: u32,
    pub radius_bits: u32,
    pub start_color_bits: [u32; 3],
    pub end_color_bits: [u32; 3],
    pub sparks: Option<std::sync::Arc<str>>,
    pub sparks_per_cubic_foot_bits: u32,
    pub exempts_own_buildings: bool,
    pub exempts_non_structure_allies: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum NativeLifecycleStateSnapshot {
    Lifetime { die_frame: u32, active: bool },
    Deletion { die_frame: u32, active: bool },
    HeightDie {
        earliest_frame: u32,
        last_position_bits: [u32; 3],
        has_died: bool,
        particles_destroyed: bool,
    },
    FireWeapon {
        initial_delay_frame: u32,
        weapon: Option<crate::game_logic::host_temporary_weapon_behavior::TemporaryWeaponRuntimeState>,
    },
    Emp(EmpUpdateStateSnapshot),
    FireOclAfterCooldown {
        valid: bool,
        consecutive_shots: u32,
        start_frame: u32,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmpUpdateStateSnapshot {
    pub active: bool,
    pub fade_frame: u32,
    pub die_frame: u32,
    pub current_scale_bits: u32,
    pub target_scale_bits: u32,
}

pub(crate) fn validate_typed_payload(
    version: u32,
    row: &NativeLifecycleRecordSnapshot,
) -> SaveLoadResult<()> {
    if !matches!(version, 1 | 2 | VERSION) {
        return Err(corrupted("unknown version"));
    }
    let mut seen = HashSet::new();
    for record in &row.records {
        if record.object_id == 0 || !seen.insert(record.object_id) {
            return Err(corrupted("invalid or duplicate native lifecycle owner"));
        }
        if (version == 1) == record.initial_transport_payload_created.is_some() {
            return Err(corrupted("invalid transport-latch field shape for record version"));
        }
        if let Some(runtime) = &record.runtime {
            validate_runtime_typed(runtime)?;
        }
    }
    Ok(())
}

fn validate_runtime_typed(runtime: &NativeLifecycleRuntimeSnapshot) -> SaveLoadResult<()> {
    if runtime.definitions.len() != runtime.states.len() {
        return Err(corrupted("native lifecycle definition/state length mismatch"));
    }
    let mut tags = HashSet::new();
    for (definition, state) in runtime.definitions.iter().zip(&runtime.states) {
        if let Some(tag) = &definition.module_tag {
            if !tags.insert(tag) {
                return Err(corrupted("duplicate native lifecycle module tag"));
            }
        }
        let shape = match (&definition.kind, state) {
            (NativeLifecycleKindSnapshot::Lifetime(_), NativeLifecycleStateSnapshot::Lifetime { .. })
            | (NativeLifecycleKindSnapshot::Deletion(_), NativeLifecycleStateSnapshot::Deletion { .. })
            | (NativeLifecycleKindSnapshot::HeightDie(_), NativeLifecycleStateSnapshot::HeightDie { .. })
            | (NativeLifecycleKindSnapshot::FireWeapon(_), NativeLifecycleStateSnapshot::FireWeapon { .. })
            | (NativeLifecycleKindSnapshot::Emp(_), NativeLifecycleStateSnapshot::Emp(_))
            | (NativeLifecycleKindSnapshot::FireOclAfterCooldown(_), NativeLifecycleStateSnapshot::FireOclAfterCooldown { .. }) => true,
            _ => false,
        };
        if !shape {
            return Err(corrupted("native lifecycle definition/state kind mismatch"));
        }
        match &definition.kind {
            NativeLifecycleKindSnapshot::Lifetime(range)
            | NativeLifecycleKindSnapshot::Deletion(range) if range.minimum > range.maximum => {
                return Err(corrupted("invalid native lifetime range"));
            }
            NativeLifecycleKindSnapshot::HeightDie(height)
                if !f32::from_bits(height.target_height_bits).is_finite()
                    || !f32::from_bits(height.destroy_attached_particles_at_height_bits).is_finite() =>
            {
                return Err(corrupted("non-finite HeightDie definition"));
            }
            NativeLifecycleKindSnapshot::Emp(emp)
                if emp.start_fade_frames >= emp.lifetime_frames
                    || ![
                        emp.start_scale_bits,
                        emp.target_scale_min_bits,
                        emp.target_scale_max_bits,
                        emp.radius_bits,
                        emp.sparks_per_cubic_foot_bits,
                    ]
                    .iter()
                    .all(|bits| f32::from_bits(*bits).is_finite())
                    || emp.start_color_bits.iter().chain(emp.end_color_bits.iter()).any(|bits| {
                        !(0.0..=1.0).contains(&f32::from_bits(*bits))
                    }) =>
            {
                return Err(corrupted("invalid EMP definition"));
            }
            NativeLifecycleKindSnapshot::FireOclAfterCooldown(definition) if definition.slot >= 3 => {
                return Err(corrupted("invalid FireOCL weapon slot"));
            }
            _ => {}
        }
        if let NativeLifecycleStateSnapshot::Emp(state) = state {
            if !f32::from_bits(state.current_scale_bits).is_finite()
                || !f32::from_bits(state.target_scale_bits).is_finite()
            {
                return Err(corrupted("non-finite EMP runtime state"));
            }
        }
        if let NativeLifecycleStateSnapshot::HeightDie { last_position_bits, .. } = state {
            if last_position_bits.iter().any(|bits| !f32::from_bits(*bits).is_finite()) {
                return Err(corrupted("non-finite HeightDie runtime state"));
            }
        }
    }
    Ok(())
}

pub(crate) fn encode_typed_payload(
    version: u32,
    row: &NativeLifecycleRecordSnapshot,
) -> SaveLoadResult<Vec<u8>> {
    validate_typed_payload(version, row)?;
    match version {
        1 => bincode_legacy::serialize(&PayloadV1 {
            hulk_max_lifetime_override: row.hulk_max_lifetime_override,
            records: row.records.iter().map(|record| RecordV1 {
                object_id: record.object_id,
                runtime: record.runtime.as_ref().map(runtime_from_typed),
            }).collect(),
        }).map_err(corrupted),
        2 | VERSION => bincode_legacy::serialize(&Payload {
            hulk_max_lifetime_override: row.hulk_max_lifetime_override,
            records: row.records.iter().map(|record| Record {
                object_id: record.object_id,
                runtime: record.runtime.as_ref().map(runtime_from_typed),
                initial_transport_payload_created: record
                    .initial_transport_payload_created
                    .expect("validated transport latch"),
            }).collect(),
        }).map_err(corrupted),
        _ => unreachable!("validated above"),
    }
}

pub(crate) fn decode_legacy_payload(
    version: u32,
    bytes: &[u8],
) -> SaveLoadResult<NativeLifecycleRecordSnapshot> {
    let row = match version {
        1 => {
            let (payload, used): (PayloadV1, usize) =
                bincode::serde::decode_from_slice(bytes, bincode::config::legacy()).map_err(corrupted)?;
            if used != bytes.len() {
                return Err(corrupted("trailing or duplicate records"));
            }
            NativeLifecycleRecordSnapshot {
                hulk_max_lifetime_override: payload.hulk_max_lifetime_override,
                records: payload.records.into_iter().map(|record| NativeLifecycleObjectSnapshot {
                    object_id: record.object_id,
                    runtime: record.runtime.as_ref().map(runtime_to_typed),
                    initial_transport_payload_created: None,
                }).collect(),
            }
        }
        2 | VERSION => {
            let (payload, used): (Payload, usize) =
                bincode::serde::decode_from_slice(bytes, bincode::config::legacy()).map_err(corrupted)?;
            if used != bytes.len() {
                return Err(corrupted("trailing or duplicate records"));
            }
            NativeLifecycleRecordSnapshot {
                hulk_max_lifetime_override: payload.hulk_max_lifetime_override,
                records: payload.records.into_iter().map(|record| NativeLifecycleObjectSnapshot {
                    object_id: record.object_id,
                    runtime: record.runtime.as_ref().map(runtime_to_typed),
                    initial_transport_payload_created: Some(record.initial_transport_payload_created),
                }).collect(),
            }
        }
        _ => return Err(corrupted("unknown version")),
    };
    validate_typed_payload(version, &row)?;
    Ok(row)
}

pub(super) fn records_from_typed(
    version: u32,
    row: &NativeLifecycleRecordSnapshot,
) -> SaveLoadResult<Vec<Record>> {
    validate_typed_payload(version, row)?;
    Ok(row.records.iter().map(|record| Record {
        object_id: record.object_id,
        runtime: record.runtime.as_ref().map(runtime_from_typed),
        // v1 historically means the old factory already created its payload.
        initial_transport_payload_created: record.initial_transport_payload_created.unwrap_or(true),
    }).collect())
}

fn runtime_to_typed(runtime: &NativeLifecycleRuntime) -> NativeLifecycleRuntimeSnapshot {
    NativeLifecycleRuntimeSnapshot {
        definitions: runtime.definitions.iter().map(definition_to_typed).collect(),
        states: runtime.states.iter().map(state_to_typed).collect(),
    }
}

fn runtime_from_typed(runtime: &NativeLifecycleRuntimeSnapshot) -> NativeLifecycleRuntime {
    NativeLifecycleRuntime {
        definitions: runtime.definitions.iter().map(definition_from_typed).collect(),
        states: runtime.states.iter().map(state_from_typed).collect(),
    }
}

fn definition_to_typed(definition: &NativeLifecycleDefinition) -> NativeLifecycleDefinitionSnapshot {
    NativeLifecycleDefinitionSnapshot {
        module_tag: definition.module_tag.clone(),
        kind: match &definition.kind {
            NativeLifecycleKind::Lifetime(range) => NativeLifecycleKindSnapshot::Lifetime(*range),
            NativeLifecycleKind::Deletion(range) => NativeLifecycleKindSnapshot::Deletion(*range),
            NativeLifecycleKind::HeightDie(height) => NativeLifecycleKindSnapshot::HeightDie(HeightDieDefinitionSnapshot {
                target_height_bits: height.target_height.to_bits(),
                target_height_includes_structures: height.target_height_includes_structures,
                only_when_moving_down: height.only_when_moving_down,
                destroy_attached_particles_at_height_bits: height.destroy_attached_particles_at_height.to_bits(),
                snap_to_ground_on_death: height.snap_to_ground_on_death,
                initial_delay: height.initial_delay,
            }),
            NativeLifecycleKind::FireWeapon(weapon) => NativeLifecycleKindSnapshot::FireWeapon(weapon.clone()),
            NativeLifecycleKind::Emp(emp) => NativeLifecycleKindSnapshot::Emp(EmpUpdateDefinitionSnapshot {
                lifetime_frames: emp.lifetime_frames,
                start_fade_frames: emp.start_fade_frames,
                disabled_duration_frames: emp.disabled_duration_frames,
                start_scale_bits: emp.start_scale.to_bits(),
                target_scale_min_bits: emp.target_scale_min.to_bits(),
                target_scale_max_bits: emp.target_scale_max.to_bits(),
                radius_bits: emp.radius.to_bits(),
                start_color_bits: emp.start_color.map(f32::to_bits),
                end_color_bits: emp.end_color.map(f32::to_bits),
                sparks: emp.sparks.clone(),
                sparks_per_cubic_foot_bits: emp.sparks_per_cubic_foot.to_bits(),
                exempts_own_buildings: emp.exempts_own_buildings,
                exempts_non_structure_allies: emp.exempts_non_structure_allies,
            }),
            NativeLifecycleKind::FireOclAfterCooldown(def) => NativeLifecycleKindSnapshot::FireOclAfterCooldown(def.clone()),
        },
    }
}

fn definition_from_typed(definition: &NativeLifecycleDefinitionSnapshot) -> NativeLifecycleDefinition {
    NativeLifecycleDefinition {
        module_tag: definition.module_tag.clone(),
        kind: match &definition.kind {
            NativeLifecycleKindSnapshot::Lifetime(range) => NativeLifecycleKind::Lifetime(*range),
            NativeLifecycleKindSnapshot::Deletion(range) => NativeLifecycleKind::Deletion(*range),
            NativeLifecycleKindSnapshot::HeightDie(height) => NativeLifecycleKind::HeightDie(HeightDieDefinition {
                target_height: f32::from_bits(height.target_height_bits),
                target_height_includes_structures: height.target_height_includes_structures,
                only_when_moving_down: height.only_when_moving_down,
                destroy_attached_particles_at_height: f32::from_bits(height.destroy_attached_particles_at_height_bits),
                snap_to_ground_on_death: height.snap_to_ground_on_death,
                initial_delay: height.initial_delay,
            }),
            NativeLifecycleKindSnapshot::FireWeapon(weapon) => NativeLifecycleKind::FireWeapon(weapon.clone()),
            NativeLifecycleKindSnapshot::Emp(emp) => NativeLifecycleKind::Emp(EmpUpdateDefinition {
                lifetime_frames: emp.lifetime_frames,
                start_fade_frames: emp.start_fade_frames,
                disabled_duration_frames: emp.disabled_duration_frames,
                start_scale: f32::from_bits(emp.start_scale_bits),
                target_scale_min: f32::from_bits(emp.target_scale_min_bits),
                target_scale_max: f32::from_bits(emp.target_scale_max_bits),
                radius: f32::from_bits(emp.radius_bits),
                start_color: emp.start_color_bits.map(f32::from_bits),
                end_color: emp.end_color_bits.map(f32::from_bits),
                sparks: emp.sparks.clone(),
                sparks_per_cubic_foot: f32::from_bits(emp.sparks_per_cubic_foot_bits),
                exempts_own_buildings: emp.exempts_own_buildings,
                exempts_non_structure_allies: emp.exempts_non_structure_allies,
            }),
            NativeLifecycleKindSnapshot::FireOclAfterCooldown(def) => NativeLifecycleKind::FireOclAfterCooldown(def.clone()),
        },
    }
}

fn state_to_typed(state: &NativeLifecycleState) -> NativeLifecycleStateSnapshot {
    match state {
        NativeLifecycleState::Lifetime { die_frame, active } => NativeLifecycleStateSnapshot::Lifetime { die_frame: *die_frame, active: *active },
        NativeLifecycleState::Deletion { die_frame, active } => NativeLifecycleStateSnapshot::Deletion { die_frame: *die_frame, active: *active },
        NativeLifecycleState::HeightDie { earliest_frame, last_position, has_died, particles_destroyed } => NativeLifecycleStateSnapshot::HeightDie {
            earliest_frame: *earliest_frame,
            last_position_bits: [last_position.x.to_bits(), last_position.y.to_bits(), last_position.z.to_bits()],
            has_died: *has_died,
            particles_destroyed: *particles_destroyed,
        },
        NativeLifecycleState::FireWeapon { initial_delay_frame, weapon } => NativeLifecycleStateSnapshot::FireWeapon {
            initial_delay_frame: *initial_delay_frame,
            weapon: weapon.clone(),
        },
        NativeLifecycleState::Emp(emp) => NativeLifecycleStateSnapshot::Emp(EmpUpdateStateSnapshot {
            active: emp.active,
            fade_frame: emp.fade_frame,
            die_frame: emp.die_frame,
            current_scale_bits: emp.current_scale.to_bits(),
            target_scale_bits: emp.target_scale.to_bits(),
        }),
        NativeLifecycleState::FireOclAfterCooldown { valid, consecutive_shots, start_frame } => NativeLifecycleStateSnapshot::FireOclAfterCooldown {
            valid: *valid,
            consecutive_shots: *consecutive_shots,
            start_frame: *start_frame,
        },
    }
}

fn state_from_typed(state: &NativeLifecycleStateSnapshot) -> NativeLifecycleState {
    match state {
        NativeLifecycleStateSnapshot::Lifetime { die_frame, active } => NativeLifecycleState::Lifetime { die_frame: *die_frame, active: *active },
        NativeLifecycleStateSnapshot::Deletion { die_frame, active } => NativeLifecycleState::Deletion { die_frame: *die_frame, active: *active },
        NativeLifecycleStateSnapshot::HeightDie { earliest_frame, last_position_bits, has_died, particles_destroyed } => NativeLifecycleState::HeightDie {
            earliest_frame: *earliest_frame,
            last_position: glam::Vec3::new(f32::from_bits(last_position_bits[0]), f32::from_bits(last_position_bits[1]), f32::from_bits(last_position_bits[2])),
            has_died: *has_died,
            particles_destroyed: *particles_destroyed,
        },
        NativeLifecycleStateSnapshot::FireWeapon { initial_delay_frame, weapon } => NativeLifecycleState::FireWeapon {
            initial_delay_frame: *initial_delay_frame,
            weapon: weapon.clone(),
        },
        NativeLifecycleStateSnapshot::Emp(emp) => NativeLifecycleState::Emp(EmpUpdateState {
            active: emp.active,
            fade_frame: emp.fade_frame,
            die_frame: emp.die_frame,
            current_scale: f32::from_bits(emp.current_scale_bits),
            target_scale: f32::from_bits(emp.target_scale_bits),
        }),
        NativeLifecycleStateSnapshot::FireOclAfterCooldown { valid, consecutive_shots, start_frame } => NativeLifecycleState::FireOclAfterCooldown {
            valid: *valid,
            consecutive_shots: *consecutive_shots,
            start_frame: *start_frame,
        },
    }
}

pub(super) struct Decoded {
    pub records: Option<Vec<Record>>,
    pub hulk_max_lifetime_override: Option<i32>,
    pub predates_emp: bool,
}

pub(super) fn capture_record(world: &GameLogic) -> SaveLoadResult<super::LifecycleRecordSnapshot> {
    let mut records: Vec<_> = world
        .host_objects()
        .registered()
        .map(|(id, object)| NativeLifecycleObjectSnapshot {
            object_id: id.0,
            runtime: object.native_lifecycle.as_ref().map(runtime_to_typed),
            initial_transport_payload_created: Some(object.initial_transport_payload_created),
        })
        .collect();
    records.sort_by_key(|record| record.object_id);
    let payload = NativeLifecycleRecordSnapshot {
        hulk_max_lifetime_override: world.native_hulk_max_lifetime_override,
        records,
    };
    validate_typed_payload(VERSION, &payload)?;
    Ok(super::LifecycleRecordSnapshot::native_lifecycle(VERSION, payload))
}

#[cfg(test)]
pub(super) fn append(bytes: &mut Vec<u8>, world: &GameLogic) -> SaveLoadResult<()> {
    let mut records: Vec<_> = world
        .host_objects()
        .registered()
        .map(|(id, object)| Record {
            object_id: id.0,
            runtime: object.native_lifecycle.clone(),
            initial_transport_payload_created: object.initial_transport_payload_created,
        })
        .collect();
    records.sort_by_key(|record| record.object_id);
    let payload = bincode_legacy::serialize(&Payload {
        hulk_max_lifetime_override: world.native_hulk_max_lifetime_override,
        records,
    })
    .map_err(corrupted)?;
    let length = u32::try_from(payload.len()).map_err(corrupted)?;
    bytes.extend_from_slice(TAG);
    bytes.extend_from_slice(&VERSION.to_le_bytes());
    bytes.extend_from_slice(&length.to_le_bytes());
    bytes.extend_from_slice(&payload);
    Ok(())
}

/// The tagged-record index owns framing. Never scan arbitrary payload bytes.
pub(super) fn decode(records: &LifecycleRecords) -> SaveLoadResult<Decoded> {
    let Some(record) = records.get(TAG) else {
        return Ok(Decoded {
            records: None,
            hulk_max_lifetime_override: None,
            predates_emp: true,
        });
    };
    let version = record.version();
    if !matches!(version, 1 | 2 | VERSION) {
        return Err(corrupted("unknown version"));
    }
    let typed = match record.typed_payload() {
        Some(LifecycleRecordPayload::NativeLifecycle(row)) => row.clone(),
        Some(_) => return Err(corrupted("invalid typed native lifecycle representation")),
        None => decode_legacy_payload(version, record.payload())?,
    };
    validate_typed_payload(version, &typed)?;
    Ok(Decoded {
        records: Some(records_from_typed(version, &typed)?),
        hulk_max_lifetime_override: Some(typed.hulk_max_lifetime_override),
        predates_emp: version < VERSION,
    })
}

pub(super) fn validate(
    records: Option<&[Record]>,
    objects: &BTreeMap<ObjectId, ObjectSnapshot>,
    world: &GameLogic,
    tail: &super::lifecycle_tail::LifecycleTail,
    predates_emp: bool,
) -> SaveLoadResult<HashMap<ObjectId, NativeLifecycleRuntime>> {
    for object in objects.values() {
        let template = super::receiving_template::resolve(world, &object.template_name)?;
        if let Some(error) = template
            .as_deref()
            .and_then(|template| template.native_lifecycle_error.as_ref())
        {
            return Err(corrupted(format!(
                "receiving lifecycle definitions invalid: {error}"
            )));
        }
    }
    let mut envelopes = HashMap::new();
    for envelope in &tail.envelopes {
        let id = ObjectId(envelope.entity_id);
        if !objects.contains_key(&id) || envelopes.insert(id, envelope).is_some() {
            return Err(corrupted("unknown or duplicate lifecycle owner"));
        }
        for tag in ["LifetimeUpdate", "HeightDieUpdate"] {
            if envelope
                .module_states
                .iter()
                .filter(|module| module.tag == tag)
                .count()
                > 1
            {
                return Err(corrupted("duplicate legacy singleton runtime"));
            }
        }
        for module in &envelope.module_states {
            match module.tag.as_str() {
                "LifetimeUpdate" => validate_legacy_payload::<
                    generals_sim::object::lifetime::LifetimeTimer,
                >(&module.payload)?,
                "HeightDieUpdate" => validate_legacy_payload::<
                    crate::game_logic::host_height_die::HostHeightDieData,
                >(&module.payload)?,
                _ => {}
            }
        }
    }
    let Some(records) = records else {
        let mut imported = HashMap::new();
        for (id, object) in objects {
            let template = super::receiving_template::resolve(world, &object.template_name)?;
            let definitions = template
                .as_deref()
                .and_then(|template| template.native_lifecycle_definitions.as_deref());
            let old_runtime = has_legacy_timer(envelopes.get(id).copied());
            if !old_runtime {
                if let Some(runtime) = definitions.and_then(import_pre_emp_empty_runtime) {
                    imported.insert(*id, runtime);
                    continue;
                }
            }
            validate_legacy_admission(object, envelopes.get(id).copied(), world, true)?;
        }
        return Ok(imported);
    };
    if records.len() != objects.len() {
        return Err(corrupted("incomplete owner roster"));
    }
    let mut seen = HashSet::new();
    let mut runtimes = HashMap::new();
    for record in records {
        let id = ObjectId(record.object_id);
        let object = objects.get(&id).ok_or_else(|| corrupted("unknown owner"))?;
        if !seen.insert(id) {
            return Err(corrupted("duplicate owner"));
        }
        if record.runtime.is_none() {
            let envelope = envelopes.get(&id).copied();
            if predates_emp && !has_legacy_timer(envelope) {
                let template = super::receiving_template::resolve(world, &object.template_name)?;
                let runtime = template
                    .as_deref()
                    .and_then(|template| template.native_lifecycle_definitions.as_deref())
                    .filter(|definitions| !definitions.is_empty())
                    .and_then(import_pre_emp_empty_runtime);
                if let Some(runtime) = runtime {
                    runtimes.insert(id, runtime);
                    continue;
                }
            }
            validate_legacy_admission(object, envelope, world, predates_emp)?;
        }
        if let Some(runtime) = &record.runtime {
            if !runtime.validate() {
                return Err(corrupted("invalid module definition or runtime roster"));
            }
            let template = super::receiving_template::resolve(world, &object.template_name)?;
            let loaded = template
                .as_deref()
                .and_then(|template| template.native_lifecycle_definitions.as_deref());
            let runtime = match loaded {
                Some(loaded) if loaded != runtime.definitions.as_ref() => {
                    if predates_emp {
                        expand_pre_emp_runtime(runtime, loaded)
                    } else {
                        None
                    }
                    .ok_or_else(|| corrupted(format!(
                        "receiving definitions differ for {}",
                        object.template_name
                    )))?
                }
                _ => runtime.clone(),
            };
            if has_legacy_timer(envelopes.get(&id).copied()) {
                return Err(corrupted("native and legacy runtime conflict"));
            }
            runtimes.insert(id, runtime);
        }
    }
    Ok(runtimes)
}

fn has_legacy_timer(envelope: Option<&crate::save_load::snapshot::lifecycle_envelope::EntityLifecycleEnvelope>) -> bool {
    envelope.is_some_and(|envelope| {
        envelope.module_states.iter().any(|module| {
            matches!(module.tag.as_str(), "LifetimeUpdate" | "HeightDieUpdate")
        })
    })
}

fn import_pre_emp_empty_runtime(
    definitions: &[NativeLifecycleDefinition],
) -> Option<NativeLifecycleRuntime> {
    expand_pre_emp_runtime(
        &NativeLifecycleRuntime {
            definitions: Box::new([]),
            states: Box::new([]),
        },
        definitions,
    )
}

/// Pre-EMP snapshots have no birth clock or random history for these newly
/// installed modules. Their existing effects were inert. Retain that behavior
/// without accepting any other missing or changed authored module.
fn expand_pre_emp_runtime(
    old: &NativeLifecycleRuntime,
    definitions: &[NativeLifecycleDefinition],
) -> Option<NativeLifecycleRuntime> {
    let is_emp = |definition: &NativeLifecycleDefinition| {
        matches!(&definition.kind, NativeLifecycleKind::Emp(_))
    };
    if !definitions
        .iter()
        .filter(|definition| !is_emp(definition))
        .eq(old.definitions.iter())
    {
        return None;
    }
    let mut old_states = old.states.iter().cloned();
    let states = definitions
        .iter()
        .enumerate()
        .map(|(index, definition)| {
            if let NativeLifecycleKind::Emp(emp) = &definition.kind {
                Some(NativeLifecycleState::Emp(EmpUpdateState::import_inactive(emp)))
            } else {
                let mut state = old_states.next()?;
                if let NativeLifecycleState::FireWeapon { weapon: Some(weapon), .. } = &mut state {
                    weapon.key.module_source_index = index as u32;
                }
                Some(state)
            }
        })
        .collect::<Option<Box<_>>>()?;
    Some(NativeLifecycleRuntime {
        definitions: definitions.into(),
        states,
    })
}

/// Called only after validate accepted the complete owner roster and objects
/// were reconstructed. Restoration never invokes payload creation callbacks.
pub(super) fn apply_transport_payload_latches(records: Option<&[Record]>, world: &mut GameLogic) {
    // A save without this continuation predates deferred payload creation.
    for object in world.objects.registered_values_mut() {
        object.initial_transport_payload_created = true;
    }
    if let Some(records) = records {
        for record in records {
            if let Some(object) = world.objects.get_mut(&ObjectId(record.object_id)) {
                object.initial_transport_payload_created = record.initial_transport_payload_created;
            }
        }
    }
}

/// A pre-native save owns one old adapter; do not fabricate a native timer or
/// convert Height's relative altitude history into original absolute position.
fn validate_legacy_admission(
    object: &ObjectSnapshot,
    envelope: Option<&crate::save_load::snapshot::lifecycle_envelope::EntityLifecycleEnvelope>,
    world: &GameLogic,
    predates_emp: bool,
) -> SaveLoadResult<()> {
    let template = super::receiving_template::resolve(world, &object.template_name)?;
    let Some(definitions) = template
        .as_deref()
        .and_then(|template| template.native_lifecycle_definitions.as_deref())
    else {
        return Ok(());
    };
    let tags: Vec<_> = envelope
        .into_iter()
        .flat_map(|envelope| envelope.module_states.iter())
        .filter_map(|module| match module.tag.as_str() {
            "LifetimeUpdate" | "HeightDieUpdate" => Some(module.tag.as_str()),
            _ => None,
        })
        .collect();
    let mut definitions = definitions.iter().filter(|definition| {
        !predates_emp || !matches!(&definition.kind, NativeLifecycleKind::Emp(_))
    });
    let matching = matches!(
        (definitions.next().map(|definition| &definition.kind), tags.as_slice()),
        (Some(NativeLifecycleKind::Lifetime(_)), ["LifetimeUpdate"])
            | (Some(NativeLifecycleKind::HeightDie(_)), ["HeightDieUpdate"])
    ) && definitions.next().is_none();
    if !matching {
        return Err(corrupted(
            "legacy singleton does not match receiving module roster",
        ));
    }
    Ok(())
}

fn validate_legacy_payload<T: serde::de::DeserializeOwned>(payload: &[u8]) -> SaveLoadResult<()> {
    let (_, consumed): (T, usize) =
        bincode::serde::decode_from_slice(payload, bincode::config::legacy()).map_err(corrupted)?;
    if consumed != payload.len() {
        return Err(corrupted("trailing legacy runtime payload"));
    }
    Ok(())
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("native lifecycle continuation: {error}"))
}

#[cfg(test)]
fn decode_bytes(bytes: &[u8]) -> SaveLoadResult<Decoded> {
    let records = LifecycleRecords::parse(bytes)?;
    decode(&records)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_rejects_truncation_unknown_version_and_duplicate() {
        let mut bytes = Vec::new();
        let boundary = bytes.len();
        append(&mut bytes, &GameLogic::new()).unwrap();
        assert!(decode_bytes(&bytes).unwrap().records.unwrap().is_empty());
        for length in boundary + 4..bytes.len() {
            assert!(decode_bytes(&bytes[..length]).is_err());
        }
        let mut unknown = bytes.clone();
        unknown[boundary + 4..boundary + 8].copy_from_slice(&(VERSION + 1).to_le_bytes());
        assert!(decode_bytes(&unknown).is_err());
        bytes.extend_from_within(boundary..);
        assert!(decode_bytes(&bytes).is_err());
    }
    #[test]
    fn bound_empty_roster_survives_and_rejects_legacy_conflicts_before_mutation() {
        use crate::game_logic::{Team, ThingTemplate};
        let mut world = GameLogic::new();
        world.templates.insert(
            "PoisonFieldNamedButEmpty".into(),
            ThingTemplate::new("PoisonFieldNamedButEmpty"),
        );
        let id = world
            .create_object("PoisonFieldNamedButEmpty", Team::USA, glam::Vec3::ZERO)
            .unwrap();
        let snapshot = super::super::SnapshotBuilder::new()
            .create_world_snapshot(&world)
            .unwrap();
        let runtime = NativeLifecycleRuntime {
            definitions: Box::new([]),
            states: Box::new([]),
        };
        let records = [Record {
            object_id: id.0,
            runtime: Some(runtime),
            initial_transport_payload_created: false,
        }];
        let tail = super::super::lifecycle_tail::LifecycleTail::default();
        let accepted = validate(Some(&records), &snapshot.objects, &world, &tail, false).unwrap();
        assert!(accepted[&id].definitions.is_empty());
        assert!(accepted[&id].states.is_empty());
        world
            .templates
            .get_mut("PoisonFieldNamedButEmpty")
            .unwrap()
            .native_lifecycle_definitions = Some(Box::new([]));
        let legacy = [Record {
            object_id: id.0,
            runtime: None,
            initial_transport_payload_created: true,
        }];
        assert!(validate(Some(&legacy), &snapshot.objects, &world, &tail, false).is_err());
        assert!(validate(Some(&records), &snapshot.objects, &world, &tail, false).is_ok());
        assert!(
            validate(None, &snapshot.objects, &world, &tail, false).unwrap()[&id]
                .definitions
                .is_empty()
        );

        assert!(validate(Some(&[]), &snapshot.objects, &world, &tail, false).is_err());
        let mut conflict = super::super::lifecycle_tail::LifecycleTail::default();
        conflict
            .envelopes
            .push(crate::save_load::snapshot::lifecycle_envelope::EntityLifecycleEnvelope {
                version: crate::save_load::snapshot::lifecycle_envelope::ENTITY_LIFECYCLE_ENVELOPE_VERSION,
                entity_id: id.0,
                destroyed: false,
                destroyed_at_frame: 0,
                module_states: vec![crate::save_load::snapshot::lifecycle_envelope::EntityModuleState {
                    tag: "LifetimeUpdate".into(),
                    payload: bincode_legacy::serialize(
                        &generals_sim::object::lifetime::LifetimeTimer {
                            expire_at_frame: 90,
                            active: true,
                        },
                    )
                    .unwrap(),
                }],
            });
        assert!(validate(Some(&records), &snapshot.objects, &world, &conflict, false).is_err());
        let duplicate = conflict.envelopes[0].module_states[0].clone();
        conflict.envelopes[0].module_states.push(duplicate);
        assert!(validate(None, &snapshot.objects, &world, &conflict, false).is_err());
        assert_eq!(
            world.objects[&id].health.current,
            snapshot.objects[&id].health.current
        );
    }

    #[test]
    fn older_snapshots_import_new_emp_slots_without_replaying_a_pulse() {
        use crate::game_logic::Team;

        let mut world = GameLogic::new();
        let sources = crate::assets::ReceivingObjectContent::from_sources([(
            "old-pulse.ini".into(),
            "Object OldPulse\n Behavior = EMPUpdate Stamp\n  StartScale = 0.25\n  Lifetime = 500\n  StartFadeTime = 100\n End\nEnd\n".into(),
        )])
        .unwrap();
        world.admit_receiving_module_content(sources).unwrap();
        let id = world.create_object("OldPulse", Team::USA, glam::Vec3::ZERO).unwrap();
        let original = super::super::SnapshotBuilder::new().create_world_snapshot(&world).unwrap();
        let old_runtime = NativeLifecycleRuntime {
            definitions: Box::new([]),
            states: Box::new([]),
        };
        let fixture = Payload {
            hulk_max_lifetime_override: -1,
            records: vec![Record {
                object_id: id.0,
                runtime: Some(old_runtime),
                initial_transport_payload_created: true,
            }],
        };
        let tail = super::super::lifecycle_tail::LifecycleTail::default();
        let payload = bincode_legacy::serialize(&fixture).unwrap();
        let mut version_two = Vec::new();
        version_two.extend_from_slice(TAG);
        version_two.extend_from_slice(&2u32.to_le_bytes());
        version_two.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        version_two.extend_from_slice(&payload);
        let old = decode_bytes(&version_two).unwrap();
        assert!(old.predates_emp);
        for roster in [old.records.as_deref(), None] {
            let imported = validate(roster, &original.objects, &world, &tail, true).unwrap();
            let [NativeLifecycleState::Emp(state)] = &*imported[&id].states else {
                panic!("expected one receiving EMP update");
            };
            assert_eq!((state.active, state.fade_frame, state.die_frame), (false, 0, 0));
            assert_eq!((state.current_scale, state.target_scale), (0.25, 0.25));
        }
        assert!(validate(Some(&fixture.records), &original.objects, &world, &tail, false).is_err());
    }

}

#[cfg(test)]
#[path = "native_lifecycle_persist/owner_tests.rs"]
mod owner_tests;

#[cfg(test)]
mod transport_payload_continuation_tests {
    use super::*;
    use crate::game_logic::{Team, ThingTemplate};

    #[test]
    fn explicit_pending_and_completed_latches_roundtrip_without_creation() {
        crate::game_logic::game_logic::pose_owner_tests::isolated_at(
            module_path!(),
            "explicit_pending_and_completed_latches_roundtrip_without_creation",
            || {
                let mut world = GameLogic::new();
                world
                    .templates
                    .insert("Carrier".into(), ThingTemplate::new("Carrier"));
                let id = world
                    .create_object("Carrier", Team::China, glam::Vec3::ZERO)
                    .unwrap();
                for completed in [false, true] {
                    world
                        .objects
                        .get_mut(&id)
                        .unwrap()
                        .initial_transport_payload_created = completed;
                    let mut bytes =
                        Vec::new();
                    append(&mut bytes, &world).unwrap();
                    let decoded = decode_bytes(&bytes).unwrap();
                    let records = decoded.records.as_deref().unwrap();
                    assert_eq!(records.len(), 1);
                    assert_eq!(records[0].initial_transport_payload_created, completed);
                    world
                        .objects
                        .get_mut(&id)
                        .unwrap()
                        .initial_transport_payload_created = !completed;
                    let count = world.objects.registered_len();
                    apply_transport_payload_latches(Some(records), &mut world);
                    assert_eq!(
                        world.objects[&id].initial_transport_payload_created,
                        completed
                    );
                    assert_eq!(world.objects.registered_len(), count);
                }
            },
        );
    }

    #[test]
    fn version_one_import_marks_old_factory_payload_as_already_created() {
        let payload = bincode_legacy::serialize(&PayloadV1 {
            hulk_max_lifetime_override: 17,
            records: vec![RecordV1 {
                object_id: 7,
                runtime: None,
            }],
        })
        .unwrap();
        let mut bytes = Vec::new();
        bytes.extend_from_slice(TAG);
        bytes.extend_from_slice(&1u32.to_le_bytes());
        bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&payload);
        let decoded = decode_bytes(&bytes).unwrap();
        assert_eq!(decoded.hulk_max_lifetime_override, Some(17));
        let record = &decoded.records.unwrap()[0];
        assert_eq!(record.object_id, 7);
        assert!(record.initial_transport_payload_created);
        assert!(record.runtime.is_none());
    }
}


#[cfg(test)]
mod typed_wire_tests {
    use super::*;

    fn sample() -> NativeLifecycleRecordSnapshot {
        NativeLifecycleRecordSnapshot {
            hulk_max_lifetime_override: -1,
            records: vec![NativeLifecycleObjectSnapshot {
                object_id: 7,
                runtime: Some(NativeLifecycleRuntimeSnapshot {
                    definitions: vec![
                        NativeLifecycleDefinitionSnapshot {
                            module_tag: Some("Lifetime".into()),
                            kind: NativeLifecycleKindSnapshot::Lifetime(
                                generals_sim::object::lifetime::LifetimeFrameRange {
                                    minimum: 10,
                                    maximum: 20,
                                },
                            ),
                        },
                        NativeLifecycleDefinitionSnapshot {
                            module_tag: Some("Height".into()),
                            kind: NativeLifecycleKindSnapshot::HeightDie(HeightDieDefinitionSnapshot {
                                target_height_bits: (-0.0f32).to_bits(),
                                target_height_includes_structures: true,
                                only_when_moving_down: false,
                                destroy_attached_particles_at_height_bits: f32::MIN_POSITIVE.to_bits(),
                                snap_to_ground_on_death: true,
                                initial_delay: 3,
                            }),
                        },
                    ],
                    states: vec![
                        NativeLifecycleStateSnapshot::Lifetime {
                            die_frame: 90,
                            active: true,
                        },
                        NativeLifecycleStateSnapshot::HeightDie {
                            earliest_frame: 12,
                            last_position_bits: [
                                (-0.0f32).to_bits(),
                                f32::MIN_POSITIVE.to_bits(),
                                8.0f32.to_bits(),
                            ],
                            has_died: false,
                            particles_destroyed: true,
                        },
                    ],
                }),
                initial_transport_payload_created: Some(false),
            }],
        }
    }

    #[test]
    fn legacy_payload_round_trips_exact_row_order_and_rejects_trailing_bytes() {
        let typed = sample();
        let legacy = encode_typed_payload(VERSION, &typed).unwrap();
        let decoded = decode_legacy_payload(VERSION, &legacy).unwrap();
        assert_eq!(decoded, typed);
        assert_eq!(encode_typed_payload(VERSION, &decoded).unwrap(), legacy);
        let mut trailing = legacy.clone();
        trailing.push(0);
        assert!(decode_legacy_payload(VERSION, &trailing).is_err());
    }

    #[test]
    fn historical_versions_reencode_without_inventing_later_fields() {
        let v3 = sample();
        let mut v1 = v3.clone();
        for record in &mut v1.records {
            record.initial_transport_payload_created = None;
        }
        let v1_bytes = encode_typed_payload(1, &v1).unwrap();
        assert_eq!(decode_legacy_payload(1, &v1_bytes).unwrap(), v1);
        let v2_bytes = encode_typed_payload(2, &v3).unwrap();
        assert_eq!(decode_legacy_payload(2, &v2_bytes).unwrap(), v3);
    }

    #[test]
    fn malformed_rows_reject_duplicates_bad_versions_shape_mismatch_and_nonfinite_height() {
        let mut duplicate = sample();
        duplicate.records.push(duplicate.records[0].clone());
        assert!(validate_typed_payload(VERSION, &duplicate).is_err());
        let mut mismatch = sample();
        mismatch.records[0].runtime.as_mut().unwrap().states[0] = NativeLifecycleStateSnapshot::Deletion {
            die_frame: 90,
            active: true,
        };
        assert!(validate_typed_payload(VERSION, &mismatch).is_err());
        let mut wrong_shape = sample();
        wrong_shape.records[0].initial_transport_payload_created = None;
        assert!(validate_typed_payload(VERSION, &wrong_shape).is_err());
        assert!(validate_typed_payload(4, &sample()).is_err());
    }
}
