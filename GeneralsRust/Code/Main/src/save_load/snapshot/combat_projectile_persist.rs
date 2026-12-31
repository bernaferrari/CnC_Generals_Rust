//! Save and validate the receiving World's simulation-owned projectile arena.
use crate::game_logic::combat::{LiveProjectileArenaSnapshot, ValidatedLiveProjectileArena};
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use gamelogic::weapon::WeaponContinuation;
use generals_sim::combat::combat_effect_snapshot::CombatEffectSnapshot;
use generals_sim::combat::historic_damage::HistoricDamageHistory;
use generals_sim::combat::projectile_snapshot::LiveProjectileArenaRecordSnapshot;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CombatContinuationSnapshot {
    pub flights: LiveProjectileArenaRecordSnapshot,
    pub effects: Option<CombatEffectSnapshot>,
    /// Separate from Main's arena. Older named archives had no live Core queue.
    #[serde(default)]
    pub legacy: Option<WeaponContinuation>,
}

pub(super) struct Decoded {
    pub arena: ValidatedLiveProjectileArena,
    pub history: HistoricDamageHistory,
    pub queued_statuses: Option<Vec<Option<u32>>>,
}

pub(super) fn empty_record() -> CombatContinuationSnapshot {
    CombatContinuationSnapshot {
        flights: LiveProjectileArenaSnapshot::default().into(),
        effects: None,
        legacy: None,
    }
}

pub(super) fn capture_record(
    world: &GameLogic,
    pending: &generals_sim::combat::PendingCombatSnapshot,
) -> SaveLoadResult<CombatContinuationSnapshot> {
    let arena = world.checked_projectile_snapshot().map_err(corrupted)?;
    let effects = world
        .weapons
        .combat_system
        .projectile_effect_snapshot(pending);
    let record = CombatContinuationSnapshot {
        flights: arena.into(),
        effects: (!effects.is_empty()).then_some(effects),
        legacy: WeaponContinuation::capture(&world.services.world_services).map_err(corrupted)?,
    };
    record.decode(None)?;
    Ok(record)
}

impl CombatContinuationSnapshot {
    pub(super) fn decode(
        &self,
        objects: Option<&BTreeMap<ObjectId, super::ObjectSnapshot>>,
    ) -> SaveLoadResult<Decoded> {
        if let Some(legacy) = &self.legacy {
            legacy.validate().map_err(corrupted)?;
        }
        self.flights.validate_world().map_err(corrupted)?;
        let arena = LiveProjectileArenaSnapshot::from(self.flights.clone());
        if let Some(objects) = objects {
            for shot in arena
                .projectiles
                .iter()
                .filter(|shot| shot.owns_receiving_actor())
            {
                let object = objects.get(&shot.id).ok_or_else(|| {
                    corrupted("projectile flight references missing world Object")
                })?;
                if shot.projectile_object_name.is_empty()
                    || object.id != shot.id
                    || !object
                        .template_name
                        .eq_ignore_ascii_case(&shot.projectile_object_name)
                {
                    return Err(corrupted(
                        "projectile flight references mismatched world Object identity",
                    ));
                }
            }
        }
        let arena = arena
            .validate()
            .map_err(|error| corrupted(error.to_string()))?;
        let (history, queued_statuses) = if let Some(effects) = &self.effects {
            (
                effects.restore_history().map_err(corrupted)?,
                Some(effects.queued_statuses().to_vec()),
            )
        } else {
            (Default::default(), None)
        };
        Ok(Decoded {
            arena,
            history,
            queued_statuses,
        })
    }
}

fn corrupted(message: impl Into<String>) -> SaveLoadError {
    SaveLoadError::Corrupted(message.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::game_logic::combat::ProjectileStreamBinding;
    use generals_sim::combat::missile_motion::{MissileMotion, MissileMotionSnapshot};
    use generals_sim::combat::projectile_flight::{DumbProjectileFlight, ProjectileFlight};
    use generals_sim::object::ObjectStatusTypes;

    fn storage(arena: LiveProjectileArenaSnapshot) -> CombatContinuationSnapshot {
        CombatContinuationSnapshot {
            flights: arena.into(),
            effects: None,
            legacy: None,
        }
    }

    #[test]
    fn legacy_weapon_queue_survives_world_transfer_without_driving_main() {
        use crate::save_load::snapshot::{SnapshotBuilder, WorldSnapshot};
        use gamelogic::weapon::{WeaponBonus, WeaponStore, WeaponTemplate};
        use generals_game_domain::primitives::Coord3D;
        let world = |schedule| {
            let logic = GameLogic::new();
            logic.with_own_services(|| {
                gamelogic::initialize_weapon_store().unwrap();
                gamelogic::with_weapon_store_mut(|store| {
                    let rule = store.add_weapon_template(WeaponTemplate::new("SavedShell".into()));
                    if schedule {
                        store.schedule_ground_impact(rule, Coord3D::ZERO, 27, WeaponBonus::new());
                    }
                })
                .unwrap();
            });
            logic
        };
        let count = |logic: &GameLogic| {
            logic.with_own_services(|| {
                gamelogic::with_weapon_store(WeaponStore::get_delayed_damage_count).unwrap()
            })
        };
        let source = world(true);
        let mut receiver = world(false);
        let builder = SnapshotBuilder::new();
        let saved = builder.create_world_snapshot(&source).unwrap();
        let encoded = saved.to_bytes().unwrap();
        let saved = WorldSnapshot::from_bytes(&encoded).unwrap();
        let archive = generals_save::encode(&saved).unwrap();
        let decoded: WorldSnapshot = generals_save::decode(&archive).unwrap();
        builder
            .restore_from_snapshot(&decoded, &mut receiver)
            .unwrap();
        let services = &receiver.services.world_services;
        WeaponStore::resolve_due(services, 26).unwrap();
        assert_eq!(count(&receiver), 1);
        WeaponStore::resolve_due(services, 27).unwrap();
        assert_eq!(count(&receiver), 0);
        assert_eq!(count(&source), 1);
        assert_eq!(receiver.weapons.combat_system.projectile_count(), 0);
    }

    #[test]
    fn empty_arena_keeps_its_cursor() {
        let arena = LiveProjectileArenaSnapshot {
            next_projectile_id: crate::game_logic::ObjectId(100123),
            projectiles: Vec::new(),
        };
        let storage = storage(arena);
        let bytes = generals_save::codec::encode(&storage).unwrap();
        let loaded: CombatContinuationSnapshot =
            generals_save::codec::decode_exact(&bytes).unwrap();
        let restored = loaded.decode(None).unwrap();
        let mut world = GameLogic::new();
        world
            .weapons
            .combat_system
            .restore_live_projectile_arena(restored.arena);
        assert_eq!(
            world
                .weapons
                .combat_system
                .live_projectile_arena_snapshot()
                .next_projectile_id
                .0,
            100123
        );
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
        projectile.damage_status_type = Some(ObjectStatusTypes::Wet);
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
        let mut record = record;
        let motion = MissileMotionSnapshot {
            gravity_bits: 0.1f32.to_bits(),
            no_turn_distance_bits: 11.0f32.to_bits(),
            previous_position_bits: [0, 0, (-0.0f32).to_bits()],
            dive_distance_bits: 40.0f32.to_bits(),
            attack_turn_enabled: true,
            physics_initialized: true,
            last_controls: Some((false, true, false, false)),
            idle_position_bits: None,
        };
        record.projectiles[0].missile_motion = Some(MissileMotion::from(motion));
        let current = storage(record.clone());
        let bytes = generals_save::codec::encode(&current).unwrap();
        let recovered: CombatContinuationSnapshot =
            generals_save::codec::decode_exact(&bytes).unwrap();
        assert_eq!(recovered, current);
        let decoded = recovered.decode(None).unwrap();
        let mut world = GameLogic::new();
        world
            .weapons
            .combat_system
            .restore_live_projectile_arena(decoded.arena);
        assert_eq!(
            world.weapons.combat_system.projectiles_snapshot()[0].stream_binding,
            record.projectiles[0].stream_binding
        );
        assert_eq!(
            world.weapons.combat_system.projectiles_snapshot()[0].source_projectile_team_id,
            Some(42)
        );
        assert_eq!(
            world.weapons.combat_system.projectiles_snapshot()[0].collision_geometry,
            record.projectiles[0].collision_geometry
        );
        let restored = world.weapons.combat_system.projectiles_snapshot();
        assert_eq!(restored[0].target_id, Some(crate::game_logic::ObjectId(2)));
        assert_eq!(
            restored[0].target_position,
            record.projectiles[0].target_position
        );
        assert_eq!(restored[0].launcher_bonus_mask, 1 << 5);
        assert_eq!(restored[0].projectile_bonus_mask, 1 << 8);
        assert!(restored[0].projectile_upgrades_initialized);
        assert_eq!(restored[0].computed_bonus_mask, Some((1 << 5) | (1 << 8)));
        assert_eq!(
            restored[0]
                .missile_motion
                .as_ref()
                .map(MissileMotionSnapshot::from),
            Some(motion)
        );
        let mut corrupt = recovered;
        corrupt.flights.projectiles[0]
            .missile_motion
            .as_mut()
            .unwrap()
            .gravity_bits = f32::NAN.to_bits();
        assert!(corrupt.decode(None).is_err());
        assert_eq!(restored[0].damage_status_type, Some(ObjectStatusTypes::Wet));
    }

    #[test]
    fn malformed_projectile_records_reject_duplicate_ids_and_invalid_state() {
        let row = storage(one_bound_flight());
        let mut invalid = row.clone();
        invalid
            .flights
            .projectiles
            .push(row.flights.projectiles[0].clone());
        assert!(invalid.decode(None).is_err());

        let mut invalid = row.clone();
        invalid.flights.projectiles[0]
            .stream_binding
            .as_mut()
            .unwrap()
            .slot = 3;
        assert!(invalid.decode(None).is_err());

        let mut invalid = row.clone();
        invalid.flights.projectiles[0]
            .collision_geometry
            .as_mut()
            .unwrap()
            .major_radius_bits = f32::NAN.to_bits();
        assert!(invalid.decode(None).is_err());

        let mut invalid = row;
        invalid.flights.projectiles[0].damage_status = Some(u32::MAX);
        assert!(invalid.decode(None).is_err());
    }

    #[test]
    fn shell_keeps_the_exact_flight_cursor_and_bonuses_after_reload() {
        let mut arena = one_bound_flight();
        let shot = &mut arena.projectiles[0];
        shot.flight = Some(ProjectileFlight::Dumb(DumbProjectileFlight::default()));
        shot.flight_runtime.path_start = glam::Vec3::X;
        shot.flight_runtime.path_end = glam::Vec3::Y;
        shot.flight_runtime.path = vec![glam::Vec3::X, glam::Vec3::Y];
        shot.flight_runtime.step = 1;
        shot.flight_runtime.path_segments = 2;
        let saved = storage(arena);
        let bytes = generals_save::encode(&saved).unwrap();
        let loaded: CombatContinuationSnapshot = generals_save::decode(&bytes).unwrap();
        let mut damaged = loaded.clone();
        let path = &mut damaged.flights.projectiles[0].flight_runtime;
        path.path_bits.clear();
        path.step = 0;
        assert!(damaged.decode(None).is_err());
        let mut damaged = loaded.clone();
        damaged.flights.projectiles[0].flight_runtime.path_bits[1][1] = f32::MAX.to_bits();
        assert!(damaged.decode(None).is_err());
        let mut world = GameLogic::new();
        world
            .weapons
            .combat_system
            .restore_live_projectile_arena(loaded.decode(None).unwrap().arena);
        let shots = world.weapons.combat_system.projectiles_snapshot();
        let shot = &shots[0];
        assert_eq!(shot.flight_runtime.path_start, glam::Vec3::X);
        assert_eq!(shot.flight_runtime.path_end, glam::Vec3::Y);
        assert_eq!(shot.flight_runtime.path_segments, 2);
        assert_eq!(shot.flight_runtime.path, [glam::Vec3::X, glam::Vec3::Y]);
        assert_eq!(shot.flight_runtime.step, 1);
        assert_eq!(shot.launcher_bonus_mask, 1 << 5);
        assert_eq!(shot.projectile_bonus_mask, 1 << 8);
        assert_eq!(shot.computed_bonus_mask, Some((1 << 5) | (1 << 8)));
    }
}
