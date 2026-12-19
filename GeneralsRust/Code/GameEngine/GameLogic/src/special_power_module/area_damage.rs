//! Area Damage System for Special Powers
//!
//! Handles damage application for area-of-effect special powers like nukes,
//! airstrikes, and explosions. Matches C++ damage system behavior.

use crate::common::*;
use crate::damage::{DamageInfo, DamageType, DeathType};

/// Damage falloff type
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DamageFalloff {
    /// No falloff - constant damage throughout radius
    None,
    /// Linear falloff from max damage to zero
    Linear,
    /// Inverse square falloff (realistic physics)
    InverseSquare,
    /// Custom falloff with inner and outer radius
    TwoStage { inner_radius: Real },
}

/// Area damage configuration
#[derive(Debug, Clone)]
pub struct AreaDamageConfig {
    /// Maximum damage at epicenter
    pub max_damage: Real,
    /// Damage radius
    pub radius: Real,
    /// Minimum damage at edge (for non-zero falloff)
    pub min_damage: Real,
    /// Falloff type
    pub falloff: DamageFalloff,
    /// Damage type flags
    pub damage_type: DamageTypeFlags,
    /// Whether to damage friendlies
    pub affects_friendlies: bool,
    /// Whether to damage buildings
    pub affects_buildings: bool,
    /// Whether to damage terrain
    pub affects_terrain: bool,
}

impl AreaDamageConfig {
    /// Calculate damage at given distance from epicenter
    pub fn calculate_damage_at_distance(&self, distance: Real) -> Real {
        if distance >= self.radius {
            return 0.0;
        }

        match self.falloff {
            DamageFalloff::None => self.max_damage,
            DamageFalloff::Linear => {
                let falloff_ratio = 1.0 - (distance / self.radius);
                let damage_range = self.max_damage - self.min_damage;
                self.min_damage + (damage_range * falloff_ratio)
            }
            DamageFalloff::InverseSquare => {
                if distance <= 1.0 {
                    return self.max_damage;
                }
                let falloff = 1.0 / (distance * distance);
                (self.max_damage * falloff).max(self.min_damage)
            }
            DamageFalloff::TwoStage { inner_radius } => {
                if distance <= inner_radius {
                    self.max_damage
                } else {
                    let outer_range = self.radius - inner_radius;
                    let outer_distance = distance - inner_radius;
                    let falloff_ratio = 1.0 - (outer_distance / outer_range);
                    let damage_range = self.max_damage - self.min_damage;
                    self.min_damage + (damage_range * falloff_ratio)
                }
            }
        }
    }
}

/// Damage application result
#[derive(Debug, Clone)]
pub struct DamageResult {
    /// Objects damaged
    pub objects_damaged: Vec<ObjectID>,
    /// Total damage dealt
    pub total_damage: Real,
    /// Units killed
    pub units_killed: UnsignedInt,
    /// Buildings destroyed
    pub buildings_destroyed: UnsignedInt,
}

impl DamageResult {
    pub fn new() -> Self {
        Self {
            objects_damaged: Vec::new(),
            total_damage: 0.0,
            units_killed: 0,
            buildings_destroyed: 0,
        }
    }

    pub fn add_damage(&mut self, object_id: ObjectID, damage: Real) {
        self.objects_damaged.push(object_id);
        self.total_damage += damage;
    }
}

impl Default for DamageResult {
    fn default() -> Self {
        Self::new()
    }
}

/// Area damage applicator
pub struct AreaDamageApplicator;

impl AreaDamageApplicator {
    fn primary_damage_type(flags: DamageTypeFlags) -> DamageType {
        if flags.is_empty() {
            return DamageType::Explosion;
        }
        let bit_index = flags.bits().trailing_zeros();
        DamageType::from_u32(bit_index)
    }

    /// Apply area damage at location
    /// Returns damage result with statistics
    pub fn apply_damage_at_location(
        config: &AreaDamageConfig,
        center: &Coord3D,
        attacker_id: ObjectID,
    ) -> Result<DamageResult, String> {
        let mut result = DamageResult::new();

        log::info!(
            "Applying area damage at {:?}: max_damage={}, radius={}",
            center,
            config.max_damage,
            config.radius
        );

        let (source_template, source_player_mask, source_off_map) = if attacker_id != INVALID_ID {
            let mut template = None;
            let mut mask = PlayerMaskType::none();
            let mut off_map = None;
            if let Some(attacker_arc) = crate::helpers::TheGameLogic::find_object_by_id(attacker_id)
            {
                if let Ok(attacker_guard) = attacker_arc.read() {
                    template = Some(attacker_guard.get_template().clone());
                    off_map = Some(attacker_guard.is_off_map());
                    if let Some(player_id) = attacker_guard.get_controlling_player_id() {
                        if (0..16).contains(&player_id) {
                            mask = PlayerMaskType::from_bits_truncate(1u32 << player_id);
                        }
                    }
                }
            }
            (template, mask, off_map)
        } else {
            (None, PlayerMaskType::none(), None)
        };

        let object_ids = crate::helpers::ThePartitionManager::get()
            .map(|mgr| mgr.get_objects_in_range(center, config.radius))
            .unwrap_or_default();

        let radius_sqr = config.radius * config.radius;
        let damage_type = Self::primary_damage_type(config.damage_type);

        for obj_id in object_ids {
            let Some(obj_arc) = crate::helpers::TheGameLogic::find_object_by_id(obj_id) else {
                continue;
            };

            let (should_damage, distance_2d, was_destroyed, was_structure) = {
                let Ok(obj_guard) = obj_arc.read() else {
                    continue;
                };

                if obj_guard.is_destroyed() {
                    continue;
                }
                if let Some(off_map) = source_off_map {
                    if obj_guard.is_off_map() != off_map {
                        continue;
                    }
                }

                let obj_pos = obj_guard.get_position();
                let dx = obj_pos.x - center.x;
                let dy = obj_pos.y - center.y;
                let dist_sqr = dx * dx + dy * dy;
                if dist_sqr > radius_sqr {
                    continue;
                }

                let dist = dist_sqr.sqrt();
                let should = Self::should_damage_object(&obj_guard, config, attacker_id);
                (
                    should,
                    dist,
                    obj_guard.is_destroyed(),
                    obj_guard.is_structure(),
                )
            };

            if !should_damage {
                continue;
            }

            let damage = config.calculate_damage_at_distance(distance_2d);
            if damage <= 0.0 {
                continue;
            }

            let mut damage_info =
                DamageInfo::with_simple(damage, attacker_id, damage_type, DeathType::Normal);
            damage_info.input.source_template = source_template.clone();
            damage_info.input.source_player_mask = source_player_mask;
            damage_info.sync_from_input();

            if let Ok(mut obj_write) = obj_arc.write() {
                let _ = obj_write.attempt_damage(&mut damage_info);
            }

            result.add_damage(obj_id, damage);

            let is_destroyed = obj_arc
                .read()
                .ok()
                .map(|g| g.is_destroyed())
                .unwrap_or(false);
            if !was_destroyed && is_destroyed {
                if was_structure {
                    result.buildings_destroyed += 1;
                } else {
                    result.units_killed += 1;
                }
            }
        }

        log::debug!(
            "Area damage complete: {} objects damaged, {} total damage",
            result.objects_damaged.len(),
            result.total_damage
        );

        Ok(result)
    }

    /// Check if object should be damaged based on config and relationship
    fn should_damage_object(
        object: &Object,
        config: &AreaDamageConfig,
        attacker_id: ObjectID,
    ) -> bool {
        if !config.affects_buildings {
            if object.is_structure() {
                return false;
            }
        }

        if config.damage_type.contains(DamageTypeFlags::POISON)
            && !object.is_kind_of(KindOf::Infantry)
        {
            return false;
        }

        if !config.affects_friendlies {
            if let Some(attacker_arc) = crate::helpers::TheGameLogic::find_object_by_id(attacker_id)
            {
                if let Ok(attacker_guard) = attacker_arc.read() {
                    if matches!(attacker_guard.relationship_to(object), Relationship::Allies) {
                        return false;
                    }
                }
            }
        }

        true
    }
}

#[derive(Debug, Clone)]
pub(crate) struct DamageOverTimeField {
    id: ObjectID,
    config: AreaDamageConfig,
    center: Coord3D,
    end_frame: UnsignedInt,
    next_tick_frame: UnsignedInt,
    tick_frames: UnsignedInt,
    attacker_id: ObjectID,
}

fn dot_services() -> std::sync::Arc<crate::system::engine_stores::WorldServices> {
    crate::system::engine_stores::active_services()
}

pub fn update_damage_over_time(current_frame: UnsignedInt) {
    let services = dot_services();
    let mut fields = services
        .damage_over_time_fields()
        .lock()
        .expect("DOT field lock poisoned");
    fields.retain_mut(|field| {
        if current_frame >= field.end_frame {
            return false;
        }
        if current_frame < field.next_tick_frame {
            return true;
        }

        let _ = AreaDamageApplicator::apply_damage_at_location(
            &field.config,
            &field.center,
            field.attacker_id,
        );

        field.next_tick_frame = current_frame + field.tick_frames;
        true
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_damage_falloff_none() {
        let config = AreaDamageConfig {
            max_damage: 1000.0,
            radius: 100.0,
            min_damage: 0.0,
            falloff: DamageFalloff::None,
            damage_type: DamageTypeFlags::EXPLOSION,
            affects_friendlies: false,
            affects_buildings: true,
            affects_terrain: false,
        };

        assert_eq!(config.calculate_damage_at_distance(0.0), 1000.0);
        assert_eq!(config.calculate_damage_at_distance(50.0), 1000.0);
        assert_eq!(config.calculate_damage_at_distance(99.0), 1000.0);
        assert_eq!(config.calculate_damage_at_distance(100.0), 0.0);
    }

    #[test]
    fn test_damage_falloff_linear() {
        let config = AreaDamageConfig {
            max_damage: 1000.0,
            radius: 100.0,
            min_damage: 0.0,
            falloff: DamageFalloff::Linear,
            damage_type: DamageTypeFlags::EXPLOSION,
            affects_friendlies: false,
            affects_buildings: true,
            affects_terrain: false,
        };

        assert_eq!(config.calculate_damage_at_distance(0.0), 1000.0);
        assert!((config.calculate_damage_at_distance(50.0) - 500.0).abs() < 0.1);
        assert_eq!(config.calculate_damage_at_distance(100.0), 0.0);
        assert_eq!(config.calculate_damage_at_distance(150.0), 0.0);
    }

    #[test]
    fn test_damage_falloff_two_stage() {
        let config = AreaDamageConfig {
            max_damage: 1000.0,
            radius: 100.0,
            min_damage: 0.0,
            falloff: DamageFalloff::TwoStage { inner_radius: 50.0 },
            damage_type: DamageTypeFlags::EXPLOSION,
            affects_friendlies: false,
            affects_buildings: true,
            affects_terrain: false,
        };

        // Full damage within inner radius
        assert_eq!(config.calculate_damage_at_distance(0.0), 1000.0);
        assert_eq!(config.calculate_damage_at_distance(25.0), 1000.0);
        assert_eq!(config.calculate_damage_at_distance(50.0), 1000.0);

        // Falloff in outer ring
        assert!((config.calculate_damage_at_distance(75.0) - 500.0).abs() < 0.1);
        assert_eq!(config.calculate_damage_at_distance(100.0), 0.0);
    }

    #[test]
    fn test_damage_result() {
        let mut result = DamageResult::new();

        assert_eq!(result.total_damage, 0.0);
        assert_eq!(result.objects_damaged.len(), 0);

        result.add_damage(1, 500.0);
        result.add_damage(2, 300.0);

        assert_eq!(result.total_damage, 800.0);
        assert_eq!(result.objects_damaged.len(), 2);
    }
}
