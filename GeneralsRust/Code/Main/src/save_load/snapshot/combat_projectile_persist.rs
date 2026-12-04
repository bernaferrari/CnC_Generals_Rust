//! Typed receiving-world projectile arena continuation.
use crate::game_logic::GameLogic;
use crate::game_logic::combat::{
    LiveProjectileArenaSnapshot, ProjectileStreamBinding, ValidatedLiveProjectileArena,
};
use crate::save_load::{SaveLoadError, SaveLoadResult};
pub use generals_sim::combat::projectile_snapshot::LiveProjectileArenaRecordSnapshot;
use generals_sim::combat::missile_motion::MissileMotion;
pub use generals_sim::combat::missile_motion::MissileMotionSnapshot;
use generals_sim::object::GeometryType;
use serde::{Deserialize, Serialize};

use generals_sim::combat::historic_damage::HistoricDamageHistory;
use generals_sim::combat::combat_effect_snapshot::CombatEffectSnapshot;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CombatContinuationSnapshot {
    pub flights: CombatProjectileRecordSnapshot,
    pub effects: Option<CombatEffectSnapshot>,
}

fn decode_continuation(record: &CombatContinuationSnapshot) -> SaveLoadResult<Decoded> {
    let mut decoded = decoded_from_typed(&record.flights)?;
    if let Some(effects) = &record.effects {
        (decoded.arena, decoded.history) = effects.restore_flight_effects(decoded.arena).map_err(corrupted)?;
        decoded.queued_statuses = Some(effects.queued_statuses().to_vec());
    }
    Ok(decoded)
}

/// The projectile arena and the continuation required by each live flight.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CombatProjectileRecordSnapshot {
    pub arena: LiveProjectileArenaRecordSnapshot,
    pub bindings: Vec<(crate::game_logic::ObjectId, ProjectileStreamBinding)>,
    pub projectile_team_ids: Vec<(crate::game_logic::ObjectId, u32)>,
    pub geometries: Vec<(crate::game_logic::ObjectId, GeometryShapeSnapshot)>,
    pub motions: Vec<(crate::game_logic::ObjectId, Option<MissileMotionSnapshot>)>,
    pub actor_templates: Vec<(crate::game_logic::ObjectId, String)>,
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

pub(crate) fn validate_typed_payload(row: &CombatContinuationSnapshot) -> SaveLoadResult<()> {
    decode_continuation(row).map(|_| ())
}

fn decoded_from_typed(row: &CombatProjectileRecordSnapshot) -> SaveLoadResult<Decoded> {
    let raw = raw_arena_from_typed(row)?;
    let mut identities = std::collections::HashMap::new();
    for (id, template) in row.actor_templates.clone() {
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
    for (id, shape) in &row.geometries {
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
    for (id, motion) in &row.motions {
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
    Ok(arena)
}

pub(super) struct Decoded {
    pub arena: ValidatedLiveProjectileArena,
    projectile_objects: Vec<(crate::game_logic::ObjectId, String)>,
    pub history: HistoricDamageHistory,
    pub queued_statuses: Option<Vec<Option<u32>>>,
}

pub(super) fn empty_record() -> CombatContinuationSnapshot {
    CombatContinuationSnapshot {
        flights: capture_arena(Default::default(), Vec::new()),
        effects: None,
    }
}

pub(super) fn capture_record(world: &GameLogic, pending: &generals_sim::combat::PendingCombatSnapshot) -> SaveLoadResult<CombatContinuationSnapshot> {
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
    let effects = world.combat_system.projectile_effect_snapshot(&record, pending);
    let record = CombatContinuationSnapshot {
        flights: capture_arena(record, actor_templates),
        effects: (!effects.is_empty()).then_some(effects),
    };
    validate_typed_payload(&record)?;
    Ok(record)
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
        geometries,
        motions,
        actor_templates,
    }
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
    record: Option<&CombatContinuationSnapshot>,
    required_new: bool,
) -> SaveLoadResult<Decoded> {
    let Some(record) = record else {
        if required_new {
            return Err(corrupted(
                "required projectile arena is missing",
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
    decode_continuation(record)
}

fn corrupted(message: impl Into<String>) -> SaveLoadError {
    SaveLoadError::Corrupted(message.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    use super::super::lifecycle_records::LifecycleRecordSnapshots;

    fn storage(row: CombatProjectileRecordSnapshot) -> LifecycleRecordSnapshots {
        LifecycleRecordSnapshots {
            combat_projectile: Some(CombatContinuationSnapshot { flights: row, effects: None }),
            ..Default::default()
        }
    }

    fn read_typed(storage: &LifecycleRecordSnapshots) -> SaveLoadResult<Decoded> {
        decode(storage.combat_projectile.as_ref(), true)
    }

    #[test]
    fn empty_arena_keeps_its_cursor_and_neighboring_object_layer_record() {
        let arena = LiveProjectileArenaSnapshot {
            next_projectile_id: crate::game_logic::ObjectId(100123),
            projectiles: Vec::new(),
        };
        let world = GameLogic::new();
        let mut storage = storage(capture_arena(arena, Vec::new()));
        storage.object_layers = Some(super::super::object_layer_persist::capture_record(&world).unwrap());
        let bytes = bincode_legacy::serialize(&storage).unwrap();
        let loaded: LifecycleRecordSnapshots = bincode_legacy::deserialize(&bytes).unwrap();
        assert_eq!(loaded.object_layers, storage.object_layers);
        let restored = read_typed(&loaded).unwrap();
        let mut world = GameLogic::new();
        world.combat_system.restore_live_projectile_arena(restored.arena);
        assert_eq!(world.combat_system.live_projectile_arena_snapshot().next_projectile_id.0, 100123);
    }

    #[test]
    fn absent_projectile_record_is_checked_against_world_requirements() {
        assert!(decode(None, true).is_err());
        assert!(decode(None, false).unwrap().projectile_objects.is_empty());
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
        let current = storage(capture_arena(record.clone(), Vec::new()));
        let bytes = bincode_legacy::serialize(&current).unwrap();
        let recovered: LifecycleRecordSnapshots = bincode_legacy::deserialize(&bytes).unwrap();
        assert_eq!(recovered, current);
        let decoded = read_typed(&recovered).unwrap();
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
        assert_eq!(restored[0].target_id, Some(crate::game_logic::ObjectId(2)));
        assert_eq!(restored[0].target_position, record.projectiles[0].target_position);
        assert_eq!(restored[0].launcher_bonus_mask, 1 << 5);
        assert_eq!(restored[0].projectile_bonus_mask, 1 << 8);
        assert!(restored[0].projectile_upgrades_initialized);
        assert_eq!(restored[0].computed_bonus_mask, Some((1 << 5) | (1 << 8)));
        assert!(restored[0].missile_motion.is_none());
    }

    #[test]
    fn typed_projectile_rows_validate_motion_binding_geometry_and_actor_identity() {
        let arena = one_bound_flight();
        let id = arena.projectiles[0].id;
        let unknown = crate::game_logic::ObjectId(9);
        let row = capture_arena(arena, Vec::new());
        for motion_rows in [
            vec![(id, None), (id, None)],
            vec![],
            vec![(unknown, None)],
            vec![(id, None), (unknown, None)],
        ] {
            let mut invalid = row.clone();
            invalid.motions = motion_rows;
            assert!(read_typed(&storage(invalid)).is_err());
        }
        for actor_templates in [
            vec![(id, String::new())],
            vec![(id, "SameMissile".into())],
            vec![(id, "SameMissile".into()), (id, "SameMissile".into())],
        ] {
            let mut invalid = row.clone();
            invalid.actor_templates = actor_templates;
            assert!(read_typed(&storage(invalid)).is_err());
        }
        let binding = row.bindings[0].1.clone();
        for bindings in [
            vec![(id, binding.clone()), (id, binding.clone())],
            vec![(unknown, binding.clone())],
            vec![(id, ProjectileStreamBinding { slot: 3, name: "Invalid".into() })],
        ] {
            let mut invalid = row.clone();
            invalid.bindings = bindings;
            assert!(read_typed(&storage(invalid)).is_err());
        }
        let mut invalid = row.clone();
        invalid.geometries[0].1.major_radius_bits = f32::NAN.to_bits();
        assert!(read_typed(&storage(invalid)).is_err());
    }

    #[test]
    fn typed_spawn_roster_round_trips_through_lifecycle_field() {
        let mut tail = super::super::lifecycle_tail::LifecycleTail::default();
        tail.spawn_behavior_rosters =
            Some(vec![super::super::lifecycle_tail::SpawnBehaviorRoster {
                producer_id: 7,
                replacement_times: vec![12, 48],
                legacy_without_deadlines: false,
                door_state: Some(vec![Some(9), None]),
                runtime: Some(crate::save_load::snapshot::lifecycle_tail::SpawnBehaviorXferRuntime {
                    initial_times_inited: true,
                    spawn_template_name: String::new(),
                    oneshot_countdown: 2,
                    frames_to_wait: 7,
                    first_batch_count: 0,
                    active: true,
                    aggregate_health: false,
                    spawn_count: -1,
                    self_tasking_spawn_count: 0,
                }),
                children: vec![super::super::lifecycle_tail::SpawnBehaviorRosterChild {
                    child_id: u32::from_le_bytes(*b"WSFL"),
                    tombstone: true,
                    slot: Some(2),
                }],
            }]);
        let framed = bincode_legacy::serialize(&tail).unwrap();
        let decoded: super::super::lifecycle_tail::LifecycleTail =
            bincode_legacy::deserialize(&framed).unwrap();
        assert_eq!(decoded.spawn_behavior_rosters, tail.spawn_behavior_rosters);
        assert!(decoded.envelopes.is_empty());
        assert!(decoded.contain_links.is_empty());
        assert!(decoded.producer_links.is_empty());
        assert!(decoded.railroad_cars.is_empty());
    }
}
