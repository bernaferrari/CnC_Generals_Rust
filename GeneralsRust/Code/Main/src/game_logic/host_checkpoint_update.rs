//! Checkpoint admission for host Object templates.
pub use generals_sim::object::proximity_updates::{
    CheckpointDoorAnim, CheckpointUpdateState as HostCheckpointUpdateData,
};

pub(in crate::game_logic) fn checkpoint_for_template(
    name: &str,
    vision_range: f32,
) -> Option<HostCheckpointUpdateData> {
    use generals_sim::object::proximity_updates::CHECKPOINT_DEFAULT_MAX_MINOR_RADIUS;
    is_checkpoint_update_template(name)
        .then(|| HostCheckpointUpdateData::new(CHECKPOINT_DEFAULT_MAX_MINOR_RADIUS, vision_range))
}

pub fn is_checkpoint_update_template(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.contains("checkpoint") || n.contains("gatehouse")
}

impl crate::game_logic::Object {
    pub(crate) fn set_checkpoint_door_anim(&mut self, anim: CheckpointDoorAnim) {
        use crate::game_logic::host_enum_table_residual::model_condition_bit_name_index;
        for name in ["DOOR_1_OPENING", "DOOR_1_CLOSING"] {
            if let Some(bit) = model_condition_bit_name_index(name) {
                self.model_condition_bits &= !(1u128 << bit);
            }
        }
        if let Some(bit) = anim
            .model_condition()
            .and_then(model_condition_bit_name_index)
        {
            self.model_condition_bits |= 1u128 << bit;
        }
    }
}
