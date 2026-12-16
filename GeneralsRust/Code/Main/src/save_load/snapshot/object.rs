//! Typed records for object snapshots.

use super::{DozerTaskModuleSnapshot, object_lifecycle::ObjectLifecycleSnapshot};
use crate::game_logic::{
    AIState, Experience, GeometryInfo, GuardMode, HackerDisableChannelState, Health, Movement,
    ObjectId, SupplyTruckState, Team, Weapon, WeaponFireStatus, WeaponLockType,
};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Persisted mutable cursor for one concrete PRIMARY/SECONDARY/TERTIARY
/// WeaponSet slot.
///
/// Authored `ShotsPerBarrel`, validated draw barrel count, and the active
/// weapon-source cache deliberately stay runtime data. They are rebuilt from
/// the restored Thing/WeaponSet before these two cursor values are staged.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeaponBarrelStateSnapshot {
    pub current_barrel: u8,
    /// Zero means the cursor has not started and uses the authored cadence.
    pub shots_left_on_barrel: u32,
}

/// A weapon installed in a concrete WeaponSet slot, with its mutable cursor.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WeaponSlotSnapshot {
    pub weapon: Weapon,
    pub barrel: WeaponBarrelStateSnapshot,
}

/// Supply behavior state, signed box counts, and generic supply units.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SupplyRuntimeSnapshot {
    pub preferred_dock_id: Option<ObjectId>,
    pub supply_center_spawn_behavior_fired: bool,
    pub supply_truck_state: SupplyTruckState,
    pub supply_truck_force_pending: bool,
    pub supply_truck_next_dock_action_frame: u32,
    pub warehouse_boxes: i32,
    pub stored_supply_boxes: i32,
    pub generic_stored_supplies: u32,
}

/// C++ `AIUpdateInterface::xfer` (`AIUpdate.cpp:5015-5019`) guard anchors.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ObjectGuardSnapshot {
    pub guard_position: Option<Vec3>,
    pub guard_target: Option<ObjectId>,
    pub guard_radius: f32,
    pub guard_mode: GuardMode,
}

impl Default for ObjectGuardSnapshot {
    fn default() -> Self {
        Self {
            guard_position: None,
            guard_target: None,
            guard_radius: 0.0,
            guard_mode: GuardMode::Normal,
        }
    }
}

/// C++ `Object::xfer` sole-heal / contain-frame / original team / formation / decal residuals.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ObjectPersistTail {
    pub sole_healing_benefactor: Option<ObjectId>,
    pub sole_healing_benefactor_expiration_frame: u32,
    pub contained_by_frame: Option<u32>,
    pub original_team: Option<Team>,
    pub original_garrison_player_id: Option<u32>,
    pub formation_id: u32,
    pub formation_offset: [f32; 2],
    pub stealth_opacity: f32,
    pub terrain_decal_type: u8,
    pub terrain_decal_size: f32,
}

/// C++ `Object::xfer` per-area trigger slot (`entered` / `exited` / `isInside`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ObjectTriggerSlotSnapshot {
    pub trigger_id: i32,
    pub trigger_name: String,
    pub is_inside: bool,
    pub entered: bool,
    pub exited: bool,
}

/// C++ `Object::xfer` trigger housekeeping for one object.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ObjectTriggerSnapshot {
    pub i_x: i32,
    pub i_y: i32,
    pub entered_or_exited_frame: u32,
    pub slots: Vec<ObjectTriggerSlotSnapshot>,
}

/// C++ `StealthUpdate::xfer` disguise persist (`StealthUpdate.cpp:1141-1177`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ObjectDisguiseSnapshot {
    pub disguise_as_template: String,
    pub disguise_as_team: u8,
    pub disguise_as_player_id: Option<u32>,
    pub disguise_pending_template: String,
    pub disguise_pending_team: u8,
    pub disguise_pending_player_id: Option<u32>,
    pub disguised: bool,
    pub disguise_transition_frames: u32,
    pub disguise_transitioning_to: bool,
    pub disguise_halfpoint_reached: bool,
}

/// C++ `ActiveBody::m_currentSubdualDamage` + `SubdualDamageHelper::m_healingStepCountdown`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ObjectSubdualSnapshot {
    pub current_subdual_damage: f32,
    pub healing_step_countdown: u32,
}

/// C++ `MobMemberSlavedUpdate::xfer` per-object continuation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MobMemberSnapshot {
    pub slaver: Option<ObjectId>,
    pub self_tasking: bool,
    pub state: generals_sim::object::mob_member_slaved_update::MobMemberSlavedUpdateState,
}

/// Complete object state snapshot
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ObjectSnapshot {
    pub id: ObjectId,
    pub instance_name: String,
    pub template_name: String,
    pub team: Team,
    pub owner_player_id: Option<u32>,
    /// C++ Object::m_producerID, retained even after the producer is destroyed.
    pub producer_id: Option<ObjectId>,
    /// C++ Object::m_builderID.
    pub builder_id: Option<ObjectId>,

    // Physical state
    pub geometry: GeometryInfo,
    pub status: ObjectStatusSnapshot,
    pub stealth: super::object_stealth::ObjectStealthSnapshot,
    pub lifecycle: Box<ObjectLifecycleSnapshot>,
    pub(crate) native_die: super::native_die_persist::NativeDieObjectSnapshot,
    pub spawn_behavior: Option<Box<super::SpawnBehaviorSnapshot>>,
    pub health: Health,
    pub movement: Movement,

    // Gameplay state
    pub experience: Experience,
    /// C++ `ExperienceTracker::xfer` `m_experienceSink` + `m_experienceScalar`.
    pub experience_sink: Option<ObjectId>,
    pub experience_scalar: f32,
    /// Primary, secondary, and tertiary. Empty slots carry no weapon state.
    pub weapons: [Option<WeaponSlotSnapshot>; 3],
    pub contained_objects: Vec<ObjectId>,
    pub container_object: Option<ObjectId>,
    pub target: Option<ObjectId>,
    pub target_location: Option<Vec3>,
    pub guard: ObjectGuardSnapshot,
    pub supply: SupplyRuntimeSnapshot,

    // Typed per-object module continuations
    pub modules: ObjectModulesSnapshot,

    // Special object-specific data
    pub object_type: ObjectTypeSnapshot,

    /// Live C++ `SpecialAbilityUpdate` state for a parsed Hacker Disable Building channel.
    pub hacker_disable_channel: Option<HackerDisableChannelState>,

    /// Last normalized accepted-discharge marker. A zero sequence is the
    /// sole unseen sentinel; slot/barrel/frame are meaningful only then.
    pub last_weapon_discharge_sequence: u64,
    pub last_weapon_discharge_slot: u8,
    pub last_weapon_discharge_barrel: u8,
    pub last_weapon_discharge_frame: u32,

    /// Source-keyed C++ FireWeaponWhenDamaged/Dead behavior runtime.
    pub temporary_weapon_runtime:
        Option<generals_sim::weapon::temporary::TemporaryWeaponRuntimeBundle>,

    /// C++ `TempWeaponBonusHelper::xfer` active flag, 1..=3 tier, expiry frame.
    pub weapon_bonus_frenzy: bool,
    pub weapon_bonus_frenzy_level: u8,
    pub weapon_bonus_frenzy_until_frame: u32,

    /// Retained target-condition edge for owned weapon bonus callbacks.
    pub weapon_bonus_target_faerie_fire: bool,
    /// Explicit applied garrison bonus, independent of containment references.
    pub weapon_bonus_garrisoned: bool,
    /// CountermeasuresBehavior timers, magazine, and live flare identities.
    pub aircraft_countermeasures: Option<generals_sim::combat::countermeasures::AircraftCountermeasures>,
    /// Pickup continuation for a crate registered with the simulation.
    pub money_crate: Option<generals_sim::money_crate::HostMoneyCrateEntry>,
    pub production_door: Option<ProductionDoorContinuation>,
    pub stealth_detector: Option<StealthDetectorContinuation>,
    /// PointDefenseLaserUpdate continuations in authored module order.
    pub point_defense: Vec<generals_sim::combat::point_defense::PointDefenseState>,
    /// LifetimeUpdate deadline for an admitted laser beam.
    pub laser_beam: Option<generals_sim::combat::laser_beam::LaserBeamLifetime>,
    /// Scripted transport movement and pending unload on this Object.
    pub transport_movement: Option<super::TransportMovementSnapshot>,

    /// C++ `OverchargeBehavior::xfer` active flag.
    pub overcharge_enabled: bool,
    /// C++ `Object::xfer` vision-spy reference counts.
    pub vision_spies: Option<generals_sim::object::VisionSpies>,
    /// C++ `Object::xfer` sole-heal / contain-frame / original team / formation / decal residuals.
    pub persist_tail: Option<ObjectPersistTail>,
    /// C++ `Object::xfer` trigger-area slots.
    pub triggers: Option<ObjectTriggerSnapshot>,
    /// C++ `Object::xfer` `m_commandSetStringOverride`.
    pub command_set_override: Option<String>,
    /// C++ `StealthUpdate::xfer` disguise state.
    pub disguise: Option<ObjectDisguiseSnapshot>,
    /// C++ `Weapon::xfer` leech-range latches for primary/secondary/tertiary slots.
    pub leech_range_active: [bool; 3],
    /// C++ `PowerPlantUpdate::xfer` rod extend continuation.
    pub power_plant_rods: Option<generals_sim::object::PowerPlantRods>,
    /// C++ `ActiveBody` / `SubdualDamageHelper` subdual pool and heal countdown.
    pub subdual: Option<ObjectSubdualSnapshot>,
    /// C++ `RebuildHoleBehavior::xfer` crater reconstruction state.
    pub rebuild_hole: Option<generals_sim::rebuild_hole::RebuildHoleState>,
    /// C++ `MobMemberSlavedUpdate::xfer` per-member slaved update state.
    pub mob_member: Option<MobMemberSnapshot>,
    /// Instance-selected W3D debris model/animation state. The selection is
    /// generated by ObjectCreationList debris creation and is required to
    /// restore the same visible chunk after a mid-collapse save.
    pub debris_draw: Option<crate::game_logic::object::visual::DebrisDrawState>,
}

/// Mutable ProductionUpdate door phases and construction model condition deadline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProductionDoorContinuation {
    pub doors: generals_sim::production::ProductionDoorState,
    pub construction_complete_clear_frame: u32,
}

/// Mutable StealthDetectorUpdate settings and its next scan deadline.
/// The receiving detector keeps its authored KindOf filters.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct StealthDetectorContinuation {
    pub enabled: bool,
    pub range: f32,
    pub rate_frames: u32,
    pub next_scan_frame: u32,
}

impl ObjectSnapshot {
    pub(super) fn validate_module_continuations(&self) -> crate::save_load::SaveLoadResult<()> {
        use crate::save_load::SaveLoadError;
        self.stealth.validate()?;
        self.lifecycle.weapon_set.validate()?;
        self.lifecycle.validate_ability_state()?;
        if self.lifecycle.native_lifecycle.as_ref().is_some_and(|runtime| !runtime.validate()) {
            return Err(SaveLoadError::Corrupted(format!(
                "invalid lifecycle runtime for object {}", self.id
            )));
        }
        if self.point_defense.iter().any(|module| module.target == Some(ObjectId(0))) {
            return Err(SaveLoadError::Corrupted(format!(
                "invalid point-defense target for object {}",
                self.id.0
            )));
        }
        if let Some(saved) = self.production_door {
            if usize::from(saved.doors.active_index) >= saved.doors.phases.len() {
                return Err(SaveLoadError::Corrupted("invalid production-door active index".into()));
            }
            if saved.doors.phases.iter().any(|phase| !matches!(phase, 0 | 1 | 2 | 4)) {
                return Err(SaveLoadError::Corrupted("invalid production-door phase".into()));
            }
        }
        if let Some(saved) = self.stealth_detector {
            if !saved.range.is_finite() || saved.range < 0.0 {
                return Err(SaveLoadError::Corrupted("invalid stealth-detector range".into()));
            }
        }
        if let Some(subdual) = self.subdual {
            if !subdual.current_subdual_damage.is_finite() {
                return Err(SaveLoadError::Corrupted(format!(
                    "non-finite subdual damage for object {}",
                    self.id
                )));
            }
        }
        if let Some(hole) = &self.rebuild_hole {
            if hole.spawner_id.is_some_and(|id| id.0 == 0)
                || hole.worker_id.is_some_and(|id| id.0 == 0)
                || hole.reconstructing_id.is_some_and(|id| id.0 == 0)
            {
                return Err(SaveLoadError::Corrupted(format!(
                    "invalid rebuild-hole object reference for object {}",
                    self.id
                )));
            }
        }
        if let Some(mob) = &self.mob_member {
            if !(0..=20).contains(&mob.state.frames_to_wait)
                || !(0.0..=1.0).contains(&mob.state.squirrelliness_ratio())
                || !mob
                    .state
                    .personal_color_bits
                    .iter()
                    .all(|&channel| (0.0..=1.0).contains(&f32::from_bits(channel)))
            {
                return Err(SaveLoadError::Corrupted(format!(
                    "invalid mob member continuation for object {}",
                    self.id
                )));
            }
        }
        Ok(())
    }
}

/// Object status snapshot
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ObjectStatusSnapshot {
    pub ai_state: AIState,
    pub destroyed: bool,
    pub under_construction: bool,
    pub sold: bool,
    pub reconstructing: bool,
    /// Whether construction has already registered its power change.
    pub construction_power_admitted: bool,
    pub selected: bool,
    pub moving: bool,
    pub attacking: bool,
    pub airborne_target: bool,
    pub stealthed: bool,
    /// C++ OBJECT_STATUS_DETECTED residual.
    pub detected: bool,
    pub garrisoned: bool,
    pub being_repaired: bool,
    pub on_fire: bool,
    pub poisoned: bool,
    pub radar_jammed: bool,
    pub disabled_underpowered: bool,
    pub disabled_underpowered_until_frame: u32,
    pub disabled_default: bool,
    pub disabled_freefall: bool,
    pub disabled_awestruck: bool,
    pub disabled_awestruck_until_frame: u32,
    pub disabled_brainwashed: bool,
    pub disabled_brainwashed_until_frame: u32,
    /// C++ DISABLED_UNMANNED residual (Jarmen Kell kill-pilot).
    pub disabled_unmanned: bool,
    /// C++ DISABLED_HACKED residual (Black Lotus DisableVehicleHack).
    pub disabled_hacked: bool,
    /// Absolute host logic frame when DISABLED_HACKED expires (0 = inactive).
    pub disabled_hacked_until_frame: u32,
    /// C++ DISABLED_EMP residual (EMPUpdate / SuperweaponEMPPulse).
    pub disabled_emp: bool,
    /// Absolute host logic frame when DISABLED_EMP expires (0 = inactive).
    pub disabled_emp_until_frame: u32,
    /// Host ECM tank / jammer residual: weapons cannot fire in jam radius.
    pub weapons_jammed: bool,
    /// C++ DISABLED_SUBDUED residual (Microwave structure cook).
    pub disabled_subdued: bool,
    /// C++ OBJECT_STATUS_IS_CARBOMB residual.
    pub is_carbomb: bool,
    /// C++ OBJECT_STATUS_HIJACKED residual.
    pub hijacked: bool,
    /// Active concrete WeaponSet slot (`0` primary, `1` secondary, `2` tertiary).
    pub active_weapon_slot: u8,
    /// C++ WeaponSet lock mode.
    pub weapon_lock_type: WeaponLockType,
    /// Concrete slot guarded by `weapon_lock_type`.
    pub weapon_lock_slot: u8,
    /// CamoNetting / Camouflage `StealthLookType` ordinal (`Drawable::m_stealthLook`).
    pub camo_stealth_look: u8,
    /// C++ OBJECT_STATUS_UNSELECTABLE (`Object.cpp` named m_status bits).
    pub unselectable: bool,
    /// C++ OBJECT_STATUS_DEPLOYED (DeployStyle pack/unpack).
    pub deployed: bool,
    /// Propagated disable mask and its deadline, independent of the script bit.
    pub disabled_script_disabled: bool,
    pub disabled_script_disabled_until_frame: u32,
    pub script_status_disabled: bool,
    pub disabled_script_underpowered: bool,
    pub disabled_script_underpowered_until_frame: u32,
    pub script_status_underpowered: bool,
    /// C++ OBJECT_STATUS_SCRIPT_UNSELLABLE (`ObjectScriptStatusBits.h`).
    pub script_unsellable: bool,
    /// C++ OBJECT_STATUS_SCRIPT_UNSTEALTHED (`ObjectScriptStatusBits.h`).
    pub script_unstealthed: bool,
    /// C++ DISABLED_PARALYZED residual (BattlePlanChangeParalyzeTime).
    pub disabled_paralyzed: bool,
    /// Absolute host logic frame when DISABLED_PARALYZED expires (0 = inactive).
    pub disabled_paralyzed_until_frame: u32,
    /// C++ SpyVisionUpdate::m_disabledUntilFrame (Internet Center sabotage).
    pub spy_vision_disabled_until_frame: u32,
    /// C++ SpyVisionUpdate::m_resetTimersNextUpdate.
    pub spy_vision_reset_timers: bool,
    /// C++ SpyVisionUpdate self-powered Hack II next wake (`m_deactivateFrame` + interval).
    pub spy_vision_hack_two_wake_frame: u32,
    /// C++ OBJECT_STATUS_PARACHUTING residual.
    pub parachuting: bool,
    /// AmericaParachute OpenClose residual (`ParachuteContain::m_opened`).
    pub parachute_open: bool,
    /// C++ ParachuteContain::m_startZ (OpenDist freefall origin).
    pub parachute_start_height: f32,
    /// C++ ParachuteContain `m_pitch` / `m_roll` / rates while chute open.
    pub parachute_pitch: f32,
    pub parachute_roll: f32,
    pub parachute_pitch_rate: f32,
    pub parachute_roll_rate: f32,
    /// C++ ParachuteContain::m_landingOverride.
    pub parachute_landing_override: Option<Vec3>,
    /// C++ ParachuteContain::m_isLandingOverrideSet.
    pub parachute_landing_override_set: bool,
    /// C++ OBJECT_STATUS_FAERIE_FIRE residual (Avenger paint).
    pub faerie_fire: bool,
    /// C++ StatusDamageHelper::m_frameToHeal (absolute expiry frame).
    pub faerie_fire_until_frame: u32,
    /// C++ StatusDamageHelper::m_statusToHeal ("" = none).
    pub status_damage_tracked: String,
    /// C++ StatusDamageHelper::m_frameToHeal for the tracked status.
    pub status_damage_heal_frame: u32,
    /// C++ DISABLED_HELD (`Object.cpp:4150` disabled mask). Script NAMED_SET_HELD.
    pub disabled_held: bool,
    pub disabled_held_until_frame: u32,
}

impl Default for ObjectStatusSnapshot {
    fn default() -> Self {
        Self {
            ai_state: AIState::Idle,
            destroyed: false,
            under_construction: false,
            sold: false,
            reconstructing: false,
            construction_power_admitted: false,
            selected: false,
            moving: false,
            attacking: false,
            airborne_target: false,
            stealthed: false,
            detected: false,
            garrisoned: false,
            being_repaired: false,
            on_fire: false,
            poisoned: false,
            radar_jammed: false,
            disabled_underpowered: false,
            disabled_underpowered_until_frame: 0,
            disabled_default: false,
            disabled_freefall: false,
            disabled_awestruck: false,
            disabled_awestruck_until_frame: 0,
            disabled_brainwashed: false,
            disabled_brainwashed_until_frame: 0,
            disabled_unmanned: false,
            disabled_hacked: false,
            disabled_hacked_until_frame: 0,
            disabled_emp: false,
            disabled_emp_until_frame: 0,
            weapons_jammed: false,
            disabled_subdued: false,
            is_carbomb: false,
            hijacked: false,
            active_weapon_slot: 0,
            weapon_lock_type: WeaponLockType::NotLocked,
            weapon_lock_slot: 0,
            camo_stealth_look: 0,
            unselectable: false,
            deployed: false,
            disabled_script_disabled: false,
            disabled_script_disabled_until_frame: 0,
            script_status_disabled: false,
            disabled_script_underpowered: false,
            disabled_script_underpowered_until_frame: 0,
            script_status_underpowered: false,
            script_unsellable: false,
            script_unstealthed: false,
            disabled_paralyzed: false,
            disabled_paralyzed_until_frame: 0,
            spy_vision_disabled_until_frame: 0,
            spy_vision_reset_timers: false,
            spy_vision_hack_two_wake_frame: 0,
            parachuting: false,
            parachute_open: false,
            parachute_start_height: 0.0,
            parachute_pitch: 0.0,
            parachute_roll: 0.0,
            parachute_pitch_rate: 0.0,
            parachute_roll_rate: 0.0,
            parachute_landing_override: None,
            parachute_landing_override_set: false,
            faerie_fire: false,
            faerie_fire_until_frame: 0,
            status_damage_tracked: String::new(),
            status_damage_heal_frame: 0,
            disabled_held: false,
            disabled_held_until_frame: 0,
        }
    }
}

/// Typed per-object module continuations (no stringly-typed keys or duplicate modules).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ObjectModulesSnapshot {
    /// Authoritative Object transform, in column-major order.
    pub object_transform: Option<[f32; 16]>,
    /// C++ OpenContain::m_playerEnteredMask, represented by its one player ID.
    pub open_contain_entered: Option<u32>,
    /// C++ OpenContain::m_doorCloseCountdown in logic frames.
    pub open_contain_door: Option<u32>,
    /// CaveContain's per-object state.
    pub cave_contain: Option<generals_sim::cave::CaveContainSnapshot>,
    /// Current host projection; C++ keeps this independently per Weapon.
    pub active_weapon_status: Option<WeaponFireStatus>,
    pub panic: Option<crate::game_logic::object::PanicSaveState>,
    pub dozer_tasks: Option<DozerTaskModuleSnapshot>,
    pub base_ai: Option<super::base_ai_machine_persist::BaseAiObjectSnapshot>,
    /// AIFollowPathState::m_index into this Object's ReceivingBaseAI goal path.
    pub follow_path: Option<u32>,
    pub queue_exit: Option<crate::game_logic::buildings::ProductionExitRuntimeState>,
    pub production: Option<ProductionModuleSnapshot>,
    pub upgrade: Option<UpgradeModuleSnapshot>,
    pub contain: Option<ContainModuleSnapshot>,
}

/// Production module snapshot  
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProductionModuleSnapshot {
    pub production_queue: Vec<ProductionQueueEntry>,
    pub is_producing: bool,
    pub production_progress: f32,
    pub rally_point: Option<glam::Vec3>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProductionQueueEntry {
    pub template_name: String,
    pub progress: f32,
    pub cost: u32,
    /// C++ `ProductionEntry::m_framesUnderConstruction`.
    pub construction_frames: u32,
    /// C++ ProductionEntry quantity state.
    pub quantity_total: u32,
    pub quantity_produced: u32,
    /// `false` is C++ PRODUCTION_UNIT.
    pub is_upgrade: bool,
}

/// Contain module snapshot
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContainModuleSnapshot {
    pub max_capacity: usize,
    pub contain_type: String,
}

/// Upgrade module snapshot
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpgradeModuleSnapshot {
    pub active_upgrades: Vec<String>,
    pub upgrade_progress: BTreeMap<String, f32>,
}

/// Object type specific data
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ObjectTypeSnapshot {
    Infantry,
    Vehicle,
    Aircraft,
    Building(BuildingSnapshot),
    Projectile,
    Supply,
    Neutral,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BuildingSnapshot {
    /// Team restored by GarrisonContain after the last occupant leaves.
    pub original_garrison_team_id: Option<u32>,
    pub building_type: String,
    pub construction_progress: f32,
    pub power_provided: i32,
    pub power_required: i32,
    pub is_powered: bool,
    pub connected_buildings: Vec<ObjectId>,
}

impl ObjectSnapshot {
    pub(super) fn validate_geometry_and_layer(&self) -> crate::save_load::SaveLoadResult<()> {
        if self
            .lifecycle
            .current_layer
            .is_some_and(|layer| layer > generals_sim::pathfinding::LAYER_LAST)
        {
            return Err(crate::save_load::SaveLoadError::Corrupted(format!(
                "Object current layer for {} is invalid",
                self.id
            )));
        }
        if let Some(shape) = self.lifecycle.geometry_shape
            && [shape.height, shape.major_radius, shape.minor_radius]
                .into_iter()
                .any(|value| !value.is_finite() || value < 0.0)
        {
            return Err(crate::save_load::SaveLoadError::Corrupted(format!(
                "mutable geometry continuation for {}: invalid shape extent",
                self.id
            )));
        }
        Ok(())
    }

    pub(super) fn validate_receiving_body(
        &self,
        world: &crate::game_logic::GameLogic,
    ) -> crate::save_load::SaveLoadResult<()> {
        let Some(kind) = self.lifecycle.body_kind else {
            return Ok(());
        };
        let template = super::receiving_template::resolve(world, &self.template_name)?;
        if let Some(template) = template.as_deref() {
            if let Some(error) = &template.body_definition_error {
                return Err(crate::save_load::SaveLoadError::Corrupted(format!(
                    "body-kind continuation: receiving Body definition invalid: {error}"
                )));
            }
            if template.body_kind.is_some_and(|loaded| loaded != kind) {
                return Err(crate::save_load::SaveLoadError::Corrupted(format!(
                    "body-kind continuation: Body class differs from saved module for {}",
                    self.template_name
                )));
            }
        }
        Ok(())
    }
}
