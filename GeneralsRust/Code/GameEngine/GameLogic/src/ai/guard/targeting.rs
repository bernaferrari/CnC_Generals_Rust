use super::*;

impl ExitConditions {
    pub fn new() -> Self {
        Self {
            conditions_to_consider: 0,
            center: Coord3D::new(0.0, 0.0, 0.0),
            radius_sqr: 0.0,
            attack_give_up_frame: 0,
        }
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
