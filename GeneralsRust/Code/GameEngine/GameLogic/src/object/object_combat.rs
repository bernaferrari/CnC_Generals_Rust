//! Split-out inherent `combat (damage, weapons, firing, armor, health)` methods for [`Object`].
//!
//! Child of `object` so private `Object` fields remain visible.

#![allow(unused_imports)]

use super::object_impl_imports::*;
use super::*;

mod damage_healing;
mod experience;
mod targeting_countermeasures;
mod weapon_firing;
mod weapon_state;

#[cfg(test)]
mod veterancy_side_effect_tests {
    use super::*;
    use crate::common::DefaultThingTemplate;
    use crate::experience::ExperienceTracker;

    fn tracked_object(id: ObjectID) -> Object {
        let mut obj = Object::new_test(id, 100.0);
        let mut template = DefaultThingTemplate::new(format!("TrainableExperience{id}"));
        let mut fields = std::collections::HashMap::new();
        fields.insert("IsTrainable".to_string(), "Yes".to_string());
        fields.insert(
            "ExperienceRequired".to_string(),
            "0 100 300 600".to_string(),
        );
        template
            .parse_object_fields_from_ini(&fields)
            .expect("valid template fixture");
        obj.set_template_for_test(Arc::new(template));
        obj.experience_tracker = Some(Box::new(ExperienceTracker::new(id)));
        obj
    }

    #[test]
    fn add_experience_applies_cpp_default_scalar_and_side_effects() {
        // C++ addExperiencePoints defaults canScaleForBonus = TRUE
        // (ExperienceTracker.h:32) and fires Object::onVeterancyLevelChanged on
        // promotion (ExperienceTracker.cpp:158-164): 50 XP × scalar 2.0 = 100,
        // the DEFAULT_EXPERIENCE_REQUIRED Veteran threshold.
        let mut obj = tracked_object(4242);
        if let Some(tracker) = &mut obj.experience_tracker {
            tracker.set_experience_scalar(2.0);
        }

        assert!(obj.add_experience_points_with_side_effects(50, true));
        assert_eq!(obj.get_veterancy_level(), VeterancyLevel::Veteran);
        assert!(
            obj.test_weapon_set_flag(WeaponSetType::Veteran),
            "promotion must swap the weapon set, not just the tracker level"
        );
    }

    #[test]
    fn add_experience_without_level_change_fires_no_side_effects() {
        let mut obj = tracked_object(4243);

        assert!(!obj.add_experience_points_with_side_effects(10, true));
        assert_eq!(obj.get_veterancy_level(), VeterancyLevel::Regular);
        assert!(!obj.test_weapon_set_flag(WeaponSetType::Veteran));
    }

    #[test]
    fn set_veterancy_level_side_effects_forward_feedback_flag() {
        // Demotion path: C++ setVeterancyLevel fires onVeterancyLevelChanged
        // whenever the level differs (ExperienceTracker.cpp:87-95) and the fan-out
        // clears the previous level's weapon-set flags (Object.cpp:3064-3160).
        let mut obj = tracked_object(4244);
        assert!(obj.set_veterancy_level_with_side_effects(VeterancyLevel::Elite, false));
        assert!(obj.test_weapon_set_flag(WeaponSetType::Elite));
        assert!(obj.set_veterancy_level_with_side_effects(VeterancyLevel::Regular, false));
        assert!(!obj.test_weapon_set_flag(WeaponSetType::Elite));
        // Same-level set is a no-op in C++ (level equality short-circuit).
        assert!(!obj.set_veterancy_level_with_side_effects(VeterancyLevel::Regular, false));
    }
}

#[cfg(test)]
#[path = "owner_experience_tests.rs"]
mod owner_experience_tests;

#[cfg(test)]
mod hq_2qedt_77_mutable_owner_status_tests {
    /// hq-2qedt.77: callers holding `&mut Weapon` / write guards use the
    /// mutable-owner `observe_status*` (C++ Weapon::getStatus writes m_status)
    /// instead of the legacy `&self` AtomicU8 side-effect `get_status*`.
    #[test]
    fn turret_attack_and_fire_paths_observe_status_through_mut_owner() {
        let files: [(&str, &str, usize); 4] = [
            ("ai/turret.rs", include_str!("../ai/turret.rs"), 3),
            ("ai/states/attack_machine.rs", include_str!("../ai/states/attack_machine.rs"), 2),
            ("ai/states/attack_entry_aim.rs", include_str!("../ai/states/attack_entry_aim.rs"), 1),
            ("object/object_combat/weapon_firing.rs", include_str!("object_combat/weapon_firing.rs"), 2),
        ];
        for (name, src, min_observe) in files {
            let prod = src.split("#[cfg(test)]").next().unwrap();
            let observes = prod.matches(".observe_status").count();
            assert!(observes >= min_observe, "{name}: expected >= {min_observe} observe_status, got {observes}");
            if name != "object/object_combat/weapon_firing.rs" {
                assert!(!prod.contains("weapon.get_status"), "{name}: legacy &self get_status remains");
            }
        }
        let combat = include_str!("object_combat/weapon_firing.rs").split("#[cfg(test)]").next().unwrap();
        assert!(!combat.contains("if weapon.get_status() != WeaponStatus::ReadyToFire"),
            "object_combat fire paths must observe_status under &mut");
    }
}
