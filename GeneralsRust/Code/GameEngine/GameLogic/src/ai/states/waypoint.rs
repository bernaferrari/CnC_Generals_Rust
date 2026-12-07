#![allow(deprecated, unused_imports, dead_code)]

use super::attack::*;
use super::attack_machine::*;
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
use crate::common::xfer::XferExt;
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
use crate::state_machine::cpp_state::{CppState, cpp_transition, register_cpp_state};
use crate::state_machine::*;
use crate::team::{Team, TeamID, TheTeamFactory};
use crate::terrain::get_terrain_logic;
use crate::waypoint::{Waypoint, WaypointId};
use crate::weapon::{
    NO_MAX_SHOTS_LIMIT, Weapon, WeaponChoiceCriteria, WeaponLockType, WeaponSlotType, WeaponStatus,
};
use game_engine::common::system::{GeometryType, Snapshotable, Xfer};

use crate::common::INVALID_ID;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock, Weak};

fn supplied_group_motion(
    ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    owner: &Arc<RwLock<Object>>,
) -> Result<(Real, Coord2D), String> {
    let (id, group, position) = {
        let owner = owner.read().map_err(|_| "waypoint group owner poisoned")?;
        (owner.get_id(), owner.get_group_id(), *owner.get_position())
    };
    let Some(group) = group else {
        return Ok((FAST_AS_POSSIBLE, Coord2D::new(0.0, 0.0)));
    };
    let speed = {
        let owner = owner
            .try_read()
            .map_err(|_| "waypoint speed owner unavailable")?;
        ai.get_cur_locomotor_speed_for_owner(&owner)?
    };
    let world = ai.world().ok_or("waypoint group has no supplied world")?;
    let Some((speed, center)) = world.waypoint_group_motion(group, id, speed)? else {
        return Ok((FAST_AS_POSSIBLE, Coord2D::new(0.0, 0.0)));
    };
    Ok((
        speed,
        center
            .map(|center| Coord2D::new(position.x - center.x, position.y - center.y))
            .unwrap_or(Coord2D::new(0.0, 0.0)),
    ))
}

/// Follow waypoint path as team
#[derive(Debug)]
pub struct AIFollowWaypointPathAsTeamState {
    pub(crate) base: State,
    pub(crate) core: FollowWaypointPathCore,
}

impl AIFollowWaypointPathAsTeamState {
    pub fn new(machine: &StateMachine) -> Self {
        Self {
            base: State::new(machine, "AIFollowWaypointPathAsTeam"),
            core: FollowWaypointPathCore::new(true, true),
        }
    }
}

impl StateImplementation for AIFollowWaypointPathAsTeamState {
    fn on_enter(&mut self) -> StateReturnType {
        self.cpp_on_enter().unwrap_or(StateReturnType::Failure)
    }

    fn on_enter_with_waypoint(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
        _goal_id: crate::common::ObjectID,
        _goal_pos: Coord3D,
        waypoint: Option<crate::waypoint::WaypointId>,
    ) -> StateReturnType {
        self.core.append_goal_position = false;
        self.core.prior_waypoint = None;
        self.core.pending_waypoints = None;
        self.core.frames_sleeping = 0;
        self.core.group_offset = Coord2D::new(0.0, 0.0);
        self.core.angle = 0.0;
        self.core.current_waypoint = waypoint.and_then(|id| ai.waypoint_by_id(id));
        if self.core.current_waypoint.is_none() && !self.core.move_as_group {
            return StateReturnType::Failure;
        }
        let Some(owner) = self.base.get_machine_owner() else {
            return StateReturnType::Failure;
        };
        let Ok(owner_guard) = owner.read() else {
            return StateReturnType::Failure;
        };
        let mut speed = FAST_AS_POSSIBLE;
        if self.core.move_as_group {
            if self.core.current_waypoint.is_none() {
                if let Some(team_arc) = owner_guard.get_team() {
                    if let Ok(team) = team_arc.read() {
                        self.core.current_waypoint = team
                            .get_current_waypoint_id()
                            .and_then(|id| ai.waypoint_by_id(id));
                    }
                }
            }
            if let Some(current) = self.core.current_waypoint.as_ref() {
                if let Some(team) = owner_guard.get_team() {
                    if let Ok(mut team_guard) = team.write() {
                        team_guard.set_current_waypoint_id(Some(current.id));
                    }
                }
            }
        }
        drop(owner_guard);
        if self.core.move_as_group {
            if ai.world().is_some() {
                let motion = match supplied_group_motion(ai, &owner) {
                    Ok(motion) => motion,
                    Err(_) => return StateReturnType::Failure,
                };
                speed = motion.0;
                self.core.group_offset = motion.1;
            } else {
                let Ok(owner_guard) = owner.read() else {
                    return StateReturnType::Failure;
                };
                if let Some(group_id) = owner_guard.get_group_id() {
                    if let Ok(ai_lock) = the_ai().read() {
                        if let Some(group) = ai_lock.find_group(group_id) {
                            if let Ok(mut group_guard) = group.write() {
                                speed = group_guard.get_speed();
                                if let Some(center) = group_guard.get_center() {
                                    let pos = owner_guard.get_position();
                                    self.core.group_offset.x = pos.x - center.x;
                                    self.core.group_offset.y = pos.y - center.y;
                                }
                            }
                        }
                    }
                }
            }
        }
        let Ok(owner_guard) = owner.read() else {
            return StateReturnType::Failure;
        };
        if self
            .core
            .compute_goal(&self.base, &owner_guard, ai, self.core.move_as_group)
            .is_err()
        {
            return StateReturnType::Failure;
        }
        // C++ AIStates.cpp:4050-4054: onEnter re-assigns adjustsDestination after
        // computeGoal - the final segment adjusts iff doing ground movement, even
        // when computeGoal cleared it for an off-map goal.
        if !self.core.has_next_waypoint() {
            self.core.adjusts_destination = ai.is_doing_ground_movement();
        }
        if self.core.adjusts_destination
            && ai.is_doing_ground_movement()
            && !ai.adjust_destination(&mut self.core.goal_position)
        {
            return StateReturnType::Failure;
        }
        if self.core.compute_path(ai).is_err() {
            return StateReturnType::Failure;
        }
        ai.set_desired_speed(speed);
        let extra = self.core.calc_extra_path_distance_with_runtime(Some(&*ai));
        if ai.set_path_extra_distance(extra).is_err() {
            return StateReturnType::Failure;
        }
        if self.core.adjusts_destination {
            let _ = ai.update_goal_position(&self.core.goal_position, self.core.goal_layer);
        }
        StateReturnType::Continue
    }

    fn update(&mut self) -> StateReturnType {
        self.cpp_on_update().unwrap_or(StateReturnType::Failure)
    }

    fn update_with_ai(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> StateReturnType {
        if self.core.resolve_loaded_waypoints(Some(&*ai)).is_err() {
            return StateReturnType::Failure;
        }
        if self.core.frames_sleeping > 0 {
            self.core.frames_sleeping = self.core.frames_sleeping.saturating_sub(1);
            return StateReturnType::Continue;
        }
        if self.core.current_waypoint.is_none() {
            return StateReturnType::Success;
        }
        if self.core.is_follow_waypoint_path_state
            && (ai.get_mood_matrix_action_adjustment(MoodMatrixAction::Move)
                & mood_matrix_adjustment::ACTION_TO_ATTACK_MOVE)
                != 0
        {
            if let Some(owner) = self.base.get_machine_owner() {
                if let Ok(mut owner_guard) = owner.write() {
                    owner_guard.ai_pending_attack_follow_waypoint = self
                        .core
                        .current_waypoint
                        .as_ref()
                        .map(|waypoint| waypoint.id);
                    owner_guard.ai_pending_attack_follow_as_team = true;
                }
            }
        }
        let Some(owner) = self.base.get_machine_owner() else {
            return StateReturnType::Failure;
        };
        let Ok(owner_guard) = owner.read() else {
            return StateReturnType::Failure;
        };
        if self.core.move_as_group {
            if let Some(team) = owner_guard.get_team() {
                if let Ok(team_guard) = team.read() {
                    if team_guard.get_current_waypoint_id()
                        != self.core.current_waypoint.as_ref().map(|w| w.id)
                    {
                        self.core.prior_waypoint = self.core.current_waypoint.clone();
                        self.core.current_waypoint = team_guard
                            .get_current_waypoint_id()
                            .and_then(resolve_waypoint_by_id);
                        if self.core.current_waypoint.is_none() {
                            return StateReturnType::Success;
                        }
                        if self
                            .core
                            .compute_goal(&self.base, &owner_guard, ai, self.core.move_as_group)
                            .is_err()
                        {
                            return StateReturnType::Failure;
                        }
                        if self.core.adjusts_destination
                            && ai.is_doing_ground_movement()
                            && !ai.adjust_destination(&mut self.core.goal_position)
                        {
                            return StateReturnType::Failure;
                        }
                        ai.friend_starting_move();
                        if self.core.compute_path(ai).is_err() {
                            return StateReturnType::Failure;
                        }
                        if self.core.adjusts_destination {
                            let _ = ai.update_goal_position(
                                &self.core.goal_position,
                                self.core.goal_layer,
                            );
                        }
                    }
                }
            }
        }
        let frames_blocked = ai.get_num_frames_blocked();
        if ai.is_blocked_and_stuck() || frames_blocked > 2 * LOGICFRAMES_PER_SECOND {
            let _ = self.core.compute_path(ai);
        }
        let close_enough = {
            let mut __close = 5.0;
            ai.with_cur_locomotor(&mut |loco| __close = loco.get_close_enough_dist());
            __close
        };
        if ai.get_locomotor_distance_to_goal(self.base.get_machine_goal_position()) > close_enough {
            return StateReturnType::Continue;
        }
        let next = self.core.get_next_waypoint(&self.base);
        self.core.current_waypoint = next.clone();
        let prior_id = self.core.prior_waypoint.as_ref().map(|w| w.id);
        if let Some(prior) = prior_id {
            ai.set_prior_waypoint_id(prior);
        }
        let team = owner_guard.get_team();
        drop(owner_guard);
        if let Some(current) = next.as_ref() {
            ai.set_current_waypoint_id(current.id);
            if let Some(team) = team {
                if let Ok(mut team_guard) = team.write() {
                    team_guard.set_current_waypoint_id(Some(current.id));
                }
            }
        }
        if next.is_none() {
            ai.set_completed_waypoint_id(prior_id);
            return StateReturnType::Success;
        }
        let Some(owner) = self.base.get_machine_owner() else {
            return StateReturnType::Failure;
        };
        let Ok(owner_guard) = owner.read() else {
            return StateReturnType::Failure;
        };
        if self
            .core
            .compute_goal(&self.base, &owner_guard, ai, self.core.move_as_group)
            .is_err()
        {
            return StateReturnType::Failure;
        }
        if self.core.adjusts_destination
            && ai.is_doing_ground_movement()
            && !ai.adjust_destination(&mut self.core.goal_position)
        {
            return StateReturnType::Failure;
        }
        ai.friend_starting_move();
        if self.core.compute_path(ai).is_err() {
            return StateReturnType::Failure;
        }
        if self.core.adjusts_destination {
            let _ = ai.update_goal_position(&self.core.goal_position, self.core.goal_layer);
        }
        StateReturnType::Continue
    }

    fn on_exit(&mut self, _status: StateExitType) {
        let _ = self.cpp_on_exit(_status);
    }

    fn xfer_snapshot(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        Snapshotable::xfer(self, xfer)
    }
}

impl CppState for AIFollowWaypointPathAsTeamState {
    fn base_state(&self) -> &State {
        &self.base
    }

    fn base_state_mut(&mut self) -> &mut State {
        &mut self.base
    }

    fn cpp_xfer_snapshot(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        Snapshotable::xfer(self, xfer)
    }

    fn cpp_on_enter(&mut self) -> Result<StateReturnType, String> {
        self.waypoint_enter(None, None)
    }

    fn cpp_on_enter_with_ai(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> Result<StateReturnType, String> {
        self.waypoint_enter(Some(ai), None)
    }

    fn cpp_on_enter_with_control(
        &mut self,
        control: &mut crate::state_machine::StateMachineControl,
        ai: Option<&mut dyn crate::modules::ai_state_runtime::AiStateRuntime>,
    ) -> Result<StateReturnType, String> {
        self.waypoint_enter(ai, Some(control))
    }

    fn cpp_on_update(&mut self) -> Result<StateReturnType, String> {
        self.waypoint_update(None, None)
    }

    fn cpp_on_update_with_ai(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> Result<StateReturnType, String> {
        self.waypoint_update(Some(ai), None)
    }

    fn cpp_on_update_with_control(
        &mut self,
        control: &mut crate::state_machine::StateMachineControl,
        ai: Option<&mut dyn crate::modules::ai_state_runtime::AiStateRuntime>,
        _machine_locked: bool,
    ) -> Result<StateReturnType, String> {
        self.waypoint_update(ai, Some(control))
    }

    fn cpp_on_exit(&mut self, _exit: StateExitType) -> Result<(), String> {
        if let Some(owner) = self.base.get_machine_owner() {
            if let Ok(mut owner_guard) = owner.lock() {
                owner_guard.ai_pending_precise_z = Some(false);
            }
        }
        Ok(())
    }

    fn cpp_is_attack(&self) -> bool {
        false
    }
}

impl AIFollowWaypointPathAsTeamState {
    fn waypoint_enter(
        &mut self,
        mut borrowed: Option<&mut dyn crate::modules::ai_state_runtime::AiStateRuntime>,
        mut control: Option<&mut crate::state_machine::StateMachineControl>,
    ) -> Result<StateReturnType, String> {
        self.core.append_goal_position = false;
        self.core.prior_waypoint = None;
        self.core.pending_waypoints = None;
        self.core.frames_sleeping = 0;
        self.core.group_offset = Coord2D::new(0.0, 0.0);
        self.core.angle = 0.0;

        let waypoint_id = control
            .as_deref()
            .and_then(|control| control.get_goal_waypoint())
            .or_else(|| {
                self.base
                    .machine
                    .as_ref()
                    .and_then(|weak| weak.upgrade())
                    .and_then(|machine| {
                        machine
                            .try_lock()
                            .ok()
                            .and_then(|guard| guard.get_goal_waypoint())
                    })
            })
            .or(self.base.goal_waypoint_copied);
        self.core.current_waypoint =
            waypoint_id.and_then(|id| resolve_waypoint_for_runtime(id, borrowed.as_deref()));
        if self.core.current_waypoint.is_none() && !self.core.move_as_group {
            return Ok(StateReturnType::Failure);
        }
        if let Some(current) = self.core.current_waypoint.as_ref() {
            if let Some(control) = control.as_deref_mut() {
                control.set_goal_position(current.position);
            } else if let Some(machine) = self.base.machine.as_ref().and_then(|weak| weak.upgrade())
            {
                if let Ok(mut guard) = machine.try_lock() {
                    guard.set_goal_position(current.position);
                }
            }
        }
        let owner = self
            .base
            .get_machine_owner()
            .ok_or_else(|| "follow waypoint path missing owner".to_string())?;
        let owner_guard = owner
            .lock()
            .map_err(|_| "follow waypoint owner lock poisoned".to_string())?;
        let ai_arc;
        let mut locked_ai;
        let ai_guard: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime =
            if let Some(ai) = borrowed.as_mut() {
                *ai
            } else {
                ai_arc = owner_guard
                    .get_ai_update_interface()
                    .ok_or_else(|| "follow waypoint path missing AIUpdateInterface".to_string())?;
                locked_ai = ai_arc
                    .lock()
                    .map_err(|_| "follow waypoint path AI lock poisoned".to_string())?;
                &mut crate::modules::ai_state_runtime::AiUpdateRuntimeAdapter(&mut *locked_ai)
            };
        let mut speed = FAST_AS_POSSIBLE;
        if self.core.move_as_group {
            if self.core.current_waypoint.is_none() {
                if let Some(team_arc) = owner_guard.get_team() {
                    if let Ok(team) = team_arc.read() {
                        self.core.current_waypoint = team
                            .get_current_waypoint_id()
                            .and_then(|id| ai_guard.waypoint_by_id(id));
                    }
                }
            }
            if let Some(current) = self.core.current_waypoint.as_ref() {
                if let Some(team) = owner_guard.get_team() {
                    if let Ok(mut team_guard) = team.write() {
                        team_guard.set_current_waypoint_id(Some(current.id));
                    }
                }
            }
        }
        let owner_is_projectile = owner_guard.is_kind_of(KindOf::Projectile);
        drop(owner_guard);
        if self.core.move_as_group {
            if ai_guard.world().is_some() {
                let motion = supplied_group_motion(ai_guard, &owner)?;
                speed = motion.0;
                self.core.group_offset = motion.1;
            } else {
                let owner_guard = owner.read().map_err(|_| "waypoint group owner poisoned")?;
                if let Some(group_id) = owner_guard.get_group_id() {
                    let ai_store = the_ai();
                    if let Ok(ai_lock) = ai_store.read() {
                        if let Some(group) = ai_lock.find_group(group_id) {
                            if let Ok(mut group_guard) = group.write() {
                                speed = group_guard.get_speed();
                                if let Some(center) = group_guard.get_center() {
                                    let pos = owner_guard.get_position();
                                    self.core.group_offset.x = pos.x - center.x;
                                    self.core.group_offset.y = pos.y - center.y;
                                }
                            }
                        }
                    }
                }
            }
        }

        self.core.compute_goal_with_control(
            &self.base,
            &mut *ai_guard,
            self.core.move_as_group,
            owner_is_projectile,
            control.as_deref_mut(),
        )?;
        // C++ AIStates.cpp:4050-4054: onEnter re-assigns adjustsDestination after
        // computeGoal - the final segment adjusts iff doing ground movement, even
        // when computeGoal cleared it for an off-map goal.
        if !self.core.has_next_waypoint() {
            self.core.adjusts_destination = ai_guard.is_doing_ground_movement();
        }
        if self.core.adjusts_destination && ai_guard.is_doing_ground_movement() {
            if !ai_guard.adjust_destination(&mut self.core.goal_position) {
                return Ok(StateReturnType::Failure);
            }
        }
        self.core.compute_path(&mut *ai_guard)?;
        ai_guard.set_desired_speed(speed);
        let extra = self
            .core
            .calc_extra_path_distance_with_runtime(Some(&*ai_guard));
        ai_guard
            .set_path_extra_distance(extra)
            .map_err(|e| e.to_string())?;
        if self.core.adjusts_destination {
            let _ = ai_guard.update_goal_position(&self.core.goal_position, self.core.goal_layer);
        }
        Ok(StateReturnType::Continue)
    }
}

impl AIFollowWaypointPathAsTeamState {
    fn waypoint_update(
        &mut self,
        mut borrowed: Option<&mut dyn crate::modules::ai_state_runtime::AiStateRuntime>,
        mut control: Option<&mut crate::state_machine::StateMachineControl>,
    ) -> Result<StateReturnType, String> {
        self.core.resolve_loaded_waypoints(borrowed.as_deref())?;
        if self.core.frames_sleeping > 0 {
            self.core.frames_sleeping = self.core.frames_sleeping.saturating_sub(1);
            return Ok(StateReturnType::Continue);
        }

        let owner = self
            .base
            .get_machine_owner()
            .ok_or_else(|| "follow waypoint path missing owner".to_string())?;
        let owner_guard = owner
            .read()
            .map_err(|_| "follow waypoint owner lock poisoned".to_string())?;
        let team = owner_guard.get_team();
        let group_id = owner_guard.get_group_id();
        let is_skirmish_ai = owner_guard
            .with_controlling_player(|player| player.is_skirmish_ai())
            .unwrap_or(false);
        let owner_is_projectile = owner_guard.is_kind_of(KindOf::Projectile);
        let ai_arc = if borrowed.is_none() {
            Some(
                owner_guard
                    .get_ai_update_interface()
                    .ok_or_else(|| "follow waypoint path missing AIUpdateInterface".to_string())?,
            )
        } else {
            None
        };
        drop(owner_guard);

        let mut locked_ai;
        let ai_guard: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime =
            if let Some(ai) = borrowed.as_mut() {
                *ai
            } else {
                locked_ai = ai_arc
                    .as_ref()
                    .unwrap()
                    .lock()
                    .map_err(|_| "follow waypoint path AI lock poisoned".to_string())?;
                &mut crate::modules::ai_state_runtime::AiUpdateRuntimeAdapter(&mut *locked_ai)
            };

        if self.core.current_waypoint.is_none() {
            return Ok(StateReturnType::Success);
        }
        if let (Some(control), Some(current)) =
            (control.as_deref_mut(), self.core.current_waypoint.as_ref())
        {
            control.set_goal_position(current.position);
        }
        if self.core.is_follow_waypoint_path_state
            && (ai_guard.get_mood_matrix_action_adjustment(MoodMatrixAction::Move)
                & mood_matrix_adjustment::ACTION_TO_ATTACK_MOVE)
                != 0
        {
            let waypoint = self
                .core
                .current_waypoint
                .as_ref()
                .map(|waypoint| waypoint.id);
            if let Ok(mut owner_guard) = owner.write() {
                owner_guard.ai_pending_attack_follow_waypoint = waypoint;
                owner_guard.ai_pending_attack_follow_as_team = self.core.move_as_group;
            }
        }
        if self.core.append_goal_position
            && !ai_guard.is_waiting_for_path()
            && ai_guard.get_path().is_some()
        {
            ai_guard.append_goal_position_to_path(&self.core.goal_position)?;
            self.core.append_goal_position = false;
        }
        if self.core.move_as_group {
            if let Some(team) = team.as_ref() {
                let waypoint_id = team
                    .read()
                    .ok()
                    .and_then(|team| team.get_current_waypoint_id());
                if waypoint_id
                    != self
                        .core
                        .current_waypoint
                        .as_ref()
                        .map(|waypoint| waypoint.id)
                {
                    self.core.prior_waypoint = self.core.current_waypoint.clone();
                    self.core.current_waypoint =
                        waypoint_id.and_then(|id| ai_guard.waypoint_by_id(id));
                    if self.core.current_waypoint.is_none() {
                        return Ok(StateReturnType::Success);
                    }
                    self.core.compute_goal_with_control(
                        &self.base,
                        &mut *ai_guard,
                        false,
                        owner_is_projectile,
                        control.as_deref_mut(),
                    )?;
                    if self.core.adjusts_destination
                        && ai_guard.is_doing_ground_movement()
                        && !ai_guard.adjust_destination(&mut self.core.goal_position)
                    {
                        return Ok(StateReturnType::Failure);
                    }
                    if let Some(control) = control.as_deref_mut() {
                        control.set_goal_position(self.core.goal_position);
                    }
                    ai_guard.friend_starting_move();
                    self.core.compute_path(&mut *ai_guard)?;
                    if self.core.adjusts_destination {
                        let _ = ai_guard
                            .update_goal_position(&self.core.goal_position, self.core.goal_layer);
                    }
                }
            }
        }
        let frames_blocked = ai_guard.get_num_frames_blocked();
        if ai_guard.is_blocked_and_stuck() || frames_blocked > 2 * LOGICFRAMES_PER_SECOND {
            let _ = self.core.compute_path(&mut *ai_guard);
        }
        let close_enough = {
            let mut close = 5.0;
            ai_guard.with_cur_locomotor(&mut |loco| close = loco.get_close_enough_dist());
            close
        };
        let goal = control
            .as_deref()
            .map(|control| control.get_goal_position())
            .or_else(|| self.base.get_machine_goal_position());
        let mut status = if ai_guard.get_locomotor_distance_to_goal(goal) <= close_enough {
            StateReturnType::Success
        } else {
            StateReturnType::Continue
        };
        if self.core.move_as_group && is_skirmish_ai {
            if let Some(group_id) = group_id {
                if let Ok(ai_store) = the_ai().read() {
                    if let Some(group) = ai_store.find_group(group_id) {
                        if let Ok(group) = group.read() {
                            if let Some(center) = group.get_center() {
                                let dx = center.x - self.core.goal_position.x;
                                let dy = center.y - self.core.goal_position.y;
                                let distance = (dx * dx + dy * dy).sqrt();
                                let fudge = group.get_count() as f32
                                    * ai_store.get_ai_data().skirmish_group_fudge_value;
                                if distance <= fudge {
                                    status = StateReturnType::Success;
                                }
                            }
                        }
                    }
                }
            }
        }
        if status != StateReturnType::Continue {
            let next = self.core.get_next_waypoint_with_control(
                &self.base,
                control.as_deref_mut(),
                Some(&mut *ai_guard),
            )?;
            self.core.current_waypoint = next.clone();
            let prior_id = self
                .core
                .prior_waypoint
                .as_ref()
                .map(|waypoint| waypoint.id);
            if let Some(prior_id) = prior_id {
                ai_guard.set_prior_waypoint_id(prior_id);
            }
            if let Some(current) = next.as_ref() {
                ai_guard.set_current_waypoint_id(current.id);
            }
            if next.is_none() {
                ai_guard.set_completed_waypoint_id(prior_id);
                return Ok(StateReturnType::Success);
            }
            self.core.compute_goal_with_control(
                &self.base,
                &mut *ai_guard,
                false,
                owner_is_projectile,
                control.as_deref_mut(),
            )?;
            if self.core.adjusts_destination
                && ai_guard.is_doing_ground_movement()
                && !ai_guard.adjust_destination(&mut self.core.goal_position)
            {
                return Ok(StateReturnType::Failure);
            }
            if let Some(control) = control.as_deref_mut() {
                control.set_goal_position(self.core.goal_position);
            }
            ai_guard.friend_starting_move();
            self.core.compute_path(&mut *ai_guard)?;
            if self.core.adjusts_destination {
                let _ =
                    ai_guard.update_goal_position(&self.core.goal_position, self.core.goal_layer);
            }
            if self.core.move_as_group {
                if let (Some(team), Some(current)) =
                    (team.as_ref(), self.core.current_waypoint.as_ref())
                {
                    if let Ok(mut team) = team.write() {
                        team.set_current_waypoint_id(Some(current.id));
                    }
                }
            }
            return Ok(StateReturnType::Continue);
        }
        Ok(status)
    }
}

/// Follow waypoint path exact as team (no pathfinding, follow waypoint links exactly).
#[derive(Debug)]
pub struct AIFollowWaypointPathAsTeamExactState {
    pub(crate) base: State,
    pub(crate) move_as_group: bool,
    pub(crate) last_waypoint: Option<Arc<Waypoint>>,
    movement: AIMoveToState,
    pending_last_waypoint: Option<WaypointId>,
}

impl AIFollowWaypointPathAsTeamExactState {
    pub(crate) fn resolve_last_waypoint(
        &mut self,
        ai: Option<&dyn crate::modules::ai_state_runtime::AiStateRuntime>,
    ) -> Result<(), String> {
        if let Some(id) = self.pending_last_waypoint {
            let waypoint = resolve_waypoint_for_runtime(id, ai).ok_or_else(|| {
                format!("saved exact waypoint {id} is missing from the driving terrain")
            })?;
            self.last_waypoint = Some(waypoint);
            self.pending_last_waypoint = None;
        }
        Ok(())
    }

    fn exact_update(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> Result<StateReturnType, String> {
        self.resolve_last_waypoint(Some(ai))?;
        ai.set_can_path_through_units(true)
            .map_err(|error| error.to_string())?;
        if let Some(owner) = self.base.get_machine_owner() {
            self.movement.base.bind_owner(&owner);
        }
        self.movement.base.goal_position_copied = self.base.goal_position_copied;
        self.movement.base.goal_object_id = self.base.goal_object_id;
        self.movement.cpp_on_update_with_ai(ai)
    }

    pub fn new(machine: &StateMachine) -> Self {
        Self {
            base: State::new(machine, "AIFollowWaypointPathAsTeamExact"),
            move_as_group: true,
            last_waypoint: None,
            movement: {
                let mut movement = AIMoveToState::new(machine);
                movement.is_move_to = false;
                movement
            },
            pending_last_waypoint: None,
        }
    }
}

impl StateImplementation for AIFollowWaypointPathAsTeamExactState {
    fn on_enter(&mut self) -> StateReturnType {
        self.cpp_on_enter().unwrap_or(StateReturnType::Failure)
    }

    fn on_enter_with_waypoint(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
        _goal_id: crate::common::ObjectID,
        _goal_pos: Coord3D,
        waypoint: Option<crate::waypoint::WaypointId>,
    ) -> StateReturnType {
        let Some(current) = waypoint.and_then(|id| ai.waypoint_by_id(id)) else {
            return StateReturnType::Failure;
        };
        let Some(owner) = self.base.get_machine_owner() else {
            return StateReturnType::Failure;
        };
        let Ok(owner_guard) = owner.read() else {
            return StateReturnType::Failure;
        };
        let mut speed = FAST_AS_POSSIBLE;
        let mut group_offset = Coord2D::new(0.0, 0.0);
        if self.move_as_group {}
        drop(owner_guard);
        if self.move_as_group {
            if ai.world().is_some() {
                let motion = match supplied_group_motion(ai, &owner) {
                    Ok(motion) => motion,
                    Err(_) => return StateReturnType::Failure,
                };
                speed = motion.0;
                group_offset = motion.1;
            } else {
                let Ok(owner_guard) = owner.read() else {
                    return StateReturnType::Failure;
                };
                if let Some(group_id) = owner_guard.get_group_id() {
                    if let Ok(ai_lock) = the_ai().read() {
                        if let Some(group) = ai_lock.find_group(group_id) {
                            if let Ok(mut group_guard) = group.write() {
                                speed = group_guard.get_speed();
                                if let Some(center) = group_guard.get_center() {
                                    let pos = owner_guard.get_position();
                                    group_offset.x = pos.x - center.x;
                                    group_offset.y = pos.y - center.y;
                                }
                            }
                        }
                    }
                }
            }
        }

        let _ = ai.set_can_path_through_units(true);
        if let Some(owner) = self.base.get_machine_owner() {
            self.movement.base.bind_owner(&owner);
        }
        self.movement.base.goal_position_copied = self.base.goal_position_copied;
        self.movement.base.goal_object_id = self.base.goal_object_id;
        self.movement.set_adjusts_destination(false);
        let status = match self.movement.enter_authored_segment(ai, current.position) {
            Ok(status) => status,
            Err(_) => return StateReturnType::Failure,
        };
        if ai.set_path_from_waypoint(&current, &group_offset).is_err() {
            return StateReturnType::Failure;
        }
        let _ = ai.set_allow_invalid_position(true);
        ai.set_desired_speed(speed);
        self.last_waypoint = Some(current);
        self.pending_last_waypoint = None;
        status
    }

    fn update(&mut self) -> StateReturnType {
        self.cpp_on_update().unwrap_or(StateReturnType::Failure)
    }

    fn update_with_ai(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> StateReturnType {
        self.exact_update(ai).unwrap_or(StateReturnType::Failure)
    }

    fn on_exit(&mut self, status: StateExitType) {
        let _ = self.cpp_on_exit(status);
    }

    fn xfer_snapshot(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        Snapshotable::xfer(self, xfer)
    }
}

impl CppState for AIFollowWaypointPathAsTeamExactState {
    fn base_state(&self) -> &State {
        &self.base
    }

    fn base_state_mut(&mut self) -> &mut State {
        &mut self.base
    }

    fn cpp_xfer_snapshot(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        Snapshotable::xfer(self, xfer)
    }

    fn cpp_on_enter(&mut self) -> Result<StateReturnType, String> {
        self.exact_team_enter(None, None)
    }
    fn cpp_on_enter_with_ai(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> Result<StateReturnType, String> {
        self.exact_team_enter(Some(ai), None)
    }
    fn cpp_on_enter_with_control(
        &mut self,
        control: &mut crate::state_machine::StateMachineControl,
        ai: Option<&mut dyn crate::modules::ai_state_runtime::AiStateRuntime>,
    ) -> Result<StateReturnType, String> {
        self.exact_team_enter(ai, Some(control))
    }

    fn cpp_on_update_with_control(
        &mut self,
        _control: &mut crate::state_machine::StateMachineControl,
        ai: Option<&mut dyn crate::modules::ai_state_runtime::AiStateRuntime>,
        _machine_locked: bool,
    ) -> Result<StateReturnType, String> {
        match ai {
            Some(ai) => self.exact_update(ai),
            None => self.cpp_on_update(),
        }
    }

    fn cpp_on_exit_with_ai(
        &mut self,
        exit: StateExitType,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> Result<(), String> {
        self.resolve_last_waypoint(Some(ai))?;
        if let Some(owner) = self.base.get_machine_owner() {
            self.movement.base.bind_owner(&owner);
        }
        self.movement.base.goal_position_copied = self.base.goal_position_copied;
        self.movement.base.goal_object_id = self.base.goal_object_id;
        self.movement.cpp_on_exit_with_ai(exit, ai)?;
        ai.set_completed_waypoint_id(self.last_waypoint.as_ref().map(|waypoint| waypoint.id));
        ai.set_can_path_through_units(false)
            .map_err(|error| error.to_string())?;
        ai.set_allow_invalid_position(false)
            .map_err(|error| error.to_string())?;
        Ok(())
    }

    fn cpp_on_update(&mut self) -> Result<StateReturnType, String> {
        let owner = self
            .base
            .get_machine_owner()
            .ok_or_else(|| "follow waypoint exact missing owner".to_string())?;
        let mut owner_guard = owner
            .lock()
            .map_err(|_| "follow waypoint exact owner lock poisoned".to_string())?;
        owner_guard.ai_pending_path_through_units = Some(true);
        if !owner_guard.ai_fire_is_moving && owner_guard.ai_fire_waypoint_queue_empty {
            return Ok(StateReturnType::Success);
        }

        Ok(StateReturnType::Continue)
    }

    fn cpp_on_exit(&mut self, _exit: StateExitType) -> Result<(), String> {
        if let Some(owner) = self.base.get_machine_owner() {
            if let Ok(mut owner_guard) = owner.lock() {
                if let Some(last) = self.last_waypoint.as_ref() {
                    owner_guard.ai_pending_completed_waypoint = Some(last.id);
                }
                owner_guard.ai_pending_path_through_units = Some(false);
                owner_guard.ai_pending_allow_invalid_position = Some(false);
            }
        }
        Ok(())
    }
}

impl AIFollowWaypointPathAsTeamExactState {
    fn exact_team_enter(
        &mut self,
        mut borrowed: Option<&mut dyn crate::modules::ai_state_runtime::AiStateRuntime>,
        mut control: Option<&mut crate::state_machine::StateMachineControl>,
    ) -> Result<StateReturnType, String> {
        let waypoint_id = control
            .as_deref()
            .and_then(|control| control.get_goal_waypoint())
            .or_else(|| {
                self.base
                    .machine
                    .as_ref()
                    .and_then(|weak| weak.upgrade())
                    .and_then(|machine| {
                        machine
                            .try_lock()
                            .ok()
                            .and_then(|guard| guard.get_goal_waypoint())
                    })
            })
            .or(self.base.goal_waypoint_copied);
        let current = waypoint_id
            .and_then(|id| resolve_waypoint_for_runtime(id, borrowed.as_deref()))
            .ok_or_else(|| "follow waypoint exact missing waypoint".to_string())?;
        if let Some(control) = control.as_deref_mut() {
            control.set_goal_position(current.position);
        } else if let Some(machine) = self.base.machine.as_ref().and_then(|weak| weak.upgrade()) {
            if let Ok(mut guard) = machine.try_lock() {
                guard.set_goal_position(current.position);
            }
        }
        let owner = self
            .base
            .get_machine_owner()
            .ok_or_else(|| "follow waypoint exact missing owner".to_string())?;
        let owner_guard = owner
            .lock()
            .map_err(|_| "follow waypoint exact owner lock poisoned".to_string())?;
        let ai_arc;
        let mut locked_ai;
        let ai_guard: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime =
            if let Some(ai) = borrowed.as_mut() {
                *ai
            } else {
                ai_arc = owner_guard
                    .get_ai_update_interface()
                    .ok_or_else(|| "follow waypoint exact missing AIUpdateInterface".to_string())?;
                locked_ai = ai_arc
                    .lock()
                    .map_err(|_| "follow waypoint exact AI lock poisoned".to_string())?;
                &mut crate::modules::ai_state_runtime::AiUpdateRuntimeAdapter(&mut *locked_ai)
            };
        let mut speed = FAST_AS_POSSIBLE;
        let mut group_offset = Coord2D::new(0.0, 0.0);
        if self.move_as_group {}
        drop(owner_guard);
        if self.move_as_group {
            if ai_guard.world().is_some() {
                let motion = supplied_group_motion(ai_guard, &owner)?;
                speed = motion.0;
                group_offset = motion.1;
            } else {
                let owner_guard = owner.read().map_err(|_| "waypoint group owner poisoned")?;
                if let Some(group_id) = owner_guard.get_group_id() {
                    let ai_store = the_ai();
                    if let Ok(ai_lock) = ai_store.read() {
                        if let Some(group) = ai_lock.find_group(group_id) {
                            if let Ok(mut group_guard) = group.write() {
                                speed = group_guard.get_speed();
                                if let Some(center) = group_guard.get_center() {
                                    let pos = owner_guard.get_position();
                                    group_offset.x = pos.x - center.x;
                                    group_offset.y = pos.y - center.y;
                                }
                            }
                        }
                    }
                }
            }
        }

        let _ = ai_guard.set_can_path_through_units(true);
        if let Some(owner) = self.base.get_machine_owner() {
            self.movement.base.bind_owner(&owner);
        }
        self.movement.base.goal_position_copied = self.base.goal_position_copied;
        self.movement.base.goal_object_id = self.base.goal_object_id;
        self.movement.set_adjusts_destination(false);
        let status = self
            .movement
            .enter_authored_segment(ai_guard, current.position)?;
        ai_guard.set_path_from_waypoint(&current, &group_offset)?;
        let _ = ai_guard.set_allow_invalid_position(true);
        ai_guard.set_desired_speed(speed);
        self.last_waypoint = Some(current);
        self.pending_last_waypoint = None;
        Ok(status)
    }
}

/// Follow waypoint path as individuals
#[derive(Debug)]
pub struct AIFollowWaypointPathAsIndividualsState {
    pub(crate) base: State,
    pub(crate) core: FollowWaypointPathCore,
}

impl AIFollowWaypointPathAsIndividualsState {
    pub fn new(machine: &StateMachine) -> Self {
        Self {
            base: State::new(machine, "AIFollowWaypointPathAsIndividuals"),
            core: FollowWaypointPathCore::new(false, true),
        }
    }
}

impl StateImplementation for AIFollowWaypointPathAsIndividualsState {
    fn on_enter(&mut self) -> StateReturnType {
        self.cpp_on_enter().unwrap_or(StateReturnType::Failure)
    }

    fn on_enter_with_waypoint(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
        _goal_id: crate::common::ObjectID,
        _goal_pos: Coord3D,
        waypoint: Option<crate::waypoint::WaypointId>,
    ) -> StateReturnType {
        self.core.append_goal_position = false;
        self.core.prior_waypoint = None;
        self.core.pending_waypoints = None;
        self.core.frames_sleeping = 0;
        self.core.group_offset = Coord2D::new(0.0, 0.0);
        self.core.angle = 0.0;
        self.core.current_waypoint = waypoint.and_then(|id| ai.waypoint_by_id(id));
        if self.core.current_waypoint.is_none() && !self.core.move_as_group {
            return StateReturnType::Failure;
        }
        let Some(owner) = self.base.get_machine_owner() else {
            return StateReturnType::Failure;
        };
        let Ok(owner_guard) = owner.read() else {
            return StateReturnType::Failure;
        };
        if self
            .core
            .compute_goal(&self.base, &owner_guard, ai, false)
            .is_err()
        {
            return StateReturnType::Failure;
        }
        // C++ AIStates.cpp:4050-4054: onEnter re-assigns adjustsDestination after
        // computeGoal - the final segment adjusts iff doing ground movement, even
        // when computeGoal cleared it for an off-map goal.
        if !self.core.has_next_waypoint() {
            self.core.adjusts_destination = ai.is_doing_ground_movement();
        }
        if self.core.adjusts_destination
            && ai.is_doing_ground_movement()
            && !ai.adjust_destination(&mut self.core.goal_position)
        {
            return StateReturnType::Failure;
        }
        if self.core.compute_path(ai).is_err() {
            return StateReturnType::Failure;
        }
        ai.set_desired_speed(FAST_AS_POSSIBLE);
        let extra = self.core.calc_extra_path_distance_with_runtime(Some(&*ai));
        if ai.set_path_extra_distance(extra).is_err() {
            return StateReturnType::Failure;
        }
        if self.core.adjusts_destination {
            let _ = ai.update_goal_position(&self.core.goal_position, self.core.goal_layer);
        }
        StateReturnType::Continue
    }

    fn update(&mut self) -> StateReturnType {
        self.cpp_on_update().unwrap_or(StateReturnType::Failure)
    }

    fn update_with_ai(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> StateReturnType {
        if self.core.resolve_loaded_waypoints(Some(&*ai)).is_err() {
            return StateReturnType::Failure;
        }
        if self.core.frames_sleeping > 0 {
            self.core.frames_sleeping = self.core.frames_sleeping.saturating_sub(1);
            return StateReturnType::Continue;
        }
        if self.core.current_waypoint.is_none() {
            return StateReturnType::Success;
        }
        if self.core.is_follow_waypoint_path_state
            && (ai.get_mood_matrix_action_adjustment(MoodMatrixAction::Move)
                & mood_matrix_adjustment::ACTION_TO_ATTACK_MOVE)
                != 0
        {
            if let Some(owner) = self.base.get_machine_owner() {
                if let Ok(mut owner_guard) = owner.write() {
                    owner_guard.ai_pending_attack_follow_waypoint = self
                        .core
                        .current_waypoint
                        .as_ref()
                        .map(|waypoint| waypoint.id);
                    owner_guard.ai_pending_attack_follow_as_team = self.core.move_as_group;
                }
            }
        }
        let Some(owner) = self.base.get_machine_owner() else {
            return StateReturnType::Failure;
        };
        let Ok(owner_guard) = owner.read() else {
            return StateReturnType::Failure;
        };
        if self.core.append_goal_position && !ai.is_waiting_for_path() && ai.get_path().is_some() {
            if ai
                .append_goal_position_to_path(&self.core.goal_position)
                .is_err()
            {
                return StateReturnType::Failure;
            }
            self.core.append_goal_position = false;
        }
        let frames_blocked = ai.get_num_frames_blocked();
        let blocked = ai.is_blocked_and_stuck() || frames_blocked > 2 * LOGICFRAMES_PER_SECOND;
        if blocked {
            let _ = self.core.compute_path(ai);
        }
        let close_enough = {
            let mut __close = 5.0;
            ai.with_cur_locomotor(&mut |loco| __close = loco.get_close_enough_dist());
            __close
        };
        if ai.get_locomotor_distance_to_goal(self.base.get_machine_goal_position()) > close_enough {
            return StateReturnType::Continue;
        }
        let next = self.core.get_next_waypoint(&self.base);
        self.core.current_waypoint = next.clone();
        let prior_id = self.core.prior_waypoint.as_ref().map(|w| w.id);
        if let Some(prior) = prior_id {
            ai.set_prior_waypoint_id(prior);
        }
        if let Some(current) = next.as_ref() {
            ai.set_current_waypoint_id(current.id);
        }
        if next.is_none() {
            ai.set_completed_waypoint_id(prior_id);
            return StateReturnType::Success;
        }
        if self
            .core
            .compute_goal(&self.base, &owner_guard, ai, false)
            .is_err()
        {
            return StateReturnType::Failure;
        }
        if self.core.adjusts_destination
            && ai.is_doing_ground_movement()
            && !ai.adjust_destination(&mut self.core.goal_position)
        {
            return StateReturnType::Failure;
        }
        ai.friend_starting_move();
        if self.core.compute_path(ai).is_err() {
            return StateReturnType::Failure;
        }
        if self.core.adjusts_destination {
            let _ = ai.update_goal_position(&self.core.goal_position, self.core.goal_layer);
        }
        StateReturnType::Continue
    }

    fn on_exit(&mut self, _status: StateExitType) {
        let _ = self.cpp_on_exit(_status);
    }

    fn xfer_snapshot(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        Snapshotable::xfer(self, xfer)
    }
}

impl CppState for AIFollowWaypointPathAsIndividualsState {
    fn base_state(&self) -> &State {
        &self.base
    }

    fn base_state_mut(&mut self) -> &mut State {
        &mut self.base
    }

    fn cpp_xfer_snapshot(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        Snapshotable::xfer(self, xfer)
    }

    fn cpp_on_enter(&mut self) -> Result<StateReturnType, String> {
        self.individuals_enter(None, None)
    }

    fn cpp_on_enter_with_ai(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> Result<StateReturnType, String> {
        self.individuals_enter(Some(ai), None)
    }

    fn cpp_on_enter_with_control(
        &mut self,
        control: &mut crate::state_machine::StateMachineControl,
        ai: Option<&mut dyn crate::modules::ai_state_runtime::AiStateRuntime>,
    ) -> Result<StateReturnType, String> {
        self.individuals_enter(ai, Some(control))
    }

    fn cpp_on_update(&mut self) -> Result<StateReturnType, String> {
        self.individuals_update(None, None)
    }

    fn cpp_on_update_with_ai(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> Result<StateReturnType, String> {
        self.individuals_update(Some(ai), None)
    }

    fn cpp_on_update_with_control(
        &mut self,
        control: &mut crate::state_machine::StateMachineControl,
        ai: Option<&mut dyn crate::modules::ai_state_runtime::AiStateRuntime>,
        _machine_locked: bool,
    ) -> Result<StateReturnType, String> {
        self.individuals_update(ai, Some(control))
    }

    fn cpp_on_exit(&mut self, _exit: StateExitType) -> Result<(), String> {
        if let Some(owner) = self.base.get_machine_owner() {
            if let Ok(mut owner_guard) = owner.lock() {
                owner_guard.ai_pending_precise_z = Some(false);
            }
        }
        Ok(())
    }

    fn cpp_is_attack(&self) -> bool {
        false
    }
}

impl AIFollowWaypointPathAsIndividualsState {
    fn individuals_enter(
        &mut self,
        mut borrowed: Option<&mut dyn crate::modules::ai_state_runtime::AiStateRuntime>,
        mut control: Option<&mut crate::state_machine::StateMachineControl>,
    ) -> Result<StateReturnType, String> {
        self.core.append_goal_position = false;
        self.core.prior_waypoint = None;
        self.core.pending_waypoints = None;
        self.core.frames_sleeping = 0;
        self.core.group_offset = Coord2D::new(0.0, 0.0);
        self.core.angle = 0.0;
        let waypoint_id = control
            .as_deref()
            .and_then(|control| control.get_goal_waypoint())
            .or_else(|| {
                self.base
                    .machine
                    .as_ref()
                    .and_then(|weak| weak.upgrade())
                    .and_then(|machine| {
                        machine
                            .try_lock()
                            .ok()
                            .and_then(|guard| guard.get_goal_waypoint())
                    })
            })
            .or(self.base.goal_waypoint_copied);
        self.core.current_waypoint =
            waypoint_id.and_then(|id| resolve_waypoint_for_runtime(id, borrowed.as_deref()));
        if self.core.current_waypoint.is_none() && !self.core.move_as_group {
            return Ok(StateReturnType::Failure);
        }
        if let Some(current) = self.core.current_waypoint.as_ref() {
            if let Some(control) = control.as_deref_mut() {
                control.set_goal_position(current.position);
            } else if let Some(machine) = self.base.machine.as_ref().and_then(|weak| weak.upgrade())
            {
                if let Ok(mut guard) = machine.try_lock() {
                    guard.set_goal_position(current.position);
                }
            }
        }
        let owner = self
            .base
            .get_machine_owner()
            .ok_or_else(|| "follow waypoint path missing owner".to_string())?;
        let owner_guard = owner
            .lock()
            .map_err(|_| "follow waypoint owner lock poisoned".to_string())?;
        let ai_arc;
        let mut locked_ai;
        let ai_guard: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime =
            if let Some(ai) = borrowed.as_mut() {
                *ai
            } else {
                ai_arc = owner_guard
                    .get_ai_update_interface()
                    .ok_or_else(|| "follow waypoint path missing AIUpdateInterface".to_string())?;
                locked_ai = ai_arc
                    .lock()
                    .map_err(|_| "follow waypoint path AI lock poisoned".to_string())?;
                &mut crate::modules::ai_state_runtime::AiUpdateRuntimeAdapter(&mut *locked_ai)
            };
        let owner_is_projectile = owner_guard.is_kind_of(KindOf::Projectile);
        drop(owner_guard);
        self.core.compute_goal_with_control(
            &self.base,
            &mut *ai_guard,
            false,
            owner_is_projectile,
            control.as_deref_mut(),
        )?;
        // C++ AIStates.cpp:4050-4054: onEnter re-assigns adjustsDestination after
        // computeGoal - the final segment adjusts iff doing ground movement, even
        // when computeGoal cleared it for an off-map goal.
        if !self.core.has_next_waypoint() {
            self.core.adjusts_destination = ai_guard.is_doing_ground_movement();
        }
        if self.core.adjusts_destination && ai_guard.is_doing_ground_movement() {
            if !ai_guard.adjust_destination(&mut self.core.goal_position) {
                return Ok(StateReturnType::Failure);
            }
        }
        self.core.compute_path(&mut *ai_guard)?;
        ai_guard.set_desired_speed(FAST_AS_POSSIBLE);
        let extra = self
            .core
            .calc_extra_path_distance_with_runtime(Some(&*ai_guard));
        ai_guard
            .set_path_extra_distance(extra)
            .map_err(|e| e.to_string())?;
        if self.core.adjusts_destination {
            let _ = ai_guard.update_goal_position(&self.core.goal_position, self.core.goal_layer);
        }
        Ok(StateReturnType::Continue)
    }

    fn individuals_update(
        &mut self,
        mut borrowed: Option<&mut dyn crate::modules::ai_state_runtime::AiStateRuntime>,
        mut control: Option<&mut crate::state_machine::StateMachineControl>,
    ) -> Result<StateReturnType, String> {
        self.core.resolve_loaded_waypoints(borrowed.as_deref())?;
        if self.core.frames_sleeping > 0 {
            self.core.frames_sleeping = self.core.frames_sleeping.saturating_sub(1);
            return Ok(StateReturnType::Continue);
        }
        let owner = self
            .base
            .get_machine_owner()
            .ok_or_else(|| "follow waypoint path missing owner".to_string())?;
        let owner_guard = owner
            .read()
            .map_err(|_| "follow waypoint owner lock poisoned".to_string())?;
        let owner_is_projectile = owner_guard.is_kind_of(KindOf::Projectile);
        let ai_arc = if borrowed.is_none() {
            Some(
                owner_guard
                    .get_ai_update_interface()
                    .ok_or_else(|| "follow waypoint path missing AIUpdateInterface".to_string())?,
            )
        } else {
            None
        };
        drop(owner_guard);
        let mut locked_ai;
        let ai_guard: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime =
            if let Some(ai) = borrowed.as_mut() {
                *ai
            } else {
                locked_ai = ai_arc
                    .as_ref()
                    .unwrap()
                    .lock()
                    .map_err(|_| "follow waypoint path AI lock poisoned".to_string())?;
                &mut crate::modules::ai_state_runtime::AiUpdateRuntimeAdapter(&mut *locked_ai)
            };
        let Some(current) = self.core.current_waypoint.as_ref() else {
            return Ok(StateReturnType::Success);
        };
        if let Some(control) = control.as_deref_mut() {
            control.set_goal_position(current.position);
        }
        if self.core.is_follow_waypoint_path_state
            && (ai_guard.get_mood_matrix_action_adjustment(MoodMatrixAction::Move)
                & mood_matrix_adjustment::ACTION_TO_ATTACK_MOVE)
                != 0
        {
            if let Some(owner) = self.base.get_machine_owner() {
                if let Ok(mut owner) = owner.write() {
                    owner.ai_pending_attack_follow_waypoint = Some(current.id);
                    owner.ai_pending_attack_follow_as_team = self.core.move_as_group;
                }
            }
        }
        if self.core.append_goal_position
            && !ai_guard.is_waiting_for_path()
            && ai_guard.get_path().is_some()
        {
            ai_guard.append_goal_position_to_path(&self.core.goal_position)?;
            self.core.append_goal_position = false;
        }
        let frames_blocked = ai_guard.get_num_frames_blocked();
        if ai_guard.is_blocked_and_stuck() || frames_blocked > 2 * LOGICFRAMES_PER_SECOND {
            let _ = self.core.compute_path(&mut *ai_guard);
        }
        let close_enough = {
            let mut close = 5.0;
            ai_guard.with_cur_locomotor(&mut |loco| close = loco.get_close_enough_dist());
            close
        };
        let goal = control
            .as_deref()
            .map(|control| control.get_goal_position())
            .or_else(|| self.base.get_machine_goal_position());
        let mut status = if ai_guard.get_locomotor_distance_to_goal(goal) <= close_enough {
            StateReturnType::Success
        } else {
            StateReturnType::Continue
        };
        if status != StateReturnType::Continue {
            let next = self.core.get_next_waypoint_with_control(
                &self.base,
                control.as_deref_mut(),
                Some(&mut *ai_guard),
            )?;
            self.core.current_waypoint = next.clone();
            let prior_id = self
                .core
                .prior_waypoint
                .as_ref()
                .map(|waypoint| waypoint.id);
            if let Some(prior_id) = prior_id {
                ai_guard.set_prior_waypoint_id(prior_id);
            }
            if let Some(current) = next.as_ref() {
                ai_guard.set_current_waypoint_id(current.id);
            }
            if next.is_none() {
                ai_guard.set_completed_waypoint_id(prior_id);
                return Ok(StateReturnType::Success);
            }
            self.core.compute_goal_with_control(
                &self.base,
                &mut *ai_guard,
                false,
                owner_is_projectile,
                control.as_deref_mut(),
            )?;
            if self.core.adjusts_destination
                && ai_guard.is_doing_ground_movement()
                && !ai_guard.adjust_destination(&mut self.core.goal_position)
            {
                return Ok(StateReturnType::Failure);
            }
            if let Some(control) = control.as_deref_mut() {
                control.set_goal_position(self.core.goal_position);
            }
            ai_guard.friend_starting_move();
            self.core.compute_path(&mut *ai_guard)?;
            if self.core.adjusts_destination {
                let _ =
                    ai_guard.update_goal_position(&self.core.goal_position, self.core.goal_layer);
            }
            return Ok(StateReturnType::Continue);
        }
        Ok(status)
    }
}

/// Follow waypoint path exact as individuals (no pathfinding).
#[derive(Debug)]
pub struct AIFollowWaypointPathAsIndividualsExactState {
    pub(crate) base: State,
    pub(crate) move_as_group: bool,
    pub(crate) last_waypoint: Option<Arc<Waypoint>>,
    movement: AIMoveToState,
    pending_last_waypoint: Option<WaypointId>,
}

impl AIFollowWaypointPathAsIndividualsExactState {
    pub(crate) fn resolve_last_waypoint(
        &mut self,
        ai: Option<&dyn crate::modules::ai_state_runtime::AiStateRuntime>,
    ) -> Result<(), String> {
        if let Some(id) = self.pending_last_waypoint {
            let waypoint = resolve_waypoint_for_runtime(id, ai).ok_or_else(|| {
                format!("saved exact waypoint {id} is missing from the driving terrain")
            })?;
            self.last_waypoint = Some(waypoint);
            self.pending_last_waypoint = None;
        }
        Ok(())
    }

    fn exact_update(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> Result<StateReturnType, String> {
        self.resolve_last_waypoint(Some(ai))?;
        ai.set_can_path_through_units(true)
            .map_err(|error| error.to_string())?;
        if let Some(owner) = self.base.get_machine_owner() {
            self.movement.base.bind_owner(&owner);
        }
        self.movement.base.goal_position_copied = self.base.goal_position_copied;
        self.movement.base.goal_object_id = self.base.goal_object_id;
        self.movement.cpp_on_update_with_ai(ai)
    }

    pub fn new(machine: &StateMachine) -> Self {
        Self {
            base: State::new(machine, "AIFollowWaypointPathAsIndividualsExact"),
            move_as_group: false,
            last_waypoint: None,
            movement: {
                let mut movement = AIMoveToState::new(machine);
                movement.is_move_to = false;
                movement
            },
            pending_last_waypoint: None,
        }
    }
}

impl StateImplementation for AIFollowWaypointPathAsIndividualsExactState {
    fn on_enter(&mut self) -> StateReturnType {
        self.cpp_on_enter().unwrap_or(StateReturnType::Failure)
    }

    fn on_enter_with_waypoint(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
        _goal_id: crate::common::ObjectID,
        _goal_pos: Coord3D,
        waypoint: Option<crate::waypoint::WaypointId>,
    ) -> StateReturnType {
        let Some(current) = waypoint.and_then(|id| ai.waypoint_by_id(id)) else {
            return StateReturnType::Failure;
        };
        let _ = ai.set_can_path_through_units(true);
        if let Some(owner) = self.base.get_machine_owner() {
            self.movement.base.bind_owner(&owner);
        }
        self.movement.base.goal_position_copied = self.base.goal_position_copied;
        self.movement.base.goal_object_id = self.base.goal_object_id;
        self.movement.set_adjusts_destination(false);
        let status = match self.movement.enter_authored_segment(ai, current.position) {
            Ok(status) => status,
            Err(_) => return StateReturnType::Failure,
        };
        if ai
            .set_path_from_waypoint(&current, &Coord2D::new(0.0, 0.0))
            .is_err()
        {
            return StateReturnType::Failure;
        }
        let _ = ai.set_allow_invalid_position(true);
        ai.set_desired_speed(FAST_AS_POSSIBLE);
        self.last_waypoint = Some(current);
        self.pending_last_waypoint = None;
        status
    }

    fn update(&mut self) -> StateReturnType {
        self.cpp_on_update().unwrap_or(StateReturnType::Failure)
    }

    fn update_with_ai(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> StateReturnType {
        self.exact_update(ai).unwrap_or(StateReturnType::Failure)
    }

    fn on_exit(&mut self, status: StateExitType) {
        let _ = self.cpp_on_exit(status);
    }

    fn xfer_snapshot(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        Snapshotable::xfer(self, xfer)
    }
}

impl CppState for AIFollowWaypointPathAsIndividualsExactState {
    fn base_state(&self) -> &State {
        &self.base
    }

    fn base_state_mut(&mut self) -> &mut State {
        &mut self.base
    }

    fn cpp_xfer_snapshot(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        Snapshotable::xfer(self, xfer)
    }

    fn cpp_on_enter(&mut self) -> Result<StateReturnType, String> {
        self.exact_individuals_enter(None, None)
    }
    fn cpp_on_enter_with_ai(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> Result<StateReturnType, String> {
        self.exact_individuals_enter(Some(ai), None)
    }
    fn cpp_on_enter_with_control(
        &mut self,
        control: &mut crate::state_machine::StateMachineControl,
        ai: Option<&mut dyn crate::modules::ai_state_runtime::AiStateRuntime>,
    ) -> Result<StateReturnType, String> {
        self.exact_individuals_enter(ai, Some(control))
    }

    fn cpp_on_update_with_control(
        &mut self,
        _control: &mut crate::state_machine::StateMachineControl,
        ai: Option<&mut dyn crate::modules::ai_state_runtime::AiStateRuntime>,
        _machine_locked: bool,
    ) -> Result<StateReturnType, String> {
        match ai {
            Some(ai) => self.exact_update(ai),
            None => self.cpp_on_update(),
        }
    }

    fn cpp_on_exit_with_ai(
        &mut self,
        exit: StateExitType,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> Result<(), String> {
        self.resolve_last_waypoint(Some(ai))?;
        if let Some(owner) = self.base.get_machine_owner() {
            self.movement.base.bind_owner(&owner);
        }
        self.movement.base.goal_position_copied = self.base.goal_position_copied;
        self.movement.base.goal_object_id = self.base.goal_object_id;
        self.movement.cpp_on_exit_with_ai(exit, ai)?;
        ai.set_completed_waypoint_id(self.last_waypoint.as_ref().map(|waypoint| waypoint.id));
        ai.set_can_path_through_units(false)
            .map_err(|error| error.to_string())?;
        ai.set_allow_invalid_position(false)
            .map_err(|error| error.to_string())?;
        Ok(())
    }

    fn cpp_on_update(&mut self) -> Result<StateReturnType, String> {
        let owner = self
            .base
            .get_machine_owner()
            .ok_or_else(|| "follow waypoint exact missing owner".to_string())?;
        let mut owner_guard = owner
            .lock()
            .map_err(|_| "follow waypoint exact owner lock poisoned".to_string())?;
        owner_guard.ai_pending_path_through_units = Some(true);
        if !owner_guard.ai_fire_is_moving && owner_guard.ai_fire_waypoint_queue_empty {
            return Ok(StateReturnType::Success);
        }

        Ok(StateReturnType::Continue)
    }

    fn cpp_on_exit(&mut self, _exit: StateExitType) -> Result<(), String> {
        if let Some(owner) = self.base.get_machine_owner() {
            if let Ok(mut owner_guard) = owner.lock() {
                if let Some(last) = self.last_waypoint.as_ref() {
                    owner_guard.ai_pending_completed_waypoint = Some(last.id);
                }
                owner_guard.ai_pending_path_through_units = Some(false);
                owner_guard.ai_pending_allow_invalid_position = Some(false);
            }
        }
        Ok(())
    }
}

impl AIFollowWaypointPathAsIndividualsExactState {
    fn exact_individuals_enter(
        &mut self,
        mut borrowed: Option<&mut dyn crate::modules::ai_state_runtime::AiStateRuntime>,
        mut control: Option<&mut crate::state_machine::StateMachineControl>,
    ) -> Result<StateReturnType, String> {
        let waypoint_id = control
            .as_deref()
            .and_then(|control| control.get_goal_waypoint())
            .or_else(|| {
                self.base
                    .machine
                    .as_ref()
                    .and_then(|weak| weak.upgrade())
                    .and_then(|machine| {
                        machine
                            .try_lock()
                            .ok()
                            .and_then(|guard| guard.get_goal_waypoint())
                    })
            })
            .or(self.base.goal_waypoint_copied);
        let current = waypoint_id
            .and_then(|id| resolve_waypoint_for_runtime(id, borrowed.as_deref()))
            .ok_or_else(|| "follow waypoint exact missing waypoint".to_string())?;
        if let Some(control) = control.as_deref_mut() {
            control.set_goal_position(current.position);
        } else if let Some(machine) = self.base.machine.as_ref().and_then(|weak| weak.upgrade()) {
            if let Ok(mut guard) = machine.try_lock() {
                guard.set_goal_position(current.position);
            }
        }
        let owner = self
            .base
            .get_machine_owner()
            .ok_or_else(|| "follow waypoint exact missing owner".to_string())?;
        let owner_guard = owner
            .lock()
            .map_err(|_| "follow waypoint exact owner lock poisoned".to_string())?;
        let ai_arc;
        let mut locked_ai;
        let ai_guard: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime =
            if let Some(ai) = borrowed.as_mut() {
                *ai
            } else {
                ai_arc = owner_guard
                    .get_ai_update_interface()
                    .ok_or_else(|| "follow waypoint exact missing AIUpdateInterface".to_string())?;
                locked_ai = ai_arc
                    .lock()
                    .map_err(|_| "follow waypoint exact AI lock poisoned".to_string())?;
                &mut crate::modules::ai_state_runtime::AiUpdateRuntimeAdapter(&mut *locked_ai)
            };
        let group_offset = Coord2D::new(0.0, 0.0);
        drop(owner_guard);
        let _ = ai_guard.set_can_path_through_units(true);
        if let Some(owner) = self.base.get_machine_owner() {
            self.movement.base.bind_owner(&owner);
        }
        self.movement.base.goal_position_copied = self.base.goal_position_copied;
        self.movement.base.goal_object_id = self.base.goal_object_id;
        self.movement.set_adjusts_destination(false);
        let status = self
            .movement
            .enter_authored_segment(ai_guard, current.position)?;
        ai_guard.set_path_from_waypoint(&current, &group_offset)?;
        let _ = ai_guard.set_allow_invalid_position(true);
        ai_guard.set_desired_speed(FAST_AS_POSSIBLE);
        self.last_waypoint = Some(current);
        self.pending_last_waypoint = None;
        Ok(status)
    }
}

impl Snapshotable for AIFollowWaypointPathAsTeamState {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: game_engine::common::system::xfer::XferVersion = 1;
        xfer.xfer_version(&mut version, 1)
            .map_err(|e| format!("Failed to crc version: {:?}", e))?;

        self.core.crc(xfer)
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: game_engine::common::system::xfer::XferVersion = 1;
        xfer.xfer_version(&mut version, 1)
            .map_err(|e| format!("Failed to xfer version: {:?}", e))?;

        self.core.xfer(xfer)
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        Ok(())
    }
}

impl Snapshotable for AIFollowWaypointPathAsIndividualsState {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: game_engine::common::system::xfer::XferVersion = 1;
        xfer.xfer_version(&mut version, 1)
            .map_err(|e| format!("Failed to crc version: {:?}", e))?;

        self.core.crc(xfer)
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: game_engine::common::system::xfer::XferVersion = 1;
        xfer.xfer_version(&mut version, 1)
            .map_err(|e| format!("Failed to xfer version: {:?}", e))?;

        self.core.xfer(xfer)
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        Ok(())
    }
}

impl Snapshotable for AIFollowWaypointPathAsTeamExactState {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: game_engine::common::system::xfer::XferVersion = 1;
        xfer.xfer_version(&mut version, 1)
            .map_err(|e| format!("Failed to crc version: {:?}", e))?;

        self.movement.crc(xfer)?;
        let mut id: WaypointId = self
            .pending_last_waypoint
            .or_else(|| self.last_waypoint.as_ref().map(|w| w.id))
            .unwrap_or(INVALID_ID);
        xfer.xfer_unsigned_int(&mut id)
            .map_err(|e| format!("Failed to crc team waypoint id: {:?}", e))?;

        Ok(())
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: game_engine::common::system::xfer::XferVersion = 1;
        xfer.xfer_version(&mut version, 1)
            .map_err(|e| format!("Failed to xfer version: {:?}", e))?;

        self.movement.xfer(xfer)?;
        let mut id: WaypointId = self
            .pending_last_waypoint
            .or_else(|| self.last_waypoint.as_ref().map(|w| w.id))
            .unwrap_or(INVALID_ID);
        xfer.xfer_unsigned_int(&mut id)
            .map_err(|e| format!("Failed to xfer team waypoint id: {:?}", e))?;
        if xfer.is_loading() {
            self.last_waypoint = None;
            self.pending_last_waypoint = (id != INVALID_ID).then_some(id);
        }

        Ok(())
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        Ok(())
    }
}

impl Snapshotable for AIFollowWaypointPathAsIndividualsExactState {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: game_engine::common::system::xfer::XferVersion = 1;
        xfer.xfer_version(&mut version, 1)
            .map_err(|e| format!("Failed to crc version: {:?}", e))?;

        self.movement.crc(xfer)?;
        let mut id: WaypointId = self
            .pending_last_waypoint
            .or_else(|| self.last_waypoint.as_ref().map(|w| w.id))
            .unwrap_or(INVALID_ID);
        xfer.xfer_unsigned_int(&mut id)
            .map_err(|e| format!("Failed to crc individual waypoint id: {:?}", e))?;

        Ok(())
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: game_engine::common::system::xfer::XferVersion = 1;
        xfer.xfer_version(&mut version, 1)
            .map_err(|e| format!("Failed to xfer version: {:?}", e))?;

        self.movement.xfer(xfer)?;
        let mut id: WaypointId = self
            .pending_last_waypoint
            .or_else(|| self.last_waypoint.as_ref().map(|w| w.id))
            .unwrap_or(INVALID_ID);
        xfer.xfer_unsigned_int(&mut id)
            .map_err(|e| format!("Failed to xfer individual waypoint id: {:?}", e))?;
        if xfer.is_loading() {
            self.last_waypoint = None;
            self.pending_last_waypoint = (id != INVALID_ID).then_some(id);
        }

        Ok(())
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        Ok(())
    }
}

#[cfg(test)]
mod exact_snapshot_tests {
    use super::*;
    use game_engine::common::system::{xfer_load::XferLoad, xfer_save::XferSave};
    use std::io::Cursor;

    fn save(value: &mut impl Snapshotable) -> Vec<u8> {
        let mut bytes = Vec::new();
        value
            .xfer(&mut XferSave::new(Cursor::new(&mut bytes), 1))
            .unwrap();
        bytes
    }

    #[test]
    fn exact_individual_snapshot_preserves_movement_and_unresolved_waypoint() {
        let machine = StateMachine::new(None, "exact save control");
        let mut source = AIFollowWaypointPathAsIndividualsExactState::new(&machine);
        source.pending_last_waypoint = Some(0x7e0101);
        source.movement.goal_position = Coord3D::new(11.0, 22.0, 33.0);
        source.movement.goal_layer = 1;
        source.movement.waiting_for_path = true;
        source.movement.path_timestamp = 917;
        source.movement.blocked_repath_timestamp = 811;
        source.movement.adjust_destinations = false;
        let bytes = save(&mut source);
        let mut restored = AIFollowWaypointPathAsIndividualsExactState::new(&machine);
        restored
            .xfer(&mut XferLoad::new(&mut Cursor::new(bytes.clone()), 1))
            .unwrap();
        assert_eq!(restored.pending_last_waypoint, Some(0x7e0101));
        assert!(restored.last_waypoint.is_none());
        assert_eq!(
            restored.movement.goal_position,
            source.movement.goal_position
        );
        assert_eq!(restored.movement.path_timestamp, 917);
        assert_eq!(restored.movement.blocked_repath_timestamp, 811);
        assert!(restored.movement.waiting_for_path);
        assert!(!restored.movement.adjust_destinations);
        assert_eq!(save(&mut restored), bytes);
    }

    #[test]
    fn exact_team_snapshot_retains_id_without_terrain_publication() {
        let machine = StateMachine::new(None, "exact team save control");
        let mut source = AIFollowWaypointPathAsTeamExactState::new(&machine);
        source.pending_last_waypoint = Some(0x7e0102);
        source.movement.goal_position = Coord3D::new(41.0, 52.0, 63.0);
        let bytes = save(&mut source);
        let mut restored = AIFollowWaypointPathAsTeamExactState::new(&machine);
        restored
            .xfer(&mut XferLoad::new(&mut Cursor::new(bytes.clone()), 1))
            .unwrap();
        assert_eq!(restored.pending_last_waypoint, Some(0x7e0102));
        assert!(restored.last_waypoint.is_none());
        assert_eq!(
            restored.movement.goal_position,
            source.movement.goal_position
        );
        assert_eq!(save(&mut restored), bytes);
    }
}
