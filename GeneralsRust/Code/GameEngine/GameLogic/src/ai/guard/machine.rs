use super::*;

/// Stubbed main guard state machine preserving exact external signatures.
/// `get_std_guard_range` remains live for `GameClient`'s guard radius cursor.
#[derive(Debug)]
pub struct AIGuardMachine {
    pub(super) state_machine: StateMachine,
    owner: Weak<RwLock<Object>>,
    owner_id: ObjectID,
    pub(super) target_to_guard: ObjectID,
    area_to_guard: Option<Arc<PolygonTrigger>>,
    position_to_guard: Coord3D,
    nemesis_to_attack: ObjectID,
    guard_mode: GuardMode,
    pub(super) pending_state: Option<u32>,
}

impl AIGuardMachine {
    pub fn new(owner: Weak<RwLock<Object>>) -> Self {
        Self {
            state_machine: StateMachine::empty(),
            owner,
            owner_id: crate::common::INVALID_ID,
            target_to_guard: crate::common::INVALID_ID,
            area_to_guard: None,
            position_to_guard: Coord3D::new(0.0, 0.0, 0.0),
            nemesis_to_attack: crate::common::INVALID_ID,
            guard_mode: GuardMode::Normal,
            pending_state: None,
        }
    }

    pub fn set_guard_mode(&mut self, guard_mode: GuardMode) {
        self.guard_mode = guard_mode;
    }

    pub fn init_default_state(&mut self) -> StateReturnType {
        StateReturnType::Continue
    }

    pub fn set_state(&mut self, _state: GuardStateType) -> StateReturnType {
        StateReturnType::Continue
    }

    pub fn halt(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    pub fn is_in_attack_state(&self) -> bool {
        false
    }

    pub fn is_in_guard_idle_state(&self) -> bool {
        false
    }

    pub fn update(&mut self) -> StateReturnType {
        StateReturnType::Continue
    }

    pub(crate) fn update_with_ai(
        &mut self,
        _ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> StateReturnType {
        StateReturnType::Continue
    }

    pub fn get_std_guard_range(obj_id: ObjectID) -> f32 {
        let ai_store = the_ai();
        let ai = ai_store.read().ok();
        ai.and_then(|ai| {
            ai.get_adjusted_vision_range_for_object(
                obj_id,
                vision_factors::OWNER_TYPE | vision_factors::MOOD | vision_factors::GUARD_INNER,
            )
            .ok()
        })
        .unwrap_or(100.0)
    }

    pub fn load_post_process(&mut self) -> Result<(), String> {
        Ok(())
    }
}
