use super::*;
use super::dozer_tasks;

pub(crate) fn initial_spawn_behavior(
    template: &ThingTemplate,
) -> Rare<generals_sim::object::spawn_behavior::SpawnBehaviorState> {
    template.receiving_client_template.as_ref()
        .and_then(|receiving| receiving.spawn_behavior())
        .map_or_else(Default::default, |definition| definition.initial_state().into())
}

impl Object {
    pub fn queue_exit_available(&mut self, metadata: &ProductionExitMetadata) -> bool {
        debug_assert!(metadata.is_queue());
        if !self.production_exit_state.initialized {
            self.production_exit_state.initialized = true;
            self.production_exit_state.burst_remaining = metadata.initial_burst;
        }
        self.production_exit_state.burst_remaining > 0 || self.production_exit_state.delay_frames == 0
    }

    pub fn queue_exit_record(&mut self, metadata: &ProductionExitMetadata) {
        self.queue_exit_available(metadata);
        self.production_exit_state.delay_frames = metadata.exit_delay_frames;
        self.production_exit_state.burst_remaining =
            self.production_exit_state.burst_remaining.saturating_sub(1);
    }

    pub fn tick_queue_exit(&mut self, metadata: &ProductionExitMetadata) {
        if self.queue_exit_available(metadata) {
            self.production_exit_state.delay_frames = 0;
        } else {
            self.production_exit_state.delay_frames -= 1;
        }
    }
}

impl Object {
    pub(crate) fn spawn_behavior_child_birth_matches(
        &self,
        child_id: ObjectId,
        birth: &u64,
        child: &Object,
    ) -> bool {
        child.id == child_id
            && *birth != 0 && *birth == child.visual_object_generation
    }
}

impl Object {
    /// ActiveBody's clearable attacker is separate from its retained damage source.
    pub fn clearable_last_attacker(&self) -> Option<ObjectId> {
        if self.last_damage_cleared {
            None
        } else {
            self.last_damage_source
        }
    }

    pub(crate) fn consume_clearable_last_attacker(&mut self) -> Option<ObjectId> {
        let attacker = self.clearable_last_attacker()?;
        self.last_damage_cleared = true;
        Some(attacker)
    }

    pub fn guard_retaliate_victim(&self) -> Option<ObjectId> {
        self.unit_ai_runtime.guard_retaliate_victim()
    }
    pub fn guard_retaliate_anchor(&self) -> Option<Vec3> {
        self.unit_ai_runtime.guard_retaliate_anchor()
    }
    pub(crate) fn set_guard_retaliate_victim(&mut self, victim: Option<ObjectId>) {
        self.unit_ai_runtime.set_guard_retaliate_victim(victim);
    }
    pub(crate) fn set_guard_retaliate_anchor(&mut self, anchor: Option<Vec3>) {
        self.unit_ai_runtime.set_guard_retaliate_anchor(anchor);
    }
    pub fn guard_chase_phase(&self) -> GuardChasePhase {
        self.unit_ai_runtime.guard_chase_phase()
    }

    pub fn guard_chase_give_up_frame(&self) -> Option<u32> {
        self.unit_ai_runtime.guard_chase_give_up_frame()
    }

    pub fn set_guard_chase_phase(&mut self, phase: GuardChasePhase) {
        self.unit_ai_runtime.set_guard_chase_phase(phase);
    }

    pub(crate) fn set_guard_chase_give_up_frame(&mut self, frame: Option<u32>) {
        self.unit_ai_runtime.set_guard_chase_give_up_frame(frame);
    }

    pub(crate) fn mark_ai_dead(&mut self) {
        let has_ai_update = self
            .thing()
            .template
            .receiving_client_template
            .as_ref()
            .and_then(|template| template.receiving_ai_identity())
            .is_some();
        if has_ai_update {
            self.status.effectively_dead = true;
            self.unit_ai_runtime.mark_ai_dead();
        }
    }
    pub(crate) fn ai_death_pending(&self) -> bool {
        self.unit_ai_runtime.is_ai_dead()
    }

    pub(crate) fn capture_base_ai_continuation(&self) -> BaseAiContinuation {
        self.unit_ai_runtime.capture_machine()
    }
    pub(crate) fn restore_base_ai_continuation(
        &mut self,
        value: BaseAiContinuation,
    ) -> Result<(), String> {
        self.unit_ai_runtime.restore_machine(value)
    }
    #[cfg(test)]
    pub(crate) fn restore_ai_state(&mut self, state: AIState) {
        self.unit_ai_runtime.enter_root(state);
    }
    pub(crate) fn retained_ai_root_state(&self) -> AIState {
        self.unit_ai_runtime.machine().root_state()
    }
}

impl Object {
    pub fn is_hunting(&self) -> bool {
        self.retained_ai_root_state() == AIState::Hunting
    }
    pub(crate) fn set_hunting(&mut self, value: bool) {
        if value {
            self.unit_ai_runtime.enter_hunt();
        } else {
            self.unit_ai_runtime.leave_hunt();
        }
    }
    pub(crate) fn set_attack_substate(&mut self, state: AttackSubState) {
        self.unit_ai_runtime.set_attack_substate(state);
    }
    pub(crate) fn set_auto_acquire_when_idle(&mut self, value: bool) {
        self.unit_ai_runtime.set_auto_acquire(value);
    }
    pub(crate) fn active_guard_position(&self) -> Option<Vec3> {
        matches!(
            self.unit_ai_runtime.guard_target_type(),
            GuardTargetType::Location | GuardTargetType::Area
        )
        .then_some(self.guard_position())
        .flatten()
    }
    pub(crate) fn active_guard_target(&self) -> Option<ObjectId> {
        (self.unit_ai_runtime.guard_target_type() == GuardTargetType::Object)
            .then_some(self.guard_target())
            .flatten()
    }
    pub(crate) fn active_guard_area(&self) -> Option<&str> {
        (self.unit_ai_runtime.guard_target_type() == GuardTargetType::Area)
            .then_some(self.guard_area_trigger().as_deref())
            .flatten()
    }
    pub(crate) fn set_guard_area_trigger(&mut self, value: Option<String>) {
        if value.is_some() {
            self.unit_ai_runtime.set_raw_guard_area(value);
            self.unit_ai_runtime
                .set_guard_target_type(GuardTargetType::Area);
        } else if self.unit_ai_runtime.guard_target_type() == GuardTargetType::Area {
            self.unit_ai_runtime
                .set_guard_target_type(GuardTargetType::None);
        }
    }
    pub(crate) fn restore_raw_guard_position(&mut self, value: Option<Vec3>) {
        self.unit_ai_runtime.set_raw_guard_position(value);
    }
    pub(crate) fn restore_raw_guard_target(&mut self, value: Option<ObjectId>) {
        self.unit_ai_runtime.set_raw_guard_target(value);
    }
}

impl Object {
    pub(crate) fn set_approach_timestamp(&mut self, value: u32) {
        self.unit_ai_runtime.set_approach_timestamp(value);
    }
    pub(crate) fn set_prev_victim_pos(&mut self, value: Option<Vec3>) {
        self.unit_ai_runtime.set_prev_victim_pos(value);
    }
    pub(crate) fn set_face_can_turn_in_place(&mut self, value: bool) {
        self.unit_ai_runtime.set_face_can_turn_in_place(value);
    }
    pub(crate) fn set_face_active(&mut self, value: bool) {
        self.unit_ai_runtime.set_face_active(value);
    }
    pub(crate) fn set_face_goal_pos(&mut self, value: Option<Vec3>) {
        self.unit_ai_runtime.set_face_goal_pos(value);
    }
    pub(crate) fn set_face_loco_frame(&mut self, value: u32) {
        self.unit_ai_runtime.set_face_loco_frame(value);
    }
    pub(crate) fn set_adjust_destinations(&mut self, value: bool) {
        self.unit_ai_runtime.set_adjust_destinations(value);
    }
}

impl Object {

    pub fn dozer_task_build_target(&self) -> Option<ObjectId> {
        self.dozer_tasks.requests[dozer_tasks::DozerTask::Build as usize].target
    }

    pub fn set_dozer_task_build_target(&mut self, target: Option<ObjectId>) {
        self.dozer_tasks.requests[dozer_tasks::DozerTask::Build as usize].target = target;
    }

    pub fn dozer_task_repair_target(&self) -> Option<ObjectId> {
        self.dozer_tasks.requests[dozer_tasks::DozerTask::Repair as usize].target
    }

    pub fn set_dozer_task_repair_target(&mut self, target: Option<ObjectId>) {
        self.dozer_tasks.requests[dozer_tasks::DozerTask::Repair as usize].target = target;
    }

    /// Action dock location for the current/build task (legacy `dozer_dock_action`).
    pub fn dozer_dock_action(&self) -> Option<glam::Vec3> {
        use generals_sim::dozer::DozerDockPoint;

        let dock = &self.dozer_tasks.docks[dozer_tasks::DozerTask::Build as usize]
            [DozerDockPoint::Action as usize];
        dock.point().map(|c| glam::Vec3::new(c.x, c.y, c.z))
    }

    pub fn set_dozer_dock_action(&mut self, pos: Option<glam::Vec3>) {
        use generals_sim::dozer::{DozerDockPoint, DozerDockPointInfo};

        self.dozer_tasks.docks[dozer_tasks::DozerTask::Build as usize]
            [DozerDockPoint::Action as usize] = match pos {
            Some(p) => DozerDockPointInfo::from_position(p),
            None => DozerDockPointInfo::default(),
        };
    }

    pub fn transport_movement(&self) -> generals_sim::object::ai::TransportMovement {
        self.unit_ai_runtime.transport_movement()
    }

    pub fn set_transport_movement(
        &mut self,
        movement: generals_sim::object::ai::TransportMovement,
    ) {
        self.unit_ai_runtime.set_transport_movement(movement);
    }

    pub fn ai_state(&self) -> AIState {
        self.unit_ai_runtime.machine().projected_state()
    }
    /// Every attacker has exactly one driver: the attack state machine, or else
    /// `update_combat`. Both ask here, so nobody is left without.
    pub(crate) fn attack_machine_drives(&self) -> bool {
        self.status.is_firing_weapon
            || self.unit_ai_runtime.current_leaf_state() == AIState::Attacking
                && (self.status.is_aiming_weapon || self.attack_substate() != AttackSubState::AimAtTarget)
    }

    pub fn attack_substate(&self) -> AttackSubState {
        self.unit_ai_runtime.machine().attack_substate
    }
    pub fn auto_acquire_when_idle(&self) -> bool {
        self.unit_ai_runtime.machine().auto_acquire_when_idle
    }
    pub fn guard_position(&self) -> Option<Vec3> {
        self.unit_ai_runtime.machine().guard_position
    }
    pub fn guard_target(&self) -> Option<ObjectId> {
        self.unit_ai_runtime.machine().guard_target
    }
    pub fn guard_area_trigger(&self) -> &Option<String> {
        &self.unit_ai_runtime.machine().guard_area_trigger
    }
    pub fn approach_timestamp(&self) -> u32 {
        self.unit_ai_runtime.machine().approach_timestamp
    }
    pub fn prev_victim_pos(&self) -> Option<Vec3> {
        self.unit_ai_runtime.machine().prev_victim_pos
    }
    pub fn face_can_turn_in_place(&self) -> bool {
        self.unit_ai_runtime.machine().face_can_turn_in_place
    }
    pub fn face_active(&self) -> bool {
        self.unit_ai_runtime.machine().face_active
    }
    pub fn face_goal_pos(&self) -> Option<Vec3> {
        self.unit_ai_runtime.machine().face_goal_pos
    }
    pub fn face_loco_frame(&self) -> u32 {
        self.unit_ai_runtime.machine().face_loco_frame
    }
    pub fn adjust_destinations(&self) -> bool {
        self.unit_ai_runtime.machine().adjust_destinations
    }
    pub fn wander_width(&self) -> f32 {
        self.unit_ai_runtime.machine().wander_width
    }
    pub(crate) fn base_ai_control_is_inert(&self) -> bool {
        self.unit_ai_runtime.machine().is_inert()
    }
}

impl crate::game_logic::game_logic::ObjectInfo {
    pub fn ai_state(&self) -> AIState {
        self.ai_state
    }
}

impl Object {
    pub(crate) fn set_guard_position_data(&mut self, value: Option<Vec3>) {
        if value.is_some() {
            self.unit_ai_runtime.set_raw_guard_position(value);
            self.unit_ai_runtime
                .set_guard_target_type(GuardTargetType::Location);
        } else {
            self.unit_ai_runtime
                .set_guard_target_type(GuardTargetType::None);
        }
    }
    pub(crate) fn set_guard_target_data(&mut self, value: Option<ObjectId>) {
        if value.is_some() {
            self.unit_ai_runtime.set_raw_guard_target(value);
            self.unit_ai_runtime
                .set_guard_target_type(GuardTargetType::Object);
        } else {
            self.unit_ai_runtime
                .set_guard_target_type(GuardTargetType::None);
        }
    }
}

impl Object {
    pub(crate) fn has_temporary_ai_move(&self) -> bool {
        self.unit_ai_runtime.temporary_move().is_some()
    }
    #[cfg(test)]
    pub(crate) fn temporary_ai_move_remaining(&self, frame: u32) -> u32 {
        self.unit_ai_runtime.temporary_move().map_or(0, |value| {
            if frame <= value.deadline {
                (value.deadline - frame).saturating_add(1)
            } else {
                0
            }
        })
    }
}
