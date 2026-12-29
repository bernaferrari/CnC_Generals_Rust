use super::Object;
use crate::game_logic::host_enum_table_residual::{
    door_1_closing_model_bit, door_1_opening_model_bit,
};
use generals_sim::containment_door::DoorMotion;

impl Object {
    pub(in crate::game_logic) fn arm_containment_door(&mut self, duration: u32) {
        if let Some(motion) = self.transit.passengers.containment_door.open(duration) {
            self.apply_containment_door_motion(motion);
        }
    }

    pub(in crate::game_logic) fn tick_containment_door(&mut self) {
        if let Some(motion) = self.transit.passengers.containment_door.tick() {
            self.apply_containment_door_motion(motion);
        }
    }

    fn apply_containment_door_motion(&mut self, motion: DoorMotion) {
        let opening = 1u128 << door_1_opening_model_bit();
        let closing = 1u128 << door_1_closing_model_bit();
        let (clear, set) = match motion {
            DoorMotion::Opening => (closing, opening),
            DoorMotion::Closing => (opening, closing),
        };
        self.model_condition_bits = (self.model_condition_bits & !clear) | set;
    }
}
