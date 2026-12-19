//! `WeaponTemplate::dealDamageInternal` admission and object shock ordering.
//!
//! C++ authority: Weapon.cpp:1197-1480 and Object.cpp:1794-1856. The sim owns
//! the portable decisions: source/destination admission, historic-hit ordering,
//! primary-victim exemption, self/producer/similar/airborne/relationship gate
//! order, directional cone admission, primary/secondary amount selection,
//! KILLS_SELF escalation, projectile-launcher attribution, shock-vector input
//! construction, and the post-Body shock force calculation. Hosts own object
//! lookup, partition enumeration, Body/death execution, physics mutation, FX,
//! and radar. Weapon-template history belongs to the simulation.
//!
//! Vectors in this module are canonical C++ coordinates: x/y are the ground
//! plane and z is up. Hosts using Y-up presentation coordinates must convert at
//! their boundary.

use game_engine::common::game_common::Relationship;
use glam::Vec3;

use crate::{damage::HUGE_DAMAGE_AMOUNT, weapon::WeaponAffectsMask};

/// C++ WWMATH_EPSILON (wwmath.h:17), used by the zero shock-vector guard.
pub const WWMATH_EPSILON: f32 = 0.0001;

/// Admission result for the entry and projectile-template branches of
/// `WeaponTemplate::dealDamageInternal` (Weapon.cpp:1199-1203, 1265, 1476-1479).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DealDamageInternalAdmission {
    MissingSource,
    MissingDestination,
    ProjectileWeaponNotDetonation,
    Execute,
}

pub fn admit_deal_damage_internal(
    source_id_is_zero: bool,
    victim_id_is_zero: bool,
    position_present: bool,
    has_projectile_template: bool,
    is_projectile_detonation: bool,
) -> DealDamageInternalAdmission {
    if source_id_is_zero {
        return DealDamageInternalAdmission::MissingSource;
    }
    if victim_id_is_zero && !position_present {
        return DealDamageInternalAdmission::MissingDestination;
    }
    if has_projectile_template && !is_projectile_detonation {
        return DealDamageInternalAdmission::ProjectileWeaponNotDetonation;
    }
    DealDamageInternalAdmission::Execute
}

/// One mutable historic-damage sample after host trim. Ground coordinates are
/// the two C++ ground-plane components supplied by the host.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HistoricDamageSample {
    pub frame: u32,
    pub ground_x: f32,
    pub ground_y: f32,
}

/// C++ `trimOldHistoricDamage` retention. The expiration subtraction is
/// unsigned wrapping and entries at exactly the expiration frame are removed
/// because the C++ trim predicate is `frame <= expirationDate`.
pub fn historic_sample_retained(sample_frame: u32, current_frame: u32, limit: u32) -> bool {
    sample_frame > current_frame.wrapping_sub(limit)
}

/// Weapon.cpp:1216-1251. `active` includes both authored gates:
/// `m_historicBonusCount > 0 && m_historicBonusWeapon != this`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoricDamageDecision {
    Inactive,
    FireBonusAndClear,
    RecordSample,
}

#[allow(clippy::too_many_arguments)]
pub fn evaluate_historic_bonus(
    active: bool,
    required_count: i32,
    time_frames: u32,
    radius: f32,
    current_frame: u32,
    ground_x: f32,
    ground_y: f32,
    samples: impl IntoIterator<Item = HistoricDamageSample>,
) -> HistoricDamageDecision {
    if !active {
        return HistoricDamageDecision::Inactive;
    }
    let oldest = current_frame.wrapping_sub(time_frames);
    let radius_squared = radius * radius;
    let count = samples
        .into_iter()
        .filter(|sample| {
            let dx = ground_x - sample.ground_x;
            let dy = ground_y - sample.ground_y;
            sample.frame >= oldest && dx * dx + dy * dy <= radius_squared
        })
        .count() as i32;
    if count >= required_count - 1 {
        HistoricDamageDecision::FireBonusAndClear
    } else {
        HistoricDamageDecision::RecordSample
    }
}

/// Exact non-primary radius-victim gate in Weapon.cpp:1313-1376. The closures
/// are lazy so hosts preserve C++ short-circuit order: template equivalence is
/// queried before the source-to-victim relationship, airborne before the
/// victim-to-source relationship, and none of those facts are queried for the
/// primary victim or a KILLS_SELF hit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RadiusVictimAdmission {
    Admit,
    KillSelf,
    Skip,
}

#[allow(clippy::too_many_arguments)]
pub fn evaluate_radius_victim_admission<
    Id,
    TemplateEquivalent,
    SourceToVictim,
    Airborne,
    VictimToSource,
>(
    affects: u32,
    source_present: bool,
    source_id: Id,
    victim_id: Id,
    is_primary_victim: bool,
    source_producer_id: Option<Id>,
    templates_equivalent: TemplateEquivalent,
    source_to_victim_relationship: SourceToVictim,
    victim_significantly_above_terrain: Airborne,
    victim_to_source_relationship: VictimToSource,
) -> RadiusVictimAdmission
where
    Id: Copy + PartialEq,
    TemplateEquivalent: FnOnce() -> bool,
    SourceToVictim: FnOnce() -> Relationship,
    Airborne: FnOnce() -> bool,
    VictimToSource: FnOnce() -> Relationship,
{
    if !source_present || is_primary_victim {
        return RadiusVictimAdmission::Admit;
    }
    if (affects & WeaponAffectsMask::KILLS_SELF) != 0 && source_id == victim_id {
        return RadiusVictimAdmission::KillSelf;
    }

    if (affects & WeaponAffectsMask::SELF) == 0
        && (source_id == victim_id || source_producer_id == Some(victim_id))
    {
        return RadiusVictimAdmission::Skip;
    }
    if (affects & WeaponAffectsMask::DOESNT_AFFECT_SIMILAR) != 0
        && templates_equivalent()
        && source_to_victim_relationship() == Relationship::Allies
    {
        return RadiusVictimAdmission::Skip;
    }
    if (affects & WeaponAffectsMask::DOESNT_AFFECT_AIRBORNE) != 0
        && victim_significantly_above_terrain()
    {
        return RadiusVictimAdmission::Skip;
    }
    let required = match victim_to_source_relationship() {
        Relationship::Allies => WeaponAffectsMask::ALLIES,
        Relationship::Enemies => WeaponAffectsMask::ENEMIES,
        Relationship::Neutral => WeaponAffectsMask::NEUTRALS,
    };
    if (affects & required) == 0 {
        return RadiusVictimAdmission::Skip;
    }
    RadiusVictimAdmission::Admit
}

/// Directional cone gate in Weapon.cpp:1393-1408. Missing source pose or a
/// missing/zero direction is not a full-circle pass when `allowed_angle < PI`.
pub fn radius_damage_cone_allows(
    allowed_angle: f32,
    source_position: Option<Vec3>,
    source_x_axis: Option<Vec3>,
    victim_position: Vec3,
) -> bool {
    if allowed_angle >= std::f32::consts::PI {
        return true;
    }
    let (Some(source_position), Some(source_x_axis)) = (source_position, source_x_axis) else {
        return false;
    };
    let source_n = source_x_axis.normalize_or_zero();
    let damage_n = (victim_position - source_position).normalize_or_zero();
    source_n.dot(damage_n) >= allowed_angle.cos()
}

/// Live source facts used to construct each victim's DamageInfo. IDs are
/// opaque to the sim; `projectile_launcher_id` is present only when a
/// ProjectileUpdateInterface supplied a valid launcher.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DamageSourceFacts<Id> {
    pub position: Vec3,
    pub x_axis: Vec3,
    pub producer_id: Option<Id>,
    pub controlling_player_mask: u32,
    pub projectile_launcher_id: Option<Id>,
}

/// Weapon-authored scalar fields needed for one victim hit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DamageHitWeaponFacts<Id> {
    pub source_id: Id,
    pub primary_damage: f32,
    pub secondary_damage: f32,
    pub primary_radius: f32,
    pub shock_wave_amount: f32,
    pub shock_wave_radius: f32,
    pub shock_wave_taper_off: f32,
}

/// DamageInfo input decided for one admitted victim. Type/death/status remain
/// host payload fields; this plan owns the input values whose ordering and
/// arithmetic are defined by dealDamageInternal.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DamageVictimHitPlan<Id> {
    pub victim_id: Id,
    pub attributed_source_id: Id,
    pub source_player_mask: u32,
    pub amount: f32,
    pub kill_self: bool,
    pub damage_direction: Vec3,
    pub shock_wave_vector: Vec3,
    pub shock_wave_radius: f32,
    pub shock_wave_taper_off: f32,
}

/// Weapon.cpp:1411-1430 shock input construction. A positive shock amount
/// carries the victim-minus-source direction, with the exact WWMATH_EPSILON
/// zero-vector guard replaced by straight up in canonical C++ Z-up coordinates.
pub fn build_shock_wave_vector(damage_direction: Vec3, shock_wave_amount: f32) -> Vec3 {
    if shock_wave_amount <= 0.0 {
        return Vec3::ZERO;
    }
    let mut shock_wave_vector = damage_direction;
    if shock_wave_vector.x.abs() < WWMATH_EPSILON
        && shock_wave_vector.y.abs() < WWMATH_EPSILON
        && shock_wave_vector.z.abs() < WWMATH_EPSILON
    {
        shock_wave_vector.z = 1.0;
    }
    shock_wave_vector
}

/// Construct the per-victim DamageInfo inputs in Weapon.cpp:1378-1468. The
/// caller has already applied the radius/affects and cone admissions. Amount
/// selection uses the frozen iterator distance, while direction/shock use the
/// victim and source positions live at this victim's turn.
pub fn build_damage_victim_hit<Id: Copy + PartialEq>(
    victim_id: Id,
    victim_position: Vec3,
    victim_distance_squared: f32,
    kill_self: bool,
    source: Option<DamageSourceFacts<Id>>,
    weapon: DamageHitWeaponFacts<Id>,
) -> DamageVictimHitPlan<Id> {
    let damage_direction = source.map_or(Vec3::ZERO, |source| victim_position - source.position);
    let shock_wave_vector = build_shock_wave_vector(damage_direction, weapon.shock_wave_amount);
    let mut amount = if victim_distance_squared <= weapon.primary_radius * weapon.primary_radius {
        weapon.primary_damage
    } else {
        weapon.secondary_damage
    };
    if kill_self {
        amount = HUGE_DAMAGE_AMOUNT;
    }
    DamageVictimHitPlan {
        victim_id,
        attributed_source_id: source
            .and_then(|source| source.projectile_launcher_id)
            .unwrap_or(weapon.source_id),
        source_player_mask: source.map_or(0, |source| source.controlling_player_mask),
        amount,
        kill_self,
        damage_direction,
        shock_wave_vector,
        shock_wave_radius: if weapon.shock_wave_amount > 0.0 {
            weapon.shock_wave_radius
        } else {
            0.0
        },
        shock_wave_taper_off: if weapon.shock_wave_amount > 0.0 {
            weapon.shock_wave_taper_off
        } else {
            0.0
        },
    }
}

/// Object.cpp:1811-1822 shock force. Eligibility (physics present, not
/// airborne, not projectile) remains a host object fact; this function owns
/// only the vector arithmetic that follows it. Taper is intentionally not
/// clamped: C++ uses the authored raw value.
pub fn evaluate_shockwave_force(
    shock_wave_vector: Vec3,
    shock_wave_amount: f32,
    shock_wave_radius: f32,
    shock_wave_taper_off: f32,
) -> Option<Vec3> {
    if shock_wave_amount <= 0.0 || shock_wave_radius <= 0.0 {
        return None;
    }
    let scalar = shock_wave_vector.length();
    let distance_from_center = (scalar / shock_wave_radius).min(1.0);
    let distance_taper = distance_from_center * (1.0 - shock_wave_taper_off);
    let shock_taper_mult = 1.0 - distance_taper;
    let mut force = shock_wave_vector.normalize_or_zero() * (shock_wave_amount * shock_taper_mult);
    force.z = force.length();
    Some(force)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entry_admission_preserves_cpp_order() {
        assert_eq!(
            admit_deal_damage_internal(true, false, true, false, false),
            DealDamageInternalAdmission::MissingSource
        );
        assert_eq!(
            admit_deal_damage_internal(false, true, false, false, false),
            DealDamageInternalAdmission::MissingDestination
        );
        assert_eq!(
            admit_deal_damage_internal(false, false, true, true, false),
            DealDamageInternalAdmission::ProjectileWeaponNotDetonation
        );
        assert_eq!(
            admit_deal_damage_internal(false, false, true, true, true),
            DealDamageInternalAdmission::Execute
        );
    }

    #[test]
    fn historic_wrapping_and_threshold_match_cpp() {
        assert!(!historic_sample_retained(8, 100, 92));
        assert!(historic_sample_retained(9, 100, 92));
        let samples = [HistoricDamageSample {
            frame: u32::MAX - 1,
            ground_x: 1.0,
            ground_y: 1.0,
        }];
        assert_eq!(
            evaluate_historic_bonus(true, 2, 8, 20.0, 1, 0.0, 0.0, samples),
            HistoricDamageDecision::FireBonusAndClear,
        );
        assert_eq!(
            evaluate_historic_bonus(false, 2, 8, 20.0, 1, 0.0, 0.0, samples),
            HistoricDamageDecision::Inactive,
        );
    }

    #[test]
    fn radius_gate_is_lazy_and_primary_bypasses_affects() {
        let mut queried = false;
        let admission = evaluate_radius_victim_admission(
            0,
            true,
            1u32,
            2u32,
            true,
            None,
            || {
                queried = true;
                true
            },
            || Relationship::Allies,
            || true,
            || Relationship::Allies,
        );
        assert_eq!(admission, RadiusVictimAdmission::Admit);
        assert!(!queried, "primary victim bypasses all affects facts");
    }

    #[test]
    fn radius_gate_short_circuits_similar_before_airborne_and_relationship() {
        let calls = std::cell::RefCell::new(Vec::new());
        let admission = evaluate_radius_victim_admission(
            WeaponAffectsMask::DOESNT_AFFECT_SIMILAR
                | WeaponAffectsMask::DOESNT_AFFECT_AIRBORNE
                | WeaponAffectsMask::ALLIES,
            true,
            1u32,
            2u32,
            false,
            None,
            || {
                calls.borrow_mut().push("template");
                true
            },
            || {
                calls.borrow_mut().push("source-rel");
                Relationship::Allies
            },
            || {
                calls.borrow_mut().push("airborne");
                false
            },
            || {
                calls.borrow_mut().push("victim-rel");
                Relationship::Allies
            },
        );
        assert_eq!(admission, RadiusVictimAdmission::Skip);
        assert_eq!(calls.borrow().as_slice(), ["template", "source-rel"]);
    }

    #[test]
    fn kills_self_precedes_self_skip_and_other_filters() {
        let admission = evaluate_radius_victim_admission(
            WeaponAffectsMask::KILLS_SELF,
            true,
            7u32,
            7u32,
            false,
            None,
            || true,
            || Relationship::Allies,
            || true,
            || Relationship::Neutral,
        );
        assert_eq!(admission, RadiusVictimAdmission::KillSelf);
    }

    #[test]
    fn cone_requires_source_and_uses_normalized_dot() {
        let source = Vec3::new(0.0, 0.0, 0.0);
        let facing = Vec3::new(1.0, 0.0, 0.0);
        assert!(radius_damage_cone_allows(
            0.5,
            Some(source),
            Some(facing),
            Vec3::new(10.0, 0.0, 0.0)
        ));
        assert!(!radius_damage_cone_allows(
            0.5,
            Some(source),
            Some(facing),
            Vec3::new(-10.0, 0.0, 0.0)
        ));
        assert!(!radius_damage_cone_allows(
            0.5,
            None,
            Some(facing),
            Vec3::new(10.0, 0.0, 0.0)
        ));
        assert!(radius_damage_cone_allows(
            std::f32::consts::PI,
            None,
            None,
            Vec3::ZERO
        ));
    }

    #[test]
    fn hit_plan_selects_band_then_kills_self_and_attributes_launcher() {
        let weapon = DamageHitWeaponFacts {
            source_id: 10u32,
            primary_damage: 30.0,
            secondary_damage: 5.0,
            primary_radius: 4.0,
            shock_wave_amount: 10.0,
            shock_wave_radius: 20.0,
            shock_wave_taper_off: 0.5,
        };
        let source = DamageSourceFacts {
            position: Vec3::ZERO,
            x_axis: Vec3::X,
            producer_id: None,
            controlling_player_mask: 0x40,
            projectile_launcher_id: Some(99u32),
        };
        let hit = build_damage_victim_hit(
            10,
            Vec3::new(3.0, 0.0, 0.0),
            9.0,
            true,
            Some(source),
            weapon,
        );
        assert_eq!(hit.amount, HUGE_DAMAGE_AMOUNT);
        assert_eq!(hit.attributed_source_id, 99);
        assert_eq!(hit.source_player_mask, 0x40);
        assert_eq!(hit.shock_wave_vector, Vec3::new(3.0, 0.0, 0.0));

        let far = build_damage_victim_hit(
            11,
            Vec3::new(5.0, 0.0, 0.0),
            25.0,
            false,
            Some(source),
            weapon,
        );
        assert_eq!(far.amount, 5.0);
    }

    #[test]
    fn zero_direction_shock_becomes_vertical_before_force() {
        let weapon = DamageHitWeaponFacts {
            source_id: 1u32,
            primary_damage: 1.0,
            secondary_damage: 1.0,
            primary_radius: 1.0,
            shock_wave_amount: 10.0,
            shock_wave_radius: 20.0,
            shock_wave_taper_off: 0.5,
        };
        let source = DamageSourceFacts {
            position: Vec3::ZERO,
            x_axis: Vec3::X,
            producer_id: None,
            controlling_player_mask: 0,
            projectile_launcher_id: None,
        };
        let hit = build_damage_victim_hit(2, Vec3::ZERO, 0.0, false, Some(source), weapon);
        assert_eq!(hit.shock_wave_vector, Vec3::Z);
        let force = evaluate_shockwave_force(
            hit.shock_wave_vector,
            weapon.shock_wave_amount,
            weapon.shock_wave_radius,
            weapon.shock_wave_taper_off,
        )
        .unwrap();
        assert!((force.z - force.length()).abs() < 0.0001);
        assert!(force.z > 0.0);
    }
}
