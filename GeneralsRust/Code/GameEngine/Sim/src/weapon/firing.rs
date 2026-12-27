//! Weapon firing decisions from C++ `Object::fireCurrentWeapon`,
//! `Weapon::preFireWeapon`, `Weapon::privateFireWeapon`, and the delivery
//! admission branch of `WeaponTemplate::fireWeaponTemplate`.
//!
//! Hosts own concrete objects, drawables, projectile factories, damage
//! application, and mutable weapon storage. This module owns the decision
//! chain: prefire suppression, fire-state admission, barrel validation,
//! projectile-vs-projectileless delivery admission, scatter/laser routing, and
//! post-fire ammo/barrel/reload scheduling. Randomness is a lazy host fact so
//! the exact C++ consumption point is preserved.

use crate::damage::DamageType;

use super::{WeaponFireStatus, WeaponPrefireType};

/// Facts read by C++ `Weapon::getPreAttackDelay` (Weapon.cpp:2820-2839).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WeaponPreFireFacts {
    pub prefire_type: WeaponPrefireType,
    /// Authored `WeaponTemplate::m_preAttackDelay` in logic frames.
    pub pre_attack_delay: i32,
    /// `WeaponBonus::PRE_ATTACK` multiplier active for this source.
    pub pre_attack_multiplier: f32,
    pub clip_size: i32,
    /// C++ ammunition value. Hosts with unlimited clips pass `i32::MAX`.
    pub ammo_in_clip: i32,
    /// `source->getNumConsecutiveShotsFiredAtTarget(victim)`.
    pub consecutive_shots_at_target: i32,
    pub leech_range_weapon: bool,
}

impl WeaponPreFireFacts {
    /// C++ `Weapon::getPreAttackDelay` (Weapon.cpp:2820-2839). The final
    /// multiplication is the truncating C++ int conversion at
    /// Weapon.cpp:501-503.
    pub fn evaluate_delay(self) -> i32 {
        match self.prefire_type {
            WeaponPrefireType::PrefirePerClip
                if self.clip_size > 0 && self.ammo_in_clip < self.clip_size =>
            {
                return 0;
            }
            WeaponPrefireType::PrefirePerAttack if self.consecutive_shots_at_target > 0 => {
                return 0;
            }
            _ => {}
        }
        (self.pre_attack_delay as f32 * self.pre_attack_multiplier) as i32
    }
}

/// Projectile/damage delivery admission in `WeaponTemplate::fireWeaponTemplate`
/// (Weapon.cpp:998-1075 and the projectile creation branch at 1077-1165).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WeaponDeliveryFacts {
    pub has_projectile_template: bool,
    pub is_projectile_detonation: bool,
    pub is_laser: bool,
    /// Already randomized scatter magnitude for this shot.
    pub scatter_radius: f32,
    pub primary_damage_radius: f32,
    pub secondary_damage_radius: f32,
    pub damage_dealt_at_self_position: bool,
    /// Euclidean source-to-intended-victim distance.
    pub source_victim_distance: f32,
    /// Distance per logic frame, or an instant-hit sentinel.
    pub weapon_speed: f32,
    pub victim_exists: bool,
    pub inflict_damage: bool,
    pub current_frame: u32,
}

impl WeaponDeliveryFacts {
    /// Shared by delivery and the structure-crush preflight. Real projectile
    /// actors can have zero weapon speed and get thrust from their locomotor.
    /// Resolve that route before computing projectileless travel.
    pub fn projectileless_travel_frames(distance: f32, speed_per_frame: f32) -> f32 {
        if crate::combat::is_instant_weapon_speed(speed_per_frame) {
            0.0
        } else {
            distance / speed_per_frame
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeaponDeliveryDecision {
    /// Weapon.cpp:1077-1165 — allocate the authored projectile object.
    CreateProjectile,
    /// Weapon.cpp:1010-1033 — laser creation then immediate damage. Direct is
    /// true when the scatter lies inside either damage radius.
    Laser { direct_object_hit: bool },
    /// Weapon.cpp:1035-1054 — projectileless damage in this same frame.
    ImmediateDamage {
        damage_at_source: bool,
        damage_id_is_victim: bool,
    },
    /// Weapon.cpp:1055-1075 — projectileless damage scheduled by WeaponStore.
    DelayedDamage {
        whole_frames: u32,
        damage_frame: u32,
        damage_at_source: bool,
        damage_id_is_victim: bool,
    },
}

pub fn evaluate_weapon_delivery(facts: WeaponDeliveryFacts) -> WeaponDeliveryDecision {
    if facts.has_projectile_template && !facts.is_projectile_detonation {
        return WeaponDeliveryDecision::CreateProjectile;
    }

    let damage_id_is_victim = !facts.damage_dealt_at_self_position && facts.victim_exists;
    if facts.is_laser {
        let direct_object_hit = facts.scatter_radius <= facts.primary_damage_radius
            || facts.scatter_radius <= facts.secondary_damage_radius;
        return WeaponDeliveryDecision::Laser {
            direct_object_hit: direct_object_hit && facts.victim_exists,
        };
    }

    let delay_in_frames = WeaponDeliveryFacts::projectileless_travel_frames(
        facts.source_victim_distance,
        facts.weapon_speed,
    );
    if delay_in_frames < 1.0 {
        WeaponDeliveryDecision::ImmediateDamage {
            damage_at_source: facts.damage_dealt_at_self_position,
            damage_id_is_victim,
        }
    } else {
        // REAL_TO_INT_CEIL adds almost-one before conversion, so positive
        // integral travel times gain one frame; out-of-range/NaN inputs produce
        // the x87 integer-indefinite bit pattern through the shared conversion.
        let whole_frames = game_engine::base_type::real_to_int_ceil(delay_in_frames) as u32;
        WeaponDeliveryDecision::DelayedDamage {
            whole_frames,
            damage_frame: facts.current_frame.wrapping_add(whole_frames),
            damage_at_source: facts.damage_dealt_at_self_position,
            damage_id_is_victim,
        }
    }
}

/// Victim facts for the countermeasure report gate in
/// `WeaponTemplate::fireWeaponTemplate` (Weapon.cpp:1144-1155).
///
/// The host owns object/module lookup and classification. `has_ai` must be the
/// C++ `victimObj->getAI() != NULL` fact; `locomotor_is_supersonic` is read only
/// as the AI's current locomotor set type. In particular, airborne status is
/// not part of this admission gate: flare launching is separately airborne-gated
/// in `CountermeasuresBehavior::update` (CountermeasuresBehavior.cpp:214-240).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CountermeasureVictimReportFacts {
    pub has_active_countermeasures: bool,
    pub has_ai: bool,
    pub locomotor_is_supersonic: bool,
}

/// Launch-time countermeasure report admission (Weapon.cpp:1144-1155).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CountermeasureReportDecision {
    ReportAtLaunch,
    NoReport,
}

/// Decide the complete synchronous launch-report gate. This function is valid
/// only at the C++ report point: after projectile creation and launch binding,
/// still inside weapon fire. Hosts execute the resulting report effect; they
/// must not re-decide the victim or timing gates during projectile update.
pub fn evaluate_countermeasure_report_at_launch(
    projectile_is_small_missile: bool,
    victim: Option<CountermeasureVictimReportFacts>,
) -> CountermeasureReportDecision {
    if !projectile_is_small_missile {
        return CountermeasureReportDecision::NoReport;
    }
    let Some(victim) = victim else {
        return CountermeasureReportDecision::NoReport;
    };
    if !victim.has_active_countermeasures {
        return CountermeasureReportDecision::NoReport;
    }
    if victim.has_ai && !victim.locomotor_is_supersonic {
        CountermeasureReportDecision::ReportAtLaunch
    } else {
        CountermeasureReportDecision::NoReport
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prefire(prefire_type: WeaponPrefireType) -> WeaponPreFireFacts {
        WeaponPreFireFacts {
            prefire_type,
            pre_attack_delay: 31,
            pre_attack_multiplier: 0.5,
            clip_size: 4,
            ammo_in_clip: 4,
            consecutive_shots_at_target: 0,
            leech_range_weapon: true,
        }
    }

    #[test]
    fn prefire_per_clip_waits_only_for_first_round_in_clip() {
        let mut facts = prefire(WeaponPrefireType::PrefirePerClip);
        assert_eq!(facts.evaluate_delay(), 15);
        facts.ammo_in_clip = 3;
        assert_eq!(facts.evaluate_delay(), 0);
    }

    #[test]
    fn prefire_per_attack_uses_consecutive_target_fact() {
        let mut facts = prefire(WeaponPrefireType::PrefirePerAttack);
        assert_eq!(facts.evaluate_delay(), 15);
        facts.consecutive_shots_at_target = 1;
        assert_eq!(facts.evaluate_delay(), 0);
    }

    fn delivery() -> WeaponDeliveryFacts {
        WeaponDeliveryFacts {
            has_projectile_template: false,
            is_projectile_detonation: false,
            is_laser: false,
            scatter_radius: 0.0,
            primary_damage_radius: 3.0,
            secondary_damage_radius: 5.0,
            damage_dealt_at_self_position: false,
            source_victim_distance: 45.0,
            weapon_speed: 30.0,
            victim_exists: true,
            inflict_damage: true,
            current_frame: 100,
        }
    }

    #[test]
    fn projectile_template_or_detonation_selects_cpp_delivery_branch() {
        let mut facts = delivery();
        facts.has_projectile_template = true;
        assert_eq!(
            evaluate_weapon_delivery(facts),
            WeaponDeliveryDecision::CreateProjectile
        );
        facts.is_projectile_detonation = true;
        assert_eq!(
            evaluate_weapon_delivery(facts),
            WeaponDeliveryDecision::DelayedDamage {
                whole_frames: 2,
                damage_frame: 102,
                damage_at_source: false,
                damage_id_is_victim: true,
            }
        );
    }

    #[test]
    fn projectileless_delay_is_fractional_then_ceil_for_store_frame() {
        let mut facts = delivery();
        facts.source_victim_distance = 20.0;
        assert_eq!(
            evaluate_weapon_delivery(facts),
            WeaponDeliveryDecision::ImmediateDamage {
                damage_at_source: false,
                damage_id_is_victim: true,
            }
        );
        facts.source_victim_distance = 31.0;
        assert_eq!(
            evaluate_weapon_delivery(facts),
            WeaponDeliveryDecision::DelayedDamage {
                whole_frames: 2,
                damage_frame: 102,
                damage_at_source: false,
                damage_id_is_victim: true,
            }
        );
    }

    #[test]
    fn projectileless_delay_preserves_integral_bias_and_signed_speeds() {
        let mut facts = delivery();
        facts.source_victim_distance = 60.0;
        assert_eq!(
            evaluate_weapon_delivery(facts),
            WeaponDeliveryDecision::DelayedDamage {
                whole_frames: 3,
                damage_frame: 103,
                damage_at_source: false,
                damage_id_is_victim: true,
            },
            "REAL_TO_INT_CEIL(2.0) is 3, not ordinary ceil's 2"
        );

        facts.weapon_speed = -30.0;
        assert_eq!(
            evaluate_weapon_delivery(facts),
            WeaponDeliveryDecision::ImmediateDamage {
                damage_at_source: false,
                damage_id_is_victim: true,
            },
            "a negative authored speed also signals an instant hit"
        );
    }

    #[test]
    fn projectileless_instant_speed_has_no_travel_time_even_at_long_range() {
        let mut facts = delivery();
        facts.weapon_speed = 999_999.0;
        facts.source_victim_distance = 1_999_998.0;
        assert_eq!(
            evaluate_weapon_delivery(facts),
            WeaponDeliveryDecision::ImmediateDamage {
                damage_at_source: false,
                damage_id_is_victim: true,
            }
        );
    }

    #[test]
    fn projectileless_zero_speed_hits_now_and_keeps_the_damage_recipient() {
        let mut facts = delivery();
        facts.weapon_speed = 0.0;
        assert_eq!(
            evaluate_weapon_delivery(facts),
            WeaponDeliveryDecision::ImmediateDamage {
                damage_at_source: false,
                damage_id_is_victim: true,
            },
        );
        facts.source_victim_distance = 0.0;
        facts.damage_dealt_at_self_position = true;
        assert_eq!(
            evaluate_weapon_delivery(facts),
            WeaponDeliveryDecision::ImmediateDamage {
                damage_at_source: true,
                damage_id_is_victim: false,
            },
        );
    }

    #[test]
    fn zero_weapon_speed_keeps_missile_launch_and_laser_routing() {
        let mut facts = delivery();
        facts.weapon_speed = 0.0;
        facts.has_projectile_template = true;
        assert_eq!(
            evaluate_weapon_delivery(facts),
            WeaponDeliveryDecision::CreateProjectile
        );
        facts.has_projectile_template = false;
        facts.is_laser = true;
        assert_eq!(
            evaluate_weapon_delivery(facts),
            WeaponDeliveryDecision::Laser {
                direct_object_hit: true,
            }
        );
    }

    #[test]
    fn laser_scatter_radius_selects_direct_or_ground_hit() {
        let mut facts = delivery();
        facts.is_laser = true;
        facts.scatter_radius = 4.0;
        assert_eq!(
            evaluate_weapon_delivery(facts),
            WeaponDeliveryDecision::Laser {
                direct_object_hit: true,
            }
        );
        facts.scatter_radius = 6.0;
        assert_eq!(
            evaluate_weapon_delivery(facts),
            WeaponDeliveryDecision::Laser {
                direct_object_hit: false,
            }
        );
    }

    #[test]
    fn countermeasure_report_preserves_cpp_launch_gate_order() {
        let victim = CountermeasureVictimReportFacts {
            has_active_countermeasures: true,
            has_ai: true,
            locomotor_is_supersonic: false,
        };
        assert_eq!(
            evaluate_countermeasure_report_at_launch(true, Some(victim)),
            CountermeasureReportDecision::ReportAtLaunch
        );
        assert_eq!(
            evaluate_countermeasure_report_at_launch(false, Some(victim)),
            CountermeasureReportDecision::NoReport
        );
        assert_eq!(
            evaluate_countermeasure_report_at_launch(true, None),
            CountermeasureReportDecision::NoReport
        );
    }

    #[test]
    fn countermeasure_report_requires_active_module_ai_and_non_supersonic() {
        let victim = CountermeasureVictimReportFacts {
            has_active_countermeasures: true,
            has_ai: true,
            locomotor_is_supersonic: false,
        };
        for (edit, expect) in [
            (
                CountermeasureVictimReportFacts {
                    has_active_countermeasures: false,
                    ..victim
                },
                CountermeasureReportDecision::NoReport,
            ),
            (
                CountermeasureVictimReportFacts {
                    has_ai: false,
                    ..victim
                },
                CountermeasureReportDecision::NoReport,
            ),
            (
                CountermeasureVictimReportFacts {
                    locomotor_is_supersonic: true,
                    ..victim
                },
                CountermeasureReportDecision::NoReport,
            ),
        ] {
            assert_eq!(
                evaluate_countermeasure_report_at_launch(true, Some(edit)),
                expect
            );
        }
    }

    #[test]
    fn countermeasure_report_has_no_airborne_victim_gate() {
        // C++ Weapon.cpp:1144-1155 does not require the victim to be airborne.
        // The airborne check belongs to CountermeasuresBehavior::update's
        // flare-volley effect, not to missile report admission.
        assert_eq!(
            evaluate_countermeasure_report_at_launch(
                true,
                Some(CountermeasureVictimReportFacts {
                    has_active_countermeasures: true,
                    has_ai: true,
                    locomotor_is_supersonic: false,
                }),
            ),
            CountermeasureReportDecision::ReportAtLaunch
        );
    }

}
