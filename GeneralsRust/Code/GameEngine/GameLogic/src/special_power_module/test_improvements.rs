//! Comprehensive tests for Special Power System improvements

#[cfg(test)]
mod tests {
    use super::super::*;
    use crate::common::*;

    #[test]
    fn test_area_damage_falloff() {
        use area_damage::{AreaDamageConfig, DamageFalloff};

        // Test linear falloff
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

        // Test two-stage falloff
        let config2 = AreaDamageConfig {
            max_damage: 2000.0,
            radius: 200.0,
            min_damage: 0.0,
            falloff: DamageFalloff::TwoStage {
                inner_radius: 100.0,
            },
            damage_type: DamageTypeFlags::EXPLOSION,
            affects_friendlies: true,
            affects_buildings: true,
            affects_terrain: true,
        };

        assert_eq!(config2.calculate_damage_at_distance(50.0), 2000.0);
        assert_eq!(config2.calculate_damage_at_distance(100.0), 2000.0);
        assert!((config2.calculate_damage_at_distance(150.0) - 1000.0).abs() < 0.1);
    }

    #[test]
    fn test_special_power_cooldown_integration() {
        let data = SpecialPowerModuleData::new("TestPower".into(), SpecialPowerKind::OCL);
        let mut power = SpecialPowerModule::new(data);

        // Test initial state
        assert!(power.is_ready());
        assert!(!power.is_on_cooldown());
        assert_eq!(power.get_cooldown_progress(), 1.0);

        // Activate power
        let targeting = TargetingInfo::new(Coord3D::new(100.0, 0.0, 100.0), 0.0, 50.0);
        let result = power.try_activate(1, Some(&targeting), 0);
        assert!(result.is_success());

        // Should be on cooldown now
        assert!(!power.is_ready());
        assert!(power.is_on_cooldown());

        // Update cooldown
        power.update(15.0);
        assert!(power.is_on_cooldown());

        power.update(15.0);
        assert!(power.is_ready());
    }

    #[test]
    fn test_fire_weapon_power_creation() {
        use fire_weapon_power::{FireWeaponPower, FireWeaponPowerData};

        let data = FireWeaponPowerData::new("ParticleCannon".into());
        let mut power = FireWeaponPower::new(data);

        power.set_owner(1);

        assert_eq!(power.get_data().power_kind, SpecialPowerKind::FireWeapon);
        assert!(power.get_data().is_superweapon());
        assert!(power.is_ready());
    }

    #[test]
    fn test_integration_context_creation() {
        use integration::SpecialPowerIntegrationContext;

        let context = SpecialPowerIntegrationContext::new();

        assert!(context.object_manager.is_none());
        assert!(context.ai_update.is_none());
        assert!(context.player.is_none());
    }
}
