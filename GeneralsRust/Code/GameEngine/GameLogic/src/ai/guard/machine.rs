use super::*;

/// Stubbed main guard state machine preserving exact external signatures.
/// `get_std_guard_range` remains live for `GameClient`'s guard radius cursor.
#[derive(Debug)]
pub struct AIGuardMachine {}

impl AIGuardMachine {
    pub fn new(_owner: Weak<RwLock<Object>>) -> Self {
        Self {}
    }

    pub fn set_guard_mode(&mut self, _guard_mode: GuardMode) {}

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
