use super::targeting::{
    get_guard_enemy_return_scan_rate, get_guard_enemy_scan_rate,
    guardee_moved_beyond_return_threshold, scan_guard_inner_target,
};
use super::*;

/// Idle guard state - wait for targets to appear
#[derive(Debug)]
pub struct AIGuardIdleState {
    base: GuardState,
    next_enemy_scan_time: u32,
    guardee_pos: Coord3D,
}

impl AIGuardIdleState {
    pub fn new(machine: &StateMachine) -> Self {
        Self {
            base: GuardState::new(machine, "AIGuardIdleState"),
            next_enemy_scan_time: 0,
            guardee_pos: Coord3D::new(0.0, 0.0, 0.0),
        }
    }

    pub fn is_guard_idle(&self) -> bool {
        true
    }

    fn classic_on_enter(
        &mut self,
        _machine: &mut AIGuardMachine,
    ) -> Result<StateReturnType, String> {
        // C++ AIGuard.cpp:678-685 only arms the scan timer. m_guardeePos stays
        // at its zero default until update sees a per-axis move.
        let now = TheGameLogic::get_frame();
        let scan_rate = get_guard_enemy_scan_rate();
        self.next_enemy_scan_time = now.saturating_add(game_logic_random_value(0, scan_rate));
        Ok(StateReturnType::Continue)
    }

    fn classic_on_update(
        &mut self,
        machine: &mut AIGuardMachine,
    ) -> Result<StateReturnType, String> {
        self.classic_on_update_with_optional_ai(machine, None)
    }

    fn classic_on_update_with_ai(
        &mut self,
        machine: &mut AIGuardMachine,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> Result<StateReturnType, String> {
        self.classic_on_update_with_optional_ai(machine, Some(ai))
    }

    fn classic_on_update_with_optional_ai(
        &mut self,
        machine: &mut AIGuardMachine,
        ai: Option<&mut dyn crate::modules::ai_state_runtime::AiStateRuntime>,
    ) -> Result<StateReturnType, String> {
        let now = TheGameLogic::get_frame();
        if now < self.next_enemy_scan_time {
            return Ok(StateReturnType::Sleep(self.next_enemy_scan_time - now));
        }

        self.next_enemy_scan_time = now.saturating_add(get_guard_enemy_scan_rate());

        let owner = machine
            .friend_owner_arc()
            .ok_or_else(|| "guard idle missing owner".to_string())?;
        let owner_guard = owner
            .read()
            .map_err(|_| "guard idle owner lock poisoned".to_string())?;

        let crate_id = if let Some(ai) = ai {
            ai.get_crate_id()
        } else {
            owner_guard
                .get_ai_update_interface()
                .and_then(|ai| ai.lock().ok().map(|ai| ai.get_crate_id()))
                .unwrap_or(crate::common::INVALID_ID)
        };
        if crate_id != crate::common::INVALID_ID {
            machine.friend_request_state(GuardStateType::GetCrate as u32);
            return Ok(StateReturnType::Sleep(
                self.next_enemy_scan_time.saturating_sub(now),
            ));
        }

        if let Some(team_arc) = owner_guard.get_team() {
            if let Ok(team_guard) = team_arc.read() {
                if team_guard.attack_common_target() {
                    let team_target = team_guard.get_team_target_object();
                    if team_target != crate::common::INVALID_ID {
                        machine.friend_set_nemesis_to_attack(team_target);
                        return Ok(StateReturnType::Success);
                    }
                }
            }
        }

        drop(owner_guard);

        let target_id = machine.friend_target_to_guard();
        let center = if target_id != crate::common::INVALID_ID {
            if let Some(target_arc) = get_legacy_object(target_id) {
                target_arc
                    .read()
                    .ok()
                    .map(|target| *target.get_position())
                    .unwrap_or_else(|| machine.friend_position_to_guard())
            } else {
                machine.friend_position_to_guard()
            }
        } else {
            machine.friend_position_to_guard()
        };

        let area = machine.friend_area_to_guard();
        if let Some(target_id) = scan_guard_inner_target(
            &owner,
            &center,
            machine.friend_guard_mode(),
            area.as_deref(),
        ) {
            if let Some(target_arc) = get_legacy_object(target_id) {
                machine.friend_set_nemesis_to_attack(target_id);
                return Ok(StateReturnType::Success);
            }
        }

        if target_id != crate::common::INVALID_ID {
            if let Some(target_arc) = get_legacy_object(target_id) {
                if let Ok(target_guard) = target_arc.read() {
                    let pos = *target_guard.get_position();
                    if guardee_moved_beyond_return_threshold(&self.guardee_pos, &pos) {
                        self.guardee_pos = pos;
                        return Ok(StateReturnType::Failure);
                    }
                }
            }
        }

        Ok(StateReturnType::Sleep(self.next_enemy_scan_time - now))
    }
}

impl StateImplementation for AIGuardIdleState {
    fn update(&mut self) -> StateReturnType {
        StateReturnType::Failure
    }

    fn on_enter_with_owner(&mut self, owner: &mut dyn std::any::Any) -> StateReturnType {
        match GuardState::downcast_machine(owner) {
            Some(machine) => self
                .classic_on_enter(machine)
                .unwrap_or(StateReturnType::Failure),
            None => StateReturnType::Failure,
        }
    }

    fn update_with_owner(&mut self, owner: &mut dyn std::any::Any) -> StateReturnType {
        match GuardState::downcast_machine(owner) {
            Some(machine) => self
                .classic_on_update(machine)
                .unwrap_or(StateReturnType::Failure),
            None => StateReturnType::Failure,
        }
    }

    fn update_with_ai_and_owner(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
        _machine_locked: bool,
        owner: &mut dyn std::any::Any,
    ) -> StateReturnType {
        match GuardState::downcast_machine(owner) {
            Some(machine) => self
                .classic_on_update_with_ai(machine, ai)
                .unwrap_or(StateReturnType::Failure),
            None => StateReturnType::Failure,
        }
    }

    fn on_exit(&mut self, _status: StateExitType) {}

    fn note_step_owner(&mut self, owner: std::sync::Arc<std::sync::RwLock<Object>>) {
        self.base.base.bind_owner(&owner);
    }

    fn get_machine_owner(&self) -> Result<std::sync::Arc<std::sync::RwLock<Object>>, String> {
        self.base
            .base
            .get_machine_owner()
            .ok_or_else(|| "state machine owner not attached".to_string())
    }

    fn get_machine_owner_id(&self) -> Result<crate::common::ObjectID, String> {
        if self.base.base.owner_id == crate::common::INVALID_ID {
            Err("state machine owner not attached".to_string())
        } else {
            Ok(self.base.base.owner_id)
        }
    }

    fn bind_goal_object_id(&mut self, id: crate::common::ObjectID) {
        self.base.base.goal_object_id = id;
    }

    fn is_guard_idle(&self) -> bool {
        true
    }

    fn get_name(&self) -> &str {
        self.base.state().get_name()
    }

    fn get_id(&self) -> StateId {
        self.base.state().get_id()
    }

    fn set_id(&mut self, id: StateId) {
        self.base.state_mut().set_id(id);
    }
}

/// Return guard state - move back to guard position
#[derive(Debug)]
pub struct AIGuardReturnState {
    base: GuardState,
    next_return_scan_time: u32,
    goal_position: Coord3D,
    pub(super) move_helper: AIInternalMoveToState,
}

impl AIGuardReturnState {
    pub fn new(machine: &StateMachine) -> Self {
        let mut move_helper = AIInternalMoveToState::new_with_owner_id(
            machine.get_owner_id(),
            "AIGuardReturn".to_string(),
        );
        move_helper.bind_machine_owner(machine);
        Self {
            base: GuardState::new(machine, "AIGuardReturn"),
            next_return_scan_time: 0,
            goal_position: Coord3D::new(0.0, 0.0, 0.0),
            move_helper,
        }
    }

    fn classic_on_enter(
        &mut self,
        machine: &mut AIGuardMachine,
    ) -> Result<StateReturnType, String> {
        self.classic_on_enter_with_optional_ai(machine, None)
    }

    fn classic_on_enter_with_ai(
        &mut self,
        machine: &mut AIGuardMachine,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> Result<StateReturnType, String> {
        self.classic_on_enter_with_optional_ai(machine, Some(ai))
    }

    fn classic_on_enter_with_optional_ai(
        &mut self,
        machine: &mut AIGuardMachine,
        mut ai: Option<&mut dyn crate::modules::ai_state_runtime::AiStateRuntime>,
    ) -> Result<StateReturnType, String> {
        let now = TheGameLogic::get_frame();
        let scan_rate = get_guard_enemy_return_scan_rate();
        self.next_return_scan_time = now.saturating_add(game_logic_random_value(0, scan_rate));

        self.goal_position = machine.friend_position_to_guard();
        let target_to_guard = machine.friend_target_to_guard();
        if target_to_guard != crate::common::INVALID_ID {
            if let Some(target_arc) = get_legacy_object(target_to_guard) {
                if let Ok(target_guard) = target_arc.read() {
                    self.goal_position = *target_guard.get_position();
                }
            }
        }
        if let Some(area) = machine.friend_area_to_guard() {
            self.goal_position = crate::polygon_trigger::terrain_center(&area);
        }

        if let Some(ai) = ai.as_deref_mut() {
            if ai.is_doing_ground_movement() {
                let _ = ai.adjust_destination(&mut self.goal_position);
            }
        } else if let Some(owner) = machine.friend_owner_arc() {
            if let Ok(owner_guard) = owner.read() {
                if let Some(installed_ai) = owner_guard.get_ai_update_interface() {
                    if let Ok(mut ai_guard) = installed_ai.lock() {
                        if ai_guard.is_doing_ground_movement() {
                            let _ = ai_guard.adjust_destination(&mut self.goal_position);
                        }
                    }
                }
            }
        }
        // C++ AIGuard.cpp:624-625 — setAdjustsDestination(true); AIInternalMoveToState::onEnter()
        self.move_helper.set_adjusts_destination(true);
        self.move_helper.set_goal_position(self.goal_position);
        if let Some(ai) = ai.as_deref_mut() {
            self.move_helper.on_enter_with_ai(ai)
        } else {
            self.move_helper.on_enter()
        }
    }

    fn classic_on_update(
        &mut self,
        machine: &mut AIGuardMachine,
    ) -> Result<StateReturnType, String> {
        self.classic_on_update_with_optional_ai(machine, None)
    }

    fn classic_on_update_with_ai(
        &mut self,
        machine: &mut AIGuardMachine,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> Result<StateReturnType, String> {
        self.classic_on_update_with_optional_ai(machine, Some(ai))
    }

    fn classic_on_update_with_optional_ai(
        &mut self,
        machine: &mut AIGuardMachine,
        mut ai: Option<&mut dyn crate::modules::ai_state_runtime::AiStateRuntime>,
    ) -> Result<StateReturnType, String> {
        let now = TheGameLogic::get_frame();
        if now >= self.next_return_scan_time {
            self.next_return_scan_time = now.saturating_add(get_guard_enemy_return_scan_rate());

            let owner = machine
                .friend_owner_arc()
                .ok_or_else(|| "guard return missing owner".to_string())?;
            if let Ok(owner_guard) = owner.read() {
                if let Some(team_arc) = owner_guard.get_team() {
                    if let Ok(team_guard) = team_arc.read() {
                        if team_guard.attack_common_target() {
                            let team_target = team_guard.get_team_target_object();
                            if team_target != crate::common::INVALID_ID {
                                machine.friend_set_nemesis_to_attack(team_target);
                                return Ok(StateReturnType::Failure);
                            }
                        }
                    }
                }
            }
            let target_id = machine.friend_target_to_guard();
            let center = if target_id != crate::common::INVALID_ID {
                if let Some(target_arc) = get_legacy_object(target_id) {
                    target_arc
                        .read()
                        .ok()
                        .map(|target| *target.get_position())
                        .unwrap_or_else(|| machine.friend_position_to_guard())
                } else {
                    machine.friend_position_to_guard()
                }
            } else {
                machine.friend_position_to_guard()
            };
            let area = machine.friend_area_to_guard();

            if let Some(target) = scan_guard_inner_target(
                &owner,
                &center,
                machine.friend_guard_mode(),
                area.as_deref(),
            ) {
                machine.friend_set_nemesis_to_attack(target);
                return Ok(StateReturnType::Failure);
            }
        }

        // C++ AIGuard.cpp:640 — return AIInternalMoveToState::update()
        if let Some(ai) = ai.as_deref_mut() {
            self.move_helper.update_with_ai(ai)
        } else {
            self.move_helper.update()
        }
    }

    fn classic_on_exit(&mut self, _exit: StateExitType) -> Result<(), String> {
        // C++ AIGuard.cpp:646 — AIInternalMoveToState::onExit(status)
        self.move_helper.on_exit(_exit)
    }

    fn classic_on_exit_with_ai(
        &mut self,
        _exit: StateExitType,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> Result<(), String> {
        self.move_helper.on_exit_with_ai(_exit, ai)
    }
}

impl StateImplementation for AIGuardReturnState {
    fn update(&mut self) -> StateReturnType {
        StateReturnType::Failure
    }

    fn on_enter_with_owner(&mut self, owner: &mut dyn std::any::Any) -> StateReturnType {
        match GuardState::downcast_machine(owner) {
            Some(machine) => self
                .classic_on_enter(machine)
                .unwrap_or(StateReturnType::Failure),
            None => StateReturnType::Failure,
        }
    }

    fn update_with_owner(&mut self, owner: &mut dyn std::any::Any) -> StateReturnType {
        match GuardState::downcast_machine(owner) {
            Some(machine) => self
                .classic_on_update(machine)
                .unwrap_or(StateReturnType::Failure),
            None => StateReturnType::Failure,
        }
    }

    fn on_enter_with_ai_and_owner(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
        _goal_id: crate::common::ObjectID,
        _goal_pos: Coord3D,
        _waypoint: Option<crate::waypoint::WaypointId>,
        owner: &mut dyn std::any::Any,
    ) -> StateReturnType {
        match GuardState::downcast_machine(owner) {
            Some(machine) => self
                .classic_on_enter_with_ai(machine, ai)
                .unwrap_or(StateReturnType::Failure),
            None => StateReturnType::Failure,
        }
    }

    fn update_with_ai_and_owner(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
        _machine_locked: bool,
        owner: &mut dyn std::any::Any,
    ) -> StateReturnType {
        match GuardState::downcast_machine(owner) {
            Some(machine) => self
                .classic_on_update_with_ai(machine, ai)
                .unwrap_or(StateReturnType::Failure),
            None => StateReturnType::Failure,
        }
    }

    fn on_exit_with_ai_and_owner(
        &mut self,
        status: StateExitType,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
        owner: &mut dyn std::any::Any,
    ) {
        if GuardState::downcast_machine(owner).is_some() {
            let _ = self.classic_on_exit_with_ai(status, ai);
        }
    }

    fn on_exit(&mut self, status: StateExitType) {
        let _ = self.classic_on_exit(status);
    }

    fn note_step_owner(&mut self, owner: std::sync::Arc<std::sync::RwLock<Object>>) {
        self.base.base.bind_owner(&owner);
        self.move_helper.bind_owner(&owner);
    }

    fn get_machine_owner(&self) -> Result<std::sync::Arc<std::sync::RwLock<Object>>, String> {
        self.base
            .base
            .get_machine_owner()
            .ok_or_else(|| "state machine owner not attached".to_string())
    }

    fn get_machine_owner_id(&self) -> Result<crate::common::ObjectID, String> {
        if self.base.base.owner_id == crate::common::INVALID_ID {
            Err("state machine owner not attached".to_string())
        } else {
            Ok(self.base.base.owner_id)
        }
    }

    fn bind_goal_object_id(&mut self, id: crate::common::ObjectID) {
        self.base.base.goal_object_id = id;
    }

    fn is_busy(&self) -> bool {
        true
    }

    fn get_name(&self) -> &str {
        self.base.state().get_name()
    }

    fn get_id(&self) -> StateId {
        self.base.state().get_id()
    }

    fn set_id(&mut self, id: StateId) {
        self.base.state_mut().set_id(id);
    }
}

/// Pick up crate state
#[derive(Debug)]
pub struct AIGuardPickUpCrateState {
    base: GuardState,
    pub(super) crate_state: Option<AIPickUpCrateState>,
}

impl AIGuardPickUpCrateState {
    pub fn new(machine: &StateMachine) -> Self {
        Self {
            base: GuardState::new(machine, "AIGuardPickUpCrate"),
            crate_state: None,
        }
    }

    fn classic_on_enter(
        &mut self,
        machine: &mut AIGuardMachine,
    ) -> Result<StateReturnType, String> {
        self.classic_on_enter_with_optional_ai(machine, None)
    }

    fn classic_on_enter_with_ai(
        &mut self,
        machine: &mut AIGuardMachine,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> Result<StateReturnType, String> {
        self.classic_on_enter_with_optional_ai(machine, Some(ai))
    }

    fn classic_on_enter_with_optional_ai(
        &mut self,
        machine: &mut AIGuardMachine,
        mut ai: Option<&mut dyn crate::modules::ai_state_runtime::AiStateRuntime>,
    ) -> Result<StateReturnType, String> {
        let owner = machine
            .friend_owner_arc()
            .ok_or_else(|| "pick up crate missing owner".to_string())?;

        let owner_guard = owner
            .read()
            .map_err(|_| "pick up crate owner lock poisoned".to_string())?;
        let crate_id = ai
            .as_deref_mut()
            .map(|ai| ai.get_crate_id())
            .unwrap_or(owner_guard.ai_fire_crate_id);
        if crate_id == crate::common::INVALID_ID {
            return Ok(StateReturnType::Success);
        }
        let crate_pos = TheGameLogic::find_object_by_id(crate_id)
            .and_then(|crate_obj| crate_obj.read().ok().map(|goal| *goal.get_position()));
        drop(owner_guard);

        let scratch = StateMachine::new(Some(Arc::downgrade(&owner)), "AIPickUpCrate");
        let mut crate_state = AIPickUpCrateState::new(&scratch);
        crate_state.preset_goal_id = crate_id;
        crate_state.base.preset_owner = Some(owner);
        if let Some(pos) = crate_pos {
            crate_state.goal_position = pos;
            crate_state.base.goal_position = pos;
        }
        let result = if let Some(ai) = ai.as_deref_mut() {
            crate_state.on_enter_with_ai(
                ai,
                crate_id,
                crate_pos.unwrap_or(Coord3D::new(0.0, 0.0, 0.0)),
            )
        } else {
            crate_state.on_enter()
        };
        self.crate_state = Some(crate_state);
        Ok(result)
    }

    fn classic_on_update(&mut self) -> Result<StateReturnType, String> {
        self.classic_on_update_with_ai(None)
    }

    fn classic_on_update_with_ai(
        &mut self,
        ai: Option<&mut dyn crate::modules::ai_state_runtime::AiStateRuntime>,
    ) -> Result<StateReturnType, String> {
        let Some(crate_state) = self.crate_state.as_mut() else {
            return Ok(StateReturnType::Success);
        };
        Ok(if let Some(ai) = ai {
            crate_state.update_with_ai(ai)
        } else {
            crate_state.update()
        })
    }

    fn classic_on_exit(&mut self, _exit: StateExitType) -> Result<(), String> {
        // C++ AIGuardPickUpCrateState::onExit is empty. It does not call
        // AIPickUpCrateState::onExit.
        self.crate_state = None;
        Ok(())
    }
}

impl StateImplementation for AIGuardPickUpCrateState {
    fn update(&mut self) -> StateReturnType {
        StateReturnType::Failure
    }

    fn on_enter_with_owner(&mut self, owner: &mut dyn std::any::Any) -> StateReturnType {
        match GuardState::downcast_machine(owner) {
            Some(machine) => self
                .classic_on_enter(machine)
                .unwrap_or(StateReturnType::Failure),
            None => StateReturnType::Failure,
        }
    }

    fn update_with_owner(&mut self, owner: &mut dyn std::any::Any) -> StateReturnType {
        match GuardState::downcast_machine(owner) {
            // The crate wrapper needs no machine fields while stepping.
            Some(_) => self.classic_on_update().unwrap_or(StateReturnType::Failure),
            None => StateReturnType::Failure,
        }
    }

    fn on_enter_with_ai_and_owner(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
        _goal_id: ObjectID,
        _goal_pos: Coord3D,
        _waypoint: Option<crate::waypoint::WaypointId>,
        owner: &mut dyn std::any::Any,
    ) -> StateReturnType {
        match GuardState::downcast_machine(owner) {
            Some(machine) => self
                .classic_on_enter_with_ai(machine, ai)
                .unwrap_or(StateReturnType::Failure),
            None => StateReturnType::Failure,
        }
    }

    fn update_with_ai_and_owner(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
        _machine_locked: bool,
        owner: &mut dyn std::any::Any,
    ) -> StateReturnType {
        match GuardState::downcast_machine(owner) {
            Some(_) => self
                .classic_on_update_with_ai(Some(ai))
                .unwrap_or(StateReturnType::Failure),
            None => StateReturnType::Failure,
        }
    }

    fn on_exit(&mut self, status: StateExitType) {
        let _ = self.classic_on_exit(status);
    }

    fn note_step_owner(&mut self, owner: std::sync::Arc<std::sync::RwLock<Object>>) {
        self.base.base.bind_owner(&owner);
    }

    fn get_machine_owner(&self) -> Result<std::sync::Arc<std::sync::RwLock<Object>>, String> {
        self.base
            .base
            .get_machine_owner()
            .ok_or_else(|| "state machine owner not attached".to_string())
    }

    fn get_machine_owner_id(&self) -> Result<crate::common::ObjectID, String> {
        if self.base.base.owner_id == crate::common::INVALID_ID {
            Err("state machine owner not attached".to_string())
        } else {
            Ok(self.base.base.owner_id)
        }
    }

    fn bind_goal_object_id(&mut self, id: crate::common::ObjectID) {
        self.base.base.goal_object_id = id;
    }

    fn is_busy(&self) -> bool {
        true
    }

    fn get_name(&self) -> &str {
        self.base.state().get_name()
    }

    fn get_id(&self) -> StateId {
        self.base.state().get_id()
    }

    fn set_id(&mut self, id: StateId) {
        self.base.state_mut().set_id(id);
    }
}
