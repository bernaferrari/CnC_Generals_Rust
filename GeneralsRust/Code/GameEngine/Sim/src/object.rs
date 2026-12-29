//! Object status and experience identities used by simulation rules.

use std::fmt;

#[macro_use]
pub(crate) mod ini_parse;

pub mod ai;
pub mod ai_subclass_data;
pub mod animation_steering;
pub mod active_body;
pub mod auto_deposit_update;
pub mod auto_find_healing_update;
pub mod auto_heal_behavior;
pub mod base_regenerate_update;
pub mod battle_plan_update;
pub mod body;
pub mod body_damage;
pub mod bone_fx;
pub mod bridge_behavior;
pub mod bunker_buster_behavior;
pub mod cleanup_hazard_update;
pub mod collide_data;
pub mod collision_avoidance;
pub mod collision_geometry;
pub mod collision_weapon;
pub mod contain_data;
mod core;
pub use self::core::{
    DeathStatus, DisableDeadlines, DisableState, DisguiseTransition, EjectionProtection,
    ObjectCore, ObjectStatus, ParachuteState, PassengerOrders, PilotFindVehicleState, RappelState,
    ScriptStatus, SpyVisionStatus, UnmannedOwner, WeaponActivity,
};
pub mod countermeasures_behavior;
pub mod create_module_data;
pub mod damage_module;
pub mod demo_trap_update;
pub mod die_module_data;
pub mod die_name_data;
pub mod dock_module_data;
pub mod dumb_projectile_behavior;
pub mod dynamic_geometry_info_update;
pub mod dynamic_shroud;
pub mod dynamic_shroud_clearing_range_update;
pub mod emp_update;
pub mod fire_ocl_after_weapon_cooldown_update;
pub mod fire_weapon_update;
pub mod fire_weapon_when_damaged_behavior_new;
pub mod fire_weapon_when_dead_behavior;
pub mod firestorm_dynamic_geometry_info_update;
pub mod flight_deck_behavior;
pub mod float_update;
pub mod generate_minefield_behavior;
pub mod grant_stealth_behavior;
pub mod height_die_update;
pub mod hijacker_update;
pub mod hive_structure_body;
pub mod horde_update;
pub mod instant_death_behavior;
pub mod leaflet_drop_behavior;
pub mod prone_update;
mod geometry;
pub mod group_movement;
pub use geometry::{sphere_edge_distance_squared, GeometryInfo, GeometryShape, GeometryType};
mod ids;
pub mod lifetime;
pub mod veterancy;
pub mod locomotor;
pub use game_engine::common::ini::locomotor_definition;
pub mod locomotor_motion;
pub mod locomotor_set_upgrade;
pub mod minefield_behavior;
pub mod misc_update_data;
pub mod missile_ai_update;
pub mod missile_launcher_building_update;
pub mod mob_member_slaved_update;
mod movement;
pub mod neutron_blast_behavior;
pub mod neutron_missile_update;
pub mod ocl_update;
pub mod open_contain;
pub mod overcharge_behavior;
pub mod parking_place_behavior;
pub mod particle_uplink_cannon_update;
pub mod path_progression;
pub mod path_progression_xy;
pub mod pilot_find_vehicle_update;
pub mod point_defense_laser_update;
pub mod poisoned_behavior;
pub mod power_plant_rods;
pub use power_plant_rods::{PowerPlantRods, PowerPlantUpdateModuleData};
pub mod production_exit;
pub mod production_update;
pub mod production_update_behavior;
pub mod production_update_complete;
pub mod projectile_stream_update;
pub mod propaganda_tower_behavior;
pub mod radar_extension;
pub mod radius_decal_update;
pub mod railroad_guide_ai_update;
pub mod rebuild_hole_behavior;
pub mod rebuild_hole_expose_die;
pub mod proximity_updates;
mod roster;
pub mod slaved_update;
pub mod slow_death;
pub mod slow_death_data;
pub mod smart_bomb_target_homing_update;
pub mod soa;
pub use soa::{ObjectHotFlags, ObjectHotSnapshot, ObjectHotTable};
pub mod spawn_behavior;
pub mod spawn_point_production_exit;
pub mod special_ability_update;
pub mod special_power_data;
pub mod special_power_update;
pub mod spectre_gunship_deployment_update;
pub mod spectre_gunship_update;
pub mod stealth_update;
pub mod sticky_bomb_update;
pub mod structure_body;
pub mod structure_collapse_update;
pub mod structure_topple_update;
pub mod supply_warehouse_crippling_behavior;
pub mod surrender_contain_data;
pub mod tech_building_behavior;
pub mod tensile_formation_update;
pub mod topple_update;
pub mod transition_damage_fx;
pub mod transport_contain_data;
pub mod undead_body;
pub mod unpause_special_power_upgrade;
pub mod upgrade_module_data;
pub mod wave_guide_update;
pub mod weapon_bonus_update;
mod vision_spies;
pub use vision_spies::VisionSpies;
pub use generals_game_domain::body::BodyDamageType;
pub use generals_game_domain::object_status::ObjectShroudStatus;
pub use ids::ObjectIds;
pub use movement::{
    friend_ending_move_ordered, move_completion_enters_idle, Movement, MovementCompletionFacts,
};
pub use roster::{
    ActorHandle, CleanupStreamFlight, ConstructorLookupError, ConstructorLookupReceipt, GeneratedMinefield, ObjectIdentity, ObjectRoster,
    RosterEntry,
};

mod status_mask;
pub use status_mask::ObjectStatusMaskType;

/// Object status types (matching C++ ObjectStatusTypes)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum ObjectStatusTypes {
    None = 0,
    Destroyed,
    CanAttack,
    UnderConstruction,
    Unselectable,
    NoCollisions,
    NoAttack,
    AirborneTarget,
    Parachuting,
    Repulsor,
    Hijacked,
    Aflame,
    Burned,
    Wet,
    IsFiringWeapon,
    Braking,
    Stealthed,
    Detected,
    CanStealth,
    Sold,
    UndergoingRepair,
    Reconstructing,
    Masked,
    IsAttacking,
    IsUsingAbility,
    IsAimingWeapon,
    NoAttackFromAi,
    IgnoringStealth,
    IsCarBomb,
    DeckHeightOffset,
    Rider1,
    Rider2,
    Rider3,
    Rider4,
    Rider5,
    Rider6,
    Rider7,
    Rider8,
    FaerieFire,
    MissileKillingSelf,
    ReassignParking,
    BoobyTrapped,
    Immobile,
    Disguised,
    Deployed,
}

impl ObjectStatusTypes {
    /// Convert from a raw integer value, defaulting to `ObjectStatusTypes::None`.
    pub fn from_u32(value: u32) -> Self {
        match value {
            0 => ObjectStatusTypes::None,
            1 => ObjectStatusTypes::Destroyed,
            2 => ObjectStatusTypes::CanAttack,
            3 => ObjectStatusTypes::UnderConstruction,
            4 => ObjectStatusTypes::Unselectable,
            5 => ObjectStatusTypes::NoCollisions,
            6 => ObjectStatusTypes::NoAttack,
            7 => ObjectStatusTypes::AirborneTarget,
            8 => ObjectStatusTypes::Parachuting,
            9 => ObjectStatusTypes::Repulsor,
            10 => ObjectStatusTypes::Hijacked,
            11 => ObjectStatusTypes::Aflame,
            12 => ObjectStatusTypes::Burned,
            13 => ObjectStatusTypes::Wet,
            14 => ObjectStatusTypes::IsFiringWeapon,
            15 => ObjectStatusTypes::Braking,
            16 => ObjectStatusTypes::Stealthed,
            17 => ObjectStatusTypes::Detected,
            18 => ObjectStatusTypes::CanStealth,
            19 => ObjectStatusTypes::Sold,
            20 => ObjectStatusTypes::UndergoingRepair,
            21 => ObjectStatusTypes::Reconstructing,
            22 => ObjectStatusTypes::Masked,
            23 => ObjectStatusTypes::IsAttacking,
            24 => ObjectStatusTypes::IsUsingAbility,
            25 => ObjectStatusTypes::IsAimingWeapon,
            26 => ObjectStatusTypes::NoAttackFromAi,
            27 => ObjectStatusTypes::IgnoringStealth,
            28 => ObjectStatusTypes::IsCarBomb,
            29 => ObjectStatusTypes::DeckHeightOffset,
            30 => ObjectStatusTypes::Rider1,
            31 => ObjectStatusTypes::Rider2,
            32 => ObjectStatusTypes::Rider3,
            33 => ObjectStatusTypes::Rider4,
            34 => ObjectStatusTypes::Rider5,
            35 => ObjectStatusTypes::Rider6,
            36 => ObjectStatusTypes::Rider7,
            37 => ObjectStatusTypes::Rider8,
            38 => ObjectStatusTypes::FaerieFire,
            39 => ObjectStatusTypes::MissileKillingSelf,
            40 => ObjectStatusTypes::ReassignParking,
            41 => ObjectStatusTypes::BoobyTrapped,
            42 => ObjectStatusTypes::Immobile,
            43 => ObjectStatusTypes::Disguised,
            44 => ObjectStatusTypes::Deployed,
            _ => ObjectStatusTypes::None,
        }
    }

    // Legacy C++-style aliases used by in-progress ported call sites.
    pub const OBJECT_STATUS_IS_ATTACKING: ObjectStatusTypes = ObjectStatusTypes::IsAttacking;
}

/// Veterancy level (matching C++ VeterancyLevel)
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[repr(i32)]
pub enum VeterancyLevel {
    Rookie = 0,
    Veteran = 1,
    Elite = 2,
    Heroic = 3,
}

impl VeterancyLevel {
    /// C++ INI name for the unpromoted rank.
    #[allow(non_upper_case_globals)]
    pub const Regular: Self = Self::Rookie;

    pub fn saturating_add_levels(self, delta: i32) -> Self {
        let raw = self as i32;
        let min = VeterancyLevel::Rookie as i32;
        let max = VeterancyLevel::Heroic as i32;
        let clamped = (raw + delta).clamp(min, max);
        match clamped {
            0 => VeterancyLevel::Rookie,
            1 => VeterancyLevel::Veteran,
            2 => VeterancyLevel::Elite,
            _ => VeterancyLevel::Heroic,
        }
    }
}

impl fmt::Display for VeterancyLevel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let label = match self {
            VeterancyLevel::Rookie => "Regular",
            VeterancyLevel::Veteran => "Veteran",
            VeterancyLevel::Elite => "Elite",
            VeterancyLevel::Heroic => "Heroic",
        };
        write!(f, "{}", label)
    }
}

/// Status applied by a weapon, stored as the original single status ordinal.
#[derive(Debug, Clone, Copy)]
pub struct WeaponDamageStatus(u32);

impl WeaponDamageStatus {
    pub const fn bits(&self) -> u32 {
        self.0
    }

    pub const NONE: u32 = 0;

    pub fn new(status: u32) -> Self {
        Self(status)
    }
}

impl From<WeaponDamageStatus> for ObjectStatusTypes {
    fn from(value: WeaponDamageStatus) -> ObjectStatusTypes {
        ObjectStatusTypes::from_u32(value.0)
    }
}

impl From<ObjectStatusTypes> for WeaponDamageStatus {
    fn from(value: ObjectStatusTypes) -> Self {
        WeaponDamageStatus::new(value as u32)
    }
}
