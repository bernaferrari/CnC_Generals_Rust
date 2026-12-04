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

/// C++ `Weapon::preFireWeapon` (Weapon.cpp:2677-2688).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeaponPreFireDecision {
    NoDelay,
    BeginPreAttack {
        finish_frame: u32,
        activate_leech_range: bool,
    },
}

pub fn evaluate_weapon_pre_fire(
    facts: WeaponPreFireFacts,
    current_frame: u32,
) -> WeaponPreFireDecision {
    let delay = facts.evaluate_delay();
    if delay <= 0 {
        WeaponPreFireDecision::NoDelay
    } else {
        WeaponPreFireDecision::BeginPreAttack {
            finish_frame: current_frame.wrapping_add(delay as u32),
            activate_leech_range: facts.leech_range_weapon,
        }
    }
}

/// C++ `Object::preFireCurrentWeapon` admission (Object.cpp:1504-1515).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjectPreFireDecision {
    NoWeapon,
    NotDue,
    NoDelay,
    BeginPreAttack {
        finish_frame: u32,
        activate_leech_range: bool,
    },
}

pub fn evaluate_object_pre_fire_current_weapon(
    has_weapon: bool,
    current_frame: u32,
    possible_next_shot_frame: u32,
    weapon: WeaponPreFireFacts,
) -> ObjectPreFireDecision {
    if !has_weapon {
        return ObjectPreFireDecision::NoWeapon;
    }
    if current_frame.wrapping_add(1) < possible_next_shot_frame {
        return ObjectPreFireDecision::NotDue;
    }
    match evaluate_weapon_pre_fire(weapon, current_frame) {
        WeaponPreFireDecision::NoDelay => ObjectPreFireDecision::NoDelay,
        WeaponPreFireDecision::BeginPreAttack {
            finish_frame,
            activate_leech_range,
        } => ObjectPreFireDecision::BeginPreAttack {
            finish_frame,
            activate_leech_range,
        },
    }
}

/// C++ `AIAttackFireWeaponState::update` admission before firing
/// (AIStates.cpp:5182-5208).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttackFireWeaponAdmission {
    MissingWeaponFailure,
    PreAttackContinue,
    NotReadyFailure,
    SlotNotOkFailure,
    Fire,
}

pub fn evaluate_attack_fire_weapon_update(
    has_weapon: bool,
    status: WeaponFireStatus,
    weapon_slot_ok_to_fire: bool,
) -> AttackFireWeaponAdmission {
    if !has_weapon {
        return AttackFireWeaponAdmission::MissingWeaponFailure;
    }
    if status == WeaponFireStatus::PreAttack {
        return AttackFireWeaponAdmission::PreAttackContinue;
    }
    if status != WeaponFireStatus::ReadyToFire {
        return AttackFireWeaponAdmission::NotReadyFailure;
    }
    if !weapon_slot_ok_to_fire {
        return AttackFireWeaponAdmission::SlotNotOkFailure;
    }
    AttackFireWeaponAdmission::Fire
}

/// The exact barrel validation performed before a shot
/// (Weapon.cpp:2577-2582).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WeaponBarrelFireValidation {
    pub barrel_to_use: i32,
    pub reset_before_fire: bool,
    pub shots_for_current_barrel: i32,
}

pub fn validate_fire_barrel(
    current_barrel: i32,
    barrel_count: i32,
    shots_per_barrel: i32,
    num_shots_for_current_barrel: i32,
) -> WeaponBarrelFireValidation {
    if current_barrel >= barrel_count {
        WeaponBarrelFireValidation {
            barrel_to_use: 0,
            reset_before_fire: true,
            shots_for_current_barrel: shots_per_barrel,
        }
    } else {
        WeaponBarrelFireValidation {
            barrel_to_use: current_barrel,
            reset_before_fire: false,
            shots_for_current_barrel: num_shots_for_current_barrel,
        }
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
    pub weapon_speed: f32,
    pub victim_exists: bool,
    pub inflict_damage: bool,
    pub current_frame: u32,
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

    // Weapon.cpp:1002-1006 unconditionally divides by the authored speed.
    // There is no 999999 instant sentinel in this arithmetic, and a negative
    // signed speed takes the immediate branch because its quotient is negative.
    let delay_in_frames = facts.source_victim_distance / facts.weapon_speed;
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

/// Mutable post-fire state decided by `Weapon::privateFireWeapon`
/// (Weapon.cpp:2617-2669) plus the reload effect contract of
/// `reloadWithBonus` (Weapon.cpp:1877-1912).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WeaponPostFireFacts {
    pub current_frame: u32,
    /// C++ ammunition value before this shot. Hosts with unlimited clips pass
    /// `i32::MAX`, matching `reloadWithBonus`'s effective unlimited value.
    pub ammo_in_clip: i32,
    pub max_shot_count: i32,
    pub current_barrel: i32,
    pub num_shots_for_current_barrel: i32,
    pub shots_per_barrel: i32,
    pub clip_size: i32,
    pub auto_reloads_clip: bool,
    pub min_delay_between_shots: i32,
    pub max_delay_between_shots: i32,
    pub clip_reload_time: i32,
    pub rate_of_fire: f32,
    pub reload_time_shared: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WeaponPostFireDecision {
    pub last_fire_frame: u32,
    pub ammo_in_clip: i32,
    pub max_shot_count: i32,
    pub current_barrel: i32,
    pub num_shots_for_current_barrel: i32,
    pub status: WeaponFireStatus,
    pub when_we_can_fire_again: u32,
    pub when_last_reload_started: u32,
    pub auto_reloaded_clip: bool,
    pub refill_clip: bool,
    pub rebuild_scatter_targets: bool,
    /// C++ writes this deadline/status to every present sibling weapon when
    /// reload time is shared. The host owns that iteration and write.
    pub shared_reload_sync: Option<(u32, WeaponFireStatus)>,
}

/// Decide post-fire mutation and draw delay randomness only where C++ does.
/// `random_inclusive` is called exclusively in the between-shots branch when
/// min != max (Weapon.cpp:475-489 through 2645).
pub fn evaluate_weapon_post_fire(
    facts: WeaponPostFireFacts,
    random_inclusive: impl FnOnce(i32, i32) -> i32,
) -> WeaponPostFireDecision {
    let mut ammo_in_clip = facts.ammo_in_clip;
    let mut max_shot_count = facts.max_shot_count;
    let mut current_barrel = facts.current_barrel;
    let mut num_shots_for_current_barrel = facts.num_shots_for_current_barrel;

    if ammo_in_clip > 0 {
        ammo_in_clip -= 1;
    }
    max_shot_count -= 1;
    num_shots_for_current_barrel -= 1;
    if num_shots_for_current_barrel <= 0 {
        current_barrel += 1;
        num_shots_for_current_barrel = facts.shots_per_barrel;
    }

    if ammo_in_clip <= 0 {
        if facts.auto_reloads_clip {
            // reloadWithBonus refills before the wait and rebuilds the scatter
            // table. The random shot-delay function is not consumed here.
            let refill = if facts.clip_size <= 0 {
                i32::MAX
            } else {
                facts.clip_size
            };
            let reload_frames = (facts.clip_reload_time as f32 / facts.rate_of_fire).floor() as i32;
            let deadline = facts
                .current_frame
                .wrapping_add(reload_frames.max(0) as u32);
            WeaponPostFireDecision {
                last_fire_frame: facts.current_frame,
                ammo_in_clip: refill,
                max_shot_count,
                current_barrel,
                num_shots_for_current_barrel,
                status: WeaponFireStatus::ReloadingClip,
                when_we_can_fire_again: deadline,
                when_last_reload_started: facts.current_frame,
                auto_reloaded_clip: true,
                refill_clip: true,
                rebuild_scatter_targets: true,
                shared_reload_sync: facts
                    .reload_time_shared
                    .then_some((deadline, WeaponFireStatus::ReloadingClip)),
            }
        } else {
            WeaponPostFireDecision {
                last_fire_frame: facts.current_frame,
                ammo_in_clip,
                max_shot_count,
                current_barrel,
                num_shots_for_current_barrel,
                status: WeaponFireStatus::OutOfAmmo,
                when_we_can_fire_again: 0x7fff_ffff,
                when_last_reload_started: 0,
                auto_reloaded_clip: false,
                refill_clip: false,
                rebuild_scatter_targets: false,
                shared_reload_sync: None,
            }
        }
    } else {
        let drawn = if facts.min_delay_between_shots == facts.max_delay_between_shots {
            facts.min_delay_between_shots
        } else {
            random_inclusive(facts.min_delay_between_shots, facts.max_delay_between_shots)
        };
        let delay = (drawn as f32 / facts.rate_of_fire).floor() as i32;
        let deadline = facts.current_frame.wrapping_add(delay.max(0) as u32);
        WeaponPostFireDecision {
            last_fire_frame: facts.current_frame,
            ammo_in_clip,
            max_shot_count,
            current_barrel,
            num_shots_for_current_barrel,
            status: WeaponFireStatus::BetweenFiringShots,
            when_we_can_fire_again: deadline,
            when_last_reload_started: facts.current_frame,
            auto_reloaded_clip: false,
            refill_clip: false,
            rebuild_scatter_targets: false,
            shared_reload_sync: facts
                .reload_time_shared
                .then_some((deadline, WeaponFireStatus::BetweenFiringShots)),
        }
    }
}

/// Damage-type branch selected before the standard firing path
/// (Weapon.cpp:2492-2561). The actions themselves remain host effects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeaponFireSpecialBranch {
    Standard,
    DeployAssault,
    DisarmMine,
    HackNoDirectDamage,
}

pub fn weapon_fire_special_branch(damage_type: DamageType) -> WeaponFireSpecialBranch {
    match damage_type {
        DamageType::Deploy => WeaponFireSpecialBranch::DeployAssault,
        DamageType::Disarm => WeaponFireSpecialBranch::DisarmMine,
        DamageType::Hack => WeaponFireSpecialBranch::HackNoDirectDamage,
        _ => WeaponFireSpecialBranch::Standard,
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

    #[test]
    fn object_prefire_waits_until_next_frame_can_fire() {
        let facts = prefire(WeaponPrefireType::PrefirePerShot);
        assert_eq!(
            evaluate_object_pre_fire_current_weapon(true, 10, 12, facts),
            ObjectPreFireDecision::NotDue
        );
        assert_eq!(
            evaluate_object_pre_fire_current_weapon(true, 10, 11, facts),
            ObjectPreFireDecision::BeginPreAttack {
                finish_frame: 25,
                activate_leech_range: true,
            }
        );
        assert_eq!(
            evaluate_object_pre_fire_current_weapon(false, 10, 0, facts),
            ObjectPreFireDecision::NoWeapon
        );
    }

    #[test]
    fn attack_fire_update_preserves_cpp_status_precedence() {
        assert_eq!(
            evaluate_attack_fire_weapon_update(false, WeaponFireStatus::ReadyToFire, false),
            AttackFireWeaponAdmission::MissingWeaponFailure
        );
        assert_eq!(
            evaluate_attack_fire_weapon_update(true, WeaponFireStatus::PreAttack, false),
            AttackFireWeaponAdmission::PreAttackContinue
        );
        assert_eq!(
            evaluate_attack_fire_weapon_update(true, WeaponFireStatus::BetweenFiringShots, false),
            AttackFireWeaponAdmission::NotReadyFailure
        );
        assert_eq!(
            evaluate_attack_fire_weapon_update(true, WeaponFireStatus::ReadyToFire, false),
            AttackFireWeaponAdmission::SlotNotOkFailure
        );
        assert_eq!(
            evaluate_attack_fire_weapon_update(true, WeaponFireStatus::ReadyToFire, true),
            AttackFireWeaponAdmission::Fire
        );
    }

    #[test]
    fn barrel_validation_resets_only_at_drawable_count_boundary() {
        assert_eq!(
            validate_fire_barrel(1, 2, 5, 4),
            WeaponBarrelFireValidation {
                barrel_to_use: 1,
                reset_before_fire: false,
                shots_for_current_barrel: 4,
            }
        );
        assert_eq!(
            validate_fire_barrel(2, 2, 5, 0),
            WeaponBarrelFireValidation {
                barrel_to_use: 0,
                reset_before_fire: true,
                shots_for_current_barrel: 5,
            }
        );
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
            "negative authored speed makes the C++ quotient negative and immediate"
        );
    }

    #[test]
    fn projectileless_constructor_speed_is_large_divisor_not_instant_sentinel() {
        let mut facts = delivery();
        facts.weapon_speed = 999_999.0;
        facts.source_victim_distance = 1_999_998.0;
        assert_eq!(
            evaluate_weapon_delivery(facts),
            WeaponDeliveryDecision::DelayedDamage {
                whole_frames: 3,
                damage_frame: 103,
                damage_at_source: false,
                damage_id_is_victim: true,
            }
        );
    }

    #[test]
    fn projectileless_zero_speed_uses_x87_integer_indefinite_delay() {
        let mut facts = delivery();
        facts.source_victim_distance = 10.0;
        facts.weapon_speed = 0.0;
        assert_eq!(
            evaluate_weapon_delivery(facts),
            WeaponDeliveryDecision::DelayedDamage {
                whole_frames: 0x8000_0000,
                damage_frame: facts.current_frame.wrapping_add(0x8000_0000),
                damage_at_source: false,
                damage_id_is_victim: true,
            },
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

    fn post_fire() -> WeaponPostFireFacts {
        WeaponPostFireFacts {
            current_frame: 90,
            ammo_in_clip: 2,
            max_shot_count: 7,
            current_barrel: 0,
            num_shots_for_current_barrel: 1,
            shots_per_barrel: 3,
            clip_size: 2,
            auto_reloads_clip: false,
            min_delay_between_shots: 10,
            max_delay_between_shots: 20,
            clip_reload_time: 45,
            rate_of_fire: 2.0,
            reload_time_shared: true,
        }
    }

    #[test]
    fn post_fire_consumes_rng_only_for_between_shot_delay() {
        let mut calls = 0;
        let decision = evaluate_weapon_post_fire(post_fire(), |min, max| {
            calls += 1;
            assert_eq!((min, max), (10, 20));
            19
        });
        assert_eq!(calls, 1);
        assert_eq!(decision.ammo_in_clip, 1);
        assert_eq!(decision.max_shot_count, 6);
        assert_eq!(decision.current_barrel, 1);
        assert_eq!(decision.num_shots_for_current_barrel, 3);
        assert_eq!(decision.status, WeaponFireStatus::BetweenFiringShots);
        assert_eq!(decision.when_we_can_fire_again, 99); // floor(19 / 2)
        assert_eq!(
            decision.shared_reload_sync,
            Some((99, WeaponFireStatus::BetweenFiringShots))
        );
    }

    #[test]
    fn post_fire_auto_reload_uses_clip_reload_without_rng() {
        let mut facts = post_fire();
        facts.ammo_in_clip = 1;
        facts.auto_reloads_clip = true;
        let decision = evaluate_weapon_post_fire(facts, |_, _| {
            panic!("clip reload must not consume DelayBetweenShots randomness")
        });
        assert_eq!(decision.ammo_in_clip, 2);
        assert!(decision.auto_reloaded_clip);
        assert!(decision.refill_clip);
        assert!(decision.rebuild_scatter_targets);
        assert_eq!(decision.status, WeaponFireStatus::ReloadingClip);
        assert_eq!(decision.when_we_can_fire_again, 112); // floor(45 / 2)
        assert_eq!(
            decision.shared_reload_sync,
            Some((112, WeaponFireStatus::ReloadingClip))
        );
    }

    #[test]
    fn post_fire_empty_without_auto_reload_is_terminal() {
        let mut facts = post_fire();
        facts.ammo_in_clip = 1;
        let decision = evaluate_weapon_post_fire(facts, |_, _| {
            panic!("out-of-ammo branch must not consume randomness")
        });
        assert_eq!(decision.status, WeaponFireStatus::OutOfAmmo);
        assert_eq!(decision.when_we_can_fire_again, 0x7fff_ffff);
        assert!(!decision.auto_reloaded_clip);
        assert_eq!(decision.shared_reload_sync, None);
    }

    #[test]
    fn special_damage_branch_preserves_cpp_ordering_identity() {
        assert_eq!(
            weapon_fire_special_branch(DamageType::Deploy),
            WeaponFireSpecialBranch::DeployAssault
        );
        assert_eq!(
            weapon_fire_special_branch(DamageType::Disarm),
            WeaponFireSpecialBranch::DisarmMine
        );
        assert_eq!(
            weapon_fire_special_branch(DamageType::Hack),
            WeaponFireSpecialBranch::HackNoDirectDamage
        );
        assert_eq!(
            weapon_fire_special_branch(DamageType::Explosion),
            WeaponFireSpecialBranch::Standard
        );
    }
}
