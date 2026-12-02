//! Receiving live projectile arena continuation. The frame sits immediately
//! after the structural lifecycle prefix, never inside a positional save record.
use super::lifecycle_records::LifecycleRecordPayload;
use crate::game_logic::GameLogic;
use crate::game_logic::combat::{
    LiveProjectileArenaSnapshot, MissileMotion, ProjectileStreamBinding, ValidatedLiveProjectileArena,
};
use crate::save_load::{SaveLoadError, SaveLoadResult};
pub use generals_sim::combat::projectile_snapshot::LiveProjectileArenaRecordSnapshot;
pub use generals_sim::combat::missile_motion::MissileMotionSnapshot;
use generals_sim::object::GeometryType;
use serde::{Deserialize, Serialize};

const TAG: &[u8; 4] = b"CPRJ";
// Version 10 records the parent MoveTo arrival state of live missiles.
const VERSION: u32 = 10;
pub(super) const COMBAT_CONTINUATION_VERSION: u32 = 11;

use generals_sim::combat::historic_damage::{HistoricDamageHistory, HistoricDamageSnapshot};
use generals_sim::object::ObjectStatusTypes;
use generals_game_domain::ObjectId;

/// v11 adds match-owned impact history and damage status on shots spanning a save.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CombatContinuationSnapshot {
    projectiles: CombatProjectileRecordSnapshot,
    historic_damage: HistoricDamageSnapshot,
    flight_statuses: Vec<(ObjectId, u32)>,
    queued_statuses: Vec<Option<u32>>,
}

impl CombatContinuationSnapshot {
    pub(super) fn decode(&self, version: u32) -> SaveLoadResult<Decoded> {
        if version != COMBAT_CONTINUATION_VERSION {
            return Err(corrupted("unsupported combat continuation version"));
        }
        if self.queued_statuses.iter().flatten().any(|&status| ObjectStatusTypes::from_u32(status) as u32 != status) {
            return Err(corrupted("invalid queued damage status"));
        }
        let mut decoded = decoded_from_typed(VERSION, &self.projectiles)?;
        for &(id, status) in &self.flight_statuses {
            let value = ObjectStatusTypes::from_u32(status);
            if value as u32 != status || !decoded.arena.bind_damage_status(id, value) {
                return Err(corrupted("invalid or duplicate flight damage status"));
            }
        }
        decoded.history = self.historic_damage.restore().map_err(corrupted)?;
        decoded.queued_statuses = Some(self.queued_statuses.clone());
        Ok(decoded)
    }
}

pub(super) fn decode_extended_payload(bytes: &[u8]) -> SaveLoadResult<CombatContinuationSnapshot> {
    let row: CombatContinuationSnapshot = decode_exact(bytes)?;
    row.decode(COMBAT_CONTINUATION_VERSION)?;
    Ok(row)
}


/// The nested arena includes each flight's captured and live bonus conditions.
/// Stream and Team bindings, geometry, and missile motion are kept in the outer frame.

#[derive(Serialize, Deserialize)]
struct ArenaWithStreamsV3 {
    arena: Vec<u8>,
    bindings: Vec<(crate::game_logic::ObjectId, ProjectileStreamBinding)>,
    projectile_team_ids: Vec<(crate::game_logic::ObjectId, u32)>,
}

#[derive(Serialize, Deserialize)]
struct ArenaWithGeometry {
    arena: Vec<u8>,
    bindings: Vec<(crate::game_logic::ObjectId, ProjectileStreamBinding)>,
    projectile_team_ids: Vec<(crate::game_logic::ObjectId, u32)>,
    geometries: Vec<(crate::game_logic::ObjectId, crate::game_logic::HostGeometryInfo)>,
}

#[derive(Serialize, Deserialize)]
struct ArenaWithMotion {
    arena: Vec<u8>,
    bindings: Vec<(crate::game_logic::ObjectId, ProjectileStreamBinding)>,
    projectile_team_ids: Vec<(crate::game_logic::ObjectId, u32)>,
    geometries: Vec<(crate::game_logic::ObjectId, crate::game_logic::HostGeometryInfo)>,
    // An entry for every flight distinguishes missing state from an absent motion.
    // JSON encodes only flight metadata; the world snapshot owns the Object.
    motions: Vec<(crate::game_logic::ObjectId, Option<Vec<u8>>)>,
}

#[derive(Serialize, Deserialize)]
struct ArenaWithActorIdentity {
    motion: ArenaWithMotion,
    // Captured from the birth-validated factory Object, not the presentation
    // projectile name or a receiving-world actor with the same numeric ID.
    actor_templates: Vec<(crate::game_logic::ObjectId, String)>,
}


/// Schema-98 typed combat projectile continuation. The nested arena is fully
/// semantic: positions, velocities, warhead amounts, flight paths, geometry,
/// and missile motion retain exact IEEE bits rather than opaque bincode or
/// JSON byte strings. Outer `Option` fields preserve which legacy versions
/// physically contained geometry/motion/actor-identity tables.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CombatProjectileRecordSnapshot {
    pub arena: LiveProjectileArenaRecordSnapshot,
    pub bindings: Vec<(crate::game_logic::ObjectId, ProjectileStreamBinding)>,
    pub projectile_team_ids: Vec<(crate::game_logic::ObjectId, u32)>,
    pub geometries: Option<Vec<(crate::game_logic::ObjectId, GeometryShapeSnapshot)>>,
    pub motions: Option<Vec<(crate::game_logic::ObjectId, Option<MissileMotionSnapshot>)>>,
    pub actor_templates: Option<Vec<(crate::game_logic::ObjectId, String)>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct GeometryShapeSnapshot {
    pub geom_type: GeometryType,
    pub is_small: bool,
    pub height_bits: u32,
    pub major_radius_bits: u32,
    pub minor_radius_bits: u32,
    pub authored: bool,
}

fn geometry_to_typed(geometry: crate::game_logic::HostGeometryInfo) -> GeometryShapeSnapshot {
    GeometryShapeSnapshot {
        geom_type: geometry.geom_type,
        is_small: geometry.is_small,
        height_bits: geometry.height.to_bits(),
        major_radius_bits: geometry.major_radius.to_bits(),
        minor_radius_bits: geometry.minor_radius.to_bits(),
        authored: geometry.authored,
    }
}

fn geometry_from_typed(geometry: GeometryShapeSnapshot) -> crate::game_logic::HostGeometryInfo {
    crate::game_logic::HostGeometryInfo {
        geom_type: geometry.geom_type,
        is_small: geometry.is_small,
        height: f32::from_bits(geometry.height_bits),
        major_radius: f32::from_bits(geometry.major_radius_bits),
        minor_radius: f32::from_bits(geometry.minor_radius_bits),
        authored: geometry.authored,
    }
}

pub(crate) fn validate_typed_payload(
    version: u32,
    row: &CombatProjectileRecordSnapshot,
) -> SaveLoadResult<()> {
    decoded_from_typed(version, row).map(|_| ())
}

pub(crate) fn encode_typed_payload(
    version: u32,
    row: &CombatProjectileRecordSnapshot,
) -> SaveLoadResult<Vec<u8>> {
    validate_typed_payload(version, row)?;
    let arena = bincode_legacy::serialize(&row.arena)
        .map_err(|error| corrupted(format!("encoding projectile arena: {error}")))?;
    let bindings = row.bindings.clone();
    let projectile_team_ids = row.projectile_team_ids.clone();
    let geometries = row.geometries.clone().unwrap_or_default().into_iter()
        .map(|(id, geometry)| (id, geometry_from_typed(geometry)))
        .collect::<Vec<_>>();
    let motions = row.motions.clone().unwrap_or_default().into_iter()
        .map(|(id, motion)| {
            let bytes = motion.map(|motion| {
                serde_json::to_vec(&MissileMotion::from(motion))
                    .map_err(|error| corrupted(format!("encoding projectile missile motion: {error}")))
            }).transpose()?;
            Ok((id, bytes))
        })
        .collect::<SaveLoadResult<Vec<_>>>()?;
    match version {
        4 => bincode_legacy::serialize(&ArenaWithStreamsV3 {
            arena,
            bindings,
            projectile_team_ids,
        }).map_err(|error| corrupted(format!("encoding projectile record: {error}"))),
        5 => bincode_legacy::serialize(&ArenaWithGeometry {
            arena,
            bindings,
            projectile_team_ids,
            geometries,
        }).map_err(|error| corrupted(format!("encoding projectile record: {error}"))),
        6 | 7 => bincode_legacy::serialize(&ArenaWithMotion {
            arena,
            bindings,
            projectile_team_ids,
            geometries,
            motions,
        }).map_err(|error| corrupted(format!("encoding projectile record: {error}"))),
        VERSION => bincode_legacy::serialize(&ArenaWithActorIdentity {
            motion: ArenaWithMotion {
                arena,
                bindings,
                projectile_team_ids,
                geometries,
                motions,
            },
            actor_templates: row.actor_templates.clone().expect("validated v10 identities"),
        }).map_err(|error| corrupted(format!("encoding projectile record: {error}"))),
        _ => unreachable!("validated above"),
    }
}

pub(crate) fn decode_legacy_payload(
    version: u32,
    payload: &[u8],
) -> SaveLoadResult<CombatProjectileRecordSnapshot> {
    let row = decode_legacy_row(version, payload)?;
    validate_typed_payload(version, &row)?;
    Ok(row)
}

fn decode_legacy_row(
    version: u32,
    payload: &[u8],
) -> SaveLoadResult<CombatProjectileRecordSnapshot> {
    if !matches!(version, 4 | 5 | 6 | 7 | VERSION) {
        return Err(corrupted("invalid projectile arena version or length"));
    }
    let row = match version {
        4 => {
            let frame: ArenaWithStreamsV3 = decode_exact(payload)?;
            typed_from_parts(frame.arena, frame.bindings, frame.projectile_team_ids, None, None, None)?
        }
        5 => {
            let frame: ArenaWithGeometry = decode_exact(payload)?;
            typed_from_parts(frame.arena, frame.bindings, frame.projectile_team_ids, Some(frame.geometries), None, None)?
        }
        6 | 7 => {
            let frame: ArenaWithMotion = decode_exact(payload)?;
            typed_from_parts(frame.arena, frame.bindings, frame.projectile_team_ids, Some(frame.geometries), Some(frame.motions), None)?
        }
        VERSION => {
            let frame: ArenaWithActorIdentity = decode_exact(payload)?;
            typed_from_parts(frame.motion.arena, frame.motion.bindings, frame.motion.projectile_team_ids, Some(frame.motion.geometries), Some(frame.motion.motions), Some(frame.actor_templates))?
        }
        _ => unreachable!("version checked above"),
    };
    Ok(row)
}

fn typed_from_parts(
    arena_bytes: Vec<u8>,
    bindings: Vec<(crate::game_logic::ObjectId, ProjectileStreamBinding)>,
    projectile_team_ids: Vec<(crate::game_logic::ObjectId, u32)>,
    geometries: Option<Vec<(crate::game_logic::ObjectId, crate::game_logic::HostGeometryInfo)>>,
    motions: Option<Vec<(crate::game_logic::ObjectId, Option<Vec<u8>>)>>,
    actor_templates: Option<Vec<(crate::game_logic::ObjectId, String)>>,
) -> SaveLoadResult<CombatProjectileRecordSnapshot> {
    let arena = decode_exact(&arena_bytes)?;
    let motions = motions.map(|motions| {
        motions.into_iter().map(|(id, motion)| {
            let motion = motion.map(|bytes| {
                let wire: MissileMotion = serde_json::from_slice(&bytes)
                    .map_err(|error| corrupted(format!("invalid projectile missile motion: {error}")))?;
                Ok::<MissileMotionSnapshot, SaveLoadError>(MissileMotionSnapshot::from(&wire))
            }).transpose()?;
            Ok((id, motion))
        }).collect::<SaveLoadResult<Vec<_>>>()
    }).transpose()?;
    Ok(CombatProjectileRecordSnapshot {
        arena,
        bindings,
        projectile_team_ids,
        geometries: geometries.map(|rows| rows.into_iter().map(|(id, geometry)| (id, geometry_to_typed(geometry))).collect()),
        motions,
        actor_templates,
    })
}

pub(super) fn decoded_from_typed(
    version: u32,
    row: &CombatProjectileRecordSnapshot,
) -> SaveLoadResult<Decoded> {
    if !matches!(version, 4 | 5 | 6 | 7 | VERSION) {
        return Err(corrupted("invalid projectile arena version or length"));
    }
    let shape_ok = match version {
        4 => row.geometries.is_none() && row.motions.is_none() && row.actor_templates.is_none(),
        5 => row.geometries.is_some() && row.motions.is_none() && row.actor_templates.is_none(),
        6 | 7 => row.geometries.is_some() && row.motions.is_some() && row.actor_templates.is_none(),
        VERSION => row.geometries.is_some() && row.motions.is_some() && row.actor_templates.is_some(),
        _ => unreachable!("version checked above"),
    };
    if !shape_ok {
        return Err(corrupted("invalid projectile record field shape for version"));
    }
    if matches!(version, 6 | 7)
        && row.motions.as_ref().is_some_and(|motions| motions.iter().any(|(_, motion)| motion.is_some()))
    {
        return Err(corrupted("legacy missile motion lacks factory Object identity"));
    }
    let raw = raw_arena_from_typed(row)?;
    let mut identities = std::collections::HashMap::new();
    for (id, template) in row.actor_templates.clone().unwrap_or_default() {
        if template.is_empty() || identities.insert(id, template).is_some() {
            return Err(corrupted("invalid or duplicate projectile Object identity"));
        }
    }
    let mut projectile_objects = Vec::new();
    for projectile in raw.projectiles.iter().filter(|projectile| projectile.owns_receiving_actor()) {
        let template = identities.remove(&projectile.id)
            .ok_or_else(|| corrupted("projectile flight missing factory Object identity"))?;
        if !template.eq_ignore_ascii_case(&projectile.projectile_object_name) {
            return Err(corrupted("projectile template differs from its factory Object"));
        }
        projectile_objects.push((projectile.id, template));
    }
    if !identities.is_empty() {
        return Err(corrupted("projectile Object identity references unknown flight"));
    }
    Ok(Decoded {
        arena: raw.validate().map_err(|error| corrupted(error.to_string()))?,
        projectile_objects,
        history: Default::default(),
        queued_statuses: None,
    })
}

fn raw_arena_from_typed(row: &CombatProjectileRecordSnapshot) -> SaveLoadResult<LiveProjectileArenaSnapshot> {
    let mut arena = LiveProjectileArenaSnapshot::from(row.arena.clone());
    // The records use sparse IDs. Index once so each side table can be
    // validated against the flight it describes without scanning the arena.
    let mut flights = std::collections::HashMap::with_capacity(arena.projectiles.len());
    for shot in &mut arena.projectiles {
        if flights.insert(shot.id, shot).is_some() {
            return Err(corrupted("Duplicate combat projectile identity"));
        }
    }
    for (id, binding) in &row.bindings {
        let shot = flights.get_mut(id)
            .ok_or_else(|| corrupted("projectile stream binding references unknown flight"))?;
        if binding.slot > 2 || shot.stream_binding.replace(binding.clone()).is_some() {
            return Err(corrupted("invalid or duplicate projectile stream binding"));
        }
    }
    for (id, team) in &row.projectile_team_ids {
        let shot = flights.get_mut(id)
            .ok_or_else(|| corrupted("projectile Team identity references unknown flight"))?;
        if shot.source_projectile_team_id.replace(*team).is_some() {
            return Err(corrupted("duplicate projectile Team identity"));
        }
    }
    for (id, shape) in row.geometries.iter().flatten() {
        let shot = flights.get_mut(id)
            .ok_or_else(|| corrupted("projectile geometry references unknown flight"))?;
        let shape = geometry_from_typed(*shape);
        if !shape.height.is_finite() || !shape.major_radius.is_finite() || !shape.minor_radius.is_finite()
            || shot.collision_geometry.replace(shape).is_some()
        {
            return Err(corrupted("invalid or duplicate projectile geometry"));
        }
    }
    // Every flight has a motion row, including flights without missile motion.
    if let Some(motions) = &row.motions {
        for (id, motion) in motions {
            let shot = flights.remove(id)
                .ok_or_else(|| corrupted("duplicate or unknown projectile missile motion identity"))?;
            let motion = motion.map(MissileMotion::from);
            if motion.as_ref().is_some_and(|motion| !motion.validate()) {
                return Err(corrupted("invalid projectile missile motion"));
            }
            shot.missile_motion = motion;
        }
        if !flights.is_empty() {
            return Err(corrupted("missing projectile missile motion identity"));
        }
    }
    Ok(arena)
}

pub(super) struct Decoded {
    pub arena: ValidatedLiveProjectileArena,
    projectile_objects: Vec<(crate::game_logic::ObjectId, String)>,
    pub history: HistoricDamageHistory,
    pub queued_statuses: Option<Vec<Option<u32>>>,
}

pub(super) fn empty_record() -> super::LifecycleRecordSnapshot {
    super::LifecycleRecordSnapshot::combat_projectiles(VERSION, CombatProjectileRecordSnapshot {
        arena: LiveProjectileArenaRecordSnapshot {
            next_projectile_id: LiveProjectileArenaSnapshot::default().next_projectile_id,
            projectiles: Vec::new(),
        },
        bindings: Vec::new(),
        projectile_team_ids: Vec::new(),
        geometries: Some(Vec::new()),
        motions: Some(Vec::new()),
        actor_templates: Some(Vec::new()),
    })
}

#[cfg(test)]
pub(super) fn empty_lifecycle_tail() -> Vec<u8> {
    // The structural lifecycle prefix is a typed WorldSnapshot field now, so
    // an empty capsule begins directly with the CPRJ arena record.
    let mut bytes = Vec::new();
    // This concrete record contains only an integer and empty collections;
    // serialization cannot invoke a custom fallible serializer.
    append_record(&mut bytes, &LiveProjectileArenaSnapshot::default())
        .expect("empty projectile arena is serializable");
    bytes
}

pub(super) fn capture_record(world: &GameLogic, pending: &generals_sim::combat::PendingCombatSnapshot) -> SaveLoadResult<super::LifecycleRecordSnapshot> {
    world.validate_projectile_actor_births().map_err(corrupted)?;
    let record = world.combat_system.live_projectile_arena_snapshot();
    let actor_templates = record.projectiles.iter()
        .filter(|projectile| projectile.owns_receiving_actor())
        .map(|projectile| {
            let object = world.host_object(projectile.id)
                .ok_or_else(|| corrupted("projectile flight references missing world Object"))?;
            if !object.template_name.eq_ignore_ascii_case(&projectile.projectile_object_name) {
                return Err(corrupted("projectile template differs from its factory Object"));
            }
            Ok((projectile.id, object.template_name.clone()))
        })
        .collect::<SaveLoadResult<Vec<_>>>()?;
    let flight_statuses = record.projectiles.iter().filter_map(|shot|
        shot.damage_status_type.map(|status| (shot.id, status as u32))).collect::<Vec<_>>();
    let historic_damage = world.combat_system.historic_damage_snapshot();
    let queued_statuses = pending.damage_statuses();
    let row = capture_arena(record, actor_templates);
    if !flight_statuses.is_empty() || !historic_damage.is_empty() || queued_statuses.iter().any(Option::is_some) {
        let extended = CombatContinuationSnapshot {
            projectiles: row, historic_damage, flight_statuses, queued_statuses,
        };
        extended.decode(COMBAT_CONTINUATION_VERSION)?;
        return Ok(super::LifecycleRecordSnapshot {
            version: COMBAT_CONTINUATION_VERSION,
            payload: LifecycleRecordPayload::CombatContinuation(extended),
        });
    }
    validate_typed_payload(VERSION, &row)?;
    Ok(super::LifecycleRecordSnapshot::combat_projectiles(VERSION, row))
}

fn capture_arena(
    record: LiveProjectileArenaSnapshot,
    actor_templates: Vec<(crate::game_logic::ObjectId, String)>,
) -> CombatProjectileRecordSnapshot {
    let bindings = record
        .projectiles
        .iter()
        .filter_map(|projectile| {
            projectile
                .stream_binding
                .clone()
                .map(|binding| (projectile.id, binding))
        })
        .collect();
    let projectile_team_ids = record
        .projectiles
        .iter()
        .filter_map(|projectile| {
            projectile
                .source_projectile_team_id
                .map(|team_id| (projectile.id, team_id))
        })
        .collect();
    let geometries = record.projectiles.iter().filter_map(|projectile| {
        projectile.collision_geometry.map(|geometry| (projectile.id, geometry_to_typed(geometry)))
    }).collect();
    let motions = record.projectiles.iter().map(|projectile| {
        (projectile.id, projectile.missile_motion.as_ref().map(MissileMotionSnapshot::from))
    }).collect();
    CombatProjectileRecordSnapshot {
        arena: record.into(),
        bindings,
        projectile_team_ids,
        geometries: Some(geometries),
        motions: Some(motions),
        actor_templates: Some(actor_templates),
    }
}

#[cfg(test)]
fn append_record(bytes: &mut Vec<u8>, record: &LiveProjectileArenaSnapshot) -> SaveLoadResult<()> {
    let row = capture_arena(record.clone(), Vec::new());
    let payload = encode_typed_payload(VERSION, &row)?;
    let length = u32::try_from(payload.len())
        .map_err(|_| corrupted("projectile arena exceeds u32 framing"))?;
    bytes.extend_from_slice(TAG);
    bytes.extend_from_slice(&VERSION.to_le_bytes());
    bytes.extend_from_slice(&length.to_le_bytes());
    bytes.extend_from_slice(&payload);
    Ok(())
}

impl Decoded {
    pub(super) fn validate_world_objects(
        &self,
        objects: &std::collections::BTreeMap<crate::game_logic::ObjectId, super::ObjectSnapshot>,
    ) -> SaveLoadResult<()> {
        for (id, template_name) in &self.projectile_objects {
            let object = objects.get(id)
                .ok_or_else(|| corrupted("projectile flight references missing world Object"))?;
            if object.id != *id || !object.template_name.eq_ignore_ascii_case(template_name) {
                return Err(corrupted("projectile flight references mismatched world Object identity"));
            }
        }
        Ok(())
    }
}

pub(super) fn decode(
    records: &super::lifecycle_records::LifecycleRecords,
    required_new: bool,
) -> SaveLoadResult<Decoded> {
    let Some(record) = records.get(TAG) else {
        if required_new {
            return Err(corrupted(
                "required projectile arena frame missing or corrupt",
            ));
        }
        return Ok(Decoded {
            arena: LiveProjectileArenaSnapshot::default()
                .validate()
                .map_err(|error| corrupted(error.to_string()))?,
            projectile_objects: Vec::new(),
            history: Default::default(),
            queued_statuses: None,
        });
    };
    let version = record.version();
    if version == COMBAT_CONTINUATION_VERSION {
        return match record.typed_payload() {
            Some(LifecycleRecordPayload::CombatContinuation(row)) => row.decode(version),
            None => decode_exact::<CombatContinuationSnapshot>(record.payload())?.decode(version),
            _ => Err(corrupted("invalid combat continuation payload")),
        };
    }
    if !matches!(version, 4 | 5 | 6 | 7 | VERSION) {
        return Err(corrupted("invalid projectile arena version or length"));
    }
    if let Some(typed) = record.typed_payload() {
        return match typed {
            LifecycleRecordPayload::CombatProjectiles(row) => decoded_from_typed(version, row),
            _ => Err(corrupted("invalid typed projectile representation")),
        };
    }
    let row = decode_legacy_row(version, record.payload())?;
    decoded_from_typed(version, &row)
}

fn decode_exact<T: serde::de::DeserializeOwned>(payload: &[u8]) -> SaveLoadResult<T> {
    let (value, consumed) =
        bincode::serde::decode_from_slice(payload, bincode::config::legacy())
            .map_err(|error| corrupted(format!("invalid projectile arena: {error}")))?;
    if consumed != payload.len() {
        return Err(corrupted("projectile arena contains trailing bytes"));
    }
    Ok(value)
}

// The blob begins at the records region; the structural prefix and the CAMC
// camera continuation are typed WorldSnapshot fields now.
pub(super) fn prefix_len(_bytes: &[u8]) -> SaveLoadResult<usize> {
    Ok(0)
}

fn corrupted(message: impl Into<String>) -> SaveLoadError {
    SaveLoadError::Corrupted(message.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(record: &LiveProjectileArenaSnapshot) -> Vec<u8> {
        let mut bytes = Vec::new();
        append_record(&mut bytes, record).unwrap();
        bytes
    }

    fn decode_bytes(bytes: &[u8], required_new: bool) -> SaveLoadResult<Decoded> {
        let records = super::super::lifecycle_records::LifecycleRecords::parse(bytes)?;
        decode(&records, required_new)
    }

    #[test]
    fn empty_arena_cursor_is_framed_and_removed_from_legacy_readers() {
        let record = LiveProjectileArenaSnapshot {
            next_projectile_id: crate::game_logic::ObjectId(100123),
            projectiles: Vec::new(),
        };
        let mut bytes = frame(&record);
        // A following record owner must remain readable beside the arena.
        let world = GameLogic::new();
        super::super::object_layer_persist::append(&mut bytes, &world).unwrap();
        let records = super::super::lifecycle_records::LifecycleRecords::parse(&bytes).unwrap();
        let decoded = decode(&records, true).unwrap();
        assert!(records.get(b"OLYR").is_some());
        let mut world = GameLogic::new();
        world
            .combat_system
            .restore_live_projectile_arena(decoded.arena);
        assert_eq!(
            world
                .combat_system
                .live_projectile_arena_snapshot()
                .next_projectile_id
                .0,
            100123
        );
    }

    #[test]
    fn malformed_present_frame_never_becomes_an_empty_arena() {
        let bytes = frame(&Default::default());
        assert!(decode_bytes(&bytes[..bytes.len() - 1], true).is_err());
        let mut bad_tag = bytes.clone();
        bad_tag[0] = b'X';
        assert!(decode_bytes(&bad_tag, true).is_err());
        let mut version = bytes.clone();
        version[4..8].copy_from_slice(&99_u32.to_le_bytes());
        assert!(decode_bytes(&version, true).is_err());
        let mut duplicate = bytes.clone();
        duplicate.extend_from_slice(&bytes);
        assert!(decode_bytes(&duplicate, true).is_err());
    }

    fn one_bound_flight() -> LiveProjectileArenaSnapshot {
        let mut projectile = crate::game_logic::combat::Projectile::new(
            crate::game_logic::ObjectId(100000),
            glam::Vec3::ZERO,
            glam::Vec3::X,
            7.0,
            crate::game_logic::combat::DamageType::Bullet,
            crate::game_logic::ObjectId(1),
            Some(crate::game_logic::ObjectId(2)),
        );
        projectile.position = glam::Vec3::new(-0.0, f32::MIN_POSITIVE, 4.0);
        projectile.source_projectile_team_id = Some(42);
        projectile.launcher_bonus_mask = 1 << 5;
        projectile.projectile_bonus_mask = 1 << 8;
        projectile.projectile_upgrades_initialized = true;
        projectile.computed_bonus_mask = Some((1 << 5) | (1 << 8));
        projectile.collision_geometry = Some(crate::game_logic::HostGeometryInfo {
            geom_type: crate::game_logic::HostGeometryType::Sphere,
            major_radius: 3.0,
            ..Default::default()
        });
        projectile.stream_binding = Some(ProjectileStreamBinding {
            slot: 2,
            name: String::new(),
        });
        LiveProjectileArenaSnapshot {
            next_projectile_id: crate::game_logic::ObjectId(100001),
            projectiles: vec![projectile],
        }
    }

    #[test]
    fn current_frame_preserves_projectile_geometry_team_and_binding() {
        let record = one_bound_flight();
        let current = frame(&record);
        let decoded = decode_bytes(&current, true).unwrap();
        let mut world = GameLogic::new();
        world
            .combat_system
            .restore_live_projectile_arena(decoded.arena);
        assert_eq!(
            world.combat_system.projectiles_snapshot()[0].stream_binding,
            record.projectiles[0].stream_binding
        );
        assert_eq!(
            world.combat_system.projectiles_snapshot()[0].source_projectile_team_id,
            Some(42)
        );
        assert_eq!(
            world.combat_system.projectiles_snapshot()[0].collision_geometry,
            record.projectiles[0].collision_geometry
        );
        let restored = world.combat_system.projectiles_snapshot();
        assert_eq!(restored[0].launcher_bonus_mask, 1 << 5);
        assert_eq!(restored[0].projectile_bonus_mask, 1 << 8);
        assert!(restored[0].projectile_upgrades_initialized);
        assert_eq!(restored[0].computed_bonus_mask, Some((1 << 5) | (1 << 8)));
        assert!(restored[0].missile_motion.is_none());
    }

    #[test]
    fn extended_projectile_record_rejects_invalid_status_bindings() {
        let arena = one_bound_flight();
        let id = arena.projectiles[0].id;
        let valid = CombatContinuationSnapshot {
            projectiles: capture_arena(arena, Vec::new()),
            historic_damage: Default::default(),
            flight_statuses: vec![(id, ObjectStatusTypes::FaerieFire as u32)],
            queued_statuses: vec![Some(ObjectStatusTypes::Aflame as u32), None],
        };
        let wire = bincode_legacy::serialize(&valid).unwrap();
        assert_eq!(decode_extended_payload(&wire).unwrap(), valid);
        assert!(valid.decode(VERSION).is_err());

        let mut duplicate = valid.clone();
        duplicate.flight_statuses.push(duplicate.flight_statuses[0]);
        assert!(duplicate.decode(COMBAT_CONTINUATION_VERSION).is_err());
        let mut unknown = valid.clone();
        unknown.flight_statuses[0].0 = ObjectId(999);
        assert!(unknown.decode(COMBAT_CONTINUATION_VERSION).is_err());
        let mut bad_flight = valid.clone();
        bad_flight.flight_statuses[0].1 = u32::MAX;
        assert!(bad_flight.decode(COMBAT_CONTINUATION_VERSION).is_err());
        let mut bad_queue = valid;
        bad_queue.queued_statuses[1] = Some(u32::MAX);
        assert!(bad_queue.decode(COMBAT_CONTINUATION_VERSION).is_err());
    }

    #[test]
    fn version_four_flights_keep_legacy_collision_behavior() {
        let record = one_bound_flight();
        let projectile = &record.projectiles[0];
        let payload = bincode_legacy::serialize(&ArenaWithStreamsV3 {
            arena: bincode_legacy::serialize(&record).unwrap(),
            bindings: vec![(projectile.id, projectile.stream_binding.clone().unwrap())],
            projectile_team_ids: vec![(projectile.id, 42)],
        }).unwrap();
        let mut bytes = Vec::new();
        bytes.extend_from_slice(TAG);
        bytes.extend_from_slice(&4_u32.to_le_bytes());
        bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&payload);
        let mut world = GameLogic::new();
        world.combat_system.restore_live_projectile_arena(decode_bytes(&bytes, true).unwrap().arena);
        let restored = world.combat_system.projectiles_snapshot();
        assert_eq!(restored[0].collision_geometry, None);
        assert_eq!(restored[0].source_projectile_team_id, Some(42));
        assert_eq!(restored[0].stream_binding, projectile.stream_binding);
        assert!(restored[0].missile_motion.is_none());
    }

    #[test]
    fn version_five_flights_remain_readable() {
        let record = one_bound_flight();
        let projectile = &record.projectiles[0];
        let payload = bincode_legacy::serialize(&ArenaWithGeometry {
            arena: bincode_legacy::serialize(&record).unwrap(),
            bindings: vec![(projectile.id, projectile.stream_binding.clone().unwrap())],
            projectile_team_ids: vec![(projectile.id, 42)],
            geometries: vec![(projectile.id, projectile.collision_geometry.unwrap())],
        }).unwrap();
        let mut bytes = Vec::new();
        bytes.extend_from_slice(TAG);
        bytes.extend_from_slice(&5_u32.to_le_bytes());
        bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&payload);
        let mut world = GameLogic::new();
        world.combat_system.restore_live_projectile_arena(decode_bytes(&bytes, true).unwrap().arena);
        let restored = world.combat_system.projectiles_snapshot();
        assert_eq!(restored[0].collision_geometry, projectile.collision_geometry);
        assert_eq!(restored[0].source_projectile_team_id, Some(42));
        assert_eq!(restored[0].stream_binding, projectile.stream_binding);
        assert!(restored[0].missile_motion.is_none());
    }

    #[test]
    fn current_frame_rejects_duplicate_missing_unknown_and_malformed_motion_entries() {
        let record = one_bound_flight();
        let id = record.projectiles[0].id;
        for motions in [
            vec![(id, None), (id, None)],
            vec![],
            vec![(crate::game_logic::ObjectId(9), None)],
            vec![(id, None), (crate::game_logic::ObjectId(9), None)],
            vec![(id, Some(b"not json".to_vec()))],
        ] {
            let framed = ArenaWithMotion {
                arena: bincode_legacy::serialize(&record).unwrap(),
                bindings: Vec::new(),
                projectile_team_ids: Vec::new(),
                geometries: Vec::new(),
                motions,
            };
            let payload = bincode_legacy::serialize(&ArenaWithActorIdentity {
                motion: framed,
                actor_templates: Vec::new(),
            }).unwrap();
            let mut bytes = Vec::new();
            bytes.extend_from_slice(TAG);
            bytes.extend_from_slice(&VERSION.to_le_bytes());
            bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            bytes.extend_from_slice(&payload);
            assert!(decode_bytes(&bytes, true).is_err());
        }
    }

    #[test]
    fn current_frame_rejects_unbound_and_duplicate_actor_identities() {
        let record = one_bound_flight();
        let id = record.projectiles[0].id;
        for actor_templates in [
            vec![(id, String::new())],
            vec![(id, "SameMissile".into())],
            vec![(id, "SameMissile".into()), (id, "SameMissile".into())],
        ] {
            let framed = ArenaWithActorIdentity {
                motion: ArenaWithMotion {
                    arena: bincode_legacy::serialize(&record).unwrap(),
                    bindings: Vec::new(),
                    projectile_team_ids: Vec::new(),
                    geometries: Vec::new(),
                    motions: vec![(id, None)],
                },
                actor_templates,
            };
            let payload = bincode_legacy::serialize(&framed).unwrap();
            let mut bytes = Vec::new();
            bytes.extend_from_slice(TAG);
            bytes.extend_from_slice(&VERSION.to_le_bytes());
            bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            bytes.extend_from_slice(&payload);
            assert!(decode_bytes(&bytes, true).is_err());
        }
    }

    #[test]
    fn legacy_frames_reject_missile_motion_but_accept_absent_motion() {
        let record = one_bound_flight();
        let id = record.projectiles[0].id;
        for version in [6_u32, 7] {
            for (motion, accepted) in [(None, true), (Some(br#"{"actor":{}}"#.to_vec()), false)] {
                let framed = ArenaWithMotion {
                    arena: bincode_legacy::serialize(&record).unwrap(),
                    bindings: Vec::new(),
                    projectile_team_ids: Vec::new(),
                    geometries: Vec::new(),
                    motions: vec![(id, motion)],
                };
                let payload = bincode_legacy::serialize(&framed).unwrap();
                let mut bytes = Vec::new();
                bytes.extend_from_slice(TAG);
                bytes.extend_from_slice(&version.to_le_bytes());
                bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
                bytes.extend_from_slice(&payload);
                assert_eq!(decode_bytes(&bytes, true).is_ok(), accepted);
            }
        }
    }

    #[test]
    fn stream_v2_rejects_duplicate_unknown_and_invalid_slot_before_commit() {
        let record = one_bound_flight();
        let id = record.projectiles[0].id;
        let valid = record.projectiles[0].stream_binding.clone().unwrap();
        for bindings in [
            vec![(id, valid.clone()), (id, valid.clone())],
            vec![(crate::game_logic::ObjectId(9), valid.clone())],
            vec![(
                id,
                ProjectileStreamBinding {
                    slot: 3,
                    name: "Bad".into(),
                },
            )],
        ] {
            let framed = ArenaWithStreamsV3 {
                arena: bincode_legacy::serialize(&record).unwrap(),
                bindings,
                projectile_team_ids: Vec::new(),
            };
            let payload = bincode_legacy::serialize(&framed).unwrap();
            let mut bytes =
                Vec::new();
            bytes.extend_from_slice(TAG);
            bytes.extend_from_slice(&4_u32.to_le_bytes());
            bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            bytes.extend_from_slice(&payload);
            assert!(decode_bytes(&bytes, true).is_err());
        }
    }

    #[test]
    fn historical_envelope_only_tail_remains_readable() {
        assert!(decode_bytes(&[0, 0, 0, 0], true).is_err());
        assert!(decode_bytes(&empty_lifecycle_tail(), true).is_ok());
        let decoded = decode_bytes(&[0, 0, 0, 0], false).unwrap();
        assert!(decoded.projectile_objects.is_empty());
        let mut world = GameLogic::new();
        world
            .combat_system
            .restore_live_projectile_arena(decoded.arena);
        assert_eq!(
            world
                .combat_system
                .live_projectile_arena_snapshot()
                .next_projectile_id,
            LiveProjectileArenaSnapshot::default().next_projectile_id
        );
    }

    #[test]
    fn typed_legacy_payload_round_trips_exact_ieee_bits_and_rejects_malformed_rows() {
        let record = one_bound_flight();
        let bytes = frame(&record);
        let records = super::super::lifecycle_records::LifecycleRecords::parse(&bytes).unwrap();
        let legacy = records.get(TAG).unwrap();
        let typed = decode_legacy_payload(legacy.version(), legacy.payload()).unwrap();
        assert_eq!(encode_typed_payload(legacy.version(), &typed).unwrap(), legacy.payload());
        let mut trailing = legacy.payload().to_vec();
        trailing.push(0);
        assert!(decode_legacy_payload(legacy.version(), &trailing).is_err());

        let mut duplicate = typed.clone();
        duplicate.bindings.push(duplicate.bindings[0].clone());
        assert!(validate_typed_payload(legacy.version(), &duplicate).is_err());
        let mut unknown_motion = typed.clone();
        unknown_motion.motions.as_mut().unwrap().push((crate::game_logic::ObjectId(999), None));
        assert!(validate_typed_payload(legacy.version(), &unknown_motion).is_err());
        let mut nonfinite = typed.clone();
        nonfinite.geometries.as_mut().unwrap()[0].1.major_radius_bits = f32::NAN.to_bits();
        assert!(validate_typed_payload(legacy.version(), &nonfinite).is_err());
        let mut wrong_shape = typed.clone();
        wrong_shape.actor_templates = None;
        assert!(validate_typed_payload(legacy.version(), &wrong_shape).is_err());

        // Detached historical outer versions retain their original field
        // shape and version instead of being normalized to v10.
        let mut v4 = typed.clone();
        v4.geometries = None;
        v4.motions = None;
        v4.actor_templates = None;
        let v4_bytes = encode_typed_payload(4, &v4).unwrap();
        assert_eq!(decode_legacy_payload(4, &v4_bytes).unwrap(), v4);
        let mut v5 = typed.clone();
        v5.motions = None;
        v5.actor_templates = None;
        let v5_bytes = encode_typed_payload(5, &v5).unwrap();
        assert_eq!(decode_legacy_payload(5, &v5_bytes).unwrap(), v5);
        for version in [6, 7] {
            let mut old = typed.clone();
            old.actor_templates = None;
            for (_, motion) in old.motions.as_mut().unwrap() {
                *motion = None;
            }
            let bytes = encode_typed_payload(version, &old).unwrap();
            assert_eq!(decode_legacy_payload(version, &bytes).unwrap(), old);
        }
    }

    #[test]
    fn typed_spawn_roster_round_trips_through_lifecycle_field() {
        let mut tail = super::super::lifecycle_tail::LifecycleTail::default();
        tail.spawn_behavior_rosters =
            Some(vec![super::super::lifecycle_tail::SpawnBehaviorRoster {
                producer_id: 7,
                replacement_times: vec![12, 48],
                legacy_without_deadlines: false,
                door_state: Some((7, vec![Some(9), None])),
                runtime: Some((true, true, 2, 0, 0)),
                children: vec![super::super::lifecycle_tail::SpawnBehaviorRosterChild {
                    child_id: u32::from_le_bytes(*b"WSFL"),
                    tombstone: true,
                    slot: Some(2),
                }],
            }]);
        let framed = bincode_legacy::serialize(&tail).unwrap();
        let decoded: super::super::lifecycle_tail::LifecycleTail =
            bincode_legacy::deserialize(&framed).unwrap();
        assert_eq!(decoded, tail);
    }
}
