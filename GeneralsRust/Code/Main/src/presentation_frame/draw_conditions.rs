//! Pure condition-bank projection shared by live camera queries and frozen Draw inputs.
use super::*;
use crate::game_logic::object::WeaponFireStatus;
use generals_sim::object::animation_steering::SteeringAnimation;
use generals_sim::weapon::WeaponSlotType;

/// Model selection state shared by immediate object queries and frozen mesh draws.
/// Snapshot ordinals are decoded when the draw is prepared.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrawConditionFacts {
    pub active_weapon_slot: WeaponSlotType,
    pub ai_state: crate::game_logic::AIState,
    pub airborne_target: bool,
    pub anim_steer_turn: SteeringAnimation,
    pub armor_crate_upgrade: u8,
    pub attacking: bool,
    pub back_crushed: bool,
    pub body_damage_state: u8,
    pub captured: bool,
    pub cell_is_underwater: bool,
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
    pub topple_lean_radians: f32,
    pub under_construction: bool,
    pub user_1: bool,
    pub user_2: bool,
    pub using_ability: bool,
    pub weapon_fire_status: Option<WeaponFireStatus>,
    /// Keeps its own model whatever its health. Enhanced shows the damage of a
    /// living building hit by hit instead of changing the whole model at once.
    pub(crate) enhanced_models: bool,
    pub world_is_night: bool,
    pub world_is_snow: bool,
}

mod lifecycle_bits;
mod motion_and_containment_bits;
mod weapon_and_damage_bits;

/// Clear the mutually exclusive weapon pose without touching locomotion,
/// lifecycle, damage, or other presentation state.
pub(super) fn without_infantry_weapon_pose(bits: u128) -> u128 {
    use crate::game_logic::host_enum_table_residual::{
        MC_BIT_PREATTACK_A, MC_BIT_RELOADING_C, using_weapon_a_model_bit, using_weapon_b_model_bit,
        using_weapon_c_model_bit,
    };
    // The three contiguous four-phase weapon banks in ModelConditionFlags.
    const PHASES: u128 = (1u128 << (MC_BIT_RELOADING_C + 1)) - (1u128 << MC_BIT_PREATTACK_A);
    let weapon = PHASES
        | (1u128 << using_weapon_a_model_bit())
        | (1u128 << using_weapon_b_model_bit())
        | (1u128 << using_weapon_c_model_bit());
    bits & !weapon
}

pub(super) fn infantry_firing_pose(bits: u128, slot: WeaponSlotType) -> u128 {
    use crate::game_logic::host_enum_table_residual::{
        MC_BIT_FIRING_A, MC_BIT_FIRING_B, MC_BIT_FIRING_C, using_weapon_a_model_bit,
        using_weapon_b_model_bit, using_weapon_c_model_bit,
    };
    let (fire, using) = match slot {
        WeaponSlotType::Primary => (MC_BIT_FIRING_A, using_weapon_a_model_bit()),
        WeaponSlotType::Secondary => (MC_BIT_FIRING_B, using_weapon_b_model_bit()),
        WeaponSlotType::Tertiary => (MC_BIT_FIRING_C, using_weapon_c_model_bit()),
    };
    without_infantry_weapon_pose(bits) | (1u128 << fire) | (1u128 << using)
}

/// A fatal hit can arrive in the same tick as a discharge. Leave the simulation's
/// shot and the authored flail, bounce and crush states intact, but never let a
/// live weapon clip outrank the fall in either model lookup.
pub(super) fn infantry_death_pose(bits: u128) -> u128 {
    use crate::game_logic::host_enum_table_residual::{
        MC_BIT_ATTACKING, MC_BIT_DYING, MC_BIT_MOVING,
    };
    let live = (1u128 << MC_BIT_ATTACKING) | (1u128 << MC_BIT_MOVING);
    (without_infantry_weapon_pose(bits) & !live) | (1u128 << MC_BIT_DYING)
}

impl DrawConditionFacts {
    /// The serialized presentation row stays flat for save and replay compatibility.
    /// Model selection uses typed values from this point on.
    pub(super) fn from_snapshot(ro: &RenderableObjectData) -> Self {
        Self {
            active_weapon_slot: WeaponSlotType::from_u32(u32::from(ro.weapon.active_weapon_slot))
                .unwrap_or(WeaponSlotType::Primary),
            ai_state: crate::game_logic::AIState::from_ordinal(ro.orders.ai_state_ordinal),
            airborne_target: ro.orders.airborne_target,
            anim_steer_turn: SteeringAnimation::from_ordinal(ro.motion.anim_steer_turn),
            armor_crate_upgrade: ro.weapon.set.armor_crate_upgrade,
            attacking: ro.weapon.attacking,
            back_crushed: ro.damage.back_crushed,
            body_damage_state: ro.damage.body_damage_state,
            captured: ro.capture.captured,
            cell_is_underwater: ro.terrain.cell_is_underwater,
            construction_percent: ro.construction.construction_percent,
            continuous_fire_coast_until_frame: ro.weapon.bonuses.continuous_fire_coast_until_frame,
            continuous_fire_level: ro.weapon.bonuses.continuous_fire_level,
            destroyed: ro.destroyed,
            disguised: ro.stealth.disguised,
            dock_kind: ro.supply.dock_kind,
            enemy_near: ro.visual.enemy_near,
            front_crushed: ro.damage.front_crushed,
            is_deployed: ro.orders.is_deployed,
            is_firing_weapon: ro.weapon.is_firing_weapon,
            is_aiming_weapon: ro.weapon.is_aiming_weapon,
            is_panicking: ro.orders.is_panicking,
            is_structure: ro.is_structure,
            is_surrendered: ro.orders.is_surrendered,
            is_unit: ro.is_unit,
            jammed: ro.weapon.weapons_jammed,
            jet_slow_death_active: ro.motion.collapse.jet_slow_death_active,
            logic_frame: 0,
            model_condition_bits: ro.visual.model_condition_bits,
            moving: ro.motion.moving,
            object_type: ro.commands.object_type,
            object_weather: ro.visual.object_weather,
            object_time: ro.visual.object_time,
            occupant_count: ro.occupants.occupant_count,
            over_water: ro.terrain.over_water,
            parachute_open: ro.motion.parachute_open,
            parachuting: ro.motion.parachuting,
            production_door_phase: ro.production.door_phase,
            prone: ro.motion.prone,
            radar_active: ro.vision.radar_active,
            radar_extend_complete: ro.vision.radar_extend_complete,
            second_life: ro.damage.second_life,
            shock_grounded_once: ro.motion.shock.grounded_once,
            shock_stun_frames: ro.motion.shock.stun_frames,
            stored_supplies: ro
                .supply.authored_carried_boxes
                .map_or(ro.supply.stored_supplies, |boxes| boxes.max(0) as u32),
            topple_lean_radians: ro.motion.collapse.lean_radians,
            under_construction: ro.construction.under_construction,
            user_1: ro.visual.user_1,
            user_2: ro.visual.user_2,
            using_ability: ro.orders.using_ability,
            weapon_fire_status: WeaponFireStatus::from_ordinal(ro.weapon.fire_status),
            enhanced_models: ro.motion.stride_from_speed,
            world_is_night: false,
            world_is_snow: false,
        }
    }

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
        let bits = self.lifecycle_bits(bits);
        if self.destroyed && matches!(self.object_type, PresentationObjectType::Infantry) {
            infantry_death_pose(bits)
        } else if matches!(self.object_type, PresentationObjectType::Infantry) && self.moving {
            without_infantry_weapon_pose(bits)
        } else if matches!(self.object_type, PresentationObjectType::Infantry)
            && self.fired_this_frame()
        {
            infantry_firing_pose(bits, self.active_weapon_slot)
        } else {
            bits
        }
    }
}
