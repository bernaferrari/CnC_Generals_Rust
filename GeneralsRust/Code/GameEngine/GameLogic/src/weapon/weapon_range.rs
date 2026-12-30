//! Pitch and terrain sight checks. Ground range is evaluated together with
//! the other borrowed weapon eligibility facts in weapon_set_able.
use super::helpers::ObjectId;
use super::weapon_instance::Weapon;
use crate::common::{Coord3D, GeometryInfo};
use crate::object::Object;
use crate::object::collide::partition_manager::PartitionManager;
use crate::object::registry::OBJECT_REGISTRY;
use generals_sim::weapon::{
    WeaponPitchPoint, WeaponTargetPitchFacts, target_pitch_is_limited, within_target_pitch,
};

impl Weapon {
    pub(super) fn pitch_limited(&self) -> bool {
        target_pitch_is_limited(
            self.template.min_target_pitch,
            self.template.max_target_pitch,
        )
    }

    pub fn is_within_target_pitch(&self, source: ObjectId, target: ObjectId) -> bool {
        if self.is_contact_weapon() || !self.pitch_limited() {
            return true;
        }
        let Some((source_pos, source_geometry)) = Self::range_source(source) else {
            return false;
        };
        let Some((target_pos, target_geometry)) = Self::range_source(target) else {
            return false;
        };
        self.pitch_allows(&source_pos, &source_geometry, &target_pos, &target_geometry)
    }

    pub(crate) fn is_within_target_pitch_for_objects(
        &self,
        source: &Object,
        target: &Object,
    ) -> bool {
        self.pitch_allows(
            source.get_position(),
            source.get_geometry_info(),
            target.get_position(),
            target.get_geometry_info(),
        )
    }

    fn pitch_allows(
        &self,
        source: &Coord3D,
        source_geometry: &GeometryInfo,
        target: &Coord3D,
        target_geometry: &GeometryInfo,
    ) -> bool {
        within_target_pitch(WeaponTargetPitchFacts {
            source_position: WeaponPitchPoint::new(source.x, source.y, source.z),
            source_center_height: source_geometry.get_z_delta_to_center_position(),
            target_position: WeaponPitchPoint::new(target.x, target.y, target.z),
            target_height_above: target_geometry.get_max_height_above_position(),
            target_height_below: target_geometry.get_max_height_below_position(),
            minimum_pitch: self.template.min_target_pitch,
            maximum_pitch: self.template.max_target_pitch,
            contact_weapon: self.is_contact_weapon(),
        })
    }

    /// Weapon.cpp:3034–3106 tests from the top of the source at the
    /// proposed destination to the target's center, independent of muzzle pose.
    pub fn is_clear_goal_firing_line_of_sight_terrain(
        &self,
        source: ObjectId,
        goal: &Coord3D,
        target: ObjectId,
    ) -> bool {
        let Some((_, source_geometry)) = Self::range_source(source) else {
            return false;
        };
        let Some((mut center, target_geometry)) = Self::range_source(target) else {
            return false;
        };
        let mut origin = *goal;
        origin.z += source_geometry.get_max_height_above_position();
        center.z += target_geometry.get_z_delta_to_center_position();
        PartitionManager::is_clear_line_of_sight_terrain(None, &origin, None, &center)
    }

    fn range_source(id: ObjectId) -> Option<(Coord3D, GeometryInfo)> {
        let object = OBJECT_REGISTRY.get_object(id)?;
        let source = object.try_read().ok()?;
        Some((*source.get_position(), *source.get_geometry_info()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::weapon::{WeaponSlotType, WeaponTemplate};
    use std::sync::Arc;

    #[test]
    fn pitch_uses_vertical_z_and_accepts_ground_targets() {
        let mut template = WeaponTemplate::new("Cannon".into());
        template.attack_range = 100.0;
        template.min_target_pitch = -0.05;
        template.max_target_pitch = 0.05;
        let weapon = Weapon::new(Arc::new(template), WeaponSlotType::Primary);
        let geometry = GeometryInfo::default();
        let allows = |target| weapon.pitch_allows(&Coord3D::ZERO, &geometry, &target, &geometry);
        assert!(allows(Coord3D::new(40.0, 80.0, 0.0)));
        assert!(!allows(Coord3D::new(40.0, 0.0, 80.0)));
    }
}
