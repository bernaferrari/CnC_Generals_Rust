//! Pure condition-bank projection shared by live camera queries and frozen Draw inputs.
use super::*;
use crate::game_logic::object::WeaponFireStatus;
use generals_sim::object::animation_steering::SteeringAnimation;
use generals_sim::weapon::WeaponSlotType;

pub(super) struct DrawConditionFacts {
    pub active_weapon_slot: WeaponSlotType,
    pub ai_state: crate::game_logic::AIState,
    pub airborne_target: bool,
    pub anim_steer_turn: SteeringAnimation,
    pub armed: bool,
    pub armor_crate_upgrade: u8,
    pub attacking: bool,
    pub back_crushed: bool,
    pub body_damage_state: u8,
    pub captured: bool,
    pub cell_is_cliff: bool,
    pub cell_is_underwater: bool,
    pub combat_cycle_rider: u8,
    pub construction_percent: f32,
    pub continuous_fire_coast_until_frame: u32,
    pub continuous_fire_level: u8,
    pub destroyed: bool,
    pub disguised: bool,
    pub dock_kind: crate::game_logic::DockKind,
    pub enemy_near: bool,
    pub front_crushed: bool,
    pub is_deployed: bool,
    pub is_firing_weapon: bool,
    pub is_aiming_weapon: bool,
    pub is_panicking: bool,
    pub is_structure: bool,
    pub is_surrendered: bool,
    pub is_unit: bool,
    pub jammed: bool,
    pub jet_slow_death_active: bool,
    pub logic_frame: u32,
    pub model_condition_bits: u128,
    pub moving: bool,
    pub moving_backwards: bool,
    pub object_type: PresentationObjectType,
    pub object_weather: i32,
    pub object_time: i32,
    pub occupant_count: u16,
    pub over_water: bool,
    pub parachute_open: bool,
    pub parachuting: bool,
    pub production_door_phase: u8,
    pub prone: bool,
    pub radar_active: bool,
    pub radar_extend_complete: bool,
    pub second_life: bool,
    pub shock_grounded_once: bool,
    pub shock_stun_frames: u32,
    pub stored_supplies: u32,
    pub structure_topple_matrix: Option<glam::Mat4>,
    pub topple_lean_radians: f32,
    pub under_construction: bool,
    pub user_1: bool,
    pub user_2: bool,
    pub using_ability: bool,
    pub weapon_fire_status: Option<WeaponFireStatus>,
    pub world_is_night: bool,
    pub world_is_snow: bool,
}

mod lifecycle_bits;
mod motion_and_containment_bits;
mod weapon_and_damage_bits;

impl DrawConditionFacts {
    fn fired_this_frame(&self) -> bool {
        use crate::game_logic::host_enum_table_residual::{
            MC_BIT_FIRING_A, MC_BIT_FIRING_B, MC_BIT_FIRING_C,
        };
        let bit = match self.active_weapon_slot {
            WeaponSlotType::Primary => MC_BIT_FIRING_A,
            WeaponSlotType::Secondary => MC_BIT_FIRING_B,
            WeaponSlotType::Tertiary => MC_BIT_FIRING_C,
        };
        self.model_condition_bits & (1u128 << bit) != 0
    }

    pub(super) fn bits(&self) -> u128 {
        let bits = self.motion_and_containment_bits(self.model_condition_bits);
        let bits = self.weapon_and_damage_bits(bits);
        self.lifecycle_bits(bits)
    }
}
