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
