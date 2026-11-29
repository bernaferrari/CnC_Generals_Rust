//! Receiving live projectile arena continuation. The frame sits immediately
//! after the structural lifecycle prefix, never inside a positional save record.
use crate::game_logic::GameLogic;
use crate::game_logic::combat::{
    LiveProjectileArenaSnapshot, MissileMotion, ProjectileStreamBinding, ValidatedLiveProjectileArena,
};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;

const TAG: &[u8; 4] = b"CPRJ";
// Version 10 records the parent MoveTo arrival state of live missiles.
const VERSION: u32 = 10;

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

pub(super) struct Decoded<'a> {
    pub arena: ValidatedLiveProjectileArena,
    projectile_objects: Vec<(crate::game_logic::ObjectId, String)>,
    pub legacy_tail: Cow<'a, [u8]>,
}

pub(super) fn empty_lifecycle_tail() -> Vec<u8> {
    let mut bytes = super::lifecycle_tail::encode_lifecycle_tail(&Default::default());
    // This concrete record contains only an integer and empty collections;
    // serialization cannot invoke a custom fallible serializer.
    append_record(&mut bytes, &LiveProjectileArenaSnapshot::default())
        .expect("empty projectile arena is serializable");
    bytes
}

pub(super) fn append(bytes: &mut Vec<u8>, world: &GameLogic) -> SaveLoadResult<()> {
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
    append_record_with_identities(bytes, &record, actor_templates)
}

pub(super) fn append_record(
    bytes: &mut Vec<u8>,
    record: &LiveProjectileArenaSnapshot,
) -> SaveLoadResult<()> {
    append_record_with_identities(bytes, record, Vec::new())
}

fn append_record_with_identities(
    bytes: &mut Vec<u8>,
    record: &LiveProjectileArenaSnapshot,
    actor_templates: Vec<(crate::game_logic::ObjectId, String)>,
) -> SaveLoadResult<()> {
    let arena = bincode_legacy::serialize(record)
        .map_err(|error| corrupted(format!("encoding projectile arena: {error}")))?;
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
        projectile.collision_geometry.map(|geometry| (projectile.id, geometry))
    }).collect();
    let motions = record.projectiles.iter().map(|projectile| {
        let motion = projectile.missile_motion.as_ref().map(|motion| {
            if !motion.validate() {
                return Err(corrupted("invalid projectile missile motion"));
            }
            serde_json::to_vec(motion)
                .map_err(|error| corrupted(format!("encoding projectile missile motion: {error}")))
        }).transpose()?;
        Ok((projectile.id, motion))
    }).collect::<SaveLoadResult<Vec<_>>>()?;
    let payload = bincode_legacy::serialize(&ArenaWithActorIdentity {
        motion: ArenaWithMotion {
            arena,
            bindings,
            projectile_team_ids,
            geometries,
            motions,
        },
        actor_templates,
    })
    .map_err(|error| corrupted(format!("encoding projectile stream bindings: {error}")))?;
    let length = u32::try_from(payload.len())
        .map_err(|_| corrupted("projectile arena exceeds u32 framing"))?;
    bytes.extend_from_slice(TAG);
    bytes.extend_from_slice(&VERSION.to_le_bytes());
    bytes.extend_from_slice(&length.to_le_bytes());
    bytes.extend_from_slice(&payload);
    Ok(())
}

impl Decoded<'_> {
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

pub(super) fn decode(bytes: &[u8], required_new: bool) -> SaveLoadResult<Decoded<'_>> {
    // Validate the envelope contents as well as their structural byte widths.
    super::lifecycle_tail::decode_lifecycle_tail(bytes)?;
    let boundary = prefix_len(bytes)?;
    let suffix = &bytes[boundary..];
    if !suffix.starts_with(TAG) {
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
            legacy_tail: Cow::Borrowed(bytes),
        });
    }
    let mut offset = 4;
    let version = word(suffix, &mut offset)?;
    let length = word(suffix, &mut offset)? as usize;
    if !matches!(version, 4 | 5 | 6 | 7 | VERSION) {
        return Err(corrupted("invalid projectile arena version or length"));
    }
    let end = offset
        .checked_add(length)
        .ok_or_else(|| corrupted("projectile arena overflow"))?;
    let payload = suffix
        .get(offset..end)
        .ok_or_else(|| corrupted("projectile arena truncated"))?;
    let (record, actor_templates): (LiveProjectileArenaSnapshot, Vec<_>) = match version {
        4 | 5 | 6 | 7 | VERSION => {
            let (framed, geometries, motions, actor_templates) = match version {
                4 => (decode_exact::<ArenaWithStreamsV3>(payload)?, Vec::new(), None, Vec::new()),
                5 => {
                    let frame: ArenaWithGeometry = decode_exact(payload)?;
                    (ArenaWithStreamsV3 {
                        arena: frame.arena,
                        bindings: frame.bindings,
                        projectile_team_ids: frame.projectile_team_ids,
                    }, frame.geometries, None, Vec::new())
                }
                6 | 7 | VERSION => {
                    let (frame, identities) = if version == VERSION {
                        let frame: ArenaWithActorIdentity = decode_exact(payload)?;
                        (frame.motion, frame.actor_templates)
                    } else {
                        (decode_exact::<ArenaWithMotion>(payload)?, Vec::new())
                    };
                    // v6 held synthetic actors; v7 did not record the actual
                    // factory Object template. Neither can bind live missiles.
                    if version != VERSION && frame.motions.iter().any(|(_, motion)| motion.is_some()) {
                        return Err(corrupted("legacy missile motion lacks factory Object identity"));
                    }
                    (ArenaWithStreamsV3 {
                        arena: frame.arena,
                        bindings: frame.bindings,
                        projectile_team_ids: frame.projectile_team_ids,
                    }, frame.geometries, Some(frame.motions), identities)
                }
                _ => unreachable!("version checked above"),
            };
            let mut arena: LiveProjectileArenaSnapshot = decode_exact(&framed.arena)?;
            apply_bindings(&mut arena, framed.bindings)?;
            let mut seen = std::collections::HashSet::new();
            for (id, team_id) in framed.projectile_team_ids {
                if !seen.insert(id) {
                    return Err(corrupted("duplicate projectile Team identity"));
                }
                let projectile = arena
                    .projectiles
                    .iter_mut()
                    .find(|projectile| projectile.id == id)
                    .ok_or_else(|| {
                        corrupted("projectile Team identity references unknown flight")
                    })?;
                projectile.source_projectile_team_id = Some(team_id);
            }
            let mut seen_geometry = std::collections::HashSet::new();
            for (id, geometry) in geometries {
                if !seen_geometry.insert(id)
                    || !geometry.height.is_finite()
                    || !geometry.major_radius.is_finite()
                    || !geometry.minor_radius.is_finite()
                {
                    return Err(corrupted("invalid or duplicate projectile geometry"));
                }
                let projectile = arena.projectiles.iter_mut()
                    .find(|projectile| projectile.id == id)
                    .ok_or_else(|| corrupted("projectile geometry references unknown flight"))?;
                projectile.collision_geometry = Some(geometry);
            }
            if let Some(motions) = motions {
                apply_motions(&mut arena, motions)?;
            }
            (arena, actor_templates)
        }
        _ => unreachable!("version checked above"),
    };
    if suffix[end..].starts_with(TAG) {
        return Err(corrupted("duplicate projectile arena frame"));
    }
    let mut identities = std::collections::HashMap::new();
    for (id, template) in actor_templates {
        if template.is_empty() || identities.insert(id, template).is_some() {
            return Err(corrupted("invalid or duplicate projectile Object identity"));
        }
    }
    let mut projectile_objects = Vec::new();
    for projectile in record.projectiles.iter().filter(|projectile| projectile.owns_receiving_actor()) {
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
    let arena = record.validate().map_err(|error| corrupted(error.to_string()))?;
    let mut legacy = Vec::with_capacity(bytes.len() - (end));
    legacy.extend_from_slice(&bytes[..boundary]);
    legacy.extend_from_slice(&suffix[end..]);
    Ok(Decoded {
        arena,
        projectile_objects,
        legacy_tail: Cow::Owned(legacy),
    })
}

fn apply_bindings(
    arena: &mut LiveProjectileArenaSnapshot,
    bindings: Vec<(crate::game_logic::ObjectId, ProjectileStreamBinding)>,
) -> SaveLoadResult<()> {
    let mut seen = std::collections::HashSet::new();
    for (id, binding) in bindings {
        if binding.slot > 2 || !seen.insert(id) {
            return Err(corrupted("invalid or duplicate projectile stream binding"));
        }
        let projectile = arena
            .projectiles
            .iter_mut()
            .find(|projectile| projectile.id == id)
            .ok_or_else(|| corrupted("projectile stream binding references unknown flight"))?;
        projectile.stream_binding = Some(binding);
    }
    Ok(())
}

fn apply_motions(
    arena: &mut LiveProjectileArenaSnapshot,
    motions: Vec<(crate::game_logic::ObjectId, Option<Vec<u8>>)>,
) -> SaveLoadResult<()> {
    let mut by_id = std::collections::HashMap::with_capacity(motions.len());
    for (id, motion) in motions {
        if by_id.insert(id, motion).is_some() {
            return Err(corrupted("duplicate projectile missile motion identity"));
        }
    }
    for projectile in &mut arena.projectiles {
        let motion = by_id.remove(&projectile.id)
            .ok_or_else(|| corrupted("missing projectile missile motion identity"))?;
        projectile.missile_motion = motion.map(|bytes| {
            let motion: MissileMotion = serde_json::from_slice(&bytes)
                .map_err(|error| corrupted(format!("invalid projectile missile motion: {error}")))?;
            if !motion.validate() {
                return Err(corrupted("invalid projectile missile motion"));
            }
            Ok(motion)
        }).transpose()?;
    }
    if !by_id.is_empty() {
        return Err(corrupted("projectile missile motion references unknown flight"));
    }
    Ok(())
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

// Historical envelope-only tails and envelope+contain-only tails are valid.
// Modern captures always include both counts, even when they are zero.
pub(super) fn prefix_len(bytes: &[u8]) -> SaveLoadResult<usize> {
    super::camera_continuation::prefix_len(bytes)
}

pub(super) fn historical_prefix_len(bytes: &[u8]) -> SaveLoadResult<usize> {
    if bytes.is_empty() {
        return Ok(0);
    }
    let mut offset = 0;
    let count = word(bytes, &mut offset)? as usize;
    if count > bytes.len() / 4 {
        return Err(corrupted("lifecycle envelope count exceeds input"));
    }
    for _ in 0..count {
        let length = word(bytes, &mut offset)? as usize;
        advance(bytes, &mut offset, length)?;
    }
    for _ in 0..2 {
        if offset == bytes.len() {
            break;
        }
        let count = word(bytes, &mut offset)? as usize;
        let length = count
            .checked_mul(16)
            .ok_or_else(|| corrupted("lifecycle link count overflow"))?;
        advance(bytes, &mut offset, length)?;
    }
    // Ordered SpawnBehavior rosters are an additive, length-framed part of
    // the structural lifecycle prefix. Camera continuation is appended
    // immediately afterward, so leave old no-SBRO tails at the exact legacy
    // boundary and consume only a fully present roster frame when tagged.
    let suffix = bytes.get(offset..).unwrap_or(&[]);
    const SPAWN_ROSTER_MAGIC: &[u8; 4] = b"SBRO";
    const SPAWN_ROSTER_V2_MAGIC: &[u8; 4] = b"SBR2";
    const SPAWN_ROSTER_V3_MAGIC: &[u8; 4] = b"SBR3";
    const SPAWN_ROSTER_V4_MAGIC: &[u8; 4] = b"SBR4";
    if suffix.starts_with(SPAWN_ROSTER_MAGIC) || suffix.starts_with(SPAWN_ROSTER_V2_MAGIC)
        || suffix.starts_with(SPAWN_ROSTER_V3_MAGIC) || suffix.starts_with(SPAWN_ROSTER_V4_MAGIC) {
        offset += 4;
        let payload_len = word(bytes, &mut offset)? as usize;
        advance(bytes, &mut offset, payload_len)?;
    } else if !suffix.is_empty()
        && (SPAWN_ROSTER_MAGIC.starts_with(suffix)
            || SPAWN_ROSTER_V2_MAGIC.starts_with(suffix)
            || SPAWN_ROSTER_V3_MAGIC.starts_with(suffix)
            || SPAWN_ROSTER_V4_MAGIC.starts_with(suffix))
    {
        return Err(corrupted("lifecycle spawn behavior frame truncated"));
    }
    Ok(offset)
}

fn word(bytes: &[u8], offset: &mut usize) -> SaveLoadResult<u32> {
    let end = offset
        .checked_add(4)
        .ok_or_else(|| corrupted("lifecycle word overflow"))?;
    let value = bytes
        .get(*offset..end)
        .ok_or_else(|| corrupted("lifecycle word truncated"))?;
    *offset = end;
    Ok(u32::from_le_bytes(value.try_into().unwrap()))
}
fn advance(bytes: &[u8], offset: &mut usize, length: usize) -> SaveLoadResult<()> {
    let end = offset
        .checked_add(length)
        .ok_or_else(|| corrupted("lifecycle length overflow"))?;
    if end > bytes.len() {
        return Err(corrupted("lifecycle prefix truncated"));
    }
    *offset = end;
    Ok(())
}
fn corrupted(message: impl Into<String>) -> SaveLoadError {
    SaveLoadError::Corrupted(message.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(record: &LiveProjectileArenaSnapshot) -> Vec<u8> {
        let mut bytes = super::super::lifecycle_tail::encode_lifecycle_tail(&Default::default());
        append_record(&mut bytes, record).unwrap();
        bytes
    }

    #[test]
    fn empty_arena_cursor_is_framed_and_removed_from_legacy_readers() {
        let record = LiveProjectileArenaSnapshot {
            next_projectile_id: crate::game_logic::ObjectId(100123),
            projectiles: Vec::new(),
        };
        let mut bytes = frame(&record);
        // An opaque old owner frame must remain byte-identical after removal.
        bytes.extend_from_slice(b"SPCD\x02\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0");
        let decoded = decode(&bytes, true).unwrap();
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
        let mut expected = super::super::lifecycle_tail::encode_lifecycle_tail(&Default::default());
        expected.extend_from_slice(b"SPCD\x02\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0");
        assert_eq!(decoded.legacy_tail.as_ref(), expected);
    }

    #[test]
    fn malformed_present_frame_never_becomes_an_empty_arena() {
        let bytes = frame(&Default::default());
        assert!(decode(&bytes[..bytes.len() - 1], true).is_err());
        let mut bad_tag = bytes.clone();
        bad_tag[12] = b'X';
        assert!(decode(&bad_tag, true).is_err());
        let mut version = bytes.clone();
        version[16..20].copy_from_slice(&99_u32.to_le_bytes());
        assert!(decode(&version, true).is_err());
        let mut duplicate = bytes.clone();
        duplicate.extend_from_slice(&bytes[12..]);
        assert!(decode(&duplicate, true).is_err());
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
        let decoded = decode(&current, true).unwrap();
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
    fn version_four_flights_keep_legacy_collision_behavior() {
        let record = one_bound_flight();
        let projectile = &record.projectiles[0];
        let payload = bincode_legacy::serialize(&ArenaWithStreamsV3 {
            arena: bincode_legacy::serialize(&record).unwrap(),
            bindings: vec![(projectile.id, projectile.stream_binding.clone().unwrap())],
            projectile_team_ids: vec![(projectile.id, 42)],
        }).unwrap();
        let mut bytes = super::super::lifecycle_tail::encode_lifecycle_tail(&Default::default());
        bytes.extend_from_slice(TAG);
        bytes.extend_from_slice(&4_u32.to_le_bytes());
        bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&payload);
        let mut world = GameLogic::new();
        world.combat_system.restore_live_projectile_arena(decode(&bytes, true).unwrap().arena);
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
        let mut bytes = super::super::lifecycle_tail::encode_lifecycle_tail(&Default::default());
        bytes.extend_from_slice(TAG);
        bytes.extend_from_slice(&5_u32.to_le_bytes());
        bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&payload);
        let mut world = GameLogic::new();
        world.combat_system.restore_live_projectile_arena(decode(&bytes, true).unwrap().arena);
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
            let mut bytes = super::super::lifecycle_tail::encode_lifecycle_tail(&Default::default());
            bytes.extend_from_slice(TAG);
            bytes.extend_from_slice(&VERSION.to_le_bytes());
            bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            bytes.extend_from_slice(&payload);
            assert!(decode(&bytes, true).is_err());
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
            let mut bytes = super::super::lifecycle_tail::encode_lifecycle_tail(&Default::default());
            bytes.extend_from_slice(TAG);
            bytes.extend_from_slice(&VERSION.to_le_bytes());
            bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            bytes.extend_from_slice(&payload);
            assert!(decode(&bytes, true).is_err());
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
                let mut bytes = super::super::lifecycle_tail::encode_lifecycle_tail(&Default::default());
                bytes.extend_from_slice(TAG);
                bytes.extend_from_slice(&version.to_le_bytes());
                bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
                bytes.extend_from_slice(&payload);
                assert_eq!(decode(&bytes, true).is_ok(), accepted);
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
                super::super::lifecycle_tail::encode_lifecycle_tail(&Default::default());
            bytes.extend_from_slice(TAG);
            bytes.extend_from_slice(&4_u32.to_le_bytes());
            bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            bytes.extend_from_slice(&payload);
            assert!(decode(&bytes, true).is_err());
        }
    }

    #[test]
    fn historical_envelope_only_tail_remains_readable() {
        assert!(decode(&[0, 0, 0, 0], true).is_err());
        assert!(decode(&empty_lifecycle_tail(), true).is_ok());
        let decoded = decode(&[0, 0, 0, 0], false).unwrap();
        assert_eq!(decoded.legacy_tail.as_ref(), &[0, 0, 0, 0]);
    }

    #[test]
    fn historical_prefix_consumes_framed_hex_spawn_roster_and_preserves_legacy_suffix() {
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
        let framed = super::super::lifecycle_tail::encode_lifecycle_tail(&tail);
        assert!(!framed.windows(4).any(|window| window == b"WSFL"));
        assert_eq!(historical_prefix_len(&framed).unwrap(), framed.len());

        let mut legacy = tail;
        legacy.spawn_behavior_rosters = None;
        let mut legacy = super::super::lifecycle_tail::encode_lifecycle_tail(&legacy);
        let prefix_len = legacy.len();
        legacy.extend_from_slice(b"CAMR\x01\x00\x00\x00");
        assert_eq!(historical_prefix_len(&legacy).unwrap(), prefix_len);
    }
}
