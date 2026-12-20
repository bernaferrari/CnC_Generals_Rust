use super::*;

/// Idle state - do nothing, wait for targets
#[derive(Debug)]
pub struct TurretAIIdleState {
    base: TurretState,
    next_idle_scan: u32,
}

impl TurretAIIdleState {
    pub fn new(machine: &StateMachine, name: &str) -> Self {
        Self {
            base: TurretState::new(machine, name),
            next_idle_scan: 0,
        }
    }

    /// C++ `TurretAIIdleState::onEnter` (TurretAI.cpp): reset the mood check,
    /// publish the turret slot on the sync flag, arm the idle scan timer.
    fn classic_on_enter(&mut self, turret: &mut TurretAI) -> Result<StateReturnType, String> {
        let which = turret.friend_get_which_turret();
        turret.reset_mood_check_pending = true;
        turret.clear_turret_sync = Some(which);
        self.reset_idle_scan(turret)?;
        let mood_frame = turret.friend_get_next_idle_mood_target_frame();
        Ok(frame_to_sleep_time(
            mood_frame,
            Some(self.next_idle_scan),
            None,
            None,
        ))
    }

    fn reset_idle_scan(&mut self, turret: &TurretAI) -> Result<(), String> {
        let current_frame = TheGameLogic::try_get_frame()?;
        let min_interval = turret.get_min_idle_scan_interval();
        let mut max_interval = turret.get_max_idle_scan_interval();
        if max_interval < min_interval {
            max_interval = min_interval;
        }
        let interval = GameLogicRandomValue(min_interval as i32, max_interval as i32) as u32;
        self.next_idle_scan = current_frame + interval;
        Ok(())
    }

    fn classic_on_update(&mut self, turret: &mut TurretAI) -> Result<StateReturnType, String> {
        let current_frame = TheGameLogic::try_get_frame()?;
        if current_frame >= self.next_idle_scan {
            return Ok(StateReturnType::Failure);
        }

        turret.idle_mood_check_pending = true;
        let mood_frame = turret.friend_get_next_idle_mood_target_frame();
        Ok(frame_to_sleep_time(
            mood_frame,
            Some(self.next_idle_scan),
            None,
            None,
        ))
    }
}

impl StateImplementation for TurretAIIdleState {
    /// Turret states are only stepped through their owner's machine, which
    /// always loans the turret via `update_with_owner`; there is no owner-free
    /// step to run here.
    fn update(&mut self) -> StateReturnType {
        StateReturnType::Failure
    }

    fn on_enter_with_owner(&mut self, owner: &mut dyn Any) -> StateReturnType {
        match TurretState::downcast_owner(owner) {
            Some(turret) => self
                .classic_on_enter(turret)
                .unwrap_or(StateReturnType::Failure),
            None => StateReturnType::Failure,
        }
    }

    fn update_with_owner(&mut self, owner: &mut dyn Any) -> StateReturnType {
        match TurretState::downcast_owner(owner) {
            Some(turret) => self
                .classic_on_update(turret)
                .unwrap_or(StateReturnType::Failure),
            None => StateReturnType::Failure,
        }
    }

    fn on_exit(&mut self, _status: StateExitType) {}

    fn get_name(&self) -> &str {
        self.base.get_name()
    }

    fn get_id(&self) -> StateId {
        self.base.get_id()
    }

    fn set_id(&mut self, id: StateId) {
        self.base.set_id(id);
    }

    fn bind_goal_object_id(&mut self, id: ObjectID) {
        self.base.bind_goal_object_id(id);
    }

    fn is_idle(&self) -> bool {
        true
    }
}

/// Idle scan state - slowly rotate turret looking for targets
#[derive(Debug)]
pub struct TurretAIIdleScanState {
    base: TurretState,
    desired_angle: f32,
}

impl TurretAIIdleScanState {
    pub fn new(machine: &StateMachine, name: &str) -> Self {
        Self {
            base: TurretState::new(machine, name),
            desired_angle: 0.0,
        }
    }

    fn classic_on_enter(&mut self, turret: &mut TurretAI) -> Result<StateReturnType, String> {
        let min_angle = turret.get_min_idle_scan_angle();
        let max_angle = turret.get_max_idle_scan_angle();
        if min_angle == 0.0 && max_angle == 0.0 {
            return Ok(StateReturnType::Success);
        }
        let mut offset =
            min_angle + GameLogicRandomValueReal(0.0, (max_angle - min_angle).max(0.0));
        if GameLogicRandomValue(0, 1) == 0 {
            offset = -offset;
        }
        // C++ stores the offset. Update adds the current natural angle.
        self.desired_angle = offset;
        Ok(StateReturnType::Continue)
    }

    fn classic_on_update(&mut self, turret: &mut TurretAI) -> Result<StateReturnType, String> {
        if let Some(owner) = turret.owner_object() {
            if let Ok(owner) = owner.read() {
                if owner
                    .get_status_bits()
                    .test(ObjectStatusTypes::UnderConstruction)
                {
                    return Ok(StateReturnType::Continue);
                }
            }
        }
        let goal_angle = turret.get_natural_angle() + self.desired_angle;
        let natural_pitch = turret.get_natural_pitch();
        let angle_aligned = turret.friend_turn_towards_angle(goal_angle, 0.5, 0.0);
        let pitch_aligned = turret.friend_turn_towards_pitch(natural_pitch, 0.5);
        if angle_aligned && pitch_aligned {
            return Ok(StateReturnType::Success);
        }
        Ok(StateReturnType::Continue)
    }
}

impl StateImplementation for TurretAIIdleScanState {
    /// Turret states are only stepped through their owner's machine, which
    /// always loans the turret via `update_with_owner`; there is no owner-free
    /// step to run here.
    fn update(&mut self) -> StateReturnType {
        StateReturnType::Failure
    }

    fn on_enter_with_owner(&mut self, owner: &mut dyn Any) -> StateReturnType {
        match TurretState::downcast_owner(owner) {
            Some(turret) => self
                .classic_on_enter(turret)
                .unwrap_or(StateReturnType::Failure),
            None => StateReturnType::Failure,
        }
    }

    fn update_with_owner(&mut self, owner: &mut dyn Any) -> StateReturnType {
        match TurretState::downcast_owner(owner) {
            Some(turret) => self
                .classic_on_update(turret)
                .unwrap_or(StateReturnType::Failure),
            None => StateReturnType::Failure,
        }
    }

    fn on_exit(&mut self, _status: StateExitType) {}

    fn get_name(&self) -> &str {
        self.base.get_name()
    }

    fn get_id(&self) -> StateId {
        self.base.get_id()
    }

    fn set_id(&mut self, id: StateId) {
        self.base.set_id(id);
    }

    fn bind_goal_object_id(&mut self, id: ObjectID) {
        self.base.bind_goal_object_id(id);
    }

    fn is_busy(&self) -> bool {
        true
    }
}

/// Aim turret state - rotate turret to aim at target
#[derive(Debug)]
pub struct TurretAIAimTurretState {
    base: TurretState,
    delay_until: u32,
}

impl TurretAIAimTurretState {
    pub fn new(machine: &StateMachine, name: &str) -> Self {
        Self {
            base: TurretState::new(machine, name),
            delay_until: 0,
        }
    }

    fn classic_on_enter(&mut self, turret: &mut TurretAI) -> Result<StateReturnType, String> {
        self.delay_until = 0;
        let delay = turret.get_inter_turret_delay();
        if delay > 0 {
            self.delay_until = TheGameLogic::get_frame().saturating_add(delay);
        }
        Ok(StateReturnType::Continue)
    }

    fn classic_on_update(&mut self, turret: &mut TurretAI) -> Result<StateReturnType, String> {
        if self.delay_until > 0 {
            let now = TheGameLogic::get_frame();
            if now < self.delay_until {
                return Ok(StateReturnType::Sleep(self.delay_until - now));
            }
            self.delay_until = 0;
        }
        Ok(turret.update_aim_state())
    }
}

impl StateImplementation for TurretAIAimTurretState {
    /// Turret states are only stepped through their owner's machine, which
    /// always loans the turret via `update_with_owner`; there is no owner-free
    /// step to run here.
    fn update(&mut self) -> StateReturnType {
        StateReturnType::Failure
    }

    fn on_enter_with_owner(&mut self, owner: &mut dyn Any) -> StateReturnType {
        match TurretState::downcast_owner(owner) {
            Some(turret) => self
                .classic_on_enter(turret)
                .unwrap_or(StateReturnType::Failure),
            None => StateReturnType::Failure,
        }
    }

    fn update_with_owner(&mut self, owner: &mut dyn Any) -> StateReturnType {
        match TurretState::downcast_owner(owner) {
            Some(turret) => self
                .classic_on_update(turret)
                .unwrap_or(StateReturnType::Failure),
            None => StateReturnType::Failure,
        }
    }

    fn on_exit(&mut self, _status: StateExitType) {
        self.delay_until = 0;
    }

    fn get_name(&self) -> &str {
        self.base.get_name()
    }

    fn get_id(&self) -> StateId {
        self.base.get_id()
    }

    fn set_id(&mut self, id: StateId) {
        self.base.set_id(id);
    }

    fn bind_goal_object_id(&mut self, id: ObjectID) {
        self.base.bind_goal_object_id(id);
    }

    fn is_busy(&self) -> bool {
        true
    }
}

/// Recenter turret state - rotate back to natural position
#[derive(Debug)]
pub struct TurretAIRecenterTurretState {
    base: TurretState,
}

impl TurretAIRecenterTurretState {
    pub fn new(machine: &StateMachine, name: &str) -> Self {
        Self {
            base: TurretState::new(machine, name),
        }
    }

    fn classic_on_update(&mut self, turret: &mut TurretAI) -> Result<StateReturnType, String> {
        if let Some(owner) = turret.owner_object() {
            if let Ok(owner) = owner.read() {
                if owner
                    .get_status_bits()
                    .test(ObjectStatusTypes::UnderConstruction)
                {
                    return Ok(StateReturnType::Continue);
                }
            }
        }
        let natural_angle = turret.get_natural_angle();
        let angle_aligned = turret.friend_turn_towards_angle(natural_angle, 0.5, 0.0);
        let natural_pitch = turret.get_natural_pitch();
        let pitch_aligned = turret.friend_turn_towards_pitch(natural_pitch, 0.5);
        if angle_aligned && pitch_aligned {
            return Ok(StateReturnType::Success);
        }
        Ok(StateReturnType::Continue)
    }
}

impl StateImplementation for TurretAIRecenterTurretState {
    /// Turret states are only stepped through their owner's machine, which
    /// always loans the turret via `update_with_owner`; there is no owner-free
    /// step to run here.
    fn update(&mut self) -> StateReturnType {
        StateReturnType::Failure
    }

    fn update_with_owner(&mut self, owner: &mut dyn Any) -> StateReturnType {
        match TurretState::downcast_owner(owner) {
            Some(turret) => self
                .classic_on_update(turret)
                .unwrap_or(StateReturnType::Failure),
            None => StateReturnType::Failure,
        }
    }

    fn get_name(&self) -> &str {
        self.base.get_name()
    }

    fn get_id(&self) -> StateId {
        self.base.get_id()
    }

    fn set_id(&mut self, id: StateId) {
        self.base.set_id(id);
    }

    fn bind_goal_object_id(&mut self, id: ObjectID) {
        self.base.bind_goal_object_id(id);
    }

    fn is_busy(&self) -> bool {
        true
    }
}

/// Hold turret state - hold position before recentering
#[derive(Debug)]
pub struct TurretAIHoldTurretState {
    base: TurretState,
    timestamp: u32,
}

impl TurretAIHoldTurretState {
    pub fn new(machine: &StateMachine, name: &str) -> Self {
        Self {
            base: TurretState::new(machine, name),
            timestamp: 0,
        }
    }

    fn classic_on_enter(&mut self, turret: &mut TurretAI) -> Result<StateReturnType, String> {
        let current_frame = TheGameLogic::try_get_frame()?;
        self.timestamp = current_frame.saturating_add(turret.get_recenter_time());
        Ok(frame_to_sleep_time(
            turret.friend_get_next_idle_mood_target_frame(),
            Some(self.timestamp),
            None,
            None,
        ))
    }

    fn classic_on_update(&mut self, turret: &mut TurretAI) -> Result<StateReturnType, String> {
        if dual_world_registry_unavailable() {
            return Ok(StateReturnType::Failure);
        }

        let current_frame = TheGameLogic::try_get_frame()?;
        // C++ returns success before the mood check once the hold timer is done.
        if current_frame >= self.timestamp {
            return Ok(StateReturnType::Success);
        }

        turret.idle_mood_check_pending = true;
        Ok(frame_to_sleep_time(
            turret.friend_get_next_idle_mood_target_frame(),
            Some(self.timestamp),
            None,
            None,
        ))
    }
}

impl StateImplementation for TurretAIHoldTurretState {
    /// Turret states are only stepped through their owner's machine, which
    /// always loans the turret via `update_with_owner`; there is no owner-free
    /// step to run here.
    fn update(&mut self) -> StateReturnType {
        StateReturnType::Failure
    }

    fn on_enter_with_owner(&mut self, owner: &mut dyn Any) -> StateReturnType {
        match TurretState::downcast_owner(owner) {
            Some(turret) => self
                .classic_on_enter(turret)
                .unwrap_or(StateReturnType::Failure),
            None => StateReturnType::Failure,
        }
    }

    fn update_with_owner(&mut self, owner: &mut dyn Any) -> StateReturnType {
        match TurretState::downcast_owner(owner) {
            Some(turret) => self
                .classic_on_update(turret)
                .unwrap_or(StateReturnType::Failure),
            None => StateReturnType::Failure,
        }
    }

    fn get_name(&self) -> &str {
        self.base.get_name()
    }

    fn get_id(&self) -> StateId {
        self.base.get_id()
    }

    fn set_id(&mut self, id: StateId) {
        self.base.set_id(id);
    }

    fn bind_goal_object_id(&mut self, id: ObjectID) {
        self.base.bind_goal_object_id(id);
    }

    fn is_busy(&self) -> bool {
        true
    }
}
