//! C++ `Weapon::isWithinAttackRange` (Weapon.cpp:2135-2207).

use crate::common::{Coord3D, GeometryInfo, KindOf};
use crate::helpers::ThePartitionManager;
use crate::object::registry::OBJECT_REGISTRY;
use crate::terrain::BridgeAttackInfo;
use generals_sim::weapon::{
    boundary_distance_2d, bridge_abutment_distance_2d, within_attack_range_exact,
};

use super::helpers::{ObjectId, dual_world_registry_unavailable};
use super::masks_enums::{WeaponBonus, WeaponBonusConditionFlags};
use super::weapon_instance::Weapon;

impl Weapon {
    pub fn is_within_attack_range(
        &self,
        source_obj: ObjectId,
        target_obj: Option<ObjectId>,
        target_pos: Option<&Coord3D>,
    ) -> bool {
        let Some((source_pos, source_geom)) = Self::range_source(source_obj) else {
            return false;
        };
        let source_radius = source_geom.get_bounding_circle_radius();
        let bonus = self.compute_bonus(source_obj, WeaponBonusConditionFlags::new());
        self.is_within_attack_range_from_source(
            &source_pos,
            source_radius,
            &source_geom,
            &bonus,
            target_obj,
            target_pos,
        )
    }

    pub fn is_within_attack_range_from_source(
        &self,
        source_pos: &Coord3D,
        source_radius: f32,
        source_geom: &GeometryInfo,
        bonus: &WeaponBonus,
        target_obj: Option<ObjectId>,
        target_pos: Option<&Coord3D>,
    ) -> bool {
        let max_range = self.template.get_attack_range(bonus);
        let min_range = self.template.get_minimum_attack_range();
        let source = (source_pos.x, source_pos.y);
        let in_range = |distance| within_attack_range_exact(distance, min_range, max_range, false);

        if let Some(pos) = target_pos {
            return in_range(boundary_distance_2d(
                source,
                source_radius,
                (pos.x, pos.y),
                0.0,
            ));
        }

        let Some(target_id) = target_obj else {
            return false;
        };

        let Some((target_pos, target_radius, is_bridge, is_structure)) =
            Self::range_target(target_id)
        else {
            return false;
        };

        let distance = if is_bridge {
            let mut info = BridgeAttackInfo::new();
            if let Ok(terrain) = crate::terrain::get_terrain_logic().try_read() {
                terrain.get_bridge_attack_points(target_id, &mut info);
            }
            bridge_abutment_distance_2d(
                source,
                source_radius,
                (info.attack_point1.x, info.attack_point1.y),
                (info.attack_point2.x, info.attack_point2.y),
                max_range,
            )
        } else {
            boundary_distance_2d(
                source,
                source_radius,
                (target_pos.x, target_pos.y),
                target_radius,
            )
        };

        if !in_range(distance) {
            return false;
        }

        if self.is_contact_weapon() && is_structure {
            return ThePartitionManager::get().is_some_and(|partition| {
                partition
                    .iterate_potential_collisions_with_borrowed_positions(
                        source_pos,
                        source_geom,
                        0.0,
                        &[],
                    )
                    .contains(&target_id)
            });
        }

        true
    }

    fn range_source(id: ObjectId) -> Option<(Coord3D, GeometryInfo)> {
        if dual_world_registry_unavailable() {
            return None;
        }
        OBJECT_REGISTRY.with_object(id, |source| {
            (*source.get_position(), *source.get_geometry_info())
        })
    }

    fn range_target(id: ObjectId) -> Option<(Coord3D, f32, bool, bool)> {
        OBJECT_REGISTRY.with_object(id, |target| {
            (
                *target.get_position(),
                target.get_geometry_info().get_bounding_circle_radius(),
                target.is_kind_of(KindOf::Bridge),
                target.is_kind_of(KindOf::Structure),
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::weapon::{WeaponSlotType, WeaponTemplate};
    use std::sync::Arc;

    #[test]
    fn position_range_uses_current_source_radius_and_inclusive_ground_bounds() {
        let mut template = WeaponTemplate::new("Mortar".into());
        template.minimum_attack_range = 10.0;
        template.attack_range = 100.0;
        let weapon = Weapon::new(Arc::new(template), WeaponSlotType::Primary);
        let in_range = |radius, x| {
            weapon.is_within_attack_range_from_source(
                &Coord3D::ZERO,
                radius,
                &GeometryInfo::default(),
                &WeaponBonus::new(),
                None,
                Some(&Coord3D::new(x, 0.0, 50.0)),
            )
        };
        // A 2.5 radius exactly offsets the quarter-cell range adjustment.
        assert!(!in_range(2.5, 9.99));
        assert!(in_range(2.5, 10.0));
        assert!(in_range(2.5, 100.0));
        assert!(!in_range(2.5, 100.01));
        assert!(!in_range(0.0, 100.0));
    }
}
