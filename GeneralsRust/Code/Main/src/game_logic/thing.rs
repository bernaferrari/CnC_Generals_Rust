use super::*;
use glam::{Mat4, Vec3};
use serde::{Deserialize, Serialize};

mod template_metadata;
pub(crate) use template_metadata::{PilotFindVehicleMetadata, RallyPointExitOwner};
pub(crate) use template_metadata::vary_pack_unpack_duration_ms;
pub use template_metadata::{
    CapturePowerKind, CashHackModuleMetadata, ChargePlantAbilityMetadata, ContainAdmission,
    ContainDeathRules,
    ContainModuleKind, ContainModuleMetadata, DeployStyleMetadata, DockKind,
    EjectPilotCreationList, EjectPilotDeathTypes, EjectPilotDieMetadata, EjectPilotExemptStatus,
    EjectPilotRequiredStatus, EjectPilotVeterancyLevels, FlightDeckMetadata,
    GrantUpgradeCreateMetadata, HackInternetAIUpdateMetadata, HackerDisableBuildingMetadata,
    HostArmorSet, HostGeometryInfo, HostGeometryType, OverchargeBehaviorMetadata,
    ParachuteContainMetadata, ParkingPlaceMetadata, PowerPlantUpdateMetadata,
    ProductionExitMetadata, ProductionExitStyle, RebuildHoleExposeDieMetadata,
    RiderChangeRiderMetadata, SpecialPowerModuleKind, SpecialPowerModuleMetadata,
    SupplyTruckMetadata, SupplyTruckState, VeterancyCrateCollideMetadata,
    VeterancyGainCreateMetadata, apply_pack_unpack_variation_ms, pack_unpack_variation_multiplier,
};

mod authored_modules;
mod template;
pub(crate) use template::BodyKind;
pub use template::{
    HordeUpdateRules, ModelConditionUpgradeRule, SubObjectsUpgradeRule, ThingTemplate,
    UpgradeMuxTriggers,
};
pub(crate) use template::{ReceivingClientTemplate, ReceivingDrawModels};
mod build_prerequisites;
pub(crate) use build_prerequisites::{PrerequisiteDefinitions, ProductionCounts};

/// Leftover Common ThingTemplate::getThreatValue when the factory is live.
fn leftover_template_threat_value(template_name: &str) -> Option<u16> {
    let guard = game_engine::common::thing::thing_factory::try_get_thing_factory()?;
    let factory = guard.as_ref()?;
    let tmpl = factory.find_effective_template(template_name)?;
    Some(tmpl.get_threat_value())
}

fn default_auto_choose_masks() -> [u32; 3] {
    // C++ WeaponTemplateSet::clear: m_autoChooseMask[i] = 0xffffffff
    [u32::MAX; 3]
}

/// C++ `WeaponTemplateSet::parseAutoChoose`: slot then CommandSourceMask bits.
fn parse_auto_choose_value(value: &str) -> Option<(u8, u32)> {
    let mut tokens = value.split_whitespace();
    let first = tokens.next()?;
    let slot = match first.to_ascii_uppercase().as_str() {
        "PRIMARY" => 0u8,
        "SECONDARY" => 1,
        "TERTIARY" => 2,
        _ => return None,
    };
    let mut mask = 0u32;
    for token in tokens {
        match token.to_ascii_uppercase().as_str() {
            "NONE" => {}
            "FROM_PLAYER" => mask |= 1 << 0,
            "FROM_SCRIPT" => mask |= 1 << 1,
            "FROM_AI" => mask |= 1 << 2,
            "FROM_DOZER" => mask |= 1 << 3,
            "DEFAULT_SWITCH_WEAPON" => mask |= 1 << 4,
            _ => {}
        }
    }
    Some((slot, mask))
}

pub use generals_sim::weapon::WeaponTrackerBind;

fn parse_ini_bool(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "yes" | "true" | "1"
    )
}

fn kind_of_from_preferred_token(token: &str) -> Option<KindOf> {
    match token.trim().to_ascii_uppercase().replace('-', "_").as_str() {
        "INFANTRY" => Some(KindOf::Infantry),
        "VEHICLE" => Some(KindOf::Vehicle),
        "AIRCRAFT" => Some(KindOf::Aircraft),
        "STRUCTURE" => Some(KindOf::Structure),
        "PROJECTILE" => Some(KindOf::Projectile),
        "BALLISTIC_MISSILE" => Some(KindOf::BallisticMissile),
        "SMALL_MISSILE" => Some(KindOf::SmallMissile),
        "MINE" => Some(KindOf::Mine),
        "DEMOTRAP" => Some(KindOf::DemoTrap),
        "PARACHUTE" => Some(KindOf::Parachute),
        _ => None,
    }
}

/// C++ `WeaponTemplateSet::parsePreferredAgainst`: first token is the slot.
fn parse_preferred_against_value(value: &str) -> Option<(u8, Vec<KindOf>)> {
    let mut tokens = value.split_whitespace();
    let first = tokens.next()?;
    let (slot, leftover) = match first.to_ascii_uppercase().as_str() {
        "PRIMARY" => (0u8, None),
        "SECONDARY" => (1, None),
        "TERTIARY" => (2, None),
        _ => (0, Some(first)),
    };
    let mut kinds = Vec::new();
    if let Some(token) = leftover {
        if let Some(kind) = kind_of_from_preferred_token(token) {
            kinds.push(kind);
        }
    }
    for token in tokens {
        if let Some(kind) = kind_of_from_preferred_token(token) {
            kinds.push(kind);
        }
    }
    if kinds.is_empty() {
        None
    } else {
        Some((slot, kinds))
    }
}

fn default_template_shroud_clearing_range() -> f32 {
    // C++ ThingTemplate m_shroudClearingRange default -1 → use VisionRange.
    -1.0
}

fn default_template_skill_point_values() -> [i32; 4] {
    [crate::game_logic::host_rank_ui_residual::USE_EXP_VALUE_FOR_SKILL_VALUE_RESIDUAL; 4]
}

fn default_template_shroud_reveal_to_all_range() -> f32 {
    // C++ ThingTemplate m_shroudRevealToAllRange default -1.
    -1.0
}

fn default_template_crushable_level() -> u8 {
    // C++ ThingTemplate.cpp:1024 m_crushableLevel = 255 (uncrushable).
    255
}

fn default_asset_scale() -> f32 {
    1.0
}

fn default_template_physics_mass() -> f32 {
    1.0
}

fn default_template_pitch_roll_yaw_factor() -> f32 {
    2.0
}

/// C++ DEFAULT_SHOCK_YAW (PhysicsUpdate.cpp:27).
fn default_template_shock_max_yaw() -> f32 {
    0.05
}

/// C++ DEFAULT_SHOCK_PITCH (PhysicsUpdate.cpp:28).
fn default_template_shock_max_pitch() -> f32 {
    0.025
}

/// C++ DEFAULT_SHOCK_ROLL (PhysicsUpdate.cpp:29).
fn default_template_shock_max_roll() -> f32 {
    0.025
}

fn default_template_forward_friction() -> f32 {
    0.15
}
fn default_template_lateral_friction() -> f32 {
    0.15
}
fn default_template_z_friction() -> f32 {
    0.8
}
fn default_template_allow_collide_force() -> bool {
    true
}
fn default_template_min_fall_speed() -> f32 {
    // Leftover height_to_speed(40) with retail Gravity -64/900 (~2.385).
    (2.0 * (64.0_f32 / 900.0) * 40.0).sqrt()
}
fn default_template_fall_height_damage_factor() -> f32 {
    1.0
}

#[cfg(test)]
#[path = "authored_weapon_range_tests.rs"]
mod authored_weapon_range_tests;

#[cfg(test)]
#[path = "thing/weapon_resolve_tests.rs"]
mod weapon_resolve_tests;

/// Base Thing class - common functionality for all game entities
#[derive(Debug, Serialize)]
pub struct Thing {
    pub template: ThingTemplate,
    pub geometry: GeometryInfo,
    pub transform: Mat4,

    // Cached values for performance
    cached_position: Vec3,
    cached_angle: f32,
    cached_dir_vector: Vec3,
    cache_valid: bool,
    /// Exact X/Z components used for the last matrix-derived yaw.
    #[serde(skip)]
    cached_yaw_facing: Option<[u32; 2]>,
}

impl Thing {
    pub fn new(template: ThingTemplate) -> Self {
        let geometry = template.geometry_info.to_host_geometry();
        let mut thing = Self {
            template,
            geometry,
            transform: Mat4::IDENTITY,
            cached_position: Vec3::ZERO,
            cached_angle: 0.0,
            cached_dir_vector: Vec3::X,
            cache_valid: false,
            cached_yaw_facing: None,
        };
        thing.update_cache();
        thing
    }

    pub fn get_template(&self) -> &ThingTemplate {
        &self.template
    }

    pub fn is_kind_of(&self, kind: KindOf) -> bool {
        self.template.is_kind_of(kind)
    }

    pub fn set_position(&mut self, position: Vec3) {
        // CPP Thing.cpp:145–161 preserves the complete rotation/scale basis.
        self.transform.w_axis = position.extend(1.0);
        self.refresh_position_cache();
    }

    pub fn set_orientation(&mut self, angle: f32) {
        // CPP stores normalizeAngle(angle), rather than extracting a second
        // rounded atan2 angle from the rotation matrix. Invalid input becomes
        // zero; reduce extreme finite values before the bounded Common loop.
        let matrix_angle = if angle.is_finite() { angle } else { 0.0 };
        let bounded_angle = if matrix_angle.abs() <= 8.0 * std::f32::consts::TAU {
            matrix_angle
        } else {
            matrix_angle % std::f32::consts::TAU
        };
        let cached_angle = game_engine::common::system::game_common::normalize_angle(bounded_angle);
        self.transform = Mat4::from_translation(self.transform.w_axis.truncate())
            * Mat4::from_rotation_y(matrix_angle);
        self.refresh_cache_given_angle(cached_angle);
    }

    #[inline]
    pub fn get_position(&self) -> Vec3 {
        self.cached_position
    }

    #[inline]
    pub fn get_orientation(&self) -> f32 {
        self.cached_angle
    }

    pub fn get_direction_vector(&self) -> Vec3 {
        self.cached_dir_vector
    }

    pub fn set_transform_matrix(&mut self, transform: Mat4) {
        self.transform = transform;
        self.update_cache();
    }

    /// Snapshot restores the matrix and the independently persisted cached
    /// angle; deriving it with atan2 loses exact normalized boundary values.
    pub(crate) fn restore_transform_and_orientation(&mut self, transform: Mat4, angle: f32) {
        self.transform = transform;
        self.refresh_cache_given_angle(angle);
    }

    pub fn get_transform_matrix(&self) -> Mat4 {
        self.transform
    }

    fn update_cache(&mut self) {
        // setTransformMatrix and raw serde restoration derive yaw from the
        // facing matrix; they do not carry a caller-supplied cached angle.
        let forward = self.transform.x_axis.truncate();
        // Compare bits so signed zero keeps its original atan2 quadrant.
        let facing = [forward.x.to_bits(), forward.z.to_bits()];
        if self.cached_yaw_facing == Some(facing) {
            self.refresh_position_cache();
        } else {
            self.refresh_cache_given_angle((-forward.z).atan2(forward.x));
            self.cached_yaw_facing = Some(facing);
        }
    }

    fn refresh_cache_given_angle(&mut self, angle: f32) {
        self.cached_angle = angle;
        self.cached_dir_vector = Vec3::new(angle.cos(), 0.0, -angle.sin());
        self.cached_yaw_facing = None;
        self.refresh_position_cache();
    }

    fn refresh_position_cache(&mut self) {
        self.cached_position = self.transform.w_axis.truncate();
        self.geometry.position = self.cached_position;
        self.geometry.rotation = self.cached_angle;
        self.cache_valid = true;
    }

    pub fn transform_point(&self, point: Vec3) -> Vec3 {
        (self.transform * point.extend(1.0)).truncate()
    }

    pub fn get_distance_to(&self, other: &Thing) -> f32 {
        self.cached_position.distance(other.cached_position)
    }

    pub fn get_distance_to_position(&self, position: Vec3) -> f32 {
        self.cached_position.distance(position)
    }

    pub fn is_within_range(&self, other: &Thing, range: f32) -> bool {
        self.get_distance_to(other) <= range
    }

    pub fn get_bounds(&self) -> (Vec3, Vec3) {
        let half_size = Vec3::splat(self.geometry.radius);
        (
            self.cached_position - half_size,
            self.cached_position + half_size,
        )
    }

    pub fn intersects_bounds(&self, other: &Thing) -> bool {
        let (min_a, max_a) = self.get_bounds();
        let (min_b, max_b) = other.get_bounds();

        max_a.x >= min_b.x
            && min_a.x <= max_b.x
            && max_a.y >= min_b.y
            && min_a.y <= max_b.y
            && max_a.z >= min_b.z
            && min_a.z <= max_b.z
    }
}

impl Clone for Thing {
    fn clone(&self) -> Self {
        Self {
            template: self.template.clone(),
            geometry: self.geometry.clone(),
            transform: self.transform,
            cached_position: self.cached_position,
            cached_angle: self.cached_angle,
            cached_dir_vector: self.cached_dir_vector,
            cache_valid: self.cache_valid,
            cached_yaw_facing: self.cached_yaw_facing,
        }
    }
}

#[path = "thing/pose_persist.rs"]
mod pose_persist;

#[cfg(test)]
#[path = "thing/pose_angle_tests.rs"]
mod pose_angle_tests;
