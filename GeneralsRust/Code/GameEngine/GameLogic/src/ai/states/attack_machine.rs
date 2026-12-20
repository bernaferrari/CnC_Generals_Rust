#![allow(deprecated, unused_imports, dead_code)]

use super::attack::*;
use super::dead::*;
use super::dock::*;
use super::enter::*;
use super::face::*;
use super::follow_path::*;
use super::follow_path_core::*;
use super::guard::*;
use super::hack::*;
use super::helpers::*;
use super::hunt::*;
use super::idle::*;
use super::r#move::*;
use super::rappel::*;
use super::state_machine::*;
use super::types::*;
use super::wait_busy::*;
use super::wander_panic::*;
use super::waypoint::*;
use super::*;

use crate::action_manager::{CanEnterType, TheActionManager};
use crate::ai::dock::AIDockMachine;
use crate::ai::group::AIGroup;
use crate::ai::guard::{AIGuardMachine, GuardStateType};
use crate::ai::guard_retaliate::AIGuardRetaliateMachine;
use crate::ai::object_registry::get_legacy_object;
use crate::ai::pathfind::Path;
use crate::ai::squad::Squad;
use crate::ai::tn_guard::{AITNGuardMachine, TNGuardStateType};
use crate::ai::{
    AiCommandInterface, AiCommandParams, GuardMode, MoodMatrixAction, PartitionFilter,
    mood_matrix_adjustment, mood_matrix_parameters, resolve_attack_priority_info_for_object,
    search_qualifiers, the_ai,
};
use crate::attack::{AbleToAttackType, CanAttackResult};
use crate::command_button::CommandButton;
use crate::common::coord::*;
use crate::common::*;
use crate::damage::DamageInfo;
use crate::helpers::{TheAudio, TheGameLogic, ThePartitionManager, get_game_logic_random_value};
use crate::locomotor::LocomotorAppearance;
use crate::modules::{
    AIUpdateInterface, AIUpdateInterfaceExt, BodyModuleInterfaceExt, ContainModuleInterfaceExt,
    ContainWant, ExitDoorType, FAST_AS_POSSIBLE, PhysicsBehaviorExt,
};
use crate::object::production::AIFreeToExitType;
use crate::object::registry::OBJECT_REGISTRY;
use crate::object::*;
use crate::path::PATHFIND_CELL_SIZE_F;
use crate::physics::GRAVITY;
use crate::player::PlayerType;
use crate::polygon_trigger::PolygonTrigger;
use crate::scripting::engine::get_script_engine;
use crate::state_machine::cpp_state::{
    CppState, cpp_transition, cpp_transition_with_ai, cpp_transition_with_ai_target, register_cpp_state,
};
use crate::state_machine::*;
use crate::team::{Team, TeamID, TheTeamFactory};
use crate::terrain::get_terrain_logic;
use crate::waypoint::{Waypoint, WaypointId};
use crate::weapon::{
    NO_MAX_SHOTS_LIMIT, Weapon, WeaponChoiceCriteria, WeaponLockType, WeaponSlotType, WeaponStatus,
};
use game_engine::common::system::GeometryType;

use crate::common::INVALID_ID;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock, RwLockReadGuard, Weak};

#[path = "attack_entry.rs"]
mod attack_entry;

mod aim;
mod approach;
mod conditions;
mod pursue;

pub use aim::AIAttackAimAtTargetState;
pub use approach::AIAttackApproachTargetState;
pub use pursue::AIAttackPursueTargetState;
pub(crate) use conditions::{
    ATTACK_MIN_RECOMPUTE_TIME, attack_can_pursue, attack_view_blocked,
    cannot_possibly_attack_object_aim, cannot_possibly_attack_object_fire,
    cannot_possibly_attack_object_state, in_weapon_range_object_state,
    out_of_weapon_range_object_aim, out_of_weapon_range_object_fire,
    out_of_weapon_range_object_state, out_of_weapon_range_position_aim,
    out_of_weapon_range_position_fire, out_of_weapon_range_position_state,
    want_to_squish_target_aim, want_to_squish_target_fire, want_to_squish_target_state,
};
pub(super) use conditions::{
    cannot_possibly_attack_object_with_target, out_of_weapon_range_object_with_target,
    want_to_squish_target_with_target,
};

// ---------------------------------------------------------------------------
// Attack state machine for more complex attack behavior
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttackSubStateId {
    // C++ AIStateMachine.h AttackStateMachine::StateType
    PursueTarget = 0,   // CHASE_TARGET
    ApproachTarget = 1, // APPROACH_TARGET
    AimAtTarget = 2,    // AIM_AT_TARGET
    FireWeapon = 3,     // FIRE_WEAPON
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct AttackContinuationData {
    pub(crate) attack_type: AbleToAttackType,
    pub(crate) force_attacking: Bool,
}

pub struct AttackStateMachine {
    pub(crate) base: StateMachine,
    pub(crate) exit_conditions: Option<Box<dyn AttackExitConditionsInterface>>,
    pub(crate) follow: Bool,
    pub(crate) attacking_object: Bool,
    pub(crate) force_attacking: Bool,
}

impl std::fmt::Debug for AttackStateMachine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AttackStateMachine")
            .field("base", &self.base)
            .field("follow", &self.follow)
            .field("attacking_object", &self.attacking_object)
            .field("force_attacking", &self.force_attacking)
            .finish()
    }
}

/// Interface for attack exit conditions
pub trait AttackExitConditionsInterface: Send + Sync {
    fn should_exit(&self, machine: &StateMachine) -> bool;
}

impl AttackStateMachine {
    pub fn new(
        owner: Weak<RwLock<Object>>,
        name: &str,
        follow: Bool,
        attacking_object: Bool,
        force_attacking: Bool,
    ) -> Self {
        let mut base = StateMachine::new(Some(owner), name);
        let aim_state = AIAttackAimAtTargetState::new(&base, attacking_object, force_attacking);
        let fire_state = AIAttackFireWeaponState::new(&base, attacking_object);
        let pursue_state =
            AIAttackPursueTargetState::new(&base, follow, attacking_object, force_attacking);
        let approach_state =
            AIAttackApproachTargetState::new(&base, follow, attacking_object, force_attacking);

        let object_conditions_aim = if force_attacking {
            vec![
                cpp_transition_with_ai_target::<AIAttackAimAtTargetState>(
                    out_of_weapon_range_object_aim,
                    attack_entry::out_of_weapon_range_object_aim,
                    AttackSubStateId::PursueTarget as u32,
                    StateTransitionUserData::new(),
                    "out_of_weapon_range_object",
                ),
                cpp_transition_with_ai_target::<AIAttackAimAtTargetState>(
                    cannot_possibly_attack_object_aim,
                    attack_entry::cannot_possibly_attack_object_aim,
                    EXIT_MACHINE_WITH_FAILURE,
                    StateTransitionUserData::with_data(AttackContinuationData {
                        attack_type: AbleToAttackType::ContinuedTargetForced,
                        force_attacking,
                    }),
                    "cannot_possibly_attack_object",
                ),
                cpp_transition_with_ai_target::<AIAttackAimAtTargetState>(
                    want_to_squish_target_aim,
                    attack_entry::want_to_squish_target_aim,
                    AttackSubStateId::PursueTarget as u32,
                    StateTransitionUserData::new(),
                    "want_to_squish_target",
                ),
            ]
        } else {
            vec![
                cpp_transition_with_ai_target::<AIAttackAimAtTargetState>(
                    out_of_weapon_range_object_aim,
                    attack_entry::out_of_weapon_range_object_aim,
                    AttackSubStateId::PursueTarget as u32,
                    StateTransitionUserData::new(),
                    "out_of_weapon_range_object",
                ),
                cpp_transition_with_ai_target::<AIAttackAimAtTargetState>(
                    want_to_squish_target_aim,
                    attack_entry::want_to_squish_target_aim,
                    AttackSubStateId::PursueTarget as u32,
                    StateTransitionUserData::new(),
                    "want_to_squish_target",
                ),
                cpp_transition_with_ai_target::<AIAttackAimAtTargetState>(
                    cannot_possibly_attack_object_aim,
                    attack_entry::cannot_possibly_attack_object_aim,
                    EXIT_MACHINE_WITH_FAILURE,
                    StateTransitionUserData::with_data(AttackContinuationData {
                        attack_type: AbleToAttackType::ContinuedTarget,
                        force_attacking,
                    }),
                    "cannot_possibly_attack_object",
                ),
            ]
        };

        let object_conditions_fire = if force_attacking {
            vec![
                cpp_transition_with_ai_target::<AIAttackFireWeaponState>(
                    out_of_weapon_range_object_fire,
                    attack_entry::out_of_weapon_range_object_fire,
                    AttackSubStateId::PursueTarget as u32,
                    StateTransitionUserData::new(),
                    "out_of_weapon_range_object",
                ),
                cpp_transition_with_ai_target::<AIAttackFireWeaponState>(
                    cannot_possibly_attack_object_fire,
                    attack_entry::cannot_possibly_attack_object_fire,
                    EXIT_MACHINE_WITH_FAILURE,
                    StateTransitionUserData::with_data(AttackContinuationData {
                        attack_type: AbleToAttackType::ContinuedTargetForced,
                        force_attacking,
                    }),
                    "cannot_possibly_attack_object",
                ),
                cpp_transition_with_ai_target::<AIAttackFireWeaponState>(
                    want_to_squish_target_fire,
                    attack_entry::want_to_squish_target_fire,
                    AttackSubStateId::PursueTarget as u32,
                    StateTransitionUserData::new(),
                    "want_to_squish_target",
                ),
            ]
        } else {
            vec![
                cpp_transition_with_ai_target::<AIAttackFireWeaponState>(
                    out_of_weapon_range_object_fire,
                    attack_entry::out_of_weapon_range_object_fire,
                    AttackSubStateId::PursueTarget as u32,
                    StateTransitionUserData::new(),
                    "out_of_weapon_range_object",
                ),
                cpp_transition_with_ai_target::<AIAttackFireWeaponState>(
                    want_to_squish_target_fire,
                    attack_entry::want_to_squish_target_fire,
                    AttackSubStateId::PursueTarget as u32,
                    StateTransitionUserData::new(),
                    "want_to_squish_target",
                ),
                cpp_transition_with_ai_target::<AIAttackFireWeaponState>(
                    cannot_possibly_attack_object_fire,
                    attack_entry::cannot_possibly_attack_object_fire,
                    EXIT_MACHINE_WITH_FAILURE,
                    StateTransitionUserData::with_data(AttackContinuationData {
                        attack_type: AbleToAttackType::ContinuedTarget,
                        force_attacking,
                    }),
                    "cannot_possibly_attack_object",
                ),
            ]
        };

        let position_conditions_aim = vec![cpp_transition_with_ai::<AIAttackAimAtTargetState>(
            out_of_weapon_range_position_aim,
            attack_entry::out_of_weapon_range_position_aim,
            AttackSubStateId::PursueTarget as u32,
            StateTransitionUserData::new(),
            "out_of_weapon_range_position",
        )];

        let position_conditions_fire = vec![cpp_transition_with_ai::<AIAttackFireWeaponState>(
            out_of_weapon_range_position_fire,
            attack_entry::out_of_weapon_range_position_fire,
            AttackSubStateId::PursueTarget as u32,
            StateTransitionUserData::new(),
            "out_of_weapon_range_position",
        )];

        register_cpp_state(
            &mut base,
            AttackSubStateId::AimAtTarget as u32,
            aim_state,
            Some(AttackSubStateId::FireWeapon as u32),
            Some(EXIT_MACHINE_WITH_FAILURE),
            if attacking_object {
                &object_conditions_aim
            } else {
                &position_conditions_aim
            },
        );

        register_cpp_state(
            &mut base,
            AttackSubStateId::FireWeapon as u32,
            fire_state,
            Some(AttackSubStateId::AimAtTarget as u32),
            Some(AttackSubStateId::AimAtTarget as u32),
            if attacking_object {
                &object_conditions_fire
            } else {
                &position_conditions_fire
            },
        );

        // AIStates.cpp:309-379: immobile owners fail immediately on chase;
        // portable attackers wait for their carrier instead of requesting motion.
        let owner_kinds = base.get_owner().map(|owner| {
            let owner = owner
                .read()
                .expect("attack machine admitted owner poisoned");
            (
                owner.is_kind_of(KindOf::Immobile),
                owner.is_kind_of(KindOf::PortableStructure) && owner.is_kind_of(KindOf::CanAttack),
            )
        });
        match owner_kinds {
            Some((true, _)) => {
                let chase = attack_entry::StationaryChase::new(&base, false);
                register_cpp_state(
                    &mut base,
                    AttackSubStateId::PursueTarget as u32,
                    chase,
                    Some(EXIT_MACHINE_WITH_FAILURE),
                    Some(EXIT_MACHINE_WITH_FAILURE),
                    &[],
                );
            }
            Some((false, true)) => {
                let chase = attack_entry::StationaryChase::new(&base, true);
                register_cpp_state(
                    &mut base,
                    AttackSubStateId::PursueTarget as u32,
                    chase,
                    Some(EXIT_MACHINE_WITH_FAILURE),
                    Some(EXIT_MACHINE_WITH_FAILURE),
                    &[cpp_transition_with_ai::<attack_entry::StationaryChase>(
                        attack_entry::portable_in_range,
                        attack_entry::portable_in_range_with_ai,
                        AttackSubStateId::AimAtTarget as u32,
                        StateTransitionUserData::new(),
                        "in_weapon_range_object",
                    )],
                );
            }
            _ => {
                if attacking_object {
                    register_cpp_state(
                        &mut base,
                        AttackSubStateId::PursueTarget as u32,
                        pursue_state,
                        Some(AttackSubStateId::ApproachTarget as u32),
                        Some(AttackSubStateId::ApproachTarget as u32),
                        &[],
                    );
                } else {
                    let chase = AIAttackApproachTargetState::new(
                        &base,
                        follow,
                        attacking_object,
                        force_attacking,
                    );
                    register_cpp_state(
                        &mut base,
                        AttackSubStateId::PursueTarget as u32,
                        chase,
                        Some(AttackSubStateId::AimAtTarget as u32),
                        Some(EXIT_MACHINE_WITH_FAILURE),
                        &[],
                    );
                }
                register_cpp_state(
                    &mut base,
                    AttackSubStateId::ApproachTarget as u32,
                    approach_state,
                    Some(AttackSubStateId::AimAtTarget as u32),
                    Some(EXIT_MACHINE_WITH_FAILURE),
                    &[],
                );
            }
        }

        Self {
            base,
            exit_conditions: None,
            follow,
            attacking_object,
            force_attacking,
        }
    }

    /// Check if should exit attack
    pub fn should_exit_attack(&self) -> bool {
        if let Some(ref conditions) = self.exit_conditions {
            conditions.should_exit(&self.base)
        } else {
            false
        }
    }

    pub fn set_goal_object(&mut self, obj_id: Option<ObjectID>) {
        self.base.set_goal_object_by_id(obj_id);
    }

    pub fn get_goal_object_id(&self) -> ObjectID {
        self.base.get_goal_object_id()
    }

    pub fn set_goal_position(&mut self, pos: Coord3D) {
        self.base.set_goal_position(pos);
    }

    pub fn init_default_state(&mut self) -> StateReturnType {
        self.base.init_default_state()
    }

    pub(crate) fn init_default_state_with_ai(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> StateReturnType {
        self.base.init_default_state_with_ai_and_owner(ai, &mut ())
    }

    pub fn set_state(&mut self, state: AttackSubStateId) -> StateReturnType {
        self.base.set_current_state(state as u32)
    }

    pub fn update(&mut self) -> StateReturnType {
        if self.should_exit_attack() {
            return StateReturnType::Success;
        }
        self.base.update()
    }

    /// Guard states own their conditions alongside this child. Borrow them
    /// only for this step so parent tuning is visible before child effects.
    pub(crate) fn update_with_exit_conditions(
        &mut self,
        conditions: &dyn AttackExitConditionsInterface,
    ) -> StateReturnType {
        if conditions.should_exit(&self.base) {
            return StateReturnType::Success;
        }
        self.update()
    }

    pub(crate) fn update_with_exit_conditions_and_ai(
        &mut self,
        conditions: &dyn AttackExitConditionsInterface,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> StateReturnType {
        if conditions.should_exit(&self.base) {
            return StateReturnType::Success;
        }
        self.update_with_ai(ai)
    }

    pub fn update_with_ai(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> StateReturnType {
        if self.should_exit_attack() {
            return StateReturnType::Success;
        }
        self.base.update_with_ai_and_owner(ai, &mut ())
    }

    pub fn halt(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.base.halt()
    }

    pub fn load_post_process(&mut self) -> Result<(), String> {
        self.base.load_post_process().map_err(|err| err.to_string())
    }
}

/// C++ `AIAttackFireWeaponState::onEnter` (`AIStates.cpp:5153-5156`).
/// First shot from an AttackCommonTarget team seeds the shared victim.
pub(crate) fn should_seed_attack_common_target(
    has_victim: bool,
    attack_common_target: bool,
    team_target: ObjectID,
) -> bool {
    has_victim && attack_common_target && team_target == INVALID_ID
}

pub(crate) fn seed_team_target_if_attack_common(team: &mut Team, victim_id: ObjectID) {
    if should_seed_attack_common_target(
        true,
        team.attack_common_target(),
        team.get_team_target_object(),
    ) {
        team.set_team_target_object(victim_id);
    }
}

#[derive(Debug)]
pub struct AIAttackFireWeaponState {
    pub(crate) base: State,
    pub(crate) attacking_object: Bool,
}

impl AIAttackFireWeaponState {
    pub fn new(machine: &StateMachine, attacking_object: Bool) -> Self {
        Self {
            base: State::new(machine, "AIAttackFireWeapon"),
            attacking_object,
        }
    }
}

impl StateImplementation for AIAttackFireWeaponState {
    fn on_enter(&mut self) -> StateReturnType {
        self.cpp_on_enter().unwrap_or(StateReturnType::Failure)
    }

    fn bind_goal_object_id(&mut self, id: crate::common::ObjectID) {
        self.base.goal_object_id = id;
    }

    fn bind_goal_position(&mut self, pos: Coord3D) {
        self.base.goal_position_copied = Some(pos);
    }

    fn update(&mut self) -> StateReturnType {
        self.cpp_on_update().unwrap_or(StateReturnType::Failure)
    }

    fn on_exit(&mut self, _status: StateExitType) {
        let _ = self.cpp_on_exit(_status);
    }
}

impl CppState for AIAttackFireWeaponState {
    fn base_state(&self) -> &State {
        &self.base
    }

    fn base_state_mut(&mut self) -> &mut State {
        &mut self.base
    }

    fn cpp_on_enter_with_ai(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> Result<StateReturnType, String> {
        if ai.world().is_some() {
            attack_entry::fire_enter(self, ai)
        } else {
            self.cpp_on_enter()
        }
    }

    fn cpp_on_enter(&mut self) -> Result<StateReturnType, String> {
        let owner = self
            .base
            .get_machine_owner()
            .ok_or_else(|| "attack fire missing owner".to_string())?;
        let mut owner_guard = owner
            .lock()
            .map_err(|_| "attack fire owner lock poisoned".to_string())?;

        if !owner_guard.ai_fire_attack_ok {
            return Ok(StateReturnType::Failure);
        }

        let victim_id = self.base.get_machine_goal_object_id();
        // C++ AIAttackFireWeaponState::onEnter: first shot seeds AttackCommonTarget.
        if let Some(victim_id) = victim_id {
            if let Some(team_arc) = owner_guard.get_team() {
                if let Ok(mut team_guard) = team_arc.write() {
                    seed_team_target_if_attack_common(&mut team_guard, victim_id);
                }
            }
        }

        owner_guard.set_status(
            ObjectStatusMaskType::from_status(ObjectStatusTypes::IsFiringWeapon),
            true,
        );
        owner_guard.pre_fire_current_weapon(victim_id);
        Ok(StateReturnType::Continue)
    }

    fn cpp_on_update(&mut self) -> Result<StateReturnType, String> {
        self.update_with_targeter(None)
    }

    fn cpp_on_update_with_ai(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> Result<StateReturnType, String> {
        self.update_with_targeter(Some(ai))
    }

    fn cpp_on_exit_with_ai(
        &mut self,
        exit: StateExitType,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> Result<(), String> {
        if ai.world().is_some() {
            attack_entry::fire_exit(self, exit, ai)
        } else {
            self.cpp_on_exit(exit)
        }
    }

    fn cpp_on_exit(&mut self, _exit: StateExitType) -> Result<(), String> {
        let owner = self
            .base
            .get_machine_owner()
            .ok_or_else(|| "attack fire missing owner".to_string())?;
        let mut owner_guard = owner
            .lock()
            .map_err(|_| "attack fire owner lock poisoned".to_string())?;

        owner_guard.clear_status(ObjectStatusMaskType::from_status(
            ObjectStatusTypes::IsFiringWeapon,
        ));
        owner_guard.clear_status(ObjectStatusMaskType::from_status(
            ObjectStatusTypes::IgnoringStealth,
        ));

        if let Some(weapon) = owner_guard.weapon_set.get_current_weapon_mut() {
            if weapon.observe_status() == WeaponStatus::PreAttack {
                owner_guard.cancel_pre_attack_for_current_weapon();
            }
        }

        Ok(())
    }

    fn cpp_is_attack(&self) -> bool {
        true
    }
}

impl AIAttackFireWeaponState {
    fn update_with_targeter(
        &mut self,
        ai: Option<&dyn crate::modules::ai_state_runtime::AiStateRuntime>,
    ) -> Result<StateReturnType, String> {
        // Wave 257: empty dual-world → fail-closed state.
        if dual_world_registry_unavailable() {
            return Ok(StateReturnType::Failure);
        }

        let owner = self
            .base
            .get_machine_owner()
            .ok_or_else(|| "attack fire missing owner".to_string())?;
        let base_targeter = ai.and_then(|ai| ai.base_aim_targeter_for(&owner));
        let mut owner_guard = owner
            .lock()
            .map_err(|_| "attack fire owner lock poisoned".to_string())?;

        let victim = self.base.get_machine_goal_object_id().and_then(|id| {
            crate::helpers::TheGameLogic::find_object_by_id(id)
                .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(id))
        });
        if self.attacking_object {
            if let Some(victim_obj) = victim.as_ref() {
                if let Ok(victim_guard) = victim_obj.read() {
                    if victim_guard.is_effectively_dead() {
                        return Ok(StateReturnType::Failure);
                    }
                }
            } else {
                return Ok(StateReturnType::Failure);
            }
        }

        let (slot, status, continue_range) = {
            let slot = owner_guard
                .get_current_weapon()
                .map(|(_, slot)| slot)
                .ok_or_else(|| "attack fire missing weapon".to_string())?;
            let weapon = owner_guard
                .weapon_set
                .get_weapon_in_slot_mut(slot)
                .ok_or_else(|| "attack fire missing weapon".to_string())?;
            (
                slot,
                weapon.observe_status(),
                weapon.get_continue_attack_range(),
            )
        };
        if status == WeaponStatus::PreAttack {
            return Ok(StateReturnType::Continue);
        }
        if status != WeaponStatus::ReadyToFire {
            return Ok(StateReturnType::Failure);
        }
        let slot_ok = if owner_guard.ai_fire_turrets_linked
            || (!owner_guard.ai_fire_has_primary && !owner_guard.ai_fire_has_secondary)
        {
            true
        } else {
            match slot {
                WeaponSlotType::Primary => {
                    owner_guard.ai_fire_has_primary && owner_guard.ai_fire_primary_enabled
                }
                WeaponSlotType::Secondary => {
                    owner_guard.ai_fire_has_secondary && owner_guard.ai_fire_secondary_enabled
                }
                WeaponSlotType::Tertiary => {
                    !owner_guard.ai_fire_has_primary && !owner_guard.ai_fire_has_secondary
                }
            }
        };
        if !slot_ok {
            return Ok(StateReturnType::Failure);
        }

        owner_guard.set_firing_condition_for_current_weapon();

        if self.attacking_object {
            if let Some(target) = victim {
                let victim_id = target.read().ok().map(|g| g.get_id());
                if let Some(victim_id) = victim_id {
                    let _ = owner_guard
                        .fire_current_weapon_at_target_id_with_targeter(victim_id, base_targeter);
                }

                if let Some(current_victim) = owner_guard.ai_fire_current_victim {
                    if Some(current_victim) != victim_id {
                        owner_guard.ai_fire_pending_victim = Some(current_victim);
                    }
                }

                owner_guard.clear_status(ObjectStatusMaskType::from_status(
                    ObjectStatusTypes::IgnoringStealth,
                ));

                if continue_range > 0.0 {
                    let mut should_continue = false;
                    let mut victim_player = None;
                    if let Ok(target_guard) = target.read() {
                        victim_player = target_guard.get_controlling_player_id();
                        should_continue = target_guard.is_destroyed()
                            || target_guard.is_effectively_dead()
                            || (target_guard.is_kind_of(KindOf::Mine)
                                && target_guard.test_status(ObjectStatusTypes::Masked));
                    }

                    if should_continue {
                        // C++ uses getOriginalVictimPos only. A null pos skips the search.
                        if let Some(pos) = owner_guard.ai_fire_original_victim_pos {
                            if let Some(partition) = ThePartitionManager::get() {
                                let same_map_status = owner_guard.is_off_map();
                                let last_cmd_source = owner_guard.ai_fire_last_command_source;
                                let closest =
                                    partition.get_closest_object_2d(&pos, continue_range, |obj| {
                                        // C++ SamePlayer matches a null player to other null players.
                                        if obj.get_controlling_player_id() != victim_player {
                                            return false;
                                        }
                                        if obj.is_destroyed() || obj.is_effectively_dead() {
                                            return false;
                                        }
                                        if obj.is_off_map() != same_map_status {
                                            return false;
                                        }
                                        match owner_guard.get_able_to_attack_specific_object(
                                            AbleToAttackType::NewTarget,
                                            obj,
                                            last_cmd_source,
                                        ) {
                                            CanAttackResult::Possible
                                            | CanAttackResult::PossibleAfterMoving => true,
                                            _ => false,
                                        }
                                    });
                                if let Some(new_id) = closest {
                                    owner_guard.ai_fire_pending_victim = Some(new_id);
                                }
                            }
                        }
                    }
                }
            }
        } else {
            if let Some(pos) = self.base.get_machine_goal_position() {
                let linked = owner_guard.ai_fire_turrets_linked;

                if linked {
                    for slot_index in 0..crate::common::WEAPONSLOT_COUNT {
                        let slot = match slot_index {
                            0 => WeaponSlotType::Primary,
                            1 => WeaponSlotType::Secondary,
                            _ => WeaponSlotType::Tertiary,
                        };
                        owner_guard.fire_linked_turret_slot_at_position(slot, &pos);
                    }
                } else {
                    let _ = owner_guard.fire_current_weapon_at_position(&pos);
                }
            }

            // C++ clears this on the position arm whether or not a barrel fired.
            owner_guard.clear_status(ObjectStatusMaskType::from_status(
                ObjectStatusTypes::IgnoringStealth,
            ));
        }

        Ok(StateReturnType::Success)
    }
}

#[derive(Debug)]
pub struct AIAttackMoveStateMachine {
    pub(crate) base: StateMachine,
}

impl AIAttackMoveStateMachine {
    pub fn new(owner: Weak<RwLock<Object>>, name: &str) -> Self {
        let mut base = StateMachine::new(Some(owner), name);
        let idle_state = AIIdleState::new(&base, false);
        register_cpp_state(
            &mut base,
            AIStateType::Idle as u32,
            idle_state,
            None,
            None,
            &[],
        );
        let pickup_state = AIPickUpCrateState::new(&base);
        register_cpp_state(
            &mut base,
            AIStateType::PickUpCrate as u32,
            pickup_state,
            None,
            None,
            &[],
        );
        let attack_state = AIAttackObjectState::new(&base, false, true);
        register_cpp_state(
            &mut base,
            AIStateType::AttackObject as u32,
            attack_state,
            None,
            None,
            &[],
        );
        Self { base }
    }

    pub fn clear(&mut self) {
        self.base.clear();
    }

    pub fn init_default_state(&mut self) -> StateReturnType {
        self.base.init_default_state()
    }

    pub fn set_state(&mut self, state: AIStateType) -> StateReturnType {
        self.base.set_current_state(state as u32)
    }

    pub fn set_goal_object(&mut self, obj: Option<Weak<RwLock<Object>>>) {
        self.base.set_goal_object(obj);
    }

    pub fn set_goal_object_by_id(&mut self, object_id: Option<ObjectID>) {
        self.base.set_goal_object_by_id(object_id);
    }

    pub fn update(&mut self) -> StateReturnType {
        self.base.update()
    }

    pub fn update_with_ai(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> StateReturnType {
        self.base.update_with_ai_and_owner(ai, &mut ())
    }

    pub fn is_in_idle_state(&self) -> bool {
        self.base.is_in_idle_state()
    }

    pub fn is_in_attack_state(&self) -> bool {
        self.base.is_in_attack_state()
    }

    pub fn is_in_guard_idle_state(&self) -> bool {
        self.base.is_in_guard_idle_state()
    }

    pub fn halt(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.base.halt()
    }
}
