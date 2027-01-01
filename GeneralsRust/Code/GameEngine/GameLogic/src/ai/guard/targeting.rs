use super::*;

impl ExitConditions {
    pub fn new() -> Self {
        Self {}
    }

    pub fn should_exit(&self, _machine: &StateMachine) -> bool {
        false
    }

}

impl Default for ExitConditions {
    fn default() -> Self {
        Self::new()
    }
}
