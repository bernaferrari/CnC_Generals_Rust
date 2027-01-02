//! Pitch and terrain sight checks. Ground range is evaluated together with
//! the other borrowed weapon eligibility facts in weapon_set_able.
use super::weapon_instance::Weapon;

impl Weapon {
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
